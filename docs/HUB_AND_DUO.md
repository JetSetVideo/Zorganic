# Hub and Duo (Ubuntu build, Dec 2026)

Zorganic now builds and runs on Linux (Ubuntu 26.04, tested on MaxPC with an RTX 3070).
On Linux, `zorganic` with no arguments serves the unified app and opens it in your browser at http://127.0.0.1:7171.
The native macOS window and the `--snapshot` renderer stay macOS-only. Their HTTP routes (`/api/scene/*`) return 501 on Linux.

Launcher: `~/.local/bin/zorganic-launcher`. A GNOME entry, "Zorganic", appears in the app grid.
Data: `~/.local/share/Zorganic/` (XDG), or `$ZORGANIC_HOME`.

## Linux port (what changed)
| File | Change |
|---|---|
| `src/osshell.rs` (new) | Open, reveal, terminal and launch. On macOS it calls `platform::macos::shell`. On Linux it uses `xdg-open`, `nautilus --select` and the first terminal it finds (gnome-terminal, kgx, konsole, …). |
| `src/lib.rs` | `serve` is no longer gated to macOS. Adds `hub` and `osshell`. |
| `src/serve.rs` | The `Gfx`/scenes state and the native scene routes are gated to macOS, with 501 stubs elsewhere. The browser is opened with `xdg-open`. |
| `src/config.rs` | The data dir is `$XDG_DATA_HOME/Zorganic` on Linux. |
| `src/ai.rs` | Linux key store: `secret-tool` (libsecret) when it is installed, otherwise a `0600` file in `keys/` (`0700`). Control characters are rejected. |
| `src/main.rs` | Webview, classic and snapshot modes are macOS-only. On Linux, `app` mode becomes serve + open. |
| `tests/gauntlet.rs`, one test in `tests/serve.rs` | macOS-only (they need the native renderer). |

Tests on Linux: 129 unit + 7 integration, all pass.

## Hub (rail ◎ Hub)
| Tab | Shows | Source |
|---|---|---|
| Usage | Hermes default model and fallback chain; a share ring of all tokens; per provider: tokens, calls, cost, a 30-day bar chart, last use, and a per-model table; sessions by surface (cli, telegram, subagent…) | `~/.hermes/config.yaml` and `~/.hermes/state.db` (`session_model_usage`, `sessions`), read-only through `sqlite3 -readonly` |
| Accounts & sites | Subscriptions, APIs, websites and machines as editable cards: plan, cost/month, renew date, URL. "key ✓" means the key name exists in `~/.hermes/.env` (values are never read out). Usage is joined on the Hermes provider id. | `hub/registry.json` |
| Machines & models | This PC: OS, CPU, RAM, GPU (nvidia-smi), disks, Hermes routing, agent CLIs, and local model stacks (ComfyUI model files by category, Ollama, VoxCPM, StemDeck, Voicebox). Remote machines (the Mac M1) are probed over `ssh -o BatchMode=yes`, read-only. | probes, cached 15 min in `hub/machines.json` |
| Assets | Collections per project (Bitcoin movie, Family movie, Video games, Media software, Trading, Personal website), with asset folders and code folders. Each folder shows storage (OneDrive / SSD / system disk), size, last change, git branch, uncommitted count and last commit. Also lists the storage roots that are connected, and rclone remotes. | `registry.json` collections; `du`, cached 30 min |
| GitHub | Every repo, newest push first, with a freshness bar, the local clone path, its branch and clean/dirty state, and "GitHub is newer — pull" when the local commit is more than 1 day older than the last push | `gh repo list` plus a scan of local repos, cached 10 min |

Every slow probe runs on a background thread and writes a cache file. HTTP handlers only read caches. `?refresh=1` (the ↻ buttons) forces a re-probe.

### Connect the Mac M1
1. On the Mac, turn on System Settings › General › Sharing › Remote Login.
2. On Ubuntu, run `ssh-copy-id you@<mac>.local`.
3. In Hub › Accounts & sites › Machines › Mac M1 › Edit, set the ssh target to `you@<mac>.local`.
4. In Machines, press ↻ Re-probe.

### Connect Google Drive
Run `rclone config` and add a new remote named `gdrive` of type `drive`. Then run `rclone mount gdrive: ~/GoogleDrive --daemon` and add the `~/GoogleDrive/...` folders to a collection.

## Duo (rail ⇄ Duo)
Two Hermes agents hold a real conversation, turn by turn. Each one works in the project folder with its full toolset.

```
~/.local/share/Zorganic/hub/duo/<id>/
  A/notes  A/inbox      agent A's space; B may write into A/inbox
  B/notes  B/inbox      agent B's space; A may write into B/inbox
  shared/               common workspace
  transcript.jsonl      the conversation (owner, a, b, system)
  duo.json              title, roles, provider/model per agent, turn budget, status
```

- Each turn runs `hermes chat --query-file - -Q --in <project> [--provider P] [-m M]` with a cleared environment (PATH, HOME and locale only), so no `*_API_KEY` reaches the child. The prompt goes in on stdin.
- The prompt gives the agent its role, its partner's role, the absolute paths of every space, the new files in its inbox since its last turn (first 1,500 chars of each), and the last 12 messages.
- Every reply is also written to the partner's `inbox/msg-NNN-from-<name>.md`. The agents can also write any file into each other's inbox themselves.
- The duo stops on `STATUS: done`, on a failed turn, at the turn budget, or on ■ Stop (between turns).
- You can speak into the conversation at any time, address one agent (it speaks next), and add turns with ▶ Resume.
- Each agent can use a different provider/model, for example Claude for the builder and `opencode-go`/`kimi-k2.6` for the reviewer. This spreads load across subscriptions.
- Archive moves the duo to `duo/.archive/`. Nothing is deleted.

