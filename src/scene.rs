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

use crate::app::{Action, App, LIST_ROW, ORDER_FREQS, ORDER_PERIODS, Rect, TeamTab, View};
use crate::orders::{self, OrderAction};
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
        View::Team => team(app, cx, vp),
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
        View::Globe | View::Rings => "click a folder · fly in and open     click the centre · up     drag · orbit     scroll · zoom",
        View::Team => "click a sphere · edit its calendar     ring = today's hours, needle = now, inner arc = timer",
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

const GLOBE_MAX: usize = 400;

/// Normalised visual shares of the folder's storage: proportional to size,
/// clamped to [floor, cap] and renormalised so tiny items stay visible and a
/// giant cannot swallow the view. `true_share` keeps the honest figure.
fn shares(app: &App, items: &[u32], vis: &mut [f32], true_share: &mut [f32], max_share: f32) {
    let n = items.len();
    if n == 0 {
        return;
    }
    let total: f64 = items.iter().map(|&i| app.tree.node(i).size as f64).sum();
    for (k, &i) in items.iter().enumerate() {
        let s = if total > 0.0 { (app.tree.node(i).size as f64 / total) as f32 } else { 1.0 / n as f32 };
        true_share[k] = s;
        vis[k] = s;
    }
    let eq = 1.0 / n as f32;
    // Floor: ≥ 30% of an equal share (and ≥ 0.2%), but never above equal.
    let floor = (0.3 * eq).max(0.002).min(eq);
    let cap = max_share.max(1.0 / n as f32);
    for _ in 0..3 {
        let mut sum = 0.0;
        for v in vis[..n].iter_mut() {
            *v = v.clamp(floor, cap);
            sum += *v;
        }
        for v in vis[..n].iter_mut() {
            *v /= sum;
        }
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn pct(share: f32) -> StackStr<16> {
    if share >= 0.0995 {
        stackstr::fmt::<16>(format_args!("{:.0}%", share * 100.0))
    } else if share >= 0.001 {
        stackstr::fmt::<16>(format_args!("{:.1}%", share * 100.0))
    } else {
        stackstr::fmt::<16>(format_args!("<0.1%"))
    }
}


/// Share-normalised, relaxed sphere layout. Computed once per folder change
/// (see `App::refresh_globe`), not per frame.
#[derive(Default, Clone)]
pub struct GlobeLayout {
    /// The shown items: all of them, or the largest GLOBE_MAX by size.
    pub ids: Vec<u32>,
    /// Repartition disk per item: up to 5 largest children + "other".
    pub pie: Vec<([(f32, Rgb); 6], u8)>,
    /// The centre folder's own repartition (its largest items).
    pub center_pie: ([(f32, Rgb); 6], u8),
    /// Share above which an item gets a cone (top 60 when the folder is large).
    pub cone_floor: f32,
    pub dir: Vec<[f32; 3]>,
    pub rad: Vec<f32>,
    pub real: Vec<f32>,
}

pub fn globe_layout(app: &App) -> GlobeLayout {
    let mut ids: Vec<u32> = app.items.clone();
    if ids.len() > GLOBE_MAX {
        ids.sort_by(|a, b| app.tree.node(*b).size.cmp(&app.tree.node(*a).size));
        ids.truncate(GLOBE_MAX);
    }
    let n = ids.len();
    const R: f32 = 1.15;
    let mut vis = [0f32; GLOBE_MAX];
    let mut real = [0f32; GLOBE_MAX];
    shares(app, &ids, &mut vis, &mut real, 0.32);
    // Equal-area banding by share: big items get big latitude bands, spread
    // around the sphere by the golden angle.
    let mut rank = [0u16; GLOBE_MAX];
    for (i, r) in rank[..n].iter_mut().enumerate() {
        *r = i as u16;
    }
    rank[..n].sort_unstable_by(|a, b| vis[*b as usize].total_cmp(&vis[*a as usize]));
    let mut dir = [v3(0.0, 0.0, 0.0); GLOBE_MAX];
    let mut rad = [0f32; GLOBE_MAX];
    let golden = PI * (3.0 - 5f32.sqrt());
    // Even Fibonacci lattice; ranks are scattered over it with a stride
    // coprime to n, so big items land far apart instead of clustering.
    let mut stride = ((n as f32 * 0.382) as usize).max(1);
    while n > 1 && gcd(stride, n) != 1 {
        stride += 1;
    }
    for (j, &i) in rank[..n].iter().enumerate() {
        let i = i as usize;
        let sh = vis[i];
        let slot = (j * stride) % n.max(1);
        let y = 1.0 - 2.0 * (slot as f32 + 0.5) / n as f32;
        let r = (1.0 - y * y).sqrt();
        let phi = slot as f32 * golden;
        dir[i] = v3(phi.cos() * r, y, phi.sin() * r);
        rad[i] = (sh.sqrt() * 0.5).clamp(0.045, 0.26);
    }
    // Spread: a few rounds of on-sphere repulsion so boxes never overlap
    // (sizes are honest, positions are free). Bounded: ≤ 150 nodes, 14 rounds.
    let nr = n.min(150);
    for _ in 0..24 {
        let mut moved = false;
        for a in 0..nr {
            for b in (a + 1)..nr {
                let (pa, pb) = (dir[a], dir[b]);
                let d = v3(pa.x - pb.x, pa.y - pb.y, pa.z - pb.z);
                let len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1e-4);
                let need = (rad[a] + rad[b]) / R * 1.25 + 0.04;
                if len < need {
                    let push = (need - len) * 0.5 / len;
                    dir[a] = v3(pa.x + d.x * push, pa.y + d.y * push, pa.z + d.z * push);
                    dir[b] = v3(pb.x - d.x * push, pb.y - d.y * push, pb.z - d.z * push);
                    moved = true;
                }
            }
        }
        for v in dir[..nr].iter_mut() {
            let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt().max(1e-4);
            *v = v3(v.x / l, v.y / l, v.z / l);
        }
        if !moved {
            break;
        }
    }
    let now = app.now_unix();
    let pie = ids.iter().map(|&id| repartition(app, app.tree.node(id), now)).collect();
    let center_pie = repartition(app, app.tree.node(app.cwd), now);
    let mut sorted: Vec<f32> = real[..n].to_vec();
    sorted.sort_unstable_by(|a, b| b.total_cmp(a));
    let cone_floor = sorted.get(59).copied().unwrap_or(0.0);
    GlobeLayout { ids, pie, center_pie, cone_floor, dir: dir[..n].iter().map(|v| [v.x, v.y, v.z]).collect(), rad: rad[..n].to_vec(), real: real[..n].to_vec() }
}

/// What a node is made of: its 5 largest children (true shares, type
/// colours) and the remainder as "other". Files are a single full disk.
fn repartition(app: &App, node: &Node, now: u64) -> ([(f32, Rgb); 6], u8) {
    let mut segs = [(0f32, Rgb(0, 0, 0)); 6];
    if !node.is_dir || node.children.is_empty() || node.size == 0 {
        segs[0] = (1.0, tint(node, now));
        return (segs, 1);
    }
    let mut top: [(u64, u32); 5] = [(0, u32::MAX); 5];
    for &c in &node.children {
        let sz = app.tree.node(c).size;
        if sz > top[4].0 {
            top[4] = (sz, c);
            top.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        }
    }
    let total = node.size as f32;
    let mut k = 0;
    let mut used = 0.0;
    for &(sz, c) in top.iter().filter(|(sz, c)| *sz > 0 && *c != u32::MAX) {
        let sh = sz as f32 / total;
        segs[k] = (sh, tint(app.tree.node(c), now));
        used += sh;
        k += 1;
    }
    if used < 0.999 {
        segs[k] = (1.0 - used, Rgb::hex(0x6B7280));
        k += 1;
    }
    (segs, k as u8)
}

/// Ring chart: segments laid clockwise from 12 o'clock.
fn donut(cx: &mut Cx, x: f32, y: f32, r_out: f32, r_in: f32, segs: &[(f32, Rgb)], alpha: f32) {
    let mut a = -PI * 0.5;
    for &(sh, c) in segs {
        let span = sh * 2.0 * PI;
        if span > 0.004 {
            arc(cx, x, y, (r_in + r_out) * 0.5, a, a + span, r_out - r_in, c, alpha);
        }
        a += span;
    }
}

fn globe(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let now = app.now_unix();
    let focal = vp.w.min(vp.h) * s * 0.95;
    let (ox, oy) = ((vp.x + vp.w * 0.5) * s, (vp.y + vp.h * 0.5) * s);
    let cam = Cam3::new(app.cam.yaw, app.cam.pitch, 3.5 / app.cam.zoom, focal, ox, oy);
    let k = smooth(app.cam.fly);
    let spread = 0.25 + 0.75 * k;
    const R: f32 = 1.15;
    let wire = p.text;
    for lat in [-0.8f32, -0.45, 0.0, 0.45, 0.8] {
        let r = (1.0 - lat * lat).sqrt() * R * spread;
        let y = lat * R * spread;
        ring(cx, &cam, |a| v3(r * a.cos(), y, r * a.sin()), wire);
    }
    for m in 0..8 {
        let phi = m as f32 * PI / 8.0;
        ring(cx, &cam, |a| v3(a.cos() * phi.cos() * R * spread, a.sin() * R * spread, a.cos() * phi.sin() * R * spread), wire);
    }
    let lay = &app.globe;
    let n = lay.ids.len();
    let truncated = app.items.len() > n;
    let real = &lay.real;
    let mut rad = [0f32; GLOBE_MAX];
    rad[..n].copy_from_slice(&lay.rad[..n]);
    let mut pos = [v3(0.0, 0.0, 0.0); GLOBE_MAX];
    for i in 0..n {
        let visits = if truncated { 0 } else { app.item_visits.get(i).copied().unwrap_or(0) };
        let lift = 1.0 + (visits.min(12) as f32 / 12.0) * 0.12;
        let m = R * lift * spread;
        let d = lay.dir[i];
        pos[i] = v3(d[0] * m, d[1] * m, d[2] * m);
        rad[i] *= 0.4 + 0.6 * k;
    }
    let mut order = [(0f32, 0u16); GLOBE_MAX];
    let mut proj = [(0f32, 0f32, 0f32); GLOBE_MAX];
    for i in 0..n {
        proj[i] = cam.project(pos[i]).unwrap_or((0.0, 0.0, -1.0));
        order[i] = (proj[i].2, i as u16);
    }
    let order = &mut order[..n];
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

    // Centre: the opened folder, flying in from where it was clicked.
    let (fx, fy) = (app.cam.fly_from.0 * s, app.cam.fly_from.1 * s);
    let (cxp, cyp) = (lerp(fx, ox, k), lerp(fy, oy, k));
    let center_px = lerp(28.0 * s, (focal / cam.dist * 0.34).clamp(30.0 * s, 92.0 * s), k);
    let cnode = app.tree.node(app.cwd);
    let ccol = if app.search.active { p.active_bg } else { tint(cnode, now) };
    let mut center_drawn = false;
    let mut labelled = 0;
    for &(d, i) in order.iter() {
        if d <= 0.0 {
            continue;
        }
        // The centre sits at depth = cam.dist: draw it between back and front.
        if !center_drawn && d < cam.dist {
            draw_center(app, cx, cxp, cyp, center_px, ccol);
            let (cs, cn) = &lay.center_pie;
            donut(cx, cxp, cyp, center_px * 0.78, center_px * 0.6, &cs[..*cn as usize], 0.95);
            center_drawn = true;
        }
        let iu = i as usize;
        let id = lay.ids[iu];
        let node = app.tree.node(id);
        let col = tint(node, now);
        let back = d > cam.dist;
        // Glass: translucent so what is behind stays readable; the far side fainter.
        let alpha = (if back { 0.3 } else { 0.62 }) * (0.25 + 0.75 * k);
        let (x, y, _) = proj[iu];
        let size_px = focal / d * rad[iu] * 2.0;
        let r = (size_px * 0.5).max(2.0 * s);
        // Cone from the centre to the node: its base is the node's disk, so
        // its width is the node's share of the centre folder.
        let (dx, dy) = (x - cxp, y - cyp);
        let len = (dx * dx + dy * dy).sqrt();
        // Cones for the largest items only on big folders (fill cost + legibility).
        let coned = n <= 120 || real[iu] >= lay.cone_floor;
        if coned && len > r && k > 0.05 {
            let (nx, ny) = (-dy / len * r, dx / len * r);
            let a = (if back { 0.06 } else { 0.15 }) * k;
            cx.g.fill_convex(&[(cxp, cyp), (x + nx, y + ny), (x - nx, y - ny)], col, a);
        }
        let selected = app.selected == Some(id);
        if selected || cx.hover == Some(Action::Select(id)) {
            cx.g.disc(x, y, r + 4.0 * s, p.active_bg, if selected { 0.85 } else { 0.35 });
        }
        if r < 9.0 * s {
            // Too small for a readable repartition: a plain type-coloured dot.
            cx.g.disc(x, y, r, col, alpha + 0.2);
        } else {
            // Repartition disk: what this folder is made of.
            let (segs, ns) = &lay.pie[iu];
            donut(cx, x, y, r, r * 0.6, &segs[..*ns as usize], (alpha + 0.25).min(0.95));
            cx.g.disc(x, y, r * 0.58, p.surface, alpha);
            cx.g.icon(node.cat.icon(), (r * 0.95).clamp(9.0 * s, 64.0 * s), x, y, if back { 0.45 } else { 0.95 } * k);
        }
        let hit = (size_px / s).max(14.0);
        cx.hit(x / s - hit * 0.5, y / s - hit * 0.5, hit, hit, Action::Select(id));
        // Labels: name + honest share for the front items that matter.
        let near_center = len < center_px * 1.3;
        let worth = ((!back && (real[iu] >= 0.02 || n <= 40)) || real[iu] >= 0.08) && !near_center;
        if worth && k > 0.6 && labelled < 40 {
            labelled += 1;
            let ly = y + size_px * 0.62;
            let c = if back { p.text.mix(p.primary, 0.45) } else { p.text };
            label_px(cx, FontSlot::UiSmall, &node.name, x, ly, 160.0 * s, c);
            let pc = pct(real[iu]);
            let (a, _) = cx.g.metrics(FontSlot::UiSmall);
            label_px(cx, FontSlot::Tiny, pc.as_str(), x, ly + a * 1.25, 80.0 * s, p.muted);
        }
    }
    if !center_drawn {
        draw_center(app, cx, cxp, cyp, center_px, ccol);
        let (cs, cn) = &lay.center_pie;
        donut(cx, cxp, cyp, center_px * 0.78, center_px * 0.6, &cs[..*cn as usize], 0.95);
    }
    if truncated {
        let note = stackstr::fmt::<96>(format_args!("showing the {} largest of {} items · Grid / List show all", n, app.items.len()));
        cx.text_t(FontSlot::UiSmall, note.as_str(), vp.x + 16.0, vp.y + 12.0, 22.0, p.muted, false);
    }
    0.0
}

/// The opened folder at the centre of the globe; clicking it goes up.
fn draw_center(app: &App, cx: &mut Cx, x: f32, y: f32, size: f32, col: Rgb) {
    let s = cx.s;
    let p = cx.pal;
    cx.g.disc(x, y, size * 0.72, col, 0.28);
    cx.g.disc(x, y, size * 0.56, p.surface, 0.85);
    let icon = if app.search.active { "🔎" } else { app.tree.node(app.cwd).cat.icon() };
    cx.g.icon(icon, size * 0.7, x, y, 1.0);
    let n = app.tree.node(app.cwd);
    let name: &str = if app.search.active { "Results" } else { &n.name };
    label_px(cx, FontSlot::UiBold, name, x, y + size * 0.8, 240.0 * s, p.text);
    let sub = stackstr::fmt::<48>(format_args!("{} · {} items", Hb(n.size), app.items.len()));
    let (a, _) = cx.g.metrics(FontSlot::UiBold);
    let tl = cx.g.transient(FontSlot::Tiny, sub.as_str());
    let lw = tl.line().width;
    cx.g.draw(tl.line(), (x - lw * 0.5).round(), (y + size * 0.8 + a * 1.35 + a).round(), p.muted);
    if app.cwd != crate::fsindex::ROOT {
        let h = size / s * 1.2;
        cx.hit(x / s - h * 0.5, y / s - h * 0.5, h, h, Action::NavUp);
    }
}

fn ring(cx: &mut Cx, cam: &Cam3, f: impl Fn(f32) -> V3, c: Rgb) {
    const SEG: usize = 56;
    let mut prev: Option<(f32, f32, f32)> = None;
    for k in 0..=SEG {
        let a = k as f32 / SEG as f32 * 2.0 * PI;
        let cur = cam.project(f(a));
        if let (Some(p0), Some(p1)) = (prev, cur) {
            let alpha = if (p0.2 + p1.2) * 0.5 < cam.dist { 0.12 } else { 0.045 };
            cx.g.line(p0.0, p0.1, p1.0, p1.1, cx.s.max(1.0), c, alpha);
        }
        prev = cur;
    }
}

// ───────────────────────── circles: 2.5D share sunburst ─────────────────────────

const SECT_MAX: usize = 1600;

#[derive(Clone, Copy)]
struct Sector {
    id: u32,
    level: u8,
    a0: f32,
    a1: f32,
    share: f32,
    depth: f32,
}

const RINGS: [(f32, f32); 4] = [(0.0, 0.44), (0.5, 1.02), (1.07, 1.5), (1.55, 1.82)];

fn rings(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let now = app.now_unix();
    let focal = vp.w.min(vp.h) * s * 1.1;
    let (ox, oy) = ((vp.x + vp.w * 0.5) * s, (vp.y + vp.h * 0.53) * s);
    let pitch = (0.62 + app.cam.pitch * 0.6).clamp(0.08, 1.5);
    let cam = Cam3::new(app.cam.yaw, pitch, 5.0 / app.cam.zoom, focal, ox, oy);
    let k = smooth(app.cam.fly);
    let grow = 0.3 + 0.7 * k;
    let mut secs = [Sector { id: 0, level: 0, a0: 0.0, a1: 0.0, share: 0.0, depth: 0.0 }; SECT_MAX];
    let mut m = 0;
    // Level 1: the folder's items, angle = normalised share of its storage.
    let l1 = &app.items[..app.items.len().min(240)];
    let mut vis = [0f32; 240];
    let mut real = [0f32; 240];
    shares(app, l1, &mut vis, &mut real, 0.6);
    let mut a = 0.0f32;
    for (i, &id) in l1.iter().enumerate() {
        let span = vis[i] * 2.0 * PI;
        if m < SECT_MAX {
            secs[m] = Sector { id, level: 1, a0: a, a1: a + span, share: real[i], depth: 0.0 };
            m += 1;
        }
        // Children subdivide their parent's angle by their own shares.
        let n1 = app.tree.node(id);
        if n1.is_dir && !app.search.active {
            let kids = &n1.children[..n1.children.len().min(48)];
            let mut v2 = [0f32; 48];
            let mut r2 = [0f32; 48];
            shares(app, kids, &mut v2, &mut r2, 0.6);
            let mut b = a;
            for (j, &k2) in kids.iter().enumerate() {
                let sp2 = v2[j] * span;
                if m < SECT_MAX {
                    secs[m] = Sector { id: k2, level: 2, a0: b, a1: b + sp2, share: r2[j] * real[i], depth: 0.0 };
                    m += 1;
                }
                let n2 = app.tree.node(k2);
                if n2.is_dir && sp2 > 0.02 {
                    let kids3 = &n2.children[..n2.children.len().min(24)];
                    let mut v3s = [0f32; 24];
                    let mut r3 = [0f32; 24];
                    shares(app, kids3, &mut v3s, &mut r3, 0.6);
                    let mut c3 = b;
                    for (q, &k3) in kids3.iter().enumerate() {
                        let sp3 = v3s[q] * sp2;
                        if m < SECT_MAX {
                            secs[m] = Sector { id: k3, level: 3, a0: c3, a1: c3 + sp3, share: r3[q] * r2[j] * real[i], depth: 0.0 };
                            m += 1;
                        }
                        c3 += sp3;
                    }
                }
                b += sp2;
            }
        }
        a += span;
    }
    let secs = &mut secs[..m];
    let at = |r: f32, ang: f32| v3(r * ang.cos(), 0.0, r * ang.sin());
    for sct in secs.iter_mut() {
        let (r0, r1) = RINGS[sct.level as usize];
        let mid = (sct.a0 + sct.a1) * 0.5;
        sct.depth = cam.project(at((r0 + r1) * 0.5 * grow, mid)).map_or(f32::MAX, |q| q.2);
    }
    secs.sort_unstable_by(|a, b| b.depth.total_cmp(&a.depth));
    // Centre disc: the folder itself (click → up).
    if let Some((x, y, d)) = cam.project(v3(0.0, 0.0, 0.0)) {
        let r = focal / d * RINGS[0].1 * 0.8;
        let (fx, fy) = (app.cam.fly_from.0 * s, app.cam.fly_from.1 * s);
        draw_center(app, cx, lerp(fx, x, k), lerp(fy, y, k), r, tint(app.tree.node(app.cwd), now));
    }
    let mut labels = 0;
    for sct in secs.iter() {
        if sct.depth == f32::MAX {
            continue;
        }
        let node = app.tree.node(sct.id);
        let (r0, r1) = RINGS[sct.level as usize];
        let (r0, r1) = (r0 * grow, r1 * grow);
        let gap = 0.006f32.min((sct.a1 - sct.a0) * 0.2);
        let (a0, a1) = (sct.a0 + gap, sct.a1 - gap);
        let col = tint(node, now);
        let selected = app.selected == Some(sct.id);
        let hovered = cx.hover == Some(Action::Select(sct.id));
        let alpha = match sct.level {
            1 => 0.78,
            2 => 0.62,
            _ => 0.5,
        } * k;
        let base = if selected { p.active_bg } else if hovered { col.mix(Rgb(255, 255, 255), 0.25) } else { col };
        // Coplanar arcs: pre-mix with the canvas and draw opaque — same look as
        // translucency, but overlapping sub-segments can't double-blend into seams.
        let fill = p.primary.mix(base, alpha);
        let segs = (((a1 - a0) / 0.07).ceil() as usize).clamp(1, 64);
        for q in 0..segs {
            let t0 = a0 + (a1 - a0) * q as f32 / segs as f32;
            // Interior segments overlap a hair so no AA seam shows.
            let t1 = a0 + (a1 - a0) * (q + 1) as f32 / segs as f32 + if q + 1 < segs { 0.004 } else { 0.0 };
            let (Some(p0), Some(p1), Some(p2), Some(p3)) =
                (cam.project(at(r0, t0)), cam.project(at(r1, t0)), cam.project(at(r1, t1)), cam.project(at(r0, t1)))
            else {
                continue;
            };
            cx.g.fill_convex(&[(p0.0, p0.1), (p1.0, p1.1), (p2.0, p2.1), (p3.0, p3.1)], fill, 1.0);
        }
        let mid = (a0 + a1) * 0.5;
        let Some((mx, my, md)) = cam.project(at((r0 + r1) * 0.5, mid)) else { continue };
        let arc = (a1 - a0) * (r0 + r1) * 0.5;
        let thick = r1 - r0;
        let size_px = focal / md * arc.min(thick);
        if size_px > 10.0 * s {
            let h = size_px / s;
            cx.hit(mx / s - h * 0.5, my / s - h * 0.5, h, h, Action::Select(sct.id));
        }
        let big = match sct.level {
            1 => arc > 0.16 && (sct.share >= 0.01 || arc > 0.4),
            2 => arc > 0.22 && app.cam.zoom > 1.2,
            _ => false,
        };
        if big && labels < 60 && k > 0.6 {
            labels += 1;
            if size_px > 26.0 * s {
                cx.g.icon(node.cat.icon(), (size_px * 0.45).min(40.0 * s), mx, my - 8.0 * s, 1.0);
            }
            let slot = if sct.level == 1 { FontSlot::UiSmall } else { FontSlot::Tiny };
            label_px(cx, slot, &node.name, mx, my + 4.0 * s, (focal / md * arc * 0.95).clamp(60.0 * s, 170.0 * s), p.text);
            let pc = pct(sct.share);
            let (a, _) = cx.g.metrics(slot);
            label_px(cx, FontSlot::Tiny, pc.as_str(), mx, my + 6.0 * s + a * 1.2, 70.0 * s, p.text);
        }
    }
    0.0
}

// ───────────────────────── team: agents, calendars, timers, chat ─────────────────────────

const AGENT_COLORS: [u32; 8] = [0x2DD4BF, 0xF472B6, 0xFBBF24, 0x60A5FA, 0xA78BFA, 0x34D399, 0xFB923C, 0xF87171];

pub fn agent_color(c: u8) -> Rgb {
    Rgb::hex(AGENT_COLORS[c as usize % 8])
}

fn arc(cx: &mut Cx, x: f32, y: f32, r: f32, a0: f32, a1: f32, w: f32, c: Rgb, alpha: f32) {
    // Subdivide by on-screen length (~6 px per piece): small rings stay cheap,
    // big ones stay round.
    let step = (6.0 / r.max(1.0)).clamp(0.08, 0.5);
    let segs = (((a1 - a0).abs() / step).ceil() as usize).clamp(1, 64);
    let (r0, r1) = (r - w * 0.5, r + w * 0.5);
    for q in 0..segs {
        let t0 = a0 + (a1 - a0) * q as f32 / segs as f32;
        let t1 = a0 + (a1 - a0) * (q + 1) as f32 / segs as f32;
        let pts = [
            (x + r0 * t0.cos(), y + r0 * t0.sin()),
            (x + r1 * t0.cos(), y + r1 * t0.sin()),
            (x + r1 * t1.cos(), y + r1 * t1.sin()),
            (x + r0 * t1.cos(), y + r0 * t1.sin()),
        ];
        cx.g.fill_convex(&pts, c, alpha);
    }
}

fn team(app: &App, cx: &mut Cx, vp: Rect) -> f32 {
    let s = cx.s;
    let p = cx.pal;
    let ws = &app.ws;
    let t = &app.local;
    let now = app.now_unix();
    let split = vp.w > 900.0;
    let lw = if split { vp.w * 0.56 } else { vp.w };
    // Header: clock, organisation, creation.
    let x0 = vp.x + 16.0;
    let mut y = vp.y + 12.0;
    let clock = stackstr::fmt::<48>(format_args!("{}:{:02}", t, t.sec));
    cx.text_t(FontSlot::Title, clock.as_str(), x0, y, 30.0, p.text, false);
    y += 36.0;
    let mut bx = x0;
    for o in [crate::agents::Org::Hierarchy, crate::agents::Org::Flat] {
        bx += cx.button(bx, y, o.name(), Action::SetOrg(o), ws.org == o) + 5.0;
    }
    bx += 10.0;
    bx += cx.button(bx, y, "+ Agent", Action::AgentNew, false) + 5.0;
    cx.button(bx, y, "+ Sub-agent", Action::SubagentNew, false);
    y += BTN_H + 6.0;
    let mut tx = x0;
    let dim = p.muted;
    tx += cx.text(FontSlot::UiSmall, "New from template:", tx, y, 22.0, dim) + 8.0;
    for (i, tpl) in ws.templates.iter().enumerate().take(6) {
        let w = cx.measure(FontSlot::UiSmall, &tpl.name) + 16.0;
        if tx + w > vp.x + lw - 10.0 {
            break;
        }
        tx += cx.small_button(tx, y, &tpl.name, Action::FromTemplate(i as u8), false) + 4.0;
    }
    let top = y + 34.0;

    // Constellation of agents.
    let mut order = [0u32; 128];
    let n = ws.ordered_into(&mut order);
    let order = &order[..n];
    let mut pos = [(0f32, 0f32); 128];
    let area_h = vp.y + vp.h - top - 40.0;
    let (acx, acy) = (vp.x + lw * 0.5, top + area_h * 0.5);
    let r_sphere = if n > 10 { 22.0 } else { 30.0 };
    if ws.org == crate::agents::Org::Flat || n <= 1 {
        let rr = (lw.min(area_h) * 0.36).max(60.0);
        for (i, _) in order.iter().enumerate() {
            let ang = -PI * 0.5 + i as f32 / n.max(1) as f32 * 2.0 * PI;
            pos[i] = if n == 1 { (acx, acy) } else { (acx + rr * ang.cos(), acy + rr * ang.sin()) };
        }
    } else {
        let mut per_level = [0usize; 8];
        let mut level_of = [0usize; 128];
        for (i, &id) in order.iter().enumerate() {
            let d = ws.depth(id).min(7);
            level_of[i] = d;
            per_level[d] += 1;
        }
        let levels = per_level.iter().rposition(|&c| c > 0).unwrap_or(0) + 1;
        let mut seen = [0usize; 8];
        for (i, _) in order.iter().enumerate() {
            let d = level_of[i];
            let cnt = per_level[d].max(1);
            let xi = vp.x + lw * (seen[d] as f32 + 0.5) / cnt as f32;
            seen[d] += 1;
            let yi = top + 50.0 + (area_h - 150.0) * if levels == 1 { 0.5 } else { d as f32 / (levels - 1) as f32 };
            pos[i] = (xi, yi);
        }
    }
    let idx_of = |id: u32| order.iter().position(|&o| o == id);
    // Hierarchy edges (a flat team has no chain of command to draw).
    for (i, &id) in order.iter().enumerate().filter(|_| ws.org == crate::agents::Org::Hierarchy) {
        if let Some(pi) = ws.agent(id).and_then(|a| a.parent).and_then(idx_of) {
            cx.g.line(pos[pi].0 * s, pos[pi].1 * s, pos[i].0 * s, pos[i].1 * s, 1.5 * s, p.text, 0.18);
        }
    }
    // Recent conversations glow along their edge.
    for (age, m) in ws.messages.iter().rev().take(16).enumerate() {
        if let (Some(a), Some(b)) = (idx_of(m.from), if m.to == 0 { None } else { idx_of(m.to) }) {
            let alpha = 0.55 * (1.0 - age as f32 / 16.0);
            cx.g.line(pos[a].0 * s, pos[a].1 * s, pos[b].0 * s, pos[b].1 * s, 3.0 * s, p.active_bg, alpha);
        }
    }
    let day_angle = -PI * 0.5 + t.day_frac() * 2.0 * PI;
    for (i, &id) in order.iter().enumerate() {
        let Some(a) = ws.agent(id) else { continue };
        let (x, yy) = (pos[i].0 * s, pos[i].1 * s);
        let col = agent_color(a.color);
        let r = r_sphere * s;
        let duty = ws.on_duty(id, t);
        let selected = app.agent_sel == Some(id);
        // 24 h calendar ring around the sphere: today's working hours.
        let ring_r = r + 13.0 * s;
        let today = a.schedule[t.wday as usize % 7];
        for h in 0..24u32 {
            let a0 = -PI * 0.5 + h as f32 / 24.0 * 2.0 * PI + 0.02;
            let a1 = -PI * 0.5 + (h + 1) as f32 / 24.0 * 2.0 * PI - 0.02;
            let on = today & (1 << h) != 0;
            arc(cx, x, yy, ring_r, a0, a1, 7.0 * s, if on { col } else { p.text }, if on { 0.9 } else { 0.12 });
        }
        // Now-needle across the ring.
        let (ca, sa) = (day_angle.cos(), day_angle.sin());
        cx.g.line(x + ca * (ring_r - 7.0 * s), yy + sa * (ring_r - 7.0 * s), x + ca * (ring_r + 8.0 * s), yy + sa * (ring_r + 8.0 * s), 2.0 * s, p.text, 0.95);
        // Timer arc (inner): countdown remaining or stopwatch minute hand.
        if let Some((el, rem)) = ws.timer_state(id, now) {
            let frac = match (rem, a.timer.as_ref().map(|t| t.secs)) {
                (Some(r), Some(total)) if total > 0 => r as f32 / total as f32,
                _ => (el % 3600) as f32 / 3600.0,
            };
            arc(cx, x, yy, r + 4.0 * s, -PI * 0.5, -PI * 0.5 + frac * 2.0 * PI, 3.0 * s, p.active_bg, 1.0);
        }
        // Order fires today: ticks just outside the calendar ring.
        let day0 = orders::midnight(now);
        let mut fires = [0u64; 256];
        let nf = agent_fires(app, id, day0, day0 + 86_400, &mut fires);
        for &f in &fires[..nf.min(96)] {
            let frac = (f - day0) as f32 / 86_400.0;
            let ang = -PI * 0.5 + frac * 2.0 * PI;
            let past = f <= now;
            let rr = ring_r + 11.0 * s;
            cx.g.disc(x + ang.cos() * rr, yy + ang.sin() * rr, 2.6 * s, if past { p.muted } else { p.active_bg }, 1.0);
        }
        // The sphere: glow when on duty, shaded body, specular highlight.
        if duty {
            cx.g.disc(x, yy, r * 1.25, col, 0.18);
        }
        if selected {
            cx.g.disc(x, yy, r + 3.0 * s, p.active_bg, 1.0);
        }
        cx.g.disc(x, yy, r, col.mix(Rgb(0, 0, 0), if duty { 0.15 } else { 0.55 }), 1.0);
        cx.g.disc(x - r * 0.12, yy - r * 0.12, r * 0.8, col.mix(Rgb(0, 0, 0), if duty { 0.0 } else { 0.4 }), 0.9);
        cx.g.disc(x - r * 0.35, yy - r * 0.38, r * 0.3, Rgb(255, 255, 255), 0.35);
        let initial = a.name.get(..a.name.char_indices().nth(1).map_or(a.name.len(), |(i, _)| i)).unwrap_or("?");
        label_px(cx, FontSlot::Big, initial, x, yy - r * 0.38, r * 2.0, Rgb(255, 255, 255));
        // Name + status under the ring.
        let ly = yy + ring_r + 10.0 * s;
        label_px(cx, FontSlot::UiBold, &a.name, x, ly, 150.0 * s, p.text);
        let change = ws.duty_change_in(id, t);
        let mut st = StackStr::<64>::new();
        let rights = crate::render::rights_label(ws.effective_rights(id));
        let _ = match (duty, change) {
            (true, Some(m)) => write!(st, "on duty · {} left · {}", crate::clock::Dur(m as u64 * 60), rights),
            (false, Some(m)) => write!(st, "off · back in {} · {}", crate::clock::Dur(m as u64 * 60), rights),
            _ => write!(st, "no hours set · {}", rights),
        };
        let (fa, _) = cx.g.metrics(FontSlot::UiBold);
        let tl = cx.g.transient(FontSlot::Tiny, st.as_str());
        let lw2 = tl.line().width;
        cx.g.draw(tl.line(), (x - lw2 * 0.5).round(), (ly + fa * 1.3 + fa).round(), if duty { col } else { p.muted });
        let hit = (ring_r / s) * 2.0;
        cx.hit(x / s - hit * 0.5, yy / s - hit * 0.5, hit, hit, Action::AgentSelect(id));
    }
    if split {
        team_side(app, cx, Rect { x: vp.x + lw + 8.0, y: vp.y + 8.0, w: vp.w - lw - 24.0, h: vp.h - 16.0 });
    }
    0.0
}

/// Right column: tabs for the week calendar, orders and the team channel.
fn team_side(app: &App, cx: &mut Cx, r: Rect) {
    let p = cx.pal;
    cx.round(r.x, r.y, r.w, r.h, 14.0, p.surface, 1.0);
    let x = r.x + 14.0;
    let w = r.w - 28.0;
    let mut tx = x;
    for t in TeamTab::ALL {
        tx += cx.small_button(tx, r.y + 12.0, t.name(), Action::SetTeamTab(t), app.ui.team_tab == t) + 5.0;
    }
    // Next order across the team — the chrono link, always visible.
    if let Some(due) = app.next_order_due() {
        let l = crate::clock::local(due);
        let left = due.saturating_sub(app.now_unix());
        let st = stackstr::fmt::<48>(format_args!("⏰ next {:02}:{:02} · in {}", l.hour, l.min, crate::clock::Dur(left)));
        cx.text_t(FontSlot::Tiny, st.as_str(), x + w, r.y + 12.0, 22.0, p.active_bg, true);
    }
    let body = Rect { x, y: r.y + 44.0, w, h: r.h - 56.0 };
    match app.ui.team_tab {
        TeamTab::Calendar => team_calendar(app, cx, body),
        TeamTab::Orders => team_orders(app, cx, body),
        TeamTab::Channel => team_channel(app, cx, body),
    }
}

/// Fires of an agent's orders in `[from, to)` → stack buffer.
fn agent_fires(app: &App, agent: u32, from: u64, to: u64, out: &mut [u64; 256]) -> usize {
    let mut n = 0;
    for o in app.ws.orders.iter().filter(|o| o.agent == agent) {
        let duty = |t: u64| app.ws.duty_at(agent, t);
        n += orders::fires_between(o, from, to, &duty, &mut out[n..]);
        if n >= out.len() {
            break;
        }
    }
    n
}

fn team_calendar(app: &App, cx: &mut Cx, r: Rect) {
    let s = cx.s;
    let p = cx.pal;
    let ws = &app.ws;
    let t = &app.local;
    let (x, w) = (r.x, r.w);
    let mut y = r.y;
    let Some(a) = app.agent_sel.and_then(|id| ws.agent(id)) else {
        cx.text(FontSlot::UiSmall, "Select an agent sphere to edit its calendar.", x, y, 20.0, p.muted);
        return;
    };
    let col = agent_color(a.color);
    cx.g.disc((x + 7.0) * s, (y + 11.0) * s, 6.0 * s, col, 1.0);
    let head = stackstr::fmt::<96>(format_args!("{} · week", a.name));
    cx.text_t(FontSlot::UiBold, head.as_str(), x + 20.0, y, 22.0, p.text, false);
    let share = if a.share_calendar { "shared" } else { "private" };
    let bw = cx.measure(FontSlot::UiSmall, share) + 16.0;
    cx.small_button(x + w - bw, y, share, Action::ToggleShareCalendar, a.share_calendar);
    y += 28.0;
    let mut bx = x;
    for (i, l) in ["9–17 weekdays", "Nights", "24/7", "Clear"].iter().enumerate() {
        bx += cx.small_button(bx, y, l, Action::SchedulePreset(i as u8), false) + 4.0;
    }
    y += 30.0;
    // Order fires this week, to mark the grid.
    let week0 = orders::midnight(app.now_unix()) - t.wday as u64 * 86_400;
    let mut fires = [0u64; 256];
    let nf = agent_fires(app, a.id, week0, week0 + 7 * 86_400 + 3600, &mut fires);
    let mut marks = [0u32; 7];
    for &f in &fires[..nf] {
        let l = crate::clock::local(f);
        marks[l.wday as usize % 7] |= 1 << l.hour;
    }
    let label_w = 34.0;
    let cw = ((w - label_w) / 24.0).floor();
    let ch = 17.0;
    for h in (0..24).step_by(3) {
        let hs = stackstr::fmt::<4>(format_args!("{h}"));
        cx.text_t(FontSlot::Tiny, hs.as_str(), x + label_w + h as f32 * cw, y - 2.0, 14.0, p.muted, false);
    }
    y += 14.0;
    for d in 0..7u8 {
        let ry = y + d as f32 * (ch + 2.0);
        cx.text(FontSlot::Tiny, crate::clock::DAYS[d as usize], x, ry, ch, if d == t.wday { p.text } else { p.muted });
        for h in 0..24u8 {
            let cx0 = x + label_w + h as f32 * cw;
            let on = a.schedule[d as usize] & (1 << h) != 0;
            if d == t.wday && h == t.hour {
                cx.round(cx0 - 1.0, ry - 1.0, cw, ch + 2.0, 4.0, p.text, 1.0);
            }
            cx.round(cx0, ry, cw - 2.0, ch, 3.0, if on { col } else { p.text.mix(p.surface, 0.9) }, 1.0);
            let load = ws.team_load(d, h).saturating_sub(u32::from(on && a.share_calendar));
            if load > 0 {
                cx.g.disc((cx0 + cw * 0.5 - 1.0) * s, (ry + ch * 0.5) * s, (1.5 + load.min(4) as f32 * 0.8) * s, p.text, 0.55);
            }
            if marks[d as usize] & (1 << h) != 0 {
                // An order fires in this hour.
                cx.round(cx0 + 1.0, ry + ch - 5.0, cw - 4.0, 3.5, 1.5, p.active_bg, 1.0);
            }
            cx.hit(cx0, ry, cw - 2.0, ch, Action::ToggleHour(d, h));
        }
    }
    y += 7.0 * (ch + 2.0) + 6.0;
    cx.text(FontSlot::Tiny, "click hours to toggle · dots = colleagues on shared calendars · bar = order fires", x, y, 14.0, p.muted);
    y += 24.0;
    // Chrono: manual timers.
    let mut bx = x;
    for (l, a2) in [("▶ 25 min", Action::TimerStart(1500)), ("▶ 50 min", Action::TimerStart(3000)), ("⏱ stopwatch", Action::TimerStart(0)), ("■", Action::TimerStop)] {
        bx += cx.small_button(bx, y, l, a2, false) + 4.0;
    }
    if let Some((el, rem)) = ws.timer_state(a.id, app.now_unix()) {
        let st = match rem {
            Some(0) => stackstr::fmt::<48>(format_args!("⏰ done")),
            Some(r) => stackstr::fmt::<48>(format_args!("{} left", crate::clock::Dur(r))),
            None => stackstr::fmt::<48>(format_args!("{} elapsed", crate::clock::Dur(el))),
        };
        cx.text_t(FontSlot::UiSmall, st.as_str(), bx + 6.0, y, 22.0, p.active_bg, false);
    }
    y += 32.0;
    cx.text(FontSlot::Tiny, "Share space (needs A) with:", x, y, 22.0, p.muted);
    let mut sx = x + 150.0;
    let mut order = [0u32; 128];
    let n = ws.ordered_into(&mut order);
    for &oid in order[..n].iter().filter(|&&o| o != a.id).take(5) {
        let name = ws.agent(oid).map_or("?", |o| o.name.as_str());
        let bw = cx.measure(FontSlot::UiSmall, name).min(90.0) + 16.0;
        if sx + bw > x + w {
            break;
        }
        sx += cx.small_button(sx, y, name, Action::ShareSpace(oid), false) + 4.0;
    }
    y += 28.0;
    cx.small_button(x, y, "Save as template", Action::SaveTemplate, false);
}

fn team_orders(app: &App, cx: &mut Cx, r: Rect) {
    let s = cx.s;
    let p = cx.pal;
    let ws = &app.ws;
    let (x, w) = (r.x, r.w);
    let mut y = r.y;
    let Some(a) = app.agent_sel.and_then(|id| ws.agent(id)) else {
        cx.text(FontSlot::UiSmall, "Select an agent sphere to give it orders.", x, y, 20.0, p.muted);
        return;
    };
    let col = agent_color(a.color);
    cx.g.disc((x + 7.0) * s, (y + 11.0) * s, 6.0 * s, col, 1.0);
    let head = stackstr::fmt::<96>(format_args!("Order for {}", a.name));
    cx.text_t(FontSlot::UiBold, head.as_str(), x + 20.0, y, 22.0, p.text, false);
    y += 28.0;
    let u = &app.ui;
    cx.input(app, x, y, w - 70.0, crate::app::Field::OrderText, "e.g. “index docs every 15 min during work hours for 2 weeks”", false);
    cx.button(x + w - 64.0, y, "+ Add", Action::AddOrder, false);
    y += 36.0;
    // Frequency chips (plain language in the text wins over chips).
    let chip_row = |cx: &mut Cx, y: f32, label: &str| {
        cx.text(FontSlot::Tiny, label, x, y, 22.0, p.muted);
    };
    chip_row(cx, y, "every");
    let mut bx = x + 52.0;
    for (i, l) in ORDER_FREQS.iter().enumerate() {
        bx += cx.small_button(bx, y, l, Action::OrderFreq(i as u8), u.order_freq == i as u8) + 4.0;
    }
    y += 28.0;
    chip_row(cx, y, "at");
    let mut bx = x + 52.0;
    bx += cx.small_button(bx, y, "−1h", Action::OrderTime(-60), false) + 3.0;
    bx += cx.small_button(bx, y, "−15", Action::OrderTime(-15), false) + 6.0;
    let tm = stackstr::fmt::<8>(format_args!("{:02}:{:02}", u.order_minute / 60, u.order_minute % 60));
    bx += cx.text_t(FontSlot::UiBold, tm.as_str(), bx, y, 22.0, p.text, false) + 6.0;
    bx += cx.small_button(bx, y, "+15", Action::OrderTime(15), false) + 3.0;
    cx.small_button(bx, y, "+1h", Action::OrderTime(60), false);
    y += 28.0;
    chip_row(cx, y, "for");
    let mut bx = x + 52.0;
    for (i, l) in ORDER_PERIODS.iter().enumerate() {
        bx += cx.small_button(bx, y, l, Action::OrderPeriod(i as u8), u.order_period == i as u8) + 4.0;
    }
    bx += 8.0;
    cx.small_button(bx, y, "on duty only", Action::OrderDuty, u.order_duty);
    y += 28.0;
    chip_row(cx, y, "then");
    let mut bx = x + 52.0;
    for act in OrderAction::ALL {
        bx += cx.small_button(bx, y, act.name(), Action::OrderAct(act), u.order_action == act) + 4.0;
    }
    y += 28.0;
    chip_row(cx, y, "chrono");
    let mut bx = x + 52.0;
    for (l, secs) in [("no timer", 0u32), ("25m box", 1500), ("50m box", 3000)] {
        bx += cx.small_button(bx, y, l, Action::OrderBox(secs), u.order_box == secs) + 4.0;
    }
    y += 30.0;
    // Live preview of what will be scheduled.
    if let Some(o) = &app.order_pv {
        let duty = |t: u64| ws.duty_at(o.agent, t);
        let next = orders::next_after(o, 0, &duty);
        let pv = match next {
            Some(n) => {
                let l = crate::clock::local(n);
                stackstr::fmt::<160>(format_args!("→ {} · {} · first {} {:02}:{:02}", orders::Describe(o), o.action.name(), crate::clock::DAYS[l.wday as usize], l.hour, l.min))
            }
            None => stackstr::fmt::<160>(format_args!("→ {} · never fires in this period", orders::Describe(o))),
        };
        cx.text_t(FontSlot::UiSmall, pv.as_str(), x, y, 20.0, if next.is_some() { p.active_bg } else { p.danger }, false);
    }
    y += 30.0;
    cx.hairline(x, y - 6.0, w, 0.0, p.text.mix(p.surface, 0.8));
    // Existing orders for this agent.
    let mut any = false;
    for o in ws.orders.iter().filter(|o| o.agent == a.id) {
        if y > r.y + r.h - 30.0 {
            break;
        }
        any = true;
        let duty = |t: u64| ws.duty_at(o.agent, t);
        let next = orders::next_fire(o, &duty);
        let state = match (o.paused, next) {
            (true, _) => stackstr::fmt::<48>(format_args!("paused · {}×", o.fires)),
            (false, Some(n)) => {
                let l = crate::clock::local(n);
                stackstr::fmt::<48>(format_args!("next {} {:02}:{:02} · {}×", crate::clock::DAYS[l.wday as usize], l.hour, l.min, o.fires))
            }
            (false, None) => stackstr::fmt::<48>(format_args!("done · {}×", o.fires)),
        };
        cx.text_fit(FontSlot::UiSmall, &o.text, x, y, 20.0, if o.paused { p.muted } else { p.text }, w - 150.0);
        let mut bx = x + w - 104.0;
        bx += cx.small_button(bx, y - 1.0, "▶", Action::FireOrder(o.id), false) + 3.0;
        bx += cx.small_button(bx, y - 1.0, if o.paused { "resume" } else { "⏸" }, Action::PauseOrder(o.id), o.paused) + 3.0;
        cx.small_button(bx, y - 1.0, "✕", Action::DeleteOrder(o.id), false);
        let d = stackstr::fmt::<128>(format_args!("{} · {} · {}", orders::Describe(o), o.action.name(), state));
        cx.text_t(FontSlot::Tiny, d.as_str(), x, y + 19.0, 16.0, p.muted, false);
        y += 42.0;
    }
    if !any {
        cx.text(FontSlot::Tiny, "No orders yet. Type one above or pick chips, then “+ Add”.", x, y, 18.0, p.muted);
    }
}

fn team_channel(app: &App, cx: &mut Cx, r: Rect) {
    let p = cx.pal;
    let ws = &app.ws;
    let (x, w) = (r.x, r.w);
    let y = r.y;
    let title = stackstr::fmt::<64>(format_args!("Team channel · {}", ws.org.name()));
    cx.text_t(FontSlot::UiBold, title.as_str(), x, y, 22.0, p.text, false);
    let top = y + 28.0;
    let input_y = r.y + r.h - BTN_H;
    let pick_y = input_y - 52.0;
    let lines_avail = ((pick_y - top - 6.0) / 19.0).max(0.0) as usize;
    let name = |id: u32| if id == 0 { "You" } else { ws.agent(id).map_or("?", |a| a.name.as_str()) };
    let shown = ws.messages.len().min(lines_avail);
    for (k, m) in ws.messages[ws.messages.len() - shown..].iter().enumerate() {
        let ly = top + k as f32 * 19.0;
        let c = if m.from == 0 { p.text } else { ws.agent(m.from).map_or(p.text, |a| agent_color(a.color)) };
        let l = crate::clock::local(m.ts);
        let head = stackstr::fmt::<80>(format_args!("{:02}:{:02} {} → {}:", l.hour, l.min, name(m.from), if m.to == 0 { "all" } else { name(m.to) }));
        let hw = cx.text_t(FontSlot::Tiny, head.as_str(), x, ly, 19.0, c, false);
        cx.text_fit(FontSlot::Tiny, &m.text, x + hw + 6.0, ly, 19.0, p.text, w - hw - 6.0);
    }
    if ws.messages.is_empty() {
        cx.text(FontSlot::Tiny, "No messages yet. Pick who speaks and to whom, then type.", x, top, 19.0, p.muted);
    }
    let mut order = [0u32; 128];
    let n = ws.ordered_into(&mut order);
    let mut px = x;
    px += cx.text(FontSlot::Tiny, "as", px, pick_y, 22.0, p.muted) + 6.0;
    px += cx.small_button(px, pick_y, "You", Action::SpeakAs(0), app.ui.speak_as == 0) + 3.0;
    for &oid in order[..n].iter().take(6) {
        let nm = name(oid);
        let bw = cx.measure(FontSlot::UiSmall, nm).min(80.0) + 16.0;
        if px + bw > x + w {
            break;
        }
        px += cx.small_button(px, pick_y, nm, Action::SpeakAs(oid), app.ui.speak_as == oid) + 3.0;
    }
    let ty = pick_y + 25.0;
    let mut px = x;
    px += cx.text(FontSlot::Tiny, "to", px, ty, 22.0, p.muted) + 6.0;
    px += cx.small_button(px, ty, "All", Action::MessageTo(0), app.ui.msg_to == 0) + 3.0;
    for &oid in order[..n].iter().take(6) {
        let nm = name(oid);
        let bw = cx.measure(FontSlot::UiSmall, nm).min(80.0) + 16.0;
        if px + bw > x + w {
            break;
        }
        px += cx.small_button(px, ty, nm, Action::MessageTo(oid), app.ui.msg_to == oid) + 3.0;
    }
    let reply = if app.chat_busy { "…" } else { "🤖 Reply" };
    let rw = cx.button_w(reply);
    let sw = cx.button_w("Send");
    cx.input(app, x, input_y, w - rw - sw - 10.0, crate::app::Field::Message, "message the team (⏎ to send)", false);
    cx.button(x + w - rw - sw - 5.0, input_y, "Send", Action::SendMessage, false);
    cx.button(x + w - rw, input_y, reply, Action::AgentReply, app.cfg.ai.ready());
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

    #[test]
    fn share_clamps_are_valid_for_any_count() {
        for n in [1usize, 2, 3, 10, 150, 499, 500, 501, 600, 2000] {
            let eq = 1.0 / n as f32;
            let floor = (0.3 * eq).max(0.002).min(eq);
            let cap = 0.32f32.max(eq);
            assert!(floor <= cap, "n={n}");
            assert!(floor <= eq && eq <= cap);
        }
    }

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
