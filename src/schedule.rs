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
    /// run_step · turn · order · plan · goal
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
    /// Block kind: one of [`PLAN_KINDS`] (missing → `work`).
    pub kind: String,
    /// Exchange partner agent id (only for `kind == "exchange"`).
    pub with: String,
    /// Recurrence, or `None` for a one-off block.
    pub repeat: Option<Repeat>,
}

/// Block kinds a plan may have; the first is the default.
pub const PLAN_KINDS: [&str; 4] = ["work", "break", "exchange", "deadline"];
/// Shortest allowed repeat period (minutes).
pub const MIN_REPEAT_MIN: f64 = 15.0;
/// Longest allowed repeat period (minutes) — one year.
pub const MAX_REPEAT_MIN: f64 = 366.0 * 1440.0;
/// Upper bound for `repeat.count`.
pub const MAX_REPEAT_COUNT: u32 = 10_000;
/// Max occurrences returned for one window (all plans together).
pub const MAX_OCCURRENCES: usize = 2000;

/// A plan's recurrence: every `every_min` minutes from the plan start,
/// optionally only on `days` (0 = Monday … 6 = Sunday, evaluated in the
/// plan's fixed UTC offset), stopping after `until` (unix, last start) or
/// after `count` occurrences (counted after the day filter, like RRULE).
#[derive(Clone, Debug, PartialEq)]
pub struct Repeat {
    pub every_min: f64,
    pub until: Option<f64>,
    pub count: Option<u32>,
    pub days: Option<Vec<u8>>,
}

impl Repeat {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("every_min", Json::Num(self.every_min)),
            ("until", self.until.map_or(Json::Null, Json::Num)),
            ("count", self.count.map_or(Json::Null, |c| Json::Num(c as f64))),
            ("days", self.days.as_ref().map_or(Json::Null, |d| Json::Arr(d.iter().map(|x| Json::Num(*x as f64)).collect()))),
        ])
    }

    /// Parse; `null`/missing/non-object → `None`. Out-of-range values are
    /// kept as-is so [`Plan::validate`] can reject them with a message.
    pub fn from_json(j: Option<&Json>) -> Option<Repeat> {
        let j = j.filter(|j| matches!(j, Json::Obj(_)))?;
        let days = match j.get("days") {
            Some(Json::Arr(a)) => Some(a.iter().map(|x| x.as_f64().map_or(255, |v| if (0.0..=6.0).contains(&v) && v.fract() == 0.0 { v as u8 } else { 255 })).collect()),
            _ => None,
        };
        Some(Repeat {
            every_min: j.get("every_min").and_then(Json::as_f64).unwrap_or(0.0),
            until: j.get("until").and_then(Json::as_f64),
            count: j.get("count").and_then(Json::as_f64).map(|c| c.clamp(0.0, u32::MAX as f64) as u32),
            days,
        })
    }

    fn validate(&self, start: f64) -> Result<(), String> {
        if !(MIN_REPEAT_MIN..=MAX_REPEAT_MIN).contains(&self.every_min) {
            return Err(format!("repeat.every_min must be {MIN_REPEAT_MIN}–{MAX_REPEAT_MIN} minutes"));
        }
        if self.until.is_some_and(|u| u < start) {
            return Err("repeat.until must not be before the start".into());
        }
        if self.count.is_some_and(|c| c == 0 || c > MAX_REPEAT_COUNT) {
            return Err(format!("repeat.count must be 1–{MAX_REPEAT_COUNT}"));
        }
        if let Some(d) = &self.days {
            if d.is_empty() || d.iter().any(|x| *x > 6) {
                return Err("repeat.days must be a non-empty list of 0 (Mon) … 6 (Sun)".into());
            }
        }
        Ok(())
    }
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
            ("kind", Json::str(&self.kind)),
            ("with", Json::str(&self.with)),
            ("repeat", self.repeat.as_ref().map_or(Json::Null, Repeat::to_json)),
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
            kind: kind_of(j),
            with: s("with"),
            repeat: Repeat::from_json(j.get("repeat")),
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
        if !PLAN_KINDS.contains(&self.kind.as_str()) {
            return Err(format!("kind must be one of {}", PLAN_KINDS.join(", ")));
        }
        match (self.kind == "exchange", self.with.is_empty()) {
            (true, true) => return Err("an exchange needs `with` (the other agent)".into()),
            (false, false) => return Err("`with` is only allowed for kind exchange".into()),
            _ => {}
        }
        if self.with == self.agent && !self.with.is_empty() {
            return Err("an agent cannot exchange with itself".into());
        }
        if let Some(r) = &self.repeat {
            r.validate(self.start)?;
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

/// `kind` from a JSON object (missing/empty → `work`, other values kept for validation).
pub fn kind_of(j: &Json) -> String {
    match j.get("kind").and_then(Json::as_str).map(str::trim) {
        Some(k) if !k.is_empty() => k.to_string(),
        _ => PLAN_KINDS[0].to_string(),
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

// ───────────────────────────── recurrence ─────────────────────────────

/// One concrete occurrence of a plan inside a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Occ {
    pub plan_id: u64,
    pub start: f64,
    pub end: f64,
    pub kind: String,
    pub agent: String,
    pub with: String,
    pub project: String,
    pub recurring: bool,
}

impl Occ {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("plan_id", Json::Num(self.plan_id as f64)),
            ("start", Json::Num(self.start)),
            ("end", Json::Num(self.end)),
            ("kind", Json::str(&self.kind)),
            ("agent", Json::str(&self.agent)),
            ("with", if self.with.is_empty() { Json::Null } else { Json::str(&self.with) }),
            ("project", Json::str(&self.project)),
            ("recurring", Json::Bool(self.recurring)),
        ])
    }
}

