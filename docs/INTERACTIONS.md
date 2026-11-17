# Interaction inventory (wave 5, MAP lane)

This is a snapshot of the code **as it is on disk now**, read without running it. Several lanes are rewriting web files at the same time, so read every status in that light:

- **impl `file:line`**: the code exists at that line now.
- **in progress (LANE)**: docs/wave5/BRIEF.md gives this to a lane, and the lane's file has not landed yet. On disk, `calendar.js`, `scene.js`, `chips.js`, `settings.js`, `nav.css`, `calendar.css`, `studio.css` and `settings.css` do **not** exist yet.
- **MISSING**: no code does it, and no lane owns it.

Some abbreviations recur. "Reads" names the endpoint a component reads its data from. "Writes" names the endpoint it posts to, or the mesh event the server emits in return (`from→to · status`). "Poll" means `Z.poll`, which fetches `/api/overview` every 1.5 s (boot.js:13).

Gesture columns: **C** click · **DC** double-click · **D** drag · **W** wheel/pinch · **H** hover · **K** keyboard · **RC** right-click.

---

## 1. Component inventory

### 1.1 Shell

| Component | Gesture | What it does | Reads | Writes / event | Feedback | Status |
|---|---|---|---|---|---|---|
| Rail button | C | `Z.go(view)` | — | telemetry `reach` | `aria-current` inset bar | impl core.js:222, 210-221 |
| Rail | K 1–9 | switches view by key | — | telemetry `reach` | same | impl core.js:223-228. The key order is still the old one (`…files, spatial, docs…`); CONTRACT wants Control·Swarm·Calendar·Graph·Studio·Files·Docs·Telemetry·Settings: in progress (STYLE) |
| Rail | H | background turns to `--plane` | — | — | colour | impl app.css:69 |
| Rail order by use | — | sort the rail by learned `views` | `/api/learn` | — | — | MISSING (the server is ready: learn.rs:107-115) |
| Spatial tab | C | the native views tab | — | — | — | impl index.html:21; being removed: in progress (FABRIC + STYLE) |
| Top bar · WHERE title | — | view title | — | — | — | impl core.js:215 (no interaction) |
| Top bar · WHO `#me` | C | nothing. It is a `<button>` with `cursor:default` | `/api/state` | — | tooltip with name, role and theme | MISSING action (should open Settings › You); core.js:236-239, app.css:77 |
| Top bar · WHEN clock | C | nothing | — | — | ticks every 1 s | impl core.js:270. Click → Calendar is MISSING |
| Top bar · status pill | — | global status text | poll | — | `ok/warn/live` colour | impl core.js:74, 264-267. Click → open the cause is MISSING |
| Top bar · `#top-extra` | — | per-view slot (tabs, project select, verify) | — | — | — | impl core.js:216 |
| Latest strip `#wstrip` | — | shows the NOW running step, else the LATEST event | poll | — | refreshes every 1 s while a run is active | impl core.js:160-180, 269 |
| Latest strip | C / H | — | — | — | — | MISSING. A click should open the run/step or the event |
| Tooltip `#tip` | H | follows the cursor | — | — | — | impl core.js:272-276 |
| Global | C (any) | click-depth counter and telemetry | — | `POST /api/telemetry` every 3 s | — | impl core.js:184-206 |
| Token expiry | — | 403 "token" → reload once | — | — | pill "core restarted" | impl core.js:55-58 |

### 1.2 W-grammar primitives (used everywhere)

| Component | Gesture | What it does | Status |
|---|---|---|---|
| W-card `Z.wcard` | C | nothing: no handler, no cursor | MISSING. A click should open Swarm › Details on that `seq` (run events → Pipelines run/step); core.js:137-148 |
| W-card | 👍 / 👎 / correct / rule | feedback, `POST /api/learn {agent, seq, verdict, note}` | in progress (STYLE). The server is ready: ext.rs:277-307, event `owner→agent·info` |
| W-card | H | nothing (only the `WHEN` title shows the ISO time) | partial, core.js:143 |
| Actor chip `Z.actor` | H | native `title` (full name · id) | impl core.js:128 |
| Actor chip | C | nothing | MISSING. A click should focus the actor: a persona → Swarm focus, an entity → Graph select |
| Status chip | — | symbol + word + colour | impl core.js:133-134 (no interaction) |

### 1.3 Control room (`control.js`)

