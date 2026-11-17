# Phases 2–3: Data Engine, Spatial Views, Agents Harness

**Gate status:** ✅ passed, v0.1.0-alpha+explorer, 2026-10-09.

**Agents on duty:** Orchestrator, Systems-Architect, Database-Engine,
Graphics-Engineer, UI-Architect, UX-Researcher, AI-Integrator,
Security-Admin, Tester-Automated and Tester-VisualUX.

**Reference machine:** MacBookPro18,1, M1 Pro (8P + 2E), 16 GB,
macOS 14.6.1, French AZERTY keyboard.

## What was built (Gall's Law order)

| # | Layer | Module | Gate evidence |
|---|---|---|---|
| 1 | Index arena + parallel `read_dir` worker pool; storages = Home, iCloud Drive, `~/Library/CloudStorage/*`, `/Volumes/*` | `fsindex.rs` | Fixture tree: sizes aggregate up the chain, skip-list honoured, path ↔ id round-trip |
| 2 | Offline query language + natural-language hints + set algebra (∩ ∪ − △ ¬) | `query.rs` | "uncompressed video files modified last week … grid" parses to kind:video, raw extensions, mod<7d, layout=grid |
| 3 | Agents harness: agents, sub-agents, rights R/W/X/Admin capped by the parent, shared skills, path-inherited territory, `harness.json` manifest | `agents.rs` | Capping, inheritance, prefix-boundary and round-trip tests |
| 4 | Retrieval: BM25 over text files, optional remote RAG, LLM via OpenAI-compatible / Anthropic / custom ("Jev") endpoint through system curl, key in Keychain | `ai.rs` | Ranking + snippet test; request and answer shapes for all providers; a curl failure is an error, not a crash |
| 5 | Rebindable shortcuts with an AZERTY preset and input-source auto-detection | `shortcuts.rs` | `com.apple.keylayout.French` → AZERTY, persisted (verified on this Mac) |
| 6 | Engine primitives: AA convex polygons, lines, discs, emoji sprite atlas, nested clip stack | `gfx.rs` | Pixel tests |
| 7 | Scenes: Globe, Circles, Carousel ⇄ 2.5D List, Grid, Sets (Venn), Results | `scene.rs` | Frames 10–19 + budget test |
| 8 | Mouse-only interaction: click / double-click / drag / wheel / mouse back button, inspector, breadcrumbs | `app.rs`, `window.rs` | Cursor-simulation Gauntlet |

## Visual encoding (Graphics-Engineer × UI-Architect)

| Signal | Encoded as |
|---|---|
| Type | Hue of the case, cube or disc, plus an emoji icon (📁 💻 🎬 🖼️ 🎵 📦 📕 ☁️ 💽 …) |
| Modified date | Saturation (fresh files glow; old ones fade toward slate) |
| Size | Case depth, cube size, disc radius, grid size bar (log scale, green → red) |
| Access frequency | Elevation on the globe and carousel (from per-path visit counts) |

## Gauntlet dialogue (abridged)

> **WHO:** Database-Engine.
> **WHAT:** a `Tree` arena of `u32` ids, plus an `Indexer` whose workers
> only list directories.
> **WHERE:** back end.
> **WHEN:** `tick()` drains at most 512 listings per loop and repaints at
> most 8×/s while indexing.
> **WHY:** making the main thread the only writer removes every lock from
> the hot path. Breadth-first order shows shallow levels within
> milliseconds, and entering an unscanned folder jumps the queue.
> **HOW:** checked by `parallel_index_aggregates_and_resolves_paths`. On
> this Mac the run hit the 400,000-node safety cap after ~8 s, at 147 MB
> peak RSS.

> **WHO:** Graphics-Engineer.
> **WHAT:** a software 3D path covering an orbit camera, flat-shaded
> cuboids culled by screen winding, painter's sort on stack arrays, and
> sprite-cached emoji.
> **WHY:** no GPU dependency at this phase, and every frame stays measurable.
> **HOW:** the first carousel draft showed back faces on the left. The
> VisualUX frame caught it, and a numeric test then found the real cause:
> cases turn edge-on at ±1.07 rad from this camera, not at π/2. The window
> is now culled at 1.0 rad, and `carousel_boxes_face_the_camera_on_both_sides`
> pins that boundary.

> **WHO:** Tester-Automated → Optimizer-LowLevel.
> **WHAT:** the zero-allocation gate failed three times during this phase:
> - breadcrumbs: `chain()` returned a `Vec`;
> - Venn: counts were merged into a `Vec` every frame;
> - inspector: a path `String`, a date `String` and a governing-agents `Vec`.
>
> **FIX:** a stack chain (`chain_into`), cached counts, cached inspector
> strings, `Utc` and `Hb` Display types, `governing_iter`, `ordered_into`,
> and `display_into`.
> **HOW:** `gauntlet_every_view_and_panel_is_allocation_free` covers all 7
> views, all 7 Settings tabs and all 3 Agents tabs.

> **WHO:** Tester-Automated.
> **WHAT:** on a 2,000-item folder the globe ran at 12.9 ms p50, over the
> 8.33 ms budget.
> **FIX:** level of detail. Small or far-side nodes become single discs,
> spokes are dropped above 200 nodes, and the globe is capped at 600 nodes.
> **RESULT:** 6.05 ms.

## Attestation

| Check | Result |
|---|---|
| Unit tests | 60/60 |
| Gauntlet (6 integration suites) | 6/6, debug and release |
| Warnings | 0 |
| Crates | 0 (`Cargo.lock` lists only `zorganic`) |
| Steady-state allocations | 0 in every view and panel |
| 3-Click Law (BFS over view × panel × tab) | **1 click:** select, navigate, search, every view, inspector operations, assign agent. **2 clicks:** tabs, rights, agent creation, set operators. **3 clicks:** Regenerate / Copy Secret_ID, Rebind, Export harness, AI provider, keyboard preset, Rescan |

Frame budget on a 2,000-item folder, release, p50:

| View | p50 |
|---|---|
| Globe | 6.05 ms |
| Circles | 2.50 ms |
| Carousel | 1.10 ms |
| List | 4.22 ms |
| Grid | 3.74 ms |

## Known limits and next gates

- **Index cap.** 400,000 nodes, about 50 MB. A real home folder exceeds it.
  Next: on-disk B+tree / LSM store (Database-Engine) so indexing can resume
  and sizes persist.
- **Rendering.** Software rendering is enough for 2.5D at ≤ 2,000 visible
  items. A 3D globe of 100k nodes needs the Metal path.
- **Not built yet:**
  - file previews (thumbnails on case fronts);
  - drag-and-drop file moves;
  - text selection in notes;
  - remote multi-device sync (Phase 4).
- **AI.** Verified offline, plus request and response shapes. No live
  provider call was made: that needs your API key, stored through
  Settings › AI.
