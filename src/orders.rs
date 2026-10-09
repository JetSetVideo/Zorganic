//! Orders: instructions the user gives an agent, with a frequency and a
//! period, driven by the local clock.
//!
//! * Frequency — `Recur::Once` (a moment), `Every` (N seconds), `Daily`
//!   (a local wall-clock time on a set of weekdays).
//! * Period — `start ..= end` window, optionally only while the agent is on
//!   duty according to its calendar.
//! * Effect when due — post to the team channel, launch the agent in
//!   Terminal with the order, or ask the AI as that agent; optionally start
//!   a time-boxed timer. Rights are checked at fire time, not at creation.
//!
//! Plain language is understood: "every 15 min during work hours for 2
//! weeks", "weekdays at 9:30 timebox 25 min", "tous les jours à 18h".

use crate::clock::{self, DAYS};
use std::fmt::{self, Write as _};

pub const ALL_DAYS: u8 = 0x7F;
pub const WEEKDAYS: u8 = 0x1F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recur {
    Once { at: u64 },
    Every { secs: u32 },
    /// `minute` of the local day; `days` bit 0 = Monday.
    Daily { minute: u16, days: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderAction {
    Message,
    Launch,
    AskAi,
}

impl OrderAction {
    pub const ALL: [OrderAction; 3] = [OrderAction::Message, OrderAction::Launch, OrderAction::AskAi];

    pub fn name(self) -> &'static str {
        match self {
            OrderAction::Message => "post to channel",
            OrderAction::Launch => "launch agent",
            OrderAction::AskAi => "ask AI as agent",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            OrderAction::Message => "message",
            OrderAction::Launch => "launch",
            OrderAction::AskAi => "ask",
        }
    }

    pub fn parse(s: &str) -> OrderAction {
        OrderAction::ALL.into_iter().find(|a| a.id() == s).unwrap_or(OrderAction::Message)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub id: u32,
    pub agent: u32,
    pub text: String,
    pub recur: Recur,
    pub start: u64,
    pub end: Option<u64>,
    pub on_duty_only: bool,
    pub action: OrderAction,
    /// Seconds of a countdown timer started on the agent when it fires (0 = none).
    pub timebox: u32,
    /// Last fire time (0 = never).
    pub last: u64,
    pub fires: u32,
    pub paused: bool,
}

/// Local midnight of the day containing `t`.
pub fn midnight(t: u64) -> u64 {
    let l = clock::local(t);
    t - (l.hour as u64 * 3600 + l.min as u64 * 60 + l.sec as u64)
}

/// Next fire strictly after `last`, honouring period and duty hours.
/// `on_duty(t)` answers whether the agent works at instant `t`.
pub fn next_after(o: &Order, last: u64, on_duty: &dyn Fn(u64) -> bool) -> Option<u64> {
    let floor = last.max(o.start.saturating_sub(1));
    let t = match o.recur {
        Recur::Once { at } => (o.fires == 0 && at > floor.min(at.saturating_sub(1))).then_some(at)?,
        Recur::Every { secs } => {
            let secs = secs.max(60) as u64;
            let base = if last == 0 { o.start } else { last };
            let mut t = base + secs;
            let mut guard = 0;
            while o.on_duty_only && !on_duty(t) {
                t += secs;
                guard += 1;
                if guard > 24 * 14 * 60 {
                    return None;
                }
            }
            t
        }
        Recur::Daily { minute, days } => {
            if days & ALL_DAYS == 0 {
                return None;
            }
            let mut found = None;
            // Re-derive midnight per day so DST shifts land on the wall clock.
            let mut day = midnight(floor.max(o.start));
            for _ in 0..16 {
                let t = day + minute as u64 * 60;
                let wd = clock::local(t).wday;
                if t > floor && days & (1 << wd) != 0 && (!o.on_duty_only || on_duty(t)) {
                    found = Some(t);
                    break;
                }
                day = midnight(day + 86_400 + 4 * 3600);
            }
            found?
        }
    };
    match o.end {
        Some(e) if t > e => None,
        _ => Some(t),
    }
}

/// The next due instant for a live order (None if finished or paused).
pub fn next_fire(o: &Order, on_duty: &dyn Fn(u64) -> bool) -> Option<u64> {
    if o.paused {
        return None;
    }
    next_after(o, o.last, on_duty)
}

/// Fire instants in `[from, to)` written into `out` (for rings and grids).
pub fn fires_between(o: &Order, from: u64, to: u64, on_duty: &dyn Fn(u64) -> bool, out: &mut [u64]) -> usize {
    if o.paused {
        return 0;
    }
    let mut n = 0;
    let mut last = from.saturating_sub(1).max(o.last);
    if let Recur::Every { secs } = o.recur {
        // Align the walk with the order's own phase.
        let secs = secs.max(60) as u64;
        let base = if o.last == 0 { o.start } else { o.last };
        if from > base {
            last = base + (from - base) / secs * secs;
            if last + secs < from {
                last += secs;
            }
        } else {
            last = 0;
        }
    }
    while n < out.len() {
        let Some(t) = next_after(o, last, on_duty) else { break };
        if t >= to {
            break;
        }
        if t >= from {
            out[n] = t;
            n += 1;
        }
        if t <= last {
            break;
        }
        last = t;
    }
    n
}

pub struct Describe<'a>(pub &'a Order);

impl fmt::Display for Describe<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let o = self.0;
        match o.recur {
            Recur::Once { at } => {
                let l = clock::local(at);
                write!(f, "once {} {:02}:{:02}", DAYS[l.wday as usize], l.hour, l.min)?;
            }
            Recur::Every { secs } if secs % 3600 == 0 => write!(f, "every {}h", secs / 3600)?,
            Recur::Every { secs } => write!(f, "every {}m", secs / 60)?,
            Recur::Daily { minute, days } => {
                match days {
                    ALL_DAYS => f.write_str("daily")?,
                    WEEKDAYS => f.write_str("weekdays")?,
                    0x60 => f.write_str("weekends")?,
                    _ => {
                        let mut first = true;
                        for (i, d) in DAYS.iter().enumerate() {
                            if days & (1 << i) != 0 {
                                if !first {
                                    f.write_char(' ')?;
                                }
                                f.write_str(d)?;
                                first = false;
                            }
                        }
                    }
                }
                write!(f, " {:02}:{:02}", minute / 60, minute % 60)?;
            }
        }
        if o.on_duty_only {
            f.write_str(" · on duty")?;
        }
        if let Some(e) = o.end {
            let l = clock::local(e);
            write!(f, " · until {} {}", DAYS[l.wday as usize], l.day)?;
        }
        if o.timebox > 0 {
            write!(f, " · {}m box", o.timebox / 60)?;
        }
        Ok(())
    }
}

