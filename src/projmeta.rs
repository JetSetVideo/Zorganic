//! Project metadata: GitHub status (computed in a background thread, cached in
//! `<data>/projmeta-status.json`) and the per-project ROLE (`<data>/projmeta.json`)
//! that tells agents whether they may edit a project.
//!
//! Routes: GET /api/pm/status · GET /api/pm/roles · POST /api/pm/role {path, role}

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The GitHub account that counts as "mine".
pub const OWNER: &str = "JetSetVideo";
/// Re-check GitHub status at most this often (seconds).
pub const STALE_S: u64 = 300;
/// Roles, in display order.
pub const ROLES: [&str; 3] = ["active", "product", "readonly"];

struct State { root: Option<PathBuf>, status: BTreeMap<String, Json>, at: u64, busy: bool }
static STATE: Mutex<State> = Mutex::new(State { root: None, status: BTreeMap::new(), at: 0, busy: false });

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
fn s(v: &str) -> Json { Json::str(v) }

fn run(cmd: &str, dir: Option<&Path>, args: &[&str]) -> Option<String> {
    let mut c = Command::new(cmd);
    if let Some(d) = dir { c.arg("-C").arg(d); }
    c.args(args).env("PATH", crate::flow::child_path()).stdin(Stdio::null()).stderr(Stdio::null());
    c.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
fn git(dir: &Path, args: &[&str]) -> Option<String> { run("git", Some(dir), &[&["-c", "core.fsmonitor=false"][..], args].concat()) }

/// ISO-8601 `2026-12-15T10:20:30Z` → unix seconds (pure).
pub fn parse_iso(t: &str) -> Option<u64> {
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    u64::try_from(days * 86400 + hh * 3600 + mm * 60 + ss).ok()
}

/// Sync state from the facts (pure): none · third · ahead · behind · ok.
pub fn sync_state(slug: &str, owner: &str, ahead: u32, head_t: u64, pushed_t: u64) -> &'static str {
    if slug.is_empty() { "none" }
    else if !slug.split('/').next().unwrap_or("").eq_ignore_ascii_case(owner) { "third" }
    else if ahead > 0 { "ahead" }
    else if pushed_t > head_t + 120 { "behind" }
    else { "ok" }
}

/// Default role for a status (pure): third-party repos are read-only.
pub fn default_role(state: &str) -> &'static str { if state == "third" { "readonly" } else { "active" } }

fn repo_status(path: &str, pushed: &BTreeMap<String, u64>) -> Json {
    let dir = Path::new(path);
    let slug = git(dir, &["remote", "get-url", "origin"]).and_then(|r| crate::sources::github_slug(&r)).unwrap_or_default();
    let dirty = git(dir, &["status", "--porcelain"]).map(|t| t.lines().filter(|l| !l.is_empty()).count()).unwrap_or(0);
    let ahead = git(dir, &["rev-list", "--count", "@{u}..HEAD"]).and_then(|t| t.parse().ok()).unwrap_or(0u32);
    // when did we last see origin (push or fetch updates the tracking ref's reflog)? fall back to HEAD's commit time
    let seen_t = git(dir, &["log", "-g", "-1", "--format=%ct", "@{u}"]).and_then(|t| t.parse().ok());
    let head_t = git(dir, &["log", "-1", "--format=%ct"]).and_then(|t| t.parse().ok()).unwrap_or(0u64).max(seen_t.unwrap_or(0));
    let key = slug.to_lowercase();
    let pushed_t = pushed.get(&key).copied().or_else(|| {
        if slug.is_empty() { return None; }
        run("gh", None, &["repo", "view", &slug, "--json", "pushedAt", "-q", ".pushedAt"]).and_then(|t| parse_iso(&t))
    }).unwrap_or(0);
    let state = sync_state(&slug, OWNER, ahead, head_t, pushed_t);
    Json::obj(vec![
        ("path", s(path)), ("github", s(&slug)), ("owner", s(slug.split('/').next().unwrap_or(""))),
        ("mine", Json::Bool(state != "third" && state != "none")), ("state", s(state)),
        ("ahead", Json::Num(ahead as f64)), ("dirty", Json::Num(dirty as f64)),
        ("head_t", Json::Num(head_t as f64)), ("pushed_t", Json::Num(pushed_t as f64)),
    ])
}

fn my_pushed() -> BTreeMap<String, u64> {
    let txt = run("gh", None, &["repo", "list", OWNER, "-L", "500", "--json", "nameWithOwner,pushedAt"]).unwrap_or_default();
    let mut m = BTreeMap::new();
    if let Ok(Json::Arr(a)) = json::parse(&txt) {
        for r in a {
            if let (Some(n), Some(t)) = (r.get("nameWithOwner").and_then(Json::as_str), r.get("pushedAt").and_then(Json::as_str).and_then(parse_iso)) { m.insert(n.to_lowercase(), t); }
        }
    }
    m
}

