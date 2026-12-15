# Components — the hierarchy of every page

Every element that matters carries `data-c="Area/Component"`. This file lists,
for each view, the component tree, what each component is for, where its data
comes from (API), and whether it is **primary** (always open) or **secondary**
(collapsible, starts collapsed by default via `web/panels.js`).

How it was made: the dev instance was opened at 1440×900 and a script walked
`#view` for every view (and every Hub tab / Duo state), grouping repeated
siblings (`×N`) and recording `Z.api` calls made while the view rendered. The
walker is in the appendix — rerun it after UI changes. Sizes are what the walk
measured with real data and are only indicative.

Legend: **P** = primary · **S** = secondary (collapsed by default) · `—` = not a
panel (no collapse). *auto* = the view did not name the panel; `panels.js`
gives it `Panel/<View>/<PascalTitle>` at runtime so Alt-aim can target it.
`/api/overview` and `POST /api/telemetry` are called on every view by the shell
and are omitted below.

## Tools that act on this tree

- **Alt-aim** (`web/aim.js`): hold Alt and hover → reticle + label with the
  `data-c` name, size and depth. Alt+wheel ↑ = whole (parent), ↓ = piece
  (child). Alt+click focuses: dims the page, card with path, child components,
  *Copy name*, *Send to agent* (writes `localStorage['zorganic.duo.prefill'] =
  {title, opener}`, opens Duo → new form and fills it), *Toggle collapse*,
  *↑ Parent*. Release Alt leaves aim (unless focused); Esc or a plain click
  outside unfocuses. Alt+any key leaves aim, so Alt shortcuts still work.
- **Panels** (`web/panels.js`): every `.panel` with a heading gets a ▾/▸
  chevron; state is kept per view+panel in `localStorage['zorganic.panels']`.
  The top-bar **▤ Panels n/m** menu shows/hides panels for the current view and
  has *Reset layout*. Views without `.panel` sections (Swarm, Calendar, Graph,
  Studio) show no menu.

## Shell (every page — `web/index.html`)

```
Shell
├─ Shell/Rail                rail buttons → Z.go(view); keys 1–9
└─ Shell/Main
   ├─ Shell/TopBar           WHERE title · #top-extra (view controls + ▤ Panels)
   │  ├─ Shell/Panels        panels menu (panels.js)       localStorage
   │  ├─ Shell/ClaudePlan    plan pill                      /api/claude/plan
   │  └─ Shell/Who           current user                   /api/state
   ├─ Shell/View             the view host (data-c becomes "View/<Title>")
   └─ Shell/LatestEvent      latest event strip             /api/overview
```

## Control room (`control`) — P/S applied

APIs: `/api/claude/plan`, `/api/sources`, `/api/schedule`, `/api/overview`

```
Control
├─ Control/Now                          —  what is running now
├─ Panel/ClaudePlan                     P  plan limits (HOW MUCH)
│  └─ ClaudePlan/Limit/<window>         —  one row per limit window
├─ Panel/Control/Next                   P  WHEN next 12 h
│  └─ Calendar/Next12h › Timeline › Timeline/Axis, Timeline/Rows
├─ Panel/Control/Projects               P  WHAT to work on (carousel)
│  └─ ProjectCarousel
├─ Panel/Control/Feed                   S  WHAT happened — newest first
│  └─ WCard ×N › WCard/Learn
├─ Panel/Control/Needs                  P  WHAT needs you — failures, gaps
├─ Panel/Control/Projects (#2)          S  WHAT was verified — last pipeline
├─ Panel/Control/Machines               S  WHERE it runs — machines & processes
└─ Panel/Control/Team                   S  WHO is on the team — native spheres
```

Note: two panels share `Panel/Control/Projects`; panels.js keys the second as
`Panel/Control/Projects#2`. Giving it its own name (e.g. `…/Verified`) in
control.js would make it addressable by name.

## Swarm (`swarm`) — no panels

APIs: `/api/schedule`, `/api/overview`

