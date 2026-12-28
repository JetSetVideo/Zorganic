//! The precise prompt: a task whose words point at real elements.
//!
//! The owner writes "make @[button.save] bigger" and clicks the element. This
//! module turns that into Markdown an AI can act on without guessing: each
//! target gets a number, the place in the source that draws it, and its
//! current values, followed by the rules and the definition of done.
//! Pure except [`locate`], which reads the project's source files.

use crate::json::Json;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 512 * 1024;
const MAX_PLACES: usize = 4;

/// A line of source that draws or styles a target, with the reason it matched.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub why: String,
    pub text: String,
    /// Lower is more certain.
    weight: u8,
}

impl Place {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![("path", Json::str(&self.path)), ("line", Json::Num(self.line as f64)), ("why", Json::str(&self.why)), ("text", Json::str(&self.text))])
    }
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}
fn strs<'a>(j: &'a Json, k: &str) -> Vec<&'a str> {
    match j.get(k) {
        Some(Json::Arr(v)) => v.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    }
}
fn nums(j: &Json, k: &str) -> Vec<f64> {
    match j.get(k) {
        Some(Json::Arr(v)) => v.iter().filter_map(Json::as_f64).collect(),
        _ => Vec::new(),
    }
}
fn clip(t: &str, max: usize) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max { one } else { format!("{}…", one.chars().take(max).collect::<String>()) }
}

/// `word` occurs in `hay` and is not part of a longer identifier.
fn has_word(hay: &str, word: &str) -> bool {
    let id = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    hay.match_indices(word).any(|(i, _)| !hay[..i].chars().next_back().is_some_and(id) && !hay[i + word.len()..].chars().next().is_some_and(id))
}

struct Clues {
    component: String,
    id: String,
    classes: Vec<String>,
    /// CSS Modules: `Card_title__x1y2z` is `.title` in `Card.module.css`.
    modules: Vec<(String, String)>,
    class_attr: String,
    text: String,
    test_id: String,
}

fn clues(e: &Json) -> Clues {
    let attr = |k: &str| e.get("attrs").map_or("", |a| s(a, k)).trim().to_string();
    let own = s(e, "own_text").trim();
    Clues {
        component: strs(e, "components").first().map(|c| c.to_string()).unwrap_or_default(),
        id: s(e, "id").to_string(),
        // utility classes (Tailwind and friends) are not defined in the project
        classes: strs(e, "classes").into_iter().filter(|c| c.len() >= 3 && !c.contains([':', '[', '/', '.'])).take(6).map(String::from).collect(),
        modules: strs(e, "classes").into_iter().filter_map(|c| c.rsplit_once("__")).filter(|(_, hash)| hash.len() == 5).filter_map(|(k, _)| k.split_once('_')).map(|(f, n)| (f.to_string(), n.to_string())).take(4).collect(),
        class_attr: attr("class").split_whitespace().collect::<Vec<_>>().join(" "),
        text: if own.chars().count() >= 3 && own.chars().count() <= 80 { own.to_string() } else { String::new() },
        test_id: ["data-testid", "data-c", "data-component", "aria-label", "name"].iter().map(|k| attr(k)).find(|v| v.len() >= 3).unwrap_or_default(),
    }
}

fn match_line(c: &Clues, file: &str, line: &str, css: bool) -> Option<(u8, String)> {
    if css {
        if let Some((_, k)) = c.modules.iter().find(|(f, k)| file.strip_prefix(f.as_str()).is_some_and(|r| r.starts_with('.')) && has_word(line, &format!(".{k}"))) {
            return Some((1, format!("styles .{k}")));
        }
        if !c.id.is_empty() && has_word(line, &format!("#{}", c.id)) {
            return Some((2, format!("styles #{}", c.id)));
        }
        return c.classes.iter().find(|k| line.contains('.') && has_word(line, &format!(".{k}"))).map(|k| (3, format!("styles .{k}")));
    }
    let n = &c.component;
    if n.len() >= 3 && ["function ", "const ", "class ", "let "].iter().any(|k| has_word(line, n) && line.contains(&format!("{k}{n}"))) {
        return Some((1, format!("defines component {n}")));
    }
    if !c.id.is_empty() && line.contains(&c.id) && [format!("\"{}\"", c.id), format!("'{}'", c.id), format!("#{}", c.id)].iter().any(|q| line.contains(q.as_str())) {
        return Some((1, format!("uses id {}", c.id)));
    }
    if c.class_attr.contains(' ') && line.contains(&c.class_attr) {
        return Some((1, "same class list".into()));
    }
    if !c.test_id.is_empty() && has_word(line, &c.test_id) {
        return Some((2, format!("contains “{}”", clip(&c.test_id, 40))));
    }
    if !c.text.is_empty() && line.contains(&c.text) {
        return Some((2, format!("contains its text “{}”", clip(&c.text, 40))));
    }
    c.classes.iter().find(|k| (line.contains("class") || line.contains("Class")) && has_word(line, k)).map(|k| (4, format!("uses class {k}")))
}