/// Weekday of a unix time at a fixed UTC offset: 0 = Monday … 6 = Sunday.
/// Pure integer maths (1970-01-01 was a Thursday = 3).
pub fn weekday(unix: f64, offset_secs: i64) -> u8 {
    let days = (unix as i64 + offset_secs).div_euclid(86_400);
    (days + 3).rem_euclid(7) as u8
}

/// Occurrences of `plan` overlapping [from, to], weekdays in UTC.
pub fn expand(plan: &Plan, from: f64, to: f64) -> Vec<Occ> {
    expand_tz(plan, from, to, 0, MAX_OCCURRENCES)
}

/// Occurrences of `plan` overlapping [from, to]. `offset_secs` is the fixed
/// UTC offset used for the `days` filter (no DST rules: plain unix maths, a
/// 90-minute repeat is always exactly 5400 s). At most `cap` items.
pub fn expand_tz(plan: &Plan, from: f64, to: f64, offset_secs: i64, cap: usize) -> Vec<Occ> {
    let dur = plan.minutes.max(0.0) * 60.0;
    let occ = |start: f64, recurring: bool| Occ { plan_id: plan.id, start, end: start + dur, kind: plan.kind.clone(), agent: plan.agent.clone(), with: plan.with.clone(), project: plan.project.clone(), recurring };
    let overlaps = |s: f64| s + dur >= from && s <= to;
    let Some(r) = plan.repeat.as_ref().filter(|r| r.every_min >= MIN_REPEAT_MIN) else {
        return if overlaps(plan.start) && cap > 0 { vec![occ(plan.start, false)] } else { Vec::new() };
    };
    let step = r.every_min * 60.0;
    let day_ok = |t: f64| r.days.as_ref().is_none_or(|d| d.contains(&weekday(t, offset_secs)));
    let last = r.until.unwrap_or(f64::INFINITY).min(to);
    // Without a count we may jump straight to the window; with one we must
    // count from the first occurrence (bounded by MAX_REPEAT_COUNT matches).
    let mut k: u64 = if r.count.is_none() { ((from - dur - plan.start) / step).floor().max(0.0) as u64 } else { 0 };
    let mut seen: u32 = 0;
    let mut out = Vec::new();
    loop {
        let t = plan.start + k as f64 * step;
        if t > last || out.len() >= cap || r.count.is_some_and(|c| seen >= c) {
            break;
        }
        if day_ok(t) {
            seen += 1;
            if overlaps(t) {
                out.push(occ(t, true));
            }
        }
        k += 1;
    }
    out
}

