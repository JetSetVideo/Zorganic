# STYLE lane — proposals and design-language additions

Owner of `web/app.css`, `web/core.js`, `web/index.html`. Nothing here was applied to files outside the lane.

## 1. For `docs/DESIGN.md` (parent merges)

### 1a. Replace the cyan row in §1 Tokens
Anchor:
```
| `--cyan` | `#06B6D4` | **live**: running, streaming, selected |
```
Replacement:
```
| `--cyan` | `#06B6D4` | **live**: running, streaming, the inspect tool while it is on. Never selection, never focus |
| `--rel` | `#A78BFA` | **rights**: grants, rights edges, admin cells |
```
And add a paragraph under the table:

> Selection and focus are **neutral**: selection = brighter `--fg2` border plus a 1 px ring; the focus ring = 2 px `--fg2` outline. Text uses the `*-t` variants (`--cyan-t --amber-t --emerald-t --red-t --rel-t`). These keep the same hue but are darkened in daylight (and red is lightened in the dark themes), so status text stays at WCAG AA on every surface. `--fg3` went from #7C8BA1 to #8A99AF (5.5:1 on cards); in daylight it is #526075.

### 1b. New section, after §3 Depth: "3b. Interaction language"

> Every interactive thing announces itself in five states. They are the same everywhere, so people learn them once.
>
> | State | Buttons / chips | Clickable cards | Rows | Inputs |
> |---|---|---|---|---|
> | rest | 1 px `--line2` border, top highlight gradient, small drop shadow | 1 px `--line` border, inner top highlight | flat | recessed `--well` fill, inset shadow |
> | hover | lifts 1 px, brighter fill, `--fg3` border | lifts 1 px, brighter fill, `--fg3` border, **left accent bar** (status cards keep their coloured left edge) | `--hover` tint | `--fg3` border |
> | active | pressed in (inset shadow, darker fill) | pressed in | `--sel` tint | — |
> | focus | 2 px `--fg2` outline, 2 px offset | same | same | `--fg2` border + 3 px soft `--fg2` halo |
> | disabled | 50 % opacity, dashed border, diagonal hatch, `not-allowed` | 55 % + hatch | — | 55 % + hatch |
>
> - **Pressed toggles** (`aria-pressed=true`, `.on`) sink in with a neutral tint. In a **segmented control** (`.tabs.seg`) the chosen segment rises out of a recessed track instead.
> - **Armed destructive buttons** (`Z.confirm2`) turn amber, read "Click again to …" and pulse softly for 4 s, then disarm.
> - **Static chips** (`span.chip`, `.chip.static`) are flat, with no shadow, so they never look clickable.
> - **Textures**: wells carry a faint 135° hairline pattern; planes a soft top-down sheen; cards a 1 px border and an inner highlight. The contrast theme turns textures off.
> - **Section headers**: the first `h2` / `.panel-head` of a `.panel` is a tinted band across the panel top. A disclosure `summary` shows a rotating ▸ and gets the same band when open.
> - **Empty states**: `.empty` has a dashed border, a textured fill and a ◌ icon, and says what to do next.
> - **Scroll affordance**: scroll areas fade the edge that hides more content (`.can-up/.can-down/.can-left/.can-right`, maintained by `Z.edges()` in core.js). Tables show a shadow under their sticky header instead. Thin scrollbar thumbs are always visible.
> - **Live**: the rail's Z mark turns cyan while any run is live (`html[data-live]`), and so does the left edge of the latest-event strip.
> - **Reduced motion**: no lifts, no arrival animation, no pulses. The states stay distinguishable by border, fill and shadow.

### 1c. §4 W-grammar additions
> - **Teach** row on every W-card: hover or focus shows 👍 / 👎 / ✎ correct / ⚑ rule. ✎ and ⚑ open an inline note (Enter saves, Esc cancels). After sending, the card shows "✓ … learned" in emerald. It posts `/api/learn {agent, seq, verdict, note}`; the agent is `from` when that is an agent, else `to`. Corrections and rules use amber, because they are annotations.
> - **Model badge** `Z.modelBadge(model, source)`: assigned = solid pill; default = dim, italic, dashed; "none — runs commands only" = greyed, hatched `cmd`.
> - **Latest strip**: the segments shrink and ellipsize (WHY first, then WHERE) and are hidden below 980 / 760 px. The whole sentence is always the strip's tooltip.

### 1d. §2 Variants: add to the theme list
> Every theme defines `--line2` (interactive borders), `--hi` (highlight), `--tex` (texture ink) and the `*-t` text variants.

## 2. New helpers on `Z` (core.js) — please adopt

| Helper | Use |
|---|---|
| `Z.confirm2(btn, label, fn?)` | `onclick: (ev) => { if (!Z.confirm2(ev.currentTarget, 'Click again to delete')) return; …delete… }`. Returns `true` on the confirming click. |
| `Z.toast(text, cls?, ms?)` | Bottom-right stack, auto-hides after about 4 s, click to dismiss. `cls`: `ok`, `warn`, `error`, `live`. |
| `Z.modelBadge(model, source)` | Pill for an agent's model (CAL / SET lanes). |
| `Z.kbd(text)` | Key hint `<kbd class="kbd">`. |
| `Z.pathSpan(path, cls?)` | Path that ellipsizes in place, with the full path as `title`. |
| `Z.edges()` | Recompute the scroll fades. Normally automatic (scroll, resize, DOM changes in `#view`, every poll). Call it after you resize a panel yourself. |
| `Z.learned` | `Map(seq → verdict)` of feedback already sent this session. |
| `Z.railKeys` | The 1–9 view order. |
| `Z.wcard(e, {learn:false})` | Hides the Teach row (for tooltips and previews). |

