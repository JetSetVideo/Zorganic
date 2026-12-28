//! Hub — one place for everything the owner pays for, runs on, and stores.
//!
//! * **Accounts**: websites, subscriptions and API keys (registry.json, user
//!   editable) joined with real usage from Hermes (`~/.hermes/state.db`,
//!   `session_model_usage`): tokens, calls, cost and a 30-day series per
//!   provider and model. Key *names* are read from `~/.hermes/.env`; values never.
//! * **Machines**: this machine (CPU, RAM, GPU, local model stacks) plus
//!   remote machines (e.g. the Mac M1) probed over `ssh -o BatchMode=yes`.
//! * **Assets**: where project media lives (OneDrive, Google Drive, SSDs,
//!   hard drives) with sizes and last change, grouped into collections.
//! * **Repos**: every GitHub repo with its last push, matched to the local clone.
//! * **Duo**: two Hermes agents that talk turn by turn. Each has its own
//!   space folder; each may write into the other's `inbox/`; both share
//!   `shared/`. Files that land in your inbox are shown to you next turn.
//! * **Templates**: pre-written messages per project that launch a Duo or a
//!   solo agent; "Improve" asks an agent to rewrite one, keeping the original.
//!
//! Everything slow runs on a thread and writes a cache file; HTTP handlers
//! only read caches, so the single-threaded server never blocks.

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

fn hermes_home() -> PathBuf {
    std::env::var("HERMES_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".hermes"))
}

fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn n(v: f64) -> Json {
    Json::Num(v)
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::obj(pairs)
}

fn read_json(p: &Path) -> Option<Json> {
    json::parse(&fs::read_to_string(p).ok()?).ok()
}

fn write_json(p: &Path, j: &Json) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = p.with_extension("tmp");
    if fs::write(&tmp, j.to_pretty()).is_ok() {
        let _ = fs::rename(&tmp, p);
    }
}

fn str_of<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

/// Run a command with a wall-clock limit; returns stdout on success.
pub fn run_cmd(bin: &str, args: &[&str], secs: u64) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .env("PATH", crate::flow::child_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Read while it runs: a child that fills the pipe would never exit.
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
        buf
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed().as_secs() >= secs => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    };
    let out = reader.join().ok()?;
    status.success().then(|| String::from_utf8_lossy(&out).into_owned())
}

// ═══════════════════════════════ shared state ═══════════════════════════════

struct Hub {
    root: PathBuf,
    busy: BTreeMap<String, u64>, // background job name → started
}

fn hub() -> &'static Mutex<Option<Hub>> {
    static H: OnceLock<Mutex<Option<Hub>>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(None))
}

fn dir() -> PathBuf {
    hub().lock().ok().and_then(|h| h.as_ref().map(|h| h.root.clone())).unwrap_or_else(|| home().join(".local/share/Zorganic/hub"))
}

pub fn init(data_root: &Path) {
    let root = data_root.join("hub");
    let _ = fs::create_dir_all(root.join("duo"));
    if let Ok(mut g) = hub().lock() {
        *g = Some(Hub { root: root.clone(), busy: BTreeMap::new() });
    }
    if !root.join("registry.json").exists() {
        write_json(&root.join("registry.json"), &default_registry());
    } else if let Some(mut reg) = read_json(&root.join("registry.json")) {
        if migrate_registry(&mut reg) {
            write_json(&root.join("registry.json"), &reg);
        }
    }
    if !root.join("templates.json").exists() {
        write_json(&root.join("templates.json"), &default_templates());
    }
    // Any duo left "running" by a crash is marked stopped.
    for d in list_duos() {
        if str_of(&d, "status") == "running" {
            let id = str_of(&d, "id").to_string();
            update_duo(&id, |m| set(m, "status", s("stopped")));
        }
    }
}

/// Start a background job once; `f` writes its own cache file.
fn spawn_job(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    {
        let Ok(mut g) = hub().lock() else { return false };
        let Some(h) = g.as_mut() else { return false };
        if h.busy.contains_key(name) {
            return false;
        }
        h.busy.insert(name.to_string(), now());
    }
    let name = name.to_string();
    std::thread::spawn(move || {
        f();
        if let Ok(mut g) = hub().lock() {
            if let Some(h) = g.as_mut() {
                h.busy.remove(&name);
            }
        }
    });
    true
}

fn busy(name: &str) -> bool {
    hub().lock().ok().and_then(|g| g.as_ref().map(|h| h.busy.contains_key(name))).unwrap_or(false)
}

/// Cached JSON with a max age; stale or forced → refresh in the background
/// and return what we have (with `refreshing: true`).
fn cached(name: &str, max_age: u64, force: bool, build: fn() -> Json) -> Json {
    let p = dir().join(format!("{name}.json"));
    let have = read_json(&p);
    let age = have.as_ref().and_then(|j| j.get("generated_at")).and_then(Json::as_f64).map(|t| now().saturating_sub(t as u64)).unwrap_or(u64::MAX);
    if force || age > max_age {
        let p2 = p.clone();
        spawn_job(name, move || {
            let mut j = build();
            set(&mut j, "generated_at", n(now() as f64));
            write_json(&p2, &j);
        });
    }
    let mut out = have.unwrap_or_else(|| obj(vec![("pending", Json::Bool(true))]));
    set(&mut out, "refreshing", Json::Bool(busy(name)));
    out
}

pub fn set(j: &mut Json, k: &str, v: Json) {
    if let Json::Obj(pairs) = j {
        if let Some(p) = pairs.iter_mut().find(|p| p.0 == k) {
            p.1 = v;
        } else {
            pairs.push((k.to_string(), v));
        }
    }
}

// ═══════════════════════════════ registry ═══════════════════════════════

fn entry(kind: &str, name: &str, url: &str, plan: &str, provider: &str, env: &str, notes: &str) -> Json {
    obj(vec![
        ("id", s(&crate::missions::slug(name))),
        ("kind", s(kind)),
        ("name", s(name)),
        ("url", s(url)),
        ("plan", s(plan)),
        ("cost_month", n(0.0)),
        ("currency", s("EUR")),
        ("renews", s("")),
        ("provider", s(provider)),
        ("env", s(env)),
        ("machine", s("")),
        ("function", s(function_of(name, kind))),
        ("notes", s(notes)),
    ])
}

/// Name fragment → what the service does for the owner (the FUNCTION tag the
/// UI shows with an icon). First match wins; machines by kind.
const FUNCTIONS: &[(&str, &str)] = &[
    ("notion", "notes"),
    ("telegram", "messaging"),
    ("github", "code"),
    ("onedrive", "storage"),
    ("google drive", "storage"),
    ("vercel", "hosting"),
    ("personal site", "hosting"),
    ("claude", "llm"),
    ("anthropic", "llm"),
    ("opencode", "llm"),
    ("openrouter", "llm"),
    ("gemini", "llm"),
];

pub fn function_of(name: &str, kind: &str) -> &'static str {
    if kind == "machine" {
        return "machine";
    }
    let l = name.to_lowercase();
    FUNCTIONS.iter().find(|(k, _)| l.contains(k)).map_or("other", |(_, f)| f)
}

/// Fill missing `function` tags and fix contract kinds by name (OpenCode Go
/// is a monthly subscription). Returns true when something changed.
fn migrate_registry(reg: &mut Json) -> bool {
    let mut changed = false;
    if let Json::Obj(pairs) = reg {
        if let Some((_, Json::Arr(items))) = pairs.iter_mut().find(|p| p.0 == "entries") {
            for e in items.iter_mut() {
                let name = str_of(e, "name").to_string();
                let kind = str_of(e, "kind").to_string();
                if str_of(e, "function").is_empty() {
                    set(e, "function", s(function_of(&name, &kind)));
                    changed = true;
                }
                if name.to_lowercase().contains("opencode go") && kind != "subscription" {
                    set(e, "kind", s("subscription"));
                    changed = true;
                }
            }
        }
    }
    changed
}

fn default_registry() -> Json {
    let host = run_cmd("hostname", &[], 2).unwrap_or_default().trim().to_string();
    Json::obj(vec![
        (
            "entries",
            Json::Arr(vec![
                entry("subscription", "Claude (Anthropic)", "https://claude.ai/settings/usage", "Max 20×", "claude-subscription", "ANTHROPIC_TOKEN", "Used by Hermes + Claude Code. Live limits in the plan meter."),
                entry("subscription", "OpenCode Go", "https://opencode.ai", "Go", "opencode-go", "OPENCODE_GO_API_KEY", "GLM / Kimi / DeepSeek Pro via Hermes fallback."),
                entry("api", "OpenCode Zen", "https://opencode.ai/zen", "pay-as-you-go + free models", "opencode-zen", "OPENCODE_ZEN_API_KEY", ""),
                entry("api", "OpenRouter", "https://openrouter.ai/settings/credits", "credits", "openrouter", "OPENROUTER_API_KEY", ""),
                entry("api", "Google Gemini", "https://aistudio.google.com/usage", "API", "gemini", "GOOGLE_API_KEY", ""),
                entry("api", "Anthropic API", "https://console.anthropic.com/settings/usage", "API", "anthropic", "ANTHROPIC_API_KEY", ""),
                entry("api", "Notion", "https://www.notion.so", "workspace", "", "NOTION_API_KEY", "Grancia wiki, Eunonymous GDD."),
                entry("api", "Telegram bot", "https://t.me", "bot", "", "TELEGRAM_BOT_TOKEN", "Hermes gateway."),
                entry("subscription", "GitHub", "https://github.com/JetSetVideo", "", "", "", "Account JetSetVideo (gh CLI logged in)."),
                entry("subscription", "OneDrive", "https://onedrive.live.com", "", "", "", "Synced to ~/OneDrive; rclone remote OneDrive:"),
                entry("subscription", "Google Drive", "https://drive.google.com", "", "", "", "Not mounted on Ubuntu yet: `rclone config` → new remote 'gdrive'."),
                entry("website", "Personal site (page_perso)", "https://maximilien-pelletier.vercel.app", "Vercel", "", "", "Repo JetSetVideo/page_perso → ~/Desktop/page_perso"),
                entry("website", "Vercel dashboard", "https://vercel.com/dashboard", "", "", "", "Hosts the personal site."),
                obj(vec![("id", s("mac-m1")), ("kind", s("machine")), ("name", s("Mac M1")), ("url", s("")), ("plan", s("")), ("ssh", s("")), ("function", s("machine")), ("notes", s("Set ssh to user@host (key auth) so Zorganic can see its models and Hermes config."))]),
                obj(vec![("id", s("this-pc")), ("kind", s("machine")), ("name", s(&format!("Ubuntu PC ({host})"))), ("url", s("")), ("plan", s("")), ("ssh", s("local")), ("function", s("machine")), ("notes", s("RTX 3070 8 GB."))]),
            ]),
        ),
        (
            "collections",
            Json::Arr(vec![
                collection("Bitcoin movie", &["~/OneDrive/InternetProphet", "~/OneDrive/bitcoinbook-second_edition_print2"], &[]),
                collection("Family movie (Louis-Robert Pelletier)", &["~/OneDrive/LouisRobertPelletier", "~/OneDrive/Images/Famille", "~/OneDrive/Personnel/Famille"], &[]),
                collection("Video games", &["~/OneDrive/Eunonymous", "~/OneDrive/ArtNonymous", "~/OneDrive/GamesProjects"], &["~/Desktop/Eunonymous-TCG", "~/Desktop/DarkestLight", "~/Desktop/DarkestLight2"]),
                collection("Media software (ArsTechnicAI)", &["/mnt/ssd/comfyui-models", "~/Documents/StemDeck"], &["~/Desktop/ArsTechnicAI", "~/Desktop/ArsTechnicAI-Server", "~/stemdeck", "~/voicebox"]),
                collection("Trading", &["~/OneDrive/AppFinance", "~/OneDrive/Strades", "~/OneDrive/Strades_info"], &["~/Desktop/jev-trader", "~/Desktop/Strades-nuxtjs"]),
                collection("Personal website", &["~/OneDrive/Images"], &["~/Desktop/page_perso"]),
            ]),
        ),
    ])
}

