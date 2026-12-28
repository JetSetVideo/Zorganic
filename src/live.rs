//! Who is working right now, and how far along each plan is.
//!
//! Sources, all read-only:
//! - **Hermes**: `~/.hermes/state.db`. A row in `session_turn_leases` that has
//!   not expired is a turn in progress; sessions with source `subagent` and no
//!   end are its subagents; the last `todo_list` result is its task list.
//! - **Claude Code**: `~/.claude/sessions/<pid>.json` (busy and alive) and
//!   `~/.claude/projects/<folder>/<session>/subagents/*.meta.json`.
//! - **Checklists**: `- [ ]` / `- [x]` lines in the Markdown files of a project.
//!
//! [`snapshot`] never blocks: it returns the last answer and refreshes it on a
//! background thread. Runs started by Zorganic itself are added by `serve/home.rs`.

use crate::json::{self, Json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REFRESH: Duration = Duration::from_secs(3);
const FILES_REFRESH: Duration = Duration::from_secs(120);
/// A subagent that said nothing for this long is treated as gone.
const QUIET_SECS: u64 = 30 * 60;
/// Subagents never run for longer than this; older open rows are leftovers.
const MAX_AGE_SECS: u64 = 12 * 3600;
/// A running step never shows more than this: only its end proves it is done.
pub const RUNNING_CAP: f64 = 0.95;
const MAX_CHECKLISTS: usize = 12;
const MAX_TASKS: usize = 200;
const MD_MAX_BYTES: u64 = 400_000;
const SKIP: [&str; 13] = ["node_modules", "dist", "target", "artifacts", "vendor", "build", "coverage", "out", "generated", "public", "venv", "__pycache__", "archive"];

// ───────────────────────────── model ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Task {
    pub title: String,
    /// done · running · todo · blocked · skipped
    pub status: String,
    /// Agent id, or empty.
    pub who: String,
    /// 0–1
    pub progress: f64,
    /// Share of the plan this task stands for (minutes, or 1 each).
    pub weight: f64,
    pub depth: u8,
    pub start: u64,
    pub end: u64,
    pub note: String,
}

impl Task {
    pub fn new(title: &str, status: &str) -> Task {
        let progress = match status {
            "done" | "skipped" => 1.0,
            "running" => 0.5,
            _ => 0.0,
        };
        Task { title: title.trim().chars().take(240).collect(), status: status.into(), progress, weight: if status == "skipped" { 0.0 } else { 1.0 }, ..Task::default() }
    }
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("title", Json::str(&self.title)),
            ("status", Json::str(&self.status)),
            ("who", Json::str(&self.who)),
            ("progress", round(self.progress)),
            ("depth", Json::Num(self.depth as f64)),
            ("start", Json::Num(self.start as f64)),
            ("end", Json::Num(self.end as f64)),
            ("note", Json::str(&self.note)),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Agent {
    pub id: String,
    /// Id of the agent that started it; empty for a main agent.
    pub parent: String,
    /// hermes · claude · relay · pipeline · duo · swarm
    pub kind: String,
    /// Graph id ("agent:programmer") when it is one of Zorganic's agents.
    pub agent: String,
    pub name: String,
    pub what: String,
    pub doing: String,
    pub model: String,
    /// Folder of the project, or empty.
    pub project: String,
    /// The project was worked out from the files it touches.
    pub guessed: bool,
    pub started: u64,
    /// Expected end, 0 = unknown.
    pub until: u64,
    pub pid: i32,
    pub cwd: String,
    pub tasks: Vec<Task>,
}

impl Agent {
    pub fn to_json(&self, now: u64) -> Json {
        let progress = if !self.tasks.is_empty() {
            round(progress(&self.tasks))
        } else if self.until > self.started {
            round(time_progress(self.started, self.until - self.started, now))
        } else {
            Json::Null
        };
        Json::obj(vec![
            ("id", Json::str(&self.id)),
            ("parent", Json::str(&self.parent)),
            ("kind", Json::str(&self.kind)),
            ("agent", Json::str(&self.agent)),
            ("name", Json::str(&self.name)),
            ("what", Json::str(&self.what)),
            ("doing", Json::str(&self.doing)),
            ("model", Json::str(&self.model)),
            ("project", Json::str(&self.project)),
            ("guessed", Json::Bool(self.guessed)),
            ("started", Json::Num(self.started as f64)),
            ("until", Json::Num(self.until as f64)),
            ("progress", progress),
        ])
    }
}

/// A Markdown file that is really a plan.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Checklist {
    pub title: String,
    pub path: String,
    pub project: String,
    pub changed: u64,
    pub tasks: Vec<Task>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ready: bool,
    pub agents: Vec<Agent>,
    pub checklists: Vec<Checklist>,
}

