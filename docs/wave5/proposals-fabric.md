# Proposals from FABRIC (scene.js · views.js · control.js)

FABRIC owns only `web/scene.js`, `web/views.js` and `web/control.js`. Everything below goes to other owners: STYLE (`app.css`, `core.js`, `index.html`), the parent (`src/**`), and CAL (`calendar.js`).

## 0. What moved where

| Before | Now |
|---|---|
| **Spatial** tab (`views.js`, `Z.register('spatial')`) | Removed. Its canvas and input mapping are now `Z.SceneWidget` in `web/scene.js`, a component any panel can host. |
| Native Globe / Circles / List | **Files** › left panel › view switch `◔ Sunburst · 🌐 Globe · ◎ Circles · ☰ List`. Uses `wid: 'files'` and is persisted in `localStorage['zorganic.files.mode']`. |
| Native Team spheres | **Control room** › *WHO is on the team* card › `▸ Show native team`. Uses `wid: 'control-team'`, `view: 'team'`, `tab: 'calendar'`. Collapsed on every visit; while collapsed it shows a text summary of who is working. |
| Native Calendar / Orders / Channel | Ready for CAL: `new Z.SceneWidget(host, {wid:'cal-native', view:'team', tab:'calendar'\|'orders'\|'channel'})` (see §4). |
| **Settings** registration in `views.js` | Removed. `web/settings.js` owns it. |
| Telemetry | Still in `views.js`. Now has an intro line, panels titled with their question and an explanation, the 3-click audit as a table (destination · fewest clicks · budget · verdict chip `✓ pass` / `✕ over budget` · visits, over-budget rows first), and an interaction-kinds table with a "what it means" column. |
| Control room | Built from components: NOW banner → *WHEN next* (`Z.miniTimeline` when calendar.js defines it, otherwise an `/api/schedule` strip) → *WHO is working* (`Z.Floor`) → *WHAT happened* (feed) → *WHAT needs you* · *WHAT was verified* · *WHERE it runs* · *WHO is on the team* (native). |

## 1. `Z.SceneWidget` API (for every lane)

```js
const w = new Z.SceneWidget(host, { wid, view, tab, interactive: true, fps: 'auto', idleMs: 4000, label, fullscreen: true });
w.setView('circles', /* tab */ undefined);  // re-pin and redraw
w.send({ t: 'back' });                      // queue ops (move/down/drag/up/scroll/key/text/shortcut/back)
w.refresh(); w.fullscreen(true|false|undefined /* toggle */); w.destroy();
Z.SceneWidget.destroyAll(prefix?);          // e.g. in a view's leave()
```

- **Size.** The widget fills `host`. A `ResizeObserver` watches the canvas. `s = min(2, devicePixelRatio)`. Input coordinates are rescaled to the frame's point space.
- **One request in flight per widget.** Ops are queued, and consecutive move/drag/scroll ops are coalesced. A 409 ("request a frame first") re-queues the ops after one frame.
- **Redraw policy.**
  - Redraws after input and on resize.
  - Redraws every frame while `X-Scene-Animating: 1`. Only the widget touched last does this at full rate; others are throttled to ≤ 2 fps. `fps: N` caps the rate; `fps: 0` redraws on input only.
  - Otherwise refreshes every `idleMs`.
  - Retries every 3 s on error.
- **Pauses** while off-screen (`IntersectionObserver`), while the tab is hidden, and when its root leaves the DOM. In that last case it destroys itself, so a view that forgets `leave()` does not leak a poller.
- **Header chip:** `NATIVE` · view name · `W×H · ms · animating`, plus `⤢ Fullscreen`. Fullscreen re-parents the widget to `<body>` with class `sw-full`. **Esc** or `✕ Close · Esc` puts it back.
- **Keys** (ported from Spatial):
  - Named keys and text go to the core.
  - ⌘/ctrl + letter becomes a `shortcut` op, except c v q r w t l, which stay with the browser.
  - Shift+Tab leaves the canvas.
  - Mouse button 4 (back) becomes a `back` op, and the browser's own back navigation is prevented.
- **Hooks for CSS:** `.scene-widget[data-wid][data-view]`, `.sw-anim` while animating, `.sw-err` on failure, `.sw-full` in fullscreen.

## 2. STYLE — `web/app.css`

### 2a. Replace the old spatial block

