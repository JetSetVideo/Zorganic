//! AppConfig — the settings primitive. One human-readable JSON file,
//! written atomically (tmp + rename) with 0600 permissions because it holds
//! the instance secret.

use crate::ai::AiConfig;
use crate::app::View;
use crate::identity::{self, HardwareAnchor};
use crate::shortcuts::{Layout, Shortcuts};
use crate::json::{self, Json};
use crate::theme::{Rgb, Theme};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CONFIG_SCHEMA: u32 = 1;

pub const FONT_FAMILIES: [&str; 6] = ["Helvetica Neue", "Avenir Next", "Georgia", "Menlo", "Baskerville", "Courier New"];
pub const DEFAULT_FAMILY: &str = "Helvetica Neue";
pub const DEFAULT_FONT_SIZE: f32 = 22.0;
pub const DEFAULT_LINE_SPACING: f32 = 1.4;
pub const FONT_SIZE_MIN: f32 = 8.0;
pub const FONT_SIZE_MAX: f32 = 144.0;
pub const LINE_SPACING_MIN: f32 = 0.8;
pub const LINE_SPACING_MAX: f32 = 3.0;

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub config: PathBuf,
    pub document: PathBuf,
    pub workspace: PathBuf,
    pub harness: PathBuf,
}

impl Paths {
    pub fn at(root: impl Into<PathBuf>) -> Paths {
        let root = root.into();
        Paths {
            config: root.join("config.json"),
            document: root.join("document.txt"),
            workspace: root.join("workspace.json"),
            harness: root.join("harness.json"),
            root,
        }
    }

