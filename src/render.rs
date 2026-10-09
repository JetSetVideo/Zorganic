//! Immediate-mode renderer: draws the whole UI from `App` state into `Gfx`
//! and rebuilds the hit list that cursor input is resolved against.
//!
//! Layout is in points (top-left origin); drawing converts to pixels with
//! the backing scale. Surfaces follow the 3-Click Utility Law:
//!   1 click  — toolbar (typography, background, theme, settings, help)
//!   2 clicks — Settings › General / System / Identity / Help
//!   3 clicks — Settings › Identity › Copy / Regenerate Secret_ID

use crate::alloc_count;
use crate::app::{Action, App, Effect, FieldLayout, Hit, Rect, Tab};
use crate::config::APP_VERSION;
use crate::editor::{byte_at_utf16, utf16_len};
use crate::platform::macos::gfx::{FontSlot, Gfx};
use crate::script::ScriptOp;
use crate::stackstr;
use crate::sysinfo::bytes_h;
use crate::theme::{BG_PRESETS, Palette, Rgb, Theme, contrast};
use std::time::Instant;

pub const TOOLBAR_H: f32 = 48.0;
pub const STATUS_H: f32 = 28.0;
pub const PANEL_W: f32 = 404.0;
pub const BTN_H: f32 = 28.0;
pub const FIELD_PAD: f32 = 28.0;
pub const MAX_FIELD_W: f32 = 860.0;

const HELP_LINES: [&str; 13] = [
    "1 click  ·  toolbar — size, spacing, typeface, background, theme",
    "2 clicks ·  Settings › General · System · Identity · Help",
    "3 clicks ·  Settings › Identity › Copy / Regenerate Secret_ID",
    "",
    "⌘=  ⌘−        font size        ⌘-scroll  zoom",
    "⌘]  ⌘[        line spacing      ⌘0  reset typography",
    "⌘J  typeface    ⌘B  background    ⌘T  theme",
    "⌘,  settings     ⌘I  performance HUD    esc  close",
    "⌘S  save         ⌘C  copy document     ⌘V  paste",
    "⌥←/→  word     ⌘←/→  line     ⌘↑/↓  document",
    "⌥⌫  delete word     ⌘⌫  delete to line start",
    "",
    "Dead keys and input methods (é, ü, 日本) are supported.",
];

/// Render one complete frame. Steady state: zero Rust heap allocations.
pub fn frame(app: &mut App, g: &mut Gfx) {
    let t0 = Instant::now();
    let a0 = alloc_count::thread_allocations();
    let pal = app.palette();
    let s = g.scale();
    let (w, h) = (g.width() as f32 / s, g.height() as f32 / s);
    g.sync_editor_font(&app.cfg.font_family, app.cfg.font_size * s);
    app.hits.clear();
    g.clear(pal.primary);

    field(app, g, &pal, w, h);
    toolbar(app, g, &pal, w);
    status_bar(app, g, &pal, w, h);
    if app.ui.settings_open {
        panel(app, g, &pal, w, h);
    }
    if app.cfg.show_hud {
        hud(app, g, &pal, w);
    }
    toast(app, g, &pal, w, h);

    app.dirty = false;
    app.stats.record(t0.elapsed().as_secs_f32() * 1000.0, alloc_count::thread_allocations() - a0);
}

// ───────────────────────── primitives ─────────────────────────

fn baseline(g: &Gfx, slot: FontSlot, top_px: f32, h_px: f32) -> f32 {
    let (a, d) = g.metrics(slot);
    (top_px + (h_px - (a + d)) * 0.5 + a).round()
}

/// Cached label vertically centred in a row; returns width in points.
fn text(g: &mut Gfx, slot: FontSlot, s: &str, x: f32, y: f32, row_h: f32, c: Rgb) -> f32 {
    let sc = g.scale();
    let line = g.label(slot, s);
    let b = baseline(g, slot, y * sc, row_h * sc);
    g.draw(line, (x * sc).round(), b, c);
    line.width / sc
}

