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

/// Owner input: only whitespace and duplicate lines are squeezed before the input; the input is verbatim.
pub fn compress_light(prompt: &str) -> String {
    match prompt.rfind(INPUT_MARK) {
        Some(i) => format!("{}{}", dedupe_lines(&collapse_ws(&prompt[..i])), &prompt[i..]),
        None => prompt.to_string(),
    }
}

/// Where the room history starts: the only part of the context that may be summarised.
const ROOM_MARK: &str = "\nRecent room:\n";

/// Automatic turns. Role, rules, goal and inbox keep every word (only spacing and
/// duplicate lines go); the room history is summarised; the machine-written input is
/// squeezed without touching commands, code blocks or numbering.
pub fn compress_auto(prompt: &str) -> String {
    let (ctx, input) = match prompt.rfind(INPUT_MARK) { Some(i) => (&prompt[..i], &prompt[i..]), None => (prompt, "") };
    let (head, room) = match ctx.find(ROOM_MARK) { Some(i) => (&ctx[..i], &ctx[i..]), None => (ctx, "") };
    let mut out = squeeze_md(head);
    if !room.is_empty() {
        out.push('\n');
        out.push_str(&truncate_history(&dedupe_lines(&collapse_ws(&strip_md(room))), KEEP_RECENT_LINES / 4, SUMMARY_WORDS));
    }
    format!("{out}\n{}\n", squeeze_md(input))
}

/// Drop bold markers, trailing spaces and blank runs; fenced blocks stay byte for byte.
pub fn squeeze_md(text: &str) -> String {
    let (mut out, mut fenced): (Vec<String>, bool) = (Vec::new(), false);
    for l in text.lines() {
        if l.trim_start().starts_with("```") { fenced = !fenced; out.push(l.to_string()); continue; }
        if fenced { out.push(l.to_string()); continue; }
        let t = l.trim_end();
        if t.is_empty() { continue; }
        // `**` can also be a glob or a power inside inline code: leave such lines alone
        out.push(if t.contains('`') { t.to_string() } else { t.replace("**", "") });
    }
    out.join("\n")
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
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim_start().starts_with("session_id:")).collect();
    // Hermes prints previews of its edits as `│` blocks: they are not part of the answer.
    let boxed = |l: &str| l.trim_start().starts_with('│');
    let (mut keep, mut i): (Vec<&str>, usize) = (Vec::new(), 0);
    while i < lines.len() {
        let n = lines[i..].iter().take_while(|l| boxed(l) == boxed(lines[i])).count();
        if !(boxed(lines[i]) && lines[i..i + n].iter().any(|l| l.contains("@@ -"))) { keep.extend(&lines[i..i + n]); }
        i += n;
    }
    let text = keep.join("\n").trim().to_string();
    (if text.is_empty() { lines.join("\n").trim().to_string() } else { text }, sid)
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
    // Own process group, so a timeout also ends what Hermes started.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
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
            let target = if cfg!(unix) { format!("-{pid}") } else { pid.to_string() };
            let _ = Command::new("kill").args(["-TERM", "--", &target]).status();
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

fn rules(m: &Json) -> &'static str {
    if m.get("push").and_then(Json::as_bool) == Some(true) {
        "Owner's rules: no destructive deletes, keep originals. After each finished step, check the diff for keys, tokens and private data, commit with a clear message and `git push` to the project's own GitHub remote (never force-push; if the check finds something, do not push and say so)."
    } else {
        "Owner's rules: no pushing, no destructive deletes, keep originals, commit only on request."
    }
}

/// What a session must have been told: when this changes, it is told again.
fn identity(m: &Json, a: &Json) -> String {
    crate::crypto::hex(&crate::crypto::sha256(format!("{}\n{}\n{}", str_of(a, "role"), str_of(m, "goal"), rules(m)).as_bytes()))[..16].to_string()
}