    /// `$ZORGANIC_HOME` (or the legacy `$MAXNAGER_HOME`), else
    /// `~/Library/Application Support/Zorganic`. If only the pre-rename
    /// `…/Maxnager` directory exists, it is used read-only until
    /// [`Paths::migrate_legacy`] moves it (GUI mode only).
    pub fn resolve() -> io::Result<Paths> {
        if let Some(h) = env::var_os("ZORGANIC_HOME").or_else(|| env::var_os("MAXNAGER_HOME")) {
            return Ok(Paths::at(h));
        }
        let home = env::var_os("HOME").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        #[cfg(not(target_os = "macos"))]
        {
            let base = env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| Path::new(&home).join(".local/share"));
            return Ok(Paths::at(base.join("Zorganic")));
        }
        #[cfg(target_os = "macos")]
        {
            let support = Path::new(&home).join("Library/Application Support");
            let (new, old) = (support.join("Zorganic"), support.join("Maxnager"));
            Ok(Paths::at(if !new.exists() && old.is_dir() { old } else { new }))
        }
    }

    /// One-time move of the pre-rename data directory
    /// (`…/Application Support/Maxnager` → `…/Zorganic`). Returns the paths to
    /// use afterwards. Never overwrites an existing Zorganic directory.
    pub fn migrate_legacy(self) -> Paths {
        let Some(parent) = self.root.parent() else { return self };
        if self.root.file_name().and_then(|n| n.to_str()) != Some("Maxnager") {
            return self;
        }
        let new = parent.join("Zorganic");
        if new.exists() {
            return self;
        }
        match fs::rename(&self.root, &new) {
            Ok(()) => {
                eprintln!("zorganic: moved data directory {} → {}", self.root.display(), new.display());
                Paths::at(new)
            }
            Err(e) => {
                eprintln!("zorganic: could not move legacy data directory ({e}); using it in place");
                self
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InitOutcome {
    FirstInstall,
    Loaded,
    Upgraded { from: String },
    Regenerated(&'static str),
    Recovered { backup: PathBuf },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppConfig {
    pub schema: u32,
    pub app_version: String,
    pub secret_id: String,
    pub secret_digest: String,
    pub hw_fingerprint: String,
    pub minted_version: String,
    pub minted_unix: u64,
    pub created_unix: u64,
    pub launch_count: u64,
    pub theme: Theme,
    pub background: Option<Rgb>,
    pub font_family: String,
    pub font_size: f32,
    pub line_spacing: f32,
    pub window_w: u32,
    pub window_h: u32,
    pub show_hud: bool,
    pub shortcuts: Shortcuts,
    /// Re-pick the shortcut preset from the active keyboard layout at launch.
    pub keyboard_auto: bool,
    pub ai: AiConfig,
    pub view: View,
    pub show_hidden: bool,
}

impl AppConfig {
    /// A brand-new config with a freshly minted Secret_ID.
    pub fn fresh(anchor: &HardwareAnchor) -> io::Result<AppConfig> {
        let now = unix_now();
        let mut c = AppConfig {
            schema: CONFIG_SCHEMA,
            app_version: APP_VERSION.to_string(),
            secret_id: String::new(),
            secret_digest: String::new(),
            hw_fingerprint: String::new(),
            minted_version: String::new(),
            minted_unix: 0,
            created_unix: now,
            launch_count: 0,
            theme: Theme::Dark,
            background: None,
            font_family: DEFAULT_FAMILY.to_string(),
            font_size: DEFAULT_FONT_SIZE,
            line_spacing: DEFAULT_LINE_SPACING,
            window_w: 1180,
            window_h: 760,
            show_hud: false,
            shortcuts: Shortcuts::defaults(Layout::Qwerty),
            keyboard_auto: true,
            ai: AiConfig::default(),
            view: View::Carousel,
            show_hidden: false,
        };
        c.regenerate_secret(anchor)?;
        Ok(c)
    }

    pub fn regenerate_secret(&mut self, anchor: &HardwareAnchor) -> io::Result<()> {
        let sid = identity::mint(anchor, APP_VERSION)?;
        self.secret_id = sid.uuid;
        self.secret_digest = sid.digest_hex;
        self.hw_fingerprint = anchor.fingerprint();
        self.minted_version = APP_VERSION.to_string();
        self.minted_unix = unix_now();
        Ok(())
    }

    pub fn reset_typography(&mut self) {
        self.font_family = DEFAULT_FAMILY.to_string();
        self.font_size = DEFAULT_FONT_SIZE;
        self.line_spacing = DEFAULT_LINE_SPACING;
    }

    /// Clamp every user-editable value into its legal range.
    pub fn sanitize(&mut self) {
        let fs = if self.font_size.is_finite() { self.font_size } else { DEFAULT_FONT_SIZE };
        self.font_size = fs.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        let ls = if self.line_spacing.is_finite() { self.line_spacing } else { DEFAULT_LINE_SPACING };
        self.line_spacing = ls.clamp(LINE_SPACING_MIN, LINE_SPACING_MAX);
        self.window_w = self.window_w.clamp(760, 16384);
        self.window_h = self.window_h.clamp(440, 16384);
        if self.font_family.trim().is_empty() || self.font_family.len() > 128 {
            self.font_family = DEFAULT_FAMILY.to_string();
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("schema", Json::Num(self.schema as f64)),
            ("app_version", Json::str(&self.app_version)),
            (
                "identity",
                Json::obj(vec![
                    ("secret_id", Json::str(&self.secret_id)),
                    ("secret_digest", Json::str(&self.secret_digest)),
                    ("hw_fingerprint", Json::str(&self.hw_fingerprint)),
                    ("minted_version", Json::str(&self.minted_version)),
                    ("minted_unix", Json::Num(self.minted_unix as f64)),
                    ("created_unix", Json::Num(self.created_unix as f64)),
                    ("launch_count", Json::Num(self.launch_count as f64)),
                ]),
            ),
            (
                "display",
                Json::obj(vec![
                    ("theme", Json::str(self.theme.name())),
                    ("background", self.background.map_or(Json::str("theme"), |c| Json::Str(c.to_hex()))),
                    ("font_family", Json::str(&self.font_family)),
                    ("font_size", Json::Num(round2(self.font_size))),
                    ("line_spacing", Json::Num(round2(self.line_spacing))),
                    ("window_w", Json::Num(self.window_w as f64)),
                    ("window_h", Json::Num(self.window_h as f64)),
                    ("show_hud", Json::Bool(self.show_hud)),
                ]),
            ),
            (
                "explorer",
                Json::obj(vec![("view", Json::str(self.view.id())), ("show_hidden", Json::Bool(self.show_hidden))]),
            ),
            (
                "keyboard",
                Json::obj(vec![("auto_detect", Json::Bool(self.keyboard_auto)), ("shortcuts", self.shortcuts.to_json())]),
            ),
            ("ai", self.ai.to_json()),
        ])
    }

    /// Lenient decode: unknown keys are ignored, missing ones take defaults,
    /// then values are sanitized. Only a non-object root is an error.
    pub fn from_json(j: &Json) -> Result<AppConfig, String> {
        if !matches!(j, Json::Obj(_)) {
            return Err("config root is not an object".into());
        }
        let null = Json::Null;
        let id = j.get("identity").unwrap_or(&null);
        let d = j.get("display").unwrap_or(&null);
        let s = |o: &Json, k: &str| o.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let n = |o: &Json, k: &str, def: f64| o.get(k).and_then(Json::as_f64).unwrap_or(def);
        let mut c = AppConfig {
            schema: n(j, "schema", CONFIG_SCHEMA as f64) as u32,
            app_version: s(j, "app_version"),
            secret_id: s(id, "secret_id"),
            secret_digest: s(id, "secret_digest"),
            hw_fingerprint: s(id, "hw_fingerprint"),
            minted_version: s(id, "minted_version"),
            minted_unix: n(id, "minted_unix", 0.0) as u64,
            created_unix: n(id, "created_unix", 0.0) as u64,
            launch_count: n(id, "launch_count", 0.0) as u64,
            theme: d.get("theme").and_then(Json::as_str).and_then(Theme::parse).unwrap_or(Theme::Dark),
            background: d.get("background").and_then(Json::as_str).and_then(Rgb::parse_hex),
            font_family: d.get("font_family").and_then(Json::as_str).unwrap_or(DEFAULT_FAMILY).to_string(),
            font_size: n(d, "font_size", DEFAULT_FONT_SIZE as f64) as f32,
            line_spacing: n(d, "line_spacing", DEFAULT_LINE_SPACING as f64) as f32,
            window_w: n(d, "window_w", 1180.0) as u32,
            window_h: n(d, "window_h", 760.0) as u32,
            show_hud: d.get("show_hud").and_then(Json::as_bool).unwrap_or(false),
            shortcuts: j
                .get("keyboard")
                .and_then(|k| k.get("shortcuts"))
                .and_then(Shortcuts::from_json)
                .unwrap_or_else(|| Shortcuts::defaults(Layout::Qwerty)),
            keyboard_auto: j.get("keyboard").and_then(|k| k.get("auto_detect")).and_then(Json::as_bool).unwrap_or(true),
            ai: j.get("ai").map(AiConfig::from_json).unwrap_or_default(),
            view: j.get("explorer").and_then(|e| e.get("view")).and_then(Json::as_str).and_then(View::parse).unwrap_or(View::Carousel),
            show_hidden: j.get("explorer").and_then(|e| e.get("show_hidden")).and_then(Json::as_bool).unwrap_or(false),
        };
        c.sanitize();
        Ok(c)
    }

    /// Boot sequence for the settings store. With `persist == false` the
    /// disk is only read, never written (headless snapshots, tests).
    pub fn load_or_init(paths: &Paths, anchor: &HardwareAnchor, persist: bool) -> io::Result<(AppConfig, InitOutcome)> {
        let text = match fs::read_to_string(&paths.config) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut c = AppConfig::fresh(anchor)?;
                c.launch_count = 1;
                if persist {
                    c.save(paths)?;
                }
                return Ok((c, InitOutcome::FirstInstall));
            }
            Err(e) => return Err(e),
        };
        let parsed = json::parse(&text).map_err(|e| e.to_string()).and_then(|j| AppConfig::from_json(&j));
        let mut c = match parsed {
            Ok(c) => c,
            Err(_) => {
                let backup = paths.root.join(format!("config.corrupt-{}.json", unix_now()));
                let mut c = AppConfig::fresh(anchor)?;
                c.launch_count = 1;
                if persist {
                    fs::rename(&paths.config, &backup)?;
                    c.save(paths)?;
                }
                return Ok((c, InitOutcome::Recovered { backup }));
            }
        };
        let mut outcome = InitOutcome::Loaded;
        if c.app_version != APP_VERSION {
            outcome = InitOutcome::Upgraded { from: std::mem::replace(&mut c.app_version, APP_VERSION.to_string()) };
        }
        let well_formed = c.secret_id.len() == 36 && c.secret_digest.len() == 64;
        if !well_formed {
            c.regenerate_secret(anchor)?;
            outcome = InitOutcome::Regenerated("secret missing or malformed");
        } else if c.hw_fingerprint != anchor.fingerprint() {
            c.regenerate_secret(anchor)?;
            outcome = InitOutcome::Regenerated("hardware anchor changed");
        }
        c.schema = CONFIG_SCHEMA;
        c.launch_count += 1;
        if persist {
            c.save(paths)?;
        }
        Ok((c, outcome))
    }

    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        atomic_write(&paths.config, self.to_json().to_pretty().as_bytes())
    }
}

fn round2(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

/// Write-then-rename so a crash never leaves a half-written file. 0600.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `YYYY-MM-DD HH:MM UTC` without a date library (Hinnant's civil_from_days).
/// Implements Display, so it formats straight into stack buffers.
pub struct Utc(pub u64);

impl std::fmt::Display for Utc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let unix = self.0;
        let days = (unix / 86_400) as i64;
        let secs = unix % 86_400;
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
        write!(f, "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", secs / 3600, (secs / 60) % 60)
    }
}

