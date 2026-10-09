//! Spatial scenes: software-rendered 3D / 2.5D views of the index.
//!
//! * Globe    — items on a Fibonacci sphere as shaded cubes, orbit + zoom.
//! * Circles  — radial tree (3 rings deep) on a tilted plane: 2.5D.
//! * Carousel — VHS/DVD cases on an arc with depth fade; front face = icon +
//!              name, back face (flip) = metadata, spine = type colour.
//!   ⇄ List   — the same boxes interpolate into a receding 2.5D list.
//! * Grid     — flat 2D tiles with size bars.
//! * Sets     — Venn diagram of spaces A / B with live set operators.
//! * Results  — name matches + content snippets + AI answer.
//!
//! Visual encoding: type → hue · age → saturation · size → box depth /
//! disc radius · visit frequency → elevation.

use crate::app::{Action, App, LIST_ROW, Rect, View};
use crate::fsindex::Node;
use crate::platform::macos::gfx::FontSlot;
use crate::query::SetOp;
use crate::render::{BTN_H, Cx, Hb, group};
use crate::stackstr::{self, StackStr};
use crate::theme::Rgb;
use std::f32::consts::PI;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

/// Orbit camera: yaw around Y, pitch around X, looking at the origin.
struct Cam3 {
    sy: f32,
    cy: f32,
    sp: f32,
    cp: f32,
    dist: f32,
    focal: f32,
    ox: f32,
    oy: f32,
}

impl Cam3 {
    fn new(yaw: f32, pitch: f32, dist: f32, focal: f32, ox: f32, oy: f32) -> Cam3 {
        Cam3 { sy: yaw.sin(), cy: yaw.cos(), sp: pitch.sin(), cp: pitch.cos(), dist, focal, ox, oy }
    }

    fn view(&self, p: V3) -> V3 {
        let x = p.x * self.cy + p.z * self.sy;
        let z = -p.x * self.sy + p.z * self.cy;
        v3(x, p.y * self.cp - z * self.sp, p.y * self.sp + z * self.cp)
    }

    /// Screen px + distance from the eye (bigger = farther).
    fn project(&self, p: V3) -> Option<(f32, f32, f32)> {
        let q = self.view(p);
        let d = self.dist - q.z;
        if d < 0.2 {
            return None;
        }
        let k = self.focal / d;
        Some((self.ox + q.x * k, self.oy - q.y * k, d))
    }
}

fn rot(p: V3, yaw: f32, tilt: f32) -> V3 {
    let (st, ct) = tilt.sin_cos();
    let q = v3(p.x, p.y * ct - p.z * st, p.y * st + p.z * ct);
    let (sy, cy) = yaw.sin_cos();
    v3(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy)
}

fn add(a: V3, b: V3) -> V3 {
    v3(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn area(q: &[(f32, f32); 4]) -> f32 {
    let mut a = 0.0;
    for i in 0..4 {
        let (p, n) = (q[i], q[(i + 1) % 4]);
        a += p.0 * n.1 - n.0 * p.1;
    }
    a * 0.5
}

fn bbox(q: &[(f32, f32)]) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in q {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0, y0, x1, y1)
}

/// Type hue, desaturated with age (fresh files glow).
fn tint(n: &Node, now: u64) -> Rgb {
    let base = n.cat.color();
    if n.mtime == 0 {
        return base;
    }
    let days = now.saturating_sub(n.mtime) as f32 / 86_400.0;
    let fade = ((days + 1.0).log10() / 3.2).clamp(0.0, 1.0) * 0.6;
    base.mix(Rgb::hex(0x7C828C), fade)
}

fn size_norm(n: &Node) -> f32 {
    ((n.size as f32 + 1.0).log10() / 11.0).clamp(0.0, 1.0)
}

struct BoxOut {
    front: [(f32, f32); 4],
    back: [(f32, f32); 4],
    front_visible: bool,
    back_visible: bool,
}

const FACES: [([usize; 4], V3); 6] = [
    ([4, 5, 7, 6], v3(0.0, 0.0, 1.0)),
    ([1, 0, 2, 3], v3(0.0, 0.0, -1.0)),
    ([5, 1, 3, 7], v3(1.0, 0.0, 0.0)),
    ([0, 4, 6, 2], v3(-1.0, 0.0, 0.0)),
    ([6, 7, 3, 2], v3(0.0, 1.0, 0.0)),
    ([0, 1, 5, 4], v3(0.0, -1.0, 0.0)),
];

/// Flat-shaded cuboid. Back-face culled by screen winding.
fn draw_box(cx: &mut Cx, cam: &Cam3, c: V3, half: V3, yaw: f32, tilt: f32, color: Rgb, alpha: f32, spine: Rgb) -> Option<BoxOut> {
    let mut pts = [(0f32, 0f32); 8];
    for (i, p) in pts.iter_mut().enumerate() {
        let local = v3(
            if i & 1 != 0 { half.x } else { -half.x },
            if i & 2 != 0 { half.y } else { -half.y },
            if i & 4 != 0 { half.z } else { -half.z },
        );
        let (sx, sy, _) = cam.project(add(c, rot(local, yaw, tilt)))?;
        *p = (sx, sy);
    }
    const L: V3 = v3(-0.36, 0.74, 0.57);
    let mut out = BoxOut { front: [(0.0, 0.0); 4], back: [(0.0, 0.0); 4], front_visible: false, back_visible: false };
    for (fi, (idx, n)) in FACES.iter().enumerate() {
        let q = [pts[idx[0]], pts[idx[1]], pts[idx[2]], pts[idx[3]]];
        if fi == 0 {
            out.front = q;
        }
        if fi == 1 {
            out.back = q;
        }
        if area(&q) >= 0.0 {
            continue;
        }
        let wn = rot(*n, yaw, tilt);
        let lambert = (wn.x * L.x + wn.y * L.y + wn.z * L.z).max(0.0);
        let base = if fi >= 2 && fi <= 3 { spine } else { color };
        let col = base.mix(Rgb(0, 0, 0), 0.5 * (1.0 - lambert));
        cx.g.fill_convex(&q, col, alpha);
        match fi {
            0 => out.front_visible = true,
            1 => out.back_visible = true,
            _ => {}
        }
    }
    Some(out)
}

fn outline(cx: &mut Cx, q: &[(f32, f32); 4], c: Rgb, w: f32) {
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        cx.g.line(a.0, a.1, b.0, b.1, w, c, 1.0);
    }
}

