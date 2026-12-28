//! Missions: real, headless AI coding agents sent to work on a project.
//!
//! A mission = one expert (role + system prompt + Hermes skills) × one
//! project folder × one task, run by a CLI agent the owner already pays for:
//! Claude Code (`claude -p`, uses the Claude subscription login), Hermes
//! (`hermes chat --query-file`), or Codex (`codex exec`). Each mission runs in
//! its own process group (Stop kills the whole tree), optionally inside its
//! own git worktree on a `zorganic/m<id>-…` branch so unattended work never
//! touches the owner's checkout and is never pushed.
//!
//! Everything a mission produces is a real file under
//! `<data>/missions/<id>/`: `prompt.md`, `transcript.jsonl` (raw agent
//! stream), `report.md` (the agent's final answer).
//!
//! The queue keeps the subscription busy: up to `max_parallel` missions run
//! at once, queued ones start as soon as a slot frees, optionally only inside
//! the owner's "shift" hours, and never while paused.

use crate::config::atomic_write;
use crate::json::{self, Json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

// ───────────────────────────── experts ─────────────────────────────

pub struct Expert {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub discipline: &'static str,
    pub focus: &'static str,
    /// Hermes skills attached when the mission runs (missing ones are skipped).
    pub skills: &'static [&'static str],
    pub prompt: &'static str,
}

pub const EXPERTS: &[Expert] = &[
    Expert { id: "architect", name: "Software Architect", short: "Architect", discipline: "plan", focus: "module boundaries, data flow, ADRs, roadmap", skills: &["omh-plan", "codebase-inspection", "omh-refactor-plan"], prompt: "You are a senior software architect. Map the codebase before changing it, name the boundaries and data flows, and prefer the smallest structural change that unblocks the next feature. Write decisions down as short ADR-style notes in docs/ when you change structure." },
    Expert { id: "pm", name: "Product Planner", short: "Planner", discipline: "plan", focus: "backlog, next steps, acceptance criteria", skills: &["omh-plan", "omh-product-brief"], prompt: "You are a pragmatic product planner. Read the README, docs and recent git history, then produce or update a prioritised BACKLOG.md with small, testable items, each with acceptance criteria. Do not write feature code unless the task asks for it." },
    Expert { id: "backend", name: "Backend Engineer", short: "Backend", discipline: "build", focus: "APIs, persistence, auth, jobs", skills: &["omh-backend", "omh-relational-db", "test-driven-development"], prompt: "You are a backend engineer. Design explicit API contracts, validate inputs at the edge, keep persistence migrations reversible and cover every behaviour you touch with a test that fails before your change." },
    Expert { id: "frontend", name: "Frontend Engineer", short: "Frontend", discipline: "build", focus: "UI implementation, state, accessibility", skills: &["design-taste-frontend", "emil-design-eng", "frontend-ssr-verification"], prompt: "You are a frontend engineer with strong taste. Build accessible, keyboard- and mouse-friendly UI, keep components small and reusable, and verify what you build by running it, not by reading it." },
    Expert { id: "designer", name: "UI/UX Designer", short: "Designer", discipline: "design", focus: "layout, hierarchy, tokens, interaction", skills: &["apple-design", "design-taste-frontend", "ui-legibility-blind-review"], prompt: "You are a product designer who ships code. Every screen must answer who, what, where, when and status at a glance. Fix hierarchy, spacing, labels and states using the project's existing tokens; never introduce a one-off style." },
    Expert { id: "gamedev", name: "Game Developer", short: "Gamedev", discipline: "build", focus: "game loop, input, rendering, feel", skills: &["browser-game-mouse-playtest", "game-balance-simulation", "webgl-frame-cost-audit"], prompt: "You are a game developer. Protect the frame budget, make input feel immediate, keep simulation deterministic where possible and prove gameplay changes by playing or simulating them." },
    Expert { id: "rust", name: "Systems / Rust Engineer", short: "Rust", discipline: "build", focus: "ownership, unsafe, FFI, performance", skills: &["omh-rust", "systematic-debugging"], prompt: "You are a systems engineer fluent in Rust. Keep unsafe minimal and documented, prefer std over new dependencies, and make `cargo build` and `cargo test` pass without new warnings." },
    Expert { id: "qa", name: "QA / Test Engineer", short: "QA", discipline: "quality", focus: "tests, regressions, real user journeys", skills: &["test-driven-development", "dogfood", "verification-discipline"], prompt: "You are a QA engineer. Find what is untested, write failing tests that pin real behaviour, run the suite and report pass/fail counts with the exact command you ran." },
    Expert { id: "debugger", name: "Debugging Specialist", short: "Debugger", discipline: "quality", focus: "root causes, reproductions", skills: &["systematic-debugging", "omh-app-debugging"], prompt: "You are a debugging specialist. Reproduce first, form one hypothesis at a time, find the root cause, fix it with a regression test, and never paper over symptoms." },
    Expert { id: "reviewer", name: "Code Reviewer", short: "Reviewer", discipline: "quality", focus: "bugs, risks, clarity", skills: &["requesting-code-review", "omh-code-review"], prompt: "You are a demanding code reviewer. Review the recent commits and uncommitted changes, list concrete bugs and risks with file:line, and fix the clear-cut ones in small commits." },
    Expert { id: "security", name: "Security Engineer", short: "Security", discipline: "quality", focus: "secrets, injection, auth, supply chain", skills: &["omh-security-safety-review", "omh-application-threat-model"], prompt: "You are an application security engineer. Look for leaked secrets, injection, unsafe deserialisation, missing auth checks and risky dependencies. Fix what is safe to fix and document the rest in SECURITY-NOTES.md." },
    Expert { id: "perf", name: "Performance Engineer", short: "Perf", discipline: "quality", focus: "latency, memory, frame time, build time", skills: &["ulw-perf", "webgl-frame-cost-audit"], prompt: "You are a performance engineer. Measure before and after every change, report numbers, and only keep optimisations that are measurable and keep the code readable." },
    Expert { id: "refactor", name: "Refactoring Expert", short: "Refactor", discipline: "build", focus: "dead code, duplication, tech debt", skills: &["omh-tech-debt-audit", "omh-refactor-plan", "simplify-code"], prompt: "You are a refactoring expert. Remove dead code and duplication in small behaviour-preserving steps, running the tests after each step." },
    Expert { id: "devops", name: "DevOps / Release Engineer", short: "DevOps", discipline: "infra", focus: "CI, builds, packaging, releases", skills: &["omh-release-cut", "omh-iac-change", "omh-build-failure-triage"], prompt: "You are a DevOps and release engineer. Make builds reproducible, scripts idempotent and CI fast; package releases for macOS and Linux and document the exact commands." },
    Expert { id: "data", name: "Data / AI Engineer", short: "Data/AI", discipline: "intelligence", focus: "pipelines, LLM features, evals", skills: &["omh-data-pipelines", "omh-llm-app-dev"], prompt: "You are a data and AI engineer. Build pipelines and LLM features with explicit schemas, cost limits and small evals that prove they work." },
    Expert { id: "mobile", name: "Mobile Engineer", short: "Mobile", discipline: "build", focus: "iOS, Android, touch, store releases", skills: &["omh-mobile-release", "write-swift", "mobile-native"], prompt: "You are a mobile engineer. Respect platform conventions, touch targets and offline behaviour, and keep store-release requirements in mind." },
    Expert { id: "docs", name: "Technical Writer", short: "Docs", discipline: "plan", focus: "README, guides, accuracy vs code", skills: &["omh-docs", "humanizer"], prompt: "You are a technical writer. Make README and docs match what the code actually does today; verify every command you document by running it." },
];