/// Every plan expanded into [from, to], sorted by start, capped at `cap`.
pub fn occurrences(plans: &[Plan], from: f64, to: f64, offset_of: &dyn Fn(f64) -> i64, cap: usize) -> Vec<Occ> {
    let mut out: Vec<Occ> = Vec::new();
    for p in plans {
        let left = cap.saturating_sub(out.len());
        out.extend(expand_tz(p, from, to, offset_of(p.start), left));
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

// ─────────────────────────────── ICS feed ───────────────────────────────

/// iCalendar PRODID of the feed.
pub const ICS_PRODID: &str = "-//Zorganic//AI work calendar//EN";
/// Max octets per content line before folding (RFC 5545 §3.1).
pub const ICS_FOLD: usize = 75;
/// RRULE weekday codes, 0 = Monday.
const ICS_DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// Something running right now that the feed should show (Terminal, duo, swarm run).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveWork {
    pub uid: String,
    pub agent: String,
    pub title: String,
    pub start: f64,
    pub end: f64,
    pub description: String,
}

/// Escape a TEXT value (RFC 5545 §3.3.11).
pub fn ics_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// Fold one content line at 75 octets (never inside a UTF-8 sequence), CRLF-terminated.
pub fn ics_fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut used = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if used + n > ICS_FOLD {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += n;
    }
    out.push_str("\r\n");
    out
}

