//! Immediate-mode renderer — chrome, panels and dispatch to the spatial
//! scenes in `scene.rs`. Every frame redraws everything and rebuilds the hit
//! list that mouse input is resolved against.
//!
//! 3-Click Utility Law:
//!   1 click  — toolbar: views, search, back/up, theme, Agents, Settings;
//!              any node in any view (select), inspector actions
//!   2 clicks — panel tabs, agent rows & rights, assignment, set operators
//!   3 clicks — Settings › Identity › Regenerate, Settings › Shortcuts › Rebind,
//!              Agents › Harness › Export / Unassign

use crate::agents::RIGHTS;
use crate::alloc_count;
use crate::app::{Action, AgentTab, App, Effect, Field, Focus, Hit, Panel, Rect, Tab, View};
use crate::config::APP_VERSION;
use crate::platform::macos::gfx::{FontSlot, Gfx, Line};
use crate::scene;
use crate::script::ScriptOp;
use crate::shortcuts::{BINDABLE, Layout};
use crate::stackstr::{self, StackStr};
use crate::theme::{BG_PRESETS, Palette, Rgb, Theme, contrast};
use std::fmt::Write as _;
use std::time::Instant;

pub const TOOLBAR_H: f32 = 52.0;
pub const STATUS_H: f32 = 30.0;
pub const SIDE_W: f32 = 404.0;
pub const BTN_H: f32 = 28.0;
pub const FIELD_PAD: f32 = 28.0;
pub const MAX_FIELD_W: f32 = 860.0;

/// Per-frame drawing context: gfx + hit list + palette + hover.
pub struct Cx<'a> {
    pub g: &'a mut Gfx,
    pub hits: &'a mut Vec<Hit>,
    pub pal: Palette,
    pub s: f32,
    pub hover: Option<Action>,
}

impl Cx<'_> {
    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, action: Action) {
        self.hits.push(Hit { rect: Rect { x, y, w, h }, action });
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: f32) {
        let s = self.s;
        self.g.fill_rect(x * s, y * s, w * s, h * s, c, a);
    }

    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32) {
        let s = self.s;
        self.g.fill_round_rect(x * s, y * s, w * s, h * s, r * s, c, a);
    }

    pub fn baseline(&self, slot: FontSlot, top_px: f32, h_px: f32) -> f32 {
        let (a, d) = self.g.metrics(slot);
        (top_px + (h_px - (a + d)) * 0.5 + a).round()
    }

    pub fn put(&mut self, line: Line, slot: FontSlot, x: f32, y: f32, row_h: f32, c: Rgb) -> f32 {
        let s = self.s;
        let b = self.baseline(slot, y * s, row_h * s);
        self.g.draw(line, (x * s).round(), b, c);
        line.width / s
    }

    /// Cached label vertically centred in a row; returns width in points.
    pub fn text(&mut self, slot: FontSlot, t: &str, x: f32, y: f32, row_h: f32, c: Rgb) -> f32 {
        let line = self.g.label(slot, t);
        self.put(line, slot, x, y, row_h, c)
    }

    /// Cached label truncated with an ellipsis to `max_w` points.
    pub fn text_fit(&mut self, slot: FontSlot, t: &str, x: f32, y: f32, row_h: f32, c: Rgb, max_w: f32) -> f32 {
        let line = self.g.label_fit(slot, t, max_w * self.s);
        self.put(line, slot, x, y, row_h, c)
    }

    /// Per-frame text (not cached). `right` aligns its end at x.
    pub fn text_t(&mut self, slot: FontSlot, t: &str, x: f32, y: f32, row_h: f32, c: Rgb, right: bool) -> f32 {
        let tl = self.g.transient(slot, t);
        let line = tl.line();
        let x = if right { x - line.width / self.s } else { x };
        self.put(line, slot, x, y, row_h, c)
    }

    pub fn measure(&mut self, slot: FontSlot, t: &str) -> f32 {
        self.g.label(slot, t).width / self.s
    }

    pub fn button_w(&mut self, label: &str) -> f32 {
        self.measure(FontSlot::Ui, label) + 22.0
    }

    pub fn button(&mut self, x: f32, y: f32, label: &str, action: Action, active: bool) -> f32 {
        self.button_h(x, y, BTN_H, label, action, active, FontSlot::Ui)
    }

    pub fn small_button(&mut self, x: f32, y: f32, label: &str, action: Action, active: bool) -> f32 {
        self.button_h(x, y, 22.0, label, action, active, FontSlot::UiSmall)
    }

    pub fn button_h(&mut self, x: f32, y: f32, h: f32, label: &str, action: Action, active: bool, slot: FontSlot) -> f32 {
        let pad = if h < 24.0 { 8.0 } else { 11.0 };
        let w = self.measure(slot, label) + 2.0 * pad;
        let p = self.pal;
        let bg = if active {
            p.active_bg
        } else if self.hover == Some(action) {
            p.secondary.mix(p.on_secondary, 0.17)
        } else {
            p.secondary.mix(p.on_secondary, 0.075)
        };
        self.round(x, y, w, h, 7.0, bg, 1.0);
        let fg = if active { p.active_fg } else { p.on_secondary };
        self.text(slot, label, x + pad, y, h, fg);
        self.hit(x, y, w, h, action);
        w
    }

    /// Single-line text input bound to `field`.
    pub fn input(&mut self, app: &App, x: f32, y: f32, w: f32, field: Field, placeholder: &str, masked: bool) {
        let p = self.pal;
        let focused = app.ui.focus == Focus::Field(field);
        let h = BTN_H;
        let border = if focused { p.active_bg } else { p.secondary.mix(p.on_secondary, 0.22) };
        self.round(x, y, w, h, 7.0, border, 1.0);
        self.round(x + 1.0, y + 1.0, w - 2.0, h - 2.0, 6.0, p.secondary.mix(p.primary, 0.55), 1.0);
        self.hit(x, y, w, h, Action::Focus(field));
        let text = app.field_text(field);
        let s = self.s;
        self.g.clip_push((x + 8.0) * s, y * s, (w - 16.0) * s, h * s);
        let tw = if text.is_empty() {
            if !focused {
                let c = p.on_secondary.mix(p.secondary, 0.5);
                self.text(FontSlot::UiSmall, placeholder, x + 9.0, y, h, c);
            }
            0.0
        } else if masked {
            let mut m = StackStr::<192>::new();
            for _ in 0..text.chars().count().min(40) {
                let _ = m.write_str("•");
            }
            self.text_t(FontSlot::Ui, m.as_str(), x + 9.0, y, h, p.on_secondary, false)
        } else {
            let tl = self.g.transient(FontSlot::Ui, text);
            let line = tl.line();
            let lw = line.width / s;
            let ox = if lw > w - 20.0 { x + w - 11.0 - lw } else { x + 9.0 };
            self.put(line, FontSlot::Ui, ox, y, h, p.on_secondary);
            lw.min(w - 20.0)
        };
        if focused && app.caret_on() {
            self.rect(x + 10.0 + tw, y + 6.0, 1.5, h - 12.0, p.active_bg, 1.0);
        }
        self.g.clip_pop();
    }

    pub fn hairline(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
        let s = self.s;
        self.g.fill_rect(x * s, y * s, (w * s).max(1.0), (h * s).max(1.0), c, 1.0);
    }

    pub fn dim(&self) -> Rgb {
        self.pal.on_secondary.mix(self.pal.secondary, 0.38)
    }
}

