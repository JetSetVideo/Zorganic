//! Subscription windows: how much of the Claude subscription is actually used.
//!
//! Claude plans meter usage in rolling 5-hour windows that start with the
//! first message. Claude Code writes every assistant message (with its token
//! usage) to `~/.claude/projects/**/*.jsonl`; this module reads those logs and
//! rebuilds the windows the same way: a window opens at the hour of the first
//! message and lasts 5 h; the next message after it ends opens a new one.
//!
//! The point is the gaps: hours where the subscription sat idle are hours a
//! queued mission could have used.

use crate::json::{self, Json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const WINDOW: u64 = 5 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Ev {
    pub t: u64,
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_create: f64,
    pub cache_read: f64,
    /// Mission id when the message came from a Zorganic mission's worktree.
    pub project: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub start: u64,
    pub end: u64,
    pub last: u64,
    pub msgs: u32,
    pub output: f64,
    pub tokens: f64,
}

/// `2026-12-07T10:25:23.950Z` → unix seconds (UTC only, which is what Claude writes).
pub fn parse_iso(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Hinnant's days_from_civil
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let t = days * 86_400 + hh * 3600 + mm * 60 + ss;
    (t >= 0).then_some(t as u64)
}

/// One JSONL line → an event, deduplicated by message id + request id.
pub fn parse_event(line: &str, seen: &mut HashSet<String>) -> Option<Ev> {
    if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
        return None;
    }
    let j = json::parse(line).ok()?;
    if j.get("type").and_then(Json::as_str) != Some("assistant") {
        return None;
    }
    let msg = j.get("message")?;
    let u = msg.get("usage")?;
    let key = format!("{}:{}", msg.get("id").and_then(Json::as_str).unwrap_or(""), j.get("requestId").and_then(Json::as_str).unwrap_or(""));
    if key != ":" && !seen.insert(key) {
        return None;
    }
    let n = |k: &str| u.get(k).and_then(Json::as_f64).unwrap_or(0.0);
    Some(Ev {
        t: parse_iso(j.get("timestamp").and_then(Json::as_str)?)?,
        model: msg.get("model").and_then(Json::as_str).unwrap_or("?").to_string(),
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_create: n("cache_creation_input_tokens"),
        cache_read: n("cache_read_input_tokens"),
        project: j.get("cwd").and_then(Json::as_str).unwrap_or("").to_string(),
    })
}

fn jsonl_files(dir: &Path, since: u64, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            if depth < 4 {
                jsonl_files(&p, since, depth + 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            let m = md.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            if m >= since {
                out.push(p);
            }
        }
    }
}

/// Every Claude Code message since `since` (unix), oldest first.
pub fn read_claude(root: &Path, since: u64) -> Vec<Ev> {
    let mut files = Vec::new();
    jsonl_files(root, since, 0, &mut files);
    let mut seen = HashSet::new();
    let mut evs: Vec<Ev> = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        evs.extend(text.lines().filter_map(|l| parse_event(l, &mut seen)).filter(|e| e.t >= since));
    }
    evs.sort_by_key(|e| e.t);
    evs
}

/// Claude-subscription usage recorded by Hermes (`~/.hermes/state.db`,
/// table `session_model_usage`), one event per session × model, dated at its
/// last call. Read-only through the system `sqlite3`; empty when absent.
pub fn read_hermes(since: u64) -> Vec<Ev> {
    let home = std::env::var("HOME").unwrap_or_default();
    let db = std::env::var("HERMES_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(&home).join(".hermes")).join("state.db");
    if !db.is_file() {
        return Vec::new();
    }
    let sql = format!(
        "select session_id, model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, coalesce(last_seen, first_seen, 0) as t \
         from session_model_usage where coalesce(last_seen, first_seen, 0) >= {since} \
         and (billing_provider like '%claude-subscription%' or billing_provider like '%claude-code%' or billing_mode in ('subscription','oauth'))"
    );
    let out = std::process::Command::new("sqlite3").arg("-readonly").arg("-json").arg(&db).arg(sql).env("PATH", crate::flow::child_path()).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    let Some(text) = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()) else { return Vec::new() };
    parse_hermes_rows(&text)
}

