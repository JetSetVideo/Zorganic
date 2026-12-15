//! Terminal workspaces: N Hermes agents, each with its own persistent
//! session (`--resume`), that can message each other with `@Name: text`.
//!
//! Layout under `<data>/term/<ws>/`:
//!   ws.json            workspace meta (agents, auto, budget)
//!   <agent>.jsonl      that pane's log (in / out / msg / err / sys)
//!   inbox/<agent>/     files other agents (or the owner) drop for it
//!   STOP               present → no further automatic turns

use crate::json::{self, Json};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ═══════════════════════════════ constants ═══════════════════════════════

const MAX_AGENTS: usize = 6;
const DEFAULT_MAX_TURNS: u32 = 8;
const TURN_TIMEOUT_SECS: u64 = 900;
const DEFAULT_BUDGET: u32 = 6;
const LOG_TAIL: usize = 200;
const ROOM_LINES: usize = 12; // recent room lines sent with each turn
const INBOX_PREVIEW_CHARS: usize = 1500;
const AGENT_COLORS: [&str; MAX_AGENTS] = ["#06B6D4", "#A78BFA", "#F59E0B", "#10B981", "#F43F5E", "#7FB0FF"];
const AGENT_NAMES: [&str; MAX_AGENTS] = ["Ada", "Bram", "Cleo", "Dov", "Eli", "Fay"];

// prompt compression
const KEEP_RECENT_LINES: usize = 40; // lines kept verbatim; older ones become a summary
const SUMMARY_WORDS: usize = 6; // words kept per summarised line
const DEDUPE_MIN_CHARS: usize = 24; // shorter lines are never treated as duplicates
const INPUT_MARK: &str = "\nInput from "; // the turn's input is always sent verbatim
const TOKEN_CHARS: usize = 4; // rough tokens = chars / 4
const ABBR_OPEN: char = '⟦';
const ABBR_CLOSE: char = '⟧';
/// Reversible phrase dictionary: phrase ↔ ⟦code⟧. Longest phrases first.
const DICT: [(&str, &str); 16] = [
    ("working directory", "wd"),
    ("for example", "eg"),
    ("in order to", "io"),
    ("make sure", "ms"),
    ("the owner", "ow"),
    ("you should", "ys"),
    ("please", "pl"),
    ("message", "msg"),
    ("function", "fn"),
    ("because", "bc"),
    ("without", "wo"),
    ("should", "sh"),
    ("agent", "ag"),
    ("which", "wh"),
    ("about", "ab"),
    ("would", "wd2"),
];

// ═══════════════════════════════ state ═══════════════════════════════

#[derive(Default)]
struct Runtime {
    busy: BTreeMap<String, u64>,                       // "ws/agent" → started (unix s)
    queue: BTreeMap<String, VecDeque<(String, String)>>, // "ws/agent" → (from, text)
}

fn rt() -> &'static Mutex<Runtime> {
    static R: OnceLock<Mutex<Runtime>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Runtime::default()))
}

fn root_cell() -> &'static Mutex<Option<PathBuf>> {
    static R: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

pub fn init(data_root: &Path) {
    let r = data_root.join("term");
    let _ = fs::create_dir_all(&r);
    if let Ok(mut g) = root_cell().lock() {
        *g = Some(r);
    }
}

fn root() -> PathBuf {
    root_cell().lock().ok().and_then(|g| g.clone()).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/Zorganic/term"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn safe(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(48).collect()
}

fn ws_dir(ws: &str) -> PathBuf {
    root().join(safe(ws))
}

// ═══════════════════════════════ json helpers ═══════════════════════════════

fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn str_of<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

fn num_of(j: &Json, k: &str, d: f64) -> f64 {
    j.get(k).and_then(Json::as_f64).unwrap_or(d)
}

fn set(j: &mut Json, k: &str, v: Json) {
    if let Json::Obj(kv) = j {
        match kv.iter_mut().find(|(kk, _)| kk == k) {
            Some(e) => e.1 = v,
            None => kv.push((k.to_string(), v)),
        }
    }
}

fn read_json(p: &Path) -> Option<Json> {
    json::parse(&fs::read_to_string(p).ok()?).ok()
}

fn write_json(p: &Path, j: &Json) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = p.with_extension("tmp");
    if fs::write(&tmp, j.to_pretty()).is_ok() {
        let _ = fs::rename(tmp, p);
    }
}

fn meta(ws: &str) -> Option<Json> {
    read_json(&ws_dir(ws).join("ws.json"))
}

