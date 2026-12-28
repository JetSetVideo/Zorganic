# Projects: goals, zones, the relay and power

View **⚑ Projects** (key `0`). Logic: `src/fleet.rs` (pure, tested). Server: `src/serve/fleet.rs`.
UI: `web/fleet.js`. Agents run through `src/missions.rs`. Data: `<data>/fleet.json`, `<data>/missions/`.

## Words

| word | meaning |
|---|---|
| **Project** | one folder on this computer, or one GitHub repository |
| **Goal** | an outcome wanted in a project; it owns 1 to 12 ordered steps |
| **Step** | one time-boxed task for one agent |
| **Zone** | the folders a step may change; empty = the whole project |
| **Mode** | `edits` (needs W) · `checks` (X: builds and tests, no edit tools) · `reads` (R) |
| **Relay** | the timer: when a step ends, it starts the next one |
| **Baton** | the report a step hands to the next; its last line is `BATON: done`, `partial` or `blocked` |
| **Power** | an agent's rank and share of the capacity; rank 1 is the **lead** |
| **Help** | another agent retries a failed step |
| **Cover** | a free agent takes a step whose own agent is busy |
| **Target** | an element picked with Inspect; `@[name]` points at it in a prompt |

## Shapes and colours (`Z.stepMark`, same in Projects and Calendar)

| shape | meaning | colour |
|---|---|---|
| ● with a check | done | emerald |
| ⬡ in a ring | running; the ring is the time used | cyan |
| ◆ with a number | next; the number is its place in the queue | the agent's own colour |
| ○ | later | grey |
| ⯃ with `!` | needs you | amber |

A folder is filled with the colour of the agent who may change it. `▲` = two goals claim the same folder.

## The relay

Twice a second: read running agents, close finished steps, start the next ones.

1. Queue order: goal priority, then the agent's rank, then the older goal. A goal with a start time waits for it.
2. The lead may hold up to half of the places (rounded up), everyone else one.
3. If the agents of all ready steps are busy, the best free agent with the right covers.
4. A step ends well only when the run succeeded, the report says `done`, and every changed file is inside its zone.
5. A failed step goes once to a helper. After that, or when the agent says `blocked`, or on a zone breach, the goal stops and asks the owner: *Try again*, *Accept and continue*, or *Skip*.

Safety: a new goal is a draft; nothing runs until **Start**. All steps of a goal share one git worktree on
branch `zorganic/g<id>-<project>`, so your folder is untouched. Nothing is pushed or merged. A folder without git
needs an explicit tick to let agents edit it directly. Read-only projects are never edited. If Zorganic closes
during a step, that step starts again next time.

Runs use Claude Code (`claude`) and count against that plan.

## Power

`quality = 45 % reliability + 25 % rights + 15 % feedback (👍 👎) + 15 % experience`, from counted results only.
The lead is the best quality, or the agent you pin with **Lead**. Among agents with open work the lead gets
at least 40 % and at least 1.5 × the next one; the rest is split by quality². The share is a display of who carries
the work; what it changes in practice is the model, the queue order and the number of places.
Default model: lead `opus`, ranks 2–5 `sonnet`, others `haiku`. A Claude model assigned to an agent wins.

## Launch, inspect, copy

`▶` starts the project (`deno task`, package script, or a static server; or your own command), opens Studio
and switches Inspect on. Click or Enter picks; ↑ ↓ ← → walk to parent, child, siblings; Tab reaches what is behind.
Each pick becomes a target with its parameters as tags; click a tag to write “… from X to ”.
**Copy exact prompt** gives: task, targets (source line where it is drawn and styled, size, styles, props, CSS rules,
variables, picture weight), rules, done-when, context (`src/prompt.rs`). **Make it a goal** hands it to the relay.

Source lines come from React (≤ 18) or Vue dev builds when they report them, else from a search by component, id,
class (CSS Modules included) and text; the prompt says which, so a guess is visible as a guess.

## API

`GET /api/fleet` · `/api/fleet/tree?path=|github=` · `/api/fleet/log?mission=` · `/api/fleet/diff?goal=`
`POST /api/fleet/goal` · `/act {goal, act: start|pause|stop|accept|skip|delete}` · `/settings` · `/launch {path, cmd?}` · `/clone {github}` · `/api/prompt/preview`