```
Swarm/Floor (svg)     —  the agent floor: personas around the hub
└─ Swarm/Hub (g)      —  centre node
Swarm/Summary         —  persona grid (who did what)
Swarm/Quiet           —  agents with nothing to do
```

Top bar: view tabs, PROJECT select, *Verify with the swarm*.

## Calendar (`calendar`) — no panels

APIs: `/api/sources`, `/api/schedule`

```
Calendar
├─ Calendar/Now          —  now strip
├─ Calendar/Toolbar      —  mode / range controls
├─ Calendar/Grid
│  └─ Timeline › Timeline/Axis, Timeline/Rows › Calendar/Model ×N (row labels)
└─ Calendar/Inspector    —  details of the picked item (hidden until a pick)
```

## Graph (`graph`) — no panels

APIs: `/api/graph`

```
Graph/Viewport       —  pan/zoom host
└─ Graph/Map         —  the entity board
Graph/Inspector      —  details of the selected entity
```

## Studio (`studio`) — no panels

APIs: `/api/projects`, `/api/project/changes`, `/api/schedule`, `/api/learn`, `/api/prompts`

```
Studio/Preview (iframe)   —  live preview of the project
Studio/Composer           —  visual prompt builder
└─ Studio/Prompt          —  chip editor
```

Top bar: PROJECT select, `#studio-controls`.

## Files (`files`)

APIs: `/api/node` (and `/api/scene/frame` for the 3-D map)

```
Panel/Files/Map        P  WHERE the space goes (map / rows)
├─ Files/ViewSwitch    —  map ↔ rows
└─ Files/Inspector     —  selected node (hidden until a pick)
Files/Tree             P  WHAT is inside — tree rows
└─ Files/TreeRow ×N
```

Top bar: `Files/Breadcrumbs`, search.

## Docs (`docs`)

APIs: `/api/search`, `/api/file`

```
Docs/Files         P  Markdown files, newest first
Docs/Document      P  the open document
└─ Docs/Block ×N   —  one per section/block
```

## Telemetry (`telemetry`)

APIs: `/api/telemetry`, `/api/mesh`, `/api/claude/plan`, `/api/graph`

```
(four stat cards — HOW MUCH / HOW DEEP / WHAT / HOW MUCH, unnamed)
Panel/Telemetry/Audit     P  3-click audit
└─ Telemetry/Reach        —  table of destinations
Panel/Telemetry/Tokens    P  token calendar (month)
Panel/Telemetry/Kinds     P  interaction kinds and timing
└─ Telemetry/Kinds        —  table
```

Seen during the walk (pre-existing, not caused by panels.js): the token
calendar's `.cal` grid lays out as one column (day letters stacked), likely a
class collision with calendar.css `.cal`.

## Settings (`settings`)

APIs: `/api/state`, `/api/usage`, `/api/schedule`, `/api/learn`, `/api/team`, `/api/claude/plan`

```
Settings
├─ Settings/Nav                 —  section links
└─ Settings/Main
   ├─ Settings/plans
   │  ├─ Panel/ClaudePlan       P  plan limits (shared component)
   │  │  └─ ClaudePlan/Limit/five_hour, ClaudePlan/Limit/seven_day
   │  └─ Settings/Subscriptions —  table
   ├─ Settings/you              —  profile, theme, density
   ├─ Settings/ai               —  AI provider settings
   ├─ Settings/models
   │  └─ Settings/AgentModels   —  table: model per agent
   ├─ Settings/learning
   │  └─ Settings/AddRule       —  form
   ├─ Settings/hardware
   ├─ Settings/boundaries
   │  └─ Settings/Boundaries    —  table
   └─ Settings/security
```

## Hub (`hub`) — P/S applied, tabs in the top bar

All Hub panels are *auto*-named. Tab state: `localStorage['zorganic.hub.tab']`.

