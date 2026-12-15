#![cfg_attr(not(target_os = "macos"), allow(unused_variables, unused_assignments, dead_code))]
//! `zorganic` — entry point and CLI modes.

use zorganic::app::App;
use zorganic::config::{APP_VERSION, Paths};
use zorganic::json::Json;
use zorganic::script;
use zorganic::sysinfo::SystemSpecs;
use zorganic::theme::Theme;
use std::path::PathBuf;

const USAGE: &str = "\
Zorganic — one window for files, agents, projects and the people and
machines that bind them.

USAGE:
  zorganic                          open the Zorganic window (everything in one app)
  zorganic --serve [--port N] [--open]   same app in a browser on http://127.0.0.1:7171
  zorganic --classic                the original software-rendered window only
  zorganic --specs                  print hardware profile + config (read-only)
  zorganic --snapshot OUT.png       render the spatial view offscreen, write PNG + JSON report
  zorganic --gui-snapshot OUT.png   same, through the classic window + event loop

OPTIONS:
  --script \"OPS\"      simulated input: type: key: cmd: click: dclick: drag: scroll: wait: act:
  --size WxH          snapshot size in points        (default 1280x800)
  --scale N           backing scale for --snapshot   (default 2)
  --theme NAME        dark | light | mono (session only)
  --bench N           steady-state frames to time    (default 240)
  --exit-after-ms N   GUI: quit after N ms
  --root DIR          index only DIR as a storage (default: Home, iCloud, cloud drives, volumes)
  --home DIR          data directory (else $ZORGANIC_HOME or ~/Library/Application Support/Zorganic)
  --version | --help";

