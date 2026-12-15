# Wave 6 jury: from "verify" to agents that work while you sleep

Three blind jurors reviewed the app on 14 Dec 2026, 21:25 → 22:25 CET:
- **UX** read screenshots of 8 views at 1440×900.
- **Orchestration** read the code.
- **Portability/security** read the code.

Nobody edited code during the review. The Claude plan meter (commit `f8d6223`) shipped after they started, so it is not part of this review.

## Verdict
The UI *shows* agents very well, but no agent ever *does* work. Every primary button is a verification step ("Verify"). No headless coding agent is ever launched, tracked or stopped.

## Ranked findings → status
| # | Sev | Finding | Fix | Status |
|---|---|---|---|---|
| 1 | P0 | Nothing launches a coding agent. "Order › Launch" opens Terminal through osascript with no pid, log or stop. | `missions.rs`: `claude -p` / `hermes chat` / `codex exec` in a process group, with a transcript, a time-box, Stop and Retarget | module + tests landed; routes/UI next |
| 2 | P0 | No Stop / Pause / Retarget for an agent | One shared agent-row component (Control, Swarm, Calendar, Graph). Running: Pause, Stop, Move to…, with labels that name the target ("Move Refactor from Zorganic to Mytherrania") | next |
| 3 | P0 | The Calendar shows agent groups only. There are no projects and no GitHub/Drive/Notion/OneDrive activity. | Rows: Projects \| Agents \| Sources. A subscription-capacity band. A night-shift block (23:00–07:00); drag onto it to queue work. | `sources.rs` landed; UI next |
| 4 | P0 | The subscription is not connected; usage is estimated as chars ÷ 4 | Live Anthropic limits plus real token counts | **done**: plan meter (top bar, Control, Settings) |
| 5 | P1 | The Control NOW card wastes about 140k px². "Open Calendar" appears twice. The swarm floor text is about 5 px. | NOW becomes Mission control. Remove the duplicate link. Replace the floor with a list of who is working, each with a Stop button. | partly: plan meter fills the space |
| 6 | P1 | Swarm labels are 5–6 px and collide. Sub-agents have no meaningful names ("Agent 5.1.1.1"). | Labels ≥ 11 px with collision avoidance. Name sub-agents by task. Fold idle agents into "+N idle". | todo |
| 7 | P1 | Swarm cards present events from 37 days ago as "LAST". There is no current project, branch or machine. | A fixed WHO/WHAT/WHERE/WHEN/WHY/STATUS header on each card | todo |
| 8 | P1 | No sign of Hermes, Telegram or the Ubuntu PC | Status pills (Hermes ● Telegram ● Mac ● Ubuntu ○) and a "Connect Ubuntu PC…" button | todo |
| 9 | P1 | Telemetry token calendar is broken: weekday letters stacked in one column. The 3-click audit only measures nav clicks. | 7-column grid. Audit Dispatch/Stop/Move/Follow instead. | todo |
| 10 | P2 | Graph inspector opens on "+ New entity". Duplicate Efficiency personas. A "NO NAME" volume. | Inspect the selected entity by default. Add "Dispatch agent…" to project nodes. | todo |
| 11 | P2 | Files: no GitHub/Drive/Ubuntu sources. Two file counts with no labels. | Source chips. "Send to agent as context". | todo |
| 12 | P2 | Colours: magenta hexes; "online" is emerald (live should be cyan); "not connected" is grey (should be amber). A serif fallback font in Studio. Vague "Verify/Edit". | Follow the fixed colour rules. Labels name their target. | todo |

## Mission rules adopted (from the orchestration and security jurors)
1. **One worktree and branch per mission:** `zorganic/m<id>-…`. Nothing is ever pushed. The deny-list in `missions.rs` covers `git push`, `git remote`, `rm -rf` and `sudo`.
   - **To add:** a `GIT_CONFIG_*` block that sets `pushurl=disabled://no-push`, plus a `pre-push` hook that exits 1.
2. **Stop:** SIGTERM to the process group, then SIGKILL after 8 s. Save the pgid so orphans can be reaped after a crash.
   - **To add:** `limited` state, which resumes with `--resume <session>` after the reset.
3. **Budget gate:** start a mission only when all of these hold:
   - a slot is free;
   - the plan is under its warning threshold;
   - weekly pace is on track: `used_week ≤ cap × elapsed_fraction + slack`;
   - during the owner's duty hours, a reserve is kept for interactive use.

   The plan meter (`subs::plan_status`) already provides the % and reset times this gate needs.
4. **Review before merge:** on exit, write `diff.patch` and run the verify pipeline in the worktree. Then Accept (merge locally) or Discard.

## Security fixes (from the portability/security juror)
| Risk | Fix | Status |
|---|---|---|
| `GET /` hands the API token to any local process (Linux loopback is shared). | One-time `#t=` fragment or a 0600 token file. Data dir set to 0700. | todo |
| Child processes inherit `*_API_KEY` / `*_TOKEN` | `env_clear()` and pass an allowlist only | todo; `missions.rs` removes `ANTHROPIC_API_KEY` but must clear the environment fully |
| `deno task {task}` via `sh -c`: a malicious task name in a cloned repo can run commands | Validate `^[A-Za-z0-9:_.-]{1,64}$` and pass argv | todo |
| `git status` honours the repo's `core.fsmonitor` | `-c core.fsmonitor=false -c core.hooksPath=/dev/null` | todo |
| A newline in an API key injects into the security/curl configuration | Reject control characters | todo |
| The AI endpoint can start with `-`, which curl reads as an option | `--url`; require https or loopback | todo |
| Order › Launch has no rights check | `may_edit`/X check, a binary allowlist and an audit event | todo |

## Ubuntu (RTX 3070) `--serve` build: 7 edits, from code reading
1. `lib.rs:57`: ungate `serve`.
2. `serve.rs`:
   - gate the `Gfx` import, the `scenes` field and its initialiser;
   - gate `scene_frame`/`scene_input`, with 501 stubs for other platforms;
   - use `xdg-open` on Linux.
3. `ext.rs`: gate `prompt_reveal`.
4. `main.rs`: gate the webview, headless and classic modes; plain `zorganic` serves on Linux.
5. Gate `tests/gauntlet.rs` to macOS.

**Done on 15 Dec 2026:** builds and runs on Ubuntu. See [../HUB_AND_DUO.md](../HUB_AND_DUO.md). Finding #8 (Ubuntu PC status) is now covered by Hub › Machines.