| Component | Gesture | What it does | Reads | Writes | Feedback | Status |
|---|---|---|---|---|---|---|
| NOW banner | — | running step, or the last run with its tally | poll | — | cyan ring while live | impl control.js:8-26 |
| NOW banner | C | — | — | — | — | MISSING. A click should open Swarm › Pipelines on the run, with the current step selected |
| Floor (embedded) | — | same `Z.Floor` as Swarm (see 1.4) | poll | — | — | impl control.js:99-108, 92 |
| Feed "What just happened" | — | 12 compact W-cards | poll `events` | — | arrive animation | impl control.js:86-87 |
| Feed | scroll | native overflow | — | — | — | impl (`.scroll`) |
| Needs-you item | C | `Z.go('swarm')` for a failed step | poll | — | `Go ›` chip, `role=button` | partial control.js:34, 43. It lands on the Swarm view, not on the run/step |
| Needs-you item (denied) | C | `Z.go('graph')` | — | — | — | partial control.js:35. It does not open the Rights tab or the cell |
| Needs-you item (preview skipped) | C | `Z.go('studio')` | — | — | — | impl control.js:36 |
| Needs-you (never verified / errors) | C | not clickable | — | — | — | MISSING control.js:40-42. Should Verify, or open the event |
| Needs-you item | K | `role=button`, but not focusable and no Enter handler | — | — | — | MISSING control.js:43 |
| Projects row | C | nothing | `/api/graph`, poll | — | — | MISSING. Should open Studio on that project |
| Projects · Verify chip | C | `Z.verify(id)` → Swarm › Pipelines | — | `POST /api/runs` → `owner→first persona·start` | pill `run #n started` | impl control.js:79, swarm.js:154-162 |
| Machines row | C | nothing | `/api/graph` | — | status chip | MISSING. Should select the device in Graph; control.js:53-56 |
| Processes row | C | nothing | poll `procs` | — | running chip | MISSING. Should offer Stop (second click) or open the preview; control.js:60-63 |

### 1.4 Swarm (`swarm.js`)

| Component | Gesture | What it does | Reads | Writes | Feedback | Status |
|---|---|---|---|---|---|---|
| Floor persona node | C | `Z.swarmFocus=id`, then go/paint Swarm | `Z.personas` | — | `.focus` ring | impl swarm.js:60 |
| Floor persona node | H | sent, received and problems tooltip | `Z.personas` | — | `#tip`; ring `--fg3` | impl swarm.js:61, app.css:140 |
| Floor persona node | K | `tabindex=0` but no keydown handler | — | — | focus ring only | MISSING (Enter/Space) swarm.js:59 |
| Floor working / failed state | — | cyan spin while working; amber ring on a recent error or denial | poll `agents` | — | colour + state text | impl swarm.js:85-98, app.css:141-144 |
| Floor edges | — | the last 8 events; the newest one is bold and labelled | poll `events` | — | status stroke | impl swarm.js:99-116 |
| Floor edges | H / C | — | — | — | — | MISSING. Hover should show `Z.sentence`; a click should open the event |
| Floor packets | — | a dot flies FROM→TO for each new event | poll | — | 900 ms ease-out | impl swarm.js:117-141 |
| Floor hub | C | nothing | — | — | live ring | MISSING. Should open the current run |
| Floor | D / W / pinch / DC | pan, zoom, reset | — | — | zoom control | in progress (NAV). `Z.panzoom` is landed (panzoom.js:9-84) but has **no caller yet** |
| Floor sub-agents (native crew) | — | crew agents nested under their parent | `/api/schedule` agents `parent` | — | — | in progress (NAV) |
| Flow (who→whom) tab | — | — | — | — | — | in progress (NAV) |
| Tabs Summary/Details/Pipelines | C | switch tab; persisted in localStorage | — | telemetry `reach swarm/<tab>` | `aria-pressed` | impl swarm.js:257-258 |
| Project select | change | pick the project for Verify | `/api/graph` | localStorage | — | impl swarm.js:259-261 |
| ✓ Verify with the swarm | C | start a pipeline | — | `POST /api/runs` | pill and tab switch | impl swarm.js:262 |
| Persona card | C | focus, then Details tab | poll | — | `.focus` border | impl swarm.js:171 |
| Persona card | K | an `<article>`, not focusable | — | — | — | MISSING |
| Quiet chip (no activity) | C | focus, then Details | — | — | — | impl swarm.js:178 |
| Details · agent filter | change | refilter events | `GET /api/mesh?after=0` (300 newest) | — | count text | impl swarm.js:182-185 |
| Details row | C | toggle the JSON payload row | — | — | row hover tint | impl swarm.js:195, app.css:170-171 |
| Details row | C on actor / status | — | — | — | — | MISSING. Should filter by that actor or status |
| Details row | feedback | 👍/👎 per row | — | `/api/learn` | — | MISSING (STYLE only covers W-cards) |
| Pipelines · run item | C | select a run | poll `runs` | — | `.sel` border | impl swarm.js:203 |
| Pipelines · step card | C | show the step log; `.sel` | `GET /api/run?id` | — | log pane | impl swarm.js:222, 234-239 |
| Pipelines · step card | C → floor | — | — | — | — | MISSING. The floor is hidden in wide mode (swarm.js:246, app.css:300-301) |
| Pipelines · ■ Cancel | C | cancel the run, **no confirmation** | — | `POST /api/runs/cancel` → `owner→optimization·warn` | — | impl swarm.js:229. Violates CONTRACT "second click" |
| Pipelines auto-refresh | — | repaints every 1.5 s while running | `/api/run` | — | — | impl swarm.js:269 |

### 1.5 Graph (`graph.js`)