fn main() {
    if let Err(e) = real_main() {
        eprintln!("zorganic: {e}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut mode = "app";
    let mut out: Option<PathBuf> = None;
    let mut script_src = String::new();
    let mut size = (1280u32, 800u32);
    let mut scale = 2.0f32;
    let mut theme: Option<Theme> = None;
    let mut bench = 240u32;
    let mut exit_after: Option<u64> = None;
    let mut home: Option<PathBuf> = None;
    let mut root: Option<PathBuf> = None;
    let mut port = zorganic::serve::DEFAULT_PORT;
    let mut open = false;

    while let Some(a) = args.next() {
        let mut val = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("zorganic v{APP_VERSION}");
                return Ok(());
            }
            "--specs" => mode = "specs",
            "--serve" => mode = "serve",
            "--classic" => mode = "gui",
            "--port" => port = val("--port")?.parse().map_err(|_| "bad --port")?,
            "--open" => open = true,
            "--snapshot" => {
                mode = "snapshot";
                out = Some(val("--snapshot")?.into());
            }
            "--gui-snapshot" => {
                mode = "gui";
                out = Some(val("--gui-snapshot")?.into());
            }
            "--script" => script_src = val("--script")?,
            "--size" => {
                let v = val("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size expects WxH")?;
                size = (w.parse().map_err(|_| "bad width")?, h.parse().map_err(|_| "bad height")?);
            }
            "--scale" => scale = val("--scale")?.parse().map_err(|_| "bad --scale")?,
            "--theme" => theme = Some(Theme::parse(&val("--theme")?).ok_or("unknown theme")?),
            "--bench" => bench = val("--bench")?.parse().map_err(|_| "bad --bench")?,
            "--exit-after-ms" => exit_after = Some(val("--exit-after-ms")?.parse().map_err(|_| "bad --exit-after-ms")?),
            "--home" => home = Some(val("--home")?.into()),
            "--root" => root = Some(val("--root")?.into()),
            // Finder passes -psn_* to bundled apps on older macOS.
            s if s.starts_with("-psn_") => {}
            other => return Err(format!("unknown argument {other:?}\n\n{USAGE}")),
        }
    }

    let explicit_home = home.is_some();
    let paths = match home {
        Some(h) => Paths::at(h),
        None => Paths::resolve().map_err(|e| e.to_string())?,
    };
    if mode == "serve" || mode == "app" {
        let root = match root {
            Some(r) => {
                let r = r.canonicalize().map_err(|e| format!("--root {}: {e}", r.display()))?;
                let name = r.file_name().map_or_else(|| "Root".to_string(), |n| n.to_string_lossy().into_owned());
                Some((name, r, zorganic::fsindex::Category::Storage))
            }
            None => None,
        };
        let paths = if explicit_home { paths } else { paths.migrate_legacy() };
        let opts = zorganic::serve::ServeOptions { port, open, root, paths, persist: true, native: mode == "app" };
        // Linux/other: no native webview — the unified app is served and opened in the browser.
        #[cfg(not(target_os = "macos"))]
        {
            let opts = zorganic::serve::ServeOptions { open: open || mode == "app", native: false, ..opts };
            return zorganic::serve::run(opts);
        }
        #[cfg(target_os = "macos")]
        if mode == "serve" {
            return zorganic::serve::run(opts);
        }
        #[cfg(target_os = "macos")]
        let _ = zorganic::serve::SNAPPER.set(zorganic::platform::macos::webview::snap_window);
        #[cfg(target_os = "macos")]
        zorganic::serve::install_signal_handlers();
        #[cfg(target_os = "macos")]
        let url = zorganic::serve::start_background(opts)?;
        #[cfg(target_os = "macos")]
        return zorganic::platform::macos::webview::run(&url, &format!("Zorganic — v{APP_VERSION}"), (1440.0, 900.0));
    }
    let ops = script::parse(&script_src)?;
    let specs = SystemSpecs::probe();
    // Only the interactive window writes to disk; automation is read-only.
    let persist = mode == "gui" && out.is_none() && ops.is_empty();
    // Pre-rename data (…/Application Support/Maxnager) moves once, and only
    // from the interactive window, so read-only runs never touch the disk.
    let paths = if persist && !explicit_home { paths.migrate_legacy() } else { paths };
    let mut app = match root {
        Some(r) => {
            let r = r.canonicalize().map_err(|e| format!("--root {}: {e}", r.display()))?;
            let name = r.file_name().map_or_else(|| "Root".to_string(), |n| n.to_string_lossy().into_owned());
            App::with_roots(paths, specs, persist, vec![(name, r, zorganic::fsindex::Category::Storage)])
        }
        None => App::new(paths, specs, persist),
    }
    .map_err(|e| format!("startup: {e}"))?;
    if let Some(t) = theme {
        app.cfg.theme = t;
    }

    match mode {
        "specs" => {
            let rows = app.spec_rows.iter().map(|(k, v)| (k.to_string(), Json::str(v))).collect();
            let report = Json::obj(vec![
                ("version", Json::str(APP_VERSION)),
                ("hardware", Json::Obj(rows)),
                ("config_path", Json::str(&app.paths.config.to_string_lossy())),
                ("config", app.cfg.to_json()),
            ]);
            print!("{}", report.to_pretty());
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        "snapshot" => Err("--snapshot needs the macOS renderer; on Linux use --serve".into()),
        #[cfg(not(target_os = "macos"))]
        _ => Err("the classic window is macOS-only; run `zorganic` (opens the browser app) or `zorganic --serve`".into()),
        #[cfg(target_os = "macos")]
        "snapshot" => {
            let opts = zorganic::headless::HeadlessOptions {
                width_pt: size.0,
                height_pt: size.1,
                scale,
                script: ops,
                out,
                bench_frames: bench,
            };
            let report = zorganic::headless::run(&mut app, &opts).map_err(|e| e.to_string())?;
            print!("{}", report.to_json().to_pretty());
            Ok(())
        }
        #[cfg(target_os = "macos")]
        _ => zorganic::platform::macos::window::run(
            app,
            zorganic::platform::macos::window::GuiOptions { script: ops, snapshot: out, exit_after_ms: exit_after },
        ),
    }
}