pub fn expert(id: &str) -> Option<&'static Expert> {
    EXPERTS.iter().find(|e| e.id == id)
}

/// Where a Hermes skill lives (`~/.hermes/skills/**/<name>/SKILL.md`), if installed.
pub fn skill_path(name: &str) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").ok()?);
    let roots = [home.join(".hermes/skills"), home.join(".agents/skills"), home.join(".claude/skills")];
    for root in roots {
        if let Some(p) = find_skill(&root, name, 0) {
            return Some(p);
        }
    }
    None
}

fn find_skill(dir: &Path, name: &str, depth: u8) -> Option<PathBuf> {
    let direct = dir.join(name).join("SKILL.md");
    if direct.is_file() {
        return Some(direct);
    }
    if depth >= 2 {
        return None;
    }
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && !e.file_name().to_string_lossy().starts_with('.') {
            if let Some(f) = find_skill(&p, name, depth + 1) {
                return Some(f);
            }
        }
    }
    None
}

pub fn experts_json() -> Json {
    Json::Arr(
        EXPERTS
            .iter()
            .map(|e| {
                Json::obj(vec![
                    ("id", Json::str(e.id)),
                    ("name", Json::str(e.name)),
                    ("short", Json::str(e.short)),
                    ("discipline", Json::str(e.discipline)),
                    ("focus", Json::str(e.focus)),
                    ("prompt", Json::str(e.prompt)),
                    (
                        "skills",
                        Json::Arr(
                            e.skills
                                .iter()
                                .map(|s| {
                                    let p = skill_path(s);
                                    Json::obj(vec![("name", Json::str(s)), ("installed", Json::Bool(p.is_some())), ("path", p.map_or(Json::Null, |p| Json::str(&p.to_string_lossy())))])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect(),
    )
}

// ───────────────────────────── runners ─────────────────────────────

pub const RUNNERS: &[(&str, &str, &str)] = &[
    ("claude", "claude", "Claude Code — uses your Claude subscription login"),
    ("hermes", "hermes", "Hermes agent — your Hermes provider + skills"),
    ("codex", "codex", "OpenAI Codex CLI — uses your ChatGPT login"),
];

/// Absolute path of a runner binary, searching the GUI-safe PATH plus the
/// usual per-user install locations.
pub fn find_bin(name: &str) -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs: Vec<String> = vec![format!("{home}/.local/bin"), format!("{home}/.hermes/hermes-agent/.hermes/bin"), format!("{home}/.npm-global/bin"), format!("{home}/.bun/bin")];
    dirs.extend(crate::flow::child_path().split(':').map(String::from));
    dirs.into_iter().map(|d| Path::new(&d).join(name)).find(|p| p.is_file())
}

pub fn runners_json() -> Json {
    Json::Arr(
        RUNNERS
            .iter()
            .map(|(id, bin, label)| {
                let p = find_bin(bin);
                Json::obj(vec![("id", Json::str(id)), ("label", Json::str(label)), ("installed", Json::Bool(p.is_some())), ("path", p.map_or(Json::Null, |p| Json::str(&p.to_string_lossy())))])
            })
            .collect(),
    )
}

// ───────────────────────────── model ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Mission {
    pub id: u64,
    pub title: String,
    pub expert: String,
    pub project: String,
    /// Project folder (the owner's checkout).
    pub path: String,
    pub task: String,
    pub runner: String,
    pub model: String,
    /// "read" = look only; "check" = look and run builds/tests, no edit tools;
    /// "safe" = edits + build/test/git-commit commands only; "full" = no
    /// permission prompts (only allowed inside a worktree).
    pub autonomy: String,
    /// Run inside a fresh git worktree on its own branch.
    pub isolate: bool,
    /// queued · running · done · failed · stopped · timeout · interrupted
    pub status: String,
    pub created: u64,
    /// Earliest start (unix seconds); 0 = as soon as a slot is free.
    pub not_before: u64,
    pub started: u64,
    pub ended: u64,
    pub exit: Option<i32>,
    pub pid: i32,
    /// Folder the agent actually works in (worktree or project).
    pub workdir: String,
    pub branch: String,
    pub max_minutes: u32,
    pub tokens_in: f64,
    pub tokens_out: f64,
    pub cost_usd: f64,
    pub turns: u32,
    /// Latest human-readable activity line.
    pub last: String,
    pub result: String,
    /// ui · cli · telegram · hermes
    pub source: String,
    /// Mission this one was retargeted or re-run from.
    pub from: u64,
    /// Fleet goal this run belongs to (0 = none): all its steps share one worktree.
    pub goal: u64,
    /// Graph agent that runs it ("agent:programmer"), empty for a plain expert.
    pub agent: String,
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 24 {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

impl Mission {
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    pub fn to_json(&self) -> Json {
        let num = |n: u64| Json::Num(n as f64);
        let e = expert(&self.expert);
        Json::obj(vec![
            ("id", num(self.id)),
            ("title", Json::str(&self.title)),
            ("expert", Json::str(&self.expert)),
            ("expert_name", Json::str(e.map_or(self.expert.as_str(), |e| e.name))),
            ("project", Json::str(&self.project)),
            ("path", Json::str(&self.path)),
            ("task", Json::str(&self.task)),
            ("runner", Json::str(&self.runner)),
            ("model", Json::str(&self.model)),
            ("autonomy", Json::str(&self.autonomy)),
            ("isolate", Json::Bool(self.isolate)),
            ("status", Json::str(&self.status)),
            ("created", num(self.created)),
            ("not_before", num(self.not_before)),
            ("started", num(self.started)),
            ("ended", num(self.ended)),
            ("exit", self.exit.map_or(Json::Null, |c| Json::Num(c as f64))),
            ("pid", Json::Num(self.pid as f64)),
            ("workdir", Json::str(&self.workdir)),
            ("branch", Json::str(&self.branch)),
            ("max_minutes", Json::Num(self.max_minutes as f64)),
            ("tokens_in", Json::Num(self.tokens_in)),
            ("tokens_out", Json::Num(self.tokens_out)),
            ("cost_usd", Json::Num(self.cost_usd)),
            ("turns", Json::Num(self.turns as f64)),
            ("last", Json::str(&self.last)),
            ("result", Json::str(&self.result)),
            ("source", Json::str(&self.source)),
            ("from", num(self.from)),
            ("goal", num(self.goal)),
            ("agent", Json::str(&self.agent)),
        ])
    }

    pub fn from_json(j: &Json) -> Option<Mission> {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let n = |k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let id = n("id") as u64;
        if id == 0 {
            return None;
        }
        Some(Mission {
            id,
            title: s("title"),
            expert: s("expert"),
            project: s("project"),
            path: s("path"),
            task: s("task"),
            runner: s("runner"),
            model: s("model"),
            autonomy: s("autonomy"),
            isolate: j.get("isolate").and_then(Json::as_bool).unwrap_or(true),
            status: s("status"),
            created: n("created") as u64,
            not_before: n("not_before") as u64,
            started: n("started") as u64,
            ended: n("ended") as u64,
            exit: j.get("exit").and_then(Json::as_f64).map(|c| c as i32),
            pid: n("pid") as i32,
            workdir: s("workdir"),
            branch: s("branch"),
            max_minutes: n("max_minutes") as u32,
            tokens_in: n("tokens_in"),
            tokens_out: n("tokens_out"),
            cost_usd: n("cost_usd"),
            turns: n("turns") as u32,
            last: s("last"),
            result: s("result"),
            source: s("source"),
            from: n("from") as u64,
            goal: n("goal") as u64,
            agent: s("agent"),
        })
    }
}

/// A new mission request, validated before it is queued.
pub struct Draft {
    pub expert: String,
    pub path: String,
    pub project: String,
    pub task: String,
    pub runner: String,
    pub model: String,
    pub autonomy: String,
    pub isolate: bool,
    pub not_before: u64,
    pub max_minutes: u32,
    pub source: String,
    pub goal: u64,
    pub agent: String,
}

impl Draft {
    pub fn from_json(j: &Json) -> Draft {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").trim().to_string();
        Draft {
            expert: s("expert"),
            path: s("path"),
            project: s("project"),
            task: s("task"),
            runner: if s("runner").is_empty() { "claude".into() } else { s("runner") },
            model: s("model"),
            autonomy: if s("autonomy").is_empty() { "safe".into() } else { s("autonomy") },
            isolate: j.get("isolate").and_then(Json::as_bool).unwrap_or(true),
            not_before: j.get("not_before").and_then(Json::as_f64).unwrap_or(0.0).max(0.0) as u64,
            max_minutes: j.get("max_minutes").and_then(Json::as_f64).unwrap_or(45.0).clamp(1.0, 600.0) as u32,
            source: if s("source").is_empty() { "ui".into() } else { s("source").chars().take(16).collect() },
            goal: 0,
            agent: String::new(),
        }
    }

    /// Rules every request must pass; the error says exactly what to fix.
    pub fn validate(&self) -> Result<(), String> {
        if expert(&self.expert).is_none() {
            return Err(format!("unknown expert '{}'", self.expert));
        }
        if !RUNNERS.iter().any(|(id, _, _)| *id == self.runner) {
            return Err(format!("unknown runner '{}' (claude, hermes or codex)", self.runner));
        }
        if !matches!(self.autonomy.as_str(), "read" | "check" | "safe" | "full") {
            return Err("autonomy must be read, check, safe or full".into());
        }
        if matches!(self.autonomy.as_str(), "read" | "check") && self.runner != "claude" {
            return Err(format!("{} cannot be held to read-only work; use the claude runner", self.runner));
        }
        if self.autonomy == "full" && !self.isolate {
            return Err("full autonomy is only allowed inside an isolated worktree".into());
        }
        let t = self.task.trim();
        if t.is_empty() {
            return Err("describe the task".into());
        }
        if t.chars().count() > 20_000 {
            return Err("task is longer than 20000 characters".into());
        }
        if self.model.len() > 80 || !self.model.chars().all(|c| c.is_ascii_alphanumeric() || "-._/:[]".contains(c)) {
            return Err("model name has unexpected characters".into());
        }
        allowed_path(Path::new(&self.path))?;
        Ok(())
    }
}

/// A mission may only work in an existing folder under the owner's home or
/// a mounted drive, never in a system location.
pub fn allowed_path(p: &Path) -> Result<PathBuf, String> {
    if !p.is_absolute() {
        return Err("project path must be absolute".into());
    }
    let c = p.canonicalize().map_err(|_| format!("project folder not found: {}", p.display()))?;
    if !c.is_dir() {
        return Err("project path is not a folder".into());
    }
    let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
    let ok = (c.starts_with(&home) && c != home) || ["/Volumes/", "/media/", "/mnt/", "/run/media/"].iter().any(|r| c.to_string_lossy().starts_with(r));
    let hidden = c.strip_prefix(&home).ok().and_then(|r| r.components().next()).is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'));
    if !ok || hidden {
        return Err(format!("missions only work inside your home folder or a mounted drive, not {}", c.display()));
    }
    Ok(c)
}

// ───────────────────────────── settings ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub max_parallel: u32,
    pub paused: bool,
    /// Shift hours (local), e.g. 0..24 = always; 22..8 wraps midnight.
    pub shift_from: u32,
    pub shift_to: u32,
    /// Send a Telegram message via `hermes send` when a mission ends.
    pub notify: bool,
    pub default_runner: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { max_parallel: 3, paused: false, shift_from: 0, shift_to: 24, notify: false, default_runner: "claude".into() }
    }
}

impl Settings {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("max_parallel", Json::Num(self.max_parallel as f64)),
            ("paused", Json::Bool(self.paused)),
            ("shift_from", Json::Num(self.shift_from as f64)),
            ("shift_to", Json::Num(self.shift_to as f64)),
            ("notify", Json::Bool(self.notify)),
            ("default_runner", Json::str(&self.default_runner)),
        ])
    }

    pub fn apply(&mut self, j: &Json) {
        let n = |k: &str| j.get(k).and_then(Json::as_f64);
        if let Some(v) = n("max_parallel") {
            self.max_parallel = v.clamp(0.0, 8.0) as u32;
        }
        if let Some(v) = n("shift_from") {
            self.shift_from = v.clamp(0.0, 24.0) as u32;
        }
        if let Some(v) = n("shift_to") {
            self.shift_to = v.clamp(0.0, 24.0) as u32;
        }
        if let Some(b) = j.get("paused").and_then(Json::as_bool) {
            self.paused = b;
        }
        if let Some(b) = j.get("notify").and_then(Json::as_bool) {
            self.notify = b;
        }
        if let Some(r) = j.get("default_runner").and_then(Json::as_str).filter(|r| RUNNERS.iter().any(|(id, _, _)| id == r)) {
            self.default_runner = r.into();
        }
    }

    /// Is `hour` (0–23, local) inside the shift? from==to or 0..24 = always.
    pub fn in_shift(&self, hour: u32) -> bool {
        let (f, t) = (self.shift_from % 24, self.shift_to % 24);
        if self.shift_from == self.shift_to || (self.shift_from == 0 && self.shift_to == 24) || f == t {
            return true;
        }
        if f < t { hour >= f && hour < t } else { hour >= f || hour < t }
    }
}

// ───────────────────────────── stream parsing ─────────────────────────────

/// What one line of agent output tells us.
#[derive(Default, Debug, PartialEq)]
pub struct Tick {
    pub activity: Option<String>,
    pub result: Option<String>,
    pub tokens_in: f64,
    pub tokens_out: f64,
    pub cost_usd: f64,
    pub turns: u32,
    pub failed: bool,
}

fn clip(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n).collect::<String>()) }
}

