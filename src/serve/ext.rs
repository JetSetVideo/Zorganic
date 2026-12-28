//! Server endpoints added in wave 5: calendar (schedule, plans, models),
//! learning (feedback → profile), consumption (AI usage, compute, storage,
//! subscriptions), saved captures (list, image, delete), multi-agent AI asks,
//! and per-widget native views.

use super::*;
use crate::app::Action;
use crate::schedule::{OrderRec, Plan, RunRec, StepRec};

pub const MODEL_NONE: &str = "none — runs commands only";
/// Default calendar accent (the app's "live" cyan, `--cyan` in app.css).
pub const CAL_ACCENT_DEFAULT: &str = "#06B6D4";
/// Calendar UI settings file in the data dir (`{"accent": "#rrggbb"}`).
pub const CAL_SETTINGS_FILE: &str = "calendar.json";
/// ICS feed secret file in the data dir (0600, 64 hex chars).
pub const CAL_FEED_SECRET_FILE: &str = "calendar_feed.secret";
/// UID host part of feed events (stable per install).
pub const CAL_UID_HOST: &str = "zorganic.local";

/// Fixed UTC offset (seconds) of the server's local time at `t`; the
/// recurrence `days` filter uses the offset at the plan's start.
pub fn plan_offset(t: f64) -> i64 {
    crate::clock::local(t.max(0.0) as u64).gmtoff as i64
}

/// `#rrggbb` (case-insensitive) → normalised lowercase, else `None`.
pub fn hex_colour(s: &str) -> Option<String> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

/// Calendar accent stored in the data dir, or the default.
pub fn cal_accent(root: &Path) -> String {
    std::fs::read_to_string(root.join(CAL_SETTINGS_FILE)).ok().and_then(|t| json::parse(&t).ok()).and_then(|j| j.get("accent").and_then(Json::as_str).and_then(hex_colour)).unwrap_or_else(|| CAL_ACCENT_DEFAULT.to_ascii_lowercase())
}

/// The current ICS feed secret, if one was generated and is well-formed.
pub fn cal_feed_secret(root: &Path) -> Option<String> {
    std::fs::read_to_string(root.join(CAL_FEED_SECRET_FILE)).ok().map(|s| s.trim().to_string()).filter(|s| schedule::feed_secret_ok(s))
}

/// Write `text` to `path` with mode 0600 (created or truncated).
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(path)?;
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(text.as_bytes())
}

/// What `/api/state` exposes under `calendar`.
pub fn cal_state(root: &Path) -> Json {
    let secret = cal_feed_secret(root);
    Json::obj(vec![
        ("accent", Json::Str(cal_accent(root))),
        ("accent_default", Json::str(CAL_ACCENT_DEFAULT)),
        ("feed_path", secret.map_or(Json::Null, |s| Json::Str(format!("/cal/{s}.ics")))),
    ])
}

// ───────────────────────────── run records ─────────────────────────────

pub fn run_rec(r: &RunState) -> RunRec {
    RunRec {
        id: r.id,
        project: r.project.clone(),
        status: r.status.clone(),
        started: r.started as f64,
        steps: r
            .steps
            .iter()
            .map(|s| StepRec { persona: s.def.persona.to_string(), title: s.def.title.clone(), how: flow::describe(&s.def.action), why: s.def.why.clone(), started: s.started as f64, ms: s.ms as f64, status: s.status.clone() })
            .collect(),
    }
}

pub fn run_rec_json(r: &RunRec) -> Json {
    Json::obj(vec![
        ("id", Json::Num(r.id as f64)),
        ("project", Json::str(&r.project)),
        ("status", Json::str(&r.status)),
        ("started", Json::Num(r.started)),
        (
            "steps",
            Json::Arr(
                r.steps
                    .iter()
                    .map(|s| Json::obj(vec![("persona", Json::str(&s.persona)), ("title", Json::str(&s.title)), ("how", Json::str(&s.how)), ("why", Json::str(&s.why)), ("started", Json::Num(s.started)), ("ms", Json::Num(s.ms)), ("status", Json::str(&s.status))]))
                    .collect(),
            ),
        ),
    ])
}

pub fn run_rec_from(j: &Json) -> Option<RunRec> {
    let s = |j: &Json, k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let n = |j: &Json, k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
    let steps = match j.get("steps") {
        Some(Json::Arr(v)) => v.iter().map(|x| StepRec { persona: s(x, "persona"), title: s(x, "title"), how: s(x, "how"), why: s(x, "why"), started: n(x, "started"), ms: n(x, "ms"), status: s(x, "status") }).collect(),
        _ => Vec::new(),
    };
    Some(RunRec { id: j.get("id")?.as_f64()? as u64, project: s(j, "project"), status: s(j, "status"), started: n(j, "started"), steps })
}

fn append_jsonl(path: &Path, j: &Json) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", mesh::compact(j));
    }
}

