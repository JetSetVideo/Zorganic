//! Fleet: goals, their steps, the relay that pushes them, and agent power.
//!
//! Vocabulary (the same words are used in the UI and in every agent prompt):
//! - **Project**: one folder on this computer, or one GitHub repository.
//! - **Goal**: an outcome wanted in a project. It owns an ordered list of steps.
//! - **Step**: one time-boxed task for one agent.
//! - **Zone**: the folders a step may change. Everything else is read-only.
//! - **Relay**: the timer. When a step ends, it starts the next one.
//! - **Baton**: the report a step hands to the step after it.
//! - **Power**: an agent's rank and share of the capacity. Rank 1 is the lead.
//!
//! Pure: no clock, no processes, no disk except [`Fleet::load`]/[`Fleet::save`].
//! `serve/fleet.rs` connects it to the missions engine that runs the agents.

use crate::agents::{R, W, X};
use crate::config::atomic_write;
use crate::json::{self, Json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const MAX_STEPS: usize = 12;
pub const MAX_ZONE: usize = 12;
/// Share of the total power reserved for the lead when others work too.
pub const LEAD_SHARE: f64 = 0.4;
/// Ranks 2..=CORE_RANKS form the core tier; the rest is support.
pub const CORE_RANKS: u32 = 5;
/// Attempts before a step blocks its goal: the agent, then one helper.
pub const MAX_ATTEMPTS: u32 = 2;
const BATON_CHARS: usize = 2500;
const MAX_TOUCHED: usize = 200;

/// What a step is allowed to do; each mode needs one right on the project.
pub const MODES: [&str; 3] = ["read", "check", "edit"];

pub fn mode_right(mode: &str) -> u8 {
    match mode {
        "edit" => W,
        "check" => X,
        _ => R,
    }
}

// ───────────────────────────── goals and steps ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Step {
    pub title: String,
    pub detail: String,
    /// Agent the owner (or the auto-assigner) gave the step to.
    pub agent: String,
    /// Agent that really runs it: a helper or a cover, else empty.
    pub by: String,
    pub skill: String,
    pub mode: String,
    pub zone: Vec<String>,
    pub minutes: u32,
    /// todo · queued · running · done · blocked · skipped
    pub status: String,
    pub mission: u64,
    pub attempts: u32,
    pub started: u64,
    pub ended: u64,
    pub report: String,
    pub note: String,
}

impl Step {
    pub fn runner(&self) -> &str {
        if self.by.is_empty() { &self.agent } else { &self.by }
    }
    pub fn open(&self) -> bool {
        matches!(self.status.as_str(), "todo" | "queued" | "running" | "blocked")
    }
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Goal {
    pub id: u64,
    pub title: String,
    pub why: String,
    /// Absolute folder of the project.
    pub path: String,
    pub name: String,
    /// 1 urgent · 2 high · 3 normal · 4 low
    pub priority: u8,
    /// draft · armed · paused · blocked · done
    pub status: String,
    /// Earliest start (unix seconds), 0 = as soon as it is armed.
    pub start: u64,
    /// The owner accepted that agents edit the folder itself (no git worktree).
    pub direct: bool,
    pub steps: Vec<Step>,
    pub branch: String,
    pub workdir: String,
    /// Commit the goal's branch started from.
    pub base: String,
    /// Files really changed so far, relative to the project.
    pub touched: Vec<String>,
    pub created: u64,
    pub updated: u64,
}

fn text(j: &Json, k: &str, max: usize) -> String {
    j.get(k).and_then(Json::as_str).unwrap_or("").trim().chars().take(max).collect()
}
fn num(j: &Json, k: &str) -> f64 {
    j.get(k).and_then(Json::as_f64).filter(|n| n.is_finite()).unwrap_or(0.0).max(0.0)
}
fn list(j: &Json, k: &str, max: usize) -> Vec<String> {
    match j.get(k) {
        Some(Json::Arr(v)) => v.iter().filter_map(Json::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(max).collect(),
        _ => Vec::new(),
    }
}
fn strs(v: &[String]) -> Json {
    Json::Arr(v.iter().map(|s| Json::str(s)).collect())
}
fn n(v: u64) -> Json {
    Json::Num(v as f64)
}

/// Normalise one zone entry to a relative folder; `None` when it escapes.
pub fn clean_zone(z: &str) -> Option<String> {
    let z = z.trim().trim_start_matches("./").trim_end_matches('/');
    if z.is_empty() || z == "." {
        return None;
    }
    (!z.starts_with('/') && !z.split('/').any(|p| p == ".." || p.is_empty()) && z.len() <= 300).then(|| z.to_string())
}

/// Is `file` inside the zone? An empty zone is the whole project.
pub fn in_zone(file: &str, zone: &[String]) -> bool {
    zone.is_empty() || zone.iter().any(|z| file == z || file.strip_prefix(z.as_str()).is_some_and(|r| r.starts_with('/')))
}

/// Two zones collide when one contains the other (or either is everything).
pub fn zones_overlap(a: &[String], b: &[String]) -> bool {
    a.is_empty() || b.is_empty() || a.iter().any(|x| in_zone(x, b)) || b.iter().any(|x| in_zone(x, a))
}

impl Step {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("title", Json::str(&self.title)),
            ("detail", Json::str(&self.detail)),
            ("agent", Json::str(&self.agent)),
            ("by", Json::str(&self.by)),
            ("skill", Json::str(&self.skill)),
            ("mode", Json::str(&self.mode)),
            ("zone", strs(&self.zone)),
            ("minutes", n(self.minutes as u64)),
            ("status", Json::str(&self.status)),
            ("mission", n(self.mission)),
            ("attempts", n(self.attempts as u64)),
            ("started", n(self.started)),
            ("ended", n(self.ended)),
            ("report", Json::str(&self.report)),
            ("note", Json::str(&self.note)),
        ])
    }

    /// From disk (all fields) or from the UI (`trusted == false`: only what a person may set).
    pub fn from_json(j: &Json, trusted: bool) -> Step {
        let mode = text(j, "mode", 10);
        let mut s = Step {
            title: text(j, "title", 160),
            detail: text(j, "detail", 12_000),
            agent: text(j, "agent", 120),
            skill: text(j, "skill", 20),
            mode: if MODES.contains(&mode.as_str()) { mode } else { "edit".into() },
            zone: list(j, "zone", MAX_ZONE).iter().filter_map(|z| clean_zone(z)).collect(),
            minutes: if num(j, "minutes") < 1.0 { 30 } else { num(j, "minutes").min(600.0) as u32 },
            status: "todo".into(),
            ..Step::default()
        };
        if trusted {
            s.by = text(j, "by", 120);
            s.status = text(j, "status", 12);
            s.mission = num(j, "mission") as u64;
            s.attempts = num(j, "attempts") as u32;
            s.started = num(j, "started") as u64;
            s.ended = num(j, "ended") as u64;
            s.report = text(j, "report", 8000);
            s.note = text(j, "note", 1000);
        }
        s
    }
}

