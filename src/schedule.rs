//! The swarm calendar: what each agent DID, is DOING and PLANS to do.
//!
//! Pure: the server hands in run states, run history, native orders and
//! user plans; this module turns them into one list of timed items per
//! agent. Nothing is invented — planned pipeline steps get an estimated
//! start/end from the same step's duration in previous runs (or a 30 s
//! default, flagged `estimated`), scheduled orders come from their real
//! next fire time, and plans are exactly what a person entered.

use crate::json::Json;

pub const DEFAULT_STEP_SECS: f64 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub agent: String,
    /// run_step · order · plan
    pub kind: &'static str,
    pub title: String,
    pub project: String,
    pub start: f64,
    pub end: f64,
    /// done · running · planned · failed · skipped · denied
    pub status: String,
    pub estimated: bool,
    pub why: String,
    pub how: String,
    /// Where it came from: "run #4 step 3", "order #2", "plan #7".
    pub source: String,
}

impl Item {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("agent", Json::str(&self.agent)),
            ("kind", Json::str(self.kind)),
            ("title", Json::str(&self.title)),
            ("project", Json::str(&self.project)),
            ("start", Json::Num(self.start)),
            ("end", Json::Num(self.end)),
            ("status", Json::str(&self.status)),
            ("estimated", Json::Bool(self.estimated)),
            ("why", Json::str(&self.why)),
            ("how", Json::str(&self.how)),
            ("source", Json::str(&self.source)),
        ])
    }
}

/// One step as the calendar sees it (from a live run or the run history).
#[derive(Clone, Debug, PartialEq)]
pub struct StepRec {
    pub persona: String,
    pub title: String,
    pub how: String,
    pub why: String,
    /// unix seconds, 0 = not started
    pub started: f64,
    pub ms: f64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunRec {
    pub id: u64,
    pub project: String,
    pub status: String,
    pub started: f64,
    pub steps: Vec<StepRec>,
}

/// A person's plan for an agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u64,
    pub agent: String,
    pub title: String,
    pub project: String,
    pub start: f64,
    pub minutes: f64,
    pub why: String,
    pub by: String,
    pub created: f64,
    pub deleted: bool,
    /// Target folders/paths the agent works on (chips in the calendar).
    pub folders: Vec<String>,
}

/// Max folders per plan and max chars per folder path.
pub const MAX_FOLDERS: usize = 12;
pub const MAX_FOLDER_LEN: usize = 400;

impl Plan {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::Num(self.id as f64)),
            ("agent", Json::str(&self.agent)),
            ("title", Json::str(&self.title)),
            ("project", Json::str(&self.project)),
            ("start", Json::Num(self.start)),
            ("minutes", Json::Num(self.minutes)),
            ("why", Json::str(&self.why)),
            ("by", Json::str(&self.by)),
            ("created", Json::Num(self.created)),
            ("deleted", Json::Bool(self.deleted)),
            ("folders", Json::Arr(self.folders.iter().map(|f| Json::str(f)).collect())),
        ])
    }

    pub fn from_json(j: &Json) -> Option<Plan> {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let n = |k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        Some(Plan {
            id: j.get("id")?.as_f64()? as u64,
            agent: s("agent"),
            title: s("title"),
            project: s("project"),
            start: n("start"),
            minutes: n("minutes"),
            why: s("why"),
            by: s("by"),
            created: n("created"),
            deleted: j.get("deleted").and_then(Json::as_bool).unwrap_or(false),
            folders: folders_of(j),
        })
    }

    /// Validate a plan posted by a person.
    pub fn validate(&self, now: f64) -> Result<(), String> {
        if self.title.trim().is_empty() || self.title.chars().count() > 160 {
            return Err("title must be 1–160 characters".into());
        }
        if !(1.0..=24.0 * 60.0).contains(&self.minutes) {
            return Err("duration must be 1 minute to 24 hours".into());
        }
        if self.start < now - 7.0 * 86400.0 || self.start > now + 366.0 * 86400.0 {
            return Err("start must be within the last week or the next year".into());
        }
        if self.folders.len() > MAX_FOLDERS || self.folders.iter().any(|f| f.trim().is_empty() || f.chars().count() > MAX_FOLDER_LEN) {
            return Err(format!("at most {MAX_FOLDERS} non-empty folders of ≤{MAX_FOLDER_LEN} characters"));
        }
        if self.why.chars().count() > 240 {
            return Err("reason longer than 240 characters".into());
        }
        Ok(())
    }
}

