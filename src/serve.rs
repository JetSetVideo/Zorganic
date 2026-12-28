//! The Zorganic core server — one process, one state, every view.
//!
//! The unified app (`zorganic`) runs this on a background thread and shows it
//! in its own native window; `zorganic --serve` runs the very same server for
//! an ordinary browser. It owns the native `App` (file index, Team workspace,
//! orders, AI config, the software renderer that draws the spatial views),
//! the organisation graph, the swarm mesh, pipeline runs, dev-server
//! processes and the preview proxy, and exposes them as JSON.
//!
//! Security model (primitives tested in `http.rs` / `proxy.rs`):
//! * loopback only; `Host` must be a loopback name on our port (DNS rebinding);
//! * every `/api/*` call carries the per-run token embedded in the page (CSRF);
//! * strict CSP; the project preview lives on a separate origin and can only
//!   `postMessage` the Studio;
//! * files are readable by index id (text ≤ 512 KB), never by caller path;
//! * writes go to the data directory (graph, mesh log, run history, prompt
//!   bundles). Project folders are only touched by commands the user starts
//!   (pipelines, dev servers), each gated on the graph's rights.

use crate::agents::{R, X};
use crate::ai;
use crate::app::App;
#[cfg(target_os = "macos")]
use crate::app::{Effect, Key, Mods};
use crate::config::{Paths, unix_now};
use crate::flow::{self, Msg, RunContext, RunState};
use crate::fsindex::{self, Category, ROOT, Tree};
use crate::graph::{self, Edge, Entity, Graph, Kind, Prov, Rel, SeedInputs};
use crate::{learn, schedule};
use crate::http::{self, Parse, Request, Response};
use crate::json::{self, Json};
use crate::mesh::{self, Event, Mesh, PERSONAS};
#[cfg(target_os = "macos")]
use crate::platform::macos::gfx::Gfx;
use crate::procs::{self, Procs};
use crate::query::{self, Query};
use crate::sysinfo::SystemSpecs;
use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 7171;

mod ext;
mod fleet;
mod home;
use ext::{run_rec, run_rec_from, run_rec_json};
const INDEX_HTML: &str = include_str!("../web/index.html");
const ASSETS: [(&str, &str, &str); 51] = [
    ("/docs.css", "text/css; charset=utf-8", include_str!("../web/docs.css")),
    ("/telemetry.css", "text/css; charset=utf-8", include_str!("../web/telemetry.css")),
    ("/files.css", "text/css; charset=utf-8", include_str!("../web/files.css")),
    ("/projects.css", "text/css; charset=utf-8", include_str!("../web/projects.css")),
    ("/motion.css", "text/css; charset=utf-8", include_str!("../web/motion.css")),
    ("/projects.js", "text/javascript; charset=utf-8", include_str!("../web/projects.js")),
    ("/app.css", "text/css; charset=utf-8", include_str!("../web/app.css")),
    ("/plan.css", "text/css; charset=utf-8", include_str!("../web/plan.css")),
    ("/plan.js", "text/javascript; charset=utf-8", include_str!("../web/plan.js")),
    ("/calendar.css", "text/css; charset=utf-8", include_str!("../web/calendar.css")),
    ("/studio.css", "text/css; charset=utf-8", include_str!("../web/studio.css")),
    ("/nav.css", "text/css; charset=utf-8", include_str!("../web/nav.css")),
    ("/settings.css", "text/css; charset=utf-8", include_str!("../web/settings.css")),
    ("/panzoom.js", "text/javascript; charset=utf-8", include_str!("../web/panzoom.js")),
    ("/scene.js", "text/javascript; charset=utf-8", include_str!("../web/scene.js")),
    ("/chips.js", "text/javascript; charset=utf-8", include_str!("../web/chips.js")),
    ("/calendar.js", "text/javascript; charset=utf-8", include_str!("../web/calendar.js")),
    ("/modelpicker.js", "text/javascript; charset=utf-8", include_str!("../web/modelpicker.js")),
    ("/settings.js", "text/javascript; charset=utf-8", include_str!("../web/settings.js")),
    ("/core.js", "text/javascript; charset=utf-8", include_str!("../web/core.js")),
    ("/control.js", "text/javascript; charset=utf-8", include_str!("../web/control.js")),
    ("/swarm.js", "text/javascript; charset=utf-8", include_str!("../web/swarm.js")),
    ("/graph.js", "text/javascript; charset=utf-8", include_str!("../web/graph.js")),
    ("/swarm.css", "text/css; charset=utf-8", include_str!("../web/swarm.css")),
    ("/graph.css", "text/css; charset=utf-8", include_str!("../web/graph.css")),
    ("/studio.js", "text/javascript; charset=utf-8", include_str!("../web/studio.js")),
    ("/views.js", "text/javascript; charset=utf-8", include_str!("../web/views.js")),
    ("/playbooks.js", "text/javascript; charset=utf-8", include_str!("../web/playbooks.js")),
    ("/playbooks.css", "text/css; charset=utf-8", include_str!("../web/playbooks.css")),
    ("/boot.js", "text/javascript; charset=utf-8", include_str!("../web/boot.js")),
    ("/hub.js", "text/javascript; charset=utf-8", include_str!("../web/hub.js")),
    ("/hub.css", "text/css; charset=utf-8", include_str!("../web/hub.css")),
    ("/profile.js", "text/javascript; charset=utf-8", include_str!("../web/profile.js")),
    ("/profile.css", "text/css; charset=utf-8", include_str!("../web/profile.css")),
    ("/aim.js", "text/javascript; charset=utf-8", include_str!("../web/aim.js")),
    ("/aim.css", "text/css; charset=utf-8", include_str!("../web/aim.css")),
    ("/panels.js", "text/javascript; charset=utf-8", include_str!("../web/panels.js")),
    ("/terminal.js", "text/javascript; charset=utf-8", include_str!("../web/terminal.js")),
    ("/terminal.css", "text/css; charset=utf-8", include_str!("../web/terminal.css")),
    ("/home.js", "text/javascript; charset=utf-8", include_str!("../web/home.js")),
    ("/dispatch.js", "text/javascript; charset=utf-8", include_str!("../web/dispatch.js")),
    ("/dispatch.css", "text/css; charset=utf-8", include_str!("../web/dispatch.css")),
    ("/schemes.css", "text/css; charset=utf-8", include_str!("../web/schemes.css")),
    ("/game.js", "text/javascript; charset=utf-8", include_str!("../web/game.js")),
    ("/game.css", "text/css; charset=utf-8", include_str!("../web/game.css")),
    ("/clock.css", "text/css; charset=utf-8", include_str!("../web/clock.css")),
    ("/routines.js", "text/javascript; charset=utf-8", include_str!("../web/routines.js")),
    ("/home.css", "text/css; charset=utf-8", include_str!("../web/home.css")),
    ("/fleet.js", "text/javascript; charset=utf-8", include_str!("../web/fleet.js")),
    ("/fleet.css", "text/css; charset=utf-8", include_str!("../web/fleet.css")),
    ("/panels.css", "text/css; charset=utf-8", include_str!("../web/panels.css")),
];
const FAVICON: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><rect width='32' height='32' rx='7' fill='#0B0F19'/><path d='M9 9h14L9 23h14' stroke='#06B6D4' stroke-width='3.2' fill='none' stroke-linecap='round' stroke-linejoin='round'/></svg>";
const TELEMETRY_CAP: usize = 2000;
const MAX_FILE: u64 = 512 * 1024;
const CHILDREN_TOP: usize = 48;
const RING2_TOP: usize = 16;

/// Root-declared state (top-to-bottom architecture): palette and budgets
/// live here and flow down to every view via `/api/state`.
pub const PALETTE: [(&str, &str); 5] = [("primary", "#0B0F19"), ("secondary", "#F1F5F9"), ("cyan", "#06B6D4"), ("amber", "#F59E0B"), ("emerald", "#10B981")];
pub const TOKEN_BUDGET_DAILY: u64 = 2_000_000;
pub const TOKEN_BUDGET_MONTHLY: u64 = 40_000_000;
pub const CLICK_BUDGET: u8 = 3;

/// Window capture provided by the native shell (unified app only):
/// returns ARGB pixels of the whole window including its title bar.
pub type Snapper = fn() -> Option<(Vec<u32>, usize, usize)>;
pub static SNAPPER: OnceLock<Snapper> = OnceLock::new();

pub struct ServeOptions {
    pub port: u16,
    pub open: bool,
    pub root: Option<(String, PathBuf, Category)>,
    pub paths: Paths,
    pub persist: bool,
    pub native: bool,
}

/// Where the targets of a prompt live in the source.
#[derive(Clone, Default)]
struct Located {
    places: Vec<Vec<crate::prompt::Place>>,
    sources: Vec<ai::Snippet>,
    terms: Vec<String>,
}

struct AiJob {
    dir: PathBuf,
    agent: String,
    model: String,
    prompt_chars: usize,
    image_bytes: usize,
    ms: u64,
    result: Result<String, String>,
}

pub struct Server {
    app: App,
    #[cfg(target_os = "macos")]
    scenes: HashMap<String, Gfx>,
    token: String,
    port: u16,
    preview_port: u16,
    upstream: Arc<AtomicU16>,
    preview_project: Option<String>,
    /// Same as `preview_project`, shared with running pipelines.
    preview_for: Arc<Mutex<Option<String>>>,
    native: bool,
    persist: bool,
    mesh: Mesh,
    telemetry: VecDeque<Json>,
    telemetry_total: u64,
    started: Instant,
    index_settled: bool,
    key_present: bool,
    graph: Graph,
    user: String,
    runs: Vec<RunState>,
    run_ctl: HashMap<u64, (Arc<Mutex<Option<i32>>>, Arc<AtomicBool>)>,
    history: Vec<(String, Vec<(String, f64)>)>,
    /// Finished runs with their steps (calendar past), newest last.
    past: Vec<schedule::RunRec>,
    plans: Vec<schedule::Plan>,
    feedback: Vec<learn::Feedback>,
    /// AI calls made by Zorganic (usage.jsonl).
    usage: Vec<Json>,
    next_run: u64,
    flow_tx: Sender<Msg>,
    flow_rx: Receiver<Msg>,
    detect_rx: Option<Receiver<Vec<(String, String, String)>>>,
    ai_tx: Sender<AiJob>,
    ai_rx: Receiver<AiJob>,
    procs: Procs,
    projects_dir: Option<PathBuf>,
    /// Goals, the relay and the agents it runs.
    crew: fleet::Crew,
    /// Last source search of the prompt composer (it repaints while typing).
    located: Option<(u64, Instant, Located)>,
}

/// Presence only: `find-generic-password` without `-w` never returns the
/// secret, so the key never enters this process.
fn keychain_has(account: &str) -> bool {
    std::process::Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", ai::KEYCHAIN_SERVICE, "-a", account])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// ───────────────────────────── detection ─────────────────────────────

const SOFTWARE: [(&str, &str); 15] = [
    ("deno", "--version"),
    ("cargo", "--version"),
    ("rustc", "--version"),
    ("node", "--version"),
    ("git", "--version"),
    ("docker", "--version"),
    ("python3", "--version"),
    ("uv", "--version"),
    ("ffmpeg", "-version"),
    ("gh", "--version"),
    ("claude", "--version"),
    ("codex", "--version"),
    ("hermes", "--version"),
    ("redis-server", "--version"),
    ("blender", "--version"),
];

fn which(bin: &str) -> Option<PathBuf> {
    flow::child_path().split(':').map(|d| Path::new(d).join(bin)).find(|p| p.is_file())
}

/// First line of `<bin> <flag>`, or "" after a 3 s deadline.
fn version_of(path: &Path, flag: &str) -> String {
    let child = std::process::Command::new(path)
        .arg(flag)
        .env("PATH", flow::child_path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let Ok(mut child) = child else { return String::new() };
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() < Duration::from_secs(3) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let mut s = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut s);
    }
    if s.trim().is_empty() {
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut s);
        }
    }
    s.lines().next().unwrap_or("").trim().chars().take(70).collect()
}

/// Installed tools with versions (parallel, ~3 s worst case).
pub fn detect_software() -> Vec<(String, String, String)> {
    let handles: Vec<_> = SOFTWARE
        .iter()
        .filter_map(|(bin, flag)| which(bin).map(|p| (bin.to_string(), flag.to_string(), p)))
        .map(|(bin, flag, p)| std::thread::spawn(move || (bin, version_of(&p, &flag), p.to_string_lossy().into_owned())))
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok()).collect()
}

fn strip_jsonc(s: &str) -> String {
    s.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect::<Vec<_>>().join("\n")
}

fn keys_of(j: Option<&Json>) -> Vec<String> {
    match j {
        Some(Json::Obj(kv)) => kv.iter().map(|(k, _)| k.clone()).collect(),
        _ => Vec::new(),
    }
}