fn round(v: f64) -> Json {
    Json::Num((v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0)
}

// ───────────────────────────── estimates ─────────────────────────────

/// Weighted mean of the tasks. A task that has subtasks counts through them.
pub fn progress(tasks: &[Task]) -> f64 {
    let (mut done, mut all) = (0.0, 0.0);
    for (i, t) in tasks.iter().enumerate() {
        if tasks.get(i + 1).is_some_and(|n| n.depth > t.depth) {
            continue;
        }
        done += t.weight * t.progress;
        all += t.weight;
    }
    if all > 0.0 { done / all } else if tasks.is_empty() { 0.0 } else { 1.0 }
}

/// Estimate from the time box: the share of it that is used.
pub fn time_progress(started: u64, length: u64, now: u64) -> f64 {
    (now.saturating_sub(started) as f64 / length.max(1) as f64).min(RUNNING_CAP)
}

// ───────────────────────────── parsing (pure) ─────────────────────────────

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}
fn n(j: &Json, k: &str) -> f64 {
    j.get(k).and_then(Json::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0)
}
fn rows(j: Json) -> Vec<Json> {
    if let Json::Arr(v) = j { v } else { Vec::new() }
}

/// Session that holds a lease: `pid=1:pidns=2:turn=<session>:<session>:…`.
fn lease_session<'a>(holder: &'a str, conversation: &'a str) -> &'a str {
    holder.split(':').find_map(|p| p.strip_prefix("turn=")).filter(|t| !t.is_empty()).unwrap_or(conversation)
}
fn lease_pid(holder: &str) -> i32 {
    holder.split(':').find_map(|p| p.strip_prefix("pid=")).and_then(|p| p.parse().ok()).unwrap_or(0)
}