/// Centred cached label at a pixel position, truncated to `max_w` px.
fn label_px(cx: &mut Cx, slot: FontSlot, t: &str, cxp: f32, top: f32, max_w: f32, c: Rgb) {
    let line = cx.g.label_fit(slot, t, max_w);
    let (a, _) = cx.g.metrics(slot);
    cx.g.draw(line, (cxp - line.width * 0.5).round(), (top + a).round(), c);
}

pub fn draw(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    cx.hit(vp.x, vp.y, vp.w, vp.h, Action::Viewport);
    let s = cx.s;
    cx.g.clip_push(vp.x * s, vp.y * s, vp.w * s, vp.h * s);
    let scroll_max = match app.ui.view {
        View::Globe => globe(app, cx, vp),
        View::Rings => rings(app, cx, vp),
        View::Carousel | View::List => carousel(app, cx, vp),
        View::Grid => grid(app, cx, vp),
        View::Sets => sets(app, cx, vp),
        View::Results => results(app, cx, vp),
        View::Notes => 0.0,
    };
    if app.ui.view.is_spatial() && app.items.is_empty() {
        let busy = app.indexer.as_ref().is_some_and(|i| i.busy());
        let msg = if app.search.active {
            "No results — try fewer words or kind: / size> / mod< filters"
        } else if busy || !app.tree.node(app.cwd).scanned {
            "Indexing… items appear as folders are scanned"
        } else {
            "Empty folder"
        };
        let c = cx.pal.muted;
        let w = cx.measure(FontSlot::Big, msg);
        cx.text(FontSlot::Big, msg, vp.x + (vp.w - w) * 0.5, vp.y + vp.h * 0.45, 30.0, c);
    }
    let hint = match app.ui.view {
        View::Globe | View::Rings => "drag · orbit     scroll · zoom     click · inspect     double-click · open",
        View::Carousel => "drag or scroll · spin     click · inspect     double-click · open     ⟲ flip in inspector",
        View::List | View::Grid => "scroll or drag · move     click · inspect     double-click · open",
        View::Sets => "click a region or an operator     ▦ shows the result as a grid",
        View::Results => "click · inspect     double-click · jump to its folder     → A / → B · keep as a space",
        View::Notes => "",
    };
    let c = cx.pal.muted;
    cx.text(FontSlot::Tiny, hint, vp.x + 14.0, vp.y + vp.h - 24.0, 20.0, c);
    cx.g.clip_pop();
    scroll_max
}

// ───────────────────────── globe ─────────────────────────

const GLOBE_MAX: usize = 600;

fn globe(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let now = app.now_unix();
    let focal = vp.w.min(vp.h) * s * 0.95;
    let (ox, oy) = ((vp.x + vp.w * 0.5) * s, (vp.y + vp.h * 0.5) * s);
    let cam = Cam3::new(app.cam.yaw, app.cam.pitch, 3.3 / app.cam.zoom, focal, ox, oy);
    let wire = p.text;
    // Wire sphere: 5 latitudes + 8 meridians.
    for lat in [-0.8f32, -0.45, 0.0, 0.45, 0.8] {
        let r = (1.0 - lat * lat).sqrt();
        ring(cx, &cam, |a| v3(r * a.cos(), lat, r * a.sin()), wire);
    }
    for m in 0..8 {
        let phi = m as f32 * PI / 8.0;
        ring(cx, &cam, |a| v3(a.cos() * phi.cos(), a.sin(), a.cos() * phi.sin()), wire);
    }
    // Centre: the folder (or result set) itself.
    let center_icon = if app.search.active { "🔎" } else { app.tree.node(app.cwd).cat.icon() };
    if let Some((cxp, cyp, d)) = cam.project(v3(0.0, 0.0, 0.0)) {
        cx.g.icon(center_icon, (focal / d * 0.26).clamp(24.0 * s, 96.0 * s), cxp, cyp, 0.9);
    }
    let n = app.items.len().min(GLOBE_MAX);
    if n == 0 {
        return 0.0;
    }
    let mut order = [(0f32, 0u16); GLOBE_MAX];
    let mut proj = [(0f32, 0f32, 0f32); GLOBE_MAX];
    let mut pos = [v3(0.0, 0.0, 0.0); GLOBE_MAX];
    let golden = PI * (3.0 - 5f32.sqrt());
    let center = cam.project(v3(0.0, 0.0, 0.0));
    for i in 0..n {
        let y = 1.0 - (i as f32 + 0.5) * 2.0 / n as f32;
        let r = (1.0 - y * y).sqrt();
        let phi = i as f32 * golden;
        let lift = 1.0 + (app.item_visits.get(i).copied().unwrap_or(0).min(12) as f32 / 12.0) * 0.14;
        pos[i] = v3(phi.cos() * r * lift, y * lift, phi.sin() * r * lift);
        proj[i] = cam.project(pos[i]).unwrap_or((0.0, 0.0, -1.0));
        order[i] = (proj[i].2, i as u16);
    }
    let order = &mut order[..n];
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    // Spokes.
    if let Some((cxp, cyp, _)) = center {
        for &(d, i) in order.iter() {
            let (x, y, _) = proj[i as usize];
            // Spokes only while they stay legible (and cheap).
            if d > 0.0 && n <= 200 {
                let front = if d < cam.dist { 0.16 } else { 0.06 };
                let col = app.tree.node(app.items[i as usize]).cat.color();
                cx.g.line(cxp, cyp, x, y, s.max(1.0), col, front);
            }
        }
    }
    // Nodes far → near; labels only for the nearest.
    let mut labelled = 0;
    let label_from = n.saturating_sub(48);
    for (rank, &(d, i)) in order.iter().enumerate() {
        if d <= 0.0 {
            continue;
        }
        let id = app.items[i as usize];
        let node = app.tree.node(id);
        let hs = 0.032 + 0.055 * size_norm(node);
        let col = tint(node, now);
        let yaw = pos[i as usize].x.atan2(pos[i as usize].z);
        let fade = if d > cam.dist { 0.55 } else { 1.0 };
        let selected = app.selected == Some(id);
        if selected || cx.hover == Some(Action::Select(id)) {
            let (x, y, _) = proj[i as usize];
            let r = (focal / d * hs * 2.4).max(10.0 * s);
            cx.g.disc(x, y, r, p.active_bg, if selected { 0.85 } else { 0.35 });
        }
        let (x, y, _) = proj[i as usize];
        let size_px = focal / d * hs * 2.0;
        // Level of detail: small or far-side nodes are cheap dots.
        if size_px < 9.0 * s || (d > cam.dist && n > 200) {
            cx.g.disc(x, y, (size_px * 0.5).max(1.5 * s), col, fade);
            if size_px >= 5.0 * s {
                let h = (size_px / s).max(10.0);
                cx.hit(x / s - h * 0.5, y / s - h * 0.5, h, h, Action::Select(id));
            }
            continue;
        }
        if draw_box(cx, &cam, pos[i as usize], v3(hs, hs, hs), yaw, 0.0, col, fade, col.mix(Rgb(255, 255, 255), 0.15)).is_none() {
            continue;
        }
        let px = (focal / d * hs * 2.2).clamp(10.0 * s, 64.0 * s);
        cx.g.icon(node.cat.icon(), px, x, y, fade);
        let hit = (px / s).max(16.0);
        cx.hit(x / s - hit * 0.5, y / s - hit * 0.5, hit, hit, Action::Select(id));
        if rank >= label_from && d < cam.dist && labelled < 48 {
            labelled += 1;
            let slot = if px > 30.0 * s { FontSlot::UiSmall } else { FontSlot::Tiny };
            label_px(cx, slot, &node.name, x, y + px * 0.55, 150.0 * s, p.text);
        }
    }
    0.0
}

