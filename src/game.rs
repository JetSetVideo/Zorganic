//! Game layer + project planning.
//!
//! Activity is never invented: it is read from the Terminal workspace logs
//! (`<data>/term/*/`), so XP, streaks and quests only move when agents really
//! work. The client turns events into XP, levels, quests and achievements.
//!
//! Planning: per-project category, deadline (YYYY-MM-DD) and priority in
//! `<data>/projplan.json`.
//!
//! Routes: GET /api/game · POST /api/game/project {path, category?, deadline?, priority?}

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Categories, in display order: (id, label, hue).
pub const CATEGORIES: [(&str, &str, u32); 9] = [
    ("game", "Games", 280),
    ("film", "Film & video", 340),
    ("media", "Media software", 200),
    ("ai", "AI & tools", 170),
    ("trading", "Trading & finance", 45),
    ("web", "Web & sites", 220),
    ("lore", "Lore & writing", 20),
    ("infra", "System & infra", 120),
    ("other", "Other", 0),
];
const DAYS_BACK: f64 = 120.0 * 86400.0;

/// Best guess of a category from a project's name and path (pure).
pub fn guess_category(name: &str, path: &str) -> &'static str {
    // The name and its parent folder only: the home folder ("jetsetvideo") must not count.
    let parent = std::path::Path::new(path).parent().and_then(|p| p.file_name()).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let t = format!(" {} {} ", name, parent).to_ascii_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w));
    if has(&["tcg", "game", "synthop", "eunonym", "minecraft", "pokemon", "battle", "grancia", "threejs", "darkestlight", "dungeon"]) { "game" }
    else if has(&["film", "movie", "cinema", "montage", "trailer"]) { "film" }
    else if has(&["comfy", "stem", "voice", "audio", "media", "studio", "spooty", "tts", "vox", "stable-diffusion"]) { "media" }
    else if has(&["trad", "strades", "finance", "crypto", "mixer"]) { "trading" }
    else if has(&["site", "web", "nuxt", "portfolio", "blog", "page_perso", "nft"]) { "web" }
    else if has(&["lore", "wiki", "notion", "story", "book"]) { "lore" }
    else if has(&["ai-", "-ai", " ai", "chatdev", "cognee", "scrap", "llm", "agent", "hermes", "arstechnic", "model"]) { "ai" }
    else if has(&["zorganic", "dotfiles", "config", "server", "infra", "launcher", "backup", "datamanager"]) { "infra" }
    else { "other" }
}

fn plan_path(root: &Path) -> std::path::PathBuf { root.join("projplan.json") }

pub fn plans(root: &Path) -> BTreeMap<String, Json> {
    match fs::read_to_string(plan_path(root)).ok().and_then(|t| json::parse(&t).ok()) {
        Some(Json::Obj(kv)) => kv.into_iter().collect(),
        _ => BTreeMap::new(),
    }
}