/// Projects directly under `dir`: Deno (deno.json[c]), Cargo, npm.
pub fn detect_projects(dir: &Path) -> Vec<(String, String, String, Vec<String>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for d in dirs {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        let read = |f: &str| std::fs::read_to_string(d.join(f)).ok();
        let found = if let Some(t) = read("deno.json").or_else(|| read("deno.jsonc")) {
            Some(("deno", keys_of(json::parse(&strip_jsonc(&t)).ok().as_ref().and_then(|j| j.get("tasks")))))
        } else if d.join("Cargo.toml").is_file() {
            Some(("cargo", Vec::new()))
        } else {
            read("package.json").map(|t| ("npm", keys_of(json::parse(&t).ok().as_ref().and_then(|j| j.get("scripts")))))
        };
        if let Some((kind, tasks)) = found {
            out.push((name, d.to_string_lossy().into_owned(), kind.to_string(), tasks));
        }
    }
    out
}

fn full_name() -> String {
    std::process::Command::new("/usr/bin/id").arg("-F").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn seed_inputs(app: &App, software: Vec<(String, String, String)>, projects_dir: Option<&Path>) -> SeedInputs {
    let login = std::env::var("USER").unwrap_or_else(|_| "owner".into());
    let ws = &app.ws;
    SeedInputs {
        full_name: full_name(),
        login,
        host_name: app.specs.model.clone(),
        host_rows: app.specs.rows().into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        storages: app.tree.storages().iter().map(|(id, p)| (app.tree.node(*id).name.to_string(), p.to_string_lossy().into_owned())).collect(),
        software,
        projects: projects_dir.map(detect_projects).unwrap_or_default(),
        personas: PERSONAS.iter().map(|p| (p.id.trim_start_matches("agent:").to_string(), p.name.to_string(), p.focus.to_string(), p.discipline.to_string())).collect(),
        workspace_agents: ws
            .ordered()
            .into_iter()
            .filter_map(|id| ws.agent(id))
            .map(|a| (a.name.clone(), ws.effective_rights(a.id), a.parent.and_then(|p| ws.agent(p)).map(|p| p.name.clone())))
            .collect(),
    }
}

// ───────────────────────────── lifecycle ─────────────────────────────

unsafe extern "C" {
    fn flock(fd: i32, op: i32) -> i32;
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

extern "C" fn on_terminate(sig: i32) {
    procs::kill_all();
    std::process::exit(128 + sig);
}

/// Ctrl-C / SIGTERM also stop the dev servers this core started.
pub fn install_signal_handlers() {
    unsafe {
        signal(2, on_terminate); // SIGINT (Ctrl-C)
        signal(15, on_terminate); // SIGTERM
    }
}
static CORE_LOCK: OnceLock<std::fs::File> = OnceLock::new();

/// One core per data directory (two would race on graph.json and the
/// mesh log). `Ok(None)`: this process now owns it. `Ok(Some(url))`:
/// another live core serves it at `url`.
pub fn claim_core(paths: &Paths) -> Result<Option<String>, String> {
    use std::os::fd::AsRawFd;
    std::fs::create_dir_all(&paths.root).map_err(|e| format!("data dir: {e}"))?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(paths.root.join("core.lock")).map_err(|e| format!("core.lock: {e}"))?;
    if unsafe { flock(f.as_raw_fd(), 2 | 4) } != 0 {
        let url = std::fs::read_to_string(paths.root.join("core.url")).unwrap_or_default();
        return if url.starts_with("http://127.0.0.1:") { Ok(Some(url.trim().to_string())) } else { Err("another Zorganic core is starting; try again in a few seconds".into()) };
    }
    let _ = CORE_LOCK.set(f);
    Ok(None)
}

/// Bind, build the server, and serve forever on the CURRENT thread.
pub fn run(opts: ServeOptions) -> Result<(), String> {
    if opts.persist {
        if let Some(url) = claim_core(&opts.paths)? {
            return Err(format!("Zorganic is already running at {url} (one core per data folder; open that URL or the app window)"));
        }
    }
    let open = opts.open;
    install_signal_handlers();
    let (mut srv, listener) = build(opts)?;
    let url = format!("http://127.0.0.1:{}/", srv.port);
    println!("Zorganic → {url}  (loopback only; preview proxy :{}; Ctrl-C to stop)", srv.preview_port);
    let _ = std::io::stdout().flush();
    if open {
        crate::osshell::open_url(&url);
    }
    serve_forever(&mut srv, listener);
    Ok(())
}

/// Start the server on a background thread (unified app). Returns the URL.
pub fn start_background(opts: ServeOptions) -> Result<String, String> {
    if opts.persist {
        if let Some(url) = claim_core(&opts.paths)? {
            return Ok(url); // the window attaches to the core that already runs
        }
    }
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("zorganic-core".into())
        .spawn(move || match build(opts) {
            Ok((mut srv, l)) => {
                let _ = tx.send(Ok(format!("http://127.0.0.1:{}/", srv.port)));
                serve_forever(&mut srv, l);
            }
            Err(e) => {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(30)).map_err(|_| "core server did not start in 30 s".to_string())?
}

fn bind(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", port)).or_else(|_| TcpListener::bind(("127.0.0.1", 0))).map_err(|e| format!("bind 127.0.0.1:{port}: {e}"))
}

fn build(opts: ServeOptions) -> Result<(Server, TcpListener), String> {
    let data_root = opts.paths.root.clone();
    let specs = SystemSpecs::probe();
    let roots = opts.root.clone().map_or_else(fsindex::discover_storages, |r| vec![r]);
    if opts.persist {
        let _ = std::fs::create_dir_all(&opts.paths.root);
    }
    let app = App::with_roots(opts.paths, specs, opts.persist, roots).map_err(|e| format!("startup: {e}"))?;
    let listener = bind(opts.port)?;
    if opts.persist {
        crate::hub::init(&data_root);
        crate::playbooks::init(&data_root);
        crate::term::init(&data_root);
        crate::game::start(&data_root);
        // Warm the GitHub ownership check now, so projects that are not mine
        // start locked (role readonly) instead of green until Projects is opened.
        let _ = crate::projmeta::status(&data_root, false);
    }
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let token = crate::crypto::hex(&crate::crypto::random_bytes::<16>().map_err(|e| format!("token: {e}"))?);
    let upstream = Arc::new(AtomicU16::new(0));
    let preview_port = crate::proxy::spawn(port.wrapping_add(1), upstream.clone(), port).or_else(|_| crate::proxy::spawn(0, upstream.clone(), port))?;
    let projects_dir = match &opts.root {
        Some((_, p, _)) => p.parent().map(Path::to_path_buf),
        None => std::env::var("HOME").ok().map(|h| PathBuf::from(h).join("Desktop")),
    };
    if opts.persist {
        let _ = crate::config::atomic_write(&data_root.join("core.url"), format!("http://127.0.0.1:{port}/").as_bytes());
    }
    let mut srv = Server::new(app, token, port, preview_port, upstream, opts.persist, opts.native, projects_dir);
    // Software probing takes a few seconds: do it off the request loop.
    let (dtx, drx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = dtx.send(detect_software());
    });
    srv.detect_rx = Some(drx);
    Ok((srv, listener))
}

fn serve_forever(srv: &mut Server, listener: TcpListener) {
    loop {
        match listener.accept() {
            Ok((stream, _)) => srv.serve_conn(stream),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if srv.pump() == 0 {
                    std::thread::sleep(Duration::from_millis(if srv.indexing() { 2 } else { 12 }));
                }
            }
            Err(e) => eprintln!("zorganic: accept: {e}"),
        }
    }
}


/// Max nodes visited when summarising one folder for the Files colours.
const MIX_BUDGET: usize = 4000;

/// Language label for a code file extension ("" when unknown).
fn lang_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "rs" => "Rust", "ts" | "tsx" => "TypeScript", "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python", "go" => "Go", "swift" => "Swift", "c" | "h" | "cpp" | "cc" | "hpp" => "C/C++",
        "java" | "kt" => "JVM", "rb" => "Ruby", "sh" | "bash" | "zsh" => "Shell",
        "html" | "css" | "scss" | "vue" | "svelte" => "Web", "cs" => "C#", "php" => "PHP", "lua" => "Lua",
        _ => "",
    }
}