| Tab | Component | P/S | API |
|---|---|---|---|
| Usage | Panel/Hub/HermesRoutingOnThisMachine | S | /api/hub/accounts |
| Usage | Panel/Hub/UsagePerProvider | P | /api/hub/accounts |
| Usage | Panel/Hub/HermesSessionsBySurface | S | /api/hub/accounts |
| Accounts & sites | Panel/Hub/Registry | S | /api/hub/accounts |
| Accounts & sites | Panel/Hub/Subscriptions | P | /api/hub/accounts |
| Accounts & sites | Panel/Hub/APIsKeys | S | /api/hub/accounts |
| Accounts & sites | Panel/Hub/Websites | S | /api/hub/accounts |
| Accounts & sites | Panel/Hub/Machines | S | /api/hub/accounts |
| Machines & models | Panel/Hub/MachinesAndTheModelsTheyTalkTo | P | /api/hub/machines, /api/graph |
| Assets | Panel/Hub/ProjectCollections | P | /api/hub/assets |
| Assets | Panel/Hub/StorageRoots | S | /api/hub/accounts |
| GitHub | Panel/Hub/GitHub | P | /api/hub/repos |

## Duo (`duo`)

All Duo panels are *auto*-named. Selection: `localStorage['zorganic.duo.sel']`.

| State | Component | P/S | API |
|---|---|---|---|
| all | Panel/Duo/Conversations (aside) | P | /api/hub/duos |
| templates | Panel/Duo/PreWrittenOrders | P | /api/hub/templates |
| new | Panel/Duo/StartAConversationBetweenTwoAgents (form) | P | POST /api/hub/duo |
| conversation | Panel/Duo/<ConversationTitle> | P | /api/hub/duo |
| conversation | Panel/Duo/Spaces | P | /api/hub/duo |

The conversation panel's auto-name follows the conversation title, so it changes
per conversation; a fixed `data-c` in hub.js would make it stable.

## Playbooks (`playbooks`) — tabs in the top bar

No component in this view sets `data-c`; panels are *auto*-named by panels.js.
Top bar: `.pb-tabs` — *Playbooks (MD)* / *Design swarms*. The walk ran on an
isolated data copy with no playbooks or swarms yet, so only the list panels
showed; the editor and swarm panels below come from `web/playbooks.js`.

| Tab | Component | P/S | API |
|---|---|---|---|
| Playbooks | Panel/Playbooks/Playbooks (aside `.pb-list`) | P | GET /api/pb/playbooks |
| Playbooks | `.pb-editor` section — edit, render vars, save/fork, launch swarm | P | POST /api/pb/render, POST /api/pb/playbooks, POST /api/pb/swarm |
| Design swarms | Panel/Playbooks/DesignSwarms (aside `.pb-list`) | P | GET /api/pb/swarms |
| Design swarms | `.pb-swarm` section — selected swarm, screenshots, stop | P | GET /api/pb/swarm, POST /api/pb/swarm/stop, GET /api/pb/shot |
| Design swarms | `.pb-decisions` section — DECISIONS.md | S candidate | GET /api/pb/swarm |

## Gaps worth fixing in the views (not done here — view files were out of scope)

- Hub, Duo and Playbooks panels have no `data-c` (auto-named at runtime instead).
- Telemetry stat cards have no `data-c`.
- Duplicate `Panel/Control/Projects`.
- Duo reads no prefill itself; aim.js fills the form. hub.js could read
  `zorganic.duo.prefill` on render.

## Appendix — the walker

Run in the page console (or via CDP) after `Z.go(view)` and a short wait:

```js
(() => {
  const walk = (el) => {
    const kids = [...el.querySelectorAll('[data-c]')]
      .filter((c) => c.parentElement.closest('[data-c]') === el && !/^Shell\/Panels/.test(c.dataset.c));
    const groups = [];
    for (const k of kids) {
      const g = groups.find((x) => x.c === k.dataset.c); if (g) { g.n++; continue; }
      const r = k.getBoundingClientRect();
      groups.push({ c: k.dataset.c, n: 1, tag: k.tagName.toLowerCase(), auto: !!k.dataset.cAuto,
        collapsed: k.classList.contains('pn-collapsed'), size: `${Math.round(r.width)}x${Math.round(r.height)}`, kids: walk(k) });
    }
    return groups;
  };
  return walk(document.querySelector('#view'));
})()
```

Wrap `Z.api` beforehand to log the endpoints a view calls.