/// Render one complete frame. Steady state: zero Rust heap allocations.
pub fn frame(app: &mut App, g: &mut Gfx) {
    let t0 = Instant::now();
    let a0 = alloc_count::thread_allocations();
    let pal = app.palette();
    let s = g.scale();
    app.ui.scale = s;
    let (w, h) = (g.width() as f32 / s, g.height() as f32 / s);
    g.sync_editor_font(&app.cfg.font_family, app.cfg.font_size * s);
    if app.ui.view == View::Sets {
        app.refresh_spaces();
    }
    app.refresh_inspect();
    if app.ui.view == View::Globe {
        app.refresh_globe();
    }
    if app.ui.view == View::Team && app.ui.team_tab == crate::app::TeamTab::Orders {
        app.refresh_order_preview();
    }
    let mut hits = std::mem::take(&mut app.hits);
    hits.clear();
    g.clear(pal.primary);

    let side = side_panel_kind(app);
    let vp = Rect { x: 0.0, y: TOOLBAR_H, w: if side.is_some() { (w - SIDE_W).max(200.0) } else { w }, h: h - TOOLBAR_H - STATUS_H };
    let mut cx = Cx { g, hits: &mut hits, pal, s, hover: app.ui.hover };

    // Viewport first (lowest in the hit stack), chrome on top.
    let mut scroll_max = 0.0;
    if app.ui.view == View::Notes {
        notes(app, &mut cx, vp);
    } else {
        scroll_max = scene::draw(app, &mut cx, vp);
    }
    toolbar(app, &mut cx, w);
    status_bar(app, &mut cx, w, h);
    match side {
        Some(Panel::Settings) => settings_panel(app, &mut cx, w, h),
        Some(Panel::Agents) => agents_panel(app, &mut cx, w, h),
        Some(Panel::None) => inspector(app, &mut cx, w, h),
        None => {}
    }
    if app.ui.focus == Focus::Field(Field::Search) && !app.search.text.is_empty() {
        quick_results(app, &mut cx);
    }
    if app.cfg.show_hud {
        hud(app, &mut cx, vp);
    }
    toast(app, &mut cx, vp, h);

    app.hits = hits;
    app.cam.scroll_max = scroll_max;
    app.cam.scroll = app.cam.scroll.clamp(0.0, scroll_max);
    app.ui.caret_drawn = app.caret_on();
    app.dirty = false;
    app.stats.record(t0.elapsed().as_secs_f32() * 1000.0, alloc_count::thread_allocations() - a0);
}

/// Which right-hand panel is visible (Some(Panel::None) = inspector).
fn side_panel_kind(app: &App) -> Option<Panel> {
    match app.ui.panel {
        Panel::None if app.selected.is_some() && !matches!(app.ui.view, View::Notes | View::Team) => Some(Panel::None),
        Panel::None => None,
        p => Some(p),
    }
}

// ───────────────────────── toolbar & status ─────────────────────────

fn toolbar(app: &App, cx: &mut Cx, w: f32) {
    let p = cx.pal;
    cx.rect(0.0, 0.0, w, TOOLBAR_H, p.secondary, 1.0);
    cx.hairline(0.0, TOOLBAR_H - 0.5, w, 0.0, p.secondary.mix(p.on_secondary, 0.14));
    let by = (TOOLBAR_H - BTN_H) * 0.5;
    let mut x = 16.0;
    x += cx.text(FontSlot::UiBold, "Maxnager", x, 0.0, TOOLBAR_H, p.active_bg) + 14.0;
    x += cx.button(x, by, "◀", Action::NavBack, false) + 4.0;
    x += cx.button(x, by, "▲", Action::NavUp, false) + 12.0;

    // Right group first so the search bar takes what is left.
    let compact = w < 1240.0;
    let mut right = w - 16.0;
    right -= cx.button_w("⚙");
    cx.button(right, by, "⚙", Action::TogglePanel(Panel::Settings), app.ui.panel == Panel::Settings);
    right -= 6.0 + cx.button_w("🤖 Agents");
    cx.button(right, by, "🤖 Agents", Action::TogglePanel(Panel::Agents), app.ui.panel == Panel::Agents);
    right -= 6.0 + cx.button_w("◐");
    cx.button(right, by, "◐", Action::CycleTheme, false);
    // Local clock (1 click → Team view with calendars).
    let clock = stackstr::fmt::<32>(format_args!("{:02}:{:02}", app.local.hour, app.local.min));
    let cw = cx.measure(FontSlot::UiBold, clock.as_str()) + 18.0;
    right -= 8.0 + cw;
    let hovered = cx.hover == Some(Action::SetView(View::Team));
    if hovered {
        cx.round(right, by, cw, BTN_H, 7.0, p.secondary.mix(p.on_secondary, 0.12), 1.0);
    }
    cx.text_t(FontSlot::UiBold, clock.as_str(), right + 9.0, by, BTN_H, p.on_secondary, false);
    cx.hit(right, by, cw, BTN_H, Action::SetView(View::Team));
    right -= 10.0;
    let mut vw = 0.0;
    for v in View::TOOLBAR {
        vw += view_label_w(cx, v, compact) + 4.0;
    }
    right -= vw;
    let mut vx = right;
    for v in View::TOOLBAR {
        vx += view_button(cx, vx, by, v, compact, app.ui.view == v) + 4.0;
    }
    let sw = (right - 14.0 - x).clamp(120.0, 560.0);
    search_bar(app, cx, x, by, sw);
}

fn view_label_w(cx: &mut Cx, v: View, compact: bool) -> f32 {
    if compact { cx.button_w(v.icon()) } else { cx.measure(FontSlot::Ui, v.icon()) + cx.measure(FontSlot::Ui, v.name()) + 28.0 }
}

fn view_button(cx: &mut Cx, x: f32, y: f32, v: View, compact: bool, active: bool) -> f32 {
    if compact {
        return cx.button(x, y, v.icon(), Action::SetView(v), active);
    }
    let w = view_label_w(cx, v, false);
    let p = cx.pal;
    let a = Action::SetView(v);
    let bg = if active { p.active_bg } else { p.secondary.mix(p.on_secondary, if cx.hover == Some(a) { 0.17 } else { 0.075 }) };
    cx.round(x, y, w, BTN_H, 7.0, bg, 1.0);
    let fg = if active { p.active_fg } else { p.on_secondary };
    let iw = cx.text(FontSlot::Ui, v.icon(), x + 10.0, y, BTN_H, fg);
    cx.text(FontSlot::Ui, v.name(), x + 16.0 + iw, y, BTN_H, fg);
    cx.hit(x, y, w, BTN_H, a);
    w
}

fn search_bar(app: &App, cx: &mut Cx, x: f32, y: f32, w: f32) {
    let p = cx.pal;
    let bw = 58.0;
    cx.input(app, x, y, w - bw - 6.0, Field::Search, "🔎  Search · kind:video size>1gb mod<7d · ⏎ deep", false);
    let ai = app.cfg.ai.ready();
    let lbl = if app.search.busy { "…" } else if ai { "AI ⏎" } else { "⏎" };
    let bx = x + w - bw;
    let bg = p.secondary.mix(p.on_secondary, if cx.hover == Some(Action::DeepSearch) { 0.2 } else { 0.1 });
    cx.round(bx, y, bw, BTN_H, 7.0, bg, 1.0);
    let tw = cx.measure(FontSlot::UiSmall, lbl);
    cx.text(FontSlot::UiSmall, lbl, bx + (bw - tw) * 0.5, y, BTN_H, if ai { p.active_bg } else { p.on_secondary });
    cx.hit(bx, y, bw, BTN_H, Action::DeepSearch);
}