/// `folders` array of strings from a JSON object (missing → empty).
pub fn folders_of(j: &Json) -> Vec<String> {
    match j.get("folders") {
        Some(Json::Arr(a)) => a.iter().filter_map(Json::as_str).map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect(),
        _ => Vec::new(),
    }
}

/// Fold an append-only plans log (later lines replace earlier ones by id).
pub fn fold_plans(lines: &[Json]) -> Vec<Plan> {
    let mut out: Vec<Plan> = Vec::new();
    for j in lines {
        if let Some(p) = Plan::from_json(j) {
            match out.iter_mut().find(|q| q.id == p.id) {
                Some(q) => *q = p,
                None => out.push(p),
            }
        }
    }
    out.retain(|p| !p.deleted);
    out
}

/// A scheduled native order (already resolved to its next fire time).
#[derive(Clone, Debug, PartialEq)]
pub struct OrderRec {
    pub id: u32,
    pub agent: String,
    pub text: String,
    pub next: f64,
    pub timebox_secs: f64,
    pub action: String,
}

/// Typical duration of a step title, from history (mean of `<title>.seconds`).
pub fn typical_secs(history: &[(String, Vec<(String, f64)>)], project: &str, title: &str) -> Option<f64> {
    let key = format!("{}.seconds", title.to_lowercase().replace(' ', "_"));
    let v: Vec<f64> = history.iter().filter(|(p, _)| p == project).flat_map(|(_, m)| m.iter().filter(|(k, _)| *k == key).map(|(_, v)| *v)).collect();
    if v.is_empty() { None } else { Some(v.iter().sum::<f64>() / v.len() as f64) }
}

fn step_status(s: &str) -> String {
    match s {
        "ok" | "warn" => "done".into(),
        "error" => "failed".into(),
        "running" => "running".into(),
        "pending" | "queued" => "planned".into(),
        other => other.into(),
    }
}

