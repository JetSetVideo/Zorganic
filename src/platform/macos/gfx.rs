//! Gfx — the in-house software framebuffer plus a CoreText glyph cache.
//!
//! * Pixels: one `Vec<u32>` (0xAARRGGBB, premultiplied, opaque) that we own.
//!   Rect / rounded-rect / alpha fills are plain Rust loops over row slices.
//! * Glyphs: CoreText rasterises into the *same* memory via a
//!   CGBitmapContext wrapped around our buffer — no copies, no textures.
//! * Caches: UI labels keyed by (content hash, font slot); document lines
//!   built lazily per visible line and invalidated by buffer generation.
//!   A steady-state frame therefore performs zero Rust heap allocations.

use super::ffi::*;
use crate::editor::TextBuffer;
use crate::theme::Rgb;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FontSlot {
    Ui = 0,
    UiBold = 1,
    UiSmall = 2,
    Mono = 3,
    Tiny = 4,
    Title = 5,
    Big = 6,
    Editor = 7,
}

const UI_SLOTS: usize = 7;

struct Font {
    ct: CFTypeRef,
    attrs: CFTypeRef,
    ascent: f32,
    descent: f32,
}

impl Font {
    unsafe fn wrap(mut ct: CFTypeRef, size_px: f32) -> Font {
        if ct.is_null() {
            let name = cfstring("Helvetica");
            ct = CTFontCreateWithName(name, size_px as f64, null());
            CFRelease(name);
        }
        let keys = [kCTFontAttributeName, kCTForegroundColorFromContextAttributeName];
        let vals = [ct, kCFBooleanTrue];
        let attrs = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            vals.as_ptr(),
            2,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        Font { ct, attrs, ascent: CTFontGetAscent(ct) as f32, descent: CTFontGetDescent(ct) as f32 }
    }

    unsafe fn ui(kind: u32, size_px: f32) -> Font {
        Font::wrap(CTFontCreateUIFontForLanguage(kind, size_px as f64, null()), size_px)
    }

    /// Resolve by *family* name (e.g. "Avenir Next"), not PostScript name.
    unsafe fn family(name: &str, size_px: f32) -> Font {
        let n = cfstring(name);
        let keys = [kCTFontFamilyNameAttribute];
        let vals = [n];
        let dict = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            vals.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let desc = CTFontDescriptorCreateWithAttributes(dict);
        let ct = CTFontCreateWithFontDescriptor(desc, size_px as f64, null());
        CFRelease(desc);
        CFRelease(dict);
        CFRelease(n);
        Font::wrap(ct, size_px)
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.attrs);
            CFRelease(self.ct);
        }
    }
}

/// Shaped, immutable line of text (a retained CTLine) and its advance width.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    ct: CFTypeRef,
    pub width: f32,
}

impl Line {
    const EMPTY: Line = Line { ct: null(), width: 0.0 };

    fn release(self) {
        if !self.ct.is_null() {
            unsafe { CFRelease(self.ct) }
        }
    }
}

/// A line that is released when dropped (per-frame dynamic text).
pub struct TempLine(Line);

impl TempLine {
    pub fn line(&self) -> Line {
        self.0
    }
}

