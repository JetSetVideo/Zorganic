# Main page (the Z button)

## Game layer, categories and deadlines (web/game.js, src/game.rs)
- **Points come from real work only.** `GET /api/game` reads the Terminal workspace logs and returns events: dispatch, turn, idea, order, done, error.
- **XP:** dispatch 15 · finished turn 10 · idea 5 · order 5 · goal done (a reply that ends with `STATUS: done`) 50.
- **Combo:** turns less than 15 min apart chain, ×1.5 at 3 and ×2 at 6.
- **Level:** floor(sqrt(xp/40)) + 1.
- **Streak:** consecutive days with a finished turn. Today counts until midnight.
- **Daily quests:** dispatch 1, send 3 ideas, get 8 turns finished, move 2 projects.
- **14 achievements.** The first load only records which ones are already earned; later unlocks show a toast and confetti.
- **Celebrations:**
  - each new event pops "+XP" over the clock;
  - a finished turn makes the hand flash;
  - a finished goal or a level-up throws confetti;
  - a combo shows "COMBO ×N".
- **Nudges:** the HUD says when nothing runs, when the streak would end at midnight, or how many minutes are left to keep a combo.
- **Clock:** every frame moves only the amber seconds hand; the main hand, arcs and texts move once a second. With reduced motion everything moves once a second.
- **Categories:** Games, Film & video, Media software, AI & tools, Trading & finance, Web & sites, Lore & writing, System & infra, Other. They are guessed from the project name and its parent folder; ⋯ on a card overrides the guess.
- **Planning fields:** ⋯ on a card also sets the deadline (YYYY-MM-DD) and priority (0–3 ★). They are saved in `<data>/projplan.json` via `POST /api/game/project`.
- **Filters and deadlines:** chips filter projects by category. Cards are sorted by: running, then priority, then nearest deadline. The Deadlines list shows days left (amber ≤ 14 d, red ≤ 3 d, pulsing when late).

Press **Z** at the top left, or the `z` key. A new window opens here; a reload stays on the view you were on.
UI: `web/home.js`. Data: `GET /api/home` (`src/serve/home.rs`), who is running: `src/live.rs`.

## The clock

- One full turn is **1 hour** (minutes on the rim) or **12 hours**.
- Each running agent has a ring. Its arc starts when it started and ends at the cyan hand, which is now. A run longer than one turn fills its ring.
- Subagents ride thinner rings right outside the agent that started them, and hang from it in the list below.
- A dotted line runs to the expected end, when there is a time box (relay runs).
- A diamond on the rim is a step or block that starts within this turn.
- The centre counts the projects. Each dot is one project: cyan = an agent works on it, white = it has an open goal, hollow = only on GitHub. Click a dot to open it.

## Who counts as running

| source | running means | subagents |
|---|---|---|
| Hermes (`~/.hermes/state.db`) | a turn in progress | open `subagent` sessions active in the last 30 min |
| Claude Code (`~/.claude/sessions`) | status `busy` and the process is alive | `subagents/*.meta.json` without `finished` |
| Relay, project checks, duos, design swarms | running in Zorganic | those of the Claude Code run |

An agent that waits for you is not running. Everything is read-only and refreshed about every 3 seconds.
`≈` before a project name: Zorganic worked it out from the folders in the agent's recent calls.

## Plans and percentages

Order: needs you, running, next, not started, finished (12 h); then calendar blocks; then checklists.

| plan | percentage |
|---|---|
| Goal | finished steps plus the used share of the running step's time box, weighted by minutes. A running step never shows more than 95 % |
| Project check | finished checks, a running one counts half |
| Task list of a Hermes agent | finished tasks, a running one counts half; subtasks count instead of their parent |
| Reserved time (calendar block) | time used; it says nothing about the work |
| Checklist (`- [ ]` lines in your own active projects) | ticked boxes, exact |

`≈` marks an estimate. Task lists of Claude Code sessions started outside Zorganic are not read.

## Clock redesign, project queue, workable switch, thumbnails (web/clock.css, src/game.rs)
- **Clock:**
  - a bezel and a gradient face;
  - a soft wedge showing how much of the hour (or half-day) has passed;
  - bold quarter numerals;
  - 48 ticks in 12 h mode;
  - a thick white hour hand plus the amber seconds sweep;
  - a digital time in the centre with live seconds, "N projects running", and the next queued project.

  A legend sits under the clock: running cyan, queued amber with its number, workable green, not mine hollow.