fn valid_date(d: &str) -> bool {
    d.is_empty() || (d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' && d.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()))
}

pub fn set_project(root: &Path, body: &Json) -> Result<Json, String> {
    let path = body.get("path").and_then(Json::as_str).unwrap_or("").trim().to_string();
    if path.is_empty() || !Path::new(&path).is_absolute() { return Err("path must be an absolute folder".into()); }
    load(&plan_path(root))?;
    let mut all = plans(root);
    let mut e = match all.get(&path) { Some(Json::Obj(kv)) => kv.clone(), _ => vec![] };
    let mut put = |k: &str, v: Json| { e.retain(|(x, _)| x != k); e.push((k.to_string(), v)); };
    if let Some(c) = body.get("category").and_then(Json::as_str) {
        if !CATEGORIES.iter().any(|x| x.0 == c) { return Err(format!("unknown category {c}")); }
        put("category", Json::str(c));
    }
    if let Some(d) = body.get("deadline").and_then(Json::as_str) {
        if !valid_date(d) { return Err("deadline must be YYYY-MM-DD".into()); }
        put("deadline", Json::str(d));
    }
    if let Some(b) = body.get("autopush").and_then(Json::as_bool) { put("autopush", Json::Bool(b)); }
    if let Some(a) = body.get("agent").and_then(Json::as_str) { put("agent", Json::Str(agent_key(a))); }
    if let Some(p) = body.get("priority").and_then(Json::as_f64) { put("priority", Json::Num(p.clamp(0.0, 3.0).round())); }
    let mut e = Json::Obj(e);
    set_kv(&mut e, "rev", Json::Num(next_rev(all.values())));
    set_kv(&mut e, "by", Json::Str(crate::sync::config(root).host));
    all.insert(path, e);
    store(&plan_path(root), &Json::Obj(all.into_iter().collect()))?;
    Ok(Json::Bool(true))
}

// ═══════════════════════════════ files ═══════════════════════════════

/// Read a state file. `Err` = it exists but is damaged; a copy is kept as `<file>.bad`.
fn load(p: &Path) -> Result<Option<Json>, String> {
    let Ok(t) = fs::read_to_string(p) else { return Ok(None) };
    json::parse(&t).map(Some).map_err(|_| {
        let bad = p.with_extension("json.bad");
        if !bad.exists() { let _ = fs::copy(p, &bad); }
        format!("{} is damaged (a copy is kept as {})", p.display(), bad.display())
    })
}
fn store(p: &Path, j: &Json) -> Result<(), String> { crate::config::atomic_write(p, j.to_pretty().as_bytes()).map_err(|e| e.to_string()) }
fn num(j: &Json, k: &str) -> f64 { j.get(k).and_then(Json::as_f64).unwrap_or(0.0) }
fn st(j: &Json, k: &str) -> String { j.get(k).and_then(Json::as_str).unwrap_or("").to_string() }
fn yes(j: &Json, k: &str) -> bool { j.get(k).and_then(Json::as_bool) == Some(true) }
pub fn set_kv(j: &mut Json, k: &str, v: Json) { if let Json::Obj(kv) = j { kv.retain(|(x, _)| x != k); kv.push((k.to_string(), v)); } }
fn del_kv(j: &mut Json, k: &str) { if let Json::Obj(kv) = j { kv.retain(|(x, _)| x != k); } }

// ═══════════════════════════════ activity ═══════════════════════════════
// One pass over the Terminal workspace logs feeds XP events, trails, history
// and "last worked". A log file is parsed again only after it has changed.

struct Turn { start: f64, end: f64, status: &'static str, input: String, reply: String }
#[derive(Default)]
struct LogFacts { turns: Vec<Turn>, events: Vec<(f64, &'static str)>, open: Option<(f64, String)>, last: f64 }

fn parse_log(text: &str) -> LogFacts {
    let mut f = LogFacts::default();
    for l in text.lines() {
        let Ok(e) = json::parse(l) else { continue };
        let (ts, body) = (num(&e, "ts"), st(&e, "text"));
        f.last = f.last.max(ts);
        match st(&e, "kind").as_str() {
            "in" => {
                if st(&e, "from") == "owner" { f.events.push((ts, if body.starts_with("Idea from the owner") { "idea" } else { "order" })); }
                f.open = Some((ts, body.chars().take(140).collect()));
            }
            k @ ("out" | "err") => {
                let done = k == "out" && crate::term::says_done(&body);
                f.events.push((ts, if k == "err" { "error" } else { "turn" }));
                if done { f.events.push((ts, "done")); }
                if let Some((start, input)) = f.open.take() {
                    f.turns.push(Turn { start, end: ts, status: if k == "err" { "failed" } else if done { "done" } else { "ok" }, input, reply: body.chars().take(240).collect() });
                }
            }
            _ => {}
        }
    }
    f
}

struct Log { ws: String, title: String, path: String, created: f64, agent: String, facts: std::sync::Arc<LogFacts> }

fn logs(root: &Path) -> Vec<Log> {
    type Cache = BTreeMap<std::path::PathBuf, (u64, std::time::SystemTime, std::sync::Arc<LogFacts>)>;
    static CACHE: std::sync::Mutex<Cache> = std::sync::Mutex::new(BTreeMap::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for ws in fs::read_dir(root.join("term")).into_iter().flatten().flatten() {
        let Some(m) = fs::read_to_string(ws.path().join("ws.json")).ok().and_then(|t| json::parse(&t).ok()) else { continue };
        for f in fs::read_dir(ws.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") { continue; }
            let Ok(md) = f.metadata() else { continue };
            let key = (md.len(), md.modified().unwrap_or(std::time::UNIX_EPOCH));
            let facts = match cache.get(&p) {
                Some((n, t, facts)) if (*n, *t) == key => facts.clone(),
                _ => { let facts = std::sync::Arc::new(parse_log(&fs::read_to_string(&p).unwrap_or_default())); cache.insert(p.clone(), (key.0, key.1, facts.clone())); facts }
            };
            let agent = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_string();
            out.push(Log { ws: st(&m, "id"), title: st(&m, "title"), path: st(&m, "path"), created: num(&m, "created"), agent, facts });
        }
    }
    out
}

/// Last agent activity per project folder (unix s).
pub fn last_worked(root: &Path) -> BTreeMap<String, u64> {
    let mut m: BTreeMap<String, u64> = BTreeMap::new();
    for l in logs(root) { let e = m.entry(l.path).or_default(); *e = (*e).max(l.facts.last as u64); }
    m
}

/// Activity events from every workspace log: dispatch · turn · idea · order · done · error.
fn events(root: &Path, since: f64) -> Vec<Json> {
    let mut out: Vec<(f64, &str, String)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for l in logs(root) {
        if l.created >= since && seen.insert(l.ws.clone()) { out.push((l.created, "dispatch", l.path.clone())); }
        out.extend(l.facts.events.iter().filter(|e| e.0 >= since).map(|e| (e.0, e.1, l.path.clone())));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(t, k, p)| Json::obj(vec![("t", Json::Num(t)), ("k", Json::str(k)), ("p", Json::Str(p))])).collect()
}

/// Agent turns that touch [from, to], oldest first. A turn without an answer is
/// `running` while its agent is busy, else `interrupted`.
pub fn trails(root: &Path, from: f64, to: f64) -> Vec<Json> {
    let busy: Vec<(String, String)> = crate::term::running().into_iter().map(|r| (r.ws, r.name.to_ascii_lowercase())).collect();
    let mut out = Vec::new();
    for l in logs(root) {
        let row = |start: f64, end: f64, status: &str, input: &str, reply: &str| Json::obj(vec![
            ("ws", Json::str(&l.ws)), ("agent", Json::str(&l.agent)), ("path", Json::str(&l.path)), ("title", Json::str(&l.title)), ("start", Json::Num(start)), ("end", Json::Num(end)),
            ("status", Json::str(status)), ("input", Json::str(input)), ("reply", Json::str(reply))]);
        out.extend(l.facts.turns.iter().filter(|t| t.end >= from && t.start <= to).map(|t| row(t.start, t.end, t.status, &t.input, &t.reply)));
        if let Some((s, input)) = &l.facts.open {
            let on = busy.iter().any(|(w, a)| *w == l.ws && *a == l.agent.to_ascii_lowercase());
            let end = if on { to.min(crate::term::now_s() as f64) } else { *s + 30.0 };
            if end >= from && *s <= to { out.push(row(*s, end.max(*s), if on { "running" } else { "interrupted" }, input, "")); }
        }
    }
    out.sort_by(|a, b| num(a, "start").total_cmp(&num(b, "start")));
    out
}

/// Per project: the last 2 changes (agent turn or commit) and the next 2 runs.
pub fn recent_and_next(root: &Path, now: f64) -> BTreeMap<String, (Vec<Json>, Vec<Json>)> {
    let mut m: BTreeMap<String, (Vec<Json>, Vec<Json>)> = BTreeMap::new();
    for t in trails(root, 0.0, now + 1.0) {
        let text = { let r = st(&t, "reply"); if r.is_empty() { st(&t, "input") } else { r } };
        let row = Json::obj(vec![("t", Json::Num(num(&t, "end"))), ("who", Json::Str(st(&t, "agent"))), ("text", Json::Str(text)), ("status", Json::Str(st(&t, "status"))), ("kind", Json::str("turn"))]);
        m.entry(st(&t, "path")).or_default().0.push(row);
    }
    for (path, c) in crate::projmeta::last_commits() { m.entry(path).or_default().0.push(c); }
    for v in m.values_mut() {
        v.0.sort_by(|a, b| num(b, "t").total_cmp(&num(a, "t")));
        v.0.truncate(2);
    }
    for u in upcoming(root, now, now, now + 31.0 * 86400.0) {
        let v = &mut m.entry(st(&u, "path")).or_default().1;
        if v.len() < 2 { v.push(u); }
    }
    m
}

pub fn get(root: &Path, now: f64) -> Json {
    let cats = CATEGORIES.iter().map(|(id, l, h)| Json::obj(vec![("id", Json::str(id)), ("label", Json::str(l)), ("hue", Json::Num(*h as f64))])).collect();
    let me = crate::sync::config(root).host;
    let routines = live_routines(&routines(root)).into_iter().map(|mut r| {
        let (next, kind, path, host) = (next_run(&r, now), current_kind(&r), st(&r, "path"), st(&r, "host"));
        set_kv(&mut r, "next", Json::Num(next));
        set_kv(&mut r, "now_kind", Json::Str(kind));
        set_kv(&mut r, "locked", Json::Bool(!crate::projmeta::may_agents_edit(&path)));
        set_kv(&mut r, "from_host", Json::Str(if host == me { String::new() } else { host }));
        r
    }).collect();
    let names: std::collections::BTreeSet<&str> = KINDS.iter().map(|k| k.2).collect();
    Json::obj(vec![
        ("now", Json::Num(now)),
        ("categories", Json::Arr(cats)),
        ("plans", Json::Obj(plans(root).into_iter().collect())),
        ("events", Json::Arr(events(root, now - DAYS_BACK))),
        ("queue", queue(root)),
        ("routines", Json::Arr(routines)),
        ("patterns", Json::Arr(PATTERNS.iter().map(|(id, l, ks)| Json::obj(vec![("id", Json::str(id)), ("label", Json::str(l)), ("kinds", Json::Arr(ks.iter().map(|k| Json::str(k)).collect()))])).collect())),
        ("agents", Json::Obj(agent_profiles(root).into_iter().filter(|(_, p)| !yes(p, "deleted")).collect())),
        ("default_specialty", Json::Obj(names.into_iter().map(|n| (n.to_string(), Json::Str(default_specialty(n)))).collect())),
        ("day", Json::Obj(crate::term::auto_turns_today().into_iter().map(|(p, n)| (p, Json::Num(n as f64))).collect())),
        ("sync", crate::sync::status(root)),
        ("kinds", Json::Arr(KINDS.iter().map(|k| Json::obj(vec![("id", Json::str(k.0)), ("label", Json::str(k.1)), ("agent", Json::str(k.2)), ("what", Json::str(k.3))])).collect())),
    ])
}

// ═══════════════════════════════ queue ═══════════════════════════════
// Projects dropped on the clock ring and due routines wait here; a dispatcher
// thread starts the next one when fewer than `parallel` dispatched agents are
// busy. Only projects the owner marked workable (role "active") are accepted.

pub const DEFAULT_GOAL: &str = "Read the README, TODOs and recent commits. Write docs/agent-plan.md as a checklist (`- [ ]`) of the most valuable next steps for this project, then do them one by one, ticking each. Keep the docs in sync with the code. End with STATUS: continue while items are open, and with STATUS: done when none is.";
const QUEUE_KEEP: f64 = 6.0;
/// Automatic turns one project may use per day, unless the owner sets another limit.
pub const DAY_LIMIT: f64 = 40.0;
/// Who works on a project when nobody was chosen.
pub const DEFAULT_AGENT: &str = "Scout";

fn queue_path(root: &Path) -> std::path::PathBuf { root.join("queue.json") }
/// Guards queue.json and routines.json. Never call a function that takes it while holding it.
static QLOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn queue(root: &Path) -> Json {
    let empty = |paused: bool| Json::obj(vec![("parallel", Json::Num(1.0)), ("paused", Json::Bool(paused)), ("day_limit", Json::Num(DAY_LIMIT)), ("items", Json::Arr(vec![]))]);
    match load(&queue_path(root)) {
        Ok(Some(mut q)) => { if q.get("day_limit").is_none() { set_kv(&mut q, "day_limit", Json::Num(DAY_LIMIT)); } q }
        Ok(None) => empty(false),
        // Damaged: stay paused rather than start work nobody can account for.
        Err(e) => { let mut q = empty(true); set_kv(&mut q, "last_error", Json::Str(e)); q }
    }
}
fn items(q: &Json) -> Vec<Json> { match q.get("items") { Some(Json::Arr(a)) => a.clone(), _ => vec![] } }
fn with_queue(root: &Path, f: impl FnOnce(&mut Vec<Json>, &mut Json) -> Result<(), String>) -> Result<Json, String> {
    let _g = QLOCK.lock();
    let mut q = queue(root);
    let mut list = items(&q);
    f(&mut list, &mut q)?;
    set_kv(&mut q, "items", Json::Arr(list));
    store(&queue_path(root), &q)?;
    Ok(q)
}
fn pathof(j: &Json) -> &str { j.get("path").and_then(Json::as_str).unwrap_or("") }

/// May one more automatic turn run in this project today?
pub fn day_allows(root: &Path, path: &str) -> bool {
    let limit = num(&queue(root), "day_limit");
    limit <= 0.0 || (crate::term::auto_turns_today().get(path).copied().unwrap_or(0) as f64) < limit
}

pub fn queue_req(root: &Path, op: &str, body: &Json) -> Result<Json, String> {
    let path = st(body, "path");
    match op {
        "add" => {
            if !Path::new(&path).is_dir() { return Err("not a local folder".into()); }
            if !crate::projmeta::may_agents_edit(&path) { return Err("this project is locked (turn its green light on first)".into()); }
            let goal = { let g = st(body, "goal"); if g.trim().is_empty() { DEFAULT_GOAL.to_string() } else { g } };
            let agent = [agent_key(&st(body, "agent")), agent_key(&plans(root).get(&path).map(|p| st(p, "agent")).unwrap_or_default()), DEFAULT_AGENT.into()].into_iter().find(|a| !a.is_empty()).unwrap_or_default();
            let at = body.get("at").and_then(Json::as_f64);
            let rid = st(body, "rid");
            with_queue(root, |l, _| {
                // One entry per project for the owner, one per routine: neither removes the other.
                l.retain(|x| pathof(x) != path || st(x, "rid") != rid);
                let it = Json::obj(vec![("path", Json::Str(path.clone())), ("rid", Json::Str(rid)), ("name", Json::Str(st(body, "name"))), ("goal", Json::Str(goal)), ("added", Json::Num(crate::term::now_s() as f64)),
                    ("agent", Json::Str(agent)), ("keep", body.get("keep").cloned().unwrap_or(Json::Num(QUEUE_KEEP)))]);
                let i = at.map(|a| (a.max(0.0) as usize).min(l.len())).unwrap_or(l.len());
                l.insert(i, it);
                Ok(())
            })
        }
        // With a "rid" only that entry goes; without one, everything queued for the project.
        "remove" => with_queue(root, |l, _| { let rid = body.get("rid").and_then(Json::as_str); l.retain(|x| pathof(x) != path || rid.is_some_and(|r| st(x, "rid") != r)); Ok(()) }),
        "set" => with_queue(root, |_, q| {
            if let Some(v) = body.get("parallel").and_then(Json::as_f64) { set_kv(q, "parallel", Json::Num(v.clamp(1.0, 6.0).round())); }
            if let Some(v) = body.get("paused").and_then(Json::as_bool) { set_kv(q, "paused", Json::Bool(v)); }
            if let Some(v) = body.get("day_limit").and_then(Json::as_f64) { set_kv(q, "day_limit", Json::Num(v.clamp(0.0, 500.0).round())); }
            del_kv(q, "last_error");
            Ok(())
        }),
        _ => Err("unknown queue op".into()),
    }
}

// ═══════════════════════════════ agent workshop ═══════════════════════════════
// <data>/agents.json: name → {specialty, provider, model, max_turns, compress, rev, by}

/// Agent names as every part of the app stores them.
pub fn agent_key(name: &str) -> String { name.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(24).collect() }

pub fn agent_profiles(root: &Path) -> BTreeMap<String, Json> {
    match load(&root.join("agents.json")) { Ok(Some(Json::Obj(kv))) => kv.into_iter().collect(), _ => BTreeMap::new() }
}

/// Next revision for an edit: one above everything seen, so it wins over older copies.
fn next_rev<'a>(l: impl Iterator<Item = &'a Json>) -> f64 { l.map(|r| num(r, "rev")).fold(0.0, f64::max) + 1.0 }

pub fn agent_save(root: &Path, body: &Json) -> Result<Json, String> {
    let name = agent_key(&st(body, "name"));
    if name.is_empty() { return Err("agent name required".into()); }
    load(&root.join("agents.json"))?;
    let mut all = agent_profiles(root);
    let mut p = if yes(body, "delete") { Json::obj(vec![("deleted", Json::Bool(true))]) } else {
        Json::obj(vec![("specialty", Json::Str(st(body, "specialty"))), ("provider", Json::Str(st(body, "provider"))), ("model", Json::Str(st(body, "model"))),
            ("max_turns", Json::Num(num(body, "max_turns").clamp(0.0, 60.0))), ("compress", body.get("compress").cloned().unwrap_or(Json::Null))])
    };
    set_kv(&mut p, "rev", Json::Num(next_rev(all.values())));
    set_kv(&mut p, "by", Json::Str(crate::sync::config(root).host));
    all.insert(name, p);
    store(&root.join("agents.json"), &Json::Obj(all.clone().into_iter().collect()))?;
    Ok(Json::Obj(all.into_iter().filter(|(_, p)| !yes(p, "deleted")).collect()))
}

/// The role an agent gets until the owner writes one.
pub fn default_specialty(name: &str) -> String {
    let kinds: Vec<String> = KINDS.iter().filter(|k| k.2 == name).map(|k| k.1.to_lowercase()).collect();
    if kinds.is_empty() { return "Works through the owner's project queue.".into(); }
    format!("Specialist in {}. Follows best practices, measures before and after, and keeps going through docs/agent-plan.md.", kinds.join(", "))
}

fn agent_spec(root: &Path, name: &str) -> Json {
    let p = agent_profiles(root).get(name).filter(|p| !yes(p, "deleted")).cloned().unwrap_or(Json::obj(vec![]));
    let spec = { let s = st(&p, "specialty"); if s.trim().is_empty() { default_specialty(name) } else { s } };
    let mut kv = vec![("name", Json::str(name)), ("role", Json::Str(spec)), ("provider", Json::Str(st(&p, "provider"))), ("model", Json::Str(st(&p, "model")))];
    if num(&p, "max_turns") > 0.0 { kv.push(("max_turns", Json::Num(num(&p, "max_turns")))); }
    if let Some(Json::Bool(b)) = p.get("compress") { kv.push(("compress", Json::Bool(*b))); }
    Json::obj(kv)
}

// ───────────── shared between machines (see sync.rs) ─────────────
const PLAN_SHARED: [&str; 6] = ["category", "deadline", "priority", "agent", "rev", "by"];

/// Agent profiles and project plans as records. Auto-push is a permission of one machine: it stays.
pub fn shared(root: &Path) -> (Vec<Json>, Vec<Json>) {
    let named = |k: &str, id: String, mut j: Json| { set_kv(&mut j, k, Json::Str(id)); j };
    let agents = agent_profiles(root).into_iter().map(|(n, p)| named("name", n, p)).collect();
    let plans = plans(root).into_iter().filter(|(_, p)| num(p, "rev") > 0.0)
        .map(|(path, p)| named("path", path, Json::obj(PLAN_SHARED.iter().filter_map(|k| p.get(k).map(|v| (*k, v.clone()))).collect()))).collect();
    (agents, plans)
}

pub fn merge_shared(root: &Path, agents: &[Json], theirs: &[Json]) {
    if load(&root.join("agents.json")).is_ok() {
        let mut all = agent_profiles(root);
        let mut changed = false;
        for a in agents {
            let name = st(a, "name");
            if name.is_empty() || agent_key(&name) != name { continue; }
            if all.get(&name).is_none_or(|m| crate::sync::newer(m, a)) {
                let keep = ["specialty", "provider", "model", "max_turns", "compress", "deleted", "rev", "by"];
                all.insert(name, Json::obj(keep.iter().filter_map(|k| a.get(k).map(|v| (*k, v.clone()))).collect()));
                changed = true;
            }
        }
        if changed { let _ = store(&root.join("agents.json"), &Json::Obj(all.into_iter().collect())); }
    }
    if load(&plan_path(root)).is_ok() {
        let mut all = plans(root);
        let mut changed = false;
        for p in theirs {
            let path = st(p, "path");
            if !Path::new(&path).is_dir() || !all.get(&path).is_none_or(|m| crate::sync::newer(m, p)) { continue; }
            let mut m = all.remove(&path).unwrap_or(Json::obj(vec![]));
            for k in PLAN_SHARED { if let Some(v) = p.get(k) { set_kv(&mut m, k, v.clone()); } }
            all.insert(path, m);
            changed = true;
        }
        if changed { let _ = store(&plan_path(root), &Json::Obj(all.into_iter().collect())); }
    }
}

/// Merge peers' routines while holding the lock.
pub fn merge_from(root: &Path, f: impl FnOnce(&mut Vec<Json>) -> bool) {
    let _g = QLOCK.lock();
    let Ok(mut l) = load_routines(root) else { return };
    if f(&mut l) { let _ = save_routines(root, &l); }
}

// ═══════════════════════════════ dispatcher ═══════════════════════════════

/// Start or resume one piece of work if there is room for it.
fn dispatch_once(root: &Path) {
    let q = queue(root);
    if yes(&q, "paused") { return; }
    let running: Vec<String> = crate::term::running().into_iter().map(|r| r.path).collect();
    if running.len() >= num(&q, "parallel").max(1.0) as usize { return; }
    let free = |p: &str| !running.iter().any(|r| r == p) && crate::projmeta::may_agents_edit(p) && day_allows(root, p) && crate::sync::busy_elsewhere(root, p).is_none();
    // Work that a restart or the daily limit cut short comes first.
    if let Some((ws, _)) = crate::term::resumable().into_iter().find(|(_, p)| free(p)) { crate::term::resume(&ws); return; }
    let Some(it) = items(&q).into_iter().find(|x| free(pathof(x))) else { return };
    let (path, rid, goal) = (pathof(&it).to_string(), st(&it, "rid"), st(&it, "goal"));
    let push = plans(root).get(&path).is_some_and(|p| yes(p, "autopush"));
    let body = Json::obj(vec![
        ("path", Json::str(&path)), ("title", Json::Str(st(&it, "name"))), ("goal", Json::str(&goal)), ("opener", Json::Str(goal)), ("by", Json::str("queue")), ("rid", Json::str(&rid)),
        ("keep", it.get("keep").cloned().unwrap_or(Json::Num(QUEUE_KEEP))), ("push", Json::Bool(push)), ("agents", Json::Arr(vec![agent_spec(root, &st(&it, "agent"))])),
    ]);
    let (code, text) = crate::term::route("POST", "/api/term/workspaces", &|_| None, &body);
    if code != 200 {
        // Keep the item, say why, and stop trying until the owner looks (resuming clears it).
        let _ = with_queue(root, |_, q| { set_kv(q, "paused", Json::Bool(true)); set_kv(q, "last_error", Json::Str(format!("Queue paused: could not start {}: {text}", st(&it, "name")))); Ok(()) });
        return;
    }
    let _ = with_queue(root, |l, q| { l.retain(|x| pathof(x) != path || st(x, "rid") != rid); del_kv(q, "last_error"); Ok(()) });
    if !rid.is_empty() { edit_routine(root, &rid, |r| { set_kv(r, "last", Json::Num(crate::term::now_s() as f64)); del_kv(r, "chain"); }); }
}

pub fn start(root: &Path) {
    let root = root.to_path_buf();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(10));
        let _ = crate::projmeta::status(&root, false);
        crate::sync::tick(&root);
        settle_routines(&root);
        routines_due(&root, crate::term::now_s() as f64);
        dispatch_once(&root);
    });
}

// ═══════════════════════════════ routines (periodic work) ═══════════════════════════════
// A routine = (project, kind or loop, every N hours, agent, machine). When due it
// is queued with the playbook docs/routines/<kind>.md as its goal. Its counter
// `runs` (the position in a loop) moves only when a step was really finished.

/// Work kinds: (id, label, default agent, one-line purpose).
pub const KINDS: [(&str, &str, &str, &str); 18] = [
    ("explore", "Explore", "Scout", "dig in, map the project, find the next valuable work"),
    ("refine", "Refine definitions", "Scribe", "tighten specs, glossary, acceptance criteria"),
    ("test", "Test", "Tess", "add or repair tests, run them, fix real failures"),
    ("optimise", "Optimise", "Turbo", "measure, fix the top hotspot, before/after numbers"),
    ("check", "Health check", "Medic", "build, lint, tests, git status; fix trivial issues"),
    ("docs", "Docs sync", "Scribe", "README and docs match the code; changelog"),
    ("ux", "UX review", "Iris", "screenshot-driven UI review, fix issues in order of impact"),
    ("security", "Security", "Warden", "secrets, vulnerable deps, unsafe input"),
    ("deps", "Dependencies", "Mason", "outdated deps, safe minor updates with tests"),
    ("a11y", "Accessibility", "Iris", "WCAG 2.2 AA: keyboard, focus, contrast"),
    ("balance", "Game balance", "Dealer", "stat budgets, simulated matchups, tuning proposals"),
    ("refactor", "Refactor", "Mason", "dead code, duplication, behaviour-preserving cleanups"),
    ("screens", "Screenshot analysis", "Iris", "capture at several sizes, compare, fix visual defects"),
    ("video", "Video analysis", "Iris", "record flows, extract frames, judge motion and timing"),
    ("judge", "Multi-angle review", "Panel", "3-5 independent reviewers, merged scored verdict"),
    ("vocab", "Vocabulary", "Scribe", "glossary, consistent naming across code, UI, docs, lore"),
    ("rebuild", "Rebuild & scripts", "Mason", "clean-checkout build, one command, smoke test"),
    ("version", "Versioning", "Scribe", "semver proposal, changelog, consistent versions"),
];

/// Loop patterns: a routine with a cycle runs these kinds in turn, forever.
pub const PATTERNS: [(&str, &str, &[&str]); 5] = [
    ("deep", "Deep dive", &["explore", "refine", "test", "optimise", "judge", "docs"]),
    ("visual", "Visual loop", &["screens", "video", "ux", "a11y", "judge"]),
    ("language", "Language loop", &["vocab", "refine", "docs"]),
    ("release", "Release loop", &["check", "rebuild", "test", "version"]),
    ("hygiene", "Hygiene loop", &["check", "deps", "security", "refactor"]),
];
/// Turns a routine run may take by itself (keep-going budget).
const ROUTINE_KEEP: f64 = 12.0;
const ROUTINE_EST_S: f64 = 25.0 * 60.0;
/// A step that ends unfinished this many times in a row is skipped.
const MAX_FAILS: f64 = 2.0;
const MAX_UPCOMING: usize = 400;

/// The playbooks ship inside the binary; the source tree's copy wins while it exists.
macro_rules! playbooks { ($($k:literal),* $(,)?) => { [$(($k, include_str!(concat!("../docs/routines/", $k, ".md")))),*] } }
const PLAYBOOKS: [(&str, &str); 18] = playbooks!["explore", "refine", "test", "optimise", "check", "docs", "ux", "security", "deps", "a11y", "balance", "refactor", "screens", "video", "judge", "vocab", "rebuild", "version"];

pub fn playbook(kind: &str) -> String {
    // `kind` can come from another machine: only known names ever become a path.
    let (kind, text) = PLAYBOOKS.iter().find(|p| p.0 == kind).copied().unwrap_or(PLAYBOOKS[0]);
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/routines").join(format!("{kind}.md"))).unwrap_or_else(|_| text.to_string())
}

fn routines_path(root: &Path) -> std::path::PathBuf { root.join("routines.json") }
fn load_routines(root: &Path) -> Result<Vec<Json>, String> { Ok(match load(&routines_path(root))? { Some(Json::Arr(a)) => a, _ => vec![] }) }
pub fn routines(root: &Path) -> Vec<Json> { load_routines(root).unwrap_or_default() }
/// Routines without tombstones (deleted ones are kept so sync can spread the deletion).
pub fn live_routines(l: &[Json]) -> Vec<Json> { l.iter().filter(|r| !yes(r, "deleted")).cloned().collect() }
fn save_routines(root: &Path, l: &[Json]) -> Result<(), String> { store(&routines_path(root), &Json::Arr(l.to_vec())) }
fn edit_routine(root: &Path, id: &str, f: impl FnOnce(&mut Json)) {
    let _g = QLOCK.lock();
    let Ok(mut l) = load_routines(root) else { return };
    if let Some(r) = l.iter_mut().find(|r| st(r, "id") == id) { f(r); let _ = save_routines(root, &l); }
}
fn cycle_of(r: &Json) -> Vec<String> { match r.get("cycle") { Some(Json::Arr(c)) => c.iter().filter_map(Json::as_str).map(String::from).collect(), _ => vec![] } }

/// Next run of a routine (pure): asked for, mid-loop or never run → now; else last + every.
pub fn next_run(r: &Json, now: f64) -> f64 {
    if yes(r, "force") || yes(r, "chain") { return now; }
    let last = num(r, "last");
    if last <= 0.0 { now.max(num(r, "start")) } else { last + num(r, "every_h").max(0.25) * 3600.0 }
}

/// The kind of the n-th run: the routine's own, or that step of its loop.
fn kind_at(r: &Json, n: usize) -> String { let c = cycle_of(r); if c.is_empty() { st(r, "kind") } else { c[n % c.len()].clone() } }
pub fn current_kind(r: &Json) -> String { kind_at(r, num(r, "runs") as usize) }

fn routine_goal(r: &Json) -> String {
    let (kind, cycle) = (current_kind(r), cycle_of(r));
    let step = if cycle.is_empty() { String::new() } else { format!(" Step {} of the loop {}.", num(r, "runs") as usize % cycle.len() + 1, cycle.join(" → ")) };
    let notes = { let n = st(r, "notes"); if n.trim().is_empty() { String::new() } else { format!("\n\nThe owner's notes for this project: {n}") } };
    format!("{} on {}.{step}\nWork from docs/agent-plan.md and finish it in this run; Zorganic reads that file and sends you back while items are open.\n\n{}{notes}", KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).unwrap_or("Work"), st(r, "name"), playbook(&kind))
}

