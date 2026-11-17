# .md drift audit (wave 5, MAP lane)

This audit compares every `.md` in the repo with the code on disk. Each entry gives the `file:line` that is stale or contradicts the code, the correct statement, and the evidence.

Test counts below come from counting `#[test]` in the source, **not from running `cargo test`**: the MAP lane has no shell.

Docs audited:

- README.md
- docs/DESIGN.md
- docs/PHASE1_EXECUTION_PLAN.md
- docs/PHASE2_3_GAUNTLET.md
- docs/PHASE3_5_TEAM_AND_SHARES.md
- docs/PHASE3_6_ORDERS_AND_DISKS.md
- docs/PHASE4_UNIFIED_APP.md
- docs/wave5/BRIEF.md
- docs/wave5/CONTRACT.md
- new this wave: docs/INTERACTIONS.md, docs/FLOWS.md

## 0. Blocker found while auditing

- **src/serve.rs:49-67 `ASSETS`** `include_str!`s eight web files that are **not on disk**: `calendar.css`, `studio.css`, `nav.css`, `settings.css`, `scene.js`, `chips.js`, `calendar.js` and `settings.js`. Until the lanes land them (or stubs are added), `cargo build` fails. `index.html` does not load them yet either: index.html:10 has only `app.css`, and index.html:40-46 still uses the old script list.

## 1. README.md

| Line | Stale / wrong | Correct statement | Evidence |
|---|---|---|---|
| 22 | "104 unit tests + 8 Gauntlet suites + 7 core tests" | 111 unit tests in `src/` (+4 schedule, +3 learn), 8 Gauntlet, 7 core | `#[test]` count: src 111, tests/gauntlet.rs 8, tests/serve.rs 7 |
| 34-37 | The data dir "holds config.json (0600) and document.txt" | It also holds the files listed below | serve.rs:412-433, 1482, 301-312, 382; config.rs:41-44 |
| 39-47 | The "Using it (mouse only)" gestures read as the app's gestures | They describe the **native** views (Globe, Circles, …), which now appear inside the web window. The web UI gestures are in docs/INTERACTIONS.md | webview.rs, views.js:126-177 |
| 53 | "🕐 Team (or click the clock)" | True in the classic window only. The web top-bar clock is not clickable | core.js:270 |
| 80-113 | The Layout is missing the wave-5 modules | Add `schedule.rs` (calendar items), `learn.rs` (owner profile), `serve/ext.rs` (calendar, learning, usage, captures, per-widget scenes) | src/ tree |
| 108 | `web/` "(core, control, swarm, graph, studio, views, boot + inspector), compiled in" | Add `panzoom.js` and the wave-5 assets. `ZORGANIC_WEB_DIR=…/web` serves them from disk without a rebuild | serve.rs:680-689 |
| 112 | `docs/` "Phase 1 execution plan, Gauntlet record, frames" | Also DESIGN, PHASE4, INTERACTIONS, FLOWS and wave5/ | docs/ |
| 116 | The Gauntlet record links stop at Phase 3.6 | Add Phase 4 (it is linked only at line 30) | — |

The data-dir files to list at README:34-37:

- `workspace.json` and `harness.json`;
- `graph.json`;
- `mesh.jsonl`, `runs.jsonl`, `plans.jsonl`, `learn.jsonl` and `usage.jsonl`;
- `prompts/<stamp>/`;
- `core.lock` and `core.url`.

## 2. docs/DESIGN.md

