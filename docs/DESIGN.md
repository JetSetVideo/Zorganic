# Zorganic design system

One rule above all: **every screen answers WHO · WHAT · WHERE · WHEN · FROM → TO · WHY · STATUS without a click.** The rest of this file explains how.

## 1. Tokens (root state → CSS variables)

The palette is declared once in Rust (`serve::PALETTE`). `/api/state` sends it down, and `core.js` writes it into CSS variables. Nothing below the root hard-codes a functional colour.

| Token | Value | Meaning — never used for anything else |
|---|---|---|
| `--primary` | `#0B0F19` carbon slate | base surface |
| `--secondary` | `#F1F5F9` silver | primary text |
| `--cyan` | `#06B6D4` | **live**: running, streaming, selected |
| `--amber` | `#F59E0B` | **warning**: denied, attention, user annotations |
| `--emerald` | `#10B981` | **success**: passed, saved, efficient |
| `--red` | `#F43F5E` | failed (status chips and borders only) |

Spacing runs `--s1…--s5` (4/8/12/16/24). Radii run `--r1…--r3` (6/10/14). The type scale is `--fs-s`/`--fs`/`--fs-l` (11.5/13/15), with SF Pro for text and SF Mono for paths and commands.

## 2. Variants: one per person, same meaning for everyone

Each **user** entity in the graph carries `theme`, `density` and `accent_hue`. You set them in Settings › You & design variant, and they are saved on the user, not on the machine.

- Themes: `carbon` (default), `graphite`, `daylight` (light), `contrast` (high contrast).
- Density: `comfortable` or `compact`.
- Accent hue: a personal tint for your own avatar.

Variants change surfaces, spacing and personal tints only. **The functional colours never change**, so a screenshot from one person means the same thing to another.

## 3. Depth: parent → sibling → child

| Layer | Class | Look | Used for |
|---|---|---|---|
| Parent | `.well` | recessed (inset shadows) | containers you look *into*: rail, feed, inspectors, the scene |
| Sibling | `.plane` | floating (outer shadows) | peer panels side by side |
| Child | `.card` | crisp micro-card | one item: an event, a step, a node, a persona |

## 4. W-grammar (the components that answer the questions)

- **Micro-labels** `.wl`: uppercase WHO, TO, WHAT, WHERE, WHEN, HOW, WHY, NOW, LATEST, FROM. Every datum sits next to the question it answers.
- **Actor** `Z.actor(id)`: glyph plus name. The glyph **shape is the kind** (● user, ⬡ agent, ◎ team, ■ device, ◆ software, ▭ service, folder = project, cylinder = storage, ✦ system). The monogram identifies the actor. Its **identity hue** comes from a spectrum that avoids cyan, amber and emerald, so identity is never confused with status.
- **Status chip** `Z.statusChip`: symbol, word and colour (▶ started, ✓ ok, ▲ warning, ✕ failed, ⊘ denied, ↷ skipped). Each one is readable without colour.
- **W-card** `Z.wcard(event)`: WHO → TO, status, WHEN (clock plus "x min ago"), WHAT, WHERE, HOW, WHY, and the run/step it belongs to.
- **Latest strip** (bottom of every screen): the newest event as one sentence.
- **Top bar**: WHERE (view), WHO (active user), WHEN (clock), and the global status.

## 5. Motion

- **Swarm floor**: a working persona's ring spins in cyan and its glyph breathes. Each new event sends a packet along a curve from FROM to TO (ease-out, 900 ms). The newest edge carries a label saying what was said.
- **Docs**: rows ⇄ board uses FLIP with a spring curve (`--spring`).
- **Cards** fade in from 6 px above when they arrive.
- `prefers-reduced-motion` turns all of it off. The information stays, because state is always text too.

## 6. Rules of thumb

1. Never show a number or status without its WHO and WHERE nearby.
2. Each reason (WHY) gets its own line in italics.
3. Declared-but-not-connected assets are dashed and dimmed, never hidden.
4. A right is never shown without its proof chain one click away (Graph › Rights).
5. No inline styles or scripts. The CSP forbids them, and the UI must pass with 0 violations.