/// For each element, the source lines that most likely draw or style it.
pub fn locate(files: &[(u32, PathBuf)], root: &Path, elements: &[Json]) -> Vec<Vec<Place>> {
    let mut out: Vec<Vec<Place>> = elements
        .iter()
        .map(|e| {
            // React dev builds and Vue tell the exact file themselves.
            let src = e.get("source");
            let f = src.map_or("", |x| s(x, "file"));
            let rel = f.strip_prefix(&format!("{}/", root.display())).unwrap_or(f);
            if f.is_empty() { Vec::new() } else { vec![Place { path: rel.into(), line: src.and_then(|x| x.get("line")).and_then(Json::as_f64).unwrap_or(1.0) as u32, why: "reported by the framework".into(), text: String::new(), weight: 0 }] }
        })
        .collect();
    let clues: Vec<Clues> = elements.iter().map(clues).collect();
    for (_, p) in files {
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        if matches!(ext, "md" | "json") || std::fs::metadata(p).map_or(true, |m| m.len() > MAX_FILE) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(p) else { continue };
        let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned();
        let css = matches!(ext, "css" | "scss");
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        for (c, places) in clues.iter().zip(out.iter_mut()) {
            let mut here = 0;
            for (i, l) in text.lines().enumerate().filter(|(_, l)| l.len() < 2000) {
                if let Some((weight, why)) = match_line(c, name, l, css) {
                    places.push(Place { path: rel.clone(), line: i as u32 + 1, why, text: clip(l, 140), weight });
                    here += 1;
                    if here == 3 {
                        break;
                    }
                }
            }
        }
    }
    for v in &mut out {
        // Source before tests: a test names the component too, but does not draw it.
        let test = |p: &Place| p.path.contains("test") || p.path.contains("spec.") || p.path.contains("docs/");
        v.sort_by(|a, b| test(a).cmp(&test(b)).then(a.weight.cmp(&b.weight)).then(a.path.len().cmp(&b.path.len())).then(a.line.cmp(&b.line)));
        v.dedup_by(|a, b| a.path == b.path && a.line == b.line);
        v.truncate(MAX_PLACES);
    }
    out
}

pub struct PromptInput<'a> {
    pub who: String,
    pub to: String,
    pub when: String,
    pub project: String,
    pub page: Json,
    pub note: String,
    pub why: String,
    pub elements: &'a [Json],
    /// Same order as `elements`.
    pub places: &'a [Vec<Place>],
    /// Search hits when no place is certain: (path, line, text).
    pub sources: &'a [(String, u32, String)],
    pub git_status: &'a str,
    pub git_diff: &'a str,
    pub console: &'a [String],
    pub images: &'a [String],
}

/// Values worth printing: not empty, not the browser default.
fn val<'a>(st: &'a Json, k: &str) -> Option<&'a str> {
    let v = s(st, k);
    (!v.is_empty() && !matches!(v, "none" | "normal" | "auto" | "0px" | "static" | "visible" | "rgba(0, 0, 0, 0)" | "start" | "row" | "nowrap" | "fill")).then_some(v)
}