pub fn parse_hermes_rows(text: &str) -> Vec<Ev> {
    let Ok(Json::Arr(rows)) = json::parse(text.trim()) else { return Vec::new() };
    let mut evs: Vec<Ev> = rows
        .iter()
        .filter_map(|r| {
            let n = |k: &str| r.get(k).and_then(Json::as_f64).unwrap_or(0.0);
            Some(Ev {
                t: n("t") as u64,
                model: r.get("model").and_then(Json::as_str)?.to_string(),
                input: n("input_tokens"),
                output: n("output_tokens"),
                cache_create: n("cache_write_tokens"),
                cache_read: n("cache_read_tokens"),
                project: format!("hermes:{}", r.get("session_id").and_then(Json::as_str).unwrap_or("")),
            })
        })
        .collect();
    evs.sort_by_key(|e| e.t);
    evs
}

/// Which tool spent the tokens: "Hermes" or "Claude Code".
pub fn source_of(e: &Ev) -> &'static str {
    if e.project.starts_with("hermes:") { "Hermes" } else { "Claude Code" }
}

pub fn claude_root() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(home).join(".claude")).join("projects")
}

/// Rebuild the 5-hour windows from sorted events.
pub fn blocks(evs: &[Ev]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for e in evs {
        let tokens = e.input + e.output + e.cache_create;
        match out.last_mut() {
            Some(b) if e.t < b.end => {
                b.msgs += 1;
                b.output += e.output;
                b.tokens += tokens;
                b.last = e.t;
            }
            _ => {
                let start = e.t - e.t % 3600;
                out.push(Block { start, end: start + WINDOW, last: e.t, msgs: 1, output: e.output, tokens });
            }
        }
    }
    out
}

/// The whole subscription picture for the UI.
pub fn summary(evs: &[Ev], now: u64, days: u64, local_offset: i64, missions_queued: usize, missions_running: usize) -> Json {
    let bs = blocks(evs);
    let since = now.saturating_sub(days * 86_400);
    let recent: Vec<&Block> = bs.iter().filter(|b| b.end > since).collect();
    let current = bs.last().filter(|b| now < b.end);
    let mut by_model: HashMap<String, (f64, f64)> = HashMap::new();
    let mut by_project: HashMap<String, f64> = HashMap::new();
    // heat[d][h]: messages per local hour for the last `days` days (d = 0 oldest).
    let mut heat = vec![vec![0u32; 24]; days as usize];
    let day0 = ((since as i64 + local_offset) / 86_400) as i64;
    for e in evs.iter().filter(|e| e.t >= since) {
        let m = by_model.entry(e.model.clone()).or_default();
        m.0 += 1.0;
        m.1 += e.output;
        let p = Path::new(&e.project).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "?".into());
        *by_project.entry(p).or_default() += e.output;
        let lt = e.t as i64 + local_offset;
        let d = (lt / 86_400 - day0) as usize;
        let h = ((lt % 86_400) / 3600) as usize;
        if d < heat.len() {
            heat[d][h] += 1;
        }
    }
    let active_hours = heat.iter().flatten().filter(|&&c| c > 0).count();
    let used_secs: u64 = recent.iter().map(|b| b.end.min(now) - b.start.max(since)).sum();
    let span = now - since;
    let last = evs.last().map(|e| e.t);
    let blk = |b: &Block| {
        Json::obj(vec![
            ("start", Json::Num(b.start as f64)),
            ("end", Json::Num(b.end as f64)),
            ("last", Json::Num(b.last as f64)),
            ("msgs", Json::Num(b.msgs as f64)),
            ("output", Json::Num(b.output)),
            ("tokens", Json::Num(b.tokens)),
        ])
    };
    let mut models: Vec<_> = by_model.into_iter().collect();
    models.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    let mut projects: Vec<_> = by_project.into_iter().collect();
    projects.sort_by(|a, b| b.1.total_cmp(&a.1));
    let advice = match (current, missions_running, missions_queued) {
        (_, r, _) if r > 0 => format!("{r} mission(s) running — the subscription is working."),
        (Some(b), 0, q) if q > 0 => format!("Window open for {} more min and {q} mission(s) are queued — resume the queue or check shift hours.", (b.end - now) / 60),
        (Some(b), 0, _) => format!("Window open for {} more min with nothing running — queue a mission to use it.", (b.end - now) / 60),
        (None, 0, q) if q > 0 => format!("No window open and {q} mission(s) queued — starting one opens a fresh 5 h window."),
        _ => match last {
            Some(t) => format!("Idle for {} — queue a mission to start a fresh 5 h window.", crate::clock::Dur(now.saturating_sub(t))),
            None => "No Claude Code activity found — queue a mission to start using the subscription.".into(),
        },
    };
    Json::obj(vec![
        ("source", Json::str(&claude_root().to_string_lossy())),
        ("now", Json::Num(now as f64)),
        ("days", Json::Num(days as f64)),
        ("window_secs", Json::Num(WINDOW as f64)),
        (
            "current",
            current.map_or(Json::Null, |b| {
                let mut j = blk(b);
                if let Json::Obj(kv) = &mut j {
                    kv.push(("remaining_secs".into(), Json::Num((b.end - now) as f64)));
                }
                j
            }),
        ),
        ("last_activity", last.map_or(Json::Null, |t| Json::Num(t as f64))),
        ("windows", Json::Arr(recent.iter().map(|b| blk(b)).collect())),
        ("windows_used", Json::Num(recent.len() as f64)),
        // At most one window can be open at a time, so ~24/5 per day.
        ("windows_possible", Json::Num((span as f64 / WINDOW as f64).floor())),
        ("coverage", Json::Num(if span > 0 { used_secs as f64 / span as f64 } else { 0.0 })),
        ("active_hours", Json::Num(active_hours as f64)),
        ("hours", Json::Num((days * 24) as f64)),
        ("heat", Json::Arr(heat.iter().map(|d| Json::Arr(d.iter().map(|&c| Json::Num(c as f64)).collect())).collect())),
        ("heat_day0", Json::Num((day0 * 86_400 - local_offset) as f64)),
        ("by_model", Json::Arr(models.iter().map(|(m, (n, o))| Json::obj(vec![("model", Json::str(m)), ("msgs", Json::Num(*n)), ("output", Json::Num(*o))])).collect())),
        ("by_project", Json::Arr(projects.iter().take(12).map(|(p, o)| Json::obj(vec![("project", Json::str(p)), ("output", Json::Num(*o))])).collect())),
        ("advice", Json::str(&advice)),
    ])
}

