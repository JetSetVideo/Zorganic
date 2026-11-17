//! Swarm pipelines: the specialists working a project hand in hand.
//!
//! A run is a fixed sequence of steps, each owned by one persona. Every step
//! is a REAL action — a toolchain command in the project folder, the secret
//! shield over uncommitted work, an HTTP probe of the running preview, a
//! comparison with the previous run — and every step ends with the owner
//! handing the result to the next specialist, saying why the next check
//! matters. Failures do not stop the line (later checks still add
//! information); the final summary names who must act.
//!
//! Rights: before a run starts the server checks, on the organisation graph,
//! that the requester and every step's persona hold X on the project; a
//! persona without it is recorded as `denied` with the graph's reason.

use crate::json::Json;
use crate::mesh::{self, Event};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SHIELD_SCRIPT: &str = include_str!("../scripts/hooks/secret-shield.sh");
const STEP_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Shell command run in the project folder.
    Cmd(String),
    /// Secret shield over `git diff HEAD` + untracked files.
    Shield,
    /// GET the running preview (port filled in at run time).
    Probe,
    /// Compare this run's metrics with the previous run of the project.
    Compare,
    /// Final report to the requester.
    Summary,
}

#[derive(Clone, Debug)]
pub struct StepDef {
    pub persona: &'static str,
    pub title: String,
    pub action: Action,
    /// Why this check exists — spoken by the previous owner at handoff.
    pub why: String,
    /// Kind of output for the summariser.
    pub parser: &'static str,
}

fn step(persona: &'static str, title: &str, action: Action, why: &str, parser: &'static str) -> StepDef {
    StepDef { persona, title: title.into(), action, why: why.into(), parser }
}

/// The verify pipeline for a project, derived from its toolchain and tasks.
pub fn pipeline(toolchain: &str, tasks: &[String]) -> Vec<StepDef> {
    let has = |t: &str| tasks.iter().any(|x| x == t);
    let mut s = Vec::new();
    match toolchain {
        "deno" => {
            let check = if has("check") { "deno task check" } else { "deno check" };
            s.push(step("agent:programmer", "Type-check", Action::Cmd(check.into()), "type errors break every later step, so the cheapest gate runs first", "deno-check"));
            let lint = if has("lint") { "deno task lint" } else { "deno lint" };
            s.push(step("agent:refactorisation", "Lint", Action::Cmd(lint.into()), "dead code and style drift are cheaper to fix before review", "deno-lint"));
            let test = if has("test") { "deno task test" } else { "deno test --allow-read" };
            s.push(step("agent:logician", "Tests", Action::Cmd(test.into()), "the behaviour contracts must still hold; races and logic regressions show here", "deno-test"));
            s.push(step("agent:security", "Secret scan", Action::Shield, "nothing secret may leave this machine in the next commit", "shield"));
            if has("build") {
                s.push(step("agent:efficiency", "Build", Action::Cmd("deno task build".into()), "the preview serves the build, and build time is a cost we track", "build"));
            }
        }
        "cargo" => {
            s.push(step("agent:programmer", "cargo check", Action::Cmd("cargo check --all-targets".into()), "compile errors block everything else", "cargo-check"));
            s.push(step("agent:logician", "Tests", Action::Cmd("cargo test --release".into()), "the behaviour contracts must still hold", "cargo-test"));
            s.push(step("agent:security", "Secret scan", Action::Shield, "nothing secret may leave this machine in the next commit", "shield"));
            s.push(step("agent:efficiency", "Release build", Action::Cmd("cargo build --release".into()), "release build time and success are tracked", "build"));
        }
        _ => {
            for (t, persona, why, parser) in [
                ("lint", "agent:refactorisation", "style drift is cheaper to fix before review", "generic"),
                ("test", "agent:logician", "the behaviour contracts must still hold", "generic"),
                ("build", "agent:efficiency", "the build must succeed", "build"),
            ] {
                if has(t) {
                    s.push(step(persona, t, Action::Cmd(format!("npm run {t}")), why, parser));
                }
            }
            s.push(step("agent:security", "Secret scan", Action::Shield, "nothing secret may leave this machine in the next commit", "shield"));
        }
    }
    s.push(step("agent:uiux", "Preview check", Action::Probe, "what the user sees must load", "probe"));
    s.push(step("agent:datascience", "Compare with last run", Action::Compare, "a number only means something next to the previous one", "compare"));
    s.push(step("agent:optimization", "Summary", Action::Summary, "one report for the owner, naming who acts next", "summary"));
    s
}