fn refresh(root: PathBuf) {
    let src = crate::sources::cached(&root, false);
    let paths: Vec<String> = match src.get("projects") {
        Some(Json::Arr(a)) => a.iter().filter(|p| p.get("origin").and_then(Json::as_str).is_some_and(|o| o == "local" || o == "volume"))
            .filter_map(|p| p.get("path").and_then(Json::as_str).map(String::from)).filter(|p| Path::new(p).join(".git").exists()).collect(),
        _ => vec![],
    };
    let pushed = my_pushed();
    let out: BTreeMap<String, Json> = paths.iter().map(|p| (p.clone(), repo_status(p, &pushed))).collect();
    let file = Json::Obj(out.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
    let _ = std::fs::write(root.join("projmeta-status.json"), file.to_pretty());
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.busy = false;
    if !out.is_empty() || src.get("projects").is_some() { st.status = out; st.at = now(); }
}

/// Cached status; starts a background refresh when stale (never blocks).
pub fn status(root: &Path, force: bool) -> Json {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if st.root.is_none() {
        st.root = Some(root.to_path_buf());
        if let Ok(Json::Obj(kv)) = std::fs::read_to_string(root.join("projmeta-status.json")).map_err(|_| ()).and_then(|t| json::parse(&t).map_err(|_| ())) { st.status = kv.into_iter().collect(); }
    }
    if !st.busy && (force || now().saturating_sub(st.at) > STALE_S) {
        st.busy = true;
        let r = root.to_path_buf();
        std::thread::spawn(move || refresh(r));
    }
    Json::obj(vec![("at", Json::Num(st.at as f64)), ("busy", Json::Bool(st.busy)), ("repos", Json::Obj(st.status.iter().map(|(k, v)| (k.clone(), v.clone())).collect()))])
}

fn roles_file(root: &Path) -> PathBuf { root.join("projmeta.json") }
fn data_root() -> Option<PathBuf> { STATE.lock().ok().and_then(|s| s.root.clone()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/Zorganic"))) }

/// Explicit roles saved by the owner: path → role.
pub fn saved_roles(root: &Path) -> BTreeMap<String, String> {
    match std::fs::read_to_string(roles_file(root)).ok().and_then(|t| json::parse(&t).ok()).and_then(|j| j.get("roles").cloned()) {
        Some(Json::Obj(kv)) => kv.into_iter().filter_map(|(k, v)| v.as_str().map(|r| (k, r.to_string()))).collect(),
        _ => BTreeMap::new(),
    }
}

/// Effective role of a project path (saved, else the default from its GitHub owner).
pub fn role_of(root: &Path, path: &str) -> String {
    if let Some(r) = saved_roles(root).get(path) { return r.clone(); }
    let state = STATE.lock().ok().and_then(|s| s.status.get(path).and_then(|j| j.get("state").and_then(Json::as_str).map(String::from))).unwrap_or_default();
    default_role(&state).to_string()
}

/// May agents edit files in this project? Only "active" projects.
pub fn may_agents_edit(project_path: &str) -> bool { data_root().is_none_or(|r| role_of(&r, project_path) == "active") }

fn roles_json(root: &Path) -> Json {
    let saved = saved_roles(root);
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all: BTreeMap<String, Json> = st.status.iter().map(|(k, v)| (k.clone(), s(default_role(v.get("state").and_then(Json::as_str).unwrap_or(""))))).collect();
    for (k, v) in &saved { all.insert(k.clone(), s(v)); }
    Json::obj(vec![("roles", Json::Obj(all.into_iter().collect())), ("saved", Json::Obj(saved.into_iter().map(|(k, v)| (k, s(&v))).collect()))])
}

fn set_role(root: &Path, body: &Json) -> Result<Json, String> {
    let path = body.get("path").and_then(Json::as_str).filter(|p| !p.is_empty()).ok_or("path required")?;
    let role = body.get("role").and_then(Json::as_str).filter(|r| ROLES.contains(r)).ok_or("role must be active, product or readonly")?;
    let mut saved = saved_roles(root);
    saved.insert(path.to_string(), role.to_string());
    let j = Json::obj(vec![("roles", Json::Obj(saved.into_iter().map(|(k, v)| (k, s(&v))).collect()))]);
    std::fs::write(roles_file(root), j.to_pretty()).map_err(|e| e.to_string())?;
    Ok(roles_json(root))
}

/// `/api/pm/...` router → (status, json text)
pub fn route(method: &str, path: &str, force: bool, body: &Json, root: &Path) -> (u16, String) {
    let fresh = STATE.lock().map(|s| s.root.is_none()).unwrap_or(false);
    if fresh { let _ = status(root, false); }
    match (method, path) {
        ("GET", "/api/pm/status") => (200, status(root, force).to_pretty()),
        ("GET", "/api/pm/roles") => (200, roles_json(root).to_pretty()),
        ("POST", "/api/pm/role") => match set_role(root, body) {
            Ok(j) => (200, j.to_pretty()),
            Err(e) => (400, Json::obj(vec![("error", s(&e))]).to_pretty()),
        },
        _ => (404, Json::obj(vec![("error", s("not found"))]).to_pretty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iso() { assert_eq!(parse_iso("1970-01-02T00:00:01Z"), Some(86401)); assert_eq!(parse_iso("2024-03-01T00:00:00Z"), Some(1709251200)); }
    #[test]
    fn states() {
        assert_eq!(sync_state("", OWNER, 0, 0, 0), "none");
        assert_eq!(sync_state("other/x", OWNER, 0, 0, 0), "third");
        assert_eq!(sync_state("JetSetVideo/x", OWNER, 3, 0, 0), "ahead");
        assert_eq!(sync_state("jetsetvideo/x", OWNER, 0, 100, 1000), "behind");
        assert_eq!(sync_state("JetSetVideo/x", OWNER, 0, 1000, 1000), "ok");
        assert_eq!(default_role("third"), "readonly");
    }
}