pub fn format_utc(unix: u64) -> String {
    Utc(unix).to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    pub fn temp_paths(tag: &str) -> Paths {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = env::temp_dir().join(format!(
            "zorganic-test-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        Paths::at(dir)
    }

    pub fn anchor() -> HardwareAnchor {
        HardwareAnchor { host_uuid: [9; 16], model: "TestMac1,1".into(), cpu_brand: "Test CPU".into() }
    }

    #[test]
    fn legacy_data_dir_moves_once_and_never_clobbers() {
        let base = temp_paths("legacy").root;
        let old = base.join("Maxnager");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("document.txt"), "kept").unwrap();
        let moved = Paths::at(&old).migrate_legacy();
        assert_eq!(moved.root, base.join("Zorganic"));
        assert_eq!(fs::read_to_string(moved.document).unwrap(), "kept");
        assert!(!old.exists());
        // A second legacy dir next to an existing Zorganic dir is left alone.
        fs::create_dir_all(&old).unwrap();
        assert_eq!(Paths::at(&old).migrate_legacy().root, old);
        // Non-legacy directories are never renamed.
        assert_eq!(Paths::at(base.join("Other")).migrate_legacy().root, base.join("Other"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn json_roundtrip_is_lossless() {
        let mut c = AppConfig::fresh(&anchor()).unwrap();
        c.background = Some(Rgb::hex(0x0B1020));
        c.theme = Theme::Mono;
        c.view = View::Globe;
        c.shortcuts = Shortcuts::defaults(Layout::Azerty);
        c.ai.set_provider(crate::ai::Provider::Anthropic);
        c.font_size = 31.0;
        c.line_spacing = 1.75;
        let back = AppConfig::from_json(&json::parse(&c.to_json().to_pretty()).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn sanitize_clamps_hostile_values() {
        let j = json::parse(r#"{"display":{"font_size":9999,"line_spacing":-4,"window_w":1,"font_family":""}}"#).unwrap();
        let c = AppConfig::from_json(&j).unwrap();
        assert_eq!(c.font_size, FONT_SIZE_MAX);
        assert_eq!(c.line_spacing, LINE_SPACING_MIN);
        assert_eq!(c.window_w, 760);
        assert_eq!(c.font_family, DEFAULT_FAMILY);
        assert!(AppConfig::from_json(&Json::Num(1.0)).is_err());
    }

    #[test]
    fn lifecycle_first_install_reload_move_corrupt() {
        let p = temp_paths("lifecycle");
        let (c1, o1) = AppConfig::load_or_init(&p, &anchor(), true).unwrap();
        assert_eq!(o1, InitOutcome::FirstInstall);
        assert_eq!(c1.launch_count, 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&p.config).unwrap().permissions().mode() & 0o777, 0o600);
        }

        let (c2, o2) = AppConfig::load_or_init(&p, &anchor(), true).unwrap();
        assert_eq!(o2, InitOutcome::Loaded);
        assert_eq!(c2.secret_id, c1.secret_id, "secret is stable across launches");
        assert_eq!(c2.launch_count, 2);

        let mut moved = anchor();
        moved.model = "OtherMac9,9".into();
        let (c3, o3) = AppConfig::load_or_init(&p, &moved, true).unwrap();
        assert_eq!(o3, InitOutcome::Regenerated("hardware anchor changed"));
        assert_ne!(c3.secret_id, c1.secret_id);

        fs::write(&p.config, "{ not json").unwrap();
        let (_, o4) = AppConfig::load_or_init(&p, &moved, true).unwrap();
        match o4 {
            InitOutcome::Recovered { backup } => assert!(backup.exists()),
            other => panic!("expected recovery, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&p.root);
    }

    #[test]
    fn read_only_mode_never_writes() {
        let p = temp_paths("readonly");
        let (_, o) = AppConfig::load_or_init(&p, &anchor(), false).unwrap();
        assert_eq!(o, InitOutcome::FirstInstall);
        assert!(!p.root.exists());
    }

    #[test]
    fn utc_formatting() {
        assert_eq!(format_utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(format_utc(1_791_547_200), "2026-10-09 12:00 UTC");
    }
}
