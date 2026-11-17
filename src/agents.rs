//! Agents harness: agents, sub-agents, rights, shared skills, calendars,
//! timers, templates, shared spaces, messaging and the organisation form.
//!
//! **Enforcement.** Every agent operation goes through one gate:
//!
//! * [`Workspace::can_access`] — may agent A use right R on path P?
//!   A must govern P (its own assignment or a grant shared with it, both
//!   inherited down the subtree) *and* hold R among its effective rights.
//! * [`Workspace::can_message`] — who may talk to whom (chain of command in
//!   a hierarchy, everyone in a flat team).
//! * [`Workspace::share_space`] — sharing a territory needs Admin on it and
//!   can never hand out more than the sharer holds.
//! * [`Workspace::launch_target`] — launching needs X on its territory.
//!
//! **Organisation.** `Hierarchy`: a sub-agent's rights are capped by its
//! parent chain and messages follow the chain of command. `Flat`: every
//! agent's own rights stand alone and anyone may talk to anyone.

use crate::clock::Local;
use crate::config::{APP_VERSION, atomic_write};
use crate::json::{self, Json};
use crate::orders::{Order, OrderAction, Recur};
use std::io;
use std::path::Path;

pub const R: u8 = 1;
pub const W: u8 = 2;
pub const X: u8 = 4;
pub const ADMIN: u8 = 8;
pub const RIGHTS: [(u8, &str, &str); 4] = [(R, "R", "read"), (W, "W", "write"), (X, "X", "execute"), (ADMIN, "A", "admin")];

/// Weekly calendar: one 24-bit hour mask per weekday (Mon = 0).
pub type Week = [u32; 7];

pub const WEEK_OFFICE: Week = [0x01FE00, 0x01FE00, 0x01FE00, 0x01FE00, 0x01FE00, 0, 0]; // 09–17 weekdays
pub const WEEK_NIGHT: Week = [0xFC003F; 7]; // 22–06 every day
pub const WEEK_ALWAYS: Week = [0xFFFFFF; 7];
pub const WEEK_NONE: Week = [0; 7];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Org {
    Hierarchy,
    Flat,
}

impl Org {
    pub fn name(self) -> &'static str {
        match self {
            Org::Hierarchy => "Hierarchy",
            Org::Flat => "Flat team",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub start: u64,
    /// 0 = stopwatch (counts up), otherwise a countdown in seconds.
    pub secs: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub rights: u8,
    pub skills: Vec<u32>,
    /// Shell command launched in Terminal at the agent's territory.
    pub command: String,
    pub color: u8,
    pub schedule: Week,
    pub timer: Option<Timer>,
    pub share_calendar: bool,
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

/// A territory shared by one agent with another (subset of its rights).
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub path: String,
    pub from: u32,
    pub to: u32,
    pub rights: u8,
}

/// Reusable agent profile.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub name: String,
    pub rights: u8,
    pub skills: Vec<u32>,
    pub command: String,
    pub schedule: Week,
}

/// 0 = the user; otherwise an agent id. `to == 0` = everyone.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub ts: u64,
    pub from: u32,
    pub to: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denied {
    NoSuchAgent,
    OutsideTerritory,
    MissingRight(u8),
    ChainOfCommand,
    EmptyMessage,
}

impl Denied {
    pub fn explain(&self) -> &'static str {
        match self {
            Denied::NoSuchAgent => "no such agent",
            Denied::OutsideTerritory => "path is outside the agent's territory",
            Denied::MissingRight(b) if b & ADMIN != 0 => "needs the A (admin) right",
            Denied::MissingRight(b) if b & X != 0 => "needs the X (execute) right",
            Denied::MissingRight(b) if b & W != 0 => "needs the W (write) right",
            Denied::MissingRight(_) => "needs the R (read) right",
            Denied::ChainOfCommand => "hierarchy: only parent, children and siblings may talk",
            Denied::EmptyMessage => "message is empty",
        }
    }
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
        let mut s = String::new();
        self.write_label(ws, &mut s);
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub agents: Vec<Agent>,
    pub skills: Vec<Skill>,
    pub assignments: Vec<Assignment>,
    pub grants: Vec<Grant>,
    pub templates: Vec<Template>,
    pub messages: Vec<Message>,
    pub orders: Vec<Order>,
    pub org: Org,
    pub sets: [Option<SetSource>; 2],
    pub visits: Vec<(String, u32)>,
    next_id: u32,
}

pub const MAX_MESSAGES: usize = 500;