fn dir_bytes(p: &Path) -> (u64, u64) {
    let mut stack = vec![p.to_path_buf()];
    let (mut bytes, mut files) = (0u64, 0u64);
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => stack.push(e.path()),
                Ok(m) => {
                    bytes += m.len();
                    files += 1;
                }
                _ => {}
            }
        }
    }
    (bytes, files)
}

fn day_of(t: f64) -> String {
    crate::config::format_utc(t as u64)[..10].to_string()
}

impl Server {
    /// Pin a native view for the widget about to render or receive input.
    pub(super) fn pin_view(&mut self, view: Option<&str>, tab: Option<&str>) {
        if let Some(v) = view.filter(|v| !v.is_empty()) {
            if let Some(a) = Action::parse(&format!("View={v}")) {
                if crate::app::View::parse(v) != Some(self.app.ui.view) {
                    self.app.dispatch(a);
                }
            }
        }
        if let Some(t) = tab.filter(|t| !t.is_empty()) {
            if let Some(a) = Action::parse(&format!("TeamTab={t}")) {
                self.app.dispatch(a);
            }
        }
    }

    fn persona_model(&self, id: &str) -> (String, &'static str) {
        match self.graph.get(id).and_then(|e| e.prop("model")).and_then(Json::as_str).filter(|m| !m.trim().is_empty()) {
            Some(m) => (m.to_string(), "assigned"),
            None if self.app.cfg.ai.provider != ai::Provider::Off => (format!("{} · {}", self.app.cfg.ai.provider.name(), self.app.cfg.ai.model), "default"),
            None => (MODEL_NONE.to_string(), "default"),
        }
    }

    // ───────────────────────────── calendar ─────────────────────────────

    pub(super) fn schedule(&mut self, req: &Request) -> Response {
        let now = unix_now() as f64;
        let from = req.param("from").and_then(|v| v.parse::<f64>().ok()).unwrap_or(now - 86400.0);
        let to = req.param("to").and_then(|v| v.parse::<f64>().ok()).unwrap_or(now + 86400.0);
        if !(to > from) || to - from > 62.0 * 86400.0 {
            return Response::error(400, "window must be positive and at most 62 days");
        }
        let mut runs: Vec<RunRec> = self.past.clone();
        for r in &self.runs {
            if !runs.iter().any(|x| x.id == r.id) {
                runs.push(run_rec(r));
            }
        }
        let ws = &self.app.ws;
        let orders: Vec<OrderRec> = ws
            .orders
            .iter()
            .filter(|o| !o.paused)
            .filter_map(|o| {
                let a = ws.agent(o.agent)?;
                let next = crate::orders::next_fire(o, &|t| ws.on_duty(o.agent, &crate::clock::local(t)))? as f64;
                Some(OrderRec { id: o.id, agent: format!("agent:{}", graph::slugify(&format!("ws-{}", a.name))), text: o.text.clone(), next, timebox_secs: o.timebox as f64, action: o.action.name().to_string() })
            })
            .collect();
        let g = &self.graph;
        let mut items = schedule::build(&runs, &self.history, &orders, &self.plans, &|p| g.name_of(p).to_string(), now, from, to);
        items.extend(self.fleet_items(now, from, to));
        items.extend(crate::game::schedule_items(&self.app.paths.root, now, from, to));
        items.sort_by(|a, b| a.start.total_cmp(&b.start));
        let parent_of = |id: &str| g.edges.iter().find(|e| e.rel == Rel::Manages && e.to == id && e.from.starts_with("agent:")).map(|e| e.from.clone());
        let team_of = |id: &str| g.edges.iter().find(|e| e.rel == Rel::MemberOf && e.from == id).map(|e| e.to.clone());
        let agents: Vec<Json> = g
            .by_kind(Kind::Agent)
            .map(|a| {
                let (model, source) = self.persona_model(&a.id);
                let p = mesh::persona(&a.id);
                Json::obj(vec![
                    ("id", Json::str(&a.id)),
                    ("name", Json::str(&a.name)),
                    ("short", Json::str(p.map_or(a.name.as_str(), |p| p.short))),
                    ("kind", Json::str(if p.is_some() { "swarm" } else { "crew" })),
                    ("discipline", Json::str(p.map_or("crew", |p| p.discipline))),
                    ("focus", Json::str(p.map_or("", |p| p.focus))),
                    ("parent", parent_of(&a.id).map_or(Json::Null, |x| Json::Str(x))),
                    ("team", team_of(&a.id).map_or(Json::Null, |x| Json::Str(x))),
                    ("model", Json::Str(model)),
                    ("model_source", Json::str(source)),
                    ("status", Json::str(&a.status)),
                ])
            })
            .collect();
        let mut models: Vec<String> = vec![MODEL_NONE.to_string()];
        if self.app.cfg.ai.provider != ai::Provider::Off {
            models.push(format!("{} · {}", self.app.cfg.ai.provider.name(), self.app.cfg.ai.model));
        }
        for m in ["Anthropic · claude-opus-4", "Anthropic · claude-sonnet-4", "OpenRouter · deepseek/deepseek-v4.1-flash", "Google · gemini-2.5-pro", "Local · Ubuntu RTX 3070 (not connected)"] {
            if !models.iter().any(|x| x == m) {
                models.push(m.to_string());
            }
        }
        for a in g.by_kind(Kind::Agent) {
            if let Some(m) = a.prop("model").and_then(Json::as_str) {
                if !m.is_empty() && !models.iter().any(|x| x == m) {
                    models.push(m.to_string());
                }
            }
        }
        Response::json(
            Json::obj(vec![
                ("now", Json::Num(now)),
                ("from", Json::Num(from)),
                ("to", Json::Num(to)),
                ("agents", Json::Arr(agents)),
                ("items", Json::Arr(items.iter().map(schedule::Item::to_json).collect())),
                ("plans", Json::Arr(self.plans.iter().map(Plan::to_json).collect())),
                ("occurrences", Json::Arr(schedule::occurrences(&self.plans, from, to, &plan_offset, schedule::MAX_OCCURRENCES).iter().map(schedule::Occ::to_json).collect())),
                ("models", Json::Arr(models.iter().map(|m| Json::str(m)).collect())),
            ])
            .to_pretty(),
        )
    }

