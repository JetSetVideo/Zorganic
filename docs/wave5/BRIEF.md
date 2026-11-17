# Wave 5 — one fabric, calendar, navigation, studio ink, learning

## The ask, decoded (voice transcription)
1. "special tab" = the **Spatial** tab. It must stop being a separate tab. Its native views (Globe, Circles, Team spheres, native Calendar/Orders/Channel) become **reusable components** embedded where they belong: Files, Swarm/Team and Calendar.
2. A **Calendar** that shows, per agent and sub-agent:
   - which **model** it uses (editable)
   - what it **did**, what it is **doing** and what it **plans** to do (pipeline steps with real or estimated times, native orders, plans the owner adds)
3. **Mouse/trackpad navigation**: drag to pan; wheel or pinch to zoom on the swarm floor, the graph map and the calendar. Agents and **sub-agents** (native crew hierarchy) are visible.
4. **Studio ink**:
   - draw and **erase** on the live preview *before* capture and on captures *after*
   - notes/labels on pictures that feed the agents
5. **Inspect tags as small hoverable chips inside the prompt** (Cursor-style @-mentions) instead of a big list.
6. **The system learns from the owner**: feedback (👍 / 👎 / correction / standing rule) on any event, learned default recipient, rules injected into every prompt, and views ordered by use.
7. Keep working on **colour codes** and **all interactions between components**: an interaction inventory (component × interaction), with the missing ones checked.
8. Agents behave like **real users** (mouse + keyboard), photograph where they can and cannot click, and **vote** on processes. The vote is ring-reviewed and judged against DOM truth.
9. "all the MD5s" = all the **.md docs**: keep them in sync with what the code does.
10. **Information flow**: where each piece of information comes from, where it goes, and who talks to whom (a flow map).

## Landed foundation (parent)
- `src/schedule.rs`, pure, 4 tests: `Item`, `RunRec/StepRec`, `Plan` (+ validate, fold_plans), `OrderRec`, `typical_secs`, `build(...)`.
- `src/learn.rs`, pure, 3 tests: `Feedback` (+ validate), `profile(user, events, feedback, reach)`, `prompt_block(feedback, to)`.
- Snapshot: `~/Zorganic-snapshots/zorganic-pre-wave5-20261106-2247.tgz`.

## Pending (blocked this turn: the edit script's approval prompt timed out)
These `src/serve.rs` changes are written but not applied:
- Run records with steps go into `runs.jsonl` (`"run"`), plus `past`, `plans`, `feedback` and `scenes` (one Gfx per widget id).
- Routes:
  - `GET /api/schedule?from&to`
  - `POST /api/plan`, `POST /api/plan/delete`
  - `POST /api/agent/model`
  - `GET|POST /api/learn`
- `GET /api/scene/frame?wid&view&tab` (per-widget native view) and `POST /api/scene/input {wid, view, ops}`.
- `ZORGANIC_WEB_DIR` to serve `web/` from disk, so lanes can edit and reload without a rebuild.
- New assets: `calendar.css`, `studio.css`, `nav.css`, `panzoom.js`, `scene.js`, `chips.js`, `calendar.js`.
- The prompt bundle gains the learned-rules block.

## Added by the owner's next message
11. Studio: **delete** button for captures (local and saved bundles).
12. Write/draw on captures inside the **same window, in browser-like tabs** (one tab per capture).
13. Choose **which agents** receive a capture. Each answers with **its decided AI model**.
14. Settings: **details of my plans** (subscriptions: plan, cost, limits, renewal) and **consumption so far** (AI calls/tokens, compute seconds, storage). Settings become **navigable** (section nav + search).
15. **Background shades, textures and borders** so interactive things look interactive.
16. Analyse screenshots with a **swarm using the rigorous prompt style** of rounds 1–3: blind, per-question confidence, against DOM truth.

## Lanes (disjoint ownership; parent owns `src/**`, docs/wave5/BRIEF.md, CONTRACT.md)
| Lane | Owns | Builds |
|---|---|---|
| CAL | `web/calendar.js`, `web/calendar.css` | Calendar view and a reusable `Z.Timeline`: agent/sub-agent rows, model column (editable), done/running/planned items, now-line, drag-to-plan, pan/zoom |
| INK | `web/studio.js`, `web/chips.js`, `web/studio.css`, `web/inspector.js` | Capture tabs (draw/erase/text notes, delete), live-preview ink overlay, saved bundles, recipients with their models, chip prompt editor |
| SET | `web/settings.js`, `web/settings.css` | Navigable Settings: you & variant, plans & usage, models, AI, learning, hardware, boundaries, security |
| FABRIC | `web/scene.js`, `web/views.js`, `web/control.js` | `Z.SceneWidget`; native views embedded in Files and Control; Spatial and Settings removed from views.js |
| NAV | `web/swarm.js`, `web/graph.js`, `web/nav.css` | Pan/zoom floor and graph, sub-agents, Flow (who→whom) tab |
| STYLE | `web/app.css`, `web/core.js`, `web/index.html` | Interactive surfaces (shades/textures/borders/states), rail, load order, feedback buttons on W-cards |
| MAP | `docs/INTERACTIONS.md`, `docs/FLOWS.md`, `docs/wave5/DOCS-AUDIT.md` | Interaction inventory + missing list, colour audit, data-flow map, .md drift |

(`web/panzoom.js` is landed by the parent; read-only for lanes.)

## Superseded lane table
| Lane | Owns | Builds |
|---|---|---|
| CAL | `web/calendar.js`, `web/calendar.css` | Calendar view and a reusable `Z.Timeline`: agent/sub-agent rows, model column (editable), done/running/planned items, now-line, drag-to-plan, pan/zoom |
| INK | `web/studio.js`, `web/chips.js`, `web/studio.css`, `web/inspector.js` | Draw/erase overlay on the live preview, captures with notes, chip prompt editor (hover cards), learned default recipient |
| FABRIC | `web/scene.js`, `web/views.js`, `web/control.js` | `Z.SceneWidget` (native view in any panel), embedded in Files / Control / Calendar; the Spatial tab removed |
| NAV | `web/panzoom.js`, `web/nav.css`, `web/swarm.js`, `web/graph.js` | Pan/zoom on the floor and the graph; sub-agents on the floor; a Flow (who→whom) map |
| MAP | `docs/INTERACTIONS.md`, `docs/FLOWS.md`, `docs/wave5/DOCS-AUDIT.md` | Interaction inventory, colour audit, data-flow map, .md drift list (read-only on code) |
| QA ×2 (next wave) | `artifacts/wave5/qa-*` | Real-user mouse/keyboard journeys, click-ability photos, votes, ring review against DOM truth |