// ───────────────────────────── plan limits ─────────────────────────────
//
// What the Claude app's "Usage" page shows: the plan name and, per limit
// (5-hour session, weekly all-models, weekly per-model), the percentage used
// and when it resets. Read from Anthropic with Claude Code's own login
// (Keychain item "Claude Code-credentials" on macOS,
// `~/.claude/.credentials.json` on Linux). The token never leaves this
// process except to api.anthropic.com, through curl's stdin; it is never
// refreshed here (that would rotate Claude Code's login).

/// Login metadata Claude Code stored; `token` is secret.
pub struct Cred {
    pub token: String,
    pub expires_ms: f64,
    pub subscription: String,
    pub tier: String,
}

fn cred_from(text: &str) -> Option<Cred> {
    let j = json::parse(text.trim()).ok()?;
    let o = j.get("claudeAiOauth")?;
    let s = |k: &str| o.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let token = s("accessToken");
    (!token.is_empty()).then(|| Cred { token, expires_ms: o.get("expiresAt").and_then(Json::as_f64).unwrap_or(0.0), subscription: s("subscriptionType"), tier: s("rateLimitTier") })
}

/// Claude Code's login: the Keychain item (macOS) and/or
/// `~/.claude/.credentials.json` (Linux, or a leftover on macOS). When both
/// exist the one that expires last is the live one.
pub fn read_cred() -> Result<Cred, String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut found: Vec<Cred> = Vec::new();
    if let Some(c) = std::fs::read_to_string(PathBuf::from(&home).join(".claude/.credentials.json")).ok().and_then(|t| cred_from(&t)) {
        found.push(c);
    }
    if cfg!(target_os = "macos") {
        let out = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", "Claude Code-credentials", "-w"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        if let Some(c) = out.ok().filter(|o| o.status.success()).and_then(|o| cred_from(&String::from_utf8_lossy(&o.stdout))) {
            found.push(c);
        }
    }
    found.into_iter().max_by(|a, b| a.expires_ms.total_cmp(&b.expires_ms)).ok_or_else(|| "Claude Code is not logged in with a Claude subscription on this machine — run `claude` once and log in with your Claude account.".to_string())
}