fn ring(cx: &mut Cx, cam: &Cam3, f: impl Fn(f32) -> V3, c: Rgb) {
    const SEG: usize = 56;
    let mut prev: Option<(f32, f32, f32)> = None;
    for k in 0..=SEG {
        let a = k as f32 / SEG as f32 * 2.0 * PI;
        let cur = cam.project(f(a));
        if let (Some(p0), Some(p1)) = (prev, cur) {
            let alpha = if (p0.2 + p1.2) * 0.5 < cam.dist { 0.13 } else { 0.05 };
            cx.g.line(p0.0, p0.1, p1.0, p1.1, cx.s.max(1.0), c, alpha);
        }
        prev = cur;
    }
}

// ───────────────────────── circles (radial tree) ─────────────────────────

const RING_MAX: usize = 2400;

#[derive(Clone, Copy)]
struct RNode {
    id: u32,
    level: u8,
    x: f32,
    y: f32,
    d: f32,
    px: f32,
    py: f32,
}

fn rings(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let now = app.now_unix();
    let focal = vp.w.min(vp.h) * s * 1.05;
    let (ox, oy) = ((vp.x + vp.w * 0.5) * s, (vp.y + vp.h * 0.52) * s);
    let pitch = (0.55 + app.cam.pitch * 0.6).clamp(0.08, 1.5);
    let cam = Cam3::new(app.cam.yaw, pitch, 6.2 / app.cam.zoom, focal, ox, oy);
    let (r1, r2, r3) = (1.0f32, 1.8f32, 2.45f32);
    for r in [r1, r2, r3] {
        ring(cx, &cam, |a| v3(r * a.cos(), 0.0, r * a.sin()), p.text);
    }
    let center = cam.project(v3(0.0, 0.0, 0.0));
    let mut nodes = [RNode { id: 0, level: 0, x: 0.0, y: 0.0, d: 0.0, px: 0.0, py: 0.0 }; RING_MAX];
    let mut count = 0;
    let weight = |id: u32| {
        let n = app.tree.node(id);
        if n.is_dir { ((n.files + n.children.len() as u32) as f32 + 1.0).sqrt() } else { 1.0 }
    };
    let l1: &[u32] = &app.items[..app.items.len().min(180)];
    let total: f32 = l1.iter().map(|&i| weight(i)).sum::<f32>().max(1.0);
    let mut a0 = 0.0f32;
    let (cpx, cpy) = center.map_or((ox, oy), |c| (c.0, c.1));
    for &id1 in l1 {
        let span1 = weight(id1) / total * 2.0 * PI;
        let mid1 = a0 + span1 * 0.5;
        let Some(q1) = cam.project(v3(r1 * mid1.cos(), 0.0, r1 * mid1.sin())) else { continue };
        if count < RING_MAX {
            nodes[count] = RNode { id: id1, level: 1, x: q1.0, y: q1.1, d: q1.2, px: cpx, py: cpy };
            count += 1;
        }
        let n1 = app.tree.node(id1);
        if n1.is_dir && !app.search.active {
            let kids = &n1.children[..n1.children.len().min(36)];
            let t2: f32 = kids.iter().map(|&k| weight(k)).sum::<f32>().max(1.0);
            let mut a1 = a0;
            for &id2 in kids {
                let span2 = weight(id2) / t2 * span1;
                let mid2 = a1 + span2 * 0.5;
                if let Some(q2) = cam.project(v3(r2 * mid2.cos(), 0.0, r2 * mid2.sin())) {
                    if count < RING_MAX {
                        nodes[count] = RNode { id: id2, level: 2, x: q2.0, y: q2.1, d: q2.2, px: q1.0, py: q1.1 };
                        count += 1;
                    }
                    let n2 = app.tree.node(id2);
                    if n2.is_dir {
                        let kids3 = &n2.children[..n2.children.len().min(14)];
                        let k3 = kids3.len().max(1) as f32;
                        for (j, &id3) in kids3.iter().enumerate() {
                            let a3 = a1 + span2 * (j as f32 + 0.5) / k3;
                            if let Some(q3) = cam.project(v3(r3 * a3.cos(), 0.0, r3 * a3.sin())) {
                                if count < RING_MAX {
                                    nodes[count] = RNode { id: id3, level: 3, x: q3.0, y: q3.1, d: q3.2, px: q2.0, py: q2.1 };
                                    count += 1;
                                }
                            }
                        }
                    }
                }
                a1 += span2;
            }
        }
        a0 += span1;
    }
    let nodes = &mut nodes[..count];
    // Edges first, then discs far → near.
    for n in nodes.iter() {
        let col = app.tree.node(n.id).cat.color();
        let a = match n.level {
            1 => 0.32,
            2 => 0.2,
            _ => 0.12,
        };
        cx.g.line(n.px, n.py, n.x, n.y, s.max(1.0), col, a);
    }
    nodes.sort_unstable_by(|a, b| b.d.total_cmp(&a.d));
    if let Some((x, y, d)) = center {
        let r = focal / d * 0.17;
        cx.g.disc(x, y, r, p.secondary, 1.0);
        let icon = if app.search.active { "🔎" } else { app.tree.node(app.cwd).cat.icon() };
        cx.g.icon(icon, r * 1.1, x, y, 1.0);
        let name = if app.search.active { "Results" } else { &*app.tree.node(app.cwd).name };
        label_px(cx, FontSlot::UiBold, name, x, y + r + 4.0 * s, 220.0 * s, p.text);
    }
    let mut labels2 = 0;
    for n in nodes.iter() {
        let node = app.tree.node(n.id);
        let world_r = match n.level {
            1 => 0.06 + 0.06 * size_norm(node),
            2 => 0.03 + 0.03 * size_norm(node),
            _ => 0.016,
        };
        let r = (focal / n.d * world_r).max(1.5 * s);
        let selected = app.selected == Some(n.id);
        if selected || cx.hover == Some(Action::Select(n.id)) {
            cx.g.disc(n.x, n.y, r + 4.0 * s, p.active_bg, if selected { 0.9 } else { 0.4 });
        }
        cx.g.disc(n.x, n.y, r, tint(node, now), 1.0);
        if n.level == 1 {
            cx.g.icon(node.cat.icon(), r * 1.25, n.x, n.y, 1.0);
            // Label pushed outward from the centre.
            let (dx, dy) = (n.x - cpx, n.y - cpy);
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let (lx, ly) = (n.x + dx / len * (r + 16.0 * s), n.y + dy / len * (r + 10.0 * s) - 6.0 * s);
            label_px(cx, FontSlot::UiSmall, &node.name, lx, ly, 130.0 * s, p.text);
        } else if n.level == 2 && r > 6.0 * s && labels2 < 70 {
            labels2 += 1;
            label_px(cx, FontSlot::Tiny, &node.name, n.x, n.y + r + 2.0 * s, 110.0 * s, p.muted);
        }
        if n.level < 3 || r > 4.0 * s {
            let h = (2.0 * r / s).max(12.0);
            cx.hit(n.x / s - h * 0.5, n.y / s - h * 0.5, h, h, Action::Select(n.id));
        }
    }
    0.0
}