impl Drop for TempLine {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// Premultiplied ARGB bitmap of one icon glyph.
struct Sprite {
    w: usize,
    h: usize,
    px: Vec<u32>,
}

impl Sprite {
    unsafe fn render(glyph: &str, size: f32, cs: CFTypeRef) -> Sprite {
        let dim = (size * 1.35).ceil() as usize;
        let mut px = vec![0u32; dim * dim];
        let ctx = CGBitmapContextCreate(px.as_mut_ptr() as *mut c_void, dim, dim, 8, dim * 4, cs, BITMAP_ARGB32);
        if !ctx.is_null() {
            let font = Font::ui(UI_FONT_SYSTEM, size);
            let line = shape(&font, glyph);
            let mut asc = 0.0;
            let mut desc = 0.0;
            CTLineGetTypographicBounds(line.ct, &mut asc, &mut desc, null_mut());
            CGContextSetRGBFillColor(ctx, 0.55, 0.58, 0.64, 1.0);
            CGContextSetTextMatrix(ctx, IDENTITY);
            let x = (dim as f64 - line.width as f64) * 0.5;
            let y = (dim as f64 - (asc + desc)) * 0.5 + desc;
            CGContextSetTextPosition(ctx, x, y);
            CTLineDraw(line.ct, ctx);
            line.release();
            CGContextRelease(ctx);
        }
        Sprite { w: dim, h: dim, px }
    }
}

unsafe fn shape(font: &Font, text: &str) -> Line {
    let s = cfstring(text);
    if s.is_null() {
        return Line::EMPTY;
    }
    let a = CFAttributedStringCreate(null(), s, font.attrs);
    CFRelease(s);
    let ct = CTLineCreateWithAttributedString(a);
    CFRelease(a);
    let width = CTLineGetTypographicBounds(ct, null_mut(), null_mut(), null_mut()) as f32;
    Line { ct, width }
}

fn fnv1a(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

const LABEL_CACHE_CAP: usize = 1024;

pub struct Gfx {
    w: usize,
    h: usize,
    scale: f32,
    data: Vec<u32>,
    ctx: CGContextRef,
    cs: CFTypeRef,
    ui: [Font; UI_SLOTS],
    sprites: HashMap<(u64, u16), Sprite>,
    editor: Option<(String, f32, Font)>,
    labels: HashMap<(u64, u8), Line>,
    doc: Vec<Line>,
    doc_gen: u64,
    clip: [f32; 4],
    clip_stack: Vec<[f32; 4]>,
}

impl Gfx {
    /// `w`, `h` in device pixels; `scale` = backing scale factor.
    pub fn new(w: usize, h: usize, scale: f32) -> Gfx {
        let (cs, ui) = unsafe { (CGColorSpaceCreateWithName(kCGColorSpaceSRGB), Gfx::ui_fonts(scale)) };
        let mut g = Gfx {
            w: 0,
            h: 0,
            scale,
            data: Vec::new(),
            ctx: null_mut(),
            cs,
            ui,
            editor: None,
            labels: HashMap::with_capacity(LABEL_CACHE_CAP),
            sprites: HashMap::with_capacity(64),
            doc: Vec::with_capacity(256),
            doc_gen: u64::MAX,
            clip: [0.0; 4],
            clip_stack: Vec::with_capacity(8),
        };
        g.resize(w, h, scale);
        g
    }

    unsafe fn ui_fonts(s: f32) -> [Font; UI_SLOTS] {
        [
            Font::ui(UI_FONT_SYSTEM, 13.0 * s),
            Font::ui(UI_FONT_EMPHASIZED, 13.0 * s),
            Font::ui(UI_FONT_SYSTEM, 11.0 * s),
            Font::ui(UI_FONT_FIXED, 11.5 * s),
            Font::ui(UI_FONT_SYSTEM, 9.5 * s),
            Font::ui(UI_FONT_EMPHASIZED, 19.0 * s),
            Font::ui(UI_FONT_EMPHASIZED, 15.0 * s),
        ]
    }

    pub fn resize(&mut self, w: usize, h: usize, scale: f32) {
        let (w, h) = (w.max(1), h.max(1));
        if scale != self.scale {
            self.scale = scale;
            self.ui = unsafe { Gfx::ui_fonts(scale) };
            self.editor = None;
            self.clear_labels();
            self.sprites.clear();
            self.invalidate_doc();
        }
        if w == self.w && h == self.h && !self.ctx.is_null() {
            return;
        }
        unsafe {
            if !self.ctx.is_null() {
                CGContextRelease(self.ctx);
            }
            self.data.clear();
            self.data.resize(w * h, 0);
            self.ctx = CGBitmapContextCreate(self.data.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, self.cs, BITMAP_ARGB32);
            assert!(!self.ctx.is_null(), "CGBitmapContextCreate failed for {w}×{h}");
            CGContextSetShouldSmoothFonts(self.ctx, false);
            CGContextSetTextMatrix(self.ctx, IDENTITY);
        }
        self.w = w;
        self.h = h;
        self.clip = [0.0, 0.0, w as f32, h as f32];
    }

    pub fn width(&self) -> usize {
        self.w
    }

    pub fn height(&self) -> usize {
        self.h
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn pixels(&self) -> &[u32] {
        &self.data
    }

    pub(crate) fn context(&self) -> CGContextRef {
        self.ctx
    }

    // ───────────────────────── raster ─────────────────────────

    pub fn clear(&mut self, c: Rgb) {
        self.data.fill(c.argb());
    }

    /// Integer pixel span after clipping, or None if empty.
    fn span_bounds(&self, x: f32, y: f32, w: f32, h: f32) -> Option<(usize, usize, usize, usize)> {
        let x0 = x.round().max(self.clip[0]);
        let y0 = y.round().max(self.clip[1]);
        let x1 = (x + w).round().min(self.clip[2]);
        let y1 = (y + h).round().min(self.clip[3]);
        (x1 > x0 && y1 > y0).then_some((x0 as usize, y0 as usize, x1 as usize, y1 as usize))
    }

    #[inline]
    fn blend(dst: u32, c: Rgb, a: u32) -> u32 {
        let inv = 256 - a;
        let ch = |src: u8, shift: u32| ((src as u32 * a + ((dst >> shift) & 0xFF) * inv) >> 8) << shift;
        0xFF00_0000 | ch(c.0, 16) | ch(c.1, 8) | ch(c.2, 0)
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb, alpha: f32) {
        let Some((x0, y0, x1, y1)) = self.span_bounds(x, y, w, h) else { return };
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        let px = c.argb();
        for row in y0..y1 {
            let line = &mut self.data[row * self.w + x0..row * self.w + x1];
            if a >= 256 {
                line.fill(px);
            } else {
                for p in line {
                    *p = Gfx::blend(*p, c, a);
                }
            }
        }
    }

    /// Anti-aliased rounded rectangle (analytic corner coverage).
    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, alpha: f32) {
        let r = r.min(w * 0.5).min(h * 0.5);
        if r < 0.75 {
            return self.fill_rect(x, y, w, h, c, alpha);
        }
        let Some((x0, y0, x1, y1)) = self.span_bounds(x, y, w, h) else { return };
        let full = c.argb();
        for row in y0..y1 {
            let py = row as f32 + 0.5;
            let dy = if py < y + r {
                y + r - py
            } else if py > y + h - r {
                py - (y + h - r)
            } else {
                0.0
            };
            let base = row * self.w;
            // Only the corner columns need coverage math; the interior is one span.
            let (ix0, ix1) = if dy > 0.0 {
                (((x + r).ceil() as usize).clamp(x0, x1), ((x + w - r).floor() as usize).clamp(x0, x1))
            } else {
                (x0, x1)
            };
            let a_full = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
            for col in (x0..ix0).chain(ix1.max(ix0)..x1) {
                let px = col as f32 + 0.5;
                let dx = if px < x + r {
                    x + r - px
                } else if px > x + w - r {
                    px - (x + w - r)
                } else {
                    0.0
                };
                let cov = if dx > 0.0 && dy > 0.0 { (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0) } else { 1.0 };
                let a = (cov * alpha.clamp(0.0, 1.0) * 256.0) as u32;
                let p = &mut self.data[base + col];
                if a >= 256 {
                    *p = full;
                } else if a > 0 {
                    *p = Gfx::blend(*p, c, a);
                }
            }
            if ix1 > ix0 {
                let span = &mut self.data[base + ix0..base + ix1];
                if a_full >= 256 {
                    span.fill(full);
                } else if a_full > 0 {
                    for p in span {
                        *p = Gfx::blend(*p, c, a_full);
                    }
                }
            }
        }
    }

    /// Fill one row segment [xl, xr) with anti-aliased end pixels.
    fn span_aa(&mut self, row: usize, xl: f32, xr: f32, c: Rgb, a256: u32) {
        let lo = xl.max(self.clip[0]);
        let hi = xr.min(self.clip[2]);
        if hi <= lo {
            return;
        }
        let base = row * self.w;
        let (fl, fr) = (lo.floor() as usize, (hi.ceil() as usize).min(self.w));
        let full = c.argb();
        for col in fl..fr {
            let cov = ((col as f32 + 1.0).min(hi) - (col as f32).max(lo)).clamp(0.0, 1.0);
            let a = (cov * a256 as f32) as u32;
            let p = &mut self.data[base + col];
            if a >= 256 {
                *p = full;
            } else if a > 0 {
                *p = Gfx::blend(*p, c, a);
            }
        }
    }

    /// Scanline fill of a convex polygon (pixels), AA on left/right edges.
    pub fn fill_convex(&mut self, pts: &[(f32, f32)], c: Rgb, alpha: f32) {
        if pts.len() < 3 {
            return;
        }
        let a256 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        let (mut ymin, mut ymax) = (f32::MAX, f32::MIN);
        for &(_, y) in pts {
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
        let r0 = ymin.max(self.clip[1]).floor().max(0.0) as usize;
        let r1 = (ymax.min(self.clip[3]).ceil() as usize).min(self.h);
        for row in r0..r1 {
            let yc = row as f32 + 0.5;
            let (mut xl, mut xr) = (f32::MAX, f32::MIN);
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                if (p.1 <= yc && q.1 > yc) || (q.1 <= yc && p.1 > yc) {
                    let x = p.0 + (yc - p.1) * (q.0 - p.0) / (q.1 - p.1);
                    xl = xl.min(x);
                    xr = xr.max(x);
                }
            }
            if xr > xl {
                self.span_aa(row, xl, xr, c, a256);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgb, alpha: f32) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            return;
        }
        let (nx, ny) = (-dy / len * width * 0.5, dx / len * width * 0.5);
        self.fill_convex(&[(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)], c, alpha);
    }

    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, alpha: f32) {
        self.fill_round_rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r, c, alpha);
    }