/// `2026-12-16T12:00:00.065018+00:00` → unix (offset honoured).
pub fn parse_iso_tz(s: &str) -> Option<u64> {
    let base = parse_iso(s)?;
    let tail = s.get(19..).unwrap_or("");
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let off = match tail.as_bytes().first() {
        Some(b'+') | Some(b'-') if tail.len() >= 6 => {
            let sign = if tail.starts_with('-') { -1 } else { 1 };
            let hh: i64 = tail.get(1..3)?.parse().ok()?;
            let mm: i64 = tail.get(4..6)?.parse().ok()?;
            sign * (hh * 3600 + mm * 60)
        }
        _ => 0,
    };
    u64::try_from(base as i64 - off).ok()
}

/// Token totals of the Claude Code messages in `[from, to)`.
pub fn tokens_between(evs: &[Ev], from: u64, to: u64) -> (u32, f64, f64, f64, f64) {
    let mut t = (0u32, 0.0, 0.0, 0.0, 0.0);
    for e in evs.iter().filter(|e| e.t >= from && e.t < to) {
        t.0 += 1;
        t.1 += e.input;
        t.2 += e.cache_create;
        t.3 += e.output;
        t.4 += e.cache_read;
    }
    t
}

const LIMITS: &[(&str, &str, u64)] = &[
    ("five_hour", "Session · 5 hours", WINDOW),
    ("seven_day", "Week · all models", 7 * 86_400),
    ("seven_day_opus", "Week · Opus", 7 * 86_400),
    ("seven_day_sonnet", "Week · Sonnet", 7 * 86_400),
];