/// Per-frame label (not cached). `align_right` draws ending at x.
fn text_t(g: &mut Gfx, slot: FontSlot, s: &str, x: f32, y: f32, row_h: f32, c: Rgb, align_right: bool) -> f32 {
    let sc = g.scale();
    let t = g.transient(slot, s);
    let line = t.line();
    let b = baseline(g, slot, y * sc, row_h * sc);
    let px = if align_right { x * sc - line.width } else { x * sc };
    g.draw(line, px.round(), b, c);
    line.width / sc
}

fn button_w(g: &mut Gfx, label: &str) -> f32 {
    g.label(FontSlot::Ui, label).width / g.scale() + 22.0
}

fn button(app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, y: f32, label: &str, action: Action, active: bool) -> f32 {
    let s = g.scale();
    let w = button_w(g, label);
    let hovered = app.ui.hover == Some(action);
    let bg = if active {
        pal.active_bg
    } else if hovered {
        pal.secondary.mix(pal.on_secondary, 0.16)
    } else {
        pal.secondary.mix(pal.on_secondary, 0.07)
    };
    g.fill_round_rect(x * s, y * s, w * s, BTN_H * s, 7.0 * s, bg, 1.0);
    let fg = if active { pal.active_fg } else { pal.on_secondary };
    text(g, FontSlot::Ui, label, x + 11.0, y, BTN_H, fg);
    app.hits.push(Hit { rect: Rect { x, y, w, h: BTN_H }, action });
    w
}

fn hairline(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
    let s = g.scale();
    g.fill_rect(x * s, y * s, (w * s).max(1.0), (h * s).max(1.0), c, 1.0);
}

// ───────────────────────── regions ─────────────────────────

fn toolbar(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32) {
    let s = g.scale();
    g.fill_rect(0.0, 0.0, w * s, TOOLBAR_H * s, pal.secondary, 1.0);
    hairline(g, 0.0, TOOLBAR_H - 1.0 / s, w, 0.0, pal.secondary.mix(pal.on_secondary, 0.14));
    let by = (TOOLBAR_H - BTN_H) * 0.5;
    let mut x = 18.0;
    x += text(g, FontSlot::UiBold, "Maxnager", x, 0.0, TOOLBAR_H, pal.active_bg) + 20.0;
    x += button(app, g, pal, x, by, "A−", Action::FontDown, false) + 4.0;
    x += button(app, g, pal, x, by, "A+", Action::FontUp, false) + 12.0;
    x += button(app, g, pal, x, by, "↕ −", Action::LineDown, false) + 4.0;
    x += button(app, g, pal, x, by, "↕ +", Action::LineUp, false) + 12.0;
    let family = std::mem::take(&mut app.cfg.font_family);
    x += button(app, g, pal, x, by, &family, Action::CycleFont, false) + 4.0;
    app.cfg.font_family = family;
    x += swatch_button(app, g, pal, x, by) + 4.0;
    button(app, g, pal, x, by, app.cfg.theme.name(), Action::CycleTheme, false);

    let mut rx = w - 18.0;
    rx -= button_w(g, "Settings");
    let open = app.ui.settings_open;
    button(app, g, pal, rx, by, "Settings", Action::ToggleSettings, open);
    rx -= button_w(g, "?") + 6.0;
    button(app, g, pal, rx, by, "?", Action::OpenTab(Tab::Help), open && app.ui.tab == Tab::Help);
}

fn swatch_button(app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, y: f32) -> f32 {
    let s = g.scale();
    let w = button_w(g, "Background") + 20.0;
    let hovered = app.ui.hover == Some(Action::CycleBackground);
    let bg = pal.secondary.mix(pal.on_secondary, if hovered { 0.16 } else { 0.07 });
    g.fill_round_rect(x * s, y * s, w * s, BTN_H * s, 7.0 * s, bg, 1.0);
    let (sx, sy, sw) = (x + 10.0, y + (BTN_H - 14.0) * 0.5, 14.0);
    g.fill_round_rect(sx * s, sy * s, sw * s, sw * s, 4.0 * s, pal.on_secondary.mix(pal.secondary, 0.5), 1.0);
    g.fill_round_rect((sx + 1.0) * s, (sy + 1.0) * s, (sw - 2.0) * s, (sw - 2.0) * s, 3.0 * s, pal.primary, 1.0);
    text(g, FontSlot::Ui, "Background", x + 31.0, y, BTN_H, pal.on_secondary);
    app.hits.push(Hit { rect: Rect { x, y, w, h: BTN_H }, action: Action::CycleBackground });
    w
}

