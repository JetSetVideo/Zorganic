//! Long-running project processes (dev servers) owned by the app.
//!
//! Each process runs `sh -c <task>` in the project folder in its own process
//! group (so stopping it stops its children), its output is kept in a ring,
//! and the port it serves is learned from its own output ("Listening on
//! http://127.0.0.1:8788/") or from the task's `--allow-net=host:port`.

use crate::flow::{child_path, kill_group, strip_ansi};
use crate::json::Json;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LOG_CAP: usize = 800;

static GROUPS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// Remember a process group so quitting the app stops it too.
pub fn register_group(pgid: i32) {
    if let Ok(mut g) = GROUPS.lock() {
        g.push(pgid);
    }
}

/// Stop every process group the app started (called on quit).
pub fn kill_all() {
    // try_lock: may run from a signal handler, never block there
    if let Ok(g) = GROUPS.try_lock() {
        for &pgid in g.iter() {
            kill_group(pgid);
        }
    }
}

pub struct Proc {
    pub id: u32,
    pub project: String,
    pub task: String,
    pub cmd: String,
    pub cwd: PathBuf,
    pub pid: i32,
    pub started: u64,
    pub port: Arc<Mutex<Option<u16>>>,
    pub log: Arc<Mutex<VecDeque<String>>>,
    pub exit: Option<i32>,
    child: Child,
}

impl Proc {
    pub fn port(&self) -> Option<u16> {
        self.port.lock().ok().and_then(|p| *p)
    }

    pub fn running(&self) -> bool {
        self.exit.is_none()
    }

    pub fn to_json(&self, lines: usize) -> Json {
        let log: Vec<Json> = self.log.lock().map(|l| l.iter().rev().take(lines).rev().map(|s| Json::str(s)).collect()).unwrap_or_default();
        Json::obj(vec![
            ("id", Json::Num(self.id as f64)),
            ("project", Json::str(&self.project)),
            ("task", Json::str(&self.task)),
            ("cmd", Json::str(&self.cmd)),
            ("cwd", Json::str(&self.cwd.to_string_lossy())),
            ("pid", Json::Num(self.pid as f64)),
            ("started", Json::Num(self.started as f64)),
            ("port", self.port().map_or(Json::Null, |p| Json::Num(p as f64))),
            ("status", Json::str(&match self.exit {
                None => "running".to_string(),
                Some(c) => format!("exited {c}"),
            })),
            ("log", Json::Arr(log)),
        ])
    }
}

#[derive(Default)]
pub struct Procs {
    pub list: Vec<Proc>,
    next: u32,
}