| Component | Gesture | What it does | Reads | Writes | Feedback | Status |
|---|---|---|---|---|---|---|
| Tabs Map/Tree/Tables/Rights/Path | C | switch reading | — | telemetry `reach graph/<tab>` | `aria-pressed` | impl graph.js:211-212 |
| Map node | C | select; draw that node's edges; mark linked nodes | `/api/graph` | telemetry `reach graph/select` | `.sel`, `.linked`, edges | impl graph.js:26, 38-51, 195 |
| Map node | H | `title` (name · kind · status) | — | — | — | impl graph.js:26 |
| Map node | DC | — | — | — | — | MISSING. Should open the entity's home (agent → Swarm, project → Studio, storage → Files, device → Control) |
| Map | D / W / pinch | pan and zoom the board | — | — | — | in progress (NAV) |
| Map | D node → node | create a relation | — | `/api/graph/link` | — | MISSING |
| Map edges | resize | edges are drawn once per paint and not redrawn on resize or scroll | — | — | — | MISSING (graph.js:36) |
| Tree row | C | select | — | — | `.sel` | impl graph.js:68 |
| Tree row | collapse / K | — | — | — | — | MISSING |
| Tables · kind chip | C | switch table | — | — | `aria-pressed` | impl graph.js:82 |
| Tables row | C | select | — | — | `.sel` (cyan tint, see §3) | impl graph.js:85 |
| Tables header | C (sort) | — | — | — | — | MISSING |
| Rights cell | C | explain the chain of grants | `GET /api/graph/matrix`, `/api/graph/access` | — | `#explain` card | impl graph.js:100, 112-117 |
| Rights · show/hide empty actors | C | toggle | — | — | — | impl graph.js:108 |
| Rights cell | C (owner) → grant | — | — | `/api/graph/link rel=grants` | — | MISSING |
| Path FROM/TO selects | change | shortest path and sentence | `/api/graph/path` | — | chain | impl graph.js:121-132 |
| Inspector relation ✕ | C | unlink, **no confirmation** | — | `POST /api/graph/unlink` → `owner→zorganic·warn` | reload | impl graph.js:145. Violates the CONTRACT second-click rule |
| Inspector relation actor | C | — | — | — | — | MISSING (should select it) |
| Inspector · Edit Save | C | upsert the entity | — | `POST /api/graph/entity` → `owner→zorganic·ok` | reload, or pill on error | impl graph.js:174-177 |
| Inspector · Delete… | C ×2 | "Click again to delete" | — | `POST /api/graph/delete` → `·warn` | label change | impl graph.js:165-169 ✓ second click |
| Inspector · + Relation / grant Link | C | link | — | `POST /api/graph/link` | reload | impl graph.js:180-182 |
| Inspector · + New entity Create | C | create | — | `POST /api/graph/entity` | selects the new entity | impl graph.js:189-191 |
| Background refresh | — | `Z.refreshGraph` every 15 s | `/api/graph` | — | — | impl boot.js:14 |

### 1.6 Studio (`studio.js`, `inspector.js`)

