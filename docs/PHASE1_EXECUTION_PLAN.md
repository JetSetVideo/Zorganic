# Phase 1 — The Atomic Root: Execution Plan & Gauntlet Record

**Agents on duty:** Agent-Orchestrator (lead) · Agent-Systems-Architect ·
Agent-Graphics-Engineer. Verification is by Agent-Tester-Automated and
Agent-Tester-VisualUX.
**Status:** ✅ Gate passed — v0.1.0-alpha, 2026-10-09.

Every number in this document was measured on the reference machine:
MacBookPro18,1, Apple M1 Pro (8P + 2E), 16 GB, macOS 14.6.1, at a backing
scale of 2×.

---

## 1. Execution plan (Agent-Orchestrator)

Gall's Law sets the order. Each step had to work on its own before the next
one started.

| # | Step | Gate | Result |
|---|------|------|--------|
| 1 | Pure primitives: JSON, SHA-256, CSPRNG, PNG/DEFLATE, stack strings, counting allocator | NIST/RFC vectors, round-trips through a reference inflater | ✅ |
| 2 | Hardware probes (`sysctlbyname`, `gethostuuid`) → `SystemSpecs` + tier | Real values on this Mac | ✅ |
| 3 | `AppConfig` + Secret_ID lifecycle: first install → reload → hardware moved → corrupt file | All four paths tested on disk | ✅ |
| 4 | `TextBuffer`: UTF-8 editing, word/line/document motion, goal column | Multibyte + emoji boundary tests | ✅ |
| 5 | `App` state machine: every input becomes an `Action` / `Key` / text, and output is state plus `Effect`s | Unit tests for every Action | ✅ |
| 6 | HAL: software framebuffer and CoreText glyph cache | Offscreen frame matches palette pixels | ✅ |
| 7 | Immediate-mode renderer + hit list | 3-Click BFS, zero-alloc frames | ✅ |
| 8 | NSApplication loop, runtime NSView subclass, NSTextInputClient | Real-window frame captured via `--gui-snapshot` | ✅ |

**Explicitly deferred.** Each item has a named owner and phase, and none has
placeholder code in the tree:

- GPU tier, VRAM and thermal probes go to Phase 2 (Metal / IOKit). Settings ›
  System shows them as "Phase 2" rows.
- An in-house glyph rasterizer is post-Phase 3. CoreText is the HAL glyph
  source today.
- Text selection and undo are Phase 2, with the file-tree editor.
- Cross-platform HAL backends (Win32, X11/Wayland) come after Phase 2. The HAL
  boundary is already in place: `src/platform/`.

## 2. Core engine shape (Agent-Systems-Architect)

```
  NSEvent ──► window.rs (HAL) ──► App::on_key / on_text / render::click / on_scroll
                                        │
                              mutates state, sets dirty, pushes Effect
                                        │
  drawRect: ◄── view display ◄── loop sees dirty ── render::frame(App, Gfx) ──► hit list
     │                                                                  ▲
     └─ CGBitmapContextCreateImage(our buffer) → CGContextDrawImage ────┘ (next click)
```

- **Event loop.** We call `nextEventMatchingMask:untilDate:` ourselves instead
  of `[NSApp run]`. The wait deadline comes from `App::next_wake`: the caret
  blink at 0.53 s or a toast expiring. The loop blocks with no CPU until input
  or that deadline arrives.
- **State.** `App` owns everything: config, specs, buffer, UI and stats. The
  HAL holds it in a `thread_local! RefCell`, borrowed with `try_borrow_mut`.
  AppKit re-entry, such as `drawRect:` during live resize or IME callbacks,
  can therefore never alias a live `&mut`.
- **Data structures.** All sizes are explicit, for cache locality:
  - `u32` pixels.
  - `[f32; 128]` frame ring.
  - `Vec<usize>` line starts.
  - `HashMap<(u64, u8), Line>` label cache (FNV-1a content hash + font slot).
  - `Vec<Line>` document line cache, shaped lazily and only for visible lines.
- **AppConfig** (`config.rs`):
  - `schema`, `app_version`.
  - `identity { secret_id, secret_digest, hw_fingerprint, minted_version, minted_unix, created_unix, launch_count }`.
  - `display { theme, background, font_family, font_size, line_spacing, window_w, window_h, show_hud }`.
  - Writes are atomic (tmp → `fsync` → rename) with mode 0600. Values are
    clamped on load. A corrupt file is backed up rather than lost.
