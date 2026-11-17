# Information flow map (wave 5, MAP lane)

This map shows where each piece of information comes from, which server module processes it, where it is stored, and which views read it. It is read from the code on disk (src/serve.rs, src/serve/ext.rs, src/flow.rs, src/mesh.rs, src/graph.rs, src/schedule.rs, src/learn.rs, web/*.js). Views that are still being built are marked *(lane)*.

## 1. Diagram

```
 SOURCES                         PROCESSING (one core process, serve.rs)                 SINKS (data dir)                    VIEWS
 ───────                         ──────────────────────────────────────                 ────────────────                    ─────
 Owner (browser / app window) ─┬─► route() REST  serve.rs:670-741 ──────────────┐
   clicks, forms, keys         │     graph_entity/link/delete ── graph.rs ──────┼──► graph.json ─────────────────────► Graph, Control, Studio(projects),
                               │     plan_post/delete ── schedule.rs ───────────┼──► plans.jsonl ───────┐               Settings(users, variant)
                               │     agent_model ───────────────────────────────┼──► graph.json (agent.props.model)  ► Calendar*(CAL)
                               │     learn_post ── learn.rs ────────────────────┼──► learn.jsonl ─────┐ │
                               │     subscription_post ─────────────────────────┼──► graph.json (service props) ──► Settings*(SET)
                               │     ai_config ─────────────────────────────────┼──► config.json + macOS Keychain
                               │     prompt (+ learn::prompt_block) ────────────┼──► prompts/<stamp>/{prompt.md,
                               │                                                │      shot.png, annotated.png,
                               │                                                │      recipients.txt} ───────────► Studio(bundle), Studio tabs*(INK)
                               │     every action ── Mesh::push ────────────────┼──► mesh.jsonl ──────────────────► Control feed/floor/strip, Swarm, Telemetry
   telemetry (Z.track) ────────┼──► telemetry_post ─► RAM ring (2000) ─────────┼──► (not persisted) ─────────────► Telemetry, learn views order
   native scene input ─────────┴──► scene_input ─► App (app.rs) ───────────────┼──► workspace.json, config.json,
                                                                                │    document.txt, harness.json ───► native views (Spatial / SceneWidget*)
 File system ─────────────────────► fsindex worker pool ─► Tree (RAM) ──────────┼──► (RAM only) ───────────────────► Files, Docs, search
   projects dir, deno.json/package.json ─► detect_projects ─► graph seed ───────┘
   git status/diff ─► changes(), prompt() ───────────────────────────────────────────► (inline in prompt.md) ─────────► Studio working tree
 System probes ───────────────────► sysinfo specs, detect_software (which) ─► graph::reconcile ─► graph.json ────────► Settings hardware, Graph
 Dev servers ─────────────────────► procs.rs (logs, port) ─► preview proxy :P ─► inspector.js (postMessage) ──────────► Studio preview/pins/console
 Pipelines ───────────────────────► flow.rs threads ─► Msg channel ─► on_flow ─┬──► mesh.jsonl (start/hand-off/FAILED/denied/summary)
                                                                               ├──► runs.jsonl {metrics, run{steps}} ──► Swarm Pipelines, Calendar*(past)
                                                                               └──► graph.json (agent/project status) ──► Floor working state
 AI providers (curl) ◄────────────── prompt_ask_many ─► thread ─► ai_rx ─► on_ai ┬─► prompts/<stamp>/answer-<agent>.md
                                                                                ├─► usage.jsonl (estimated tokens) ──► Settings usage*(SET)
                                                                                └─► mesh.jsonl (agent → owner, ok/error)
 External agents (Claude Code, Codex, Hermes) ─► POST /api/mesh (validated) ─► mesh.jsonl ───────────────────────────► feed, floor
 Native app state (App.ws: crew agents, orders, calendars, channel)
    ├─ crew agents ─► graph seed at startup + after software detection only ─► graph.json (agent:ws-*) ─► Graph, Calendar rows*
    ├─ orders ─► schedule() next_fire ─► /api/schedule items kind:"order" ─────────────────────────────────► Calendar*(CAL)
    └─ channel messages / timers ─► workspace.json only (never reach the mesh) ─────────────────────────────► native Team view only
```

## 2. Sinks: one row per file in the data dir

The data dir is `~/Library/Application Support/Zorganic/`, `$ZORGANIC_HOME` or `--home`, reported by `/api/state.security.data_dir`.

| File | Written by (file:line) | Shape | Read back by | Views |
|---|---|---|---|---|
| `graph.json` | `save_graph` serve.rs:493-497, on every graph edit, model change, subscription edit and reconcile | entities + edges | `Graph::load` serve.rs:414 at boot | `/api/graph`, `/api/graph/*`, `/api/projects`, `/api/schedule` agents, `/api/usage` subscriptions |
| `mesh.jsonl` | `Mesh::push` mesh.rs:240-254, every event | one event per line `{seq, from, to, what, where, when, how, why, status, run, step, payload}` | `Mesh::with_log` mesh.rs:225-238, last 2000 lines | `/api/overview` (60 newest), `/api/mesh` (300), learn profile |
| `runs.jsonl` | `on_flow RunDone` serve.rs:598-611 | `{id, project, status, finished, metrics, run{steps[persona,title,how,why,started,ms,status]}}` | `load_history` (metrics) serve.rs:422, `run_rec_from` serve.rs:430 | Data step "compare", `/api/schedule` past items, `/api/usage` compute |
| `plans.jsonl` | `append_jsonl` ext.rs:206, 228 (append-only; delete = `deleted:true`) | Plan | `fold_plans` serve.rs:431 | `/api/schedule` |
| `learn.jsonl` | ext.rs:293 | Feedback `{t, by, agent, seq, verdict, note}` | serve.rs:432 | `/api/learn`; `prompt_block` in every new `prompt.md` (serve.rs:1515) |
| `usage.jsonl` | `record_usage` ext.rs:311-337, **only for Studio asks** (`on_ai`) | `{t, agent, provider, model, tokens_in, tokens_out, estimated:true, ms, ok, bundle}` | serve.rs:433 | `/api/usage` |
| `prompts/<stamp>/` | `prompt` serve.rs:1481-1532; `on_ai` serve.rs:626-627 | `prompt.md`, `shot.png`, `annotated.png`, `recipients.txt`, `answer[-agent].md` | `prompts_list`, `prompt_image`, `prompt_ask_many` ext.rs:505-613 | Studio |
| `config.json` | `cfg.save` (AI settings serve.rs:1565-1567; native settings) | AppConfig | boot | `/api/state.ai`, native Settings |
| `workspace.json` | native App (agents, orders, calendars, templates, channel) | Workspace | boot | `/api/team`, graph seed, `/api/schedule` orders, native Team view |
| `harness.json` | native "Export harness.json" | manifest | external runners | — |
| `document.txt` | native Notes | text | native Notes | native Notes view |
| `core.lock`, `core.url` | `claim_core` serve.rs:301-312, 382 | lock + URL | second launches attach | — |
| macOS Keychain | `ai::keychain_set` serve.rs:1561 | API key | `keychain_get` at call time | — (only "exists" is shown) |

**Held in RAM only** (lost on restart):

- telemetry: a 2000-record ring (serve.rs:1022-1027);
- live runs with their output tails: the last 30 runs, 400 lines each (serve.rs:560-566, 1317);
- dev-server logs;
- the file index `Tree`;
- scene framebuffers, at most 8 (serve.rs:1586-1589);
- the preview upstream port.

## 3. Processing modules

| Module | Input | Output | Notes |
|---|---|---|---|
| `serve.rs` `route` | HTTP plus `X-Zorganic-Token`, Host guard | JSON / bytes | one thread owns all state; `pump()` drains the channels (serve.rs:500-539) |
| `mesh.rs` | `Event` from every module | ring (2000) + `mesh.jsonl`; `activity()` per persona | `validate` for external posts: the actor must exist in the graph |
| `flow.rs` | `RunState` (steps from `pipeline(toolchain, tasks)`) | `Msg::{Event, StepStart, Line, StepDone, RunDone}` | rights are checked per step before running (serve.rs:1295-1300); denied steps are recorded, not skipped silently |
| `graph.rs` | seed (`SeedInputs` serve.rs:264-283) + edits | rights with proof chains, matrix, path | `reconcile`: detected facts refresh, user edits survive |
| `schedule.rs` | runs (past + live), history metrics, orders, plans | `Item{kind: run_step\|order\|plan, status, estimated}` | estimated durations come from `typical_secs` (past runs), else a 30 s default |
| `learn.rs` | mesh ring, feedback, telemetry `reach` | profile (default recipient, words, scores, views, rules); `prompt_block(to)` | views come from the RAM-only telemetry, so the ordering restarts empty |
| `ext.rs` | calendar / learn / usage / captures / scene routes | see CONTRACT.md | `persona_model`: an assigned model, else the global provider, else "none — runs commands only" |
| `procs.rs` + `proxy.rs` | `deno task dev` / `npm run` | process groups; the proxy injects `inspector.js` | the preview origin is separate; the inspector talks only via postMessage with origin checks |
| `ai.rs` | prompt.md + image | answer text | curl subprocess; key read from the Keychain per call |

## 4. Who talks to whom

These are the events the core emits (`Event::sys(from, to, …, status)`). The status values are `info · start · ok · warn · error · denied · skipped` (mesh.rs:56).

| From → To | What (event) | Status | Source |
|---|---|---|---|
| **Owner → first persona** | "verify X: N-step pipeline (run #n)" | start | serve.rs:1312 |
| **Owner → each persona** | "<step> started: <project>" | start | flow.rs:492 |
| **Owner → agent:optimization** | "pipeline refused" (owner lacks X) | denied | serve.rs:1289 |
| **Owner → agent:optimization** | "cancelled the pipeline" | warn | serve.rs:1341 |
| **Owner → TO (+ `also`)** | visual prompt (note), payload `bundle` | info | serve.rs:1533-1535 |
| **Owner → agent / agent:ai** | "asked for an answer on a visual prompt" | start | ext.rs:600 |
| **Owner → agent:uiux** | "previewing 127.0.0.1:P" / "closed the preview" | info | serve.rs:1419 |
| **Owner → agent:network** | "stopped `cmd`" | info | serve.rs:1390 |
| **Owner → agent:ai** | "AI set to provider · model" | info | serve.rs:1571 |
| **Owner → agent** | "planned “…” for HH:MM" / "removed plan" | info / warn | ext.rs:215, 231 |
| **Owner → agent** | "model set to …" / "reset" | info | ext.rs:258 |
| **Owner → agent or `*`** | 👍 / 👎 / correction / standing rule | info | ext.rs:305 |
| **Owner → zorganic** | graph created/updated/deleted/linked/unlinked | ok / warn | serve.rs:1130-1133 |
| **Owner → zorganic** | subscription updated; capture bundle deleted | info / warn | ext.rs:489, 559 |
| **New user → zorganic** | "X is now the active user" | info | serve.rs:1231 |
| **Persona → next persona** | "<step> passed (…) → next: <step>" (hand-off; WHY = the *current* step's reason) | ok / warn / skipped | flow.rs:574 |
| **Persona → fixer** (programmer, or refactorisation if the programmer failed) | "<step> FAILED: …" | error | flow.rs:553-555 |
| **Persona → owner** | "<step> refused: no right to run it" | denied | flow.rs:486 |
| **agent:optimization → owner** | pipeline summary, payload `metrics` | ok / warn | flow.rs:580 |
| **Agent (or agent:ai) → owner** | AI answer first line, payload `tokens`, `estimated` | ok / error | serve.rs:629-635 |
| **agent:network → owner** | "started `cmd`" / "dev server exited with code n" | start / info / warn | serve.rs:1369, 536 |
| **zorganic → agent:network** | "core online", "detected N installed tools" | ok | serve.rs:475, 520 |
| **zorganic → agent:optimization** | "file index settled: N items" | ok | serve.rs:509 |
| **External agent → anyone** | anything that passes `mesh::validate` | any | serve.rs:990-999 |
| **Native crew (agent:ws-*) → anyone** | — none: crew agents never emit mesh events. Their channel posts, timers and order fires stay in `workspace.json` | — | gap |
| **AI provider** | not an actor: answers are attributed to the asked agent, or `agent:ai` | — | serve.rs:623 |

The 15 personas are listed in mesh.rs:31-47: programmer, refactorisation, artist, logician, security, redteam, mathematician, design, uiux, ai, datascience, optimization, efficiency, network, tuning. Only **programmer, refactorisation, logician, security, efficiency, uiux, datascience, optimization** ever act in pipelines (flow.rs:57-95), plus **network, uiux, ai** as system addressees. **Artist, red team, mathematician, design and tuning never send an event today.**

## 5. Views → endpoints they read

| View | Reads | Writes |
|---|---|---|
| Shell (core/boot) | `/api/state`, `/api/graph` (every 15 s), `/api/overview` (every 1.5 s) | `/api/telemetry` (every 3 s) |
| Control | overview, graph | `/api/runs` |
| Swarm | overview, `/api/mesh?after=0`, `/api/run?id` | `/api/runs`, `/api/runs/cancel` |
| Graph | `/api/graph`, `/api/graph/matrix`, `/api/graph/access`, `/api/graph/path` | `/api/graph/entity`, `/delete`, `/link`, `/unlink` |
| Studio | `/api/projects`, `/api/procs`, `/api/project/changes`, inspector postMessage | `/api/procs`, `/api/procs/stop`, `/api/preview`, `/api/snap`, `/api/prompt`, `/api/prompt/ask` |
| Files | `/api/node`, `/api/search` | — |
| Docs | `/api/search?q=ext:md`, `/api/file` | — |
| Telemetry | `/api/telemetry`, `/api/mesh?after=0`, state | — |
| Settings | `/api/state`, `/api/team` | `/api/user`, `/api/graph/entity`, `/api/ai/config` |
| Spatial (being removed) | `/api/scene/frame` | `/api/scene/input` |
| Calendar *(CAL)* | `/api/schedule` | `/api/plan`, `/api/plan/delete`, `/api/agent/model` |
| Studio tabs and recipients *(INK)* | `/api/prompts`, `/api/prompts/image`, `/api/learn`, `/api/schedule` (models) | `/api/prompts/delete`, `/api/prompt` `also`, `/api/prompt/ask {agents}` |
| Settings plans/usage/learning *(SET)* | `/api/usage`, `/api/learn` | `/api/subscription`, `/api/learn`, `/api/agent/model` |
| SceneWidget *(FABRIC)* | `/api/scene/frame?wid&view&tab` | `/api/scene/input {wid, view, tab, ops}` |

## 6. Flow gaps found while mapping

1. **Native crew is mute on the mesh.** Team-channel messages, order fires and 🤖 replies never become mesh events, so the floor, feed, Flow map and learn profile cannot see them. Proposal: mirror `ws.messages` and order fires as `agent:ws-* → …` events in `pump()`.
2. **Crew agents enter the graph only at boot and after software detection** (serve.rs:413, 517). Agents created in the native Team view while the core runs stay invisible to Graph and Calendar until a restart.
3. **Telemetry is not persisted** (RAM ring of 2000). "Views ordered by use" and the 3-click audit restart from zero, and old reach records are evicted by clicks. Proposal: `telemetry.jsonl`, or fold the counts into `learn.jsonl`.
4. **`usage.jsonl` counts only Studio asks** (`record_usage` is called only from `on_ai`, serve.rs:622). Native Search ✨ Ask AI, Team 🤖 Reply and "ask AI" orders spend tokens that never appear in Settings › usage. The token calendar in Telemetry reads `payload.tokens` from mesh events, which is yet another source.
5. **Learned rules reach only `/api/prompt` bundles.** `prompt_block` is built for the primary `to` (serve.rs:1515). Extra `also` recipients and per-agent asks reuse that same block. Native order AI calls get none.
6. **Scene widgets share one App.** Each `wid` keeps a framebuffer, but `pin_view` dispatches `View=` / `TeamTab=` on the single App for every frame (ext.rs:87-100). Two widgets showing different views will flip the global view each frame, and selection and camera are shared.
7. **Two run stores.** Live runs are in RAM (the last 30, with tails) and finished runs are in `runs.jsonl` (no tails). `/api/run?id` only knows RAM runs, so a calendar item for an old run cannot open its log.
8. **Mesh ring 2000.** `/api/learn` recipients and words are computed from the ring, not the whole log, so the learned default recipient drifts as old events fall off.