impl Procs {
    pub fn start(&mut self, project: &str, task: &str, cmd: &str, cwd: &Path) -> Result<u32, String> {
        use std::os::unix::process::CommandExt;
        if self.list.iter().any(|p| p.project == project && p.task == task && p.running()) {
            return Err(format!("`{task}` is already running for this project"));
        }
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("{cmd} 2>&1"))
            .current_dir(cwd)
            .env("PATH", child_path())
            .env("NO_COLOR", "1")
            // Linux: a low inotify limit (fs.inotify.max_user_watches) makes Next/webpack
            // dev servers die with ENOSPC. Polling watchers avoid the limit without sudo.
            .env("WATCHPACK_POLLING", "true")
            .env("CHOKIDAR_USEPOLLING", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("could not start `{cmd}`: {e}"))?;
        let pid = child.id() as i32;
        if let Ok(mut g) = GROUPS.lock() {
            g.push(pid);
        }
        let log = Arc::new(Mutex::new(VecDeque::new()));
        let port = Arc::new(Mutex::new(port_from_cmd(cmd)));
        if let Some(out) = child.stdout.take() {
            let (log, port) = (log.clone(), port.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(out);
                let mut buf = Vec::new();
                while matches!(r.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                    let line = strip_ansi(String::from_utf8_lossy(&buf).trim_end());
                    buf.clear();
                    if let Some(p) = port_from_line(&line) {
                        if let Ok(mut slot) = port.lock() {
                            *slot = Some(p);
                        }
                    }
                    if let Ok(mut l) = log.lock() {
                        if l.len() == LOG_CAP {
                            l.pop_front();
                        }
                        l.push_back(line);
                    }
                }
            });
        }
        self.next += 1;
        self.list.push(Proc { id: self.next, project: project.into(), task: task.into(), cmd: cmd.into(), cwd: cwd.into(), pid, started: crate::config::unix_now(), port, log, exit: None, child });
        Ok(self.next)
    }

    pub fn stop(&mut self, id: u32) -> bool {
        match self.list.iter_mut().find(|p| p.id == id && p.running()) {
            Some(p) => {
                kill_group(p.pid);
                true
            }
            None => false,
        }
    }

    /// Reap exited processes; returns (id, code) for newly finished ones.
    pub fn poll(&mut self) -> Vec<(u32, i32)> {
        let mut done = Vec::new();
        for p in self.list.iter_mut().filter(|p| p.exit.is_none()) {
            if let Ok(Some(s)) = p.child.try_wait() {
                let code = s.code().unwrap_or(-1);
                p.exit = Some(code);
                done.push((p.id, code));
                if let Ok(mut g) = GROUPS.lock() {
                    g.retain(|&x| x != p.pid);
                }
            }
        }
        // keep the last 12 finished entries
        let finished = self.list.iter().filter(|p| p.exit.is_some()).count();
        if finished > 12 {
            let mut drop = finished - 12;
            self.list.retain(|p| {
                if p.exit.is_some() && drop > 0 {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
        done
    }

    pub fn get(&self, id: u32) -> Option<&Proc> {
        self.list.iter().find(|p| p.id == id)
    }
}

/// `--allow-net=127.0.0.1:8788` or `--port 3000` / `--port=3000` in a task.
pub fn port_from_cmd(cmd: &str) -> Option<u16> {
    for (i, w) in cmd.split_whitespace().enumerate() {
        if let Some(rest) = w.strip_prefix("--allow-net=") {
            if let Some(p) = rest.split(',').find_map(|h| h.rsplit_once(':').and_then(|(_, p)| p.parse().ok())) {
                return Some(p);
            }
        }
        if let Some(p) = w.strip_prefix("--port=").and_then(|p| p.parse().ok()) {
            return Some(p);
        }
        if w == "--port" {
            if let Some(p) = cmd.split_whitespace().nth(i + 1).and_then(|p| p.parse().ok()) {
                return Some(p);
            }
        }
    }
    None
}

/// A dev server announcing itself: http://127.0.0.1:8788, localhost:5173…
pub fn port_from_line(line: &str) -> Option<u16> {
    for host in ["http://127.0.0.1:", "http://localhost:", "http://0.0.0.0:", "http://[::1]:", "http://[::]:"] {
        if let Some(i) = line.find(host) {
            let digits: String = line[i + host.len()..].chars().take_while(char::is_ascii_digit).collect();
            if let Ok(p) = digits.parse::<u16>() {
                if p > 0 {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Is something listening on 127.0.0.1:port?
pub fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(150)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_from_tasks_and_logs() {
        assert_eq!(port_from_cmd("deno task build && deno run --allow-net=127.0.0.1:8788 --allow-read=dist tools/serve.ts"), Some(8788));
        assert_eq!(port_from_cmd("vite --port 5174"), Some(5174));
        assert_eq!(port_from_cmd("vite --host"), None);
        assert_eq!(port_from_line("Listening on http://127.0.0.1:8788/"), Some(8788));
        assert_eq!(port_from_line("  ➜  Local:   http://localhost:5173/"), Some(5173));
        assert_eq!(port_from_line("no url here"), None);
    }

    #[test]
    fn start_logs_learns_port_and_stops() {
        let dir = std::env::temp_dir();
        let mut p = Procs::default();
        let id = p.start("project:t", "dev", "echo Listening on http://127.0.0.1:9311/; sleep 30", &dir).unwrap();
        assert!(p.start("project:t", "dev", "true", &dir).is_err(), "one instance per task");
        let t0 = std::time::Instant::now();
        while p.get(id).unwrap().port().is_none() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(p.get(id).unwrap().port(), Some(9311));
        assert!(p.stop(id));
        let t0 = std::time::Instant::now();
        while p.poll().is_empty() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!p.get(id).unwrap().running(), "SIGTERM to the group ends sh and sleep");
    }
}
