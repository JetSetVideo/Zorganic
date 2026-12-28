# Screens Routine
> Speciality: visual analysis. Capture the running app at several sizes and states, compare with the last set, fix the defects, capture again.

## Before you start
- Read `README*`, `AGENTS.md`, design notes, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find how to serve the project and how to switch on dev overlays (FPS, debug HUD: `?debug=1`, F3, env vars).
- The newest `docs/screens/YYYY-MM-DD*` folder is the baseline.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Capture <state> at all 4 sizes, look at every image
   - [ ] Capture <state> with the FPS and debug overlay on
   - [ ] Compare the set with the baseline, rank the defects
   - [ ] Fix the overflow of <element> at 390 px
   - [ ] Re-capture <state> with the suffix `-after`
   - [ ] Check the console for errors in every state
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Start** the app in the background and wait for it (`curl -sI http://localhost:<port>`).
3. **Capture** with the browser tool or `npx playwright screenshot --viewport-size=W,H <url> out.png` into `docs/screens/YYYY-MM-DD/`, named `<state>-<WxH>[-overlay].png`. Sizes: 1920x1080, 1440x900, 768x1024, 390x844. States: first load, menu, main flow, modal or pause, empty, error, hover and focus.
4. **Compare** each image with its baseline, side by side or with ImageMagick `compare`. Look at every image yourself.
5. **Rank defects** by severity × reach: layout shift, clipping, overlap, stretched or blurry canvas, missing assets, unreadable text, low contrast, wrong z-order, FPS below baseline. Each becomes a plan item.
6. **Fix** one at a time with the smallest change in the existing style.
7. **Prove it.** Re-capture the same state and sizes as `-after`, check that nothing else moved, run the project checks. Stop the dev server at the end.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never overwrite or remove earlier captures: add a new dated folder.
- No redesign, no new dependencies.

## Definition of done
- Every planned defect has a before/after pair, and the project checks pass.
- The new set is complete, as the next baseline, with no new console errors.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — screens`: capture folder, before/after pairs, FPS, fixes.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