fn collection(name: &str, assets: &[&str], code: &[&str]) -> Json {
    obj(vec![
        ("id", s(&crate::missions::slug(name))),
        ("name", s(name)),
        ("assets", Json::Arr(assets.iter().map(|a| s(a)).collect())),
        ("code", Json::Arr(code.iter().map(|a| s(a)).collect())),
    ])
}

fn registry() -> Json {
    read_json(&dir().join("registry.json")).unwrap_or_else(default_registry)
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(r) => home().join(r),
        None => PathBuf::from(p),
    }
}

/// Upsert or delete a registry entry/collection.
pub fn registry_post(j: &Json) -> Result<Json, String> {
    let list = str_of(j, "list");
    let list = if list == "collections" { "collections" } else { "entries" };
    let mut reg = registry();
    let id = str_of(j, "id").to_string();
    let Some(Json::Arr(items)) = (match &mut reg {
        Json::Obj(p) => p.iter_mut().find(|p| p.0 == list).map(|p| &mut p.1),
        _ => None,
    }) else {
        return Err("bad registry".into());
    };
    if j.get("delete").and_then(Json::as_bool) == Some(true) {
        items.retain(|e| str_of(e, "id") != id);
    } else {
        let Some(Json::Obj(fields)) = j.get("item") else { return Err("item{} required".into()) };
        let name = fields.iter().find(|f| f.0 == "name").and_then(|f| f.1.as_str()).unwrap_or("").trim().to_string();
        if name.is_empty() || name.len() > 120 {
            return Err("name required (≤120 chars)".into());
        }
        let id = if id.is_empty() { crate::missions::slug(&name) } else { id };
        let mut e = items.iter().find(|e| str_of(e, "id") == id).cloned().unwrap_or_else(|| obj(vec![("id", s(&id))]));
        for (k, v) in fields {
            if k != "id" && matches!(v, Json::Str(_) | Json::Num(_) | Json::Bool(_) | Json::Arr(_)) {
                set(&mut e, k, v.clone());
            }
        }
        if let Some(slot) = items.iter_mut().find(|e| str_of(e, "id") == id) {
            *slot = e;
        } else {
            items.push(e);
        }
    }
    write_json(&dir().join("registry.json"), &reg);
    Ok(reg)
}

// ═══════════════════════════════ accounts + usage ═══════════════════════════════

pub(crate) fn sqlite_json(sql: &str) -> Json {
    let db = hermes_home().join("state.db");
    if !db.is_file() {
        return Json::Arr(vec![]);
    }
    let a = db.to_string_lossy().into_owned();
    run_cmd("sqlite3", &["-readonly", "-json", &a, sql], 20).and_then(|t| json::parse(t.trim()).ok()).unwrap_or(Json::Arr(vec![]))
}

fn env_names() -> Vec<String> {
    let text = fs::read_to_string(hermes_home().join(".env")).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let l = l.trim().strip_prefix("export ").unwrap_or(l.trim());
            if l.starts_with('#') {
                return None;
            }
            let (k, v) = l.split_once('=')?;
            (!v.trim().trim_matches('"').is_empty()).then(|| k.trim().to_string())
        })
        .collect()
}

/// Hermes' configured default + fallbacks (tiny YAML subset: the keys we need).
pub fn hermes_models() -> Json {
    let text = fs::read_to_string(hermes_home().join("config.yaml")).unwrap_or_default();
    let mut default = (String::new(), String::new());
    let mut fallbacks = Vec::new();
    let mut section = "";
    let mut cur: Option<(String, String)> = None;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.starts_with('-') {
            if let Some(c) = cur.take() {
                fallbacks.push(c);
            }
            section = if line.starts_with("model:") { "model" } else if line.starts_with("fallback_providers:") { "fb" } else { "" };
            continue;
        }
        let t = line.trim();
        let val = |k: &str| t.strip_prefix(k).map(|v| v.trim().trim_matches('\'').trim_matches('"').to_string());
        match section {
            "model" => {
                if let Some(v) = val("default:") {
                    default.0 = v;
                } else if let Some(v) = val("provider:") {
                    default.1 = v;
                }
            }
            "fb" => {
                let t2 = t.strip_prefix("- ").unwrap_or(t);
                if t.starts_with("- ") {
                    if let Some(c) = cur.take() {
                        fallbacks.push(c);
                    }
                    cur = Some((String::new(), String::new()));
                }
                if let Some(c) = cur.as_mut() {
                    if let Some(v) = t2.strip_prefix("provider:") {
                        c.1 = v.trim().to_string();
                    } else if let Some(v) = t2.strip_prefix("model:") {
                        c.0 = v.trim().to_string();
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(c) = cur.take() {
        fallbacks.push(c);
    }
    obj(vec![
        ("default", obj(vec![("model", s(&default.0)), ("provider", s(&default.1))])),
        ("fallbacks", Json::Arr(fallbacks.iter().map(|(m, p)| obj(vec![("model", s(m)), ("provider", s(p))])).collect())),
    ])
}

fn build_usage() -> Json {
    let since = now().saturating_sub(30 * 86400);
    let by_model = sqlite_json(
        "select billing_provider as provider, model, count(distinct session_id) as sessions, sum(api_call_count) as calls, \
         sum(input_tokens) as input, sum(output_tokens) as output, sum(cache_read_tokens) as cache_read, \
         sum(estimated_cost_usd) as est_cost, sum(actual_cost_usd) as cost, max(coalesce(last_seen, first_seen)) as last_seen \
         from session_model_usage group by 1, 2 order by last_seen desc",
    );
    let daily = sqlite_json(&format!(
        "select billing_provider as provider, cast((coalesce(last_seen, first_seen) / 86400) as int) as day, \
         sum(input_tokens + output_tokens) as tokens, sum(api_call_count) as calls \
         from session_model_usage where coalesce(last_seen, first_seen) >= {since} group by 1, 2 order by 2"
    ));
    let sources = sqlite_json("select source, count(*) as sessions, max(started_at) as last from sessions group by 1 order by 2 desc");
    obj(vec![("by_model", by_model), ("daily", daily), ("sources", sources), ("hermes", hermes_models())])
}

pub fn accounts(force: bool) -> Json {
    let usage = cached("usage", 300, force, build_usage);
    let keys = env_names();
    let mut reg = registry();
    // Attach usage totals and key presence to each entry.
    if let Some(Json::Arr(items)) = reg.get("entries").cloned().map(|e| e) {
        let rows: Vec<Json> = match usage.get("by_model") {
            Some(Json::Arr(r)) => r.clone(),
            _ => vec![],
        };
        let enriched: Vec<Json> = items
            .into_iter()
            .map(|mut e| {
                let prov = str_of(&e, "provider").to_string();
                let env = str_of(&e, "env").to_string();
                if !env.is_empty() {
                    set(&mut e, "key_present", Json::Bool(keys.iter().any(|k| *k == env)));
                }
                if !prov.is_empty() {
                    let mine: Vec<&Json> = rows.iter().filter(|r| str_of(r, "provider").contains(&prov)).collect();
                    let sum = |k: &str| mine.iter().filter_map(|r| r.get(k).and_then(Json::as_f64)).sum::<f64>();
                    let last = mine.iter().filter_map(|r| r.get("last_seen").and_then(Json::as_f64)).fold(0.0, f64::max);
                    set(&mut e, "usage", obj(vec![
                        ("sessions", n(sum("sessions"))),
                        ("calls", n(sum("calls"))),
                        ("input", n(sum("input"))),
                        ("output", n(sum("output"))),
                        ("cost", n(sum("cost").max(sum("est_cost")))),
                        ("last_seen", n(last)),
                        ("models", Json::Arr(mine.iter().map(|r| s(str_of(r, "model"))).collect())),
                    ]));
                }
                e
            })
            .collect();
        set(&mut reg, "entries", Json::Arr(enriched));
    }
    set(&mut reg, "usage", usage);
    set(&mut reg, "key_names", Json::Arr(keys.iter().map(|k| s(k)).collect()));
    reg
}

// ═══════════════════════════════ machines ═══════════════════════════════

fn dir_size_gb(p: &Path) -> f64 {
    let a = p.to_string_lossy().into_owned();
    run_cmd("du", &["-sb", "--", &a], 60).and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok()).map(|b| b / 1e9).unwrap_or(0.0)
}

fn local_model_stacks() -> Vec<Json> {
    let h = home();
    let mut out = Vec::new();
    // ComfyUI: model files per category.
    let comfy = h.join("ComfyUI/models");
    if comfy.is_dir() {
        let mut cats = Vec::new();
        for c in ["diffusion_models", "checkpoints", "loras", "text_encoders", "vae", "unet", "clip", "controlnet", "upscale_models"] {
            let d = comfy.join(c);
            let files: Vec<String> = fs::read_dir(&d)
                .map(|it| {
                    it.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|f| [".safetensors", ".gguf", ".ckpt", ".pt", ".pth", ".bin"].iter().any(|x| f.ends_with(x)))
                        .collect()
                })
                .unwrap_or_default();
            if !files.is_empty() {
                cats.push(obj(vec![("category", s(c)), ("files", Json::Arr(files.iter().take(40).map(|f| s(f)).collect()))]));
            }
        }
        out.push(obj(vec![("stack", s("ComfyUI")), ("path", s(&comfy.to_string_lossy())), ("endpoint", s("http://127.0.0.1:8188")), ("models", Json::Arr(cats))]));
    }
    if let Some(t) = run_cmd("ollama", &["list"], 5) {
        let models: Vec<Json> = t.lines().skip(1).filter_map(|l| l.split_whitespace().next()).map(s).collect();
        out.push(obj(vec![("stack", s("Ollama")), ("endpoint", s("http://127.0.0.1:11434")), ("models", Json::Arr(models))]));
    }
    for (name, path, ep, note) in [
        ("VoxCPM2 (TTS)", "VoxCPM", "http://127.0.0.1:8808", "HF model cached"),
        ("StemDeck (demucs htdemucs_6s)", "stemdeck", "http://127.0.0.1:8000", "stem separation"),
        ("Voicebox (TTS studio)", "voicebox", "", "desktop app"),
        ("llama.cpp", "llama.cpp", "", "GGUF"),
    ] {
        if h.join(path).is_dir() {
            out.push(obj(vec![("stack", s(name)), ("path", s(&h.join(path).to_string_lossy())), ("endpoint", s(ep)), ("models", Json::Arr(vec![s(note)]))]));
        }
    }
    out
}

fn probe_local() -> Json {
    let host = run_cmd("hostname", &[], 2).unwrap_or_default().trim().to_string();
    let os = fs::read_to_string("/etc/os-release").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))).unwrap_or_else(|| std::env::consts::OS.into());
    let cpu = fs::read_to_string("/proc/cpuinfo").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("model name").and_then(|v| v.split_once(':')).map(|v| v.1.trim().to_string()))).unwrap_or_default();
    let mem = fs::read_to_string("/proc/meminfo").ok().and_then(|t| t.lines().next().and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())).map(|kb| kb / 1048576.0).unwrap_or(0.0);
    let gpu = run_cmd("nvidia-smi", &["--query-gpu=name,memory.total,memory.used,utilization.gpu", "--format=csv,noheader"], 5).unwrap_or_default().trim().to_string();
    let disks = run_cmd("df", &["-B1", "--output=target,size,used", "-x", "tmpfs", "-x", "squashfs", "-x", "overlay", "-x", "efivarfs", "-x", "devtmpfs"], 5)
        .map(|t| {
            t.lines()
                .skip(1)
                .filter_map(|l| {
                    let p: Vec<&str> = l.split_whitespace().collect();
                    (p.len() == 3 && !p[0].starts_with("/boot") && !p[0].starts_with("/sys")).then(|| obj(vec![("mount", s(p[0])), ("size_gb", n(p[1].parse::<f64>().unwrap_or(0.0) / 1e9)), ("used_gb", n(p[2].parse::<f64>().unwrap_or(0.0) / 1e9))]))
                })
                .collect()
        })
        .unwrap_or_default();
    obj(vec![
        ("id", s("this-pc")),
        ("name", s(&format!("Ubuntu PC ({host})"))),
        ("reachable", Json::Bool(true)),
        ("os", s(&os)),
        ("cpu", s(&cpu)),
        ("ram_gb", n((mem * 10.0).round() / 10.0)),
        ("gpu", s(&gpu)),
        ("disks", Json::Arr(disks)),
        ("hermes", hermes_models()),
        ("local_models", Json::Arr(local_model_stacks())),
        ("agents", Json::Arr(["hermes", "claude", "codex", "opencode", "gemini"].iter().filter(|b| crate::missions::find_bin(b).is_some()).map(|b| s(b)).collect())),
    ])
}