/// The computed styles grouped the way a designer talks about them.
fn style_lines(e: &Json) -> Vec<String> {
    let Some(st) = e.get("styles") else { return Vec::new() };
    let groups: [(&str, &[&str]); 5] = [
        ("Layout", &["display", "position", "flex-direction", "align-items", "justify-content", "grid-template-columns", "gap", "overflow", "z-index"]),
        ("Space", &["margin", "padding"]),
        ("Type", &["font-family", "font-size", "font-weight", "line-height", "letter-spacing", "text-align", "color"]),
        ("Surface", &["background-color", "background-image", "border", "border-radius", "box-shadow", "opacity", "backdrop-filter"]),
        ("Motion", &["transform", "transition", "animation-name"]),
    ];
    groups
        .iter()
        .filter_map(|(label, keys)| {
            let kv: Vec<String> = keys
                .iter()
                .filter(|k| !(**k == "opacity" && s(st, "opacity") == "1") && !(**k == "position" && s(st, k) == "relative"))
                .filter_map(|k| val(st, k).map(|v| format!("{k}: {}", clip(v, 110))))
                .filter(|v| !v.starts_with("border: 0px") && !v.starts_with("transition: all 0s") && v != "transition: all")
                .collect();
            (!kv.is_empty()).then(|| format!("- {label}: {}", kv.join("; ")))
        })
        .collect()
}

fn target(md: &mut String, i: usize, e: &Json, places: &[Place]) {
    let tag = s(e, "tag");
    let label = if s(e, "label").is_empty() { s(e, "selector").rsplit(" > ").next().unwrap_or(tag) } else { s(e, "label") };
    md.push_str(&format!("### T{} · @[{label}]\n\n", i + 1));
    let css = |p: &&Place| p.path.ends_with("css");
    let (drawn, styled) = (places.iter().find(|p| !css(p)), places.iter().find(css));
    for (label, p) in [("**Drawn in**", drawn), ("**Styled in**", styled)] {
        if let Some(p) = p {
            md.push_str(&format!("- {label}: `{}:{}` ({})\n", p.path, p.line, p.why));
        }
    }
    for p in places.iter().filter(|p| Some(*p) != drawn && Some(*p) != styled) {
        md.push_str(&format!("- Also see: `{}:{}` ({})\n", p.path, p.line, p.why));
    }
    if places.is_empty() {
        md.push_str("- **Source**: not found by search; look for the selector below\n");
    }
    let comps = strs(e, "components");
    md.push_str(&format!("- Element: `<{tag}>`{}{}\n", if comps.is_empty() { String::new() } else { format!(" in component {}", comps.iter().take(4).cloned().collect::<Vec<_>>().join(" ‹ ")) }, if s(e, "role").is_empty() { String::new() } else { format!(", role {}", s(e, "role")) }));
    md.push_str(&format!("- Selector: `{}`\n", s(e, "selector")));
    if let [x, y, w, h] = nums(e, "rect")[..] {
        md.push_str(&format!("- Size: {w}×{h} px at x {x}, y {y}\n"));
    }
    for l in style_lines(e) {
        md.push_str(&l);
        md.push('\n');
    }
    if let Some(m) = e.get("media").filter(|m| matches!(m, Json::Obj(_))) {
        let g = |k: &str| m.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let mut v = vec![format!("natural {}×{} px", g("width"), g("height"))];
        if g("bytes") > 0.0 {
            v.push(format!("weight {}", bytes(g("bytes"))));
        }
        if !s(m, "fit").is_empty() {
            v.push(format!("object-fit {}", s(m, "fit")));
        }
        if !s(m, "src").is_empty() {
            v.push(format!("`{}`", clip(s(m, "src"), 160)));
        }
        md.push_str(&format!("- Asset: {}\n", v.join(", ")));
    }
    if let Some(Json::Obj(p)) = e.get("props") {
        if !p.is_empty() {
            md.push_str(&format!("- Props: {}\n", p.iter().take(14).map(|(k, v)| format!("{k}={}", crate::mesh::compact(v))).collect::<Vec<_>>().join(", ")));
        }
    }
    if let Some(Json::Arr(r)) = e.get("rules") {
        for x in r.iter().take(5) {
            md.push_str(&format!("- CSS rule: `{}` {{ {} }}{}\n", clip(s(x, "selector"), 100), clip(s(x, "css"), 220), if s(x, "sheet").is_empty() { String::new() } else { format!(" ({})", s(x, "sheet")) }));
        }
    }
    if let Some(Json::Obj(v)) = e.get("vars") {
        if !v.is_empty() {
            md.push_str(&format!("- CSS variables in use: {}\n", v.iter().filter_map(|(k, v)| v.as_str().map(|v| format!("{k}: {v}"))).collect::<Vec<_>>().join("; ")));
        }
    }
    if !s(e, "text").is_empty() {
        md.push_str(&format!("- Text: “{}”\n", s(e, "text")));
    }
    if let Some(Json::Obj(a)) = e.get("attrs") {
        let kv: Vec<String> = a.iter().filter(|(k, _)| !matches!(k.as_str(), "class" | "id" | "src" | "srcset")).take(10).map(|(k, v)| format!("{k}=\"{}\"", v.as_str().unwrap_or(""))).collect();
        if !kv.is_empty() {
            md.push_str(&format!("- Attributes: {}\n", kv.join(" ")));
        }
    }
    if let Some(c) = e.get("canvas") {
        md.push_str(&format!("- Canvas: {}\n", crate::mesh::compact(c)));
    }
    if let Some(p) = e.get("pick").filter(|p| !matches!(p, Json::Null)) {
        md.push_str(&format!("- Drawn there (`__ZORGANIC_PICK__`): `{}`\n", crate::mesh::compact(p)));
    }
    md.push('\n');
}