| Component | Gesture | What it does | Reads | Writes | Feedback | Status |
|---|---|---|---|---|---|---|
| Project select | change | switch project; repaint controls and composer | `/api/projects` | localStorage | — | impl studio.js:247 |
| ▶ Start dev | C | start the dev task, poll up to 60 s, attach the preview | `/api/procs` | `POST /api/procs`, `POST /api/preview` → `network→owner·start`, `owner→uiux·info` | pill, dev log | impl studio.js:34-47, 78 |
| ■ Stop dev | C | stop it, **no confirmation** | — | `POST /api/procs/stop`, `/api/preview {port:0}` | — | impl studio.js:52-57, 77 |
| Attach port | C | preview an already-running port | — | `POST /api/preview` | pill | impl studio.js:48-51, 79 |
| ✓ Verify | C | `Z.verify` → Swarm | — | `POST /api/runs` | — | impl studio.js:81 |
| Preview bar ⟳ | C | reload the iframe | — | — | — | impl studio.js:91, 58-63 |
| ⌖ Inspect | C / K `I` / Esc in the page | toggle inspect mode | — | postMessage `inspect` | cyan chip, crosshair | impl studio.js:92, 97-98; inspector.js:122-127, 154 |
| Preview element | H (inspecting) | reticle and selector label | — | — | blue reticle | impl inspector.js:94-103 |
| Preview element | C (inspecting) | pin it: selector, components, styles | — | postMessage `picked` | amber pin and badge | impl inspector.js:105-115, studio.js:20 |
| 📷 Capture | C | native snap, else canvas fallback | — | `POST /api/snap` | annotator opens | impl studio.js:93, 100-116 |
| Clear pins | C | clear the pins | — | postMessage `clear` | — | impl studio.js:94 |
| Console chip | H | last 8 console lines in `title` | inspector postMessage | — | `✕n` amber | impl studio.js:95 |
| Live-preview ink overlay (draw before capture) | D | — | — | — | — | in progress (INK) |
| Pin list ✕ | C | drop a pin locally (the badge stays in the page) | — | — | — | impl studio.js:194 |
| Pin list | H → highlight in the preview | — | — | — | — | MISSING |
| Annotator tool chips | C | arrow, box, pen, text | — | — | `aria-pressed` | impl studio.js:152, 156 |
| Annotator swatches | C | pick a colour (amber, cyan, emerald, white) | — | — | `.on` ring | impl studio.js:153, 157 (colour issue, see §3) |
| Annotator canvas | D | draw a shape | — | — | live redraw | impl studio.js:144-151 |
| Annotator canvas | C (text tool) | place the label | — | — | pill if the label is empty | impl studio.js:146 |
| Annotator ↶ Undo / ✕ Clear | C | pop / clear; Clear has **no confirmation** | — | — | — | impl studio.js:158 |
| Erase tool | D | — | — | — | — | in progress (INK) |
| Capture tabs (one tab per capture) | C | — | `/api/prompts`, `/api/prompts/image` | — | — | in progress (INK). The server is ready (ext.rs:505-547) |
| Delete capture | C ×2 | — | — | `POST /api/prompts/delete` → `owner→zorganic·warn` | — | in progress (INK). The server is ready (ext.rs:549-561) |
| Capture thumbnails | C | pick two to diff | — | — | amber ring, diff canvas | impl studio.js:209-214, 166-180 |
| Composer WHAT/WHY | K | text | — | — | — | impl studio.js:185-186 |
| Chip prompt editor (@-mentions, hover cards) | H / K | — | — | — | — | in progress (INK, `chips.js`) |
| TO select | change | single recipient; default `agent:programmer` is hard-coded | `Z.personas` | — | — | impl studio.js:187-188. The learned default recipient: in progress (INK) |
| Recipients (multi) with their models | C | — | `/api/schedule` models | `also:[…]` | — | in progress (INK). The server is ready (serve.rs:1524-1535) |
| Save & send | C | write the bundle and post the event | — | `POST /api/prompt` → `owner→TO·info` (+ `also`) | pill `sent to …`, bundle card | impl studio.js:202, 219-234 |
| Copy prompt | C | the same, then clipboard | — | `POST /api/prompt` | pill | impl studio.js:203 |
| ✨ Ask AI | C | ask using the global model; does not send `agents` | — | `POST /api/prompt/ask {dir}` → `owner→agent:ai·start`, later `ai→owner·ok/error` | pill | impl studio.js:204, 235-238. Per-agent models: in progress (INK) |
| Bundle · prompt.md | C (details) | show the markdown | — | — | — | impl studio.js:205-208 |
| Answer link (answer-*.md) | C | — | — | — | — | MISSING |
| Working tree | C (details) | git status / diffstat | `/api/project/changes` | — | — | impl studio.js:215-216 |

### 1.7 Calendar (CAL lane: `calendar.js` not on disk yet)

| Component | Gesture | What it does | Reads | Writes / event | Status |
|---|---|---|---|---|---|
| Timeline rows (agent / sub-agent) | — | done, running and planned items | `GET /api/schedule` | — | in progress (CAL) |
| Timeline | D / W / pinch | pan and zoom time | — | — | in progress (CAL, `Z.panzoom axis:'x'`) |
| Now-line | — | live marker | — | — | in progress (CAL) |
| Empty slot | D | drag to plan | — | `POST /api/plan` → `owner→agent·info "planned …"` | in progress (CAL). The server is ready: ext.rs:190-217 |
| Plan item | C ×2 delete | — | — | `POST /api/plan/delete` → `·warn` | in progress (CAL); ext.rs:219-233 |
| Model column picker | change | — | `models[]` | `POST /api/agent/model` → `owner→agent·info` | in progress (CAL); ext.rs:235-261 |
| Item → run/step | C | — | — | — | MISSING (no lane names it) |
| Native Calendar/Orders/Channel embed | — | `Z.SceneWidget` view `team`, tab `calendar\|orders\|channel` | `/api/scene/frame?wid` | `/api/scene/input` | in progress (FABRIC) |
| Telemetry "Token calendar" day cell | H | `title` with tokens | `/api/mesh` payload `tokens` | — | impl views.js:268-272. Click → day breakdown is MISSING |

### 1.8 Files (`views.js` Files)

