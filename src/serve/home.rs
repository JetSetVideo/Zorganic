//! `GET /api/home`: everything the main page shows, in one answer.
//! Agents: Hermes and Claude Code (`live.rs`) plus Zorganic's own runs.
//! Plans, in the order they need attention: goals, checks in progress, the
//! task lists of running agents, reserved calendar blocks, checklist files.

use super::*;
use crate::live::{self, Agent, Task};
use std::collections::HashMap as Map;

/// Finished goals stay on the page this long.
const KEEP_DONE: u64 = 12 * 3600;
const BLOCKS_AHEAD: f64 = 24.0 * 3600.0;

fn js(j: &Json, k: &str) -> String {
    j.get(k).and_then(Json::as_str).unwrap_or("").to_string()
}

struct Plan {
    id: String,
    /// goal · check · agent · block · file
    kind: &'static str,
    title: String,
    project: String,
    who: String,
    /// running · blocked · next · waiting · done
    status: &'static str,
    /// Expected end, 0 = unknown.
    end: u64,
    /// The percentage counts finished tasks only: nothing in it is estimated.
    counted: bool,
    tasks: Vec<Task>,
}

impl Plan {
    fn to_json(&self, name: &str) -> Json {
        let leaf = |i: usize| self.tasks.get(i + 1).is_none_or(|n| n.depth <= self.tasks[i].depth);
        let leaves: Vec<&Task> = self.tasks.iter().enumerate().filter(|(i, t)| leaf(*i) && t.status != "skipped").map(|x| x.1).collect();
        Json::obj(vec![
            ("id", Json::str(&self.id)),
            ("kind", Json::str(self.kind)),
            ("title", Json::str(&self.title)),
            ("project", Json::str(&self.project)),
            ("project_name", Json::str(name)),
            ("who", Json::str(&self.who)),
            ("status", Json::str(self.status)),
            ("end", Json::Num(self.end as f64)),
            ("counted", Json::Bool(self.counted)),
            ("progress", Json::Num((live::progress(&self.tasks) * 1000.0).round() / 1000.0)),
            ("done", Json::Num(leaves.iter().filter(|t| t.status == "done").count() as f64)),
            ("total", Json::Num(leaves.len() as f64)),
            ("tasks", Json::Arr(self.tasks.iter().map(Task::to_json).collect())),
        ])
    }
}

impl Server {
    fn short(&self, id: &str) -> String {
        mesh::persona(id).map_or_else(|| self.graph.name_of(id).to_string(), |p| p.short.to_string())
    }

