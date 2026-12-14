//! Sources: every place the owner's projects live, and what happened there.
//!
//! - Local git repositories (home folders, mounted drives): commits.
//! - GitHub: public repositories and recent pushes of the owner's account
//!   (owner guessed from local remotes; `GITHUB_TOKEN` adds private ones).
//! - Synced cloud folders: Google Drive, OneDrive, iCloud, Dropbox — files
//!   changed per top-level folder per day.
//! - Notion: recently edited pages (key from the Hermes env file, sent to
//!   curl on stdin so it never appears in a process list).
//!
//! Everything degrades to a status line ("not found", "no key") instead of
//! failing; the scan runs on a background thread and is cached to disk.

use crate::json::{self, Json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub key: String,
    pub name: String,
    pub path: String,
    /// local · volume · github · gdrive · onedrive · icloud · dropbox · notion
    pub origin: String,
    pub github: String,
    pub url: String,
    pub branch: String,
    pub last: u64,
    pub events_30d: u32,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub t: u64,
    pub project: String,
    /// git · github · drive · notion
    pub source: String,
    pub title: String,
    pub who: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub id: String,
    pub label: String,
    /// ok · missing · error · off
    pub state: String,
    pub detail: String,
    pub count: usize,
}

#[derive(Default, Clone, Debug)]
pub struct Scan {
    pub at: u64,
    pub ms: u64,
    pub projects: Vec<Project>,
    pub activity: Vec<Activity>,
    pub status: Vec<Status>,
}

const SKIP: &[&str] = &["node_modules", "target", "Library", "dist", "build", "venv", ".venv", "Pods", "DerivedData", "__pycache__", "vendor", "Applications", "Movies", "Music", "Pictures", "site-packages", "snapshots"];

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn git(dir: &Path, args: &[&str]) -> String {
    Command::new("git").arg("-C").arg(dir).args(args).env("PATH", crate::flow::child_path()).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Git repositories under `dir` (not descending into a repo once found).
pub fn find_repos(dir: &Path, depth: u8, out: &mut Vec<PathBuf>, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subs: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            !n.starts_with('.') && !SKIP.contains(&n.as_str())
        })
        .map(|e| e.path())
        .collect();
    subs.sort();
    for s in subs {
        find_repos(&s, depth - 1, out, budget);
    }
}

/// GitHub `owner/repo` from a remote URL (https or ssh form).
pub fn github_slug(remote: &str) -> Option<String> {
    let r = remote.trim();
    let rest = r.strip_prefix("git@github.com:").or_else(|| r.split_once("github.com/").map(|(_, b)| b))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut it = rest.split('/');
    let (o, n) = (it.next()?, it.next()?);
    (!o.is_empty() && !n.is_empty()).then(|| format!("{o}/{n}"))
}

/// `git log` lines `ct\tauthor\tsubject` → activities.
pub fn parse_git_log(text: &str, project: &str) -> Vec<Activity> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            let t = p.next()?.trim().parse::<u64>().ok()?;
            let who = p.next().unwrap_or("").to_string();
            let title = p.next().unwrap_or("").chars().take(140).collect();
            Some(Activity { t, project: project.into(), source: "git".into(), title, who, link: String::new() })
        })
        .collect()
}

fn scan_repo(path: &Path, origin: &str, since: u64) -> (Project, Vec<Activity>) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let key = path.to_string_lossy().into_owned();
    let remote = git(path, &["config", "--get", "remote.origin.url"]);
    let gh = github_slug(&remote).unwrap_or_default();
    let branch = git(path, &["rev-parse", "--abbrev-ref", "HEAD"]).trim().to_string();
    let log = git(path, &["log", "--all", &format!("--since={since}"), "--format=%ct%x09%an%x09%s", "-n", "400"]);
    let acts = parse_git_log(&log, &key);
    let last = git(path, &["log", "-1", "--format=%ct"]).trim().parse::<u64>().unwrap_or(0);
    let dirty = git(path, &["status", "--porcelain"]).lines().count();
    let p = Project {
        key: key.clone(),
        name,
        path: key,
        origin: origin.into(),
        url: if gh.is_empty() { String::new() } else { format!("https://github.com/{gh}") },
        github: gh,
        branch,
        last,
        events_30d: acts.len() as u32,
        note: if dirty > 0 { format!("{dirty} uncommitted change(s)") } else { String::new() },
    };
    (p, acts)
}

