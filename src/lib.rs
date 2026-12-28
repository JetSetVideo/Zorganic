//! # Zorganic — Rust-SpatialFS
//!
//! Phase 1 ("The Atomic Root"): a zero-dependency window, an in-house
//! software renderer, a centered editable text field with live typography
//! controls, and the configuration primitive (version, hardware-anchored
//! Secret_ID, system specs, help).
//!
//! Layering (top depends on bottom, never the reverse):
//!
//! ```text
//!   main.rs ─ CLI modes (gui / snapshot / specs)
//!   platform::macos::window ─ NSApp loop, NSEvent → App input, IME     (HAL)
//!   headless ─ offscreen frames for tests, benches, screenshots
//!   render ─ immediate-mode layout + draw, hit list for cursor input
//!   platform::macos::gfx ─ framebuffer, fills, CoreText glyph cache    (HAL)
//!   app ─ state machine: Action / Key / Text → state, Effects out
//!   editor · config · identity · theme · sysinfo · script
//!   json · crypto · png · stackstr · alloc_count  (pure, portable)
//! ```

pub mod agents;
pub mod ai;
pub mod alloc_count;
pub mod app;
pub mod clock;
pub mod config;
pub mod crypto;
pub mod editor;
pub mod fleet;
pub mod flow;
pub mod fsindex;
pub mod graph;
pub mod http;
pub mod hub;
pub mod identity;
pub mod json;
pub mod live;
pub mod mesh;
pub mod missions;
pub mod orders;
pub mod osshell;
pub mod playbooks;
pub mod png;
pub mod query;
pub mod learn;
pub mod procs;
pub mod projmeta;
pub mod schedule;
pub mod prompt;
pub mod proxy;
pub mod script;
pub mod shortcuts;
pub mod sources;
pub mod subs;
pub mod term;
pub mod game;
pub mod sync;
pub mod stackstr;
pub mod sysinfo;
pub mod theme;

#[cfg(target_os = "macos")]
pub mod headless;
#[cfg(target_os = "macos")]
pub mod platform;
#[cfg(target_os = "macos")]
pub mod render;
#[cfg(target_os = "macos")]
pub mod scene;
pub mod serve;

/// Every Rust heap allocation in the process goes through this counter, so
/// "zero allocations on the hot path" is a measured fact, not a promise.
#[global_allocator]
static GLOBAL: alloc_count::CountingAlloc = alloc_count::CountingAlloc;
