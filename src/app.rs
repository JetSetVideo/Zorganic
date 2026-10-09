//! App — the platform-agnostic state machine.
//!
//! Inputs arrive as `Key`, text, cursor coordinates or an `Action`; the app
//! mutates state, sets `dirty`, and emits `Effect`s that need the OS
//! (clipboard, quit). Nothing here knows about AppKit or pixels, which is
//! what lets the headless runner and the GUI share every code path.

use crate::config::{
    self, APP_VERSION, AppConfig, FONT_FAMILIES, FONT_SIZE_MAX, FONT_SIZE_MIN, InitOutcome, LINE_SPACING_MAX,
    LINE_SPACING_MIN, Paths,
};
use crate::editor::TextBuffer;
use crate::identity::HardwareAnchor;
use crate::sysinfo::SystemSpecs;
use crate::theme::{BG_PRESETS, Palette, Theme};
use std::io;

pub const WELCOME: &str = "Welcome to Maxnager.\n\nPhase 1 — The Atomic Root.\nType anywhere: this field is live.\n\n⌘= / ⌘−  size     ⌘] / ⌘[  line spacing\n⌘J typeface   ⌘B background   ⌘T theme   ⌘, settings";

pub const CARET_BLINK_S: f64 = 0.53;
pub const TOAST_S: f64 = 2.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    Tab,
}

impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "enter" | "return" => Key::Enter,
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "escape" | "esc" => Key::Escape,
            "tab" => Key::Tab,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    System,
    Identity,
    Help,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::General, Tab::System, Tab::Identity, Tab::Help];

    pub fn name(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::System => "System",
            Tab::Identity => "Identity",
            Tab::Help => "Help",
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// Every user-reachable operation. Each variant is bound to at least one
/// control or shortcut — enforced by the 3-click Gauntlet test.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    FontDown,
    FontUp,
    LineDown,
    LineUp,
    CycleFont,
    CycleBackground,
    SetBackground(u8),
    CycleTheme,
    SetTheme(Theme),
    ToggleSettings,
    OpenTab(Tab),
    ToggleHud,
    RegenerateSecret,
    CopySecret,
    ResetTypography,
    Save,
    Quit,
    /// Click inside the text field: the renderer resolves the caret first.
    FieldText,
    /// Click on panel chrome: swallowed so it never reaches the field below.
    PanelBlock,
}

impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        let (name, arg) = s.trim().split_once('=').map_or((s.trim(), ""), |(a, b)| (a.trim(), b.trim()));
        Some(match name {
            "FontDown" => Action::FontDown,
            "FontUp" => Action::FontUp,
            "LineDown" => Action::LineDown,
            "LineUp" => Action::LineUp,
            "CycleFont" => Action::CycleFont,
            "CycleBackground" => Action::CycleBackground,
            "SetBackground" => Action::SetBackground(arg.parse().ok().filter(|i: &u8| (*i as usize) < BG_PRESETS.len())?),
            "CycleTheme" => Action::CycleTheme,
            "SetTheme" => Action::SetTheme(Theme::parse(arg)?),
            "ToggleSettings" => Action::ToggleSettings,
            "OpenTab" => Action::OpenTab(Tab::parse(arg)?),
            "ToggleHud" => Action::ToggleHud,
            "RegenerateSecret" => Action::RegenerateSecret,
            "CopySecret" => Action::CopySecret,
            "ResetTypography" => Action::ResetTypography,
            "Save" => Action::Save,
            "Quit" => Action::Quit,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Quit,
    Copy(String),
    Paste,
}

/// Rectangle in points, top-left origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

/// Field geometry from the last frame (pixels), used to map clicks → caret.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldLayout {
    pub text_px: Rect,
    pub line_h_px: f32,
    /// Caret rectangle in points (IME candidate window anchor).
    pub caret_pt: Rect,
}

#[derive(Debug)]
pub struct Ui {
    pub settings_open: bool,
    pub tab: Tab,
    pub hover: Option<Action>,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub follow_caret: bool,
    pub focused: bool,
    pub blink_epoch: f64,
    pub caret_drawn: bool,
    pub toast: Option<(String, f64)>,
    pub field: FieldLayout,
    pub marked: String,
    zoom_acc: f32,
}

/// Fixed ring of recent frame times — no heap after construction.
#[derive(Debug)]
pub struct FrameStats {
    ring: [f32; 128],
    next: usize,
    len: usize,
    pub last_ms: f32,
    pub last_allocs: u64,
    pub frames: u64,
}

