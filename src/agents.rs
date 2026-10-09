//! Agents harness: agents, sub-agents, administrative rights, shared skills
//! and the spatial assignment of agents to parts of the storage tree.
//!
//! Rights are bit flags (R, W, X, Admin). A sub-agent can never exceed its
//! parent: effective rights are `own & parent_effective`, and Admin implies
//! R|W|X. Assignments are path-based and inherited by every descendant, so
//! an agent attached to `~/Projects` governs everything below it.
//!
//! The harness exports `harness.json`, a manifest that external agent
//! runners (Claude Code, MCP servers, scripts) can enforce.

use crate::config::{APP_VERSION, atomic_write};
use crate::json::{self, Json};
use std::io;
use std::path::Path;

pub const R: u8 = 1;
pub const W: u8 = 2;
pub const X: u8 = 4;
pub const ADMIN: u8 = 8;
pub const RIGHTS: [(u8, &str, &str); 4] = [(R, "R", "read"), (W, "W", "write"), (X, "X", "execute"), (ADMIN, "A", "admin")];

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub rights: u8,
    pub skills: Vec<u32>,
    /// Shell command launched in Terminal at the agent's territory.
    pub command: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub id: u32,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub path: String,
    pub agent: u32,
}

/// What a named space (A / B) is built from.
#[derive(Clone, Debug, PartialEq)]
pub enum SetSource {
    Path(String),
    Query(String),
    Agent(u32),
}

impl SetSource {
    /// Allocation-free label for per-frame drawing.
    pub fn write_label(&self, ws: &Workspace, out: &mut impl std::fmt::Write) {
        let _ = match self {
            SetSource::Path(p) => out.write_str(p.rsplit('/').next().unwrap_or(p)),
            SetSource::Query(q) => write!(out, "“{q}”"),
            SetSource::Agent(id) => match ws.agent(*id) {
                Some(a) => write!(out, "@{}", a.name),
                None => out.write_str("agent"),
            },
        };
    }

