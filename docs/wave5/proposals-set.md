# Proposals from the SET lane (web/settings.js, web/settings.css)

## 1. index.html (STYLE) — load the new files
- Anchor: `<script src="views.js"></script>` → add right after it: `<script src="settings.js"></script>` (before `boot.js`).
- Anchor: the `studio.css` `<link>` → add after it: `<link rel="stylesheet" href="settings.css">`.

## 2. views.js (FABRIC) — delete the old Settings block
- Delete from `// ═════════════════════════════ SETTINGS ═════════════════════════════` through the closing `  });` of `Z.register('settings', {…})` (currently lines 283–324). settings.js re-registers `settings` anyway (it loads later), so this is cleanup, not a blocker.

## 3. boot.js / core.js (STYLE) — deep links `#settings/<section>`
settings.js writes `#settings/<id>` while the view is open, clears it on leave, and also remembers the last section in `localStorage['zorganic.settings.section']`. To make a pasted URL open Settings:
- In boot, before restoring `zorganic.view`: `if (/^#settings\//.test(location.hash)) start = 'settings';`
- Other views can deep-link with the new helper `Z.openSettings('plans'|'you'|'ai'|'models'|'learning'|'hardware'|'boundaries'|'security')`.

## 4. core.js (STYLE) — rail keys
- `const KEYS = [...]` still lists `'spatial'` and lacks `'calendar'`. Replace with CONTRACT order: `['control', 'swarm', 'calendar', 'graph', 'studio', 'files', 'docs', 'telemetry', 'settings']`.

## 5. studio.js (INK) — "open bundle" from Settings › Recent AI calls
- Settings sets `Z.studioBundle = <bundle dir>` then calls `Z.go('studio')`. Proposal: in Studio's `render()`, `if (Z.studioBundle) { openSavedBundle(Z.studioBundle); Z.studioBundle = null; }` so the link lands on the exact bundle instead of the Studio home.

## 6. calendar.js (CAL) — link back
- In the model column header, a link `Models in Settings →` calling `Z.openSettings('models')`. Both surfaces POST `/api/agent/model`; Settings' table drops its cached `/api/schedule` after a change.

## 7. Server (parent, src/**) — small API gaps found while building
- `POST /api/learn` has no way to **delete a standing rule**. Proposal: `{verdict:'rule_delete', t}` (or `/api/learn/delete {t}`); Settings would add a 2-click "Remove" per rule.
- `/api/usage.subscriptions[].status`: please document the vocabulary. Settings dashes anything matching `declared|not connected|unknown` (and empty) and offers `active, trial, paused, declared, not connected, cancelled` in the edit form.
- `/api/usage.ai.by_day[].day`: Settings expects `YYYY-MM-DD` in **local** time. If the server uses UTC days, today's bar may land on the wrong day near midnight.
- A 403 from `/api/subscription` whose error text contains the word "token" would trigger core.js' token-reload path. Keep the owner-only message free of "token" (e.g. "owner only: <user> is <role>").
- `/api/team` agents: expose `id` so Settings › Swarm boundaries can show the actor glyph (it falls back to the name today).