- **Queue:**
  - Drag a green project card, or its dot, onto the clock (or press "+ queue") to queue it. Escape cancels any drag. A project that is already queued keeps its place. The dashed rim spins while you drag and turns solid amber when the drop will land.
  - The queue is stored in `<data>/queue.json`.
  - A dispatcher thread checks every 10 s and starts the next workable project when fewer than *parallel* (1–4) dispatched agents are busy. The owner's own orders get 6 keep-going turns, routines 12. Agents push only where auto-push is on.
  - One entry per project for the owner's order, plus one per routine: neither replaces the other.
  - An item leaves the queue only after its agent really started. If the start fails, the queue pauses and shows why.
  - `day_limit` (default 40, 0 = none) caps automatic turns per project and day.
  - Routes: `POST /api/game/queue/{add,remove,set}`. The queue is also returned in `/api/home`.
  - Under the clock you can remove items (✕), change how many run at a time, and pause or resume the queue.
- **Workable switch (green light):**
  - The switch on each card is the project role: `active` means agents may work there; `readonly` means locked.
  - It is stored via `POST /api/pm/role`. Repos whose GitHub owner is not JetSetVideo start locked; until GitHub was checked, the repo's own `.git/config` decides. Locked projects refuse the smiley, the queue, routines and further automatic turns.
  - Locking a project also removes it from the queue, and the queue refuses locked projects.
  - "● Mine only" (on by default) hides locked projects from the cards and the clock.
- **Thumbnails:** `GET /api/game/thumb?path=` returns a data URL. It looks for an image named screenshot/preview/cover/banner/hero/og/demo in the project root and in docs/, screenshots/, assets/, public/, .github/ and similar folders. If there is none, it uses the first local image in the README (2 KB–900 KB, inside the project). Otherwise the card shows the project monogram.

## Core, bezel, sync / plan / last-worked badges
- **Core:**
  - Drawn last, so it sits above every ring.
  - Domed gradient with an outer drop shadow and an inner shadow (SVG filters `ckOuter`, `ckInner`).
  - The time (36 px) and the lines under it are engraved (`ckEngrave`: dark cut above, light lip below).
  - A radial shade (cyan to violet) slowly rotates and breathes. Each agent running speeds the pulse up (9 s minus 1.6 s per agent, minimum 2.4 s) and makes the glow stronger.
- **Bezel:**
  - A knurled outer ring (120 notches) you can drag like a dive-watch bezel. It keeps spinning after you let go, then springs to a 2.5° notch.
  - Arrow keys turn it by 2.5° and Page Up/Down by 15°.
  - Its amber ▼ marks a check-in time ("check-in 19:17 · in 12 min" in the core). A toast fires when the hand reaches it.
  - The check-in is a stored moment, so it survives a switch between 1 h and 12 h and fires in every view. Click the ring to set it, double-click or Delete to clear it.
- **Sync badge on cards** (two curved arrows, with the word auto or manual):
  - Grey: not checked yet. Orange: commits not pushed, uncommitted files, or GitHub is newer. Green: in sync. "no GitHub" and "not mine" say so.
  - Checked at start, every 5 minutes and after each agent turn; the tooltip says how long ago.
  - Auto means agents commit and push after each step (`autopush` in projplan.json). Turning it on asks first. The limits (no force-push, check for private data) are instructions to the agent, not enforced by the program.
  - Clock dots that are not synced get a dashed orange ring.
- **Plan badge:** "☰ N planned" when goals or checklist tasks exist (the agent follows them). "✦ agent decides" when there is no list.
- **Last worked:** "⟲ N ago", the later of the last commit and the last agent workspace activity in that folder.

## Routines, trails, project history (src/game.rs, web/routines.js)
- **Routines (periodic work):**
  - A routine is a project, a kind, a frequency (1 h … weekly), a specialist agent, notes, and on/off. Stored in `<data>/routines.json`.
  - 18 kinds, each with a default agent and a playbook, `docs/routines/<kind>.md` (also built into the binary).
  - Due routines enter the queue; one that is queued or still running waits. After the computer was off, an overdue routine runs once.
  - The position in a loop moves only when a step is really finished. A step that ends unfinished twice in a row is skipped.
  - Inside a loop the next step follows at once; the frequency is the pause between two full loops.
  - Switching a routine off or deleting it also removes it from the queue.
  - Routes: `POST /api/game/routine/{save,toggle,remove,restore,run,here}`; `GET /api/game` returns `routines` (with `next`, `locked`, `from_host`) and `kinds`.
