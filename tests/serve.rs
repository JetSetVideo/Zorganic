//! The unified core: routes, guards, graph, swarm pipelines, visual prompts
//! and the streamed native renderer — driven without sockets.

use std::path::PathBuf;
use std::time::Duration;
use zorganic::config::Paths;
use zorganic::http::{Parse, Request, parse_request};
use zorganic::json::{self, Json};
use zorganic::serve::{self, Server};

const PORT: u16 = 7999;

/// base/root  — the indexed storage
/// base/demo  — a Deno project next to it (projects are detected beside the root)
fn fixture(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("zorganic-core-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("root");
    std::fs::create_dir_all(root.join("big/inner")).unwrap();
    std::fs::create_dir_all(root.join("small")).unwrap();
    std::fs::write(root.join("big/inner/blob.bin"), vec![0u8; 300_000]).unwrap();
    std::fs::write(root.join("small/notes.md"), "# Title\n\nIntro\n\n## Todo\n- a `b`\n").unwrap();
    let demo = base.join("demo");
    std::fs::create_dir_all(demo.join("src")).unwrap();
    std::fs::write(
        demo.join("deno.json"),
        r#"{
  // comment lines are allowed (jsonc)
  "tasks": {
    "check": "echo Check src/main.ts",
    "lint": "echo Checked 4 files",
    "test": "echo 'ok | 3 passed | 0 failed (1ms)'",
    "dev": "deno run --allow-net=127.0.0.1:8899 src/main.ts"
  }
}"#,
    )
    .unwrap();
    std::fs::write(demo.join("src/main.ts"), "const el = document.getElementById('hero-title');\nel.textContent = 'Play now';\n").unwrap();
    root
}

fn server(tag: &str) -> Server {
    let root = fixture(tag);
    let home = root.parent().unwrap().join("home");
    let mut s = serve::offline(Paths::at(home), root, PORT).unwrap();
    s.settle(Duration::from_secs(10));
    s
}

fn req(method: &str, target: &str, host: &str, token: Option<&str>, body: &str) -> Request {
    let mut raw = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n", body.len());
    if let Some(t) = token {
        raw.push_str(&format!("X-Zorganic-Token: {t}\r\n"));
    }
    raw.push_str("\r\n");
    raw.push_str(body);
    match parse_request(raw.as_bytes()) {
        Parse::Done(r, _) => r,
        other => panic!("{other:?}"),
    }
}

fn call(s: &mut Server, method: &str, target: &str, body: &str) -> (u16, Json) {
    let tok = s.token().to_string();
    let r = s.handle(&req(method, target, "127.0.0.1:7999", Some(&tok), body));
    (r.status, json::parse(std::str::from_utf8(&r.body).unwrap_or("")).unwrap_or(Json::Null))
}