/// Unique across machines and within one second.
fn new_id(l: &[Json], host: &str) -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    (0..).map(|n| format!("r{}-{host}", ms + n)).find(|id| !l.iter().any(|r| st(r, "id") == *id)).unwrap_or_default()
}

pub fn routine_req(root: &Path, op: &str, body: &Json, now: f64) -> Result<Json, String> {
    let host = crate::sync::config(root).host;
    let mut id = st(body, "id");
    let (path, rid_off);
    let out = {
        let _g = QLOCK.lock();
        let mut l = load_routines(root)?;
        let rev = next_rev(l.iter());
        let at = l.iter().position(|r| st(r, "id") == id && !yes(r, "deleted"));
        let at = if op == "restore" { l.iter().position(|r| st(r, "id") == id) } else { at };
        if at.is_none() && (op != "save" || !id.is_empty()) { return Err("this routine no longer exists".into()); }
        let mut r = match at { Some(i) => l[i].clone(), None => { id = new_id(&l, &host); Json::obj(vec![("id", Json::str(&id)), ("created", Json::Num(now)), ("last", Json::Num(0.0)), ("runs", Json::Num(0.0)), ("host", Json::str(&host))]) } };
        match op {
            "save" => {
                let (path, kind) = (st(body, "path"), st(body, "kind"));
                let Some(k) = KINDS.iter().find(|k| k.0 == kind) else { return Err("unknown kind".into()) };
                if !Path::new(&path).is_dir() { return Err("not a local folder".into()); }
                let cycle: Vec<Json> = match body.get("cycle") { Some(Json::Arr(c)) => c.iter().filter(|k| k.as_str().is_some_and(|k| KINDS.iter().any(|x| x.0 == k))).cloned().collect(), _ => vec![] };
                if r.get("cycle").is_some() && r.get("cycle") != Some(&Json::Arr(cycle.clone())) { set_kv(&mut r, "runs", Json::Num(0.0)); del_kv(&mut r, "chain"); }
                let every = num(body, "every_h");
                let or = |v: String, d: String| if v.is_empty() { d } else { v };
                let folder = Path::new(&path).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                set_kv(&mut r, "path", Json::Str(path));
                set_kv(&mut r, "name", Json::Str(or(st(body, "name"), folder)));
                set_kv(&mut r, "kind", Json::Str(kind));
                set_kv(&mut r, "cycle", Json::Arr(cycle));
                set_kv(&mut r, "every_h", Json::Num(if every > 0.0 { every.clamp(0.25, 720.0) } else { 24.0 }));
                set_kv(&mut r, "agent", Json::Str(or(agent_key(&st(body, "agent")), k.2.to_string())));
                set_kv(&mut r, "notes", Json::Str(st(body, "notes").chars().take(4000).collect()));
                set_kv(&mut r, "enabled", Json::Bool(body.get("enabled").and_then(Json::as_bool).unwrap_or(true)));
                if let Some(s) = body.get("start").and_then(Json::as_f64) { set_kv(&mut r, "start", Json::Num(s)); }
                if yes(body, "here") { set_kv(&mut r, "host", Json::str(&host)); }
            }
            "toggle" => { let on = r.get("enabled").and_then(Json::as_bool).unwrap_or(true); set_kv(&mut r, "enabled", Json::Bool(!on)); }
            "remove" => set_kv(&mut r, "deleted", Json::Bool(true)),
            "restore" => del_kv(&mut r, "deleted"),
            "here" => set_kv(&mut r, "host", Json::str(&host)),
            "run" => {
                if !crate::projmeta::may_agents_edit(&st(&r, "path")) { return Err("this project is locked: turn its green light on first".into()); }
                if st(&r, "host") != host { return Err(format!("this routine runs on {}: choose \"Run here\" first", st(&r, "host"))); }
                set_kv(&mut r, "force", Json::Bool(true));
            }
            _ => return Err("unknown routine op".into()),
        }
        if op != "run" { set_kv(&mut r, "rev", Json::Num(rev)); set_kv(&mut r, "by", Json::str(&host)); }
        path = st(&r, "path");
        rid_off = yes(&r, "deleted") || r.get("enabled").and_then(Json::as_bool) == Some(false);
        match at { Some(i) => l[i] = r, None => l.push(r) }
        save_routines(root, &l)?;
        Ok(Json::Arr(live_routines(&l)))
    };
    // A routine that was switched off or deleted must not run from the queue either.
    if rid_off && op != "run" { let _ = queue_req(root, "remove", &Json::obj(vec![("path", Json::Str(path)), ("rid", Json::Str(id))])); }
    out
}

