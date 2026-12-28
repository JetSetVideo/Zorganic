# Develop Vocabulary
> Speciality: shared vocabulary. A living glossary and the same names in code, UI, docs and lore.

## Before you start
- Read `README*`, `AGENTS.md`, specs, GDD, lore and the existing glossary, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find the UI strings: locale files, templates, HTML, JSON data, constants.
- Code identifiers settle the meaning; the glossary settles the word people see.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Harvest domain terms from <source folder>
   - [ ] Decide the cluster health/HP/life, note the reason
   - [ ] Use the chosen term in the UI strings of <file>
   - [ ] Use the chosen term in <doc>
   - [ ] Add <n> lore names to the glossary
   - [ ] Search for the avoided words, list what is left
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Harvest** domain nouns from type and enum names, constants, data files, UI labels, headings and lore: `grep -rohE '\b[A-Z][a-zA-Z]+\b' docs src | sort | uniq -c | sort -rn | head -80`.
3. **Cluster** words for the same thing (coins/gold, level/stage), plus spelling, casing and plural variants. One plan item per cluster.
4. **Choose** the word users see in UI and lore, else the dominant identifier. Record the reason.
5. **Glossary** (`docs/GLOSSARY.md` or the existing one): alphabetical table with term, one-line definition, words to avoid, code identifiers (`file:symbol`), notes. Merge entries, never drop them.
6. **Find stray words** with `grep -rniw '<word>' docs src assets`, with file:line.
7. **Safe renames, one cluster at a time:** docs, comments, visible UI strings, lore text. Spell lore names exactly as in the glossary.
8. **Unsafe renames are proposals only:** identifiers, save keys, API fields, file paths, asset names, config keys go under "Proposed renames" with scope and risk.
9. **Check** after each cluster: tests pass, the affected screens still read well, no avoided word is left in the edited files.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Never rename an identifier, save key, public API or asset in this routine.

## Definition of done
- The glossary covers every major domain and lore term, with words to avoid and code mapping.
- Docs and UI use the chosen terms; unsafe renames are listed as proposals.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — vocab`: clusters decided, files changed, proposed renames, open questions.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