/// Combine Anthropic's answer (percent + reset) with local token counts.
/// Pure, so it is tested without the network.
pub fn plan_json(usage: &Json, profile: Option<&Json>, cred_sub: &str, cred_tier: &str, evs: &[Ev], now: u64) -> Json {
    let org = profile.and_then(|p| p.get("organization"));
    let os = |k: &str| org.and_then(|o| o.get(k)).and_then(Json::as_str).unwrap_or("").to_string();
    let label = [os("plan_display_label"), os("plan_display_name")].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| format!("Claude {}", if cred_sub.is_empty() { "subscription" } else { cred_sub }));
    let tier = if os("rate_limit_tier").is_empty() { cred_tier.to_string() } else { os("rate_limit_tier") };
    let multiplier = tier.rsplit('_').next().filter(|m| m.ends_with('x') && m[..m.len() - 1].chars().all(|c| c.is_ascii_digit())).map(|m| format!("{}×", &m[..m.len() - 1])).unwrap_or_default();
    let meter = usage.get("meter");
    let warn = meter.and_then(|m| m.get("warning")).and_then(Json::as_f64).unwrap_or(75.0);
    let crit = meter.and_then(|m| m.get("critical")).and_then(Json::as_f64).unwrap_or(90.0);
    let week_start = usage.get("seven_day_breakdown").and_then(|b| b.get("window_started_at")).and_then(Json::as_str).and_then(parse_iso_tz);
    let mut limits = Vec::new();
    for (id, name, span) in LIMITS {
        let v = usage.get(id);
        let open = matches!(v, Some(Json::Obj(_)));
        if !open && *id != "five_hour" {
            continue; // not part of this plan, or not metered right now
        }
        let pct = v.and_then(|v| v.get("utilization_precise").or_else(|| v.get("utilization"))).and_then(Json::as_f64).unwrap_or(0.0);
        let resets = v.and_then(|v| v.get("resets_at")).and_then(Json::as_str).and_then(parse_iso_tz);
        let start = match (*id, resets) {
            ("seven_day", _) if week_start.is_some() => week_start,
            (_, Some(r)) => Some(r.saturating_sub(*span)),
            _ => None,
        };
        let mut kv: Vec<(&str, Json)> = vec![("id", Json::str(id)), ("label", Json::str(name)), ("open", Json::Bool(open)), ("window_secs", Json::Num(*span as f64))];
        if open {
            let sev = if pct >= crit { "critical" } else if pct >= warn { "warning" } else { "normal" };
            kv.push(("percent", Json::Num(pct)));
            kv.push(("severity", Json::str(sev)));
            kv.push(("resets_at", resets.map_or(Json::Null, |r| Json::Num(r as f64))));
            kv.push(("resets_in_secs", resets.map_or(Json::Null, |r| Json::Num(r.saturating_sub(now) as f64))));
            if let Some(s) = start {
                let (msgs, inp, cw, out, cr) = tokens_between(evs, s, now + 1);
                let used = inp + cw + out;
                kv.push(("window_start", Json::Num(s as f64)));
                kv.push(("msgs", Json::Num(msgs as f64)));
                kv.push(("tokens", Json::Num(used)));
                kv.push(("tokens_output", Json::Num(out)));
                kv.push(("tokens_cache_read", Json::Num(cr)));
                let mut by: Vec<(&str, f64)> = Vec::new();
                for e in evs.iter().filter(|e| e.t >= s && e.t <= now) {
                    let t = e.input + e.cache_create + e.output;
                    match by.iter_mut().find(|(n, _)| *n == source_of(e)) {
                        Some(x) => x.1 += t,
                        None => by.push((source_of(e), t)),
                    }
                }
                kv.push(("by_source", Json::Arr(by.iter().map(|(n, t)| Json::obj(vec![("name", Json::str(n)), ("tokens", Json::Num(*t))])).collect())));
                // Anthropic reports a percentage only: extrapolate the limit
                // from what this machine logged (an estimate, labelled so).
                if pct >= 1.0 && used > 0.0 {
                    let limit = used / (pct / 100.0);
                    kv.push(("tokens_limit_est", Json::Num(limit)));
                    kv.push(("tokens_left_est", Json::Num((limit - used).max(0.0))));
                }
            }
        }
        limits.push(Json::obj(kv));
    }
    let extra = usage.get("extra_usage");
    let breakdown = match usage.get("seven_day_breakdown").and_then(|b| b.get("rows")) {
        Some(Json::Arr(rows)) => rows
            .iter()
            .filter_map(|r| Some(Json::obj(vec![("name", Json::str(r.get("display_name").and_then(Json::as_str)?)), ("percent_of_limit", Json::Num(r.get("percent_of_limit").and_then(Json::as_f64).unwrap_or(0.0)))])))
            .collect(),
        _ => Vec::new(),
    };
    let last = evs.last().map(|e| e.t);
    Json::obj(vec![
        ("ok", Json::Bool(true)),
        ("plan", Json::str(&label)),
        ("tier", Json::str(&tier)),
        ("multiplier", Json::str(&multiplier)),
        ("limits", Json::Arr(limits)),
        ("breakdown", Json::Arr(breakdown)),
        ("extra_usage", Json::Bool(extra.and_then(|e| e.get("is_enabled")).and_then(Json::as_bool).unwrap_or(false))),
        ("warning_at", Json::Num(warn)),
        ("critical_at", Json::Num(crit)),
        ("last_activity", last.map_or(Json::Null, |t| Json::Num(t as f64))),
        ("checked", Json::Num(now as f64)),
        ("source", Json::str("Percent and reset times: Anthropic, account-wide (every device and app). Token counts: Claude Code logs and Hermes sessions on this machine (input + cache writes + output; cache reads shown apart). Tokens left is an estimate extrapolated from the two.")),
    ])
}