- **Secret_ID.**
  - Formula: `SHA-256("maxnager.secret.v1" ‖ nonce[32 B, getentropy] ‖ host_uuid ‖ model ‖ cpu ‖ version)`,
    with every field length-prefixed.
  - It is displayed as an RFC 4122 v4 UUID; the full digest is stored next to it.
  - A separate public 64-bit `hw_fingerprint` detects a config copied to
    another machine. That triggers an automatic re-mint.

## 3. Rendering (Agent-Graphics-Engineer)

- **Framebuffer.** We own one `Vec<u32>` (0xAARRGGBB). Rects, anti-aliased
  rounded rects and alpha blends are Rust loops over row slices; opaque spans
  use `slice::fill`, which LLVM vectorizes to NEON stores.
- **Glyphs.** CoreText draws into a `CGBitmapContext` that wraps the same
  memory, so there are no textures and no intermediate copies. Present costs
  one `CGContextDrawImage` into the layer backing store.
- **60-30-10.**
  - primary: canvas.
  - secondary: toolbar, status bar, panel.
  - tertiary: caret, active control, focus ring, current-line wash.

  A pixel test checks this: the primary color covers > 45% of the frame and
  the accent < 10%.
- **Themes.** Dark, Light and Mono, plus 8 background presets; any hex value
  in the config also works. Text color is chosen automatically for WCAG
  contrast. A test asserts ≥ 7:1 for text and ≥ 4.5:1 for active controls on
  every theme × preset pair (24 combinations).

---

## 4. The Gauntlet — verification dialogue

### Exchange 1: Systems-Architect → Graphics-Engineer

> **WHO:** Agent-Systems-Architect authored `app.rs`, `config.rs`,
> `identity.rs`, `sysinfo.rs` and `window.rs`.
>
> **WHAT:** A platform-agnostic state machine. Its inputs are `Key`, text,
> cursor points and `Action`. Its outputs are state changes, `dirty`, and
> `Effect::{Quit, Copy, Paste}`. Every `Action` variant has a control or
> shortcut.
>
> **WHERE:** The back end (`app`, `config`, `identity`) sits above the HAL
> (`platform/macos/window.rs`). Nothing above the HAL names an Objective-C
> symbol.
>
> **WHEN:** Once per NSEvent, inside the loop's drain phase. `tick(now)` runs
> once per loop iteration. Configuration I/O happens only on a settings change
> or on exit, never in a frame.
>
> **WHY:** The input state machine is separate from AppKit. That lets the same
> code paths run headless, so your screenshots and my unit tests exercise
> exactly what the window runs.
>
> **HOW (zero idle code):** `cargo build` emits zero warnings, so there is no
> dead code. Every `Action` is reached by the BFS in
> `gauntlet_three_click_law`, and every shortcut has a unit test.

### Exchange 2: Graphics-Engineer → Systems-Architect

> **WHO:** Agent-Graphics-Engineer authored `gfx.rs`, `render.rs` and `png.rs`.
>
> **WHAT:** An immediate-mode renderer. Each frame redraws everything and
> rebuilds the hit list your `App::hit_test` reads. It also includes a
> software rasterizer and a glyph cache.
>
> **WHERE:** `render.rs` is the front end; `platform/macos/gfx.rs` is the HAL.
>
> **WHEN:** Only when `App::dirty` is set. It runs from `drawRect:`, driven by
> `displayIfNeeded` in the loop or by AppKit during live resize.
>
> **WHY:**
> - Immediate mode keeps no retained widget tree, so no memory grows with UI
>   history. Layout cost is O(controls + visible lines).
> - Labels are cached by content hash, so steady frames shape nothing.
> - Text that changes every frame uses `TempLine`, which is released on drop.
>   It is formatted into `StackStr` on the stack.
>
> **HOW:** The counting global allocator proves zero allocations; there is a
> per-frame HUD readout and an assertion in
> `gauntlet_steady_state_frames_allocate_nothing` across all five UI states.

### Exchange 3: Orchestrator's challenge on memory bounds