fn field(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32, h: f32) {
    let s = g.scale();
    let lh = (app.cfg.font_size * app.cfg.line_spacing * s).max(1.0);
    let (asc, desc) = g.metrics(FontSlot::Editor);
    let region_w = if app.ui.settings_open && w > PANEL_W + 420.0 { w - PANEL_W } else { w };
    let fw = (region_w - 96.0).min(MAX_FIELD_W).max(200.0);
    let top = TOOLBAR_H + 24.0;
    let avail = (h - STATUS_H - 24.0 - top).max(80.0);
    let lines = app.buf.line_count();
    let content = lines as f32 * lh / s + 2.0 * FIELD_PAD;
    let min_h = (3.0 * lh / s + 2.0 * FIELD_PAD).min(avail);
    let fh = content.max(min_h).min(avail);
    let fx = ((region_w - fw) * 0.5).round();
    let fy = (top + (avail - fh) * 0.5).round();

    let bw = s.max(1.0);
    let border = if app.ui.focused { pal.caret.mix(pal.border, 0.45) } else { pal.border };
    g.fill_round_rect(fx * s, fy * s, fw * s, fh * s, 14.0 * s, border, 1.0);
    g.fill_round_rect(fx * s + bw, fy * s + bw, fw * s - 2.0 * bw, fh * s - 2.0 * bw, 14.0 * s - bw, pal.surface, 1.0);
    app.hits.push(Hit { rect: Rect { x: fx, y: fy, w: fw, h: fh }, action: Action::FieldText });

    let (tx, ty) = ((fx + FIELD_PAD) * s, (fy + FIELD_PAD) * s);
    let (tw, th) = ((fw - 2.0 * FIELD_PAD) * s, (fh - 2.0 * FIELD_PAD) * s);

    let (cl, cb) = app.buf.cursor_line_col();
    let cline = g.doc_line(&app.buf, cl);
    let cx = g.offset_for(cline, utf16_len(&app.buf.line(cl)[..cb]));

    // Keep the caret in view after edits / navigation.
    let ui = &mut app.ui;
    if ui.follow_caret {
        let ctop = cl as f32 * lh;
        if ctop < ui.scroll_y {
            ui.scroll_y = ctop;
        }
        if ctop + lh > ui.scroll_y + th {
            ui.scroll_y = ctop + lh - th;
        }
        if cx < ui.scroll_x {
            ui.scroll_x = (cx - tw * 0.25).max(0.0);
        }
        if cx > ui.scroll_x + tw - 4.0 * s {
            ui.scroll_x = cx - tw * 0.75;
        }
        ui.follow_caret = false;
    }
    let overflow = lines as f32 * lh - th;
    let max_sy = if overflow > 0.5 { overflow } else { 0.0 };
    ui.scroll_y = ui.scroll_y.clamp(0.0, max_sy);

    let first = ((ui.scroll_y / lh).floor() as usize).min(lines - 1);
    let last = (((ui.scroll_y + th) / lh).ceil() as usize).min(lines);
    let mut widest = cx;
    for i in first..last {
        widest = widest.max(g.doc_line(&app.buf, i).width);
    }
    let ui = &mut app.ui;
    ui.scroll_x = ui.scroll_x.clamp(0.0, (widest - tw + 4.0 * s).max(0.0));
    let (sx, sy) = (ui.scroll_x, ui.scroll_y);

    g.clip_push(tx, ty, tw, th);
    let line_top = |i: usize| ty + i as f32 * lh - sy;
    g.fill_rect(tx, line_top(cl), tw, lh, pal.caret, 0.06);
    for i in first..last {
        let line = g.doc_line(&app.buf, i);
        let b = (line_top(i) + (lh - (asc + desc)) * 0.5 + asc).round();
        g.draw(line, tx - sx, b, pal.text);
    }
    if app.buf.text().is_empty() && app.ui.marked.is_empty() {
        let ph = g.label(FontSlot::Editor, "Start typing…");
        g.draw(ph, tx, (line_top(0) + (lh - (asc + desc)) * 0.5 + asc).round(), pal.muted);
    }
    let caret_top = line_top(cl) + (lh - (asc + desc)) * 0.5;
    let mut caret_x = tx + cx - sx;
    if !app.ui.marked.is_empty() {
        // IME composition (dead keys, CJK): drawn inline and underlined.
        let t = g.transient(FontSlot::Editor, &app.ui.marked);
        let m = t.line();
        g.draw(m, caret_x, (caret_top + asc).round(), pal.muted);
        g.fill_rect(caret_x, caret_top + asc + desc * 0.5, m.width, s.max(1.0), pal.caret, 1.0);
        caret_x += m.width;
    }
    let caret_on = app.caret_on();
    if caret_on {
        g.fill_rect(caret_x.round(), caret_top, (2.0 * s).round().max(2.0), asc + desc, pal.caret, 1.0);
    }
    g.clip_pop();
    app.ui.caret_drawn = caret_on;

    if max_sy > 0.0 {
        let bar_h = (th * th / (lines as f32 * lh)).max(24.0 * s);
        let bar_y = ty + (th - bar_h) * (sy / max_sy);
        g.fill_round_rect((fx + fw - 10.0) * s, bar_y, 4.0 * s, bar_h, 2.0 * s, pal.muted, 0.45);
    }

    app.ui.field = FieldLayout {
        text_px: Rect { x: tx, y: ty, w: tw, h: th },
        line_h_px: lh,
        caret_pt: Rect { x: caret_x / s, y: caret_top / s, w: 2.0, h: (asc + desc) / s },
    };
}