    // ───────────────────────── icon sprites ─────────────────────────

    /// Draw a glyph/emoji icon centred at (cx, cy) px. Rasterised once per
    /// size bucket by CoreText, then blitted from the cache every frame.
    pub fn icon(&mut self, glyph: &str, size_px: f32, cx: f32, cy: f32, alpha: f32) {
        const BUCKETS: [u16; 12] = [12, 16, 20, 24, 30, 36, 44, 56, 72, 96, 128, 160];
        let want = size_px.max(8.0);
        let bucket = BUCKETS.iter().copied().find(|&b| b as f32 >= want).unwrap_or(160);
        let key = (fnv1a(glyph), bucket);
        if !self.sprites.contains_key(&key) {
            if self.sprites.len() > 512 {
                self.sprites.clear();
            }
            let sprite = unsafe { Sprite::render(glyph, bucket as f32, self.cs) };
            self.sprites.insert(key, sprite);
        }
        let Some(sp) = self.sprites.get(&key) else { return };
        let (sw, sh) = (sp.w, sp.h);
        let x0 = (cx - sw as f32 * 0.5).round() as isize;
        let y0 = (cy - sh as f32 * 0.5).round() as isize;
        let ga = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        let [clx, cly, crx, cry] = self.clip.map(|v| v as isize);
        for sy in 0..sh {
            let y = y0 + sy as isize;
            if y < cly || y >= cry {
                continue;
            }
            for sx in 0..sw {
                let x = x0 + sx as isize;
                if x < clx || x >= crx {
                    continue;
                }
                let s = sp.px[sy * sw + sx];
                let sa = (s >> 24) * ga >> 8;
                if sa == 0 {
                    continue;
                }
                let d = &mut self.data[y as usize * self.w + x as usize];
                let old = *d;
                let inv = 255 - sa;
                let ch = |sh: u32| {
                    let sc = ((s >> sh) & 0xFF) * ga >> 8;
                    ((sc + ((old >> sh) & 0xFF) * inv / 255).min(255)) << sh
                };
                *d = 0xFF00_0000 | ch(16) | ch(8) | ch(0);
            }
        }
    }

