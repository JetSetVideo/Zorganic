# Rebuild & Scripts Routine
> Speciality: build engineering. One documented command builds the project from a clean copy, and a smoke test proves it.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING*`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- List the entry points that exist: `Makefile`, `justfile`, `package.json` scripts, `scripts/`, CI workflows. Extend them; don't add a second build system.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Build in a clean copy, list everything that fails
   - [ ] Make `<one command>` install from the lockfile and build
   - [ ] Replace the absolute path in <script>
   - [ ] Add `scripts/smoke.sh`: build, start briefly, fail loudly
   - [ ] Update "Build & run" in README with tool versions
   - [ ] Repeat the clean copy: one command, then the smoke test
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Clean copy.** `tmp=$(mktemp -d) && git ls-files -co --exclude-standard -z | tar --null -T - -cf - | tar -xf - -C "$tmp"`. This includes your uncommitted fixes and leaves out ignored files. Run the documented build there and record what fails: missing deps, ignored files it needs, absolute paths, stale lockfile. One plan item per failure.
3. **One command** (`make build`, `just build` or `npm run build`) installs from the lockfile and builds. Add `setup`, `dev`, `test` and `clean` where useful; `clean` removes build output only.
4. **Repair scripts.** Fix broken paths, pin installs (`npm ci`, `cargo build --locked`, `uv sync --frozen`), make scripts executable.
5. **Smoke test.** Build, start the result briefly (`--help`, a headless start under `timeout 20`, or a static server plus `curl`), exit non-zero on failure.
6. **Document** prerequisites with versions and the one command. Keep it short.
7. **Verify** in a new clean copy after every fix. When you are finished, remove the temp folders you created.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Scripts are portable (`#!/usr/bin/env bash`, `set -euo pipefail`), can run twice, and need nothing outside the repo.
- Set timeouts (`timeout 900`). One concern per change.

## Definition of done
- A new clean copy builds with the one command and passes the smoke test, shown by real output.
- README names that command and its prerequisites.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — rebuild`: the one command, clean-copy and smoke results (✅/❌), scripts changed.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
