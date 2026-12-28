# Versioning Routine
> Speciality: release engineering. The next semantic version, one consistent number everywhere, a changelog and release notes.

## Before you start
- Read `README*`, `AGENTS.md`, `CONTRIBUTING.md` and `CHANGELOG.md`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find every version field: `Cargo.toml`, `package.json`, `pyproject.toml`, `__version__`, `manifest.json`, a constant in JS, and the lockfiles.
- Last tag: `git describe --tags --abbrev=0`. Without a tag, use the manifest version and say so.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Classify the commits since <last tag>
   - [ ] Decide the version, note which commits force it
   - [ ] Write the dated changelog section
   - [ ] Set <manifest> and its lockfile to X.Y.Z
   - [ ] Search for the old version, fix the places left
   - [ ] Build and test with the new version
   - [ ] Draft `docs/release-notes/vX.Y.Z.md`
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Collect.** `git log <last>..HEAD --no-merges --format='%h %s%n%b'`. No commits? Tick this item and mark the others `- [!] blocked: nothing to release`.
3. **Classify.** Breaking (`!`, `BREAKING CHANGE:`, removed or renamed public API) → major; new user-facing behaviour → minor; fixes, performance, docs → patch. Before 1.0.0 a breaking change bumps minor. The highest one wins.
4. **Changelog.** Move `[Unreleased]` into `## [X.Y.Z] - YYYY-MM-DD` under Added, Changed, Deprecated, Removed, Fixed, Security. Leave an empty `[Unreleased]` and update the compare links.
5. **Bump every field to the same value:** `cargo set-version`, `npm version --no-git-tag-version`, `uv version`, or by hand. Refresh lockfiles (`cargo check`, `npm install --package-lock-only`, `uv lock`).
6. **Consistency.** `rg -n '<old version>'` shows history only. Build and tests pass.
7. **Release notes.** 2-3 line summary, highlights, breaking changes with upgrade steps, then the changelog section.
8. **Hand over.** Write the exact release commands in the log for the owner.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Create a tag only if the input explicitly allows it. Never move or delete an existing tag.
- Every changelog line maps to a real commit. No unrelated edits.

## Definition of done
- All manifests and lockfiles show the same version, and build and tests ran with it.
- The dated changelog covers every user-facing commit, and the release notes are drafted.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — version`: old → new version and why, checks run, release commands for the owner.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