/// Cloud-synced folders present on this machine: (origin, label, path).
pub fn cloud_roots() -> Vec<(String, String, PathBuf)> {
    let h = home();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |origin: &str, label: String, p: PathBuf| {
        if let Ok(c) = p.canonicalize() {
            if c.is_dir() && seen.insert(c.clone()) {
                out.push((origin.to_string(), label, c));
            }
        }
    };
    if let Ok(rd) = std::fs::read_dir(h.join("Library/CloudStorage")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let origin = if n.starts_with("GoogleDrive") { "gdrive" } else if n.starts_with("OneDrive") { "onedrive" } else if n.starts_with("Dropbox") { "dropbox" } else { "cloud" };
            push(origin, n.clone(), e.path());
        }
    }
    push("icloud", "iCloud Drive".into(), h.join("Library/Mobile Documents/com~apple~CloudDocs"));
    if let Ok(rd) = std::fs::read_dir(&h) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let low = n.to_lowercase();
            let origin = if low.starts_with("onedrive") { "onedrive" } else if low.starts_with("google drive") || low.starts_with("googledrive") || low == "gdrive" { "gdrive" } else if low.starts_with("dropbox") { "dropbox" } else { continue };
            push(origin, n, e.path());
        }
    }
    out
}

/// Files changed since `since` under a cloud folder, grouped per top-level
/// folder and local day → (projects, activities). Bounded walk.
pub fn scan_cloud(origin: &str, label: &str, root: &Path, since: u64, budget: usize) -> (Vec<Project>, Vec<Activity>) {
    let mut per: HashMap<String, (u64, HashMap<u64, u32>, u32)> = HashMap::new();
    let mut stack: Vec<(PathBuf, u8, String)> = vec![(root.to_path_buf(), 0, String::new())];
    let mut visited = 0usize;
    while let Some((dir, depth, top)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            visited += 1;
            if visited > budget {
                break;
            }
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') || n.starts_with('~') {
                continue;
            }
            let Ok(md) = e.metadata() else { continue };
            let t = if depth == 0 { n.clone() } else { top.clone() };
            if md.is_dir() {
                if depth < 4 && !SKIP.contains(&n.as_str()) {
                    stack.push((e.path(), depth + 1, t));
                }
            } else {
                let m = md.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                let key = if depth == 0 { "(root files)".to_string() } else { t };
                let ent = per.entry(key).or_default();
                ent.2 += 1;
                if m >= since {
                    ent.0 = ent.0.max(m);
                    *ent.1.entry(m - m % 86_400).or_default() += 1;
                }
            }
        }
    }
    let mut projects = Vec::new();
    let mut acts = Vec::new();
    for (top, (last, days, files)) in per {
        if last == 0 {
            continue;
        }
        let path = if top == "(root files)" { root.to_path_buf() } else { root.join(&top) };
        let key = path.to_string_lossy().into_owned();
        let mut changed = 0;
        for (day, n) in days {
            changed += n;
            acts.push(Activity { t: day + 12 * 3600, project: key.clone(), source: "drive".into(), title: format!("{n} file(s) changed in {top}"), who: label.into(), link: key.clone() });
        }
        projects.push(Project { key: key.clone(), name: format!("{top}"), path: key, origin: origin.into(), github: String::new(), url: String::new(), branch: String::new(), last, events_30d: changed, note: format!("{label} · {files} file(s) seen") });
    }
    (projects, acts)
}

/// Read `KEY=value` from the Hermes env file without logging it.
pub fn hermes_env(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(home().join(".hermes/.env")).ok()?;
    text.lines().find_map(|l| {
        let l = l.trim().strip_prefix("export ").unwrap_or(l.trim());
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').trim_matches('\'').to_string()).filter(|v| !v.is_empty())
    })
}