/// Count finished runs: a loop moves on only when the plan check accepted the
/// step; one that ends unfinished is repeated, then skipped after MAX_FAILS.
fn settle_routines(root: &Path) {
    for (rid, outcome) in crate::term::settled() {
        edit_routine(root, &rid, |r| settle(r, outcome));
    }
}
fn settle(r: &mut Json, outcome: crate::term::Outcome) {
    use crate::term::Outcome::*;
    let fails = num(r, "fails") + 1.0;
    let advance = match outcome { Stopped => return, Done => true, Unfinished => fails >= MAX_FAILS };
    set_kv(r, "last_result", Json::str(if matches!(outcome, Done) { "done" } else { "unfinished" }));
    if !advance { set_kv(r, "fails", Json::Num(fails)); return; }
    set_kv(r, "fails", Json::Num(0.0));
    let runs = num(r, "runs") + 1.0;
    set_kv(r, "runs", Json::Num(runs));
    // Inside a loop the next step follows at once; `every_h` is the pause between two loops.
    let n = cycle_of(r).len();
    if n > 1 && runs as usize % n != 0 { set_kv(r, "chain", Json::Bool(true)); }
}

/// Queue the routines that are due on this machine. One that is queued or not
/// finished yet waits, so nothing is skipped while the queue is paused.
fn routines_due(root: &Path, now: f64) {
    let queued: Vec<String> = items(&queue(root)).iter().map(|x| st(x, "rid")).collect();
    let open = crate::term::open_rids();
    let host = crate::sync::config(root).host;
    for r in live_routines(&routines(root)) {
        let (id, path) = (st(&r, "id"), st(&r, "path"));
        if (r.get("enabled").and_then(Json::as_bool) == Some(false) && !yes(&r, "force")) || next_run(&r, now) > now || queued.contains(&id) || open.contains(&id) { continue; }
        if ![host.as_str(), ""].contains(&st(&r, "host").as_str()) || !crate::projmeta::may_agents_edit(&path) || !day_allows(root, &path) { continue; }
        let body = Json::obj(vec![("path", Json::Str(path)), ("rid", Json::str(&id)), ("name", Json::Str(format!("{} · {}", st(&r, "name"), current_kind(&r)))), ("goal", Json::Str(routine_goal(&r))), ("agent", Json::Str(st(&r, "agent"))), ("keep", Json::Num(ROUTINE_KEEP))]);
        if queue_req(root, "add", &body).is_ok() { edit_routine(root, &id, |r| del_kv(r, "force")); }
    }
}