impl Goal {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", n(self.id)),
            ("title", Json::str(&self.title)),
            ("why", Json::str(&self.why)),
            ("path", Json::str(&self.path)),
            ("name", Json::str(&self.name)),
            ("priority", n(self.priority as u64)),
            ("status", Json::str(&self.status)),
            ("start", n(self.start)),
            ("direct", Json::Bool(self.direct)),
            ("steps", Json::Arr(self.steps.iter().map(Step::to_json).collect())),
            ("branch", Json::str(&self.branch)),
            ("workdir", Json::str(&self.workdir)),
            ("base", Json::str(&self.base)),
            ("touched", strs(&self.touched)),
            ("created", n(self.created)),
            ("updated", n(self.updated)),
        ])
    }

    fn from_json(j: &Json) -> Option<Goal> {
        let id = num(j, "id") as u64;
        let steps = match j.get("steps") {
            Some(Json::Arr(v)) => v.iter().map(|s| Step::from_json(s, true)).collect(),
            _ => Vec::new(),
        };
        (id > 0).then(|| Goal {
            id,
            title: text(j, "title", 160),
            why: text(j, "why", 600),
            path: text(j, "path", 1000),
            name: text(j, "name", 120),
            priority: (num(j, "priority") as u8).clamp(1, 4),
            status: text(j, "status", 12),
            start: num(j, "start") as u64,
            direct: j.get("direct").and_then(Json::as_bool).unwrap_or(false),
            steps,
            branch: text(j, "branch", 200),
            workdir: text(j, "workdir", 1000),
            base: text(j, "base", 80),
            touched: list(j, "touched", MAX_TOUCHED),
            created: num(j, "created") as u64,
            updated: num(j, "updated") as u64,
        })
    }

    /// Index of the step the relay is on: the first one not finished.
    pub fn current(&self) -> Option<usize> {
        self.steps.iter().position(Step::open)
    }
    pub fn done_steps(&self) -> usize {
        self.steps.iter().filter(|s| !s.open()).count()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.title.is_empty() {
            return Err("give the goal a title".into());
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(format!("a goal has 1 to {MAX_STEPS} steps"));
        }
        for (i, s) in self.steps.iter().enumerate() {
            if s.title.is_empty() {
                return Err(format!("step {} needs a title", i + 1));
            }
            if s.agent.is_empty() {
                return Err(format!("step {} needs an agent", i + 1));
            }
        }
        Ok(())
    }

    /// Expected (start, end, estimated) of every step, chained one after the other.
    pub fn timeline(&self, now: u64) -> Vec<(u64, u64, bool)> {
        let mut cursor = self.start.max(now);
        self.steps
            .iter()
            .map(|s| {
                let len = s.minutes as u64 * 60;
                let t = match s.status.as_str() {
                    "done" | "skipped" | "blocked" if s.started > 0 => (s.started, s.ended.max(s.started + 60), false),
                    "skipped" => return (cursor, cursor, true),
                    "running" => (s.started, (s.started + len).max(now), true),
                    _ => (cursor, cursor + len, true),
                };
                cursor = if s.open() { t.1.max(now) } else { cursor };
                t
            })
            .collect()
    }
}

// ───────────────────────────── power ─────────────────────────────

/// What is known about an agent; every number is counted, none is guessed.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub id: String,
    /// Union of the agent's rights on the projects.
    pub rights: u8,
    pub done: u32,
    pub failed: u32,
    pub up: u32,
    pub down: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Power {
    pub id: String,
    pub rank: u32,
    /// 0–100
    pub quality: f64,
    /// Share of the capacity among agents with open work (sums to 1).
    pub share: f64,
    /// lead · core · support
    pub tier: &'static str,
    /// reliability · reach · feedback · experience, each 0–1
    pub parts: [f64; 4],
}

