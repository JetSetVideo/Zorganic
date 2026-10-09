# Maxnager — Rust-SpatialFS

A zero-dependency spatial workspace organizer for macOS, written in pure Rust.
The plan follows Gall's Law: first a minimal, crash-free core, then layout
engines, the 3D VHS/DVD spatial engine, multi-device sync, and MCP/AI.

**Current milestone: Phase 1 — The Atomic Root.** It provides an editable text
field centered in the window, with live typography controls, three themes,
custom backgrounds, and a settings store. The settings store holds the app
version, a hardware-anchored Secret_ID, and the system specs.

![Phase 1](docs/frames/02_settings_general.png)

## Run

```sh
cargo run --release                 # open the window
./scripts/bundle.sh && open dist/Maxnager.app
cargo test --release                # 42 unit tests + 6 Gauntlet tests
```

| Mode | Command |
|---|---|
| Hardware profile + config | `maxnager --specs` |
| Offscreen frame + perf report | `maxnager --snapshot out.png --script "cmd:=;act:OpenTab=Identity"` |
| Real-window frame | `maxnager --gui-snapshot out.png --script "type:hello" --exit-after-ms 1500` |

Data lives in `~/Library/Application Support/Maxnager/`, or in
`$MAXNAGER_HOME` / `--home DIR` if set. It holds `config.json` (0600) and
`document.txt`. Snapshot and scripted runs only read from disk; they never
write.

## Controls (3-Click Utility Law)

| Surface | Reach | Contents |
|---|---|---|
| Primary | 1 click | toolbar: A− A+, line spacing, typeface, background, theme, Settings, ? |
| Secondary | 2 clicks | Settings › General (theme, 8 background swatches, size, spacing, HUD, reset) · System · Identity · Help |
| Tertiary | 3 clicks | Settings › Identity › **Copy / Regenerate Secret_ID** |

Keyboard: ⌘= ⌘− size · ⌘] ⌘[ spacing · ⌘J typeface · ⌘B background · ⌘T theme ·
⌘, settings · ⌘I perf HUD · ⌘S save · ⌘C/⌘V copy document / paste · ⌘0 reset ·
⌥/⌘ + arrows for word/line/document navigation · ⌘-scroll to zoom. Dead keys and
IMEs work because the view implements `NSTextInputClient`.

## Layout

```
src/
  main.rs              CLI modes
  app.rs               platform-agnostic state machine (Action/Key/Text → state, Effects)
  editor.rs            TextBuffer: UTF-8 + line index, cursor on char boundaries
  config.rs            AppConfig, atomic 0600 JSON store, boot/recovery lifecycle
  identity.rs          Secret_ID minting + hardware anchor fingerprint
  sysinfo.rs           sysctlbyname / gethostuuid probes, hardware tier → frame budget
  theme.rs             60-30-10 palettes, WCAG contrast guarantees
  render.rs            immediate-mode UI + hit list (cursor input resolution)
  headless.rs          offscreen frames, benchmark, screenshots
  script.rs            simulated input language for the visual Gauntlet
  json.rs crypto.rs png.rs stackstr.rs alloc_count.rs   in-house primitives
  platform/macos/      HAL: ffi.rs (raw symbols) · gfx.rs (framebuffer + CoreText) · window.rs (event loop, IME)
tests/gauntlet.rs      double-agent verification, automated
docs/                  Phase 1 execution plan, Gauntlet record, frames
```

See [docs/PHASE1_EXECUTION_PLAN.md](docs/PHASE1_EXECUTION_PLAN.md) for the
plan, the agent verification dialogue, and the optimization and hypotheses
report.
