//! Several computers, one plan. Every Zorganic writes one signed file into a
//! folder they all see (OneDrive, Syncthing, a network drive); no server.
//!
//!   <dir>/hosts/<host>.json = {"host", "sig", "body"}
//!
//! `body` (JSON text) holds what runs here, the queue, routines, locks, agent
//! profiles and project plans. `sig` is an HMAC-SHA256 of it with the pairing
//! code typed once on each machine. Without a valid signature a file is only
//! *shown* (who is online, what runs); nothing in it reaches an agent.
//!
//! Rules that make it work on a slow, clock-skewed cloud folder:
//! - one writer per file, so there is nothing to lock;
//! - records carry `rev` (highest seen + 1) and `by` (who edited): the larger
//!   pair wins on every machine, whatever the clocks say;
//! - a routine runs on one machine only, its `host`;
//! - a project another live machine works on is skipped. "Live" means its file
//!   changed during the last minutes of *our* clock.
//! What stays local: auto-push, paused queue, XP, logs.
//!
//! Config: `<data>/sync.json` {dir, host, code, machine}.
//! Routes: GET /api/sync · POST /api/sync {dir, host, code}

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A peer whose file has not changed for this long is offline.
const LIVE_S: u64 = 180;
/// Rewrite our file at least this often, so others see we are alive.
const BEAT_S: u64 = 60;
const MIN_CODE: usize = 8;
/// Fields of a routine that travel. Everything else stays on its machine.
const ROUTINE_FIELDS: [&str; 15] = ["id", "path", "name", "kind", "cycle", "every_h", "agent", "notes", "enabled", "deleted", "host", "rev", "by", "created", "start"];
/// Progress of a routine: only believed from the machine that runs it.
const PROGRESS_FIELDS: [&str; 3] = ["last", "runs", "fails"];

fn now() -> u64 { crate::term::now_s() }
fn st(j: &Json, k: &str) -> String { j.get(k).and_then(Json::as_str).unwrap_or("").to_string() }
fn num(j: &Json, k: &str) -> f64 { j.get(k).and_then(Json::as_f64).unwrap_or(0.0) }
fn home() -> String { std::env::var("HOME").unwrap_or_default() }
fn clean(host: &str) -> String { host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(32).collect() }
fn arr(j: &Json, k: &str) -> Vec<Json> { match j.get(k) { Some(Json::Arr(a)) => a.clone(), _ => vec![] } }

pub struct Config { pub dir: Option<PathBuf>, pub host: String, pub code: String, machine: String }

pub fn config(root: &Path) -> Config {
    let j = fs::read_to_string(root.join("sync.json")).ok().and_then(|t| json::parse(&t).ok()).unwrap_or(Json::obj(vec![]));
    let dir = st(&j, "dir");
    let host = { let h = clean(&st(&j, "host")); if h.is_empty() { hostname() } else { h } };
    Config { dir: (!dir.is_empty()).then(|| PathBuf::from(dir)), host, code: st(&j, "code"), machine: st(&j, "machine") }
}

fn hostname() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let from_cmd = || std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let raw = fs::read_to_string("/etc/hostname").ok().or_else(from_cmd).unwrap_or_default();
        let h = clean(raw.trim().split('.').next().unwrap_or(""));
        if h.is_empty() { "zorganic".into() } else { h }
    }).clone()
}

pub fn set_config(root: &Path, body: &Json) -> Result<Json, String> {
    let old = config(root);
    let dir = st(body, "dir");
    if !dir.is_empty() {
        let p = Path::new(&dir);
        if !p.is_absolute() { return Err("the shared folder must be an absolute path".into()); }
        fs::create_dir_all(p.join("hosts")).map_err(|e| e.to_string())?;
    }
    // The code is never sent back to the page: an absent field keeps the saved one.
    let code = body.get("code").and_then(Json::as_str).map(|c| c.trim().to_string()).unwrap_or(old.code);
    if !code.is_empty() && code.chars().count() < MIN_CODE { return Err(format!("the pairing code needs at least {MIN_CODE} characters")); }
    let machine = if old.machine.is_empty() { crate::crypto::hex(&crate::crypto::random_bytes::<8>().map_err(|e| e.to_string())?) } else { old.machine };
    let j = Json::obj(vec![("dir", Json::Str(dir)), ("host", Json::Str(clean(&st(body, "host")))), ("code", Json::Str(code)), ("machine", Json::Str(machine))]);
    crate::config::atomic_write(&root.join("sync.json"), j.to_pretty().as_bytes()).map_err(|e| e.to_string())?;
    beat_reset();
    tick(root);
    Ok(status(root))
}