/// A remote machine over ssh (key auth only, 5 s timeout, read-only probes).
fn probe_ssh(id: &str, name: &str, target: &str) -> Json {
    let script = "uname -sm; sysctl -n machdep.cpu.brand_string 2>/dev/null || grep -m1 'model name' /proc/cpuinfo; \
                  (sysctl -n hw.memsize 2>/dev/null || awk '/MemTotal/{print $2*1024}' /proc/meminfo); \
                  echo ---HERMES; grep -A3 -E '^(model|fallback_providers):' ~/.hermes/config.yaml 2>/dev/null; \
                  echo ---OLLAMA; (ollama list 2>/dev/null || /usr/local/bin/ollama list 2>/dev/null) | tail -n +2 | awk '{print $1}'; \
                  echo ---LMSTUDIO; ls ~/.lmstudio/models 2>/dev/null ~/.cache/lm-studio/models 2>/dev/null; \
                  echo ---AGENTS; for b in hermes claude codex opencode gemini; do command -v $b >/dev/null 2>&1 && echo $b; done";
    let out = run_cmd("ssh", &["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "StrictHostKeyChecking=accept-new", target, script], 20);
    let Some(t) = out else {
        return obj(vec![("id", s(id)), ("name", s(name)), ("ssh", s(target)), ("reachable", Json::Bool(false)), ("error", s("ssh failed (needs key auth: ssh-copy-id, and Remote Login enabled on the Mac)"))]);
    };
    let mut sec = "head";
    let (mut head, mut herm, mut oll, mut lms, mut ag) = (vec![], vec![], vec![], vec![], vec![]);
    for l in t.lines() {
        match l {
            "---HERMES" => sec = "h",
            "---OLLAMA" => sec = "o",
            "---LMSTUDIO" => sec = "l",
            "---AGENTS" => sec = "a",
            _ => match sec {
                "head" => head.push(l.to_string()),
                "h" => herm.push(s(l.trim())),
                "o" => oll.push(s(l.trim())),
                "l" => lms.push(s(l.trim())),
                _ => ag.push(s(l.trim())),
            },
        }
    }
    let ram = head.get(2).and_then(|v| v.trim().parse::<f64>().ok()).map(|b| b / 1073741824.0).unwrap_or(0.0);
    obj(vec![
        ("id", s(id)),
        ("name", s(name)),
        ("ssh", s(target)),
        ("reachable", Json::Bool(true)),
        ("os", s(head.first().map(String::as_str).unwrap_or(""))),
        ("cpu", s(head.get(1).map(String::as_str).unwrap_or(""))),
        ("ram_gb", n((ram * 10.0).round() / 10.0)),
        ("hermes_raw", Json::Arr(herm)),
        ("local_models", Json::Arr(vec![obj(vec![("stack", s("Ollama")), ("models", Json::Arr(oll))]), obj(vec![("stack", s("LM Studio")), ("models", Json::Arr(lms))])])),
        ("agents", Json::Arr(ag)),
    ])
}

fn build_machines() -> Json {
    let mut list = vec![probe_local()];
    if let Some(Json::Arr(es)) = registry().get("entries") {
        for e in es.iter().filter(|e| str_of(e, "kind") == "machine") {
            let ssh = str_of(e, "ssh");
            match ssh {
                "local" => {}
                "" => list.push(obj(vec![("id", s(str_of(e, "id"))), ("name", s(str_of(e, "name"))), ("reachable", Json::Bool(false)), ("error", s("no ssh target set — edit it in Accounts"))])),
                t => list.push(probe_ssh(str_of(e, "id"), str_of(e, "name"), t)),
            }
        }
    }
    obj(vec![("machines", Json::Arr(list))])
}

pub fn machines(force: bool) -> Json {
    cached("machines", 900, force, build_machines)
}

// ═══════════════════════════════ assets ═══════════════════════════════

fn latest_mtime(p: &Path, depth: u8, budget: &mut usize) -> u64 {
    let Ok(md) = fs::symlink_metadata(p) else { return 0 };
    let mut t = md.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    if md.is_dir() && depth > 0 {
        if let Ok(it) = fs::read_dir(p) {
            for e in it.flatten() {
                if *budget == 0 {
                    break;
                }
                // git status touches .git/index; build dirs churn — neither is "your" change.
                let name = e.file_name();
                if matches!(name.to_str(), Some(".git" | "node_modules" | "target" | ".next" | "__pycache__" | ".venv" | "venv")) {
                    continue;
                }
                *budget -= 1;
                t = t.max(latest_mtime(&e.path(), depth - 1, budget));
            }
        }
    }
    t
}

fn describe_path(p: &str) -> Json {
    describe_path_opt(p, true)
}

fn describe_path_opt(p: &str, measure: bool) -> Json {
    let pb = expand(p);
    let exists = pb.exists();
    let mut budget = 4000;
    let (size, last, count) = if exists {
        let c = fs::read_dir(&pb).map(|it| it.count()).unwrap_or(0);
        (if measure { dir_size_gb(&pb) } else { 0.0 }, latest_mtime(&pb, 3, &mut budget), c)
    } else {
        (0.0, 0, 0)
    };
    let (git_branch, git_last, dirty) = if pb.join(".git").exists() {
        let a = pb.to_string_lossy().into_owned();
        let last = run_cmd("git", &["-C", &a, "-c", "core.fsmonitor=false", "log", "-1", "--format=%ct|%s"], 5).unwrap_or_default();
        let br = run_cmd("git", &["-C", &a, "rev-parse", "--abbrev-ref", "HEAD"], 5).unwrap_or_default();
        let d = run_cmd("git", &["-C", &a, "-c", "core.fsmonitor=false", "status", "--porcelain"], 10).map(|t| t.lines().count()).unwrap_or(0);
        (br.trim().to_string(), last.trim().to_string(), d)
    } else {
        (String::new(), String::new(), 0)
    };
    let store = if p.contains("OneDrive") {
        "OneDrive"
    } else if p.to_lowercase().contains("gdrive") || p.contains("Google") {
        "Google Drive"
    } else if p.starts_with("/mnt/ssd") {
        "SSD (ssd-data)"
    } else if p.starts_with("/media") || p.starts_with("/mnt") {
        "External drive"
    } else {
        "System disk"
    };
    obj(vec![
        ("path", s(p)),
        ("abs", s(&pb.to_string_lossy())),
        ("exists", Json::Bool(exists)),
        ("store", s(store)),
        ("size_gb", n((size * 100.0).round() / 100.0)),
        ("entries", n(count as f64)),
        ("last_change", n(last as f64)),
        ("git_branch", s(&git_branch)),
        ("git_last", s(&git_last)),
        ("dirty", n(dirty as f64)),
    ])
}

fn build_assets() -> Json {
    let reg = registry();
    let mut cols = Vec::new();
    if let Some(Json::Arr(cs)) = reg.get("collections") {
        for c in cs {
            let list = |k: &str| match c.get(k) {
                Some(Json::Arr(a)) => a.iter().filter_map(Json::as_str).map(describe_path).collect(),
                _ => vec![],
            };
            cols.push(obj(vec![("id", s(str_of(c, "id"))), ("name", s(str_of(c, "name"))), ("assets", Json::Arr(list("assets"))), ("code", Json::Arr(list("code")))]));
        }
    }
    // Storage roots: what is connected right now.
    let mut roots = Vec::new();
    let h = home();
    for (label, p) in [("OneDrive (synced)", h.join("OneDrive")), ("SSD ssd-data", PathBuf::from("/mnt/ssd")), ("Videos", h.join("Videos")), ("Pictures", h.join("Pictures"))] {
        if p.exists() {
            let top: Vec<Json> = fs::read_dir(&p).map(|it| it.flatten().filter(|e| e.path().is_dir()).map(|e| s(&e.file_name().to_string_lossy())).collect()).unwrap_or_default();
            roots.push(obj(vec![("label", s(label)), ("path", s(&p.to_string_lossy())), ("folders", Json::Arr(top))]));
        }
    }
    if let Ok(it) = fs::read_dir(format!("/media/{}", std::env::var("USER").unwrap_or_default())) {
        for e in it.flatten() {
            roots.push(obj(vec![("label", s(&format!("Drive {}", e.file_name().to_string_lossy()))), ("path", s(&e.path().to_string_lossy())), ("folders", Json::Arr(vec![]))]));
        }
    }
    let remotes: Vec<Json> = run_cmd("rclone", &["listremotes"], 5).unwrap_or_default().lines().map(|l| s(l.trim())).collect();
    obj(vec![("collections", Json::Arr(cols)), ("roots", Json::Arr(roots)), ("rclone_remotes", Json::Arr(remotes))])
}

pub fn assets(force: bool) -> Json {
    cached("assets", 1800, force, build_assets)
}

// ═══════════════════════════════ repos ═══════════════════════════════

fn build_repos() -> Json {
    let gh = run_cmd("gh", &["repo", "list", "--limit", "200", "--json", "name,nameWithOwner,pushedAt,updatedAt,visibility,description,url,primaryLanguage,isArchived"], 30)
        .and_then(|t| json::parse(&t).ok())
        .unwrap_or(Json::Arr(vec![]));
    // Local clones: scan the usual places for git repos.
    let mut local: Vec<PathBuf> = Vec::new();
    let mut budget = 20000;
    for r in [home().join("Desktop"), home(), PathBuf::from("/mnt/ssd")] {
        crate::sources::find_repos(&r, 2, &mut local, &mut budget);
    }
    local.sort();
    local.dedup();
    let remote_of = |p: &Path| run_cmd("git", &["-C", &p.to_string_lossy(), "remote", "get-url", "origin"], 3).unwrap_or_default().trim().to_string();
    let locals: Vec<(PathBuf, String)> = local.iter().map(|p| (p.clone(), remote_of(p))).collect();
    let mut out = Vec::new();
    if let Json::Arr(rs) = gh {
        for r in rs {
            let full = str_of(&r, "nameWithOwner").to_string();
            let clone = locals.iter().find(|(_, rem)| crate::sources::github_slug(rem).is_some_and(|sl| sl.eq_ignore_ascii_case(&full)));
            let mut e = r.clone();
            if let Some((p, _)) = clone {
                let d = describe_path_opt(&p.to_string_lossy(), false);
                set(&mut e, "local", d);
            }
            out.push(e);
        }
    }
    let orphans: Vec<Json> = locals.iter().filter(|(_, rem)| rem.is_empty() || !rem.contains("github.com")).map(|(p, rem)| obj(vec![("path", s(&p.to_string_lossy())), ("remote", s(rem))])).collect();
    obj(vec![("repos", Json::Arr(out)), ("local_only", Json::Arr(orphans))])
}

pub fn repos(force: bool) -> Json {
    cached("repos", 600, force, build_repos)
}

// ═══════════════════════════════ templates ═══════════════════════════════

fn tpl(id: &str, project: &str, path: &str, title: &str, a: &str, b: &str, text: &str) -> Json {
    obj(vec![
        ("id", s(id)),
        ("project", s(project)),
        ("path", s(path)),
        ("title", s(title)),
        ("agent_a", s(a)),
        ("agent_b", s(b)),
        ("text", s(text)),
        ("improved", s("")),
        ("history", Json::Arr(vec![])),
    ])
}

fn default_templates() -> Json {
    Json::obj(vec![(
        "templates",
        Json::Arr(vec![
            tpl("site-refresh", "Personal website", "~/Desktop/page_perso", "Refresh the personal site", "Builder: implements changes in the repo, runs the build, commits nothing.", "Reviewer: checks copy, accessibility and that every project page (Zorganic, games, ArsTechnicAI, trading) is current; writes findings into the builder's inbox.", "Audit page_perso against my current projects (see GitHub JetSetVideo). Update project cards and descriptions that are stale, make sure `npm run build` passes, and list what still needs my input."),
            tpl("tcg-balance", "Video games", "~/Desktop/Eunonymous-TCG", "Eunonymous TCG balance pass", "Designer: pro TCG game designer; proposes card/stat changes with reasons.", "Tester: simulates matchups in code or by reasoning, pushes back with numbers; writes test notes to the designer's inbox.", "Run a balance pass on Eunonymous-TCG: find the 5 most over/under-tuned cards, propose changes, implement the agreed ones, and keep the MD docs in sync with the code."),
            tpl("arstech-audit", "Media software", "~/Desktop/ArsTechnicAI", "ArsTechnicAI: docs → fix → build", "Engineer: Deno 2 + Next 14 developer.", "QA: runs `deno task` checks and reports failures to the engineer's inbox.", "Check ArsTechnicAI's docs, then improve the software: find the top 3 broken or missing features vs the docs, fix them, and make sure the build passes."),
            tpl("trader-review", "Trading", "~/Desktop/jev-trader", "jev-trader risk review", "Quant: reviews strategy logic and DRY RUN safety.", "Risk officer: checks that nothing can trade live without explicit config; writes concerns to the quant's inbox.", "Review jev-trader: confirm DRY RUN is the default everywhere, list risk gaps, and add tests for the order path. Never enable live trading."),
            tpl("bitcoin-film", "Bitcoin movie", "~/OneDrive/InternetProphet", "Bitcoin movie: asset inventory + script beats", "Producer: inventories assets (footage, images, script drafts) and writes an asset map into shared/.", "Writer: turns the inventory into a beat sheet and lists missing shots into the producer's inbox.", "Inventory the Bitcoin movie folder (InternetProphet/Film and related), write shared/ASSETS.md (what exists, where, size, gaps), then a one-page beat sheet. Do not move or delete files."),
            tpl("family-film", "Family movie", "~/OneDrive/LouisRobertPelletier", "Family movie: characters + timeline", "Archivist: maps people, dates and sources from the folders.", "Story editor: builds the timeline and episode outline, asks the archivist for missing facts via their inbox.", "From the LouisRobertPelletier folder (Personnages, Sources, Serie_TV), build shared/TIMELINE.md (people, dates, sources) and an episode outline for the series. Read-only on the originals."),
        ]),
    )])
}

pub fn templates() -> Json {
    read_json(&dir().join("templates.json")).unwrap_or_else(default_templates)
}

pub fn template_post(j: &Json) -> Result<Json, String> {
    let mut all = templates();
    let id = str_of(j, "id").to_string();
    let Some(Json::Arr(items)) = (match &mut all {
        Json::Obj(p) => p.iter_mut().find(|p| p.0 == "templates").map(|p| &mut p.1),
        _ => None,
    }) else {
        return Err("bad templates".into());
    };
    if j.get("delete").and_then(Json::as_bool) == Some(true) {
        items.retain(|t| str_of(t, "id") != id);
    } else if j.get("accept").and_then(Json::as_bool) == Some(true) {
        // Accept the AI proposal: old text goes to history.
        let t = items.iter_mut().find(|t| str_of(t, "id") == id).ok_or("unknown template")?;
        let (old, new) = (str_of(t, "text").to_string(), str_of(t, "improved").to_string());
        if new.is_empty() {
            return Err("no proposal to accept".into());
        }
        let mut h = match t.get("history") {
            Some(Json::Arr(a)) => a.clone(),
            _ => vec![],
        };
        h.push(obj(vec![("text", s(&old)), ("at", n(now() as f64))]));
        set(t, "history", Json::Arr(h));
        set(t, "text", s(&new));
        set(t, "improved", s(""));
    } else {
        let title = str_of(j, "title").trim().to_string();
        if title.is_empty() {
            return Err("title required".into());
        }
        let id = if id.is_empty() { crate::missions::slug(&title) } else { id };
        let mut t = items.iter().find(|t| str_of(t, "id") == id).cloned().unwrap_or_else(|| tpl(&id, "", "", "", "", "", ""));
        for k in ["project", "path", "title", "agent_a", "agent_b", "text"] {
            if let Some(v) = j.get(k).and_then(Json::as_str) {
                set(&mut t, k, s(v));
            }
        }
        if let Some(slot) = items.iter_mut().find(|t| str_of(t, "id") == id) {
            *slot = t;
        } else {
            items.push(t);
        }
    }
    write_json(&dir().join("templates.json"), &all);
    Ok(all)
}

/// Ask an agent to improve a template; the proposal lands in `improved`.
pub fn template_improve(j: &Json) -> Result<Json, String> {
    let id = str_of(j, "id").to_string();
    let t = match templates().get("templates") {
        Some(Json::Arr(a)) => a.iter().find(|t| str_of(t, "id") == id).cloned(),
        _ => None,
    }
    .ok_or("unknown template")?;
    let hint = str_of(j, "hint").to_string();
    let prompt = format!(
        "Rewrite this work order for an autonomous coding/creative agent so it is specific, verifiable and safe. \
         Keep the owner's intent and constraints. Name concrete files or checks where the project path suggests them, \
         state the definition of done, and forbid destructive operations (rm -rf, git push, deleting originals). \
         {hint}\nReply with ONLY the rewritten order, no preamble.\n\nProject: {}\nPath: {}\nRoles: A = {} | B = {}\n\nOrder:\n{}",
        str_of(&t, "project"),
        str_of(&t, "path"),
        str_of(&t, "agent_a"),
        str_of(&t, "agent_b"),
        str_of(&t, "text")
    );
    let provider = str_of(j, "provider").to_string();
    let model = str_of(j, "model").to_string();
    let started = spawn_job(&format!("improve-{id}"), move || {
        let out = hermes_once(&prompt, None, &provider, &model, 3, 300);
        let mut all = templates();
        if let Some(Json::Arr(items)) = match &mut all {
            Json::Obj(p) => p.iter_mut().find(|p| p.0 == "templates").map(|p| &mut p.1),
            _ => None,
        } {
            if let Some(t) = items.iter_mut().find(|t| str_of(t, "id") == id) {
                match out {
                    Ok(text) => set(t, "improved", s(text.trim())),
                    Err(e) => set(t, "improve_error", s(&e)),
                }
            }
        }
        write_json(&dir().join("templates.json"), &all);
    });
    Ok(obj(vec![("started", Json::Bool(started))]))
}

pub fn improving() -> Vec<String> {
    hub().lock().ok().and_then(|g| g.as_ref().map(|h| h.busy.keys().filter_map(|k| k.strip_prefix("improve-").map(String::from)).collect())).unwrap_or_default()
}

// ═══════════════════════════════ hermes runner ═══════════════════════════════

/// Child environment: PATH/HOME/locale only, plus HERMES_HOME. No *_API_KEY leaks.
fn clean_env(cmd: &mut Command) {
    cmd.env_clear();
    for k in ["HOME", "USER", "LANG", "LC_ALL", "TERM", "HERMES_HOME", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS"] {
        if let Ok(v) = std::env::var(k) {
            cmd.env(k, v);
        }
    }
    cmd.env("PATH", crate::flow::child_path());
}

/// One non-interactive Hermes turn. The prompt goes in on stdin
/// (`--query-file -`), so nothing is shell-interpreted.
pub fn hermes_once(prompt: &str, cwd: Option<&Path>, provider: &str, model: &str, max_turns: u32, secs: u64) -> Result<String, String> {
    let bin = crate::missions::find_bin("hermes").ok_or("hermes not found on PATH")?;
    let mut cmd = Command::new(bin);
    cmd.args(["chat", "--query-file", "-", "-Q", "--max-turns", &max_turns.to_string()]);
    if !provider.is_empty() {
        cmd.args(["--provider", provider]);
    }
    if !model.is_empty() {
        cmd.args(["-m", model]);
    }
    if let Some(d) = cwd {
        cmd.arg("--in").arg(d).current_dir(d);
    }
    clean_env(&mut cmd);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(prompt.as_bytes());
    }
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Ok(Ok(out)) => {
            let raw = String::from_utf8_lossy(&out.stdout).replace('\r', "");
            // -Q prints the answer then a `session_id: …` footer; keep the answer.
            let text = raw.lines().filter(|l| !l.starts_with("session_id: ")).collect::<Vec<_>>().join("\n").trim().to_string();
            if text.starts_with("Hermes couldn't start") || text.starts_with("Error:") {
                Err(text)
            } else if text.is_empty() {
                Err(format!("no reply (exit {:?}): {}", out.status.code(), String::from_utf8_lossy(&out.stderr).chars().rev().take(400).collect::<String>().chars().rev().collect::<String>()))
            } else {
                Ok(text)
            }
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => {
            let _ = Command::new("kill").arg(pid.to_string()).status();
            Err(format!("timed out after {secs}s"))
        }
    }
}

// ═══════════════════════════════ duo ═══════════════════════════════

fn duo_dir(id: &str) -> PathBuf {
    dir().join("duo").join(id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>())
}

fn duo_meta(id: &str) -> Option<Json> {
    read_json(&duo_dir(id).join("duo.json"))
}

fn update_duo(id: &str, f: impl FnOnce(&mut Json)) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock();
    if let Some(mut m) = duo_meta(id) {
        f(&mut m);
        write_json(&duo_dir(id).join("duo.json"), &m);
    }
}