| Component | Gesture | What it does | Reads | Writes | Feedback | Status |
|---|---|---|---|---|---|---|
| Breadcrumb | C | open an ancestor | `GET /api/node` | telemetry `reach files/folder` | — | impl views.js:23 |
| Search | K Enter / Esc | query / clear | `GET /api/search` | telemetry `search` | result count title | impl views.js:111-112, 92-107 |
| Sunburst arc (ring 1) | C | inspect; a folder opens | `/api/node` | — | — | impl views.js:69 |
| Sunburst arc | H | size and share tooltip; opacity | — | — | `#tip` | impl views.js:68, app.css:260 |
| Sunburst ring 2 | C / H | open the folder or inspect the file | — | — | — | impl views.js:78-79 |
| Sunburst centre | C | go up | — | — | "↑ up" label | impl views.js:86-87 |
| Sunburst | W / pinch / RC | — | — | — | — | MISSING |
| Sunburst ↔ tree | H | cross-highlight | — | — | — | MISSING |
| Tree row | C | inspect, then expand/collapse | `/api/node depth=1` | — | ▸/▾ | impl views.js:35-40 |
| Tree row | DC | open the folder | — | — | — | impl views.js:41 |
| Tree row | DC on a file | open it with its app | — | — | — | MISSING (native `Effect::Open` exists only through scene input, serve.rs:1669) |
| Tree row | K | `role=treeitem`, not focusable | — | — | — | MISSING |
| Tree row / arc | RC | Reveal in Finder, Copy path, Open in Docs | — | — | — | MISSING |
| Result row | C / DC | inspect / open | — | — | — | impl views.js:104 |
| Inspector · Open | C | open the folder | — | — | — | impl views.js:52 |
| Inspector · Open in Docs | C | `.md`/`.txt` → Docs | `/api/file` | — | — | impl views.js:53 |
| Native views (Globe, Circles, …) embedded | all | streamed native scene | `/api/scene/frame?wid=files&view=globe…` | `/api/scene/input` | — | in progress (FABRIC) |
| Spatial tab canvas (old) | C / D / W / K | forward to the native app | `/api/scene/frame` (no `wid` = `main`) | `/api/scene/input` | fps text | impl views.js:126-177; being removed (FABRIC) |

### 1.9 Docs (`views.js` Docs)

| Component | Gesture | What it does | Reads | Status |
|---|---|---|---|---|
| File row | C | open the document | `/api/search?q=ext:md`, `/api/file` | impl views.js:247, 230-237 |
| ⇄ Board / ⇅ Rows | C | FLIP between rows and board | — | impl views.js:241, 220-229 |
| Block / card | C, D, DC | — | — | MISSING (no edit, no drag in the board) |
| `[link](…)` | C | rendered as a span with `.link` | — | MISSING (not clickable; views.js:189) |
| File → Files location | C | — | — | MISSING |

### 1.10 Telemetry (`views.js` Telemetry)

| Component | Gesture | What it does | Reads | Status |
|---|---|---|---|---|
| KPIs | — | interactions, worst click depth, events, monthly tokens | `/api/telemetry`, `/api/mesh`, state | impl views.js:274 |
| Reach row | C | — | — | MISSING (should `Z.go` to that destination) |
| Kinds table | — | count and average ms | `/api/telemetry` | impl views.js:279 |
| Day cell | H | title | — | impl views.js:271 |
| AI usage (`/api/usage`) | — | not read here | — | MISSING here; SET lane shows it in Settings |

### 1.11 Settings (`views.js` Settings; SET lane rewrites it into `settings.js`)

| Section | Gesture | What it does | Writes / event | Status |
|---|---|---|---|---|
| Section `<details>` | C | toggle open | telemetry `reach settings/<sec>` | impl views.js:290 |
| Active user | change | switch user **immediately**, no confirmation | `POST /api/user` → `newUser→zorganic·info` | impl views.js:298 |
| Theme / density / accent | input | live preview | — | impl views.js:293-297 |
| Save for … | C | save the variant on the user entity | `POST /api/graph/entity` → `·ok` | impl views.js:308 |
| AI provider / model / key Save | C | Keychain + config.json | `POST /api/ai/config` → `owner→agent:ai·info` | impl views.js:314 |
| Hardware, Boundaries, Security | — | read-only key/value | `/api/state`, `/api/team` | impl views.js:310, 317-322 |
| Section nav + search | C / K | — | — | in progress (SET) |
| Plans & usage (subscriptions edit) | C | — | `POST /api/subscription` → `owner→zorganic·info` | in progress (SET). The server is ready: ext.rs:452-491 |
| Learning (rules, scores) | C | — | `GET/POST /api/learn` | in progress (SET) |
| Models | change | — | `POST /api/agent/model` | in progress (SET / CAL) |

### 1.12 Native views inside the web UI (`Z.SceneWidget`)

| Gesture | Op sent | Status |
|---|---|---|
| pointer down / move / drag / up | `down/move/drag/up` | impl in the old Spatial view (views.js:154-156); the widget version is in progress (FABRIC) |
| wheel | `scroll` | impl views.js:157 |
| keys / ⌘-shortcuts / text | `key/shortcut/text` | impl views.js:158-163 |
| mouse back button | `back` | impl views.js:154 |
| result `copy` | clipboard | impl views.js:134 |
| Native click → web component (e.g. a Team sphere → Swarm focus) | — | MISSING. Only `copy` comes back (serve.rs:1665-1681) |

---

## 2. Cross-component interaction matrix

