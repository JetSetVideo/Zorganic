# Refine Definitions
> Speciality: specification writing. Specs, GDD, README definitions and acceptance criteria become clear, consistent and testable.

## Before you start
- Read `README*`, `AGENTS.md`, specs, GDD, ADRs, `ROADMAP*` and the glossary, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Code is the source of truth: types, enums, constants and config beat prose. Prose that disagrees is what you fix.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] List every definition, rule and criterion in <doc>
   - [ ] Replace vague words in <section> with numbers and units
   - [ ] Check the values in <section> against <source file>
   - [ ] Rewrite the criteria of <feature> as Given/When/Then
   - [ ] Merge the synonyms <a>/<b> into one term
   - [ ] Add <term> to the glossary with a link to the code
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Inventory.** `grep -rniE 'means|defined as|must|should|TBD|\?\?\?' docs README*`. One plan item per section, the most used or most ambiguous first.
3. **Flag defects:** vague words (fast, some, usually, appropriate), undefined terms, two words for one concept, conflicting numbers, missing units, ranges or defaults, a "should" nobody can test.
4. **Verify in the code** before editing: grep the identifier (`grep -rn 'MAX_HP' src`) and read the real value.
5. **Rewrite.** One term, one meaning, one name. State units, bounds, defaults and edge cases. Use MUST, SHOULD and MAY deliberately (RFC 2119).
6. **Acceptance criteria.** Given/When/Then or a checklist with thresholds, each checkable by a command, a test or something you can observe.
7. **Glossary.** Keep the existing file (else `docs/glossary.md`): alphabetical, one line per term, link to the spec or code.
8. **Code and docs disagree and the intent is unclear?** Leave the code alone and add it to "Open questions" in that document and in the log.
9. **Check.** Run the project's tests and doc linters, and read your `git diff` once more.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Change definitions, not behaviour: no code edits.
- Quote real values and real test output only.

## Definition of done
- No planned section still has a vague, conflicting or undefined term; every value has units and bounds.
- Criteria are testable and match the code, or are listed as open questions.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — refine`: documents and terms changed, open questions.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