fn list_duos() -> Vec<Json> {
    let mut v: Vec<Json> = fs::read_dir(dir().join("duo")).map(|it| it.flatten().filter_map(|e| read_json(&e.path().join("duo.json"))).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.get("created").and_then(Json::as_f64).unwrap_or(0.0).total_cmp(&a.get("created").and_then(Json::as_f64).unwrap_or(0.0)));
    v
}

fn transcript(id: &str) -> Vec<Json> {
    fs::read_to_string(duo_dir(id).join("transcript.jsonl")).unwrap_or_default().lines().filter_map(|l| json::parse(l).ok()).collect()
}

fn append_msg(id: &str, who: &str, name: &str, text: &str, kind: &str) {
    let line = obj(vec![("at", n(now() as f64)), ("who", s(who)), ("name", s(name)), ("kind", s(kind)), ("text", s(text))]).to_pretty().replace('\n', " ");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(duo_dir(id).join("transcript.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

fn list_files(p: &Path) -> Vec<Json> {
    let mut v = Vec::new();
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(it) = fs::read_dir(&d) {
            for e in it.flatten() {
                let ep = e.path();
                if ep.is_dir() {
                    stack.push(ep);
                } else if let Ok(md) = e.metadata() {
                    let t = md.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    v.push(obj(vec![("path", s(&ep.strip_prefix(p).unwrap_or(&ep).to_string_lossy())), ("size", n(md.len() as f64)), ("mtime", n(t as f64))]));
                }
            }
        }
        if v.len() > 200 {
            break;
        }
    }
    v
}

pub fn duo_create(j: &Json) -> Result<Json, String> {
    let title = str_of(j, "title").trim().to_string();
    let opener = str_of(j, "opener").trim().to_string();
    if title.is_empty() || opener.is_empty() {
        return Err("title and opener required".into());
    }
    let workdir = expand(str_of(j, "workdir").trim());
    if !str_of(j, "workdir").trim().is_empty() && !workdir.is_dir() {
        return Err(format!("workdir {} does not exist", workdir.display()));
    }
    let id = format!("{}-{}", crate::missions::slug(&title).chars().take(32).collect::<String>(), now() % 100000);
    let d = duo_dir(&id);
    for sub in ["A/inbox", "A/notes", "B/inbox", "B/notes", "shared"] {
        fs::create_dir_all(d.join(sub)).map_err(|e| e.to_string())?;
    }
    let agent = |k: &str, def_name: &str| {
        let a = j.get(k).cloned().unwrap_or(Json::Null);
        obj(vec![
            ("name", s(if str_of(&a, "name").is_empty() { def_name } else { str_of(&a, "name") })),
            ("role", s(str_of(&a, "role"))),
            ("provider", s(str_of(&a, "provider"))),
            ("model", s(str_of(&a, "model"))),
        ])
    };
    let turns = j.get("turns").and_then(Json::as_f64).unwrap_or(6.0).clamp(1.0, 40.0);
    let meta = obj(vec![
        ("id", s(&id)),
        ("title", s(&title)),
        ("workdir", s(&if str_of(j, "workdir").trim().is_empty() { d.join("shared").to_string_lossy().into_owned() } else { workdir.to_string_lossy().into_owned() })),
        ("space", s(&d.to_string_lossy())),
        ("a", agent("a", "Ada")),
        ("b", agent("b", "Bram")),
        ("solo", Json::Bool(j.get("solo").and_then(Json::as_bool).unwrap_or(false))),
        ("turns", n(turns)),
        ("turn", n(0.0)),
        ("next", s("a")),
        ("status", s("idle")),
        ("created", n(now() as f64)),
        ("template", s(str_of(j, "template"))),
    ]);
    write_json(&d.join("duo.json"), &meta);
    fs::write(d.join("README.md"), format!("# Duo: {title}\n\nA/ = agent A's space, B/ = agent B's space. Each agent may write into the other's `inbox/`.\nshared/ = common workspace.\ntranscript.jsonl = the conversation.\n")).ok();
    append_msg(&id, "owner", "You", &opener, "message");
    if j.get("start").and_then(Json::as_bool).unwrap_or(true) {
        duo_start(&id)?;
    }
    Ok(duo_get(&id).unwrap_or(meta))
}

fn turn_prompt(m: &Json, me: &str, hist: &[Json], fresh: &[(String, String)]) -> String {
    let other = if me == "a" { "b" } else { "a" };
    let space = PathBuf::from(str_of(m, "space"));
    let mine = m.get(me).cloned().unwrap_or(Json::Null);
    let peer = m.get(other).cloned().unwrap_or(Json::Null);
    let solo = m.get("solo").and_then(Json::as_bool).unwrap_or(false);
    let my_dir = space.join(me.to_uppercase());
    let peer_dir = space.join(other.to_uppercase());
    let mut p = String::new();
    p.push_str(&format!("You are {} in a two-agent working session titled \"{}\".\n", str_of(&mine, "name"), str_of(m, "title")));
    if !str_of(&mine, "role").is_empty() {
        p.push_str(&format!("Your role: {}\n", str_of(&mine, "role")));
    }
    if !solo {
        p.push_str(&format!("Your partner is {}. Their role: {}\n", str_of(&peer, "name"), str_of(&peer, "role")));
    }
    p.push_str(&format!(
        "\nSPACES (real folders, use your file tools):\n- Your space: {} (notes/ for your own notes; inbox/ is where your partner drops files for you)\n- {}'s space: {} — you MAY write files into {}/inbox/ to hand them work, data or review notes.\n- Shared folder: {}\n- Project working directory: {}\n",
        my_dir.display(),
        str_of(&peer, "name"),
        peer_dir.display(),
        peer_dir.display(),
        space.join("shared").display(),
        str_of(m, "workdir")
    ));
    p.push_str("\nRULES: do real work with your tools (read, edit, run checks) inside the project directory and the spaces. Never run `git push`, `rm -rf`, `sudo`, or delete original media. Do not commit unless the owner said so. Keep each turn focused (a few concrete steps).\n");
    if !fresh.is_empty() {
        p.push_str("\nNEW FILES IN YOUR INBOX since your last turn:\n");
        for (f, head) in fresh {
            p.push_str(&format!("--- {f}\n{head}\n"));
        }
    }
    p.push_str("\nCONVERSATION SO FAR (oldest first, trimmed):\n");
    let start = hist.len().saturating_sub(12);
    for h in &hist[start..] {
        let t = str_of(h, "text");
        let t: String = if t.len() > 3000 { format!("{}…[trimmed]", &t[..t.char_indices().take_while(|(i, _)| *i < 3000).last().map(|(i, _)| i).unwrap_or(0)]) } else { t.to_string() };
        p.push_str(&format!("\n[{}]: {}\n", str_of(h, "name"), t));
    }
    p.push_str(&format!(
        "\nNow take your turn. Do the work, then reply to {} in plain text: what you did (files touched), what you found, and exactly what you want them to do next. End with a line `STATUS: continue` or `STATUS: done` (done = the owner's goal is fully met and verified).\n",
        if solo { "the owner".to_string() } else { str_of(&peer, "name").to_string() }
    ));
    p
}

fn inbox_fresh(space: &Path, me: &str, since: u64) -> Vec<(String, String)> {
    let inbox = space.join(me.to_uppercase()).join("inbox");
    let mut v = Vec::new();
    for f in list_files(&inbox) {
        if f.get("mtime").and_then(Json::as_f64).unwrap_or(0.0) as u64 >= since {
            let rel = str_of(&f, "path").to_string();
            let head: String = fs::read_to_string(inbox.join(&rel)).unwrap_or_else(|_| "(binary)".into()).chars().take(1500).collect();
            v.push((format!("inbox/{rel}"), head));
        }
    }
    v
}

pub fn duo_start(id: &str) -> Result<(), String> {
    let m = duo_meta(id).ok_or("unknown duo")?;
    if str_of(&m, "status") == "running" {
        return Ok(());
    }
    let _ = fs::remove_file(duo_dir(id).join("STOP"));
    update_duo(id, |m| set(m, "status", s("running")));
    let id2 = id.to_string();
    let ok = spawn_job(&format!("duo-{id}"), move || duo_loop(&id2));
    if !ok {
        return Err("already running".into());
    }
    Ok(())
}

fn duo_loop(id: &str) {
    let dirp = duo_dir(id);
    let mut last_turn_at: BTreeMap<String, u64> = BTreeMap::new();
    loop {
        let Some(m) = duo_meta(id) else { return };
        let turn = m.get("turn").and_then(Json::as_f64).unwrap_or(0.0) as u32;
        let turns = m.get("turns").and_then(Json::as_f64).unwrap_or(6.0) as u32;
        if dirp.join("STOP").exists() {
            update_duo(id, |m| set(m, "status", s("stopped")));
            append_msg(id, "system", "Zorganic", "Stopped by the owner.", "system");
            return;
        }
        if turn >= turns {
            update_duo(id, |m| set(m, "status", s("finished")));
            append_msg(id, "system", "Zorganic", &format!("Turn budget reached ({turns}). Add turns and press Resume to continue."), "system");
            return;
        }
        let solo = m.get("solo").and_then(Json::as_bool).unwrap_or(false);
        let me = if solo { "a".to_string() } else { str_of(&m, "next").to_string() };
        let me = if me == "b" { "b" } else { "a" };
        let agent = m.get(me).cloned().unwrap_or(Json::Null);
        let since = *last_turn_at.get(me).unwrap_or(&0);
        let fresh = inbox_fresh(&dirp, me, since);
        let hist = transcript(id);
        let prompt = turn_prompt(&m, me, &hist, &fresh);
        update_duo(id, |m| set(m, "speaking", s(me)));
        let started = now();
        let wd = PathBuf::from(str_of(&m, "workdir"));
        let res = hermes_once(&prompt, Some(&wd), str_of(&agent, "provider"), str_of(&agent, "model"), 40, 1500);
        last_turn_at.insert(me.to_string(), started);
        let name = str_of(&agent, "name").to_string();
        let (text, failed) = match res {
            Ok(t) => (t, false),
            Err(e) => (format!("(turn failed: {e})"), true),
        };
        // Mirror the message into the partner's inbox: agents literally write to each other.
        if !solo && !failed {
            let other = if me == "a" { "B" } else { "A" };
            let _ = fs::write(dirp.join(other).join("inbox").join(format!("msg-{:03}-from-{}.md", turn + 1, crate::missions::slug(&name))), &text);
        }
        append_msg(id, me, &name, &text, if failed { "error" } else { "message" });
        let done = text.lines().rev().take(3).any(|l| l.trim().eq_ignore_ascii_case("STATUS: done"));
        update_duo(id, |m| {
            set(m, "turn", n((turn + 1) as f64));
            set(m, "next", s(if me == "a" { "b" } else { "a" }));
            set(m, "speaking", s(""));
            set(m, "last_at", n(now() as f64));
        });
        if failed {
            update_duo(id, |m| set(m, "status", s("error")));
            return;
        }
        if done {
            update_duo(id, |m| set(m, "status", s("done")));
            append_msg(id, "system", "Zorganic", &format!("{name} marked the goal as done."), "system");
            return;
        }
    }
}

pub fn duo_stop(id: &str) -> Result<(), String> {
    fs::write(duo_dir(id).join("STOP"), "stop").map_err(|e| e.to_string())?;
    // Takes effect between turns; the current Hermes turn finishes first.
    Ok(())
}

/// Owner speaks into the conversation (and optionally drops it in an inbox).
pub fn duo_say(j: &Json) -> Result<Json, String> {
    let id = str_of(j, "id");
    let text = str_of(j, "text").trim();
    if text.is_empty() {
        return Err("text required".into());
    }
    duo_meta(id).ok_or("unknown duo")?;
    append_msg(id, "owner", "You", text, "message");
    let to = str_of(j, "to");
    if to == "a" || to == "b" {
        let _ = fs::write(duo_dir(id).join(to.to_uppercase()).join("inbox").join(format!("owner-{}.md", now())), text);
        update_duo(id, |m| set(m, "next", s(to)));
    }
    if let Some(add) = j.get("add_turns").and_then(Json::as_f64) {
        update_duo(id, |m| {
            let t = m.get("turns").and_then(Json::as_f64).unwrap_or(0.0);
            set(m, "turns", n((t + add).min(200.0)));
        });
    }
    Ok(duo_get(id).unwrap_or(Json::Null))
}

pub fn duo_get(id: &str) -> Option<Json> {
    let mut m = duo_meta(id)?;
    let d = duo_dir(id);
    set(&mut m, "transcript", Json::Arr(transcript(id)));
    set(&mut m, "files", obj(vec![("A", Json::Arr(list_files(&d.join("A")))), ("B", Json::Arr(list_files(&d.join("B")))), ("shared", Json::Arr(list_files(&d.join("shared"))))]));
    Some(m)
}

pub fn duo_list() -> Json {
    Json::Arr(list_duos())
}

pub fn duo_delete(id: &str) -> Result<(), String> {
    let m = duo_meta(id).ok_or("unknown duo")?;
    if str_of(&m, "status") == "running" {
        return Err("stop it first".into());
    }
    // Archive instead of deleting: rename into duo/.archive/
    let arch = dir().join("duo").join(".archive");
    fs::create_dir_all(&arch).map_err(|e| e.to_string())?;
    fs::rename(duo_dir(id), arch.join(id)).map_err(|e| e.to_string())
}

pub fn file_read(j_path: &str) -> Result<String, String> {
    let p = PathBuf::from(j_path);
    let canon = p.canonicalize().map_err(|e| e.to_string())?;
    let root = dir().join("duo").canonicalize().map_err(|e| e.to_string())?;
    if !canon.starts_with(&root) {
        return Err("outside duo spaces".into());
    }
    let t = fs::read(&canon).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&t[..t.len().min(200_000)]).into_owned())
}

