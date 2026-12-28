# Explore: Map the Project and Find the Next Valuable Work
> Speciality: codebase exploration. Map a new or stale project, check its health, and rank what is worth doing.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING*`, `TODO*`, `ROADMAP*` and the rest of `docs/`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- `git log -1 --format=%cr` shows how stale the project is. Identify the stack from its manifests.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Map the folders and entry points into `docs/project-map.md`
   - [ ] List the 10 largest and 10 most changed files
   - [ ] Build and test, record what really happens
   - [ ] Read <core module> and describe its job in 3 lines
   - [ ] Collect TODO/FIXME, failing tests and dead code
   - [ ] Rank 3-5 candidate tasks with evidence
   - [ ] Fix the broken command in <doc>
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Structure.** `git ls-files | sed 's|/.*||' | sort | uniq -c`, then the entry points (`main.rs`, `src/index.*`, `bin` in package.json, `__main__.py`, `index.html`).
3. **Hotspots.** `git ls-files -z | xargs -0 wc -l | sort -n | tail -15`, and `git log --since=6.months --name-only --format= | sort | uniq -c | sort -rn | head`.
4. **Health.** Run the project's own build, test and lint commands. For plain JS: `node --check`, then load the page.
5. **Read the code** one core module at a time, one plan item each: its job, its inputs and outputs, its risks.
6. **Signals.** `git grep -nE 'TODO|FIXME|HACK|XXX'`, outdated dependencies, missing docs, unused code.
7. **Rank 3-5 candidates** by value ÷ effort. Each has evidence (path, output, commit) and a concrete first step. They go in the map, not in the plan: exploring does not build them.
8. **Write `docs/project-map.md`**, under 80 lines: purpose, stack, layout, entry points, verified build and test commands, known issues, ranked candidates.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Exploration produces notes. Change code or docs only for tiny fixes that are clearly safe, and verify them.

## Definition of done
- The map matches the repo, and every command in it was run.
- Build and test status comes from real output; the top candidate has a first step.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — explore`: health summary, key risks, top candidate and its first step.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
