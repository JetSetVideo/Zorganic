//! Playbooks and the design swarm.
//!
//! **Playbooks** are Markdown files: the backbone of an agent workflow. A
//! playbook is reusable because it is a *template*:
//!
//! ```text
//! ---
//! title: Design review
//! agents: Critic, Designer, Simplifier
//! vars: project=Zorganic, views=control,hub, strict=yes
//! ---
//! Review {{project}}'s {{views}} screens.
//! {{#if strict}}Reject anything below 11 px.{{/if}}
//! {{#unless strict}}Be lenient.{{/unless}}
//! ```
//!
//! `vars` gives defaults; a run overrides them. `{{#if v}}…{{/if}}` keeps the
//! block when `v` is set and not one of `no/false/0/off`. Playbooks live in
//! `hub/playbooks/*.md`; forking copies one under a new name so you can change
//! some sentences and keep the original.
//!
//! **Design swarm**: N agents (default Critic, Designer, Simplifier, Moderator)
//! review real screenshots of Zorganic each round. Round = capture the views
//! with `scripts/zshot.py`, then every member takes a turn (vision on the PNG
//! paths), writing into `shared/` and the transcript. The Moderator closes the
//! round with KEEP / IMPROVE / SIMPLIFY decisions in `shared/DECISIONS.md`.

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ───────────────────────────── settings (top) ─────────────────────────────
const PLAYBOOK_DIR: &str = "playbooks";
const SWARM_DIR: &str = "swarm";
const FALSY: [&str; 5] = ["", "no", "false", "0", "off"];
const MAX_ROUNDS: f64 = 10.0;
const TURN_SECS: u64 = 1200;
const TURN_MAX_TOOL_TURNS: u32 = 30;
const SHOT_WAIT_SECS: &str = "4";
const DEFAULT_VIEWS: &str = "control,hub,files,calendar,duo";

fn root_cell() -> &'static Mutex<PathBuf> {
    static R: OnceLock<Mutex<PathBuf>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(PathBuf::new()))
}

fn root() -> PathBuf {
    root_cell().lock().map(|g| g.clone()).unwrap_or_default()
}

fn set_root(p: PathBuf) {
    if let Ok(mut g) = root_cell().lock() {
        *g = p;
    }
}

fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn str_of<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

// ───────────────────────────── template engine ─────────────────────────────

