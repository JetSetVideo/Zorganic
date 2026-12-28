# Zorganic — Rust-SpatialFS

A zero-dependency spatial workspace organizer for macOS, written in pure Rust:
a 3D / 2.5D explorer for every storage on the Mac, plus a harness that runs a
team of AI agents inside the rights you give them.

**Status:** alpha, `0.1.0-alpha` (Cargo.toml), in active development. macOS (native window) and Linux (browser UI; see [docs/HUB_AND_DUO.md](docs/HUB_AND_DUO.md)).
Project page: <https://maximilien-pelletier.vercel.app/en/zorganic>

The plan follows Gall's Law: first a minimal, crash-free core, then layout
engines, the 3D VHS/DVD spatial engine, multi-device sync, and MCP/AI.

**Current state:** a mouse-first spatial explorer for every storage on this
Mac (Home, iCloud Drive, cloud-provider folders, external volumes). It has
3D and 2.5D views, an offline search that can call RAG or LLM endpoints, set
algebra over "spaces", and an agents harness (agents, sub-agents, rights,
shared skills, territories, `harness.json`).

| Glass globe (share-sized, click to dive) | Share sunburst | Team: calendar rings, timers, channel |
|---|---|---|
| ![](docs/frames/20_globe_shares.png) | ![](docs/frames/21_sunburst.png) | ![](docs/frames/22_team.png) |

## Tech stack

| Part | What it is |
|---|---|
| Language | Rust, edition 2024 (`Cargo.toml`) |
| Dependencies | none: `[dependencies]` is empty. JSON, hashing/crypto, PNG encoding, HTTP/1.1 parsing and the software renderer are written in this repository |
| OS layer | bare FFI to libSystem, the Objective-C runtime, AppKit, CoreText and CoreGraphics (`src/platform/macos/ffi.rs`) |
| UI | plain JS/CSS in `web/`, compiled into the binary and shown in a native webview window, or in a browser with `--serve` |
| Search | BM25 over file contents, offline; optional RAG / LLM endpoints called through the system `curl` |
| Release profile | `opt-level = 3`, `lto = "fat"`, `codegen-units = 1` |

## Run

Requires a Rust toolchain that supports edition 2024. On macOS you get the native window. On Linux, `zorganic` serves the same app and opens it in your browser (needs `curl`, `sqlite3` and `xdg-open`; `gh` is optional, for the GitHub tab).

```sh
cargo run --release                 # open the Zorganic window (everything in one app)
./scripts/bundle.sh && open dist/Zorganic.app
cargo test --release                # 213 #[test] functions: 196 unit (src/) + 17 integration (tests/gauntlet.rs, tests/serve.rs, tests/fleet.rs)
```

| Mode | Command |
|---|---|
| Hardware profile + config | `zorganic --specs` |
| Offscreen frame + perf report | `zorganic --root DIR --snapshot out.png --script "cd:src;act:View=globe;drag:300,600,500,600"` |
| Real-window frame | `zorganic --gui-snapshot out.png --script "type:hello" --exit-after-ms 1500` |
| Same app in a browser | `zorganic --serve --open` → http://127.0.0.1:7171 (loopback; attaches if the app already runs; [Phase 4](docs/PHASE4_UNIFIED_APP.md)) |
| Classic window only | `zorganic --classic` |
| Secret-shield hook | `sh scripts/install-hooks.sh` |

Data lives in `~/Library/Application Support/Zorganic/`, or in
`$ZORGANIC_HOME` / `--home DIR` if set. It holds `config.json` (0600) and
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

**Globe:** each node is a repartition disk (its biggest children as arcs), with a cone from the centre whose width is its share of the centre folder. **Orders:** give agents instructions with a frequency and period (chips or plain language such as "every 15 min during work hours for 2 weeks"). They fire from the clock, can time-box the agent's timer, and launch or ask AI only within the agent's rights ([docs](docs/PHASE3_6_ORDERS_AND_DISKS.md)).

**Globe and Circles show storage shares.** Box size or arc angle is the item's share of the folder, clamped so tiny items stay visible, and labels show the true %. Click a folder and it flies to the centre and opens; click the centre to go back up.

**Projects to work on** (Control room): a 3D carousel of every project found on this machine and on GitHub (git repos in your home and mounted drives, GitHub repos, OneDrive/iCloud/Google Drive folders, Notion). Each project's icon sits in a **24-hour clock dial**: midnight at the top, bright hour segments = when you usually work on it (last 30 days), inner marks = today, the hand = now, a cyan orbit = something runs on it, an amber dot = uncommitted changes. Turn it by clicking a side card, dragging (with flick), scrolling, ‹ ›, ← → or the thumbnail strip; filter Code · Drive folders · Notion · All. The front card shows path, branch, recent changes and Verify / Studio / GitHub / Plan. The same dial is the project icon in "was verified". Data: `GET /api/sources` (background scan, cached 10 min in `sources.json`).