fn update(ws: &str, f: impl FnOnce(&mut Json)) -> Option<Json> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock();
    let mut m = meta(ws)?;
    f(&mut m);
    write_json(&ws_dir(ws).join("ws.json"), &m);
    Some(m)
}

fn agents(m: &Json) -> Vec<Json> {
    match m.get("agents") {
        Some(Json::Arr(a)) => a.clone(),
        _ => vec![],
    }
}

fn agent<'a>(m: &'a Json, name: &str) -> Option<&'a Json> {
    match m.get("agents") {
        Some(Json::Arr(a)) => a.iter().find(|x| str_of(x, "name").eq_ignore_ascii_case(name)),
        _ => None,
    }
}

fn update_agent(ws: &str, name: &str, f: impl FnOnce(&mut Json)) -> Option<Json> {
    update(ws, |m| {
        let mut a = agents(m);
        if let Some(x) = a.iter_mut().find(|x| str_of(x, "name").eq_ignore_ascii_case(name)) {
            f(x);
        }
        set(m, "agents", Json::Arr(a));
    })
}

// ═══════════════════════════════ logs ═══════════════════════════════

fn log_path(ws: &str, name: &str) -> PathBuf {
    ws_dir(ws).join(format!("{}.jsonl", safe(name)))
}

fn append_log(ws: &str, name: &str, entry: Json) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock();
    let mut line = entry.to_pretty().replace('\n', " ");
    line.push('\n');
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path(ws, name)) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn entry(kind: &str, from: &str, to: &str, text: &str) -> Json {
    Json::obj(vec![("ts", Json::Num(now() as f64)), ("kind", s(kind)), ("from", s(from)), ("to", s(to)), ("text", s(text))])
}

fn read_log(ws: &str, name: &str) -> Vec<Json> {
    let t = fs::read_to_string(log_path(ws, name)).unwrap_or_default();
    let all: Vec<Json> = t.lines().filter_map(|l| json::parse(l).ok()).collect();
    let skip = all.len().saturating_sub(LOG_TAIL);
    all.into_iter().skip(skip).collect()
}

// ═══════════════════════════════ prompt compression (pure) ═══════════════════════════════

pub fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(TOKEN_CHARS)
}

/// Collapse runs of spaces/tabs and blank lines.
pub fn collapse_ws(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        let t = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(t);
    }
    out.join("\n").trim().to_string()
}