/// Everything in [from, to] for every agent.
pub fn build(runs: &[RunRec], history: &[(String, Vec<(String, f64)>)], orders: &[OrderRec], plans: &[Plan], project_name: &dyn Fn(&str) -> String, now: f64, from: f64, to: f64) -> Vec<Item> {
    let mut out = Vec::new();
    for r in runs {
        let pname = project_name(&r.project);
        // cursor = where the next planned step would start
        let mut cursor = r.started.max(0.0);
        for (i, s) in r.steps.iter().enumerate() {
            let source = format!("run #{} step {}", r.id, i + 1);
            let (start, end, est) = if s.started > 0.0 {
                let end = if s.status == "running" {
                    let typ = typical_secs(history, &r.project, &s.title).unwrap_or(DEFAULT_STEP_SECS);
                    (s.started + typ).max(now)
                } else {
                    s.started + (s.ms / 1000.0).max(0.5)
                };
                (s.started, end, s.status == "running")
            } else if matches!(r.status.as_str(), "running" | "queued") && matches!(s.status.as_str(), "pending" | "queued") {
                let d = typical_secs(history, &r.project, &s.title).unwrap_or(DEFAULT_STEP_SECS).max(0.5);
                let st = cursor.max(now);
                (st, st + d, true)
            } else {
                continue; // a pending step of a finished/cancelled run never ran
            };
            cursor = end;
            if end < from || start > to {
                continue;
            }
            out.push(Item {
                agent: s.persona.clone(),
                kind: "run_step",
                title: s.title.clone(),
                project: pname.clone(),
                start,
                end,
                status: step_status(&s.status),
                estimated: est,
                why: s.why.clone(),
                how: s.how.clone(),
                source,
            });
        }
    }
    for o in orders {
        if o.next >= from && o.next <= to {
            out.push(Item {
                agent: o.agent.clone(),
                kind: "order",
                title: o.text.clone(),
                project: String::new(),
                start: o.next,
                end: o.next + o.timebox_secs.max(60.0),
                status: "planned".into(),
                estimated: o.timebox_secs <= 0.0,
                why: "standing order from the Team view".into(),
                how: o.action.clone(),
                source: format!("order #{}", o.id),
            });
        }
    }
    for p in plans {
        let end = p.start + p.minutes * 60.0;
        if end < from || p.start > to {
            continue;
        }
        let status = if end < now { "done?" } else if p.start <= now { "running?" } else { "planned" };
        out.push(Item {
            agent: p.agent.clone(),
            kind: "plan",
            title: p.title.clone(),
            project: project_name(&p.project),
            start: p.start,
            end,
            status: status.into(),
            estimated: false,
            why: p.why.clone(),
            how: format!("planned by {}", p.by),
            source: format!("plan #{}", p.id),
        });
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(p: &str, t: &str, started: f64, ms: f64, st: &str) -> StepRec {
        StepRec { persona: p.into(), title: t.into(), how: String::new(), why: format!("why {t}"), started, ms, status: st.into() }
    }

    #[test]
    fn running_run_projects_pending_steps_from_history() {
        let hist = vec![("project:m".to_string(), vec![("tests.seconds".to_string(), 500.0), ("lint.seconds".to_string(), 2.0)])];
        let run = RunRec {
            id: 4,
            project: "project:m".into(),
            status: "running".into(),
            started: 1000.0,
            steps: vec![step("agent:a", "Lint", 1000.0, 2000.0, "ok"), step("agent:b", "Tests", 1002.0, 0.0, "running"), step("agent:c", "Secret scan", 0.0, 0.0, "pending")],
        };
        let items = build(&[run], &hist, &[], &[], &|p| p.trim_start_matches("project:").into(), 1100.0, 0.0, 1e9);
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].status.as_str(), items[0].end), ("done", 1002.0));
        assert_eq!((items[1].status.as_str(), items[1].end, items[1].estimated), ("running", 1502.0, true), "tests typically take 500 s");
        assert_eq!((items[2].status.as_str(), items[2].start, items[2].end), ("planned", 1502.0, 1532.0), "unknown duration → 30 s default after the running step");
        assert_eq!(items[2].project, "m");
        assert_eq!(items[1].source, "run #4 step 2");
    }

    #[test]
    fn finished_runs_drop_never_run_steps_and_window_filters() {
        let run = RunRec { id: 1, project: "p".into(), status: "cancelled".into(), started: 10.0, steps: vec![step("a", "X", 10.0, 1000.0, "ok"), step("b", "Y", 0.0, 0.0, "pending")] };
        let items = build(&[run.clone()], &[], &[], &[], &|p| p.into(), 100.0, 0.0, 1e9);
        assert_eq!(items.len(), 1);
        assert!(build(&[run], &[], &[], &[], &|p| p.into(), 100.0, 50.0, 60.0).is_empty());
    }

    #[test]
    fn orders_and_plans_appear_and_plans_fold() {
        let o = OrderRec { id: 2, agent: "agent:ws-orchestrator".into(), text: "check inbox".into(), next: 5000.0, timebox_secs: 0.0, action: "message".into() };
        let lines = vec![
            Plan { id: 1, agent: "agent:artist".into(), title: "storyboard".into(), project: String::new(), start: 6000.0, minutes: 30.0, why: "film".into(), by: "user:max".into(), created: 1.0, deleted: false, folders: vec![] }.to_json(),
            Plan { id: 2, agent: "agent:ai".into(), title: "x".into(), project: String::new(), start: 6000.0, minutes: 5.0, why: String::new(), by: "u".into(), created: 1.0, deleted: false, folders: vec![] }.to_json(),
            Plan { id: 2, agent: "agent:ai".into(), title: "x".into(), project: String::new(), start: 6000.0, minutes: 5.0, why: String::new(), by: "u".into(), created: 1.0, deleted: true, folders: vec![] }.to_json(),
        ];
        let plans = fold_plans(&lines);
        assert_eq!(plans.len(), 1, "deleted plan folded away");
        let items = build(&[], &[], &[o], &plans, &|p| p.into(), 4000.0, 0.0, 1e9);
        assert_eq!(items.iter().map(|i| i.kind).collect::<Vec<_>>(), vec!["order", "plan"]);
        assert_eq!(items[0].end, 5060.0);
        assert_eq!(items[1].end, 7800.0);
        assert_eq!(items[1].status, "planned");
    }

    #[test]
    fn plan_validation() {
        let mut p = Plan { id: 1, agent: "a".into(), title: "t".into(), project: String::new(), start: 100.0, minutes: 30.0, why: String::new(), by: "u".into(), created: 0.0, deleted: false, folders: vec![] };
        assert!(p.validate(100.0).is_ok());
        p.minutes = 0.0;
        assert!(p.validate(100.0).is_err());
        p.minutes = 10.0;
        p.title = " ".into();
        assert!(p.validate(100.0).is_err());
        p.title = "t".into();
        p.start = 100.0 + 400.0 * 86400.0;
        assert!(p.validate(100.0).is_err());
        p.start = 100.0;
        p.folders = vec!["~/Desktop/Zorganic/src".into()];
        assert!(p.validate(100.0).is_ok());
        let back = Plan::from_json(&p.to_json()).unwrap();
        assert_eq!(back.folders, p.folders, "folders round-trip");
        p.folders = vec![" ".into()];
        assert!(p.validate(100.0).is_err());
    }
}
