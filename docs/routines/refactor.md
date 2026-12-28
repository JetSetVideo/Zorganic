# Refactor & Cleanup Routine
> Speciality: behaviour-preserving cleanup. Dead code, duplication and oversized files, checked by tests at every step.

## Before you start
- Read `README*`, `AGENTS.md`, `TODO*`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Record a baseline with the project's own build, test and lint commands. If it is red, don't refactor: mark the refactor items blocked with the failing check.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Record baseline counts for build, tests and lint
   - [ ] List dead code, duplicates and files over 500 lines
   - [ ] Add characterization tests for <module>
   - [ ] Extract <function> from <file>
   - [ ] Merge the duplicate <blocks> behind one helper
   - [ ] Remove <symbol>, proven unused
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Find candidates.** Dead code: clippy warnings, `npx knip`, `uvx vulture .`, symbols `rg` never finds in use. Duplication: `npx jscpd --min-lines 8 .`. Size: `git ls-files -z | xargs -0 wc -l | sort -n | tail`.
3. **Rank** by value and risk. Each target becomes one or more plan items, safest first.
4. **Lock in behaviour.** If the target has no tests, first add tests that pin what it does now.
5. **Move in small mechanical steps:** extract, rename locally, merge duplicates, remove proven-dead code.
6. **Run the full baseline after each step.** It must match or beat the baseline. If not, undo that step only and try a smaller one.
7. **Format** only the files you touched, with the project's formatter.
8. A bug you notice goes in the log. Never fix it inside a refactor.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- No change to public APIs, outputs, file formats or visible behaviour.
- Remove only code you have proven unused; never data, assets or docs.
- Stay under about 300 changed lines per item, one concern each. When undoing, touch only your own changes.

## Definition of done
- Every target is finished or blocked, and behaviour is unchanged.
- Build, tests and lint are as green as the baseline, with no new warnings and no unrelated churn.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — refactor`: files, line counts before/after, test results, candidates left, bugs noticed.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