fn build_prompt(ws: &str, m: &Json, a: &Json, from: &str, input: &str) -> String {
    let me = str_of(a, "name");
    let inbox = new_inbox(ws, me, num_of(a, "last_turn", 0.0) as u64);
    let inbox = if inbox.is_empty() { String::new() } else { format!("\nNew inbox files:\n{inbox}") };
    // A resumed session already holds role, goal and playbook: send only what is new.
    if !str_of(a, "session_id").is_empty() && str_of(a, "told") == identity(m, a) {
        return format!("{me}, continue with the same role and goal. {}\n{inbox}\nInput from {from}:\n{input}\n", rules(m));
    }
    let others: Vec<String> = agents(m).iter().map(|x| str_of(x, "name").to_string()).filter(|n| n != me).collect();
    let mut p = format!("You are {me}, one Hermes agent terminal in the Zorganic workspace \"{}\".\n", str_of(m, "title"));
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
    p.push_str(&format!("Your inbox: {}. {}\n", inbox_dir(ws, me).display(), rules(m)));
    // A dispatch sends the goal as its first input: do not pay for the same text twice.
    if !str_of(m, "goal").is_empty() && str_of(m, "goal").trim() != input.trim() {
        p.push_str(&format!("Goal of this workspace: {}\nIdeas from the owner arrive as new inputs while you work; fold them into the plan.\n", str_of(m, "goal")));
    }
    if str_of(a, "session_id").is_empty() {
        let pb = playbook_text(str_of(a, "playbook"));
        if !pb.is_empty() {
            p.push_str(&format!("\nPlaybook:\n{pb}\n"));
        }
    }
    p.push_str(&inbox);
    let r = room(ws, m);
    if !r.is_empty() && !others.is_empty() {
        p.push_str(&format!("{ROOM_MARK}{r}\n"));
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

/// Sender name of machine-written inputs (playbooks, default goals, continue prompts).
const AUTO_FROM: &str = "zorganic";
/// Input of an automatic turn when nothing else is waiting.
const CONTINUE: &str = "Keep going: open docs/agent-plan.md, tick what you finished, add what you discovered, and do the next unchecked item now (make real changes, run and verify them). End with STATUS: continue while items are open, and with STATUS: done only when none is.";
/// Automatic turns before a fresh session starts: the plan file carries the state, the history is not paid for again.
const SESSION_TURNS: f64 = 4.0;
/// Automatic turns without any change to the plan or the repo before a run counts as stuck.
const STUCK_TURNS: f64 = 2.0;
const RETRY_AFTER_S: u64 = 60;

/// Does the reply end with `STATUS: done`?
pub fn says_done(reply: &str) -> bool {
    reply.lines().rev().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim().trim_end_matches(['*', '`', '.', ' ']).ends_with("STATUS: done"))
}

/// Checklist of docs/agent-plan.md: open items, and how many are ticked. `- [!]` (blocked) is neither.
#[derive(Debug, Default, PartialEq)]
pub struct PlanFile { pub open: Vec<String>, pub ticked: usize }

pub fn parse_plan(text: &str) -> PlanFile {
    let (mut p, mut fenced) = (PlanFile::default(), false);
    for l in text.lines().map(str::trim) {
        if l.starts_with("```") { fenced = !fenced; }
        if fenced { continue; }
        let body = l.strip_prefix(['-', '*', '+']).or_else(|| l.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(['.', ')']).filter(|_| l.starts_with(|c: char| c.is_ascii_digit())));
        let Some(b) = body.map(str::trim_start) else { continue };
        if let Some(x) = b.strip_prefix("[ ]") { p.open.push(x.trim().chars().take(120).collect()); }
        else if b.starts_with("[x]") || b.starts_with("[X]") { p.ticked += 1; }
    }
    p
}
fn plan_file(cwd: &Path) -> PlanFile { parse_plan(&fs::read_to_string(cwd.join("docs/agent-plan.md")).unwrap_or_default()) }

/// Fingerprint of the work: plan text plus git state. None outside a git repo.
fn work_mark(cwd: &Path) -> Option<String> {
    let git = |args: &[&str]| Command::new("git").arg("-C").arg(cwd).args(["-c", "core.fsmonitor=false"]).args(args).env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| o.stdout);
    let mut all = git(&["status", "--porcelain"])?;
    all.extend(git(&["rev-parse", "HEAD"]).unwrap_or_default());
    all.extend(git(&["diff", "--numstat"]).unwrap_or_default());
    all.extend(fs::read(cwd.join("docs/agent-plan.md")).unwrap_or_default());
    Some(crate::crypto::hex(&crate::crypto::sha256(&all)))
}

