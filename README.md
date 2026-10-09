# Maxnager — Rust-SpatialFS

A zero-dependency spatial workspace organizer for macOS, written in pure Rust.
The plan follows Gall's Law: first a minimal, crash-free core, then layout
engines, the 3D VHS/DVD spatial engine, multi-device sync, and MCP/AI.

**Current state:** a mouse-first spatial explorer for every storage on this
Mac (Home, iCloud Drive, cloud-provider folders, external volumes). It has
3D and 2.5D views, an offline search that can call RAG or LLM endpoints, set
algebra over "spaces", and an agents harness (agents, sub-agents, rights,
shared skills, territories, `harness.json`).

| Globe | Carousel ⇄ 2.5D list | Sets (A ∩ B) |
|---|---|---|
| ![](docs/frames/10_globe.png) | ![](docs/frames/13_list_inspector.png) | ![](docs/frames/15_sets.png) |

## Run

```sh
cargo run --release                 # open the window
./scripts/bundle.sh && open dist/Maxnager.app
cargo test --release                # 60 unit tests + 6 Gauntlet suites
```

| Mode | Command |
|---|---|
| Hardware profile + config | `maxnager --specs` |
| Offscreen frame + perf report | `maxnager --root DIR --snapshot out.png --script "cd:src;act:View=globe;drag:300,600,500,600"` |
| Real-window frame | `maxnager --gui-snapshot out.png --script "type:hello" --exit-after-ms 1500` |

Data lives in `~/Library/Application Support/Maxnager/`, or in
`$MAXNAGER_HOME` / `--home DIR` if set. It holds `config.json` (0600) and
`document.txt`. Snapshot and scripted runs only read from disk; they never
write.

## Using it (mouse only)

| Gesture | Effect |
|---|---|
| click | inspect a file or folder: metadata, Open / Reveal / Terminal / Copy path, → Space A/B, assign agents |
| double-click | open a folder; open a file with its app |
| drag | orbit Globe / Circles, spin the Carousel, scroll lists |
| wheel | zoom Globe / Circles, turn the Carousel, scroll lists; ⌘-wheel resizes text |
| ◀ ▲ · mouse back button · breadcrumbs | history back, parent folder, jump anywhere |

**Views:** 🌐 Globe · ◎ Circles · 🎞 Carousel (⇣ unrolls into the 2.5D list,
⟲ flips a case to its metadata back) · ☰ List · ▦ Grid · ∩ Sets · ✎ Notes.

**Search** works offline. It accepts:
- words;
- `kind:video ext:mov size>1gb mod<7d -draft "phrase"`;
- plain English, e.g. *uncompressed videos last week as grid*.

⏎ runs a deep search: BM25 over file contents, plus your RAG endpoint if one
is set. After that, ✨ Ask AI sends the top snippets to the configured
provider: OpenAI-compatible, Anthropic, or a custom "Jev" endpoint. Set it
up in Settings › AI; the key is stored in the macOS Keychain.

**Agents** (🤖): agents and sub-agents with R / W / X / Admin rights. A child
can never exceed its parent. Shared skills, a launch command, and a
territory assigned from the inspector, which is inherited by the whole
subtree. ▶ launches the agent in Terminal; this needs X. Harness ›
Export writes `harness.json`.

**Keyboard:** Settings › Shortcuts. The AZERTY preset is auto-detected from
the macOS input source: ⌘& ⌘é ⌘" ⌘' ⌘( ⌘§ ⌘è for the views, ⌘: ⌘; for line
spacing, ⌘à to reset. Every shortcut can be rebound.

## Layout

```
src/
  main.rs              CLI modes
  app.rs               platform-agnostic state machine (Action/Key/Text → state, Effects)
  fsindex.rs           storage discovery, index arena, parallel read_dir worker pool
  query.rs             offline search language, natural-language hints, set algebra
  agents.rs            agents / sub-agents / rights / shared skills / territories / manifest
  ai.rs                BM25 retrieval, RAG + LLM providers via system curl, Keychain
  shortcuts.rs         rebindable ⌘-shortcuts, AZERTY preset + detection
  scene.rs             software 3D/2.5D scenes: globe, circles, carousel⇄list, grid, Venn, results
  editor.rs            TextBuffer for Notes: UTF-8 + line index, cursor on char boundaries
  config.rs            AppConfig, atomic 0600 JSON store, boot/recovery lifecycle
  identity.rs          Secret_ID minting + hardware anchor fingerprint
  sysinfo.rs           sysctlbyname / gethostuuid probes, hardware tier → frame budget
  theme.rs             60-30-10 palettes, WCAG contrast guarantees
  render.rs            immediate-mode UI + hit list (cursor input resolution)
  headless.rs          offscreen frames, benchmark, screenshots
  script.rs            simulated input language for the visual Gauntlet
  json.rs crypto.rs png.rs stackstr.rs alloc_count.rs   in-house primitives
  platform/macos/      HAL: ffi.rs · gfx.rs (framebuffer, polygons, sprites, CoreText) · window.rs (loop, mouse, IME) · shell.rs (open/Terminal)
tests/gauntlet.rs      double-agent verification, automated
docs/                  Phase 1 execution plan, Gauntlet record, frames
```

Gauntlet records: [Phase 1](docs/PHASE1_EXECUTION_PLAN.md) ·
[Phases 2–3](docs/PHASE2_3_GAUNTLET.md).