/// curl with headers given on stdin (`-K -`) so secrets stay out of argv.
pub fn curl(url: &str, headers: &[String], data: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-m", "15", "-K", "-"]);
    if let Some(d) = data {
        cmd.args(["-X", "POST", "--data-binary", d]);
    }
    cmd.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("PATH", crate::flow::child_path());
    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        let mut cfg = String::new();
        for h in headers {
            cfg.push_str(&format!("header = \"{}\"\n", h.replace('\\', "\\\\").replace('"', "\\\"")));
        }
        let _ = si.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(160).collect());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn parse_github_repos(j: &Json) -> Vec<Project> {
    let Json::Arr(v) = j else { return Vec::new() };
    v.iter()
        .filter_map(|r| {
            let full = r.get("full_name").and_then(Json::as_str)?;
            let pushed = r.get("pushed_at").and_then(Json::as_str).and_then(crate::subs::parse_iso).unwrap_or(0);
            Some(Project {
                key: format!("github:{full}"),
                name: r.get("name").and_then(Json::as_str).unwrap_or(full).to_string(),
                path: String::new(),
                origin: "github".into(),
                github: full.to_string(),
                url: r.get("html_url").and_then(Json::as_str).unwrap_or("").to_string(),
                branch: r.get("default_branch").and_then(Json::as_str).unwrap_or("").to_string(),
                last: pushed,
                events_30d: 0,
                note: r.get("description").and_then(Json::as_str).unwrap_or("").chars().take(120).collect(),
            })
        })
        .collect()
}

pub fn parse_github_events(j: &Json) -> Vec<Activity> {
    let Json::Arr(v) = j else { return Vec::new() };
    let mut out = Vec::new();
    for e in v {
        let Some(t) = e.get("created_at").and_then(Json::as_str).and_then(crate::subs::parse_iso) else { continue };
        let repo = e.get("repo").and_then(|r| r.get("name")).and_then(Json::as_str).unwrap_or("");
        let who = e.get("actor").and_then(|a| a.get("login")).and_then(Json::as_str).unwrap_or("").to_string();
        let ty = e.get("type").and_then(Json::as_str).unwrap_or("");
        let title = match ty {
            "PushEvent" => {
                let msgs: Vec<String> = match e.get("payload").and_then(|p| p.get("commits")) {
                    Some(Json::Arr(c)) => c.iter().filter_map(|c| c.get("message").and_then(Json::as_str)).map(|m| m.lines().next().unwrap_or("").to_string()).collect(),
                    _ => Vec::new(),
                };
                if msgs.is_empty() { "pushed".to_string() } else { format!("pushed: {}", msgs.join(" · ")) }
            }
            "CreateEvent" => "created a branch or tag".into(),
            "PullRequestEvent" => format!("pull request {}", e.get("payload").and_then(|p| p.get("action")).and_then(Json::as_str).unwrap_or("")),
            "IssuesEvent" => format!("issue {}", e.get("payload").and_then(|p| p.get("action")).and_then(Json::as_str).unwrap_or("")),
            other => other.trim_end_matches("Event").to_string(),
        };
        out.push(Activity { t, project: format!("github:{repo}"), source: "github".into(), title: title.chars().take(160).collect(), who, link: format!("https://github.com/{repo}") });
    }
    out
}

pub fn parse_notion(j: &Json) -> Vec<Activity> {
    let Some(Json::Arr(v)) = j.get("results") else { return Vec::new() };
    v.iter()
        .filter_map(|p| {
            let t = p.get("last_edited_time").and_then(Json::as_str).and_then(crate::subs::parse_iso)?;
            let mut title = String::new();
            if let Some(Json::Arr(tt)) = p.get("title") {
                title = tt.iter().filter_map(|x| x.get("plain_text").and_then(Json::as_str)).collect();
            }
            if title.is_empty() {
                if let Some(Json::Obj(props)) = p.get("properties") {
                    for (_, prop) in props {
                        if prop.get("type").and_then(Json::as_str) == Some("title") {
                            if let Some(Json::Arr(tt)) = prop.get("title") {
                                title = tt.iter().filter_map(|x| x.get("plain_text").and_then(Json::as_str)).collect();
                            }
                        }
                    }
                }
            }
            if title.is_empty() {
                title = "(untitled)".into();
            }
            Some(Activity { t, project: "notion".into(), source: "notion".into(), title: format!("edited {title}"), who: String::new(), link: p.get("url").and_then(Json::as_str).unwrap_or("").to_string() })
        })
        .collect()
}