fn status_bar(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32, h: f32) {
    let s = g.scale();
    let y0 = h - STATUS_H;
    g.fill_rect(0.0, y0 * s, w * s, STATUS_H * s, pal.secondary, 1.0);
    hairline(g, 0.0, y0, w, 0.0, pal.secondary.mix(pal.on_secondary, 0.14));
    let dim = pal.on_secondary.mix(pal.secondary, 0.3);
    let b = &app.buf;
    let left = stackstr::fmt::<160>(format_args!(
        "Ln {}, Col {}    ·    {} lines    ·    {} words    ·    {} chars",
        b.cursor_line() + 1,
        b.cursor_col_chars() + 1,
        b.line_count(),
        b.word_count(),
        b.char_count()
    ));
    text_t(g, FontSlot::UiSmall, left.as_str(), 18.0, y0, STATUS_H, dim, false);
    let c = &app.cfg;
    let right = stackstr::fmt::<160>(format_args!(
        "{} · {:.0} pt · {:.1}× · {}    v{}",
        c.theme.name(),
        c.font_size,
        c.line_spacing,
        c.font_family,
        APP_VERSION
    ));
    text_t(g, FontSlot::UiSmall, right.as_str(), w - 18.0, y0, STATUS_H, dim, true);
}

fn panel(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32, h: f32) {
    let s = g.scale();
    let x0 = (w - PANEL_W).max(0.0);
    let y0 = TOOLBAR_H;
    let ph = h - TOOLBAR_H - STATUS_H;
    g.fill_rect(x0 * s, y0 * s, PANEL_W * s, ph * s, pal.secondary, 1.0);
    hairline(g, x0, y0, 0.0, ph, pal.secondary.mix(pal.on_secondary, 0.18));
    app.hits.push(Hit { rect: Rect { x: x0, y: y0, w: PANEL_W, h: ph }, action: Action::PanelBlock });

    let mut x = x0 + 18.0;
    for t in Tab::ALL {
        x += button(app, g, pal, x, y0 + 16.0, t.name(), Action::OpenTab(t), app.ui.tab == t) + 6.0;
    }
    let cx = x0 + 18.0;
    let cy = y0 + 16.0 + BTN_H + 22.0;
    // Long values (paths, digests) never bleed past the panel edge.
    g.clip_push(x0 * s, y0 * s, (PANEL_W - 14.0) * s, ph * s);
    match app.ui.tab {
        Tab::General => general_tab(app, g, pal, cx, cy),
        Tab::System => {
            rows_tab(app, g, pal, cx, cy, false);
        }
        Tab::Identity => identity_tab(app, g, pal, cx, cy),
        Tab::Help => help_tab(app, g, pal, cx, cy),
    }
    g.clip_pop();
}

