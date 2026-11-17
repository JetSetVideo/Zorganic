//! Swarm mesh: the 15-persona roster and the structured event bus.
//!
//! Every event answers the seven questions: **who** (`from`) told **whom**
//! (`to`) **what**, **where**, **when**, **how** and **why** — plus a status
//! and, when it belongs to a pipeline run, the run id and step number.
//! Events are validated, stamped with a monotonic `seq` and the receive time,
//! kept in a bounded ring and (in the app) appended to `mesh.jsonl` so the
//! history survives restarts. Nothing here invents traffic: the ring only
//! fills from real ingress (`POST /api/mesh`), pipeline steps that really
//! ran, or the server reporting its own work.

use crate::json::{self, Json};
use std::collections::VecDeque;
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub const RING_CAP: usize = 2000;
const MAX_FIELD: usize = 400;
const MAX_PAYLOAD: usize = 16 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Persona {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub focus: &'static str,
    /// build · quality · design · intelligence · infra
    pub discipline: &'static str,
}

pub const PERSONAS: [Persona; 15] = [
    Persona { id: "agent:programmer", name: "Full-Stack Programmer", short: "Programmer", focus: "Deno 2, TS, Three.js, Python, OpenCV", discipline: "build" },
    Persona { id: "agent:refactorisation", name: "Refactorisation Expert", short: "Refactor", focus: "DRY, AST transforms, dead code", discipline: "build" },
    Persona { id: "agent:artist", name: "Artist / Media Director", short: "Artist", focus: "ComfyUI, Midjourney, ElevenLabs, Blender", discipline: "build" },
    Persona { id: "agent:logician", name: "Logician", short: "Logician", focus: "races, state drift, contradictions", discipline: "quality" },
    Persona { id: "agent:security", name: "Security Expert", short: "Security", focus: "CSP, key vaulting, sandboxing", discipline: "quality" },
    Persona { id: "agent:redteam", name: "Hack & Exploitation Expert", short: "Red team", focus: "fuzzing, boundary tests", discipline: "quality" },
    Persona { id: "agent:mathematician", name: "Mathematician", short: "Math", focus: "spatial equations, physics, graphs", discipline: "quality" },
    Persona { id: "agent:design", name: "Design Architect", short: "Design", focus: "depth rules, tokens, theme scales", discipline: "design" },
    Persona { id: "agent:uiux", name: "UI/UX Specialist", short: "UI/UX", focus: "3-click rule, what the user sees", discipline: "design" },
    Persona { id: "agent:ai", name: "AI Expert", short: "AI", focus: "prompt strategy, context pruning, evals", discipline: "intelligence" },
    Persona { id: "agent:datascience", name: "Data Science Expert", short: "Data", focus: "logs, embeddings, datasets", discipline: "intelligence" },
    Persona { id: "agent:optimization", name: "Optimization Specialist", short: "Optimizer", focus: "memory, tokens, GPU throttles", discipline: "intelligence" },
    Persona { id: "agent:efficiency", name: "Efficiency Agent", short: "Efficiency", focus: "latency, build cost, concurrency", discipline: "infra" },
    Persona { id: "agent:network", name: "Network Specialist", short: "Network", focus: "WebSockets, tunnels, SSH", discipline: "infra" },
    Persona { id: "agent:tuning", name: "Efficiency Specialist", short: "Tuning", focus: "pipeline bottlenecks, local models", discipline: "infra" },
];

pub fn persona(id: &str) -> Option<&'static Persona> {
    PERSONAS.iter().find(|p| p.id == id)
}

/// Non-persona endpoints always allowed on the bus.
pub const SPECIAL: [&str; 2] = ["zorganic", "*"];

pub const STATUSES: [&str; 7] = ["info", "start", "ok", "warn", "error", "denied", "skipped"];

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub seq: u64,
    pub received: u64,
    pub timestamp: String,
    pub from: String,
    pub to: String,
    pub r#where: String,
    pub when: String,
    pub what: String,
    pub how: String,
    pub why: String,
    pub status: String,
    pub run: u64,
    pub step: u32,
    pub payload: Json,
}

