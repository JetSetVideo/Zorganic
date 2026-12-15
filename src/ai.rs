//! Search intelligence: offline retrieval first, remote models optional.
//!
//! 1. Local retrieval (always): scans text files in scope, ranks them with
//!    a BM25-style score and extracts the best-matching line as a snippet.
//! 2. Remote RAG (optional): POST `{"query","top_k"}` to your endpoint and
//!    expects `{"results":[{"path","text","score","line"}]}`.
//! 3. LLM answer (optional): OpenAI-compatible, Anthropic, or a custom
//!    ("Jev") endpoint receiving `{"query","model","context":[...]}`.
//!
//! Network calls go through the OS's `/usr/bin/curl` (no TLS crate). The API
//! key lives in the macOS Keychain and reaches curl on stdin, never argv.

use crate::json::{self, Json};
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;

pub const KEYCHAIN_SERVICE: &str = "com.zorganic.ai";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Off,
    OpenAi,
    Anthropic,
    Custom,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::Off, Provider::OpenAi, Provider::Anthropic, Provider::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Off => "Offline",
            Provider::OpenAi => "OpenAI-compat",
            Provider::Anthropic => "Anthropic",
            Provider::Custom => "Jev / custom",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Provider::Off => "off",
            Provider::OpenAi => "openai",
            Provider::Anthropic => "anthropic",
            Provider::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Provider {
        Provider::ALL.into_iter().find(|p| p.id() == s).unwrap_or(Provider::Off)
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Provider::Off | Provider::Custom => "",
            Provider::OpenAi => "https://openrouter.ai/api/v1/chat/completions",
            Provider::Anthropic => "https://api.anthropic.com/v1/messages",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Off | Provider::Custom => "",
            Provider::OpenAi => "anthropic/claude-sonnet-5.5",
            Provider::Anthropic => "claude-sonnet-5-5",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AiConfig {
    pub provider: Provider,
    pub endpoint: String,
    pub model: String,
    pub rag_endpoint: String,
    pub top_k: u32,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig { provider: Provider::Off, endpoint: String::new(), model: String::new(), rag_endpoint: String::new(), top_k: 8 }
    }
}

impl AiConfig {
    pub fn set_provider(&mut self, p: Provider) {
        if self.provider != p {
            self.provider = p;
            self.endpoint = p.default_endpoint().into();
            self.model = p.default_model().into();
        }
    }

