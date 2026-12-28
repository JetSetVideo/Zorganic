# Judge Panel Routine
> Speciality: multi-angle review. 3-5 independent reviewers score the latest changes, and the agreed issues get fixed.

## Before you start
- Read `README*`, `AGENTS.md`, past `docs/reviews/`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Scope: the changes since the last review (else `git diff HEAD~5`), including uncommitted work. Find how to build, test and run the project, so reviewers judge real behaviour.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Choose 3-5 reviewer roles and write the scope
   - [ ] Review as <role>: score, strengths, issues with evidence
   - [ ] Review as <second role>, without looking at the first verdict
   - [ ] Merge the verdicts into `docs/reviews/YYYY-MM-DD.md`
   - [ ] Fix agreed issue: <issue> in <file>
   - [ ] Re-check <issue> as the reviewer who raised it
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Roles** that fit the project: end user, designer, engineer, QA tester, or a domain expert (security, performance, accessibility, game feel).
3. **Review independently.** With a subagent tool, give each reviewer only the role, the scope and the paths. Without one, play the roles in turn and finish a verdict before starting the next. No reviewer sees another's opinion.
4. **Each verdict:** score 1-10, top strengths, and issues marked blocker, major or minor, each with evidence and a suggested fix. Use the product where possible.
5. **Merge.** Remove duplicates, count how many reviewers raised each issue, rank by agreement × severity × reach. Keep real disagreements visible.
6. **Report** in `docs/reviews/YYYY-MM-DD.md`: scope, scores, overall score, ranked issue table, disagreements.
7. **Plan the fixes.** Every blocker and every issue raised by 2 or more reviewers becomes a plan item in this run.
8. **Fix them in rank order** with the smallest change in the project's style. Run the project checks and have the reviewer who raised it look again before ticking.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Every verdict cites evidence: a file, a diff, command output or a screenshot.
- One issue per change, no new dependencies.

## Definition of done
- The report holds 3-5 independent verdicts and an overall score.
- Every agreed issue is fixed and re-checked, or blocked with a reason.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — judge`: report path, scores, issues fixed, issues left as minor.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