pub fn quality_parts(m: &Member) -> [f64; 4] {
    let runs = (m.done + m.failed) as f64;
    [
        (m.done as f64 + 1.0) / (runs + 2.0),
        if m.rights & W != 0 { 1.0 } else if m.rights & X != 0 { 0.66 } else if m.rights & R != 0 { 0.33 } else { 0.0 },
        (m.up as f64 + 1.0) / ((m.up + m.down) as f64 + 2.0),
        1.0 - (-runs / 5.0).exp(),
    ]
}

pub fn quality(p: &[f64; 4]) -> f64 {
    100.0 * (0.45 * p[0] + 0.25 * p[1] + 0.15 * p[2] + 0.15 * p[3])
}

/// Rank everyone (the pinned lead first, then by quality, then roster order)
/// and split the capacity between the agents that have open work.
pub fn power(crew: &[Member], lead: &str, engaged: &HashSet<String>) -> Vec<Power> {
    let mut v: Vec<Power> = crew
        .iter()
        .map(|m| {
            let parts = quality_parts(m);
            Power { id: m.id.clone(), rank: 0, quality: quality(&parts), share: 0.0, tier: "support", parts }
        })
        .collect();
    v.sort_by(|a, b| (b.id == lead).cmp(&(a.id == lead)).then(b.quality.total_cmp(&a.quality)));
    for (i, p) in v.iter_mut().enumerate() {
        p.rank = i as u32 + 1;
        p.tier = if i == 0 { "lead" } else if p.rank <= CORE_RANKS { "core" } else { "support" };
    }
    let others: f64 = v.iter().skip(1).filter(|p| engaged.contains(&p.id)).map(|p| p.quality * p.quality).sum();
    let lead_on = v.first().is_some_and(|p| engaged.contains(&p.id));
    let rest = if !lead_on { 1.0 } else if others > 0.0 { 1.0 - LEAD_SHARE.max(top_share(&v, engaged)) } else { 0.0 };
    for (i, p) in v.iter_mut().enumerate() {
        if !engaged.contains(&p.id) {
            continue;
        }
        p.share = if i == 0 { 1.0 - rest } else { rest * p.quality * p.quality / others.max(f64::EPSILON) };
    }
    v
}

/// The lead always gets at least 1.5× the best supporter, even in a small crew.
fn top_share(v: &[Power], engaged: &HashSet<String>) -> f64 {
    let w: Vec<f64> = v.iter().skip(1).filter(|p| engaged.contains(&p.id)).map(|p| p.quality * p.quality).collect();
    let sum: f64 = w.iter().sum();
    let max = w.iter().copied().fold(0.0, f64::max);
    if sum <= 0.0 { 1.0 } else { let r = 1.5 * max / sum; r / (1.0 + r) }
}

/// Steps an agent may run at once: the lead takes up to half the slots.
pub fn capacity(rank: u32, max_parallel: u32) -> u32 {
    if rank == 1 { max_parallel.div_ceil(2).max(1) } else { 1 }
}

/// Default Claude model per tier (an alias, so it follows new releases).
pub fn tier_model(tier: &str) -> &'static str {
    match tier {
        "lead" => "opus",
        "core" => "sonnet",
        _ => "haiku",
    }
}

// ───────────────────────────── who does what ─────────────────────────────

/// Skills of the roster, strongest first.
pub fn skills_of(agent: &str) -> &'static [&'static str] {
    match agent {
        "agent:programmer" => &["build", "test", "plan"],
        "agent:refactorisation" => &["refactor", "build", "test"],
        "agent:artist" => &["art", "design", "build"],
        "agent:logician" => &["test", "review", "plan"],
        "agent:security" => &["security", "review", "test"],
        "agent:redteam" => &["security", "test", "review"],
        "agent:mathematician" => &["review", "test", "plan"],
        "agent:design" => &["design", "plan", "review"],
        "agent:uiux" => &["design", "test", "review"],
        "agent:ai" => &["plan", "review"],
        "agent:datascience" => &["data", "plan", "review"],
        "agent:optimization" => &["perf", "review"],
        "agent:efficiency" => &["perf", "test"],
        "agent:network" => &["ops", "test"],
        "agent:tuning" => &["perf", "ops"],
        _ => &["build"],
    }
}

/// Mission expert (system prompt + skills) that fits a step.
pub fn expert_for(skill: &str, agent: &str) -> &'static str {
    match skill {
        "plan" => "architect",
        "review" => "reviewer",
        "test" => "qa",
        "design" | "art" => "designer",
        "refactor" => "refactor",
        "security" => "security",
        "perf" => "perf",
        "ops" => "devops",
        "data" => "data",
        "docs" => "docs",
        _ => match agent {
            "agent:artist" => "designer",
            "agent:refactorisation" => "refactor",
            _ => "frontend",
        },
    }
}

fn fit(agent: &str, skill: &str) -> f64 {
    match skills_of(agent).iter().position(|s| *s == skill) {
        Some(0) => 1.0,
        Some(1) => 0.85,
        Some(_) => 0.7,
        None => 0.35,
    }
}