// ───────────────────────── carousel ⇄ 2.5D list ─────────────────────────

const CAROUSEL_WINDOW: usize = 44;

fn carousel(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let now = app.now_unix();
    let n = app.items.len();
    let t = smooth(app.cam.unroll);
    let c = app.cam.carousel;
    let rows = app.cam.scroll / LIST_ROW;
    let focal = vp.h * s * 1.2;
    let (ox, oy) = ((vp.x + vp.w * 0.5) * s, (vp.y + vp.h * lerp(0.47, 0.18, t)) * s);
    let cam = Cam3::new(0.0, lerp(0.1, 0.2, t), 5.2, focal, ox, oy);

    // Unroll / roll toggle.
    let label = if t < 0.5 { "⇣  Unroll into list" } else { "⇡  Roll into carousel" };
    let bw = cx.button_w(label);
    cx.button(vp.x + vp.w - bw - 14.0, vp.y + 12.0, label, Action::ToggleUnroll, false);
    if n == 0 {
        return 0.0;
    }
    let list_w = ((vp.w - 80.0) * s / focal * 5.2 * 0.5).clamp(0.8, 3.2);
    const STEP: f32 = 0.2;
    const RIM: f32 = 1.0; // cases turn edge-on at ~1.07 rad from this camera
    let half_window = (RIM / STEP) as isize + 1;
    let lo_c = (c.round() as isize - half_window).max(0) as usize;
    let hi_c = ((c.round() as isize + half_window + 1).max(0) as usize).min(n);
    let lo_l = (rows.floor() as isize - 2).max(0) as usize;
    let hi_l = ((rows.ceil() as isize + (vp.h / LIST_ROW) as isize + 2).max(0) as usize).min(n);
    let (lo, hi) = if t < 0.02 {
        (lo_c, hi_c)
    } else if t > 0.98 {
        (lo_l, hi_l)
    } else {
        (lo_c.min(lo_l), hi_c.max(hi_l))
    };
    let hi = hi.min(lo + CAROUSEL_WINDOW);
    let mut order = [(0f32, 0u16); CAROUSEL_WINDOW];
    let mut poses = [(v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0), 0f32, 0f32, 0f32); CAROUSEL_WINDOW];
    let mut m = 0;
    let rad = 4.2;
    let row_h = LIST_ROW * s / focal * 5.2;
    for i in lo..hi {
        let id = app.items[i];
        let node = app.tree.node(id);
        let theta = (i as f32 - c) * STEP;
        if t < 0.02 && theta.abs() > RIM {
            continue;
        }
        let elev = app.item_visits.get(i).copied().unwrap_or(0).min(10) as f32 / 10.0;
        let flip = if app.selected == Some(id) { app.cam.flip * PI } else { 0.0 };
        let cpos = v3(rad * theta.sin(), elev * 0.22, rad * theta.cos() - rad);
        let k = i as f32 - rows;
        let lpos = v3(0.0, -k * row_h, -k * row_h * 0.18);
        let depth = 0.05 + 0.16 * size_norm(node);
        let chalf = v3(0.3, 0.44, depth);
        let lhalf = v3(list_w, row_h * 0.42, 0.04 + depth * 0.25);
        let pos = v3(lerp(cpos.x, lpos.x, t), lerp(cpos.y, lpos.y, t), lerp(cpos.z, lpos.z, t));
        let half = v3(lerp(chalf.x, lhalf.x, t), lerp(chalf.y, lhalf.y, t), lerp(chalf.z, lhalf.z, t));
        let yaw = lerp(theta, 0.0, t) + flip;
        let tilt = lerp(0.0, -0.28, t);
        let fade = lerp(1.0 - (theta.abs() / RIM).min(1.0) * 0.6, 1.0, t);
        poses[m] = (pos, half, yaw, tilt, fade);
        let d = cam.project(pos).map_or(f32::MAX, |q| q.2);
        order[m] = (d, (i - lo) as u16);
        m += 1;
    }
    let order = &mut order[..m];
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    for &(d, k) in order.iter() {
        if d == f32::MAX {
            continue;
        }
        let i = lo + k as usize;
        let (pos, half, yaw, tilt, fade) = poses[k as usize];
        let id = app.items[i];
        let node = app.tree.node(id);
        let col = tint(node, now);
        // Cases wear their type colour; list rows stay readable on the surface.
        let face = col.mix(p.surface, lerp(0.25, 0.86, t));
        let spine = col.mix(p.surface, lerp(0.0, 0.35, t));
        let Some(out) = draw_box(cx, &cam, pos, half, yaw, tilt, face, fade, spine) else { continue };
        let selected = app.selected == Some(id);
        let hovered = cx.hover == Some(Action::Select(id));
        let (x0, y0, x1, y1) = bbox(&out.front);
        let (fw, fh) = (x1 - x0, y1 - y0);
        if out.front_visible {
            if selected || hovered {
                outline(cx, &out.front, p.active_bg, if selected { 3.0 * s } else { 1.5 * s });
            }
            let mid = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
            if t < 0.5 && fw > 18.0 * s {
                // VHS cover: icon, name, size.
                let ip = (fh * 0.34).min(fw * 0.62);
                cx.g.icon(node.cat.icon(), ip, mid.0, y0 + fh * 0.36, fade);
                if fw > 60.0 * s {
                    label_px(cx, FontSlot::UiSmall, &node.name, mid.0, y0 + fh * 0.62, fw * 0.9, p.text);
                    let sub = if node.is_dir {
                        stackstr::fmt::<48>(format_args!("{} files · {}", group(node.files as u64), Hb(node.size)))
                    } else {
                        stackstr::fmt::<48>(format_args!("{}", Hb(node.size)))
                    };
                    let tl = cx.g.transient(FontSlot::Tiny, sub.as_str());
                    let (a, _) = cx.g.metrics(FontSlot::Tiny);
                    let lw = tl.line().width.min(fw * 0.9);
                    cx.g.draw(tl.line(), (mid.0 - lw * 0.5).round(), (y0 + fh * 0.8 + a).round(), p.muted);
                }
            } else if t >= 0.5 && fh > 10.0 * s {
                let (ql, qb) = (out.front[0], out.front[3]);
                cx.g.fill_convex(&[out.front[0], (ql.0 + 4.0 * s, ql.1), (qb.0 + 4.0 * s, qb.1), out.front[3]], col, 1.0);
                list_row(cx, app, node, (x0, y0, x1, y1), fade, now);
            }
            if fw > 4.0 && fh > 4.0 {
                cx.hit(x0 / s, y0 / s, fw / s, fh / s, Action::Select(id));
            }
        } else if out.back_visible && selected && app.cam.flip > 0.5 {
            // Flipped: the back of the case carries the metadata.
            let (bx0, by0, bx1, by1) = bbox(&out.back);
            let cxp = (bx0 + bx1) * 0.5;
            let (bw, bh) = (bx1 - bx0, by1 - by0);
            if bw > 60.0 * s {
                let mut y = by0 + bh * 0.12;
                let step = (bh * 0.12).max(18.0 * s);
                label_px(cx, FontSlot::UiBold, &node.name, cxp, y, bw * 0.9, p.text);
                y += step * 1.8;
                let days = now.saturating_sub(node.mtime) / 86_400;
                let lines = [
                    stackstr::fmt::<64>(format_args!("{} · {}", node.cat.name(), Hb(node.size))),
                    stackstr::fmt::<64>(format_args!("{} files", group(node.files as u64))),
                    if node.mtime == 0 {
                        stackstr::fmt::<64>(format_args!("date unknown"))
                    } else if days == 0 {
                        stackstr::fmt::<64>(format_args!("modified today"))
                    } else {
                        stackstr::fmt::<64>(format_args!("modified {days} d ago"))
                    },
                    stackstr::fmt::<64>(format_args!("visited {}×", app.item_visits.get(i).copied().unwrap_or(0))),
                ];
                for l in &lines {
                    let tl = cx.g.transient(FontSlot::Tiny, l.as_str());
                    let lw = tl.line().width.min(bw * 0.92);
                    let (a, _) = cx.g.metrics(FontSlot::Tiny);
                    cx.g.draw(tl.line(), (cxp - lw * 0.5).round(), (y + a).round(), p.text);
                    y += step;
                }
            }
            cx.hit(bx0 / s, by0 / s, bw / s, bh / s, Action::Select(id));
        }
    }
    if t > 0.5 { (n as f32 * LIST_ROW - vp.h * 0.55).max(0.0) } else { 0.0 }
}