/// Judge a successful turn of a keep-going run (pure): sets done/done_why, or `ask` for the next turn.
fn judge(m: &mut Json, plan: &PlanFile, claimed: bool, mark: Option<String>, auto_turn: bool) {
    set(m, "plan_open", Json::Num(plan.open.len() as f64));
    set(m, "plan_done", Json::Num(plan.ticked as f64));
    set(m, "fails", Json::Num(0.0));
    set(m, "ask", s(""));
    let finish = |m: &mut Json, why: &str| { set(m, "done", Json::Bool(true)); set(m, "done_why", s(why)); };
    if claimed && plan.open.is_empty() {
        if plan.ticked > 0 { return finish(m, "plan complete"); }
        // No checklist at all: ask for one once, then believe the agent.
        if m.get("asked_plan").and_then(Json::as_bool) == Some(true) { return finish(m, "no plan"); }
        set(m, "asked_plan", Json::Bool(true));
        set(m, "ask", s("You said done, but docs/agent-plan.md has no checklist. Write it with `- [x]` for what you did and `- [ ]` for what this goal still needs, then do the open items."));
    } else if claimed {
        let first = plan.open.iter().take(5).map(|x| format!("- {x}")).collect::<Vec<_>>().join("\n");
        set(m, "ask", s(&format!("You said done, but {} items in docs/agent-plan.md are still open:\n{first}\nDo the next one now. If one cannot be done, mark it `- [!] blocked: reason`.", plan.open.len())));
    }
    let Some(mark) = mark else { return };
    let same = if auto_turn && str_of(m, "mark") == mark { num_of(m, "same", 0.0) + 1.0 } else { 0.0 };
    set(m, "same", Json::Num(same));
    set(m, "mark", s(&mark));
    if same >= STUCK_TURNS { finish(m, "stuck"); }
}

// ── automatic turns per project and day: <data>/turns.json {day, n: {path: count}} ──
static TURNS: Mutex<()> = Mutex::new(());
fn turns_file() -> PathBuf { root().parent().map(|p| p.join("turns.json")).unwrap_or_else(|| root().join("turns.json")) }
fn today() -> String { let l = crate::clock::local(now()); format!("{:04}-{:02}-{:02}", l.year, l.month, l.day) }
pub fn auto_turns_today() -> BTreeMap<String, u32> {
    let Some(j) = read_json(&turns_file()).filter(|j| str_of(j, "day") == today()) else { return BTreeMap::new() };
    match j.get("n") { Some(Json::Obj(kv)) => kv.iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.0) as u32)).collect(), _ => BTreeMap::new() }
}
fn count_auto_turn(path: &str) {
    let _g = TURNS.lock();
    let mut n = auto_turns_today();
    *n.entry(path.to_string()).or_default() += 1;
    write_json(&turns_file(), &Json::obj(vec![("day", s(&today())), ("n", Json::Obj(n.into_iter().map(|(k, v)| (k, Json::Num(v as f64))).collect()))]));
}

// ── what the dispatcher needs to know about runs ──
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome { Done, Unfinished, Stopped }

fn flag(m: &Json, k: &str) -> bool { m.get(k).and_then(Json::as_bool) == Some(true) }
fn all_meta() -> Vec<Json> { fs::read_dir(root()).into_iter().flatten().flatten().filter_map(|e| read_json(&e.path().join("ws.json"))).collect() }
fn is_busy(ws: &str) -> bool { let pre = format!("{}/", safe(ws)); rt().lock().map(|g| g.busy.keys().any(|k| k.starts_with(&pre))).unwrap_or(false) }

