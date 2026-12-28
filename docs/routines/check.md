# Health Check Routine
> Speciality: project health. Build, lint, tests, git state and links, with trivial fixes only.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING*`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Prefer the checks the project defines (`package.json` scripts, `Makefile`, `justfile`, `.github/workflows/`) over generic commands.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Git state: branch, ahead/behind, conflict markers, large files
   - [ ] Build with the lockfile, record the result
   - [ ] Lint and format check, list the findings per file
   - [ ] Full test run, record pass/fail/skip counts
   - [ ] Check that relative links in the docs resolve
   - [ ] Fix formatting in <file>, re-run the check
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Git.** `git status -sb`, untracked and large files, `git grep -n '^<<<<<<< '`.
3. **Build.** Rust `cargo build --all-targets --locked`; Node `npm ci && npm run build --if-present` (bun: `bun install --frozen-lockfile`); Python `uv sync && uv run python -m compileall -q .`; plain JS `node --check` on each file and every path in `index.html` exists.
4. **Lint.** `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`; `npm run lint --if-present` and `npx tsc --noEmit`; `uv run ruff check .` and `ruff format --check .`.
5. **Tests.** `cargo test --all-targets`, `npm test --if-present` or `bun test`, `uv run pytest -q`. Keep the counts and the first failure with its error.
6. **Links.** `npx -y lychee --offline .` or a small script. Flag dead external links, don't fix them.
7. **Dependencies, light.** `cargo audit`, `npm audit --omit=dev` or `uvx pip-audit`: report only.
8. **Trivial fixes.** Formatting, unused imports, obvious typos, dead relative links: one item each. Re-run the affected check before ticking it.
9. Each non-trivial problem goes in the log with file:line and a suggested next step, not in the plan.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Fix only what is trivial and safe. Everything else is reported, not changed.

## Definition of done
- Every check ran with real output, or is marked unavailable.
- Fixes are verified by a re-run; other problems are listed with file:line.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — check`: one ✅/❌/n/a per check, fixes, open problems.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
