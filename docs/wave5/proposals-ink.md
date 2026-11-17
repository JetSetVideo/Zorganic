# Proposals from the INK lane (studio.js, chips.js, studio.css, inspector.js)

## 1. web/index.html (STYLE) — load chips.js and studio.css
Contract load order already lists them; if not landed yet:

- anchor: `<link rel="stylesheet" href="/app.css">`
  replacement:
  ```
  <link rel="stylesheet" href="/app.css">
  <link rel="stylesheet" href="/studio.css">
  ```
  (place after nav.css / calendar.css if those links exist; studio.css must load AFTER app.css because `.studio5` overrides `.studio` columns.)
- anchor: `<script src="/core.js"></script>`
  replacement:
  ```
  <script src="/core.js"></script>
  <script src="/panzoom.js"></script>
  <script src="/chips.js"></script>
  ```
  (studio.js needs `Z.ChipEditor` and `Z.panzoom`/`Z.zoomControl` at render time.)

## 2. web/inspector.css (parent/proxy, include_str! in src/proxy.rs) — optional
The new `highlight` message flashes a pin with CSSOM (box-shadow/background/transform), so no CSS is required. Optional smoothing:
- anchor: `.zorganic-pin {\n  position: fixed; pointer-events: none; z-index: 2147483645;\n  border: 2px solid #F59E0B; border-radius: 4px;\n}`
  replacement: same block plus `transition: box-shadow .2s, background .2s;` and `.zorganic-pin-badge { transition: transform .2s; }`

## 3. src/proxy.rs — rebuild needed
`INSPECTOR_JS` is `include_str!("../web/inspector.js")`; the new `highlight` / `unpin` messages only reach the preview after a rebuild (ZORGANIC_WEB_DIR does not cover the proxy origin).

## 4. src/serve.rs on_ai Err branch (parent) — confirm event shape
Studio marks an ask row "failed" when an event arrives with `from == agent`, `where == bundle dir`, status `error|denied|warn`. If the Err branch emits with another `from`/`where`, please align it (or add `payload.bundle`).

## 5. GET /api/prompts (parent, optional)
Ink vectors for reopened bundles are kept in localStorage (`zorganic.ink.<dir>`, last 20). A server-side `ink.json` in the bundle (POST /api/prompt `ink: {...}` → write file; list it in `/api/prompts`) would make saved marks editable on any machine.

## 6. docs/INTERACTIONS.md (MAP) — new Studio interactions to inventory
Tab strip (Live / Capture × 2-click / ⋯ Saved), Ink toggle (live overlay), tools P H A B N E X, ⌘Z/⇧⌘Z, Clear (2-click), note drag/edit/delete, chip hover card, chip click → highlight pin / open tab, Backspace removes chip (+ unpins), Send-to toggles (multi, first = TO), Save & send, Ask with their models (per-agent pending/answered), Saved Open / Delete (2-click), compare two captures.