/// The result of a `todo_list` call, subtasks under their parent.
pub fn todo_tasks(text: &str) -> Vec<Task> {
    let Some(Json::Arr(v)) = json::parse(text).ok().and_then(|j| j.get("todos").cloned()) else { return Vec::new() };
    fn put(v: &[Json], parent: &str, depth: u8, out: &mut Vec<Task>) {
        for t in v.iter().filter(|t| s(t, "parent") == parent) {
            if out.len() >= MAX_TASKS {
                return;
            }
            let status = match s(t, "status") {
                "completed" => "done",
                "in_progress" => "running",
                "cancelled" => "skipped",
                _ => "todo",
            };
            out.push(Task { depth, ..Task::new(s(t, "content"), status) });
            if !s(t, "id").is_empty() && depth < 4 {
                put(v, s(t, "id"), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    put(&v, "", 0, &mut out);
    if out.is_empty() { v.iter().take(MAX_TASKS).map(|t| Task::new(s(t, "content"), if s(t, "status") == "completed" { "done" } else { "todo" })).collect() } else { out }
}

/// Folder most often named in an agent's recent calls (newest first).
/// `projects` are absolute paths; `~/x` and `/home/me/x` both count.
pub fn guess_project(calls: &[&str], projects: &[String], home: &str) -> Option<String> {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let score = |p: &String| -> usize {
        let needle = p.strip_prefix(home).unwrap_or(p).trim_start_matches('/');
        if needle.is_empty() {
            return 0;
        }
        calls
            .iter()
            .enumerate()
            .map(|(age, t)| {
                let hit = t.match_indices(needle).any(|(i, _)| !t[..i].chars().next_back().is_some_and(part) && !t[i + needle.len()..].chars().next().is_some_and(part));
                if hit { calls.len() - age } else { 0 }
            })
            .sum()
    };
    projects.iter().map(|p| (score(p), p)).filter(|x| x.0 > 0).max_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len()))).map(|x| x.1.clone())
}

/// The project that contains `dir`, if any (the deepest one).
fn project_of(dir: &str, projects: &[String]) -> Option<String> {
    projects.iter().filter(|p| dir == p.as_str() || dir.strip_prefix(p.as_str()).is_some_and(|r| r.starts_with('/'))).max_by_key(|p| p.len()).cloned()
}

/// Tick boxes of a Markdown text; `None` when it is not a plan with open work.
pub fn checklist(text: &str) -> Option<(String, Vec<Task>)> {
    let mut title = String::new();
    let mut tasks = Vec::new();
    let mut code = false;
    for l in text.lines() {
        let t = l.trim_start();
        if t.starts_with("```") {
            code = !code;
        }
        if code {
            continue;
        }
        if title.is_empty() && t.starts_with("# ") {
            title = plain(&t[2..]);
        }
        let Some(r) = t.strip_prefix("- [").or_else(|| t.strip_prefix("* [")) else { continue };
        let (done, rest) = match (r.get(..2), r.get(2..)) {
            (Some(" ]"), Some(rest)) => (false, rest),
            (Some("x]" | "X]"), Some(rest)) => (true, rest),
            _ => continue,
        };
        if tasks.len() < MAX_TASKS && !rest.trim().is_empty() {
            let indent = l.len() - t.len();
            tasks.push(Task { depth: (indent / 2).min(3) as u8, ..Task::new(&plain(rest), if done { "done" } else { "todo" }) });
        }
    }
    (tasks.len() >= 3 && tasks.iter().any(|t| t.status == "todo")).then_some((title, tasks))
}

/// Markdown emphasis and links reduced to their words.
fn plain(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t.trim();
    while let Some(i) = rest.find("](") {
        let Some(e) = rest[i..].find(')') else { break };
        out.push_str(&rest[..i]);
        rest = &rest[i + e + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace(['`', '['], "").trim().to_string()
}

// ───────────────────────────── Hermes ─────────────────────────────

/// Only characters Hermes uses in session ids: safe inside an SQL literal.
fn sql_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 160 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c))
}