// ───────────────────────────── signature ─────────────────────────────

/// HMAC-SHA256 (RFC 2104), hex.
pub fn hmac(key: &[u8], msg: &[u8]) -> String {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&crate::crypto::sha256(key)); } else { k[..key.len()].copy_from_slice(key); }
    let inner = crate::crypto::sha256(&[&k.map(|b| b ^ 0x36)[..], msg].concat());
    crate::crypto::hex(&crate::crypto::sha256(&[&k.map(|b| b ^ 0x5c)[..], &inner[..]].concat()))
}

pub struct Peer { pub host: String, pub body: Json, pub trusted: bool, pub live: bool }

/// Every other machine's file. Conflict copies ("pc-DESKTOP7.json") and files
/// whose name is not their host are ignored.
fn peers(dir: &Path, me: &str, code: &str) -> Vec<Peer> {
    static SEEN: Mutex<BTreeMap<String, (String, u64)>> = Mutex::new(BTreeMap::new());
    let mut out = Vec::new();
    for e in fs::read_dir(dir.join("hosts")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".json") else { continue };
        if stem == me { continue; }
        let Some(f) = fs::read_to_string(e.path()).ok().and_then(|t| json::parse(&t).ok()) else { continue };
        let text = st(&f, "body");
        let Ok(body) = json::parse(&text) else { continue };
        if clean(stem) != stem || st(&f, "host") != stem || st(&body, "host") != stem { continue; }
        let trusted = !code.is_empty() && crate::http::token_eq(&st(&f, "sig"), &hmac(code.as_bytes(), text.as_bytes()));
        let sum = crate::crypto::hex(&crate::crypto::sha256(text.as_bytes()));
        let live = {
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            let key = format!("{}/{stem}", dir.display());
            match seen.get(&key) {
                Some((s, t)) if *s == sum => now().saturating_sub(*t) < LIVE_S,
                // First look: trust its own time, but only if that is recent.
                None => { let fresh = (now() as f64 - num(&body, "at")).abs() < LIVE_S as f64; seen.insert(key, (sum, if fresh { now() } else { 0 })); fresh }
                _ => { seen.insert(key, (sum, now())); true }
            }
        };
        out.push(Peer { host: stem.to_string(), body, trusted, live });
    }
    out
}

// ───────────────────────────── records ─────────────────────────────

/// Does record `b` replace record `a`? Larger (rev, by) wins.
pub fn newer(a: &Json, b: &Json) -> bool { (num(b, "rev"), st(b, "by")) > (num(a, "rev"), st(a, "by")) }

/// Only the known fields, with the checks `routine/save` does. None = refuse it.
pub fn safe_routine(r: &Json) -> Option<Json> {
    let mut kv: Vec<(&str, Json)> = Vec::new();
    for k in ROUTINE_FIELDS { if let Some(v) = r.get(k) { kv.push((k, v.clone())); } }
    let r = Json::obj(kv);
    let kind_ok = |k: &str| crate::game::KINDS.iter().any(|x| x.0 == k);
    let id = st(&r, "id");
    let ok = !id.is_empty() && id.len() <= 64 && kind_ok(&st(&r, "kind")) && arr(&r, "cycle").iter().all(|k| k.as_str().is_some_and(kind_ok))
        && (0.25..=720.0).contains(&num(&r, "every_h")) && clean(&st(&r, "host")) == st(&r, "host") && st(&r, "notes").len() <= 8000
        && crate::game::agent_key(&st(&r, "agent")) == st(&r, "agent") && (0.0..1e12).contains(&num(&r, "rev"));
    ok.then_some(r)
}

fn map_paths(j: &mut Json, f: &dyn Fn(&str) -> String) {
    if let Json::Obj(kv) = j { for (k, v) in kv.iter_mut() { if k == "path" { if let Json::Str(p) = v { *p = f(p); } } } }
}
fn to_rel(p: &str, home: &str) -> String { match p.strip_prefix(home) { Some(r) if !home.is_empty() && r.starts_with('/') => format!("~{r}"), _ => p.to_string() } }
fn to_abs(p: &str, home: &str) -> String { match p.strip_prefix('~') { Some(r) if r.starts_with('/') && !r.split('/').any(|x| x == "..") => format!("{home}{r}"), _ => p.to_string() } }

