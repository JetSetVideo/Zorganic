# Security Review Routine
> Speciality: application security. Leaked secrets, vulnerable dependencies and unsafe input; only low-risk fixes.

## Before you start
- Read `README*`, `AGENTS.md`, `SECURITY.md` and past findings, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- List the trust boundaries: HTTP routes, file uploads, CLI arguments, config files, messages from other services.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Scan files and git history for secrets
   - [ ] Audit the dependencies in <manifest>
   - [ ] Review the input handling of <route or module>
   - [ ] Check CORS, TLS verification and size limits
   - [ ] Fix low-risk: <finding> in <file:line>
   - [ ] Re-scan and run the tests
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Secrets.** `gitleaks detect --no-banner --redact` or `trufflehog filesystem . --no-update`; otherwise `git grep -nIE '(api[_-]?key|secret|token|passw(or)?d|PRIVATE KEY|AKIA[0-9A-Z]{16})' | cut -d: -f1,2`, which prints file and line only. Check that `.env*` and key files are in `.gitignore`.
3. **Dependencies.** `cargo audit`, `npm audit --omit=dev`, `bun audit`, `uvx pip-audit`; for CDN scripts, pinned versions and `integrity=`.
4. **Unsafe input**, one plan item per module; read the code around each hit: `eval(`, `new Function`, `innerHTML`, `document.write`, `shell=True`, `os.system`, `pickle.load`, `yaml.load(`, commands or SQL built from strings, path joins on user input, `unsafe {` and `.unwrap()` on untrusted data.
5. **Configuration.** CORS `*`, `verify=False`, `rejectUnauthorized:false`, missing length or type checks.
6. **Triage** each finding as High, Medium or Low with file:line and one reason.
7. **Fix the low-risk ones:** patch or minor bumps, `yaml.safe_load`, `textContent`, parameterised queries, `.gitignore` entries, no `shell=True` for static arguments. Majors, auth and crypto stay written recommendations.
8. **Leaked secret?** Read it from an environment variable instead, and say in the report that the owner must rotate it.
9. **Verify.** Tests and build pass, and a re-scan shows the finding gone.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never print, copy or log a secret value: only file:line and its type.
- Never call the project clean when a scanner was missing.

## Definition of done
- All three scans ran, or the missing tool is named; findings are triaged with file:line.
- Low-risk fixes are confirmed by a re-scan; High and Medium ones are reported to the owner.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — security`: fixes, open findings by severity, secrets to rotate (no values).
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