/// Best agent for a skill: fit × quality, with the lead favoured, among those allowed.
pub fn best_agent(powers: &[Power], skill: &str, allowed: &dyn Fn(&str) -> bool) -> Option<String> {
    let score = |p: &Power| fit(&p.id, skill) * p.quality * if p.rank == 1 { 1.5 } else { 1.0 };
    powers.iter().filter(|p| allowed(&p.id)).max_by(|a, b| score(a).total_cmp(&score(b)).then(b.rank.cmp(&a.rank))).map(|p| p.id.clone())
}

pub struct Recipe {
    pub id: &'static str,
    pub label: &'static str,
    /// (title, skill, mode, minutes)
    pub steps: &'static [(&'static str, &'static str, &'static str, u32)],
}

pub const RECIPES: &[Recipe] = &[
    Recipe { id: "feature", label: "Build a feature", steps: &[("Plan the smallest change that works", "plan", "read", 15), ("Build it", "build", "edit", 45), ("Test it like a user", "test", "check", 20), ("Review the changes", "review", "read", 15)] },
    Recipe { id: "fix", label: "Fix a bug", steps: &[("Reproduce it and find the cause", "test", "check", 20), ("Fix the cause", "build", "edit", 30), ("Prove it is fixed", "test", "check", 15)] },
    Recipe { id: "design", label: "Polish the design", steps: &[("List what is unclear on screen", "design", "read", 15), ("Apply the improvements", "build", "edit", 45), ("Check every state and size", "design", "check", 15)] },
    Recipe { id: "refactor", label: "Clean the code", steps: &[("Map duplicates and dead code", "review", "read", 15), ("Refactor in small steps", "refactor", "edit", 45), ("Prove behaviour did not change", "test", "check", 20)] },
    Recipe { id: "docs", label: "Update the docs", steps: &[("Compare the docs with the code", "review", "read", 15), ("Rewrite what is wrong or missing", "docs", "edit", 30)] },
    Recipe { id: "one", label: "Single step", steps: &[("Do it", "build", "edit", 30)] },
];

/// Steps of a recipe with an agent on each; a reviewer never reviews itself.
pub fn plan_steps(recipe: &str, detail: &str, zone: &[String], powers: &[Power], can: &dyn Fn(&str, u8) -> bool) -> Result<Vec<Step>, String> {
    let r = RECIPES.iter().find(|r| r.id == recipe).ok_or("unknown recipe")?;
    let mut out: Vec<Step> = Vec::new();
    for (title, skill, mode, minutes) in r.steps {
        let editor = out.iter().rev().find(|s| s.mode == "edit").map(|s| s.agent.clone()).unwrap_or_default();
        let ok = |a: &str| can(a, mode_right(mode)) && (*mode == "edit" || a != editor);
        let agent = best_agent(powers, skill, &ok).or_else(|| best_agent(powers, skill, &|a| can(a, mode_right(mode)))).ok_or_else(|| format!("no agent has the right to {mode} this project (Graph › Rights)"))?;
        out.push(Step { title: title.to_string(), detail: if *mode == "edit" || r.steps.len() == 1 { detail.to_string() } else { String::new() }, agent, skill: skill.to_string(), mode: mode.to_string(), zone: zone.to_vec(), minutes: *minutes, status: "todo".into(), ..Step::default() });
    }
    Ok(out)
}

// ───────────────────────────── relay ─────────────────────────────

/// Steps that could start now or later, most important first:
/// priority, then the agent's rank, then the older goal.
pub fn queue(goals: &[Goal], powers: &[Power], now: u64) -> Vec<(u64, usize, bool)> {
    let rank = |a: &str| powers.iter().find(|p| p.id == a).map_or(u32::MAX, |p| p.rank);
    let mut v: Vec<(bool, u8, u32, u64, usize)> = goals
        .iter()
        .filter(|g| g.status == "armed")
        .filter_map(|g| g.current().filter(|i| g.steps[*i].status == "todo").map(|i| (g.start > now, g.priority, rank(&g.steps[i].agent), g.id, i)))
        .collect();
    v.sort();
    v.into_iter().map(|(later, _, _, id, i)| (id, i, !later)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub goal: u64,
    pub step: usize,
    /// Who runs it: the step's agent, or a free agent covering for a busy one.
    pub agent: String,
    pub cover: bool,
}

/// The next step to start, or `None`. First the agents' own steps in queue
/// order; when every ready agent is busy, a free one covers so slots never idle.
pub fn pick(goals: &[Goal], powers: &[Power], busy: &HashMap<String, u32>, max_parallel: u32, can: &dyn Fn(&str, &Goal, &Step) -> bool, now: u64) -> Option<Pick> {
    if busy.values().sum::<u32>() >= max_parallel {
        return None;
    }
    let free = |a: &str| powers.iter().find(|p| p.id == a).is_some_and(|p| busy.get(a).copied().unwrap_or(0) < capacity(p.rank, max_parallel));
    let ready: Vec<(&Goal, usize)> = queue(goals, powers, now).into_iter().filter(|q| q.2).filter_map(|(id, i, _)| goals.iter().find(|g| g.id == id).map(|g| (g, i))).collect();
    // A folder without git has one checkout: one agent at a time in it.
    let clash = |g: &Goal| g.direct && goals.iter().any(|o| o.id != g.id && o.path == g.path && o.steps.iter().any(Step::active) && o.direct);
    for (g, i) in &ready {
        let who = g.steps[*i].runner();
        // An agent that lost its rights is still picked: the start then fails with the reason.
        if free(who) && !clash(g) {
            return Some(Pick { goal: g.id, step: *i, agent: who.to_string(), cover: false });
        }
    }
    for (g, i) in &ready {
        let s = &g.steps[*i];
        if clash(g) {
            continue;
        }
        if let Some(a) = best_agent(powers, &s.skill, &|a| a != s.runner() && free(a) && can(a, g, s)) {
            return Some(Pick { goal: g.id, step: *i, agent: a, cover: true });
        }
    }
    None
}

/// The agent's own verdict: the last `BATON: …` line of its report.
pub fn verdict(report: &str) -> &'static str {
    for l in report.lines().rev() {
        let l = l.trim().trim_matches(|c| matches!(c, '*' | '`' | '_' | '#' | ' ')).to_ascii_lowercase();
        if let Some(v) = l.strip_prefix("baton:") {
            let v = v.trim_matches(|c: char| !c.is_ascii_alphabetic());
            return if v.starts_with("blocked") { "blocked" } else if v.starts_with("partial") { "partial" } else { "done" };
        }
    }
    "done"
}