// ═══════════════════════════════ peers ═══════════════════════════════
//
// A *peer* is another person's Zorganic. Registry: `hub/peers.json`
// `{peers:[{id,name,url,ssh,token,rights:{space:"RW"},added}]}`.
// Mailbox per peer: `hub/peers/<id>/inbox/*.json` and `outbox/*.json`.
//
// Protocol (v1) — one message = one JSON file
// `{v:1,id,at,from,to,text,file:{name,text}|null,status}`:
// * send: written to `outbox/` first (status "queued"), then delivered on a
//   background thread, status becomes "delivered" / "local only" / "failed: …".
// * HTTP delivery (peer `url`, e.g. `http://127.0.0.1:17171` = an ssh tunnel to
//   their loopback core): GET `<url>/` to read the per-run page token (the
//   same CSRF token their browser gets; only reachable through the tunnel),
//   then POST `<url>/api/hub/peers/receive` with `X-Zorganic-Token` and body
//   `{token:<shared>, from, msg}`. The receiver accepts only if `token`
//   equals the shared token stored for one of *its* peers, and files the
//   message in that peer's `inbox/`.
// * SSH delivery (peer `ssh`, e.g. `alice@192.168.1.20`): the file is piped to
//   `~/.local/share/Zorganic/hub/peers/drop/` on their machine; their core
//   sweeps `drop/` on every peers read and files each message whose shared
//   token matches a peer (unknown tokens are discarded).
// The core binds 127.0.0.1 only and stays that way. To reach a peer, open a
// tunnel: `ssh -N -L 17171:127.0.0.1:7171 alice@host`, then set the peer url
// to `http://127.0.0.1:17171`.