/// Dominant content of a folder by bytes: (kind, code language, newest mtime).
/// kind is a Category name, or "mixed" when no kind holds half the bytes.
fn folder_mix(t: &Tree, id: u32, budget: usize) -> (&'static str, &'static str, u64) {
    let mut bytes = [0u64; Category::ALL.len()];
    let mut langs: Vec<(&'static str, u64)> = Vec::new();
    let (mut stack, mut seen, mut newest) = (vec![id], 0usize, t.node(id).mtime);
    while let Some(n) = stack.pop() {
        seen += 1;
        if seen > budget { break; }
        let nd = t.node(n);
        newest = newest.max(nd.mtime);
        if nd.is_dir { stack.extend(nd.children.iter().copied()); continue; }
        if let Some(i) = Category::ALL.iter().position(|c| *c == nd.cat) { bytes[i] += nd.size; }
        let l = lang_of(&nd.name);
        if !l.is_empty() {
            match langs.iter_mut().find(|x| x.0 == l) { Some(x) => x.1 += nd.size.max(1), None => langs.push((l, nd.size.max(1))) }
        }
    }
    let total: u64 = bytes.iter().sum();
    let (bi, bb) = bytes.iter().enumerate().max_by_key(|x| *x.1).map(|(i, b)| (i, *b)).unwrap_or((0, 0));
    let kind = if total == 0 { "folder" } else if bb * 2 < total { "mixed" } else { Category::ALL[bi].name() };
    let lang = langs.iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or("");
    (kind, lang, newest)
}

impl Server {
    #[allow(clippy::too_many_arguments)]
    fn new(app: App, token: String, port: u16, preview_port: u16, upstream: Arc<AtomicU16>, persist: bool, native: bool, projects_dir: Option<PathBuf>) -> Server {
        let root = app.paths.root.clone();
        let mesh = if persist { Mesh::with_log(&root.join("mesh.jsonl")) } else { Mesh::default() };
        let fresh = graph::seed(&seed_inputs(&app, Vec::new(), projects_dir.as_deref()));
        let graph = match persist.then(|| Graph::load(&root.join("graph.json"))).flatten() {
            Some(mut g) => {
                graph::reconcile(&mut g, &fresh);
                g
            }
            None => fresh,
        };
        let user = graph.by_kind(Kind::User).find(|u| u.prop("role").and_then(Json::as_str) == Some("owner")).map_or_else(|| "user:owner".into(), |u| u.id.clone());
        let history = if persist { load_history(&root.join("runs.jsonl")) } else { Vec::new() };
        let next_run = history.len() as u64 + 1;
        let jsonl = |f: &str| -> Vec<Json> {
            if !persist {
                return Vec::new();
            }
            std::fs::read_to_string(root.join(f)).unwrap_or_default().lines().filter_map(|l| json::parse(l).ok()).collect()
        };
        let past: Vec<schedule::RunRec> = jsonl("runs.jsonl").iter().filter_map(|j| j.get("run").and_then(run_rec_from)).collect();
        let plans = schedule::fold_plans(&jsonl("plans.jsonl"));
        let feedback: Vec<learn::Feedback> = jsonl("learn.jsonl").iter().filter_map(learn::Feedback::from_json).collect();
        let usage = jsonl("usage.jsonl");
        let (flow_tx, flow_rx) = mpsc::channel();
        let (ai_tx, ai_rx) = mpsc::channel();
        let mut s = Server {
            app,
            #[cfg(target_os = "macos")]
            scenes: HashMap::new(),
            token,
            port,
            preview_port,
            upstream,
            preview_project: None,
            preview_for: Arc::new(Mutex::new(None)),
            native,
            persist,
            mesh,
            telemetry: VecDeque::new(),
            telemetry_total: 0,
            started: Instant::now(),
            index_settled: false,
            key_present: false,
            graph,
            user,
            runs: Vec::new(),
            run_ctl: HashMap::new(),
            history,
            past,
            plans,
            feedback,
            usage,
            next_run,
            flow_tx,
            flow_rx,
            detect_rx: None,
            ai_tx,
            ai_rx,
            procs: Procs::default(),
            projects_dir,
            crew: fleet::Crew::load(&root, persist),
            located: None,
        };
        s.key_present = s.app.cfg.ai.provider != ai::Provider::Off && keychain_has(s.app.cfg.ai.provider.id());
        s.save_graph();
        let (np, ne) = (s.graph.entities.len(), s.graph.edges.len());
        s.emit(
            Event::sys("zorganic", "agent:network", &format!("127.0.0.1:{port}"), &format!("core online: {np} entities, {ne} relations"), &format!("loopback HTTP + preview proxy :{preview_port}"), "every view reads one state", "ok")
                .payload(Json::obj(vec![("entities", Json::Num(np as f64)), ("relations", Json::Num(ne as f64))])),
        );
        s
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    fn indexing(&self) -> bool {
        self.app.indexer.as_ref().is_some_and(fsindex::Indexer::busy)
    }

    fn emit(&mut self, e: Event) -> u64 {
        self.mesh.push(e)
    }

    fn save_graph(&self) {
        if self.persist {
            let _ = self.graph.save(&self.app.paths.root.join("graph.json"));
        }
    }

    /// Advance background work; returns how much happened.
    pub fn pump(&mut self) -> usize {
        let mut n = 0;
        let now = self.started.elapsed().as_secs_f64();
        self.app.tick(now);
        if !self.index_settled && !self.indexing() {
            self.index_settled = true;
            let ms = self.started.elapsed().as_millis() as f64;
            let items = self.app.tree.len() as f64;
            self.emit(
                Event::sys("zorganic", "agent:optimization", "file index", &format!("file index settled: {} items", items as u64), "parallel read_dir worker pool", "the explorer and search need a complete index", "ok")
                    .payload(Json::obj(vec![("items", Json::Num(items)), ("ms", Json::Num(ms))])),
            );
        }
        if let Some(rx) = &self.detect_rx {
            if let Ok(sw) = rx.try_recv() {
                self.detect_rx = None;
                let count = sw.len();
                let fresh = graph::seed(&seed_inputs(&self.app, sw, self.projects_dir.as_deref()));
                graph::reconcile(&mut self.graph, &fresh);
                self.save_graph();
                self.emit(Event::sys("zorganic", "agent:network", if cfg!(target_os = "macos") { "this Mac" } else { "this PC" }, &format!("detected {count} installed tools"), "which + --version", "the graph binds software to the machine it runs on", "ok"));
                n += 1;
            }
        }
        while let Ok(m) = self.flow_rx.try_recv() {
            n += 1;
            self.on_flow(m);
        }
        while let Ok(job) = self.ai_rx.try_recv() {
            n += 1;
            self.on_ai(job);
        }
        n += self.fleet_tick();
        for (id, code) in self.procs.poll() {
            let (project, task) = self.procs.get(id).map(|p| (p.project.clone(), p.task.clone())).unwrap_or_default();
            if let Some(repo) = project.strip_prefix("clone:") {
                crate::sources::cached(&self.app.paths.root, true);
                let user = self.user.clone();
                let (what, st) = if code == 0 { (format!("cloned {repo}"), "ok") } else { (format!("could not clone {repo}"), "error") };
                self.emit(Event::sys("agent:network", &user, "GitHub", &what, &task, "work on it from this computer", st));
                continue;
            }
            let place = self.graph.name_of(&project).to_string();
            let user = self.user.clone();
            self.emit(Event::sys("agent:network", &user, &place, &format!("dev server `{task}` exited with code {code}"), "process group", "a stopped server means the preview is gone", if code == 0 || code == -1 { "info" } else { "warn" }));
        }
        n
    }

    fn on_flow(&mut self, m: Msg) {
        match m {
            Msg::Event(e) => {
                self.emit(e);
            }
            Msg::StepStart { run, step, at } => {
                if let Some(r) = self.runs.iter_mut().find(|r| r.id == run) {
                    r.status = "running".into();
                    r.current = Some(step);
                    if let Some(s) = r.steps.get_mut(step) {
                        s.status = "running".into();
                        s.started = at;
                    }
                    let (persona, project, title) = (r.steps[step].def.persona, r.project_name.clone(), r.steps[step].def.title.clone());
                    if let Some(a) = self.graph.get_mut(persona) {
                        a.status = format!("working: {title} · {project}");
                    }
                }
            }
            Msg::Line { run, step, line } => {
                if let Some(s) = self.runs.iter_mut().find(|r| r.id == run).and_then(|r| r.steps.get_mut(step)) {
                    if s.tail.len() >= 400 {
                        s.tail.remove(0);
                    }
                    s.tail.push(line);
                }
            }
            Msg::StepDone { run, step, outcome, ms } => {
                if let Some(r) = self.runs.iter_mut().find(|r| r.id == run) {
                    if let Some(s) = r.steps.get_mut(step) {
                        s.status = outcome.status;
                        s.headline = outcome.headline;
                        s.metrics = outcome.metrics;
                        s.ms = ms;
                    }
                    let persona = r.steps[step].def.persona;
                    if let Some(a) = self.graph.get_mut(persona) {
                        a.status = "idle".into();
                    }
                }
            }
            Msg::RunDone { run, status } => {
                let mut record = None;
                if let Some(r) = self.runs.iter_mut().find(|r| r.id == run) {
                    r.status = status;
                    r.finished = unix_now();
                    r.current = None;
                    record = Some((r.project.clone(), r.metrics(), r.id, r.status.clone()));
                    self.past.push(run_rec(r));
                    if self.past.len() > 400 {
                        self.past.remove(0);
                    }
                    if let Some(p) = self.graph.get_mut(&r.project) {
                        p.status = format!("last run {}", r.status);
                    }
                }
                self.run_ctl.remove(&run);
                if let Some((project, metrics, id, status)) = record {
                    if self.persist {
                        let line = mesh::compact(&Json::obj(vec![
                            ("id", Json::Num(id as f64)),
                            ("project", Json::str(&project)),
                            ("status", Json::str(&status)),
                            ("finished", Json::Num(unix_now() as f64)),
                            ("metrics", Json::Obj(metrics.iter().map(|(k, v)| (k.clone(), Json::Num(*v))).collect())),
                            ("run", self.past.last().map_or(Json::Null, run_rec_json)),
                        ]));
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.app.paths.root.join("runs.jsonl")) {
                            let _ = writeln!(f, "{line}");
                        }
                    }
                    self.history.push((project, metrics));
                }
            }
        }
    }

    fn on_ai(&mut self, job: AiJob) {
        let place = job.dir.to_string_lossy().into_owned();
        let user = self.user.clone();
        let how = format!("{} · {}", self.app.cfg.ai.provider.name(), job.model);
        let tokens = self.record_usage(&job);
        let from = if job.agent.is_empty() { "agent:ai".to_string() } else { job.agent.clone() };
        match &job.result {
            Ok(answer) => {
                let name = if job.agent.is_empty() { "answer.md".to_string() } else { format!("answer-{}.md", graph::slugify(&job.agent)) };
                let _ = std::fs::write(job.dir.join(&name), answer);
                let first: String = answer.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect();
                self.emit(
                    Event::sys(&from, &user, &place, &first, &how, &format!("answer to the visual prompt (full text in {name})"), "ok")
                        .payload(Json::obj(vec![("chars", Json::Num(answer.len() as f64)), ("tokens", Json::Num(tokens)), ("ms", Json::Num(job.ms as f64)), ("estimated", Json::Bool(true))])),
                );
            }
            Err(e) => {
                self.emit(Event::sys(&from, &user, &place, &format!("AI request failed: {}", e.chars().take(200).collect::<String>()), &how, "the provider refused or was unreachable", "error"));
            }
        }
    }

    fn serve_conn(&mut self, mut stream: TcpStream) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = Vec::with_capacity(4096);
        let mut chunk = vec![0u8; 64 * 1024];
        let resp = loop {
            match http::parse_request(&buf) {
                Parse::Done(req, _) => break self.handle(&req),
                Parse::Bad(msg) => break Response::error(if msg.contains("large") { 413 } else { 400 }, msg),
                Parse::Incomplete => match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                },
            }
        };
        let _ = stream.write_all(&resp.to_bytes());
        let _ = stream.flush();
    }

    fn csp(&self) -> String {
        http::CSP.replace("frame-ancestors 'none'", &format!("frame-src http://127.0.0.1:{p} http://localhost:{p}; frame-ancestors 'none'", p = self.preview_port))
    }

    /// Route one request. Public so tests can drive it without sockets.
    pub fn handle(&mut self, req: &Request) -> Response {
        let mut r = self.route(req);
        r.csp = Some(self.csp());
        r
    }

    fn route(&mut self, req: &Request) -> Response {
        // The ICS feed is reached through a user-chosen tunnel (foreign Host
        // header); its 256-bit path secret is the guard. Bind stays 127.0.0.1.
        if req.method == "GET" && req.path.starts_with("/cal/") {
            return self.cal_feed(req);
        }
        if !http::host_allowed(req.header("host"), self.port) {
            return Response::error(403, "host not allowed");
        }
        // <img> cannot send headers: swarm screenshots accept the token as ?t=.
        let img_ok = req.path == "/api/pb/shot" && req.param("t").is_some_and(|t| http::token_eq(t, &self.token))
            // Peer delivery authenticates with the per-peer shared token inside hub.rs.
            || (req.method == "POST" && req.path == "/api/hub/peers/receive");
        if req.path.starts_with("/api/") && !img_ok && !req.header("x-zorganic-token").is_some_and(|t| http::token_eq(t, &self.token)) {
            return Response::error(403, "missing or bad token");
        }
        let body = || std::str::from_utf8(&req.body).ok().and_then(|t| json::parse(t).ok()).unwrap_or(Json::Null);
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/") | ("GET", "/index.html") => {
                // ZORGANIC_WEB_DIR=…/web serves the UI from disk (edit + reload, no rebuild)
                let disk = std::env::var_os("ZORGANIC_WEB_DIR").and_then(|d| std::fs::read_to_string(Path::new(&d).join("index.html")).ok());
                let html = disk.as_deref().unwrap_or(INDEX_HTML).replace("__ZORGANIC_TOKEN__", &self.token).replace("__ZORGANIC_PREVIEW__", &self.preview_port.to_string());
                Response::asset("text/html; charset=utf-8", &html)
            }
            ("GET", p) if ASSETS.iter().any(|a| a.0 == p) => {
                let a = ASSETS.iter().find(|a| a.0 == p).expect("checked");
                if let Some(text) = std::env::var_os("ZORGANIC_WEB_DIR").and_then(|d| std::fs::read_to_string(Path::new(&d).join(&p[1..])).ok()) {
                    return Response::bytes(a.1, text.into_bytes());
                }
                Response::asset(a.1, a.2)
            }
            ("GET", "/favicon.ico") | ("GET", "/favicon.svg") => Response::asset("image/svg+xml", FAVICON),
            (m, p) if p.starts_with("/api/pb/") => {
                let param = |k: &str| req.param(k).map(String::from);
                let url = format!("http://127.0.0.1:{}", self.port);
                let (code, ct, bytes) = crate::playbooks::route(m, p, &param, &body(), &url, Path::new(env!("CARGO_MANIFEST_DIR")));
                let mut r = Response::bytes(ct, bytes);
                r.status = code;
                r
            }
            (m, p) if p.starts_with("/api/pm/") => {
                let (code, text) = crate::projmeta::route(m, p, req.param("refresh").is_some(), &body(), &self.app.paths.root);
                let mut r = Response::json(text); r.status = code; r
            }
            (m, p) if p.starts_with("/api/term/") => {
                let param = |k: &str| req.param(k).map(String::from);
                let (code, text) = crate::term::route(m, p, &param, &body());
                let mut r = Response::json(text);
                r.status = code;
                r
            }
            ("GET", "/api/home") => self.home(),
            ("GET", "/api/game") => Response::json(crate::game::get(&self.app.paths.root, unix_now() as f64).to_pretty()),
            ("GET", "/api/sync") => Response::json(crate::sync::status(&self.app.paths.root).to_pretty()),
            ("POST", "/api/sync") => match crate::sync::set_config(&self.app.paths.root, &body()) { Ok(j) => Response::json(j.to_pretty()), Err(e) => Response::error(400, &e) },
            ("POST", "/api/game/agent") => match crate::game::agent_save(&self.app.paths.root, &body()) { Ok(j) => Response::json(j.to_pretty()), Err(e) => Response::error(400, &e) },
            ("GET", "/api/game/changes") => Response::json(crate::game::changes(&self.app.paths.root, req.param("path").unwrap_or(""), unix_now() as f64).to_pretty()),
            ("POST", "/api/game/routine/save") | ("POST", "/api/game/routine/toggle") | ("POST", "/api/game/routine/remove") | ("POST", "/api/game/routine/run") | ("POST", "/api/game/routine/restore") | ("POST", "/api/game/routine/here") => match crate::game::routine_req(&self.app.paths.root, req.path.rsplit('/').next().unwrap_or(""), &body(), unix_now() as f64) {
                Ok(j) => Response::json(j.to_pretty()),
                Err(e) => Response::error(400, &e),
            },
            ("GET", "/api/game/thumb") => Response::json(crate::game::thumb(req.param("path").unwrap_or("")).to_pretty()),
            ("POST", "/api/game/queue/add") | ("POST", "/api/game/queue/remove") | ("POST", "/api/game/queue/set") => match crate::game::queue_req(&self.app.paths.root, req.path.rsplit('/').next().unwrap_or(""), &body()) {
                Ok(j) => Response::json(j.to_pretty()),
                Err(e) => Response::error(400, &e),
            },
            ("POST", "/api/game/project") => match crate::game::set_project(&self.app.paths.root, &body()) {
                Ok(j) => Response::json(j.to_pretty()),
                Err(e) => Response::error(400, &e),
            },
            ("GET", "/api/fleet") => self.fleet_get(),
            ("GET", "/api/fleet/tree") => self.fleet_tree(req),
            ("GET", "/api/fleet/log") => self.fleet_log(req),
            ("GET", "/api/fleet/diff") => self.fleet_diff(req),
            ("POST", "/api/fleet/goal") => self.fleet_goal(&body()),
            ("POST", "/api/fleet/act") => self.fleet_act(&body()),
            ("POST", "/api/fleet/settings") => self.fleet_settings(&body()),
            ("POST", "/api/fleet/launch") => self.fleet_launch(&body()),
            ("POST", "/api/fleet/clone") => self.fleet_clone(&body()),
            ("GET", "/api/hub/next") => {
                let mut j = crate::hub::next_work(unix_now() as f64);
                let mut items = self.fleet_next();
                if let Some(Json::Arr(v)) = j.get("items") {
                    items.extend(v.iter().cloned());
                }
                if let Json::Obj(kv) = &mut j {
                    kv.retain(|(k, _)| k != "items" && k != "next");
                    kv.push(("next".into(), items.first().cloned().unwrap_or(Json::Null)));
                    kv.push(("items".into(), Json::Arr(items)));
                }
                Response::json(j.to_pretty())
            }
            (m, p) if p.starts_with("/api/hub/") => {
                let param = |k: &str| req.param(k).map(String::from);
                let (code, text) = crate::hub::route(m, p, &param, &body());
                if code == 200 { Response::json(text) } else { let mut r = Response::json(text); r.status = code; r }
            }
            ("GET", "/api/state") => Response::json(self.state().to_pretty()),
            ("GET", "/api/overview") => Response::json(self.overview().to_pretty()),
            ("GET", "/api/node") => self.node(req),
            ("GET", "/api/search") => self.search(req),
            ("GET", "/api/file") => self.file(req),
            ("GET", "/api/team") => Response::json(self.team().to_pretty()),
            ("GET", "/api/mesh") => self.mesh_get(req),
            ("POST", "/api/mesh") => self.mesh_post(&body()),
            ("GET", "/api/telemetry") => Response::json(self.telemetry_summary().to_pretty()),
            ("POST", "/api/telemetry") => self.telemetry_post(req),
            ("GET", "/api/graph") => Response::json(self.graph_json().to_pretty()),
            ("GET", "/api/graph/access") => self.graph_access(req),
            ("GET", "/api/graph/matrix") => Response::json(self.graph_matrix().to_pretty()),
            ("GET", "/api/graph/path") => self.graph_path(req),
            ("POST", "/api/graph/entity") => self.graph_entity(&body()),
            ("POST", "/api/graph/delete") => self.graph_delete(&body()),
            ("POST", "/api/graph/link") => self.graph_link(&body(), true),
            ("POST", "/api/graph/unlink") => self.graph_link(&body(), false),
            ("POST", "/api/user") => self.set_user(&body()),
            ("GET", "/api/projects") => Response::json(self.projects().to_pretty()),
            ("GET", "/api/runs") => Response::json(Json::Arr(self.runs.iter().rev().map(|r| r.to_json(false)).collect()).to_pretty()),
            ("GET", "/api/run") => self.run_get(req),
            ("POST", "/api/runs") => self.run_start(&body()),
            ("POST", "/api/runs/cancel") => self.run_cancel(&body()),
            ("GET", "/api/procs") => Response::json(Json::Arr(self.procs.list.iter().rev().map(|p| p.to_json(200)).collect()).to_pretty()),
            ("POST", "/api/procs") => self.proc_start(&body()),
            ("POST", "/api/procs/stop") => self.proc_stop(&body()),
            ("POST", "/api/preview") => self.preview_set(&body()),
            ("POST", "/api/snap") => self.snap(&body()),
            ("POST", "/api/prompt") => self.prompt(&body(), false),
            ("POST", "/api/prompt/preview") => self.prompt(&body(), true),
            ("POST", "/api/prompt/ask") => self.prompt_ask_many(&body()),
            ("GET", "/api/prompts") => Response::json(self.prompts_list().to_pretty()),
            ("GET", "/api/prompts/image") => self.prompt_image(req),
            ("POST", "/api/prompts/delete") => self.prompt_delete(&body()),
            ("POST", "/api/prompts/reveal") => self.prompt_reveal(&body()),
            ("POST", "/api/capture") => self.capture_save(&body()),
            ("GET", "/api/schedule") => self.schedule(req),
            ("POST", "/api/plan") => self.plan_post(&body()),
            ("POST", "/api/plan/delete") => self.plan_delete(&body()),
            ("POST", "/api/calendar/accent") => self.cal_accent_post(&body()),
            ("POST", "/api/calendar/feed") => self.cal_feed_regen(),
            ("POST", "/api/agent/model") => self.agent_model(&body()),
            ("GET", "/api/learn") => Response::json(self.learn_profile().to_pretty()),
            ("POST", "/api/learn") => self.learn_post(&body()),
            ("GET", "/api/usage") => Response::json(self.usage_json().to_pretty()),
            ("GET", "/api/sources") => Response::json(crate::sources::cached(&self.app.paths.root, req.param("refresh").is_some()).to_pretty()),
            ("GET", "/api/claude/plan") => Response::json(crate::subs::plan_status(&self.app.paths.root, req.param("refresh").is_some()).to_pretty()),
            ("POST", "/api/subscription") => self.subscription_post(&body()),
            ("GET", "/api/project/changes") => self.changes(req),
            ("POST", "/api/ai/config") => self.ai_config(&body()),
            ("GET", "/api/scene/frame") => self.scene_frame(req),
            ("POST", "/api/scene/input") => self.scene_input(&body()),
            (m, _) if m != "GET" && m != "POST" => Response::error(405, "method not allowed"),
            _ => Response::error(404, "not found"),
        }
    }

    // ─────────────────────────── state / overview ───────────────────────────

    fn state(&self) -> Json {
        let ix = self.app.indexer.as_ref();
        let hook = std::env::current_dir().ok().and_then(|d| std::fs::read_to_string(d.join(".git/hooks/pre-commit")).ok()).is_some_and(|s| s.contains("zorganic-secret-shield"));
        let me = self.graph.get(&self.user);
        Json::obj(vec![
            ("version", Json::str(crate::config::APP_VERSION)),
            ("native", Json::Bool(self.native)),
            ("preview_port", Json::Num(self.preview_port as f64)),
            (
                "root",
                Json::obj(vec![
                    ("palette", Json::Obj(PALETTE.iter().map(|(k, v)| (k.to_string(), Json::str(v))).collect())),
                    ("token_budget_daily", Json::Num(TOKEN_BUDGET_DAILY as f64)),
                    ("token_budget_monthly", Json::Num(TOKEN_BUDGET_MONTHLY as f64)),
                    ("click_budget", Json::Num(CLICK_BUDGET as f64)),
                ]),
            ),
            ("user", me.map_or(Json::Null, graph::entity_json)),
            ("users", Json::Arr(self.graph.by_kind(Kind::User).map(graph::entity_json).collect())),
            ("hardware", Json::Arr(self.app.specs.rows().into_iter().map(|(k, v)| Json::Arr(vec![Json::str(k), Json::Str(v)])).collect())),
            (
                "index",
                Json::obj(vec![
                    ("items", Json::Num(self.app.tree.len() as f64)),
                    ("pending", Json::Num(ix.map_or(0, fsindex::Indexer::pending) as f64)),
                    ("busy", Json::Bool(self.indexing())),
                    ("storages", Json::Num(self.app.tree.storages().len() as f64)),
                ]),
            ),
            (
                "ai",
                Json::obj(vec![
                    ("provider", Json::str(self.app.cfg.ai.provider.name())),
                    ("provider_id", Json::str(self.app.cfg.ai.provider.id())),
                    ("model", Json::str(&self.app.cfg.ai.model)),
                    ("endpoint", Json::str(&self.app.cfg.ai.endpoint)),
                    ("key_in_keychain", Json::Bool(self.key_present)),
                ]),
            ),
            (
                "security",
                Json::obj(vec![
                    ("bind", Json::str(&format!("127.0.0.1:{}", self.port))),
                    ("preview_origin", Json::str(&format!("127.0.0.1:{}", self.preview_port))),
                    ("host_guard", Json::Bool(true)),
                    ("token_guard", Json::Bool(true)),
                    ("csp", Json::str(&self.csp())),
                    ("data_dir", Json::str(&self.app.paths.root.to_string_lossy())),
                    ("persist", Json::Bool(self.persist)),
                    ("secret_shield_hook", Json::Bool(hook)),
                ]),
            ),
            ("calendar", ext::cal_state(&self.app.paths.root)),
            ("uptime_s", Json::Num(self.started.elapsed().as_secs() as f64)),
        ])
    }

    /// One call for the control room: who is doing what, where, now.
    fn overview(&self) -> Json {
        let mut recent: Vec<Json> = self.mesh.since(0, 60).into_iter().map(Event::to_json).collect();
        recent.reverse();
        let kinds = Kind::ALL.iter().map(|k| (k.id().to_string(), Json::Num(self.graph.by_kind(*k).count() as f64))).collect();
        Json::obj(vec![
            ("now", Json::Num(unix_now() as f64)),
            ("user", Json::str(&self.user)),
            ("runs", Json::Arr(self.runs.iter().rev().take(6).map(|r| r.to_json(false)).collect())),
            ("procs", Json::Arr(self.procs.list.iter().rev().map(|p| p.to_json(3)).collect())),
            ("preview", Json::obj(vec![("port", Json::Num(self.upstream.load(Ordering::Relaxed) as f64)), ("project", self.preview_project.as_deref().map_or(Json::Null, Json::str))])),
            ("activity", self.mesh.activity()),
            ("agents", Json::Arr(self.graph.by_kind(Kind::Agent).filter(|a| mesh::persona(&a.id).is_some()).map(|a| Json::obj(vec![("id", Json::str(&a.id)), ("status", Json::str(&a.status))])).collect())),
            ("events", Json::Arr(recent)),
            ("last_seq", Json::Num(self.mesh.last_seq() as f64)),
            ("counts", Json::Obj(kinds)),
            ("relations", Json::Num(self.graph.edges.len() as f64)),
            ("index_items", Json::Num(self.app.tree.len() as f64)),
        ])
    }

    // ─────────────────────────── explorer ───────────────────────────

    fn node_json(&self, id: u32) -> Json {
        let n = self.app.tree.node(id);
        Json::obj(vec![
            ("id", Json::Num(id as f64)),
            ("name", Json::str(&n.name)),
            ("size", Json::Num(n.size as f64)),
            ("files", Json::Num(n.files as f64)),
            ("mtime", Json::Num(n.mtime as f64)),
            ("cat", Json::str(n.cat.name())),
            ("icon", Json::str(n.cat.icon())),
            ("color", Json::Str(n.cat.color().to_hex())),
            ("dir", Json::Bool(n.is_dir)),
            ("scanned", Json::Bool(n.scanned)),
            ("kids", Json::Num(n.children.len() as f64)),
        ])
    }

    fn children_json(&self, id: u32, top: usize, depth: u8) -> Json {
        let t = &self.app.tree;
        let parent = t.node(id);
        let mut kids: Vec<u32> = parent.children.clone();
        kids.sort_by(|a, b| t.node(*b).size.cmp(&t.node(*a).size).then_with(|| t.node(*a).name.cmp(&t.node(*b).name)));
        let total = parent.size.max(1) as f64;
        let mut rows: Vec<Json> = kids
            .iter()
            .take(top)
            .map(|&c| {
                let mut j = self.node_json(c);
                if let Json::Obj(kv) = &mut j {
                    kv.push(("share".into(), Json::Num(t.node(c).size as f64 / total)));
                    kv.push(("path".into(), Json::Str(t.path_of(c).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())));
                    if t.node(c).is_dir {
                        let (kind, lang, newest) = folder_mix(t, c, MIX_BUDGET);
                        kv.push(("kind".into(), Json::str(kind)));
                        kv.push(("lang".into(), Json::str(lang)));
                        kv.push(("newest".into(), Json::Num(newest as f64)));
                    }
                    if depth > 1 && t.node(c).is_dir {
                        kv.push(("children".into(), self.children_json(c, RING2_TOP, depth - 1)));
                    }
                }
                j
            })
            .collect();
        if kids.len() > top {
            let rest: u64 = kids[top..].iter().map(|&c| t.node(c).size).sum();
            rows.push(Json::obj(vec![
                ("id", Json::Null),
                ("name", Json::Str(format!("{} more", kids.len() - top))),
                ("size", Json::Num(rest as f64)),
                ("share", Json::Num(rest as f64 / total)),
                ("cat", Json::str("Other")),
                ("color", Json::str("#475569")),
                ("dir", Json::Bool(false)),
                ("others", Json::Bool(true)),
            ]));
        }
        Json::Arr(rows)
    }

    fn id_param(&self, req: &Request) -> Result<u32, Response> {
        let id = req.param("id").unwrap_or("0").parse::<u32>().map_err(|_| Response::error(400, "bad id"))?;
        if (id as usize) >= self.app.tree.len() {
            return Err(Response::error(404, "no such node"));
        }
        Ok(id)
    }

    fn node(&mut self, req: &Request) -> Response {
        let id = match self.id_param(req) {
            Ok(id) => id,
            Err(r) => return r,
        };
        let n = self.app.tree.node(id);
        if n.is_dir && !n.scanned && id != ROOT {
            if let (Some(ix), Some(p)) = (self.app.indexer.as_mut(), self.app.tree.path_of(id)) {
                ix.enqueue(id, p, true);
            }
        }
        let depth = req.param("depth").and_then(|d| d.parse::<u8>().ok()).unwrap_or(2).clamp(1, 2);
        let t = &self.app.tree;
        let chain = Json::Arr(t.chain(id).into_iter().map(|c| Json::obj(vec![("id", Json::Num(c as f64)), ("name", Json::str(if c == ROOT { "Storages" } else { &t.node(c).name }))])).collect());
        let path = if id == ROOT { String::new() } else { t.path_of(id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() };
        let mut j = self.node_json(id);
        if let Json::Obj(kv) = &mut j {
            if id == ROOT {
                kv[1].1 = Json::str("Storages");
            }
            kv.push(("path".into(), Json::Str(path)));
            kv.push(("chain".into(), chain));
            kv.push(("children".into(), self.children_json(id, CHILDREN_TOP, depth)));
        }
        Response::json(j.to_pretty())
    }

    fn search(&self, req: &Request) -> Response {
        let q = req.param("q").unwrap_or("");
        if q.chars().count() > 200 {
            return Response::error(400, "query too long");
        }
        let scope = match self.id_param(req) {
            Ok(id) => id,
            Err(r) => return r,
        };
        let query = Query::parse(q);
        let t = &self.app.tree;
        let ids = if query.is_empty() { Vec::new() } else { query::search(t, &query, scope, unix_now(), 200) };
        let rows = ids
            .into_iter()
            .map(|id| {
                let mut j = self.node_json(id);
                if let Json::Obj(kv) = &mut j {
                    kv.push(("path".into(), Json::Str(t.path_of(id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())));
                }
                j
            })
            .collect();
        Response::json(Json::obj(vec![("q", Json::str(q)), ("results", Json::Arr(rows))]).to_pretty())
    }

    fn file(&self, req: &Request) -> Response {
        let id = match self.id_param(req) {
            Ok(id) => id,
            Err(r) => return r,
        };
        let n = self.app.tree.node(id);
        if n.is_dir || !(n.cat.is_text() || n.name.ends_with(".md")) {
            return Response::error(400, "not a text file");
        }
        if n.size > MAX_FILE {
            return Response::error(413, "file larger than 512 KB");
        }
        let Some(p) = self.app.tree.path_of(id) else { return Response::error(404, "no path") };
        match std::fs::read(&p) {
            Ok(bytes) => Response::json(Json::obj(vec![("id", Json::Num(id as f64)), ("name", Json::str(&n.name)), ("path", Json::Str(p.to_string_lossy().into_owned())), ("text", Json::Str(String::from_utf8_lossy(&bytes).into_owned()))]).to_pretty()),
            Err(e) => Response::error(404, &e.to_string()),
        }
    }

    fn team(&self) -> Json {
        let ws = &self.app.ws;
        let local = crate::clock::local(unix_now());
        let agents = ws
            .ordered()
            .into_iter()
            .filter_map(|id| ws.agent(id))
            .map(|a| {
                let eff = ws.effective_rights(a.id);
                Json::obj(vec![
                    ("id", Json::Num(a.id as f64)),
                    ("name", Json::str(&a.name)),
                    ("parent", a.parent.map_or(Json::Null, |p| Json::Num(p as f64))),
                    ("depth", Json::Num(ws.depth(a.id) as f64)),
                    ("rights", Json::Arr(crate::agents::RIGHTS.iter().filter(|(b, _, _)| eff & b != 0).map(|(_, s, _)| Json::str(s)).collect())),
                    ("on_duty", Json::Bool(ws.on_duty(a.id, &local))),
                    ("territory", Json::Arr(ws.territory(a.id).into_iter().map(Json::str).collect())),
                    ("orders", Json::Num(ws.orders.iter().filter(|o| o.agent == a.id).count() as f64)),
                ])
            })
            .collect();
        Json::obj(vec![("org", Json::str(ws.org.name())), ("agents", Json::Arr(agents))])
    }

    // ─────────────────────────── mesh / telemetry ───────────────────────────

    fn mesh_get(&self, req: &Request) -> Response {
        let after = req.param("after").and_then(|a| a.parse::<u64>().ok()).unwrap_or(0);
        let events = Json::Arr(self.mesh.since(after, 300).into_iter().map(Event::to_json).collect());
        Response::json(Json::obj(vec![("last_seq", Json::Num(self.mesh.last_seq() as f64)), ("events", events), ("activity", self.mesh.activity())]).to_pretty())
    }

    fn mesh_post(&mut self, j: &Json) -> Response {
        let g = &self.graph;
        match mesh::validate(j, unix_now(), &|id| g.get(id).is_some_and(|e| e.kind.is_actor())) {
            Ok(ev) => {
                let seq = self.mesh.push(ev);
                Response::json(Json::obj(vec![("seq", Json::Num(seq as f64))]).to_pretty())
            }
            Err(e) => Response::error(400, &e),
        }
    }

    fn telemetry_post(&mut self, req: &Request) -> Response {
        let Ok(text) = std::str::from_utf8(&req.body) else { return Response::error(400, "body must be UTF-8") };
        let Ok(Json::Arr(items)) = json::parse(text) else { return Response::error(400, "expected a JSON array") };
        if items.len() > 200 {
            return Response::error(413, "at most 200 records per batch");
        }
        let mut n = 0;
        for it in items {
            let kind = it.get("kind").and_then(Json::as_str).unwrap_or("");
            let path = it.get("path").and_then(Json::as_str).unwrap_or("");
            if kind.is_empty() || kind.len() > 32 || path.len() > 256 {
                continue;
            }
            let clean = Json::obj(vec![
                ("t", Json::Num(it.get("t").and_then(Json::as_f64).unwrap_or(0.0))),
                ("kind", Json::str(kind)),
                ("path", Json::str(path)),
                ("fn", Json::str(it.get("fn").and_then(Json::as_str).unwrap_or("").get(..64).unwrap_or(""))),
                ("ms", Json::Num(it.get("ms").and_then(Json::as_f64).unwrap_or(0.0))),
                ("depth", Json::Num(it.get("depth").and_then(Json::as_f64).unwrap_or(0.0))),
            ]);
            if self.telemetry.len() == TELEMETRY_CAP {
                self.telemetry.pop_front();
            }
            self.telemetry.push_back(clean);
            self.telemetry_total += 1;
            n += 1;
        }
        Response::json(Json::obj(vec![("accepted", Json::Num(n as f64))]).to_pretty())
    }

    fn telemetry_summary(&self) -> Json {
        let mut kinds: Vec<(String, u64, f64, f64)> = Vec::new();
        let mut reach: Vec<(String, u64, f64)> = Vec::new();
        for t in &self.telemetry {
            let k = t.get("kind").and_then(Json::as_str).unwrap_or("").to_string();
            let ms = t.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
            let d = t.get("depth").and_then(Json::as_f64).unwrap_or(0.0);
            if k == "reach" && d >= 1.0 {
                let p = t.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                match reach.iter_mut().find(|r| r.0 == p) {
                    Some(r) => {
                        r.1 += 1;
                        r.2 = r.2.min(d);
                    }
                    None => reach.push((p, 1, d)),
                }
            }
            match kinds.iter_mut().find(|r| r.0 == k) {
                Some(r) => {
                    r.1 += 1;
                    r.2 += ms;
                    r.3 = r.3.max(d);
                }
                None => kinds.push((k, 1, ms, d)),
            }
        }
        Json::obj(vec![
            ("total", Json::Num(self.telemetry_total as f64)),
            ("kept", Json::Num(self.telemetry.len() as f64)),
            ("kinds", Json::Arr(kinds.into_iter().map(|(k, c, s, d)| Json::obj(vec![("kind", Json::Str(k)), ("count", Json::Num(c as f64)), ("avg_ms", Json::Num(if c > 0 { s / c as f64 } else { 0.0 })), ("max_depth", Json::Num(d))])).collect())),
            ("reach", Json::Arr(reach.into_iter().map(|(p, c, d)| Json::obj(vec![("path", Json::Str(p)), ("count", Json::Num(c as f64)), ("min_depth", Json::Num(d))])).collect())),
            ("recent", Json::Arr(self.telemetry.iter().rev().take(100).cloned().collect())),
        ])
    }

    // ─────────────────────────── graph ───────────────────────────

    fn graph_json(&self) -> Json {
        let g = &self.graph;
        Json::obj(vec![
            ("user", Json::str(&self.user)),
            ("kinds", Json::Arr(Kind::ALL.iter().map(|k| Json::str(k.id())).collect())),
            ("rels", Json::Arr(Rel::ALL.iter().map(|r| Json::obj(vec![("id", Json::str(r.id())), ("verb", Json::str(r.verb()))])).collect())),
            ("entities", Json::Arr(g.entities.iter().map(graph::entity_json).collect())),
            ("edges", Json::Arr(g.edges.iter().map(graph::edge_json).collect())),
        ])
    }

    fn proofs_json(&self, proofs: &[graph::Proof]) -> Json {
        Json::Arr(proofs.iter().map(|p| Json::obj(vec![("rights", Json::str(&graph::rights_str(p.rights))), ("why", Json::Str(self.graph.explain(p)))])).collect())
    }

    /// Rights of every actor on every place that matters (projects, devices,
    /// storages, teams) — the administration view.
    fn graph_matrix(&self) -> Json {
        let g = &self.graph;
        let actors: Vec<&Entity> = g.entities.iter().filter(|e| e.kind.is_actor()).collect();
        let targets: Vec<&Entity> = g.entities.iter().filter(|e| matches!(e.kind, Kind::Project | Kind::Device | Kind::Storage | Kind::Team) && e.prov != Prov::Declared).collect();
        Json::obj(vec![
            ("actors", Json::Arr(actors.iter().map(|a| Json::str(&a.id)).collect())),
            ("targets", Json::Arr(targets.iter().map(|t| Json::str(&t.id)).collect())),
            ("cells", Json::Arr(actors.iter().map(|a| Json::Arr(targets.iter().map(|t| Json::Str(graph::rights_str(g.access(&a.id, &t.id).0))).collect())).collect())),
        ])
    }

    fn graph_access(&self, req: &Request) -> Response {
        let (Some(a), Some(t)) = (req.param("actor"), req.param("target")) else { return Response::error(400, "actor and target required") };
        if self.graph.get(a).is_none() || self.graph.get(t).is_none() {
            return Response::error(404, "unknown entity");
        }
        let (r, proofs) = self.graph.access(a, t);
        Response::json(Json::obj(vec![("actor", Json::str(a)), ("target", Json::str(t)), ("rights", Json::str(&graph::rights_str(r))), ("proofs", self.proofs_json(&proofs))]).to_pretty())
    }

    fn graph_path(&self, req: &Request) -> Response {
        let (Some(a), Some(b)) = (req.param("a"), req.param("b")) else { return Response::error(400, "a and b required") };
        match self.graph.path(a, b) {
            Some(p) => {
                let words: Vec<String> = p.iter().map(|e| format!("{} {} {}", self.graph.name_of(&e.from), e.rel.verb(), self.graph.name_of(&e.to))).collect();
                Response::json(Json::obj(vec![("edges", Json::Arr(p.iter().map(graph::edge_json).collect())), ("sentence", Json::Str(words.join(" · ")))]).to_pretty())
            }
            None => Response::error(404, "not connected"),
        }
    }

    /// Who may edit the graph: the owner (role owner/admin) everywhere, or
    /// anyone holding Admin on the entity being changed.
    fn may_edit(&self, target: Option<&str>) -> Result<String, String> {
        let me = self.graph.get(&self.user).ok_or("no active user")?;
        if let Some(role @ ("owner" | "admin")) = me.prop("role").and_then(Json::as_str) {
            return Ok(format!("{} is {role} of this Zorganic", me.name));
        }
        match target {
            Some(t) => self.graph.can(&self.user, crate::agents::ADMIN, t).map(|p| p.first().map(|p| self.graph.explain(p)).unwrap_or_default()),
            None => Err(format!("{} is not an owner or admin", me.name)),
        }
    }

    fn graph_event(&mut self, what: String, why: &str, status: &str) {
        let user = self.user.clone();
        self.emit(Event::sys(&user, "zorganic", "organisation graph", &what, "graph editor", why, status));
    }

    fn graph_entity(&mut self, j: &Json) -> Response {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").trim().to_string();
        let Some(kind) = Kind::parse(&s("kind")) else { return Response::error(400, "unknown kind") };
        let name = s("name");
        let slug = if s("id").is_empty() { graph::slugify(&name) } else { s("id").split_once(':').map_or(s("id"), |(_, x)| x.to_string()) };
        let id = format!("{}:{}", kind.id(), graph::slugify(&slug));
        let existing = self.graph.get(&id).cloned();
        if let Err(e) = self.may_edit(existing.as_ref().map(|e| e.id.as_str())) {
            return Response::error(403, &e);
        }
        let mut e = existing.clone().unwrap_or_else(|| Entity::new(kind, &slug, &name, Prov::User));
        if !name.is_empty() {
            e.name = name;
        }
        e.prov = Prov::User;
        e.updated = unix_now();
        if !s("status").is_empty() {
            e.status = s("status");
        }
        if let Some(Json::Obj(kv)) = j.get("props") {
            for (k, v) in kv {
                if k.len() <= 40 && !k.is_empty() {
                    if matches!(v, Json::Null) {
                        e.props.retain(|(x, _)| x != k);
                    } else {
                        e.set(k, v.clone());
                    }
                }
            }
        }
        let name = e.name.clone();
        match self.graph.upsert(e) {
            Ok(()) => {
                self.save_graph();
                let verb = if existing.is_some() { "updated" } else { "created" };
                self.graph_event(format!("{verb} {} “{name}”", kind.id()), &s("why"), "ok");
                Response::json(Json::obj(vec![("id", Json::Str(id))]).to_pretty())
            }
            Err(err) => Response::error(400, &err),
        }
    }

    fn graph_delete(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_str).unwrap_or("").to_string();
        if self.graph.get(&id).is_none() {
            return Response::error(404, "unknown entity");
        }
        if id == self.user {
            return Response::error(400, "you cannot delete yourself");
        }
        if let Err(e) = self.may_edit(Some(&id)) {
            return Response::error(403, &e);
        }
        let name = self.graph.name_of(&id).to_string();
        self.graph.remove(&id);
        self.save_graph();
        self.graph_event(format!("deleted “{name}” and its relations"), j.get("why").and_then(Json::as_str).unwrap_or(""), "warn");
        Response::json("{\"ok\": true}".into())
    }

    fn graph_link(&mut self, j: &Json, add: bool) -> Response {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let Some(rel) = Rel::parse(&s("rel")) else { return Response::error(400, "unknown relation") };
        let (from, to) = (s("from"), s("to"));
        if let Err(e) = self.may_edit(Some(&from)).or_else(|_| self.may_edit(Some(&to))) {
            return Response::error(403, &e);
        }
        let (fname, tname) = (self.graph.name_of(&from).to_string(), self.graph.name_of(&to).to_string());
        if add {
            let mut e = Edge::new(&from, rel, &to, &s("why"));
            e.rights = graph::parse_rights(&s("rights"));
            if rel == Rel::Grants && e.rights == 0 {
                return Response::error(400, "a grant needs rights (R, W, X, A)");
            }
            if let Err(err) = self.graph.link(e) {
                return Response::error(400, &err);
            }
            self.save_graph();
            let what = if rel == Rel::Grants { format!("granted {fname} {} on {tname}", graph::rights_str(graph::parse_rights(&s("rights")))) } else { format!("{fname} {} {tname}", rel.verb()) };
            self.graph_event(what, &s("why"), "ok");
        } else {
            if !self.graph.unlink(&from, rel, &to) {
                return Response::error(404, "no such relation");
            }
            self.save_graph();
            self.graph_event(format!("removed: {fname} {} {tname}", rel.verb()), &s("why"), "warn");
        }
        Response::json("{\"ok\": true}".into())
    }

    fn set_user(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_str).unwrap_or("");
        match self.graph.get(id) {
            Some(e) if e.kind == Kind::User => {
                let name = e.name.clone();
                self.user = id.to_string();
                self.emit(Event::sys(id, "zorganic", "session", &format!("{name} is now the active user"), "user switcher", "actions are attributed to and checked against this user", "info"));
                Response::json("{\"ok\": true}".into())
            }
            _ => Response::error(404, "no such user"),
        }
    }

    // ─────────────────────────── projects / runs / procs ───────────────────────────

    fn project(&self, id: &str) -> Result<(String, PathBuf, String, Vec<String>), Response> {
        let p = self.graph.get(id).filter(|e| e.kind == Kind::Project).ok_or_else(|| Response::error(404, "unknown project"))?;
        let path = PathBuf::from(p.prop("path").and_then(Json::as_str).unwrap_or(""));
        if !path.is_dir() {
            return Err(Response::error(404, "project folder missing"));
        }
        let tasks = match p.prop("tasks") {
            Some(Json::Arr(v)) => v.iter().filter_map(Json::as_str).map(String::from).collect(),
            _ => Vec::new(),
        };
        Ok((p.name.clone(), path, p.prop("toolchain").and_then(Json::as_str).unwrap_or("").to_string(), tasks))
    }

    fn projects(&self) -> Json {
        Json::Arr(
            self.graph
                .by_kind(Kind::Project)
                .map(|p| {
                    let mut j = graph::entity_json(p);
                    let (rights, _) = self.graph.access(&self.user, &p.id);
                    let declared = self.project(&p.id).ok().and_then(|(_, path, _, tasks)| tasks.iter().find(|t| *t == "dev").and_then(|t| self.task_port(&path, t)));
                    if let Json::Obj(kv) = &mut j {
                        kv.push(("my_rights".into(), Json::Str(graph::rights_str(rights))));
                        kv.push(("dev_port".into(), declared.map_or(Json::Null, |p| Json::Num(p as f64))));
                        kv.push(("dev_port_open".into(), Json::Bool(declared.is_some_and(procs::port_open))));
                        kv.push(("procs".into(), Json::Arr(self.procs.list.iter().filter(|x| x.project == p.id).map(|x| x.to_json(60)).collect())));
                        kv.push(("last_run".into(), self.runs.iter().rev().find(|r| r.project == p.id).map_or(Json::Null, |r| Json::Num(r.id as f64))));
                    }
                    j
                })
                .collect(),
        )
    }

    fn run_get(&self, req: &Request) -> Response {
        let id = req.param("id").and_then(|i| i.parse::<u64>().ok()).unwrap_or(0);
        match self.runs.iter().find(|r| r.id == id) {
            Some(r) => Response::json(r.to_json(true).to_pretty()),
            None => Response::error(404, "no such run"),
        }
    }

    pub fn start_run(&mut self, project: &str) -> Result<u64, Response> {
        let (name, path, toolchain, tasks) = self.project(project)?;
        if self.runs.iter().any(|r| r.project == project && matches!(r.status.as_str(), "queued" | "running")) {
            return Err(Response::error(409, "a run is already in progress for this project"));
        }
        if let Err(e) = self.graph.can(&self.user, X, project) {
            let user = self.user.clone();
            self.emit(Event::sys(&user, "agent:optimization", &name, "pipeline refused", "rights gate", &e, "denied"));
            return Err(Response::error(403, &e));
        }
        let id = self.next_run;
        self.next_run += 1;
        let mut st = RunState::new(id, project, &name, &path, &self.user, flow::pipeline(&toolchain, &tasks));
        for s in &mut st.steps {
            let need = if matches!(s.def.action, flow::Action::Compare | flow::Action::Summary) { R } else { X };
            if let Err(e) = self.graph.can(s.def.persona, need, project) {
                s.denied = Some(e);
            }
        }
        let (up, pp, me) = (self.upstream.clone(), self.preview_for.clone(), project.to_string());
        let preview_port: Box<dyn Fn() -> Option<u16> + Send> = Box::new(move || {
            let same = pp.lock().ok().is_some_and(|g| g.as_deref() == Some(me.as_str()));
            Some(up.load(Ordering::Relaxed)).filter(|p| same && *p > 0)
        });
        let previous = self.history.iter().rev().find(|(p, _)| p == project).map(|(_, m)| m.clone());
        let ctx = RunContext { preview_port, previous, cancel: Arc::new(Mutex::new(None)), cancelled: Arc::new(AtomicBool::new(false)) };
        self.run_ctl.insert(id, (ctx.cancel.clone(), ctx.cancelled.clone()));
        let steps = st.steps.len();
        let user = self.user.clone();
        let first = st.steps[0].def.persona;
        self.emit(Event::sys(&user, first, &name, &format!("verify {name}: {steps}-step pipeline (run #{id})"), &format!("{toolchain} pipeline"), "check the project end to end before the next commit", "start").run(id, 0));
        if let Some(p) = self.graph.get_mut(project) {
            p.status = format!("run #{id} in progress");
        }
        self.runs.push(st.clone());
        if self.runs.len() > 30 {
            self.runs.remove(0);
        }
        let tx = self.flow_tx.clone();
        std::thread::Builder::new().name(format!("zorganic-run-{id}")).spawn(move || flow::execute(st, ctx, tx)).map_err(|e| Response::error(500, &e.to_string()))?;
        Ok(id)
    }

    fn run_start(&mut self, j: &Json) -> Response {
        let project = j.get("project").and_then(Json::as_str).unwrap_or("").to_string();
        match self.start_run(&project) {
            Ok(id) => Response::json(Json::obj(vec![("id", Json::Num(id as f64))]).to_pretty()),
            Err(r) => r,
        }
    }

    fn run_cancel(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_f64).unwrap_or(0.0) as u64;
        let Some((pid, flag)) = self.run_ctl.get(&id) else { return Response::error(404, "run not active") };
        flag.store(true, Ordering::Relaxed);
        if let Some(p) = pid.lock().ok().and_then(|g| *g) {
            flow::kill_group(p);
        }
        let user = self.user.clone();
        self.emit(Event::sys(&user, "agent:optimization", &format!("run #{id}"), "cancelled the pipeline", "cancel button", "the owner stopped it", "warn").run(id, 0));
        Response::json("{\"ok\": true}".into())
    }

    fn proc_start(&mut self, j: &Json) -> Response {
        let project = j.get("project").and_then(Json::as_str).unwrap_or("").to_string();
        let task = j.get("task").and_then(Json::as_str).unwrap_or("dev").to_string();
        let (name, path, toolchain, tasks) = match self.project(&project) {
            Ok(p) => p,
            Err(r) => return r,
        };
        if let Err(e) = self.graph.can(&self.user, X, &project) {
            return Response::error(403, &e);
        }
        if !tasks.contains(&task) {
            return Response::error(400, &format!("{name} has no `{task}` task"));
        }
        let cmd = match toolchain.as_str() {
            "deno" => format!("deno task {task}"),
            "npm" => format!("npm run {task}"),
            _ => return Response::error(400, "dev servers are supported for deno and npm projects"),
        };
        if let Some(p) = self.task_port(&path, &task).filter(|p| procs::port_open(*p)) {
            return Response::error(409, &format!("something already listens on :{p} — use Attach instead of Start"));
        }
        match self.procs.start(&project, &task, &cmd, &path) {
            Ok(id) => {
                let user = self.user.clone();
                self.emit(Event::sys("agent:network", &user, &name, &format!("started `{cmd}`"), &format!("process group in {}", path.display()), "the preview needs a running dev server", "start"));
                Response::json(Json::obj(vec![("id", Json::Num(id as f64))]).to_pretty())
            }
            Err(e) => Response::error(400, &e),
        }
    }

    /// Port declared by a deno task (`--allow-net=127.0.0.1:8788`).
    fn task_port(&self, path: &Path, task: &str) -> Option<u16> {
        let t = std::fs::read_to_string(path.join("deno.json")).or_else(|_| std::fs::read_to_string(path.join("deno.jsonc"))).ok()?;
        let j = json::parse(&strip_jsonc(&t)).ok()?;
        let cmd = j.get("tasks")?.get(task)?;
        let cmd = cmd.as_str().map(String::from).or_else(|| cmd.get("command").and_then(Json::as_str).map(String::from))?;
        procs::port_from_cmd(&cmd)
    }

    fn proc_stop(&mut self, j: &Json) -> Response {
        let id = j.get("id").and_then(Json::as_f64).unwrap_or(0.0) as u32;
        if self.procs.stop(id) {
            let user = self.user.clone();
            let task = self.procs.get(id).map(|p| p.cmd.clone()).unwrap_or_default();
            self.emit(Event::sys(&user, "agent:network", "dev server", &format!("stopped `{task}`"), "SIGTERM to the process group", "the owner asked", "info"));
            Response::json("{\"ok\": true}".into())
        } else {
            Response::error(404, "not running")
        }
    }

    fn preview_set(&mut self, j: &Json) -> Response {
        let port = j.get("port").and_then(Json::as_f64).unwrap_or(0.0) as u16;
        let project = j.get("project").and_then(Json::as_str).filter(|p| !p.is_empty()).map(String::from);
        if port != 0 && (port == self.port || port == self.preview_port) {
            return Response::error(400, "cannot preview Zorganic itself");
        }
        if let Some(p) = &project {
            if let Err(e) = self.graph.can(&self.user, R, p) {
                return Response::error(403, &e);
            }
        }
        if port != 0 && !procs::port_open(port) {
            return Response::error(409, &format!("nothing listens on 127.0.0.1:{port}"));
        }
        self.upstream.store(port, Ordering::Relaxed);
        self.preview_project = if port == 0 { None } else { project.clone() };
        if let Ok(mut g) = self.preview_for.lock() {
            *g = self.preview_project.clone();
        }
        let user = self.user.clone();
        let place = project.as_deref().map_or("preview".to_string(), |p| self.graph.name_of(p).to_string());
        let what = if port == 0 { "closed the preview".to_string() } else { format!("previewing 127.0.0.1:{port} through the inspector proxy") };
        self.emit(Event::sys(&user, "agent:uiux", &place, &what, &format!("proxy :{}", self.preview_port), "to point at what is on screen and talk about it precisely", "info"));
        Response::json(Json::obj(vec![("preview_port", Json::Num(self.preview_port as f64))]).to_pretty())
    }

    // ─────────────────────────── capture / prompts ───────────────────────────

    /// Pixel-exact capture of a rect of our own window (unified app only).
    fn snap(&self, j: &Json) -> Response {
        let Some(snapper) = SNAPPER.get() else { return Response::error(501, "window capture needs the Zorganic app window (browser mode uses the canvas fallback)") };
        let nums = |k: &str| match j.get(k) {
            Some(Json::Arr(v)) => v.iter().filter_map(Json::as_f64).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let (rect, vp) = (nums("rect"), nums("viewport"));
        if rect.len() != 4 || vp.len() != 2 || vp[0] < 1.0 || vp[1] < 1.0 {
            return Response::error(400, "rect [x,y,w,h] and viewport [w,h] required");
        }
        let Some((px, w, h)) = snapper() else { return Response::error(500, "window capture failed (Screen Recording permission?)") };
        let scale = w as f64 / vp[0];
        let titlebar = (h as f64 - vp[1] * scale).max(0.0);
        let x0 = (rect[0] * scale).round().max(0.0) as usize;
        let y0 = (titlebar + rect[1] * scale).round().max(0.0) as usize;
        let cw = ((rect[2] * scale).round() as usize).min(w.saturating_sub(x0));
        let ch = ((rect[3] * scale).round() as usize).min(h.saturating_sub(y0));
        if cw == 0 || ch == 0 {
            return Response::error(400, "empty capture rect");
        }
        let mut crop = Vec::with_capacity(cw * ch);
        for y in y0..y0 + ch {
            crop.extend_from_slice(&px[y * w + x0..y * w + x0 + cw]);
        }
        let png = crate::png::encode_argb(&crop, cw, ch);
        Response::json(Json::obj(vec![("dataUrl", Json::Str(format!("data:image/png;base64,{}", http::base64_encode(&png)))), ("width", Json::Num(cw as f64)), ("height", Json::Num(ch as f64)), ("scale", Json::Num(scale))]).to_pretty())
    }

    fn changes(&self, req: &Request) -> Response {
        let id = req.param("project").unwrap_or("");
        let (_, path, _, _) = match self.project(id) {
            Ok(p) => p,
            Err(r) => return r,
        };
        Response::json(Json::obj(vec![("status", Json::Str(git(&path, &["status", "--short"]))), ("diffstat", Json::Str(git(&path, &["diff", "--stat", "HEAD"]))), ("head", Json::Str(git(&path, &["log", "--oneline", "-1"])))]).to_pretty())
    }

    /// Search the project for the places that draw `elements`; the answer is
    /// kept for a minute because the composer asks again on every pause.
    fn locate_sources(&mut self, path: &Path, elements: &[Json]) -> Located {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        elements.iter().for_each(|e| mesh::compact(e).hash(&mut h));
        let key = h.finish();
        if let Some((k, t, l)) = &self.located {
            if *k == key && t.elapsed() < Duration::from_secs(60) {
                return l.clone();
            }
        }
        let files = project_files(path);
        let terms = element_terms(elements);
        let places = crate::prompt::locate(&files, path, elements);
        // The word search only helps for targets without a certain place.
        let sources = if terms.is_empty() || places.iter().all(|p| !p.is_empty()) { Vec::new() } else { ai::retrieve(&files, &terms, 8) };
        let l = Located { places, sources, terms };
        self.located = Some((key, Instant::now(), l.clone()));
        l
    }

    /// Compose the precise prompt. `dry` returns the text only; otherwise the
    /// bundle (prompt.md + pictures) is written and sent to the agents.
    fn prompt(&mut self, j: &Json, dry: bool) -> Response {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let project = s("project");
        let to = if s("to").is_empty() { "agent:uiux".to_string() } else { s("to") };
        if mesh::persona(&to).is_none() && self.graph.get(&to).is_none_or(|e| !e.kind.is_actor()) {
            return Response::error(400, "unknown recipient");
        }
        let proj = if project.is_empty() { None } else { self.project(&project).ok() };
        let elements: Vec<Json> = match j.get("elements") {
            Some(Json::Arr(v)) => v.iter().take(12).cloned().collect(),
            _ => Vec::new(),
        };
        let found = match &proj {
            Some((_, path, _, _)) if !elements.is_empty() => self.locate_sources(&path.clone(), &elements),
            _ => Located::default(),
        };
        let (git_status, git_diff) = proj.as_ref().map(|(_, p, _, _)| (summarize_status(&git(p, &["status", "--short"])), git(p, &["diff", "--shortstat", "HEAD"]))).unwrap_or_default();
        let stamp = format!("{}-{}", crate::config::format_utc(unix_now()).replace([' ', ':'], "").replace("UTC", ""), self.mesh.last_seq() + 1);
        // reuse the folder a capture was auto-saved into, so one capture = one folder
        let dir = match j.get("dir").and_then(Json::as_str).and_then(|d| self.bundle_dir(d)) {
            Some(d) => d,
            None => self.app.paths.root.join("prompts").join(&stamp),
        };
        let mut images: Vec<String> = Vec::new();
        if dry {
            images.extend(["annotated.png", "shot.png"].iter().map(|f| dir.join(f)).find(|p| p.is_file()).map(|p| p.display().to_string()));
        } else {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return Response::error(500, &format!("prompt folder: {e}"));
            }
            for (k, f) in [("shot", "shot.png"), ("annotated", "annotated.png")] {
                if let Some(png) = http::png_data_url(&s(k)) {
                    if std::fs::write(dir.join(f), png).is_ok() {
                        images.push(dir.join(f).display().to_string());
                    }
                }
            }
        }
        let console: Vec<String> = match j.get("console") {
            Some(Json::Arr(v)) => v.iter().filter_map(|c| Some(format!("[{}] {}", c.get("level")?.as_str()?, c.get("text")?.as_str()?))).collect(),
            _ => Vec::new(),
        };
        let root = proj.as_ref().map(|p| format!("{}/", p.1.display())).unwrap_or_default();
        let sources: Vec<(String, u32, String)> = found.sources.iter().map(|x| (x.path.strip_prefix(&root).unwrap_or(&x.path).to_string(), x.line, x.text.clone())).collect();
        let md = crate::prompt::markdown(&crate::prompt::PromptInput {
            who: self.graph.name_of(&self.user).to_string(),
            to: mesh::persona(&to).map_or_else(|| self.graph.name_of(&to).to_string(), |p| p.name.to_string()),
            when: crate::config::format_utc(unix_now()),
            project: proj.as_ref().map(|(n, p, _, _)| format!("{n} — {}", p.display())).unwrap_or_else(|| "(none)".into()),
            page: j.get("page").cloned().unwrap_or(Json::Null),
            note: s("note"),
            why: s("why"),
            elements: &elements,
            places: &found.places,
            sources: &sources,
            git_status: &git_status,
            git_diff: &git_diff,
            console: &console,
            images: &images,
        });
        let md = format!("{md}{}", learn::prompt_block(&self.feedback, &to));
        let mut out = vec![
            ("markdown", Json::str(&md)),
            ("places", Json::Arr(found.places.iter().map(|v| Json::Arr(v.iter().map(crate::prompt::Place::to_json).collect())).collect())),
            ("sources", Json::Arr(found.sources.iter().map(|s| Json::obj(vec![("path", Json::str(&s.path)), ("line", Json::Num(s.line as f64)), ("text", Json::str(&s.text))])).collect())),
            ("terms", Json::Arr(found.terms.iter().map(|t| Json::str(t)).collect())),
        ];
        if dry {
            return Response::json(Json::obj(out).to_pretty());
        }
        if let Err(e) = std::fs::write(dir.join("prompt.md"), &md) {
            return Response::error(500, &format!("write prompt.md: {e}"));
        }
        let user = self.user.clone();
        let place = proj.as_ref().map_or("preview".to_string(), |(n, _, _, _)| n.clone());
        let what = if s("note").is_empty() { "visual prompt".to_string() } else { s("note").chars().take(160).collect() };
        let why = if s("why").is_empty() { "the owner pointed at this on screen".to_string() } else { s("why") };
        let how = format!("inspector: {} target(s), {} image(s)", elements.len(), images.len());
        let mut recipients = vec![to.clone()];
        if let Some(Json::Arr(v)) = j.get("also") {
            for r in v.iter().filter_map(Json::as_str).take(15) {
                if !recipients.iter().any(|x| x == r) && (mesh::persona(r).is_some() || self.graph.get(r).is_some_and(|e| e.kind.is_actor())) {
                    recipients.push(r.to_string());
                }
            }
        }
        let _ = std::fs::write(dir.join("recipients.txt"), recipients.join("\n"));
        for r in &recipients {
            self.emit(Event::sys(&user, r, &place, &what, &how, &why, "info").payload(Json::obj(vec![("bundle", Json::Str(dir.to_string_lossy().into_owned()))])));
        }
        out.push(("dir", Json::Str(dir.to_string_lossy().into_owned())));
        Response::json(Json::obj(out).to_pretty())
    }

    fn ai_config(&mut self, j: &Json) -> Response {
        if let Err(e) = self.may_edit(None) {
            return Response::error(403, &e);
        }
        if let Some(p) = j.get("provider").and_then(Json::as_str) {
            self.app.cfg.ai.set_provider(ai::Provider::parse(p));
        }
        if let Some(m) = j.get("model").and_then(Json::as_str).filter(|m| !m.trim().is_empty() && m.len() < 120) {
            self.app.cfg.ai.model = m.trim().to_string();
        }
        if let Some(k) = j.get("key").and_then(Json::as_str).filter(|k| !k.trim().is_empty()) {
            if self.app.cfg.ai.provider == ai::Provider::Off {
                return Response::error(400, "choose a provider before storing a key");
            }
            if let Err(e) = ai::keychain_set(self.app.cfg.ai.provider.id(), k.trim()) {
                return Response::error(500, &format!("Keychain: {e}"));
            }
        }
        if self.persist {
            let _ = self.app.cfg.save(&self.app.paths);
        }
        self.key_present = self.app.cfg.ai.provider != ai::Provider::Off && keychain_has(self.app.cfg.ai.provider.id());
        let user = self.user.clone();
        let what = format!("AI set to {} · {}", self.app.cfg.ai.provider.name(), self.app.cfg.ai.model);
        self.emit(Event::sys(&user, "agent:ai", "Settings › AI", &what, "settings", "choose who answers visual prompts", "info"));
        Response::json(Json::obj(vec![("key_in_keychain", Json::Bool(self.key_present))]).to_pretty())
    }

    // ─────────────────────────── native spatial views ───────────────────────────

    /// The native software renderer's current frame as raw RGBA. Each embed
    /// (`wid`) keeps its own framebuffer and may pin a native view (`view`,
    /// `tab`), so Files can show the Globe while Calendar shows the Team ring.
    #[cfg(not(target_os = "macos"))]
    fn scene_frame(&mut self, _req: &Request) -> Response {
        Response::error(501, "native spatial views are macOS-only; the web views work everywhere")
    }

    #[cfg(not(target_os = "macos"))]
    fn scene_input(&mut self, _j: &Json) -> Response {
        Response::error(501, "native spatial views are macOS-only")
    }

    #[cfg(target_os = "macos")]
    fn scene_frame(&mut self, req: &Request) -> Response {
        let p = |k: &str, d: f32| req.param(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        let (w, h, s) = (p("w", 1200.0).clamp(160.0, 3000.0), p("h", 760.0).clamp(120.0, 2000.0), p("s", 1.0).clamp(1.0, 2.0));
        let (pw, ph) = ((w * s) as usize, (h * s) as usize);
        let wid = req.param("wid").unwrap_or("main").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(24).collect::<String>();
        self.pin_view(req.param("view"), req.param("tab"));
        if !self.scenes.contains_key(&wid) && self.scenes.len() >= 8 {
            self.scenes.clear();
        }
        let g = self.scenes.entry(wid).or_insert_with(|| Gfx::new(pw, ph, s));
        if g.width() != pw || g.height() != ph || g.scale() != s {
            g.resize(pw, ph, s);
            self.app.dirty = true;
        }
        self.app.dirty = true;
        self.app.set_focused(true);
        self.app.now = self.started.elapsed().as_secs_f64();
        crate::render::frame(&mut self.app, g);
        let px = g.pixels();
        let mut out = Vec::with_capacity(px.len() * 4);
        for &v in px {
            out.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]);
        }
        let mut r = Response::bytes("application/octet-stream", out);
        r.headers.push(("X-Scene-Size", format!("{pw}x{ph}")));
        r.headers.push(("X-Scene-Animating", if self.app.animating() || self.indexing() { "1".into() } else { "0".into() }));
        r
    }

    #[cfg(target_os = "macos")]
    fn scene_input(&mut self, j: &Json) -> Response {
        let Some(Json::Arr(ops)) = j.get("ops") else { return Response::error(400, "ops[] required") };
        if ops.len() > 200 {
            return Response::error(413, "too many ops");
        }
        let wid = j.get("wid").and_then(Json::as_str).unwrap_or("main").to_string();
        self.pin_view(j.get("view").and_then(Json::as_str), j.get("tab").and_then(Json::as_str));
        let Some(g) = self.scenes.get_mut(&wid) else { return Response::error(409, "request a frame first") };
        self.app.now = self.started.elapsed().as_secs_f64();
        for op in ops {
            let n = |k: &str| op.get(k).and_then(Json::as_f64).unwrap_or(0.0) as f32;
            let b = |k: &str| op.get(k).and_then(Json::as_bool).unwrap_or(false);
            let m = Mods { cmd: b("cmd"), shift: b("shift"), alt: b("alt"), ctrl: b("ctrl") };
            match op.get("t").and_then(Json::as_str).unwrap_or("") {
                "move" => {
                    self.app.on_mouse_move(n("x"), n("y"));
                }
                "down" => {
                    self.app.on_mouse_move(n("x"), n("y"));
                    crate::render::mouse_down(&mut self.app, g, n("x"), n("y"), (n("clicks") as u32).max(1));
                }
                "drag" => self.app.on_mouse_drag(n("x"), n("y")),
                "up" => self.app.on_mouse_up(n("x"), n("y")),
                "scroll" => self.app.on_scroll(n("dx"), n("dy"), m),
                "back" => self.app.on_mouse_back(),
                "text" => self.app.on_text(op.get("s").and_then(Json::as_str).unwrap_or("")),
                "key" => {
                    let k = match op.get("key").and_then(Json::as_str).unwrap_or("") {
                        "Enter" => Some(Key::Enter),
                        "Backspace" => Some(Key::Backspace),
                        "Delete" => Some(Key::Delete),
                        "ArrowLeft" => Some(Key::Left),
                        "ArrowRight" => Some(Key::Right),
                        "ArrowUp" => Some(Key::Up),
                        "ArrowDown" => Some(Key::Down),
                        "Home" => Some(Key::Home),
                        "End" => Some(Key::End),
                        "PageUp" => Some(Key::PageUp),
                        "PageDown" => Some(Key::PageDown),
                        "Escape" => Some(Key::Escape),
                        "Tab" => Some(Key::Tab),
                        _ => None,
                    };
                    if let Some(k) = k {
                        self.app.on_key(k, m);
                    }
                }
                "shortcut" => {
                    if let Some(c) = op.get("c").and_then(Json::as_str).and_then(|c| c.chars().next()) {
                        let mut buf = [0u8; 4];
                        self.app.on_shortcut(c.encode_utf8(&mut buf), m);
                    }
                }
                _ => {}
            }
        }
        let mut copy = Json::Null;
        for e in std::mem::take(&mut self.app.effects) {
            match e {
                Effect::Copy(s) => copy = Json::Str(s),
                Effect::Open(p) => crate::osshell::open(&p),
                Effect::Reveal(p) => crate::osshell::reveal(&p),
                Effect::Terminal(p) => crate::osshell::terminal(&p),
                Effect::Launch(d, c) => {
                    if let Err(err) = crate::osshell::launch(&d, &c) {
                        self.app.toast(format!("Launch failed: {err}"));
                    }
                }
                Effect::Paste | Effect::Quit => {}
            }
        }
        self.app.dirty = true;
        Response::json(Json::obj(vec![("copy", copy), ("animating", Json::Bool(self.app.animating()))]).to_pretty())
    }
}