/// How a finished run moves the relay.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Step done; `true` when it was the last one.
    Next(bool),
    /// Another agent takes the same step.
    Help(String),
    /// Needs the owner.
    Blocked(String),
    Stopped,
}

/// Apply the end of a run to its goal. `status` is the mission's status.
pub fn finish(g: &mut Goal, i: usize, status: &str, report: &str, outside: &[String], helper: Option<String>, now: u64) -> Outcome {
    let v = verdict(report);
    let s = &mut g.steps[i];
    s.ended = now;
    s.report = report.trim().chars().take(8000).collect();
    g.updated = now;
    if status == "stopped" {
        s.status = "todo".into();
        s.note = "stopped by you".into();
        g.status = "paused".into();
        return Outcome::Stopped;
    }
    let ok = status == "done" && v == "done";
    if ok && outside.is_empty() {
        s.status = "done".into();
        s.note.clear();
        let last = g.current().is_none();
        if last {
            g.status = "done".into();
        }
        return Outcome::Next(last);
    }
    let why = if !outside.is_empty() {
        format!("changed {} file(s) outside its zone: {}", outside.len(), outside.iter().take(5).cloned().collect::<Vec<_>>().join(", "))
    } else if status == "done" {
        format!("the agent reported “{v}”")
    } else {
        format!("the run ended as “{status}”")
    };
    // A zone breach or an explicit “blocked” is the owner's decision, not a retry.
    if outside.is_empty() && v != "blocked" && s.attempts < MAX_ATTEMPTS {
        if let Some(h) = helper {
            s.note = format!("{why}; {h} is helping");
            s.by = h.clone();
            s.status = "todo".into();
            return Outcome::Help(h);
        }
    }
    s.status = "blocked".into();
    s.note = why.clone();
    g.status = "blocked".into();
    Outcome::Blocked(why)
}

/// The exact task text an agent receives for a step.
pub fn step_prompt(g: &Goal, i: usize, name: &dyn Fn(&str) -> String, power: Option<&Power>) -> String {
    let s = &g.steps[i];
    let mut t = format!("# Goal #{} — {}\n\n", g.id, g.title);
    if !g.why.is_empty() {
        t.push_str(&format!("Why it matters: {}\n\n", g.why));
    }
    t.push_str(&format!("## Your step ({} of {}): {}\n\n", i + 1, g.steps.len(), s.title));
    let role = power.map_or(String::new(), |p| format!(", rank {} ({})", p.rank, p.tier));
    t.push_str(&format!("You are {}{role}.", name(s.runner())));
    if !s.by.is_empty() && s.by != s.agent {
        t.push_str(&format!(" You are taking over from {}.", name(&s.agent)));
        if !s.note.is_empty() {
            t.push_str(&format!(" Reason: {}.", s.note));
        }
    }
    t.push_str(&format!(" Time box: {} minutes.\n\n", s.minutes));
    if !s.detail.is_empty() {
        t.push_str(&s.detail);
        t.push_str("\n\n");
    }
    t.push_str("## Zone\n\n");
    match s.mode.as_str() {
        "edit" if s.zone.is_empty() => t.push_str("You may change any file of this project that the step needs, and nothing else.\n\n"),
        "edit" => t.push_str(&format!("You may change files only inside: {}. Every other file is read-only; Zorganic checks this when you finish. If the step needs a change elsewhere, do not make it: report it.\n\n", s.zone.iter().map(|z| format!("`{z}`")).collect::<Vec<_>>().join(", "))),
        m => {
            t.push_str(if m == "check" { "Do not edit files. You may run builds, tests and checks.\n" } else { "Do not edit files. Read and report.\n" });
            if !s.zone.is_empty() {
                t.push_str(&format!("Look at: {}.\n", s.zone.iter().map(|z| format!("`{z}`")).collect::<Vec<_>>().join(", ")));
            }
            t.push('\n');
        }
    }
    t.push_str("## The whole relay\n\n");
    for (k, x) in g.steps.iter().enumerate() {
        let mark = if k == i { "NOW " } else if x.open() { "next" } else { "done" };
        t.push_str(&format!("{}. [{mark}] {} — {}\n", k + 1, x.title, name(x.runner())));
    }
    if let Some((k, p)) = g.steps[..i].iter().enumerate().rev().find(|(_, p)| !p.report.is_empty()) {
        t.push_str(&format!("\n## Baton from step {} ({})\n\n{}\n", k + 1, name(p.runner()), p.report.chars().take(BATON_CHARS).collect::<String>()));
    }
    if s.attempts > 0 && !s.report.is_empty() {
        t.push_str(&format!("\n## Report of the previous attempt\n\n{}\n", s.report.chars().take(BATON_CHARS).collect::<String>()));
    }
    t.push_str("\n## Finish\n\nWrite the report the next agent needs: what changed, in which files and lines, what you verified and how, what is left. End with exactly one of these lines:\nBATON: done\nBATON: partial\nBATON: blocked\n");
    t
}