| Line | Stale / wrong | Correct statement | Evidence |
|---|---|---|---|
| 7 | "The palette is declared once in Rust (`serve::PALETTE`) … Nothing below the root hard-codes a functional colour." | `PALETTE` has 5 entries (primary, secondary, cyan, amber, emerald). The hard-coded ones are listed below | serve.rs:76; app.css:7, 9 |
| 9-16 | The token table has no rights colour | Add `--rel` `#A78BFA` = **rights** (grants, admin cells, rights edges) | app.css:9, 199-233; CONTRACT:18 |
| 13 | cyan = "live: running, streaming, **selected**" | **Contradicts CONTRACT:19.** Selection, focus and primary buttons are neutral (`--fg`). Cyan = live/running only. The code is mostly neutral (`.gnode.sel` app.css:210, pressed chips :53), with cyan leftovers listed in INTERACTIONS §3 (C5-C7) | CONTRACT:14, 19 |
| 16 | red "failed (status chips and borders only)" | Red also marks failed edges, packets and table rows | app.css:146, 148, 171 |
| 41 | Identity hues "avoid cyan, amber and emerald" | They must also avoid red (~350) and lilac (~255). The two collisions are listed below | core.js:81, 129; app.css:8 |
| 42 | The status chip list is incomplete | Also `▶ running`, `… pending`, `… queued`, `■ cancelled`, `• info` | core.js:133 |
| 44 | Latest strip = "the newest event as one sentence" | While a run is active it shows **NOW** (running step, elapsed, step x/N, WHERE, WHY) and refreshes every 1 s. Otherwise it shows LATEST | core.js:160-180, 269 |
| 47-52 | Motion has no navigation section | Add `Z.panzoom`: drag/space-drag pans, wheel pans, ⌘/ctrl-wheel and pinch zoom at the cursor, double-click zooms (shift = out), `0` resets, `+`/`−` (hover). Plus the zoom control | panzoom.js:1-99 |
| 54-60 | The rules of thumb are missing the wave-5 rules | Add: "every clickable thing looks clickable (border/shade/hover/focus)", "destructive actions need a second click", "every drag surface uses `Z.panzoom`" | CONTRACT:23-26 |
| — | No note on markers | Document "now marker / today = cyan" and "in-flight packet = cyan", or change them | app.css:147, 288 |

The hard-coded functional colours that contradict DESIGN:7:

- `--red` and `--rel` in app.css;
- hex values in studio.js:9 and :157;
- inspector.css:15 and :19;
- the hues 160 and 188 in views.js:61.

The identity-hue collisions (DESIGN:41):

- `ID_HUES` 245, 265 and 275, and `--me-hue` 265, sit next to `--rel`;
- the system actor is drawn at hue 188, which is cyan.

## 3. docs/PHASE4_UNIFIED_APP.md

| Line | Stale / wrong | Correct statement | Evidence |
|---|---|---|---|
| 16 | The native views are streamed into "`Spatial` view, `/api/scene/frame`…" | The Spatial tab is being removed. `Z.SceneWidget` embeds native views in Files, Control and Calendar. Each embed passes `wid` (its own framebuffer), plus `view` and `tab`. **The App state (view, selection, camera) is still shared by all embeds** | BRIEF:4; CONTRACT:110-111, 131; serve.rs:1580-1616; ext.rs:87-100 |
| 28 | `serve.rs` role | Add `serve/ext.rs`: schedule/plans/models, learning, usage/subscriptions, saved captures, multi-agent asks | ext.rs:1-4 |
| 30 | The `web/*.js` list | Add `panzoom.js` (landed) and the wave-5 assets; the Spatial view is removed from views.js | CONTRACT:115 |
| 36-43 | Step actions say `deno task check / lint / test` | Each falls back to `deno check`, `deno lint` or `deno test --allow-read` when the task is missing. cargo and npm get their own pipelines | flow.rs:57-95 |
| 36-43 | The "Hands off to, because" column gives the **next** step's reason | The hand-off event carries the **current** step's `why`. For example, Programmer → Refactor says "type errors break every later step, so the cheapest gate runs first" | flow.rs:63, 574 |
| 41 | UI/UX "HTTP probe of the running preview" | It is **skipped** unless the preview belongs to the same project | flow.rs:503-506; serve.rs:1302-1305 |
| 53 | Save & send writes `prompt.md`, `shot.png` and `annotated.png` | See the list below | serve.rs:1515, 1524-1535; ext.rs:564-613; studio.js:237 |
| 54 | "Pick two captures to see a pixel diff" | Still true (in-memory history, at most 12). Saved bundles get list/image/delete endpoints | ext.rs:505-561 |
| 68 | Token calendar "fills from events carrying `tokens`" | AI answers now carry **estimated** tokens (serve.rs:631). The authoritative source is `/api/usage` (`usage.jsonl`, ext.rs:311-450) | — |
| 71 | "local neural training on telemetry: not built (telemetry is collected; no training)" | Still no training. A **rule-based owner profile** exists (learn.rs) | learn.rs:77-145 |
| — | No calendar, learning or consumption sections | Point to CONTRACT.md and FLOWS.md | — |