const ROW_H: f32 = 40.0;
const VALUE_X: f32 = 118.0;

fn row_label(g: &mut Gfx, pal: &Palette, x: f32, y: f32, label: &str) {
    text(g, FontSlot::UiSmall, label, x, y, BTN_H, pal.on_secondary.mix(pal.secondary, 0.35));
}

fn general_tab(app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, mut y: f32) {
    let s = g.scale();
    let vx = x + VALUE_X;
    row_label(g, pal, x, y, "Theme");
    let mut bx = vx;
    for t in Theme::ALL {
        bx += button(app, g, pal, bx, y, t.name(), Action::SetTheme(t), app.cfg.theme == t) + 6.0;
    }
    y += ROW_H;

    row_label(g, pal, x, y, "Background");
    let (sw, gap) = (22.0, 6.0);
    for (i, (_, bg)) in BG_PRESETS.iter().enumerate() {
        let sx = vx + i as f32 * (sw + gap);
        let sy = y + (BTN_H - sw) * 0.5;
        let col = bg.unwrap_or_else(|| app.cfg.theme.palette(None).primary);
        let selected = app.cfg.background == *bg;
        let ring = if selected { pal.active_bg } else { pal.on_secondary.mix(pal.secondary, 0.6) };
        let inset = if selected { 2.5 } else { 1.0 };
        g.fill_round_rect((sx - 1.0) * s, (sy - 1.0) * s, (sw + 2.0) * s, (sw + 2.0) * s, 7.0 * s, ring, 1.0);
        g.fill_round_rect((sx - 1.0 + inset) * s, (sy - 1.0 + inset) * s, (sw + 2.0 - 2.0 * inset) * s, (sw + 2.0 - 2.0 * inset) * s, (7.0 - inset) * s, col, 1.0);
        app.hits.push(Hit { rect: Rect { x: sx, y: sy, w: sw, h: sw }, action: Action::SetBackground(i as u8) });
    }
    y += BTN_H + 2.0;
    let idx = BG_PRESETS.iter().position(|(_, bg)| *bg == app.cfg.background);
    let name = idx.map_or("Custom", |i| BG_PRESETS[i].0);
    let hexs = stackstr::fmt::<48>(format_args!("{} · #{:02X}{:02X}{:02X}", name, pal.primary.0, pal.primary.1, pal.primary.2));
    text_t(g, FontSlot::UiSmall, hexs.as_str(), vx, y, 18.0, pal.on_secondary.mix(pal.secondary, 0.4), false);
    y += ROW_H - 8.0;

    row_label(g, pal, x, y, "Typeface");
    let family = std::mem::take(&mut app.cfg.font_family);
    button(app, g, pal, vx, y, &family, Action::CycleFont, false);
    app.cfg.font_family = family;
    y += ROW_H;

    row_label(g, pal, x, y, "Size");
    let mut bx = vx + button(app, g, pal, vx, y, "A−", Action::FontDown, false) + 10.0;
    let v = stackstr::fmt::<24>(format_args!("{:.0} pt", app.cfg.font_size));
    bx += text_t(g, FontSlot::Ui, v.as_str(), bx, y, BTN_H, pal.on_secondary, false) + 10.0;
    button(app, g, pal, bx, y, "A+", Action::FontUp, false);
    y += ROW_H;

    row_label(g, pal, x, y, "Line spacing");
    let mut bx = vx + button(app, g, pal, vx, y, "↕ −", Action::LineDown, false) + 10.0;
    let v = stackstr::fmt::<24>(format_args!("{:.1}×", app.cfg.line_spacing));
    bx += text_t(g, FontSlot::Ui, v.as_str(), bx, y, BTN_H, pal.on_secondary, false) + 10.0;
    button(app, g, pal, bx, y, "↕ +", Action::LineUp, false);
    y += ROW_H;

    row_label(g, pal, x, y, "Perf HUD");
    let on = app.cfg.show_hud;
    button(app, g, pal, vx, y, if on { "On" } else { "Off" }, Action::ToggleHud, on);
    y += ROW_H;

    row_label(g, pal, x, y, "Typography");
    let bx = vx + button(app, g, pal, vx, y, "Reset", Action::ResetTypography, false) + 6.0;
    button(app, g, pal, bx, y, "Save now", Action::Save, false);
    y += ROW_H + 8.0;

    let path = app.paths.config.to_string_lossy();
    text(g, FontSlot::UiSmall, &path, x, y, 18.0, pal.on_secondary.mix(pal.secondary, 0.45));
}