// ───────────────────────────── store ─────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct Fleet {
    pub goals: Vec<Goal>,
    /// Pinned number-one agent; empty = the best quality leads.
    pub lead: String,
    /// Owner's own launch commands: folder → command.
    pub launch: Vec<(String, String)>,
    next: u64,
}

impl Fleet {
    pub fn load(root: &Path, persist: bool) -> Fleet {
        let mut f = Fleet { next: 1, ..Fleet::default() };
        let Some(j) = persist.then(|| std::fs::read_to_string(root.join("fleet.json")).ok()).flatten().and_then(|t| json::parse(&t).ok()) else { return f };
        f.lead = text(&j, "lead", 120);
        if let Some(Json::Obj(kv)) = j.get("launch") {
            f.launch = kv.iter().filter_map(|(k, v)| v.as_str().map(|c| (k.clone(), c.to_string()))).collect();
        }
        if let Some(Json::Arr(v)) = j.get("goals") {
            f.goals = v.iter().filter_map(Goal::from_json).collect();
        }
        for s in f.goals.iter_mut().flat_map(|g| g.steps.iter_mut()).filter(|s| s.active()) {
            // Zorganic quit while it ran: the step starts again.
            s.status = "todo".into();
            s.note = "interrupted when Zorganic closed; starts again".into();
        }
        f.next = (num(&j, "next") as u64).max(f.goals.iter().map(|g| g.id).max().unwrap_or(0) + 1);
        f
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let j = Json::obj(vec![
            ("lead", Json::str(&self.lead)),
            ("next", n(self.next)),
            ("launch", Json::Obj(self.launch.iter().map(|(k, v)| (k.clone(), Json::str(v))).collect())),
            ("goals", Json::Arr(self.goals.iter().map(Goal::to_json).collect())),
        ]);
        atomic_write(&root.join("fleet.json"), j.to_pretty().as_bytes()).map_err(|e| format!("could not save fleet.json: {e}"))
    }