/// Split `---` front matter from the body. Returns (meta, body).
pub fn split_front(src: &str) -> (BTreeMap<String, String>, String) {
    let mut meta = BTreeMap::new();
    let t = src.replace('\r', "");
    let Some(rest) = t.strip_prefix("---\n") else { return (meta, t) };
    let Some(end) = rest.find("\n---") else { return (meta, t) };
    for line in rest[..end].lines() {
        if let Some((k, v)) = line.split_once(':') {
            meta.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let body = rest[end + 4..].trim_start_matches('\n').to_string();
    (meta, body)
}

/// `vars: a=1, b=x y` → {a: "1", b: "x y"}. Commas inside a value are allowed
/// when the next piece has no `=` (e.g. `views=control,hub`).
pub fn parse_vars(spec: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut last: Option<String> = None;
    for piece in spec.split(',') {
        match piece.split_once('=') {
            Some((k, v)) => {
                let k = k.trim().to_string();
                out.insert(k.clone(), v.trim().to_string());
                last = Some(k);
            }
            None => {
                if let Some(k) = &last {
                    if let Some(v) = out.get_mut(k) {
                        v.push(',');
                        v.push_str(piece.trim());
                    }
                }
            }
        }
    }
    out
}

fn truthy(v: Option<&String>, falsy: &[&str]) -> bool {
    v.is_some_and(|v| !falsy.contains(&v.trim().to_lowercase().as_str()))
}

/// Resolve `{{#if v}}…{{/if}}`, `{{#unless v}}…{{/unless}}` (nesting allowed)
/// then `{{v}}` substitutions. Unknown `{{v}}` stay visible as `{{v}}` so a
/// missing variable is obvious in the rendered order.
pub fn render(body: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = body.to_string();
    for _ in 0..32 {
        let Some(open) = find_block(&out) else { break };
        let (start, kw, name, inner_start) = open;
        let close_tag = format!("{{{{/{kw}}}}}");
        let Some(rel) = out[inner_start..].find(&close_tag) else { break };
        let inner = out[inner_start..inner_start + rel].to_string();
        let keep = truthy(vars.get(&name), &FALSY) == (kw == "if");
        let replacement = if keep { inner } else { String::new() };
        out.replace_range(start..inner_start + rel + close_tag.len(), &replacement);
    }
    for (k, v) in vars {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

/// Innermost-first: the LAST opening tag before the first closing tag.
fn find_block(t: &str) -> Option<(usize, String, String, usize)> {
    let first_close = t.find("{{/")?;
    let head = &t[..first_close];
    let start = head.rfind("{{#")?;
    let tag_end = t[start..].find("}}")? + start;
    let tag = &t[start + 3..tag_end];
    let (kw, name) = tag.split_once(' ')?;
    if kw != "if" && kw != "unless" {
        return None;
    }
    Some((start, kw.to_string(), name.trim().to_string(), tag_end + 2))
}

pub fn variables_in(body: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else { break };
        let tag = after[..j].trim();
        let name = tag.trim_start_matches("#if ").trim_start_matches("#unless ").trim();
        if !name.starts_with('/') && !name.is_empty() && !v.iter().any(|x: &String| x == name) {
            v.push(name.to_string());
        }
        rest = &after[j + 2..];
    }
    v
}

// ───────────────────────────── playbook store ─────────────────────────────

fn pb_dir() -> PathBuf {
    root().join(PLAYBOOK_DIR)
}

fn safe_name(n: &str) -> String {
    crate::missions::slug(n).chars().take(60).collect()
}

const SEED: [(&str, &str); 4] = [
    (
        "design-review",
        "---\ntitle: Design review swarm\npurpose: Agents screenshot Zorganic, debate the design and write KEEP/IMPROVE/SIMPLIFY decisions.\nagents: Critic, Designer, Simplifier, Moderator\nvars: project=Zorganic, views=control,hub,files,calendar,duo, strict=yes, focus=hierarchy and readability\n---\nYou are reviewing real screenshots of {{project}} ({{views}}).\nFocus: {{focus}}.\n\n## Roles\n- **Critic**: name the 3 worst problems you SEE (cite the screenshot file and region). No vague taste words.\n- **Designer**: propose a concrete better design for each problem (layout, sizes, colour tokens, component names from docs/COMPONENTS.md). You may write a mock or a patch plan into shared/.\n- **Simplifier**: argue for the simplest option; say when the current design should be KEPT.\n- **Moderator**: decide per item: KEEP, IMPROVE (with the agreed change) or SIMPLIFY. Append to shared/DECISIONS.md.\n\n## Rules\n{{#if strict}}- Text under 11 px, contrast under 4.5:1 or click targets under 24 px are always IMPROVE.\n{{/if}}- Code style for any proposed patch: constants at the top of the module, passed down as function parameters.\n- Do not edit the repo in review rounds; write proposals to shared/.\n",
    ),
    (
        "docs-then-improve",
        "---\ntitle: Check docs, then improve the software\npurpose: Agents compare a project's docs with its code, fix the top gaps and update the docs.\nagents: Builder, Reviewer\nvars: project=, path=, build=npm run build, commit=no\n---\nProject {{project}} in {{path}}.\n1. Read README and docs/*.md. List what the docs promise that the code does not do.\n2. Fix the top 3 gaps. Run `{{build}}` until it passes.\n3. Update the MD docs so they match the code.\n{{#if commit}}4. Commit with a clear message (no push).{{/if}}\n{{#unless commit}}4. Do not commit; leave the diff for the owner.{{/unless}}\n",
    ),
    (
        "asset-inventory",
        "---\ntitle: Media asset inventory\npurpose: Agents list a media folder (read-only) and write an inventory with gaps.\nagents: Producer, Writer\nvars: project=, folder=, output=shared/ASSETS.md\n---\nInventory {{folder}} for {{project}}. Read-only: never move, rename or delete originals.\nWrite {{output}}: folder tree (2 levels), counts and sizes by kind (video, image, audio, docs), newest files, gaps.\nThe Writer turns it into a one-page outline and lists missing shots or documents.\n",
    ),
    (
        "code-style-pass",
        "---\ntitle: Code style pass (variables at the top)\npurpose: Agents move magic values to constants at the top and pass them down, behaviour unchanged.\nagents: Refactorer, Reviewer\nvars: path=, files=, tests=cargo test --release\n---\nIn {{path}} ({{files}}): move configuration values, magic numbers and lookup tables to named constants at the top of each module, and pass them down as function parameters instead of reading globals inside helpers. Keep behaviour identical. Run `{{tests}}` after each file. The Reviewer checks every diff hunk for behaviour changes.\n",
    ),
];

pub fn init(data_root: &Path) {
    let r = data_root.join("hub");
    set_root(r.clone());
    let d = r.join(PLAYBOOK_DIR);
    let _ = fs::create_dir_all(&d);
    let _ = fs::create_dir_all(r.join(SWARM_DIR));
    for (name, text) in SEED {
        let p = d.join(format!("{name}.md"));
        if !p.exists() {
            let _ = fs::write(p, text);
        }
    }
}

/// Purpose line of a built-in seed (for seeds written before `purpose:` existed).
fn seed_purpose(name: &str) -> String {
    SEED.iter().find(|(n, _)| *n == name).and_then(|(_, t)| split_front(t).0.get("purpose").cloned()).unwrap_or_default()
}

fn pb_json(name: &str, text: &str) -> Json {
    let (meta, body) = split_front(text);
    let vars = parse_vars(meta.get("vars").map(String::as_str).unwrap_or(""));
    Json::obj(vec![
        ("name", s(name)),
        ("title", s(meta.get("title").map(String::as_str).unwrap_or(name))),
        ("purpose", s(&meta.get("purpose").cloned().unwrap_or_else(|| seed_purpose(name)))),
        ("agents", Json::Arr(meta.get("agents").map(|a| a.split(',').map(|x| s(x.trim())).filter(|x| x.as_str() != Some("")).collect()).unwrap_or_default())),
        ("vars", Json::Obj(vars.iter().map(|(k, v)| (k.clone(), s(v))).collect())),
        ("used", Json::Arr(variables_in(&body).iter().map(|v| s(v)).collect())),
        ("text", s(text)),
        ("path", s(&pb_dir().join(format!("{name}.md")).to_string_lossy())),
    ])
}

pub fn list() -> Json {
    let mut v: Vec<(String, String)> = fs::read_dir(pb_dir())
        .map(|it| {
            it.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let name = n.strip_suffix(".md")?.to_string();
                    Some((name, fs::read_to_string(e.path()).ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    Json::Arr(v.iter().map(|(n, t)| pb_json(n, t)).collect())
}

fn read_pb(name: &str) -> Result<String, String> {
    fs::read_to_string(pb_dir().join(format!("{}.md", safe_name(name)))).map_err(|_| format!("no playbook {name}"))
}

/// Save (create/overwrite) or fork (`fork: new-name`).
pub fn save(j: &Json) -> Result<Json, String> {
    let name = safe_name(str_of(j, "name"));
    if name.is_empty() {
        return Err("name required".into());
    }
    let text = if let Some(t) = j.get("text").and_then(Json::as_str) { t.to_string() } else { read_pb(&name)? };
    if text.len() > 200_000 {
        return Err("playbook too large".into());
    }
    let target = match j.get("fork").and_then(Json::as_str) {
        Some(f) if !safe_name(f).is_empty() => safe_name(f),
        _ => name,
    };
    let p = pb_dir().join(format!("{target}.md"));
    if p.exists() && j.get("fork").is_some() {
        return Err(format!("{target} already exists"));
    }
    // Keep the previous version next to it (history, never lost).
    if p.exists() {
        let hist = pb_dir().join(".history");
        let _ = fs::create_dir_all(&hist);
        let _ = fs::copy(&p, hist.join(format!("{target}-{}.md", crate::hub::now())));
    }
    fs::write(&p, &text).map_err(|e| e.to_string())?;
    Ok(pb_json(&target, &text))
}

pub fn render_req(j: &Json) -> Result<Json, String> {
    let text = match j.get("text").and_then(Json::as_str) {
        Some(t) => t.to_string(),
        None => read_pb(str_of(j, "name"))?,
    };
    let (meta, body) = split_front(&text);
    let mut vars = parse_vars(meta.get("vars").map(String::as_str).unwrap_or(""));
    if let Some(Json::Obj(kv)) = j.get("vars") {
        for (k, v) in kv {
            if let Some(v) = v.as_str() {
                vars.insert(k.clone(), v.to_string());
            }
        }
    }
    let out = render(&body, &vars);
    let missing: Vec<Json> = variables_in(&out).iter().map(|v| s(v)).collect();
    Ok(Json::obj(vec![("text", s(&out)), ("missing", Json::Arr(missing)), ("title", s(meta.get("title").map(String::as_str).unwrap_or("")))]))
}

// ───────────────────────────── design swarm ─────────────────────────────

fn swarm_dir(id: &str) -> PathBuf {
    root().join(SWARM_DIR).join(id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>())
}

fn meta(id: &str) -> Option<Json> {
    json::parse(&fs::read_to_string(swarm_dir(id).join("swarm.json")).ok()?).ok()
}

fn save_meta(id: &str, m: &Json) {
    let p = swarm_dir(id).join("swarm.json");
    let _ = fs::write(&p, m.to_pretty());
}

fn update(id: &str, f: impl FnOnce(&mut Json)) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock();
    if let Some(mut m) = meta(id) {
        f(&mut m);
        save_meta(id, &m);
    }
}

fn say(id: &str, who: &str, text: &str, kind: &str, round: u32) {
    let line = Json::obj(vec![("at", Json::Num(crate::hub::now() as f64)), ("who", s(who)), ("kind", s(kind)), ("round", Json::Num(round as f64)), ("text", s(text))]).to_pretty().replace('\n', " ");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(swarm_dir(id).join("transcript.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

fn transcript(id: &str) -> Vec<Json> {
    fs::read_to_string(swarm_dir(id).join("transcript.jsonl")).unwrap_or_default().lines().filter_map(|l| json::parse(l).ok()).collect()
}

/// Create a swarm from a playbook (default `design-review`) and start it.
pub fn swarm_create(j: &Json, app_url: &str, repo: &Path) -> Result<Json, String> {
    let pb = if str_of(j, "playbook").is_empty() { "design-review" } else { str_of(j, "playbook") };
    let rendered = render_req(&Json::obj(vec![("name", s(pb)), ("vars", j.get("vars").cloned().unwrap_or(Json::Null))]))?;
    let text = read_pb(pb)?;
    let (m, _) = split_front(&text);
    let mut vars = parse_vars(m.get("vars").map(String::as_str).unwrap_or(""));
    if let Some(Json::Obj(kv)) = j.get("vars") {
        for (k, v) in kv {
            if let Some(v) = v.as_str() {
                vars.insert(k.clone(), v.to_string());
            }
        }
    }
    let members: Vec<Json> = match j.get("members") {
        Some(Json::Arr(a)) if !a.is_empty() => a.clone(),
        _ => m.get("agents").map(|a| a.split(',').map(|n| Json::obj(vec![("name", s(n.trim())), ("provider", s("")), ("model", s(""))])).collect()).unwrap_or_default(),
    };
    if members.len() < 2 {
        return Err("a swarm needs at least 2 members".into());
    }
    let rounds = j.get("rounds").and_then(Json::as_f64).unwrap_or(1.0).clamp(1.0, MAX_ROUNDS);
    let id = format!("{}-{}", safe_name(str_of(j, "title")).chars().take(28).collect::<String>().trim_matches('-'), crate::hub::now() % 100000);
    let id = if id.starts_with('-') { format!("swarm{id}") } else { id };
    let d = swarm_dir(&id);
    fs::create_dir_all(d.join("shared")).map_err(|e| e.to_string())?;
    fs::create_dir_all(d.join("shots")).map_err(|e| e.to_string())?;
    let views = vars.get("views").cloned().unwrap_or_else(|| DEFAULT_VIEWS.into());
    let mt = Json::obj(vec![
        ("id", s(&id)),
        ("title", s(if str_of(j, "title").is_empty() { "Design review" } else { str_of(j, "title") })),
        ("playbook", s(pb)),
        ("order", s(str_of(&rendered, "text"))),
        ("views", s(&views)),
        ("members", Json::Arr(members)),
        ("rounds", Json::Num(rounds)),
        ("round", Json::Num(0.0)),
        ("status", s("running")),
        ("speaking", s("")),
        ("app_url", s(app_url)),
        ("repo", s(&repo.to_string_lossy())),
        ("space", s(&d.to_string_lossy())),
        ("created", Json::Num(crate::hub::now() as f64)),
    ]);
    save_meta(&id, &mt);
    let _ = fs::write(d.join("shared/DECISIONS.md"), format!("# Decisions — {}\n\n", str_of(&mt, "title")));
    say(&id, "You", str_of(&rendered, "text"), "message", 0);
    let id2 = id.clone();
    std::thread::spawn(move || swarm_loop(&id2));
    Ok(mt)
}

fn capture(m: &Json, round: u32) -> Result<Vec<String>, String> {
    let d = PathBuf::from(str_of(m, "space")).join("shots").join(format!("r{round}"));
    let script = PathBuf::from(str_of(m, "repo")).join("scripts/zshot.py");
    let out = std::process::Command::new("python3")
        .arg(&script)
        .arg(&d)
        .args(["--url", str_of(m, "app_url"), "--views", str_of(m, "views"), "--wait", SHOT_WAIT_SECS])
        .env("PATH", crate::flow::child_path())
        .output()
        .map_err(|e| e.to_string())?;
    let paths: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| json::parse(l).ok()).map(|j| str_of(&j, "path").to_string()).collect();
    if paths.is_empty() {
        return Err(format!("screenshots failed: {}", String::from_utf8_lossy(&out.stderr).chars().take(300).collect::<String>()));
    }
    Ok(paths)
}

fn member_prompt(m: &Json, me: &Json, shots: &[String], hist: &[Json], round: u32, is_last: bool) -> String {
    let space = str_of(m, "space");
    let names: Vec<&str> = match m.get("members") {
        Some(Json::Arr(a)) => a.iter().map(|x| str_of(x, "name")).collect(),
        _ => vec![],
    };
    let mut p = format!(
        "You are {} in a design swarm ({}) reviewing Zorganic. Members: {}.\nROUND {round}.\n\nTHE ORDER (playbook {}):\n{}\n\nSCREENSHOTS of this round (look at them with your vision tool before speaking):\n{}\n\nShared folder: {space}/shared (DECISIONS.md lives there). Repo (read-only in review rounds): {}\nComponent map: {}/docs/COMPONENTS.md if present.\n",
        str_of(me, "name"),
        str_of(m, "title"),
        names.join(", "),
        str_of(m, "playbook"),
        str_of(m, "order"),
        shots.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n"),
        str_of(m, "repo"),
        str_of(m, "repo"),
    );
    if let Ok(dec) = fs::read_to_string(PathBuf::from(space).join("shared/DECISIONS.md")) {
        p.push_str(&format!("\nDECISIONS SO FAR:\n{}\n", dec.chars().rev().take(4000).collect::<String>().chars().rev().collect::<String>()));
    }
    p.push_str("\nDISCUSSION (latest last):\n");
    for h in &hist[hist.len().saturating_sub(14)..] {
        let t = str_of(h, "text");
        p.push_str(&format!("[{}]: {}\n", str_of(h, "who"), t.chars().take(2500).collect::<String>()));
    }
    if is_last {
        p.push_str("\nYou close this round. Append to shared/DECISIONS.md one line per item: `- [KEEP|IMPROVE|SIMPLIFY] <component> — <decision> (why)`. Then summarise in under 12 lines.\n");
    } else {
        p.push_str("\nTake your turn in under 15 lines: respond to the others by name, agree or push back, and stay concrete (component, size, colour, behaviour).\n");
    }
    p
}

fn swarm_loop(id: &str) {
    loop {
        let Some(m) = meta(id) else { return };
        let round = m.get("round").and_then(Json::as_f64).unwrap_or(0.0) as u32 + 1;
        let rounds = m.get("rounds").and_then(Json::as_f64).unwrap_or(1.0) as u32;
        if round > rounds || swarm_dir(id).join("STOP").exists() {
            update(id, |m| crate::hub::set(m, "status", s(if round > rounds { "finished" } else { "stopped" })));
            return;
        }
        update(id, |m| crate::hub::set(m, "speaking", s("📸 screenshots")));
        let shots = match capture(&m, round) {
            Ok(p) => p,
            Err(e) => {
                say(id, "Zorganic", &e, "error", round);
                update(id, |m| crate::hub::set(m, "status", s("error")));
                return;
            }
        };
        say(id, "Zorganic", &format!("Round {round}: captured {} screenshots.", shots.len()), "shots", round);
        update(id, |m| crate::hub::set(m, "shots", Json::Arr(shots.iter().map(|p| s(p)).collect())));
        let members: Vec<Json> = match m.get("members") {
            Some(Json::Arr(a)) => a.clone(),
            _ => vec![],
        };
        let space = PathBuf::from(str_of(&m, "space"));
        for (i, me) in members.iter().enumerate() {
            if swarm_dir(id).join("STOP").exists() {
                break;
            }
            let name = str_of(me, "name").to_string();
            update(id, |m| crate::hub::set(m, "speaking", s(&name)));
            let prompt = member_prompt(&m, me, &shots, &transcript(id), round, i + 1 == members.len());
            let res = crate::hub::hermes_once(&prompt, Some(&space), str_of(me, "provider"), str_of(me, "model"), TURN_MAX_TOOL_TURNS, TURN_SECS);
            match res {
                Ok(t) => say(id, &name, &t, "message", round),
                Err(e) => {
                    say(id, &name, &format!("(turn failed: {e})"), "error", round);
                    update(id, |m| crate::hub::set(m, "status", s("error")));
                    return;
                }
            }
        }
        update(id, |m| {
            crate::hub::set(m, "round", Json::Num(round as f64));
            crate::hub::set(m, "speaking", s(""));
        });
    }
}

pub fn swarm_list() -> Json {
    let mut v: Vec<Json> = fs::read_dir(root().join(SWARM_DIR)).map(|it| it.flatten().filter_map(|e| json::parse(&fs::read_to_string(e.path().join("swarm.json")).ok()?).ok()).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.get("created").and_then(Json::as_f64).unwrap_or(0.0).total_cmp(&a.get("created").and_then(Json::as_f64).unwrap_or(0.0)));
    Json::Arr(v)
}

pub fn swarm_get(id: &str) -> Option<Json> {
    let mut m = meta(id)?;
    crate::hub::set(&mut m, "transcript", Json::Arr(transcript(id)));
    crate::hub::set(&mut m, "decisions", s(&fs::read_to_string(swarm_dir(id).join("shared/DECISIONS.md")).unwrap_or_default()));
    Some(m)
}

/// PNG bytes of a screenshot inside a swarm folder.
pub fn shot(path: &str) -> Result<Vec<u8>, String> {
    let canon = Path::new(path).canonicalize().map_err(|e| e.to_string())?;
    let base = root().join(SWARM_DIR).canonicalize().map_err(|e| e.to_string())?;
    if !canon.starts_with(&base) || canon.extension().and_then(|e| e.to_str()) != Some("png") {
        return Err("not a swarm screenshot".into());
    }
    fs::read(canon).map_err(|e| e.to_string())
}

/// `/api/pb/...` router → (status, content-type, body)
pub fn route(method: &str, path: &str, param: &dyn Fn(&str) -> Option<String>, body: &Json, app_url: &str, repo: &Path) -> (u16, &'static str, Vec<u8>) {
    let js = |code: u16, j: Json| (code, "application/json", j.to_pretty().into_bytes());
    let res = |r: Result<Json, String>| match r {
        Ok(j) => js(200, j),
        Err(e) => js(400, Json::obj(vec![("error", s(&e))])),
    };
    match (method, path) {
        ("GET", "/api/pb/playbooks") => js(200, list()),
        ("POST", "/api/pb/playbooks") => res(save(body)),
        ("POST", "/api/pb/render") => res(render_req(body)),
        ("GET", "/api/pb/swarms") => js(200, swarm_list()),
        ("GET", "/api/pb/swarm") => match swarm_get(&param("id").unwrap_or_default()) {
            Some(j) => js(200, j),
            None => js(404, Json::obj(vec![("error", s("unknown swarm"))])),
        },
        ("POST", "/api/pb/swarm") => res(swarm_create(body, app_url, repo)),
        ("POST", "/api/pb/swarm/stop") => res(fs::write(swarm_dir(str_of(body, "id")).join("STOP"), "stop").map(|_| Json::Bool(true)).map_err(|e| e.to_string())),
        ("GET", "/api/pb/shot") => match shot(&param("path").unwrap_or_default()) {
            Ok(b) => (200, "image/png", b),
            Err(e) => js(404, Json::obj(vec![("error", s(&e))])),
        },
        _ => js(404, Json::obj(vec![("error", s("not found"))])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn front_matter_and_vars() {
        let (m, b) = split_front("---\ntitle: T\nvars: a=1, views=control,hub, s=yes\n---\nBody {{a}}");
        assert_eq!(m["title"], "T");
        let v = parse_vars(&m["vars"]);
        assert_eq!(v["views"], "control,hub");
        assert_eq!(v["s"], "yes");
        assert_eq!(render(&b, &v), "Body 1");
    }

    #[test]
    fn conditions_nest_and_negate() {
        let t = "A{{#if x}}B{{#if y}}C{{/if}}{{/if}}{{#unless x}}D{{/unless}}";
        assert_eq!(render(t, &vars(&[("x", "yes"), ("y", "no")])), "AB");
        assert_eq!(render(t, &vars(&[("x", "1"), ("y", "1")])), "ABC");
        assert_eq!(render(t, &vars(&[("x", "off")])), "AD");
    }

    #[test]
    fn missing_vars_stay_visible() {
        assert_eq!(render("hi {{who}}", &BTreeMap::new()), "hi {{who}}");
        assert_eq!(variables_in("{{#if a}}{{b}}{{/if}} {{a}}"), vec!["a".to_string(), "b".to_string()]);
    }
}