fn quick_results(app: &App, cx: &mut Cx) {
    let p = cx.pal;
    let Some(field) = cx.hits.iter().find(|h| h.action == Action::Focus(Field::Search)).map(|h| h.rect) else { return };
    let rows = app.search.quick.len();
    let (x, y, w) = (field.x, field.y + field.h + 6.0, field.w.max(380.0));
    let h = 34.0 + rows.max(1) as f32 * 30.0;
    cx.round(x - 1.0, y - 1.0, w + 2.0, h + 2.0, 11.0, p.secondary.mix(p.on_secondary, 0.25), 1.0);
    cx.round(x, y, w, h, 10.0, p.secondary, 1.0);
    cx.hit(x, y, w, h, Action::PanelBlock);
    let q = &app.search.query;
    let hint = stackstr::fmt::<160>(format_args!(
        "{} quick matches{}{}  ·  ⏎ deep search{}",
        rows,
        if q.cats.is_empty() { "" } else { " · by kind" },
        if q.mod_within.is_some() { " · by date" } else { "" },
        if app.cfg.ai.ready() { " + AI" } else { " (offline)" }
    ));
    let dim = cx.dim();
    cx.text_t(FontSlot::Tiny, hint.as_str(), x + 12.0, y + 4.0, 24.0, dim, false);
    for (i, &id) in app.search.quick.iter().enumerate() {
        let ry = y + 30.0 + i as f32 * 30.0;
        let n = app.tree.node(id);
        if cx.hover == Some(Action::Select(id)) {
            cx.round(x + 4.0, ry, w - 8.0, 28.0, 6.0, p.secondary.mix(p.on_secondary, 0.12), 1.0);
        }
        let s = cx.s;
        cx.g.icon(n.cat.icon(), 18.0 * s, (x + 20.0) * s, (ry + 14.0) * s, 1.0);
        cx.text_fit(FontSlot::Ui, &n.name, x + 36.0, ry, 28.0, p.on_secondary, w * 0.5);
        let parent = &app.tree.node(n.parent).name;
        cx.text_fit(FontSlot::UiSmall, parent, x + w * 0.62, ry, 28.0, dim, w * 0.34);
        cx.hit(x + 4.0, ry, w - 8.0, 28.0, Action::Select(id));
    }
}

fn status_bar(app: &App, cx: &mut Cx, w: f32, h: f32) {
    let p = cx.pal;
    let y0 = h - STATUS_H;
    cx.rect(0.0, y0, w, STATUS_H, p.secondary, 1.0);
    cx.hairline(0.0, y0, w, 0.0, p.secondary.mix(p.on_secondary, 0.14));
    let dim = cx.dim();
    let mut x = 12.0;
    if app.search.active {
        let t = stackstr::fmt::<192>(format_args!("🔎 “{}” · {} results", app.search.text, app.search.results.len()));
        x += cx.text_t(FontSlot::UiSmall, t.as_str(), x, y0, STATUS_H, p.on_secondary, false) + 10.0;
        cx.small_button(x, y0 + 4.0, "✕ close", Action::CloseResults, false);
    } else {
        // Breadcrumbs: every segment is a 1-click jump.
        let mut buf = [0u32; 64];
        let n = app.tree.chain_into(app.cwd, &mut buf);
        let chain = &buf[..n];
        for (i, &id) in chain.iter().enumerate() {
            if i > 0 {
                x += cx.text(FontSlot::UiSmall, "›", x + 2.0, y0, STATUS_H, dim) + 6.0;
            }
            let name = &app.tree.node(id).name;
            let last = i + 1 == chain.len();
            let tw = cx.measure(FontSlot::UiSmall, name).min(180.0) + 12.0;
            if cx.hover == Some(Action::NavTo(id)) || last {
                cx.round(x - 2.0, y0 + 5.0, tw, STATUS_H - 10.0, 5.0, p.secondary.mix(p.on_secondary, if last { 0.1 } else { 0.18 }), 1.0);
            }
            cx.text_fit(FontSlot::UiSmall, name, x + 4.0, y0, STATUS_H, if last { p.on_secondary } else { dim }, 176.0);
            cx.hit(x - 2.0, y0 + 3.0, tw, STATUS_H - 6.0, Action::NavTo(id));
            x += tw;
            if x > w * 0.6 {
                break;
            }
        }
    }
    let busy = app.indexer.as_ref().is_some_and(|i| i.busy());
    let pending = app.indexer.as_ref().map_or(0, |i| i.pending());
    let mut right = StackStr::<160>::new();
    let _ = write!(right, "{} {} items", if busy { "⏳ indexing" } else { "✓ indexed" }, group(app.tree.len() as u64 - 1));
    if busy {
        let _ = write!(right, " · {} folders queued", group(pending as u64));
    }
    let _ = write!(right, "   ·   {} · v{}", app.ui.view.name(), APP_VERSION);
    cx.text_t(FontSlot::UiSmall, right.as_str(), w - 14.0, y0, STATUS_H, dim, true);
}

/// 1234567 → "1,234,567" without the heap.
pub fn group(n: u64) -> StackStr<32> {
    let digits = stackstr::fmt::<24>(format_args!("{n}"));
    let d = digits.as_str();
    let mut out = StackStr::<32>::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            let _ = out.write_char(',');
        }
        let _ = out.write_char(c);
    }
    out
}

/// Human-readable bytes, formatted on the stack.
pub struct Hb(pub u64);

impl std::fmt::Display for Hb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
        let mut v = self.0 as f64;
        let mut u = 0;
        while v >= 1024.0 && u < 4 {
            v /= 1024.0;
            u += 1;
        }
        if u == 0 { write!(f, "{} B", self.0) } else { write!(f, "{:.1} {}", v, U[u]) }
    }
}

// ───────────────────────── side panels ─────────────────────────

fn panel_frame(cx: &mut Cx, w: f32, h: f32) -> (f32, f32, f32) {
    let p = cx.pal;
    let x0 = (w - SIDE_W).max(0.0);
    let y0 = TOOLBAR_H;
    let ph = h - TOOLBAR_H - STATUS_H;
    cx.rect(x0, y0, SIDE_W, ph, p.secondary, 1.0);
    cx.hairline(x0, y0, 0.0, ph, p.secondary.mix(p.on_secondary, 0.18));
    cx.hit(x0, y0, SIDE_W, ph, Action::PanelBlock);
    let s = cx.s;
    cx.g.clip_push(x0 * s, y0 * s, (SIDE_W - 6.0) * s, ph * s);
    (x0 + 18.0, y0, ph)
}

const ROW: f32 = 36.0;
const VALUE_X: f32 = 112.0;

fn label(cx: &mut Cx, x: f32, y: f32, t: &str) {
    let c = cx.dim();
    cx.text(FontSlot::UiSmall, t, x, y, BTN_H, c);
}

fn settings_panel(app: &App, cx: &mut Cx, w: f32, h: f32) {
    let (x, y0, _) = panel_frame(cx, w, h);
    let mut tx = x;
    let mut ty = y0 + 14.0;
    for (i, t) in Tab::ALL.into_iter().enumerate() {
        if i == 4 {
            tx = x;
            ty += BTN_H + 6.0;
        }
        tx += cx.button(tx, ty, t.name(), Action::OpenTab(t), app.ui.tab == t) + 6.0;
    }
    let y = ty + BTN_H + 20.0;
    match app.ui.tab {
        Tab::General => general_tab(app, cx, x, y),
        Tab::Shortcuts => shortcuts_tab(app, cx, x, y),
        Tab::Ai => ai_tab(app, cx, x, y),
        Tab::Storage => storage_tab(app, cx, x, y),
        Tab::System => {
            rows(cx, x, y, "Hardware profile", &app.spec_rows, FontSlot::Ui);
        }
        Tab::Identity => identity_tab(app, cx, x, y),
        Tab::Help => help_tab(cx, x, y),
    }
    cx.g.clip_pop();
}