/// Strip markdown decoration: headings, emphasis, list bullets, quotes, fences.
pub fn strip_md(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .map(|l| {
            let t = l.trim_start().trim_start_matches('#').trim_start_matches('>').trim_start();
            let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
            t.replace("**", "").replace("__", "").replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Drop exact repeated non-empty lines (first occurrence kept).
pub fn dedupe_lines(text: &str) -> String {
    let mut seen = std::collections::BTreeSet::new();
    text.lines().filter(|l| l.trim().chars().count() < DEDUPE_MIN_CHARS || seen.insert(l.trim().to_string())).collect::<Vec<_>>().join("\n")
}

/// Keep the last `keep` lines verbatim; older lines become a one-line summary each (first words).
pub fn truncate_history(text: &str, keep: usize, words: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= keep {
        return text.to_string();
    }
    let cut = lines.len() - keep;
    let summary: Vec<String> = lines[..cut].iter().filter(|l| !l.trim().is_empty()).map(|l| l.split_whitespace().take(words).collect::<Vec<_>>().join(" ")).collect();
    format!("[earlier, summarised: {}]\n{}", summary.join(" | "), lines[cut..].join("\n"))
}

/// Replace dictionary phrases with ⟦code⟧. No-op if the text already holds the markers (keeps it reversible).
pub fn abbreviate(text: &str) -> String {
    if text.contains(ABBR_OPEN) || text.contains(ABBR_CLOSE) {
        return text.to_string();
    }
    DICT.iter().fold(text.to_string(), |t, (p, c)| t.replace(p, &format!("{ABBR_OPEN}{c}{ABBR_CLOSE}")))
}

/// Inverse of `abbreviate`.
pub fn expand(text: &str) -> String {
    DICT.iter().rev().fold(text.to_string(), |t, (p, c)| t.replace(&format!("{ABBR_OPEN}{c}{ABBR_CLOSE}"), p))
}

fn legend(text: &str) -> String {
    let used: Vec<String> = DICT.iter().filter(|(_, c)| text.contains(&format!("{ABBR_OPEN}{c}{ABBR_CLOSE}"))).map(|(p, c)| format!("{ABBR_OPEN}{c}{ABBR_CLOSE}={p}")).collect();
    if used.is_empty() { String::new() } else { format!("[abbr: {}]\n", used.join(" ")) }
}

/// Full pipeline. The legend line lets the model read the abbreviations.
pub fn compress(text: &str) -> String {
    let t = truncate_history(&dedupe_lines(&collapse_ws(&strip_md(text))), KEEP_RECENT_LINES, SUMMARY_WORDS);
    let a = abbreviate(&t);
    let with_dict = format!("{}{}", legend(&a), a);
    // The legend costs chars: only use the dictionary when it pays for itself.
    if with_dict.chars().count() < t.chars().count() { with_dict } else { t }
}

/// Compress everything before the turn's input; the input itself stays verbatim.
pub fn compress_context(prompt: &str) -> String {
    match prompt.rfind(INPUT_MARK) {
        Some(i) => format!("{}{}", compress(&prompt[..i]), &prompt[i..]),
        None => compress(prompt),
    }
}

/// Readable form of a compressed prompt (legend removed, phrases expanded).
pub fn decompress(text: &str) -> String {
    let body = match text.strip_prefix("[abbr: ") {
        Some(rest) => rest.split_once('\n').map(|x| x.1).unwrap_or(""),
        None => text,
    };
    expand(body)
}

// ═══════════════════════════════ @mentions ═══════════════════════════════

/// Lines `@Name: message` addressed to known agents (not `me`).
pub fn mentions(reply: &str, names: &[String], me: &str) -> Vec<(String, String)> {
    reply
        .lines()
        .filter_map(|l| {
            let l = l.trim().trim_start_matches(['*', '-', ' ']);
            let rest = l.strip_prefix('@')?;
            let (n, msg) = rest.split_once(':')?;
            let target = names.iter().find(|x| x.eq_ignore_ascii_case(n.trim()))?;
            (!target.eq_ignore_ascii_case(me) && !msg.trim().is_empty()).then(|| (target.clone(), msg.trim().to_string()))
        })
        .collect()
}

// ═══════════════════════════════ hermes runner (with --resume) ═══════════════════════════════

fn clean_env(cmd: &mut Command) {
    cmd.env_clear();
    for k in ["HOME", "USER", "LANG", "LC_ALL", "TERM", "HERMES_HOME", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS"] {
        if let Ok(v) = std::env::var(k) {
            cmd.env(k, v);
        }
    }
    cmd.env("PATH", crate::flow::child_path());
}

/// Split `-Q` output into (answer, session_id).
pub fn parse_output(raw: &str) -> (String, String) {
    let raw = raw.replace('\r', "");
    let sid = raw.lines().rev().find_map(|l| l.trim().strip_prefix("session_id:").map(|x| x.trim().to_string())).unwrap_or_default();
    let text = raw.lines().filter(|l| !l.trim_start().starts_with("session_id:")).collect::<Vec<_>>().join("\n").trim().to_string();
    (text, sid)
}

fn hermes_turn(prompt: &str, cwd: &Path, provider: &str, model: &str, max_turns: u32, resume: &str) -> Result<(String, String), String> {
    let bin = crate::missions::find_bin("hermes").ok_or("hermes not found on PATH")?;
    let mut cmd = Command::new(bin);
    cmd.args(["chat", "--query-file", "-", "-Q", "--max-turns", &max_turns.to_string()]);
    if !provider.is_empty() {
        cmd.args(["--provider", provider]);
    }
    if !model.is_empty() {
        cmd.args(["-m", model]);
    }
    if !resume.is_empty() {
        cmd.args(["--resume", resume]);
    }
    if cwd.is_dir() {
        cmd.arg("--in").arg(cwd).current_dir(cwd);
    }
    clean_env(&mut cmd);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(prompt.as_bytes());
    }
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(TURN_TIMEOUT_SECS)) {
        Ok(Ok(out)) => {
            let (text, mut sid) = parse_output(&String::from_utf8_lossy(&out.stdout));
            if sid.is_empty() {
                sid = parse_output(&String::from_utf8_lossy(&out.stderr)).1;
            }
            if text.starts_with("Hermes couldn't start") || text.starts_with("Error:") {
                Err(text)
            } else if text.is_empty() {
                let e = String::from_utf8_lossy(&out.stderr);
                Err(format!("no reply (exit {:?}): {}", out.status.code(), e.chars().rev().take(400).collect::<String>().chars().rev().collect::<String>()))
            } else {
                Ok((text, sid))
            }
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => {
            let _ = Command::new("kill").arg(pid.to_string()).status();
            Err(format!("timed out after {TURN_TIMEOUT_SECS}s"))
        }
    }
}

// ═══════════════════════════════ turns ═══════════════════════════════

fn inbox_dir(ws: &str, name: &str) -> PathBuf {
    ws_dir(ws).join("inbox").join(safe(name))
}

/// New inbox files since `since` (unix s), previewed.
fn new_inbox(ws: &str, name: &str, since: u64) -> String {
    let mut out = String::new();
    for e in fs::read_dir(inbox_dir(ws, name)).into_iter().flatten().flatten() {
        let m = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        if m >= since {
            let body: String = fs::read_to_string(e.path()).unwrap_or_default().chars().take(INBOX_PREVIEW_CHARS).collect();
            out.push_str(&format!("--- {} ---\n{}\n", e.path().display(), body));
        }
    }
    out
}

/// Last few lines exchanged in the room (all panes), oldest first.
fn room(ws: &str, m: &Json) -> String {
    let mut all: Vec<Json> = agents(m).iter().flat_map(|a| read_log(ws, str_of(a, "name"))).filter(|e| matches!(str_of(e, "kind"), "out" | "in")).collect();
    all.sort_by(|a, b| num_of(a, "ts", 0.0).total_cmp(&num_of(b, "ts", 0.0)));
    all.dedup_by(|a, b| str_of(a, "text") == str_of(b, "text"));
    let skip = all.len().saturating_sub(ROOM_LINES);
    all[skip..].iter().map(|e| format!("{}: {}", str_of(e, "from"), str_of(e, "text").replace('\n', " "))).collect::<Vec<_>>().join("\n")
}

fn playbook_text(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    crate::playbooks::render_req(&Json::obj(vec![("name", s(name))])).ok().map(|j| str_of(&j, "text").to_string()).unwrap_or_default()
}

fn build_prompt(ws: &str, m: &Json, a: &Json, from: &str, input: &str) -> String {
    let me = str_of(a, "name");
    let others: Vec<String> = agents(m).iter().map(|x| str_of(x, "name").to_string()).filter(|n| n != me).collect();
    let mut p = String::new();
    p.push_str(&format!("You are {me}, one Hermes agent terminal in the Zorganic workspace \"{}\".\n", str_of(m, "title")));
    if !str_of(a, "role").is_empty() {
        p.push_str(&format!("Role: {}\n", str_of(a, "role")));
    }
    if !others.is_empty() {
        p.push_str(&format!(
            "Other agents: {}. To message one, write a line `@Name: message` (it is delivered as their next input). You may also write files into their inbox folder: {}/<Name>/.\n",
            others.join(", "),
            ws_dir(ws).join("inbox").display()
        ));
    }
    p.push_str(&format!("Your inbox: {}. Owner's rules: no pushing, no destructive deletes, keep originals, commit only on request.\n", inbox_dir(ws, me).display()));
    if str_of(a, "session_id").is_empty() {
        let pb = playbook_text(str_of(a, "playbook"));
        if !pb.is_empty() {
            p.push_str(&format!("\nPlaybook:\n{pb}\n"));
        }
    }
    let inbox = new_inbox(ws, me, num_of(a, "last_turn", 0.0) as u64);
    if !inbox.is_empty() {
        p.push_str(&format!("\nNew inbox files:\n{inbox}"));
    }
    let r = room(ws, m);
    if !r.is_empty() && others.len() > 0 {
        p.push_str(&format!("\nRecent room:\n{r}\n"));
    }
    p.push_str(&format!("\nInput from {from}:\n{input}\n"));
    p
}

fn key(ws: &str, name: &str) -> String {
    format!("{}/{}", safe(ws), name.to_ascii_lowercase())
}

fn stopped(ws: &str) -> bool {
    ws_dir(ws).join("STOP").exists()
}

/// Queue a turn; start a worker for that agent if idle.
fn enqueue(ws: &str, name: &str, from: &str, text: &str) {
    let k = key(ws, name);
    let start = {
        let mut g = rt().lock().unwrap_or_else(|e| e.into_inner());
        g.queue.entry(k.clone()).or_default().push_back((from.to_string(), text.to_string()));
        if g.busy.contains_key(&k) { false } else { g.busy.insert(k.clone(), now()); true }
    };
    if start {
        let (ws, name) = (ws.to_string(), name.to_string());
        std::thread::spawn(move || worker(&ws, &name));
    }
}

fn worker(ws: &str, name: &str) {
    let k = key(ws, name);
    loop {
        let job = {
            let mut g = rt().lock().unwrap_or_else(|e| e.into_inner());
            match g.queue.get_mut(&k).and_then(VecDeque::pop_front) {
                Some(j) => {
                    g.busy.insert(k.clone(), now());
                    Some(j)
                }
                None => {
                    g.busy.remove(&k);
                    None
                }
            }
        };
        let Some((from, text)) = job else { return };
        run_turn(ws, name, &from, &text);
    }
}

fn run_turn(ws: &str, name: &str, from: &str, input: &str) {
    let Some(m) = meta(ws) else { return };
    let Some(a) = agent(&m, name).cloned() else { return };
    let prompt = build_prompt(ws, &m, &a, from, input);
    let compress_on = a.get("compress").and_then(Json::as_bool).unwrap_or(false);
    let sent = if compress_on { compress_context(&prompt) } else { prompt.clone() };
    let mut e_in = entry("in", from, name, input);
    set(&mut e_in, "tok_before", Json::Num(tokens(&prompt) as f64));
    set(&mut e_in, "tok_after", Json::Num(tokens(&sent) as f64));
    set(&mut e_in, "prompt", s(&sent));
    set(&mut e_in, "compressed", Json::Bool(compress_on));
    append_log(ws, name, e_in);
    let cwd = PathBuf::from(str_of(&a, "cwd"));
    let started = now();
    let res = hermes_turn(&sent, &cwd, str_of(&a, "provider"), str_of(&a, "model"), num_of(&a, "max_turns", DEFAULT_MAX_TURNS as f64) as u32, str_of(&a, "session_id"));
    let secs = now().saturating_sub(started);
    match res {
        Err(e) => {
            let mut x = entry("err", name, from, &e);
            set(&mut x, "secs", Json::Num(secs as f64));
            append_log(ws, name, x);
        }
        Ok((reply, sid)) => {
            let mut x = entry("out", name, from, &reply);
            set(&mut x, "secs", Json::Num(secs as f64));
            append_log(ws, name, x);
            update_agent(ws, name, |a| {
                if !sid.is_empty() {
                    set(a, "session_id", s(&sid));
                }
                set(a, "last_turn", Json::Num(started as f64));
                set(a, "turns", Json::Num(num_of(a, "turns", 0.0) + 1.0));
            });
            route_mentions(ws, name, &reply);
        }
    }
}

/// Deliver `@Name:` lines: log in both panes, drop into inbox, run if Auto has budget.
fn route_mentions(ws: &str, me: &str, reply: &str) {
    let Some(m) = meta(ws) else { return };
    let names: Vec<String> = agents(&m).iter().map(|a| str_of(a, "name").to_string()).collect();
    for (to, msg) in mentions(reply, &names, me) {
        let e = entry("msg", me, &to, &msg);
        append_log(ws, me, e.clone());
        append_log(ws, &to, e);
        let d = inbox_dir(ws, &to);
        let _ = fs::create_dir_all(&d);
        let _ = fs::write(d.join(format!("{}-from-{}.md", now(), safe(me))), &msg);
        let auto = m.get("auto").and_then(Json::as_bool).unwrap_or(false);
        let mut go = false;
        if auto && !stopped(ws) {
            update(ws, |m| {
                let used = num_of(m, "used", 0.0);
                if used < num_of(m, "budget", DEFAULT_BUDGET as f64) {
                    set(m, "used", Json::Num(used + 1.0));
                    go = true;
                }
            });
        }
        if go {
            enqueue(ws, &to, me, &msg);
        } else {
            update_agent(ws, &to, |a| {
                let mut p = match a.get("pending") { Some(Json::Arr(p)) => p.clone(), _ => vec![] };
                p.push(Json::obj(vec![("from", s(me)), ("text", s(&msg))]));
                set(a, "pending", Json::Arr(p));
            });
        }
    }
}

// ═══════════════════════════════ API ═══════════════════════════════

fn new_agent(i: usize, spec: Option<&Json>, default_cwd: &str) -> Json {
    let g = |k: &str| spec.map(|j| str_of(j, k).to_string()).unwrap_or_default();
    let or = |v: String, d: &str| if v.trim().is_empty() { d.to_string() } else { v.trim().to_string() };
    let name: String = or(g("name"), AGENT_NAMES[i % MAX_AGENTS]).chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    Json::obj(vec![
        ("name", s(&name)),
        ("color", s(&or(g("color"), AGENT_COLORS[i % MAX_AGENTS]))),
        ("provider", s(&g("provider"))),
        ("model", s(&g("model"))),
        ("cwd", s(&or(g("cwd"), default_cwd))),
        ("role", s(&g("role"))),
        ("playbook", s(&g("playbook"))),
        ("max_turns", Json::Num(spec.map(|j| num_of(j, "max_turns", DEFAULT_MAX_TURNS as f64)).unwrap_or(DEFAULT_MAX_TURNS as f64))),
        ("compress", Json::Bool(spec.and_then(|j| j.get("compress")).and_then(Json::as_bool).unwrap_or(false))),
        ("session_id", s("")),
        ("turns", Json::Num(0.0)),
        ("pending", Json::Arr(vec![])),
    ])
}

fn create(body: &Json) -> Result<Json, String> {
    let path = str_of(body, "path");
    let cwd = if path.is_empty() { std::env::var("HOME").unwrap_or_default() } else { path.to_string() };
    if !Path::new(&cwd).is_dir() {
        return Err(format!("not a folder: {cwd}"));
    }
    let specs: Vec<Json> = match body.get("agents") { Some(Json::Arr(a)) => a.clone(), _ => vec![] };
    let n = (num_of(body, "count", specs.len().max(1) as f64) as usize).clamp(1, MAX_AGENTS);
    let mut list: Vec<Json> = (0..n).map(|i| new_agent(i, specs.get(i), &cwd)).collect();
    // unique names
    let mut seen = std::collections::BTreeSet::new();
    for (i, a) in list.iter_mut().enumerate() {
        if !seen.insert(str_of(a, "name").to_ascii_lowercase()) {
            set(a, "name", s(&format!("{}{}", AGENT_NAMES[i % MAX_AGENTS], i + 1)));
        }
    }
    let id = format!("t{}", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let title = if str_of(body, "title").is_empty() { Path::new(&cwd).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or("terminal".into()) } else { str_of(body, "title").to_string() };
    let m = Json::obj(vec![
        ("id", s(&id)),
        ("title", s(&title)),
        ("path", s(&cwd)),
        ("created", Json::Num(now() as f64)),
        ("auto", Json::Bool(false)),
        ("budget", Json::Num(DEFAULT_BUDGET as f64)),
        ("used", Json::Num(0.0)),
        ("agents", Json::Arr(list.clone())),
    ]);
    for a in &list {
        let _ = fs::create_dir_all(inbox_dir(&id, str_of(a, "name")));
    }
    write_json(&ws_dir(&id).join("ws.json"), &m);
    let opener = str_of(body, "opener");
    if !opener.trim().is_empty() {
        enqueue(&id, str_of(&list[0], "name"), "owner", opener);
    }
    Ok(m)
}

fn list() -> Json {
    let mut v: Vec<Json> = fs::read_dir(root())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_json(&e.path().join("ws.json")))
        .filter(|m| !m.get("archived").and_then(Json::as_bool).unwrap_or(false))
        .map(|m| Json::obj(vec![("id", s(str_of(&m, "id"))), ("title", s(str_of(&m, "title"))), ("path", s(str_of(&m, "path"))), ("created", Json::Num(num_of(&m, "created", 0.0))), ("agents", Json::Num(agents(&m).len() as f64))]))
        .collect();
    v.sort_by(|a, b| num_of(b, "created", 0.0).total_cmp(&num_of(a, "created", 0.0)));
    Json::Arr(v)
}

fn get(ws: &str) -> Option<Json> {
    let mut m = meta(ws)?;
    let busy = rt().lock().map(|g| g.busy.clone()).unwrap_or_default();
    let queued = rt().lock().map(|g| g.queue.iter().map(|(k, q)| (k.clone(), q.len())).collect::<BTreeMap<_, _>>()).unwrap_or_default();
    let list: Vec<Json> = agents(&m)
        .into_iter()
        .map(|mut a| {
            let name = str_of(&a, "name").to_string();
            let k = key(ws, &name);
            set(&mut a, "busy_since", busy.get(&k).map(|t| Json::Num(*t as f64)).unwrap_or(Json::Null));
            set(&mut a, "queued", Json::Num(*queued.get(&k).unwrap_or(&0) as f64));
            set(&mut a, "inbox", s(&inbox_dir(ws, &name).display().to_string()));
            set(&mut a, "log", Json::Arr(read_log(ws, &name)));
            a
        })
        .collect();
    set(&mut m, "agents", Json::Arr(list));
    set(&mut m, "stopped", Json::Bool(stopped(ws)));
    set(&mut m, "now", Json::Num(now() as f64));
    Some(m)
}

fn say(body: &Json) -> Result<Json, String> {
    let (ws, name) = (str_of(body, "ws"), str_of(body, "agent"));
    let m = meta(ws).ok_or("unknown workspace")?;
    agent(&m, name).ok_or("unknown agent")?;
    let mut text = str_of(body, "text").to_string();
    if text.trim().is_empty() {
        // empty input = run pending messages
        let a = agent(&m, name).cloned().unwrap_or(Json::Null);
        let p = match a.get("pending") { Some(Json::Arr(p)) => p.clone(), _ => vec![] };
        if p.is_empty() {
            return Err("nothing to send".into());
        }
        text = p.iter().map(|x| format!("From {}: {}", str_of(x, "from"), str_of(x, "text"))).collect::<Vec<_>>().join("\n");
        update_agent(ws, name, |a| set(a, "pending", Json::Arr(vec![])));
        enqueue(ws, name, "inbox", &text);
        return Ok(Json::Bool(true));
    }
    let _ = fs::remove_file(ws_dir(ws).join("STOP"));
    enqueue(ws, name, "owner", &text);
    Ok(Json::Bool(true))
}

const AGENT_FIELDS: [&str; 7] = ["role", "playbook", "provider", "model", "cwd", "color", "name"];

fn edit_agent(body: &Json) -> Result<Json, String> {
    let (ws, name) = (str_of(body, "ws"), str_of(body, "agent"));
    let m = meta(ws).ok_or("unknown workspace")?;
    agent(&m, name).ok_or("unknown agent")?;
    if let Some(n) = body.get("name").and_then(Json::as_str) {
        if !n.eq_ignore_ascii_case(name) && agent(&m, n).is_some() {
            return Err("name taken".into());
        }
    }
    update_agent(ws, name, |a| {
        for f in AGENT_FIELDS {
            if let Some(v) = body.get(f).and_then(Json::as_str) {
                set(a, f, s(v));
            }
        }
        if let Some(v) = body.get("max_turns").and_then(Json::as_f64) {
            set(a, "max_turns", Json::Num(v.clamp(1.0, 200.0)));
        }
        if let Some(v) = body.get("compress").and_then(Json::as_bool) {
            set(a, "compress", Json::Bool(v));
        }
        if body.get("reset_session").and_then(Json::as_bool) == Some(true) {
            set(a, "session_id", s(""));
        }
    });
    if let Some(n) = body.get("name").and_then(Json::as_str) {
        if n != name {
            let _ = fs::rename(log_path(ws, name), log_path(ws, n));
            let _ = fs::rename(inbox_dir(ws, name), inbox_dir(ws, n));
        }
    }
    meta(ws).ok_or("gone".into())
}

fn add_agent(body: &Json) -> Result<Json, String> {
    let ws = str_of(body, "ws");
    let m = meta(ws).ok_or("unknown workspace")?;
    let mut list = agents(&m);
    if list.len() >= MAX_AGENTS {
        return Err(format!("at most {MAX_AGENTS} agents"));
    }
    let free = (0..MAX_AGENTS).find(|i| agent(&m, AGENT_NAMES[*i]).is_none()).unwrap_or(0);
    let a = new_agent(free, None, str_of(&m, "path"));
    let _ = fs::create_dir_all(inbox_dir(ws, str_of(&a, "name")));
    list.push(a);
    update(ws, |m| set(m, "agents", Json::Arr(list))).ok_or("gone".into())
}

fn remove_agent(body: &Json) -> Result<Json, String> {
    let (ws, name) = (str_of(body, "ws"), str_of(body, "agent"));
    let m = meta(ws).ok_or("unknown workspace")?;
    let list: Vec<Json> = agents(&m).into_iter().filter(|a| !str_of(a, "name").eq_ignore_ascii_case(name)).collect();
    if list.is_empty() {
        return Err("keep at least one agent".into());
    }
    update(ws, |m| set(m, "agents", Json::Arr(list))).ok_or("gone".into())
}

fn auto(body: &Json) -> Result<Json, String> {
    let ws = str_of(body, "ws");
    update(ws, |m| {
        if let Some(v) = body.get("auto").and_then(Json::as_bool) {
            set(m, "auto", Json::Bool(v));
            if v {
                set(m, "used", Json::Num(0.0));
            }
        }
        if let Some(v) = body.get("budget").and_then(Json::as_f64) {
            set(m, "budget", Json::Num(v.clamp(1.0, 100.0)));
        }
    })
    .map(|_| {
        if body.get("auto").and_then(Json::as_bool) == Some(true) {
            let _ = fs::remove_file(ws_dir(ws).join("STOP"));
        }
        Json::Bool(true)
    })
    .ok_or("unknown workspace".into())
}

fn stop(ws: &str) -> Result<Json, String> {
    meta(ws).ok_or("unknown workspace")?;
    let _ = fs::write(ws_dir(ws).join("STOP"), "stop");
    if let Ok(mut g) = rt().lock() {
        let pre = format!("{}/", safe(ws));
        for (k, q) in g.queue.iter_mut() {
            if k.starts_with(&pre) {
                q.clear();
            }
        }
    }
    update(ws, |m| set(m, "auto", Json::Bool(false)));
    Ok(Json::Bool(true))
}

fn compress_req(body: &Json) -> Json {
    let t = str_of(body, "text");
    let c = compress(t);
    Json::obj(vec![("compressed", s(&c)), ("decompressed", s(&decompress(&c))), ("before", Json::Num(tokens(t) as f64)), ("after", Json::Num(tokens(&c) as f64))])
}

/// `/api/term/...` router → (status, json text)
pub fn route(method: &str, path: &str, param: &dyn Fn(&str) -> Option<String>, body: &Json) -> (u16, String) {
    let ok = |j: Json| (200, j.to_pretty());
    let res = |r: Result<Json, String>| match r {
        Ok(j) => (200, j.to_pretty()),
        Err(e) => (400, Json::obj(vec![("error", s(&e))]).to_pretty()),
    };
    match (method, path) {
        ("GET", "/api/term/workspaces") => ok(list()),
        ("POST", "/api/term/workspaces") => res(create(body)),
        ("GET", "/api/term/ws") => match get(&param("id").unwrap_or_default()) {
            Some(j) => ok(j),
            None => (404, Json::obj(vec![("error", s("unknown workspace"))]).to_pretty()),
        },
        ("POST", "/api/term/say") => res(say(body)),
        ("POST", "/api/term/agent") => res(edit_agent(body)),
        ("POST", "/api/term/agent/add") => res(add_agent(body)),
        ("POST", "/api/term/agent/remove") => res(remove_agent(body)),
        ("POST", "/api/term/auto") => res(auto(body)),
        ("POST", "/api/term/stop") => res(stop(str_of(body, "ws"))),
        ("POST", "/api/term/archive") => res(update(str_of(body, "ws"), |m| set(m, "archived", Json::Bool(true))).map(|_| Json::Bool(true)).ok_or("unknown workspace".into())),
        ("POST", "/api/term/compress") => ok(compress_req(body)),
        ("POST", "/api/term/decompress") => ok(Json::obj(vec![("text", s(&decompress(str_of(body, "text"))))])),
        _ => (404, Json::obj(vec![("error", s("not found"))]).to_pretty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_round_trip() {
        let t = "Please make sure the agent writes a message about the function, because it should work without help, for example in order to ship.";
        let a = abbreviate(&t.to_lowercase());
        assert!(a.chars().count() < t.chars().count());
        assert_eq!(expand(&a), t.to_lowercase());
    }

    #[test]
    fn abbreviate_skips_marked_text() {
        let t = "already ⟦pl⟧ marked message";
        assert_eq!(abbreviate(t), t);
        assert_eq!(expand(&abbreviate(t)), "already please marked message");
    }

    #[test]
    fn compress_then_decompress_is_readable() {
        let t = "# Title\n\n\n**please**   send the   message about the agent\nsame line that is long enough\nsame line that is long enough\n- item about it\nok\nok";
        let c = compress(t);
        assert!(tokens(&c) < tokens(t)); // legend only used when it pays off
        assert_eq!(decompress(&c), "Title\n\nplease send the message about the agent\nsame line that is long enough\nitem about it\nok\nok");
    }

    #[test]
    fn input_survives_compression() {
        let p = "Inbox:\nsay pong\n\nInput from Ada:\nsay pong\n";
        assert!(compress_context(p).ends_with("\nInput from Ada:\nsay pong\n"));
    }

    #[test]
    fn history_truncates_old_lines() {
        let t: String = (0..50).map(|i| format!("line {i} with some extra words here\n")).collect();
        let out = truncate_history(&t, 5, 2);
        assert!(out.starts_with("[earlier, summarised: line 0 |"));
        assert!(out.ends_with("line 49 with some extra words here"));
    }

    #[test]
    fn mentions_route_to_known_agents() {
        let names = vec!["Ada".to_string(), "Bram".to_string()];
        let m = mentions("hi\n@bram: check the file\n@Zed: nope\n@Ada: self", &names, "Ada");
        assert_eq!(m, vec![("Bram".to_string(), "check the file".to_string())]);
    }

    #[test]
    fn parses_session_footer() {
        let (t, sid) = parse_output("hello\r\nworld\n\nsession_id: 20261215_abc\n");
        assert_eq!(t, "hello\nworld");
        assert_eq!(sid, "20261215_abc");
    }
}