impl Event {
    /// Builder for events the app itself emits.
    pub fn sys(from: &str, to: &str, r#where: &str, what: &str, how: &str, why: &str, status: &str) -> Event {
        let now = crate::config::unix_now();
        Event {
            seq: 0,
            received: now,
            timestamp: iso(now),
            from: from.into(),
            to: to.into(),
            r#where: r#where.into(),
            when: String::new(),
            what: what.into(),
            how: how.into(),
            why: why.into(),
            status: status.into(),
            run: 0,
            step: 0,
            payload: Json::Null,
        }
    }

    pub fn run(mut self, run: u64, step: u32) -> Event {
        self.run = run;
        self.step = step;
        self
    }

    pub fn payload(mut self, p: Json) -> Event {
        self.payload = p;
        self
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("seq", Json::Num(self.seq as f64)),
            ("received", Json::Num(self.received as f64)),
            ("timestamp", Json::str(&self.timestamp)),
            ("from", Json::str(&self.from)),
            ("to", Json::str(&self.to)),
            ("where", Json::str(&self.r#where)),
            ("when", Json::str(&self.when)),
            ("what", Json::str(&self.what)),
            ("how", Json::str(&self.how)),
            ("why", Json::str(&self.why)),
            ("status", Json::str(&self.status)),
            ("run", Json::Num(self.run as f64)),
            ("step", Json::Num(self.step as f64)),
            ("payload", self.payload.clone()),
        ])
    }

    fn from_json(j: &Json) -> Option<Event> {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let n = |k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        Some(Event {
            seq: n("seq") as u64,
            received: n("received") as u64,
            timestamp: s("timestamp"),
            from: j.get("from")?.as_str()?.to_string(),
            to: s("to"),
            r#where: s("where"),
            when: s("when"),
            what: s("what"),
            how: s("how"),
            why: s("why"),
            status: s("status"),
            run: n("run") as u64,
            step: n("step") as u32,
            payload: j.get("payload").cloned().unwrap_or(Json::Null),
        })
    }
}

/// Validate an incoming event. `from`/`to` must be personas, `zorganic`,
/// `*`, or an actor the caller vouches for (`is_actor`, e.g. a graph user).
pub fn validate(j: &Json, now: u64, is_actor: &dyn Fn(&str) -> bool) -> Result<Event, String> {
    let field = |k: &str, required: bool| -> Result<String, String> {
        match j.get(k) {
            Some(Json::Str(s)) if s.chars().count() <= MAX_FIELD => {
                if required && s.trim().is_empty() {
                    Err(format!("`{k}` is empty"))
                } else {
                    Ok(s.clone())
                }
            }
            Some(Json::Str(_)) => Err(format!("`{k}` longer than {MAX_FIELD} chars")),
            Some(_) => Err(format!("`{k}` must be a string")),
            None if required => Err(format!("`{k}` is required")),
            None => Ok(String::new()),
        }
    };
    if !matches!(j, Json::Obj(_)) {
        return Err("event must be a JSON object".into());
    }
    let from = field("from", true)?;
    let to = field("to", true)?;
    for id in [&from, &to] {
        if !(SPECIAL.contains(&id.as_str()) || persona(id).is_some() || is_actor(id)) {
            return Err(format!("unknown actor `{id}`"));
        }
    }
    if from == "*" {
        return Err("`from` cannot be the broadcast address".into());
    }
    let status = field("status", false)?;
    let status = if status.is_empty() { "info".to_string() } else { status };
    if !STATUSES.contains(&status.as_str()) {
        return Err(format!("`status` must be one of {}", STATUSES.join(", ")));
    }
    let payload = j.get("payload").cloned().unwrap_or(Json::Null);
    if payload.to_pretty().len() > MAX_PAYLOAD {
        return Err(format!("payload larger than {MAX_PAYLOAD} bytes"));
    }
    let timestamp = field("timestamp", false)?;
    let num = |k: &str| j.get(k).and_then(Json::as_f64).filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0);
    Ok(Event {
        seq: 0,
        received: now,
        timestamp: if timestamp.is_empty() { iso(now) } else { timestamp },
        from,
        to,
        r#where: field("where", true)?,
        when: field("when", false)?,
        what: field("what", true)?,
        how: field("how", false)?,
        why: field("why", false)?,
        status,
        run: num("run") as u64,
        step: num("step") as u32,
        payload,
    })
}