fn under(path: &str, root: &str) -> bool {
    path == root || (path.starts_with(root) && path.as_bytes().get(root.len()) == Some(&b'/'))
}

impl Default for Workspace {
    fn default() -> Self {
        let mut ws = Workspace {
            agents: Vec::new(),
            skills: Vec::new(),
            assignments: Vec::new(),
            grants: Vec::new(),
            templates: Vec::new(),
            messages: Vec::new(),
            orders: Vec::new(),
            org: Org::Hierarchy,
            sets: [None, None],
            visits: Vec::new(),
            next_id: 1,
        };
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
            a.schedule = WEEK_OFFICE;
        }
        ws.templates = vec![
            Template { name: "Reader".into(), rights: R, skills: vec![1, 2], command: "claude".into(), schedule: WEEK_OFFICE },
            Template { name: "Coder".into(), rights: R | W | X, skills: vec![1, 3, 4], command: "claude".into(), schedule: WEEK_OFFICE },
            Template { name: "Night librarian".into(), rights: R | W, skills: vec![2, 5], command: "claude".into(), schedule: WEEK_NIGHT },
        ];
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

    /// New agent (or sub-agent of `parent`, inheriting skills + calendar, read-only).
    pub fn add_agent(&mut self, parent: Option<u32>) -> u32 {
        let id = self.fresh_id();
        let color = (self.agents.len() % 8) as u8;
        let (name, rights, skills, schedule) = match parent.and_then(|p| self.agent(p)) {
            Some(p) => {
                let n = self.agents.iter().filter(|a| a.parent == parent).count() + 1;
                (format!("{}.{}", p.name, n), R, p.skills.clone(), p.schedule)
            }
            None => (format!("Agent {}", self.agents.iter().filter(|a| a.parent.is_none()).count() + 1), R, Vec::new(), WEEK_OFFICE),
        };
        self.agents.push(Agent {
            id,
            name,
            parent,
            rights,
            skills,
            command: "claude".into(),
            color,
            schedule,
            timer: None,
            share_calendar: true,
        });
        id
    }