Rules in every prompt: no `git push`, no `rm -rf`, no `sudo`, never delete original media, and no commit unless you ask for one.

### Templates
Pre-written orders, one per project. They are stored in `hub/templates.json` and seeded for page_perso, Eunonymous-TCG, ArsTechnicAI, jev-trader, the Bitcoin movie and the Family movie.
- ▶ Launch pre-fills a new duo: title, folder, both roles and the order.
- ✨ Improve with AI runs one Hermes turn that rewrites the order so it is specific, verifiable and safe. The rewrite appears as an AI PROPOSAL: Accept it (the old text moves to `history`) or Use once.

## API
All routes are under `/api/hub/` and need the session token header.
`GET status | accounts | machines | assets | repos | templates | duos | duo?id= | file?path=` (the file must be inside the duo spaces).
`POST registry | templates | templates/improve | duo | duo/start | duo/stop | duo/say | duo/delete | open`.

## Verified on 15 Dec 2026
- A two-turn duo ("Smoke test haiku 2"). Ada wrote `shared/haiku.md`. Bram read it and wrote `A/inbox/critique.md`. Both replies were mirrored into the partner inboxes. Bram ended with `STATUS: done`.
- Improve with AI produced a full rewritten order for "Eunonymous TCG balance pass".
- Pitfall found and fixed: `hermes chat --source zorganic` fails with `invalid_params`, so the flag is no longer passed. An output that starts with "Hermes couldn't start" now counts as a failed turn.

## Playbooks (rail ▤ Playbooks) — MD files as the backbone of agent workflows
Playbooks are Markdown files in `~/.local/share/Zorganic/hub/playbooks/*.md`. You reuse one by filling its variables and editing any sentence.
```
---
title: Check docs, then improve the software
agents: Builder, Reviewer
vars: project=, path=, build=npm run build, commit=no
---
Project {{project}} in {{path}}. Run `{{build}}`.
{{#if commit}}Commit (no push).{{/if}}{{#unless commit}}Do not commit.{{/unless}}
```
- `{{var}}` is substituted. Variables with no value stay visible as `{{var}}`, so you notice them.
- `{{#if v}}…{{/if}}` and `{{#unless v}}…{{/unless}}` can be nested. A variable counts as false when it is empty, `no`, `false`, `0` or `off`.
- The editor shows the rendered order live. **Save** keeps the previous version in `.history/`. **⑂ Fork** copies the playbook under a new name, for example to give another agent a variant. **⇄ Run as Duo** fills in a new Duo. **⬡ Run as swarm** starts a design swarm.
- Four playbooks come with it: `design-review`, `docs-then-improve`, `asset-inventory` and `code-style-pass`. The last one moves values into constants at the top of a module and passes them down as parameters.
- API: `GET /api/pb/playbooks`, `POST /api/pb/playbooks {name,text[,fork]}`, `POST /api/pb/render {name|text, vars}`.

## Design swarm (Playbooks › ⬡ Design swarms)
A design swarm has N members; by default Critic, Designer, Simplifier and Moderator. Each round:
1. `scripts/zshot.py` takes screenshots of the chosen views at 1440×900, using headless Brave/Chrome over CDP. It uses the deep links `/#view=<id>`.
2. Each member takes one Hermes turn. The member looks at the PNGs, answers the others by name, and argues for keeping, improving or simplifying each item.
3. The last member writes `- [KEEP|IMPROVE|SIMPLIFY] <component> — decision (why)` lines into `shared/DECISIONS.md`.

You can see screenshots, the transcript and the decisions live, and stop the swarm between turns. Verified on 15 Dec 2026: a 2-member round on control and files produced 9 concrete decisions.

## Other changes in this pass
- **Linux storages.** The list now has `<host> · Desktop`, `<host> · Home`, OneDrive, Google Drive and Dropbox if they are present, and every non-empty `/mnt/*`, `/media/$USER/*` and `/run/media/$USER/*`. No macOS paths are used. The device is labelled "This PC (Linux)".
- **Files.** Native views are hidden on Linux. A new **Rows** tree (the default) opens and closes children and grandchildren in place. The sunburst is redesigned with gradients by file kind, borders, a legend and branch highlighting.
- **Control › Projects carousel.** Click a side card to bring it to the centre. Cards are styled by category (game, media, trading, website, film, tool), and icons use a gradient with a coloured ring.
- **Calendar.** Drag a block to move it, drag either edge to resize it (15-minute snap), or drag an agent onto the grid to create a block. Blocks show the task, folder chips and a countdown. Plans have a new `folders` field.
- **Plan pill.** Clicking it lists every subscription and API, coloured by contract: violet for a subscription, amber for pay-as-you-go, green for free, and a red outline when it needs validation or has no key. Pick one to show it in the pill.
- **Profile drawer** (click WHO). It shows who you are, your work and sizes, your R/W/X/Admin rights, a comparison with a peer, and **peers**: another person's Zorganic. Peers exchange messages and files through `hub/peers/<id>/inbox|outbox` using a shared token. To reach a remote peer, use an ssh tunnel; the server stays on loopback.
- **Alt-aim.** Hold Alt and hover to aim at a component. Alt+wheel moves to the parent or child component. Alt+click focuses it, with Copy name, Send to agent and Collapse. Esc unfocuses.
- **Panels.** Every panel collapses, and a **▤ Panels** menu in the top bar shows or hides them. The defaults show fewer modules on Control and Hub. See `docs/COMPONENTS.md` for the component tree of each page.
- **Studio.** Dev servers run with polling file watchers. This machine's inotify limit (65536) made Next.js die with ENOSPC; raising it needs sudo (`fs.inotify.max_user_watches=524288`). There is a new **↗ Open in browser** button, and the system browser opens automatically once the dev server is up.