/// Planned routine runs in [from, to] (for the calendar, the clock and the cards).
pub fn upcoming(root: &Path, now: f64, from: f64, to: f64) -> Vec<Json> {
    let queued: Vec<String> = items(&queue(root)).iter().map(|x| st(x, "rid")).collect();
    let open = crate::term::open_rids();
    let mut out = Vec::new();
    for r in live_routines(&routines(root)).iter().filter(|r| r.get("enabled").and_then(Json::as_bool) != Some(false) && crate::projmeta::may_agents_edit(&st(r, "path"))) {
        let every = num(r, "every_h").max(0.25) * 3600.0;
        let busy = queued.contains(&st(r, "id")) || open.contains(&st(r, "id"));
        // Overdue work shows at the next full minute, so the answer does not change on every poll.
        let first = if busy { now + every } else { next_run(r, now).max((now / 60.0).ceil() * 60.0) };
        let first = if busy { (first / 60.0).ceil() * 60.0 } else { first };
        let skip = ((from - ROUTINE_EST_S - first) / every).ceil().max(0.0);
        for i in 0..MAX_UPCOMING {
            let n = skip as usize + i;
            let t = first + n as f64 * every;
            if t > to { break; }
            let run = num(r, "runs") as usize + n + busy as usize;
            out.push(Json::obj(vec![("id", Json::Str(st(r, "id"))), ("n", Json::Num(run as f64)), ("t", Json::Num(t)), ("path", Json::Str(st(r, "path"))), ("name", Json::Str(st(r, "name"))), ("kind", Json::Str(kind_at(r, run))), ("agent", Json::Str(st(r, "agent")))]));
        }
    }
    out.sort_by(|a, b| num(a, "t").total_cmp(&num(b, "t")));
    out
}