    /// Restrict fills *and* glyphs to a pixel rect (intersected with the
    /// current clip) until the matching [`Gfx::clip_pop`]. Nests.
    pub fn clip_push(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.clip_stack.push(self.clip);
        let c = self.clip;
        self.clip = [x.max(c[0]), y.max(c[1]), (x + w).min(c[2]), (y + h).min(c[3])];
        if self.clip[2] < self.clip[0] {
            self.clip[2] = self.clip[0];
        }
        if self.clip[3] < self.clip[1] {
            self.clip[3] = self.clip[1];
        }
        let [x0, y0, x1, y1] = self.clip;
        unsafe {
            CGContextSaveGState(self.ctx);
            CGContextClipToRect(self.ctx, NSRect::new(x0 as f64, (self.h as f32 - y1) as f64, (x1 - x0) as f64, (y1 - y0) as f64));
        }
    }

    pub fn clip_pop(&mut self) {
        if let Some(prev) = self.clip_stack.pop() {
            self.clip = prev;
            unsafe { CGContextRestoreGState(self.ctx) };
        }
    }

    // ───────────────────────── text ─────────────────────────

    fn font(&self, slot: FontSlot) -> &Font {
        match slot {
            FontSlot::Editor => self.editor.as_ref().map_or(&self.ui[0], |(_, _, f)| f),
            s => &self.ui[s as usize],
        }
    }

    /// (ascent, descent) in pixels.
    pub fn metrics(&self, slot: FontSlot) -> (f32, f32) {
        let f = self.font(slot);
        (f.ascent, f.descent)
    }

