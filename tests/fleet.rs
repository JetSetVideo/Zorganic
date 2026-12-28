//! The relay end to end: real git repository, real worktree, real processes.
//! Only the agent is a stand-in: a shell script named `claude` that obeys
//! words found in its task. One test, because it sets HOME for the process.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use zorganic::config::Paths;
use zorganic::http::{Parse, parse_request};
use zorganic::json::{self, Json};
use zorganic::serve::{self, Server};

const FAKE: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$HOME/last-args"
task=$(cat)
say() { printf '{"type":"result","is_error":%s,"num_turns":2,"result":"%s"}\n' "$1" "$2"; }
case "$task" in
  *SLOW*) sleep 30;;
  *"taking over"*) echo helped > src/helped.txt; say false "helped\nBATON: done";;
  *CRASH*) say true "it broke"; exit 1;;
  *OUTSIDE*) echo x > README.md; say false "BATON: done";;
  *"Your step (1 of 2)"*) echo one > src/one.txt; say false "wrote one\nBATON: done";;
  *"Your step (2 of 2)"*) cat src/one.txt > "$HOME/seen"; say false "saw it\nBATON: done";;
  *) say false "BATON: done";;
esac
"#;

fn call(s: &mut Server, method: &str, target: &str, body: &str) -> (u16, Json) {
    let raw = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:7997\r\nX-Zorganic-Token: {}\r\nContent-Length: {}\r\n\r\n{body}", s.token(), body.len());
    let Parse::Done(r, _) = parse_request(raw.as_bytes()) else { panic!("request") };
    let r = s.handle(&r);
    (r.status, json::parse(std::str::from_utf8(&r.body).unwrap()).unwrap_or(Json::Null))
}
fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn field<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}
fn goal(s: &mut Server, id: f64) -> Json {
    let (_, f) = call(s, "GET", "/api/fleet", "");
    let Some(Json::Arr(v)) = f.get("goals") else { panic!() };
    v.iter().find(|g| g.get("id").and_then(Json::as_f64) == Some(id)).cloned().unwrap()
}
fn step(g: &Json, i: usize) -> Json {
    let Some(Json::Arr(v)) = g.get("steps") else { panic!() };
    v[i].clone()
}
fn wait(s: &mut Server, id: f64, want: impl Fn(&Json) -> bool) -> Json {
    let t = Instant::now();
    loop {
        s.pump();
        let g = goal(s, id);
        if want(&g) {
            return g;
        }
        assert!(t.elapsed() < Duration::from_secs(25), "stuck: {}", g.to_pretty());
        std::thread::sleep(Duration::from_millis(60));
    }
}
fn make(s: &mut Server, dir: &Path, title: &str, steps: &str) -> f64 {
    let (st, g) = call(s, "POST", "/api/fleet/goal", &format!(r#"{{"path":"{}","title":"{title}","steps":{steps}}}"#, dir.display()));
    assert_eq!(st, 200, "{g:?}");
    g.get("id").and_then(Json::as_f64).unwrap()
}
fn act(s: &mut Server, id: f64, act: &str) -> (u16, Json) {
    call(s, "POST", "/api/fleet/act", &format!(r#"{{"goal":{id},"act":"{act}"}}"#))
}

#[test]
fn relay_runs_goals_in_one_worktree_and_guards_them() {
    let home: PathBuf = std::env::temp_dir().canonicalize().unwrap().join(format!("zorganic-relay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let demo = home.join("Desktop/demo");
    std::fs::create_dir_all(demo.join("src")).unwrap();
    std::fs::create_dir_all(home.join("Desktop/root")).unwrap();
    std::fs::create_dir_all(home.join("Desktop/plain")).unwrap();
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::fs::write(demo.join("package.json"), "{}").unwrap();
    std::fs::write(demo.join("README.md"), "demo").unwrap();
    std::fs::write(demo.join("src/a.txt"), "a").unwrap();
    git(&demo, &["init", "-q"]);
    git(&demo, &["add", "."]);
    git(&demo, &["commit", "-qm", "init"]);
    let bin = home.join(".local/bin/claude");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // SAFETY: the only test of this binary; no other thread reads the environment yet.
    unsafe { std::env::set_var("HOME", &home) };

    let mut s = serve::offline(Paths::at(home.join("data")), home.join("Desktop/root"), 7997).unwrap();
    s.settle(Duration::from_secs(10));

    // Two steps follow each other in one worktree; the checkout is untouched.
    let two = r#"[{"title":"write","agent":"agent:programmer","mode":"edit","zone":["src"]},{"title":"look","agent":"agent:logician","mode":"check"}]"#;
    let id = make(&mut s, &demo, "chain", two);
    s.pump();
    assert_eq!(field(&step(&goal(&mut s, id), 0), "status"), "todo", "a draft never runs");
    assert_eq!(act(&mut s, id, "start").0, 200);
    let g = wait(&mut s, id, |g| field(g, "status") == "done");
    assert_eq!(std::fs::read_to_string(home.join("seen")).unwrap(), "one\n", "step 2 found the file of step 1");
    assert!(!demo.join("src/one.txt").exists() && field(&g, "branch").starts_with("zorganic/g1-"));
    assert_eq!(git(&demo, &["branch", "--show-current"]).trim(), git(&demo, &["rev-parse", "--abbrev-ref", "HEAD"]).trim());
    let args = std::fs::read_to_string(home.join("last-args")).unwrap();
    assert!(args.contains("--disallowedTools\nEdit\nWrite") && args.contains("--model"), "a check step has no edit tools: {args}");
    let (st, d) = call(&mut s, "GET", &format!("/api/fleet/diff?goal={id}"), "");
    assert!(st == 200 && matches!(d.get("files"), Some(Json::Arr(v)) if v.len() == 1), "{d:?}");

    // A failed run goes to a helper once.
    let id = make(&mut s, &demo, "help", r#"[{"title":"CRASH","agent":"agent:programmer","mode":"edit"}]"#);
    act(&mut s, id, "start");
    let g = wait(&mut s, id, |g| matches!(field(g, "status"), "done" | "blocked"));
    let st0 = step(&g, 0);
    assert_eq!((field(&g, "status"), field(&st0, "agent")), ("done", "agent:programmer"));
    assert!(!field(&st0, "by").is_empty() && field(&st0, "by") != "agent:programmer", "{st0:?}");

    // Leaving the zone stops the relay until the owner accepts.
    let id = make(&mut s, &demo, "zone", r#"[{"title":"OUTSIDE","agent":"agent:programmer","mode":"edit","zone":["src"]}]"#);
    act(&mut s, id, "start");
    let g = wait(&mut s, id, |g| field(g, "status") == "blocked");
    assert!(field(&step(&g, 0), "note").contains("README.md"));
    assert_eq!(act(&mut s, id, "accept").0, 200);
    assert_eq!(field(&goal(&mut s, id), "status"), "done");

    // Stop ends the process and pauses the goal.
    let id = make(&mut s, &demo, "stop", r#"[{"title":"SLOW","agent":"agent:programmer","mode":"edit"}]"#);
    act(&mut s, id, "start");
    wait(&mut s, id, |g| field(&step(g, 0), "status") == "running");
    // The main page shows it: one relay agent on the project, its plan on top.
    let (st, h) = call(&mut s, "GET", "/api/home", "");
    let arr = |k: &str| match h.get(k) {
        Some(Json::Arr(v)) => v.clone(),
        _ => Vec::new(),
    };
    let relay: Vec<Json> = arr("agents").into_iter().filter(|a| field(a, "kind") == "relay").collect();
    assert_eq!((st, relay.len(), field(&relay[0], "agent"), field(&relay[0], "project_name")), (200, 1, "agent:programmer", "demo"));
    let top = arr("plans")[0].clone();
    assert_eq!((field(&top, "title"), field(&top, "status")), ("stop", "running"));
    assert!(top.get("progress").and_then(Json::as_f64).is_some_and(|p| p < 0.2));
    assert!(arr("projects").iter().any(|p| field(p, "name") == "demo" && p.get("agents").and_then(Json::as_f64) == Some(1.0)));
    let (st, _) = call(&mut s, "POST", "/api/fleet/goal", &format!(r#"{{"id":{id},"title":"no"}}"#));
    assert_eq!(st, 400, "a running goal cannot be edited");
    assert_eq!(act(&mut s, id, "stop").0, 200);
    let g = wait(&mut s, id, |g| field(&step(g, 0), "status") == "todo");
    assert_eq!(field(&g, "status"), "paused");

    // Rights, folders without git, and the start time are respected.
    let (st, e) = call(&mut s, "POST", "/api/fleet/goal", &format!(r#"{{"path":"{}","title":"x","steps":[{{"title":"t","agent":"agent:logician","mode":"edit"}}]}}"#, demo.display()));
    assert_eq!(st, 400, "quality agents never edit: {e:?}");
    let id = make(&mut s, &home.join("Desktop/plain"), "plain", r#"[{"title":"t","agent":"agent:programmer","mode":"edit"}]"#);
    assert_eq!(act(&mut s, id, "start").0, 412, "no git: the owner must allow direct edits");
    let id = make(&mut s, &demo, "later", r#"[{"title":"t","agent":"agent:programmer","mode":"edit"}]"#);
    call(&mut s, "POST", "/api/fleet/goal", &format!(r#"{{"id":{id},"start":4000000000}}"#));
    act(&mut s, id, "start");
    std::thread::sleep(Duration::from_millis(600));
    s.pump();
    assert_eq!(field(&step(&goal(&mut s, id), 0), "status"), "todo", "not before its start time");
    let _ = std::fs::remove_dir_all(home);
}