> **Orchestrator:** The spec says state must be O(N) in *visible* nodes.
> Prove it for the text field.
>
> **Graphics-Engineer:** Document lines are shaped lazily and only when they
> are visible.
>
> **Systems-Architect:** And the buffer is one contiguous `String` capped at 8
> MB (`MAX_DOC_BYTES`), with a `Vec<usize>` line index.
>
> **Tester-Automated:** I loaded a 20,000-line document in
> `gauntlet_frame_budget_and_memory_bound`. Fewer than 64 lines are resident,
> and frame p50 stays inside budget.

### Agent B attestation (Tester-Automated + Tester-VisualUX)

| Step | Check | Evidence | Verdict |
|---|---|---|---|
| 1 | Property tests: no allocations on hot path | `steady_state_allocs: 0` over 240 frames; HUD `allocs/frame 0`; test over 5 UI states | **PASS** |
| 2 | Visual frame capture | `docs/frames/01–07` (offscreen) and `08_real_window.png` (live NSWindow + event loop) | **PASS** |
| 3 | Simulated cursor / navigation | Controls located through the hit list, then clicked: Settings → Identity → Regenerate changes the Secret_ID; a click places the caret at line/column; hover gives the I-beam region | **PASS** |
| 4 | 3-Click Law | BFS across all surfaces: 9 primary at depth 1, 7 secondary at depth 2, Regenerate/Copy at exactly depth 3, nothing deeper | **PASS** |
| 5 | Persistence & identity | First install → reload (stable ID) → hardware change (re-mint) → corrupt (backup + reset); file mode 0600 | **PASS** |
| 6 | Pixel accuracy | Toolbar/status = secondary, canvas = primary, caret = tertiary; theme and background switches repaint the canvas | **PASS** |

The visual pass found and fixed three defects before sign-off:

1. The scrollbar appeared on content that fit (float epsilon).
2. The config path overflowed the panel edge; panel content is now clipped.
3. In Mono, the toast pill was invisible: white on white. It now falls back to
   chrome colors when contrast is below 1.5.

**Architectural attestation:** Phase 1 is accepted. Two agents signed off,
and the gate to Phase 2 is open.

---

## 5. Optimization & hypotheses report

| Metric | Target | Measured (release) | Notes |
|---|---|---|---|
| Frame time p50 / p99 | ≤ 8.33 ms (120 Hz tier) | **0.66 ms / 1.06 ms** | 2560×1600 px full redraw, 240-frame bench |
| Steady-state Rust allocations | 0 | **0** | measured, not inferred |
| Rust heap | < 150 MB @ 100k files (Phase 2 target) | **15.7 MB**, ≈ 16 MB of it the framebuffer | framebuffer = w·h·4 B |
| Process RSS | — | 117 MB peak | dominated by AppKit / system framework mappings |
| Idle CPU | ~0 | blocks in `nextEventMatchingMask` | wakes only for caret blink / toast |
| Binary | — | 624 KB, 0 crates (`Cargo.lock` = 1 package) | links only to libobjc, libSystem and system frameworks |
| Hardware probe | — | 0.04 ms | 12 sysctl calls |

**Hypotheses tested.**

- **H1 — Cache all text shaping.** Confirmed. Labels and document lines are
  shaped once per change, and steady frames are allocation-free.
- **H2 — Corner-only anti-aliasing for rounded rects.** Confirmed. The first
  version computed coverage for every pixel, so the large field cost
  1.7 M sqrt-paths per frame. Restricting coverage to the corner columns and
  filling the interior span took release p50 from **2.48 to 0.66 ms (3.8×)**
  and debug from 64 to 15 ms. Pixel tests show the output is unchanged.
- **H3 — Software rasterization is fast enough for the 2D phase.** Confirmed,
  with 7.7 ms of headroom against the 120 Hz budget. It is refuted for
  Phase 3: 3D media-case scenes require the GPU path (Metal through the HAL,
  per the Phase 3 plan).

**Phase 2 risks recorded.**

- The framebuffer alone is 16 MB at 2× on a 1280-pt window. It scales with
  window area, not with file count, so a 6K display needs about 75 MB. This
  needs to be budgeted.
- `TextBuffer` edits are O(n) memmoves. That is fine up to the 8 MB cap; a
  piece table becomes the right choice if documents grow.