/// Calendar items: agent turns and planned routine runs, each with its own source.
pub fn schedule_items(root: &Path, now: f64, from: f64, to: f64) -> Vec<crate::schedule::Item> {
    let name = |p: &str| Path::new(p).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let mut v: Vec<crate::schedule::Item> = trails(root, from, to).iter().map(|t| crate::schedule::Item {
        agent: format!("term:{}", st(t, "agent")), kind: "turn", title: st(t, "input").lines().next().unwrap_or("turn").chars().take(70).collect(), project: name(&st(t, "path")),
        start: num(t, "start"), end: num(t, "end").max(num(t, "start") + 30.0), status: match st(t, "status").as_str() { "ok" => "done".into(), s => s.to_string() },
        estimated: false, why: st(t, "title"), how: st(t, "reply"), source: format!("agent turn {}@{}", st(t, "ws"), num(t, "start") as u64),
    }).collect();
    v.extend(upcoming(root, now, from, to).iter().map(|u| crate::schedule::Item {
        agent: format!("term:{}", st(u, "agent")), kind: "order", title: format!("↻ {} · {}", st(u, "kind"), st(u, "name")), project: name(&st(u, "path")),
        start: num(u, "t"), end: num(u, "t") + ROUTINE_EST_S, status: "planned".into(), estimated: true, why: "routine".into(), how: KINDS.iter().find(|k| k.0 == st(u, "kind")).map(|k| k.3).unwrap_or("").into(), source: format!("routine {}#{}", st(u, "id"), num(u, "n") as u64),
    }));
    v
}