    pub(super) fn plan_post(&mut self, j: &Json) -> Response {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").trim().to_string();
        let n = |k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let agent = s("agent");
        if self.graph.get(&agent).is_none_or(|e| e.kind != Kind::Agent) {
            return Response::error(400, "unknown agent");
        }
        if let Err(e) = self.may_edit(Some(&agent)) {
            return Response::error(403, &e);
        }
        let id = j.get("id").and_then(Json::as_f64).map(|v| v as u64).filter(|v| *v > 0).unwrap_or_else(|| self.plans.iter().map(|p| p.id).max().unwrap_or(0) + 1);
        let p = Plan { id, agent: agent.clone(), title: s("title"), project: s("project"), start: n("start"), minutes: n("minutes"), why: s("why"), by: self.user.clone(), created: unix_now() as f64, deleted: false, folders: schedule::folders_of(j), kind: schedule::kind_of(j), with: s("with"), repeat: schedule::Repeat::from_json(j.get("repeat")) };
        if !p.with.is_empty() && self.graph.get(&p.with).is_none_or(|e| e.kind != Kind::Agent) {
            return Response::error(400, "unknown agent in `with`");
        }
        if let Err(e) = p.validate(unix_now() as f64) {
            return Response::error(400, &e);
        }
        if self.persist {
            append_jsonl(&self.app.paths.root.join("plans.jsonl"), &p.to_json());
        }
        let when = crate::clock::local(p.start as u64);
        let what = format!("planned “{}” for {:02}:{:02} ({} min)", p.title, when.hour, when.min, p.minutes);
        match self.plans.iter_mut().find(|q| q.id == id) {
            Some(q) => *q = p.clone(),
            None => self.plans.push(p.clone()),
        }
        let user = self.user.clone();
        self.emit(Event::sys(&user, &agent, "calendar", &what, "calendar drag", &p.why, "info"));
        Response::json(p.to_json().to_pretty())
    }

    // ───────────────────────── calendar settings & ICS ─────────────────────────

    /// POST /api/calendar/accent {accent: "#rrggbb"}
    pub(super) fn cal_accent_post(&mut self, j: &Json) -> Response {
        let Some(c) = j.get("accent").and_then(Json::as_str).and_then(hex_colour) else { return Response::error(400, "accent must be #rrggbb") };
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        let root = self.app.paths.root.clone();
        if let Err(e) = std::fs::write(root.join(CAL_SETTINGS_FILE), Json::obj(vec![("accent", Json::str(&c))]).to_pretty()) {
            return Response::error(500, &format!("save: {e}"));
        }
        Response::json(cal_state(&root).to_pretty())
    }