/// The full scan. `github_owner` overrides the owner guessed from remotes.
pub fn scan(days: u64, github_owner: &str, extra_roots: &[PathBuf]) -> Scan {
    let started = std::time::Instant::now();
    let now = crate::config::unix_now();
    let since = now.saturating_sub(days * 86_400);
    let h = home();
    let mut status = Vec::new();

    // 1. local + mounted git repos
    let mut roots: Vec<(PathBuf, u8, &str)> = vec![(h.clone(), 3, "local")];
    for r in extra_roots {
        roots.push((r.clone(), 3, "local"));
    }
    for vol_root in ["/Volumes", "/media", "/mnt", "/run/media"] {
        let base = Path::new(vol_root);
        let user = std::env::var("USER").unwrap_or_default();
        for dir in [base.to_path_buf(), base.join(&user)] {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n == "Macintosh HD" || n == user || n.starts_with('.') || !e.path().is_dir() {
                        continue;
                    }
                    roots.push((e.path(), 3, "volume"));
                }
            }
        }
    }
    let mut repos: Vec<(PathBuf, &str)> = Vec::new();
    let mut seen = HashSet::new();
    let mut vols = 0;
    for (r, depth, origin) in &roots {
        let mut found = Vec::new();
        let mut budget = 6000;
        find_repos(r, *depth, &mut found, &mut budget);
        if *origin == "volume" {
            vols += 1;
        }
        for f in found {
            if let Ok(c) = f.canonicalize() {
                if seen.insert(c.clone()) {
                    repos.push((c, origin));
                }
            }
        }
    }
    let handles: Vec<_> = repos
        .chunks(repos.len().div_ceil(8).max(1))
        .map(|chunk| {
            let chunk: Vec<(PathBuf, String)> = chunk.iter().map(|(p, o)| (p.clone(), o.to_string())).collect();
            std::thread::spawn(move || chunk.iter().map(|(p, o)| scan_repo(p, o, since)).collect::<Vec<_>>())
        })
        .collect();
    let mut projects: Vec<Project> = Vec::new();
    let mut activity: Vec<Activity> = Vec::new();
    for hdl in handles {
        for (p, a) in hdl.join().unwrap_or_default() {
            projects.push(p);
            activity.extend(a);
        }
    }
    status.push(Status { id: "git".into(), label: "Git repositories".into(), state: if repos.is_empty() { "missing".into() } else { "ok".into() }, detail: format!("home + {vols} mounted drive(s)"), count: repos.len() });

    // 2. cloud folders
    let clouds = cloud_roots();
    for want in ["gdrive", "onedrive"] {
        if !clouds.iter().any(|(o, _, _)| o == want) {
            let label = if want == "gdrive" { "Google Drive" } else { "OneDrive" };
            status.push(Status { id: want.into(), label: label.into(), state: "missing".into(), detail: "no synced folder on this machine (desktop sync app or rclone mount)".into(), count: 0 });
        }
    }
    for (origin, label, root) in &clouds {
        let (ps, acts) = scan_cloud(origin, label, root, since, 20_000);
        status.push(Status { id: origin.clone(), label: label.clone(), state: "ok".into(), detail: root.to_string_lossy().into_owned(), count: ps.len() });
        projects.extend(ps);
        activity.extend(acts);
    }

    // 3. GitHub
    let mut owners: HashMap<String, usize> = HashMap::new();
    for p in &projects {
        if let Some((o, _)) = p.github.split_once('/') {
            *owners.entry(o.to_string()).or_default() += 1;
        }
    }
    let owner = if github_owner.is_empty() { owners.into_iter().max_by_key(|(_, n)| *n).map(|(o, _)| o).unwrap_or_default() } else { github_owner.to_string() };
    if owner.is_empty() {
        status.push(Status { id: "github".into(), label: "GitHub".into(), state: "missing".into(), detail: "no GitHub remote found — set your GitHub user in Settings".into(), count: 0 });
    } else if owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        let mut hdr = vec!["Accept: application/vnd.github+json".to_string(), "User-Agent: zorganic".to_string()];
        let token = std::env::var("GITHUB_TOKEN").ok().or_else(|| hermes_env("GITHUB_TOKEN"));
        if let Some(t) = &token {
            hdr.push(format!("Authorization: Bearer {t}"));
        }
        let repos_url = if token.is_some() { "https://api.github.com/user/repos?per_page=100&sort=pushed&affiliation=owner".to_string() } else { format!("https://api.github.com/users/{owner}/repos?per_page=100&sort=pushed") };
        match curl(&repos_url, &hdr, None).and_then(|t| json::parse(&t).map_err(|e| e.to_string())) {
            Ok(j @ Json::Arr(_)) => {
                let gh = parse_github_repos(&j);
                let n = gh.len();
                for g in gh {
                    if let Some(local) = projects.iter_mut().find(|p| p.github.eq_ignore_ascii_case(&g.github)) {
                        local.url = g.url.clone();
                        if local.note.is_empty() {
                            local.note = g.note.clone();
                        }
                    } else {
                        projects.push(g);
                    }
                }
                let evs = curl(&format!("https://api.github.com/users/{owner}/events?per_page=100"), &hdr, None).ok().and_then(|t| json::parse(&t).ok()).map(|j| parse_github_events(&j)).unwrap_or_default();
                // Pushes to repos that are cloned locally are already in git history.
                let local: HashMap<String, String> = projects.iter().filter(|p| !p.path.is_empty() && !p.github.is_empty()).map(|p| (format!("github:{}", p.github.to_lowercase()), p.key.clone())).collect();
                for mut a in evs.into_iter().filter(|a| a.t >= since) {
                    if let Some(k) = local.get(&a.project.to_lowercase()) {
                        if a.source == "github" && a.title.starts_with("pushed") {
                            continue;
                        }
                        a.project = k.clone();
                    }
                    activity.push(a);
                }
                status.push(Status { id: "github".into(), label: "GitHub".into(), state: "ok".into(), detail: format!("@{owner}{}", if token.is_some() { " (token: private repos too)" } else { " (public repos; add GITHUB_TOKEN for private)" }), count: n });
            }
            Ok(other) => status.push(Status { id: "github".into(), label: "GitHub".into(), state: "error".into(), detail: other.get("message").and_then(Json::as_str).unwrap_or("unexpected answer").chars().take(120).collect(), count: 0 }),
            Err(e) => status.push(Status { id: "github".into(), label: "GitHub".into(), state: "error".into(), detail: e, count: 0 }),
        }
    }

    // 4. Notion
    match std::env::var("NOTION_API_KEY").ok().or_else(|| hermes_env("NOTION_API_KEY")) {
        None => status.push(Status { id: "notion".into(), label: "Notion".into(), state: "missing".into(), detail: "no NOTION_API_KEY in ~/.hermes/.env".into(), count: 0 }),
        Some(k) => {
            let hdr = vec![format!("Authorization: Bearer {k}"), "Notion-Version: 2022-06-28".into(), "Content-Type: application/json".into()];
            let body = r#"{"sort":{"direction":"descending","timestamp":"last_edited_time"},"page_size":100}"#;
            match curl("https://api.notion.com/v1/search", &hdr, Some(body)).and_then(|t| json::parse(&t).map_err(|e| e.to_string())) {
                Ok(j) if j.get("results").is_some() => {
                    let acts: Vec<Activity> = parse_notion(&j).into_iter().filter(|a| a.t >= since).collect();
                    let last = acts.iter().map(|a| a.t).max().unwrap_or(0);
                    projects.push(Project { key: "notion".into(), name: "Notion workspace".into(), path: String::new(), origin: "notion".into(), github: String::new(), url: "https://www.notion.so".into(), branch: String::new(), last, events_30d: acts.len() as u32, note: "pages shared with the integration".into() });
                    status.push(Status { id: "notion".into(), label: "Notion".into(), state: "ok".into(), detail: "pages shared with the Hermes integration".into(), count: acts.len() });
                    activity.extend(acts);
                }
                Ok(j) => status.push(Status { id: "notion".into(), label: "Notion".into(), state: "error".into(), detail: j.get("message").and_then(Json::as_str).unwrap_or("unexpected answer").chars().take(120).collect(), count: 0 }),
                Err(e) => status.push(Status { id: "notion".into(), label: "Notion".into(), state: "error".into(), detail: e, count: 0 }),
            }
        }
    }

    activity.sort_by_key(|a| std::cmp::Reverse(a.t));
    activity.truncate(4000);
    projects.sort_by_key(|p| std::cmp::Reverse(p.last));
    Scan { at: now, ms: started.elapsed().as_millis() as u64, projects, activity, status }
}