/// Unix seconds → `YYYYMMDDTHHMMSSZ` (proleptic Gregorian, UTC).
pub fn ics_utc(unix: f64) -> String {
    let t = unix.floor() as i64;
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

/// RRULE for a repeat. `day_shift` moves BYDAY from the plan's local
/// weekday to the UTC weekday of DTSTART (−1, 0 or +1).
pub fn ics_rrule(r: &Repeat, day_shift: i64) -> String {
    let m = r.every_min.round().max(1.0) as u64;
    let (freq, n) = if m % 1440 == 0 { ("DAILY", m / 1440) } else if m % 60 == 0 { ("HOURLY", m / 60) } else { ("MINUTELY", m) };
    let mut s = format!("RRULE:FREQ={freq};INTERVAL={n}");
    if let Some(d) = &r.days {
        let mut v: Vec<u8> = d.iter().filter(|x| **x <= 6).map(|x| (*x as i64 + day_shift).rem_euclid(7) as u8).collect();
        v.sort_unstable();
        v.dedup();
        s.push_str(";BYDAY=");
        s.push_str(&v.iter().map(|x| ICS_DAYS[*x as usize]).collect::<Vec<_>>().join(","));
    }
    if let Some(c) = r.count {
        s.push_str(&format!(";COUNT={c}"));
    } else if let Some(u) = r.until {
        s.push_str(&format!(";UNTIL={}", ics_utc(u)));
    }
    s
}

fn ics_event(out: &mut String, uid: &str, stamp: f64, start: f64, end: f64, summary: &str, desc: &str, rrule: Option<String>, category: &str) {
    let mut l = |x: String| out.push_str(&ics_fold(&x));
    l("BEGIN:VEVENT".into());
    l(format!("UID:{uid}"));
    l(format!("DTSTAMP:{}", ics_utc(stamp)));
    l(format!("DTSTART:{}", ics_utc(start)));
    l(format!("DTEND:{}", ics_utc(end.max(start + 60.0))));
    l(format!("SUMMARY:{}", ics_escape(summary)));
    if !desc.is_empty() {
        l(format!("DESCRIPTION:{}", ics_escape(desc)));
    }
    l(format!("CATEGORIES:{}", ics_escape(category)));
    if let Some(r) = rrule {
        l(r);
    }
    l("END:VEVENT".into());
}

/// The whole VCALENDAR for plans (+ live work). `name_of` turns ids into
/// display names, `offset_of` gives the UTC offset for a plan's weekday
/// filter, `host` makes UIDs globally unique and stable per instance.
pub fn ics_calendar(plans: &[Plan], live: &[LiveWork], name_of: &dyn Fn(&str) -> String, offset_of: &dyn Fn(f64) -> i64, host: &str, now: f64) -> String {
    let mut out = String::new();
    for l in ["BEGIN:VCALENDAR", "VERSION:2.0", &format!("PRODID:{ICS_PRODID}"), "CALSCALE:GREGORIAN", "METHOD:PUBLISH", "X-WR-CALNAME:Zorganic · AI work", "X-PUBLISHED-TTL:PT15M", "REFRESH-INTERVAL;VALUE=DURATION:PT15M"] {
        out.push_str(&ics_fold(l));
    }
    for p in plans {
        let mut desc = vec![format!("kind: {}", p.kind)];
        if !p.with.is_empty() {
            desc.push(format!("with: {}", name_of(&p.with)));
        }
        if !p.project.is_empty() {
            desc.push(format!("project: {}", name_of(&p.project)));
        }
        if !p.folders.is_empty() {
            desc.push(format!("folders: {}", p.folders.join(", ")));
        }
        if !p.why.is_empty() {
            desc.push(format!("why: {}", p.why));
        }
        desc.push(format!("planned by {}", name_of(&p.by)));
        let shift = p.repeat.as_ref().map_or(0, |_| {
            let off = offset_of(p.start);
            (p.start as i64).div_euclid(86_400) - (p.start as i64 + off).div_euclid(86_400)
        });
        let summary = format!("🤖 {} · {}", name_of(&p.agent), p.title);
        ics_event(&mut out, &format!("plan-{}@{host}", p.id), p.created.max(1.0), p.start, p.start + p.minutes * 60.0, &summary, &desc.join("\n"), p.repeat.as_ref().map(|r| ics_rrule(r, shift)), &p.kind);
    }
    for w in live {
        ics_event(&mut out, &format!("{}@{host}", w.uid), now, w.start, w.end, &format!("🤖 {} · {}", name_of(&w.agent), w.title), &w.description, None, "running");
    }
    out.push_str(&ics_fold("END:VCALENDAR"));
    out
}

/// Feed secrets are 64 lowercase hex chars (256 bit).
pub fn feed_secret_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
            Plan { id: 1, agent: "agent:artist".into(), title: "storyboard".into(), project: String::new(), start: 6000.0, minutes: 30.0, why: "film".into(), by: "user:max".into(), created: 1.0, deleted: false, folders: vec![], kind: "work".into(), with: String::new(), repeat: None }.to_json(),
            Plan { id: 2, agent: "agent:ai".into(), title: "x".into(), project: String::new(), start: 6000.0, minutes: 5.0, why: String::new(), by: "u".into(), created: 1.0, deleted: false, folders: vec![], kind: "work".into(), with: String::new(), repeat: None }.to_json(),
            Plan { id: 2, agent: "agent:ai".into(), title: "x".into(), project: String::new(), start: 6000.0, minutes: 5.0, why: String::new(), by: "u".into(), created: 1.0, deleted: true, folders: vec![], kind: "work".into(), with: String::new(), repeat: None }.to_json(),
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
        let mut p = Plan { id: 1, agent: "a".into(), title: "t".into(), project: String::new(), start: 100.0, minutes: 30.0, why: String::new(), by: "u".into(), created: 0.0, deleted: false, folders: vec![], kind: "work".into(), with: String::new(), repeat: None };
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

    fn plan_at(start: f64, minutes: f64, repeat: Option<Repeat>) -> Plan {
        Plan { id: 9, agent: "agent:a".into(), title: "T".into(), project: "project:p".into(), start, minutes, why: String::new(), by: "user:u".into(), created: start, deleted: false, folders: vec![], kind: "work".into(), with: String::new(), repeat }
    }
    fn rep(every_min: f64) -> Repeat {
        Repeat { every_min, until: None, count: None, days: None }
    }
    // 2026-12-14 00:00:00 UTC is a Monday.
    const MON: f64 = 1_797_206_400.0;

    #[test]
    fn weekday_maths() {
        assert_eq!(weekday(0.0, 0), 3, "1970-01-01 was a Thursday");
        assert_eq!(weekday(MON, 0), 0);
        assert_eq!(weekday(MON - 1.0, 0), 6, "Sunday 23:59:59 UTC");
        assert_eq!(weekday(MON - 1800.0, 3600), 0, "already Monday in CET");
    }

    #[test]
    fn expand_one_off_and_daily() {
        let p = plan_at(MON + 9.0 * 3600.0, 60.0, None);
        assert_eq!(expand(&p, MON, MON + 86400.0).len(), 1);
        assert!(!expand(&p, MON, MON + 86400.0)[0].recurring);
        assert!(expand(&p, MON + 86400.0, MON + 2.0 * 86400.0).is_empty());
        let d = plan_at(MON + 9.0 * 3600.0, 60.0, Some(rep(1440.0)));
        let o = expand(&d, MON, MON + 7.0 * 86400.0);
        assert_eq!(o.len(), 7);
        assert!(o.iter().all(|x| x.recurring && x.end - x.start == 3600.0));
        assert_eq!(o[6].start - o[0].start, 6.0 * 86400.0, "DST-agnostic: exactly 24 h apart");
        // window far in the future skips ahead without counting
        let far = expand(&d, MON + 200.0 * 86400.0, MON + 201.0 * 86400.0);
        assert_eq!(far.len(), 1);
        assert_eq!(far[0].start, MON + 200.0 * 86400.0 + 9.0 * 3600.0);
    }

    #[test]
    fn expand_every_90_minutes_and_overlap_at_edge() {
        let p = plan_at(MON, 30.0, Some(rep(90.0)));
        let o = expand(&p, MON, MON + 6.0 * 3600.0);
        assert_eq!(o.iter().map(|x| (x.start - MON) / 60.0).collect::<Vec<_>>(), vec![0.0, 90.0, 180.0, 270.0, 360.0]);
        // a block that started before `from` but is still running is included
        let o = expand(&p, MON + 100.0 * 60.0, MON + 110.0 * 60.0);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].start, MON + 90.0 * 60.0);
    }

    #[test]
    fn expand_weekdays_only_and_limits() {
        let mut r = rep(1440.0);
        r.days = Some(vec![0, 1, 2, 3, 4]);
        let p = plan_at(MON + 8.0 * 3600.0, 60.0, Some(r.clone()));
        let o = expand(&p, MON, MON + 14.0 * 86400.0);
        assert_eq!(o.len(), 10, "two work weeks");
        assert!(o.iter().all(|x| weekday(x.start, 0) < 5));
        r.count = Some(3);
        let o = expand(&plan_at(MON + 8.0 * 3600.0, 60.0, Some(r.clone())), MON, MON + 14.0 * 86400.0);
        assert_eq!(o.len(), 3);
        // count applies from the start even if the window begins later
        let o = expand(&plan_at(MON + 8.0 * 3600.0, 60.0, Some(r.clone())), MON + 2.5 * 86400.0, MON + 14.0 * 86400.0);
        assert!(o.is_empty(), "Mon, Tue, Wed used up the count");
        r.count = None;
        r.until = Some(MON + 3.0 * 86400.0 + 8.0 * 3600.0);
        let o = expand(&plan_at(MON + 8.0 * 3600.0, 60.0, Some(r)), MON, MON + 14.0 * 86400.0);
        assert_eq!(o.len(), 4, "until is inclusive (Mon..Thu)");
        // cap
        let p = plan_at(MON, 15.0, Some(rep(15.0)));
        assert_eq!(expand_tz(&p, MON, MON + 60.0 * 86400.0, 0, 50).len(), 50);
        assert_eq!(occurrences(&[p.clone(), p], MON, MON + 60.0 * 86400.0, &|_| 0, 70).len(), 70);
    }

    #[test]
    fn plan_kinds_and_repeat_validate_and_round_trip() {
        let mut p = plan_at(100.0, 30.0, Some(Repeat { every_min: 90.0, until: None, count: Some(4), days: Some(vec![0, 6]) }));
        assert!(p.validate(100.0).is_ok());
        let back = Plan::from_json(&p.to_json()).unwrap();
        assert_eq!(back, p, "round-trip");
        p.repeat.as_mut().unwrap().every_min = 10.0;
        assert!(p.validate(100.0).is_err(), "below 15 min");
        p.repeat.as_mut().unwrap().every_min = 15.0;
        p.repeat.as_mut().unwrap().days = Some(vec![7]);
        assert!(p.validate(100.0).is_err());
        p.repeat = None;
        p.kind = "nap".into();
        assert!(p.validate(100.0).is_err());
        p.kind = "exchange".into();
        assert!(p.validate(100.0).is_err(), "needs with");
        p.with = "agent:b".into();
        assert!(p.validate(100.0).is_ok());
        p.kind = "break".into();
        assert!(p.validate(100.0).is_err(), "with only for exchange");
        // old log lines (no kind/with/repeat) still load
        let old = crate::json::parse(r#"{"id": 3, "agent": "agent:a", "title": "x", "start": 5, "minutes": 5}"#).unwrap();
        let o = Plan::from_json(&old).unwrap();
        assert_eq!((o.kind.as_str(), o.with.as_str(), o.repeat.is_none()), ("work", "", true));
    }

    #[test]
    fn ics_escaping_folding_and_dates() {
        assert_eq!(ics_escape("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        assert_eq!(ics_utc(0.0), "19700101T000000Z");
        assert_eq!(ics_utc(MON + 3661.0), "20261214T010101Z");
        assert_eq!(ics_utc(951_782_400.0), "20000229T000000Z", "leap day");
        let long = format!("SUMMARY:{}", "🤖é".repeat(40));
        let folded = ics_fold(&long);
        for l in folded.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(l.len() <= 75, "line of {} octets", l.len());
        }
        assert_eq!(folded.replace("\r\n ", "").trim_end(), long, "unfolds back");
    }

    #[test]
    fn ics_calendar_rrules_and_uids() {
        let mut r = rep(1440.0);
        r.days = Some(vec![0, 4]);
        r.count = Some(10);
        assert_eq!(ics_rrule(&r, 0), "RRULE:FREQ=DAILY;INTERVAL=1;BYDAY=MO,FR;COUNT=10");
        assert_eq!(ics_rrule(&r, -1), "RRULE:FREQ=DAILY;INTERVAL=1;BYDAY=TH,SU;COUNT=10", "local Monday 00:30 CET is Sunday in UTC");
        let mut h = rep(120.0);
        h.until = Some(MON);
        assert_eq!(ics_rrule(&h, 0), "RRULE:FREQ=HOURLY;INTERVAL=2;UNTIL=20261214T000000Z");
        assert_eq!(ics_rrule(&rep(90.0), 0), "RRULE:FREQ=MINUTELY;INTERVAL=90");
        let mut p = plan_at(MON, 30.0, Some(rep(1440.0)));
        p.title = "review, then; ship".into();
        p.folders = vec!["src".into()];
        let live = LiveWork { uid: "run-4".into(), agent: "agent:b".into(), title: "Tests".into(), start: MON, end: MON + 60.0, description: "swarm run #4".into() };
        let ics = ics_calendar(&[p], &[live], &|x| x.trim_start_matches("agent:").to_string(), &|_| 3600, "zorganic.local", MON);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.contains("UID:plan-9@zorganic.local\r\n"));
        assert!(ics.contains("SUMMARY:🤖 a · review\\, then\\; ship\r\n"));
        assert!(ics.contains("DESCRIPTION:kind: work\\nproject: project:p\\nfolders: src\\nplanned by user:u\r\n"));
        assert!(ics.contains("RRULE:FREQ=DAILY;INTERVAL=1\r\n"));
        assert!(ics.contains("UID:run-4@zorganic.local\r\n"));
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 2);
        assert!(ics.split("\r\n").all(|l| l.len() <= 75));
        assert!(!ics.replace("\r\n", "").contains('\n'), "bare LF never appears");
    }

    #[test]
    fn feed_secret_shape() {
        assert!(feed_secret_ok(&"a1".repeat(32)));
        assert!(!feed_secret_ok("abc"));
        assert!(!feed_secret_ok(&"A1".repeat(32)));
    }
}