    /// Make sure the editor font matches the config; cheap no-op when equal.
    pub fn sync_editor_font(&mut self, family: &str, size_px: f32) {
        if let Some((f, px, _)) = &self.editor {
            if f == family && (px - size_px).abs() < 0.01 {
                return;
            }
        }
        self.editor = Some((family.to_string(), size_px, unsafe { Font::family(family, size_px) }));
        self.invalidate_doc();
        self.clear_labels();
    }

    fn clear_labels(&mut self) {
        for (_, l) in self.labels.drain() {
            l.release();
        }
    }

    /// Draw a cached label clipped to `max_w` px with an ellipsis.
    pub fn label_fit(&mut self, slot: FontSlot, text: &str, max_w: f32) -> Line {
        let line = self.label(slot, text);
        if line.width <= max_w || text.is_empty() {
            return line;
        }
        let per_char = line.width / text.chars().count().max(1) as f32;
        let keep = ((max_w / per_char).floor() as usize).saturating_sub(1).max(1);
        let mut s = crate::stackstr::StackStr::<192>::new();
        let _ = std::fmt::Write::write_str(&mut s, &text[..text.char_indices().nth(keep).map_or(text.len(), |(i, _)| i)]);
        let _ = std::fmt::Write::write_str(&mut s, "…");
        self.label(slot, s.as_str())
    }

    /// Cached shaped label — for text that is stable across frames.
    pub fn label(&mut self, slot: FontSlot, text: &str) -> Line {
        let key = (fnv1a(text), slot as u8);
        if let Some(l) = self.labels.get(&key) {
            return *l;
        }
        if self.labels.len() >= LABEL_CACHE_CAP {
            self.clear_labels();
        }
        let l = unsafe { shape(self.font(slot), text) };
        self.labels.insert(key, l);
        l
    }

    /// Uncached line for text that changes per frame (released on drop).
    pub fn transient(&self, slot: FontSlot, text: &str) -> TempLine {
        TempLine(unsafe { shape(self.font(slot), text) })
    }

    /// Draw a shaped line with its baseline at `baseline` (top-left space, px).
    pub fn draw(&mut self, line: Line, x: f32, baseline: f32, c: Rgb) {
        if line.ct.is_null() {
            return;
        }
        let (r, g, b) = c.unit();
        unsafe {
            CGContextSetRGBFillColor(self.ctx, r, g, b, 1.0);
            CGContextSetTextMatrix(self.ctx, IDENTITY);
            CGContextSetTextPosition(self.ctx, x as f64, (self.h as f32 - baseline) as f64);
            CTLineDraw(line.ct, self.ctx);
        }
    }

    fn invalidate_doc(&mut self) {
        for l in self.doc.drain(..) {
            l.release();
        }
        self.doc_gen = u64::MAX;
    }

    /// Shaped document line `i`, built on first use after each edit.
    pub fn doc_line(&mut self, buf: &TextBuffer, i: usize) -> Line {
        if self.doc_gen != buf.generation() || self.doc.len() != buf.line_count() {
            self.invalidate_doc();
            self.doc.resize(buf.line_count(), Line::EMPTY);
            self.doc_gen = buf.generation();
        }
        if self.doc[i].ct.is_null() {
            self.doc[i] = unsafe { shape(self.font(FontSlot::Editor), buf.line(i)) };
        }
        self.doc[i]
    }

    /// Lines currently shaped and resident (memory-bound evidence).
    pub fn doc_lines_resident(&self) -> usize {
        self.doc.iter().filter(|l| !l.ct.is_null()).count()
    }

    /// x offset (px) of UTF-16 index `idx16` within `line`.
    pub fn offset_for(&self, line: Line, idx16: usize) -> f32 {
        if line.ct.is_null() {
            return 0.0;
        }
        unsafe { CTLineGetOffsetForStringIndex(line.ct, idx16 as CFIndex, null_mut()) as f32 }
    }

    /// UTF-16 index nearest to x (px) within `line`.
    pub fn index_at(&self, line: Line, x: f32) -> usize {
        if line.ct.is_null() {
            return 0;
        }
        let i = unsafe { CTLineGetStringIndexForPosition(line.ct, NSPoint { x: x as f64, y: 0.0 }) };
        i.max(0) as usize
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        while !self.clip_stack.is_empty() {
            self.clip_pop();
        }
        self.clear_labels();
        self.invalidate_doc();
        unsafe {
            if !self.ctx.is_null() {
                CGContextRelease(self.ctx);
            }
            CGColorSpaceRelease(self.cs);
        }
    }
}
