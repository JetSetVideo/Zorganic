//! Offline search language + set algebra over the index.
//!
//! Works with no network and no model. It reads both explicit filters and
//! plain language:
//!
//! ```text
//!   kind:video ext:mov size>100mb mod<7d -draft "exact phrase"
//!   uncompressed videos modified last week, show them as a grid
//! ```
//!
//! Set algebra (A∩B, A∪B, A−B, B−A, A△B, ¬A) runs on sorted id vectors
//! with linear merges.

use crate::fsindex::{Category, Node, ROOT, Tree};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutHint {
    Globe,
    Rings,
    Carousel,
    List,
    Grid,
    Sets,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub terms: Vec<String>,
    pub excludes: Vec<String>,
    pub cats: Vec<Category>,
    pub exts: Vec<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub mod_within: Option<u64>,
    pub mod_older: Option<u64>,
    pub dirs_only: bool,
    pub files_only: bool,
    pub layout: Option<LayoutHint>,
}

const DAY: u64 = 86_400;

const FILLER: [&str; 40] = [
    "find", "all", "the", "and", "me", "show", "list", "with", "modified", "changed", "edited", "of", "in", "group", "them", "into",
    "horizontal", "vertical", "a", "an", "that", "are", "were", "which", "from", "as", "my", "some", "any", "files", "file", "to", "on",
    "by", "for", "is", "view", "layout", "display", "please",
];

fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim().to_ascii_lowercase();
    let idx = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let (num, unit) = s.split_at(idx);
    let v: f64 = num.parse().ok()?;
    let mul = match unit.trim_end_matches('b') {
        "" => 1.0,
        "k" => 1024.0,
        "m" => 1024.0 * 1024.0,
        "g" => 1024.0 * 1024.0 * 1024.0,
        "t" => 1024f64.powi(4),
        _ => return None,
    };
    Some((v * mul) as u64)
}

fn parse_age(s: &str) -> Option<u64> {
    let s = s.trim().to_ascii_lowercase();
    let idx = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(idx);
    let v: u64 = num.parse().ok()?;
    let mul = match unit {
        "" | "d" => DAY,
        "h" => 3600,
        "w" => 7 * DAY,
        "m" | "mo" => 30 * DAY,
        "y" => 365 * DAY,
        _ => return None,
    };
    Some(v * mul)
}

