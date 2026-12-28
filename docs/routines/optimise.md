# Optimise: Measure, Fix the Hotspot, Prove It
> Speciality: performance engineering. Profile CPU, memory, startup or bundle size and prove each gain with numbers.

## Before you start
- Read `README*`, `AGENTS.md`, known slow paths in `TODO*`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find existing benchmarks and perf scripts, and use them before writing your own.
- Run the tests first and note failures that were already there.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Choose the primary metric and the exact command for it
   - [ ] Measure the baseline 3 times, record the median
   - [ ] Profile <path>, name the top 3 hotspots with their share
   - [ ] Fix hotspot 1: <function>, re-measure, run the tests
   - [ ] Fix hotspot 2: <function>, re-measure, run the tests
   - [ ] Add a cheap regression benchmark for <path>
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Metric.** One of: runtime of a hot path, peak memory, startup time, bundle size.
3. **Baseline.** At least 3 runs, median, same machine and input. `hyperfine '<command>'`, `cargo bench`, `/usr/bin/time -v`; for bundles `gzip -c <file> | wc -c`; in the browser `performance.now()` around the hot code.
4. **Profile.** Rust `cargo flamegraph` or `perf record -g`; Node `node --cpu-prof`; Python `python -m cProfile -s cumtime` or `py-spy record`; browser Performance panel and long tasks.
5. **Choose** by share of the total cost. Prefer algorithmic wins (O(n²)→O(n), caching, no repeated I/O, lazy loading, dropping a heavy dependency) over micro-tweaks.
6. **Fix one hotspot at a time** with a minimal diff, so each gain is measured alone.
7. **Re-measure** with exactly the same command. Record the median and the change in %.
8. **Keep or undo.** If a test regresses, or the gain is below about 5% or noise, undo your change and log the finding. Then take the next hotspot from the profile.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never trade correctness for speed: tests pass before and after.
- Every figure comes from a command you ran, and the command is recorded.

## Definition of done
- Each hotspot in the plan has a measured gain, or a documented "no safe win" with the profile as evidence.
- Tests are at least as green as the baseline.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — optimise`: metric, commands, before → after per hotspot, next hotspot.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