    /// Ids are never reused: branches and worktrees are named after them.
    pub fn add(&mut self, mut g: Goal) -> u64 {
        g.id = self.next;
        self.next += 1;
        self.goals.push(g);
        self.next - 1
    }
    pub fn get(&self, id: u64) -> Option<&Goal> {
        self.goals.iter().find(|g| g.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Goal> {
        self.goals.iter_mut().find(|g| g.id == id)
    }
    /// Agents with open steps in goals that are not finished.
    pub fn engaged(&self) -> HashSet<String> {
        self.goals.iter().filter(|g| matches!(g.status.as_str(), "armed" | "blocked")).flat_map(|g| g.steps.iter().filter(|s| s.open()).map(|s| s.runner().to_string())).collect()
    }
}

// ───────────────────────────── launching projects ─────────────────────────────

/// How to start a project's web page: `(command, explanation)`.
pub fn launch_command(dir: &Path, has_bin: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    const TASKS: [&str; 4] = ["dev", "start", "serve", "preview"];
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
    let keys = |t: &str, k: &str| -> Vec<String> {
        // deno.json may carry comment lines
        let clean: String = t.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        match json::parse(&clean).ok().and_then(|j| j.get(k).cloned()) {
            Some(Json::Obj(kv)) => kv.into_iter().map(|(k, _)| k).collect(),
            _ => Vec::new(),
        }
    };
    if let Some(t) = read("deno.json").or_else(|| read("deno.jsonc")).filter(|_| has_bin("deno")) {
        let have = keys(&t, "tasks");
        if let Some(k) = TASKS.iter().find(|k| have.iter().any(|h| h == *k)) {
            return Some((format!("deno task {k}"), format!("task `{k}` in deno.json")));
        }
    }
    if let Some(t) = read("package.json") {
        let have = keys(&t, "scripts");
        if let Some(k) = TASKS.iter().find(|k| have.iter().any(|h| h == *k)) {
            let pm = [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun")].iter().find(|(f, b)| dir.join(f).exists() && has_bin(b)).map_or("npm", |x| x.1);
            return Some((format!("{pm} run {k}"), format!("script `{k}` in package.json")));
        }
    }
    if dir.join("index.html").is_file() && has_bin("python3") {
        return Some(("python3 -u -m http.server 0 --bind 127.0.0.1".into(), "static index.html".into()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const RWX: u8 = R | W | X;
    fn member(id: &str, rights: u8) -> Member {
        Member { id: id.into(), rights, ..Member::default() }
    }
    fn step(agent: &str, status: &str) -> Step {
        Step { title: "t".into(), agent: agent.into(), skill: "build".into(), mode: "edit".into(), minutes: 10, status: status.into(), ..Step::default() }
    }
    fn goal(id: u64, prio: u8, steps: Vec<Step>) -> Goal {
        Goal { id, title: format!("g{id}"), path: format!("/p{id}"), priority: prio, status: "armed".into(), steps, ..Goal::default() }
    }
    fn set(v: &[&str]) -> HashSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn lead_gets_the_most_power_and_shares_sum_to_one() {
        let crew: Vec<Member> = ["a", "b", "c", "d"].iter().map(|i| member(i, RWX)).collect();
        for engaged in [set(&["a", "b"]), set(&["a", "b", "c", "d"]), set(&["b", "c"]), set(&["a"])] {
            let p = power(&crew, "", &engaged);
            assert!((p.iter().map(|x| x.share).sum::<f64>() - 1.0).abs() < 1e-9, "{engaged:?}");
            if engaged.contains("a") {
                assert!(p[0].id == "a" && p[1..].iter().all(|x| x.share < p[0].share), "{p:?}");
            }
        }
        assert!(power(&crew, "", &set(&[])).iter().all(|p| p.share == 0.0));
        assert_eq!(power(&crew, "c", &set(&["a"]))[0].id, "c", "the owner can pin the lead");
    }

    #[test]
    fn results_and_feedback_move_the_ranking() {
        let mut crew: Vec<Member> = ["a", "b"].iter().map(|i| member(i, RWX)).collect();
        crew[1].done = 6;
        assert_eq!(power(&crew, "", &set(&[]))[0].id, "b");
        crew[1] = Member { failed: 6, down: 3, ..member("b", RWX) };
        assert_eq!(power(&crew, "", &set(&[]))[0].id, "a");
    }

    #[test]
    fn queue_orders_by_priority_then_rank_and_keeps_future_last() {
        let p = power(&[member("a", RWX), member("b", RWX)], "", &set(&[]));
        let mut later = goal(1, 1, vec![step("a", "todo")]);
        later.start = 500;
        let goals = vec![later, goal(2, 3, vec![step("a", "todo")]), goal(3, 2, vec![step("b", "todo")]), goal(4, 2, vec![step("a", "todo")]), goal(5, 1, vec![step("a", "running")])];
        assert_eq!(queue(&goals, &p, 100), vec![(4, 0, true), (3, 0, true), (2, 0, true), (1, 0, false)]);
    }

    #[test]
    fn relay_fills_slots_lead_first_and_free_agents_cover() {
        let p = power(&[member("a", RWX), member("b", RWX), member("c", RWX)], "a", &set(&[]));
        let goals = vec![goal(1, 2, vec![step("a", "todo")]), goal(2, 2, vec![step("a", "todo")]), goal(3, 3, vec![step("b", "todo")])];
        let all = |_: &str, _: &Goal, _: &Step| true;
        let mut busy = HashMap::new();
        assert_eq!(pick(&goals, &p, &busy, 2, &all, 1).unwrap().goal, 1);
        busy.insert("a".to_string(), 1);
        let g = &goals[1..];
        assert_eq!(pick(g, &p, &busy, 2, &all, 1).unwrap().agent, "b", "the lead is full at 1 of 2 slots: b runs its own step");
        assert_eq!(pick(g, &p, &busy, 4, &all, 1).unwrap(), Pick { goal: 2, step: 0, agent: "a".into(), cover: false }, "with 4 slots the lead may hold 2");
        let c = pick(&goals[1..2], &p, &busy, 2, &all, 1).unwrap();
        assert!(c.cover && c.agent != "a", "a free agent covers the busy lead");
        assert_eq!(pick(&goals[1..2], &p, &busy, 2, &|_, _, _| false, 1), None, "nobody covers without the right");
        busy.insert("b".to_string(), 1);
        assert_eq!(pick(g, &p, &busy, 2, &all, 1), None, "no slot left");
    }

    #[test]
    fn one_agent_at_a_time_in_a_folder_without_git() {
        let p = power(&[member("a", RWX), member("b", RWX)], "", &set(&[]));
        let mut v = vec![goal(1, 2, vec![step("a", "running")]), goal(2, 2, vec![step("b", "todo")])];
        for g in &mut v {
            g.direct = true;
            g.path = "/same".into();
        }
        let busy = HashMap::from([("a".to_string(), 1)]);
        assert_eq!(pick(&v, &p, &busy, 4, &|_, _, _| true, 1), None);
        v[1].path = "/other".into();
        assert!(pick(&v, &p, &busy, 4, &|_, _, _| true, 1).is_some());
    }

    #[test]
    fn finish_moves_the_relay() {
        let mut g = goal(1, 2, vec![step("a", "running"), step("b", "todo")]);
        assert_eq!(finish(&mut g, 0, "done", "ok\n**BATON: done**", &[], None, 9), Outcome::Next(false));
        assert_eq!((g.current(), g.status.as_str()), (Some(1), "armed"));
        assert!(step_prompt(&g, 1, &|a| a.to_uppercase(), None).contains("## Baton from step 1 (A)"));
        g.steps[1].attempts = 1;
        assert_eq!(finish(&mut g, 1, "failed", "crash", &[], Some("c".into()), 10), Outcome::Help("c".into()));
        assert_eq!((g.steps[1].status.as_str(), g.steps[1].runner()), ("todo", "c"));
        assert!(step_prompt(&g, 1, &|a| a.into(), None).contains("You are taking over from b"));
        g.steps[1].attempts = 2;
        assert!(matches!(finish(&mut g, 1, "timeout", "", &[], Some("d".into()), 11), Outcome::Blocked(_)));
        assert_eq!(g.status, "blocked");
        g.status = "armed".into();
        assert_eq!(finish(&mut g, 1, "done", "BATON: done", &[], None, 12), Outcome::Next(true));
        assert_eq!(g.status, "done");
    }

    #[test]
    fn zone_breach_and_blocked_verdict_wait_for_the_owner() {
        let mut g = goal(1, 2, vec![step("a", "running")]);
        g.steps[0].attempts = 1;
        assert!(matches!(finish(&mut g, 0, "done", "BATON: done", &["x.ts".into()], Some("b".into()), 1), Outcome::Blocked(w) if w.contains("x.ts")));
        let mut g = goal(1, 2, vec![step("a", "running")]);
        g.steps[0].attempts = 1;
        assert!(matches!(finish(&mut g, 0, "done", "need a key\nBATON: blocked", &[], Some("b".into()), 1), Outcome::Blocked(_)));
        let mut g = goal(1, 2, vec![step("a", "running")]);
        assert_eq!(finish(&mut g, 0, "stopped", "", &[], None, 1), Outcome::Stopped);
        assert_eq!((g.status.as_str(), g.steps[0].status.as_str()), ("paused", "todo"));
    }

    #[test]
    fn zones() {
        let z = vec!["src/ui".to_string()];
        assert!(in_zone("src/ui/a.ts", &z) && in_zone("src/ui", &z) && !in_zone("src/uikit/a.ts", &z) && in_zone("x", &[]));
        assert!(zones_overlap(&z, &["src".into()]) && zones_overlap(&z, &[]) && !zones_overlap(&z, &["src/api".into()]));
        assert_eq!(clean_zone("./src/"), Some("src".into()));
        assert!(clean_zone("../x").is_none() && clean_zone("/etc").is_none() && clean_zone(".").is_none());
    }

    #[test]
    fn recipes_give_the_lead_the_build_and_never_self_review() {
        let crew = [member("agent:programmer", RWX), member("agent:refactorisation", RWX), member("agent:logician", R | X), member("agent:mathematician", R | X), member("agent:ai", R)];
        let p = power(&crew, "", &set(&[]));
        let can = |a: &str, r: u8| crew.iter().any(|m| m.id == a && m.rights & r != 0);
        for r in RECIPES {
            let s = plan_steps(r.id, "do x", &[], &p, &can).unwrap();
            assert_eq!(s.len(), r.steps.len());
            let editor = s.iter().find(|x| x.mode == "edit").unwrap();
            assert!(can(&editor.agent, W) && editor.detail == "do x", "{}", r.id);
            let k = s.iter().position(|x| x.mode == "edit").unwrap();
            assert!(s[k + 1..].iter().all(|x| x.agent != editor.agent), "{} reviews itself", r.id);
        }
        assert_eq!(plan_steps("feature", "", &[], &p, &can).unwrap()[1].agent, "agent:programmer");
        assert!(plan_steps("feature", "", &[], &p, &|_, _| false).is_err());
    }

    #[test]
    fn timeline_chains_steps_and_store_round_trips() {
        let mut g = goal(1, 2, vec![Step { started: 100, ended: 400, ..step("a", "done") }, Step { started: 400, ..step("b", "running") }, step("c", "todo")]);
        let t = g.timeline(500);
        assert_eq!(t, vec![(100, 400, false), (400, 1000, true), (1000, 1600, true)]);
        g.start = 9000;
        g.steps.iter_mut().for_each(|s| s.status = "todo".into());
        assert_eq!(g.timeline(500)[0].0, 9000);
        let dir = std::env::temp_dir().join(format!("zorg-fleet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = Fleet::load(&dir, true);
        g.steps[1].status = "running".into();
        assert_eq!(f.add(g), 1);
        f.lead = "agent:x".into();
        f.launch.push(("/p".into(), "make run".into()));
        f.save(&dir).unwrap();
        let mut b = Fleet::load(&dir, true);
        assert_eq!((b.lead.as_str(), b.launch.len(), b.goals[0].steps[1].status.as_str()), ("agent:x", 1, "todo"), "an interrupted step starts again");
        b.goals.clear();
        b.save(&dir).unwrap();
        assert_eq!(Fleet::load(&dir, true).add(Goal::default()), 2, "ids are never reused");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_how_to_launch() {
        let d = std::env::temp_dir().join(format!("zorg-launch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let has = |_: &str| true;
        assert!(launch_command(&d, &has).is_none());
        std::fs::write(d.join("index.html"), "x").unwrap();
        assert!(launch_command(&d, &has).unwrap().0.contains("http.server"));
        std::fs::write(d.join("package.json"), r#"{"scripts":{"build":"x","start":"y"}}"#).unwrap();
        assert_eq!(launch_command(&d, &has).unwrap().0, "npm run start");
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(launch_command(&d, &has).unwrap().0, "pnpm run start");
        std::fs::write(d.join("deno.json"), "{\n  // c\n  \"tasks\": {\"dev\": \"x\"}\n}").unwrap();
        assert_eq!(launch_command(&d, &has).unwrap().0, "deno task dev");
        let _ = std::fs::remove_dir_all(d);
    }
}