/// Columns of a 2.5D list row drawn onto the projected front face.
fn list_row(cx: &mut Cx, app: &App, node: &Node, (x0, y0, x1, y1): (f32, f32, f32, f32), fade: f32, now: u64) {
    let s = cx.s;
    let p = cx.pal;
    let (w, h) = (x1 - x0, y1 - y0);
    let slot = if h > 30.0 * s { FontSlot::Ui } else if h > 20.0 * s { FontSlot::UiSmall } else { FontSlot::Tiny };
    let (a, d) = cx.g.metrics(slot);
    let base = (y0 + (h - (a + d)) * 0.5 + a).round();
    cx.g.icon(node.cat.icon(), h * 0.72, x0 + h * 0.6, y0 + h * 0.5, fade);
    let name = cx.g.label_fit(slot, &node.name, w * 0.42);
    cx.g.draw(name, (x0 + h * 1.25).round(), base, p.text);
    let kind = cx.g.label(FontSlot::Tiny, node.cat.name());
    let (ta, td) = cx.g.metrics(FontSlot::Tiny);
    let tb = (y0 + (h - (ta + td)) * 0.5 + ta).round();
    cx.g.draw(kind, (x0 + w * 0.52).round(), tb, p.muted);
    let size = if node.is_dir {
        stackstr::fmt::<48>(format_args!("{} · {}", group(node.files as u64), Hb(node.size)))
    } else {
        stackstr::fmt::<48>(format_args!("{}", Hb(node.size)))
    };
    let tl = cx.g.transient(FontSlot::Tiny, size.as_str());
    cx.g.draw(tl.line(), (x0 + w * 0.64).round(), tb, p.muted);
    let age = now.saturating_sub(node.mtime) / 86_400;
    let when = if node.mtime == 0 {
        stackstr::fmt::<24>(format_args!("—"))
    } else if age == 0 {
        stackstr::fmt::<24>(format_args!("today"))
    } else {
        stackstr::fmt::<24>(format_args!("{age} d ago"))
    };
    let tl = cx.g.transient(FontSlot::Tiny, when.as_str());
    cx.g.draw(tl.line(), (x0 + w * 0.84).round(), tb, p.muted);
    let _ = app;
}