The missing parts of the Save & send description (PHASE4:53):

- `recipients.txt` and a "Learned from the owner" rules block;
- extra recipients via `also`;
- ✨ Ask AI now takes `{dir, agents}`, and each agent answers with **its own** model, written to `answer-<agent>.md` and logged in `usage.jsonl`;
- the Studio UI still sends only `{dir}` (in progress, INK).

The rule-based owner profile (PHASE4:71) covers:

- the default recipient;
- frequent words;
- agent scores;
- views by use;
- standing rules and corrections injected into new prompts.

## 4. docs/PHASE1_EXECUTION_PLAN.md, docs/PHASE2_3_GAUNTLET.md

These are historical gate records. They are correct as records; only one item has been superseded.

- **PHASE2_3:76** "globe is capped at 600 nodes" was superseded by PHASE3_5:65 (the 400 largest, with a cached layout). Add "(superseded in 3.5)".
- PHASE1 and PHASE2_3 test and allocation numbers are point-in-time. Label them "at gate time" so they are not read as current.

## 5. docs/PHASE3_5_TEAM_AND_SHARES.md

| Line | Note | Correct statement |
|---|---|---|
| 3 | "67 unit tests" | A historical gate number (111 now) |
| 15 | "The toolbar clock opens the Team view in one click" | Native window only. The web clock is inert (core.js:270) |
| 21 | Team channel "Agents discuss" | Channel messages stay in `workspace.json` and **never reach the mesh**, so the web feed, floor and learn profile do not see them (FLOWS §6.1) |

## 6. docs/PHASE3_6_ORDERS_AND_DISKS.md

| Line | Note | Correct statement |
|---|---|---|
| 46-53 | "How orders are visible" covers the native views only | Orders also appear in the web Calendar as `kind:"order"` items, through `/api/schedule` (ext.rs:126-137). The crew agent id there is `agent:ws-<name>` |
| 59 | "The order is posted in the channel" | The channel only; no mesh event (FLOWS §6.1) |
| 65 | "ask AI discloses only paths the agent can read" | These calls are **not** counted in `usage.jsonl` (record_usage is Studio-only, serve.rs:622) |

## 7. docs/wave5/BRIEF.md

| Line | Stale / wrong | Correct statement | Evidence |
|---|---|---|---|
| 24-35 | "Pending (blocked …): these `src/serve.rs` changes are written but not applied" | **Applied** (evidence below). Only the *web assets* are still missing, and they break the build (§0) | — |
| 58-66 | "Superseded lane table" | It conflicts with the live table: NAV owning `panzoom.js` vs parent-owned (line 56); FABRIC embedding "in Calendar" vs "Files and Control". Delete it, or mark every row void | — |

Where the BRIEF:24-35 changes landed:

- routes: serve.rs:727-738;
- `runs.jsonl` gets `run` with its steps: serve.rs:606;
- `past`, `plans`, `feedback`, `usage`, and `scenes` per wid: serve.rs:107-133, 430-433;
- `ZORGANIC_WEB_DIR`: serve.rs:680-689;
- the learned-rules block: serve.rs:1515.

## 8. docs/wave5/CONTRACT.md