/// Schedule extracted from plain language. Unset fields keep the composer's
/// chip choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub recur: Option<Recur>,
    pub end: Option<u64>,
    pub on_duty_only: bool,
    pub timebox: u32,
    pub action: Option<OrderAction>,
}

fn parse_clock(w: &str, next: &str) -> Option<u16> {
    let w = w.trim_end_matches([',', '.', ';']);
    let (mut h, mut m, mut pm, mut am) = (None, 0u16, false, false);
    let core = if let Some(x) = w.strip_suffix("pm") {
        pm = true;
        x
    } else if let Some(x) = w.strip_suffix("am") {
        am = true;
        x
    } else {
        w
    };
    for sep in [':', 'h', '.'] {
        if let Some((a, b)) = core.split_once(sep) {
            h = a.parse::<u16>().ok();
            m = if b.is_empty() { 0 } else { b.parse::<u16>().ok()? };
            break;
        }
    }
    if h.is_none() {
        h = core.parse::<u16>().ok();
    }
    let mut h = h?;
    match next {
        "pm" => pm = true,
        "am" => am = true,
        _ => {}
    }
    if pm && h < 12 {
        h += 12;
    }
    if am && h == 12 {
        h = 0;
    }
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn day_bit(w: &str) -> Option<u8> {
    let w = w.trim_end_matches([',', 's', '.']);
    let names: [&[&str]; 7] = [
        &["mon", "monday", "lundi", "lun"],
        &["tue", "tuesday", "mardi", "mar"],
        &["wed", "wednesday", "mercredi", "mer"],
        &["thu", "thursday", "jeudi", "jeu"],
        &["fri", "friday", "vendredi", "ven"],
        &["sat", "saturday", "samedi", "sam"],
        &["sun", "sunday", "dimanche", "dim"],
    ];
    names.iter().position(|n| n.contains(&w)).map(|i| 1u8 << i)
}

fn unit_secs(w: &str) -> Option<u64> {
    let w = w.trim_end_matches([',', '.']);
    Some(match w {
        "s" | "sec" | "secs" | "second" | "seconds" | "seconde" | "secondes" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" | "heure" | "heures" => 3600,
        "d" | "day" | "days" | "jour" | "jours" => 86_400,
        "w" | "week" | "weeks" | "semaine" | "semaines" => 7 * 86_400,
        _ => return None,
    })
}

/// "15min" → (15, "min").
fn split_num(w: &str) -> Option<(u64, &str)> {
    let i = w.find(|c: char| !c.is_ascii_digit()).unwrap_or(w.len());
    if i == 0 {
        return None;
    }
    Some((w[..i].parse().ok()?, &w[i..]))
}

pub fn parse(text: &str, now: u64) -> Parsed {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let mut p = Parsed::default();
    let mut days: u8 = 0;
    let mut minute: Option<u16> = None;
    let mut daily = false;
    let at = |i: usize| words.get(i).copied().unwrap_or("");
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        // Numbers followed by a unit ("15 min", "15min").
        let num_unit = |j: usize| -> Option<(u64, u64, usize)> {
            let (n, rest) = split_num(at(j))?;
            if rest.is_empty() { unit_secs(at(j + 1)).map(|u| (n, u, 2)) } else { unit_secs(rest).map(|u| (n, u, 1)) }
        };
        match w {
            "every" | "chaque" | "toutes" | "tous" => {
                let j = if matches!(at(i + 1), "les" | "the") { i + 2 } else { i + 1 };
                if let Some((n, u, used)) = num_unit(j) {
                    p.recur = Some(Recur::Every { secs: (n * u).clamp(60, 30 * 86_400) as u32 });
                    i = j + used;
                    continue;
                }
                match at(j).trim_end_matches(',') {
                    "hour" | "heure" => p.recur = Some(Recur::Every { secs: 3600 }),
                    "minute" => p.recur = Some(Recur::Every { secs: 60 }),
                    "day" | "jours" | "jour" | "morning" | "matin" => daily = true,
                    "weekday" | "weekdays" => {
                        daily = true;
                        days = WEEKDAYS;
                    }
                    d => {
                        if let Some(b) = day_bit(d) {
                            daily = true;
                            days |= b;
                        }
                    }
                }
            }
            "hourly" => p.recur = Some(Recur::Every { secs: 3600 }),
            "daily" | "quotidien" => daily = true,
            "weekdays" | "semaine" if at(i.saturating_sub(1)) != "for" => {
                daily = true;
                days = WEEKDAYS;
            }
            "weekends" | "weekend" | "week-end" => {
                daily = true;
                days = 0x60;
            }
            "at" | "à" | "a" => {
                if let Some(m) = parse_clock(at(i + 1), at(i + 2)) {
                    minute = Some(m);
                    i += 2;
                    continue;
                }
            }
            "in" | "dans" => {
                if let Some((n, u, used)) = num_unit(i + 1) {
                    p.recur = Some(Recur::Once { at: now + n * u });
                    i += 1 + used;
                    continue;
                }
            }
            "for" | "pendant" | "durant" => {
                if let Some((n, u, used)) = num_unit(i + 1) {
                    // "for 25 min" after a frequency = time-box; "for 2 weeks" = period.
                    if u < 86_400 && n * u <= 4 * 3600 {
                        p.timebox = (n * u) as u32;
                    } else {
                        p.end = Some(now + n * u);
                    }
                    i += 1 + used;
                    continue;
                }
            }
            "timebox" | "focus" => {
                if let Some((n, u, used)) = num_unit(i + 1) {
                    p.timebox = (n * u).min(8 * 3600) as u32;
                    i += 1 + used;
                    continue;
                }
            }
            "until" | "jusqu'à" | "jusqu'au" | "till" => {
                if let Some(b) = day_bit(at(i + 1)) {
                    // End of that weekday (the next occurrence, today included).
                    let today = clock::local(now).wday;
                    let target = b.trailing_zeros() as u8;
                    let ahead = (target + 7 - today) % 7;
                    p.end = Some(midnight(now) + (ahead as u64 + 1) * 86_400 - 1);
                    i += 2;
                    continue;
                }
                if matches!(at(i + 1), "tomorrow" | "demain") {
                    p.end = Some(midnight(now) + 2 * 86_400 - 1);
                }
            }
            "tomorrow" | "demain" => {
                if p.recur.is_none() {
                    let m = minute.unwrap_or(9 * 60);
                    p.recur = Some(Recur::Once { at: midnight(midnight(now) + 86_400 + 4 * 3600) + m as u64 * 60 });
                }
            }
            "launch" | "run" | "start" | "lance" | "lancer" => p.action = Some(OrderAction::Launch),
            "ask" | "ai" | "demande" => p.action = Some(OrderAction::AskAi),
            _ => {
                if matches!(w, "work" | "office" | "duty" | "travail" | "bureau") && matches!(at(i + 1), "hours" | "hours," | "heures") || w == "on-duty" {
                    p.on_duty_only = true;
                }
                if w == "duty" && at(i.saturating_sub(1)) == "on" {
                    p.on_duty_only = true;
                }
                if let Some(b) = day_bit(w) {
                    if matches!(at(i.saturating_sub(1)), "on" | "le" | "every" | "chaque" | "," | "and" | "et") || days != 0 {
                        days |= b;
                        daily = true;
                    }
                }
                // French "18h" / "9h30" without "à".
                if minute.is_none() && w.contains('h') && w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    minute = parse_clock(w, "");
                }
            }
        }
        i += 1;
    }
    if daily || (days != 0) {
        p.recur = Some(Recur::Daily { minute: minute.unwrap_or(9 * 60), days: if days == 0 { ALL_DAYS } else { days } });
    } else if p.recur.is_none() {
        if let Some(m) = minute {
            // "at 14:30" alone → the next 14:30.
            let mut t = midnight(now) + m as u64 * 60;
            if t <= now {
                t = midnight(t + 86_400 + 4 * 3600) + m as u64 * 60;
            }
            p.recur = Some(Recur::Once { at: t });
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_791_547_200; // Fri 2026-10-09 12:00 UTC

    fn order(recur: Recur) -> Order {
        Order {
            id: 1,
            agent: 1,
            text: "t".into(),
            recur,
            start: NOW,
            end: None,
            on_duty_only: false,
            action: OrderAction::Message,
            timebox: 0,
            last: 0,
            fires: 0,
            paused: false,
        }
    }

    fn always(_: u64) -> bool {
        true
    }

    #[test]
    fn every_fires_on_its_period_and_respects_end() {
        let mut o = order(Recur::Every { secs: 900 });
        assert_eq!(next_fire(&o, &always), Some(NOW + 900));
        o.last = NOW + 900;
        assert_eq!(next_fire(&o, &always), Some(NOW + 1800));
        o.end = Some(NOW + 1000);
        assert_eq!(next_fire(&o, &always), None);
        let mut buf = [0u64; 16];
        let o2 = order(Recur::Every { secs: 3600 });
        let n = fires_between(&o2, NOW, NOW + 4 * 3600, &always, &mut buf);
        assert_eq!(&buf[..n], &[NOW + 3600, NOW + 7200, NOW + 10800]);
    }

    #[test]
    fn duty_only_skips_off_hours() {
        let mut o = order(Recur::Every { secs: 3600 });
        o.on_duty_only = true;
        // Pretend the agent only works in the 3rd hour from now.
        let duty = |t: u64| t >= NOW + 3 * 3600 && t < NOW + 4 * 3600;
        assert_eq!(next_fire(&o, &duty), Some(NOW + 3 * 3600));
    }

    #[test]
    fn daily_lands_on_local_wall_clock_and_weekdays() {
        let o = order(Recur::Daily { minute: 9 * 60 + 30, days: WEEKDAYS });
        let t = next_fire(&o, &always).unwrap();
        let l = clock::local(t);
        assert_eq!((l.hour, l.min), (9, 30));
        assert!(l.wday < 5, "weekdays only");
        assert!(t > NOW && t - NOW < 4 * 86_400);
        let weekend = order(Recur::Daily { minute: 600, days: 0x60 });
        assert!(clock::local(next_fire(&weekend, &always).unwrap()).wday >= 5);
    }

    #[test]
    fn once_fires_once() {
        let mut o = order(Recur::Once { at: NOW + 60 });
        assert_eq!(next_fire(&o, &always), Some(NOW + 60));
        o.fires = 1;
        o.last = NOW + 60;
        assert_eq!(next_fire(&o, &always), None);
        o.fires = 0;
        o.paused = true;
        assert_eq!(next_fire(&o, &always), None, "paused orders never fire");
    }

    #[test]
    fn plain_language() {
        let p = parse("Index the docs every 15 min during work hours for 2 weeks", NOW);
        assert_eq!(p.recur, Some(Recur::Every { secs: 900 }));
        assert!(p.on_duty_only);
        assert_eq!(p.end, Some(NOW + 14 * 86_400));
        let p = parse("weekdays at 9:30 timebox 25 min, launch", NOW);
        assert_eq!(p.recur, Some(Recur::Daily { minute: 570, days: WEEKDAYS }));
        assert_eq!(p.timebox, 1500);
        assert_eq!(p.action, Some(OrderAction::Launch));
        let p = parse("review PRs every monday and thursday at 5pm", NOW);
        assert_eq!(p.recur, Some(Recur::Daily { minute: 17 * 60, days: 0b1001 }));
        let p = parse("ping me in 30 min", NOW);
        assert_eq!(p.recur, Some(Recur::Once { at: NOW + 1800 }));
        let p = parse("sauvegarde tous les jours à 18h", NOW);
        assert_eq!(p.recur, Some(Recur::Daily { minute: 18 * 60, days: ALL_DAYS }));
        let p = parse("toutes les 2 heures jusqu'à vendredi", NOW);
        assert_eq!(p.recur, Some(Recur::Every { secs: 7200 }));
        assert!(p.end.is_some());
        assert_eq!(parse("just a note", NOW), Parsed::default());
    }

    #[test]
    fn describe_is_compact() {
        let mut o = order(Recur::Daily { minute: 570, days: WEEKDAYS });
        o.on_duty_only = true;
        o.timebox = 1500;
        let s = crate::stackstr::fmt::<96>(format_args!("{}", Describe(&o)));
        assert_eq!(s.as_str(), "weekdays 09:30 · on duty · 25m box");
        let o = order(Recur::Every { secs: 7200 });
        assert_eq!(crate::stackstr::fmt::<32>(format_args!("{}", Describe(&o))).as_str(), "every 2h");
    }
}
