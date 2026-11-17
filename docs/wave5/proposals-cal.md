# Proposals from lane CAL (calendar.js / calendar.css)

## 1. web/swarm.js (NAV) — "Open in Swarm › Pipelines" should open the run it came from

The calendar inspector's run-step action sets `Z.swarmTab = 'pipelines'`, `Z.swarmRun = <run id>` and
`localStorage['zorganic.swarm.tab'] = 'pipelines'`, then calls `Z.go('swarm')`. `S.tab` is only read from
localStorage once at load and `S.run` is private, so today Swarm opens on whatever tab/run it last showed.

Anchor (swarm.js, inside `Z.register('swarm', { … async render() {`):
```js
      schedAgents();
      const tabs = h('div', { class: 'tabs', id: 'swarm-tabs', 'data-c': 'Swarm/Tabs' },
```
Replacement:
```js
      schedAgents();
      // deep link from Calendar (and anyone else): Z.swarmTab / Z.swarmRun are consumed once
      if (Z.swarmTab) { S.tab = Z.swarmTab; Z.swarmTab = null; }
      if (Z.swarmRun) { S.run = Z.swarmRun; Z.swarmRun = null; }
      const tabs = h('div', { class: 'tabs', id: 'swarm-tabs', 'data-c': 'Swarm/Tabs' },
```

## 2. web/control.js (FABRIC) — nothing required
`mountNext` already calls `Z.miniTimeline(host, { hours: 12, compact: true })` and uses `.destroy()`; calendar.js
returns `{ el, tl, refresh(), destroy() }`. The mini fills its host; give `#next12` a width (it has its own
min-height 90 px / max-height 260 px and scrolls rows inside).

## 3. Optional (STYLE, app.css) — none required
calendar.css styles `.tl > .zoom-ctl` itself, so the Calendar does not depend on nav.css for the zoom control.