// ───────────────────────── grid (2D) ─────────────────────────

fn grid(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let (tile, gap, pad) = (138.0f32, 14.0f32, 24.0f32);
    let n = app.items.len();
    let cols = (((vp.w - 2.0 * pad + gap) / (tile + gap)).floor() as usize).max(1);
    let rows = n.div_ceil(cols);
    let content = 2.0 * pad + rows as f32 * (tile + gap) + 30.0;
    let scroll_max = (content - vp.h).max(0.0);
    let sc = app.cam.scroll.min(scroll_max);
    let ox = vp.x + (vp.w - (cols as f32 * (tile + gap) - gap)) * 0.5;
    let first_row = ((sc - pad) / (tile + gap)).floor().max(0.0) as usize;
    let last_row = (((sc + vp.h) / (tile + gap)).ceil() as usize + 1).min(rows);
    for r in first_row..last_row {
        for col in 0..cols {
            let i = r * cols + col;
            if i >= n {
                break;
            }
            let id = app.items[i];
            let node = app.tree.node(id);
            let (x, y) = (ox + col as f32 * (tile + gap), vp.y + pad + r as f32 * (tile + gap) - sc);
            let selected = app.selected == Some(id);
            let hovered = cx.hover == Some(Action::Select(id));
            if selected {
                cx.round(x - 2.0, y - 2.0, tile + 4.0, tile + 4.0, 16.0, p.active_bg, 1.0);
            }
            let bg = p.surface.mix(p.text, if hovered { 0.09 } else { 0.04 });
            cx.round(x, y, tile, tile, 14.0, bg, 1.0);
            cx.round(x, y, 5.0, tile, 2.5, tint(node, app.now_unix()), 1.0);
            cx.g.icon(node.cat.icon(), 50.0 * s, (x + tile * 0.5) * s, (y + 44.0) * s, 1.0);
            label_px(cx, FontSlot::UiSmall, &node.name, (x + tile * 0.5) * s, (y + 80.0) * s, (tile - 16.0) * s, p.text);
            let sub = if node.is_dir {
                stackstr::fmt::<48>(format_args!("{} items · {}", node.children.len(), Hb(node.size)))
            } else {
                stackstr::fmt::<48>(format_args!("{}", Hb(node.size)))
            };
            let tl = cx.g.transient(FontSlot::Tiny, sub.as_str());
            let lw = tl.line().width / s;
            let (a, _) = cx.g.metrics(FontSlot::Tiny);
            cx.g.draw(tl.line(), ((x + (tile - lw) * 0.5) * s).round(), ((y + 99.0) * s + a).round(), p.muted);
            // Size bar: log scale, green → amber → red.
            let f = size_norm(node);
            let bar = Rgb::hex(0x4ADE80).mix(Rgb::hex(0xFBBF24), (f * 2.0).min(1.0)).mix(Rgb::hex(0xF87171), ((f - 0.5) * 2.0).clamp(0.0, 1.0));
            cx.round(x + 14.0, y + tile - 16.0, tile - 28.0, 5.0, 2.5, p.text.mix(p.surface, 0.85), 1.0);
            cx.round(x + 14.0, y + tile - 16.0, ((tile - 28.0) * f).max(5.0), 5.0, 2.5, bar, 1.0);
            cx.hit(x, y, tile, tile, Action::Select(id));
        }
    }
    scroll_max
}

// ───────────────────────── sets (Venn) ─────────────────────────

const COL_A: Rgb = Rgb::hex(0x2DD4BF);
const COL_B: Rgb = Rgb::hex(0xF472B6);

fn includes(op: SetOp) -> (bool, bool, bool) {
    match op {
        SetOp::And => (false, true, false),
        SetOp::Or => (true, true, true),
        SetOp::AMinusB => (true, false, false),
        SetOp::BMinusA => (false, false, true),
        SetOp::Xor => (true, false, true),
        SetOp::NotA => (false, false, true),
    }
}