// ─────────────────────────── helpers ───────────────────────────

fn load_history(p: &Path) -> Vec<(String, Vec<(String, f64)>)> {
    let Ok(t) = std::fs::read_to_string(p) else { return Vec::new() };
    t.lines()
        .filter_map(|l| json::parse(l).ok())
        .filter_map(|j| {
            let project = j.get("project")?.as_str()?.to_string();
            let m = match j.get("metrics") {
                Some(Json::Obj(kv)) => kv.iter().filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n))).collect(),
                _ => Vec::new(),
            };
            Some((project, m))
        })
        .collect()
}

fn git(dir: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(["-C", &dir.to_string_lossy()])
        .args(args)
        .env("PATH", flow::child_path())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).chars().take(6000).collect())
        .unwrap_or_default()
}

/// `git status --short` for a prompt: tracked changes listed (sources
/// first, at most 30), untracked files counted per top-level folder.
pub fn summarize_status(s: &str) -> String {
    let (mut src, mut other, mut untracked): (Vec<&str>, Vec<&str>, Vec<(String, usize)>) = (Vec::new(), Vec::new(), Vec::new());
    for l in s.lines().filter(|l| l.len() > 3) {
        let path = l[3..].trim();
        if l.starts_with("??") {
            let top = path.split('/').next().unwrap_or(path).to_string();
            match untracked.iter_mut().find(|(t, _)| *t == top) {
                Some(e) => e.1 += 1,
                None => untracked.push((top, 1)),
            }
        } else if ["artifacts/", "dist", "target/", "node_modules/"].iter().any(|p| path.starts_with(p)) || path.ends_with(".lock") || path.ends_with(".png") {
            other.push(l);
        } else {
            src.push(l);
        }
    }
    let mut out = String::new();
    for l in src.iter().take(30) {
        out.push_str(l);
        out.push('\n');
    }
    if src.len() > 30 {
        out.push_str(&format!("… {} more source changes\n", src.len() - 30));
    }
    if !other.is_empty() {
        out.push_str(&format!("{} generated/artifact files modified (artifacts, builds, locks, images)\n", other.len()));
    }
    if !untracked.is_empty() {
        untracked.sort_by(|a, b| b.1.cmp(&a.1));
        let parts: Vec<String> = untracked.iter().take(8).map(|(t, n)| format!("{t} ({n})")).collect();
        out.push_str(&format!("untracked: {}\n", parts.join(", ")));
    }
    out
}