impl FrameStats {
    pub fn record(&mut self, ms: f32, allocs: u64) {
        self.ring[self.next] = ms;
        self.next = (self.next + 1) % self.ring.len();
        self.len = (self.len + 1).min(self.ring.len());
        self.last_ms = ms;
        self.last_allocs = allocs;
        self.frames += 1;
    }

    /// (p50, p99, max) over the window; sorts a stack copy.
    pub fn percentiles(&self) -> (f32, f32, f32) {
        if self.len == 0 {
            return (0.0, 0.0, 0.0);
        }
        let mut tmp = [0f32; 128];
        tmp[..self.len].copy_from_slice(&self.ring[..self.len]);
        let s = &mut tmp[..self.len];
        s.sort_unstable_by(f32::total_cmp);
        let at = |q: f32| s[((s.len() - 1) as f32 * q).round() as usize];
        (at(0.5), at(0.99), s[s.len() - 1])
    }
}

pub struct App {
    pub cfg: AppConfig,
    pub specs: SystemSpecs,
    pub paths: Paths,
    pub anchor: HardwareAnchor,
    pub buf: TextBuffer,
    pub ui: Ui,
    pub hits: Vec<Hit>,
    pub effects: Vec<Effect>,
    pub dirty: bool,
    pub stats: FrameStats,
    pub spec_rows: Vec<(&'static str, String)>,
    pub id_rows: Vec<(&'static str, String)>,
    pub init_outcome: InitOutcome,
    pub now: f64,
    pub persist: bool,
}

impl App {
    pub fn new(paths: Paths, specs: SystemSpecs, persist: bool) -> io::Result<App> {
        let anchor = HardwareAnchor::from_specs(&specs);
        let (cfg, outcome) = AppConfig::load_or_init(&paths, &anchor, persist)?;
        let doc = std::fs::read_to_string(&paths.document).unwrap_or_else(|_| WELCOME.to_string());
        let mut app = App {
            cfg,
            specs,
            paths,
            anchor,
            buf: TextBuffer::new(&doc),
            ui: Ui {
                settings_open: false,
                tab: Tab::General,
                hover: None,
                scroll_x: 0.0,
                scroll_y: 0.0,
                follow_caret: true,
                focused: false,
                blink_epoch: 0.0,
                caret_drawn: false,
                toast: None,
                field: FieldLayout::default(),
                marked: String::with_capacity(16),
                zoom_acc: 0.0,
            },
            hits: Vec::with_capacity(96),
            effects: Vec::with_capacity(8),
            dirty: true,
            stats: FrameStats { ring: [0.0; 128], next: 0, len: 0, last_ms: 0.0, last_allocs: 0, frames: 0 },
            spec_rows: Vec::new(),
            id_rows: Vec::new(),
            init_outcome: outcome.clone(),
            now: 0.0,
            persist,
        };
        app.refresh_rows();
        match outcome {
            InitOutcome::FirstInstall => app.toast("Welcome — Secret_ID minted for this machine".into()),
            InitOutcome::Upgraded { from } => app.toast(format!("Upgraded from v{from} to v{APP_VERSION}")),
            InitOutcome::Regenerated(why) => app.toast(format!("Secret_ID re-minted: {why}")),
            InitOutcome::Recovered { .. } => app.toast("Config was unreadable — backed up and reset".into()),
            InitOutcome::Loaded => {}
        }
        Ok(app)
    }

    pub fn palette(&self) -> Palette {
        self.cfg.theme.palette(self.cfg.background)
    }

    /// Rebuild the static Settings rows (only on identity / display change).
    pub fn refresh_rows(&mut self) {
        self.spec_rows = self.specs.rows();
        let c = &self.cfg;
        let build = if cfg!(debug_assertions) { "debug" } else { "release" };
        self.id_rows = vec![
            ("Version", format!("v{APP_VERSION} ({build})")),
            ("Secret_ID", c.secret_id.clone()),
            ("Digest", c.secret_digest.get(..32).unwrap_or("").to_string()),
            ("", c.secret_digest.get(32..).unwrap_or("").to_string()),
            ("HW anchor", c.hw_fingerprint.clone()),
            ("Minted", format!("v{} · {}", c.minted_version, config::format_utc(c.minted_unix))),
            ("Installed", config::format_utc(c.created_unix)),
            ("Launches", c.launch_count.to_string()),
        ];
    }

    pub fn toast(&mut self, msg: String) {
        self.ui.toast = Some((msg, self.now + TOAST_S));
        self.dirty = true;
    }

    fn persist_cfg(&mut self) {
        if self.persist {
            if let Err(e) = self.cfg.save(&self.paths) {
                self.toast(format!("Could not save settings: {e}"));
            }
        }
    }

    pub fn save_all(&mut self) -> io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        self.cfg.save(&self.paths)?;
        config::atomic_write(&self.paths.document, self.buf.text().as_bytes())
    }

    pub fn dispatch(&mut self, action: Action) {
        let c = &mut self.cfg;
        match action {
            Action::FontUp | Action::FontDown => {
                c.font_size = step_font(c.font_size, action == Action::FontUp);
                self.ui.follow_caret = true;
            }
            Action::LineUp | Action::LineDown => {
                let d = if action == Action::LineUp { 1.0 } else { -1.0 };
                c.line_spacing = (((c.line_spacing * 10.0).round() + d) / 10.0).clamp(LINE_SPACING_MIN, LINE_SPACING_MAX);
                self.ui.follow_caret = true;
            }
            Action::CycleFont => {
                let i = FONT_FAMILIES.iter().position(|f| *f == c.font_family).map_or(0, |i| (i + 1) % FONT_FAMILIES.len());
                c.font_family = FONT_FAMILIES[i].to_string();
            }
            Action::CycleBackground => {
                let i = BG_PRESETS.iter().position(|(_, bg)| *bg == c.background).map_or(0, |i| (i + 1) % BG_PRESETS.len());
                c.background = BG_PRESETS[i].1;
            }
            Action::SetBackground(i) => c.background = BG_PRESETS[(i as usize).min(BG_PRESETS.len() - 1)].1,
            Action::CycleTheme => c.theme = c.theme.next(),
            Action::SetTheme(t) => c.theme = t,
            Action::ToggleSettings => self.ui.settings_open = !self.ui.settings_open,
            Action::OpenTab(t) => {
                self.ui.settings_open = true;
                self.ui.tab = t;
            }
            Action::ToggleHud => c.show_hud = !c.show_hud,
            Action::RegenerateSecret => {
                let previous: String = c.secret_id.chars().take(8).collect();
                match c.regenerate_secret(&self.anchor) {
                    Ok(()) => {
                        self.refresh_rows();
                        self.toast(format!("New Secret_ID minted (was {previous}…)"));
                    }
                    Err(e) => self.toast(format!("Entropy source failed: {e}")),
                }
            }
            Action::CopySecret => {
                self.effects.push(Effect::Copy(c.secret_id.clone()));
                self.toast("Secret_ID copied to clipboard".into());
            }
            Action::ResetTypography => c.reset_typography(),
            Action::Save => match self.save_all() {
                Ok(()) if self.persist => self.toast("Saved".into()),
                Ok(()) => self.toast("Read-only session — nothing written".into()),
                Err(e) => self.toast(format!("Save failed: {e}")),
            },
            Action::Quit => self.effects.push(Effect::Quit),
            Action::FieldText => {
                self.ui.follow_caret = true;
                self.ui.blink_epoch = self.now;
            }
            Action::PanelBlock => return,
        }
        if matches!(
            action,
            Action::FontUp
                | Action::FontDown
                | Action::LineUp
                | Action::LineDown
                | Action::CycleFont
                | Action::CycleBackground
                | Action::SetBackground(_)
                | Action::CycleTheme
                | Action::SetTheme(_)
                | Action::ToggleHud
                | Action::RegenerateSecret
                | Action::ResetTypography
        ) {
            self.persist_cfg();
        }
        self.dirty = true;
    }

    fn edited(&mut self) {
        self.ui.follow_caret = true;
        self.ui.blink_epoch = self.now;
        self.dirty = true;
    }

    pub fn on_text(&mut self, s: &str) {
        if self.buf.insert_str(s) > 0 {
            self.edited();
        }
    }

    pub fn set_marked(&mut self, s: &str) {
        self.ui.marked.clear();
        self.ui.marked.push_str(s);
        self.dirty = true;
    }

    pub fn on_key(&mut self, key: Key, m: Mods) {
        let b = &mut self.buf;
        match key {
            Key::Enter => {
                b.insert_str("\n");
            }
            Key::Tab => {
                b.insert_str("    ");
            }
            Key::Backspace if m.cmd => {
                b.delete_to_line_start();
            }
            Key::Backspace if m.alt => {
                b.delete_word_left();
            }
            Key::Backspace => {
                b.backspace();
            }
            Key::Delete => {
                b.delete_forward();
            }
            Key::Left if m.cmd => b.line_home(),
            Key::Left if m.alt => b.word_left(),
            Key::Left => b.move_left(),
            Key::Right if m.cmd => b.line_end(),
            Key::Right if m.alt => b.word_right(),
            Key::Right => b.move_right(),
            Key::Up if m.cmd => b.doc_start(),
            Key::Up => b.move_vertical(-1),
            Key::Down if m.cmd => b.doc_end(),
            Key::Down => b.move_vertical(1),
            Key::Home => b.line_home(),
            Key::End => b.line_end(),
            Key::PageUp => b.move_vertical(-10),
            Key::PageDown => b.move_vertical(10),
            Key::Escape => {
                if self.ui.settings_open {
                    self.ui.settings_open = false;
                    self.dirty = true;
                }
                return;
            }
        }
        self.edited();
    }

    /// ⌘-shortcuts. `c` is the key with modifiers stripped (Shift kept).
    pub fn on_shortcut(&mut self, c: char, _m: Mods) {
        let action = match c.to_ascii_lowercase() {
            '=' | '+' => Action::FontUp,
            '-' | '_' => Action::FontDown,
            ']' => Action::LineUp,
            '[' => Action::LineDown,
            'j' => Action::CycleFont,
            'b' => Action::CycleBackground,
            't' => Action::CycleTheme,
            ',' => Action::ToggleSettings,
            'i' => Action::ToggleHud,
            's' => Action::Save,
            '0' => Action::ResetTypography,
            'q' | 'w' => Action::Quit,
            'c' => {
                self.effects.push(Effect::Copy(self.buf.text().to_string()));
                self.toast("Document copied to clipboard".into());
                return;
            }
            'v' => {
                self.effects.push(Effect::Paste);
                return;
            }
            _ => return,
        };
        self.dispatch(action);
    }

    /// Scroll deltas in pixels. ⌘+scroll zooms the type.
    pub fn on_scroll(&mut self, dx: f32, dy: f32, m: Mods) {
        if m.cmd {
            self.ui.zoom_acc += dy;
            while self.ui.zoom_acc.abs() >= 24.0 {
                let up = self.ui.zoom_acc > 0.0;
                self.ui.zoom_acc -= 24.0f32.copysign(self.ui.zoom_acc);
                self.dispatch(if up { Action::FontUp } else { Action::FontDown });
            }
            return;
        }
        self.ui.scroll_x = (self.ui.scroll_x - dx).max(0.0);
        self.ui.scroll_y = (self.ui.scroll_y - dy).max(0.0);
        self.dirty = true;
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().rev().find(|h| h.rect.contains(x, y)).map(|h| h.action)
    }

    /// Updates hover state; returns true when the cursor is over the text.
    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self.hit_test(x, y);
        if hit != self.ui.hover {
            self.ui.hover = hit;
            self.dirty = true;
        }
        hit == Some(Action::FieldText)
    }