/// How a run ended (pure). None = it still has work and turns left.
fn outcome(m: &Json, stopped: bool) -> Option<Outcome> {
    if stopped || flag(m, "archived") { Some(Outcome::Stopped) }
    else if flag(m, "done") { Some(if str_of(m, "done_why") == "stuck" { Outcome::Unfinished } else { Outcome::Done }) }
    else if num_of(m, "keep", 0.0) < 1.0 { Some(Outcome::Unfinished) }
    else { None }
}

/// Routine runs that ended since the last call, each reported once.
pub fn settled() -> Vec<(String, Outcome)> {
    let mut out = Vec::new();
    for m in all_meta().into_iter().filter(|m| !str_of(m, "rid").is_empty() && !flag(m, "settled")) {
        let ws = str_of(&m, "id");
        if is_busy(ws) { continue; }
        if let Some(o) = outcome(&m, stopped(ws)) {
            update(ws, |m| set(m, "settled", Json::Bool(true)));
            out.push((str_of(&m, "rid").to_string(), o));
        }
    }
    out
}

/// Routine ids whose current run has not been settled yet.
pub fn open_rids() -> Vec<String> {
    all_meta().iter().filter(|m| !flag(m, "settled")).map(|m| str_of(m, "rid").to_string()).filter(|r| !r.is_empty()).collect()
}

/// Unfinished runs nobody works on (restart, daily limit, project locked meanwhile): (workspace, folder).
/// Only runs created with `resume`: older workspaces never start by themselves.
pub fn resumable() -> Vec<(String, String)> {
    let mut v: Vec<Json> = all_meta().into_iter().filter(|m| flag(m, "resume") && outcome(m, stopped(str_of(m, "id"))).is_none() && !is_busy(str_of(m, "id"))).collect();
    v.sort_by(|a, b| num_of(a, "created", 0.0).total_cmp(&num_of(b, "created", 0.0)));
    v.iter().map(|m| (str_of(m, "id").to_string(), str_of(m, "path").to_string())).collect()
}
pub fn resume(ws: &str) {
    let Some(name) = meta(ws).and_then(|m| agents(&m).first().map(|a| str_of(a, "name").to_string())) else { return };
    if let Some((from, text)) = keep_going(ws) { enqueue(ws, &name, &from, &text); }
}

/// One automatic turn, if the workspace allows it. Stops on STOP, on budget 0, or after `STATUS: done`.
fn keep_going(ws: &str) -> Option<(String, String)> {
    let m = meta(ws)?;
    if outcome(&m, stopped(ws)).is_some() { return None; }
    let path = str_of(&m, "path");
    // Locked meanwhile, or today's turns are used: the dispatcher resumes it later.
    if !crate::projmeta::may_agents_edit(path) || !root().parent().is_none_or(|r| crate::game::day_allows(r, path)) { return None; }
    update(ws, |m| set(m, "keep", Json::Num(num_of(m, "keep", 0.0) - 1.0)));
    let ask = str_of(&m, "ask");
    Some((AUTO_FROM.into(), if ask.is_empty() { CONTINUE.into() } else { ask.to_string() }))
}

/// Agents that are in a turn right now, for the main page clock.
pub struct Running {
    pub ws: String,
    pub name: String,
    pub path: String,
    pub goal: String,
    pub color: String,
    pub started: u64,
    pub since: u64,
    pub queued: usize,
    pub keep: u32,
    pub turns: u32,
    pub plan_open: u32,
    pub plan_done: u32,
}