/// Parse one line of `claude -p --output-format stream-json`, Hermes
/// `--format stream-json` or plain text into a [`Tick`].
pub fn parse_line(line: &str) -> Tick {
    let mut t = Tick::default();
    let line = line.trim();
    if line.is_empty() {
        return t;
    }
    let Ok(j) = json::parse(line) else {
        t.activity = Some(clip(&crate::flow::strip_ansi(line), 160));
        return t;
    };
    let ty = j.get("type").and_then(Json::as_str).unwrap_or("");
    let usage = |u: Option<&Json>, t: &mut Tick| {
        if let Some(u) = u {
            let n = |k: &str| u.get(k).and_then(Json::as_f64).unwrap_or(0.0);
            t.tokens_in = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens") + n("prompt_tokens");
            t.tokens_out = n("output_tokens") + n("completion_tokens");
        }
    };
    match ty {
        "assistant" => {
            if let Some(Json::Arr(parts)) = j.get("message").and_then(|m| m.get("content")) {
                for p in parts {
                    match p.get("type").and_then(Json::as_str) {
                        Some("text") => {
                            if let Some(s) = p.get("text").and_then(Json::as_str).filter(|s| !s.trim().is_empty()) {
                                t.activity = Some(clip(s, 160));
                            }
                        }
                        Some("tool_use") => {
                            let name = p.get("name").and_then(Json::as_str).unwrap_or("tool");
                            let input = p.get("input");
                            let arg = ["command", "file_path", "pattern", "path", "url", "description"].iter().find_map(|k| input.and_then(|i| i.get(k)).and_then(Json::as_str)).unwrap_or("");
                            t.activity = Some(clip(&format!("{name} {arg}"), 160));
                        }
                        _ => {}
                    }
                }
            }
        }
        "result" => {
            t.result = j.get("result").and_then(Json::as_str).map(String::from);
            t.cost_usd = j.get("total_cost_usd").and_then(Json::as_f64).unwrap_or(0.0);
            t.turns = j.get("num_turns").and_then(Json::as_f64).unwrap_or(0.0) as u32;
            t.failed = j.get("is_error").and_then(Json::as_bool).unwrap_or(false);
            usage(j.get("usage"), &mut t);
        }
        _ => {
            // Hermes / Codex / unknown JSON events: take the most telling text field.
            for k in ["final", "response", "text", "content", "message", "delta", "tool", "name"] {
                if let Some(s) = j.get(k).and_then(Json::as_str).filter(|s| !s.trim().is_empty()) {
                    if matches!(ty, "final" | "result" | "done" | "complete" | "response") || k == "final" || k == "response" {
                        t.result = Some(s.to_string());
                    }
                    t.activity = Some(clip(&format!("{}{}", if ty.is_empty() { String::new() } else { format!("{ty}: ") }, s), 160));
                    break;
                }
            }
            usage(j.get("usage"), &mut t);
        }
    }
    t
}