fn rows_tab(app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, mut y: f32, identity: bool) -> f32 {
    let label_c = pal.on_secondary.mix(pal.secondary, 0.35);
    let (rows, slot, title) = if identity {
        (&app.id_rows, FontSlot::Mono, "Instance identity")
    } else {
        (&app.spec_rows, FontSlot::Ui, "Hardware profile")
    };
    text(g, FontSlot::UiBold, title, x, y, 20.0, pal.on_secondary);
    y += 30.0;
    for (k, v) in rows.iter() {
        text(g, FontSlot::UiSmall, k, x, y, 24.0, label_c);
        text(g, slot, v, x + 96.0, y, 24.0, pal.on_secondary);
        y += 24.0;
    }
    y
}

fn identity_tab(app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, y: f32) {
    let mut y = rows_tab(app, g, pal, x, y, true) + 16.0;
    let bx = x + button(app, g, pal, x, y, "Copy Secret_ID", Action::CopySecret, false) + 8.0;
    button(app, g, pal, bx, y, "Regenerate Secret_ID", Action::RegenerateSecret, false);
    y += BTN_H + 16.0;
    let note = pal.on_secondary.mix(pal.secondary, 0.4);
    text(g, FontSlot::UiSmall, "256-bit kernel CSPRNG nonce ⊕ host UUID ⊕ model ⊕ CPU ⊕ version", x, y, 18.0, note);
    text(g, FontSlot::UiSmall, "→ SHA-256. Re-minted automatically if the hardware anchor changes.", x, y + 18.0, 18.0, note);
}

fn help_tab(_app: &mut App, g: &mut Gfx, pal: &Palette, x: f32, mut y: f32) {
    text(g, FontSlot::UiBold, "3-Click Utility Law", x, y, 20.0, pal.on_secondary);
    y += 30.0;
    for line in HELP_LINES {
        text(g, FontSlot::UiSmall, line, x, y, 22.0, pal.on_secondary);
        y += 22.0;
    }
}

