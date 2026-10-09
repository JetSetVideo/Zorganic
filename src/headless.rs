//! Headless runner: the full render pipeline into an offscreen framebuffer.
//! Drives the visual Gauntlet (screenshots + simulated cursor) and the
//! frame-budget / allocation benchmark — no window server needed.

use crate::alloc_count;
use crate::app::App;
use crate::json::Json;
use crate::platform::macos::gfx::Gfx;
use crate::png;
use crate::render;
use crate::script::ScriptOp;
use std::io;
use std::path::PathBuf;
use std::time::Instant;

pub struct HeadlessOptions {
    pub width_pt: u32,
    pub height_pt: u32,
    pub scale: f32,
    pub script: Vec<ScriptOp>,
    pub out: Option<PathBuf>,
    pub bench_frames: u32,
}

#[derive(Debug, Clone)]
pub struct HeadlessReport {
    pub width_px: usize,
    pub height_px: usize,
    pub ops_applied: usize,
    pub bench_frames: u32,
    pub frame_ms_p50: f32,
    pub frame_ms_p99: f32,
    pub frame_ms_max: f32,
    pub budget_ms: f32,
    pub steady_state_allocs: u64,
    pub heap_live_bytes: usize,
    pub heap_peak_bytes: usize,
    pub snapshot: Option<PathBuf>,
}

impl HeadlessReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("canvas_px", Json::str(&format!("{}x{}", self.width_px, self.height_px))),
            ("ops_applied", Json::Num(self.ops_applied as f64)),
            ("bench_frames", Json::Num(self.bench_frames as f64)),
            ("frame_ms_p50", Json::Num(round3(self.frame_ms_p50))),
            ("frame_ms_p99", Json::Num(round3(self.frame_ms_p99))),
            ("frame_ms_max", Json::Num(round3(self.frame_ms_max))),
            ("budget_ms", Json::Num(round3(self.budget_ms))),
            ("within_budget", Json::Bool(self.frame_ms_p99 <= self.budget_ms)),
            ("steady_state_allocs", Json::Num(self.steady_state_allocs as f64)),
            ("heap_live_bytes", Json::Num(self.heap_live_bytes as f64)),
            ("heap_peak_bytes", Json::Num(self.heap_peak_bytes as f64)),
            ("snapshot", self.snapshot.as_ref().map_or(Json::Null, |p| Json::str(&p.to_string_lossy()))),
        ])
    }
}

fn round3(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

pub fn run(app: &mut App, opts: &HeadlessOptions) -> io::Result<HeadlessReport> {
    let s = opts.scale.max(1.0);
    let mut g = Gfx::new((opts.width_pt as f32 * s) as usize, (opts.height_pt as f32 * s) as usize, s);
    app.wait_for_index(20.0);
    app.tick(0.0);
    app.set_focused(true);
    render::frame(app, &mut g);
    let mut clipboard = String::new();
    for op in &opts.script {
        render::apply(app, &mut g, op, &mut clipboard);
        render::frame(app, &mut g);
    }
    app.wait_for_search(10.0);
    app.settle();
    app.dirty = true;

    // Steady state: identical frames re-rendered back to back.
    let n = opts.bench_frames as usize;
    let mut times = Vec::with_capacity(n.max(1));
    render::frame(app, &mut g); // warm caches after the last op
    let a0 = alloc_count::thread_allocations();
    for _ in 0..n {
        app.dirty = true;
        let t = Instant::now();
        render::frame(app, &mut g);
        times.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    let allocs = alloc_count::thread_allocations() - a0;
    times.sort_unstable_by(f32::total_cmp);
    let pct = |q: f32| times.get(((times.len().max(1) - 1) as f32 * q).round() as usize).copied().unwrap_or(0.0);

    if let Some(out) = &opts.out {
        png::write_argb(out, g.pixels(), g.width(), g.height())?;
    }
    Ok(HeadlessReport {
        width_px: g.width(),
        height_px: g.height(),
        ops_applied: opts.script.len(),
        bench_frames: opts.bench_frames,
        frame_ms_p50: pct(0.5),
        frame_ms_p99: pct(0.99),
        frame_ms_max: times.last().copied().unwrap_or(0.0),
        budget_ms: app.specs.tier().frame_budget_ms(),
        steady_state_allocs: allocs,
        heap_live_bytes: alloc_count::live_bytes(),
        heap_peak_bytes: alloc_count::peak_bytes(),
        snapshot: opts.out.clone(),
    })
}