impl Query {
    pub fn parse(src: &str) -> Query {
        let mut q = Query::default();
        let lower = src.to_lowercase();
        // Quoted phrases are kept verbatim as single terms.
        let mut rest = String::new();
        let mut parts = lower.split('"');
        while let Some(outside) = parts.next() {
            rest.push_str(outside);
            rest.push(' ');
            if let Some(phrase) = parts.next() {
                if !phrase.trim().is_empty() {
                    q.terms.push(phrase.trim().to_string());
                }
            }
        }
        let words: Vec<&str> = rest.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
        let mut i = 0;
        while i < words.len() {
            let w = words[i];
            let next = words.get(i + 1).copied().unwrap_or("");
            i += 1;
            if let Some(v) = w.strip_prefix("kind:").or_else(|| w.strip_prefix("type:")) {
                q.cats.extend(Category::parse(v));
            } else if let Some(v) = w.strip_prefix("ext:") {
                q.exts.extend(v.split('|').map(|e| e.trim_start_matches('.').to_string()));
            } else if let Some(v) = w.strip_prefix("size>") {
                q.min_size = parse_size(v);
            } else if let Some(v) = w.strip_prefix("size<") {
                q.max_size = parse_size(v);
            } else if let Some(v) = w.strip_prefix("mod<").or_else(|| w.strip_prefix("age<")) {
                q.mod_within = parse_age(v);
            } else if let Some(v) = w.strip_prefix("mod>").or_else(|| w.strip_prefix("age>")) {
                q.mod_older = parse_age(v);
            } else if let Some(v) = w.strip_prefix('-').filter(|v| !v.is_empty()) {
                q.excludes.push(v.to_string());
            } else {
                match w {
                    "video" | "videos" | "movie" | "movies" | "clips" | "footage" => q.cats.push(Category::Video),
                    "image" | "images" | "photo" | "photos" | "picture" | "pictures" => q.cats.push(Category::Image),
                    "audio" | "music" | "song" | "songs" | "sound" | "sounds" => q.cats.push(Category::Audio),
                    "code" | "source" | "sources" | "scripts" => q.cats.push(Category::Code),
                    "doc" | "docs" | "document" | "documents" | "notes" => q.cats.push(Category::Doc),
                    "pdf" | "pdfs" => q.cats.push(Category::Pdf),
                    "archive" | "archives" | "zips" => q.cats.push(Category::Archive),
                    "spreadsheet" | "spreadsheets" | "sheets" => q.cats.push(Category::Sheet),
                    "models" | "meshes" => q.cats.push(Category::Model3d),
                    "folder" | "folders" | "directories" | "dirs" => q.dirs_only = true,
                    "uncompressed" | "raw" => q.exts.extend(["mov", "avi", "y4m", "yuv", "dv", "mxf", "wav", "aif", "aiff", "tif", "tiff", "dng", "exr"].map(String::from)),
                    "large" | "big" | "huge" => q.min_size = Some(100 << 20),
                    "small" | "tiny" => q.max_size = Some(100 << 10),
                    "today" => q.mod_within = Some(DAY),
                    "yesterday" => q.mod_within = Some(2 * DAY),
                    "recent" | "recently" => q.mod_within = Some(7 * DAY),
                    "last" | "this" | "past" if matches!(next, "week" | "month" | "year" | "day") => {
                        q.mod_within = Some(match next {
                            "day" => DAY,
                            "week" => 7 * DAY,
                            "month" => 31 * DAY,
                            _ => 366 * DAY,
                        });
                        i += 1;
                    }
                    "old" | "stale" => q.mod_older = Some(365 * DAY),
                    "grid" | "grids" => q.layout = Some(LayoutHint::Grid),
                    "globe" | "sphere" => q.layout = Some(LayoutHint::Globe),
                    "rings" | "circles" | "radial" => q.layout = Some(LayoutHint::Rings),
                    "carousel" => q.layout = Some(LayoutHint::Carousel),
                    "list" => q.layout = Some(LayoutHint::List),
                    w if FILLER.contains(&w) => {}
                    w => q.terms.push(w.to_string()),
                }
            }
        }
        q.cats.dedup();
        q.exts.dedup();
        if !q.cats.is_empty() || !q.exts.is_empty() {
            q.files_only = !q.dirs_only;
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.excludes.is_empty()
            && self.cats.is_empty()
            && self.exts.is_empty()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.mod_within.is_none()
            && self.mod_older.is_none()
            && !self.dirs_only
    }

    /// Relevance score, or None if the node does not match.
    pub fn score(&self, n: &Node, now: u64) -> Option<u32> {
        if (self.dirs_only && !n.is_dir) || (self.files_only && n.is_dir) {
            return None;
        }
        if !self.cats.is_empty() && !self.cats.contains(&n.cat) {
            return None;
        }
        if !self.exts.is_empty() {
            let ext = n.name.rsplit_once('.').map(|(_, e)| e)?;
            if !self.exts.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                return None;
            }
        }
        if self.min_size.is_some_and(|m| n.size < m) || self.max_size.is_some_and(|m| n.size > m) {
            return None;
        }
        let age = now.saturating_sub(n.mtime);
        if self.mod_within.is_some_and(|w| age > w) || self.mod_older.is_some_and(|o| age < o) {
            return None;
        }
        let mut score = 1u32;
        if !self.terms.is_empty() || !self.excludes.is_empty() {
            let name = n.name.to_lowercase();
            for t in &self.terms {
                let pos = name.find(t.as_str())?;
                score += if name == *t {
                    1000
                } else if pos == 0 {
                    400
                } else if name.as_bytes().get(pos - 1).is_some_and(|b| !b.is_ascii_alphanumeric()) {
                    200
                } else {
                    100
                };
            }
            if self.excludes.iter().any(|x| name.contains(x.as_str())) {
                return None;
            }
        }
        // Shallower and more recently touched items edge ahead on ties.
        score += 50u32.saturating_sub(n.depth as u32 * 3);
        score += if age < 7 * DAY { 20 } else { 0 };
        Some(score)
    }
}

/// Scan the index (optionally within `scope`) for the best `limit` matches.
pub fn search(tree: &Tree, q: &Query, scope: u32, now: u64, limit: usize) -> Vec<u32> {
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, u32)> = Vec::new();
    for (i, n) in tree.nodes.iter().enumerate().skip(1) {
        if let Some(s) = q.score(n, now) {
            if scope == ROOT || tree.is_within(i as u32, scope) {
                hits.push((s, i as u32));
            }
        }
    }
    hits.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.truncate(limit);
    hits.into_iter().map(|(_, id)| id).collect()
}

// ───────────────────────── set algebra ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetOp {
    And,
    Or,
    AMinusB,
    BMinusA,
    Xor,
    NotA,
}

impl SetOp {
    pub const ALL: [SetOp; 6] = [SetOp::And, SetOp::Or, SetOp::AMinusB, SetOp::BMinusA, SetOp::Xor, SetOp::NotA];

