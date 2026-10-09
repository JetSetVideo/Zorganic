//! OS operations on nodes: open, reveal in Finder, Terminal, agent launch.
//! Uses the system `open` / `osascript` tools; arguments are passed as argv
//! (never through a shell), and AppleScript strings are escaped.

use std::path::Path;
use std::process::{Command, Stdio};

fn spawn(cmd: &mut Command) {
    let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

pub fn open(p: &Path) {
    spawn(Command::new("/usr/bin/open").arg(p));
}

pub fn reveal(p: &Path) {
    spawn(Command::new("/usr/bin/open").arg("-R").arg(p));
}

pub fn terminal(dir: &Path) {
    spawn(Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(dir));
}

/// POSIX single-quote a string for the shell Terminal runs.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Open a Terminal window at `dir` running `command` (the agent).
pub fn launch(dir: &Path, command: &str) -> Result<(), String> {
    let line = format!("cd {} && {}", sh_quote(&dir.to_string_lossy()), command);
    let script = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", applescript_string(&line));
    Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_survives_hostile_paths() {
        assert_eq!(sh_quote("/tmp/it's"), r"'/tmp/it'\''s'");
        assert_eq!(applescript_string(r#"say "hi" \ bye"#), r#""say \"hi\" \\ bye""#);
    }
}
