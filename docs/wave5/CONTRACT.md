# Wave 5 contract: what every lane codes against

All UI is plain browser JS: no build step, no imports, no remote code. Each file is an IIFE that registers on the global `Z`.

## Rules
- **CSP** is `script-src 'self'; style-src 'self'`:
  - no inline `<script>`, no `onclick=""` attributes, no `style=""` attributes in HTML strings;
  - styles go in your own CSS file, or through CSSOM (`el.style.x = …`; `Z.h(tag, {style:'a:b'})` sets `el.style.cssText`, which is allowed).
- **Never `innerHTML`** with data. Build DOM with `Z.h(tag, attrs, ...children)`.
  - Attributes `on<event>` take functions.
  - `text:` sets `textContent`.
  - SVG tags use the `svg:` prefix (`Z.h('svg:circle', …)`).
- **Colour meaning never changes** (docs/DESIGN.md). Use CSS variables:
  - `--cyan`: live/running only
  - `--amber`: warning/attention/annotation
  - `--emerald`: success
  - `--red`: failure
  - `--rel` (#A78BFA): rights
  - selection and primary buttons are neutral (`--fg`)
  - surfaces: `--bg --well --plane --card --line --fg --fg2 --fg3`
  - depth classes: `.well` (recessed parent), `.plane` (floating sibling), `.card` (child)
- **Every datum sits next to its question.** Use the micro-label `h('span',{class:'wl',text:'WHO'})` and the W-grammar components below.
- **Mouse first.**
  - Every clickable thing looks clickable (border/shade/hover/focus state).
  - Every drag surface uses `Z.panzoom`.
  - Every destructive action asks for a second click ("Click again to delete").
- **Write only your own files** (lane table in BRIEF.md). For other files, write proposals to `docs/wave5/proposals-<lane>.md` with exact anchor → replacement.
- **No shell commands.** Use `write_file` / `patch`. The parent builds and tests. Keep each file ≤ ~900 lines and write early (first file within 10 tool calls).

## Already available on `Z` (web/core.js; don't redefine)

**DOM and helpers**
- `Z.h`, `Z.$`, `Z.$$`
- `Z.api(path, body?)`: GET when body is undefined, POST JSON otherwise. Returns parsed JSON or an ArrayBuffer, and throws `Error(message)` on non-2xx.

**Formatting**
- `Z.num`, `Z.bytes`, `Z.pct`
- `Z.secs(ms)`, `Z.clock(iso|ms)`, `Z.ago(unix|iso)`
- `Z.place(path)` turns `/Users/x/` into `~/`.

**Identity**
- `Z.hueOf(id)`, `Z.kindOf(id)`, `Z.nameOf(id)`, `Z.fullNameOf(id)`, `Z.monogram(name)`
- `Z.glyph(kind, label, hue, size, extraAttrs)`: SVG; the shape follows the kind:
  - user ●, agent ⬡, team ◎, device ■, software ◆, service pill, project folder, storage cylinder
- `Z.actor(id, {size})`: glyph plus name.

**Status and W-grammar**
- `Z.statusChip(status)`: ok, start, running, warn, error, denied, skipped, pending, queued, info, cancelled.
- `Z.wcard(event, {compact})`, `Z.sentence(event)`
- `Z.tally(run)`, `Z.tallyText(t)`

**Layout and tracking**
- `Z.panel(title, cls, ...kids)`, `Z.empty(text)`, `Z.tip(el, textOrFn)`
- `Z.status(text, cls)`: top-right pill; cls is `ok`, `warn`, `live` or `''`.
- `Z.track(kind, path, fn, ms)`: telemetry. Use `Z.track('reach', '<view>/<place>')` when the user reaches a place.

**Views and state**
- `Z.register(id, {title, render, leave?})`, `Z.go(id)`
- `Z.view`: current id.
- `Z.state`: `/api/state`, containing `root.palette`, `user`, `users`, `ai {provider, provider_id, model, key_in_keychain}`, `security` and `hardware`.
- `Z.overview` (`/api/overview`, refreshed every 1.5 s): `{runs, procs, preview, activity, agents, events (newest first), counts, relations, index_items, user}`.
- `Z.graph` (`/api/graph`: `{entities, edges, rels, kinds, user}`) and `Z.entities` (Map id→entity).
- `Z.personas`: Map id→activity, holding `{id, name, short, focus, discipline, sent, received, errors, last}`.
- `Z.hooks.push(fn(overview, changed))`: called after every poll.
- `Z.refreshGraph()`, `Z.refreshState()`, `Z.poll()`
- `Z.verify(projectId)`, `Z.defaultProject()`, `Z.previewPort`
- `Z.Floor` (swarm.js): the animated swarm floor class (owned by NAV).

**Navigation (web/panzoom.js, landed)**
- `Z.panzoom(el, {min, max, axis:'xy'|'x'|'y', wheelPans:true, ignore:selector, dragTarget(e)→bool, onChange({x,y,k})})` returns `{state, set(x,y,k), zoomAt(cx,cy,f), reset(), destroy()}`.
- `Z.zoomControl(pz, hostEl)` returns an element with `.update(state)`; the caller calls `ctl.update(s)` from `onChange`.

## New server endpoints (src/serve/ext.rs, landed)

- **`GET /api/schedule?from=<unix>&to=<unix>`** (default ±24 h; max 62 days) returns:
  ```
  {now, from, to,
   agents: [{id, name, short, kind:'swarm'|'crew', discipline, focus, parent|null, team|null, model, model_source:'assigned'|'default', status}],
   items:  [{agent, kind:'run_step'|'order'|'plan', title, project, start, end, status:'done'|'running'|'planned'|'failed'|'skipped'|'denied'|'done?'|'running?', estimated:bool, why, how, source}],
   plans:  [{id, agent, title, project, start, minutes, why, by, created}],
   models: [string]}
  ```
  `model` "none — runs commands only" means the agent never calls an LLM. Crew agents nest under `parent` (sub-agents).
- **`POST /api/plan {id?, agent, title, start, minutes, why, project?}`** returns the plan. Validated: title 1–160 characters, 1–1440 minutes.
- **`POST /api/plan/delete {id}`**
- **`POST /api/agent/model {agent, model}`** (empty model resets to default) returns `{model, model_source}`.
- **`GET /api/learn`** returns:
  ```
  {user, sent, default_recipient|null,
   recipients: [[agent, n]], words: [[w, n]], agent_scores: [[agent, score]], views: [[view, n]],
   rules: [{agent, note, t}], corrections: [...], feedback_count}
  ```
- **`POST /api/learn {agent?, seq?, verdict:'up'|'down'|'correct'|'rule', note?}`** returns the profile. `correct` and `rule` need a note.
- **`GET /api/usage`** returns:
  ```
  {now,
   ai: {calls, failed, tokens, tokens_today, tokens_month, estimated:true, budget_daily, budget_monthly,
        by_model: [{model, calls, tokens}], by_agent: [{agent, calls, tokens}], by_day: [{day, calls, tokens}],
        recent: [{t, agent, provider, model, tokens_in, tokens_out, estimated, ms, ok, bundle}]},
   compute: {runs, seconds, by_project: [{project, count, seconds}], by_agent: [{agent, count, seconds}], dev_servers},
   storage: {data_dir, data_bytes, data_files, prompts_bytes, prompts_files, mesh_bytes, index_items},
   subscriptions: [{id, name, status, prov:'declared'|'user'|…, note, plan, monthly_cost, currency, token_limit_month, renews_day, tokens_this_month}]}
  ```
- **`POST /api/subscription {id, plan?, monthly_cost?, currency?, token_limit_month?, renews_day?, status?}`**: owner only. `null` clears a field.
- **`GET /api/prompts`** returns `[{dir, name, title, to:[agents], images:['shot.png'|'annotated.png'], answers:['answer-agent-x.md'], bytes, t}]`, newest first.
- **`GET /api/prompts/image?dir=<dir or name>&f=shot.png|annotated.png`** returns the PNG bytes (usable as `<img src>`, same origin).
- **`POST /api/prompts/delete {dir}`** deletes the bundle folder.
- **`POST /api/prompt`**: unchanged, plus `also: [agentIds]` for extra recipients (each gets an event).
- **`POST /api/prompt/ask {dir, agents:[ids]}`**: each agent answers with its own model and writes `answer-<agent>.md`; events arrive in the feed. 412 if AI is offline, no key is set, or the agents have no model.
- **`GET /api/scene/frame?wid=<id>&view=globe|circles|carousel|list|grid|sets|team|notes&tab=calendar|orders|channel&w&h&s`** returns raw RGBA (`X-Scene-Size: WxH`, `X-Scene-Animating: 0|1`). Each `wid` keeps its own framebuffer.
- **`POST /api/scene/input {wid, view?, tab?, ops:[…]}`**: ops are the same as before (move/down/drag/up/scroll/key/text/shortcut/back).
- Existing endpoints are unchanged: `/api/state`, `/api/overview`, `/api/mesh`, `/api/graph*`, `/api/runs`, `/api/run?id`, `/api/procs`, `/api/preview`, `/api/snap`, `/api/projects`, `/api/project/changes`, `/api/ai/config`, `/api/team`, `/api/node`, `/api/search`, `/api/file`, `/api/telemetry`.

## Load order (index.html, STYLE lane)
`core.js → panzoom.js → chips.js → scene.js → control.js → swarm.js → graph.js → studio.js → calendar.js → views.js → settings.js → boot.js`

CSS: `app.css`, `nav.css`, `calendar.css`, `studio.css`, `settings.css`.

## Rail (STYLE lane)
In this order, with keys 1–9:
1. Control
2. Swarm
3. Calendar
4. Graph
5. Studio
6. Files
7. Docs
8. Telemetry
9. Settings

The **Spatial** tab is removed; its native views live inside Files, Control and Calendar through `Z.SceneWidget` (FABRIC).