| # | Action in A | Effect in B | Status |
|---|---|---|---|
| 1 | Floor persona click | Swarm focus (summary card border, details filter) | impl swarm.js:60 |
| 2 | Persona card click | Details filtered to that agent | impl swarm.js:171 |
| 3 | Pipeline step click | highlight that agent on the floor | **MISSING**: the floor is hidden in wide mode (swarm.js:246) |
| 4 | Pipeline step click | its item in the Calendar | **MISSING** |
| 5 | Calendar run_step item click | Swarm › Pipelines run/step | **MISSING** |
| 6 | W-card click (feed, anywhere) | Swarm › Details on that event | **MISSING** |
| 7 | Actor chip click | Swarm focus / Graph select | **MISSING** |
| 8 | Latest strip click | Pipelines run/step, or the event | **MISSING** |
| 9 | NOW banner click | Pipelines current run | **MISSING** |
| 10 | Needs-you "failed" click | Swarm (any tab) | partial control.js:34 (no run/step deep link) |
| 11 | Needs-you "denied" click | Graph (any tab) | partial control.js:35 (no Rights cell) |
| 12 | Needs-you "preview skipped" | Studio | impl control.js:36 |
| 13 | Projects Verify | new run → Swarm Pipelines; floor packets; NOW banner | impl control.js:79 → swarm.js:154-161 |
| 14 | Projects row click | Studio on that project | **MISSING** |
| 15 | Machines row click | Graph select device | **MISSING** |
| 16 | Process row click | Studio preview / stop | **MISSING** |
| 17 | Graph agent node (DC) | Swarm focus / Calendar row | **MISSING** |
| 18 | Graph project node (DC) | Studio / Verify | **MISSING** |
| 19 | Denied pipeline step | Graph › Rights cell explanation | **MISSING** |
| 20 | Files inspector "Open in Docs" | Docs opens the file | impl views.js:53 |
| 21 | Docs file | Files location | **MISSING** |
| 22 | Studio Save & send | feed W-card + floor packet to TO | impl (server event, then poll) studio.js:226-232, swarm.js:118 |
| 23 | Studio Ask AI | answer event in feed, `answer*.md` | impl server serve.rs:618-638; no link to open it (**MISSING**) |
| 24 | Studio Start dev | Control "Machines & processes" + strip | impl via poll |
| 25 | Studio Verify | Swarm Pipelines | impl studio.js:81 |
| 26 | Settings active user | rights everywhere and attribution | impl views.js:298 |
| 27 | Settings variant | theme on every view | impl core.js:230-240 |
| 28 | Settings AI save | Studio ✨ Ask AI enabled | impl (state refresh) |
| 29 | Graph edits | Control projects/machines; Studio project list | impl graph.js:194 (refreshGraph, then poll) |
| 30 | Calendar model picker | which model answers Studio asks for that agent | server impl ext.rs:235-261, 586-596; UI in progress (CAL/INK) |
| 31 | Calendar drag-to-plan | feed event `owner→agent "planned …"`, floor packet | server impl ext.rs:215; UI in progress (CAL) |
| 32 | W-card 👍/👎/rule | learned rules in the next prompt.md; agent scores | server impl ext.rs:277-307, serve.rs:1515; UI in progress (STYLE) |
| 33 | Studio sends (history) | learned default recipient in the TO picker | server impl learn.rs:82-111; UI in progress (INK) |
| 34 | Telemetry reach (history) | rail ordered by use | **MISSING** (no lane names it) |
| 35 | Telemetry reach row click | jump to that destination | **MISSING** |
| 36 | Floor hub click | Pipelines current run | **MISSING** |
| 37 | Details row actor/status click | Details filter | **MISSING** |
| 38 | Sunburst arc hover | tree row highlight (and back) | **MISSING** |
| 39 | Studio pin hover | preview element highlight | **MISSING** |
| 40 | Settings usage by agent | Calendar row / Swarm focus | **MISSING** |
| 41 | Native Team sphere click | Swarm / Calendar focus on that crew agent | **MISSING** |
| 42 | Floor sub-agents | native crew hierarchy on the floor | in progress (NAV) |
| 43 | Flow (who→whom) map cell | Details filtered `from→to` | in progress (NAV; the filter link itself is MISSING) |
| 44 | Native orders (Team view) | Calendar items `kind:order` | server impl ext.rs:126-137; UI in progress (CAL) |
| 45 | Native Team channel message | mesh feed / floor | **MISSING**: it stays in workspace.json (see FLOWS.md) |

---

## 3. Colour-code audit (web/*.css, web/*.js)

The rule (CONTRACT §Rules, DESIGN §1):

| Colour | Variable | Means |
|---|---|---|
| cyan | `--cyan` | live / running only |
| amber | `--amber` | warning, attention, annotation |
| emerald | `--emerald` | success |
| red | `--red` | failure |
| lilac | `--rel` | rights |

Selection, focus and primary buttons are neutral (`--fg`).

### 3.1 Uses that match their meaning ✓

- **cyan** for live state:
  - `.pill.live` (app.css:80);
  - `.st-start`, `.st-running` (100), `.st-border-start/-running` (103);
  - `.now.live`, `.now-meta` (121-122; `.now-meta` is only rendered when running);
  - `.hub-ring.live` (134);
  - `.persona-node.working` spin and state (141-142), `.pcard.working` (160);
  - `.step.running` (184), `.st-stroke-start` (146);
  - `#pbar .chip.on` (55): inspect mode is live;
  - `.packet` (147): an event in flight.
