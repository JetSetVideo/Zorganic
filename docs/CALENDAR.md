# Calendar: plans, recurrence, accent, Google Calendar

## Goal steps

Steps of the relay ([FLEET.md](FLEET.md)) are items of kind `goal`, with `source` `goal #<id> step <n>`.
They wear their agent's colour and the step shapes; lines join each step to the next. Dragging one step moves
its whole goal (its start time). Lanes: by agent, in power order, or by project. A plan block only reserves time;
**Make it a goal** replaces it with work the relay really starts.

## Plans (`POST /api/plan`, stored in `plans.jsonl`)

Existing fields (`id, agent, title, project, start, minutes, why, folders`) plus:

| field    | values | default |
|----------|--------|---------|
| `kind`   | `work` · `break` · `exchange` · `deadline` | `work` |
| `with`   | agent id — required for `exchange`, rejected otherwise, must differ from `agent` | `""` |
| `repeat` | `null` or `{every_min, until, count, days}` | `null` |

`repeat`:
- `every_min` ≥ 15 (max one year). The period is plain unix seconds — a daily
  repeat is always 86 400 s, there are no DST adjustments.
- `until` unix seconds (last allowed *start*, inclusive) or `null`.
- `count` 1–10 000 or `null`; counted from the first occurrence, after the
  `days` filter (same as RFC 5545 `COUNT`).
- `days` `null` or a non-empty list of **0 = Monday … 6 = Sunday**, evaluated
  in the server's UTC offset at the plan's start (fixed offset).

Old log lines without these fields load as one-off `work` plans.

## Occurrences (`GET /api/schedule?from=&to=`)

The response gains `occurrences`: every plan expanded into the window
(max 2000), sorted by start:
`{plan_id, start, end, kind, agent, with|null, project, recurring}`.
A block that started before `from` but is still running is included.
Pure logic: `schedule::expand` / `expand_tz` / `occurrences` (unit-tested).

## Accent colour

`/api/state` → `calendar.accent` (`#rrggbb`, default `#06b6d4` = the app's
`--cyan`, which the calendar used for its live/primary highlights). Settings ›
Appearance › *Calendar & Google Calendar* has a colour input; changes set
`--cal-accent` on `:root`, mirror into `localStorage['zorganic.cal.accent']`
and save via `POST /api/calendar/accent {accent}` (stored in
`<data>/calendar.json`).

## Google Calendar (ICS feed)

- `POST /api/calendar/feed` creates/regenerates a 256-bit secret, stored
  0600 in `<data>/calendar_feed.secret`. `/api/state` → `calendar.feed_path`.
- `GET /cal/<secret>.ics` (no token header — calendar clients cannot send
  one; the path secret is the credential; wrong/missing secret → 404).
  `?download=1` adds `Content-Disposition: attachment`.
- Content: one `VEVENT` per plan (`UID:plan-<id>@zorganic.local`, stable),
  `SUMMARY:🤖 <agent> · <title>`, `DESCRIPTION` with kind/with/project/
  folders/why/author, `CATEGORIES:<kind>`, UTC times, `RRULE` for repeats
  (`FREQ=DAILY` if the period is whole days, `HOURLY` if whole hours, else
  `MINUTELY`; `INTERVAL`, `BYDAY`, `COUNT` or `UNTIL`). Running swarm-run
  steps are added as short events (`UID:run-<n>-step-<k>@…`).
  Text is RFC 5545-escaped, lines folded at 75 octets, CRLF endings.
- `BYDAY` is shifted to the UTC weekday of `DTSTART`; for sub-daily repeats
  that cross midnight in local vs UTC time the weekday filter can differ by
  a few hours at the day boundary.

### Getting it into Google Calendar

The server binds **127.0.0.1 only** (and that stays so). Google fetches
subscribed calendars from its own servers, so pick one:

1. **Import a snapshot** — Settings › *Download .ics*, then Google Calendar ›
   Settings › Import & export › Import. One-time; re-import to update
   (stable UIDs update the same events).
2. **Subscribe through a tunnel you control**, then Google Calendar ›
   Other calendars › **From URL** → `https://<tunnel-host>/cal/<secret>.ics`.
   - `cloudflared tunnel --url http://127.0.0.1:<port>` (quick tunnel)
   - `tailscale funnel <port>`
   - `ssh -R 443:127.0.0.1:<port> <your-vps>` behind a TLS reverse proxy
   The `/cal/` path skips the Host-header guard (tunnels send their own
   host); every other path still requires a local Host and the session
   token. Expose only while you need it; anyone with the URL can read the
   feed — *Regenerate* revokes it. Google polls feeds every few hours.

A one-way push via the Google Calendar API (OAuth) is out of scope.
