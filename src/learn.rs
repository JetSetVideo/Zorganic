//! Learning from the owner — explicit and countable, no hidden model.
//!
//! Three inputs: what the owner SENDS (events whose `from` is a user:
//! visual prompts, messages, assignments), what the owner SAYS about the
//! agents' work (feedback: 👍 / 👎 / a correction / a standing rule), and
//! where the owner GOES (telemetry reach paths). Out comes a profile the UI
//! uses as defaults (who to send a visual prompt to, which views to put
//! first) and the rules every new prompt carries ("Learned from the owner").

use crate::json::Json;
use crate::mesh::Event;
use std::collections::HashMap;

pub const VERDICTS: [&str; 4] = ["up", "down", "correct", "rule"];

#[derive(Clone, Debug, PartialEq)]
pub struct Feedback {
    pub t: f64,
    pub by: String,
    /// Agent the feedback is about (may be empty for a general rule).
    pub agent: String,
    /// Event the feedback refers to (0 = none).
    pub seq: u64,
    pub verdict: String,
    pub note: String,
}

impl Feedback {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("t", Json::Num(self.t)),
            ("by", Json::str(&self.by)),
            ("agent", Json::str(&self.agent)),
            ("seq", Json::Num(self.seq as f64)),
            ("verdict", Json::str(&self.verdict)),
            ("note", Json::str(&self.note)),
        ])
    }

    pub fn from_json(j: &Json) -> Option<Feedback> {
        let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        Some(Feedback {
            t: j.get("t").and_then(Json::as_f64).unwrap_or(0.0),
            by: s("by"),
            agent: s("agent"),
            seq: j.get("seq").and_then(Json::as_f64).unwrap_or(0.0) as u64,
            verdict: j.get("verdict")?.as_str()?.to_string(),
            note: s("note"),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if !VERDICTS.contains(&self.verdict.as_str()) {
            return Err(format!("verdict must be one of {}", VERDICTS.join(", ")));
        }
        if matches!(self.verdict.as_str(), "correct" | "rule") && self.note.trim().is_empty() {
            return Err("a correction or rule needs a note".into());
        }
        if self.note.chars().count() > 400 {
            return Err("note longer than 400 characters".into());
        }
        Ok(())
    }
}

const STOP: [&str; 40] = [
    "the", "and", "for", "with", "this", "that", "from", "into", "make", "more", "less", "have", "should", "would", "could", "when", "then", "than", "them", "they", "your", "what", "where", "which", "their", "there", "these", "those", "about", "after", "before", "over", "under", "just", "also", "only", "very", "some", "will", "been",
];

fn top<K: Clone + Ord>(m: HashMap<K, f64>, n: usize) -> Vec<(K, f64)> {
    let mut v: Vec<(K, f64)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Build the owner profile.
pub fn profile(user: &str, events: &[&Event], feedback: &[Feedback], reach: &[(String, f64)]) -> Json {
    let mine: Vec<&&Event> = events.iter().filter(|e| e.from == user).collect();
    let mut prompt_to: HashMap<String, f64> = HashMap::new();
    let mut words: HashMap<String, f64> = HashMap::new();
    for e in &mine {
        if e.how.starts_with("inspector") || e.how.starts_with("composer") {
            *prompt_to.entry(e.to.clone()).or_default() += 1.0;
            for w in e.what.split(|c: char| !c.is_alphanumeric()) {
                let w = w.to_lowercase();
                if w.chars().count() >= 4 && !STOP.contains(&w.as_str()) {
                    *words.entry(w).or_default() += 1.0;
                }
            }
        }
    }
    let mut score: HashMap<String, f64> = HashMap::new();
    for f in feedback.iter().filter(|f| !f.agent.is_empty()) {
        let d = match f.verdict.as_str() {
            "up" => 1.0,
            "down" => -1.0,
            "correct" => -0.5,
            _ => 0.0,
        };
        *score.entry(f.agent.clone()).or_default() += d;
    }
    let rules: Vec<Json> = feedback.iter().rev().filter(|f| f.verdict == "rule").take(20).map(|f| Json::obj(vec![("agent", Json::str(&f.agent)), ("note", Json::str(&f.note)), ("t", Json::Num(f.t))])).collect();
    let corrections: Vec<Json> = feedback.iter().rev().filter(|f| f.verdict == "correct").take(20).map(Feedback::to_json).collect();
    let recips = top(prompt_to, 5);
    let pair = |v: Vec<(String, f64)>| Json::Arr(v.into_iter().map(|(k, n)| Json::Arr(vec![Json::Str(k), Json::Num(n)])).collect());
    let views = reach.iter().filter(|(p, _)| !p.contains('/')).cloned().collect::<Vec<_>>();
    Json::obj(vec![
        ("user", Json::str(user)),
        ("sent", Json::Num(mine.len() as f64)),
        ("default_recipient", recips.first().map_or(Json::Null, |(k, _)| Json::str(k))),
        ("recipients", pair(recips)),
        ("words", pair(top(words, 12))),
        ("agent_scores", pair(top(score, 30))),
        ("views", pair(top(views.into_iter().collect(), 9))),
        ("rules", Json::Arr(rules)),
        ("corrections", Json::Arr(corrections)),
        ("feedback_count", Json::Num(feedback.len() as f64)),
    ])
}

/// The "Learned from the owner" block added to every new prompt.
pub fn prompt_block(feedback: &[Feedback], to: &str) -> String {
    let rules: Vec<&Feedback> = feedback.iter().rev().filter(|f| f.verdict == "rule" && (f.agent.is_empty() || f.agent == to)).take(10).collect();
    let fixes: Vec<&Feedback> = feedback.iter().rev().filter(|f| f.verdict == "correct" && f.agent == to).take(5).collect();
    if rules.is_empty() && fixes.is_empty() {
        return String::new();
    }
    let mut s = String::from("## Learned from the owner\n\n");
    for r in rules {
        s.push_str(&format!("- RULE{}: {}\n", if r.agent.is_empty() { String::new() } else { format!(" (for {})", r.agent) }, r.note));
    }
    for c in fixes {
        s.push_str(&format!("- earlier correction: {}\n", c.note));
    }
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(from: &str, to: &str, what: &str, how: &str) -> Event {
        Event::sys(from, to, "x", what, how, "", "info")
    }

    fn fb(agent: &str, verdict: &str, note: &str) -> Feedback {
        Feedback { t: 1.0, by: "user:max".into(), agent: agent.into(), seq: 0, verdict: verdict.into(), note: note.into() }
    }

    #[test]
    fn learns_recipient_words_scores_and_rules() {
        let evs = [
            ev("user:max", "agent:programmer", "make the title bigger", "inspector: 1 element(s)"),
            ev("user:max", "agent:programmer", "title colour amber", "inspector: 2 element(s)"),
            ev("user:max", "agent:uiux", "spacing of the menu", "inspector: 1 element(s)"),
            ev("agent:logician", "user:max", "tests passed", "x"),
        ];
        let refs: Vec<&Event> = evs.iter().collect();
        let fbs = [fb("agent:logician", "up", ""), fb("agent:logician", "up", ""), fb("agent:security", "down", ""), fb("", "rule", "never touch the save format")];
        let p = profile("user:max", &refs, &fbs, &[("studio".into(), 5.0), ("swarm/details".into(), 9.0), ("control".into(), 7.0)]);
        assert_eq!(p.get("default_recipient").and_then(Json::as_str), Some("agent:programmer"));
        assert_eq!(p.get("sent").and_then(Json::as_f64), Some(3.0));
        let Json::Arr(w) = p.get("words").unwrap() else { panic!() };
        assert_eq!(w[0], Json::Arr(vec![Json::str("title"), Json::Num(2.0)]));
        let Json::Arr(s) = p.get("agent_scores").unwrap() else { panic!() };
        assert_eq!(s[0], Json::Arr(vec![Json::str("agent:logician"), Json::Num(2.0)]));
        let Json::Arr(v) = p.get("views").unwrap() else { panic!() };
        assert_eq!(v.len(), 2, "sub-paths are not views");
        assert_eq!(v[0], Json::Arr(vec![Json::str("control"), Json::Num(7.0)]));
        let Json::Arr(r) = p.get("rules").unwrap() else { panic!() };
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn prompt_block_carries_rules_for_the_recipient() {
        let fbs = [fb("", "rule", "keep palettes"), fb("agent:uiux", "rule", "3 clicks max"), fb("agent:programmer", "correct", "use Menu.ts not dist")];
        let b = prompt_block(&fbs, "agent:programmer");
        assert!(b.contains("keep palettes") && b.contains("use Menu.ts") && !b.contains("3 clicks"));
        assert!(prompt_block(&[], "x").is_empty());
    }

    #[test]
    fn feedback_validation() {
        assert!(fb("a", "up", "").validate().is_ok());
        assert!(fb("a", "meh", "").validate().is_err());
        assert!(fb("a", "rule", " ").validate().is_err());
        assert_eq!(Feedback::from_json(&fb("a", "down", "n").to_json()).unwrap().verdict, "down");
    }
}