- **amber** for warnings, attention and annotations:
  - `.warn-text` (37), `.pill.warn` (80), `.st-warn`, `.st-denied` (100-101);
  - borders (104), strokes and fills (146, 148), rows (171);
  - `.meter.warn` (290), `.pin-n` (247);
  - inspector pins (inspector.css:15, 19);
  - the compare diff "changed pixels" (studio.js:176);
  - `Delete…` in `warn-text` (graph.js:166);
  - "none stored" key warning (views.js:313), the shield hook warning (321), over-budget telemetry (271, 278).
- **emerald** for success:
  - `.st-ok` (100), `.st-border-ok` (103), `.st-stroke-ok`, `.st-fill-ok` (146, 148);
  - `.meter i` within budget (290);
  - the click depth within budget (views.js:278);
  - "✓ in the macOS Keychain" (views.js:313).
- **red** for failure: `.st-error` (101), `.st-border-error` (104), `.st-stroke-error`, `.st-fill-error` (146, 148), `.st-row-error` (171).
- **lilac** for rights: legend (199), `.gedge.ax-rights` (203), arrowheads (204), `.rcell.admin` (223), `.chain-rel.ax-rights` (229), `.rel-row.ax-rights` (233).

### 3.2 Violations

| # | file:line | Use | Why it is wrong | Fix |
|---|---|---|---|---|
| C1 | web/views.js:61 | Files sunburst folder fill `hue = i % 2 ? 160 : 188` | Every folder is painted **emerald (160) / cyan (188)**, so the storage map reads as "success/live" | neutral slate ramp (`--fg3`…`--line` tints) or the category colours only |
| C2 | web/core.js:129 | system actor glyph `kind === 'system' ? 188` | Identity in the cyan band. The comment at core.js:77-80 forbids exactly this | give `system` a neutral grey glyph (hue-less) |
| C3 | web/core.js:81 | `ID_HUES` include 245, 265, 275 (and `--me-hue: 265`, app.css:8) | They sit next to `--rel` #A78BFA (hue ≈ 255), so an agent's identity looks like a **right** | drop 245–275 from `ID_HUES`, or move `--rel` and keep identities ≥ 30° away; also 335 is 15° from red (350) |
| C4 | web/studio.js:157 (and :9) | annotation swatches cyan `#06B6D4` and emerald `#10B981`, hard-coded hex | User drawings must be amber; cyan or emerald on a capture tell the agent "live/success". Hex bypasses the tokens | amber + white (+ a neutral) only; read `getComputedStyle(...).getPropertyValue('--amber')` |
| C5 | web/app.css:38 | `:focus-visible` outline cyan | Focus is selection-like and must be neutral | `outline: 2px solid var(--fg)` |
| C6 | web/app.css:170 | `table.grid tr.sel td`, `.wtable tr:hover td` cyan tint | Selection and hover are neutral | `color-mix(var(--fg) 7%)` |
| C7 | web/app.css:174 | `.run-item.sel` cyan border | A selected run that is *finished* looks live | `border-color: var(--fg2)`; keep cyan only for `status === 'running'` |
| C8 | web/app.css:91 + control.js:10 | `.wl.big` cyan on the "NOW" label, also when **nothing runs** | Cyan while idle | cyan only under `.now.live .wl.big` |
| C9 | web/app.css:212 | `.prov-user` cyan | "edited by a person" is provenance, not live | neutral solid border (`--fg2`) |
| C10 | web/app.css:282 | `.link` cyan in Docs | A link is not live (and is not even clickable) | underline + `--fg` |
| C11 | web/app.css:66 | rail brand "Z" cyan (also the favicon stroke, serve.rs:68) | The brand mark uses the live colour permanently | `--fg`; keep cyan only to pulse while a run is live |
| C12 | web/app.css:253 | `.thumb.on` amber for the compare selection | Selection must be neutral; amber reads as "attention" | `--fg` ring |
| C13 | web/app.css:144 + swarm.js:91-95 | `.persona-node.failed` ring/state amber for **error and denied** | Errors must be red; only denials are amber | split into `.failed` (red) and `.denied` (amber) |
| C14 | web/views.js:271 | token cell `ok-text` (emerald) whenever tokens > 0 | Spending tokens is not "success" | neutral for usage, amber for > 80 %, red for > 100 % |
| C15 | web/views.js:320 | Security rows "Host guard", "Session token" use a fixed `'ok-text'` even when the value is `off` | Emerald would lie if a guard is ever off | `v ? 'ok-text' : 'warn-text'` |
| C16 | web/studio.js:95 | console chip `warn-text` (amber) for console **errors** | Errors are failures | red (`.st-error` colour) for errors, amber for warnings |
| C17 | web/studio.js:80 | `:port is up` in `ok-text` (emerald) | A listening server is live state | `.st-running` (cyan) or neutral |
| C18 | web/inspector.css:5, 10 | reticle `#3B82F6` (blue) and fill | Off palette. It is acceptable inside the previewed page, but undocumented | document it as "inspector hover, neutral blue", or switch to `--fg` |
| C19 | web/app.css:288 | Telemetry `.cal .d.today` cyan | Borderline: "today/now" is a time marker. Calendar now-lines will do the same. Keep it, and document "now marker = cyan" | DESIGN.md note |
| C20 | serve.rs:76 `PALETTE` | only primary, secondary, cyan, amber and emerald | `--red` and `--rel` are hard-coded in app.css:7, 9; DESIGN says the root declares every functional colour | add `("red","#F43F5E")`, `("rel","#A78BFA")` to PALETTE |
| C21 | web/control.js:56 | device `online` → `st-ok` (emerald) | Borderline: "online" is a state (live), not a passed check | `st-running`, or a neutral "online" chip |
| C22 | web/app.css:147-148 | `.packet` defaults to cyan for `info` and `skipped` events | Borderline: in flight = live. Acceptable, but say so in DESIGN | document it |