fn general_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let vx = x + VALUE_X;
    let p = cx.pal;
    label(cx, x, y, "Theme");
    let mut bx = vx;
    for t in Theme::ALL {
        bx += cx.button(bx, y, t.name(), Action::SetTheme(t), app.cfg.theme == t) + 6.0;
    }
    y += ROW;
    label(cx, x, y, "Background");
    let (sw, gap) = (22.0, 6.0);
    for (i, (_, bg)) in BG_PRESETS.iter().enumerate() {
        let sx = vx + i as f32 * (sw + gap);
        let sy = y + (BTN_H - sw) * 0.5;
        let col = bg.unwrap_or_else(|| app.cfg.theme.palette(None).primary);
        let selected = app.cfg.background == *bg;
        let ring = if selected { p.active_bg } else { p.on_secondary.mix(p.secondary, 0.6) };
        let inset = if selected { 2.5 } else { 1.0 };
        cx.round(sx - 1.0, sy - 1.0, sw + 2.0, sw + 2.0, 7.0, ring, 1.0);
        cx.round(sx - 1.0 + inset, sy - 1.0 + inset, sw + 2.0 - 2.0 * inset, sw + 2.0 - 2.0 * inset, 7.0 - inset, col, 1.0);
        cx.hit(sx, sy, sw, sw, Action::SetBackground(i as u8));
    }
    y += ROW;
    label(cx, x, y, "Typeface");
    cx.button(vx, y, &app.cfg.font_family, Action::CycleFont, false);
    y += ROW;
    label(cx, x, y, "Text size");
    let mut bx = vx + cx.button(vx, y, "A−", Action::FontDown, false) + 8.0;
    let v = stackstr::fmt::<24>(format_args!("{:.0} pt", app.cfg.font_size));
    bx += cx.text_t(FontSlot::Ui, v.as_str(), bx, y, BTN_H, p.on_secondary, false) + 8.0;
    cx.button(bx, y, "A+", Action::FontUp, false);
    y += ROW;
    label(cx, x, y, "Line spacing");
    let mut bx = vx + cx.button(vx, y, "↕ −", Action::LineDown, false) + 8.0;
    let v = stackstr::fmt::<24>(format_args!("{:.1}×", app.cfg.line_spacing));
    bx += cx.text_t(FontSlot::Ui, v.as_str(), bx, y, BTN_H, p.on_secondary, false) + 8.0;
    cx.button(bx, y, "↕ +", Action::LineUp, false);
    y += ROW;
    label(cx, x, y, "Perf HUD");
    cx.button(vx, y, if app.cfg.show_hud { "On" } else { "Off" }, Action::ToggleHud, app.cfg.show_hud);
    y += ROW;
    label(cx, x, y, "Settings");
    let bx = vx + cx.button(vx, y, "Reset type", Action::ResetTypography, false) + 6.0;
    cx.button(bx, y, "Save now", Action::Save, false);
    y += ROW + 10.0;
    let c = cx.dim();
    cx.text_fit(FontSlot::Tiny, &app.paths.root.to_string_lossy(), x, y, 18.0, c, SIDE_W - 40.0);
}

fn shortcuts_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    let sc = &app.cfg.shortcuts;
    label(cx, x, y, "Keyboard");
    let mut bx = x + 76.0;
    for l in [Layout::Azerty, Layout::Qwerty] {
        bx += cx.button(bx, y, l.name(), Action::SetLayout(l), sc.layout == l) + 6.0;
    }
    y += ROW - 4.0;
    label(cx, x, y, "Auto-detect");
    let auto = if app.cfg.keyboard_auto { "On · follows the macOS input source" } else { "Off" };
    cx.small_button(x + 76.0, y + 3.0, auto, Action::ToggleKeyboardAuto, app.cfg.keyboard_auto);
    y += ROW - 6.0;
    for (i, b) in BINDABLE.iter().enumerate() {
        let capturing = app.ui.capture == Some(i as u8);
        cx.text(FontSlot::UiSmall, b.label, x, y, 24.0, p.on_secondary);
        let mut chip = StackStr::<24>::new();
        sc.display_into(i, &mut chip);
        let cw = cx.measure(FontSlot::Mono, chip.as_str()) + 14.0;
        cx.round(x + 150.0, y + 2.0, cw, 20.0, 5.0, p.secondary.mix(p.on_secondary, 0.14), 1.0);
        cx.text(FontSlot::Mono, chip.as_str(), x + 157.0, y + 2.0, 20.0, p.on_secondary);
        cx.small_button(x + 236.0, y + 1.0, if capturing { "press ⌘ + key…" } else { "Rebind" }, Action::Rebind(i as u8), capturing);
        y += 25.0;
    }
    y += 6.0;
    cx.small_button(x, y, "Reset to preset", Action::ResetShortcuts, false);
    let c = cx.dim();
    cx.text(FontSlot::Tiny, "Fixed: ⌘C copy · ⌘V paste · ⌘Q quit · ⌘A clear search", x + 120.0, y, 22.0, c);
}

fn ai_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    let fw = SIDE_W - 40.0;
    label(cx, x, y, "Provider");
    y += 26.0;
    let mut bx = x;
    for pr in crate::ai::Provider::ALL {
        bx += cx.small_button(bx, y, pr.name(), Action::SetProvider(pr), app.cfg.ai.provider == pr) + 5.0;
    }
    y += 34.0;
    label(cx, x, y - 4.0, "Endpoint (LLM / Jev API)");
    y += 22.0;
    cx.input(app, x, y, fw, Field::AiEndpoint, "https://…/v1/chat/completions", false);
    y += 38.0;
    label(cx, x, y - 4.0, "Model");
    y += 22.0;
    cx.input(app, x, y, fw, Field::AiModel, "model id", false);
    y += 38.0;
    label(cx, x, y - 4.0, "API key → macOS Keychain");
    y += 22.0;
    cx.input(app, x, y, fw - 92.0, Field::AiKey, "paste key, ⏎ to store", true);
    cx.button(x + fw - 86.0, y, "Store key", Action::SaveKey, false);
    y += 38.0;
    label(cx, x, y - 4.0, "RAG endpoint (optional)");
    y += 22.0;
    cx.input(app, x, y, fw, Field::RagEndpoint, "https://…/search → {results:[{path,text,score}]}", false);
    y += 44.0;
    let c = cx.dim();
    let ready = app.cfg.ai.ready();
    let status = if ready { "Ready: ⏎ runs local retrieval, then “Ask AI” sends the top snippets." } else { "Offline: name search, filters and content retrieval run locally." };
    cx.text(FontSlot::UiSmall, status, x, y, 18.0, if ready { p.active_bg } else { c });
    cx.text(FontSlot::Tiny, "Requests use the system curl; the key is read from the Keychain per call", x, y + 22.0, 16.0, c);
    cx.text(FontSlot::Tiny, "and passed on stdin — never on the command line or in config.json.", x, y + 37.0, 16.0, c);
}

