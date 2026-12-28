# Video/Motion Review Routine
> Speciality: motion analysis. Record gameplay and UI flows, study the frames, fix timing, feedback and frame drops.

## Before you start
- Read `README*`, `AGENTS.md`, design notes, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find how to run the project and where motion lives: CSS transitions, tweens, game loop, sprite sheets.
- Keep clips and frames in a temp folder outside the repo, or in an ignored `tmp/video/`.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Record <flow> for 10 s, extract the frames
   - [ ] Measure the frame times of <flow>, note frames over 20 ms
   - [ ] Rank the motion problems seen in the frames
   - [ ] Ease the <menu> transition, 200 ms instead of linear
   - [ ] Give <hit> feedback within 100 ms
   - [ ] Re-record <flow>, compare before and after
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Record** 5-15 s per flow (first load, menus, core loop, hit, win, loss, UI feedback): Playwright `recordVideo`, `MediaRecorder` on the canvas, or `ffmpeg -f x11grab -framerate 60 -i $DISPLAY -t 10 flow.mp4`.
3. **Extract.** `ffmpeg -i flow.mp4 -vf fps=10 f_%03d.png`; contact sheet with `-vf "fps=4,scale=320:-1,tile=6x4"`. Look at the frames yourself.
4. **Measure** `requestAnimationFrame` deltas in the page or the Performance panel. `ffmpeg -vf mpdecimate` counts repeated frames.
5. **Judge motion:** eased moves, no jitter or teleporting, one consistent direction, no layout shift.
6. **Judge timing and feel:** UI transitions 150-300 ms, feedback within 100 ms of input, clear but not noisy hit and score feedback, no stutter on spawn or load.
7. **Judge safety:** `prefers-reduced-motion` respected, nothing flashes more than 3 times a second.
8. **Fix** in rank order, one item each, with the smallest change in the existing style.
9. **Prove it.** Record the same flow again, compare frames and timings, run the project checks, look for console errors.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Large media never goes into the repo.
- No new dependencies, no redesign.

## Definition of done
- Every planned problem has before/after frames or timings, and the project checks pass.
- No new console errors.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — video`: flows recorded, timings before → after, fixes.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