| Line | Stale / incomplete | Correct statement | Evidence |
|---|---|---|---|
| 19 | "selection and primary buttons are neutral" | Correct, but DESIGN.md:13 says cyan = selected. Pick one; this audit recommends CONTRACT's rule | — |
| 60 | `Z.state` contents | Also `version`, `native`, `preview_port`, `index{items, pending, busy, storages}` and `uptime_s`. `security` also has `persist` and `secret_shield_hook` | serve.rs:746-800 |
| 61 | `Z.overview` contents | Also `now` and `last_seq` (used for `changed`, core.js:259) | serve.rs:803-821 |
| 70 | `Z.panzoom` | `destroy()` removes only wheel, pointerdown and key listeners. pointermove, up, cancel, click and dblclick stay attached, so do not reuse a destroyed element | panzoom.js:78-81 |
| 84 | Plan validation "title 1–160, 1–1440 minutes" | Also: `start` within the last 7 days and the next 366 days; `why` ≤ 240 characters; the agent must exist and the user must be owner/admin or hold A | schedule.rs:121-135; ext.rs:193-199 |
| 93 | Learn POST | `note` ≤ 400 characters; the `agent` must be a persona or a graph entity; the event goes to `*` when `agent` is empty | learn.rs:52-62; ext.rs:289-305 |
| 104 | Subscription POST | String values ≤ 80 characters, `status` ≤ 40; numbers must be finite and ≥ 0 | ext.rs:462-482 |
| 110-111 | "Each `wid` keeps its own framebuffer" | True, but **view, tab and selection live on one shared App**. `pin_view` re-dispatches `View=` per request, so two widgets with different views fight. At most 8 widgets; a 9th clears all | ext.rs:87-100; serve.rs:1585-1589 |
| 112 | Existing endpoints list | Also `POST /api/user`, `POST /api/runs/cancel`, `POST /api/procs/stop`, `GET /api/graph/matrix\|access\|path` | serve.rs:704-719 |
| 114-117 | Load order and CSS | Not yet true on disk (index.html:10, 40-46): in progress (STYLE) | — |
| 119-131 | Rail with keys 1–9 | Not yet true on disk (index.html:16-25, core.js:223 still has `spatial`): in progress (STYLE) | — |

## 9. Missing docs

1. **API reference** for every route (serve.rs:679-738), with bodies, errors and rights checks. CONTRACT covers only the wave-5 routes.
2. **Data-dir formats and retention.** The schema of each `.jsonl`, the `prompts/` layout, what is RAM-only (telemetry, live runs, logs), and how to reset learning or plans. FLOWS.md §2 is a start.
3. **Web core security model** in one place:
   - token and Host guards;
   - CSP and its `frame-src` for the preview;
   - the separate preview origin;
   - postMessage origin checks on both sides;
   - Keychain-only keys;
   - the may_edit / owner / admin rules per route.
4. **Web UI user guide**: gestures per view. README covers only the native views. INTERACTIONS.md is an inventory, not a guide.
5. **Learning**: what is learned, from which events (`how` starting with `inspector`/`composer`), where it is used, and its limits (mesh ring 2000, RAM telemetry).
6. **Calendar semantics**:
   - item kinds;
   - statuses `done?` and `running?` for plans;
   - `estimated` and `typical_secs`;
   - the 30 s default;
   - the 62-day window;
   - the crew `parent` hierarchy.
7. **Persona roster**: the 15 personas, their disciplines, which ones act in pipelines (8) and which never emit an event yet (artist, red team, mathematician, design, tuning).
8. **QA protocol for agent journeys and votes** (BRIEF items 8 and 16): the journey format, click-ability photos, the per-question confidence scale, ring review and the DOM-truth judge.
9. **Phase 4 / wave 5 gate record**, with measured test counts and **web UI frames**. `docs/frames/` has only native frames 12-35 and phase1.
10. **CHANGELOG** linking each wave to its docs.