// ───────────────────────────── summarising ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// ok · warn · error · skipped · denied
    pub status: String,
    pub headline: String,
    pub metrics: Vec<(String, f64)>,
}

fn nums_before(line: &str, word: &str) -> Option<f64> {
    let i = line.find(word)?;
    line[..i].trim_end().rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Turn a command's output into a status, a one-line headline and numbers.
pub fn summarize(parser: &str, output: &str, exit: i32) -> Outcome {
    let text = strip_ansi(output);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let last = lines.last().copied().unwrap_or("(no output)");
    let mut m: Vec<(String, f64)> = Vec::new();
    let ok = exit == 0;
    let st = |b: bool| if b { "ok" } else { "error" }.to_string();
    let cut = |s: &str| s.chars().take(140).collect::<String>();
    match parser {
        "deno-test" => {
            // "ok | 2112 passed | 0 failed (1m40s)" / "FAILED | 10 passed | 2 failed"
            let line = lines.iter().rev().find(|l| l.contains(" passed") && l.contains(" failed") && l.contains('|'));
            if let Some(l) = line {
                let p = nums_before(l, " passed").unwrap_or(0.0);
                let f = nums_before(l, " failed").unwrap_or(0.0);
                m.push(("passed".into(), p));
                m.push(("failed".into(), f));
                return Outcome { status: st(ok && f == 0.0), headline: format!("{p} passed, {f} failed"), metrics: m };
            }
            Outcome { status: st(ok), headline: cut(last), metrics: m }
        }
        "deno-lint" => {
            let checked = lines.iter().find_map(|l| nums_before(l, " file").filter(|_| l.starts_with("Checked")));
            let problems = lines.iter().find_map(|l| l.contains("Found").then(|| nums_before(l, " problem")).flatten()).unwrap_or(if ok { 0.0 } else { f64::NAN });
            if let Some(c) = checked {
                m.push(("files".into(), c));
            }
            if problems.is_finite() {
                m.push(("problems".into(), problems));
            }
            let h = match (checked, problems.is_finite()) {
                (Some(c), true) => format!("{c} files, {problems} problems"),
                (Some(c), false) => format!("{c} files checked"),
                _ => cut(last),
            };
            Outcome { status: st(ok), headline: h, metrics: m }
        }
        "deno-check" => {
            let files = lines.iter().filter(|l| l.starts_with("Check ")).count() as f64;
            let errors = lines.iter().filter(|l| l.contains("error: TS") || l.starts_with("TS")).count() as f64;
            let found = lines.iter().find_map(|l| l.contains("Found").then(|| nums_before(l, " error")).flatten());
            let errors = found.unwrap_or(errors);
            m.push(("entry_files".into(), files));
            m.push(("type_errors".into(), errors));
            let head = match (ok, files > 0.0) {
                (true, true) => format!("0 type errors ({files} files checked)"),
                (true, false) => "0 type errors (cache up to date)".to_string(),
                _ => format!("{errors} type errors"),
            };
            Outcome { status: st(ok), headline: head, metrics: m }
        }
        "cargo-test" => {
            let (mut p, mut f) = (0.0, 0.0);
            for l in &lines {
                if l.starts_with("test result:") {
                    p += nums_before(l, " passed").unwrap_or(0.0);
                    f += nums_before(l, " failed").unwrap_or(0.0);
                }
            }
            m.push(("passed".into(), p));
            m.push(("failed".into(), f));
            Outcome { status: st(ok && f == 0.0), headline: format!("{p} passed, {f} failed"), metrics: m }
        }
        "cargo-check" => {
            let warns = lines.iter().filter(|l| l.starts_with("warning:") && !l.contains("generated")).count() as f64;
            let errs = lines.iter().filter(|l| l.starts_with("error")).count() as f64;
            m.push(("warnings".into(), warns));
            m.push(("errors".into(), errs));
            let status = if !ok { "error" } else if warns > 0.0 { "warn" } else { "ok" };
            Outcome { status: status.into(), headline: format!("{errs} errors, {warns} warnings"), metrics: m }
        }
        "shield" => Outcome {
            status: if ok { "ok" } else { "error" }.into(),
            headline: lines.iter().rev().find(|l| l.starts_with("zorganic-secret-shield")).map_or_else(|| cut(last), |l| cut(l.trim_start_matches("zorganic-secret-shield: "))),
            metrics: m,
        },
        _ => Outcome { status: st(ok), headline: cut(last), metrics: m },
    }
}

// ───────────────────────────── runtime ─────────────────────────────

#[derive(Clone, Debug)]
pub struct StepState {
    pub def: StepDef,
    pub status: String,
    pub headline: String,
    pub metrics: Vec<(String, f64)>,
    pub started: u64,
    pub ms: u64,
    pub tail: Vec<String>,
    pub denied: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RunState {
    pub id: u64,
    pub project: String,
    pub project_name: String,
    pub path: PathBuf,
    pub requester: String,
    pub status: String,
    pub started: u64,
    pub finished: u64,
    pub current: Option<usize>,
    pub steps: Vec<StepState>,
}

impl RunState {
    pub fn new(id: u64, project: &str, project_name: &str, path: &Path, requester: &str, defs: Vec<StepDef>) -> RunState {
        RunState {
            id,
            project: project.into(),
            project_name: project_name.into(),
            path: path.into(),
            requester: requester.into(),
            status: "queued".into(),
            started: crate::config::unix_now(),
            finished: 0,
            current: None,
            steps: defs
                .into_iter()
                .map(|def| StepState { def, status: "pending".into(), headline: String::new(), metrics: Vec::new(), started: 0, ms: 0, tail: Vec::new(), denied: None })
                .collect(),
        }
    }

    pub fn metrics(&self) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        for s in &self.steps {
            for (k, v) in &s.metrics {
                out.push((format!("{}.{k}", s.def.title.to_lowercase().replace(' ', "_")), *v));
            }
            if s.ms > 0 {
                out.push((format!("{}.seconds", s.def.title.to_lowercase().replace(' ', "_")), (s.ms as f64 / 100.0).round() / 10.0));
            }
        }
        out
    }

    pub fn to_json(&self, with_tail: bool) -> Json {
        Json::obj(vec![
            ("id", Json::Num(self.id as f64)),
            ("project", Json::str(&self.project)),
            ("project_name", Json::str(&self.project_name)),
            ("path", Json::str(&self.path.to_string_lossy())),
            ("requester", Json::str(&self.requester)),
            ("status", Json::str(&self.status)),
            ("started", Json::Num(self.started as f64)),
            ("finished", Json::Num(self.finished as f64)),
            ("current", self.current.map_or(Json::Null, |c| Json::Num(c as f64))),
            (
                "steps",
                Json::Arr(
                    self.steps
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let p = mesh::persona(s.def.persona);
                            Json::obj(vec![
                                ("n", Json::Num(i as f64 + 1.0)),
                                ("persona", Json::str(s.def.persona)),
                                ("persona_name", Json::str(p.map_or(s.def.persona, |p| p.short))),
                                ("title", Json::str(&s.def.title)),
                                ("how", Json::str(&describe(&s.def.action))),
                                ("why", Json::str(&s.def.why)),
                                ("status", Json::str(&s.status)),
                                ("headline", Json::str(&s.headline)),
                                ("denied", s.denied.as_deref().map_or(Json::Null, Json::str)),
                                ("started", Json::Num(s.started as f64)),
                                ("ms", Json::Num(s.ms as f64)),
                                ("metrics", Json::Obj(s.metrics.iter().map(|(k, v)| (k.clone(), Json::Num(*v))).collect())),
                                ("tail", if with_tail { Json::Arr(s.tail.iter().map(|l| Json::str(l)).collect()) } else { Json::Arr(s.tail.iter().rev().take(1).map(|l| Json::str(l)).collect()) }),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

pub fn describe(a: &Action) -> String {
    match a {
        Action::Cmd(c) => format!("`{c}`"),
        Action::Shield => "secret shield over git diff HEAD + untracked files".into(),
        Action::Probe => "HTTP GET of the running preview".into(),
        Action::Compare => "diff of metrics against the previous run".into(),
        Action::Summary => "report to the requester".into(),
    }
}

/// Messages from a run thread to the server loop.
pub enum Msg {
    Event(Event),
    StepStart { run: u64, step: usize, at: u64 },
    Line { run: u64, step: usize, line: String },
    StepDone { run: u64, step: usize, outcome: Outcome, ms: u64 },
    RunDone { run: u64, status: String },
}

/// Inputs a run thread needs that only the server knows.
pub struct RunContext {
    /// Port of the preview when the probe step runs (read late: the owner
    /// may start or attach the preview while earlier steps are running).
    pub preview_port: Box<dyn Fn() -> Option<u16> + Send>,
    pub previous: Option<Vec<(String, f64)>>,
    pub cancel: Arc<Mutex<Option<i32>>>,
    pub cancelled: Arc<std::sync::atomic::AtomicBool>,
}

/// PATH for child processes: GUI apps start with a minimal PATH, so add the
/// usual toolchain homes.
pub fn child_path() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut parts: Vec<String> = vec![format!("{home}/.deno/bin"), format!("{home}/.cargo/bin"), "/opt/homebrew/bin".into(), "/usr/local/bin".into()];
    parts.extend(std::env::var("PATH").unwrap_or_default().split(':').map(String::from));
    parts.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(String::from));
    let mut seen = std::collections::HashSet::new();
    parts.retain(|p| !p.is_empty() && seen.insert(p.clone()));
    parts.join(":")
}

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// SIGTERM a whole process group (children spawned with process_group(0)).
pub fn kill_group(pgid: i32) {
    if pgid > 0 {
        unsafe {
            kill(-pgid, 15);
        }
    }
}

/// Run a shell command, streaming lines; returns (exit code, output).
fn run_cmd(cmd: &str, cwd: &Path, tx: &Sender<Msg>, run: u64, step: usize, ctx: &RunContext) -> (i32, String) {
    use std::os::unix::process::CommandExt;
    let child = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("{cmd} 2>&1"))
        .current_dir(cwd)
        .env("PATH", child_path())
        .env("NO_COLOR", "1")
        .env("CI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return (127, format!("could not start: {e}")),
    };
    let pid = child.id() as i32;
    if let Ok(mut g) = ctx.cancel.lock() {
        *g = Some(pid);
    }
    let started = Instant::now();
    let mut out = String::new();
    if let Some(so) = child.stdout.take() {
        let mut r = BufReader::new(so);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = strip_ansi(String::from_utf8_lossy(&buf).trim_end());
                    if out.len() < 4 << 20 {
                        out.push_str(&line);
                        out.push('\n');
                    }
                    let _ = tx.send(Msg::Line { run, step, line });
                    if started.elapsed() > STEP_TIMEOUT {
                        kill_group(pid);
                        out.push_str("zorganic: step timed out after 15 min\n");
                        break;
                    }
                }
            }
        }
        let mut rest = Vec::new();
        let _ = r.read_to_end(&mut rest);
    }
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    if let Ok(mut g) = ctx.cancel.lock() {
        *g = None;
    }
    (code, out)
}

fn probe(port: u16) -> Outcome {
    use std::io::Write;
    let t0 = Instant::now();
    let r = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).and_then(|mut s| {
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: text/html\r\n\r\n")?;
        let mut b = Vec::new();
        s.read_to_end(&mut b)?;
        Ok(b)
    });
    match r {
        Ok(b) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let text = String::from_utf8_lossy(&b);
            let code: f64 = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0.0);
            let title = text.split("<title>").nth(1).and_then(|t| t.split("</title>").next()).unwrap_or("").trim().to_string();
            Outcome {
                status: if (200.0..400.0).contains(&code) { "ok" } else { "error" }.into(),
                headline: format!("HTTP {code} in {ms:.0} ms, {} KB{}", b.len() / 1024, if title.is_empty() { String::new() } else { format!(", “{title}”") }),
                metrics: vec![("http_status".into(), code), ("ms".into(), (ms * 10.0).round() / 10.0), ("bytes".into(), b.len() as f64)],
            }
        }
        Err(e) => Outcome { status: "error".into(), headline: format!("preview on :{port} unreachable: {e}"), metrics: vec![] },
    }
}