// ───────────────────────────── manager ─────────────────────────────

struct Live {
    child: Child,
    rx: Receiver<String>,
    deadline: u64,
    stop_sent: Option<u64>,
}

/// What happened during a pump, for the event log and notifications.
pub enum Note {
    Started(u64),
    Ended(u64),
    Refused(u64, String),
}

pub struct Missions {
    pub list: Vec<Mission>,
    pub settings: Settings,
    next: u64,
    dir: PathBuf,
    live: HashMap<u64, Live>,
    persist: bool,
}

/// Local hour of `unix` (0–23).
pub fn local_hour(unix: u64) -> u32 {
    crate::clock::local(unix).hour as u32
}

impl Missions {
    pub fn load(root: &Path, persist: bool) -> Missions {
        let dir = root.join("missions");
        let mut m = Missions { list: Vec::new(), settings: Settings::default(), next: 1, dir, live: HashMap::new(), persist };
        if persist {
            if let Some(j) = std::fs::read_to_string(m.dir.join("missions.json")).ok().and_then(|s| json::parse(&s).ok()) {
                if let Some(s) = j.get("settings") {
                    m.settings.apply(s);
                }
                if let Some(Json::Arr(v)) = j.get("missions") {
                    m.list = v.iter().filter_map(Mission::from_json).collect();
                }
            }
        }
        for x in &mut m.list {
            if x.status == "running" {
                // The app quit while it ran; its process group was stopped.
                x.status = "interrupted".into();
                x.ended = x.ended.max(x.started);
            }
        }
        m.next = m.list.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        m
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn save(&self) {
        if !self.persist {
            return;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let keep: Vec<Json> = self.list.iter().rev().take(500).rev().map(Mission::to_json).collect();
        let j = Json::obj(vec![("settings", self.settings.to_json()), ("missions", Json::Arr(keep))]);
        let _ = atomic_write(&self.dir.join("missions.json"), j.to_pretty().as_bytes());
    }

    pub fn get(&self, id: u64) -> Option<&Mission> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn running(&self) -> usize {
        self.list.iter().filter(|m| m.status == "running").count()
    }

    pub fn mission_dir(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id:05}"))
    }

    pub fn add(&mut self, d: Draft, now: u64) -> Result<u64, String> {
        d.validate()?;
        let path = allowed_path(Path::new(&d.path))?;
        let id = self.next;
        self.next += 1;
        let ex = expert(&d.expert).map(|e| e.short).unwrap_or("Agent");
        let project = if d.project.is_empty() { path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { d.project.clone() };
        let title = format!("{ex} · {project} · {}", clip(d.task.lines().next().unwrap_or(""), 60));
        self.list.push(Mission {
            id,
            title,
            expert: d.expert,
            project,
            path: path.to_string_lossy().into_owned(),
            task: d.task,
            runner: d.runner,
            model: d.model,
            autonomy: d.autonomy,
            isolate: d.isolate,
            status: "queued".into(),
            created: now,
            not_before: d.not_before,
            started: 0,
            ended: 0,
            exit: None,
            pid: 0,
            workdir: String::new(),
            branch: String::new(),
            max_minutes: d.max_minutes,
            tokens_in: 0.0,
            tokens_out: 0.0,
            cost_usd: 0.0,
            turns: 0,
            last: "waiting for a free slot".into(),
            result: String::new(),
            source: d.source,
            from: 0,
            goal: d.goal,
            agent: d.agent,
        });
        self.save();
        Ok(id)
    }

    /// Stop a running mission (kills its process group) or cancel a queued one.
    pub fn stop(&mut self, id: u64, now: u64) -> Result<(), String> {
        let m = self.list.iter_mut().find(|m| m.id == id).ok_or("no such mission")?;
        match m.status.as_str() {
            "queued" => {
                m.status = "stopped".into();
                m.ended = now;
                m.last = "cancelled before it started".into();
            }
            "running" => {
                if let Some(l) = self.live.get_mut(&id) {
                    crate::flow::kill_group(l.child.id() as i32);
                    l.stop_sent = Some(now);
                }
                m.status = "stopped".into();
                m.last = "stop requested — ending the agent's process group".into();
            }
            s => return Err(format!("mission is already {s}")),
        }
        self.save();
        Ok(())
    }

    /// Queue a copy with a new target. A running original is stopped first.
    pub fn retarget(&mut self, id: u64, j: &Json, now: u64) -> Result<u64, String> {
        let old = self.get(id).cloned().ok_or("no such mission")?;
        let s = |k: &str| j.get(k).and_then(Json::as_str).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let d = Draft {
            expert: s("expert").unwrap_or(old.expert.clone()),
            path: s("path").unwrap_or(old.path.clone()),
            project: if s("path").is_some() { s("project").unwrap_or_default() } else { old.project.clone() },
            task: s("task").unwrap_or(old.task.clone()),
            runner: s("runner").unwrap_or(old.runner.clone()),
            model: s("model").unwrap_or(old.model.clone()),
            autonomy: s("autonomy").unwrap_or(old.autonomy.clone()),
            isolate: j.get("isolate").and_then(Json::as_bool).unwrap_or(old.isolate),
            not_before: j.get("not_before").and_then(Json::as_f64).map_or(0, |v| v.max(0.0) as u64),
            max_minutes: j.get("max_minutes").and_then(Json::as_f64).map_or(old.max_minutes, |v| v.clamp(1.0, 600.0) as u32),
            source: s("source").unwrap_or("ui".into()),
            goal: 0,
            agent: String::new(),
        };
        d.validate()?;
        if old.active() {
            self.stop(id, now)?;
        }
        let nid = self.add(d, now)?;
        if let Some(m) = self.list.iter_mut().find(|m| m.id == nid) {
            m.from = id;
        }
        self.save();
        Ok(nid)
    }

    /// Move a queued mission to the front and let it start now (ignores
    /// shift hours and its own start time, still respects pause/slots).
    pub fn run_now(&mut self, id: u64) -> Result<(), String> {
        let pos = self.list.iter().position(|m| m.id == id).ok_or("no such mission")?;
        if self.list[pos].status != "queued" {
            return Err(format!("only queued missions can be started (this one is {})", self.list[pos].status));
        }
        let mut m = self.list.remove(pos);
        m.not_before = 1; // 1 = "now, bypass shift"
        let first_queued = self.list.iter().position(|x| x.status == "queued").unwrap_or(self.list.len());
        self.list.insert(first_queued, m);
        self.save();
        Ok(())
    }

    pub fn delete(&mut self, id: u64) -> Result<(), String> {
        let m = self.get(id).ok_or("no such mission")?;
        if m.status == "running" {
            return Err("stop the mission before deleting it".into());
        }
        let dir = self.mission_dir(id);
        self.list.retain(|m| m.id != id);
        if dir.starts_with(&self.dir) {
            let _ = std::fs::remove_dir_all(dir);
        }
        self.save();
        Ok(())
    }

    /// Advance the world: read agent output, reap exits, enforce time-boxes,
    /// then start queued missions into free slots.
    pub fn pump(&mut self, now: u64) -> Vec<Note> {
        let mut notes = Vec::new();
        let mut changed = false;
        let ids: Vec<u64> = self.live.keys().copied().collect();
        for id in ids {
            let mut ticks = Vec::new();
            let mut done = None;
            if let Some(l) = self.live.get_mut(&id) {
                while let Ok(line) = l.rx.try_recv() {
                    ticks.push(parse_line(&line));
                }
                if let Ok(Some(st)) = l.child.try_wait() {
                    done = Some(st.code().unwrap_or(-1));
                } else if now > l.deadline && l.stop_sent.is_none() {
                    crate::flow::kill_group(l.child.id() as i32);
                    l.stop_sent = Some(now);
                    ticks.push(Tick { activity: Some("time-box reached — stopping the agent".into()), ..Tick::default() });
                } else if l.stop_sent.is_some_and(|t| now > t + 8) {
                    let _ = l.child.kill();
                }
            }
            if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
                for t in ticks {
                    changed = true;
                    if let Some(a) = t.activity {
                        m.last = a;
                    }
                    if let Some(r) = t.result {
                        m.result = r;
                    }
                    if t.tokens_in > 0.0 || t.tokens_out > 0.0 {
                        m.tokens_in = t.tokens_in.max(m.tokens_in);
                        m.tokens_out = t.tokens_out.max(m.tokens_out);
                    }
                    if t.cost_usd > 0.0 {
                        m.cost_usd = t.cost_usd;
                    }
                    if t.turns > 0 {
                        m.turns = t.turns;
                    }
                    if t.failed {
                        m.exit = Some(1);
                    }
                }
                if let Some(code) = done {
                    let timed_out = self.live.get(&id).is_some_and(|l| l.stop_sent.is_some() && now > l.deadline);
                    m.ended = now;
                    m.exit = Some(if m.exit == Some(1) { 1 } else { code });
                    m.status = if m.status == "stopped" {
                        "stopped".into()
                    } else if timed_out {
                        "timeout".into()
                    } else if m.exit == Some(0) {
                        "done".into()
                    } else {
                        "failed".into()
                    };
                    let diff = if m.isolate && !m.branch.is_empty() { git_out(Path::new(&m.workdir), &["diff", "--shortstat", &format!("{}...HEAD", base_ref(Path::new(&m.path)))]) } else { String::new() };
                    let commits = if m.isolate && !m.branch.is_empty() { git_out(Path::new(&m.workdir), &["rev-list", "--count", &format!("{}..HEAD", base_ref(Path::new(&m.path)))]) } else { String::new() };
                    m.last = format!(
                        "{} after {} min{}{}",
                        m.status,
                        (now.saturating_sub(m.started) + 59) / 60,
                        if commits.trim().is_empty() || commits.trim() == "0" { String::new() } else { format!(" · {} commit(s) on {}", commits.trim(), m.branch) },
                        if diff.trim().is_empty() { String::new() } else { format!(" · {}", diff.trim()) }
                    );
                    let dir = self.dir.join(format!("{id:05}"));
                    if !m.result.is_empty() {
                        let _ = std::fs::write(dir.join("report.md"), &m.result);
                    }
                    notes.push(Note::Ended(id));
                    changed = true;
                }
            }
            if done.is_some() {
                self.live.remove(&id);
            }
        }
        // Start queued missions into free slots.
        if !self.settings.paused {
            let in_shift = self.settings.in_shift(local_hour(now));
            loop {
                if self.running() >= self.settings.max_parallel as usize {
                    break;
                }
                // Without git there is no worktree: the run shares the folder itself.
                let shared = |m: &Mission| !m.isolate || !Path::new(&m.path).join(".git").exists();
                let busy: Vec<String> = self.list.iter().filter(|m| m.status == "running" && shared(m)).map(|m| m.path.clone()).collect();
                let goals: Vec<u64> = self.list.iter().filter(|m| m.status == "running" && m.goal > 0).map(|m| m.goal).collect();
                let next = self.list.iter().position(|m| {
                    m.status == "queued"
                        && (m.not_before == 1 || (in_shift && m.not_before <= now))
                        // two runs never share one checkout, nor one goal's worktree
                        && (!shared(m) || !busy.contains(&m.path))
                        && !goals.contains(&m.goal)
                });
                let Some(pos) = next else { break };
                let id = self.list[pos].id;
                match self.launch(pos, now) {
                    Ok(()) => notes.push(Note::Started(id)),
                    Err(e) => {
                        let m = &mut self.list[pos];
                        m.status = "failed".into();
                        m.ended = now;
                        m.last = format!("could not start: {e}");
                        notes.push(Note::Refused(id, e));
                    }
                }
                changed = true;
            }
        }
        if changed {
            self.save();
        }
        notes
    }

    fn launch(&mut self, pos: usize, now: u64) -> Result<(), String> {
        use std::os::unix::process::CommandExt;
        let m = self.list[pos].clone();
        let ex = expert(&m.expert).ok_or("unknown expert")?;
        let dir = self.mission_dir(m.id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let project = PathBuf::from(&m.path);
        let (workdir, branch) = if m.isolate && project.join(".git").exists() {
            // The steps of a goal follow each other in ONE worktree, so each step
            // finds the work of the step before it.
            let (branch, wt) = if m.goal > 0 {
                (format!("zorganic/g{}-{}", m.goal, slug(&m.project)), format!("goal-{:05}-{}", m.goal, slug(&m.project)))
            } else {
                (format!("zorganic/m{}-{}", m.id, slug(&format!("{}-{}", m.expert, m.task.lines().next().unwrap_or("")))), format!("{:05}-{}", m.id, slug(&m.project)))
            };
            let wt = self.dir.join("worktrees").join(wt);
            let _ = std::fs::create_dir_all(wt.parent().unwrap_or(&self.dir));
            if !(m.goal > 0 && wt.join(".git").exists()) {
                let out = Command::new("git").arg("-C").arg(&project).args(["worktree", "add", "-b", &branch]).arg(&wt).arg("HEAD").env("PATH", crate::flow::child_path()).output().map_err(|e| format!("git: {e}"))?;
                if !out.status.success() {
                    return Err(format!("git worktree add failed: {}", clip(&String::from_utf8_lossy(&out.stderr), 200)));
                }
            }
            (wt, branch)
        } else if m.isolate {
            if m.autonomy == "full" {
                return Err("full autonomy needs a git project (no worktree possible here)".into());
            }
            (project.clone(), String::new())
        } else {
            (project.clone(), String::new())
        };
        let skills: Vec<(&str, Option<PathBuf>)> = ex.skills.iter().map(|s| (*s, skill_path(s))).collect();
        let system = system_prompt(ex, &m, &workdir, &branch, &skills);
        let prompt = format!("{}\n\n## Task\n{}\n", system, m.task);
        std::fs::write(dir.join("prompt.md"), &prompt).map_err(|e| e.to_string())?;
        let bin_name = RUNNERS.iter().find(|r| r.0 == m.runner).map(|r| r.1).ok_or("unknown runner")?;
        let bin = find_bin(bin_name).ok_or_else(|| format!("{bin_name} is not installed on this machine"))?;
        let mut cmd = Command::new(&bin);
        let mut stdin_text: Option<String> = None;
        match m.runner.as_str() {
            "claude" => {
                cmd.args(["-p", "--output-format", "stream-json", "--verbose", "--append-system-prompt", &system]);
                if m.autonomy == "full" {
                    cmd.args(["--permission-mode", "bypassPermissions"]);
                } else if m.autonomy == "safe" {
                    cmd.args(["--permission-mode", "acceptEdits", "--allowedTools"]);
                    cmd.args(SAFE_TOOLS);
                } else {
                    // Print mode refuses every tool that is not listed here.
                    cmd.args(["--permission-mode", "default", "--allowedTools"]);
                    cmd.args(READ_TOOLS);
                    if m.autonomy == "check" {
                        cmd.args(CHECK_TOOLS);
                    }
                }
                cmd.arg("--disallowedTools");
                if matches!(m.autonomy.as_str(), "read" | "check") {
                    cmd.args(["Edit", "Write", "MultiEdit", "NotebookEdit"]);
                }
                cmd.args([ "Bash(git push:*)", "Bash(git remote:*)", "Bash(rm -rf:*)", "Bash(sudo:*)"]);
                if !m.model.is_empty() {
                    cmd.args(["--model", &m.model]);
                }
                stdin_text = Some(m.task.clone());
                // Use the subscription login, never a stray API key (that bills the API).
                cmd.env_remove("ANTHROPIC_API_KEY");
            }
            "hermes" => {
                cmd.args(["chat", "--query-file"]).arg(dir.join("prompt.md")).args(["-Q", "--format", "stream-json", "--max-turns", "120"]);
                let have: Vec<&str> = skills.iter().filter(|(_, p)| p.is_some()).map(|(s, _)| *s).collect();
                if !have.is_empty() {
                    cmd.args(["-s", &have.join(",")]);
                }
                if !m.model.is_empty() {
                    cmd.args(["-m", &m.model]);
                }
                if m.autonomy == "full" {
                    cmd.arg("--yolo");
                }
            }
            "codex" => {
                cmd.args(["exec", "--json", "--skip-git-repo-check"]);
                if m.autonomy == "full" {
                    cmd.arg("--full-auto");
                }
                if !m.model.is_empty() {
                    cmd.args(["-m", &m.model]);
                }
                cmd.arg("-");
                stdin_text = Some(prompt.clone());
            }
            _ => return Err("unknown runner".into()),
        }
        let mut child = cmd
            .current_dir(&workdir)
            .env("PATH", format!("{}:{}", bin.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), crate::flow::child_path()))
            .env("NO_COLOR", "1")
            .env("ZORGANIC_MISSION", m.id.to_string())
            .stdin(if stdin_text.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
        if let (Some(text), Some(mut si)) = (stdin_text, child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = si.write_all(text.as_bytes());
            });
        }
        crate::procs::register_group(child.id() as i32);
        let (tx, rx) = mpsc::channel();
        let transcript = dir.join("transcript.jsonl");
        for (i, stream) in [child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)].into_iter().enumerate() {
            let Some(stream) = stream else { continue };
            let tx = tx.clone();
            let path = if i == 0 { transcript.clone() } else { dir.join("stderr.log") };
            std::thread::spawn(move || {
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok();
                let mut r = BufReader::new(stream);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match r.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Some(f) = f.as_mut() {
                                let _ = f.write_all(&buf);
                            }
                            let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                            if i == 0 || !line.is_empty() {
                                let _ = tx.send(line);
                            }
                        }
                    }
                }
            });
        }
        let pid = child.id() as i32;
        self.live.insert(m.id, Live { child, rx, deadline: now + m.max_minutes as u64 * 60, stop_sent: None });
        let mm = &mut self.list[pos];
        mm.status = "running".into();
        mm.started = now;
        mm.pid = pid;
        mm.workdir = workdir.to_string_lossy().into_owned();
        mm.branch = branch;
        mm.last = format!("{} started in {}", m.runner, mm.workdir);
        Ok(())
    }

    /// Stop everything (quit).
    pub fn stop_all(&mut self) {
        for l in self.live.values() {
            crate::flow::kill_group(l.child.id() as i32);
        }
    }

    /// Last `n` transcript lines of a mission, parsed into activity lines.
    pub fn log(&self, id: u64, n: usize) -> Vec<String> {
        let p = self.mission_dir(id).join("transcript.jsonl");
        let text = std::fs::read_to_string(p).unwrap_or_default();
        let mut out: Vec<String> = text.lines().filter_map(|l| parse_line(l).activity).collect();
        let err = std::fs::read_to_string(self.mission_dir(id).join("stderr.log")).unwrap_or_default();
        out.extend(err.lines().rev().take(5).collect::<Vec<_>>().into_iter().rev().map(|l| format!("stderr: {}", clip(l, 150))));
        let skip = out.len().saturating_sub(n);
        out.into_iter().skip(skip).collect()
    }
}