/// Every dispatched workspace agent that is busy or still has turns left.
pub fn running() -> Vec<Running> {
    let (busy, queue) = rt().lock().map(|g| (g.busy.clone(), g.queue.iter().map(|(k, q)| (k.clone(), q.len())).collect::<BTreeMap<_, _>>())).unwrap_or_default();
    let mut out = Vec::new();
    for e in fs::read_dir(root()).into_iter().flatten().flatten() {
        let Some(m) = read_json(&e.path().join("ws.json")) else { continue };
        if m.get("archived").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        let ws = str_of(&m, "id").to_string();
        for a in agents(&m) {
            let name = str_of(&a, "name").to_string();
            let k = key(&ws, &name);
            let Some(since) = busy.get(&k) else { continue };
            out.push(Running {
                path: str_of(&a, "cwd").to_string(),
                goal: str_of(&m, "goal").to_string(),
                color: str_of(&a, "color").to_string(),
                started: num_of(&m, "created", *since as f64) as u64,
                since: *since,
                queued: *queue.get(&k).unwrap_or(&0),
                keep: num_of(&m, "keep", 0.0).max(0.0) as u32,
                turns: num_of(&a, "turns", 0.0) as u32,
                plan_open: num_of(&m, "plan_open", 0.0) as u32,
                plan_done: num_of(&m, "plan_done", 0.0) as u32,
                ws: ws.clone(),
                name,
            });
        }
    }
    out
}

pub fn now_s() -> u64 { now() }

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
                    // Keep going: no idea is waiting, so the agent takes the next step itself.
                    match keep_going(ws) {
                        Some(j) => {
                            g.busy.insert(k.clone(), now());
                            Some(j)
                        }
                        None => {
                            g.busy.remove(&k);
                            None
                        }
                    }
                }
            }
        };
        let Some((from, text)) = job else { return };
        // A run that keeps going gets one more try of the same input after a pause.
        if !run_turn(ws, name, &from, &text) && meta(ws).is_some_and(|m| num_of(&m, "keep_full", 0.0) > 0.0) {
            for _ in 0..RETRY_AFTER_S { if stopped(ws) { break; } std::thread::sleep(Duration::from_secs(1)); }
            if !stopped(ws) && !run_turn(ws, name, &from, &text) { update(ws, |m| set(m, "keep", Json::Num(0.0))); }
        }
    }
}

/// A new idea reopens a finished or failed run with its full keep-going budget.
/// Done when the idea is processed, so a turn that ends meanwhile cannot cancel it.
fn reopen(m: &mut Json) {
    let full = num_of(m, "keep_full", 0.0);
    set(m, "done", Json::Bool(false));
    set(m, "same", Json::Num(0.0));
    if full > 0.0 { set(m, "keep", Json::Num(full)); }
}