/// `2026-11-06T11:58:07Z`
pub fn iso(unix: u64) -> String {
    let s = crate::config::format_utc(unix); // "YYYY-MM-DD HH:MM UTC"
    format!("{}T{}:{:02}Z", &s[..10], &s[11..16], unix % 60)
}

#[derive(Default)]
pub struct Mesh {
    ring: VecDeque<Event>,
    next_seq: u64,
    log: Option<PathBuf>,
}

impl Mesh {
    /// A mesh that appends every event to `path` and starts from its tail.
    pub fn with_log(path: &Path) -> Mesh {
        let mut m = Mesh::default();
        if let Ok(text) = std::fs::read_to_string(path) {
            let lines: Vec<&str> = text.lines().collect();
            for l in &lines[lines.len().saturating_sub(RING_CAP)..] {
                if let Some(e) = json::parse(l).ok().as_ref().and_then(Event::from_json) {
                    m.next_seq = m.next_seq.max(e.seq);
                    m.ring.push_back(e);
                }
            }
        }
        m.log = Some(path.to_path_buf());
        m
    }

    pub fn push(&mut self, mut e: Event) -> u64 {
        self.next_seq += 1;
        e.seq = self.next_seq;
        if let Some(p) = &self.log {
            let line = compact(&e.to_json());
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "{line}");
            }
        }
        if self.ring.len() == RING_CAP {
            self.ring.pop_front();
        }
        self.ring.push_back(e);
        self.next_seq
    }

    /// Events with `seq > after`, oldest first, at most `limit` (the newest).
    pub fn since(&self, after: u64, limit: usize) -> Vec<&Event> {
        let skip = self.ring.iter().position(|e| e.seq > after).unwrap_or(self.ring.len());
        let avail = self.ring.len() - skip;
        self.ring.iter().skip(skip + avail.saturating_sub(limit)).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Event> {
        self.ring.iter()
    }

    pub fn len(&self) -> usize {
        self.ring.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ring.is_empty()
    }

    pub fn last_seq(&self) -> u64 {
        self.next_seq
    }

    /// Per-persona activity (sent, received, errors, last event) for avatars.
    pub fn activity(&self) -> Json {
        Json::Arr(
            PERSONAS
                .iter()
                .map(|p| {
                    let (mut sent, mut recv, mut errors) = (0u32, 0u32, 0u32);
                    let mut last: Option<&Event> = None;
                    for e in &self.ring {
                        let (s, r) = (e.from == p.id, e.to == p.id || e.to == "*");
                        if s {
                            sent += 1;
                            if matches!(e.status.as_str(), "error" | "denied") {
                                errors += 1;
                            }
                        }
                        if r {
                            recv += 1;
                        }
                        if s || r {
                            last = Some(e);
                        }
                    }
                    Json::obj(vec![
                        ("id", Json::str(p.id)),
                        ("name", Json::str(p.name)),
                        ("short", Json::str(p.short)),
                        ("focus", Json::str(p.focus)),
                        ("discipline", Json::str(p.discipline)),
                        ("sent", Json::Num(sent as f64)),
                        ("received", Json::Num(recv as f64)),
                        ("errors", Json::Num(errors as f64)),
                        ("last", last.map_or(Json::Null, Event::to_json)),
                    ])
                })
                .collect(),
        )
    }
}

