//! The organisation graph: every asset Zorganic manages, and how they bind.
//!
//! A typed property graph (Neo4j-style nodes + relations) that also reads as
//! relational tables (one table per kind, one column per property), so the
//! same data can be walked **vertically** (containment, membership,
//! ownership: who is inside whom) and **horizontally** (uses, runs-on,
//! depends-on, talks-to: who works with whom).
//!
//! Rights live on the graph too. `access(actor, target)` answers *what* an
//! actor may do *where* and returns the proof chain — the *why* — so the UI
//! can always show the reason, never just a yes/no.
//!
//! Pure: no I/O except `load`/`save`. Detection of real hardware/software
//! happens elsewhere and is passed in as [`SeedInputs`].

use crate::agents::{ADMIN, R, W, X};
use crate::config::{atomic_write, unix_now};
use crate::json::{self, Json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

pub const ALL_RIGHTS: u8 = R | W | X | ADMIN;
const MAX_NAME: usize = 120;
const MAX_PROPS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    User,
    Team,
    Agent,
    Device,
    Software,
    Service,
    Project,
    Storage,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::User, Kind::Team, Kind::Agent, Kind::Project, Kind::Software, Kind::Service, Kind::Device, Kind::Storage];

    pub fn id(self) -> &'static str {
        match self {
            Kind::User => "user",
            Kind::Team => "team",
            Kind::Agent => "agent",
            Kind::Device => "device",
            Kind::Software => "software",
            Kind::Service => "service",
            Kind::Project => "project",
            Kind::Storage => "storage",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }

    /// Actors can hold rights; the others are places/things rights apply to.
    pub fn is_actor(self) -> bool {
        matches!(self, Kind::User | Kind::Team | Kind::Agent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prov {
    /// Probed on this machine at startup.
    Detected,
    /// Named in the plan but not connected yet.
    Declared,
    /// Created or edited by a person.
    User,
}

impl Prov {
    pub fn id(self) -> &'static str {
        match self {
            Prov::Detected => "detected",
            Prov::Declared => "declared",
            Prov::User => "user",
        }
    }
    pub fn parse(s: &str) -> Prov {
        match s {
            "detected" => Prov::Detected,
            "declared" => Prov::Declared,
            _ => Prov::User,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rel {
    Contains,
    MemberOf,
    Owns,
    Manages,
    RunsOn,
    Uses,
    DependsOn,
    TalksTo,
    Grants,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
    Rights,
}

impl Rel {
    pub const ALL: [Rel; 9] = [Rel::Contains, Rel::MemberOf, Rel::Owns, Rel::Manages, Rel::RunsOn, Rel::Uses, Rel::DependsOn, Rel::TalksTo, Rel::Grants];

    pub fn id(self) -> &'static str {
        match self {
            Rel::Contains => "contains",
            Rel::MemberOf => "member_of",
            Rel::Owns => "owns",
            Rel::Manages => "manages",
            Rel::RunsOn => "runs_on",
            Rel::Uses => "uses",
            Rel::DependsOn => "depends_on",
            Rel::TalksTo => "talks_to",
            Rel::Grants => "grants",
        }
    }

    pub fn parse(s: &str) -> Option<Rel> {
        Rel::ALL.into_iter().find(|r| r.id() == s)
    }

    pub fn axis(self) -> Axis {
        match self {
            Rel::Contains | Rel::MemberOf | Rel::Owns | Rel::Manages => Axis::Vertical,
            Rel::Grants => Axis::Rights,
            _ => Axis::Horizontal,
        }
    }

    /// Plain-English verb for sentences ("Logician is member of Expert swarm").
    pub fn verb(self) -> &'static str {
        match self {
            Rel::Contains => "contains",
            Rel::MemberOf => "is member of",
            Rel::Owns => "owns",
            Rel::Manages => "manages",
            Rel::RunsOn => "runs on",
            Rel::Uses => "uses",
            Rel::DependsOn => "depends on",
            Rel::TalksTo => "talks to",
            Rel::Grants => "is granted",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub status: String,
    pub prov: Prov,
    pub props: Vec<(String, Json)>,
    pub updated: u64,
}

impl Entity {
    pub fn new(kind: Kind, slug: &str, name: &str, prov: Prov) -> Entity {
        Entity { id: format!("{}:{}", kind.id(), slugify(slug)), kind, name: name.to_string(), status: String::new(), prov, props: Vec::new(), updated: 0 }
    }

    pub fn with(mut self, k: &str, v: Json) -> Entity {
        self.set(k, v);
        self
    }

    pub fn status(mut self, s: &str) -> Entity {
        self.status = s.to_string();
        self
    }

    pub fn set(&mut self, k: &str, v: Json) {
        match self.props.iter_mut().find(|(key, _)| key == k) {
            Some(slot) => slot.1 = v,
            None => self.props.push((k.to_string(), v)),
        }
    }

    pub fn prop(&self, k: &str) -> Option<&Json> {
        self.props.iter().find(|(key, _)| key == k).map(|(_, v)| v)
    }
}

/// A directed, typed relation. `Grants` carries rights; every edge carries a
/// human reason so the UI can answer "why is this here?".
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub rel: Rel,
    pub rights: u8,
    pub why: String,
    pub since: u64,
}

impl Edge {
    pub fn new(from: &str, rel: Rel, to: &str, why: &str) -> Edge {
        Edge { from: from.into(), to: to.into(), rel, rights: 0, why: why.into(), since: 0 }
    }
    pub fn grant(from: &str, rights: u8, to: &str, why: &str) -> Edge {
        Edge { from: from.into(), to: to.into(), rel: Rel::Grants, rights, why: why.into(), since: 0 }
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let t = out.trim_matches('-');
    if t.is_empty() { "x".into() } else { t.chars().take(64).collect() }
}

pub fn rights_str(r: u8) -> String {
    let mut s = String::new();
    for (b, c) in [(R, 'R'), (W, 'W'), (X, 'X'), (ADMIN, 'A')] {
        if r & b != 0 {
            s.push(c);
        }
    }
    if s.is_empty() { "—".into() } else { s }
}

pub fn parse_rights(s: &str) -> u8 {
    s.chars().fold(0, |acc, c| {
        acc | match c.to_ascii_uppercase() {
            'R' => R,
            'W' => W,
            'X' => X,
            'A' => ADMIN,
            _ => 0,
        }
    })
}

/// One step of a proof: the edge that justifies part of a right.
#[derive(Clone, Debug, PartialEq)]
pub struct Proof {
    pub rights: u8,
    pub chain: Vec<Edge>,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub entities: Vec<Entity>,
    pub edges: Vec<Edge>,
    index: HashMap<String, usize>,
}

impl Graph {
    pub fn get(&self, id: &str) -> Option<&Entity> {
        self.index.get(id).map(|&i| &self.entities[i])
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Entity> {
        self.index.get(id).copied().map(move |i| &mut self.entities[i])
    }

    pub fn name_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.get(id).map_or(id, |e| e.name.as_str())
    }

    fn reindex(&mut self) {
        self.index = self.entities.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
    }

    /// Insert or merge. Detected data refreshes props/status but never
    /// overwrites a person's edits of the name.
    pub fn upsert(&mut self, mut e: Entity) -> Result<(), String> {
        validate_entity(&e)?;
        if e.updated == 0 {
            e.updated = unix_now();
        }
        match self.index.get(&e.id).copied() {
            Some(i) => {
                let cur = &mut self.entities[i];
                if cur.prov == Prov::User && e.prov != Prov::User {
                    for (k, v) in e.props {
                        cur.set(&k, v);
                    }
                    if !e.status.is_empty() {
                        cur.status = e.status;
                    }
                } else {
                    let keep: Vec<(String, Json)> = cur.props.iter().filter(|(k, _)| e.prop(k).is_none()).cloned().collect();
                    e.props.extend(keep);
                    *cur = e;
                }
            }
            None => {
                self.index.insert(e.id.clone(), self.entities.len());
                self.entities.push(e);
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.entities.len();
        self.entities.retain(|e| e.id != id);
        self.edges.retain(|e| e.from != id && e.to != id);
        self.reindex();
        before != self.entities.len()
    }

    /// Add a relation (deduplicated on from/rel/to; a re-grant replaces rights).
    pub fn link(&mut self, mut e: Edge) -> Result<(), String> {
        let (Some(a), Some(b)) = (self.get(&e.from), self.get(&e.to)) else {
            return Err(format!("unknown endpoint in {} -{}-> {}", e.from, e.rel.id(), e.to));
        };
        if e.from == e.to {
            return Err("an entity cannot relate to itself".into());
        }
        if e.rel == Rel::Grants && !a.kind.is_actor() {
            return Err(format!("only users, teams and agents can be granted rights ({} is a {})", a.name, a.kind.id()));
        }
        if e.rel == Rel::MemberOf && b.kind != Kind::Team {
            return Err("member_of must point at a team".into());
        }
        if matches!(e.rel, Rel::Contains | Rel::MemberOf) && self.reaches(&e.to, &e.from, e.rel) {
            return Err(format!("{} would create a cycle", e.rel.id()));
        }
        if e.why.chars().count() > 240 {
            return Err("reason longer than 240 characters".into());
        }
        if e.since == 0 {
            e.since = unix_now();
        }
        match self.edges.iter_mut().find(|x| x.from == e.from && x.to == e.to && x.rel == e.rel) {
            Some(x) => *x = e,
            None => self.edges.push(e),
        }
        Ok(())
    }

    pub fn unlink(&mut self, from: &str, rel: Rel, to: &str) -> bool {
        let n = self.edges.len();
        self.edges.retain(|e| !(e.from == from && e.to == to && e.rel == rel));
        n != self.edges.len()
    }

    fn reaches(&self, from: &str, to: &str, rel: Rel) -> bool {
        let mut seen = HashSet::new();
        let mut q = VecDeque::from([from.to_string()]);
        while let Some(n) = q.pop_front() {
            if n == to {
                return true;
            }
            if !seen.insert(n.clone()) {
                continue;
            }
            for e in self.edges.iter().filter(|e| e.rel == rel && e.from == n) {
                q.push_back(e.to.clone());
            }
        }
        false
    }

    /// The actor itself plus every team it belongs to, transitively, each
    /// with the membership chain that put it there.
    fn principals(&self, actor: &str) -> Vec<(String, Vec<Edge>)> {
        let mut out = vec![(actor.to_string(), Vec::new())];
        let mut i = 0;
        while i < out.len() {
            let (p, chain) = out[i].clone();
            for e in self.edges.iter().filter(|e| e.rel == Rel::MemberOf && e.from == p) {
                if !out.iter().any(|(q, _)| q == &e.to) {
                    let mut c = chain.clone();
                    c.push(e.clone());
                    out.push((e.to.clone(), c));
                }
            }
            i += 1;
        }
        out
    }

    /// The target plus everything that encloses it — folders/devices that
    /// contain it and teams it belongs to. Rights flow DOWN: a right on a
    /// container (or on a team) applies to what is inside (its members).
    fn scopes(&self, target: &str) -> Vec<(String, Vec<Edge>)> {
        let mut out = vec![(target.to_string(), Vec::new())];
        let mut i = 0;
        while i < out.len() {
            let (s, chain) = out[i].clone();
            for e in &self.edges {
                let up = match e.rel {
                    Rel::Contains if e.to == s => &e.from,
                    Rel::MemberOf if e.from == s => &e.to,
                    _ => continue,
                };
                if !out.iter().any(|(q, _)| q == up) {
                    let mut c = chain.clone();
                    c.insert(0, e.clone());
                    out.push((up.clone(), c));
                }
            }
            i += 1;
        }
        out
    }

    /// Effective rights of `actor` on `target`, with every proof chain.
    /// Owns ⇒ all rights; Manages ⇒ admin; Admin implies R/W/X.
    pub fn access(&self, actor: &str, target: &str) -> (u8, Vec<Proof>) {
        let mut rights = 0u8;
        let mut proofs = Vec::new();
        let scopes = self.scopes(target);
        for (p, member_chain) in self.principals(actor) {
            for (s, contain_chain) in &scopes {
                for e in self.edges.iter().filter(|e| e.from == p && &e.to == s) {
                    let r = match e.rel {
                        Rel::Grants => e.rights,
                        Rel::Owns => ALL_RIGHTS,
                        Rel::Manages => ADMIN,
                        _ => continue,
                    };
                    let r = if r & ADMIN != 0 { r | R | W | X } else { r };
                    rights |= r;
                    let mut chain = member_chain.clone();
                    chain.push(e.clone());
                    chain.extend(contain_chain.iter().cloned());
                    proofs.push(Proof { rights: r, chain });
                }
            }
        }
        (rights, proofs)
    }

    pub fn can(&self, actor: &str, right: u8, target: &str) -> Result<Vec<Proof>, String> {
        let (r, proofs) = self.access(actor, target);
        if r & right == right {
            Ok(proofs.into_iter().filter(|p| p.rights & right != 0).collect())
        } else {
            Err(format!(
                "{} lacks {} on {} (holds {})",
                self.name_of(actor),
                rights_str(right & !r),
                self.name_of(target),
                rights_str(r)
            ))
        }
    }

    /// One readable sentence per proof chain.
    pub fn explain(&self, p: &Proof) -> String {
        p.chain
            .iter()
            .map(|e| {
                let what = if e.rel == Rel::Grants { format!("is granted {} on", rights_str(e.rights)) } else { e.rel.verb().to_string() };
                let why = if e.why.is_empty() { String::new() } else { format!(" (because {})", e.why) };
                format!("{} {} {}{}", self.name_of(&e.from), what, self.name_of(&e.to), why)
            })
            .collect::<Vec<_>>()
            .join(" → ")
    }

    /// Shortest relation path between two entities, ignoring direction.
    pub fn path(&self, a: &str, b: &str) -> Option<Vec<Edge>> {
        if self.get(a).is_none() || self.get(b).is_none() {
            return None;
        }
        let mut prev: HashMap<String, Edge> = HashMap::new();
        let mut seen = HashSet::from([a.to_string()]);
        let mut q = VecDeque::from([a.to_string()]);
        while let Some(n) = q.pop_front() {
            if n == b {
                let mut out = Vec::new();
                let mut cur = b.to_string();
                while cur != a {
                    let e = prev[&cur].clone();
                    cur = if e.to == cur { e.from.clone() } else { e.to.clone() };
                    out.push(e);
                }
                out.reverse();
                return Some(out);
            }
            for e in &self.edges {
                let next = if e.from == n {
                    &e.to
                } else if e.to == n {
                    &e.from
                } else {
                    continue;
                };
                if seen.insert(next.clone()) {
                    prev.insert(next.clone(), e.clone());
                    q.push_back(next.clone());
                }
            }
        }
        None
    }

    pub fn by_kind(&self, k: Kind) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.kind == k)
    }

    /// Relational view: one table per kind, columns = union of property keys.
    pub fn table(&self, k: Kind) -> (Vec<String>, Vec<&Entity>) {
        let mut cols: Vec<String> = Vec::new();
        let rows: Vec<&Entity> = self.by_kind(k).collect();
        for e in &rows {
            for (key, _) in &e.props {
                if !cols.contains(key) {
                    cols.push(key.clone());
                }
            }
        }
        (cols, rows)
    }

    // ─────────────────────────── persistence ───────────────────────────

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("schema", Json::Num(1.0)),
            ("entities", Json::Arr(self.entities.iter().map(entity_json).collect())),
            ("edges", Json::Arr(self.edges.iter().map(edge_json).collect())),
        ])
    }

    pub fn from_json(j: &Json) -> Graph {
        let mut g = Graph::default();
        if let Some(Json::Arr(es)) = j.get("entities") {
            for e in es {
                if let Some(ent) = entity_from(e) {
                    let _ = g.upsert(ent);
                }
            }
        }
        if let Some(Json::Arr(es)) = j.get("edges") {
            for e in es {
                if let Some(edge) = edge_from(e) {
                    let since = edge.since;
                    let _ = g.link(Edge { since, ..edge });
                }
            }
        }
        g
    }

    pub fn load(path: &Path) -> Option<Graph> {
        let t = std::fs::read_to_string(path).ok()?;
        json::parse(&t).ok().map(|j| Graph::from_json(&j))
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        atomic_write(path, self.to_json().to_pretty().as_bytes())
    }
}

fn validate_entity(e: &Entity) -> Result<(), String> {
    let prefix = format!("{}:", e.kind.id());
    if !e.id.starts_with(&prefix) || e.id.len() <= prefix.len() || e.id.len() > 96 {
        return Err(format!("id must look like {prefix}<slug>"));
    }
    if e.id[prefix.len()..].chars().any(|c| !(c.is_ascii_alphanumeric() || "-_.".contains(c))) {
        return Err("id slug may use a-z 0-9 - _ . only".into());
    }
    if e.name.trim().is_empty() || e.name.chars().count() > MAX_NAME {
        return Err(format!("name must be 1–{MAX_NAME} characters"));
    }
    if e.props.len() > MAX_PROPS {
        return Err(format!("at most {MAX_PROPS} properties"));
    }
    Ok(())
}

pub fn entity_json(e: &Entity) -> Json {
    Json::obj(vec![
        ("id", Json::str(&e.id)),
        ("kind", Json::str(e.kind.id())),
        ("name", Json::str(&e.name)),
        ("status", Json::str(&e.status)),
        ("prov", Json::str(e.prov.id())),
        ("updated", Json::Num(e.updated as f64)),
        ("props", Json::Obj(e.props.clone())),
    ])
}

pub fn edge_json(e: &Edge) -> Json {
    Json::obj(vec![
        ("from", Json::str(&e.from)),
        ("rel", Json::str(e.rel.id())),
        ("to", Json::str(&e.to)),
        ("axis", Json::str(match e.rel.axis() {
            Axis::Vertical => "vertical",
            Axis::Horizontal => "horizontal",
            Axis::Rights => "rights",
        })),
        ("rights", Json::str(&if e.rel == Rel::Grants { rights_str(e.rights) } else { String::new() })),
        ("why", Json::str(&e.why)),
        ("since", Json::Num(e.since as f64)),
    ])
}

pub fn entity_from(j: &Json) -> Option<Entity> {
    let kind = Kind::parse(j.get("kind")?.as_str()?)?;
    Some(Entity {
        id: j.get("id")?.as_str()?.to_string(),
        kind,
        name: j.get("name")?.as_str()?.to_string(),
        status: j.get("status").and_then(Json::as_str).unwrap_or("").to_string(),
        prov: Prov::parse(j.get("prov").and_then(Json::as_str).unwrap_or("user")),
        props: match j.get("props") {
            Some(Json::Obj(kv)) => kv.clone(),
            _ => Vec::new(),
        },
        updated: j.get("updated").and_then(Json::as_f64).unwrap_or(0.0) as u64,
    })
}

pub fn edge_from(j: &Json) -> Option<Edge> {
    Some(Edge {
        from: j.get("from")?.as_str()?.to_string(),
        to: j.get("to")?.as_str()?.to_string(),
        rel: Rel::parse(j.get("rel")?.as_str()?)?,
        rights: parse_rights(j.get("rights").and_then(Json::as_str).unwrap_or("")),
        why: j.get("why").and_then(Json::as_str).unwrap_or("").to_string(),
        since: j.get("since").and_then(Json::as_f64).unwrap_or(0.0) as u64,
    })
}

// ─────────────────────────────── seeding ───────────────────────────────

/// Facts probed on this machine (see `serve::detect`). Everything here is
/// marked `detected`; the plan's not-yet-connected assets are `declared`.
#[derive(Clone, Debug, Default)]
pub struct SeedInputs {
    pub login: String,
    pub full_name: String,
    pub host_name: String,
    pub host_rows: Vec<(String, String)>,
    pub storages: Vec<(String, String)>,
    pub software: Vec<(String, String, String)>,
    /// (name, path, kind "deno"|"cargo"|"npm", tasks)
    pub projects: Vec<(String, String, String, Vec<String>)>,
    /// Personas: (id slug, name, focus, discipline)
    pub personas: Vec<(String, String, String, String)>,
    /// Agents from the native Team view: (name, rights, parent name).
    pub workspace_agents: Vec<(String, u8, Option<String>)>,
}

/// Declared in the master plan, not probed: shown as `declared` until a
/// connector reports them. (kind, slug, name, note)
pub const DECLARED: [(Kind, &str, &str, &str); 13] = [
    (Kind::Device, "ubuntu-rtx3070", "Ubuntu PC · RTX 3070", "CUDA workstation for local models and renders"),
    (Kind::Device, "vps", "Rented Linux VPS", "Docker host for public sites and APIs"),
    (Kind::Service, "telegram", "Telegram bot", "remote instructions"),
    (Kind::Service, "notion", "Notion API", "documents and databases"),
    (Kind::Service, "github", "GitHub", "repositories"),
    (Kind::Service, "vercel", "Vercel", "web deployments"),
    (Kind::Service, "claude-max", "Claude Max", "LLM subscription"),
    (Kind::Service, "openrouter", "OpenRouter", "LLM routing"),
    (Kind::Service, "gemini", "Google Gemini", "LLM"),
    (Kind::Service, "midjourney", "Midjourney", "image generation"),
    (Kind::Service, "elevenlabs", "ElevenLabs", "voice generation"),
    (Kind::Software, "comfyui", "ComfyUI", "node-based image/video generation"),
    (Kind::Software, "blender", "Blender", "3D"),
];

/// Which rights each discipline gets on every project, and why.
pub fn persona_grant(discipline: &str) -> (u8, &'static str) {
    match discipline {
        "build" => (R | W | X, "writes and builds code"),
        "quality" => (R | X, "runs checks, tests and scans; never edits"),
        "design" => (R | X, "captures and reviews what the user sees"),
        "intelligence" => (R, "reads to analyse and summarise"),
        "infra" => (R | X, "runs servers and measures them"),
        _ => (R, "reads"),
    }
}

pub fn seed(inp: &SeedInputs) -> Graph {
    let mut g = Graph::default();
    let now = unix_now();
    let put = |g: &mut Graph, mut e: Entity| {
        e.updated = now;
        let _ = g.upsert(e);
    };
    let user_id = format!("user:{}", slugify(&inp.login));
    let user_name = if inp.full_name.trim().is_empty() { inp.login.clone() } else { inp.full_name.clone() };
    put(&mut g, Entity::new(Kind::User, &inp.login, &user_name, Prov::Detected).with("login", Json::str(&inp.login)).with("role", Json::str("owner")).status("active"));

    // Same entity id on every OS (graph links depend on it); the label names the real machine.
    let machine = if cfg!(target_os = "macos") { "This Mac" } else { "This PC (Linux)" };
    let mut dev = Entity::new(Kind::Device, "this-mac", &format!("{machine} · {}", inp.host_name), Prov::Detected).status("online");
    for (k, v) in &inp.host_rows {
        dev.set(&slugify(k).replace('-', "_"), Json::str(v));
    }
    let dev_id = dev.id.clone();
    put(&mut g, dev);

    for (name, path) in &inp.storages {
        put(&mut g, Entity::new(Kind::Storage, name, name, Prov::Detected).with("path", Json::str(path)).status("mounted"));
    }
    for (name, version, path) in &inp.software {
        put(&mut g, Entity::new(Kind::Software, name, name, Prov::Detected).with("version", Json::str(version)).with("path", Json::str(path)).status("installed"));
    }
    for (name, path, kind, tasks) in &inp.projects {
        put(
            &mut g,
            Entity::new(Kind::Project, name, name, Prov::Detected)
                .with("path", Json::str(path))
                .with("toolchain", Json::str(kind))
                .with("tasks", Json::Arr(tasks.iter().map(|t| Json::str(t)).collect()))
                .status("idle"),
        );
    }
    let swarm = Entity::new(Kind::Team, "expert-swarm", "Expert swarm", Prov::Detected).with("size", Json::Num(inp.personas.len() as f64)).status("active");
    let swarm_id = swarm.id.clone();
    put(&mut g, swarm);
    for (slug, name, focus, disc) in &inp.personas {
        put(&mut g, Entity::new(Kind::Agent, slug, name, Prov::Detected).with("focus", Json::str(focus)).with("discipline", Json::str(disc)).status("idle"));
    }
    let crew = Entity::new(Kind::Team, "native-crew", "Native crew", Prov::Detected).status("active");
    let crew_id = crew.id.clone();
    if !inp.workspace_agents.is_empty() {
        put(&mut g, crew);
    }
    for (name, rights, _) in &inp.workspace_agents {
        put(&mut g, Entity::new(Kind::Agent, &format!("ws-{name}"), name, Prov::Detected).with("rights", Json::str(&rights_str(*rights))).with("source", Json::str("Team view")).status("idle"));
    }
    for (kind, slug, name, note) in DECLARED {
        let id = format!("{}:{slug}", kind.id());
        if g.get(&id).is_none() {
            put(&mut g, Entity::new(kind, slug, name, Prov::Declared).with("note", Json::str(note)).status("not connected"));
        }
    }

    // ── bindings ──
    let ids = |g: &Graph, k: Kind| g.by_kind(k).map(|e| e.id.clone()).collect::<Vec<_>>();
    let _ = g.link(Edge::new(&user_id, Rel::Owns, &dev_id, "the owner's workstation"));
    let _ = g.link(Edge::new(&user_id, Rel::Owns, &swarm_id, "created the expert swarm"));
    let _ = g.link(Edge::new(&user_id, Rel::Manages, &swarm_id, "assigns its work"));
    for s in ids(&g, Kind::Storage) {
        let _ = g.link(Edge::new(&dev_id, Rel::Contains, &s, if cfg!(target_os = "macos") { "mounted on this Mac" } else { "mounted on this PC" }));
    }
    for s in ids(&g, Kind::Software) {
        let declared = g.get(&s).is_some_and(|e| e.prov == Prov::Declared);
        if !declared {
            let _ = g.link(Edge::new(&s, Rel::RunsOn, &dev_id, "installed here"));
        }
    }
    let home = g.by_kind(Kind::Storage).find(|e| e.name.contains("Home")).map(|e| e.id.clone());
    for (name, _, kind, _) in &inp.projects {
        let pid = format!("project:{}", slugify(name));
        let _ = g.link(Edge::new(&user_id, Rel::Owns, &pid, "the owner's project"));
        if let Some(h) = &home {
            let _ = g.link(Edge::new(h, Rel::Contains, &pid, "lives in the home folder"));
        }
        let tool = match kind.as_str() {
            "deno" => "software:deno",
            "cargo" => "software:cargo",
            _ => "software:node",
        };
        if g.get(tool).is_some() {
            let _ = g.link(Edge::new(&pid, Rel::Uses, tool, "toolchain"));
        }
        if g.get("software:git").is_some() {
            let _ = g.link(Edge::new(&pid, Rel::Uses, "software:git", "version control"));
        }
    }
    for (slug, _, _, disc) in &inp.personas {
        let aid = format!("agent:{}", slugify(slug));
        let _ = g.link(Edge::new(&aid, Rel::MemberOf, &swarm_id, "one of the 15 specialists"));
        let (r, why) = persona_grant(disc);
        for (name, _, _, _) in &inp.projects {
            let _ = g.link(Edge::grant(&aid, r, &format!("project:{}", slugify(name)), why));
        }
    }
    // The whole swarm reads everything the owner has in the home folder.
    if let Some(h) = &home {
        let _ = g.link(Edge::grant(&swarm_id, R, h, "the swarm reads the owner's files to give context"));
    }
    if !inp.workspace_agents.is_empty() {
        let _ = g.link(Edge::new(&user_id, Rel::Owns, &crew_id, "agents created in the native Team view"));
        for (name, rights, parent) in &inp.workspace_agents {
            let aid = format!("agent:{}", slugify(&format!("ws-{name}")));
            let _ = g.link(Edge::new(&aid, Rel::MemberOf, &crew_id, "created in the Team view"));
            if let Some(p) = parent {
                let pid = format!("agent:{}", slugify(&format!("ws-{p}")));
                let _ = g.link(Edge::new(&pid, Rel::Manages, &aid, "parent agent in the hierarchy"));
            }
            let _ = (rights, ());
        }
    }
    for s in ids(&g, Kind::Service) {
        let _ = g.link(Edge::new(&user_id, Rel::Uses, &s, "subscription / account in the plan"));
    }
    if g.get("device:ubuntu-rtx3070").is_some() {
        let _ = g.link(Edge::new(&user_id, Rel::Owns, "device:ubuntu-rtx3070", "second workstation"));
        let _ = g.link(Edge::new("software:comfyui", Rel::RunsOn, "device:ubuntu-rtx3070", "GPU renders (planned)"));
    }
    if g.get("device:vps").is_some() {
        let _ = g.link(Edge::new(&user_id, Rel::Manages, "device:vps", "deploys sites (planned)"));
    }
    g
}

/// Refresh detected facts in a stored graph without losing a person's work:
/// new detected entities and links are added, existing ones refreshed.
pub fn reconcile(stored: &mut Graph, fresh: &Graph) {
    for e in &fresh.entities {
        if e.prov == Prov::Detected || stored.get(&e.id).is_none() {
            let _ = stored.upsert(e.clone());
        }
    }
    for e in &fresh.edges {
        if !stored.edges.iter().any(|x| x.from == e.from && x.to == e.to && x.rel == e.rel) {
            let _ = stored.link(e.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> SeedInputs {
        SeedInputs {
            login: "max".into(),
            full_name: "Max P".into(),
            host_name: "MacBookPro18,1".into(),
            host_rows: vec![("CPU".into(), "Apple M1 Pro".into()), ("Memory".into(), "16 GB".into())],
            storages: vec![("This Mac · Home".into(), "/Users/max".into())],
            software: vec![("deno".into(), "2.9.7".into(), "/bin/deno".into()), ("git".into(), "2.4".into(), "/bin/git".into())],
            projects: vec![("Mytherrania".into(), "/Users/max/Desktop/Mytherrania".into(), "deno".into(), vec!["check".into(), "test".into()])],
            personas: vec![
                ("programmer".into(), "Full-Stack Programmer".into(), "code".into(), "build".into()),
                ("logician".into(), "Logician".into(), "races".into(), "quality".into()),
                ("datascience".into(), "Data Science Expert".into(), "data".into(), "intelligence".into()),
            ],
            workspace_agents: vec![("Orchestrator".into(), R | W, None), ("Agent 2".into(), R, Some("Orchestrator".into()))],
        }
    }

    #[test]
    fn seed_binds_hardware_software_users_teams_projects() {
        let g = seed(&inputs());
        assert!(g.get("user:max").is_some());
        assert_eq!(g.get("device:this-mac").unwrap().prop("cpu").and_then(Json::as_str), Some("Apple M1 Pro"));
        assert_eq!(g.get("device:ubuntu-rtx3070").unwrap().prov, Prov::Declared);
        let p = g.path("agent:logician", "software:deno").expect("bound");
        assert!(p.iter().any(|e| e.rel == Rel::Uses));
        assert!(g.edges.iter().any(|e| e.from == "software:deno" && e.rel == Rel::RunsOn && e.to == "device:this-mac"));
        assert!(g.get("agent:ws-orchestrator").is_some());
        assert!(g.edges.iter().any(|e| e.from == "agent:ws-orchestrator" && e.rel == Rel::Manages && e.to == "agent:ws-agent-2"));
    }

    #[test]
    fn rights_come_with_reasons() {
        let g = seed(&inputs());
        // quality may execute but not write
        assert!(g.can("agent:logician", X, "project:mytherrania").is_ok());
        let err = g.can("agent:logician", W, "project:mytherrania").unwrap_err();
        assert!(err.contains("lacks W"), "{err}");
        // build may write; proof names the grant and its reason
        let proofs = g.can("agent:programmer", W, "project:mytherrania").unwrap();
        let why = g.explain(&proofs[0]);
        assert!(why.contains("writes and builds code"), "{why}");
        // owner holds everything through Owns
        let (r, _) = g.access("user:max", "project:mytherrania");
        assert_eq!(r, ALL_RIGHTS);
        // rights flow DOWN containment and THROUGH team membership:
        // the swarm reads Home, so intelligence reads a project inside it
        let (r, proofs) = g.access("agent:datascience", "project:mytherrania");
        assert!(r & R != 0);
        assert!(proofs.iter().any(|p| p.chain.iter().any(|e| e.rel == Rel::MemberOf) && p.chain.iter().any(|e| e.rel == Rel::Contains)));
    }

    #[test]
    fn revoking_a_grant_denies() {
        let mut g = seed(&inputs());
        assert!(g.unlink("agent:logician", Rel::Grants, "project:mytherrania"));
        assert!(g.can("agent:logician", X, "project:mytherrania").is_err());
        assert!(g.can("agent:logician", R, "project:mytherrania").is_ok(), "still reads through the swarm's Home grant");
    }

    #[test]
    fn link_validation() {
        let mut g = seed(&inputs());
        assert!(g.link(Edge::grant("device:this-mac", R, "project:mytherrania", "")).is_err(), "devices hold no rights");
        assert!(g.link(Edge::new("agent:logician", Rel::MemberOf, "user:max", "")).is_err());
        assert!(g.link(Edge::new("storage:this-mac-home", Rel::Contains, "device:this-mac", "")).is_err(), "cycle");
        assert!(g.link(Edge::new("x:nope", Rel::Uses, "user:max", "")).is_err());
        assert!(g.upsert(Entity::new(Kind::User, "bad", "", Prov::User)).is_err());
        let mut e = Entity::new(Kind::User, "ok", "Ok", Prov::User);
        e.id = "user:bad id".into();
        assert!(g.upsert(e).is_err());
    }

    #[test]
    fn user_edits_survive_reconcile() {
        let mut g = seed(&inputs());
        let mut e = g.get("device:this-mac").unwrap().clone();
        e.name = "Studio laptop".into();
        e.prov = Prov::User;
        g.upsert(e).unwrap();
        g.upsert(Entity::new(Kind::User, "guest", "Guest", Prov::User)).unwrap();
        let mut fresh_in = inputs();
        fresh_in.host_rows.push(("OS".into(), "macOS 14.6.1".into()));
        reconcile(&mut g, &seed(&fresh_in));
        let d = g.get("device:this-mac").unwrap();
        assert_eq!(d.name, "Studio laptop");
        assert_eq!(d.prop("os").and_then(Json::as_str), Some("macOS 14.6.1"));
        assert!(g.get("user:guest").is_some());
    }

    #[test]
    fn json_round_trip_and_tables() {
        let g = seed(&inputs());
        let back = Graph::from_json(&json::parse(&g.to_json().to_pretty()).unwrap());
        assert_eq!(back.entities.len(), g.entities.len());
        assert_eq!(back.edges.len(), g.edges.len());
        let (cols, rows) = back.table(Kind::Software);
        assert!(cols.contains(&"version".to_string()));
        assert!(rows.len() >= 2);
        assert_eq!(rights_str(parse_rights("rwx")), "RWX");
        assert_eq!(slugify("This Mac · Home"), "this-mac-home");
    }
}