Anchor:
```css
/* ───────────── spatial ───────────── */
.scene-wrap { padding: var(--s2); display: flex; }
canvas.scene { flex: 1; width: 100%; height: 100%; border-radius: var(--r2); background: #000; outline: none; }
```
Replacement:
```css
/* ───────────── native scene widget (scene.js) ───────────── */
.sw-host { flex: 1; min-height: 240px; min-width: 0; display: flex; position: relative; }
.scene-widget { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; gap: var(--s1); padding: var(--s1); border: 1px solid var(--line); transition: border-color .12s; }
.scene-widget:hover { border-color: var(--fg3); }
.scene-widget:focus-within { border-color: var(--fg2); }
.sw-head { display: flex; align-items: center; gap: var(--s2); padding: 2px var(--s2); font-size: var(--fs-s); min-width: 0; }
.sw-name { font-weight: 650; white-space: nowrap; }
.sw-meta { color: var(--fg3); font-size: 10.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.scene-widget.sw-anim .sw-meta { color: var(--cyan); }      /* streaming = live */
.scene-widget.sw-err .sw-meta { color: var(--amber); }
.sw-stage { position: relative; flex: 1; min-height: 0; }
/* absolute: the canvas' pixel size must never drive the layout (feedback loop) */
.sw-stage > canvas.scene { position: absolute; inset: 0; width: 100%; height: 100%; display: block; border-radius: var(--r2); background: #000; outline: none; }
canvas.scene.interactive { cursor: grab; } canvas.scene.interactive:active { cursor: grabbing; }
canvas.scene:focus-visible { box-shadow: 0 0 0 2px var(--fg2); }
.scene-widget.sw-full { position: fixed; z-index: 60; inset: var(--s3) var(--s3) var(--s3) calc(76px + 2 * var(--s3)); background: var(--well); box-shadow: 0 0 0 1px var(--fg3), 0 18px 48px var(--sh-dark); }
```
(The inset matches `#shell`: padding `--s3`, rail 76 px, gap `--s3`. The overlay covers `#main` and leaves the rail visible.)

### 2b. Question headers, segmented switch, static chips (add after `.tabs`)
```css
.qhead { display: flex; align-items: baseline; gap: 6px; flex-wrap: wrap; }
.qhead .wl { color: var(--fg); background: var(--card); border: 1px solid var(--line); padding: 2px 6px; border-radius: 4px; }
.qhead .qtitle { text-transform: none; letter-spacing: 0; font-size: var(--fs); color: var(--fg); font-weight: 650; }
.panel-head { display: flex; align-items: center; gap: var(--s2); margin-bottom: var(--s2); }
.panel-head h2, .files-map-head h2 { margin-bottom: 0; }
.panel-explain { margin: 0 0 var(--s2); max-width: 75ch; }
.seg { display: inline-flex; gap: 2px; border: 1px solid var(--line); border-radius: 999px; padding: 2px; background: var(--well); width: max-content; max-width: 100%; }
.seg .chip { border-color: transparent; background: transparent; }
.seg .chip:hover { background: var(--card); border-color: var(--fg3); }
.seg .chip[aria-pressed="true"] { background: color-mix(in srgb, var(--fg) 12%, var(--card)); border-color: var(--fg2); }
.chip.static { cursor: default; } .chip.static:hover { border-color: var(--line); } .chip.static:active { transform: none; }
.live-text { color: var(--cyan); }
```

### 2c. Files (append to the files block)
```css
.files-map { gap: var(--s2); overflow: hidden; }
.files-map-head { display: grid; gap: var(--s2); }
.files-stage { flex: 1; min-height: 0; display: flex; }
.files-stage > .sun-wrap { flex: 1; }
.files-note { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2); margin: 0; padding: var(--s2) var(--s3); border: 1px dashed var(--amber); border-radius: var(--r1); color: var(--fg2); }
.trow { border: 1px solid transparent; } .trow:hover { border-color: var(--line); } .trow:focus-visible { outline-offset: -2px; }
```

### 2d. Control room (append to the control block)
```css
.control { grid-template-rows: auto minmax(0, 1fr) minmax(200px, 36%); }
.control-top { display: grid; gap: var(--s3); min-width: 0; }
.next-panel { padding: var(--s2) var(--s4); }
.next-strip { display: flex; gap: var(--s2); overflow-x: auto; padding-bottom: 2px; }
.next-item { display: inline-flex; align-items: center; gap: 6px; padding: 5px var(--s2); cursor: pointer; white-space: nowrap; text-align: left; }
.next-title { max-width: 220px; overflow: hidden; text-overflow: ellipsis; }
.trio.quad { grid-template-columns: repeat(4, minmax(0, 1fr)); }
.team-body { display: flex; flex-direction: column; }
.team-body .sw-host { flex: 1; min-height: 200px; }
.wl.sub { margin: var(--s1) 0 2px; }
button.li { width: 100%; text-align: left; cursor: pointer; }
/* hover via shadow so the status-coloured left border survives */
button.li:hover, .next-item:hover { box-shadow: 0 0 0 1px var(--fg3), 0 2px 6px var(--sh-dark); }
.li.declared { opacity: .6; border: 1px dashed var(--line); }
@media (max-width: 1180px) { .trio.quad { grid-template-columns: 1fr 1fr; } }
```

### 2e. Docs and Telemetry
```css
.md-file { border: 1px solid var(--line); } .md-file:hover { border-color: var(--fg3); }
.md-file[aria-current="true"] { border-color: var(--fg2); box-shadow: inset 3px 0 0 var(--fg); }
.tele-intro { margin: 0; max-width: 90ch; }
.tele-panel, .kpi { border: 1px solid var(--line); }
.kpi { display: grid; gap: 2px; }
table.grid.hover-rows tr:hover td { background: color-mix(in srgb, var(--fg) 6%, transparent); }
```