pub fn bytes(n: f64) -> String {
    if n >= 1e6 { format!("{:.1} MB", n / 1e6) } else if n >= 1e3 { format!("{:.0} KB", n / 1e3) } else { format!("{n:.0} B") }
}

/// The whole prompt. Order: task, targets, rules, done when, context.
pub fn markdown(p: &PromptInput) -> String {
    let mut md = format!("# Task\n\n{}\n\n", if p.note.is_empty() { "See the marked targets." } else { &p.note });
    if !p.why.is_empty() {
        md.push_str(&format!("**Why**: {}\n\n", p.why));
    }
    let vp = nums(&p.page, "viewport").iter().map(|n| n.to_string()).collect::<Vec<_>>().join("×");
    md.push_str(&format!("**Project**: {}\n", p.project));
    if !s(&p.page, "url").is_empty() {
        md.push_str(&format!("**Page**: {} “{}”, viewport {vp}\n", s(&p.page, "url"), s(&p.page, "title")));
    }
    for i in p.images {
        md.push_str(&format!("**Picture**: {i}\n"));
    }
    md.push('\n');
    if !p.elements.is_empty() {
        md.push_str("## Targets\n\nThe task points at its targets with @[name]. These are their current values.\n\n");
        for (i, e) in p.elements.iter().enumerate() {
            target(&mut md, i, e, p.places.get(i).map_or(&[], Vec::as_slice));
        }
    }
    if !p.sources.is_empty() {
        md.push_str("## Other matches in the source\n\n");
        for (path, line, text) in p.sources {
            md.push_str(&format!("- `{path}:{line}` {text}\n"));
        }
        md.push('\n');
    }
    md.push_str("## Rules\n\n- Change only what the task asks. Everything else must look and behave the same.\n- Edit the source files named above, not build output. If a place is wrong, find the right one with the selector.\n- Reuse the project's own components, CSS variables and spacing before adding new values.\n- If a target's component is used in other places, say which ones change too.\n\n");
    md.push_str("## Done when\n\n- The task is visible on the page, at this viewport and at a narrow one.\n- The page console has no new error, and the project's type check or tests pass if it has them.\n- You report each file and line you changed.\n\n");
    md.push_str(&format!("## Context\n\nFrom {} to {}, {}.\n", p.who, p.to, p.when));
    if !p.git_status.trim().is_empty() {
        md.push_str(&format!("\nUncommitted work already in the project (keep it):\n\n```\n{}{}```\n", p.git_status, if p.git_diff.trim().is_empty() { "" } else { p.git_diff }));
    }
    if !p.console.is_empty() {
        md.push_str("\nPage console:\n\n```\n");
        for l in p.console.iter().rev().take(15).rev() {
            md.push_str(l);
            md.push('\n');
        }
        md.push_str("```\n");
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zorg-prompt-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        d
    }

    #[test]
    fn locates_component_class_text_and_framework_source() {
        let d = dir("locate");
        std::fs::write(d.join("src/Card.tsx"), "import x\nexport function NodeCard() {\n  return <div className=\"flex gap-2 p-4\">\n    <b>Save project</b>\n").unwrap();
        std::fs::write(d.join("src/a.test.tsx"), "function NodeCard() {}\n").unwrap();
        std::fs::write(d.join("src/app.css"), ".node-cardish { }\n.node-card { color: red }\n").unwrap();
        std::fs::write(d.join("src/Grid.module.css"), ".projectCardWide {}\n\n.projectCard {\n").unwrap();
        std::fs::write(d.join("src/Other.module.css"), ".projectCard {\n").unwrap();
        let files: Vec<(u32, PathBuf)> = ["src/Other.module.css", "src/Grid.module.css", "src/a.test.tsx", "src/Card.tsx", "src/app.css"].iter().enumerate().map(|(i, f)| (i as u32, d.join(f))).collect();
        let e = |t: &str| parse(t).unwrap();
        let r = locate(&files, &d, &[
            e(r#"{"components":["NodeCard"],"classes":["node-card"]}"#),
            e(r#"{"attrs":{"class":"flex gap-2 p-4"},"classes":["flex","gap-2","p-4"]}"#),
            e(r#"{"own_text":"Save project"}"#),
            e(&format!(r#"{{"source":{{"file":"{}/src/X.tsx","line":42}}}}"#, d.display())),
            e(r#"{"tag":"div"}"#),
            e(r#"{"classes":["Grid_projectCard__N8Q1T","gn-item"]}"#),
        ]);
        assert_eq!((r[0][0].path.as_str(), r[0][0].line), ("src/Card.tsx", 2), "source before tests");
        assert!(r[0].iter().any(|p| p.path == "src/app.css" && p.line == 2) && !r[0].iter().any(|p| p.path == "src/app.css" && p.line == 1), "whole class names only");
        assert_eq!((r[1][0].line, r[1][0].why.as_str()), (3, "same class list"));
        assert_eq!(r[2][0].line, 4);
        assert_eq!((r[3][0].path.as_str(), r[3][0].line), ("src/X.tsx", 42));
        assert!(r[4].is_empty());
        assert_eq!((r[5].len(), r[5][0].path.as_str(), r[5][0].line), (1, "src/Grid.module.css", 3), "CSS Modules class names");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn markdown_names_targets_values_and_rules() {
        let e = [parse(r#"{"label":"img.cover","tag":"img","selector":"main > img.cover","rect":[1,2,240,135],"components":["NodeCard"],"styles":{"display":"block","padding":"8px","margin":"0px","color":"rgb(1, 2, 3)","opacity":"1"},"media":{"width":1920,"height":1080,"bytes":412000,"fit":"cover","src":"/a.webp"},"props":{"size":3},"rules":[{"selector":".cover","css":"width: 100%","sheet":"app.css"}],"vars":{"--gap":"8px"}}"#).unwrap()];
        let places = [vec![Place { path: "src/Card.tsx".into(), line: 7, why: "defines component NodeCard".into(), text: String::new(), weight: 1 }]];
        let md = markdown(&PromptInput { who: "Max".into(), to: "Programmer".into(), when: "now".into(), project: "demo".into(), page: Json::Null, note: "Make @[img.cover] larger".into(), why: "it is hard to see".into(), elements: &e, places: &places, sources: &[], git_status: "", git_diff: "", console: &[], images: &[] });
        for want in ["# Task\n\nMake @[img.cover] larger", "**Why**: it is hard to see", "### T1 · @[img.cover]", "**Drawn in**: `src/Card.tsx:7`", "240×135 px", "padding: 8px", "weight 412 KB", "natural 1920×1080", "size=3", "`.cover` { width: 100% } (app.css)", "--gap: 8px", "## Rules", "## Done when"] {
            assert!(md.contains(want), "missing {want} in\n{md}");
        }
        assert!(!md.contains("margin: 0px") && !md.contains("opacity"), "defaults are left out");
    }
}