    /// Remove an agent, its sub-agents and everything that refers to them.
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
        self.grants.retain(|g| !doomed.contains(&g.from) && !doomed.contains(&g.to));
        self.orders.retain(|o| !doomed.contains(&o.agent));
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
        for t in &mut self.templates {
            t.skills.retain(|s| *s != id);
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

    fn own(rights: u8) -> u8 {
        if rights & ADMIN != 0 { rights | R | W | X } else { rights }
    }

    /// Rights after the organisation rules: capped by the parent chain in a
    /// hierarchy, the agent's own in a flat team.
    pub fn effective_rights(&self, id: u32) -> u8 {
        let Some(a) = self.agent(id) else { return 0 };
        if self.org == Org::Flat {
            return Workspace::own(a.rights);
        }
        let mut rights = 0x0F;
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(c) = cur {
            let Some(a) = self.agent(c) else { return 0 };
            rights &= Workspace::own(a.rights);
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
        let mut buf = [0u32; 128];
        let n = self.ordered_into(&mut buf);
        buf[..n].to_vec()
    }

    /// Display order without allocating (≤ 128 agents shown).
    pub fn ordered_into(&self, out: &mut [u32; 128]) -> usize {
        let mut n = 0;
        let mut stack = [0u32; 128];
        let mut sp = 0;
        for a in self.agents.iter().rev().filter(|a| a.parent.is_none()) {
            if sp < 128 {
                stack[sp] = a.id;
                sp += 1;
            }
        }
        while sp > 0 && n < 128 {
            sp -= 1;
            let id = stack[sp];
            out[n] = id;
            n += 1;
            for c in self.agents.iter().rev().filter(|c| c.parent == Some(id)) {
                if sp < 128 {
                    stack[sp] = c.id;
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

    /// Agents governing `path` by assignment: (agent, assigned-at path, inherited?).
    pub fn governing_iter<'a>(&'a self, path: &'a str) -> impl Iterator<Item = (u32, &'a str, bool)> + 'a {
        self.assignments.iter().filter(move |s| under(path, &s.path)).map(move |s| (s.agent, s.path.as_str(), s.path != path))
    }

    pub fn governing<'a>(&'a self, path: &'a str) -> Vec<(u32, &'a str, bool)> {
        self.governing_iter(path).collect()
    }

    /// Own assignments first, then spaces shared with the agent.
    pub fn territory(&self, agent: u32) -> Vec<&str> {
        self.assignments
            .iter()
            .filter(|s| s.agent == agent)
            .map(|s| s.path.as_str())
            .chain(self.grants.iter().filter(|g| g.to == agent).map(|g| g.path.as_str()))
            .collect()
    }

    // ───────────── enforcement ─────────────

    /// The single gate for every file-level agent operation.
    pub fn can_access(&self, agent: u32, path: &str, right: u8) -> Result<(), Denied> {
        if self.agent(agent).is_none() {
            return Err(Denied::NoSuchAgent);
        }
        let eff = self.effective_rights(agent);
        let own_cover = self.assignments.iter().any(|s| s.agent == agent && under(path, &s.path));
        let granted = self.grants.iter().filter(|g| g.to == agent && under(path, &g.path)).fold(0u8, |acc, g| acc | g.rights);
        if !own_cover && granted == 0 {
            return Err(Denied::OutsideTerritory);
        }
        let usable = (if own_cover { eff } else { 0 }) | (granted & eff);
        if usable & right == right { Ok(()) } else { Err(Denied::MissingRight(right & !usable)) }
    }

    /// Chain of command in a hierarchy; open floor in a flat team.
    pub fn can_message(&self, from: u32, to: u32) -> Result<(), Denied> {
        if from == 0 {
            return Ok(());
        }
        let Some(a) = self.agent(from) else { return Err(Denied::NoSuchAgent) };
        if to != 0 && self.agent(to).is_none() {
            return Err(Denied::NoSuchAgent);
        }
        if self.org == Org::Flat {
            return Ok(());
        }
        if to == 0 {
            // Broadcast: only root agents or admins address everyone.
            return if a.parent.is_none() || self.effective_rights(from) & ADMIN != 0 { Ok(()) } else { Err(Denied::ChainOfCommand) };
        }
        let b = self.agent(to).ok_or(Denied::NoSuchAgent)?;
        let related = a.parent == Some(to) || b.parent == Some(from) || (a.parent.is_some() && a.parent == b.parent);
        if related { Ok(()) } else { Err(Denied::ChainOfCommand) }
    }

    pub fn post(&mut self, from: u32, to: u32, text: &str, ts: u64) -> Result<(), Denied> {
        if text.trim().is_empty() {
            return Err(Denied::EmptyMessage);
        }
        self.can_message(from, to)?;
        self.messages.push(Message { ts, from, to, text: text.trim().chars().take(2000).collect() });
        if self.messages.len() > MAX_MESSAGES {
            let drop = self.messages.len() - MAX_MESSAGES;
            self.messages.drain(..drop);
        }
        Ok(())
    }

    /// Share `path` from one agent to another. Needs Admin on the path; the
    /// grant is capped by what the sharer can use and never includes Admin.
    pub fn share_space(&mut self, from: u32, to: u32, path: &str, rights: u8) -> Result<u8, Denied> {
        if self.agent(to).is_none() {
            return Err(Denied::NoSuchAgent);
        }
        self.can_access(from, path, ADMIN)?;
        let cap = Workspace::own(rights) & self.effective_rights(from) & (R | W | X);
        self.grants.retain(|g| !(g.path == path && g.from == from && g.to == to));
        self.grants.push(Grant { path: path.into(), from, to, rights: cap });
        Ok(cap)
    }

    /// Directory to launch an agent in — requires X on its own territory.
    pub fn launch_target(&self, agent: u32) -> Result<&str, Denied> {
        let first = self.territory(agent).into_iter().next().ok_or(Denied::OutsideTerritory)?;
        self.can_access(agent, first, X)?;
        Ok(first)
    }

    // ───────────── calendars & timers ─────────────

    pub fn on_duty(&self, agent: u32, t: &Local) -> bool {
        self.agent(agent).is_some_and(|a| a.schedule[t.wday as usize % 7] & (1 << t.hour) != 0)
    }

    /// Minutes until the current duty block ends (on duty) or the next one
    /// starts (off duty); None if the calendar is empty.
    pub fn duty_change_in(&self, agent: u32, t: &Local) -> Option<u32> {
        let a = self.agent(agent)?;
        if a.schedule.iter().all(|d| *d == 0) {
            return None;
        }
        let on = self.on_duty(agent, t);
        let mut mins = 60 - t.min as u32;
        for step in 1..=24 * 7 {
            let h = (t.hour as u32 + step) % 24;
            let d = (t.wday as u32 + (t.hour as u32 + step) / 24) % 7;
            let busy = a.schedule[d as usize] & (1 << h) != 0;
            if busy != on {
                return Some(mins);
            }
            mins += 60;
        }
        None
    }

    pub fn toggle_hour(&mut self, agent: u32, day: u8, hour: u8) {
        if let Some(a) = self.agent_mut(agent) {
            a.schedule[day as usize % 7] ^= 1 << (hour % 24);
        }
    }

    /// How many calendar-sharing agents work at (day, hour).
    pub fn team_load(&self, day: u8, hour: u8) -> u32 {
        self.agents.iter().filter(|a| a.share_calendar && a.schedule[day as usize % 7] & (1 << (hour % 24)) != 0).count() as u32
    }

    /// (elapsed, remaining) seconds of an agent's running timer.
    pub fn timer_state(&self, agent: u32, now: u64) -> Option<(u64, Option<u64>)> {
        let t = self.agent(agent)?.timer.as_ref()?;
        let el = now.saturating_sub(t.start);
        Some((el, (t.secs > 0).then(|| (t.secs as u64).saturating_sub(el))))
    }

    // ───────────── orders ─────────────

    /// Register an order for an agent; returns its id.
    #[allow(clippy::too_many_arguments)]
    pub fn add_order(&mut self, agent: u32, text: &str, recur: Recur, start: u64, end: Option<u64>, on_duty_only: bool, action: OrderAction, timebox: u32) -> Option<u32> {
        self.agent(agent)?;
        let id = self.fresh_id();
        self.orders.push(Order {
            id,
            agent,
            text: text.trim().chars().take(500).collect(),
            recur,
            start,
            end,
            on_duty_only,
            action,
            timebox,
            last: 0,
            fires: 0,
            paused: false,
        });
        Some(id)
    }

    pub fn order_mut(&mut self, id: u32) -> Option<&mut Order> {
        self.orders.iter_mut().find(|o| o.id == id)
    }

    /// Duty predicate for an agent at an absolute instant (calendar lookup).
    pub fn duty_at(&self, agent: u32, t: u64) -> bool {
        let l = crate::clock::local(t);
        self.on_duty(agent, &l)
    }

    // ───────────── templates ─────────────

    pub fn save_template(&mut self, agent: u32) -> Option<usize> {
        let a = self.agent(agent)?;
        let t = Template { name: a.name.clone(), rights: a.rights, skills: a.skills.clone(), command: a.command.clone(), schedule: a.schedule };
        self.templates.push(t);
        Some(self.templates.len() - 1)
    }

    /// Instantiate a template, optionally as a sub-agent of `parent`.
    pub fn from_template(&mut self, idx: usize, parent: Option<u32>) -> Option<u32> {
        let t = self.templates.get(idx)?.clone();
        let n = self.agents.iter().filter(|a| a.name.starts_with(t.name.as_str())).count();
        let id = self.add_agent(parent);
        let a = self.agent_mut(id)?;
        a.name = if n == 0 { t.name.clone() } else { format!("{} {}", t.name, n + 1) };
        a.rights = t.rights;
        a.skills = t.skills;
        a.command = t.command;
        a.schedule = t.schedule;
        Some(id)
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
        let week = |w: &Week| Json::Arr(w.iter().map(|d| num(*d)).collect());
        Json::obj(vec![
            ("schema", Json::Num(2.0)),
            ("next_id", num(self.next_id)),
            ("org", Json::str(if self.org == Org::Flat { "flat" } else { "hierarchy" })),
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
                                ("color", num(a.color as u32)),
                                ("schedule", week(&a.schedule)),
                                (
                                    "timer",
                                    a.timer.as_ref().map_or(Json::Null, |t| Json::obj(vec![("start", Json::Num(t.start as f64)), ("secs", num(t.secs))])),
                                ),
                                ("share_calendar", Json::Bool(a.share_calendar)),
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
            (
                "grants",
                Json::Arr(
                    self.grants
                        .iter()
                        .map(|g| Json::obj(vec![("path", Json::str(&g.path)), ("from", num(g.from)), ("to", num(g.to)), ("rights", num(g.rights as u32))]))
                        .collect(),
                ),
            ),
            (
                "templates",
                Json::Arr(
                    self.templates
                        .iter()
                        .map(|t| {
                            Json::obj(vec![
                                ("name", Json::str(&t.name)),
                                ("rights", num(t.rights as u32)),
                                ("skills", Json::Arr(t.skills.iter().map(|s| num(*s)).collect())),
                                ("command", Json::str(&t.command)),
                                ("schedule", week(&t.schedule)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "messages",
                Json::Arr(
                    self.messages
                        .iter()
                        .map(|m| Json::obj(vec![("ts", Json::Num(m.ts as f64)), ("from", num(m.from)), ("to", num(m.to)), ("text", Json::str(&m.text))]))
                        .collect(),
                ),
            ),
            ("orders", Json::Arr(self.orders.iter().map(order_json).collect())),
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
        let ids = |v: Option<&Json>| match v {
            Some(Json::Arr(v)) => v.iter().filter_map(Json::as_f64).map(|x| x as u32).collect(),
            _ => Vec::new(),
        };
        let week = |v: Option<&Json>, default: Week| match v {
            Some(Json::Arr(d)) if d.len() == 7 => {
                let mut w = [0u32; 7];
                for (i, x) in d.iter().enumerate() {
                    w[i] = x.as_f64().unwrap_or(0.0) as u32 & 0xFF_FFFF;
                }
                w
            }
            _ => default,
        };
        let agents: Vec<Agent> = arr("agents")
            .iter()
            .map(|a| Agent {
                id: num(a.get("id")),
                name: s(a.get("name")),
                parent: a.get("parent").and_then(Json::as_f64).map(|p| p as u32),
                rights: (num(a.get("rights")) & 0x0F) as u8,
                skills: ids(a.get("skills")),
                command: s(a.get("command")),
                color: (num(a.get("color")) % 8) as u8,
                schedule: week(a.get("schedule"), WEEK_OFFICE),
                timer: a.get("timer").and_then(|t| Some(Timer { start: t.get("start")?.as_f64()? as u64, secs: t.get("secs")?.as_f64()? as u32 })),
                share_calendar: a.get("share_calendar").and_then(Json::as_bool).unwrap_or(true),
            })
            .collect();
        let skills: Vec<Skill> =
            arr("skills").iter().map(|k| Skill { id: num(k.get("id")), name: s(k.get("name")), description: s(k.get("description")) }).collect();
        let assignments = arr("assignments").iter().map(|k| Assignment { path: s(k.get("path")), agent: num(k.get("agent")) }).collect();
        let grants = arr("grants")
            .iter()
            .map(|g| Grant { path: s(g.get("path")), from: num(g.get("from")), to: num(g.get("to")), rights: (num(g.get("rights")) & 7) as u8 })
            .collect();
        let templates = arr("templates")
            .iter()
            .map(|t| Template {
                name: s(t.get("name")),
                rights: (num(t.get("rights")) & 0x0F) as u8,
                skills: ids(t.get("skills")),
                command: s(t.get("command")),
                schedule: week(t.get("schedule"), WEEK_OFFICE),
            })
            .collect();
        let messages = arr("messages")
            .iter()
            .map(|m| Message {
                ts: m.get("ts").and_then(Json::as_f64).unwrap_or(0.0) as u64,
                from: num(m.get("from")),
                to: num(m.get("to")),
                text: s(m.get("text")),
            })
            .collect();
        let orders: Vec<Order> = arr("orders").iter().filter_map(parse_order).collect();
        let sets_v = arr("sets");
        let sets = [sets_v.first().and_then(parse_set), sets_v.get(1).and_then(parse_set)];
        let visits = arr("visits")
            .iter()
            .filter_map(|v| match v {
                Json::Arr(p) => Some((p.first()?.as_str()?.to_string(), p.get(1)?.as_f64()? as u32)),
                _ => None,
            })
            .collect();
        let max_id = agents.iter().map(|a| a.id).chain(skills.iter().map(|s| s.id)).chain(orders.iter().map(|o: &Order| o.id)).max().unwrap_or(0);
        Workspace {
            agents,
            skills,
            assignments,
            grants,
            templates,
            messages,
            orders,
            org: if j.get("org").and_then(Json::as_str) == Some("flat") { Org::Flat } else { Org::Hierarchy },
            sets,
            visits,
            next_id: num(j.get("next_id")).max(max_id + 1),
        }
    }

    pub fn load(path: &Path) -> Workspace {
        std::fs::read_to_string(path).ok().and_then(|t| json::parse(&t).ok()).map_or_else(Workspace::default, |j| Workspace::from_json(&j))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        atomic_write(path, self.to_json().to_pretty().as_bytes())
    }

    /// Enforceable manifest for external agent runners.
    pub fn manifest(&self, secret_id: &str) -> Json {
        let hours = |w: &Week| {
            Json::Arr(
                w.iter()
                    .enumerate()
                    .map(|(d, mask)| {
                        Json::obj(vec![
                            ("day", Json::str(crate::clock::DAYS[d])),
                            ("hours", Json::Arr((0..24).filter(|h| mask & (1 << h) != 0).map(|h| Json::Num(h as f64)).collect())),
                        ])
                    })
                    .collect(),
            )
        };
        let rights_json = |r: u8| Json::Arr(RIGHTS.iter().filter(|(b, _, _)| r & b != 0).map(|(_, _, n)| Json::str(n)).collect());
        let agents = self
            .ordered()
            .into_iter()
            .filter_map(|id| self.agent(id))
            .map(|a| {
                let eff = self.effective_rights(a.id);
                Json::obj(vec![
                    ("name", Json::str(&a.name)),
                    ("parent", a.parent.and_then(|p| self.agent(p)).map_or(Json::Null, |p| Json::str(&p.name))),
                    ("rights", rights_json(eff)),
                    ("skills", Json::Arr(a.skills.iter().filter_map(|s| self.skill(*s)).map(|s| Json::str(&s.name)).collect())),
                    ("paths", Json::Arr(self.assignments.iter().filter(|s| s.agent == a.id).map(|s| Json::str(&s.path)).collect())),
                    (
                        "shared_with_me",
                        Json::Arr(
                            self.grants
                                .iter()
                                .filter(|g| g.to == a.id)
                                .map(|g| {
                                    Json::obj(vec![
                                        ("path", Json::str(&g.path)),
                                        ("from", Json::str(self.agent(g.from).map_or("?", |f| f.name.as_str()))),
                                        ("rights", rights_json(g.rights & eff)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("working_hours", hours(&a.schedule)),
                    (
                        "orders",
                        Json::Arr(
                            self.orders
                                .iter()
                                .filter(|o| o.agent == a.id && !o.paused)
                                .map(|o| {
                                    Json::obj(vec![
                                        ("text", Json::str(&o.text)),
                                        ("schedule", Json::str(&format!("{}", crate::orders::Describe(o)))),
                                        ("action", Json::str(o.action.id())),
                                        ("timebox_secs", Json::Num(o.timebox as f64)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("command", Json::str(&a.command)),
                ])
            })
            .collect();
        Json::obj(vec![
            ("generator", Json::str(&format!("zorganic v{APP_VERSION}"))),
            ("instance", Json::str(secret_id)),
            ("organisation", Json::str(self.org.name())),
            (
                "policy",
                Json::str(match self.org {
                    Org::Hierarchy => "deny-by-default; rights capped by the parent chain; messages follow the chain of command",
                    Org::Flat => "deny-by-default; each agent's own rights; open messaging",
                }),
            ),
            ("skills", Json::Arr(self.skills.iter().map(|s| Json::obj(vec![("name", Json::str(&s.name)), ("description", Json::str(&s.description))])).collect())),
            ("agents", Json::Arr(agents)),
        ])
    }
}

fn order_json(o: &Order) -> Json {
    let n = |v: u64| Json::Num(v as f64);
    let recur = match o.recur {
        Recur::Once { at } => Json::obj(vec![("once", n(at))]),
        Recur::Every { secs } => Json::obj(vec![("every", n(secs as u64))]),
        Recur::Daily { minute, days } => Json::obj(vec![("daily", n(minute as u64)), ("days", n(days as u64))]),
    };
    Json::obj(vec![
        ("id", n(o.id as u64)),
        ("agent", n(o.agent as u64)),
        ("text", Json::str(&o.text)),
        ("recur", recur),
        ("start", n(o.start)),
        ("end", o.end.map_or(Json::Null, n)),
        ("on_duty_only", Json::Bool(o.on_duty_only)),
        ("action", Json::str(o.action.id())),
        ("timebox", n(o.timebox as u64)),
        ("last", n(o.last)),
        ("fires", n(o.fires as u64)),
        ("paused", Json::Bool(o.paused)),
    ])
}

fn parse_order(j: &Json) -> Option<Order> {
    let n = |k: &str| j.get(k).and_then(Json::as_f64).map(|v| v as u64);
    let r = j.get("recur")?;
    let rn = |k: &str| r.get(k).and_then(Json::as_f64).map(|v| v as u64);
    let recur = if let Some(at) = rn("once") {
        Recur::Once { at }
    } else if let Some(secs) = rn("every") {
        Recur::Every { secs: secs.max(60) as u32 }
    } else {
        Recur::Daily { minute: rn("daily")?.min(1439) as u16, days: (rn("days").unwrap_or(0x7F) & 0x7F) as u8 }
    };
    Some(Order {
        id: n("id")? as u32,
        agent: n("agent")? as u32,
        text: j.get("text").and_then(Json::as_str).unwrap_or("").to_string(),
        recur,
        start: n("start").unwrap_or(0),
        end: n("end"),
        on_duty_only: j.get("on_duty_only").and_then(Json::as_bool).unwrap_or(false),
        action: OrderAction::parse(j.get("action").and_then(Json::as_str).unwrap_or("")),
        timebox: n("timebox").unwrap_or(0) as u32,
        last: n("last").unwrap_or(0),
        fires: n("fires").unwrap_or(0) as u32,
        paused: j.get("paused").and_then(Json::as_bool).unwrap_or(false),
    })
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

    fn team() -> (Workspace, u32, u32, u32) {
        let mut ws = Workspace::default();
        let lead = ws.agents[0].id;
        let sub = ws.add_agent(Some(lead));
        let peer = ws.add_agent(None);
        (ws, lead, sub, peer)
    }

    #[test]
    fn subagents_are_capped_by_parent_in_hierarchy_only() {
        let (mut ws, lead, sub, _) = team();
        ws.toggle_right(sub, W | X);
        assert_eq!(ws.effective_rights(sub), R | W | X);
        ws.toggle_right(lead, ADMIN | X);
        assert_eq!(ws.effective_rights(sub), R | W, "hierarchy: child capped by parent");
        ws.org = Org::Flat;
        assert_eq!(ws.effective_rights(sub), R | W | X, "flat: own rights stand alone");
        ws.org = Org::Hierarchy;
        let subsub = ws.add_agent(Some(sub));
        assert_eq!(ws.depth(subsub), 2);
        let mut buf = [0u32; 128];
        let n = ws.ordered_into(&mut buf);
        assert_eq!(&buf[..3], &[lead, sub, subsub]);
        assert_eq!(n, 4);
        ws.remove_agent(sub);
        assert_eq!(ws.agents.len(), 2, "sub-tree removed");
    }

    #[test]
    fn access_gate_requires_territory_and_rights() {
        let (mut ws, lead, sub, _) = team();
        ws.toggle_assignment("/p", sub);
        assert_eq!(ws.can_access(sub, "/p/a.rs", R), Ok(()));
        assert_eq!(ws.can_access(sub, "/p/a.rs", W), Err(Denied::MissingRight(W)));
        assert_eq!(ws.can_access(sub, "/q/a.rs", R), Err(Denied::OutsideTerritory));
        assert_eq!(ws.can_access(sub, "/pp/a.rs", R), Err(Denied::OutsideTerritory), "prefix must end on a separator");
        assert_eq!(ws.launch_target(sub), Err(Denied::MissingRight(X)));
        ws.toggle_right(sub, X);
        assert_eq!(ws.launch_target(sub), Ok("/p"));
        ws.toggle_right(lead, ADMIN | X); // parent loses X → child loses it too
        assert_eq!(ws.launch_target(sub), Err(Denied::MissingRight(X)));
    }

    #[test]
    fn sharing_spaces_needs_admin_and_is_capped() {
        let (mut ws, lead, sub, peer) = team();
        ws.toggle_assignment("/proj", lead);
        assert_eq!(ws.share_space(sub, peer, "/proj", R), Err(Denied::OutsideTerritory));
        ws.toggle_assignment("/proj", sub);
        assert_eq!(ws.share_space(sub, peer, "/proj", R), Err(Denied::MissingRight(ADMIN)));
        let granted = ws.share_space(lead, peer, "/proj/app", R | W | X | ADMIN).unwrap();
        assert_eq!(granted, R | W | X, "admin is never delegated by sharing");
        // The receiver only uses what its own rights allow (peer has R only).
        assert_eq!(ws.can_access(peer, "/proj/app/src/x.rs", R), Ok(()));
        assert_eq!(ws.can_access(peer, "/proj/app/src/x.rs", W), Err(Denied::MissingRight(W)));
        ws.toggle_right(peer, W);
        assert_eq!(ws.can_access(peer, "/proj/app/src/x.rs", W), Ok(()));
        assert_eq!(ws.can_access(peer, "/proj/other", R), Err(Denied::OutsideTerritory));
    }

    #[test]
    fn messaging_follows_the_organisation() {
        let (mut ws, lead, sub, peer) = team();
        let sub2 = ws.add_agent(Some(lead));
        assert_eq!(ws.can_message(sub, lead), Ok(()), "to parent");
        assert_eq!(ws.can_message(lead, sub), Ok(()), "to child");
        assert_eq!(ws.can_message(sub, sub2), Ok(()), "siblings");
        assert_eq!(ws.can_message(sub, peer), Err(Denied::ChainOfCommand));
        assert_eq!(ws.can_message(sub, 0), Err(Denied::ChainOfCommand), "no broadcast from a non-admin child");
        assert_eq!(ws.can_message(0, sub), Ok(()), "the user may always talk");
        ws.org = Org::Flat;
        assert_eq!(ws.can_message(sub, peer), Ok(()));
        assert!(ws.post(sub, peer, "  hi  ", 5).is_ok());
        assert_eq!(ws.messages.last().unwrap().text, "hi");
        assert_eq!(ws.post(sub, peer, "   ", 6), Err(Denied::EmptyMessage));
    }

    #[test]
    fn calendars_duty_and_team_load() {
        let (mut ws, lead, sub, _) = team();
        let mon_10 = Local { wday: 0, hour: 10, min: 15, ..Local::default() };
        let mon_18 = Local { wday: 0, hour: 18, min: 0, ..Local::default() };
        assert!(ws.on_duty(lead, &mon_10));
        assert!(!ws.on_duty(lead, &mon_18));
        assert_eq!(ws.duty_change_in(lead, &mon_10), Some(45 + 6 * 60), "office ends at 17:00");
        assert_eq!(ws.duty_change_in(lead, &mon_18), Some(60 + 14 * 60), "next shift Tue 09:00");
        ws.toggle_hour(sub, 0, 20);
        assert!(ws.on_duty(sub, &Local { wday: 0, hour: 20, ..Local::default() }));
        assert_eq!(ws.team_load(0, 10), 3, "lead, sub (inherited calendar) and peer (default office hours)");
        ws.agent_mut(sub).unwrap().share_calendar = false;
        assert_eq!(ws.team_load(0, 10), 2, "private calendars are not counted");
        ws.agent_mut(lead).unwrap().timer = Some(Timer { start: 100, secs: 1500 });
        assert_eq!(ws.timer_state(lead, 400), Some((300, Some(1200))));
    }

    #[test]
    fn templates_and_roundtrip() {
        let (mut ws, lead, _, peer) = team();
        let coder = ws.from_template(1, Some(lead)).unwrap();
        let a = ws.agent(coder).unwrap();
        assert_eq!((a.name.as_str(), a.rights, a.parent), ("Coder", R | W | X, Some(lead)));
        let t = ws.save_template(peer).unwrap();
        assert_eq!(ws.templates[t].name, ws.agent(peer).unwrap().name);
        ws.toggle_assignment("/x", lead);
        ws.share_space(lead, peer, "/x", R).unwrap();
        ws.post(0, 0, "kickoff", 1).unwrap();
        ws.add_order(lead, "index docs", Recur::Every { secs: 900 }, 10, Some(99_999), true, OrderAction::Launch, 1500).unwrap();
        ws.add_order(peer, "standup", Recur::Daily { minute: 570, days: 0x1F }, 10, None, false, OrderAction::Message, 0).unwrap();
        ws.add_order(peer, "ping", Recur::Once { at: 500 }, 10, None, false, OrderAction::AskAi, 0).unwrap();
        ws.org = Org::Flat;
        ws.agent_mut(lead).unwrap().timer = Some(Timer { start: 9, secs: 0 });
        ws.sets = [Some(SetSource::Query("videos".into())), Some(SetSource::Agent(lead))];
        ws.bump_visit("/x");
        let back = Workspace::from_json(&json::parse(&ws.to_json().to_pretty()).unwrap());
        assert_eq!(back, ws);
        ws.remove_agent(peer);
        assert_eq!(ws.orders.len(), 1, "orders follow their agent");
        let m = ws.manifest("id");
        assert_eq!(m.get("organisation").and_then(Json::as_str), Some("Flat team"));
        assert!(m.to_pretty().contains("every 15m · on duty"), "orders exported with their schedule");
    }

    #[test]
    fn old_workspace_files_still_load() {
        let old = r#"{"next_id":3,"agents":[{"id":2,"name":"A","parent":null,"rights":1,"skills":[],"command":"claude"}],"skills":[{"id":1,"name":"s","description":""}],"assignments":[],"sets":[null,null],"visits":[]}"#;
        let ws = Workspace::from_json(&json::parse(old).unwrap());
        assert_eq!(ws.agents[0].schedule, WEEK_OFFICE);
        assert_eq!(ws.org, Org::Hierarchy);
        assert!(ws.agents[0].share_calendar);
    }
}