fn storage_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    cx.text(FontSlot::UiBold, "Storages", x, y, 20.0, p.on_secondary);
    y += 30.0;
    let right = x + SIDE_W - 44.0;
    for (id, path) in app.tree.storages() {
        let n = app.tree.node(*id);
        let s = cx.s;
        cx.g.icon(n.cat.icon(), 22.0 * s, (x + 12.0) * s, (y + 16.0) * s, 1.0);
        cx.text_fit(FontSlot::Ui, &n.name, x + 30.0, y, 18.0, p.on_secondary, 190.0);
        let stats = stackstr::fmt::<64>(format_args!("{} files · {}", group(n.files as u64), Hb(n.size)));
        let c = cx.dim();
        cx.text_t(FontSlot::UiSmall, stats.as_str(), right, y, 18.0, c, true);
        cx.text_fit(FontSlot::Tiny, &path.to_string_lossy(), x + 30.0, y + 17.0, 14.0, c, SIDE_W - 90.0);
        cx.hit(x, y, SIDE_W - 40.0, 34.0, Action::NavTo(*id));
        y += 40.0;
    }
    y += 6.0;
    let busy = app.indexer.as_ref().is_some_and(|i| i.busy());
    let threads = app.indexer.as_ref().map_or(0, |i| i.threads);
    let st = stackstr::fmt::<128>(format_args!(
        "{} {} nodes · {} worker threads",
        if busy { "Indexing" } else { "Indexed" },
        group(app.tree.len() as u64 - 1),
        threads
    ));
    cx.text_t(FontSlot::UiSmall, st.as_str(), x, y, 20.0, p.on_secondary, false);
    y += 30.0;
    let bx = x + cx.button(x, y, "Rescan", Action::Rescan, false) + 6.0;
    cx.button(bx, y, if app.cfg.show_hidden { "Hidden files: shown" } else { "Hidden files: off" }, Action::ToggleHidden, app.cfg.show_hidden);
    y += 40.0;
    let c = cx.dim();
    cx.text(FontSlot::Tiny, "Listed but not auto-descended: node_modules, .git, target, Library, venv…", x, y, 16.0, c);
    cx.text(FontSlot::Tiny, "Entering one scans it on demand. Symlinks are never followed.", x, y + 15.0, 16.0, c);
}

fn rows(cx: &mut Cx, x: f32, mut y: f32, title: &str, rows: &[(&'static str, String)], slot: FontSlot) -> f32 {
    let p = cx.pal;
    cx.text(FontSlot::UiBold, title, x, y, 20.0, p.on_secondary);
    y += 30.0;
    for (k, v) in rows {
        let c = cx.dim();
        cx.text(FontSlot::UiSmall, k, x, y, 24.0, c);
        cx.text_fit(slot, v, x + 96.0, y, 24.0, p.on_secondary, SIDE_W - 130.0);
        y += 24.0;
    }
    y
}

fn identity_tab(app: &App, cx: &mut Cx, x: f32, y: f32) {
    let mut y = rows(cx, x, y, "Instance identity", &app.id_rows, FontSlot::Mono) + 14.0;
    let bx = x + cx.button(x, y, "Copy Secret_ID", Action::CopySecret, false) + 8.0;
    cx.button(bx, y, "Regenerate Secret_ID", Action::RegenerateSecret, false);
    y += BTN_H + 14.0;
    let c = cx.dim();
    cx.text(FontSlot::Tiny, "256-bit kernel CSPRNG nonce ⊕ host UUID ⊕ model ⊕ CPU ⊕ version → SHA-256.", x, y, 16.0, c);
    cx.text(FontSlot::Tiny, "Re-minted automatically if the hardware anchor changes.", x, y + 15.0, 16.0, c);
}

const HELP: [(bool, &str); 18] = [
    (true, "Mouse only"),
    (false, "drag ............ orbit globe / circles · spin carousel · scroll lists"),
    (false, "scroll .......... zoom globe & circles · turn carousel · scroll lists"),
    (false, "click ........... inspect a file or folder (right panel)"),
    (false, "double-click .... open a folder · open a file with its app"),
    (false, "◀ ▲ · mouse back  history back · parent · breadcrumbs jump anywhere"),
    (true, "Views"),
    (false, "Globe · Circles · Carousel ⇄ List (unroll) · Grid · Sets (A ∩ B …)"),
    (true, "Search"),
    (false, "words, kind:video, ext:mov, size>1gb, mod<7d, -exclude, \"phrase\""),
    (false, "plain English: “uncompressed videos last week as grid”"),
    (false, "⏎ = deep search in file contents (offline) → Ask AI if configured"),
    (true, "Agents"),
    (false, "🤖 Agents › agents, sub-agents, rights R W X A, shared skills"),
    (false, "Inspector › assign an agent to a folder → it governs the subtree"),
    (false, "Harness › export harness.json for your agent runner / MCP"),
    (true, "Keyboard"),
    (false, "Settings › Shortcuts — AZERTY preset, rebind anything"),
];

fn help_tab(cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    for (header, line) in HELP {
        if header {
            y += 4.0;
            cx.text(FontSlot::UiBold, line, x, y, 22.0, p.active_bg);
            y += 24.0;
        } else {
            cx.text(FontSlot::UiSmall, line, x, y, 20.0, p.on_secondary);
            y += 20.0;
        }
    }
}

fn agents_panel(app: &App, cx: &mut Cx, w: f32, h: f32) {
    let (x, y0, ph) = panel_frame(cx, w, h);
    let mut tx = x;
    for t in AgentTab::ALL {
        tx += cx.button(tx, y0 + 14.0, t.name(), Action::OpenAgentTab(t), app.ui.agent_tab == t) + 6.0;
    }
    let y = y0 + 14.0 + BTN_H + 18.0;
    match app.ui.agent_tab {
        AgentTab::Agents => agents_tab(app, cx, x, y, y0 + ph),
        AgentTab::Skills => skills_tab(app, cx, x, y),
        AgentTab::Harness => harness_tab(app, cx, x, y),
    }
    cx.g.clip_pop();
}

pub fn rights_label(r: u8) -> StackStr<16> {
    let mut s = StackStr::<16>::new();
    for (bit, l, _) in RIGHTS {
        let _ = s.write_str(if r & bit != 0 { l } else { "·" });
    }
    s
}

fn agents_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32, bottom: f32) {
    let p = cx.pal;
    let mut bx = x;
    bx += cx.button(bx, y, "+ Agent", Action::AgentNew, false) + 6.0;
    bx += cx.button(bx, y, "+ Sub-agent", Action::SubagentNew, false) + 6.0;
    cx.button(bx, y, "Delete", Action::AgentDelete, false);
    y += BTN_H + 14.0;
    let ws = &app.ws;
    let mut order = [0u32; 128];
    let n_agents = ws.ordered_into(&mut order);
    for &id in &order[..n_agents] {
        if y > bottom - 250.0 {
            break;
        }
        let Some(a) = ws.agent(id) else { continue };
        let depth = ws.depth(id) as f32;
        let sel = app.agent_sel == Some(id);
        let ix = x + depth * 16.0;
        if depth > 0.0 {
            let c = cx.dim();
            cx.text(FontSlot::UiSmall, "└", ix - 12.0, y, 24.0, c);
        }
        let nw = cx.measure(FontSlot::UiSmall, &a.name).min(120.0 - depth * 16.0) + 16.0;
        let bg = if sel { p.active_bg } else { p.secondary.mix(p.on_secondary, 0.08) };
        cx.round(ix, y + 1.0, nw, 22.0, 6.0, bg, 1.0);
        cx.text_fit(FontSlot::UiSmall, &a.name, ix + 8.0, y + 1.0, 22.0, if sel { p.active_fg } else { p.on_secondary }, nw - 16.0);
        cx.hit(ix, y + 1.0, nw, 22.0, Action::AgentSelect(id));
        let eff = ws.effective_rights(id);
        let mut rx = x + 196.0;
        for (bit, l, _) in RIGHTS {
            let own = a.rights & bit != 0;
            let capped = own && eff & bit == 0;
            let bw = cx.small_button(rx, y + 1.0, l, Action::AgentRight(id, bit), own && !capped);
            if capped {
                cx.rect(rx + 4.0, y + 11.0, bw - 8.0, 1.0, p.danger, 1.0);
            }
            rx += bw + 3.0;
        }
        cx.small_button(rx + 4.0, y + 1.0, "▶", Action::LaunchAgent(id), false);
        y += 27.0;
    }
    let Some(a) = app.agent_sel.and_then(|id| ws.agent(id)) else { return };
    y += 8.0;
    cx.hairline(x, y, SIDE_W - 40.0, 0.0, p.secondary.mix(p.on_secondary, 0.15));
    y += 10.0;
    label(cx, x, y, "Name");
    cx.input(app, x + 70.0, y, SIDE_W - 110.0, Field::AgentName, "agent name", false);
    y += 34.0;
    label(cx, x, y, "Command");
    cx.input(app, x + 70.0, y, SIDE_W - 110.0, Field::AgentCommand, "claude, codex, ./run.sh …", false);
    y += 36.0;
    let eff = rights_label(ws.effective_rights(a.id));
    let parent = a.parent.and_then(|p| ws.agent(p)).map_or("— (root agent)", |p| p.name.as_str());
    let line = stackstr::fmt::<160>(format_args!("effective rights {} · parent {}", eff, parent));
    let c = cx.dim();
    cx.text_t(FontSlot::UiSmall, line.as_str(), x, y, 18.0, c, false);
    y += 22.0;
    label(cx, x, y - 4.0, "Shared skills");
    y += 22.0;
    let mut sx = x;
    for sk in &ws.skills {
        let w = cx.measure(FontSlot::UiSmall, &sk.name) + 16.0;
        if sx + w > x + SIDE_W - 40.0 {
            sx = x;
            y += 26.0;
        }
        sx += cx.small_button(sx, y, &sk.name, Action::AgentSkill(sk.id), a.skills.contains(&sk.id)) + 5.0;
    }
    y += 30.0;
    let terr_n = ws.assignments.iter().filter(|s| s.agent == a.id).count();
    let t = stackstr::fmt::<64>(format_args!("Territory · {} path(s)", terr_n));
    label(cx, x, y - 4.0, t.as_str());
    let bx = x + 150.0 + cx.small_button(x + 150.0, y - 2.0, "→ Space A", Action::AgentToSet(0), false) + 5.0;
    cx.small_button(bx, y - 2.0, "→ Space B", Action::AgentToSet(1), false);
    y += 22.0;
    for asg in ws.assignments.iter().filter(|s| s.agent == a.id).take(4) {
        cx.text_fit(FontSlot::Tiny, &asg.path, x + 8.0, y, 16.0, p.on_secondary, SIDE_W - 60.0);
        y += 16.0;
    }
    if terr_n == 0 {
        cx.text(FontSlot::Tiny, "Select a folder in any view → Inspector → Assign.", x + 8.0, y, 16.0, c);
    }
}

fn skills_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    let bx = x + cx.button(x, y, "+ Skill", Action::SkillNew, false) + 6.0;
    cx.button(bx, y, "Delete", Action::SkillDelete, false);
    y += BTN_H + 14.0;
    for sk in &app.ws.skills {
        let sel = app.skill_sel == Some(sk.id);
        if sel {
            cx.round(x - 6.0, y, SIDE_W - 28.0, 26.0, 6.0, p.secondary.mix(p.on_secondary, 0.12), 1.0);
        }
        cx.text_fit(FontSlot::Ui, &sk.name, x, y, 26.0, if sel { p.active_bg } else { p.on_secondary }, 170.0);
        let used = stackstr::fmt::<32>(format_args!("shared by {}", app.ws.skill_users(sk.id)));
        let c = cx.dim();
        cx.text_t(FontSlot::UiSmall, used.as_str(), x + 190.0, y, 26.0, c, false);
        cx.hit(x - 6.0, y, SIDE_W - 28.0, 26.0, Action::SkillSelect(sk.id));
        y += 28.0;
    }
    if app.skill_sel.and_then(|id| app.ws.skill(id)).is_some() {
        y += 14.0;
        label(cx, x, y, "Name");
        cx.input(app, x + 86.0, y, SIDE_W - 126.0, Field::SkillName, "skill-name", false);
        y += 34.0;
        label(cx, x, y, "Description");
        cx.input(app, x + 86.0, y, SIDE_W - 126.0, Field::SkillDesc, "what it lets an agent do", false);
        y += 40.0;
        let c = cx.dim();
        cx.text(FontSlot::Tiny, "Skills are a shared library: attach one skill to many agents.", x, y, 16.0, c);
    }
}