/// History of a project: commits, agent turns, the agent log, and what comes next.
pub fn changes(root: &Path, path: &str, now: f64) -> Json {
    let dir = Path::new(path);
    if !dir.is_absolute() || !dir.is_dir() { return Json::Null; }
    // The repo's own config may name programs to run (signature check, fsmonitor): switch them off.
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "log.showSignature=false", "-c", "core.fsmonitor=false", "log", "-40", "--format=%ct%x09%h%x09%an%x09%s"])
        .stdin(std::process::Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let commits = out.lines().filter_map(|l| { let mut p = l.splitn(4, '\t'); Some(Json::obj(vec![("t", Json::Num(p.next()?.parse().ok()?)), ("hash", Json::str(p.next()?)), ("author", Json::str(p.next()?)), ("subject", Json::str(p.next()?))])) }).collect();
    let log = dir.join("docs/agent-log.md");
    let text = if inside(dir, &log) { fs::read_to_string(&log).unwrap_or_default() } else { String::new() };
    let tail: String = text.chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect();
    let turns: Vec<Json> = trails(root, 0.0, now + 1.0).into_iter().rev().filter(|t| pathof(t) == path).take(50).collect();
    let next: Vec<Json> = upcoming(root, now, now, now + 31.0 * 86400.0).into_iter().filter(|u| pathof(u) == path).take(10).collect();
    Json::obj(vec![("commits", Json::Arr(commits)), ("agent_log", Json::Str(tail)), ("turns", Json::Arr(turns)), ("next", Json::Arr(next))])
}

/// Is `p` really inside `dir`, links resolved?
fn inside(dir: &Path, p: &Path) -> bool { matches!((dir.canonicalize(), p.canonicalize()), (Ok(d), Ok(p)) if p.starts_with(&d)) }

