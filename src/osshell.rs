//! Portable OS shell actions (open / reveal / terminal / launch).
//! macOS delegates to `platform::macos::shell`; Linux uses xdg-open and the
//! first terminal emulator found. Arguments go as argv, never through `sh -c`
//! except the agent command line itself, which the user configured.

use std::path::Path;

#[cfg(target_os = "macos")]
pub use crate::platform::macos::shell::{launch, open, reveal, terminal};

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::Path;
    use std::process::{Command, Stdio};

    fn spawn(cmd: &mut Command) {
        let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }

    pub fn open(p: &Path) {
        spawn(Command::new("xdg-open").arg(p));
    }

    /// Reveal = open the parent folder (with the item selected when Nautilus is present).
    pub fn reveal(p: &Path) {
        if which("nautilus") {
            spawn(Command::new("nautilus").arg("--select").arg(p));
        } else {
            let dir = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
            spawn(Command::new("xdg-open").arg(dir));
        }
    }

    pub(crate) fn which(bin: &str) -> bool {
        std::env::var_os("PATH")
            .map(|ps| std::env::split_paths(&ps).any(|d| d.join(bin).is_file()))
            .unwrap_or(false)
    }

    fn term() -> Option<&'static str> {
        ["gnome-terminal", "kgx", "konsole", "xfce4-terminal", "x-terminal-emulator", "xterm"].into_iter().find(|t| which(t))
    }

    pub fn terminal(dir: &Path) {
        match term() {
            Some("gnome-terminal") => spawn(Command::new("gnome-terminal").arg(format!("--working-directory={}", dir.display()))),
            Some(t) => spawn(Command::new(t).current_dir(dir)),
            None => {}
        }
    }

    /// Open a terminal at `dir` running `command` (the agent); keeps the shell open afterwards.
    pub fn launch(dir: &Path, command: &str) -> Result<(), String> {
        let t = term().ok_or("no terminal emulator found")?;
        let line = format!("{command}; exec bash");
        let mut c = Command::new(t);
        c.current_dir(dir);
        if t == "gnome-terminal" {
            c.args(["--", "bash", "-lc", &line]);
        } else {
            c.args(["-e", "bash", "-lc", &line]);
        }
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "macos"))]
pub use imp::{launch, open, reveal, terminal};

/// Open a URL or path with the desktop's default handler.
pub fn open_url(u: &str) {
    #[cfg(target_os = "macos")]
    let bin = "/usr/bin/open";
    #[cfg(not(target_os = "macos"))]
    let bin = "xdg-open";
    let _ = std::process::Command::new(bin).arg(u).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    let _ = Path::new(u);
}