fn arr(j: &Json) -> &Vec<Json> {
    match j {
        Json::Arr(v) => v,
        other => panic!("not an array: {other:?}"),
    }
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

#[test]
fn guards_and_one_page_for_everything() {
    let mut srv = server("guards");
    let tok = srv.token().to_string();
    let r = srv.handle(&req("GET", "/", "127.0.0.1:7999", None, ""));
    assert_eq!(r.status, 200);
    let html = String::from_utf8(r.body.clone()).unwrap();
    assert!(html.contains(&tok) && html.contains("data-view=\"studio\"") && html.contains("data-view=\"calendar\"") && html.contains("data-view=\"graph\""));
    assert!(!html.contains("data-view=\"spatial\""), "native views live inside Files/Control/Calendar now, not in their own tab");
    let bytes = r.to_bytes();
    let head = String::from_utf8_lossy(&bytes[..bytes.len() - r.body.len()]).into_owned();
    assert!(head.contains("frame-src http://127.0.0.1:8000"), "preview origin may be framed: {head}");
    assert_eq!(srv.handle(&req("GET", "/api/state", "127.0.0.1:7999", None, "")).status, 403, "token required");
    assert_eq!(srv.handle(&req("GET", "/api/state", "evil.example:7999", Some(&tok), "")).status, 403, "DNS rebinding");
    assert_eq!(srv.handle(&req("GET", "/api/state", "127.0.0.1:7999", Some("nope"), "")).status, 403);
    for a in ["/core.js", "/panzoom.js", "/chips.js", "/scene.js", "/control.js", "/swarm.js", "/graph.js", "/studio.js", "/calendar.js", "/views.js", "/settings.js", "/boot.js", "/app.css", "/nav.css", "/calendar.css", "/studio.css", "/settings.css", "/plan.js", "/plan.css", "/projects.js", "/projects.css", "/motion.css"] {
        assert_eq!(srv.handle(&req("GET", a, "127.0.0.1:7999", None, "")).status, 200, "{a}");
    }
    assert_eq!(call(&mut srv, "POST", "/api/snap", "{}").0, 501, "window capture only inside the app window");
}

#[test]
fn graph_binds_assets_and_explains_rights() {
    let mut srv = server("graph");
    let (st, g) = call(&mut srv, "GET", "/api/graph", "");
    assert_eq!(st, 200);
    let ents = arr(g.get("entities").unwrap());
    let has = |id: &str| ents.iter().any(|e| s(e, "id") == id);
    assert!(has("device:this-mac") && has("project:demo") && has("team:expert-swarm") && has("device:ubuntu-rtx3070"));
    assert_eq!(ents.iter().filter(|e| s(e, "kind") == "agent" && s(e, "id").starts_with("agent:") && !s(e, "id").starts_with("agent:ws-")).count(), 15);
    let user = s(&g, "user").to_string();
    let demo = ents.iter().find(|e| s(e, "id") == "project:demo").unwrap();
    assert_eq!(arr(demo.get("props").unwrap().get("tasks").unwrap()).len(), 4, "tasks read from deno.json(c)");

    let (_, a) = call(&mut srv, "GET", "/api/graph/access?actor=agent:logician&target=project:demo", "");
    assert_eq!(s(&a, "rights"), "RX", "quality runs checks but never writes");
    assert!(s(&arr(a.get("proofs").unwrap())[0], "why").contains("never edits"));
    let (_, a) = call(&mut srv, "GET", &format!("/api/graph/access?actor={user}&target=project:demo"), "");
    assert_eq!(s(&a, "rights"), "RWXA");
    let (st, p) = call(&mut srv, "GET", "/api/graph/path?a=agent:programmer&b=device:this-mac", "");
    assert_eq!(st, 200);
    assert!(!s(&p, "sentence").is_empty());
    let (_, m) = call(&mut srv, "GET", "/api/graph/matrix", "");
    assert_eq!(arr(m.get("cells").unwrap()).len(), arr(m.get("actors").unwrap()).len());

    // Owner edits: new user, grant, revoke — each one leaves a reasoned event.
    let (st, r) = call(&mut srv, "POST", "/api/graph/entity", r#"{"kind":"user","name":"Lea Writer","props":{"role":"member","theme":"daylight"},"why":"co-writer on the film"}"#);
    assert_eq!(st, 200, "{r:?}");
    assert_eq!(s(&r, "id"), "user:lea-writer");
    let (st, _) = call(&mut srv, "POST", "/api/graph/link", r#"{"from":"user:lea-writer","rel":"grants","to":"project:demo","rights":"R","why":"reads the script"}"#);
    assert_eq!(st, 200);
    let (_, a) = call(&mut srv, "GET", "/api/graph/access?actor=user:lea-writer&target=project:demo", "");
    assert_eq!(s(&a, "rights"), "R");
    assert_eq!(call(&mut srv, "POST", "/api/graph/link", r#"{"from":"device:this-mac","rel":"grants","to":"project:demo","rights":"R"}"#).0, 400, "machines hold no rights");
    assert_eq!(call(&mut srv, "POST", "/api/graph/link", r#"{"from":"user:lea-writer","rel":"grants","to":"project:demo"}"#).0, 400, "grant needs rights");
    let (_, o) = call(&mut srv, "GET", "/api/overview", "");
    let ev = &arr(o.get("events").unwrap())[0];
    assert!(s(ev, "what").contains("granted Lea Writer R on demo") && s(ev, "why") == "reads the script", "{ev:?}");

    // A member cannot administer; switching user changes who acts.
    assert_eq!(call(&mut srv, "POST", "/api/user", r#"{"id":"user:lea-writer"}"#).0, 200);
    let (st, e) = call(&mut srv, "POST", "/api/graph/entity", r#"{"kind":"user","name":"Mallory"}"#);
    assert_eq!(st, 403, "{e:?}");
    let (st, e) = call(&mut srv, "POST", "/api/runs", r#"{"project":"project:demo"}"#);
    assert_eq!(st, 403);
    assert!(s(&e, "error").contains("lacks X"), "{e:?}");
}

#[test]
fn swarm_pipeline_hands_off_with_reasons() {
    let mut srv = server("flow");
    let user = srv.user().to_string();
    // Security loses its grant: its step must be refused, with the reason.
    assert_eq!(call(&mut srv, "POST", "/api/graph/unlink", r#"{"from":"agent:security","rel":"grants","to":"project:demo"}"#).0, 200);
    let (st, r) = call(&mut srv, "POST", "/api/runs", r#"{"project":"project:demo"}"#);
    assert_eq!(st, 200, "{r:?}");
    let id = r.get("id").and_then(Json::as_f64).unwrap() as u64;
    assert_eq!(call(&mut srv, "POST", "/api/runs", r#"{"project":"project:demo"}"#).0, 409, "one run per project at a time");
    srv.wait_runs(Duration::from_secs(120));
    let (_, run) = call(&mut srv, "GET", &format!("/api/run?id={id}"), "");
    let steps = arr(run.get("steps").unwrap());
    let step = |t: &str| steps.iter().find(|x| s(x, "title") == t).unwrap_or_else(|| panic!("no step {t}"));
    assert_eq!(s(step("Type-check"), "status"), "ok");
    assert_eq!(s(step("Tests"), "headline"), "3 passed, 0 failed");
    assert_eq!(s(step("Secret scan"), "status"), "denied");
    assert!(s(step("Secret scan"), "denied").contains("lacks X"));
    assert_eq!(s(step("Preview check"), "status"), "skipped");
    assert!(s(step("Summary"), "headline").contains("Secret scan"), "summary names who must act");
    assert!(s(step("Summary"), "headline").starts_with("demo: 3 passed, 2 skipped (Preview check, Compare with last run), 1 refused"), "{}", s(step("Summary"), "headline"));
    assert_eq!(s(&run, "status"), "warn");

    let (_, m) = call(&mut srv, "GET", "/api/mesh?after=0", "");
    let evs = arr(m.get("events").unwrap());
    let ofrun: Vec<&Json> = evs.iter().filter(|e| e.get("run").and_then(Json::as_f64) == Some(id as f64)).collect();
    // every hand-off names the next specialist and says why that check matters
    let handoff = ofrun.iter().find(|e| s(e, "from") == "agent:programmer" && s(e, "to") == "agent:refactorisation").expect("programmer → refactor hand-off");
    assert!(s(handoff, "what").contains("next: Lint") && s(handoff, "why").contains("type errors"), "hand-off carries the reason for the work just done");
    let skip = ofrun.iter().find(|e| s(e, "from") == "agent:uiux" && s(e, "to") == "agent:datascience").expect("preview → data hand-off");
    assert_eq!(s(skip, "status"), "skipped", "a skipped check is never shown as ok");
    assert!(ofrun.iter().all(|e| !s(e, "where").is_empty() && !s(e, "what").is_empty()));
    assert!(ofrun.iter().any(|e| s(e, "from") == "agent:security" && s(e, "status") == "denied"));
    let last = ofrun.last().unwrap();
    assert_eq!((s(last, "from"), s(last, "to")), ("agent:optimization", user.as_str()));

    // Second run: comparison against the first.
    let (_, r2) = call(&mut srv, "POST", "/api/runs", r#"{"project":"project:demo"}"#);
    let id2 = r2.get("id").and_then(Json::as_f64).unwrap() as u64;
    srv.wait_runs(Duration::from_secs(120));
    let (_, run2) = call(&mut srv, "GET", &format!("/api/run?id={id2}"), "");
    let cmp = arr(run2.get("steps").unwrap()).iter().find(|x| s(x, "title") == "Compare with last run").unwrap().clone();
    assert_eq!(s(&cmp, "status"), "ok", "{cmp:?}");
}

#[test]
fn visual_prompt_carries_element_code_and_changes() {
    let mut srv = server("prompt");
    let body = r#"{"project":"project:demo","to":"agent:programmer","note":"make the title bigger","why":"players miss it",
      "page":{"url":"http://127.0.0.1:8000/","title":"Demo","viewport":[1280,720],"dpr":2},
      "elements":[{"selector":"h1#hero-title","tag":"h1","id":"hero-title","classes":["big"],"components":[],"text":"Play now",
        "rect":[10,20,300,40],"point":[50,30],"styles":{"font-size":"18px","display":"block"},"attrs":{"id":"hero-title"}}],
      "console":[{"level":"error","text":"boom"}]}"#;
    let (st, r) = call(&mut srv, "POST", "/api/prompt", body);
    assert_eq!(st, 200, "{r:?}");
    let md = s(&r, "markdown");
    for want in ["# Task\n\nmake the title bigger", "to Full-Stack Programmer", "**Project**: demo", "**Why**: players miss it", "h1#hero-title", "font-size: 18px", "[error] boom", "**Drawn in**: `src/main.ts:1`"] {
        assert!(md.contains(want), "missing {want} in\n{md}");
    }
    let dir = PathBuf::from(s(&r, "dir"));
    assert!(dir.join("prompt.md").is_file());
    let (_, o) = call(&mut srv, "GET", "/api/overview", "");
    let ev = &arr(o.get("events").unwrap())[0];
    assert_eq!((s(ev, "to"), s(ev, "what"), s(ev, "where")), ("agent:programmer", "make the title bigger", "demo"));
    assert_eq!(call(&mut srv, "POST", "/api/prompt", r#"{"to":"nobody"}"#).0, 400);
    assert_eq!(call(&mut srv, "POST", "/api/prompt/ask", r#"{"dir":"/etc"}"#).0, 400, "only bundles we wrote");
}

#[test]
fn working_tree_summary_puts_sources_first() {
    let s = " M src/ui/Menu.ts\n M artifacts/a.png\n M deno.lock\n?? artifacts/x/\n?? artifacts/y.json\n?? notes.md\n";
    let out = serve::summarize_status(s);
    assert!(out.starts_with(" M src/ui/Menu.ts\n"), "{out}");
    assert!(out.contains("2 generated/artifact files modified"));
    assert!(out.contains("untracked: artifacts (2), notes.md (1)"));
}

#[test]
fn captures_are_files_listed_reused_and_deleted() {
    let mut srv = server("capture");
    let png = zorganic::png::encode_argb(&[0xFF0B0F19; 16], 4, 4);
    let url = format!("data:image/png;base64,{}", zorganic::http::base64_encode(&png));
    let (st, c) = call(&mut srv, "POST", "/api/capture", &format!(r#"{{"shot":"{url}","project":"project:demo"}}"#));
    assert_eq!(st, 200, "{c:?}");
    let dir = s(&c, "dir").to_string();
    assert!(PathBuf::from(s(&c, "file")).is_file(), "the capture is a real file at once");
    let (_, list) = call(&mut srv, "GET", "/api/prompts", "");
    let first = &arr(&list)[0];
    assert_eq!((s(first, "dir"), s(first, "title")), (dir.as_str(), "capture — not sent yet"));
    // sending the capture reuses its folder instead of making a second one
    let (st, p) = call(&mut srv, "POST", "/api/prompt", &format!(r#"{{"dir":"{dir}","project":"project:demo","to":"agent:programmer","note":"bigger title","shot":"{url}"}}"#));
    assert_eq!(st, 200, "{p:?}");
    assert_eq!(s(&p, "dir"), dir);
    assert_eq!(arr(&call(&mut srv, "GET", "/api/prompts", "").1).len(), 1);
    let (st, img) = { let tok = srv.token().to_string(); let r = srv.handle(&req("GET", &format!("/api/prompts/image?dir={}&f=shot.png", dir.rsplit('/').next().unwrap()), "127.0.0.1:7999", Some(&tok), "")); (r.status, r.body) };
    assert_eq!(st, 200);
    assert!(img.starts_with(b"\x89PNG"));
    assert_eq!(call(&mut srv, "POST", "/api/prompts/delete", &format!(r#"{{"dir":"{dir}"}}"#)).0, 200);
    assert!(!PathBuf::from(&dir).exists());
    assert_eq!(call(&mut srv, "POST", "/api/prompts/delete", r#"{"dir":"../../etc"}"#).0, 404, "only bundles inside prompts/");
}

#[test]
#[cfg(target_os = "macos")]
fn native_views_stream_into_the_same_window() {
    let mut srv = server("scene");
    let tok = srv.token().to_string();
    let r = srv.handle(&req("GET", "/api/scene/frame?w=400&h=300&s=1", "127.0.0.1:7999", Some(&tok), ""));
    assert_eq!(r.status, 200);
    assert_eq!(r.body.len(), 400 * 300 * 4, "raw RGBA frame");
    assert!(r.body.chunks(4).any(|p| p[0] != p[1] || p[1] != p[2]), "not a blank frame");
    let (st, _) = call(&mut srv, "POST", "/api/scene/input", r#"{"ops":[{"t":"move","x":200,"y":150},{"t":"down","x":200,"y":150,"clicks":1},{"t":"up","x":200,"y":150},{"t":"key","key":"Escape"}]}"#);
    assert_eq!(st, 200);
    assert_eq!(call(&mut srv, "POST", "/api/scene/input", r#"{"nope":1}"#).0, 400);
}

#[test]
fn mesh_accepts_graph_actors_and_projects_list() {
    let mut srv = server("mesh");
    let user = srv.user().to_string();
    let (st, _) = call(&mut srv, "POST", "/api/mesh", &format!(r#"{{"from":"{user}","to":"agent:artist","where":"film/scene-12","what":"storyboard pass","why":"pacing feels slow"}}"#));
    assert_eq!(st, 200);
    assert_eq!(call(&mut srv, "POST", "/api/mesh", r#"{"from":"user:ghost","to":"*","where":"a","what":"b"}"#).0, 400);
    let (_, ps) = call(&mut srv, "GET", "/api/projects", "");
    let demo = arr(&ps).iter().find(|p| s(p, "id") == "project:demo").unwrap();
    assert_eq!(s(demo, "my_rights"), "RWXA");
    assert_eq!(demo.get("dev_port").and_then(Json::as_f64), Some(8899.0), "port declared by the dev task");
    assert_eq!(call(&mut srv, "POST", "/api/procs", r#"{"project":"project:demo","task":"nope"}"#).0, 400);
    assert_eq!(call(&mut srv, "POST", "/api/preview", r#"{"port":7999}"#).0, 400, "never preview ourselves");
}
