# Docs Sync Routine
> Speciality: technical writing. README and docs match the code as it is now, and the changelog covers recent commits.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING.md`, `CHANGELOG.md` and the rest of `docs/`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find the last changelog entry or tag (`git describe --tags --abbrev=0`): only later commits need an entry.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Check every command in README against the code
   - [ ] Check the flags and env vars in <doc>
   - [ ] Run the quickstart exactly as written, record the result
   - [ ] Document <feature>, which the docs don't mention
   - [ ] Add <n> user-facing changes to `## [Unreleased]`
   - [ ] Fix the broken relative links in <doc>
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **List the claims.** Every command, flag, env var, config key, path, script and API name in the docs: one plan item per document.
3. **Check each claim** with `rg -n '<name>'` and the real tool: `cargo run -- --help`, `npm run`, `node bin/<cli> --help`, `uv run <cli> --help`, `[project.scripts]`, or the entry points and assets of `index.html`.
4. **Run the quickstart** as a new user would: install, build, test, start. Record what failed.
5. **Fix the drift.** Correct wrong commands, paths, options and versions; add missing features; take out text about code that is gone. Keep tone and structure, no rewrites for style.
6. **Changelog.** Keep a Changelog format under `## [Unreleased]`, built from `git log <last>..HEAD --no-merges --format='%h %s'`. One line per user-facing change, no chores, no duplicates.
7. **Links and examples.** Every relative link resolves; run the cheap snippets.
8. **Review.** `git diff --stat` shows docs files only. A needed code fix goes in the log, not in the code.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Edit docs only (`*.md`, `docs/**`), and don't reformat whole files.
- Document only what you read in the code or ran.

## Definition of done
- Every documented command and option exists, or is logged as broken.
- The quickstart was run, the changelog is complete and no relative link is broken.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — docs`: files and drift fixed, commands run, code fixes needed.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