    pub fn label(&self, ws: &Workspace) -> String {
        match self {
            SetSource::Path(p) => p.rsplit('/').next().unwrap_or(p).to_string(),
            SetSource::Query(q) => format!("“{q}”"),
            SetSource::Agent(id) => ws.agent(*id).map_or("agent".into(), |a| format!("@{}", a.name)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub agents: Vec<Agent>,
    pub skills: Vec<Skill>,
    pub assignments: Vec<Assignment>,
    pub sets: [Option<SetSource>; 2],
    pub visits: Vec<(String, u32)>,
    next_id: u32,
}

impl Default for Workspace {
    fn default() -> Self {
        let mut ws = Workspace { agents: Vec::new(), skills: Vec::new(), assignments: Vec::new(), sets: [None, None], visits: Vec::new(), next_id: 1 };
        for (n, d) in [
            ("read-files", "Read and summarise files in its territory"),
            ("search", "Full-text and semantic search over assigned paths"),
            ("refactor-code", "Edit source files and keep tests green"),
            ("shell", "Run commands in a terminal rooted at its territory"),
            ("organize", "Move, rename and tag files"),
        ] {
            ws.add_skill(n, d);
        }
        let lead = ws.add_agent(None);
        if let Some(a) = ws.agent_mut(lead) {
            a.name = "Orchestrator".into();
            a.rights = R | W | X | ADMIN;
            a.skills = vec![1, 2, 4];
        }
        ws
    }
}

impl Workspace {
    fn fresh_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn agent(&self, id: u32) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn agent_mut(&mut self, id: u32) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.id == id)
    }

    pub fn skill(&self, id: u32) -> Option<&Skill> {
        self.skills.iter().find(|s| s.id == id)
    }

    pub fn skill_mut(&mut self, id: u32) -> Option<&mut Skill> {
        self.skills.iter_mut().find(|s| s.id == id)
    }

    /// New agent (or sub-agent of `parent`, inheriting its skills, read-only).
    pub fn add_agent(&mut self, parent: Option<u32>) -> u32 {
        let id = self.fresh_id();
        let (name, rights, skills) = match parent.and_then(|p| self.agent(p)) {
            Some(p) => {
                let n = self.agents.iter().filter(|a| a.parent == parent).count() + 1;
                (format!("{}.{}", p.name, n), R, p.skills.clone())
            }
            None => (format!("Agent {}", self.agents.iter().filter(|a| a.parent.is_none()).count() + 1), R, Vec::new()),
        };
        self.agents.push(Agent { id, name, parent, rights, skills, command: "claude".into() });
        id
    }

    /// Remove an agent, its sub-agents and their assignments.
    pub fn remove_agent(&mut self, id: u32) {
        let mut doomed = vec![id];
        let mut i = 0;
        while i < doomed.len() {
            let p = doomed[i];
            doomed.extend(self.agents.iter().filter(|a| a.parent == Some(p)).map(|a| a.id));
            i += 1;
        }
        self.agents.retain(|a| !doomed.contains(&a.id));
        self.assignments.retain(|s| !doomed.contains(&s.agent));
        for s in self.sets.iter_mut() {
            if matches!(s, Some(SetSource::Agent(a)) if doomed.contains(a)) {
                *s = None;
            }
        }
    }

    pub fn add_skill(&mut self, name: &str, description: &str) -> u32 {
        let id = self.fresh_id();
        self.skills.push(Skill { id, name: name.into(), description: description.into() });
        id
    }

    pub fn remove_skill(&mut self, id: u32) {
        self.skills.retain(|s| s.id != id);
        for a in &mut self.agents {
            a.skills.retain(|s| *s != id);
        }
    }

    pub fn skill_users(&self, id: u32) -> usize {
        self.agents.iter().filter(|a| a.skills.contains(&id)).count()
    }

    pub fn toggle_right(&mut self, agent: u32, bit: u8) {
        if let Some(a) = self.agent_mut(agent) {
            a.rights ^= bit;
        }
    }

    pub fn toggle_skill(&mut self, agent: u32, skill: u32) {
        if let Some(a) = self.agent_mut(agent) {
            match a.skills.iter().position(|s| *s == skill) {
                Some(i) => {
                    a.skills.remove(i);
                }
                None => a.skills.push(skill),
            }
        }
    }

    /// Rights after inheritance: a sub-agent is capped by its parent.
    pub fn effective_rights(&self, id: u32) -> u8 {
        let mut rights = 0x0F;
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(c) = cur {
            let Some(a) = self.agent(c) else { return 0 };
            let own = if a.rights & ADMIN != 0 { a.rights | R | W | X } else { a.rights };
            rights &= own;
            cur = a.parent;
            guard += 1;
            if guard > 64 {
                return 0;
            }
        }
        rights
    }

    pub fn depth(&self, id: u32) -> usize {
        let mut d = 0;
        let mut cur = self.agent(id).and_then(|a| a.parent);
        while let Some(p) = cur {
            d += 1;
            cur = self.agent(p).and_then(|a| a.parent);
            if d > 64 {
                break;
            }
        }
        d
    }

    /// Agents in display order: each root followed by its sub-tree.
    pub fn ordered(&self) -> Vec<u32> {
        fn walk(ws: &Workspace, parent: Option<u32>, out: &mut Vec<u32>) {
            for a in ws.agents.iter().filter(|a| a.parent == parent) {
                out.push(a.id);
                walk(ws, Some(a.id), out);
            }
        }
        let mut out = Vec::with_capacity(self.agents.len());
        walk(self, None, &mut out);
        out
    }

    /// Display order without allocating (≤ 128 agents shown).
    pub fn ordered_into(&self, out: &mut [u32; 128]) -> usize {
        let mut n = 0;
        let mut stack = [(0u32, false); 128];
        let mut sp = 0;
        for a in self.agents.iter().rev().filter(|a| a.parent.is_none()) {
            if sp < 128 {
                stack[sp] = (a.id, true);
                sp += 1;
            }
        }
        while sp > 0 && n < 128 {
            sp -= 1;
            let (id, _) = stack[sp];
            out[n] = id;
            n += 1;
            for c in self.agents.iter().rev().filter(|c| c.parent == Some(id)) {
                if sp < 128 {
                    stack[sp] = (c.id, true);
                    sp += 1;
                }
            }
        }
        n
    }

    pub fn is_assigned(&self, path: &str, agent: u32) -> bool {
        self.assignments.iter().any(|s| s.path == path && s.agent == agent)
    }

    pub fn toggle_assignment(&mut self, path: &str, agent: u32) -> bool {
        if let Some(i) = self.assignments.iter().position(|s| s.path == path && s.agent == agent) {
            self.assignments.remove(i);
            false
        } else {
            self.assignments.push(Assignment { path: path.to_string(), agent });
            true
        }
    }

    /// Agents governing `path`: (agent, assigned-at path, inherited?).
    pub fn governing_iter<'a>(&'a self, path: &'a str) -> impl Iterator<Item = (u32, &'a str, bool)> + 'a {
        self.assignments
            .iter()
            .filter(move |s| path == s.path || (path.starts_with(&s.path) && path.as_bytes().get(s.path.len()) == Some(&b'/')))
            .map(move |s| (s.agent, s.path.as_str(), s.path != path))
    }

    pub fn governing<'a>(&'a self, path: &'a str) -> Vec<(u32, &'a str, bool)> {
        self.governing_iter(path).collect()
    }

    pub fn territory(&self, agent: u32) -> Vec<&str> {
        self.assignments.iter().filter(|s| s.agent == agent).map(|s| s.path.as_str()).collect()
    }

    pub fn bump_visit(&mut self, path: &str) {
        match self.visits.iter_mut().find(|(p, _)| p == path) {
            Some((_, n)) => *n += 1,
            None => self.visits.push((path.to_string(), 1)),
        }
        if self.visits.len() > 4000 {
            self.visits.sort_by(|a, b| b.1.cmp(&a.1));
            self.visits.truncate(3000);
        }
    }

    // ───────────── persistence ─────────────

    pub fn to_json(&self) -> Json {
        let num = |n: u32| Json::Num(n as f64);
        Json::obj(vec![
            ("schema", Json::Num(1.0)),
            ("next_id", num(self.next_id)),
            (
                "agents",
                Json::Arr(
                    self.agents
                        .iter()
                        .map(|a| {
                            Json::obj(vec![
                                ("id", num(a.id)),
                                ("name", Json::str(&a.name)),
                                ("parent", a.parent.map_or(Json::Null, num)),
                                ("rights", num(a.rights as u32)),
                                ("skills", Json::Arr(a.skills.iter().map(|s| num(*s)).collect())),
                                ("command", Json::str(&a.command)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "skills",
                Json::Arr(
                    self.skills
                        .iter()
                        .map(|s| Json::obj(vec![("id", num(s.id)), ("name", Json::str(&s.name)), ("description", Json::str(&s.description))]))
                        .collect(),
                ),
            ),
            (
                "assignments",
                Json::Arr(self.assignments.iter().map(|s| Json::obj(vec![("path", Json::str(&s.path)), ("agent", num(s.agent))])).collect()),
            ),
            ("sets", Json::Arr(self.sets.iter().map(set_json).collect())),
            ("visits", Json::Arr(self.visits.iter().map(|(p, n)| Json::Arr(vec![Json::str(p), num(*n)])).collect())),
        ])
    }

    pub fn from_json(j: &Json) -> Workspace {
        let num = |v: Option<&Json>| v.and_then(Json::as_f64).unwrap_or(0.0) as u32;
        let s = |v: Option<&Json>| v.and_then(Json::as_str).unwrap_or("").to_string();
        let arr = |k: &str| match j.get(k) {
            Some(Json::Arr(v)) => v.clone(),
            _ => Vec::new(),
        };
        let agents: Vec<Agent> = arr("agents")
            .iter()
            .map(|a| Agent {
                id: num(a.get("id")),
                name: s(a.get("name")),
                parent: a.get("parent").and_then(Json::as_f64).map(|p| p as u32),
                rights: (num(a.get("rights")) & 0x0F) as u8,
                skills: match a.get("skills") {
                    Some(Json::Arr(v)) => v.iter().filter_map(Json::as_f64).map(|x| x as u32).collect(),
                    _ => Vec::new(),
                },
                command: s(a.get("command")),
            })
            .collect();
        let skills: Vec<Skill> =
            arr("skills").iter().map(|k| Skill { id: num(k.get("id")), name: s(k.get("name")), description: s(k.get("description")) }).collect();
        let assignments = arr("assignments").iter().map(|k| Assignment { path: s(k.get("path")), agent: num(k.get("agent")) }).collect();
        let sets_v = arr("sets");
        let sets = [sets_v.first().and_then(parse_set), sets_v.get(1).and_then(parse_set)];
        let visits = arr("visits")
            .iter()
            .filter_map(|v| match v {
                Json::Arr(p) => Some((p.first()?.as_str()?.to_string(), p.get(1)?.as_f64()? as u32)),
                _ => None,
            })
            .collect();
        let max_id = agents.iter().map(|a| a.id).chain(skills.iter().map(|s| s.id)).max().unwrap_or(0);
        Workspace { agents, skills, assignments, sets, visits, next_id: num(j.get("next_id")).max(max_id + 1) }
    }

    pub fn load(path: &Path) -> Workspace {
        std::fs::read_to_string(path).ok().and_then(|t| json::parse(&t).ok()).map_or_else(Workspace::default, |j| Workspace::from_json(&j))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        atomic_write(path, self.to_json().to_pretty().as_bytes())
    }

    /// Enforceable manifest for external agent runners.
    pub fn manifest(&self, secret_id: &str) -> Json {
        let agents = self
            .ordered()
            .into_iter()
            .filter_map(|id| self.agent(id))
            .map(|a| {
                let eff = self.effective_rights(a.id);
                Json::obj(vec![
                    ("name", Json::str(&a.name)),
                    ("parent", a.parent.and_then(|p| self.agent(p)).map_or(Json::Null, |p| Json::str(&p.name))),
                    ("rights", Json::Arr(RIGHTS.iter().filter(|(b, _, _)| eff & b != 0).map(|(_, _, n)| Json::str(n)).collect())),
                    ("skills", Json::Arr(a.skills.iter().filter_map(|s| self.skill(*s)).map(|s| Json::str(&s.name)).collect())),
                    ("paths", Json::Arr(self.territory(a.id).into_iter().map(Json::str).collect())),
                    ("command", Json::str(&a.command)),
                ])
            })
            .collect();
        Json::obj(vec![
            ("generator", Json::str(&format!("maxnager v{APP_VERSION}"))),
            ("instance", Json::str(secret_id)),
            ("policy", Json::str("deny-by-default: an agent may only touch paths listed in its own `paths`, with its effective `rights`")),
            ("skills", Json::Arr(self.skills.iter().map(|s| Json::obj(vec![("name", Json::str(&s.name)), ("description", Json::str(&s.description))])).collect())),
            ("agents", Json::Arr(agents)),
        ])
    }
}

fn set_json(s: &Option<SetSource>) -> Json {
    match s {
        None => Json::Null,
        Some(SetSource::Path(p)) => Json::obj(vec![("path", Json::str(p))]),
        Some(SetSource::Query(q)) => Json::obj(vec![("query", Json::str(q))]),
        Some(SetSource::Agent(a)) => Json::obj(vec![("agent", Json::Num(*a as f64))]),
    }
}

fn parse_set(j: &Json) -> Option<SetSource> {
    if let Some(p) = j.get("path").and_then(Json::as_str) {
        return Some(SetSource::Path(p.into()));
    }
    if let Some(q) = j.get("query").and_then(Json::as_str) {
        return Some(SetSource::Query(q.into()));
    }
    j.get("agent").and_then(Json::as_f64).map(|a| SetSource::Agent(a as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subagents_are_capped_by_parent() {
        let mut ws = Workspace::default();
        let lead = ws.agents[0].id;
        assert_eq!(ws.effective_rights(lead), R | W | X | ADMIN);
        let sub = ws.add_agent(Some(lead));
        assert_eq!(ws.agent(sub).unwrap().name, "Orchestrator.1");
        ws.toggle_right(sub, W | X);
        assert_eq!(ws.effective_rights(sub), R | W | X);
        ws.toggle_right(lead, ADMIN | X); // parent loses admin and execute
        assert_eq!(ws.effective_rights(sub), R | W, "child capped by parent");
        let subsub = ws.add_agent(Some(sub));
        assert_eq!(ws.depth(subsub), 2);
        assert_eq!(ws.ordered(), vec![lead, sub, subsub]);
        let mut buf = [0u32; 128];
        let n = ws.ordered_into(&mut buf);
        assert_eq!(&buf[..n], &[lead, sub, subsub]);
        ws.remove_agent(sub);
        assert_eq!(ws.agents.len(), 1, "sub-tree removed");
    }

    #[test]
    fn assignments_inherit_by_path_prefix() {
        let mut ws = Workspace::default();
        let a = ws.agents[0].id;
        assert!(ws.toggle_assignment("/Users/m/Projects", a));
        let g = ws.governing("/Users/m/Projects/app/src/main.rs");
        assert_eq!(g, vec![(a, "/Users/m/Projects", true)]);
        assert!(ws.governing("/Users/m/ProjectsOld/x").is_empty(), "prefix must end on a separator");
        assert_eq!(ws.governing("/Users/m/Projects")[0].2, false);
        assert!(!ws.toggle_assignment("/Users/m/Projects", a));
        assert!(ws.assignments.is_empty());
    }

    #[test]
    fn shared_skills_and_roundtrip() {
        let mut ws = Workspace::default();
        let lead = ws.agents[0].id;
        let b = ws.add_agent(None);
        let skill = ws.skills[0].id;
        ws.toggle_skill(b, skill);
        assert_eq!(ws.skill_users(skill), 2, "one skill shared by two agents");
        ws.toggle_assignment("/tmp/x", b);
        ws.sets = [Some(SetSource::Query("videos".into())), Some(SetSource::Agent(lead))];
        ws.bump_visit("/tmp/x");
        ws.bump_visit("/tmp/x");
        let back = Workspace::from_json(&json::parse(&ws.to_json().to_pretty()).unwrap());
        assert_eq!(back, ws);
        ws.remove_skill(skill);
        assert_eq!(ws.skill_users(skill), 0);
        let m = ws.manifest("id");
        assert_eq!(m.get("agents").map(|a| matches!(a, Json::Arr(v) if v.len() == 2)), Some(true));
    }
}