/// Words that identify an element in source code: id, classes, framework
/// component names, data-/aria attributes, and the longer words of its text.
pub fn element_terms(elements: &[Json]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for e in elements {
        let mut add = |t: &str| {
            let t = t.trim().to_lowercase();
            if t.len() >= 3 && t.len() <= 40 && !terms.contains(&t) && !matches!(t.as_str(), "div" | "span" | "the" | "and" | "button" | "true" | "false") {
                terms.push(t);
            }
        };
        add(e.get("id").and_then(Json::as_str).unwrap_or(""));
        if let Some(Json::Arr(c)) = e.get("classes") {
            c.iter().filter_map(Json::as_str).for_each(&mut add);
        }
        if let Some(Json::Arr(c)) = e.get("components") {
            c.iter().filter_map(Json::as_str).for_each(&mut add);
        }
        if let Some(Json::Obj(a)) = e.get("attrs") {
            for (k, v) in a {
                if k.starts_with("data-") || k == "aria-label" || k == "name" {
                    if let Some(v) = v.as_str() {
                        add(v);
                    }
                }
            }
        }
        for w in e.get("text").and_then(Json::as_str).unwrap_or("").split_whitespace().take(6) {
            if w.chars().count() >= 4 {
                add(w.trim_matches(|c: char| !c.is_alphanumeric()));
            }
        }
    }
    terms.truncate(12);
    terms
}