    pub fn set_focused(&mut self, focused: bool) {
        if focused != self.ui.focused {
            self.ui.focused = focused;
            self.ui.blink_epoch = self.now;
            self.dirty = true;
        }
    }

    pub fn caret_on(&self) -> bool {
        self.ui.focused && ((self.now - self.ui.blink_epoch).max(0.0) / CARET_BLINK_S) as u64 % 2 == 0
    }

    /// Advance time; returns whether a redraw is needed.
    pub fn tick(&mut self, now: f64) -> bool {
        self.now = now;
        if self.ui.toast.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.ui.toast = None;
            self.dirty = true;
        }
        if self.caret_on() != self.ui.caret_drawn {
            self.dirty = true;
        }
        self.dirty
    }

    /// Seconds until something needs to change on screen (event-loop sleep).
    pub fn next_wake(&self, now: f64) -> f64 {
        if self.dirty {
            return 0.0;
        }
        let mut t = 30.0f64;
        if self.ui.focused {
            let phase = (now - self.ui.blink_epoch).max(0.0) / CARET_BLINK_S;
            t = t.min((phase.floor() + 1.0 - phase) * CARET_BLINK_S);
        }
        if let Some((_, until)) = &self.ui.toast {
            t = t.min(until - now);
        }
        t.max(0.001)
    }

    /// Persist window geometry, settings and the document.
    pub fn shutdown(&mut self, window_pt: Option<(u32, u32)>) -> io::Result<()> {
        if let Some((w, h)) = window_pt {
            self.cfg.window_w = w;
            self.cfg.window_h = h;
            self.cfg.sanitize();
        }
        self.save_all()
    }
}