const PEER_MAX_TEXT: usize = 256 * 1024;
const PEER_HTTP_SECS: u64 = 8;
const PEER_DROP: &str = "drop";
const PEER_REMOTE_DROP: &str = ".local/share/Zorganic/hub/peers/drop";

fn peers_path() -> PathBuf {
    dir().join("peers.json")
}

fn peer_dir(id: &str) -> PathBuf {
    dir().join("peers").join(safe_id(id))
}

fn safe_id(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

fn peers_raw() -> Vec<Json> {
    match read_json(&peers_path()).and_then(|j| j.get("peers").cloned()) {
        Some(Json::Arr(a)) => a,
        _ => vec![],
    }
}

fn save_peers(v: Vec<Json>) {
    write_json(&peers_path(), &obj(vec![("peers", Json::Arr(v))]));
}

fn msg_files(p: &Path) -> Vec<Json> {
    let mut v: Vec<Json> = fs::read_dir(p).map(|it| it.flatten().filter_map(|e| read_json(&e.path())).collect()).unwrap_or_default();
    v.sort_by(|a, b| a.get("at").and_then(Json::as_f64).unwrap_or(0.0).total_cmp(&b.get("at").and_then(Json::as_f64).unwrap_or(0.0)));
    v
}

/// Peer as shown to the UI: the shared token is never sent back.
fn peer_public(p: &Json) -> Json {
    let id = str_of(p, "id");
    let mut out = p.clone();
    set(&mut out, "token", Json::Null);
    set(&mut out, "token_set", Json::Bool(!str_of(p, "token").is_empty()));
    set(&mut out, "inbox", n(msg_files(&peer_dir(id).join("inbox")).len() as f64));
    set(&mut out, "outbox", n(msg_files(&peer_dir(id).join("outbox")).len() as f64));
    out
}

fn peer_by_token(tok: &str) -> Option<Json> {
    if tok.is_empty() {
        return None;
    }
    peers_raw().into_iter().find(|p| !str_of(p, "token").is_empty() && crate::http::token_eq(str_of(p, "token"), tok))
}

fn file_msg(peer_id: &str, box_: &str, m: &Json) -> Result<(), String> {
    let d = peer_dir(peer_id).join(box_);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    write_json(&d.join(format!("{}.json", safe_id(str_of(m, "id")))), m);
    Ok(())
}

/// Move ssh-dropped messages into the right inbox (by shared token).
fn sweep_drop() {
    let drop = dir().join("peers").join(PEER_DROP);
    let Ok(it) = fs::read_dir(&drop) else { return };
    for e in it.flatten() {
        if let Some(j) = read_json(&e.path()) {
            if let (Some(p), Some(m)) = (peer_by_token(str_of(&j, "token")), j.get("msg")) {
                let _ = file_msg(str_of(&p, "id"), "inbox", m);
            }
        }
        let _ = fs::remove_file(e.path());
    }
}

pub fn peers() -> Json {
    sweep_drop();
    let me = std::env::var("USER").unwrap_or_default();
    obj(vec![
        ("me", s(&me)),
        ("peers", Json::Arr(peers_raw().iter().map(peer_public).collect())),
        ("dir", s(&dir().join("peers").to_string_lossy())),
        ("protocol", s("v1: outbox→HTTP POST /api/hub/peers/receive (via ssh tunnel) or ssh drop; see hub.rs")),
    ])
}

/// Upsert `{id?, name, url, ssh, token?, rights}`; `{id, delete:true}` removes.
pub fn peers_post(j: &Json) -> Result<Json, String> {
    let mut v = peers_raw();
    let id = match str_of(j, "id") {
        "" => crate::missions::slug(str_of(j, "name")),
        x => safe_id(x),
    };
    if id.is_empty() || id == PEER_DROP {
        return Err("peer needs a name".into());
    }
    if j.get("delete").and_then(Json::as_bool) == Some(true) {
        v.retain(|p| str_of(p, "id") != id);
        save_peers(v);
        return Ok(peers());
    }
    let url = str_of(j, "url").trim_end_matches('/').to_string();
    if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("url must start with http:// or https://".into());
    }
    let old = v.iter().find(|p| str_of(p, "id") == id).cloned();
    let keep = |k: &str| if str_of(j, k).is_empty() { old.as_ref().map(|o| str_of(o, k).to_string()).unwrap_or_default() } else { str_of(j, k).to_string() };
    let rights = j.get("rights").cloned().or_else(|| old.as_ref().and_then(|o| o.get("rights").cloned())).unwrap_or(Json::Obj(vec![]));
    let p = obj(vec![
        ("id", s(&id)),
        ("name", s(&keep("name"))),
        ("url", s(&url)),
        ("ssh", s(str_of(j, "ssh"))),
        ("token", s(&keep("token"))),
        ("rights", rights),
        ("added", n(old.as_ref().and_then(|o| o.get("added")).and_then(Json::as_f64).unwrap_or(now() as f64))),
    ]);
    v.retain(|q| str_of(q, "id") != id);
    v.push(p);
    save_peers(v);
    let _ = fs::create_dir_all(peer_dir(&id).join("inbox"));
    let _ = fs::create_dir_all(peer_dir(&id).join("outbox"));
    Ok(peers())
}