fn fetch_plan() -> Json {
    let now = crate::config::unix_now();
    let err = |msg: String| Json::obj(vec![("ok", Json::Bool(false)), ("error", Json::str(&msg)), ("checked", Json::Num(now as f64))]);
    let cred = match read_cred() {
        Ok(c) => c,
        Err(e) => return err(e),
    };
    let hdr = vec![format!("Authorization: Bearer {}", cred.token), "anthropic-beta: oauth-2025-04-20".into(), "User-Agent: zorganic".into(), "Accept: application/json".into()];
    let usage = match crate::sources::curl("https://api.anthropic.com/api/oauth/usage", &hdr, None).and_then(|t| json::parse(&t).map_err(|e| e.to_string())) {
        Ok(j) if j.get("error").is_none() => j,
        Ok(j) => {
            let m = j.get("error").and_then(|e| e.get("message").or(Some(e))).and_then(Json::as_str).unwrap_or("refused").to_string();
            let expired = cred.expires_ms > 0.0 && cred.expires_ms / 1000.0 < now as f64;
            return err(if expired { "Claude login token expired — open Claude Code once (any command) and it refreshes itself.".into() } else { format!("Anthropic refused the usage request: {m}") });
        }
        Err(e) => return err(format!("could not reach Anthropic: {e}")),
    };
    let profile = crate::sources::curl("https://api.anthropic.com/api/oauth/profile", &hdr, None).ok().and_then(|t| json::parse(&t).ok());
    let since = now.saturating_sub(8 * 86_400);
    let mut evs = read_claude(&claude_root(), since);
    evs.extend(read_hermes(since));
    evs.sort_by_key(|e| e.t);
    plan_json(&usage, profile.as_ref(), &cred.subscription, &cred.tier, &evs, now)
}

struct PlanCache {
    at: u64,
    data: Option<Json>,
    /// Last successful answer: shown (marked stale) when a refresh fails.
    good: Option<Json>,
    busy: bool,
    loaded: bool,
}
static PLAN: std::sync::Mutex<PlanCache> = std::sync::Mutex::new(PlanCache { at: 0, data: None, good: None, busy: false, loaded: false });
pub const PLAN_TTL: u64 = 60;
/// After a failure (e.g. Anthropic's 429) wait this long before asking again.
pub const PLAN_BACKOFF: u64 = 300;

/// Merge a fresh answer with the last good one: a failed refresh keeps the
/// numbers on screen and says why they are not current.
pub fn merge_plan(fresh: Json, good: Option<&Json>) -> Json {
    if fresh.get("ok").and_then(Json::as_bool) == Some(true) {
        return fresh;
    }
    match good {
        Some(g) => {
            let mut j = g.clone();
            if let Json::Obj(kv) = &mut j {
                kv.retain(|(k, _)| k != "stale" && k != "warning");
                kv.push(("stale".into(), Json::Bool(true)));
                kv.push(("warning".into(), fresh.get("error").cloned().unwrap_or(Json::Null)));
            }
            j
        }
        None => fresh,
    }
}