/// Single-line JSON (JSONL) from the pretty printer.
pub fn compact(j: &Json) -> String {
    let mut out = String::new();
    let mut in_str = false;
    let mut esc = false;
    for c in j.to_pretty().chars() {
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(src: &str) -> Result<Event, String> {
        validate(&json::parse(src).unwrap(), 1_793_000_000, &|id| id == "user:max")
    }

    #[test]
    fn roster_is_fifteen_unique_with_disciplines() {
        let mut ids: Vec<_> = PERSONAS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 15);
        for d in ["build", "quality", "design", "intelligence", "infra"] {
            assert!(PERSONAS.iter().any(|p| p.discipline == d), "{d}");
        }
    }

    #[test]
    fn accepts_spec_example_with_why() {
        let e = ev(r#"{"timestamp":"2026-11-06T11:58:00Z","from":"agent:programmer","to":"agent:refactorisation",
            "where":"src/components/NodeCanvas.tsx","when":"post-render","what":"AST Mutation","how":"Async Worker Loop",
            "why":"duplicate render paths","status":"ok","run":3,"step":2,"payload":{"diff_lines":42,"execution_ms":12}}"#)
        .unwrap();
        assert_eq!(e.what, "AST Mutation");
        assert_eq!(e.why, "duplicate render paths");
        assert_eq!((e.run, e.step), (3, 2));
        assert_eq!(e.payload.get("diff_lines").and_then(Json::as_f64), Some(42.0));
    }

    #[test]
    fn rejects_bad_events() {
        assert!(ev(r#"{"from":"nobody","to":"*","where":"x","what":"y"}"#).unwrap_err().contains("unknown actor"));
        assert!(ev(r#"{"from":"user:max","to":"*","where":"x","what":"y"}"#).is_ok(), "graph users are actors");
        assert!(ev(r#"{"from":"*","to":"user:max","where":"x","what":"y"}"#).is_err());
        assert!(ev(r#"{"from":"user:max","to":"*","what":"y"}"#).unwrap_err().contains("where"));
        assert!(ev(r#"{"from":"user:max","to":"*","where":"  ","what":"y"}"#).is_err());
        assert!(ev(r#"{"from":"user:max","to":"*","where":3,"what":"y"}"#).is_err());
        assert!(ev(r#"{"from":"user:max","to":"*","where":"a","what":"y","status":"great"}"#).is_err());
        assert!(ev(r#"[1]"#).is_err());
        let long = "x".repeat(500);
        assert!(ev(&format!(r#"{{"from":"user:max","to":"*","where":"{long}","what":"y"}}"#)).is_err());
        let big = "y".repeat(17000);
        assert!(ev(&format!(r#"{{"from":"user:max","to":"*","where":"a","what":"y","payload":"{big}"}}"#)).is_err());
    }

    #[test]
    fn ring_is_bounded_ordered_and_counts_errors() {
        let mut m = Mesh::default();
        let base = ev(r#"{"from":"agent:ai","to":"*","where":"a","what":"boom","status":"error"}"#).unwrap();
        for _ in 0..RING_CAP + 5 {
            m.push(base.clone());
        }
        assert_eq!(m.len(), RING_CAP);
        let tail = m.since(RING_CAP as u64, 3);
        assert_eq!(tail.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![RING_CAP as u64 + 3, RING_CAP as u64 + 4, RING_CAP as u64 + 5]);
        assert!(m.since(m.last_seq(), 10).is_empty());
        let Json::Arr(rows) = m.activity() else { panic!() };
        let ai = rows.iter().find(|r| r.get("id").and_then(Json::as_str) == Some("agent:ai")).unwrap();
        assert_eq!(ai.get("errors").and_then(Json::as_f64), Some(RING_CAP as f64));
        let opt = rows.iter().find(|r| r.get("id").and_then(Json::as_str) == Some("agent:optimization")).unwrap();
        assert_eq!(opt.get("received").and_then(Json::as_f64), Some(RING_CAP as f64), "broadcast reaches everyone");
    }

    #[test]
    fn log_persists_and_resumes_seq() {
        let p = std::env::temp_dir().join(format!("zorganic-mesh-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            let mut m = Mesh::with_log(&p);
            m.push(Event::sys("zorganic", "agent:network", "here", "line \"one\"\nnext", "how", "why", "ok"));
            m.push(Event::sys("zorganic", "*", "here", "two", "", "", "info"));
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.lines().count(), 2, "one event per line");
        let mut m = Mesh::with_log(&p);
        assert_eq!(m.len(), 2);
        assert_eq!(m.iter().next().unwrap().what, "line \"one\"\nnext");
        assert_eq!(m.push(Event::sys("zorganic", "*", "x", "three", "", "", "info")), 3);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn iso_format() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_793_015_880), "2026-10-26T11:58:00Z");
    }
}