// ═══════════════════════════════ thumbnails ═══════════════════════════════
const THUMB_MAX: u64 = 900 * 1024;
const IMG: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

fn is_img(p: &Path) -> bool { p.extension().and_then(|x| x.to_str()).map(|x| IMG.contains(&x.to_ascii_lowercase().as_str())).unwrap_or(false) }

/// Best screenshot of a project: a file named like a screenshot in the usual
/// folders, else the first local image the README shows.
pub fn find_thumb(dir: &Path) -> Option<std::path::PathBuf> {
    let small = |p: &Path| fs::metadata(p).map(|m| m.len() > 2000 && m.len() <= THUMB_MAX).unwrap_or(false);
    let words = ["screenshot", "screen", "preview", "cover", "banner", "hero", "thumbnail", "og-image", "og", "demo", "capture"];
    for sub in ["", "docs", "screenshots", "docs/screenshots", "assets", "public", "static", ".github", "media", "images", "img"] {
        let d = dir.join(sub);
        let mut hits: Vec<std::path::PathBuf> = fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_img(p) && small(p) && inside(dir, p) && {
            let n = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            sub.contains("screenshot") || words.iter().any(|w| n.starts_with(w) || n.contains(&format!("-{w}")) || n.contains(&format!("_{w}")))
        }).collect();
        hits.sort();
        if let Some(h) = hits.into_iter().next() { return Some(h); }
    }
    let readme = ["README.md", "readme.md", "Readme.md"].iter().map(|n| dir.join(n)).find(|p| p.is_file())?;
    let t = fs::read_to_string(readme).ok()?;
    for part in t.split("](").skip(1).chain(t.split("src=\"").skip(1)) {
        let link: String = part.chars().take_while(|c| *c != ')' && *c != '"' && *c != ' ').collect();
        if link.starts_with("http") || link.is_empty() { continue; }
        let p = dir.join(link.trim_start_matches("./"));
        if is_img(&p) && small(&p) && p.canonicalize().ok().is_some_and(|c| c.starts_with(dir)) { return Some(p); }
    }
    None
}

pub fn thumb(path: &str) -> Json {
    let dir = Path::new(path);
    let Some(p) = (dir.is_absolute() && dir.is_dir()).then(|| find_thumb(dir)).flatten() else { return Json::Null };
    let Ok(bytes) = fs::read(&p) else { return Json::Null };
    let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("png").to_ascii_lowercase();
    let mime = match ext.as_str() { "jpg" | "jpeg" => "image/jpeg", "webp" => "image/webp", "gif" => "image/gif", _ => "image/png" };
    Json::obj(vec![("file", Json::Str(p.to_string_lossy().into_owned())), ("data", Json::Str(format!("data:{mime};base64,{}", crate::http::base64_encode(&bytes))))])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guesses() {
        assert_eq!(guess_category("Eunonymous-TCG", "/x"), "game");
        assert_eq!(guess_category("stemdeck", "/home/x/stemdeck"), "media");
        assert_eq!(guess_category("Strades", "/d"), "trading");
        assert_eq!(guess_category("Zorganic", "/d"), "infra");
        assert_eq!(guess_category("cognee", "/home/me/cognee"), "ai");
        assert_eq!(guess_category("Backups", "/home/me/Backups"), "infra");
    }
    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("zorg-game-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn two_routines_on_one_project_both_queue_and_loops_do_not_skip() {
        let root = scratch("queue");
        let path = root.to_string_lossy().into_owned();
        for (i, kind) in ["test", "docs"].iter().enumerate() {
            routine_req(&root, "save", &Json::obj(vec![("path", Json::str(&path)), ("kind", Json::str(kind)), ("every_h", Json::Num(0.25))]), 1000.0 + i as f64).unwrap();
        }
        routines_due(&root, 2000.0);
        assert_eq!(items(&queue(&root)).len(), 2);
        // still queued an hour later: must wait, and queueing is not progress
        routines_due(&root, 6000.0);
        assert_eq!(items(&queue(&root)).len(), 2);
        assert!(routines(&root).iter().all(|r| num(r, "runs") == 0.0));
        // the owner's own order for the same project stays beside them; switching one off unqueues it
        queue_req(&root, "add", &Json::obj(vec![("path", Json::str(&path)), ("goal", Json::str("mine"))])).unwrap();
        assert_eq!(items(&queue(&root)).len(), 3);
        let id = st(&routines(&root)[0], "id");
        routine_req(&root, "toggle", &Json::obj(vec![("id", Json::Str(id))]), 6001.0).unwrap();
        assert_eq!(items(&queue(&root)).len(), 2);
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn loops_move_only_on_finished_steps() {
        use crate::term::Outcome::*;
        let mut r = Json::obj(vec![("every_h", Json::Num(24.0)), ("last", Json::Num(1000.0)), ("cycle", Json::Arr(vec![Json::str("test"), Json::str("docs")]))]);
        settle(&mut r, Stopped);
        settle(&mut r, Unfinished);
        assert_eq!(current_kind(&r), "test");
        settle(&mut r, Done);
        assert_eq!((current_kind(&r).as_str(), next_run(&r, 2000.0)), ("docs", 2000.0)); // next step at once
        del_kv(&mut r, "chain");
        settle(&mut r, Unfinished);
        settle(&mut r, Unfinished); // second failure in a row: skipped
        assert_eq!((current_kind(&r).as_str(), next_run(&r, 2000.0)), ("test", 1000.0 + 86400.0)); // full loop: pause
    }
    #[test]
    fn damaged_files_are_kept_and_pause_the_queue() {
        let root = scratch("bad");
        fs::write(routines_path(&root), "[{\"id\":").unwrap();
        fs::write(queue_path(&root), "{").unwrap();
        assert!(yes(&queue(&root), "paused"));
        let body = Json::obj(vec![("path", Json::Str(root.to_string_lossy().into_owned())), ("kind", Json::str("test"))]);
        assert!(routine_req(&root, "save", &body, 1.0).is_err());
        assert_eq!(fs::read_to_string(routines_path(&root)).unwrap(), "[{\"id\":");
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn unknown_kinds_never_become_a_path() { assert_eq!(playbook("../../README"), playbook("explore")); }
    #[test]
    fn run_now_keeps_history() {
        let r = Json::obj(vec![("every_h", Json::Num(24.0)), ("last", Json::Num(900.0)), ("force", Json::Bool(true))]);
        assert_eq!(next_run(&r, 1000.0), 1000.0);
        assert_eq!(num(&r, "last"), 900.0);
    }
    #[test]
    fn dates() {
        assert!(valid_date("2027-01-31"));
        assert!(valid_date(""));
        assert!(!valid_date("31/01/2027"));
    }
}
