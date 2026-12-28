//! Fleet endpoints and the relay tick: goals on real project folders, run by
//! the missions engine, plus "launch any project" and folder trees.

use super::*;
use crate::fleet::{self, Fleet, Goal, Outcome, Power, Step};
use crate::missions::{self, Draft, Missions, Note};
use crate::projmeta;
use std::collections::{BTreeMap, HashSet};

const TICK: Duration = Duration::from_millis(500);
const LAUNCH_TTL: Duration = Duration::from_secs(60);
const TREE_DEPTH: usize = 3;
const TREE_BUDGET: usize = 1500;
const DIFF_MAX: usize = 60_000;
/// GitHub trees fetched with `gh`: slug → (when, tree or error).
static GH_TREES: Mutex<BTreeMap<String, (u64, Json)>> = Mutex::new(BTreeMap::new());
const GH_TTL: u64 = 900;

pub struct Crew {
    pub fleet: Fleet,
    pub missions: Missions,
    last: Instant,
    launch: HashMap<String, (Instant, Option<(String, String)>)>,
}

impl Crew {
    pub fn load(root: &Path, persist: bool) -> Crew {
        Crew { fleet: Fleet::load(root, persist), missions: Missions::load(root, persist), last: Instant::now(), launch: HashMap::new() }
    }
}

fn jn(v: u64) -> Json {
    Json::Num(v as f64)
}
fn ok() -> Response {
    Response::json("{\"ok\": true}".into())
}
fn body_str(j: &Json, k: &str) -> String {
    j.get(k).and_then(Json::as_str).unwrap_or("").trim().to_string()
}
fn is_git(path: &str) -> bool {
    Path::new(path).join(".git").exists()
}

/// `owner/repo` with only the characters GitHub allows.
fn slug_ok(s: &str) -> bool {
    let part = |p: &str| !p.is_empty() && !p.starts_with(['.', '-']) && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    s.split_once('/').is_some_and(|(a, b)| part(a) && part(b))
}