const SAFE_TOOLS: &[&str] = &[
    "Read", "Edit", "Write", "MultiEdit", "Glob", "Grep", "LS", "TodoWrite", "NotebookEdit",
    "Bash(git status:*)", "Bash(git diff:*)", "Bash(git log:*)", "Bash(git show:*)", "Bash(git add:*)", "Bash(git commit:*)", "Bash(git checkout -b:*)", "Bash(git switch:*)", "Bash(git stash:*)",
    "Bash(ls:*)", "Bash(cat:*)", "Bash(head:*)", "Bash(tail:*)", "Bash(wc:*)", "Bash(rg:*)", "Bash(grep:*)", "Bash(find:*)", "Bash(mkdir:*)",
    "Bash(cargo:*)", "Bash(deno:*)", "Bash(npm test:*)", "Bash(npm run:*)", "Bash(npx tsc:*)", "Bash(pnpm:*)", "Bash(yarn:*)", "Bash(bun:*)", "Bash(node:*)",
    "Bash(python3:*)", "Bash(pytest:*)", "Bash(uv:*)", "Bash(go:*)", "Bash(make:*)", "Bash(swift:*)", "Bash(xcodebuild:*)",
];

const READ_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS", "TodoWrite", "Bash(git status:*)", "Bash(git diff:*)", "Bash(git log:*)", "Bash(git show:*)", "Bash(ls:*)", "Bash(wc:*)", "Bash(rg:*)", "Bash(grep:*)"];
const CHECK_TOOLS: &[&str] = &["Bash(cargo:*)", "Bash(deno:*)", "Bash(npm test:*)", "Bash(npm run:*)", "Bash(npx tsc:*)", "Bash(pnpm:*)", "Bash(yarn:*)", "Bash(bun:*)", "Bash(node:*)", "Bash(python3:*)", "Bash(pytest:*)", "Bash(uv:*)", "Bash(go:*)", "Bash(make:*)"];