Behaviour changes:
- `Z.status(text, cls)` now **holds** an action message for 4 s. The 1.5 s poll no longer overwrites "saved" or "learned" straight away.
- `Z.go(unknown)` says so in the status pill. Rail buttons whose view never registered are marked `aria-disabled`.
- W-cards only play the arrival animation the **first** time their seq is seen. Feed repaints no longer flicker.

## 3. Class names other lanes should adopt

| Class | Meaning |
|---|---|
| `.card.click` (or `button.card`, `.card[role=button]`) | A clickable card: pointer, hover lift, accent bar, pressed state |
| `.sel` / `aria-current="true"` / `aria-selected="true"` on a `.card` | Neutral selection |
| `.btn.danger` / `.chip.danger` | Destructive action (red outline); pair it with `Z.confirm2` |
| `.chip.static` (or a `span.chip`) | Non-interactive label chip |
| `.tabs.seg` with `.chip[aria-pressed]` | Segmented control (one of N) |
| `table.grid` + `tr.click` / `tr.sel` | Row hover + pointer + neutral selection bar |
| `.empty` | Empty or loading state (dashed + icon) |
| `.panel-head` (first child of `.panel`) | Header band with actions on the right |
| `.qhead` + `.wl` + `.qtitle` | "[WHO] is working…" question header |
| `[data-scroll]` | Opt any custom scroller into the edge fades and visible thumbs |
| `.path` / `.ellip` | Single-line ellipsis (add a `title`) |
| `.ok-text .warn-text .err-text .live-text .rel-text` | Functional text colours (AA-safe) |
| `.mb .mb-assigned .mb-default .mb-cmd` | Model badge (prefer `Z.modelBadge`) |
| `.kbd` | Key hint |
| `--pad` | If a `.panel` uses a non-default padding, set `--pad` to it so the header band stays flush |
| `--sbg` | The surface colour behind sticky headers (set automatically by `.well/.plane/.card`) |

## 4. Colour-meaning fixes made in app.css (lanes, please check your views)
- `table.grid tr.sel` and `.run-item.sel` were **cyan**. They are now neutral (`--sel` tint plus an `--fg`/`--fg2` bar or ring).
- `.prov-user` (Graph) was **cyan**. It is now a solid neutral pill; "declared" stays dashed. *NAV: if "user-connected" needs its own meaning, use a glyph such as "✓ user", not a functional colour.*
- `.link` (Docs) was **cyan**. It is now a neutral dotted underline; these spans are not clickable anyway.
- `.wl.big` "NOW" is only cyan inside `.now.live`.
- The Telemetry calendar's `.today` was cyan. It is now a neutral ring.
- The focus ring was cyan. It is now `--fg2`.
- `.pill.ok` (status) was grey. It is now emerald (success).
- Daylight: the glyph monogram was dark on a dark fill and is now light (`.glyph text`).

## 5. Notes for specific lanes
- **FABRIC** (control.js, views.js) has no CSS file. app.css now styles its new classes: `.panel-head`, `.qhead`, `.qtitle`, `.panel-explain`, `.wl.sub`, `.control-top`, `.next-panel`, `.next-strip`, `.next-item`, `.next-title`, `.trio.quad`, `.team-body`, `.sw-host`, `.live-text`, `.li.declared`, `.chip.static`, `.tabs.seg`, `.files-map-head`, `.files-stage`, `.tele-panel`, `table.hover-rows`, `.trow .tw`, `.md-file[aria-current=true]`. In views.js the Files tree rows are `div.trow` with `tabindex=0`; they get hover, active and focus states. Add `role="treeitem"` to the search-result rows too.
- **NAV / graph.js**: the Graph › Tables rows have `onclick`. Add `class: 'click'` to the `<tr>` so they get the pointer cursor.
- **graph.js line ~166**: the "Delete…" button (`btn ghost warn-text`). Switch it to `btn danger` and `Z.confirm2(ev.currentTarget, 'Click again to delete')` (contract: destructive = two clicks).
- **swarm.js**: the "■ Cancel" run button is destructive. Use `Z.confirm2`.
- **CAL**: use `Z.modelBadge(a.model, a.model_source)` in the model column. Wrap it in a `button.chip` if it opens an editor. The telemetry `.cal`/`.d` classes belong to app.css (Telemetry), so prefix calendar.css classes (e.g. `.tl-*`) to avoid collisions.
- **INK**: capture delete should use `Z.confirm2`; `Z.toast` covers "saved / sent to N agents".
- **SET**: the subscription "clear" and reset-model actions should use `Z.confirm2`; `.sec > summary` already has the band and caret.

## 6. Not verified (no shell, no browser in this lane)
- No rendering pass or browser smoke test was run. The contrast ratios were computed by script from WCAG relative luminance: fg3 is 5.53 on carbon cards and 4.81 on hovered cards; daylight fg3 is 4.9 on the well; `*-t` is ≥ 4.74 on every surface checked. Before the change, daylight fg3 was 3.65 on the well (a fail).
- `mask-image` fades: the unprefixed form needs Chrome 120+ or Safari 15.4+; `-webkit-mask-image` is also set. `:has()` is used only for the table header exception and for `label.chip` with a checked input.
