# NAV lane proposals (files NAV does not own)

## 1. index.html (STYLE): load nav.css and panzoom.js — REQUIRED
Nothing in `web/index.html` references `nav.css` or `panzoom.js` yet. Without
`panzoom.js`, swarm.js and graph.js fall back gracefully (no pan/zoom, graph
viewport scrolls), but none of the navigation work is visible.

Anchor: the `<link rel="stylesheet" href="app.css">` line →
```html
<link rel="stylesheet" href="app.css">
<link rel="stylesheet" href="nav.css">
```
Anchor: the `<script src="core.js"></script>` line →
```html
<script src="core.js"></script>
<script src="panzoom.js"></script>
```
(`panzoom.js` must come before `swarm.js`, `graph.js`, `control.js`, per CONTRACT load order.)

## 2. app.css (STYLE): multi-line tooltips (optional)
The floor tooltip now carries head · model · counts · talked to · heard from · last.
It is joined with ` · ` today. If STYLE adds:
```css
#tip { white-space: pre-line; }
```
NAV can switch the join to `\n` for a 5-line card. No change is needed otherwise.

## 3. control.js (FABRIC): floor needs a positioned host — no change required
`Z.Floor` adds `.floor-nav` to its host (position: relative; overflow: hidden)
and puts the zoom pill in the bottom-right corner. `Floor.destroy()` now also
stops the 10 s schedule poll and the panzoom listeners. The existing
`leave() { floor.destroy() }` already covers it.

## 4. core.js (STYLE): `Z.swarmFocus` / `Z.swarmPair` (FYI)
`Z.swarmFocus` stays the single focus id (persona or crew agent). The Flow →
Details pair filter is private to swarm.js (`S.pair`). If another lane wants to
deep-link a pair, NAV can expose `Z.showPair(from, to)`. Ask, and it lands in swarm.js.

## 5. Server (parent): `/api/schedule?agents_only=1` (optional)
The floor polls `/api/schedule` every 10 s (shared cache, ±60 s window) only for
`agents[]`. A flag that skips `items/plans` would make that poll lighter.