fn sets(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let sp = &app.spaces;
    // Header: spaces + operators.
    let mut x = vp.x + 18.0;
    let y = vp.y + 14.0;
    for (i, col) in [(0usize, COL_A), (1, COL_B)] {
        cx.g.disc((x + 8.0) * s, (y + 14.0) * s, 7.0 * s, col, 1.0);
        let mut t = StackStr::<128>::new();
        let _ = write!(t, "{} · ", if i == 0 { 'A' } else { 'B' });
        match &app.ws.sets[i] {
            Some(src) => src.write_label(&app.ws, &mut t),
            None => {
                let _ = t.write_str("empty");
            }
        }
        let _ = write!(t, " · {} files", group(sp.members[i].len() as u64));
        x += 20.0 + cx.text_t(FontSlot::UiSmall, t.as_str(), x + 20.0, y, BTN_H, p.text, false) + 6.0;
        x += cx.small_button(x, y + 3.0, "✕", Action::ClearSet(i as u8), false) + 18.0;
    }
    let mut ox = vp.x + 18.0;
    let oy = y + 36.0;
    for op in SetOp::ALL {
        ox += cx.button(ox, oy, op.symbol(), Action::SetOperator(op), sp.op == op) + 5.0;
    }
    cx.button(ox + 10.0, oy, "▦ Show result as grid", Action::ShowSetResult, false);

    // Venn diagram.
    let top = oy + BTN_H + 20.0;
    let area_h = vp.h - (top - vp.y) - 40.0;
    let cxv = vp.x + vp.w * 0.27;
    let cyv = top + area_h * 0.5;
    let r = (vp.w * 0.16).min(area_h * 0.4).max(40.0);
    let (ax, bx) = (cxv - r * 0.55, cxv + r * 0.55);
    let (in_a, in_ab, in_b) = includes(sp.op);
    let alpha = |on: bool| if on { 0.62 } else { 0.14 };
    let both = COL_A.mix(COL_B, 0.5);
    if sp.op == SetOp::NotA {
        cx.round(vp.x + 24.0, top - 6.0, vp.w * 0.5, area_h + 12.0, 18.0, p.active_bg, 0.12);
    }
    let rp = r * s;
    let (axp, bxp, cyp) = (ax * s, bx * s, cyv * s);
    let r0 = (cyp - rp).floor() as i32;
    let r1 = (cyp + rp).ceil() as i32;
    for row in r0..r1 {
        let dy = row as f32 + 0.5 - cyp;
        if dy.abs() >= rp {
            continue;
        }
        let hw = (rp * rp - dy * dy).sqrt();
        let (a0, a1, b0, b1) = (axp - hw, axp + hw, bxp - hw, bxp + hw);
        let yy = row as f32;
        // A only: [a0, min(a1, b0)), both: [b0, a1), B only: [max(a1, b0), b1)
        cx.g.fill_rect(a0, yy, (a1.min(b0) - a0).max(0.0), 1.0, COL_A, alpha(in_a));
        if a1 > b0 {
            cx.g.fill_rect(b0, yy, a1 - b0, 1.0, both, alpha(in_ab));
        }
        let bstart = a1.max(b0);
        cx.g.fill_rect(bstart, yy, (b1 - bstart).max(0.0), 1.0, COL_B, alpha(in_b));
    }
    let (oa, ab, ob) = sp.counts;
    for (n, xc, op, col) in [(oa, ax - r * 0.42, SetOp::AMinusB, COL_A), (ab, cxv, SetOp::And, both), (ob, bx + r * 0.42, SetOp::BMinusA, COL_B)] {
        let t = group(n as u64);
        let w = cx.measure(FontSlot::Title, t.as_str());
        cx.text_t(FontSlot::Title, t.as_str(), xc - w * 0.5, cyv - 16.0, 32.0, p.text, false);
        let _ = col;
        cx.hit(xc - 46.0, cyv - 40.0, 92.0, 80.0, Action::SetOperator(op));
    }
    let la = cx.measure(FontSlot::UiBold, "A");
    cx.text(FontSlot::UiBold, "A", ax - r * 0.6 - la, cyv - r - 4.0, 20.0, COL_A);
    cx.text(FontSlot::UiBold, "B", bx + r * 0.6, cyv - r - 4.0, 20.0, COL_B);
    if app.ws.sets.iter().all(Option::is_none) {
        let c = p.muted;
        for (k, l) in [
            "Fill the spaces from anywhere:",
            "Inspector → “→ Space A / B” on any folder or file",
            "Search results → “→ A / → B” (keeps the query live)",
            "Agents › an agent's territory → “→ Space A / B”",
        ]
        .iter()
        .enumerate()
        {
            cx.text(FontSlot::UiSmall, l, vp.x + 30.0, cyv + r + 10.0 + k as f32 * 18.0, 18.0, c);
        }
    }

    // Result list.
    let lx = vp.x + vp.w * 0.56;
    let lw = vp.w * 0.42;
    let head = stackstr::fmt::<96>(format_args!("{} → {} items  ({})", sp.op.symbol(), group(sp.result.len() as u64), sp.op.words()));
    cx.text_t(FontSlot::UiBold, head.as_str(), lx, top - 8.0, 24.0, p.text, false);
    let list_top = top + 22.0;
    let row_h = 30.0;
    let avail = vp.y + vp.h - list_top - 30.0;
    let scroll_max = (sp.result.len() as f32 * row_h - avail).max(0.0);
    let sc = app.cam.scroll.min(scroll_max);
    cx.g.clip_push(lx * s, list_top * s, lw * s, avail * s);
    let first = (sc / row_h).floor() as usize;
    let last = (((sc + avail) / row_h).ceil() as usize + 1).min(sp.result.len());
    for i in first..last {
        let id = sp.result[i];
        let node = app.tree.node(id);
        let ry = list_top + i as f32 * row_h - sc;
        if app.selected == Some(id) || cx.hover == Some(Action::Select(id)) {
            cx.round(lx, ry, lw, row_h - 2.0, 6.0, p.surface.mix(p.text, 0.08), 1.0);
        }
        cx.g.icon(node.cat.icon(), 18.0 * s, (lx + 14.0) * s, (ry + row_h * 0.5) * s, 1.0);
        cx.text_fit(FontSlot::UiSmall, &node.name, lx + 30.0, ry, row_h - 2.0, p.text, lw * 0.5);
        let parent = &app.tree.node(node.parent).name;
        cx.text_fit(FontSlot::Tiny, parent, lx + lw * 0.62, ry, row_h - 2.0, p.muted, lw * 0.36);
        cx.hit(lx, ry, lw, row_h - 2.0, Action::Select(id));
    }
    cx.g.clip_pop();
    scroll_max
}

// ───────────────────────── results ─────────────────────────