fn hermes(now: u64, projects: &[String], home: &str) -> Vec<Agent> {
    let sql = crate::hub::sqlite_json;
    let leases: Vec<(String, String, u64)> = rows(sql(&format!("select conversation_id as c, holder as h, acquired_at as t from session_turn_leases where expires_at > {now}")))
        .iter()
        .filter(|r| lease_alive(s(r, "h")))
        .map(|r| (s(r, "c").to_string(), lease_session(s(r, "h"), s(r, "c")).to_string(), n(r, "t") as u64))
        .filter(|l| sql_id(&l.0) && sql_id(&l.1))
        .collect();
    let quoted = leases.iter().map(|l| format!("'{}'", l.1)).collect::<Vec<_>>().join(",");
    let sessions = rows(sql(&format!(
        "select id, source, coalesce(parent_session_id,'') as parent, coalesce(model,'') as model, substr(coalesce(title,''),1,200) as title, coalesce(cwd,'') as cwd, \
         substr(coalesce(last_activity_description,''),1,160) as doing, started_at as t from sessions \
         where id in ({quoted}) or (source = 'subagent' and ended_at is null and started_at > {} and coalesce(last_activity_at, started_at) > {})",
        now.saturating_sub(MAX_AGE_SECS),
        now.saturating_sub(QUIET_SECS)
    )));
    // Every id below goes into an SQL literal: keep only the safe ones.
    let sessions: Vec<Json> = sessions.into_iter().filter(|r| sql_id(s(r, "id"))).collect();
    if sessions.is_empty() {
        return Vec::new();
    }
    let ids = sessions.iter().map(|r| s(r, "id")).map(|i| format!("'{i}'")).collect::<Vec<_>>().join(",");
    let todos = rows(sql(&format!("select session_id as id, content as c from messages where id in (select max(id) from messages where session_id in ({ids}) and tool_name in ('todo','todo_list') group by session_id)")));
    let goals = rows(sql(&format!("select json_extract(record_json,'$.session_id') as id, substr(json_extract(record_json,'$.goal'),1,300) as g from resumable_subagents where created_at > {}", now.saturating_sub(MAX_AGE_SECS))));
    let mut out = Vec::new();
    for r in &sessions {
        let id = s(r, "id");
        let sub = s(r, "source") == "subagent";
        let lease = leases.iter().find(|l| l.1 == id);
        let (mut project, mut guessed) = (project_of(s(r, "cwd"), projects), false);
        if project.is_none() {
            let calls = rows(sql(&format!("select substr(coalesce(tool_calls,content,''),1,3000) as t from messages where session_id = '{id}' and (tool_calls is not null or role = 'user') order by id desc limit 14")));
            project = guess_project(&calls.iter().map(|c| s(c, "t")).collect::<Vec<_>>(), projects, home);
            guessed = project.is_some();
        }
        let goal = goals.iter().find(|g| s(g, "id") == id).map(|g| s(g, "g").to_string());
        let what = goal.filter(|g| !g.is_empty()).or_else(|| Some(s(r, "title").to_string()).filter(|t| !t.is_empty())).unwrap_or_else(|| {
            // A new session has no title yet: use the owner's own words.
            let first = rows(sql(&format!("select substr(content,1,200) as t from messages where session_id = '{id}' and role = 'user' order by id desc limit 1")));
            first.first().map(|m| s(m, "t").lines().next().unwrap_or("").to_string()).unwrap_or_default()
        });
        out.push(Agent {
            id: format!("h:{id}"),
            // A turn's lease may name the first session of a long conversation.
            parent: if sub { format!("h:{}", leases.iter().find(|l| l.0 == s(r, "parent")).map_or(s(r, "parent"), |l| l.1.as_str())) } else { String::new() },
            kind: "hermes".into(),
            name: if sub { "Subagent".into() } else { "Hermes".into() },
            what,
            doing: s(r, "doing").to_string(),
            model: s(r, "model").to_string(),
            project: project.unwrap_or_default(),
            guessed,
            started: lease.map_or(n(r, "t") as u64, |l| l.2),
            tasks: todos.iter().find(|t| s(t, "id") == id).map(|t| todo_tasks(s(t, "c"))).unwrap_or_default(),
            cwd: s(r, "cwd").to_string(),
            ..Agent::default()
        });
    }
    out
}

// ───────────────────────────── Claude Code ─────────────────────────────

/// Is the process alive, and still the same one (`start` = kernel start tick)?
fn alive(pid: i32, start: &str) -> bool {
    if pid <= 0 {
        return false;
    }
    if !Path::new("/proc/self").exists() {
        return true; // no /proc (macOS): trust the file
    }
    let Ok(t) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    // Field 22, counted after the command name, which may contain spaces.
    start.is_empty() || t.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(19)).is_some_and(|v| v == start)
}

/// Is the Hermes process behind a lease still there? A crash leaves the lease
/// until it expires, and its number may already belong to another program.
fn lease_alive(holder: &str) -> bool {
    let theirs = holder.split(':').find_map(|p| p.strip_prefix("pidns=")).unwrap_or("");
    let ours = std::fs::read_link("/proc/self/ns/pid").map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !theirs.is_empty() && !ours.is_empty() && ours != format!("pid:[{theirs}]") {
        return true; // another container: only the expiry can tell
    }
    let pid = lease_pid(holder);
    alive(pid, "") && std::fs::read(format!("/proc/{pid}/cmdline")).map_or(true, |c| String::from_utf8_lossy(&c).to_ascii_lowercase().contains("hermes"))
}