fn new_msg_id() -> String {
    static SEQ: Mutex<u64> = Mutex::new(0);
    let k = SEQ.lock().map(|mut g| { *g += 1; *g }).unwrap_or(0);
    format!("{}-{}-{k}", now(), std::process::id())
}

fn build_msg(from: &str, to: &str, j: &Json) -> Result<Json, String> {
    let text = str_of(j, "text");
    let file = j.get("file").filter(|f| !str_of(f, "name").is_empty());
    let size = text.len() + file.map(|f| str_of(f, "text").len()).unwrap_or(0);
    if text.trim().is_empty() && file.is_none() {
        return Err("empty message".into());
    }
    if size > PEER_MAX_TEXT {
        return Err(format!("message over {} KB", PEER_MAX_TEXT / 1024));
    }
    let file = file.map(|f| obj(vec![("name", s(&safe_name(str_of(f, "name")))), ("text", s(str_of(f, "text")))])).unwrap_or(Json::Null);
    Ok(obj(vec![("v", n(1.0)), ("id", s(&new_msg_id())), ("at", n(now() as f64)), ("from", s(from)), ("to", s(to)), ("text", s(text)), ("file", file), ("status", s("queued"))]))
}

fn safe_name(name: &str) -> String {
    name.rsplit('/').next().unwrap_or("").chars().filter(|c| !c.is_control() && *c != '\\').take(120).collect()
}

fn set_outbox_status(peer_id: &str, msg_id: &str, status: &str) {
    let p = peer_dir(peer_id).join("outbox").join(format!("{}.json", safe_id(msg_id)));
    if let Some(mut m) = read_json(&p) {
        set(&mut m, "status", s(status));
        write_json(&p, &m);
    }
}

fn page_token(html: &str) -> Option<String> {
    let i = html.find("name=\"zorganic-token\"")?;
    let rest = &html[i..];
    let c = rest.find("content=\"")? + 9;
    let end = rest[c..].find('"')?;
    Some(rest[c..c + end].to_string()).filter(|t| !t.is_empty() && !t.starts_with("__"))
}

fn deliver_http(url: &str, shared: &str, from: &str, m: &Json) -> Result<(), String> {
    let secs = PEER_HTTP_SECS.to_string();
    let html = run_cmd("curl", &["-sf", "--max-time", &secs, &format!("{url}/")], PEER_HTTP_SECS + 2).ok_or("unreachable")?;
    let tok = page_token(&html).ok_or("no Zorganic page token at that url")?;
    let tmp = dir().join("peers").join(format!(".send-{}", safe_id(str_of(m, "id"))));
    let body = obj(vec![("token", s(shared)), ("from", s(from)), ("msg", m.clone())]).to_pretty();
    let hdr = format!("X-Zorganic-Token: {tok}\nContent-Type: application/json\n");
    fs::write(&tmp, body).map_err(|e| e.to_string())?;
    fs::write(tmp.with_extension("h"), hdr).map_err(|e| e.to_string())?;
    let out = run_cmd("curl", &["-sf", "--max-time", &secs, "-H", &format!("@{}", tmp.with_extension("h").to_string_lossy()), "--data-binary", &format!("@{}", tmp.to_string_lossy()), &format!("{url}/api/hub/peers/receive")], PEER_HTTP_SECS + 2);
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(tmp.with_extension("h"));
    out.map(|_| ()).ok_or_else(|| "rejected (check the shared token)".into())
}

fn deliver_ssh(target: &str, shared: &str, m: &Json) -> Result<(), String> {
    let name = format!("{}.json", safe_id(str_of(m, "id")));
    let cmd = format!("mkdir -p ~/{PEER_REMOTE_DROP} && cat > ~/{PEER_REMOTE_DROP}/{name}");
    let mut child = Command::new("ssh")
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "--", target, &cmd])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let payload = obj(vec![("token", s(shared)), ("msg", m.clone())]).to_pretty();
    if let Some(mut si) = child.stdin.take() {
        si.write_all(payload.as_bytes()).map_err(|e| e.to_string())?;
    }
    match child.wait() {
        Ok(st) if st.success() => Ok(()),
        _ => Err("ssh failed".into()),
    }
}

/// `{id, text, file?:{name,text}}` → outbox now, delivery in the background.
pub fn peers_send(j: &Json) -> Result<Json, String> {
    let id = safe_id(str_of(j, "id"));
    let p = peers_raw().into_iter().find(|p| str_of(p, "id") == id).ok_or("unknown peer")?;
    let me = std::env::var("USER").unwrap_or_else(|_| "me".into());
    let m = build_msg(&me, str_of(&p, "name"), j)?;
    file_msg(&id, "outbox", &m)?;
    let (url, ssh, shared) = (str_of(&p, "url").to_string(), str_of(&p, "ssh").to_string(), str_of(&p, "token").to_string());
    let mid = str_of(&m, "id").to_string();
    if url.is_empty() && ssh.is_empty() {
        set_outbox_status(&id, &mid, "local only");
    } else if shared.is_empty() {
        set_outbox_status(&id, &mid, "failed: no shared token");
    } else {
        let m2 = m.clone();
        spawn_job(&format!("peer-send-{mid}"), move || {
            let r = if !url.is_empty() { deliver_http(&url, &shared, &me, &m2) } else { Err(String::new()) };
            let r = match r {
                Err(e) if !ssh.is_empty() => deliver_ssh(&ssh, &shared, &m2).map_err(|e2| if e.is_empty() { e2 } else { format!("{e}; {e2}") }),
                r => r,
            };
            set_outbox_status(&id, &mid, &match r { Ok(()) => "delivered".to_string(), Err(e) => format!("failed: {e}") });
        });
    }
    Ok(m)
}

