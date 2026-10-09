# Phase 3.5: Storage Shares, Glass Globe, Sunburst, Team Calendars, and Rights Enforcement

**Gate status:** ✅ passed. 67 unit tests and 7 Gauntlet suites pass in debug
and release, with 0 warnings and 0 crates.

## What changed

| Request | Implementation | Evidence |
|---|---|---|
| See each subfolder's **share of storage**, with min/max so tiny items stay visible | `shares()` makes each item's size a fraction of the folder total, clamps it to [max(0.3 × equal, 0.2 %), cap], then renormalises in 3 passes. The cap is 32 % on the globe and 60 % on the sunburst. Labels always show the **true** share. | `share_clamps_are_valid_for_any_count` (the Gauntlet caught a `clamp` panic at n = 600 before this fix). Frames 20 and 21. |
| **Transparency** so folders behind stay visible | Globe nodes are translucent "glass" boxes (front 62 %, far side 30 %), depth-sorted, with the centre drawn between the far and near hemispheres. | Frame 20 |
| **Spread** the content | Even Fibonacci lattice. Ranks are scattered with a stride coprime to n so big items never cluster. Then up to 24 rounds of on-sphere repulsion using real radii. The layout is cached and recomputed only when the folder changes. | Frame 20; globe stays inside budget at 2,000 items |
| **Click a folder → it flies to the centre and its subfolders open** | In Globe and Circles, one click on a folder dives into it. The camera animates `fly` 0 → 1: the folder travels from the click point to the centre while its children grow out from it. Clicking the centre goes back up. | `gauntlet_globe_dive_and_team_enforcement_by_cursor` |
| **Radial 3D** | Circles is now a 2.5D sunburst on a tilted plane. Each arc's angle is its normalised share, and each parent's arc is subdivided by its children (three levels). | Frame 21 |
| **Local time** | `clock.rs` calls `localtime_r(3)` (no date crate), so macOS owns time zones and daylight saving. The toolbar clock opens the Team view in one click. | `local_time_is_consistent_with_utc_offset` |
| **Calendar ring around each agent sphere** | Team view: each agent is a shaded sphere with a 24 h ring. Today's hours are lit in the agent's colour, a needle marks now, and an inner arc shows the timer. | Frames 22 and 23 |
| Agents as **timers**, **calendars** with regular hours | Week grid (7 × 24, click to toggle an hour), presets (9–17 weekdays, nights, 24/7, clear), countdown and stopwatch timers, and an on-duty countdown ("on duty · 4h 16m left"). | `calendars_duty_and_team_load` |
| **Share calendars and spaces** | A calendar can be shared or private; the team's load shows as dots on the grid. A space can be shared with another agent (`share_space`). | `sharing_spaces_needs_admin_and_is_capped` |
| **Reusable sub-agents** | Templates (Reader, Coder, Night librarian, or your own "Save as template"). In a hierarchy, a new agent from a template becomes a sub-agent of the selected agent. | `templates_and_roundtrip` |
| **Hierarchical or flat** organisation | `Org::Hierarchy`: rights are capped by the parent chain and messages follow the chain of command. `Org::Flat`: each agent keeps its own rights and anyone may message anyone. | `subagents_are_capped_by_parent_in_hierarchy_only`, `messaging_follows_the_organisation` |
| **Agents discuss** | Team channel: speak as yourself or as any agent, address everyone or one agent. With an AI provider, 🤖 Reply has the agent answer in character. | Frame 22 |
| **Respect administrative rights** | The single enforcement gate is described below. | Unit tests plus the cursor-level Gauntlet |

## The enforcement gate (Security-Admin × Systems-Architect)

```
can_access(agent, path, right)
  1. the agent must govern the path:
       own assignment (inherited down the subtree)
       or a grant shared with it
  2. the right must be among its usable rights:
       own territory   → effective_rights(agent)
       granted territory → grant.rights ∩ effective_rights(agent)
  3. effective_rights:
       Hierarchy → own ∩ parent ∩ grandparent …
       Flat      → own
  Admin implies R, W, X.

share_space(from, to, path, rights)
  requires: can_access(from, path, ADMIN)
  grants:   rights ∩ effective(from) ∩ {R, W, X}   (Admin is never delegated)

launch_target(agent)
  requires: can_access(agent, its territory, X)

can_message(from, to)
  Hierarchy: parent ↔ child, siblings; broadcast only by root agents or admins
  Flat:      anyone
  the user may always talk

agent_brief(agent)
  the LLM is told only the paths the agent can actually read
  and is instructed to refuse anything outside its rights
```

A refused action is never applied silently. The toast names the missing right
(for example "needs the X (execute) right" or "hierarchy: only parent,
children and siblings may talk"), and a refused message stays in the draft
box.

## Performance (release, 2,000-item folder)

| View | p50 | Notes |
|---|---|---|
| Globe | 5.2 ms | Was 8.77 ms over budget with per-frame relaxation and 600 nodes. Fixed with a cached layout and a cap of the 400 largest items, with an on-screen note. |
| Circles | 1.0 ms | |
| Carousel | 1.1 ms | |
| List | 4.1 ms | |
| Grid | 3.3 ms | |
| Team | 2.0 ms | Ticks once a second for the clock, needles and timers. Otherwise the clock wakes the loop once a minute. |

Steady-state allocations are 0 in every view, including Team.

## Not verified

**🤖 Reply** (an agent answering through an LLM) was not called against a real
provider in this session, because no API key is stored. Request
construction, the rights-filtered brief, and posting the reply through
`can_message` are covered by code paths and unit tests. A live round-trip
is not.
