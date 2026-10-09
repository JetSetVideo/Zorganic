//! The Gauntlet — Phase 1 double-agent verification, automated.
//!
//! Agent-Tester-Automated: property & boundary checks (zero hot-path allocs,
//! frame budget, memory bound O(visible lines)).
//! Agent-Tester-VisualUX: simulated cursor clicks located through the hit
//! list, pixel assertions on rendered frames, and the 3-Click Law proven by
//! breadth-first search over every clickable surface.
#![cfg(target_os = "macos")]

use maxnager::alloc_count::thread_allocations;
use maxnager::app::{Action, App, Tab};
use maxnager::config::Paths;
use maxnager::platform::macos::gfx::Gfx;
use maxnager::render;
use maxnager::sysinfo::SystemSpecs;
use maxnager::theme::Theme;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

const W: f32 = 1280.0;
const H: f32 = 800.0;
const S: f32 = 2.0;

fn boot() -> (App, Gfx) {
    static N: AtomicU32 = AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!("maxnager-gauntlet-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let mut app = App::new(Paths::at(root), SystemSpecs::probe(), false).expect("boot");
    app.ui.toast = None;
    app.set_focused(true);
    let mut g = Gfx::new((W * S) as usize, (H * S) as usize, S);
    render::frame(&mut app, &mut g);
    (app, g)
}

/// VisualUX agent: find a control on screen the way a human would — by
/// what it does — and return the point to click.
fn locate(app: &App, a: Action) -> (f32, f32) {
    let h = app.hits.iter().rev().find(|h| h.action == a).unwrap_or_else(|| panic!("{a:?} not on screen"));
    (h.rect.x + h.rect.w * 0.5, h.rect.y + h.rect.h * 0.5)
}

fn click(app: &mut App, g: &mut Gfx, a: Action) {
    let (x, y) = locate(app, a);
    render::click(app, g, x, y);
    render::frame(app, g);
}

fn pixel(g: &Gfx, x_pt: f32, y_pt: f32) -> u32 {
    let (x, y) = ((x_pt * S) as usize, (y_pt * S) as usize);
    g.pixels()[y * g.width() + x]
}

#[test]
fn gauntlet_steady_state_frames_allocate_nothing() {
    let (mut app, mut g) = boot();
    app.cfg.show_hud = true;
    for state in [None, Some(Tab::General), Some(Tab::System), Some(Tab::Identity), Some(Tab::Help)] {
        app.ui.settings_open = state.is_some();
        if let Some(t) = state {
            app.ui.tab = t;
        }
        render::frame(&mut app, &mut g); // warm label / line caches
        let before = thread_allocations();
        for _ in 0..30 {
            app.dirty = true;
            render::frame(&mut app, &mut g);
        }
        assert_eq!(thread_allocations() - before, 0, "allocations on the hot path in {state:?}");
        assert_eq!(app.stats.last_allocs, 0);
    }
}

#[test]
fn gauntlet_three_click_law() {
    let (mut app, mut g) = boot();
    // State = (settings open?, tab). Edges = navigation clicks.
    let mut depth: HashMap<String, u32> = HashMap::new();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([((false, Tab::General), 0u32)]);
    while let Some(((open, tab), d)) = queue.pop_front() {
        if !seen.insert((open, tab as u8)) {
            continue;
        }
        app.ui.settings_open = open;
        app.ui.tab = tab;
        render::frame(&mut app, &mut g);
        for hit in app.hits.clone() {
            let key = format!("{:?}", hit.action);
            let e = depth.entry(key).or_insert(d + 1);
            *e = (*e).min(d + 1);
            let next = match hit.action {
                Action::ToggleSettings => Some((!open, tab)),
                Action::OpenTab(t) => Some((true, t)),
                _ => None,
            };
            if let Some(n) = next {
                queue.push_back((n, d + 1));
            }
        }
    }
    let at = |a: Action| *depth.get(&format!("{a:?}")).unwrap_or_else(|| panic!("{a:?} unreachable by cursor"));
    // Primary surface — 1 click.
    for a in [Action::FontUp, Action::FontDown, Action::LineUp, Action::LineDown, Action::CycleFont, Action::CycleBackground, Action::CycleTheme, Action::ToggleSettings, Action::OpenTab(Tab::Help)] {
        assert_eq!(at(a), 1, "{a:?} must be primary");
    }
    // Secondary surface — 2 clicks.
    for a in [Action::OpenTab(Tab::System), Action::OpenTab(Tab::Identity), Action::SetTheme(Theme::Light), Action::SetBackground(4), Action::ToggleHud, Action::ResetTypography, Action::Save] {
        assert_eq!(at(a), 2, "{a:?} must be secondary");
    }
    // Tertiary surface — 3 clicks, by design not fewer.
    assert_eq!(at(Action::RegenerateSecret), 3);
    assert_eq!(at(Action::CopySecret), 3);
    for (a, d) in &depth {
        assert!(*d <= 3, "{a} needs {d} clicks");
    }
}

#[test]
fn gauntlet_cursor_regenerates_secret_in_three_clicks() {
    let (mut app, mut g) = boot();
    let before = app.cfg.secret_id.clone();
    click(&mut app, &mut g, Action::ToggleSettings);
    assert!(app.ui.settings_open);
    click(&mut app, &mut g, Action::OpenTab(Tab::Identity));
    assert_eq!(app.ui.tab, Tab::Identity);
    click(&mut app, &mut g, Action::RegenerateSecret);
    assert_ne!(app.cfg.secret_id, before);
    assert!(app.ui.toast.as_ref().unwrap().0.contains("New Secret_ID"));
}

#[test]
fn gauntlet_cursor_places_caret_and_types() {
    let (mut app, mut g) = boot();
    // Click the very start of line 0 inside the field.
    let f = app.ui.field;
    let (x, y) = ((f.text_px.x + 1.0) / S, (f.text_px.y + f.line_h_px * 0.5) / S);
    render::click(&mut app, &mut g, x, y);
    assert_eq!(app.buf.cursor_line_col(), (0, 0));
    app.on_text(">> ");
    render::frame(&mut app, &mut g);
    assert!(app.buf.line(0).starts_with(">> Welcome"));
    // Click line 2 well past its end → caret clamps to end of that line.
    let y2 = (f.text_px.y + f.line_h_px * 2.5) / S;
    render::click(&mut app, &mut g, x + 600.0, y2);
    let (l, c) = app.buf.cursor_line_col();
    assert_eq!((l, c), (2, app.buf.line(2).len()));
    // Hover over the field reports text-cursor territory.
    assert!(app.on_mouse_move(x + 10.0, y));
    assert!(!app.on_mouse_move(5.0, 5.0));
}

#[test]
fn gauntlet_pixels_follow_60_30_10_and_theme_switch() {
    let (mut app, mut g) = boot();
    let dark = app.palette();
    assert_eq!(pixel(&g, 600.0, 4.0), dark.secondary.argb(), "toolbar = secondary (30%)");
    assert_eq!(pixel(&g, 4.0, 300.0), dark.primary.argb(), "canvas = primary (60%)");
    assert_eq!(pixel(&g, 600.0, H - 4.0), dark.secondary.argb(), "status bar = secondary");
    let c = app.ui.field.caret_pt;
    assert_eq!(pixel(&g, c.x + 0.5, c.y + c.h * 0.5), dark.caret.argb(), "caret = tertiary (10%)");

    // Coverage check: primary dominates, accent stays a highlight.
    let px = g.pixels();
    let share = |rgb: u32| px.iter().filter(|&&p| p == rgb).count() as f32 / px.len() as f32;
    assert!(share(dark.primary.argb()) > 0.45, "primary share {}", share(dark.primary.argb()));
    assert!(share(dark.caret.argb()) < 0.10);

    click(&mut app, &mut g, Action::CycleTheme);
    assert_eq!(app.cfg.theme, Theme::Light);
    assert_eq!(pixel(&g, 4.0, 300.0), Theme::Light.palette(None).primary.argb());
    click(&mut app, &mut g, Action::CycleBackground);
    let bg = app.cfg.background.expect("custom background set");
    assert_eq!(pixel(&g, 4.0, 300.0), bg.argb());
}

#[test]
fn gauntlet_frame_budget_and_memory_bound() {
    let (mut app, mut g) = boot();
    // 20k-line document: shaping must stay O(visible), not O(document).
    let big: String = (0..20_000).map(|i| format!("line {i} — the quick brown fox\n")).collect();
    app.on_text(&big);
    render::frame(&mut app, &mut g);
    let resident = g.doc_lines_resident();
    assert!(resident < 64, "{resident} lines shaped for a 20k-line doc");

    let mut times = Vec::with_capacity(120);
    for _ in 0..120 {
        app.dirty = true;
        let t = Instant::now();
        render::frame(&mut app, &mut g);
        times.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    times.sort_by(f32::total_cmp);
    let p50 = times[60];
    let budget = if cfg!(debug_assertions) { 60.0 } else { app.specs.tier().frame_budget_ms() };
    eprintln!("frame p50 {p50:.2} ms (budget {budget} ms, {} build)", if cfg!(debug_assertions) { "debug" } else { "release" });
    assert!(p50 < budget, "p50 {p50:.2} ms over budget {budget} ms");
}