    pub fn symbol(self) -> &'static str {
        match self {
            SetOp::And => "A ∩ B",
            SetOp::Or => "A ∪ B",
            SetOp::AMinusB => "A − B",
            SetOp::BMinusA => "B − A",
            SetOp::Xor => "A △ B",
            SetOp::NotA => "¬A",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            SetOp::And => "A and B",
            SetOp::Or => "A or B",
            SetOp::AMinusB => "A not B",
            SetOp::BMinusA => "B not A",
            SetOp::Xor => "A xor B",
            SetOp::NotA => "not A (in current folder)",
        }
    }

    pub fn parse(s: &str) -> Option<SetOp> {
        SetOp::ALL.into_iter().find(|o| format!("{o:?}").eq_ignore_ascii_case(s.trim()))
    }

    /// `universe` is only used by ¬A. All inputs must be sorted + deduped.
    pub fn apply(self, a: &[u32], b: &[u32], universe: &[u32]) -> Vec<u32> {
        match self {
            SetOp::And => merge(a, b, false, true, false),
            SetOp::Or => merge(a, b, true, true, true),
            SetOp::AMinusB => merge(a, b, true, false, false),
            SetOp::BMinusA => merge(a, b, false, false, true),
            SetOp::Xor => merge(a, b, true, false, true),
            SetOp::NotA => merge(universe, a, true, false, false),
        }
    }
}

/// Linear merge keeping elements only-in-a / in-both / only-in-b per flags.
fn merge(a: &[u32], b: &[u32], only_a: bool, both: bool, only_b: bool) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                if both {
                    out.push(*x);
                }
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) if x < y => {
                if only_a {
                    out.push(*x);
                }
                i += 1;
            }
            (Some(_), Some(y)) => {
                if only_b {
                    out.push(*y);
                }
                j += 1;
            }
            (Some(x), None) => {
                if only_a {
                    out.push(*x);
                }
                i += 1;
            }
            (None, Some(y)) => {
                if only_b {
                    out.push(*y);
                }
                j += 1;
            }
            (None, None) => break,
        }
    }
    out
}

/// Region sizes for a Venn diagram: (only A, both, only B).
pub fn venn_counts(a: &[u32], b: &[u32]) -> (usize, usize, usize) {
    let both = merge(a, b, false, true, false).len();
    (a.len() - both, both, b.len() - both)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsindex::tests::{fixture, index_all};

    #[test]
    fn natural_language_query() {
        let q = Query::parse("Find all uncompressed video files modified last week and group them into a horizontal grid");
        assert_eq!(q.cats, vec![Category::Video]);
        assert!(q.exts.contains(&"mov".to_string()));
        assert_eq!(q.mod_within, Some(7 * DAY));
        assert_eq!(q.layout, Some(LayoutHint::Grid));
        assert!(q.terms.is_empty(), "filler words dropped: {:?}", q.terms);
    }

    #[test]
    fn explicit_filters() {
        let q = Query::parse(r#"kind:image ext:png|jpg size>1.5mb mod<2w -draft "my photo""#);
        assert_eq!(q.cats, vec![Category::Image]);
        assert_eq!(q.exts, vec!["png", "jpg"]);
        assert_eq!(q.min_size, Some((1.5 * 1048576.0) as u64));
        assert_eq!(q.mod_within, Some(14 * DAY));
        assert_eq!(q.excludes, vec!["draft"]);
        assert_eq!(q.terms, vec!["my photo"]);
        assert!(Query::parse("  ").is_empty());
    }

    #[test]
    fn search_ranks_and_scopes() {
        let root = fixture("query");
        let t = index_all(&root);
        let now = crate::config::unix_now();
        let hits = search(&t, &Query::parse("engine"), ROOT, now, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(&*t.node(hits[0]).name, "engine.rs");
        let vids = search(&t, &Query::parse("videos"), ROOT, now, 10);
        assert_eq!(vids.iter().map(|&i| &*t.node(i).name).collect::<Vec<_>>(), vec!["clip.mov"]);
        let docs = t.find_path(&root.join("docs")).unwrap();
        let in_docs = search(&t, &Query::parse("kind:code"), docs, now, 10);
        assert!(in_docs.is_empty());
        let big = search(&t, &Query::parse("size>2kb"), ROOT, now, 10);
        assert_eq!(big.len(), 2 + 3, "clip, spec + folders whose totals exceed 2kb");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn set_algebra() {
        let a = [1, 2, 3, 5, 8];
        let b = [2, 3, 4, 8, 13];
        let u = [1, 2, 3, 4, 5, 6, 7, 8, 13];
        assert_eq!(SetOp::And.apply(&a, &b, &u), vec![2, 3, 8]);
        assert_eq!(SetOp::Or.apply(&a, &b, &u), vec![1, 2, 3, 4, 5, 8, 13]);
        assert_eq!(SetOp::AMinusB.apply(&a, &b, &u), vec![1, 5]);
        assert_eq!(SetOp::BMinusA.apply(&a, &b, &u), vec![4, 13]);
        assert_eq!(SetOp::Xor.apply(&a, &b, &u), vec![1, 4, 5, 13]);
        assert_eq!(SetOp::NotA.apply(&a, &b, &u), vec![4, 6, 7, 13]);
        assert_eq!(venn_counts(&a, &b), (2, 3, 2));
        assert_eq!(SetOp::parse("xor"), Some(SetOp::Xor));
    }
}
