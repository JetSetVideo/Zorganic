# Balance Routine: Card and Game Tuning
> Speciality: card and stat balance, simulated playtests and tuning proposals backed by numbers.

## Before you start
- Read `README*`, `AGENTS.md`, any GDD or design docs and `docs/balance/`, and the last entries of `docs/agent-log.md` and `docs/agent-plan.md`. Follow the project's conventions.
- Run `git status --short` and `git log --oneline -20`. Never touch uncommitted work that isn't yours.
- Find the card and unit data and write down its schema (cost, attack, health, keywords, rarity, faction).
- Read the rules engine (combat, mana, draw, hand and board limits), so the model matches the real game.
- No card data at all? Put that in the log, mark the items blocked and invent no cards.

## Steps
1. **Plan.** Create or update `docs/agent-plan.md` as a checklist: at least 5 `- [ ]` items, each naming a real file, screen or command and small enough for one turn. For example, with the <placeholders> filled in:
   ```
   - [ ] Parse every card into one table with `tools/balance/<script>`
   - [ ] Tabulate the mana curve per faction, flag the holes
   - [ ] Fit the stat budget and list outliers beyond ±1.5 σ
   - [ ] Simulate 1,000 games for <A> vs <B>
   - [ ] Propose a change for <card> with its budget delta
   - [ ] Re-run the sim with the proposed values, add the numbers
   ```
   This run does all of them, one by one, plus open items left by earlier runs; never label one "next run". Tick `- [x]` once verified and add what you discover. A truly blocked item becomes `- [!] blocked: reason`.
2. **Data.** A read-only script in `tools/balance/` (reuse one if it exists) loads all cards.
3. **Mana curve.** Card count by cost (0-10+) and by type, for each faction and the whole pool. Flag missing and crowded costs.
4. **Stat budget.** Fit the vanilla curve (rule of thumb: stats ≈ 2×cost+1), give each keyword a value kept in the script, and compute actual − expected for every card.
5. **Outliers.** Beyond ±1.5 σ or 1 stat point; also tempo plus card advantage, unlimited repeatable effects, infinite or OTK pieces, low counterplay. Give a reason tied to the design pillars.
6. **Simulation.** Fixed seed, simple greedy AI, ≥1,000 games per pairing. Report win rate with a 95% interval, first-player advantage and game length, and state the simplifications.
7. **Health.** Pairings within 45-55% unless the design says otherwise, first player ≤55%, no dead or must-include cards.
8. **Proposal.** `docs/balance/proposal-YYYY-MM-DD.md`: card, current and proposed stats, delta before/after, reason, impact, risk. Change few cards: cost first, then stats, then text. Keep identity and fun; no nerfs into unplayability.
9. **Verify.** Re-run the sim with the proposed values in memory and add before/after numbers.

## Rules
- Never delete user files, rewrite history or force-push. Committing and pushing: follow the rules line of your instructions; without one, do neither.
- Never invent results: report only what you ran or read, and say so when a tool is missing. Ask nothing interactive; take the safe option and log it. Keep each change small and reviewable.
- Long output goes to a file outside the repo (`log=$(mktemp); <command> >"$log" 2>&1`); read only the part that matters.
- Edit card data only if the input explicitly says to apply changes. Otherwise it stays a proposal.
- Never invent cards, win rates or playtest data.

## Definition of done
- Every table and number comes from a script that can be re-run, with its command listed.
- Each proposed change has before/after sim results and a risk; open questions for the designer are listed.

## End of every reply
- Keep one entry per run in `docs/agent-log.md`, `## YYYY-MM-DD — balance`: biggest outliers, matchup health, proposal path.
- While any `- [ ]` item is open, end the reply with the line `STATUS: continue`.
- Only when none is open, end it with the line `STATUS: done`.