/// Compare two metric sets; returns headline lines for the biggest changes.
pub fn compare(now: &[(String, f64)], prev: &[(String, f64)]) -> Vec<String> {
    let mut out = Vec::new();
    for (k, v) in now {
        if let Some((_, p)) = prev.iter().find(|(pk, _)| pk == k) {
            let d = v - p;
            if d.abs() > 1e-9 && (k.ends_with(".seconds") && d.abs() >= 0.5 || !k.ends_with(".seconds")) {
                let sign = if d > 0.0 { "+" } else { "" };
                out.push(format!("{k} {p} → {v} ({sign}{})", (d * 10.0).round() / 10.0));
            }
        }
    }
    out
}

/// Execute a run. Steps already marked `denied` are reported and skipped.
pub fn execute(mut st: RunState, ctx: RunContext, tx: Sender<Msg>) {
    let run = st.id;
    let n = st.steps.len();
    let target = st.project_name.clone();
    let mut failures: Vec<(String, String, String)> = Vec::new();
    for i in 0..n {
        if ctx.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = tx.send(Msg::RunDone { run, status: "cancelled".into() });
            return;
        }
        let def = st.steps[i].def.clone();
        let who = def.persona;
        let at = crate::config::unix_now();
        let _ = tx.send(Msg::StepStart { run, step: i, at });
        let place = st.path.to_string_lossy().into_owned();
        if let Some(reason) = st.steps[i].denied.clone() {
            let outcome = Outcome { status: "denied".into(), headline: reason.clone(), metrics: vec![] };
            let _ = tx.send(Msg::Event(Event::sys(who, &st.requester, &place, &format!("{} refused: no right to run it", def.title), &describe(&def.action), &reason, "denied").run(run, i as u32 + 1)));
            failures.push((def.title.clone(), who.to_string(), reason));
            st.steps[i].status = "denied".into();
            let _ = tx.send(Msg::StepDone { run, step: i, outcome, ms: 0 });
            continue;
        }
        let _ = tx.send(Msg::Event(Event::sys(&st.requester, who, &place, &format!("{} started: {}", def.title, target), &describe(&def.action), &def.why, "start").run(run, i as u32 + 1)));
        let t0 = Instant::now();
        let outcome = match &def.action {
            Action::Cmd(c) => {
                let (code, out) = run_cmd(c, &st.path, &tx, run, i, &ctx);
                summarize(def.parser, &out, code)
            }
            Action::Shield => {
                let (code, out) = run_cmd(&format!("sh -c {}", shell_quote(&format!("{}\n", SHIELD_SCRIPT.replace("${1:---staged}", "--worktree")))), &st.path, &tx, run, i, &ctx);
                summarize("shield", &out, code)
            }
            Action::Probe => match (ctx.preview_port)() {
                Some(p) => probe(p),
                None => Outcome { status: "skipped".into(), headline: "no preview running — start one in Studio to include it".into(), metrics: vec![] },
            },
            Action::Compare => {
                let now = st.metrics();
                match &ctx.previous {
                    Some(prev) => {
                        let diff = compare(&now, prev);
                        let head = if diff.is_empty() { "no change against the previous run".to_string() } else { diff.iter().take(4).cloned().collect::<Vec<_>>().join("; ") };
                        for l in &diff {
                            let _ = tx.send(Msg::Line { run, step: i, line: l.clone() });
                        }
                        Outcome { status: "ok".into(), headline: head, metrics: vec![("changed_metrics".into(), diff.len() as f64)] }
                    }
                    None => Outcome { status: "skipped".into(), headline: "first run of this project — nothing to compare yet".into(), metrics: vec![] },
                }
            }
            Action::Summary => {
                let failed: Vec<String> = failures.iter().map(|(t, w, _)| format!("{t} ({})", mesh::persona(w).map_or(w.as_str(), |p| p.short))).collect();
                let checks = &st.steps[..i];
                let ok = checks.iter().filter(|s| matches!(s.status.as_str(), "ok" | "warn")).count();
                let skipped: Vec<&str> = checks.iter().filter(|s| s.status == "skipped").map(|s| s.def.title.as_str()).collect();
                let mut head = format!("{target}: {ok} passed");
                if !skipped.is_empty() {
                    head.push_str(&format!(", {} skipped ({})", skipped.len(), skipped.join(", ")));
                }
                let denied = checks.iter().filter(|s| s.status == "denied").count();
                let errors = checks.iter().filter(|s| s.status == "error").count();
                if errors > 0 {
                    head.push_str(&format!(", {errors} failed"));
                }
                if denied > 0 {
                    head.push_str(&format!(", {denied} refused"));
                }
                if !failed.is_empty() {
                    head.push_str(&format!(" — needs attention: {}", failed.join(", ")));
                }
                Outcome { status: if failed.is_empty() { "ok" } else { "warn" }.into(), headline: head, metrics: vec![("failed_steps".into(), failed.len() as f64), ("skipped_steps".into(), skipped.len() as f64)] }
            }
        };
        let ms = t0.elapsed().as_millis() as u64;
        st.steps[i].metrics = outcome.metrics.clone();
        st.steps[i].ms = ms;
        st.steps[i].status = outcome.status.clone();
        let _ = tx.send(Msg::StepDone { run, step: i, outcome: outcome.clone(), ms });
        let secs = format!("{:.1} s", ms as f64 / 1000.0);
        let metrics = Json::Obj(outcome.metrics.iter().map(|(k, v)| (k.clone(), Json::Num(*v))).chain([("ms".to_string(), Json::Num(ms as f64))]).collect());
        if matches!(outcome.status.as_str(), "error") {
            failures.push((def.title.clone(), who.to_string(), outcome.headline.clone()));
            let fixer = if who == "agent:programmer" { "agent:refactorisation" } else { "agent:programmer" };
            let _ = tx.send(Msg::Event(
                Event::sys(who, fixer, &place, &format!("{} FAILED: {}", def.title, outcome.headline), &format!("{} · {secs}", describe(&def.action)), "a failing check is handed to the fixer with the evidence", "error")
                    .run(run, i as u32 + 1)
                    .payload(metrics.clone()),
            ));
        }
        if i + 1 < n {
            let next = &st.steps[i + 1].def;
            let verdict = match outcome.status.as_str() {
                "ok" => "passed",
                "warn" => "passed with warnings",
                "skipped" => "skipped",
                _ => "failed",
            };
            let status = match outcome.status.as_str() {
                "error" => "warn",
                "skipped" => "skipped",
                _ => "ok",
            };
            let _ = tx.send(Msg::Event(
                Event::sys(who, next.persona, &place, &format!("{} {verdict} ({}) → next: {}", def.title, outcome.headline, next.title), &format!("{} · {secs}", describe(&def.action)), &def.why, status)
                    .run(run, i as u32 + 1)
                    .payload(metrics),
            ));
        } else {
            let _ = tx.send(Msg::Event(
                Event::sys(who, &st.requester, &place, &outcome.headline, "pipeline summary", "the owner decides what happens next", if failures.is_empty() { "ok" } else { "warn" }).run(run, i as u32 + 1).payload(metrics),
            ));
        }
    }
    let _ = tx.send(Msg::RunDone { run, status: if failures.is_empty() { "ok".into() } else { "warn".into() } });
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipelines_follow_toolchain_and_tasks() {
        let d = pipeline("deno", &["check".into(), "test".into(), "build".into()]);
        let titles: Vec<_> = d.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Type-check", "Lint", "Tests", "Secret scan", "Build", "Preview check", "Compare with last run", "Summary"]);
        assert_eq!(d[0].action, Action::Cmd("deno task check".into()));
        assert_eq!(d[1].action, Action::Cmd("deno lint".into()));
        let d = pipeline("deno", &[]);
        assert_eq!(d[2].action, Action::Cmd("deno test --allow-read".into()));
        assert!(!d.iter().any(|s| s.title == "Build"));
        let c = pipeline("cargo", &[]);
        assert_eq!(c[0].persona, "agent:programmer");
        // every step owner is a real persona; consecutive owners differ (a handoff happens)
        for p in [d, c] {
            for w in p.windows(2) {
                assert!(mesh::persona(w[0].persona).is_some());
                assert_ne!(w[0].persona, w[1].persona);
            }
        }
    }

    #[test]
    fn summarizes_real_outputs() {
        let t = summarize("deno-test", "running 3 tests\n\u{1b}[32mok\u{1b}[0m | 2112 passed | 0 failed (1m40s)\n", 0);
        assert_eq!((t.status.as_str(), t.headline.as_str()), ("ok", "2112 passed, 0 failed"));
        let t = summarize("deno-test", "FAILED | 10 passed | 2 failed (3s)\n", 1);
        assert_eq!(t.status, "error");
        assert_eq!(t.metrics, vec![("passed".into(), 10.0), ("failed".into(), 2.0)]);
        let l = summarize("deno-lint", "Checked 312 files\n", 0);
        assert_eq!(l.headline, "312 files, 0 problems");
        let l = summarize("deno-lint", "(no-unused-vars) x\nerror: Found 3 problems\nChecked 312 files\n", 1);
        assert_eq!((l.status.as_str(), l.headline.as_str()), ("error", "312 files, 3 problems"));
        let c = summarize("cargo-test", "test result: ok. 86 passed; 0 failed; 0 ignored\ntest result: ok. 8 passed; 1 failed;\n", 101);
        assert_eq!(c.headline, "94 passed, 1 failed");
        let k = summarize("cargo-check", "warning: unused\nwarning: `z` (lib) generated 1 warning\n    Finished\n", 0);
        assert_eq!((k.status.as_str(), k.headline.as_str()), ("warn", "0 errors, 1 warnings"));
        let s = summarize("shield", "zorganic-secret-shield: clean — 10 added lines across 2 files scanned.\n", 0);
        assert_eq!(s.headline, "clean — 10 added lines across 2 files scanned.");
        let g = summarize("build", "", 0);
        assert_eq!(g.headline, "(no output)");
    }

    #[test]
    fn compare_reports_changes_only() {
        let now = vec![("tests.passed".to_string(), 12.0), ("tests.seconds".to_string(), 3.0), ("lint.files".to_string(), 5.0)];
        let prev = vec![("tests.passed".to_string(), 10.0), ("tests.seconds".to_string(), 2.8), ("lint.files".to_string(), 5.0)];
        assert_eq!(compare(&now, &prev), vec!["tests.passed 10 → 12 (+2)".to_string()]);
    }

    #[test]
    fn execute_runs_hands_off_and_reports() {
        let dir = std::env::temp_dir().join(format!("zorganic-flow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let defs = vec![
            step("agent:programmer", "Echo", Action::Cmd("echo hello; echo world".into()), "first", "generic"),
            step("agent:logician", "Fail", Action::Cmd("echo broken; exit 3".into()), "second", "generic"),
            step("agent:security", "Refused", Action::Cmd("echo never".into()), "third", "generic"),
            step("agent:optimization", "Summary", Action::Summary, "last", "summary"),
        ];
        let mut st = RunState::new(7, "project:x", "X", &dir, "user:max", defs);
        st.steps[2].denied = Some("Security lacks X on X".into());
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = RunContext { preview_port: Box::new(|| None), previous: None, cancel: Arc::new(Mutex::new(None)), cancelled: Arc::new(Default::default()) };
        execute(st, ctx, tx);
        let msgs: Vec<Msg> = rx.try_iter().collect();
        let events: Vec<&Event> = msgs.iter().filter_map(|m| if let Msg::Event(e) = m { Some(e) } else { None }).collect();
        let lines: Vec<&str> = msgs.iter().filter_map(|m| if let Msg::Line { line, .. } = m { Some(line.as_str()) } else { None }).collect();
        assert!(lines.contains(&"hello") && lines.contains(&"world") && !lines.contains(&"never"));
        // handoff from programmer to logician carries the logician's why
        assert!(events.iter().any(|e| e.from == "agent:programmer" && e.to == "agent:logician" && e.why == "first" && e.what.contains("passed") && e.what.contains("next: Fail")));
        // a step start reads as an assignment: requester → specialist
        assert!(events.iter().any(|e| e.from == "user:max" && e.to == "agent:logician" && e.status == "start"));
        // failure goes to the fixer
        assert!(events.iter().any(|e| e.from == "agent:logician" && e.to == "agent:programmer" && e.status == "error"));
        // denial carries the graph's reason
        assert!(events.iter().any(|e| e.from == "agent:security" && e.status == "denied" && e.why.contains("lacks X")));
        // summary names both problems, addressed to the requester
        let last = events.last().unwrap();
        assert_eq!((last.from.as_str(), last.to.as_str()), ("agent:optimization", "user:max"));
        assert!(last.what.contains("Fail") && last.what.contains("Refused"), "{}", last.what);
        assert!(last.what.starts_with("X: 1 passed, 1 failed, 1 refused"), "{}", last.what);
        assert!(matches!(msgs.last(), Some(Msg::RunDone { status, .. }) if status == "warn"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