    /// Agents that Zorganic runs itself, and the plans they work on.
    fn own_work(&self, now: u64, found: &mut Vec<Agent>) -> Vec<Plan> {
        let mut plans = Vec::new();
        for m in self.crew.missions.list.iter().filter(|m| m.status == "running") {
            let id = format!("m:{}", m.id);
            // The same process also shows up as a Claude Code session: keep one,
            // and hand its subagents over.
            let same: Vec<String> = found.iter().filter(|a| a.kind == "claude" && a.parent.is_empty() && (a.pid == m.pid || (!m.workdir.is_empty() && a.cwd == m.workdir && m.isolate))).map(|a| a.id.clone()).collect();
            found.retain(|a| !same.contains(&a.id));
            for a in found.iter_mut().filter(|a| same.contains(&a.parent)) {
                a.parent = id.clone();
                a.project = m.path.clone();
            }
            let step = self.crew.fleet.get(m.goal).and_then(|g| g.steps.iter().find(|s| s.mission == m.id));
            found.push(Agent {
                id,
                kind: "relay".into(),
                agent: m.agent.clone(),
                name: if m.agent.is_empty() { m.expert.clone() } else { self.short(&m.agent) },
                what: step.map_or(m.title.clone(), |s| s.title.clone()),
                doing: m.last.clone(),
                model: m.model.clone(),
                project: m.path.clone(),
                started: m.started,
                until: m.started + m.max_minutes as u64 * 60,
                ..Agent::default()
            });
        }
        // A run that just ended can linger in the last snapshot for a moment.
        let trees = self.app.paths.root.join("missions");
        found.retain(|a| a.kind != "claude" || !a.parent.is_empty() || !Path::new(&a.cwd).starts_with(&trees));
        for g in &self.crew.fleet.goals {
            if g.status == "done" && g.updated + KEEP_DONE < now {
                continue;
            }
            let line = g.timeline(now);
            let tasks: Vec<Task> = g
                .steps
                .iter()
                .zip(&line)
                .map(|(s, (a, b, _))| {
                    let status = if s.status == "queued" { "todo" } else { s.status.as_str() };
                    let progress = if status == "running" { live::time_progress(s.started, s.minutes as u64 * 60, now) } else { Task::new("", status).progress };
                    Task { who: s.runner().to_string(), progress, weight: if status == "skipped" { 0.0 } else { s.minutes as f64 }, start: *a, end: *b, note: if s.open() { s.note.clone() } else { String::new() }, ..Task::new(&s.title, status) }
                })
                .collect();
            let status = match g.status.as_str() {
                "blocked" => "blocked",
                "done" => "done",
                _ if g.steps.iter().any(|s| s.active()) => "running",
                "armed" => "next",
                _ => "waiting",
            };
            let end = if status == "done" { g.updated } else { line.last().map_or(0, |l| l.1) };
            plans.push(Plan { id: format!("goal:{}", g.id), kind: "goal", title: g.title.clone(), project: g.path.clone(), who: String::new(), status, end, counted: false, tasks });
        }
        for r in self.runs.iter().filter(|r| r.status == "running") {
            let path = r.path.to_string_lossy().into_owned();
            let tasks: Vec<Task> = r
                .steps
                .iter()
                .map(|s| {
                    let st = match s.status.as_str() {
                        "running" => "running",
                        "pending" => "todo",
                        "skipped" | "denied" | "cancelled" => "skipped",
                        "ok" | "warn" => "done",
                        _ => "blocked",
                    };
                    Task { who: s.def.persona.to_string(), start: s.started, ..Task::new(&s.def.title, st) }
                })
                .collect();
            if let Some(s) = r.current.and_then(|i| r.steps.get(i)) {
                found.push(Agent { id: format!("run:{}", r.id), kind: "pipeline".into(), agent: s.def.persona.to_string(), name: self.short(s.def.persona), what: s.def.title.clone(), project: path.clone(), started: s.started.max(r.started), ..Agent::default() });
            }
            plans.push(Plan { id: format!("run:{}", r.id), kind: "check", title: format!("Check {}", r.project_name), project: path, who: String::new(), status: "running", end: 0, counted: false, tasks });
        }
        plans
    }

