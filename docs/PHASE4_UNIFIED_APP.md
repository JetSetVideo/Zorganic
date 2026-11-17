# Phase 4 — one app: core, swarm, graph, studio

This replaces the earlier "browser harness on top of the native app".

## What "merged" means here

```
zorganic  (one process)
├── core thread — serve.rs: App (index, workspace, orders, AI config, software renderer)
│                 + Graph + Mesh + pipeline runs + dev-server processes + preview proxy
└── main thread — webview.rs: ONE NSWindow with a WKWebView on the core
                  (Edit menu so ⌘C/⌘V work; right-click › Inspect Element on the app itself)
```

- `zorganic` opens the window. `zorganic --serve` serves the same core to a browser. `zorganic --classic` keeps the old software-rendered window.
- The native spatial views (Globe, Team spheres, Calendar, Orders, Channel) are **streamed into the same window** by the Rust renderer: `Spatial` view, `/api/scene/frame` and `/api/scene/input`.
- There is one core per data folder (`core.lock` + `core.url`). Opening a second window or a browser attaches to the running core and does not fork the state.

## Modules (new or rewritten)

| File | Role | Tests |
|---|---|---|
| `src/graph.rs` | Property graph: users, teams, agents, devices, software, services, projects, storages. Vertical relations (contains, member_of, owns, manages), horizontal ones (uses, runs_on, depends_on, talks_to) and grants. `access()` returns rights **with proof chains** ("why"). Also provides a relational table view, shortest path, persistence, and reconcile (detected facts refresh; user edits survive). | 6 unit tests |
| `src/mesh.rs` | Event bus. Every event answers who/to/what/where/when/how/why plus status, run and step. Persisted to `mesh.jsonl`. | 6 |
| `src/flow.rs` | Swarm pipelines. Every step is a real action owned by one specialist and ends with a **hand-off** to the next, carrying the reason. Failures go to the fixer. A step whose persona lacks the right is recorded as `denied` with the graph's reason. | 4 |
| `src/procs.rs` | Dev servers (`deno task dev`, npm) in their own process groups. The port is learned from the task or from the log. | 2 |
| `src/proxy.rs` | Preview proxy on a separate origin. It injects `web/inspector.js` into HTML, allows framing, and pipes hot-reload WebSockets through. | 5 |
| `src/serve.rs` | The core: routes, guards, software/project detection, visual prompts, window capture. | `tests/serve.rs`: 7 |
| `src/platform/macos/webview.rs` | The unified window and own-window capture. | — |
| `web/*.js` | `core` (state, W-grammar, shell), `control`, `swarm`, `graph`, `studio`, `views` (files, spatial, docs, telemetry, settings), `boot`, plus `inspector.js` for previewed pages. | browser journeys |

## The swarm, step by step (Deno project)

| # | Specialist | Action | Hands off to, because |
|---|---|---|---|
| 1 | Programmer | `deno task check` | Refactor: dead code and style drift are cheaper to fix before review |
| 2 | Refactor | `deno task lint` | Logician: the behaviour contracts must still hold |
| 3 | Logician | `deno task test` | Security: nothing secret may leave this machine |
| 4 | Security | secret shield over `git diff HEAD` + untracked | Efficiency: the preview serves the build |
| 5 | Efficiency | `deno task build` (if present) | UI/UX: what the user sees must load |
| 6 | UI/UX | HTTP probe of the running preview | Data: a number only means something next to the previous one |
| 7 | Data | compare metrics with the previous run | Optimizer: one report for the owner |
| 8 | Optimizer | summary to the requester, naming who must act | the owner decides |

First real run on Mytherrania (2026-11-06): 2112 tests passed, lint clean on 725 files, secret scan clean over 931 files, build OK.

## Studio (Codex/Kiro-style visual prompting)

1. Pick a project, then **▶ Start dev** (or **Attach** to a running port). The page shows through the inspector proxy.
2. **⌖ Inspect** (or I): hover outlines any element; a click pins it. The pin records its selector, React/Vue component chain, text, box, computed styles, attributes and, for canvases, the local point plus the app's optional `__ZORGANIC_PICK__(x, y)` answer.
3. **📷 Capture**: in the app window this is a pixel-exact capture of the window region. In a browser it falls back to the page's canvases and images.
4. Draw arrows, boxes, pen strokes and labels on the screenshot.
5. Write WHAT and WHY, then choose TO (any specialist) and press **Save & send**. This writes `prompts/<stamp>/{prompt.md, shot.png, annotated.png}` with the 7 Ws, the element parameters, **source-file candidates** (grep over the project for the element's id, classes, components and text), the summarised working tree, and the page console. It also posts an event to that agent. **✨ Ask AI** sends the bundle with the image to the configured provider; the key is read from the Keychain at call time.
6. Pick two captures to see a pixel diff (changed pixels in amber).

## Spec coverage

| Spec item | State |
|---|---|
| Unified harness, 3-click rule, palette, top-down state, depth rules | done (see DESIGN.md; Telemetry audits click depth) |
| 15 expert personas talking at every step, testing hand in hand | done for verification pipelines (real commands). Code-writing agents are not built: an external agent (Claude Code, Codex, Hermes) can post to `/api/mesh` |
| Summary and details of agent work, animated | Control room, Swarm floor, Summary/Details/Pipelines |
| Inspector cursor → prompt with exact parameters | done (Studio) |
| Screenshot annotation suite | arrow, box, pen, text, undo, capture history, diff |
| Notion-style rows ⇄ board | Docs (FLIP spring) |
| Hardware, software, users, teams, rights data structure | Graph (Map, Tree, Tables, Rights, Path), editable by owner/admin |
| Design style with per-user variants | DESIGN.md + Settings |
| Token/cost calendar | Telemetry (fills from events carrying `tokens`) |
| Ubuntu RTX 3070, VPS, Telegram, Notion, Vercel, Midjourney, ElevenLabs, ComfyUI, Blender | **declared** in the graph as "not connected". No connectors yet |
| SSH tunnels / Docker on VPS deploy | not built |
| Sliding-window context pruning, local neural training on telemetry | not built (telemetry is collected; no training) |
| Movie writing, finance, relationships | not built as dedicated views; the graph can hold their entities today |