fn results(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let x0 = vp.x + 22.0;
    let mut y = vp.y + 14.0;
    let title = stackstr::fmt::<192>(format_args!("“{}”", app.search.text));
    cx.text_t(FontSlot::Title, title.as_str(), x0, y, 30.0, p.text, false);
    y += 30.0;
    let st = if app.search.busy { stackstr::fmt::<192>(format_args!("{} …", app.search.status)) } else { stackstr::fmt::<192>(format_args!("{}", app.search.status)) };
    cx.text_t(FontSlot::UiSmall, st.as_str(), x0, y, 20.0, p.muted, false);
    y += 26.0;
    let mut bx = x0;
    bx += cx.button(bx, y, "→ Space A", Action::ResultsToSet(0), false) + 5.0;
    bx += cx.button(bx, y, "→ Space B", Action::ResultsToSet(1), false) + 5.0;
    bx += cx.button(bx, y, "✨ Ask AI", Action::AskAi, app.cfg.ai.ready()) + 12.0;
    bx += cx.button(bx, y, "▦ Grid", Action::SetView(View::Grid), false) + 5.0;
    bx += cx.button(bx, y, "🌐 Globe", Action::SetView(View::Globe), false) + 5.0;
    cx.button(bx, y, "✕ Close", Action::CloseResults, false);
    y += BTN_H + 14.0;

    if let Some(ans) = &app.search.answer {
        let bw = vp.w - 44.0;
        let lines = wrap_count(ans, bw);
        let bh = 24.0 + lines.min(12) as f32 * 19.0;
        cx.round(x0 - 6.0, y, bw + 12.0, bh, 12.0, p.active_bg, 0.12);
        let mut ly = y + 10.0;
        let mut shown = 0;
        wrap(ans, bw, |line| {
            if shown < 12 {
                cx.text_t(FontSlot::UiSmall, line, x0 + 6.0, ly, 19.0, p.text, false);
                ly += 19.0;
                shown += 1;
            }
        });
        y += bh + 12.0;
    }

    let col_w = (vp.w - 64.0) * 0.5;
    let (lx, rx) = (x0, x0 + col_w + 20.0);
    let names = &app.search.results;
    let snips = &app.search.snippets;
    let h1 = stackstr::fmt::<64>(format_args!("Names · {}", group(names.len() as u64)));
    cx.text_t(FontSlot::UiBold, h1.as_str(), lx, y, 22.0, p.text, false);
    let h2 = stackstr::fmt::<64>(format_args!("Contents · {}", snips.len()));
    cx.text_t(FontSlot::UiBold, h2.as_str(), rx, y, 22.0, p.text, false);
    y += 28.0;
    let avail = vp.y + vp.h - y - 30.0;
    let (rh1, rh2) = (32.0, 50.0);
    let content = (names.len() as f32 * rh1).max(snips.len() as f32 * rh2);
    let scroll_max = (content - avail).max(0.0);
    let sc = app.cam.scroll.min(scroll_max);
    cx.g.clip_push(lx * s, y * s, (vp.w - 30.0) * s, avail * s);
    let first = (sc / rh1).floor() as usize;
    for (i, &id) in names.iter().enumerate().skip(first).take((avail / rh1) as usize + 2) {
        let node = app.tree.node(id);
        let ry = y + i as f32 * rh1 - sc;
        if app.selected == Some(id) || cx.hover == Some(Action::Select(id)) {
            cx.round(lx, ry, col_w, rh1 - 2.0, 6.0, p.surface.mix(p.text, 0.08), 1.0);
        }
        cx.g.icon(node.cat.icon(), 20.0 * s, (lx + 15.0) * s, (ry + rh1 * 0.5) * s, 1.0);
        cx.text_fit(FontSlot::UiSmall, &node.name, lx + 32.0, ry, rh1 - 2.0, p.text, col_w * 0.55);
        let parent = &app.tree.node(node.parent).name;
        cx.text_fit(FontSlot::Tiny, parent, lx + col_w * 0.62, ry, rh1 - 2.0, p.muted, col_w * 0.36);
        cx.hit(lx, ry, col_w, rh1 - 2.0, Action::Select(id));
    }
    let first2 = (sc / rh2).floor() as usize;
    for (i, sn) in snips.iter().enumerate().skip(first2).take((avail / rh2) as usize + 2) {
        let ry = y + i as f32 * rh2 - sc;
        if let Some(id) = sn.node {
            if app.selected == Some(id) || cx.hover == Some(Action::Select(id)) {
                cx.round(rx, ry, col_w, rh2 - 3.0, 6.0, p.surface.mix(p.text, 0.08), 1.0);
            }
            cx.hit(rx, ry, col_w, rh2 - 3.0, Action::Select(id));
        }
        let tail = sn.path.rsplit('/').next().unwrap_or(&sn.path);
        let head = stackstr::fmt::<160>(format_args!("{}{}:{}  · {:.2}", if sn.remote { "☁ " } else { "" }, tail, sn.line, sn.score));
        cx.text_t(FontSlot::Tiny, head.as_str(), rx + 8.0, ry + 2.0, 18.0, p.active_bg, false);
        cx.text_fit(FontSlot::UiSmall, &sn.text, rx + 8.0, ry + 20.0, 24.0, p.text, col_w - 16.0);
    }
    cx.g.clip_pop();
    scroll_max
}

/// Greedy word wrap by estimated width (≈ 6.4 pt per char at UiSmall).
fn wrap(text: &str, width_pt: f32, mut emit: impl FnMut(&str)) {
    let max_chars = ((width_pt / 6.4) as usize).max(10);
    for para in text.lines() {
        let mut line = StackStr::<512>::new();
        let mut len = 0;
        for word in para.split_whitespace() {
            let wl = word.chars().count();
            if len > 0 && len + 1 + wl > max_chars {
                emit(line.as_str());
                line = StackStr::new();
                len = 0;
            }
            if len > 0 {
                let _ = line.write_char(' ');
                len += 1;
            }
            let _ = line.write_str(word);
            len += wl;
        }
        if len > 0 {
            emit(line.as_str());
        }
    }
}

fn wrap_count(text: &str, width_pt: f32) -> usize {
    let mut n = 0;
    wrap(text, width_pt, |_| n += 1);
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face_areas(theta: f32) -> (f32, f32) {
        let cam = Cam3::new(0.0, 0.1, 5.2, 1000.0, 500.0, 500.0);
        let c = v3(4.2 * theta.sin(), 0.0, 4.2 * theta.cos() - 4.2);
        let half = v3(0.44, 0.62, 0.1);
        let mut pts = [(0f32, 0f32); 8];
        for (i, p) in pts.iter_mut().enumerate() {
            let local = v3(if i & 1 != 0 { half.x } else { -half.x }, if i & 2 != 0 { half.y } else { -half.y }, if i & 4 != 0 { half.z } else { -half.z });
            let q = cam.project(add(c, rot(local, theta, 0.0))).unwrap();
            *p = (q.0, q.1);
        }
        let f = |idx: [usize; 4]| area(&[pts[idx[0]], pts[idx[1]], pts[idx[2]], pts[idx[3]]]);
        (f(FACES[0].0), f(FACES[1].0))
    }

    #[test]
    fn carousel_boxes_face_the_camera_on_both_sides() {
        for theta in [-1.0f32, -0.6, -0.3, 0.0, 0.3, 0.6, 1.0] {
            let (front, back) = face_areas(theta);
            assert!(front < 0.0 && back > 0.0, "θ={theta}: front {front} back {back}");
        }
        // Past the rim the case turns its back: that is why the window is culled.
        let (front, back) = face_areas(2.4);
        assert!(front > 0.0 && back < 0.0);
    }
}