    pub(super) fn home(&mut self) -> Response {
        let now = unix_now();
        let list = match self.fleet_projects() {
            Json::Arr(v) => v,
            _ => Vec::new(),
        };
        let folders: Vec<String> = list.iter().map(|p| js(p, "path")).filter(|p| !p.is_empty()).collect();
        // Checklists count as plans only in the owner's own projects.
        let mine = |p: &&Json| {
            let gh = js(p, "github").to_ascii_lowercase();
            js(p, "role") == "active" && (gh.is_empty() || gh.starts_with(&format!("{}/", crate::projmeta::OWNER.to_ascii_lowercase())))
        };
        let active: Vec<String> = list.iter().filter(mine).map(|p| js(p, "path")).collect();
        let snap = live::snapshot(folders, active);
        let mut agents = snap.agents;
        let mut plans = self.own_work(now, &mut agents);

        // Duos and design swarms talk through the hub.
        if let Some(Json::Arr(v)) = crate::hub::next_work(now as f64).get("items") {
            for (i, x) in v.iter().enumerate().filter(|(_, x)| x.get("running").and_then(Json::as_bool) == Some(true)) {
                let folder = js(x, "project");
                agents.push(Agent { id: format!("hub:{i}"), kind: js(x, "kind"), name: js(x, "who"), what: js(x, "what"), project: list.iter().find(|p| js(p, "name") == folder).map(|p| js(p, "path")).unwrap_or_default(), started: x.get("start").and_then(Json::as_f64).unwrap_or(0.0) as u64, ..Agent::default() });
            }
        }
        // Agents dispatched from the main page (Terminal workspaces). Their Hermes
        // child also shows up in state.db: keep only the workspace entry.
        let mut dispatched: Map<String, (String, usize, [u32; 3])> = Map::new();
        for t in crate::term::running() {
            agents.retain(|a| !(a.kind == "hermes" && !t.path.is_empty() && (a.project == t.path || a.cwd == t.path) && a.started + 5 >= t.since));
            let id = format!("term:{}/{}", t.ws, t.name);
            dispatched.insert(id.clone(), (t.ws.clone(), t.queued, [t.plan_open, t.plan_done, t.keep]));
            let left = if t.keep > 0 { format!(", {} turns left", t.keep) } else { String::new() };
            agents.push(Agent { id, kind: "term".into(), name: t.name, what: if t.goal.is_empty() { "terminal turn".into() } else { t.goal.lines().next().unwrap_or("").chars().take(160).collect() }, doing: format!("turn {}{left}", t.turns + 1), project: t.path.clone(), cwd: t.path, started: t.started, ..Agent::default() });
        }
        // Main agents by start, each followed by its subagents.
        agents.sort_by(|a, b| a.started.cmp(&b.started).then(a.id.cmp(&b.id)));
        let (roots, subs): (Vec<Agent>, Vec<Agent>) = {
            let ids: Vec<String> = agents.iter().map(|a| a.id.clone()).collect();
            agents.into_iter().partition(|a| a.parent.is_empty() || !ids.contains(&a.parent))
        };
        let mut agents: Vec<Agent> = Vec::new();
        for r in roots {
            fn add(a: Agent, subs: &[Agent], out: &mut Vec<Agent>) {
                let id = a.id.clone();
                out.push(a);
                let (project, guessed, model) = out.last().map(|a| (a.project.clone(), a.guessed, a.model.clone())).unwrap_or_default();
                for s in subs.iter().filter(|s| s.parent == id) {
                    if !out.iter().any(|o| o.id == s.id) {
                        let mut s = s.clone();
                        // Until it says otherwise, a subagent works where its parent does.
                        if s.project.is_empty() {
                            (s.project, s.guessed) = (project.clone(), guessed);
                        }
                        if s.model.is_empty() {
                            s.model = model.clone();
                        }
                        add(s, subs, out);
                    }
                }
            }
            add(r, &subs, &mut agents);
        }

        for a in agents.iter().filter(|a| !a.tasks.is_empty()) {
            let open = a.tasks.iter().any(|t| matches!(t.status.as_str(), "todo" | "running"));
            plans.push(Plan { id: format!("agent:{}", a.id), kind: "agent", title: if a.what.is_empty() { format!("{}'s task list", a.name) } else { a.what.clone() }, project: a.project.clone(), who: a.name.clone(), status: if open { "running" } else { "done" }, end: 0, counted: false, tasks: a.tasks.clone() });
        }
        for o in schedule::occurrences(&self.plans, now as f64, now as f64 + BLOCKS_AHEAD, &ext::plan_offset, 40).iter().filter(|o| o.kind != "break") {
            let Some(p) = self.plans.iter().find(|p| p.id == o.plan_id) else { continue };
            let (a, b) = (o.start as u64, o.end as u64);
            let on = a <= now && now < b;
            let t = Task { who: o.agent.clone(), start: a, end: b, progress: if on { live::time_progress(a, b - a, now) } else { 0.0 }, ..Task::new(&p.title, if on { "running" } else { "todo" }) };
            let project = self.graph.get(&p.project).and_then(|e| e.prop("path")).and_then(Json::as_str).unwrap_or("").to_string();
            plans.push(Plan { id: format!("block:{}:{a}", p.id), kind: "block", title: p.title.clone(), project, who: self.short(&o.agent), status: if on { "running" } else { "next" }, end: b, counted: false, tasks: vec![t] });
        }
        for c in &snap.checklists {
            plans.push(Plan { id: format!("file:{}", c.path), kind: "file", title: c.title.clone(), project: c.project.clone(), who: String::new(), status: "waiting", end: 0, counted: true, tasks: c.tasks.clone() });
        }
        let rank = |p: &Plan| (matches!(p.kind, "block" | "file") as u8 + (p.kind == "file") as u8, ["blocked", "running", "next", "waiting", "done"].iter().position(|s| *s == p.status));
        plans.sort_by_key(rank); // stable: goals first, then checks, then agents

        let mut on: Map<&str, u64> = Map::new();
        for a in agents.iter().filter(|a| !a.project.is_empty()) {
            *on.entry(a.project.as_str()).or_default() += 1;
        }
        let name = |path: &str| list.iter().find(|p| !path.is_empty() && js(p, "path") == path).map(|p| js(p, "name")).unwrap_or_else(|| path.rsplit('/').next().unwrap_or("").to_string());
        let data = &self.app.paths.root;
        let pplan = crate::game::plans(data);
        let last_worked = crate::game::last_worked(data);
        let mut changes = crate::game::recent_and_next(data, now as f64);
        let projects = list
            .iter()
            .map(|p| {
                let path = js(p, "path");
                let path_j = Json::Str(path.clone());
                let pp = pplan.get(&path);
                let pget = |k: &str| pp.and_then(|j| j.get(k)).and_then(Json::as_str).unwrap_or("").to_string();
                let cat = { let c = pget("category"); if c.is_empty() { crate::game::guess_category(&js(p, "name"), &path).to_string() } else { c } };
                let st = crate::projmeta::status_of(&path);
                let sget = |k: &str| st.as_ref().and_then(|j| j.get(k)).cloned().unwrap_or(Json::Null);
                let autopush = pp.and_then(|j| j.get("autopush")).and_then(Json::as_bool).unwrap_or(false);
                let worked = last_worked.get(&path).copied().unwrap_or(0).max(sget("head_t").as_f64().unwrap_or(0.0) as u64);
                let (recent, next) = changes.remove(&path).unwrap_or_default();
                let agent = { let a = pget("agent"); if a.is_empty() { crate::game::DEFAULT_AGENT.to_string() } else { a } };
                let extra = vec![("sync", sget("state")), ("behind", sget("behind")), ("sync_at", sget("at")), ("agent", Json::Str(agent)), ("recent", Json::Arr(recent)), ("next", Json::Arr(next)), ("ahead", sget("ahead")), ("dirty", sget("dirty")), ("autopush", Json::Bool(autopush)), ("worked", Json::Num(worked as f64)), ("category", Json::Str(cat)), ("deadline", Json::Str(pget("deadline"))), ("priority", pp.and_then(|j| j.get("priority")).cloned().unwrap_or(Json::Num(0.0)))];
                let goals = self.crew.fleet.goals.iter().filter(|g| !path.is_empty() && g.path == path && g.status != "done").count();
                Json::obj(vec![("key", Json::Str(js(p, "key"))), ("name", Json::Str(js(p, "name"))), ("here", Json::Bool(!path.is_empty())), ("agents", Json::Num(on.get(path.as_str()).copied().unwrap_or(0) as f64)), ("goals", Json::Num(goals as f64)), ("path", path_j), ("role", Json::Str(js(p, "role"))), ("github", Json::Str(js(p, "github")))].into_iter().chain(extra).collect())
            })
            .collect();
        Response::json(
            Json::obj(vec![
                ("now", Json::Num(now as f64)),
                ("ready", Json::Bool(snap.ready)),
                ("projects", Json::Arr(projects)),
                ("queue", crate::game::queue(&self.app.paths.root)),
                ("trails", Json::Arr(crate::game::trails(&self.app.paths.root, unix_now() as f64 - 43200.0, unix_now() as f64 + 1.0))),
                ("upcoming", Json::Arr(crate::game::upcoming(&self.app.paths.root, unix_now() as f64, unix_now() as f64, unix_now() as f64 + 43200.0))),
                (
                    "agents",
                    Json::Arr(
                        agents
                            .iter()
                            .map(|a| {
                                let mut j = a.to_json(now);
                                if let Json::Obj(kv) = &mut j {
                                    kv.push(("project_name".into(), Json::Str(name(&a.project))));
                                    if let Some((ws, q, [open, done, keep])) = dispatched.get(&a.id) {
                                        kv.extend([("plan_open", *open), ("plan_done", *done), ("keep", *keep)].map(|(k, v)| (k.to_string(), Json::Num(v as f64))));
                                        kv.push(("ws".into(), Json::Str(ws.clone())));
                                        kv.push(("queued".into(), Json::Num(*q as f64)));
                                    }
                                }
                                j
                            })
                            .collect(),
                    ),
                ),
                ("plans", Json::Arr(plans.iter().map(|p| p.to_json(&name(&p.project))).collect())),
            ])
            .to_pretty(),
        )
    }
}