/// Folders of a project, a few levels deep: `{name, path, files, dirs}`.
fn tree(root: &Path, dir: &Path, depth: usize, budget: &mut usize) -> Json {
    let mut dirs = Vec::new();
    let mut files = 0u64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                        dirs.push(e.path());
                    }
                }
                Ok(_) => files += 1,
                Err(_) => {}
            }
        }
    }
    dirs.sort();
    let mut kids = Vec::new();
    if depth > 0 {
        for d in &dirs {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            kids.push(tree(root, d, depth - 1, budget));
        }
    }
    let rel = dir.strip_prefix(root).unwrap_or(dir).to_string_lossy().into_owned();
    Json::obj(vec![
        ("name", Json::Str(dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        ("path", Json::Str(rel)),
        ("files", jn(files)),
        ("more", Json::Bool(depth == 0 && !dirs.is_empty())),
        ("dirs", Json::Arr(kids)),
    ])
}

/// Turn GitHub's flat list of paths into the same nested shape as [`tree`].
fn nest(name: &str, path: &str, paths: &[(String, bool)], depth: usize) -> Json {
    let prefix = if path.is_empty() { String::new() } else { format!("{path}/") };
    let here = || paths.iter().filter_map(|(p, d)| p.strip_prefix(&prefix).filter(|r| !r.is_empty() && !r.contains('/')).map(|r| (r.to_string(), *d)));
    let files = here().filter(|x| !x.1).count();
    let dirs: Vec<String> = here().filter(|x| x.1 && !x.0.starts_with('.') && !SKIP.contains(&x.0.as_str())).map(|x| x.0).collect();
    Json::obj(vec![
        ("name", Json::str(name)),
        ("path", Json::str(path)),
        ("files", jn(files as u64)),
        ("more", Json::Bool(depth == 0 && !dirs.is_empty())),
        ("dirs", Json::Arr(if depth == 0 { Vec::new() } else { dirs.iter().map(|d| nest(d, &format!("{prefix}{d}"), paths, depth - 1)).collect() })),
    ])
}

fn fetch_github_tree(slug: String) {
    let name = slug.rsplit('/').next().unwrap_or("").to_string();
    let out = std::process::Command::new("gh").args(["api", &format!("repos/{slug}/git/trees/HEAD?recursive=1")]).env("PATH", flow::child_path()).stdin(std::process::Stdio::null()).output();
    let j = match out {
        Ok(o) if o.status.success() => match json::parse(&String::from_utf8_lossy(&o.stdout)).ok().and_then(|j| j.get("tree").cloned()) {
            Some(Json::Arr(v)) => {
                let paths: Vec<(String, bool)> = v.iter().filter_map(|e| Some((e.get("path")?.as_str()?.to_string(), e.get("type")?.as_str()? == "tree"))).collect();
                nest(&name, "", &paths, TREE_DEPTH)
            }
            _ => Json::obj(vec![("error", Json::str("GitHub returned no file list"))]),
        },
        Ok(o) => Json::obj(vec![("error", Json::Str(format!("gh: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("failed").chars().take(200).collect::<String>())))]),
        Err(_) => Json::obj(vec![("error", Json::str("GitHub CLI `gh` is not installed"))]),
    };
    if let Ok(mut c) = GH_TREES.lock() {
        c.insert(slug, (unix_now(), j));
    }
}

impl Server {
    // ───────────────────────────── who ─────────────────────────────

    fn project_id_at(&self, path: &str) -> Option<String> {
        self.graph.by_kind(Kind::Project).find(|e| e.prop("path").and_then(Json::as_str) == Some(path)).map(|e| e.id.clone())
    }

    /// Give any folder a place in the graph, with the same rights as the
    /// projects found on the Desktop, so the rights gate covers it too.
    fn adopt(&mut self, path: &str) -> Result<String, String> {
        if let Some(id) = self.project_id_at(path) {
            return Ok(id);
        }
        let dir = missions::allowed_path(Path::new(path))?;
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut slug = graph::slugify(&name);
        if self.graph.get(&format!("project:{slug}")).is_some() {
            let parent = dir.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            slug = graph::slugify(&format!("{name}-{parent}"));
        }
        let toolchain = if dir.join("deno.json").exists() || dir.join("deno.jsonc").exists() { "deno" } else if dir.join("Cargo.toml").exists() { "cargo" } else if dir.join("package.json").exists() { "npm" } else { "folder" };
        let mut e = Entity::new(Kind::Project, &slug, &name, Prov::User).with("path", Json::str(path)).with("toolchain", Json::str(toolchain)).with("tasks", Json::Arr(Vec::new())).status("idle");
        e.updated = unix_now();
        let id = e.id.clone();
        if self.graph.get(&id).is_some() {
            return Err(format!("{id} already names another folder"));
        }
        self.graph.upsert(e)?;
        self.graph.link(Edge::new(&self.user.clone(), Rel::Owns, &id, "the owner's project"))?;
        for p in &PERSONAS {
            let (r, why) = graph::persona_grant(p.discipline);
            self.graph.link(Edge::grant(p.id, r, &id, why))?;
        }
        self.save_graph();
        Ok(id)
    }

    /// Rights gate for one step: the agent's right on the project, and the
    /// project's own role (read-only projects are never edited).
    fn step_allowed(&self, agent: &str, path: &str, mode: &str) -> Result<(), String> {
        let id = self.project_id_at(path).ok_or("this folder is not a known project")?;
        self.graph.can(agent, fleet::mode_right(mode), &id).map(|_| ())?;
        if mode == "edit" && projmeta::role_of(&self.app.paths.root, path) != "active" {
            return Err(format!("{} is marked read-only (Control › project role)", self.graph.name_of(&id)));
        }
        Ok(())
    }

    fn powers(&self) -> Vec<Power> {
        let projects: Vec<&str> = self.graph.by_kind(Kind::Project).map(|p| p.id.as_str()).collect();
        let crew: Vec<fleet::Member> = self
            .graph
            .by_kind(Kind::Agent)
            .map(|a| {
                let runs = |st: &[&str]| self.crew.missions.list.iter().filter(|m| m.agent == a.id && st.contains(&m.status.as_str())).count() as u32;
                let said = |v: &str| self.feedback.iter().filter(|f| f.agent == a.id && f.verdict == v).count() as u32;
                fleet::Member { id: a.id.clone(), rights: projects.iter().fold(0, |r, p| r | self.graph.access(&a.id, p).0), done: runs(&["done"]), failed: runs(&["failed", "timeout"]), up: said("up"), down: said("down") }
            })
            .collect();
        fleet::power(&crew, &self.crew.fleet.lead, &self.crew.fleet.engaged())
    }

    /// The model an agent runs with: the one assigned to it when Claude Code
    /// can use it, else the default of its power tier.
    fn fleet_model(&self, agent: &str, tier: &str) -> String {
        let assigned = self.graph.get(agent).and_then(|e| e.prop("model")).and_then(Json::as_str).unwrap_or("");
        let m = assigned.rsplit(" · ").next().unwrap_or("").trim().trim_start_matches("anthropic/");
        if ["claude-", "opus", "sonnet", "haiku"].iter().any(|k| m.starts_with(k)) { m.to_string() } else { fleet::tier_model(tier).to_string() }
    }

    // ───────────────────────────── relay ─────────────────────────────

    /// Read the running agents, move finished steps on, start the next ones.
    pub(super) fn fleet_tick(&mut self) -> usize {
        if self.crew.last.elapsed() < TICK {
            return 0;
        }
        self.crew.last = Instant::now();
        let now = unix_now();
        let notes = self.crew.missions.pump(now);
        let count = notes.len();
        for note in notes {
            match note {
                Note::Started(id) => self.fleet_started(id, now),
                Note::Ended(id) => self.fleet_ended(id, now),
                Note::Refused(id, why) => {
                    if let Some(m) = self.crew.missions.get(id).cloned().filter(|m| m.goal > 0) {
                        self.fleet_block(m.goal, id, &format!("could not start: {why}"));
                    }
                }
            }
        }
        let s = &self.crew.missions.settings;
        if s.paused || !s.in_shift(missions::local_hour(now)) || !self.crew.fleet.goals.iter().any(|g| g.status == "armed") {
            return count;
        }
        let powers = self.powers();
        for _ in 0..self.crew.missions.settings.max_parallel {
            let mut busy: HashMap<String, u32> = HashMap::new();
            for m in self.crew.missions.list.iter().filter(|m| m.active()) {
                *busy.entry(m.agent.clone()).or_default() += 1;
            }
            let can = |a: &str, g: &Goal, s: &Step| self.step_allowed(a, &g.path, &s.mode).is_ok();
            let Some(p) = fleet::pick(&self.crew.fleet.goals, &powers, &busy, self.crew.missions.settings.max_parallel, &can, now) else { break };
            self.fleet_start(p, &powers, now);
        }
        count
    }

    fn fleet_start(&mut self, p: fleet::Pick, powers: &[Power], now: u64) {
        let Some(g) = self.crew.fleet.get(p.goal).cloned() else { return };
        let st = &g.steps[p.step];
        if let Err(e) = self.step_allowed(&p.agent, &g.path, &st.mode) {
            self.fleet_block_step(g.id, p.step, &e);
            return;
        }
        let mut shown = g.clone();
        if p.cover {
            shown.steps[p.step].by = p.agent.clone();
            shown.steps[p.step].note = format!("{} is busy", self.fleet_name(&st.agent));
        }
        let power = powers.iter().find(|x| x.id == p.agent);
        let task = fleet::step_prompt(&shown, p.step, &|a| self.fleet_name(a), power);
        let model = self.fleet_model(&p.agent, power.map_or("support", |x| x.tier));
        let d = Draft {
            expert: fleet::expert_for(&st.skill, &p.agent).into(),
            path: g.path.clone(),
            project: g.name.clone(),
            task,
            runner: "claude".into(),
            model,
            autonomy: if st.mode == "edit" { "safe".into() } else { st.mode.clone() },
            isolate: !g.direct,
            not_before: 0,
            max_minutes: st.minutes,
            source: "relay".into(),
            goal: g.id,
            agent: p.agent.clone(),
        };
        match self.crew.missions.add(d, now) {
            Ok(id) => {
                if let Some(s) = self.crew.fleet.get_mut(g.id).and_then(|g| g.steps.get_mut(p.step)) {
                    *s = Step { mission: id, status: "queued".into(), attempts: s.attempts + 1, ..shown.steps[p.step].clone() };
                }
                self.fleet_save();
            }
            Err(e) => self.fleet_block_step(g.id, p.step, &e),
        }
    }

    fn fleet_name(&self, id: &str) -> String {
        mesh::persona(id).map_or_else(|| self.graph.name_of(id).to_string(), |p| p.name.to_string())
    }

    fn fleet_step_of(&self, mission: u64) -> Option<(u64, usize)> {
        let m = self.crew.missions.get(mission).filter(|m| m.goal > 0)?;
        let g = self.crew.fleet.get(m.goal)?;
        g.steps.iter().position(|s| s.mission == mission && s.active()).map(|i| (g.id, i))
    }

    fn fleet_save(&mut self) {
        if self.persist {
            if let Err(e) = self.crew.fleet.save(&self.app.paths.root) {
                self.emit(Event::sys("zorganic", "*", "fleet", &e, "disk", "goals could not be saved", "error"));
            }
        }
    }

    fn fleet_status(&mut self, agent: &str, status: String) {
        if let Some(a) = self.graph.get_mut(agent) {
            a.status = status;
        }
    }

    fn fleet_started(&mut self, mission: u64, now: u64) {
        let Some((gid, i)) = self.fleet_step_of(mission) else { return };
        let Some(m) = self.crew.missions.get(mission).cloned() else { return };
        let base = if m.branch.is_empty() { String::new() } else { git(Path::new(&m.path), &["rev-parse", "HEAD"]).trim().to_string() };
        let Some(g) = self.crew.fleet.get_mut(gid) else { return };
        g.workdir = m.workdir.clone();
        if g.base.is_empty() {
            g.base = base;
        }
        g.branch = m.branch.clone();
        let total = g.steps.len();
        let s = &mut g.steps[i];
        s.status = "running".into();
        s.started = now;
        s.ended = 0;
        let (title, name, goal, agent) = (s.title.clone(), g.name.clone(), g.title.clone(), s.runner().to_string());
        self.fleet_status(&agent, format!("working: {title} · {name}"));
        let user = self.user.clone();
        self.emit(Event::sys(&agent, &user, &name, &format!("started step {}/{total}: {title}", i + 1), &format!("{} · {} · {} min box", m.runner, m.model, m.max_minutes), &goal, "start"));
        self.fleet_save();
    }

    /// Files a goal changed since it started (committed or not).
    fn goal_files(&self, g: &Goal) -> Vec<String> {
        if g.branch.is_empty() || g.base.is_empty() || !Path::new(&g.workdir).is_dir() {
            return Vec::new();
        }
        // Not serve::git: that helper cuts the output, and a cut list would hide files.
        let run = |args: &[&str]| {
            std::process::Command::new("git").arg("-C").arg(&g.workdir).args(args).env("PATH", flow::child_path()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
        };
        let mut v: Vec<String> = run(&["-c", "core.quotePath=false", "diff", "--name-only", &g.base]).lines().chain(run(&["-c", "core.quotePath=false", "ls-files", "--others", "--exclude-standard"]).lines()).map(String::from).collect();
        v.sort();
        v.dedup();
        v
    }

    fn fleet_ended(&mut self, mission: u64, now: u64) {
        let Some((gid, i)) = self.fleet_step_of(mission) else { return };
        let (Some(m), Some(g)) = (self.crew.missions.get(mission).cloned(), self.crew.fleet.get(gid).cloned()) else { return };
        let files = self.goal_files(&g);
        // Only what this step changed counts against its zone: files new to the
        // goal, and files of earlier steps written again since this one started.
        let since = g.steps[i].started;
        let rewritten = |f: &String| std::fs::metadata(Path::new(&g.workdir).join(f)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() > since);
        let new: Vec<String> = files.iter().filter(|f| !g.touched.contains(f) || rewritten(f)).cloned().collect();
        let outside: Vec<String> = if g.steps[i].mode == "edit" { new.iter().filter(|f| !fleet::in_zone(f, &g.steps[i].zone)).cloned().collect() } else { new };
        let agent = g.steps[i].runner().to_string();
        let powers = self.powers();
        let helper = fleet::best_agent(&powers, &g.steps[i].skill, &|a| a != agent && a != g.steps[i].agent && self.step_allowed(a, &g.path, &g.steps[i].mode).is_ok());
        let report = if m.result.is_empty() { m.last.clone() } else { m.result.clone() };
        let Some(gm) = self.crew.fleet.get_mut(gid) else { return };
        gm.touched = files;
        let out = fleet::finish(gm, i, &m.status, &report, &outside, helper, now);
        let next = gm.steps.get(i + 1).map(|s| s.agent.clone());
        self.fleet_status(&agent, "idle".into());
        let (user, title) = (self.user.clone(), g.steps[i].title.clone());
        let how = format!("{} min · {} turns", (now.saturating_sub(m.started) + 59) / 60, m.turns);
        let e = match &out {
            Outcome::Next(true) => Event::sys(&agent, &user, &g.name, &format!("finished the goal “{}”", g.title), &how, &if g.branch.is_empty() { "review the folder".to_string() } else { format!("review and merge {}", g.branch) }, "ok"),
            Outcome::Next(false) => Event::sys(&agent, next.as_deref().unwrap_or(&user), &g.name, &format!("passed the baton: {title}"), &how, &g.title, "ok"),
            Outcome::Help(h) => Event::sys(&agent, h, &g.name, &format!("asked for help on: {title}"), &how, &format!("the run ended as {}", m.status), "warn"),
            Outcome::Blocked(why) => Event::sys(&agent, &user, &g.name, &format!("is blocked on: {title}"), &how, why, "error"),
            Outcome::Stopped => Event::sys(&user, &agent, &g.name, &format!("stopped: {title}"), &how, "the goal is paused", "warn"),
        };
        self.emit(e);
        self.fleet_save();
    }

    fn fleet_block(&mut self, goal: u64, mission: u64, why: &str) {
        if let Some(i) = self.crew.fleet.get(goal).and_then(|g| g.steps.iter().position(|s| s.mission == mission && s.active())) {
            self.fleet_block_step(goal, i, why);
        }
    }

    fn fleet_block_step(&mut self, goal: u64, i: usize, why: &str) {
        let Some(g) = self.crew.fleet.get_mut(goal) else { return };
        g.status = "blocked".into();
        g.steps[i].status = "blocked".into();
        g.steps[i].note = why.to_string();
        let (agent, name, title, user) = (g.steps[i].runner().to_string(), g.name.clone(), g.steps[i].title.clone(), self.user.clone());
        self.emit(Event::sys(&agent, &user, &name, &format!("cannot start: {title}"), "relay", why, "denied"));
        self.fleet_save();
    }

    // ───────────────────────────── reads ─────────────────────────────

    fn launch_of(&mut self, path: &str) -> Option<(String, String)> {
        if let Some((_, c)) = self.crew.fleet.launch.iter().find(|(p, _)| p == path) {
            return Some((c.clone(), "your own command".into()));
        }
        if let Some((_, l)) = self.crew.launch.get(path).filter(|(t, _)| t.elapsed() < LAUNCH_TTL) {
            return l.clone();
        }
        let l = fleet::launch_command(Path::new(path), &|b| which(b).is_some());
        self.crew.launch.insert(path.to_string(), (Instant::now(), l.clone()));
        l
    }

    pub(super) fn fleet_projects(&mut self) -> Json {
        let root = self.app.paths.root.clone();
        let src = crate::sources::cached(&root, false);
        let arr = |j: &Json, k: &str| match j.get(k) {
            Some(Json::Arr(v)) => v.clone(),
            _ => Vec::new(),
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut rows: Vec<(String, String, String, Json)> = Vec::new(); // path, github, name, source row
        for p in arr(&src, "projects") {
            let (path, gh, name) = (body_str(&p, "path"), body_str(&p, "github"), body_str(&p, "name"));
            if (path.is_empty() && gh.is_empty()) || !seen.insert(if path.is_empty() { gh.to_lowercase() } else { path.clone() }) {
                continue;
            }
            rows.push((path, gh, name, p));
        }
        // Graph projects the scan did not see (no git yet).
        for e in self.graph.by_kind(Kind::Project) {
            let path = e.prop("path").and_then(Json::as_str).unwrap_or("").to_string();
            if !path.is_empty() && Path::new(&path).is_dir() && seen.insert(path.clone()) {
                rows.push((path, String::new(), e.name.clone(), Json::Null));
            }
        }
        // Private repositories known to the GitHub CLI.
        let local: HashSet<String> = rows.iter().filter(|r| !r.0.is_empty()).map(|r| r.1.to_lowercase()).collect();
        for r in arr(&crate::hub::repos(false), "repos") {
            let gh = body_str(&r, "nameWithOwner");
            if !gh.is_empty() && !local.contains(&gh.to_lowercase()) && seen.insert(gh.to_lowercase()) {
                rows.push((String::new(), gh, body_str(&r, "name"), r));
            }
        }
        rows.retain(|r| !r.0.is_empty() || !local.contains(&r.1.to_lowercase()));
        Json::Arr(
            rows.into_iter()
                .map(|(path, gh, name, p)| {
                    let launch = if path.is_empty() { None } else { self.launch_of(&path) };
                    let id = if path.is_empty() { None } else { self.project_id_at(&path) };
                    let proc = self.procs.list.iter().rev().find(|x| x.running() && (Some(&x.project) == id.as_ref() || (!gh.is_empty() && x.project == format!("clone:{gh}"))));
                    Json::obj(vec![
                        ("key", Json::str(if path.is_empty() { &gh } else { &path })),
                        ("name", Json::Str(name)),
                        ("path", Json::str(&path)),
                        ("github", Json::str(&gh)),
                        ("url", Json::Str(if gh.is_empty() { body_str(&p, "url") } else { format!("https://github.com/{gh}") })),
                        ("branch", Json::Str(body_str(&p, "branch"))),
                        ("last", p.get("last").cloned().unwrap_or(Json::Null)),
                        ("note", Json::Str(body_str(&p, "note"))),
                        ("git", Json::Bool(!path.is_empty() && is_git(&path))),
                        ("role", if path.is_empty() { Json::Null } else { Json::Str(projmeta::role_of(&root, &path)) }),
                        ("launch", launch.map_or(Json::Null, |(c, h)| Json::obj(vec![("cmd", Json::Str(c)), ("how", Json::Str(h))]))),
                        ("id", id.map_or(Json::Null, Json::Str)),
                        ("proc", proc.map_or(Json::Null, |x| Json::obj(vec![("id", jn(x.id as u64)), ("task", Json::str(&x.task)), ("port", x.port().map_or(Json::Null, |p| jn(p as u64)))]))),
                    ])
                })
                .collect(),
        )
    }

    fn goal_json(&self, g: &Goal, now: u64) -> Json {
        let mut j = g.to_json();
        let plan = g.timeline(now);
        if let Json::Obj(kv) = &mut j {
            if let Some((_, Json::Arr(steps))) = kv.iter_mut().find(|(k, _)| k == "steps") {
                for ((s, st), (a, b, est)) in steps.iter_mut().zip(&g.steps).zip(plan) {
                    if let Json::Obj(x) = s {
                        x.extend([("from".to_string(), jn(a)), ("to".to_string(), jn(b)), ("estimated".to_string(), Json::Bool(est))]);
                        if let Some(m) = self.crew.missions.get(st.mission) {
                            x.push(("live".into(), Json::str(&m.last)));
                            x.push(("model".into(), Json::str(&m.model)));
                        }
                    }
                }
            }
            kv.push(("git".into(), Json::Bool(is_git(&g.path))));
        }
        j
    }

    pub(super) fn fleet_get(&mut self) -> Response {
        let now = unix_now();
        let powers = self.powers();
        let projects = self.fleet_projects();
        let s = &self.crew.missions.settings;
        let max = s.max_parallel;
        let agents = powers
            .iter()
            .map(|p| {
                let running = self.crew.missions.list.iter().filter(|m| m.agent == p.id && m.active()).count();
                Json::obj(vec![
                    ("id", Json::str(&p.id)),
                    ("name", Json::Str(self.fleet_name(&p.id))),
                    ("short", Json::Str(mesh::persona(&p.id).map_or_else(|| self.graph.name_of(&p.id).to_string(), |x| x.short.to_string()))),
                    ("skills", Json::Arr(fleet::skills_of(&p.id).iter().map(|s| Json::str(s)).collect())),
                    ("rank", jn(p.rank as u64)),
                    ("quality", Json::Num((p.quality * 10.0).round() / 10.0)),
                    ("share", Json::Num((p.share * 1000.0).round() / 1000.0)),
                    ("tier", Json::str(p.tier)),
                    ("parts", Json::Arr(p.parts.iter().map(|v| Json::Num((v * 100.0).round())).collect())),
                    ("model", Json::Str(self.fleet_model(&p.id, p.tier))),
                    ("slots", jn(fleet::capacity(p.rank, max) as u64)),
                    ("running", jn(running as u64)),
                ])
            })
            .collect();
        let queue = fleet::queue(&self.crew.fleet.goals, &powers, now).into_iter().map(|(g, i, ready)| Json::obj(vec![("goal", jn(g)), ("step", jn(i as u64)), ("ready", Json::Bool(ready))])).collect();
        Response::json(
            Json::obj(vec![
                ("now", jn(now)),
                (
                    "settings",
                    Json::obj(vec![
                        ("max_parallel", jn(max as u64)),
                        ("paused", Json::Bool(s.paused)),
                        ("shift_from", jn(s.shift_from as u64)),
                        ("shift_to", jn(s.shift_to as u64)),
                        ("in_shift", Json::Bool(s.in_shift(missions::local_hour(now)))),
                        ("lead", Json::str(&self.crew.fleet.lead)),
                        ("runner", Json::Bool(missions::find_bin("claude").is_some())),
                    ]),
                ),
                ("agents", Json::Arr(agents)),
                ("projects", projects),
                ("goals", Json::Arr(self.crew.fleet.goals.iter().map(|g| self.goal_json(g, now)).collect())),
                ("queue", Json::Arr(queue)),
                ("recipes", Json::Arr(fleet::RECIPES.iter().map(|r| Json::obj(vec![("id", Json::str(r.id)), ("label", Json::str(r.label)), ("steps", jn(r.steps.len() as u64))])).collect())),
            ])
            .to_pretty(),
        )
    }

    pub(super) fn fleet_tree(&self, req: &Request) -> Response {
        if let Some(slug) = req.param("github") {
            if !slug_ok(slug) {
                return Response::error(400, "github must be owner/repo");
            }
            let Ok(mut c) = GH_TREES.lock() else { return Response::error(500, "tree cache") };
            let hit = c.get(slug).cloned();
            if hit.as_ref().is_none_or(|(at, _)| unix_now() > at + GH_TTL) {
                let pending = hit.map_or(Json::obj(vec![("pending", Json::Bool(true))]), |x| x.1);
                c.insert(slug.to_string(), (unix_now(), pending.clone()));
                let s = slug.to_string();
                std::thread::spawn(move || fetch_github_tree(s));
                return Response::json(pending.to_pretty());
            }
            return Response::json(hit.map_or(Json::Null, |x| x.1).to_pretty());
        }
        match missions::allowed_path(Path::new(req.param("path").unwrap_or(""))) {
            Ok(p) => Response::json(tree(&p, &p, TREE_DEPTH, &mut TREE_BUDGET.clone()).to_pretty()),
            Err(e) => Response::error(400, &e),
        }
    }

    pub(super) fn fleet_log(&self, req: &Request) -> Response {
        let id = req.param("mission").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let Some(m) = self.crew.missions.get(id) else { return Response::error(404, "no such run") };
        let mut j = m.to_json();
        if let Json::Obj(kv) = &mut j {
            kv.push(("log".into(), Json::Arr(self.crew.missions.log(id, 120).into_iter().map(Json::Str).collect())));
        }
        Response::json(j.to_pretty())
    }

    pub(super) fn fleet_diff(&self, req: &Request) -> Response {
        let Some(g) = req.param("goal").and_then(|v| v.parse::<u64>().ok()).and_then(|id| self.crew.fleet.get(id)) else { return Response::error(404, "no such goal") };
        if g.base.is_empty() || !Path::new(&g.workdir).is_dir() {
            return Response::error(409, "no separate branch for this goal yet");
        }
        let run = |args: &[&str]| std::process::Command::new("git").arg("-C").arg(&g.workdir).args(args).env("PATH", flow::child_path()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let diff = run(&["diff", &g.base]);
        let cut = diff.chars().count() > DIFF_MAX;
        Response::json(
            Json::obj(vec![
                ("files", Json::Arr(self.goal_files(g).iter().map(|f| Json::str(f)).collect())),
                ("stat", Json::Str(run(&["diff", "--stat", &g.base]))),
                ("diff", Json::Str(diff.chars().take(DIFF_MAX).collect())),
                ("cut", Json::Bool(cut)),
                ("uncommitted", Json::Bool(!run(&["status", "--porcelain"]).trim().is_empty())),
                ("branch", Json::str(&g.branch)),
                ("workdir", Json::str(&g.workdir)),
            ])
            .to_pretty(),
        )
    }

    /// Goal steps as calendar items.
    pub(super) fn fleet_items(&self, now: f64, from: f64, to: f64) -> Vec<schedule::Item> {
        let mut out = Vec::new();
        for g in self.crew.fleet.goals.iter().filter(|g| g.status != "draft" || g.start > 0) {
            for (i, (s, (a, b, est))) in g.steps.iter().zip(g.timeline(now as u64)).enumerate() {
                let (a, b) = (a as f64, b as f64);
                if b < from || a > to || (s.status == "skipped" && s.started == 0) {
                    continue;
                }
                let status = match s.status.as_str() {
                    "todo" | "queued" if g.status == "armed" => "planned",
                    "todo" | "queued" => "waiting",
                    x => x,
                };
                out.push(schedule::Item { agent: s.runner().to_string(), kind: "goal", title: s.title.clone(), project: g.name.clone(), start: a, end: b, status: status.into(), estimated: est, why: g.title.clone(), how: format!("step {} of {}", i + 1, g.steps.len()), source: format!("goal #{} step {}", g.id, i + 1) });
            }
        }
        out
    }

    /// Relay entries for the top-bar NEXT pill, running first.
    pub(super) fn fleet_next(&self) -> Vec<Json> {
        let now = unix_now();
        let item = |g: &Goal, i: usize, running: bool| {
            let s = &g.steps[i];
            Json::obj(vec![("kind", Json::str("goal")), ("who", Json::str(s.runner())), ("what", Json::str(&s.title)), ("project", Json::str(&g.name)), ("start", jn(if running { s.started } else { g.start.max(now) })), ("minutes", jn(s.minutes as u64)), ("running", Json::Bool(running))])
        };
        let gs = &self.crew.fleet.goals;
        let mut v: Vec<Json> = gs.iter().flat_map(|g| g.steps.iter().enumerate().filter(|(_, s)| s.status == "running").map(move |(i, _)| item(g, i, true))).collect();
        if gs.iter().any(|g| g.status == "armed") {
            v.extend(fleet::queue(gs, &self.powers(), now).into_iter().filter_map(|(id, i, _)| self.crew.fleet.get(id).map(|g| item(g, i, false))));
        }
        v
    }

    // ───────────────────────────── writes ─────────────────────────────

    pub(super) fn fleet_goal(&mut self, j: &Json) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        match self.goal_from(j) {
            Ok(g) => {
                let id = g.id;
                let fresh = id == 0;
                let id = if fresh { self.crew.fleet.add(g.clone()) } else { id };
                if let Some(x) = self.crew.fleet.get_mut(id).filter(|_| !fresh) {
                    *x = g.clone();
                }
                self.fleet_save();
                let user = self.user.clone();
                let to = g.steps.first().map(|s| s.agent.clone()).unwrap_or_default();
                self.emit(Event::sys(&user, &to, &g.name, &format!("{} the goal “{}”", if fresh { "set" } else { "changed" }, g.title), "fleet", &g.why, "info"));
                let now = unix_now();
                Response::json(self.crew.fleet.get(id).map_or(Json::Null, |g| self.goal_json(g, now)).to_pretty())
            }
            Err(e) => Response::error(400, &e),
        }
    }

    fn goal_from(&mut self, j: &Json) -> Result<Goal, String> {
        let now = unix_now();
        let num = |k: &str| j.get(k).and_then(Json::as_f64).filter(|v| v.is_finite() && *v >= 0.0);
        let old = match num("id").map(|v| v as u64).filter(|v| *v > 0) {
            Some(id) => Some(self.crew.fleet.get(id).cloned().ok_or("no such goal")?),
            None => None,
        };
        let mut g = match &old {
            Some(g) => g.clone(),
            None => {
                let path = missions::allowed_path(Path::new(&body_str(j, "path")))?.to_string_lossy().into_owned();
                let id = self.adopt(&path)?;
                Goal { name: self.graph.name_of(&id).to_string(), path, priority: 3, status: "draft".into(), created: now, ..Goal::default() }
            }
        };
        if g.steps.iter().any(Step::active) {
            return Err("a step is running; pause or stop the goal before you change it".into());
        }
        let clip = |k: &str, n: usize| body_str(j, k).chars().take(n).collect::<String>();
        if j.get("title").is_some() {
            g.title = clip("title", 160);
        }
        if j.get("why").is_some() {
            g.why = clip("why", 600);
        }
        if let Some(p) = num("priority") {
            g.priority = (p as u8).clamp(1, 4);
        }
        if let Some(t) = num("start") {
            g.start = t as u64;
        }
        if let Some(d) = j.get("direct").and_then(Json::as_bool) {
            g.direct = d;
        }
        let zone: Vec<String> = match j.get("zone") {
            Some(Json::Arr(v)) => v.iter().filter_map(Json::as_str).filter_map(fleet::clean_zone).take(fleet::MAX_ZONE).collect(),
            _ => Vec::new(),
        };
        match j.get("steps") {
            Some(Json::Arr(v)) => {
                // Finished steps are history: keep them, replace the rest.
                let keep = g.steps.iter().take_while(|s| !s.open()).count();
                g.steps.truncate(keep);
                g.steps.extend(v.iter().skip(keep).map(|s| Step::from_json(s, false)));
            }
            _ if old.is_none() => {
                let powers = self.powers();
                let path = g.path.clone();
                let mode = |r: u8| fleet::MODES.into_iter().find(|m| fleet::mode_right(m) == r).unwrap_or("read");
                g.steps = fleet::plan_steps(&body_str(j, "recipe"), &clip("detail", 12_000), &zone, &powers, &|a, r| self.step_allowed(a, &path, mode(r)).is_ok())?;
            }
            _ => {}
        }
        if g.status == "done" && g.current().is_some() {
            g.status = "paused".into();
        }
        g.updated = now;
        g.validate()?;
        for s in g.steps.iter().filter(|s| s.open()) {
            self.step_allowed(&s.agent, &g.path, &s.mode).map_err(|e| format!("“{}”: {e}", s.title))?;
        }
        Ok(g)
    }

    /// POST /api/fleet/act {goal, act, step?, agent?}
    pub(super) fn fleet_act(&mut self, j: &Json) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        let id = j.get("goal").and_then(Json::as_f64).unwrap_or(0.0) as u64;
        let act = body_str(j, "act");
        let now = unix_now();
        let Some(g) = self.crew.fleet.get_mut(id) else { return Response::error(404, "no such goal") };
        let cur = g.current();
        let running = cur.map(|i| g.steps[i].clone()).filter(Step::active);
        let user = self.user.clone();
        let mut said = ("info", String::new());
        match act.as_str() {
            "start" => {
                if cur.is_none() {
                    return Response::error(409, "every step of this goal is finished");
                }
                if missions::find_bin("claude").is_none() {
                    return Response::error(412, "Claude Code (`claude`) is not installed: the relay needs it to run agents");
                }
                if !g.direct && !is_git(&g.path) {
                    return Response::error(412, "this folder has no git history, so agents cannot work on a separate copy. Allow direct edits for this goal, or run `git init` first");
                }
                if let Some(s) = cur.and_then(|i| g.steps.get_mut(i)).filter(|s| s.status == "blocked") {
                    s.status = "todo".into();
                    s.attempts = 0;
                    s.by.clear();
                }
                g.status = "armed".into();
                said = ("start", format!("started the relay for “{}”", g.title));
            }
            // The running step finishes; the next one waits.
            "pause" => {
                g.status = "paused".into();
                said = ("info", format!("paused “{}” after the current step", g.title));
            }
            "stop" => {
                g.status = "paused".into();
                match running {
                    Some(s) => {
                        if let Err(e) = self.crew.missions.stop(s.mission, now) {
                            return Response::error(409, &e);
                        }
                        // Cancelled before it started: no process will report back.
                        if s.status == "queued" {
                            if let Some(x) = self.crew.fleet.get_mut(id).and_then(|g| cur.map(|i| &mut g.steps[i])) {
                                x.status = "todo".into();
                            }
                        }
                    }
                    None => return Response::error(409, "nothing is running for this goal"),
                }
            }
            "accept" | "skip" => {
                let Some(i) = cur else { return Response::error(409, "every step is finished") };
                if running.is_some() {
                    return Response::error(409, "stop the running step first");
                }
                let s = &mut g.steps[i];
                s.status = if act == "accept" { "done".into() } else { "skipped".into() };
                s.note = if act == "accept" { "accepted by you".into() } else { "skipped by you".into() };
                s.ended = if s.started > 0 { s.ended.max(s.started) } else { 0 };
                if g.current().is_none() {
                    g.status = "done".into();
                } else if g.status == "blocked" {
                    g.status = "armed".into();
                }
                said = ("info", format!("{act}ed step {} of “{}”", i + 1, g.title).replace("skiped", "skipped"));
            }
            "delete" => {
                if running.is_some() {
                    return Response::error(409, "stop the running step first");
                }
                let title = g.title.clone();
                self.crew.fleet.goals.retain(|x| x.id != id);
                said = ("warn", format!("deleted the goal “{title}” (its branch and files stay)"));
            }
            _ => return Response::error(400, "act must be start, pause, stop, accept, skip or delete"),
        }
        if let Some(g) = self.crew.fleet.get_mut(id) {
            g.updated = now;
        }
        if !said.1.is_empty() {
            self.emit(Event::sys(&user, "*", "fleet", &said.1, "relay", "", said.0));
        }
        self.fleet_save();
        self.crew.last = Instant::now() - TICK;
        ok()
    }

    /// POST /api/fleet/settings {max_parallel, paused, shift_from, shift_to, lead}
    pub(super) fn fleet_settings(&mut self, j: &Json) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        if let Some(l) = j.get("lead").and_then(Json::as_str) {
            if !l.is_empty() && self.graph.get(l).is_none_or(|e| e.kind != Kind::Agent) {
                return Response::error(400, "unknown agent");
            }
            self.crew.fleet.lead = l.to_string();
        }
        self.crew.missions.settings.apply(j);
        self.crew.missions.save();
        self.fleet_save();
        ok()
    }

    /// POST /api/fleet/launch {path, cmd?} — start the project's web page.
    pub(super) fn fleet_launch(&mut self, j: &Json) -> Response {
        let path = match missions::allowed_path(Path::new(&body_str(j, "path"))) {
            Ok(p) => p.to_string_lossy().into_owned(),
            Err(e) => return Response::error(400, &e),
        };
        let id = match self.may_edit(None).and_then(|_| self.adopt(&path)) {
            Ok(id) => id,
            Err(e) => return Response::error(403, &e),
        };
        if let Err(e) = self.graph.can(&self.user, X, &id) {
            return Response::error(403, &e);
        }
        if let Some(c) = j.get("cmd").and_then(Json::as_str).map(str::trim) {
            if c.chars().count() > 400 || c.contains('\n') {
                return Response::error(400, "the command must be one line of at most 400 characters");
            }
            self.crew.fleet.launch.retain(|(p, _)| *p != path);
            if !c.is_empty() {
                self.crew.fleet.launch.push((path.clone(), c.to_string()));
            }
            self.fleet_save();
        }
        let reply = |port: Option<u16>, how: &str| Response::json(Json::obj(vec![("project", Json::str(&id)), ("port", port.map_or(Json::Null, |p| jn(p as u64))), ("how", Json::str(how))]).to_pretty());
        if let Some(p) = self.procs.list.iter().find(|p| p.project == id && p.running()) {
            return reply(p.port(), &p.cmd);
        }
        // The owner may already run it in a terminal.
        if let Some(p) = self.project(&id).ok().and_then(|(_, dir, _, tasks)| tasks.iter().find(|t| *t == "dev").and_then(|t| self.task_port(&dir, t))).filter(|p| procs::port_open(*p)) {
            return reply(Some(p), "already running");
        }
        let Some((cmd, how)) = self.launch_of(&path) else { return Response::error(412, "no way to start this project was found (no dev/start script, no index.html). Type its command") };
        match self.procs.start(&id, "dev", &cmd, Path::new(&path)) {
            Ok(_) => {
                let (user, name) = (self.user.clone(), self.graph.name_of(&id).to_string());
                self.emit(Event::sys("agent:network", &user, &name, &format!("started `{cmd}`"), &how, "the preview needs a running page", "start"));
                reply(None, &cmd)
            }
            Err(e) => Response::error(400, &e),
        }
    }

    /// POST /api/fleet/clone {github} — clone next to the other projects.
    pub(super) fn fleet_clone(&mut self, j: &Json) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        let slug = body_str(j, "github");
        if !slug_ok(&slug) {
            return Response::error(400, "github must be owner/repo");
        }
        let Some(dir) = self.projects_dir.clone().filter(|d| d.is_dir()) else { return Response::error(412, "no projects folder") };
        let name = slug.rsplit('/').next().unwrap_or("").to_string();
        if dir.join(&name).exists() {
            return Response::error(409, &format!("{} already exists", dir.join(&name).display()));
        }
        let cmd = if which("gh").is_some() { format!("gh repo clone {slug}") } else { format!("git clone https://github.com/{slug}.git") };
        match self.procs.start(&format!("clone:{slug}"), "clone", &cmd, &dir) {
            Ok(_) => Response::json(Json::obj(vec![("path", Json::Str(dir.join(name).to_string_lossy().into_owned()))]).to_pretty()),
            Err(e) => Response::error(400, &e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_slugs_and_nested_tree() {
        assert!(slug_ok("JetSetVideo/Zorganic") && slug_ok("a/b.c-d_e"));
        for bad in ["a", "a/b/c", "a/$(x)", "a/b;c", "-a/b", "a/../b", "/b", "a/"] {
            assert!(!slug_ok(bad), "{bad}");
        }
        let paths: Vec<(String, bool)> = [("src", true), ("src/ui", true), ("src/ui/a.ts", false), ("README.md", false), ("node_modules", true)].iter().map(|(p, d)| (p.to_string(), *d)).collect();
        let t = nest("r", "", &paths, 3);
        let Some(Json::Arr(d)) = t.get("dirs") else { panic!() };
        assert_eq!((d.len(), t.get("files").and_then(Json::as_f64)), (1, Some(1.0)));
        assert_eq!(d[0].get("dirs").and_then(|x| if let Json::Arr(v) = x { v[0].get("path").and_then(Json::as_str).map(String::from) } else { None }), Some("src/ui".into()));
    }
}