/// The latest plan picture. Never blocks on the network: a stale cache
/// starts a background refresh and returns what it has (or `loading`).
/// The last good answer persists in `<root>/claude-plan.json`, so restarts
/// don't re-ask Anthropic and a rate limit never blanks the meter.
pub fn plan_status(root: &Path, force: bool) -> Json {
    let now = crate::config::unix_now();
    let Ok(mut c) = PLAN.lock() else { return Json::obj(vec![("ok", Json::Bool(false)), ("error", Json::str("plan cache poisoned"))]) };
    if !c.loaded {
        c.loaded = true;
        if let Some(j) = std::fs::read_to_string(root.join("claude-plan.json")).ok().and_then(|t| json::parse(&t).ok()) {
            c.at = j.get("checked").and_then(Json::as_f64).unwrap_or(0.0) as u64;
            c.good = Some(j.clone());
            c.data = Some(j);
        }
    }
    let failed = c.data.as_ref().is_some_and(|d| d.get("stale").is_some() || d.get("ok").and_then(Json::as_bool) == Some(false));
    let ttl = if failed { PLAN_BACKOFF } else { PLAN_TTL };
    let stale = (force && !failed) || c.data.is_none() || now >= c.at + ttl;
    if stale && !c.busy {
        c.busy = true;
        let root = root.to_path_buf();
        std::thread::Builder::new()
            .name("zorganic-claude-plan".into())
            .spawn(move || {
                let j = fetch_plan();
                if let Ok(mut c) = PLAN.lock() {
                    c.at = crate::config::unix_now();
                    if j.get("ok").and_then(Json::as_bool) == Some(true) {
                        let _ = crate::config::atomic_write(&root.join("claude-plan.json"), j.to_pretty().as_bytes());
                        c.good = Some(j.clone());
                    }
                    c.data = Some(merge_plan(j, c.good.as_ref()));
                    c.busy = false;
                }
            })
            .ok();
    }
    match &c.data {
        Some(j) => {
            let mut j = j.clone();
            if let Json::Obj(kv) = &mut j {
                kv.push(("refreshing".into(), Json::Bool(c.busy)));
                if failed {
                    kv.push(("retry_at".into(), Json::Num((c.at + PLAN_BACKOFF) as f64)));
                }
                // reset countdowns move with the clock, not with the cache
                if let Some((_, Json::Arr(ls))) = kv.iter_mut().find(|(k, _)| k == "limits") {
                    for l in ls {
                        let r = l.get("resets_at").and_then(Json::as_f64);
                        if let (Some(r), Json::Obj(lkv)) = (r, l) {
                            for (k, v) in lkv.iter_mut() {
                                if k == "resets_in_secs" {
                                    *v = Json::Num((r - now as f64).max(0.0));
                                }
                            }
                        }
                    }
                }
            }
            j
        }
        None => Json::obj(vec![("ok", Json::Bool(false)), ("loading", Json::Bool(true)), ("error", Json::str("asking Anthropic for your plan usage…"))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_limits_combine_percent_and_local_tokens() {
        let usage = json::parse(r#"{"five_hour":null,"seven_day":{"utilization":17.0,"utilization_precise":16.3,"resets_at":"2026-12-16T12:00:00.065018+00:00"},"seven_day_opus":null,"extra_usage":{"is_enabled":false},"meter":{"warning":75.0,"critical":90.0},"seven_day_breakdown":{"window_started_at":"2026-12-09T11:59:59.621437+00:00","rows":[{"display_name":"Claude Code","percent_of_limit":17}]}}"#).unwrap();
        let profile = json::parse(r#"{"organization":{"plan_display_label":"Ultra plan","rate_limit_tier":"default_claude_max_20x"}}"#).unwrap();
        let start = parse_iso_tz("2026-12-09T11:59:59Z").unwrap();
        let now = start + 5 * 86_400;
        let evs = vec![ev(start - 10, 999.0), ev(start + 100, 100.0), ev(start + 200, 63.0)];
        let j = plan_json(&usage, Some(&profile), "max", "", &evs, now);
        assert_eq!(j.get("plan").and_then(Json::as_str), Some("Ultra plan"));
        assert_eq!(j.get("multiplier").and_then(Json::as_str), Some("20×"));
        let Some(Json::Arr(ls)) = j.get("limits") else { panic!("limits") };
        assert_eq!(ls.len(), 2, "five_hour (closed) + seven_day; opus null is skipped");
        assert_eq!(ls[0].get("open").and_then(Json::as_bool), Some(false));
        let w = &ls[1];
        assert_eq!(w.get("percent").and_then(Json::as_f64), Some(16.3));
        assert_eq!(w.get("severity").and_then(Json::as_str), Some("normal"));
        assert_eq!(w.get("msgs").and_then(Json::as_f64), Some(2.0), "the event before the window is excluded");
        assert_eq!(w.get("tokens").and_then(Json::as_f64), Some(165.0)); // (1+100) + (1+63)
        let limit = w.get("tokens_limit_est").and_then(Json::as_f64).unwrap();
        assert!((limit - 165.0 / 0.163).abs() < 1e-6);
        assert!((w.get("tokens_left_est").and_then(Json::as_f64).unwrap() - (limit - 165.0)).abs() < 1e-6);
        assert_eq!(w.get("resets_in_secs").and_then(Json::as_f64), Some((parse_iso_tz("2026-12-16T12:00:00Z").unwrap() - now) as f64));
    }

    #[test]
    fn failed_refresh_keeps_last_good_numbers() {
        let good = json::parse(r#"{"ok":true,"plan":"Ultra plan","limits":[]}"#).unwrap();
        let bad = json::parse(r#"{"ok":false,"error":"Rate limited"}"#).unwrap();
        let m = merge_plan(bad.clone(), Some(&good));
        assert_eq!(m.get("plan").and_then(Json::as_str), Some("Ultra plan"));
        assert_eq!(m.get("stale").and_then(Json::as_bool), Some(true));
        assert_eq!(m.get("warning").and_then(Json::as_str), Some("Rate limited"));
        assert_eq!(merge_plan(bad.clone(), None), bad, "nothing good yet: the error shows");
        assert_eq!(merge_plan(good.clone(), Some(&m)), good, "a fresh success replaces everything");
    }

    #[test]
    fn hermes_rows_become_events() {
        let rows = r#"[{"session_id":"s2","model":"claude-opus-5-5","input_tokens":10,"output_tokens":20,"cache_read_tokens":300,"cache_write_tokens":40,"t":200.5},{"session_id":"s1","model":"claude-opus-5-5","input_tokens":1,"output_tokens":2,"cache_read_tokens":3,"cache_write_tokens":4,"t":100}]"#;
        let e = parse_hermes_rows(rows);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].t, e[0].cache_create, source_of(&e[0])), (100, 4.0, "Hermes"));
        assert_eq!((e[1].output, e[1].cache_read), (20.0, 300.0));
        assert!(parse_hermes_rows("").is_empty());
    }

    #[test]
    fn iso_with_offsets() {
        assert_eq!(parse_iso_tz("2026-12-16T12:00:00.065018+00:00"), parse_iso("2026-12-16T12:00:00Z"));
        assert_eq!(parse_iso_tz("2026-12-16T13:00:00+01:00"), parse_iso("2026-12-16T12:00:00Z"));
        assert_eq!(parse_iso_tz("2026-12-16T07:00:00-05:00"), parse_iso("2026-12-16T12:00:00Z"));
    }

    fn ev(t: u64, out: f64) -> Ev {
        Ev { t, model: "claude-opus-5-5".into(), input: 1.0, output: out, cache_create: 0.0, cache_read: 0.0, project: "/x/Proj".into() }
    }

    #[test]
    fn iso_parse() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-12-07T10:25:23.950Z"), Some(1_796_639_123));
        assert_eq!(parse_iso("2000-02-29T12:00:00Z"), Some(951_825_600));
        assert_eq!(parse_iso("garbage"), None);
        assert_eq!(parse_iso("2026-13-07T10:25:23Z"), None);
    }

    #[test]
    fn windows_open_on_the_hour_and_last_five_hours() {
        let h = 3600;
        let base = 1_000 * h;
        let evs = vec![ev(base + 600, 10.0), ev(base + 4 * h, 5.0), ev(base + 5 * h + 1, 1.0), ev(base + 20 * h, 2.0)];
        let b = blocks(&evs);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].start, b[0].end, b[0].msgs, b[0].output), (base, base + 5 * h, 2, 15.0));
        assert_eq!(b[1].start, base + 5 * h);
        assert_eq!(b[2].start, base + 20 * h);
    }

    #[test]
    fn dedupes_streamed_duplicates() {
        let line = r#"{"type":"assistant","requestId":"r1","timestamp":"2026-12-07T10:25:23.950Z","cwd":"/a/B","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":2,"output_tokens":261,"cache_creation_input_tokens":38235,"cache_read_input_tokens":25283}}}"#;
        let mut seen = HashSet::new();
        let e = parse_event(line, &mut seen).unwrap();
        assert_eq!((e.output, e.cache_create, e.model.as_str()), (261.0, 38235.0, "claude-opus-5-5"));
        assert!(parse_event(line, &mut seen).is_none());
        assert!(parse_event(r#"{"type":"user","message":{"usage":{}}}"#, &mut seen).is_none());
    }

    #[test]
    fn summary_reports_current_window_and_heat() {
        let now = 1_000 * 3600 + 7200;
        let evs = vec![ev(now - 3000, 100.0), ev(now - 60, 50.0)];
        let s = summary(&evs, now, 7, 0, 2, 0);
        let cur = s.get("current").unwrap();
        assert_eq!(cur.get("msgs").and_then(Json::as_f64), Some(2.0));
        assert!(cur.get("remaining_secs").and_then(Json::as_f64).unwrap() > 0.0);
        assert_eq!(s.get("windows_used").and_then(Json::as_f64), Some(1.0));
        assert!(s.get("advice").and_then(Json::as_str).unwrap().contains("queued"));
        let heat = match s.get("heat") {
            Some(Json::Arr(d)) => d.len(),
            _ => 0,
        };
        assert_eq!(heat, 7);
    }
}