Also: in the `daylight` theme, cyan `#06B6D4` and amber `#F59E0B` text on `#F1F5F9` is below WCAG 4.5:1. That is a contrast risk (to verify with a checker, since this audit did not run one).

---

## 4. The 25 most valuable MISSING interactions (prioritised)

1. **W-card click → event detail.** Open Swarm › Details scrolled to `seq` with the payload expanded. Events with `run` open Pipelines on run/step.
2. **Actor chip click → focus the actor everywhere.** A persona sets `Z.swarmFocus` and goes to Swarm. Any other entity selects it in Graph (`G.sel`).
3. **Latest strip and NOW banner click → the live run.** Open Pipelines with `S.run` set and `S.step` = current. Fall back to the event (#1).
4. **Needs-you deep links.** A failed item opens Pipelines on run + step log. A denied item opens Graph › Rights with that persona×project cell already explained.
5. **Pipeline step ↔ floor.** Clicking a step pulses that persona on the floor. Keep a mini floor visible in wide mode, or show a persona strip above the lane.
6. **Keyboard activation everywhere.** Enter/Space on floor nodes, persona cards, needs items and tree rows; arrow keys in tree and table rows; visible neutral focus.
7. **Second-click confirmation on destructive actions:**
   - ■ Cancel run (swarm.js:229);
   - ■ Stop dev (studio.js:77);
   - relation ✕ (graph.js:145);
   - annotator ✕ Clear (studio.js:158);
   - active-user switch (views.js:298).
8. **Graph node double-click → its home view:**
   - agent → Swarm focus;
   - project → Studio;
   - storage → Files;
   - device → Control machines;
   - service → Settings › Plans.
9. **Control rows clickable:**
   - a project opens Studio on that project;
   - a machine selects it in Graph;
   - a process shows a Stop action (second click) and opens its preview.
10. **Denied step → "Grant X on <project>"** (owner only). Opens the Graph inspector `+ Relation / grant` form prefilled with `rel=grants`, the rights and the persona.
11. **Ask-AI answer → open the answer.** The feed card links to `answer-<agent>.md` (shown in Docs or the Studio bundle panel).
12. **Rail ordered by learned use.** Read `/api/learn.views`, keep keys 1–9 bound to the visible order, and add a "pin order" toggle.
13. **Right-click context menu** on file rows, sunburst arcs and graph nodes:
    - Reveal in Finder;
    - Copy path;
    - Open in Docs;
    - Assign agent;
    - Verify (projects).
14. **Floor edges hover/click.** Hover shows `Z.sentence(event)`; a click opens the event (#1).
15. **Floor hub click → current run** (or "Verify" when idle).
16. **Calendar item ↔ Pipelines.** A run_step item opens its run/step; a step offers "show in Calendar". Not in the CAL lane brief.
17. **Telemetry reach row click → `Z.go(destination)`.** A day cell opens that day's `/api/usage.by_day` and `recent` list.
18. **Sunburst ↔ tree cross-hover**, plus wheel/pinch zoom on the sunburst via `Z.panzoom`.
19. **Studio pin hover → outline that element in the preview.** Needs a new inspector message `{type:'focus', n}`.
20. **Details table chip filters.** Clicking an actor or status chip adds a filter; 👍/👎 per row posts `/api/learn`.
21. **Graph drag node → node → link form prefilled** (owner only), with the rel picker at the drop point.
22. **Graph Tree collapse/expand and Tables column sort** (click a header; shift-click for a second key).
23. **Docs links clickable** (open the target `.md` by path, else Files). "Show in Files" for the open doc.
24. **Native scene → web focus.** `/api/scene/input` returns a `focus:{kind,id}` effect when a sphere or agent is clicked, and the web view focuses Swarm/Calendar.
25. **Top-bar WHO / WHEN / status clickable:**
    - WHO opens Settings › You;
    - WHEN opens Calendar at now;
    - the status pill opens the running run, or the cause of the warning.