/// Merge one trusted peer's routines into ours (pure). True if ours changed.
pub fn merge_routines(mine: &mut Vec<Json>, peer: &str, theirs: &[Json], known: &dyn Fn(&str) -> bool) -> bool {
    let mut changed = false;
    for raw in theirs {
        let Some(r) = safe_routine(raw) else { continue };
        let id = st(&r, "id");
        match mine.iter_mut().find(|x| st(x, "id") == id) {
            Some(m) => {
                if newer(m, &r) {
                    let mut n = r.clone();
                    for k in PROGRESS_FIELDS { if let Some(v) = m.get(k) { crate::game::set_kv(&mut n, k, v.clone()); } }
                    *m = n;
                    changed = true;
                }
                if st(m, "host") == peer {
                    for k in PROGRESS_FIELDS {
                        let v = num(raw, k);
                        if num(m, k) != v { crate::game::set_kv(m, k, Json::Num(v)); changed = true; }
                    }
                }
            }
            None if known(&st(&r, "path")) => {
                let mut n = r.clone();
                for k in PROGRESS_FIELDS { crate::game::set_kv(&mut n, k, Json::Num(num(raw, k))); }
                mine.push(n);
                changed = true;
            }
            None => {}
        }
    }
    changed
}

// ───────────────────────────── the loop ─────────────────────────────

static BEAT: Mutex<(u64, String)> = Mutex::new((0, String::new()));
fn beat_reset() { if let Ok(mut b) = BEAT.lock() { *b = (0, String::new()); } }

/// Is another live machine working on this project?
pub fn busy_elsewhere(root: &Path, path: &str) -> Option<String> {
    let c = config(root);
    let dir = c.dir?;
    let rel = to_rel(path, &home());
    peers(&dir, &c.host, &c.code).into_iter().find(|p| p.live && arr(&p.body, "running").iter().any(|r| st(r, "path") == rel)).map(|p| p.host)
}

/// Read the others, then write our own file when something changed or a minute passed.
pub fn tick(root: &Path) {
    let c = config(root);
    let Some(dir) = c.dir.clone() else { return };
    let h = home();
    for p in peers(&dir, &c.host, &c.code).iter().filter(|p| p.trusted) {
        let mut theirs = arr(&p.body, "routines");
        theirs.iter_mut().for_each(|r| map_paths(r, &|x| to_abs(x, &h)));
        crate::game::merge_from(root, |mine| merge_routines(mine, &p.host, &theirs, &|x| Path::new(x).is_dir()));
        crate::game::merge_shared(root, &arr(&p.body, "agents"), &arr(&p.body, "plans").into_iter().map(|mut j| { map_paths(&mut j, &|x| to_abs(x, &h)); j }).collect::<Vec<_>>());
        let locked: Vec<String> = arr(&p.body, "locked").iter().filter_map(Json::as_str).map(|x| to_abs(x, &h)).collect();
        crate::projmeta::locks_from_peer(root, &p.host, &locked);
    }
    let mut running: Vec<Json> = crate::term::running().into_iter().map(|r| Json::obj(vec![("path", Json::Str(to_rel(&r.path, &h))), ("agent", Json::Str(r.name))])).collect();
    running.sort_by_key(|j| st(j, "path"));
    let share = |l: Vec<Json>| Json::Arr(l.into_iter().map(|mut j| { map_paths(&mut j, &|x| to_rel(x, &h)); j }).collect());
    let queue = arr(&crate::game::queue(root), "items").iter().map(|i| Json::obj(vec![("path", Json::Str(st(i, "path"))), ("name", Json::Str(st(i, "name")))])).collect();
    let (agents, plans) = crate::game::shared(root);
    let facts = Json::obj(vec![
        ("host", Json::Str(c.host.clone())), ("machine", Json::Str(c.machine.clone())), ("running", Json::Arr(running)), ("queue", share(queue)),
        ("routines", share(crate::game::routines(root))), ("agents", Json::Arr(agents)), ("plans", share(plans)),
        ("locked", Json::Arr(crate::projmeta::saved_roles(root).into_iter().filter(|(_, r)| r != "active").map(|(p, _)| Json::Str(to_rel(&p, &h))).collect())),
    ]);
    let sum = facts.to_pretty();
    {
        let mut b = BEAT.lock().unwrap_or_else(|e| e.into_inner());
        if b.1 == sum && now().saturating_sub(b.0) < BEAT_S { return; }
        *b = (now(), sum);
    }
    if name_taken(&dir, &c) { return; }
    let mut body = facts;
    crate::game::set_kv(&mut body, "at", Json::Num(now() as f64));
    let text = body.to_pretty();
    let sig = if c.code.is_empty() { String::new() } else { hmac(c.code.as_bytes(), text.as_bytes()) };
    let f = Json::obj(vec![("host", Json::Str(c.host.clone())), ("sig", Json::Str(sig)), ("body", Json::Str(text))]);
    let _ = crate::config::atomic_write(&dir.join("hosts").join(format!("{}.json", c.host)), f.to_pretty().as_bytes());
}