pub fn step_font(size: f32, up: bool) -> f32 {
    let step = if size < 24.0 {
        1.0
    } else if size < 48.0 {
        2.0
    } else if size < 96.0 {
        4.0
    } else {
        8.0
    };
    let next = if up { size + step } else { size - step };
    next.round().clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::temp_paths;

    fn app() -> App {
        let specs = SystemSpecs { host_uuid: [3; 16], model: "T".into(), ..Default::default() };
        App::new(temp_paths("app"), specs, false).unwrap()
    }

    #[test]
    fn typography_actions_stay_in_bounds() {
        let mut a = app();
        for _ in 0..200 {
            a.dispatch(Action::FontUp);
            a.dispatch(Action::LineUp);
        }
        assert_eq!(a.cfg.font_size, FONT_SIZE_MAX);
        assert_eq!(a.cfg.line_spacing, LINE_SPACING_MAX);
        for _ in 0..400 {
            a.dispatch(Action::FontDown);
            a.dispatch(Action::LineDown);
        }
        assert_eq!(a.cfg.font_size, FONT_SIZE_MIN);
        assert_eq!(a.cfg.line_spacing, LINE_SPACING_MIN);
        a.dispatch(Action::ResetTypography);
        assert_eq!(a.cfg.font_size, config::DEFAULT_FONT_SIZE);
    }

    #[test]
    fn cycles_wrap_around() {
        let mut a = app();
        let (f, bg, t) = (a.cfg.font_family.clone(), a.cfg.background, a.cfg.theme);
        for _ in 0..FONT_FAMILIES.len() {
            a.dispatch(Action::CycleFont);
        }
        for _ in 0..BG_PRESETS.len() {
            a.dispatch(Action::CycleBackground);
        }
        for _ in 0..Theme::ALL.len() {
            a.dispatch(Action::CycleTheme);
        }
        assert_eq!((a.cfg.font_family.clone(), a.cfg.background, a.cfg.theme), (f, bg, t));
    }

    #[test]
    fn shortcuts_map_to_actions_and_effects() {
        let mut a = app();
        let m = Mods { cmd: true, ..Default::default() };
        let size = a.cfg.font_size;
        a.on_shortcut('=', m);
        assert!(a.cfg.font_size > size);
        a.on_shortcut(',', m);
        assert!(a.ui.settings_open);
        a.on_key(Key::Escape, Mods::default());
        assert!(!a.ui.settings_open);
        a.on_shortcut('v', m);
        a.on_shortcut('q', m);
        assert_eq!(a.effects, vec![Effect::Paste, Effect::Quit]);
    }

    #[test]
    fn regenerate_changes_secret_and_rows() {
        let mut a = app();
        let before = a.cfg.secret_id.clone();
        a.dispatch(Action::RegenerateSecret);
        assert_ne!(a.cfg.secret_id, before);
        assert_eq!(a.id_rows[1].1, a.cfg.secret_id);
    }

    #[test]
    fn blink_and_toast_scheduling() {
        let mut a = app();
        a.set_focused(true);
        a.tick(0.0);
        a.dirty = false;
        a.ui.caret_drawn = true;
        a.ui.toast = None;
        assert!((a.next_wake(0.0) - CARET_BLINK_S).abs() < 1e-9);
        assert!(a.tick(0.6), "caret phase flipped → redraw");
        a.toast("hi".into());
        a.dirty = false;
        a.ui.caret_drawn = a.caret_on();
        assert!(!a.tick(0.7));
        assert!(a.tick(0.7 + TOAST_S));
        assert!(a.ui.toast.is_none());
    }

    #[test]
    fn action_names_parse() {
        assert_eq!(Action::parse("SetTheme=Light"), Some(Action::SetTheme(Theme::Light)));
        assert_eq!(Action::parse("OpenTab=identity"), Some(Action::OpenTab(Tab::Identity)));
        assert_eq!(Action::parse("SetBackground=3"), Some(Action::SetBackground(3)));
        assert_eq!(Action::parse("SetBackground=99"), None);
        assert_eq!(Action::parse("Nope"), None);
    }

    #[test]
    fn frame_stats_percentiles() {
        let mut s = FrameStats { ring: [0.0; 128], next: 0, len: 0, last_ms: 0.0, last_allocs: 0, frames: 0 };
        for i in 1..=200 {
            s.record(i as f32, 0);
        }
        let (p50, p99, max) = s.percentiles();
        assert_eq!(max, 200.0);
        assert!(p50 > 130.0 && p50 < 140.0);
        assert!(p99 >= 198.0);
    }
}