/// One Hermes turn. False = it failed.
fn run_turn(ws: &str, name: &str, from: &str, input: &str) -> bool {
    if from == "owner" { update(ws, reopen); }
    let Some(m) = meta(ws) else { return true };
    let Some(mut a) = agent(&m, name).cloned() else { return true };
    let auto_turn = from != "owner";
    if from == AUTO_FROM {
        count_auto_turn(str_of(&m, "path"));
        // The plan file holds the state, so a long run can drop its history now and then.
        if num_of(&a, "in_session", 0.0) >= SESSION_TURNS && num_of(&m, "plan_open", 0.0) > 0.0 { set(&mut a, "session_id", s("")); set(&mut a, "in_session", Json::Num(0.0)); }
    }
    let prompt = build_prompt(ws, &m, &a, from, input);
    // Compression policy: an explicit per-agent setting wins; otherwise automatic
    // turns (continue prompts, routines, agent→agent) are compressed hard and the
    // owner's own words only lightly (context squeezed, their text verbatim).
    let compress_on = a.get("compress").and_then(Json::as_bool).unwrap_or(true);
    let sent = if !compress_on { prompt.clone() } else if auto_turn { compress_auto(&prompt) } else { compress_light(&prompt) };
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
            // Continue in a new session: the old one may be half-written.
            update_agent(ws, name, |a| { if num_of(a, "in_session", 0.0) == 0.0 || e.starts_with("timed out") { set(a, "session_id", s("")); } });
            let mut x = entry("err", name, from, &e);
            set(&mut x, "secs", Json::Num(secs as f64));
            append_log(ws, name, x);
            false
        }
        Ok((reply, sid)) => {
            let mut x = entry("out", name, from, &reply);
            set(&mut x, "secs", Json::Num(secs as f64));
            append_log(ws, name, x);
            let num_after = num_of(&a, "in_session", 0.0) + 1.0;
            update_agent(ws, name, |a| {
                if !sid.is_empty() {
                    set(a, "session_id", s(&sid));
                }
                set(a, "told", s(&identity(&m, a)));
                set(a, "in_session", Json::Num(num_after));
                set(a, "last_turn", Json::Num(started as f64));
                set(a, "turns", Json::Num(num_of(a, "turns", 0.0) + 1.0));
            });
            if num_of(&m, "keep_full", 0.0) > 0.0 {
                let (plan, mark) = (plan_file(&cwd), work_mark(&cwd));
                update(ws, |m| judge(m, &plan, says_done(&reply), mark, auto_turn));
            }
            crate::projmeta::touch(str_of(&m, "path"));
            route_mentions(ws, name, &reply);
            true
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
        ("compress", spec.and_then(|j| j.get("compress")).filter(|v| matches!(v, Json::Bool(_))).cloned().unwrap_or(Json::Null)),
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
    if !path.is_empty() && !crate::projmeta::may_agents_edit(path) {
        return Err("this project is locked: turn its green light on first".into());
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
        ("goal", s(str_of(body, "goal"))),
        ("keep", Json::Num(num_of(body, "keep", 0.0).clamp(0.0, 50.0))),
        ("keep_full", Json::Num(num_of(body, "keep", 0.0).clamp(0.0, 50.0))),
        ("push", Json::Bool(body.get("push").and_then(Json::as_bool).unwrap_or(false))),
        ("rid", s(str_of(body, "rid"))),
        ("resume", Json::Bool(num_of(body, "keep", 0.0) >= 1.0)),
    ]);
    for a in &list {
        let _ = fs::create_dir_all(inbox_dir(&id, str_of(a, "name")));
    }
    write_json(&ws_dir(&id).join("ws.json"), &m);
    let opener = str_of(body, "opener");
    if !opener.trim().is_empty() {
        // "by" is set by the dispatcher: that text is a playbook or default goal, not the owner typing.
        let from = if str_of(body, "by") == "queue" { AUTO_FROM } else { "owner" };
        enqueue(&id, str_of(&list[0], "name"), from, opener);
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
    fn owner_input_is_verbatim_and_auto_is_smaller() {
        let room: String = (0..30).map(|i| format!("Ada: message number {i} about one of the functions that was changed today\n")).collect();
        let ctx = format!("You are Ada.\nOwner's rules: no pushing, no destructive deletes.\n\nRecent room:\n{room}");
        let owner = format!("{ctx}\nInput from owner:\n**Keep   this** exactly\n");
        assert!(compress_light(&owner).ends_with("\nInput from owner:\n**Keep   this** exactly\n"));
        let auto = format!("{ctx}\nInput from zorganic:\nPlease make sure you continue\n");
        assert!(tokens(&compress_auto(&auto)) < tokens(&compress_light(&auto)));
    }

    #[test]
    fn auto_compression_never_touches_rules_or_code() {
        let goal: String = (0..60).map(|i| format!("Goal line {i} with enough words to be summarised\n")).collect();
        let rules = "Owner's rules: no pushing, no destructive deletes, keep originals, commit only on request.";
        let code = "```sh\nfor f in **/*.rs; do\n    wc -l \"$f\"\ndone\n```";
        let c = compress_auto(&format!("You are Ada.\n{rules}\n{goal}\nInput from zorganic:\n1. **Run** this:\n{code}\n2. Then `git log -20 --stat`\n"));
        assert!(c.contains(rules));
        assert!(c.contains("Goal line 0 with enough words to be summarised"));
        assert!(c.contains(code));
        assert!(c.contains("1. Run this:") && c.contains("2. Then `git log -20 --stat`"));
    }

    #[test]
    fn done_only_as_closing_line() {
        assert!(says_done("All good.\nSTATUS: done\n"));
        assert!(says_done("**STATUS: done**"));
        assert!(!says_done("I will write STATUS: done when the plan is empty.\nNext: tests."));
    }

    #[test]
    fn plan_items_are_counted() {
        let p = parse_plan("- [x] a\n- [ ] b\n  * [ ] c\n1. [ ] d\n- [!] blocked: e\n```\n- [ ] in code\n```\n- plain");
        assert_eq!((p.open.len(), p.ticked), (3, 1));
    }

    #[test]
    fn done_is_believed_only_when_the_plan_agrees() {
        let run = || Json::obj(vec![("keep", Json::Num(5.0))]);
        let (open, full, none) = (parse_plan("- [x] a\n- [ ] b"), parse_plan("- [x] a"), parse_plan("just text"));
        let mut m = run();
        judge(&mut m, &open, true, None, true);
        assert!(outcome(&m, false).is_none() && str_of(&m, "ask").contains("- b"));
        judge(&mut m, &full, true, None, true);
        assert_eq!(outcome(&m, false), Some(Outcome::Done));
        let mut m = run();
        judge(&mut m, &none, true, None, true);
        assert!(outcome(&m, false).is_none());
        judge(&mut m, &none, true, None, true);
        assert_eq!(outcome(&m, false), Some(Outcome::Done));
    }

    #[test]
    fn a_run_that_changes_nothing_is_stuck() {
        let mut m = Json::obj(vec![("keep", Json::Num(9.0))]);
        let open = parse_plan("- [ ] b");
        for _ in 0..3 { judge(&mut m, &open, false, Some("same".into()), true); }
        assert_eq!(outcome(&m, false), Some(Outcome::Unfinished));
    }

    #[test]
    fn edit_previews_are_not_part_of_the_reply() {
        let (t, sid) = parse_output("│ a.py\n│ @@ -0,0 +1 @@\n│ +STATUS: done\nAll good.\n│ a │ table │\nsession_id: 42");
        assert_eq!((t.as_str(), sid.as_str()), ("All good.\n│ a │ table │", "42"));
    }

    #[test]
    fn a_changed_role_is_told_again() {
        let m = Json::obj(vec![("title", s("x")), ("goal", s("GOAL")), ("agents", Json::Arr(vec![]))]);
        let mut a = Json::obj(vec![("name", s("Ada")), ("role", s("ROLE1")), ("session_id", s("1"))]);
        let id = identity(&m, &a);
        set(&mut a, "told", s(&id));
        let p = build_prompt("none", &m, &a, "owner", "idea");
        assert!(!p.contains("GOAL") && p.contains("no destructive deletes") && p.ends_with("idea\n"));
        set(&mut a, "role", s("ROLE2"));
        assert!(build_prompt("none", &m, &a, AUTO_FROM, "go").contains("ROLE2"));
    }

    #[test]
    fn an_idea_reopens_a_finished_run() {
        let mut m = Json::obj(vec![("done", Json::Bool(true)), ("keep", Json::Num(0.0)), ("keep_full", Json::Num(6.0))]);
        reopen(&mut m);
        assert_eq!(m.get("done").and_then(Json::as_bool), Some(false));
        assert_eq!(num_of(&m, "keep", 0.0), 6.0);
    }

    #[test]
    fn dispatched_goal_is_sent_once() {
        let m = Json::obj(vec![("title", s("x")), ("goal", s("Do the UNIQUE thing")), ("agents", Json::Arr(vec![]))]);
        let a = Json::obj(vec![("name", s("Ada"))]);
        assert_eq!(build_prompt("none", &m, &a, AUTO_FROM, "Do the UNIQUE thing").matches("UNIQUE").count(), 1);
        assert_eq!(build_prompt("none", &m, &a, "owner", "an idea").matches("UNIQUE").count(), 1);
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