/// Another computer already writes under our name.
fn name_taken(dir: &Path, c: &Config) -> bool {
    let f = fs::read_to_string(dir.join("hosts").join(format!("{}.json", c.host))).ok().and_then(|t| json::parse(&t).ok());
    let other = f.and_then(|f| json::parse(&st(&f, "body")).ok()).map(|b| st(&b, "machine")).unwrap_or_default();
    !other.is_empty() && other != c.machine
}

/// Who else is there and what they are doing.
pub fn status(root: &Path) -> Json {
    let c = config(root);
    let Some(dir) = c.dir.clone() else { return Json::obj(vec![("dir", Json::Null), ("host", Json::Str(c.host)), ("paired", Json::Bool(!c.code.is_empty())), ("peers", Json::Arr(vec![]))]) };
    let list = peers(&dir, &c.host, &c.code).into_iter().map(|p| Json::obj(vec![
        ("host", Json::Str(p.host)), ("at", Json::Num(num(&p.body, "at"))), ("online", Json::Bool(p.live)), ("trusted", Json::Bool(p.trusted)),
        ("running", Json::Arr(arr(&p.body, "running"))), ("queue", Json::Num(arr(&p.body, "queue").len() as f64)),
    ])).collect();
    let warn = if name_taken(&dir, &c) { "another computer already uses this machine name: choose a different one" } else if c.code.is_empty() { "no pairing code: machines see each other, but routines are not shared" } else { "" };
    Json::obj(vec![("dir", Json::Str(dir.to_string_lossy().into_owned())), ("host", Json::Str(c.host)), ("paired", Json::Bool(!c.code.is_empty())), ("warning", Json::str(warn)), ("peers", Json::Arr(list))])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn routine(id: &str, rev: f64, by: &str, notes: &str) -> Json {
        Json::obj(vec![("id", Json::str(id)), ("path", Json::str("/p")), ("kind", Json::str("test")), ("cycle", Json::Arr(vec![])), ("every_h", Json::Num(24.0)), ("agent", Json::str("Tess")),
            ("host", Json::str("pcA")), ("notes", Json::str(notes)), ("rev", Json::Num(rev)), ("by", Json::str(by)), ("runs", Json::Num(3.0))])
    }
    #[test]
    fn hmac_matches_rfc_4231_case_2() {
        assert_eq!(hmac(b"Jefe", b"what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }
    #[test]
    fn same_revision_converges_on_both_machines() {
        let (a, b) = (routine("r", 5.0, "pcA", "A"), routine("r", 5.0, "pcB", "B"));
        let (mut on_a, mut on_b) = (vec![a.clone()], vec![b.clone()]);
        merge_routines(&mut on_a, "pcB", &[b], &|_| true);
        merge_routines(&mut on_b, "pcA", &[a], &|_| true);
        assert_eq!(st(&on_a[0], "notes"), "B");
        assert_eq!(st(&on_b[0], "notes"), "B");
    }
    #[test]
    fn an_edit_from_elsewhere_keeps_our_progress() {
        let mut mine = vec![routine("r", 1.0, "pcA", "old")];
        let mut edit = routine("r", 2.0, "pcB", "new");
        crate::game::set_kv(&mut edit, "runs", Json::Num(0.0));
        assert!(merge_routines(&mut mine, "pcB", &[edit], &|_| true));
        assert_eq!((st(&mine[0], "notes").as_str(), num(&mine[0], "runs")), ("new", 3.0));
    }
    #[test]
    fn hostile_records_are_refused_or_stripped() {
        let bad = |k: &str, v: Json| { let mut r = routine("r", 1.0, "x", ""); crate::game::set_kv(&mut r, k, v); safe_routine(&r) };
        assert!(bad("kind", Json::str("../../secret")).is_none());
        assert!(bad("cycle", Json::Arr(vec![Json::str("/etc/x")])).is_none());
        assert!(bad("every_h", Json::Num(0.0001)).is_none());
        assert!(bad("id", Json::str("")).is_none());
        assert!(bad("host", Json::str("../evil")).is_none());
        assert!(bad("force", Json::Bool(true)).unwrap().get("force").is_none());
    }
    #[test]
    fn paths_travel_between_homes() {
        assert_eq!(to_abs(&to_rel("/home/me/Desktop/Foo", "/home/me"), "/Users/me"), "/Users/me/Desktop/Foo");
        assert_eq!(to_rel("/home/me2/x", "/home/me"), "/home/me2/x");
        assert_eq!(to_abs("~/../../etc", "/home/me"), "~/../../etc");
    }
}