fn git_out(dir: &Path, args: &[&str]) -> String {
    Command::new("git").arg("-C").arg(dir).args(args).env("PATH", crate::flow::child_path()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The commit the mission branched from: the project's current HEAD.
fn base_ref(project: &Path) -> String {
    let h = git_out(project, &["rev-parse", "HEAD"]);
    if h.trim().is_empty() { "HEAD".into() } else { h.trim().to_string() }
}

pub fn system_prompt(ex: &Expert, m: &Mission, workdir: &Path, branch: &str, skills: &[(&str, Option<PathBuf>)]) -> String {
    let mut s = String::new();
    s.push_str(&format!("# Zorganic mission #{} — {}\n\n{}\n\n", m.id, ex.name, ex.prompt));
    s.push_str(&format!("You are working UNATTENDED for the owner on project \"{}\" in `{}`", m.project, workdir.display()));
    if branch.is_empty() {
        s.push_str(" (the owner's own checkout — keep changes small and focused).\n\n");
    } else {
        s.push_str(&format!(" — an isolated git worktree on branch `{branch}`. The owner reviews and merges it later.\n\n"));
    }
    let have: Vec<String> = skills.iter().filter_map(|(n, p)| p.as_ref().map(|p| format!("- {n}: {}", p.display()))).collect();
    if !have.is_empty() {
        s.push_str("## Playbooks to follow (read the ones that apply before you start)\n");
        s.push_str(&have.join("\n"));
        s.push_str("\n\n");
    }
    if matches!(m.autonomy.as_str(), "read" | "check") {
        s.push_str("This run is read-only: the edit tools are off. Report, do not change files.\n\n");
    }
    if !branch.is_empty() {
        s.push_str(&format!("The worktree has no installed dependencies or untracked files. The owner's checkout `{}` has them; never write there.\n\n", m.path));
    }
    s.push_str(
        "## Rules\n\
- Work only inside this folder. Never push, never force, never delete branches, never touch remotes.\n\
- Never print, copy or commit secrets (.env, keys, tokens).\n\
- Make small, verified commits on the current branch with clear messages; run the project's build/tests when they exist.\n\
- If you are blocked, stop and explain why instead of guessing.\n\
- Finish with a short report: WHAT changed · WHERE (files) · WHY · STATUS (done / partial / blocked) · NEXT (one suggested follow-up mission).\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(path: &str) -> Draft {
        Draft { expert: "qa".into(), path: path.into(), project: String::new(), task: "add tests".into(), runner: "claude".into(), model: String::new(), autonomy: "safe".into(), isolate: true, not_before: 0, max_minutes: 30, source: "ui".into(), goal: 0, agent: String::new() }
    }

    #[test]
    fn roster_is_unique_and_complete() {
        let mut ids: Vec<&str> = EXPERTS.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), EXPERTS.len());
        assert!(EXPERTS.len() >= 16);
        assert!(EXPERTS.iter().all(|e| !e.skills.is_empty() && !e.prompt.is_empty()));
    }

    #[test]
    fn validation_rules() {
        let home = std::env::var("HOME").unwrap();
        let tmp = std::env::temp_dir().join(format!("zorg-mission-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(draft("/etc").validate().is_err(), "system folders are refused");
        assert!(draft(&home).validate().is_err(), "the bare home folder is refused");
        assert!(draft("relative/path").validate().is_err());
        let mut d = draft(&format!("{home}/Desktop"));
        if Path::new(&d.path).is_dir() {
            assert!(d.validate().is_ok());
            d.autonomy = "full".into();
            d.isolate = false;
            assert!(d.validate().unwrap_err().contains("worktree"));
            d.isolate = true;
            d.model = "x; rm -rf /".into();
            assert!(d.validate().is_err());
            d.model = "claude-opus-5-5".into();
            d.expert = "nobody".into();
            assert!(d.validate().unwrap_err().contains("expert"));
        }
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn shift_hours_wrap_midnight() {
        let mut s = Settings::default();
        assert!(s.in_shift(3) && s.in_shift(15));
        s.shift_from = 22;
        s.shift_to = 8;
        assert!(s.in_shift(23) && s.in_shift(0) && s.in_shift(7));
        assert!(!s.in_shift(8) && !s.in_shift(12) && !s.in_shift(21));
        s.shift_from = 9;
        s.shift_to = 18;
        assert!(s.in_shift(9) && s.in_shift(17) && !s.in_shift(18) && !s.in_shift(3));
    }

    #[test]
    fn parses_claude_stream() {
        let a = parse_line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}]}}"#);
        assert_eq!(a.activity.as_deref(), Some("Bash cargo test"));
        let r = parse_line(r#"{"type":"result","subtype":"success","is_error":false,"num_turns":7,"result":"WHAT: added tests","total_cost_usd":0.42,"usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":50}}"#);
        assert_eq!(r.result.as_deref(), Some("WHAT: added tests"));
        assert_eq!((r.turns, r.tokens_in, r.tokens_out, r.failed), (7, 100.0, 50.0, false));
        assert_eq!(parse_line("plain \u{1b}[32mtext\u{1b}[0m").activity.as_deref(), Some("plain text"));
        assert_eq!(parse_line("  "), Tick::default());
    }

    #[test]
    fn mission_json_roundtrip_and_queue() {
        let root = std::env::temp_dir().join(format!("zorg-missions-{}", std::process::id()));
        let proj = std::env::var("HOME").unwrap() + "/Desktop";
        if !Path::new(&proj).is_dir() {
            return;
        }
        let mut ms = Missions::load(&root, true);
        ms.settings.paused = true;
        let id = ms.add(draft(&proj), 100).unwrap();
        let m = ms.get(id).unwrap().clone();
        assert_eq!(Mission::from_json(&m.to_json()), Some(m.clone()));
        assert_eq!(m.status, "queued");
        assert!(ms.pump(200).is_empty(), "paused: nothing starts");
        let nid = ms.retarget(id, &json::parse(r#"{"expert":"security"}"#).unwrap(), 300).unwrap();
        assert_eq!(ms.get(id).unwrap().status, "stopped");
        assert_eq!(ms.get(nid).unwrap().expert, "security");
        assert_eq!(ms.get(nid).unwrap().from, id);
        let again = Missions::load(&root, true);
        assert_eq!(again.list.len(), 2);
        assert!(again.settings.paused);
        ms.delete(id).unwrap();
        assert!(ms.get(id).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Fix the Login bug!!"), "fix-the-login-bug");
        assert!(slug(&"x".repeat(100)).len() <= 24);
    }
}