const SKIP: [&str; 12] = ["node_modules", ".git", "dist", "target", "artifacts", ".cache", "vendor", "build", ".next", ".nuxt", "coverage", ".venv"];
const TEXT_EXT: [&str; 16] = ["ts", "tsx", "js", "jsx", "mjs", "css", "scss", "html", "vue", "svelte", "rs", "py", "json", "md", "glsl", "wgsl"];

/// Source files of a project for retrieval (bounded).
pub fn project_files(root: &Path) -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                // build outputs (dist, dist-foo) duplicate the sources they came from
                if depth < 8 && !name.starts_with('.') && !name.starts_with("dist") && !SKIP.contains(&name.as_str()) {
                    stack.push((p, depth + 1));
                }
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| TEXT_EXT.contains(&x)) {
                out.push((out.len() as u32, p));
                if out.len() >= 5000 {
                    return out;
                }
            }
        }
    }
    out
}

const ASK_SYSTEM: &str = "You are the Zorganic visual-prompt assistant. The user pointed at elements of their running app (screenshot attached, with their drawings). Use the element parameters and the source candidates to say exactly which file and lines to change and how. Be concrete and brief.";

fn ask_with_image(cfg: &ai::AiConfig, key: Option<String>, md: &str, png: Option<&[u8]>) -> Result<String, String> {
    let (url, headers, secret_hdr, _) = ai::build_chat(cfg, ASK_SYSTEM, md)?;
    let img = png.map(http::base64_encode);
    let body = match cfg.provider {
        ai::Provider::Anthropic => {
            let mut content = Vec::new();
            if let Some(b) = &img {
                content.push(Json::obj(vec![("type", Json::str("image")), ("source", Json::obj(vec![("type", Json::str("base64")), ("media_type", Json::str("image/png")), ("data", Json::str(b))]))]));
            }
            content.push(Json::obj(vec![("type", Json::str("text")), ("text", Json::str(md))]));
            Json::obj(vec![("model", Json::str(&cfg.model)), ("max_tokens", Json::Num(1500.0)), ("system", Json::str(ASK_SYSTEM)), ("messages", Json::Arr(vec![Json::obj(vec![("role", Json::str("user")), ("content", Json::Arr(content))])]))])
        }
        ai::Provider::OpenAi => {
            let mut content = vec![Json::obj(vec![("type", Json::str("text")), ("text", Json::str(md))])];
            if let Some(b) = &img {
                content.push(Json::obj(vec![("type", Json::str("image_url")), ("image_url", Json::obj(vec![("url", Json::Str(format!("data:image/png;base64,{b}")))]))]));
            }
            Json::obj(vec![
                ("model", Json::str(&cfg.model)),
                ("max_tokens", Json::Num(1500.0)),
                ("messages", Json::Arr(vec![Json::obj(vec![("role", Json::str("system")), ("content", Json::str(ASK_SYSTEM))]), Json::obj(vec![("role", Json::str("user")), ("content", Json::Arr(content))])])),
            ])
        }
        _ => Json::obj(vec![("system", Json::str(ASK_SYSTEM)), ("query", Json::str(md)), ("model", Json::str(&cfg.model))]),
    };
    let out = ai::http_post(&url, &headers, key.map(|k| format!("{secret_hdr}{k}")), &body.to_pretty(), 120)?;
    ai::parse_answer(cfg.provider, &out)
}