### 2f. Colour-audit note for MAP
The `table.grid tr.sel td, .wtable tr:hover td` rule tints hovered rows **cyan**. Cyan means live/running only, so hover and selection should use the neutral `--fg` mix (as `.hover-rows` above does).

## 3. STYLE — `core.js` / `index.html`

Already correct, verified by reading:
- `KEYS` (core.js) no longer contains `spatial`.
- `index.html` loads `scene.js` before `control.js`, and the rail has no Spatial button.

Nothing else is needed.

## 4. CAL — `calendar.js`

- **Mini timeline.** Control mounts `Z.miniTimeline(host, { hours: 12, compact: true })` when it exists. Expected return value: `{ update?(overview), destroy?() }`. Control calls `update(o)` on every overview change and `destroy()` on leave. Clicks inside should open Calendar at that time. Until `Z.miniTimeline` exists, Control shows its own `/api/schedule` strip (≈ marks estimated times; a click opens Calendar).
- **Native tabs.** To embed the native tabs: `new Z.SceneWidget(host, { wid: 'cal-native', view: 'team', tab: 'orders' })`. Change tab with `w.setView('team', 'channel')`. Call `w.destroy()` in `leave()`.

## 5. Parent — `src/serve.rs` / `src/serve/ext.rs`

1. **Let the web follow a folder in the native view.**
   - Files already sends `{t:'open', path:'/abs/folder'}` on every folder change. Today the core ignores it: `scene_input`'s `_ => {}` arm.
   - Proposed arm in `scene_input`:
     ```rust
     "open" => if let Some(p) = op.get("path").and_then(Json::as_str) { self.app.open_path(std::path::Path::new(p)); }
     ```
     It needs a small `App::open_path` that resolves the index node for the path and runs the same code as a double-click, i.e. `NavOpen`.
   - Once this lands, the Files note ("does not move the native view yet") can be deleted. The search is the `NOTE` paragraph in `paintStage()`.
2. **The native view state is global.**
   - `pin_view` switches the single `app.ui.view` on every request. Two visible widgets with different views (e.g. Calendar's team + a Files globe in fullscreen) flip it every frame and may keep `animating()` true.
   - The client throttles non-active widgets to ≤ 2 fps. A server-side fix would stash `(view, team_tab, cam)` per `wid` and swap them in and out around `render::frame`.
   - Also, `TeamTab=` is dispatched on every request even when it is unchanged. Comparing it before dispatching, as `View=` does, avoids redundant redraw work.
3. The `scenes` map clears all framebuffers when a 9th `wid` arrives. Current wids: `files`, `control-team`, and CAL's `cal-native`. That is well under the limit.

## 6. Click paths to test

| # | Path | Expect |
|---|---|---|
| 1 | Rail **Files** › `🌐 Globe` | A native globe streams into the left panel. The header reads `NATIVE Globe W×H · ms`. Drag orbits; scroll or pinch zooms. The amber dashed NOTE explains that the native view keeps its own place. |
| 2 | Files › `◎ Circles` → `☰ List` → `◔ Sunburst` | Same widget, re-pinned view, no reload. Sunburst destroys the widget (network goes quiet). |
| 3 | Files (Globe) › `⤢ Fullscreen` › **Esc** | The widget covers the main area with the rail still visible. Esc returns it to the panel and it keeps streaming. |
| 4 | Files › tree row: click (expand) / double-click (open) / Enter | Breadcrumbs, sunburst and tree follow. The native view is unchanged until §5.1 lands. `◀ Native back` sends `back`. |
| 5 | Files (Globe) → rail **Docs** | The widget is destroyed (`leave`). No more `/api/scene/frame` requests. |
| 6 | Rail **Control** | Order: NOW banner, *WHEN next* strip, *WHO is working* floor, *WHAT happened* feed, then four cards: needs · verified · where it runs · team. Every header starts with its question micro-label. |
| 7 | Control › *WHO is on the team* › `▸ Show native team` → `▾ Hide native team` | Native Team spheres (calendar tab) stream while open. Hiding returns the text summary and stops the requests. Leaving Control and coming back starts collapsed. |
| 8 | Control › *WHEN next* item (fallback strip) | Opens Calendar. The tooltip carries WHO · WHAT · project · WHY. |
| 9 | Control › *WHAT needs you* item with `Open … ›` | A real `<button>`; hover shows a ring and the status left border stays. |
| 10 | Rail **Telemetry** | Intro line, 4 KPIs with question labels, the audit table with `✓ pass` / `✕ over budget` chips (over-budget first), the token calendar with an explanation, and the kinds table with meanings. Rows highlight neutrally on hover. |
| 11 | Switch browser tab away and back while a native view is open | Requests stop while hidden and resume on return. |
