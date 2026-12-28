# Dependency Hygiene Routine
> Speciality: dependency hygiene. Consistent lockfiles, safe minor and patch updates, each proven by tests.

## Before you start
- Read `README*`, `AGENTS.md`, any pinning policy, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find every manifest and lockfile, and for browser JS the CDN `<script>` tags and vendored files.
- Run build and tests first. If they already fail, update nothing: mark the update items blocked with the failing test.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Record the build and test baseline
   - [ ] Check that <lockfile> matches its manifest
   - [ ] List outdated packages and sort them: patch, minor, major
   - [ ] Apply the security fix for <package>, re-run the tests
   - [ ] Update the batch <packages>, re-run the tests
   - [ ] Note current → latest and breaking changes for major <package>
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Lockfile.** `cargo metadata --locked`, `npm ci`, `bun install --frozen-lockfile`, `uv lock --check`. Regenerate a drifted one as its own change.
3. **Outdated.** `cargo update --dry-run`, `npm outdated`, `bun outdated`, `uv tree --outdated`; for CDN scripts `npm view <pkg> version`.
4. **Advisories.** `cargo audit`, `npm audit --omit=dev`, `uvx pip-audit`. Security fixes go first.
5. **Update.** Semver-compatible only (minor and patch; for 0.x, patch only), one plan item per small batch of related packages.
6. **Prove.** Copy manifest and lockfile outside the repo before each batch, then run build, tests and linter after it. If it fails, put the copies back, note the package and go on.
7. **Majors.** Don't bump them. Log current version, latest version and a link to the breaking changes.
8. **Unused.** Remove a dependency only with evidence (`cargo machete`, `npx depcheck`, no import found). If unsure, list it.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never use `npm audit fix --force`. Never bump a major version on your own.
- Dependencies only: no refactoring. Restore only files you changed yourself.

## Definition of done
- The final test result is at least as green as the baseline, and lockfiles match their manifests.
- Every safe batch is applied or has a reason; majors, failures and advisories are listed.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — deps`: packages old → new, tests before/after, skipped majors, advisories.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