struct Cache {
    at: u64,
    data: Option<Json>,
    busy: bool,
}
static CACHE: std::sync::Mutex<Cache> = std::sync::Mutex::new(Cache { at: 0, data: None, busy: false });
pub const TTL: u64 = 600;

/// The latest scan, never blocking: loads `<root>/sources.json` on first
/// use, and a stale (or forced) cache rescans on a background thread.
pub fn cached(root: &Path, force: bool) -> Json {
    let now = crate::config::unix_now();
    let Ok(mut c) = CACHE.lock() else { return Json::obj(vec![("error", Json::str("sources cache poisoned"))]) };
    if c.data.is_none() {
        if let Some(j) = std::fs::read_to_string(root.join("sources.json")).ok().and_then(|t| json::parse(&t).ok()) {
            c.at = j.get("at").and_then(Json::as_f64).unwrap_or(0.0) as u64;
            c.data = Some(j);
        }
    }
    if (force || c.data.is_none() || now >= c.at + TTL) && !c.busy {
        c.busy = true;
        let root = root.to_path_buf();
        std::thread::Builder::new()
            .name("zorganic-sources".into())
            .spawn(move || {
                let j = scan(30, "", &[]).to_json();
                let _ = crate::config::atomic_write(&root.join("sources.json"), j.to_pretty().as_bytes());
                if let Ok(mut c) = CACHE.lock() {
                    c.at = crate::config::unix_now();
                    c.data = Some(j);
                    c.busy = false;
                }
            })
            .ok();
    }
    let mut j = c.data.clone().unwrap_or_else(|| Json::obj(vec![("loading", Json::Bool(true)), ("projects", Json::Arr(vec![])), ("activity", Json::Arr(vec![])), ("status", Json::Arr(vec![]))]));
    if let Json::Obj(kv) = &mut j {
        kv.push(("refreshing".into(), Json::Bool(c.busy)));
    }
    j
}