- **Main page panel:** routines are grouped by agent, so each agent's list of future work is visible. Each row has an on/off switch, the next run, ▶ run now, ✎ edit and ✕ delete. Quick buttons add Explore, Refine, Test, Optimise or Check.
- **Trails on the clock:** every finished agent turn is drawn as an arc on the band just outside the project nodes. Green means done, red means failed, and agent hue means a normal turn. Hovering shows the agent, the times and its reply.
- **Planned runs on the clock:** routine runs show as hollow amber diamonds on the rim.
- **Calendar:** agent turns (`turn` items: done, failed, running, interrupted) and planned routine runs (`order` items, ↻) come from `/api/schedule`. Terminal and routine agents get their own lanes (`term:<Name>`).
- **Project history (⏱ on a card):**
  - the last 40 commits;
  - the last 50 agent turns and the next 10 planned runs;
  - the project's routines, with "+ Routine";
  - the tail of `docs/agent-log.md`.

  Route: `GET /api/game/changes?path=`.

## Keep-going loops, agent workshop, compression policy, multi-machine sync
- **Loop patterns:** a routine can have a cycle, and each run does the next kind in it, forever.
  - Deep dive: explore → refine → test → optimise → judge → docs
  - Visual loop: screens → video → ux → a11y → judge
  - Language loop: vocab → refine → docs
  - Release loop: check → rebuild → test → version
  - Hygiene loop: check → deps → security → refactor
- **Anti-stop (src/term.rs):** the program checks, it does not take the agent's word.
  - After each turn it reads `docs/agent-plan.md`. "Done" with open `- [ ]` items is refused, and the agent is sent back with the list.
  - "Done" without any checklist is refused once. `- [!] blocked: reason` does not count as open.
  - Two automatic turns that change neither the plan nor the repo end the run as "stuck".
  - A failed turn is retried once after 60 s, in a fresh session if it timed out.
  - A run cut short by a restart or the daily limit resumes by itself. Workspaces from older versions never do.
  - A new idea from the owner reopens a finished run.
  - Limit: this checks the plan file, not the quality of the work.
- **Agent workshop (⚒ in Routines, or click an agent chip on a card):**
  - Each agent's profile has a speciality (sent as its role), provider, model, max tool turns and compression mode. Stored in `<data>/agents.json` via `POST /api/game/agent`.
  - The workshop shows each agent's list of work and lets you assign more.
  - Queued and routine runs use the profile.
- **Cards** have three lines: switch, name and agents; sync, plan and last worked; last change and next run. Category, history and "+ queue" sit below, quieter.
- **Default agent:** open an agent from a card and choose "Make default for this project". Without a choice it is Scout.
- **Routine rows** show the step of the loop, turns used today, and "runs on <machine>" with a "Run here" button. Deleting one can be undone.
- **Side bar:** Main, Projects, Calendar, Agents and Settings share the full height; the other views are under More.
- **Compression policy (src/term.rs):**
  - An explicit per-agent setting wins; the default is auto.
  - The owner's words are sent unchanged. In a resumed session they come with one line of rules, not the whole playbook again.
  - Automatic turns: role, rules, goal, commands and code blocks are never cut. Only the chat history between agents is summarised.
  - Role, goal or push changes are sent again to a running session.
  - After 4 automatic turns a fresh session starts, because re-reading the history costs far more than the prompt. The plan file carries the state.
- **Multi-machine sync (src/sync.rs):**
  - Set a shared folder (OneDrive, Syncthing, a network drive), a machine name and the same pairing code on every machine. Without the code, machines see each other but share nothing.
  - Each machine writes only `hosts/<host>.json`, signed with the pairing code (HMAC-SHA256). Unsigned or altered files never reach an agent.
  - Shared: routines, locks, agent profiles, category, deadline, priority. Local: auto-push, pause, XP, logs.
  - The latest edit wins by revision number, not by clock. A routine runs only on its own machine ("Run here" moves it).
  - A project a live machine is working on is skipped. Two machines started by hand within the folder's sync delay can still overlap.