/// Test/automation entry: a server over a fixed root, no sockets, no disk.
/// Projects are detected next to `root` (its parent folder).
pub fn offline(paths: Paths, root: PathBuf, port: u16) -> Result<Server, String> {
    let name = root.file_name().map_or_else(|| "Root".to_string(), |n| n.to_string_lossy().into_owned());
    let app = App::with_roots(paths, SystemSpecs::probe(), false, vec![(name, root.clone(), Category::Storage)]).map_err(|e| e.to_string())?;
    let parent = root.parent().map(Path::to_path_buf);
    Ok(Server::new(app, "t0k3n".into(), port, port + 1, Arc::new(AtomicU16::new(0)), false, false, parent))
}

impl Server {
    /// Block until the index settles (tests).
    pub fn settle(&mut self, timeout: Duration) {
        let t0 = Instant::now();
        while self.indexing() && t0.elapsed() < timeout {
            if self.pump() == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        self.pump();
    }

    /// Pump until no run is active (tests).
    pub fn wait_runs(&mut self, timeout: Duration) {
        let t0 = Instant::now();
        while self.runs.iter().any(|r| matches!(r.status.as_str(), "queued" | "running")) && t0.elapsed() < timeout {
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.pump();
    }

    pub fn tree(&self) -> &Tree {
        &self.app.tree
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn user(&self) -> &str {
        &self.user
    }
}