fn harness_tab(app: &App, cx: &mut Cx, x: f32, mut y: f32) {
    let p = cx.pal;
    let c = cx.dim();
    for l in [
        "The harness manifest lists every agent with its effective rights,",
        "skills, launch command and the paths it governs (deny-by-default).",
        "Point your agent runner / MCP server at harness.json to enforce it.",
    ] {
        cx.text(FontSlot::UiSmall, l, x, y, 18.0, c);
        y += 18.0;
    }
    y += 10.0;
    cx.button(x, y, "Export harness.json", Action::ExportManifest, false);
    y += BTN_H + 18.0;
    let t = stackstr::fmt::<48>(format_args!("Assignments ({})", app.ws.assignments.len()));
    cx.text_t(FontSlot::UiBold, t.as_str(), x, y, 20.0, p.on_secondary, false);
    y += 28.0;
    for (i, a) in app.ws.assignments.iter().enumerate().take(18) {
        let name = app.ws.agent(a.agent).map_or("?", |a| a.name.as_str());
        cx.text_fit(FontSlot::UiSmall, name, x, y, 22.0, p.active_bg, 92.0);
        cx.text_fit(FontSlot::Tiny, &a.path, x + 98.0, y, 22.0, p.on_secondary, SIDE_W - 170.0);
        cx.small_button(x + SIDE_W - 66.0, y, "✕", Action::Unassign(i as u32), false);
        y += 25.0;
    }
}