/// Called by another Zorganic: `{token, from, msg}`.
pub fn peers_receive(j: &Json) -> Result<Json, String> {
    let p = peer_by_token(str_of(j, "token")).ok_or("unknown shared token")?;
    let m = j.get("msg").ok_or("no msg")?;
    let mut m = build_msg(str_of(j, "from"), "me", m)?;
    set(&mut m, "status", s("received"));
    file_msg(str_of(&p, "id"), "inbox", &m)?;
    Ok(obj(vec![("ok", Json::Bool(true))]))
}

pub fn peers_messages(id: &str) -> Json {
    sweep_drop();
    let d = peer_dir(id);
    obj(vec![("inbox", Json::Arr(msg_files(&d.join("inbox")))), ("outbox", Json::Arr(msg_files(&d.join("outbox"))))])
}

// ═══════════════════════════════ router ═══════════════════════════════

pub fn status() -> Json {
    let jobs: Vec<Json> = hub().lock().ok().and_then(|g| g.as_ref().map(|h| h.busy.iter().map(|(k, t)| obj(vec![("job", s(k)), ("since", n(*t as f64))])).collect())).unwrap_or_default();
    obj(vec![("jobs", Json::Arr(jobs)), ("improving", Json::Arr(improving().iter().map(|i| s(i)).collect())), ("dir", s(&dir().to_string_lossy()))])
}

// ═══════════════════════════════ next work ═══════════════════════════════

/// How far ahead /api/hub/next looks for planned blocks, and how many it lists.
const NEXT_HORIZON_SECS: f64 = 7.0 * 86400.0;
const NEXT_MAX_ITEMS: usize = 8;

fn next_item(kind: &str, who: &str, what: &str, project: &str, start: f64, minutes: f64, running: bool) -> Json {
    obj(vec![("kind", s(kind)), ("who", s(who)), ("what", s(what)), ("project", s(project)), ("start", n(start)), ("minutes", n(minutes)), ("running", Json::Bool(running))])
}

/// Running swarms (hub/swarm/*/swarm.json with status running).
fn running_swarms() -> Vec<Json> {
    let Ok(it) = fs::read_dir(dir().join("swarm")) else { return vec![] };
    it.flatten()
        .filter_map(|e| read_json(&e.path().join("swarm.json")))
        .filter(|j| str_of(j, "status") == "running")
        .map(|j| {
            let who = str_of(&j, "speaking").to_string();
            let repo = str_of(&j, "repo").rsplit('/').next().unwrap_or("").to_string();
            next_item("swarm", if who.is_empty() { "swarm" } else { &who }, str_of(&j, "title"), &repo, j.get("created").and_then(Json::as_f64).unwrap_or(0.0), 0.0, true)
        })
        .collect()
}

/// Planned calendar blocks still ahead (or in progress) from plans.jsonl.
fn planned_blocks(now: f64) -> Vec<Json> {
    let root = dir().parent().map(Path::to_path_buf).unwrap_or_default();
    let lines: Vec<Json> = fs::read_to_string(root.join("plans.jsonl")).unwrap_or_default().lines().filter_map(|l| json::parse(l).ok()).collect();
    crate::schedule::fold_plans(&lines)
        .into_iter()
        .filter(|p| !p.deleted && p.start + p.minutes * 60.0 > now && p.start < now + NEXT_HORIZON_SECS)
        .map(|p| next_item("plan", &p.agent, &p.title, &p.project, p.start, p.minutes, false))
        .collect()
}

/// The next agent work: running duos and swarms first, then planned blocks by start.
pub fn next_work(now: f64) -> Json {
    let duos = list_duos().into_iter().filter(|d| str_of(d, "status") == "running").map(|d| {
        // the agent whose turn is next is the one working
        let who = d.get(str_of(&d, "next")).map(|a| str_of(a, "name").to_string()).unwrap_or_else(|| "duo".into());
        let project = str_of(&d, "workdir").rsplit('/').next().unwrap_or("").to_string();
        next_item("duo", &who, str_of(&d, "title"), &project, d.get("created").and_then(Json::as_f64).unwrap_or(now), 0.0, true)
    });
    let mut items: Vec<Json> = duos.chain(running_swarms()).collect();
    let mut plans = planned_blocks(now);
    plans.sort_by(|a, b| a.get("start").and_then(Json::as_f64).unwrap_or(0.0).total_cmp(&b.get("start").and_then(Json::as_f64).unwrap_or(0.0)));
    items.extend(plans);
    items.truncate(NEXT_MAX_ITEMS);
    let next = items.first().cloned().unwrap_or(Json::Null);
    obj(vec![("now", n(now)), ("next", next), ("items", Json::Arr(items))])
}

/// `/api/hub/...` → (status, json text)
pub fn route(method: &str, path: &str, param: &dyn Fn(&str) -> Option<String>, body: &Json) -> (u16, String) {
    let force = param("refresh").is_some();
    let ok = |j: Json| (200u16, j.to_pretty());
    let res = |r: Result<Json, String>| match r {
        Ok(j) => (200u16, j.to_pretty()),
        Err(e) => (400u16, obj(vec![("error", s(&e))]).to_pretty()),
    };
    match (method, path) {
        ("GET", "/api/hub/status") => ok(status()),
        ("GET", "/api/hub/next") => ok(next_work(now() as f64)),
        ("GET", "/api/hub/accounts") => ok(accounts(force)),
        ("POST", "/api/hub/registry") => res(registry_post(body)),
        ("GET", "/api/hub/machines") => ok(machines(force)),
        ("GET", "/api/hub/assets") => ok(assets(force)),
        ("GET", "/api/hub/repos") => ok(repos(force)),
        ("GET", "/api/hub/templates") => {
            let mut t = templates();
            set(&mut t, "improving", Json::Arr(improving().iter().map(|i| s(i)).collect()));
            ok(t)
        }
        ("POST", "/api/hub/templates") => res(template_post(body)),
        ("POST", "/api/hub/templates/improve") => res(template_improve(body)),
        ("GET", "/api/hub/duos") => ok(duo_list()),
        ("GET", "/api/hub/duo") => match duo_get(&param("id").unwrap_or_default()) {
            Some(j) => ok(j),
            None => (404, obj(vec![("error", s("unknown duo"))]).to_pretty()),
        },
        ("POST", "/api/hub/duo") => res(duo_create(body)),
        ("POST", "/api/hub/duo/start") => res(duo_start(str_of(body, "id")).map(|_| Json::Bool(true))),
        ("POST", "/api/hub/duo/stop") => res(duo_stop(str_of(body, "id")).map(|_| Json::Bool(true))),
        ("POST", "/api/hub/duo/say") => res(duo_say(body)),
        ("POST", "/api/hub/duo/delete") => res(duo_delete(str_of(body, "id")).map(|_| Json::Bool(true))),
        ("GET", "/api/hub/peers") => ok(peers()),
        ("POST", "/api/hub/peers") => res(peers_post(body)),
        ("POST", "/api/hub/peers/send") => res(peers_send(body)),
        ("POST", "/api/hub/peers/receive") => res(peers_receive(body)),
        ("GET", "/api/hub/peers/messages") => ok(peers_messages(&safe_id(&param("id").unwrap_or_default()))),
        ("GET", "/api/hub/file") => res(file_read(&param("path").unwrap_or_default()).map(|t| obj(vec![("text", s(&t))]))),
        ("POST", "/api/hub/open") => {
            let p = expand(str_of(body, "path"));
            if str_of(body, "path").starts_with("http") {
                crate::osshell::open_url(str_of(body, "path"));
            } else if p.exists() {
                crate::osshell::open(&p);
            } else {
                return (404, obj(vec![("error", s("path not found"))]).to_pretty());
            }
            ok(Json::Bool(true))
        }
        _ => (404, obj(vec![("error", s("not found"))]).to_pretty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_yaml_subset_parses_default_and_fallbacks() {
        let tmp = std::env::temp_dir().join(format!("zhub-{}", now()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("config.yaml"), "model:\n  default: opus\n  provider: claude\nfallback_providers:\n  - provider: opencode-go\n    model: kimi\n  - provider: openrouter\n    model: glm\ntoolsets:\n- x\n").unwrap();
        // SAFETY: tests in this module don't read HERMES_HOME concurrently.
        unsafe { std::env::set_var("HERMES_HOME", &tmp) };
        let j = hermes_models();
        unsafe { std::env::remove_var("HERMES_HOME") };
        assert_eq!(j.get("default").and_then(|d| d.get("model")).and_then(Json::as_str), Some("opus"));
        let Some(Json::Arr(fb)) = j.get("fallbacks") else { panic!() };
        assert_eq!(fb.len(), 2);
        assert_eq!(str_of(&fb[1], "model"), "glm");
    }

    #[test]
    fn peer_page_token_and_message_rules() {
        assert_eq!(page_token("<meta name=\"zorganic-token\" content=\"abc123\">").as_deref(), Some("abc123"));
        assert_eq!(page_token("<meta name=\"zorganic-token\" content=\"__ZORGANIC_TOKEN__\">"), None);
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_id("a/../b c"), "abc");
        assert!(build_msg("me", "you", &obj(vec![("text", s("  "))])).is_err());
        let big = "x".repeat(PEER_MAX_TEXT + 1);
        assert!(build_msg("me", "you", &obj(vec![("text", s(&big))])).is_err());
        let m = build_msg("me", "you", &obj(vec![("text", s("hi")), ("file", obj(vec![("name", s("a/b.txt")), ("text", s("t"))]))])).unwrap();
        assert_eq!(str_of(m.get("file").unwrap(), "name"), "b.txt");
        assert_eq!(str_of(&m, "status"), "queued");
    }

    #[test]
    fn function_tags_and_migration() {
        assert_eq!(function_of("Notion", "api"), "notes");
        assert_eq!(function_of("OpenCode Go", "subscription"), "llm");
        assert_eq!(function_of("Mac M1", "machine"), "machine");
        let mut reg = obj(vec![("entries", Json::Arr(vec![obj(vec![("name", s("OpenCode Go")), ("kind", s("api"))])]))]);
        assert!(migrate_registry(&mut reg));
        let Some(Json::Arr(e)) = reg.get("entries") else { panic!() };
        assert_eq!(str_of(&e[0], "kind"), "subscription");
        assert_eq!(str_of(&e[0], "function"), "llm");
        assert!(!migrate_registry(&mut reg));
    }

    #[test]
    fn expand_tilde() {
        assert!(expand("~/x").ends_with("x"));
        assert_eq!(expand("/a/b"), PathBuf::from("/a/b"));
    }
}
