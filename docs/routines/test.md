# Testing Routine
> Speciality: automated testing. Repair failing tests, fix the bugs they reveal, and cover what matters.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING*`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find the test setup (`tests/`, `__tests__/`, `*.test.*`, `#[cfg(test)]`, CI files) and reuse its framework and style.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Run the full suite, record the counts
   - [ ] Fix the real bug behind <failing test>
   - [ ] Cover <function>: normal case, edges, one error
   - [ ] Cover the parsing of <format> with malformed input
   - [ ] Test <recently changed file>, which has no tests
   - [ ] Make <flaky test> deterministic
   - [ ] Run suite and linters again, compare with the baseline
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Baseline.** `cargo test --all-targets`, `npm test`, `bun test`, `pnpm test` or `uv run pytest -q`. For browser JS without a runner, `node --test` on the pure modules.
3. **Triage each failure:** a bug in the code, a stale test, or the environment. Read the failing code before editing. One plan item per failure.
4. **Fix real bugs in the source** with the smallest correct change. Edit a test only when it is provably out of date, and log why.
5. **Then widen coverage**, one area per item: files changed recently, core logic, parsers, past bugs. Each gets a normal case, edge cases and one error case. Check that a new test fails when the code is broken.
6. **Keep tests deterministic:** no real network, no unseeded randomness or wall clock, temp folders only.
7. **No framework yet?** Add the lightest standard one (`cargo test`, `node --test`, `uv add --dev pytest`) and a first meaningful test.
8. **Re-run** suite and linters after each item. Never leave it worse than the baseline.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never skip, disable or weaken an assertion to turn the suite green.
- A few files per item, one theme each.

## Definition of done
- The last full run is quoted with its counts, and no failure is new.
- Every planned area has meaningful tests, or a reason why not.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — test`: tests added or repaired, bugs fixed, counts before → after.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