    pub fn ready(&self) -> bool {
        self.provider != Provider::Off && !self.endpoint.trim().is_empty()
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("provider", Json::str(self.provider.id())),
            ("endpoint", Json::str(&self.endpoint)),
            ("model", Json::str(&self.model)),
            ("rag_endpoint", Json::str(&self.rag_endpoint)),
            ("top_k", Json::Num(self.top_k as f64)),
        ])
    }

    pub fn from_json(j: &Json) -> AiConfig {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        AiConfig {
            provider: Provider::parse(&s("provider")),
            endpoint: s("endpoint"),
            model: s("model"),
            rag_endpoint: s("rag_endpoint"),
            top_k: j.get("top_k").and_then(Json::as_f64).unwrap_or(8.0).clamp(1.0, 50.0) as u32,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    pub node: Option<u32>,
    pub path: String,
    pub line: u32,
    pub text: String,
    pub score: f32,
    pub remote: bool,
}

const MAX_FILE: u64 = 512 * 1024;

/// BM25-flavoured local retrieval over `(node, path)` candidates.
pub fn retrieve(files: &[(u32, PathBuf)], terms: &[String], top_k: usize) -> Vec<Snippet> {
    if terms.is_empty() {
        return Vec::new();
    }
    struct Doc {
        node: u32,
        path: PathBuf,
        text: String,
        tf: Vec<u32>,
    }
    let mut docs = Vec::new();
    for (node, path) in files {
        if std::fs::metadata(path).map_or(true, |m| m.len() > MAX_FILE) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let lower = text.to_lowercase();
        let tf: Vec<u32> = terms.iter().map(|t| lower.matches(t.as_str()).count() as u32).collect();
        if tf.iter().any(|&n| n > 0) {
            docs.push(Doc { node: *node, path: path.clone(), text, tf });
        }
    }
    let n = files.len().max(1) as f32;
    let idf: Vec<f32> = (0..terms.len())
        .map(|i| {
            let df = docs.iter().filter(|d| d.tf[i] > 0).count() as f32;
            ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
        })
        .collect();
    let mut scored: Vec<Snippet> = docs
        .into_iter()
        .map(|d| {
            let score = d.tf.iter().zip(&idf).map(|(&tf, w)| w * (tf as f32 * 2.2) / (tf as f32 + 1.2)).sum::<f32>();
            let (line, text) = best_line(&d.text, terms);
            Snippet { node: Some(d.node), path: d.path.to_string_lossy().into_owned(), line, text, score, remote: false }
        })
        .collect();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    scored.truncate(top_k);
    scored
}

fn best_line(text: &str, terms: &[String]) -> (u32, String) {
    let mut best = (0usize, 0u32, "");
    for (i, line) in text.lines().enumerate() {
        let l = line.to_lowercase();
        let hits = terms.iter().filter(|t| l.contains(t.as_str())).count();
        if hits > best.0 {
            best = (hits, i as u32 + 1, line);
        }
    }
    let t: String = best.2.trim().chars().take(180).collect();
    (best.1, t)
}

const SYSTEM: &str = "You are the search assistant inside Zorganic, a spatial file manager. Answer using only the provided file snippets; cite file paths. Be concise.";

fn prompt(query: &str, ctx: &[Snippet]) -> String {
    let mut p = format!("Question: {query}\n\nRetrieved context:\n");
    for (i, s) in ctx.iter().enumerate() {
        p.push_str(&format!("[{}] {}:{}\n{}\n\n", i + 1, s.path, s.line, s.text));
    }
    if ctx.is_empty() {
        p.push_str("(no local matches)\n");
    }
    p
}

type Request = (String, Vec<(String, String)>, &'static str, String);

/// Generic chat request: one system prompt + one user turn.
pub fn build_chat(cfg: &AiConfig, system: &str, user: &str) -> Result<Request, String> {
    let url = cfg.endpoint.trim().to_string();
    if url.is_empty() {
        return Err("no endpoint configured (Settings › AI)".into());
    }
    let msg = |role: &str, content: &str| Json::obj(vec![("role", Json::str(role)), ("content", Json::str(content))]);
    Ok(match cfg.provider {
        Provider::Off => return Err("AI is set to Offline".into()),
        Provider::OpenAi => (
            url,
            Vec::new(),
            "Authorization: Bearer ",
            Json::obj(vec![
                ("model", Json::str(&cfg.model)),
                ("max_tokens", Json::Num(800.0)),
                ("messages", Json::Arr(vec![msg("system", system), msg("user", user)])),
            ])
            .to_pretty(),
        ),
        Provider::Anthropic => (
            url,
            vec![("anthropic-version".into(), "2023-06-01".into())],
            "x-api-key: ",
            Json::obj(vec![
                ("model", Json::str(&cfg.model)),
                ("max_tokens", Json::Num(800.0)),
                ("system", Json::str(system)),
                ("messages", Json::Arr(vec![msg("user", user)])),
            ])
            .to_pretty(),
        ),
        Provider::Custom => (
            url,
            Vec::new(),
            "Authorization: Bearer ",
            Json::obj(vec![("system", Json::str(system)), ("query", Json::str(user)), ("model", Json::str(&cfg.model))]).to_pretty(),
        ),
    })
}

/// Search request: the custom ("Jev") endpoint also receives structured context.
pub fn build_request(cfg: &AiConfig, query: &str, ctx: &[Snippet]) -> Result<Request, String> {
    if cfg.provider != Provider::Custom {
        return build_chat(cfg, SYSTEM, &prompt(query, ctx));
    }
    let (url, headers, secret, _) = build_chat(cfg, SYSTEM, query)?;
    let body = Json::obj(vec![
        ("query", Json::str(query)),
        ("model", Json::str(&cfg.model)),
        (
            "context",
            Json::Arr(
                ctx.iter()
                    .map(|s| {
                        Json::obj(vec![
                            ("path", Json::str(&s.path)),
                            ("line", Json::Num(s.line as f64)),
                            ("text", Json::str(&s.text)),
                            ("score", Json::Num(s.score as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
    .to_pretty();
    Ok((url, headers, secret, body))
}

/// Background chat call (agent replies in the Team view).
pub fn spawn_chat(cfg: AiConfig, key: Option<String>, system: String, user: String) -> mpsc::Receiver<AiEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let ev = build_chat(&cfg, &system, &user)
            .and_then(|(url, headers, secret_hdr, body)| http_post(&url, &headers, key.map(|k| format!("{secret_hdr}{k}")), &body, 90))
            .and_then(|b| parse_answer(cfg.provider, &b));
        let _ = tx.send(match ev {
            Ok(a) => AiEvent::Answer(a),
            Err(e) => AiEvent::Error(e),
        });
    });
    rx
}

pub fn parse_answer(p: Provider, body: &str) -> Result<String, String> {
    let j = json::parse(body).map_err(|e| format!("bad JSON from provider: {e}"))?;
    if let Some(e) = j.get("error") {
        return Err(e.get("message").and_then(Json::as_str).or(e.as_str()).unwrap_or("provider error").to_string());
    }
    let text = match p {
        Provider::OpenAi => j.get("choices").and_then(|c| match c {
            Json::Arr(v) => v.first()?.get("message")?.get("content")?.as_str().map(String::from),
            _ => None,
        }),
        Provider::Anthropic => match j.get("content") {
            Some(Json::Arr(blocks)) => Some(blocks.iter().filter_map(|b| b.get("text").and_then(Json::as_str)).collect::<Vec<_>>().join("")),
            _ => None,
        },
        Provider::Custom | Provider::Off => ["answer", "text", "content", "output"].iter().find_map(|k| j.get(k).and_then(Json::as_str)).map(String::from),
    };
    text.filter(|t| !t.trim().is_empty()).ok_or_else(|| "provider reply had no text".into())
}

pub fn parse_rag(body: &str) -> Result<Vec<Snippet>, String> {
    let j = json::parse(body).map_err(|e| format!("bad JSON from RAG: {e}"))?;
    let Some(Json::Arr(items)) = j.get("results") else { return Err("RAG reply has no `results` array".into()) };
    Ok(items
        .iter()
        .map(|r| Snippet {
            node: None,
            path: r.get("path").and_then(Json::as_str).unwrap_or("").into(),
            line: r.get("line").and_then(Json::as_f64).unwrap_or(0.0) as u32,
            text: r.get("text").or(r.get("snippet")).and_then(Json::as_str).unwrap_or("").chars().take(180).collect(),
            score: r.get("score").and_then(Json::as_f64).unwrap_or(0.0) as f32,
            remote: true,
        })
        .collect())
}

fn curl_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// POST JSON via the system curl. The secret header goes through stdin.
pub fn http_post(url: &str, headers: &[(String, String)], secret: Option<String>, body: &str, timeout_s: u32) -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!("zorganic-req-{}-{}.json", std::process::id(), crate::config::unix_now()));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(&tmp).and_then(|mut f| f.write_all(body.as_bytes())).map_err(|e| e.to_string())?;
    }
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args(["-sS", "--max-time", &timeout_s.to_string(), "-X", "POST", url, "-H", "content-type: application/json", "-K", "-"]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.arg("--data-binary").arg(format!("@{}", tmp.display())).args(["-w", "\n%{http_code}"]);
    let child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let result = child.map_err(|e| format!("curl: {e}")).and_then(|mut c| {
        if let Some(mut stdin) = c.stdin.take() {
            if let Some(h) = &secret {
                let _ = writeln!(stdin, "header = {}", curl_quote(h));
            }
        }
        c.wait_with_output().map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_file(&tmp);
    let out = result?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    match code.trim().parse::<u32>() {
        Ok(c) if (200..300).contains(&c) => Ok(body.to_string()),
        Ok(c) => Err(format!("HTTP {c}: {}", body.chars().take(300).collect::<String>())),
        Err(_) => Err("no HTTP status from curl".into()),
    }
}

#[cfg(target_os = "macos")]
pub fn keychain_get(account: &str) -> Option<String> {
    let out = Command::new("/usr/bin/security").args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-a", account, "-w"]).output().ok()?;
    let k = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !k.is_empty()).then_some(k)
}

/// Store via `security -i` so the key never appears in the process list.
#[cfg(target_os = "macos")]
pub fn keychain_set(account: &str, key: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let line = format!("add-generic-password -U -s {KEYCHAIN_SERVICE} -a {account} -w {}\n", curl_quote(key));
        stdin.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Linux: libsecret (`secret-tool`, key on stdin) when installed, else a
/// 0600 file under the data dir's `keys/` (0700). Control characters rejected.
#[cfg(not(target_os = "macos"))]
fn key_file(account: &str) -> Option<PathBuf> {
    let safe: String = account.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    let root = crate::config::Paths::resolve().ok()?.root;
    Some(root.join("keys").join(safe))
}

#[cfg(not(target_os = "macos"))]
pub fn keychain_get(account: &str) -> Option<String> {
    if let Ok(out) = Command::new("secret-tool").args(["lookup", "service", KEYCHAIN_SERVICE, "account", account]).output() {
        let k = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !k.is_empty() {
            return Some(k);
        }
    }
    let k = std::fs::read_to_string(key_file(account)?).ok()?.trim().to_string();
    (!k.is_empty()).then_some(k)
}

#[cfg(not(target_os = "macos"))]
pub fn keychain_set(account: &str, key: &str) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if key.chars().any(|c| c.is_control()) {
        return Err("key contains control characters".into());
    }
    if let Ok(mut child) = Command::new("secret-tool")
        .args(["store", "--label", &format!("Zorganic {account}"), "service", KEYCHAIN_SERVICE, "account", account])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(key.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
    }
    let f = key_file(account).ok_or("no data dir")?;
    let dir = f.parent().ok_or("bad key path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let mut fh = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&f).map_err(|e| e.to_string())?;
    fh.write_all(key.as_bytes()).map_err(|e| e.to_string())
}

#[derive(Debug)]
pub enum AiEvent {
    Retrieved(Vec<Snippet>),
    Answer(String),
    Error(String),
}

/// Background deep search: local retrieval (+ remote RAG if configured).
pub fn spawn_retrieval(cfg: AiConfig, query: String, terms: Vec<String>, files: Vec<(u32, PathBuf)>) -> mpsc::Receiver<AiEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut hits = retrieve(&files, &terms, cfg.top_k as usize * 3);
        if !cfg.rag_endpoint.trim().is_empty() {
            let body = Json::obj(vec![("query", Json::str(&query)), ("top_k", Json::Num(cfg.top_k as f64))]).to_pretty();
            match http_post(cfg.rag_endpoint.trim(), &[], None, &body, 20).and_then(|b| parse_rag(&b)) {
                Ok(mut remote) => hits.append(&mut remote),
                Err(e) => {
                    let _ = tx.send(AiEvent::Error(format!("RAG endpoint: {e}")));
                }
            }
        }
        let _ = tx.send(AiEvent::Retrieved(hits));
    });
    rx
}

/// Background LLM call with the retrieved context.
pub fn spawn_answer(cfg: AiConfig, key: Option<String>, query: String, ctx: Vec<Snippet>) -> mpsc::Receiver<AiEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let ev = build_request(&cfg, &query, &ctx[..ctx.len().min(cfg.top_k as usize)])
            .and_then(|(url, headers, secret_hdr, body)| http_post(&url, &headers, key.map(|k| format!("{secret_hdr}{k}")), &body, 90))
            .and_then(|b| parse_answer(cfg.provider, &b));
        let _ = tx.send(match ev {
            Ok(a) => AiEvent::Answer(a),
            Err(e) => AiEvent::Error(e),
        });
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsindex::tests::fixture;

    #[test]
    fn local_retrieval_ranks_and_snippets() {
        let root = fixture("ai");
        std::fs::write(root.join("docs/readme.md"), "intro\nthe spatial engine renders boxes\nengine engine engine\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() { /* engine */ }\n").unwrap();
        let files = vec![(1, root.join("docs/readme.md")), (2, root.join("src/main.rs")), (3, root.join("media/photo.png"))];
        let hits = retrieve(&files, &["engine".into(), "spatial".into()], 5);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].node, Some(1), "more term hits rank first");
        assert_eq!(hits[0].line, 2, "best line contains both terms");
        assert!(hits[0].text.contains("spatial engine"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn request_shapes_and_answer_parsing() {
        let mut cfg = AiConfig::default();
        assert!(build_request(&cfg, "q", &[]).is_err());
        cfg.set_provider(Provider::Anthropic);
        let (url, headers, secret, body) = build_request(&cfg, "where is x?", &[]).unwrap();
        assert!(url.contains("anthropic.com"));
        assert_eq!(headers[0].0, "anthropic-version");
        assert_eq!(secret, "x-api-key: ");
        let j = json::parse(&body).unwrap();
        assert_eq!(j.get("model").unwrap().as_str(), Some("claude-sonnet-5-5"));
        assert_eq!(parse_answer(Provider::Anthropic, r#"{"content":[{"type":"text","text":"Hi"}]}"#).unwrap(), "Hi");
        assert_eq!(parse_answer(Provider::OpenAi, r#"{"choices":[{"message":{"content":"Yo"}}]}"#).unwrap(), "Yo");
        assert_eq!(parse_answer(Provider::Custom, r#"{"answer":"42"}"#).unwrap(), "42");
        assert_eq!(parse_answer(Provider::OpenAi, r#"{"error":{"message":"bad key"}}"#).unwrap_err(), "bad key");
        let rag = parse_rag(r#"{"results":[{"path":"/a","snippet":"s","score":0.5,"line":3}]}"#).unwrap();
        assert_eq!((rag[0].path.as_str(), rag[0].line, rag[0].remote), ("/a", 3, true));
        let back = AiConfig::from_json(&json::parse(&cfg.to_json().to_pretty()).unwrap());
        assert_eq!(back, cfg);
    }

    #[test]
    fn curl_failure_is_an_error_not_a_crash() {
        let r = http_post("http://127.0.0.1:9/never", &[], Some("Authorization: Bearer x".into()), "{}", 2);
        assert!(r.is_err());
    }
}