    /// POST /api/calendar/feed — (re)generate the ICS feed secret; the old URL stops working.
    pub(super) fn cal_feed_regen(&mut self) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        let secret = match crate::crypto::random_bytes::<32>() {
            Ok(b) => crate::crypto::hex(&b),
            Err(e) => return Response::error(500, &format!("random: {e}")),
        };
        let root = self.app.paths.root.clone();
        if let Err(e) = write_private(&root.join(CAL_FEED_SECRET_FILE), &secret) {
            return Response::error(500, &format!("save: {e}"));
        }
        let user = self.user.clone();
        self.emit(Event::sys(&user, &user, "calendar", "generated a new calendar feed URL", "settings", "the old .ics URL no longer works", "warn"));
        Response::json(cal_state(&root).to_pretty())
    }

    /// GET /cal/<secret>.ics — the secret in the path is the only credential
    /// (calendar clients cannot send our token header). `download=1` asks the
    /// browser to save it as a file.
    pub(super) fn cal_feed(&self, req: &Request) -> Response {
        let given = req.path.strip_prefix("/cal/").and_then(|p| p.strip_suffix(".ics")).unwrap_or("");
        let ok = cal_feed_secret(&self.app.paths.root).is_some_and(|s| schedule::feed_secret_ok(given) && http::token_eq(given, &s));
        if !ok {
            return Response::error(404, "not found");
        }
        let now = unix_now() as f64;
        let g = &self.graph;
        let name_of = |id: &str| g.get(id).map_or_else(|| id.to_string(), |e| e.name.clone());
        let live: Vec<schedule::LiveWork> = self
            .runs
            .iter()
            .filter(|r| r.status == "running")
            .flat_map(|r| {
                let rr = run_rec(r);
                let pname = g.name_of(&r.project).to_string();
                rr.steps
                    .into_iter()
                    .enumerate()
                    .filter(|(_, s)| s.status == "running" && s.started > 0.0)
                    .map(move |(i, s)| schedule::LiveWork { uid: format!("run-{}-step-{}", rr.id, i + 1), agent: s.persona.clone(), title: s.title.clone(), start: s.started, end: now.max(s.started + 60.0), description: format!("running now · project: {pname}\nswarm run #{} step {}", rr.id, i + 1) })
                    .collect::<Vec<_>>()
            })
            .collect();
        let ics = schedule::ics_calendar(&self.plans, &live, &name_of, &plan_offset, CAL_UID_HOST, now);
        let mut r = Response::bytes("text/calendar; charset=utf-8", ics.into_bytes());
        if req.param("download").is_some() {
            r.headers.push(("Content-Disposition", "attachment; filename=\"zorganic.ics\"".into()));
        }
        r
    }

    pub(super) fn plan_delete(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_f64).unwrap_or(0.0) as u64;
        let Some(i) = self.plans.iter().position(|p| p.id == id) else { return Response::error(404, "no such plan") };
        if let Err(e) = self.may_edit(Some(&self.plans[i].agent.clone())) {
            return Response::error(403, &e);
        }
        let mut p = self.plans.remove(i);
        p.deleted = true;
        if self.persist {
            append_jsonl(&self.app.paths.root.join("plans.jsonl"), &p.to_json());
        }
        let user = self.user.clone();
        self.emit(Event::sys(&user, &p.agent, "calendar", &format!("removed plan “{}”", p.title), "calendar", "", "warn"));
        Response::json("{\"ok\": true}".into())
    }

    pub(super) fn agent_model(&mut self, j: &Json) -> Response {
        let agent = j.get("agent").and_then(Json::as_str).unwrap_or("").to_string();
        let model = j.get("model").and_then(Json::as_str).unwrap_or("").trim().to_string();
        if model.chars().count() > 120 {
            return Response::error(400, "model name too long");
        }
        if self.graph.get(&agent).is_none_or(|e| e.kind != Kind::Agent) {
            return Response::error(404, "unknown agent");
        }
        if let Err(e) = self.may_edit(Some(&agent)) {
            return Response::error(403, &e);
        }
        if let Some(e) = self.graph.get_mut(&agent) {
            if model.is_empty() {
                e.props.retain(|(k, _)| k != "model");
            } else {
                e.set("model", Json::Str(model.clone()));
            }
            e.updated = unix_now();
        }
        self.save_graph();
        let user = self.user.clone();
        let what = if model.is_empty() { "model reset to the default".to_string() } else { format!("model set to {model}") };
        self.emit(Event::sys(&user, &agent, "calendar · models", &what, "model picker", "which model answers for this agent", "info"));
        let (m, src) = self.persona_model(&agent);
        Response::json(Json::obj(vec![("model", Json::Str(m)), ("model_source", Json::str(src))]).to_pretty())
    }

    // ───────────────────────────── learning ─────────────────────────────

    pub(super) fn learn_profile(&self) -> Json {
        let events: Vec<&Event> = self.mesh.iter().collect();
        let mut reach: HashMap<String, f64> = HashMap::new();
        for t in &self.telemetry {
            if t.get("kind").and_then(Json::as_str) == Some("reach") {
                *reach.entry(t.get("path").and_then(Json::as_str).unwrap_or("").to_string()).or_default() += 1.0;
            }
        }
        let reach: Vec<(String, f64)> = reach.into_iter().collect();
        learn::profile(&self.user, &events, &self.feedback, &reach)
    }

    pub(super) fn learn_post(&mut self, j: &Json) -> Response {
        let f = learn::Feedback {
            t: unix_now() as f64,
            by: self.user.clone(),
            agent: j.get("agent").and_then(Json::as_str).unwrap_or("").to_string(),
            seq: j.get("seq").and_then(Json::as_f64).unwrap_or(0.0) as u64,
            verdict: j.get("verdict").and_then(Json::as_str).unwrap_or("").to_string(),
            note: j.get("note").and_then(Json::as_str).unwrap_or("").trim().to_string(),
        };
        if let Err(e) = f.validate() {
            return Response::error(400, &e);
        }
        if !f.agent.is_empty() && mesh::persona(&f.agent).is_none() && self.graph.get(&f.agent).is_none() {
            return Response::error(400, "unknown agent");
        }
        if self.persist {
            append_jsonl(&self.app.paths.root.join("learn.jsonl"), &f.to_json());
        }
        let user = self.user.clone();
        let to = if f.agent.is_empty() { "*".to_string() } else { f.agent.clone() };
        let what = match f.verdict.as_str() {
            "up" => "👍 good work".to_string(),
            "down" => "👎 not good".to_string(),
            "correct" => format!("correction: {}", f.note),
            _ => format!("standing rule: {}", f.note),
        };
        let why = if f.seq > 0 { format!("about event #{}", f.seq) } else { "owner feedback".to_string() };
        self.feedback.push(f);
        self.emit(Event::sys(&user, &to, "learning", &what, "feedback", &why, "info"));
        Response::json(self.learn_profile().to_pretty())
    }

    // ───────────────────────────── consumption ─────────────────────────────

    pub(super) fn record_usage(&mut self, job: &AiJob) -> f64 {
        let (ok, out) = match &job.result {
            Ok(a) => (true, a.chars().count()),
            Err(_) => (false, 0),
        };
        // Providers' token counts are not parsed yet: estimate ~4 chars per
        // token and ~1 token per 750 image bytes, and say so.
        let tin = (job.prompt_chars as f64 / 4.0 + job.image_bytes as f64 / 750.0).round();
        let tout = (out as f64 / 4.0).round();
        let rec = Json::obj(vec![
            ("t", Json::Num(unix_now() as f64)),
            ("agent", Json::str(&job.agent)),
            ("provider", Json::str(self.app.cfg.ai.provider.name())),
            ("model", Json::str(&job.model)),
            ("tokens_in", Json::Num(tin)),
            ("tokens_out", Json::Num(tout)),
            ("estimated", Json::Bool(true)),
            ("ms", Json::Num(job.ms as f64)),
            ("ok", Json::Bool(ok)),
            ("bundle", Json::Str(job.dir.to_string_lossy().into_owned())),
        ]);
        if self.persist {
            append_jsonl(&self.app.paths.root.join("usage.jsonl"), &rec);
        }
        self.usage.push(rec);
        tin + tout
    }

    pub(super) fn usage_json(&self) -> Json {
        let now = unix_now() as f64;
        let month = &day_of(now)[..7];
        let today = day_of(now);
        let num = |j: &Json, k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let str_ = |j: &Json, k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let mut by_model: HashMap<String, (f64, f64)> = HashMap::new();
        let mut by_agent: HashMap<String, (f64, f64)> = HashMap::new();
        let mut by_day: HashMap<String, (f64, f64)> = HashMap::new();
        let (mut calls, mut tokens, mut month_tokens, mut today_tokens, mut failed) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for u in &self.usage {
            let t = num(u, "tokens_in") + num(u, "tokens_out");
            let d = day_of(num(u, "t"));
            calls += 1.0;
            tokens += t;
            if d.starts_with(month) {
                month_tokens += t;
            }
            if d == today {
                today_tokens += t;
            }
            if u.get("ok").and_then(Json::as_bool) == Some(false) {
                failed += 1.0;
            }
            for (m, k) in [(&mut by_model, format!("{} · {}", str_(u, "provider"), str_(u, "model"))), (&mut by_agent, str_(u, "agent")), (&mut by_day, d)] {
                let e = m.entry(k).or_default();
                e.0 += 1.0;
                e.1 += t;
            }
        }
        let rows = |m: HashMap<String, (f64, f64)>, key: &str| {
            let mut v: Vec<(String, (f64, f64))> = m.into_iter().collect();
            v.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1).then_with(|| a.0.cmp(&b.0)));
            Json::Arr(v.into_iter().map(|(k, (c, t))| Json::obj(vec![(key, Json::Str(k)), ("calls", Json::Num(c)), ("tokens", Json::Num(t))])).collect())
        };
        // Compute: seconds of pipeline work, per project and per agent.
        let mut by_project: HashMap<String, (f64, f64)> = HashMap::new();
        let mut by_step_agent: HashMap<String, (f64, f64)> = HashMap::new();
        let mut secs = 0.0;
        for r in &self.past {
            let rs: f64 = r.steps.iter().map(|s| s.ms / 1000.0).sum();
            secs += rs;
            let e = by_project.entry(self.graph.name_of(&r.project).to_string()).or_default();
            e.0 += 1.0;
            e.1 += rs;
            for s in &r.steps {
                let e = by_step_agent.entry(s.persona.clone()).or_default();
                e.0 += 1.0;
                e.1 += s.ms / 1000.0;
            }
        }
        let secs_rows = |m: HashMap<String, (f64, f64)>, key: &str| {
            let mut v: Vec<(String, (f64, f64))> = m.into_iter().collect();
            v.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
            Json::Arr(v.into_iter().map(|(k, (c, s))| Json::obj(vec![(key, Json::Str(k)), ("count", Json::Num(c)), ("seconds", Json::Num((s * 10.0).round() / 10.0))])).collect())
        };
        let root = &self.app.paths.root;
        let (pbytes, pfiles) = dir_bytes(&root.join("prompts"));
        let flen = |f: &str| std::fs::metadata(root.join(f)).map(|m| m.len()).unwrap_or(0) as f64;
        let (dbytes, dfiles) = dir_bytes(root);
        // Subscriptions = service entities, with the owner's plan fields.
        let subs: Vec<Json> = self
            .graph
            .by_kind(Kind::Service)
            .map(|s| {
                let p = |k: &str| s.prop(k).cloned().unwrap_or(Json::Null);
                let name = s.name.to_lowercase();
                let used: f64 = self.usage.iter().filter(|u| day_of(num(u, "t")).starts_with(month) && str_(u, "provider").to_lowercase().split_whitespace().next().is_some_and(|w| name.contains(w))).map(|u| num(u, "tokens_in") + num(u, "tokens_out")).sum();
                Json::obj(vec![
                    ("id", Json::str(&s.id)),
                    ("name", Json::str(&s.name)),
                    ("status", Json::str(&s.status)),
                    ("prov", Json::str(s.prov.id())),
                    ("note", p("note")),
                    ("plan", p("plan")),
                    ("monthly_cost", p("monthly_cost")),
                    ("currency", p("currency")),
                    ("token_limit_month", p("token_limit_month")),
                    ("renews_day", p("renews_day")),
                    ("tokens_this_month", Json::Num(used)),
                ])
            })
            .collect();
        Json::obj(vec![
            ("now", Json::Num(now)),
            ("ai", Json::obj(vec![
                ("calls", Json::Num(calls)),
                ("failed", Json::Num(failed)),
                ("tokens", Json::Num(tokens)),
                ("tokens_today", Json::Num(today_tokens)),
                ("tokens_month", Json::Num(month_tokens)),
                ("estimated", Json::Bool(true)),
                ("budget_daily", Json::Num(TOKEN_BUDGET_DAILY as f64)),
                ("budget_monthly", Json::Num(TOKEN_BUDGET_MONTHLY as f64)),
                ("by_model", rows(by_model, "model")),
                ("by_agent", rows(by_agent, "agent")),
                ("by_day", rows(by_day, "day")),
                ("recent", Json::Arr(self.usage.iter().rev().take(30).cloned().collect())),
            ])),
            ("compute", Json::obj(vec![("runs", Json::Num(self.past.len() as f64)), ("seconds", Json::Num((secs * 10.0).round() / 10.0)), ("by_project", secs_rows(by_project, "project")), ("by_agent", secs_rows(by_step_agent, "agent")), ("dev_servers", Json::Num(self.procs.list.iter().filter(|p| p.running()).count() as f64))])),
            ("storage", Json::obj(vec![
                ("data_dir", Json::Str(root.to_string_lossy().into_owned())),
                ("data_bytes", Json::Num(dbytes as f64)),
                ("data_files", Json::Num(dfiles as f64)),
                ("prompts_bytes", Json::Num(pbytes as f64)),
                ("prompts_files", Json::Num(pfiles as f64)),
                ("mesh_bytes", Json::Num(flen("mesh.jsonl"))),
                ("index_items", Json::Num(self.app.tree.len() as f64)),
            ])),
            ("subscriptions", Json::Arr(subs)),
        ])
    }

    pub(super) fn subscription_post(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_str).unwrap_or("").to_string();
        if self.graph.get(&id).is_none_or(|e| e.kind != Kind::Service) {
            return Response::error(404, "unknown service");
        }
        if let Err(e) = self.may_edit(Some(&id)) {
            return Response::error(403, &e);
        }
        let mut changed = Vec::new();
        if let Some(e) = self.graph.get_mut(&id) {
            for k in ["plan", "monthly_cost", "currency", "token_limit_month", "renews_day", "status"] {
                match j.get(k) {
                    Some(Json::Str(v)) if k == "status" && !v.trim().is_empty() => {
                        e.status = v.trim().chars().take(40).collect();
                        changed.push(k);
                    }
                    Some(Json::Str(v)) if v.chars().count() <= 80 => {
                        e.set(k, Json::Str(v.trim().to_string()));
                        changed.push(k);
                    }
                    Some(Json::Num(n)) if n.is_finite() && *n >= 0.0 => {
                        e.set(k, Json::Num(*n));
                        changed.push(k);
                    }
                    Some(Json::Null) => {
                        e.props.retain(|(x, _)| x != k);
                        changed.push(k);
                    }
                    _ => {}
                }
            }
            e.prov = Prov::User;
            e.updated = unix_now();
        }
        self.save_graph();
        let user = self.user.clone();
        let name = self.graph.name_of(&id).to_string();
        self.emit(Event::sys(&user, "zorganic", "Settings › Plans & usage", &format!("updated {name}: {}", changed.join(", ")), "settings", "track what each subscription costs and allows", "info"));
        Response::json("{\"ok\": true}".into())
    }

    // ───────────────────────────── captures ─────────────────────────────

    pub(super) fn bundle_dir(&self, s: &str) -> Option<PathBuf> {
        let root = self.app.paths.root.join("prompts");
        let name = Path::new(s).file_name()?.to_str()?.to_string();
        if name.starts_with('.') || name.contains("..") {
            return None;
        }
        let d = root.join(name);
        d.is_dir().then_some(d)
    }

    pub(super) fn prompts_list(&self) -> Json {
        let root = self.app.paths.root.join("prompts");
        let mut v: Vec<(f64, Json)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten().filter(|e| e.path().is_dir()) {
                let d = e.path();
                let md = std::fs::read_to_string(d.join("prompt.md")).unwrap_or_default();
                let title = if md.is_empty() { "capture — not sent yet".to_string() } else { md.lines().find(|l| !l.trim().is_empty() && *l != "# Task").unwrap_or("").trim_start_matches("# Visual prompt — ").chars().take(160).collect() };
                let to = std::fs::read_to_string(d.join("recipients.txt")).unwrap_or_default();
                let imgs: Vec<Json> = ["shot.png", "annotated.png"].iter().filter(|f| d.join(f).is_file()).map(|f| Json::str(f)).collect();
                let answers: Vec<Json> = std::fs::read_dir(&d).into_iter().flatten().flatten().filter_map(|f| f.file_name().to_str().map(String::from)).filter(|f| f.starts_with("answer")).map(Json::Str).collect();
                let t = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
                let (bytes, _) = dir_bytes(&d);
                v.push((
                    t,
                    Json::obj(vec![
                        ("dir", Json::Str(d.to_string_lossy().into_owned())),
                        ("name", Json::Str(e.file_name().to_string_lossy().into_owned())),
                        ("title", Json::Str(title)),
                        ("to", Json::Arr(to.lines().filter(|l| !l.is_empty()).map(Json::str).collect())),
                        ("images", Json::Arr(imgs)),
                        ("answers", Json::Arr(answers)),
                        ("bytes", Json::Num(bytes as f64)),
                        ("t", Json::Num(t)),
                    ]),
                ));
            }
        }
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        Json::Arr(v.into_iter().take(200).map(|(_, j)| j).collect())
    }

    pub(super) fn prompt_image(&self, req: &Request) -> Response {
        let Some(d) = req.param("dir").and_then(|s| self.bundle_dir(s)) else { return Response::error(404, "unknown bundle") };
        let f = req.param("f").unwrap_or("shot.png");
        if !matches!(f, "shot.png" | "annotated.png") {
            return Response::error(400, "only shot.png or annotated.png");
        }
        match std::fs::read(d.join(f)) {
            Ok(b) => Response::bytes("image/png", b),
            Err(_) => Response::error(404, "no such image"),
        }
    }

    /// Every capture is written to disk at once: prompts/<stamp>-capture/shot.png
    /// (+ capture.json with the page it came from), so captures are real
    /// files the owner can find, list and delete — not only browser memory.
    pub(super) fn capture_save(&mut self, j: &Json) -> Response {
        let Some(png) = j.get("shot").and_then(Json::as_str).and_then(http::png_data_url) else { return Response::error(400, "shot must be a PNG data URL") };
        let stamp = format!("{}-{}-capture", crate::config::format_utc(unix_now()).replace([' ', ':'], "").replace("UTC", ""), self.mesh.last_seq() + 1);
        let dir = self.app.paths.root.join("prompts").join(&stamp);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("shot.png"), &png)) {
            return Response::error(500, &format!("could not save the capture: {e}"));
        }
        let meta = Json::obj(vec![("t", Json::Num(unix_now() as f64)), ("page", j.get("page").cloned().unwrap_or(Json::Null)), ("project", j.get("project").cloned().unwrap_or(Json::Null)), ("bytes", Json::Num(png.len() as f64))]);
        let _ = std::fs::write(dir.join("capture.json"), meta.to_pretty());
        let user = self.user.clone();
        let place = dir.to_string_lossy().into_owned();
        self.emit(Event::sys(&user, "agent:uiux", &place, "captured the preview", "📷 Capture (WebKit snapshot)", "a picture to annotate and send to agents", "info").payload(Json::obj(vec![("bytes", Json::Num(png.len() as f64))])));
        Response::json(Json::obj(vec![("dir", Json::Str(place)), ("file", Json::Str(dir.join("shot.png").to_string_lossy().into_owned())), ("bytes", Json::Num(png.len() as f64))]).to_pretty())
    }

    pub(super) fn prompt_reveal(&self, j: &Json) -> Response {
        let target = match j.get("dir").and_then(Json::as_str) {
            Some(s) if !s.is_empty() => match self.bundle_dir(s) {
                Some(d) => d,
                None => return Response::error(404, "unknown bundle"),
            },
            _ => self.app.paths.root.join("prompts"),
        };
        let _ = std::fs::create_dir_all(&target);
        crate::osshell::reveal(&target);
        Response::json(Json::obj(vec![("path", Json::Str(target.to_string_lossy().into_owned()))]).to_pretty())
    }

    pub(super) fn prompt_delete(&mut self, j: &Json) -> Response {
        let Some(d) = j.get("dir").and_then(Json::as_str).and_then(|s| self.bundle_dir(s)) else { return Response::error(404, "unknown bundle") };
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        if let Err(e) = std::fs::remove_dir_all(&d) {
            return Response::error(500, &format!("delete failed: {e}"));
        }
        let user = self.user.clone();
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.emit(Event::sys(&user, "zorganic", "Studio › captures", &format!("deleted capture bundle {name}"), "delete button", "the owner removed it", "warn"));
        Response::json("{\"ok\": true}".into())
    }

    /// Ask one or more agents about a bundle; each answers with ITS model.
    pub(super) fn prompt_ask_many(&mut self, j: &Json) -> Response {
        let Some(dir) = j.get("dir").and_then(Json::as_str).and_then(|s| self.bundle_dir(s)).filter(|d| d.join("prompt.md").is_file()) else { return Response::error(400, "unknown prompt bundle") };
        let base = self.app.cfg.ai.clone();
        if base.provider == ai::Provider::Off {
            return Response::error(412, "AI is Offline — choose a provider in Settings › AI");
        }
        let key = ai::keychain_get(base.provider.id());
        if key.is_none() {
            return Response::error(412, &format!("no {} API key in the Keychain — add it in Settings › AI", base.provider.name()));
        }
        let mut agents: Vec<String> = match j.get("agents") {
            Some(Json::Arr(v)) => v.iter().filter_map(Json::as_str).map(String::from).take(8).collect(),
            _ => Vec::new(),
        };
        if agents.is_empty() {
            agents.push(String::new());
        }
        let md = std::fs::read_to_string(dir.join("prompt.md")).unwrap_or_default();
        let img = std::fs::read(dir.join("annotated.png")).or_else(|_| std::fs::read(dir.join("shot.png"))).ok();
        let user = self.user.clone();
        let mut asked = Vec::new();
        for agent in agents {
            let mut cfg = base.clone();
            if !agent.is_empty() {
                let (m, src) = self.persona_model(&agent);
                if m == MODEL_NONE {
                    continue;
                }
                // an assigned "Provider · model" keeps only the model part for the configured provider
                if src == "assigned" {
                    cfg.model = m.rsplit(" · ").next().unwrap_or(&m).to_string();
                }
            }
            let to = if agent.is_empty() { "agent:ai".to_string() } else { agent.clone() };
            let persona_hint = mesh::persona(&to).map_or(String::new(), |p| format!("\n\nAnswer as the {} ({}).", p.name, p.focus));
            let text = format!("{md}{persona_hint}");
            self.emit(Event::sys(&user, &to, &dir.to_string_lossy(), "asked for an answer on a visual prompt", &format!("{} · {}", cfg.provider.name(), cfg.model), "a second opinion with the exact element, code and screenshot", "start"));
            let (tx, key, img, dir) = (self.ai_tx.clone(), key.clone(), img.clone(), dir.clone());
            asked.push(Json::obj(vec![("agent", Json::Str(to.clone())), ("model", Json::Str(cfg.model.clone()))]));
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let result = ask_with_image(&cfg, key, &text, img.as_deref());
                let _ = tx.send(AiJob { dir, agent, model: cfg.model.clone(), prompt_chars: text.len(), image_bytes: img.as_ref().map_or(0, Vec::len), ms: t0.elapsed().as_millis() as u64, result });
            });
        }
        if asked.is_empty() {
            return Response::error(412, "the chosen agents have no AI model (they only run commands) — assign one in Calendar › model");
        }
        Response::json(Json::obj(vec![("pending", Json::Arr(asked))]).to_pretty())
    }
}