**Motion** (`web/motion.css`): one set of state transitions for every component — press (scale .97), hover lift only on real pointers, status colours cross-fade, views rise in with a 35 ms stagger (keyboard view switches stay instant), popovers grow from their trigger and leave faster, meters grow with `transform`. Reduced motion keeps colour/opacity changes and drops movement.

**Claude plan meter** (top bar, every view; also Control room and Settings › Plans & usage): your plan (e.g. *Ultra plan · Max 20×*), the % used of each limit Anthropic meters (5-hour session, weekly all-models, weekly per-model), a countdown to each reset, the tokens actually spent on this machine (Claude Code logs + Hermes sessions) and an estimate of the tokens left. Percent and reset times come from Anthropic's usage endpoint using Claude Code's own login (macOS Keychain or `~/.claude/.credentials.json`); the token goes to curl on stdin, is never logged, never returned to the page, never refreshed by Zorganic. Click the pill for the full card; ↻ Refresh usage asks again (otherwise once a minute).

**🕐 Team** (or click the clock): agents as spheres wrapped in a 24 h calendar ring, with a week grid you click to set hours, timers, templates, shared calendars and spaces, Hierarchy vs Flat organisation, and a team channel. Every agent action goes through one rights gate; see [docs/PHASE3_5_TEAM_AND_SHARES.md](docs/PHASE3_5_TEAM_AND_SHARES.md).

**Z Main page:** a clock with every running agent and subagent (Hermes, Claude Code, relay) turning around your projects, and all plans from top to bottom with their estimated progress. See [docs/HOME.md](docs/HOME.md).

**⚑ Projects:** every folder on this computer and on GitHub, the agents on it, the zones they may change, their goals step by step, and the relay that starts each next step on time. Launch any project from there, inspect elements and copy a precise prompt. See [docs/FLEET.md](docs/FLEET.md).

**◎ Hub** (subscriptions, API keys, websites, Hermes usage per provider/model, machines and the models they run, project asset folders on OneDrive/SSD/drives, GitHub freshness) and **⇄ Duo** (two Hermes agents that talk turn by turn and write into each other's `inbox/`, with pre-written, AI-improvable orders): see [docs/HUB_AND_DUO.md](docs/HUB_AND_DUO.md).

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
  lib.rs               crate root and module layering
  serve.rs serve/      the core: one state for every view (window or --serve), JSON API
  graph.rs             users/teams/agents/devices/software/services/projects/storages, rights + proofs
  mesh.rs              15-persona roster, who/to/what/where/when/how/why events, mesh.jsonl
  flow.rs              swarm pipelines: real steps, hand-offs with reasons, rights-gated
  procs.rs proxy.rs    project dev servers; preview proxy that injects the inspector
  subs.rs              Claude plan meter: Anthropic limits (% + resets) + local token counts, 5 h windows
  missions.rs          (wiring in progress) headless agent missions: 17 experts, claude/hermes/codex runners, queue, worktrees
  sources.rs           (wiring in progress) project sources: git repos, GitHub, Drive/OneDrive/iCloud folders, Notion
  http.rs              HTTP/1.1 parsing, Host/token guards, CSP responses, base64
  app.rs               platform-agnostic state machine (Action/Key/Text → state, Effects)
  fsindex.rs           storage discovery, index arena, parallel read_dir worker pool
  query.rs             offline search language, natural-language hints, set algebra
  agents.rs            agents / sub-agents / rights / shared skills / territories / manifest
  ai.rs                BM25 retrieval, RAG + LLM providers via system curl, Keychain
  clock.rs             local time via localtime_r, durations
  orders.rs            agent orders: frequency, period, plain-language schedules
  schedule.rs          swarm calendar: what each agent did, is doing and plans to do
  learn.rs             explicit, countable preferences learned from the owner's prompts and feedback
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
  platform/macos/      HAL: ffi.rs · gfx.rs (framebuffer, polygons, sprites, CoreText) · window.rs (classic loop) · webview.rs (the unified window) · shell.rs
web/                   the UI (core, control, swarm, graph, studio, views, boot + inspector), compiled in
docs/DESIGN.md         design system: tokens, per-user variants, depth, W-grammar, motion
tests/gauntlet.rs      double-agent verification, automated
tests/serve.rs         core: guards, graph + rights, swarm pipeline, visual prompts, streamed native views
docs/                  phase plans and Gauntlet records, FLOWS.md, INTERACTIONS.md, frames/
```

Gauntlet records: [Phase 1](docs/PHASE1_EXECUTION_PLAN.md) ·
[Phases 2–3](docs/PHASE2_3_GAUNTLET.md) · [Phase 3.5](docs/PHASE3_5_TEAM_AND_SHARES.md) · [Phase 3.6](docs/PHASE3_6_ORDERS_AND_DISKS.md).

## Links

- Project page (fr / en / es / ru): <https://maximilien-pelletier.vercel.app/en/zorganic>
- Author: Maximilien Pelletier ([JetSetVideo](https://github.com/JetSetVideo))
