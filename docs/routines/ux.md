# UX/UI Review Routine
> Speciality: screenshot-driven UX. Look at the real interface, score the problems and fix them in order of impact.

## Before you start
- Read `README*`, `AGENTS.md`, design notes and tokens, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find how to start the app (`npm run dev`, `trunk serve`, `uv run <app>`, or `python3 -m http.server`) and list its main flows.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Screenshot <flow> at 3 viewports, score the issues
   - [ ] Walk through <flow> by keyboard, note where it is unclear
   - [ ] Make the primary action on <screen> obvious
   - [ ] Add an empty and an error state to <view>
   - [ ] Fix the overlap of <element> on mobile
   - [ ] Compare before/after for <screen>
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Run it.** Start the app in the background and wait until it responds. Use a real browser.
3. **Capture** first load, main flows, empty and error states, hover and focus, at 1440x900, 768x1024 and 390x844. Watch the console.
4. **Judge every image yourself:** hierarchy and an obvious primary action; readable labels; overflow, clipping, overlap; touch targets ≥44 px; contrast ≥4.5:1; loading, disabled, error and success feedback; consistent spacing, type, colour and icons.
5. **Games also:** legible HUD, clear controls, reachable pause menu, no stretched canvas, target framerate.
6. **Score** severity × reach. Every issue you can fix safely becomes a plan item, highest score first. The rest goes in the log with a reason.
7. **Fix** one at a time with the smallest change, using the project's own styles and tokens.
8. **Verify.** The same screens and viewports again, before beside after. Run the project checks. Stop the dev server at the end.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- No redesign and no new dependencies.
- One issue per change, so the owner can review each alone.

## Definition of done
- Every planned issue has before/after screenshots, and the project checks pass.
- No new console errors and no regression at any of the 3 viewports.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — ux`: fixes, screenshots, ranked issues left for the owner.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