/// Inspector for the selected node: metadata, operations, agents.
fn inspector(app: &App, cx: &mut Cx, w: f32, h: f32) {
    let Some(id) = app.selected else { return };
    let (x, y0, _) = panel_frame(cx, w, h);
    let p = cx.pal;
    let n = app.tree.node(id);
    let s = cx.s;
    let c = cx.dim();
    let mut y = y0 + 18.0;
    cx.round(x, y, 64.0, 64.0, 14.0, n.cat.color().mix(p.secondary, 0.65), 1.0);
    cx.g.icon(n.cat.icon(), 40.0 * s, (x + 32.0) * s, (y + 32.0) * s, 1.0);
    cx.text_fit(FontSlot::Big, &n.name, x + 78.0, y + 4.0, 26.0, p.on_secondary, SIDE_W - 120.0);
    let kind = if n.is_dir {
        stackstr::fmt::<96>(format_args!("{} · {} files · {}", n.cat.name(), group(n.files as u64), Hb(n.size)))
    } else {
        stackstr::fmt::<96>(format_args!("{} · {}", n.cat.name(), Hb(n.size)))
    };
    cx.text_t(FontSlot::UiSmall, kind.as_str(), x + 78.0, y + 32.0, 20.0, c, false);
    y += 80.0;
    let path = app.inspect.path.as_str();
    let modified = stackstr::fmt::<48>(format_args!("{}", crate::config::Utc(n.mtime)));
    cx.text(FontSlot::UiSmall, "Modified", x, y, 20.0, c);
    cx.text_t(FontSlot::UiSmall, if n.mtime > 0 { modified.as_str() } else { "—" }, x + 76.0, y, 20.0, p.on_secondary, false);
    y += 22.0;
    cx.text(FontSlot::UiSmall, "Path", x, y, 20.0, c);
    cx.text_fit(FontSlot::UiSmall, path, x + 76.0, y, 20.0, p.on_secondary, SIDE_W - 110.0);
    y += 22.0;
    if n.is_dir {
        let t = stackstr::fmt::<64>(format_args!("{} items{}", n.children.len(), if n.scanned { "" } else { " · not scanned yet" }));
        cx.text(FontSlot::UiSmall, "Contains", x, y, 20.0, c);
        cx.text_t(FontSlot::UiSmall, t.as_str(), x + 76.0, y, 20.0, p.on_secondary, false);
        y += 22.0;
    }
    y += 10.0;
    let mut bx = x;
    for (l, a) in [("Open", Action::NodeOpen), ("Reveal", Action::NodeReveal), ("Terminal", Action::NodeTerminal), ("Copy path", Action::NodeCopyPath)] {
        bx += cx.button(bx, y, l, a, false) + 5.0;
    }
    y += BTN_H + 6.0;
    let mut bx = x;
    if app.ui.view == View::Carousel {
        bx += cx.button(bx, y, "⟲ Flip", Action::NodeFlip, app.cam.flip_target > 0.5) + 5.0;
    }
    bx += cx.button(bx, y, "→ Space A", Action::NodeToSet(0), false) + 5.0;
    cx.button(bx, y, "→ Space B", Action::NodeToSet(1), false);
    y += BTN_H + 18.0;

    cx.text(FontSlot::UiBold, "Agents with access", x, y, 20.0, p.on_secondary);
    y += 26.0;
    if app.ws.governing_iter(path).next().is_none() {
        cx.text(FontSlot::UiSmall, "none — unassigned territory (deny-by-default)", x, y, 20.0, c);
        y += 22.0;
    }
    for (aid, at, inherited) in app.ws.governing_iter(path).take(6) {
        let Some(a) = app.ws.agent(aid) else { continue };
        let r = rights_label(app.ws.effective_rights(aid));
        let t = stackstr::fmt::<160>(format_args!("{}   {}   {}", a.name, r, if inherited { "inherited" } else { "direct" }));
        cx.text_t(FontSlot::UiSmall, t.as_str(), x, y, 20.0, p.on_secondary, false);
        if inherited {
            let f = stackstr::fmt::<96>(format_args!("from {}", at.rsplit('/').next().unwrap_or(at)));
            cx.text_t(FontSlot::Tiny, f.as_str(), x + SIDE_W - 50.0, y, 20.0, c, true);
        }
        y += 22.0;
    }
    y += 8.0;
    label(cx, x, y - 4.0, "Assign / release (toggles)");
    y += 22.0;
    let mut ax = x;
    let mut order = [0u32; 128];
    let n_agents = app.ws.ordered_into(&mut order);
    for &aid in &order[..n_agents] {
        let Some(a) = app.ws.agent(aid) else { continue };
        let wbtn = cx.measure(FontSlot::UiSmall, &a.name).min(140.0) + 16.0;
        if ax + wbtn > x + SIDE_W - 40.0 {
            ax = x;
            y += 26.0;
        }
        ax += cx.small_button(ax, y, &a.name, Action::AssignAgent(aid), app.ws.is_assigned(path, aid)) + 5.0;
    }
    cx.g.clip_pop();
}

// ───────────────────────── notes view (Phase 1 editor) ─────────────────────────

fn notes(app: &mut App, cx: &mut Cx, vp: Rect) {
    let pal = cx.pal;
    let s = cx.s;
    let mut x = vp.x + 16.0;
    let y = vp.y + 12.0;
    x += cx.button(x, y, "A−", Action::FontDown, false) + 4.0;
    x += cx.button(x, y, "A+", Action::FontUp, false) + 10.0;
    x += cx.button(x, y, "↕ −", Action::LineDown, false) + 4.0;
    x += cx.button(x, y, "↕ +", Action::LineUp, false) + 10.0;
    let family = std::mem::take(&mut app.cfg.font_family);
    x += cx.button(x, y, &family, Action::CycleFont, false) + 4.0;
    app.cfg.font_family = family;
    cx.button(x, y, "Background", Action::CycleBackground, false);

    let lh = (app.cfg.font_size * app.cfg.line_spacing * s).max(1.0);
    let (asc, desc) = cx.g.metrics(FontSlot::Editor);
    let fw = (vp.w - 96.0).min(MAX_FIELD_W).max(200.0);
    let top = vp.y + 56.0;
    let avail = (vp.h - 80.0).max(80.0);
    let lines = app.buf.line_count();
    let content = lines as f32 * lh / s + 2.0 * FIELD_PAD;
    let min_h = (3.0 * lh / s + 2.0 * FIELD_PAD).min(avail);
    let fh = content.max(min_h).min(avail);
    let fx = (vp.x + (vp.w - fw) * 0.5).round();
    let fy = (top + (avail - fh) * 0.5).round();
    let focused = app.ui.focus == Focus::Notes && app.ui.focused;
    let bw = s.max(1.0);
    let border = if focused { pal.caret.mix(pal.border, 0.45) } else { pal.border };
    cx.g.fill_round_rect(fx * s, fy * s, fw * s, fh * s, 14.0 * s, border, 1.0);
    cx.g.fill_round_rect(fx * s + bw, fy * s + bw, fw * s - 2.0 * bw, fh * s - 2.0 * bw, 14.0 * s - bw, pal.surface, 1.0);
    cx.hit(fx, fy, fw, fh, Action::FieldText);

    let (tx, ty) = ((fx + FIELD_PAD) * s, (fy + FIELD_PAD) * s);
    let (tw, th) = ((fw - 2.0 * FIELD_PAD) * s, (fh - 2.0 * FIELD_PAD) * s);
    let (cl, cb) = app.buf.cursor_line_col();
    let cline = cx.g.doc_line(&app.buf, cl);
    let cxp = cx.g.offset_for(cline, crate::editor::utf16_len(&app.buf.line(cl)[..cb]));
    let ui = &mut app.ui;
    if ui.follow_caret {
        let ctop = cl as f32 * lh;
        if ctop < ui.scroll_y {
            ui.scroll_y = ctop;
        }
        if ctop + lh > ui.scroll_y + th {
            ui.scroll_y = ctop + lh - th;
        }
        if cxp < ui.scroll_x {
            ui.scroll_x = (cxp - tw * 0.25).max(0.0);
        }
        if cxp > ui.scroll_x + tw - 4.0 * s {
            ui.scroll_x = cxp - tw * 0.75;
        }
        ui.follow_caret = false;
    }
    let overflow = lines as f32 * lh - th;
    let max_sy = if overflow > 0.5 { overflow } else { 0.0 };
    ui.scroll_y = ui.scroll_y.clamp(0.0, max_sy);
    let first = ((ui.scroll_y / lh).floor() as usize).min(lines - 1);
    let last = (((ui.scroll_y + th) / lh).ceil() as usize).min(lines);
    let mut widest = cxp;
    for i in first..last {
        widest = widest.max(cx.g.doc_line(&app.buf, i).width);
    }
    let ui = &mut app.ui;
    ui.scroll_x = ui.scroll_x.clamp(0.0, (widest - tw + 4.0 * s).max(0.0));
    let (sx, sy) = (ui.scroll_x, ui.scroll_y);

    cx.g.clip_push(tx, ty, tw, th);
    let line_top = |i: usize| ty + i as f32 * lh - sy;
    if focused {
        cx.g.fill_rect(tx, line_top(cl), tw, lh, pal.caret, 0.06);
    }
    for i in first..last {
        let line = cx.g.doc_line(&app.buf, i);
        let b = (line_top(i) + (lh - (asc + desc)) * 0.5 + asc).round();
        cx.g.draw(line, tx - sx, b, pal.text);
    }
    if app.buf.text().is_empty() && app.ui.marked.is_empty() {
        let ph = cx.g.label(FontSlot::Editor, "Start typing…");
        cx.g.draw(ph, tx, (line_top(0) + (lh - (asc + desc)) * 0.5 + asc).round(), pal.muted);
    }
    let caret_top = line_top(cl) + (lh - (asc + desc)) * 0.5;
    let mut caret_x = tx + cxp - sx;
    if !app.ui.marked.is_empty() && app.ui.focus == Focus::Notes {
        let t = cx.g.transient(FontSlot::Editor, &app.ui.marked);
        let m = t.line();
        cx.g.draw(m, caret_x, (caret_top + asc).round(), pal.muted);
        cx.g.fill_rect(caret_x, caret_top + asc + desc * 0.5, m.width, s.max(1.0), pal.caret, 1.0);
        caret_x += m.width;
    }
    if app.ui.focus == Focus::Notes && app.caret_on() {
        cx.g.fill_rect(caret_x.round(), caret_top, (2.0 * s).round().max(2.0), asc + desc, pal.caret, 1.0);
    }
    cx.g.clip_pop();
    if max_sy > 0.0 {
        let bar_h = (th * th / (lines as f32 * lh)).max(24.0 * s);
        let bar_y = ty + (th - bar_h) * (sy / max_sy);
        cx.g.fill_round_rect((fx + fw - 10.0) * s, bar_y, 4.0 * s, bar_h, 2.0 * s, pal.muted, 0.45);
    }
    app.ui.field = crate::app::FieldLayout {
        text_px: Rect { x: tx, y: ty, w: tw, h: th },
        line_h_px: lh,
        caret_pt: Rect { x: caret_x / s, y: caret_top / s, w: 2.0, h: (asc + desc) / s },
    };
}