fn hud(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32) {
    let s = g.scale();
    let right = if app.ui.settings_open { w - PANEL_W } else { w };
    let (bw, bh) = (318.0, 116.0);
    let (x, y) = (right - bw - 16.0, TOOLBAR_H + 14.0);
    g.fill_round_rect(x * s, y * s, bw * s, bh * s, 10.0 * s, pal.secondary, 0.94);
    let (p50, p99, max) = app.stats.percentiles();
    let tier = app.specs.tier();
    let budget = tier.frame_budget_ms();
    let st = &app.stats;
    let over = p99 > budget;
    let fg = pal.on_secondary;
    let lines = [
        stackstr::fmt::<96>(format_args!("frame {:>6.2} ms  p50 {:.2}  p99 {:.2}", st.last_ms, p50, p99)),
        stackstr::fmt::<96>(format_args!("budget {:.2} ms  {}  max {:.2}", budget, if over { "OVER" } else { "ok" }, max)),
        stackstr::fmt::<96>(format_args!("allocs/frame {}   frames {}", st.last_allocs, st.frames)),
        stackstr::fmt::<96>(format_args!(
            "heap {:.1} MB  peak {:.1} MB",
            alloc_count::live_bytes() as f32 / 1_048_576.0,
            alloc_count::peak_bytes() as f32 / 1_048_576.0
        )),
        stackstr::fmt::<96>(format_args!(
            "canvas {}×{} @{}x  lines {}/{}",
            g.width(),
            g.height(),
            s,
            g.doc_lines_resident(),
            app.buf.line_count()
        )),
    ];
    for (i, l) in lines.iter().enumerate() {
        let c = if i == 1 && over { pal.danger } else { fg };
        text_t(g, FontSlot::Mono, l.as_str(), x + 14.0, y + 8.0 + i as f32 * 20.0, 20.0, c, false);
    }
}

fn toast(app: &mut App, g: &mut Gfx, pal: &Palette, w: f32, h: f32) {
    let Some((msg, _)) = &app.ui.toast else { return };
    let s = g.scale();
    let t = g.transient(FontSlot::Ui, msg);
    let tw = t.line().width / s + 36.0;
    let region_w = if app.ui.settings_open && w > PANEL_W + 420.0 { w - PANEL_W } else { w };
    let (x, y) = (((region_w - tw) * 0.5).round(), h - STATUS_H - 52.0);
    // The pill floats over the canvas, so it needs contrast against primary.
    let (bg, fg) = if contrast(pal.active_bg, pal.primary) >= 1.5 {
        (pal.active_bg, pal.active_fg)
    } else {
        (pal.secondary, pal.on_secondary)
    };
    g.fill_round_rect(x * s, y * s, tw * s, 34.0 * s, 17.0 * s, bg, 0.97);
    let b = baseline(g, FontSlot::Ui, y * s, 34.0 * s);
    g.draw(t.line(), ((x + 18.0) * s).round(), b, fg);
}

// ───────────────────────── input resolution ─────────────────────────

/// Resolve a click (points) against last frame's hit list.
pub fn click(app: &mut App, g: &mut Gfx, x: f32, y: f32) {
    match app.hit_test(x, y) {
        Some(Action::FieldText) => {
            place_caret(app, g, x, y);
            app.dispatch(Action::FieldText);
        }
        Some(a) => app.dispatch(a),
        None => {}
    }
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
    let byte = byte_at_utf16(app.buf.line(row), idx16);
    app.buf.set_cursor_line_byte(row, byte);
}

/// Apply one scripted input exactly as the platform layer would.
pub fn apply(app: &mut App, g: &mut Gfx, op: &ScriptOp, clipboard: &mut String) {
    match op {
        ScriptOp::Type(t) => app.on_text(t),
        ScriptOp::Key(k, m) => app.on_key(*k, *m),
        ScriptOp::Shortcut(c, m) => app.on_shortcut(*c, *m),
        ScriptOp::Click(x, y) => {
            app.on_mouse_move(*x, *y);
            click(app, g, *x, *y);
        }
        ScriptOp::Move(x, y) => {
            app.on_mouse_move(*x, *y);
        }
        ScriptOp::Scroll(dy) => app.on_scroll(0.0, dy * g.scale(), Default::default()),
        ScriptOp::Act(a) => app.dispatch(*a),
    }
    for e in std::mem::take(&mut app.effects) {
        match e {
            Effect::Copy(s) => *clipboard = s,
            Effect::Paste => {
                let text = clipboard.clone();
                app.on_text(&text);
            }
            Effect::Quit => {}
        }
    }
}

/// Human-readable heap figure for reports.
pub fn heap_summary() -> String {
    format!("{} live / {} peak", bytes_h(alloc_count::live_bytes() as u64), bytes_h(alloc_count::peak_bytes() as u64))
}
