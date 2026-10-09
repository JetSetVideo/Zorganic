# Phase 3.6: Repartition Disks, Share Cones, and Orders

**Gate status:** ✅ passed. 73 unit tests and 8 Gauntlet suites pass in debug
and release, with 0 warnings, 0 crates, and 0 steady-state allocations in
every view and tab.

## Globe: disks and cones (Graphics-Engineer × UI-Architect)

| Element | Encoding |
|---|---|
| **Repartition disk** (replaces the cube) | A donut around each folder. Arcs are its 5 largest children at their **true** shares, in type colours, plus grey "other". Files are a single full ring. The centre folder gets its own donut. |
| **Disk size** | The item's share of the centre folder, normalised and clamped to [min, max] so tiny items stay visible. The label shows the true %. |
| **Cone** | Apex at the centre of the sphere, base on the item's disk. Its width is therefore the item's share of the element at the centre. Cones are translucent, and fainter on the far side. |
| **Level of detail** | On folders with more than 120 items, cones are drawn only for the 60 largest. Disks smaller than 9 pt become plain type dots. Arcs subdivide at about 6 px per piece. |

At 2,000 items the frame takes 5.7 ms p50 (budget 8.33 ms). The first draft
took **16.5 ms**; the budget Gauntlet caught it, and level of detail plus
adaptive arc subdivision fixed it.

## Orders: agent × chrono × calendar (Systems-Architect × Security-Admin)

An **order** is an instruction from the user to one agent, with a
**frequency**, a **period** and an **effect**:

| Part | Options |
|---|---|
| Frequency | once at a time · every N min/h · daily · weekdays · weekly (a chosen day) · any set of days at HH:MM |
| Period | start → end (today, 7 days, 30 days, "for 2 weeks", "until Friday"), optionally **only while the agent is on duty** according to its calendar |
| Effect | post to the team channel · **launch** the agent in Terminal with the order text · **ask AI** as the agent |
| Chrono link | a time-box (25 or 50 min, or "timebox N min") starts the agent's countdown timer when the order fires |

### Ways to create one

- **Mouse:** chips for frequency, time (±15 min, ±1 h), period, on-duty only,
  effect and time-box.
- **Plain language** in the order box, which overrides the chips:
  - "every 15 min during work hours for 2 weeks"
  - "weekdays at 9:30 timebox 25 min, launch"
  - "review PRs every monday and thursday at 5pm"
  - "in 30 min"
  - French: "tous les jours à 18h", "toutes les 2 heures jusqu'à vendredi"

A live preview shows what will be scheduled and its first fire time, or warns
when the order never fires in its period.

### How orders are visible

- **Calendar ring:** each order fire today is a dot just outside the agent's
  24 h ring (grey once past).
- **Week grid:** an accent bar marks every hour cell that contains a fire.
- **Header:** the Team header counts down to the team's next order.
- **List:** each order shows its next fire, its fire count, ▶ (fire now),
  ⏸/resume and ✕.

### Firing rules

The clock fires an order when it is due:

1. The order is posted in the channel (⏰).
2. The time-box timer starts, if one is set.
3. The effect runs through the rights gate:
   - **launch** requires X on the agent's territory (`launch_target`);
     otherwise the refusal is posted ("✗ … was not launched: path is
     outside the agent's territory");
   - **ask AI** discloses only paths the agent can read.

When an order fires after the app was closed, it fires **once** and then
resumes its rhythm; missed slots are not replayed. Orders are saved in
`workspace.json` and exported to `harness.json` with their schedules.

## Evidence

- `orders::tests`: periods with end dates, duty-only skipping, local
  wall-clock daily times and weekdays, one-shot and pause behaviour,
  English and French plain-language parsing, compact descriptions.
- `gauntlet_orders_by_cursor_and_rights_at_fire_time` (all through cursor
  clicks):
  - an order is composed and added;
  - firing it is refused without territory, but its time-box still starts;
  - after assigning `src`, it launches `claude 'refactor src weekdays at 9:30'`
    in `src`;
  - pause stops scheduling;
  - an overdue order fires from `tick()` exactly once.
- Frames: `20_globe_shares`, `24_orders`, `25_orders_channel`.