/// Claude Code's folder name for a working directory.
fn claude_slug(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn unix(t: std::io::Result<SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn claude(dir: &Path, now: u64, projects: &[String]) -> Vec<Agent> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir.join("sessions")).into_iter().flatten().flatten() {
        if e.path().extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Some(j) = std::fs::read_to_string(e.path()).ok().and_then(|t| json::parse(&t).ok()) else { continue };
        let pid = n(&j, "pid") as i32;
        let pid = if pid > 0 { pid } else { s(&j, "pid").parse().unwrap_or(0) };
        // Hermes drives Claude Code itself: those turns are already listed as Hermes.
        if s(&j, "status") != "busy" || s(&j, "entrypoint") == "hermes-agent" || !alive(pid, s(&j, "procStart")) {
            continue;
        }
        let (cwd, session) = (s(&j, "cwd").to_string(), s(&j, "sessionId"));
        let id = format!("c:{session}");
        let project = project_of(&cwd, projects).unwrap_or_default();
        let busy = n(&j, "statusUpdatedAt").max(n(&j, "startedAt")) as u64 / 1000;
        for m in std::fs::read_dir(dir.join("projects").join(claude_slug(&cwd)).join(session).join("subagents")).into_iter().flatten().flatten() {
            let p = m.path();
            let Some(stem) = p.file_name().and_then(|f| f.to_str()).and_then(|f| f.strip_suffix(".meta.json")) else { continue };
            let Some(meta) = std::fs::read_to_string(&p).ok().and_then(|t| json::parse(&t).ok()) else { continue };
            let log = std::fs::metadata(p.with_file_name(format!("{stem}.jsonl"))).ok();
            let last = log.as_ref().map_or(0, |l| unix(l.modified()));
            if meta.get("finished").and_then(Json::as_bool) == Some(true) || last + QUIET_SECS < now {
                continue;
            }
            let started = log.map_or(last, |l| unix(l.created().or_else(|_| l.modified())));
            out.push(Agent { id: format!("c:{stem}"), parent: id.clone(), kind: "claude".into(), name: s(&meta, "agentType").replace('-', " "), what: s(&meta, "description").into(), model: s(&meta, "model").into(), project: project.clone(), started, cwd: cwd.clone(), ..Agent::default() });
        }
        let named = !s(&j, "name").is_empty() && s(&j, "nameSource") != "derived";
        out.push(Agent { id, kind: "claude".into(), name: "Claude Code".into(), what: if named { s(&j, "name").into() } else { cwd.rsplit('/').next().unwrap_or("").into() }, project, started: busy, pid, cwd, ..Agent::default() });
    }
    out
}

// ───────────────────────────── checklists ─────────────────────────────

/// Guides also use tick boxes; those are instructions, not work to do.
fn is_plan_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".md") && !["contributing", "deploy", "docker", "install", "template", "changelog", "security", "release"].iter().any(|w| n.contains(w))
}