// ───────────────────────── overlays ─────────────────────────

fn hud(app: &App, cx: &mut Cx, vp: Rect) {
    let p = cx.pal;
    let (bw, bh) = (330.0, 118.0);
    let (x, y) = (vp.x + vp.w - bw - 14.0, vp.y + 12.0);
    cx.round(x, y, bw, bh, 10.0, p.secondary, 0.94);
    let (p50, p99, max) = app.stats.percentiles();
    let budget = app.specs.tier().frame_budget_ms();
    let st = &app.stats;
    let over = p99 > budget;
    let lines = [
        stackstr::fmt::<96>(format_args!("frame {:>6.2} ms  p50 {:.2}  p99 {:.2}", st.last_ms, p50, p99)),
        stackstr::fmt::<96>(format_args!("budget {:.2} ms  {}  max {:.2}", budget, if over { "OVER" } else { "ok" }, max)),
        stackstr::fmt::<96>(format_args!("allocs/frame {}   frames {}", st.last_allocs, st.frames)),
        stackstr::fmt::<96>(format_args!(
            "heap {:.1} MB  peak {:.1} MB",
            alloc_count::live_bytes() as f32 / 1_048_576.0,
            alloc_count::peak_bytes() as f32 / 1_048_576.0
        )),
        stackstr::fmt::<96>(format_args!("nodes {}  items {}  hits {}", group(app.tree.len() as u64), app.items.len(), cx.hits.len())),
    ];
    for (i, l) in lines.iter().enumerate() {
        let c = if i == 1 && over { p.danger } else { p.on_secondary };
        cx.text_t(FontSlot::Mono, l.as_str(), x + 14.0, y + 8.0 + i as f32 * 20.0, 20.0, c, false);
    }
}

fn toast(app: &App, cx: &mut Cx, vp: Rect, h: f32) {
    let Some((msg, _)) = &app.ui.toast else { return };
    let p = cx.pal;
    let s = cx.s;
    let t = cx.g.transient(FontSlot::Ui, msg);
    let tw = t.line().width / s + 36.0;
    let (x, y) = ((vp.x + (vp.w - tw) * 0.5).round(), h - STATUS_H - 52.0);
    let (bg, fg) = if contrast(p.active_bg, p.primary) >= 1.5 { (p.active_bg, p.active_fg) } else { (p.secondary, p.on_secondary) };
    cx.round(x, y, tw, 34.0, 17.0, bg, 0.97);
    let b = cx.baseline(FontSlot::Ui, y * s, 34.0 * s);
    cx.g.draw(t.line(), ((x + 18.0) * s).round(), b, fg);
}

// ───────────────────────── input resolution ─────────────────────────

/// Mouse button down at (x, y) points.
pub fn mouse_down(app: &mut App, g: &mut Gfx, x: f32, y: f32, clicks: u32) {
    if app.hit_test(x, y) == Some(Action::FieldText) {
        place_caret(app, g, x, y);
        app.dispatch(Action::FieldText);
        return;
    }
    app.on_mouse_down(x, y, clicks);
}

/// Full click (down + up) — scripts and tests.
pub fn click(app: &mut App, g: &mut Gfx, x: f32, y: f32) {
    mouse_down(app, g, x, y, 1);
    app.on_mouse_up(x, y);
}

fn place_caret(app: &mut App, g: &mut Gfx, x: f32, y: f32) {
    let s = g.scale();
    let f = app.ui.field;
    if f.line_h_px <= 0.0 {
        return;
    }
    let row = ((y * s - f.text_px.y + app.ui.scroll_y) / f.line_h_px).floor().max(0.0) as usize;
    let row = row.min(app.buf.line_count() - 1);
    let line = g.doc_line(&app.buf, row);
    let idx16 = g.index_at(line, x * s - f.text_px.x + app.ui.scroll_x);
    let byte = crate::editor::byte_at_utf16(app.buf.line(row), idx16);
    app.buf.set_cursor_line_byte(row, byte);
}

/// Apply one scripted input exactly as the platform layer would.
pub fn apply(app: &mut App, g: &mut Gfx, op: &ScriptOp, clipboard: &mut String) {
    match op {
        ScriptOp::Type(t) => app.on_text(t),
        ScriptOp::Key(k, m) => app.on_key(*k, *m),
        ScriptOp::Shortcut(c, m) => {
            let mut b = [0u8; 4];
            app.on_shortcut(c.encode_utf8(&mut b), *m);
        }
        ScriptOp::Click(x, y) => {
            app.on_mouse_move(*x, *y);
            click(app, g, *x, *y);
        }
        ScriptOp::DoubleClick(x, y) => {
            click(app, g, *x, *y);
            frame(app, g);
            mouse_down(app, g, *x, *y, 2);
            app.on_mouse_up(*x, *y);
        }
        ScriptOp::Drag(x0, y0, x1, y1) => {
            mouse_down(app, g, *x0, *y0, 1);
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                app.on_mouse_drag(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            }
            app.on_mouse_up(*x1, *y1);
        }
        ScriptOp::Move(x, y) => {
            app.on_mouse_move(*x, *y);
        }
        ScriptOp::Scroll(dy) => app.on_scroll(0.0, *dy, Default::default()),
        ScriptOp::Act(a) => app.dispatch(*a),
        ScriptOp::Cd(p) => {
            if !app.cd(p) {
                eprintln!("maxnager(headless): cd: no indexed folder {p:?}");
            }
        }
        ScriptOp::ClickOn(p) => {
            let hit = app.resolve(p).and_then(|id| app.hits.iter().rev().find(|h| h.action == Action::Select(id)).map(|h| h.rect));
            match hit {
                Some(r) => {
                    let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
                    app.on_mouse_move(x, y);
                    click(app, g, x, y);
                }
                None => eprintln!("maxnager(headless): clickon: {p:?} is not on screen"),
            }
        }
        ScriptOp::Sel(p) => match app.resolve(p) {
            Some(id) => app.reveal_in_place(id),
            None => eprintln!("maxnager(headless): sel: no indexed node {p:?}"),
        },
        ScriptOp::Wait(ms) => {
            for _ in 0..(*ms / 16).max(1) {
                app.cam.step(0.016, app.items.len());
            }
            app.wait_for_search(5.0);
        }
    }
    for e in std::mem::take(&mut app.effects) {
        match e {
            Effect::Copy(s) => *clipboard = s,
            Effect::Paste => {
                let text = clipboard.clone();
                app.on_text(&text);
            }
            other => eprintln!("maxnager(headless): effect not executed: {other:?}"),
        }
    }
}