impl Scan {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("at", Json::Num(self.at as f64)),
            ("ms", Json::Num(self.ms as f64)),
            (
                "status",
                Json::Arr(self.status.iter().map(|s| Json::obj(vec![("id", Json::str(&s.id)), ("label", Json::str(&s.label)), ("state", Json::str(&s.state)), ("detail", Json::str(&s.detail)), ("count", Json::Num(s.count as f64))])).collect()),
            ),
            (
                "projects",
                Json::Arr(
                    self.projects
                        .iter()
                        .map(|p| {
                            Json::obj(vec![
                                ("key", Json::str(&p.key)),
                                ("name", Json::str(&p.name)),
                                ("path", Json::str(&p.path)),
                                ("origin", Json::str(&p.origin)),
                                ("github", Json::str(&p.github)),
                                ("url", Json::str(&p.url)),
                                ("branch", Json::str(&p.branch)),
                                ("last", Json::Num(p.last as f64)),
                                ("events_30d", Json::Num(p.events_30d as f64)),
                                ("note", Json::str(&p.note)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "activity",
                Json::Arr(
                    self.activity
                        .iter()
                        .map(|a| Json::obj(vec![("t", Json::Num(a.t as f64)), ("project", Json::str(&a.project)), ("source", Json::str(&a.source)), ("title", Json::str(&a.title)), ("who", Json::str(&a.who)), ("link", Json::str(&a.link))]))
                        .collect(),
                ),
            ),
        ])
    }

    pub fn from_json(j: &Json) -> Scan {
        let s = |x: &Json, k: &str| x.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let n = |x: &Json, k: &str| x.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let arr = |k: &str| match j.get(k) {
            Some(Json::Arr(v)) => v.clone(),
            _ => Vec::new(),
        };
        Scan {
            at: n(j, "at") as u64,
            ms: n(j, "ms") as u64,
            status: arr("status").iter().map(|x| Status { id: s(x, "id"), label: s(x, "label"), state: s(x, "state"), detail: s(x, "detail"), count: n(x, "count") as usize }).collect(),
            projects: arr("projects")
                .iter()
                .map(|x| Project { key: s(x, "key"), name: s(x, "name"), path: s(x, "path"), origin: s(x, "origin"), github: s(x, "github"), url: s(x, "url"), branch: s(x, "branch"), last: n(x, "last") as u64, events_30d: n(x, "events_30d") as u32, note: s(x, "note") })
                .collect(),
            activity: arr("activity").iter().map(|x| Activity { t: n(x, "t") as u64, project: s(x, "project"), source: s(x, "source"), title: s(x, "title"), who: s(x, "who"), link: s(x, "link") }).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_slugs() {
        assert_eq!(github_slug("git@github.com:JetSetVideo/Zorganic.git").as_deref(), Some("JetSetVideo/Zorganic"));
        assert_eq!(github_slug("https://github.com/JetSetVideo/Strades-backend").as_deref(), Some("JetSetVideo/Strades-backend"));
        assert_eq!(github_slug("https://x-access-token@github.com/a/b.git/").as_deref(), Some("a/b"));
        assert_eq!(github_slug("https://gitlab.com/a/b"), None);
        assert_eq!(github_slug(""), None);
    }

    #[test]
    fn git_log_lines() {
        let a = parse_git_log("1700000000\tMax\tFix the globe\n bad line\n1700000100\tBot\t", "/p");
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].t, a[0].who.as_str(), a[0].title.as_str()), (1_700_000_000, "Max", "Fix the globe"));
    }

    #[test]
    fn github_and_notion_payloads() {
        let repos = json::parse(r#"[{"name":"Zorganic","full_name":"JetSetVideo/Zorganic","pushed_at":"2026-12-01T10:00:00Z","html_url":"https://github.com/JetSetVideo/Zorganic","default_branch":"main","description":"spatial"}]"#).unwrap();
        let p = parse_github_repos(&repos);
        assert_eq!(p[0].github, "JetSetVideo/Zorganic");
        assert!(p[0].last > 0);
        let evs = json::parse(r#"[{"type":"PushEvent","created_at":"2026-12-01T10:00:00Z","repo":{"name":"JetSetVideo/Zorganic"},"actor":{"login":"JetSetVideo"},"payload":{"commits":[{"message":"Add missions\n\nbody"}]}}]"#).unwrap();
        let a = parse_github_events(&evs);
        assert_eq!(a[0].title, "pushed: Add missions");
        let notion = json::parse(r#"{"results":[{"object":"page","last_edited_time":"2026-12-02T08:00:00.000Z","url":"https://notion.so/x","properties":{"Name":{"type":"title","title":[{"plain_text":"Roadmap"}]}}}]}"#).unwrap();
        assert_eq!(parse_notion(&notion)[0].title, "edited Roadmap");
    }

    #[test]
    fn finds_repos_and_cloud_changes() {
        let root = std::env::temp_dir().join(format!("zorg-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/.git")).unwrap();
        std::fs::create_dir_all(root.join("b/c/.git")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x/.git")).unwrap();
        std::fs::create_dir_all(root.join("Docs/Plans")).unwrap();
        std::fs::write(root.join("Docs/Plans/plan.md"), "x").unwrap();
        let mut out = Vec::new();
        let mut budget = 100;
        find_repos(&root, 3, &mut out, &mut budget);
        out.sort();
        assert_eq!(out, vec![root.join("a"), root.join("b/c")]);
        let (ps, acts) = scan_cloud("onedrive", "OneDrive", &root, 0, 1000);
        assert!(ps.iter().any(|p| p.name == "Docs"));
        assert!(acts.iter().any(|a| a.title.contains("Docs")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn scan_roundtrips_through_json() {
        let s = Scan { at: 5, ms: 1, projects: vec![Project { key: "k".into(), name: "n".into(), path: "/p".into(), origin: "local".into(), github: "a/b".into(), url: "u".into(), branch: "main".into(), last: 9, events_30d: 3, note: String::new() }], activity: vec![Activity { t: 1, project: "k".into(), source: "git".into(), title: "t".into(), who: "w".into(), link: String::new() }], status: vec![] };
        let back = Scan::from_json(&s.to_json());
        assert_eq!(back.projects, s.projects);
        assert_eq!(back.activity, s.activity);
    }
}