fn checklists(projects: &[String]) -> Vec<Checklist> {
    fn walk(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let name = e.file_name().to_string_lossy().into_owned();
            match e.file_type() {
                Ok(t) if t.is_dir() && depth > 0 && !name.starts_with('.') && !SKIP.contains(&name.as_str()) => walk(&e.path(), depth - 1, budget, out),
                Ok(t) if t.is_file() && is_plan_file(&name) => out.push(e.path()),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for p in projects {
        let mut files = Vec::new();
        walk(Path::new(p), 3, &mut 3000, &mut files);
        for f in files {
            let Ok(m) = std::fs::metadata(&f) else { continue };
            if m.len() > MD_MAX_BYTES {
                continue;
            }
            let Some((title, tasks)) = std::fs::read_to_string(&f).ok().and_then(|t| checklist(&t)) else { continue };
            let name = f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(Checklist { title: if title.is_empty() { name } else { title }, path: f.to_string_lossy().into_owned(), project: p.clone(), changed: unix(m.modified()), tasks });
        }
    }
    out.sort_by(|a, b| b.changed.cmp(&a.changed));
    out.truncate(MAX_CHECKLISTS);
    out
}

// ───────────────────────────── cache ─────────────────────────────

struct Cache {
    at: Option<Instant>,
    files_at: Option<Instant>,
    /// Since when a refresh runs; a lost one is replaced after a minute.
    busy: Option<Instant>,
    data: Snapshot,
}
static CACHE: Mutex<Cache> = Mutex::new(Cache { at: None, files_at: None, busy: None, data: Snapshot { ready: false, agents: Vec::new(), checklists: Vec::new() } });

/// Latest answer, refreshed in the background. `projects`: every folder;
/// `active`: the ones whose checklists count as plans.
pub fn snapshot(projects: Vec<String>, active: Vec<String>) -> Snapshot {
    let Ok(mut c) = CACHE.lock() else { return Snapshot::default() };
    if c.busy.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) && c.at.is_none_or(|t| t.elapsed() > REFRESH) {
        c.busy = Some(Instant::now());
        let files = c.files_at.is_none_or(|t| t.elapsed() > FILES_REFRESH);
        let run = move || {
            let home = std::env::var("HOME").unwrap_or_default();
            let now = crate::config::unix_now();
            let mut agents = hermes(now, &projects, &home);
            agents.extend(claude(&Path::new(&home).join(".claude"), now, &projects));
            if let Ok(mut c) = CACHE.lock() {
                c.data.agents = agents;
                c.data.ready = true;
            }
            // Reading every Markdown file can take seconds: never hold the agents back.
            let lists = files.then(|| checklists(&active));
            if let Ok(mut c) = CACHE.lock() {
                if let Some(l) = lists {
                    c.data.checklists = l;
                    c.files_at = Some(Instant::now());
                }
                c.at = Some(Instant::now());
                c.busy = None;
            }
        };
        if std::thread::Builder::new().name("zorganic-live".into()).spawn(run).is_err() {
            c.busy = None;
        }
    }
    c.data.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_weighted_and_counts_subtasks_once() {
        let t = |st: &str, w: f64, d: u8| Task { weight: w, depth: d, ..Task::new("t", st) };
        assert_eq!(progress(&[]), 0.0);
        assert_eq!(progress(&[t("done", 30.0, 0), t("todo", 10.0, 0)]), 0.75);
        // the parent is not counted on top of its two subtasks
        assert_eq!(progress(&[t("todo", 1.0, 0), t("done", 1.0, 1), t("todo", 1.0, 1)]), 0.5);
        assert_eq!(progress(&[t("done", 1.0, 0), Task::new("x", "skipped")]), 1.0, "a skipped task does not hold the plan back");
        assert_eq!(time_progress(100, 200, 150), 0.25);
        assert_eq!(time_progress(100, 200, 9000), RUNNING_CAP, "time alone never finishes a task");
    }

    #[test]
    fn todo_lists_nest_under_their_parent() {
        let v = todo_tasks(r#"{"todos":[{"id":"1","content":"A","status":"in_progress"},{"id":"2","content":"B","status":"pending"},{"id":"1a","content":"A1","status":"completed","parent":"1"},{"id":"3","content":"C","status":"cancelled"}]}"#);
        assert_eq!(v.iter().map(|t| (t.title.as_str(), t.status.as_str(), t.depth)).collect::<Vec<_>>(), vec![("A", "running", 0), ("A1", "done", 1), ("B", "todo", 0), ("C", "skipped", 0)]);
        assert_eq!(progress(&v), 0.5);
        assert!(todo_tasks("[pruned]").is_empty());
        assert_eq!(todo_tasks(r#"{"todos":[{"id":"2","content":"B","status":"pending","parent":"gone"}]}"#).len(), 1, "an orphan is still shown");
    }

    #[test]
    fn lease_holder_names_the_live_session() {
        let h = "pid=48168:pidns=4026531836:turn=20261227_1_ab:20261227_1_ab:f49:platform=cli";
        assert_eq!((lease_session(h, "local-1"), lease_pid(h)), ("20261227_1_ab", 48168));
        assert_eq!(lease_session("odd", "local-1"), "local-1");
        let ns = std::fs::read_link("/proc/self/ns/pid").map(|p| p.to_string_lossy().replace("pid:[", "").replace(']', "")).unwrap_or_default();
        assert!(ns.is_empty() || !lease_alive(&format!("pid={}:pidns={ns}:turn=x", 2147483000)), "a dead process holds nothing");
        assert!(ns.is_empty() || lease_alive("pid=2147483000:pidns=1:turn=x"), "another container is judged by its expiry");
        assert!(sql_id("local-15ad_x:1") && !sql_id("a' or 1=1") && !sql_id(""));
    }

    #[test]
    fn project_is_guessed_from_recent_calls() {
        let p: Vec<String> = ["/home/me/Desktop/App", "/home/me/Desktop/App-Server", "/home/me/Desktop/Other"].map(String::from).into();
        let g = |c: &[&str]| guess_project(c, &p, "/home/me");
        assert_eq!(g(&["cd ~/Desktop/App; ls"]).as_deref(), Some("/home/me/Desktop/App"));
        assert_eq!(g(&["cat /home/me/Desktop/App-Server/x"]).as_deref(), Some("/home/me/Desktop/App-Server"));
        assert_eq!(g(&["~/Desktop/Other/a", "~/Desktop/App/b", "nothing"]).as_deref(), Some("/home/me/Desktop/Other"), "newer calls weigh more");
        assert_eq!(g(&["ls /tmp"]), None);
        assert_eq!(project_of("/home/me/Desktop/App/src", &p).as_deref(), Some("/home/me/Desktop/App"));
        assert_eq!(project_of("/home/me/Desktop/App-Server", &p).as_deref(), Some("/home/me/Desktop/App-Server"));
        assert_eq!(project_of("/home/me", &p), None);
    }

    #[test]
    fn checklists_need_open_boxes_and_ignore_code() {
        let (t, v) = checklist("# My **plan**\n- [x] one\n  - [ ] two [link](http://x)\n* [X] three\n```\n- [ ] not me\n```\n- [é] odd\n").unwrap();
        assert_eq!((t.as_str(), v.len(), v[1].title.as_str(), v[1].depth), ("My plan", 3, "two link", 1));
        assert!(checklist("- [x] a\n- [x] b\n- [x] c").is_none(), "a finished list is not a plan");
        assert!(checklist("- [ ] a").is_none());
        assert!(is_plan_file("Todo.md") && !is_plan_file("CONTRIBUTING.md") && !is_plan_file("a.txt"));
    }

    #[test]
    fn claude_sessions_and_their_open_subagents() {
        let d = std::env::temp_dir().join(format!("zorg-live-{}", std::process::id()));
        let subs = d.join("projects/-w-App/s1/subagents");
        std::fs::create_dir_all(&subs).unwrap();
        std::fs::create_dir_all(d.join("sessions")).unwrap();
        let me = std::process::id();
        let put = |f: &str, extra: &str| std::fs::write(d.join("sessions").join(f), format!(r#"{{"pid":{me},"sessionId":"s1","cwd":"/w/App","startedAt":5000,"status":"busy"{extra}}}"#)).unwrap();
        put("1.json", "");
        put("2.json", r#","entrypoint":"hermes-agent""#);
        std::fs::write(d.join("sessions/3.json"), r#"{"pid":2147483000,"sessionId":"s3","cwd":"/w","status":"busy"}"#).unwrap();
        for (n, fin) in [("a", ""), ("b", r#","finished":true"#)] {
            std::fs::write(subs.join(format!("agent-{n}.meta.json")), format!(r#"{{"agentType":"general-purpose","description":"Count {n}"{fin}}}"#)).unwrap();
            std::fs::write(subs.join(format!("agent-{n}.jsonl")), "{}").unwrap();
        }
        let v = claude(&d, crate::config::unix_now(), &["/w/App".into()]);
        assert_eq!(v.len(), 2, "{v:?}");
        assert_eq!((v[0].parent.as_str(), v[0].what.as_str(), v[0].name.as_str()), ("c:s1", "Count a", "general purpose"));
        assert_eq!((v[1].id.as_str(), v[1].project.as_str(), v[1].started), ("c:s1", "/w/App", 5));
        let _ = std::fs::remove_dir_all(d);
    }
}
