// Control room: one screen that answers who · what · where · when · from ·
// to · why for everything happening right now. Built from shared components:
// Z.Floor (swarm.js), Z.miniTimeline (calendar.js, when present),
// Z.SceneWidget (scene.js) for the native Team spheres, Z.wcard (core.js).
'use strict';
(() => {
  const { h } = Z;
  let floor = null, carousel = null, team = null, mini = null, nextTimer = 0;
  // the project's clock dial when the sources scan knows its folder, else the plain glyph
  const projectIcon = (p, size) => {
    const sp = Z.Sources && Z.Sources.data && (Z.Sources.data.projects || []).find((x) => x.path && x.path === (p.props || {}).path);
    return sp && Z.projectDial ? Z.projectDial(sp, { size: size + 8 }) : Z.glyph('project', Z.monogram(p.name), Z.hueOf(p.id), size);
  };
  const C = { teamOpen: false };

  // A card whose header says which question it answers: [WHO] is working …
  const head = (q, title, explain, ...actions) => [
    h('div', { class: 'panel-head' }, h('h2', { class: 'qhead grow' }, h('span', { class: 'wl', text: q }), ' ', h('span', { class: 'qtitle', text: title })), ...actions),
    explain ? h('p', { class: 'panel-explain muted small', text: explain }) : null];
  const card = (id, cls, q, title, explain, actions, ...kids) => h('section', { class: 'panel ' + cls, 'data-c': 'Panel/Control/' + id }, ...head(q, title, explain, ...(actions || [])), ...kids);

  // ───────────── NOW ─────────────
  function nowBanner(o) {
    const run = o.runs.find((r) => r.status === 'running');
    const el = h('div', { class: 'now plane' + (run ? ' live' : ''), 'data-c': 'Control/Now' }, h('span', { class: 'wl big', text: 'NOW' }));
    if (run) {
      const s = run.steps[run.current] || {};
      el.append(
        h('span', { class: 'wl', text: 'WHO' }), Z.actor(s.persona || run.requester, { size: 26 }),
        h('span', { class: 'now-what' }, h('strong', { text: ` is running ${s.title || 'a step'}` }), ' on ', h('strong', { text: run.project_name })),
        h('span', { class: 'now-meta mono', text: `step ${run.current + 1} of ${run.steps.length} · running ${Z.secs(Date.now() - (s.started || run.started) * 1000)} · run #${run.id} · ${Z.tallyText(Z.tally(run))}` }),
        h('span', { class: 'wl', text: 'WHY' }), h('span', { class: 'why', text: s.why || '' }),
        h('span', { class: 'wl', text: 'ASKED BY' }), Z.actor(run.requester, { size: 18 }),
        h('button', { class: 'chip', type: 'button', text: 'Watch the pipeline ›', onclick: () => Z.go('swarm') }));
    } else {
      const last = o.runs[0];
      el.append(h('span', { class: 'now-what', text: 'Nothing is running.' }),
        last ? h('span', { class: 'muted' }, ` Last pipeline: #${last.id} on `, h('strong', { text: last.project_name }), ' — ', Z.statusChip(last.status), ` finished ${last.finished ? new Date(last.finished * 1000).toLocaleTimeString('en-GB') : '…'} (${Z.ago(last.finished || last.started)}) · ${Z.tallyText(Z.tally(last))}`)
          : h('span', { class: 'muted', text: ' No pipeline has run yet — pick a project below and press Verify.' }));
    }
    return el;
  }

  // ───────────── WHEN next: the next 12 hours ─────────────
  // calendar.js may provide Z.miniTimeline(host, opts); otherwise a compact
  // list from /api/schedule stands in, so the card always answers WHEN.
  const SCHED_ST = { done: 'ok', 'done?': 'ok', running: 'running', 'running?': 'running', planned: 'pending', failed: 'error', skipped: 'skipped', denied: 'denied' };
  async function paintNextFallback() {
    const host = Z.$('#next12'); if (!host || mini) return;
    const now = Math.floor(Date.now() / 1000);
    let sch;
    try { sch = await Z.api(`/api/schedule?from=${now - 1800}&to=${now + 12 * 3600}`); } catch (e) { host.replaceChildren(Z.empty('Schedule unavailable: ' + e.message)); return; }
    if (!Z.$('#next12')) return;
    const items = sch.items.filter((i) => (i.end || i.start) >= now || /running/.test(i.status)).sort((a, b) => a.start - b.start).slice(0, 10);
    host.replaceChildren(items.length ? h('div', { class: 'next-strip' }, ...items.map((i) => h('button', {
      class: 'next-item card st-border-' + (SCHED_ST[i.status] || 'info'), type: 'button',
      title: `${Z.fullNameOf(i.agent)} · ${i.title}${i.project ? ' · ' + Z.nameOf(i.project) : ''}${i.why ? ' — because ' + i.why : ''}${i.estimated ? ' (time estimated)' : ''}`,
      onclick: () => (Z.views.calendar ? Z.go('calendar') : null),
    },
      h('span', { class: 'mono small', text: (i.estimated ? '≈ ' : '') + new Date(i.start * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' }) }),
      Z.actor(i.agent, { size: 16 }),
      h('span', { class: 'next-title', text: i.title }),
      Z.statusChip(SCHED_ST[i.status] || 'info'))))
      : Z.empty('Nothing planned in the next 12 hours. Add a plan in Calendar (drag on an agent’s row).'));
  }
  function mountNext(host) {
    if (Z.miniTimeline) {
      try { mini = Z.miniTimeline(host, { hours: 12, compact: true }) || { destroy() {} }; return; } catch (e) { console.error(e); mini = null; }
    }
    paintNextFallback();
    clearInterval(nextTimer); nextTimer = setInterval(paintNextFallback, 60e3);
  }

  // ───────────── WHAT needs you ─────────────
  function needs(o) {
    const items = [];
    const last = o.runs[0];
    if (last && last.status !== 'running') {
      for (const s of last.steps) {
        if (s.status === 'error') items.push([`${s.title} failed on ${last.project_name}`, s.headline, 'st-error', () => Z.go('swarm'), 'Open pipeline ›']);
        if (s.status === 'denied') items.push([`${s.persona_name} was refused ${s.title} on ${last.project_name}`, 'grant the right in Graph › Rights, or accept the gap', 'st-denied', () => Z.go('graph'), 'Open rights ›']);
        if (s.status === 'skipped' && s.title === 'Preview check') items.push([`Preview not checked on ${last.project_name}`, 'start the dev server in Studio, then Verify again', 'st-skipped', () => Z.go('studio'), 'Open Studio ›']);
      }
    }
    const never = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project' && !o.runs.some((r) => r.project === e.id));
    if (never.length) items.push([`${never.length} projects never verified this session`, never.slice(0, 4).map((p) => p.name).join(', ') + (never.length > 4 ? '…' : '') + ' — Verify in the Projects card', 'st-warn', null]);
    const errs = o.events.filter((e) => e.status === 'error' && Date.now() - Date.parse(e.timestamp) < 3600e3 && !e.run);
    for (const e of errs.slice(0, 2)) items.push([`${Z.nameOf(e.from)}: ${e.what}`, Z.place(e.where), 'st-error', null]);
    return h('div', { class: 'list' }, ...(items.length ? items.map(([t, sub, cls, go, label]) => go
      ? h('button', { class: 'li card need ' + cls.replace('st-', 'st-border-'), type: 'button', onclick: go },
        h('div', { class: 'grow' }, h('div', { text: t }), h('div', { class: 'muted small', text: sub })), h('span', { class: 'chip', text: label || 'Go ›' }))
      : h('div', { class: 'li card ' + cls.replace('st-', 'st-border-') }, h('div', { class: 'grow' }, h('div', { text: t }), h('div', { class: 'muted small', text: sub }))))
      : [Z.empty('Nothing needs you right now.')]));
  }

  // ───────────── WHERE it runs ─────────────
  function machines() {
    const g = Z.graph; if (!g) return Z.empty('loading…');
    const devs = g.entities.filter((e) => e.kind === 'device');
    const on = (id) => g.edges.filter((x) => x.to === id && x.rel === 'runs_on').length;
    const holds = (id) => g.edges.filter((x) => x.from === id && x.rel === 'contains').length;
    return h('div', { class: 'list' }, h('div', { class: 'wl sub', text: 'MACHINES' }), ...devs.map((d) => h('div', { class: 'li card' + (d.prov === 'declared' ? ' declared' : ''), 'data-entity': d.id },
      Z.glyph('device', Z.monogram(d.name), Z.hueOf(d.id), 22),
      h('div', { class: 'grow' }, h('div', { text: d.name }), h('div', { class: 'muted small', text: d.prov === 'declared' ? 'declared in the plan · not connected yet' : `${on(d.id)} tools run here · ${holds(d.id)} storages` })),
      h('span', { class: 'st ' + (d.status === 'online' ? 'st-ok' : 'st-info'), text: d.status || '—' }))));
  }
  function processes(o) {
    const items = o.procs.map((p) => h('div', { class: 'li card' },
      Z.glyph('project', Z.monogram(Z.nameOf(p.project)), Z.hueOf(p.project), 22),
      h('div', { class: 'grow' }, h('div', { class: 'mono small', text: p.cmd }), h('div', { class: 'muted small', text: `${Z.nameOf(p.project)} · pid ${p.pid}${p.port ? ' · :' + p.port : ''} · started ${Z.ago(p.started)}` })),
      Z.statusChip(p.status === 'running' ? 'running' : 'cancelled')));
    if (o.preview.port) items.unshift(h('button', { class: 'li card', type: 'button', title: 'Open the preview in Studio', onclick: () => Z.go('studio') }, h('span', { class: 'wl', text: 'PREVIEW' }), h('span', { class: 'grow', text: `${o.preview.project ? Z.nameOf(o.preview.project) + ' · ' : ''}dev server :${o.preview.port}, shown in Studio through the inspector proxy :${Z.previewPort}` }), h('span', { class: 'chip', text: 'Studio ›' })));
    return h('div', { class: 'list' }, h('div', { class: 'wl sub', text: 'PROCESSES' }), ...(items.length ? items : [Z.empty('No dev server running. Studio › ▶ Start dev.')]));
  }

  // ───────────── WHAT was verified ─────────────
  function projects(o) {
    const g = Z.graph; if (!g) return Z.empty('loading…');
    const lastRun = (id) => o.runs.find((r) => r.project === id);
    // recently verified first, then alphabetical
    const ps = g.entities.filter((e) => e.kind === 'project').sort((a, b) => ((lastRun(b.id) || {}).started || 0) - ((lastRun(a.id) || {}).started || 0) || a.name.localeCompare(b.name));
    return h('div', { class: 'list' }, ...ps.map((p) => {
      const r = lastRun(p.id);
      return h('div', { class: 'li card', 'data-entity': p.id },
        projectIcon(p, 22),
        h('div', { class: 'grow' }, h('div', { text: p.name }), h('div', { class: 'muted small', text: `${p.props.toolchain} · ${(p.props.tasks || []).length} tasks` })),
        r ? h('span', { class: 'small', title: Z.tallyText(Z.tally(r)) }, Z.statusChip(r.status), ` ${Z.tallyText(Z.tally(r))}`) : h('span', { class: 'muted small', text: 'never verified' }),
        h('button', { class: 'chip', type: 'button', text: 'Verify', title: 'run the swarm pipeline on ' + p.name, onclick: () => Z.verify(p.id) }));
    }));
  }

  // ───────────── WHO is on the team (native spheres, opt-in) ─────────────
  function teamSummary(o) {
    const agents = o.agents || [];
    const working = agents.filter((a) => String(a.status || '').startsWith('working'));
    return h('div', { class: 'list' },
      h('div', { class: 'small' }, h('span', { class: 'wl', text: 'WHO' }), ` ${agents.length} agents · `, h('strong', { class: working.length ? 'live-text' : '', text: `${working.length} working now` })),
      ...(working.length ? working.slice(0, 6).map((a) => h('div', { class: 'li card st-border-running' }, Z.actor(a.id, { size: 18 }), h('span', { class: 'grow muted small', text: String(a.status).replace(/^working:?\s*/, '') || 'working' })))
        : [h('p', { class: 'muted small', text: 'Everyone is idle. The native Team spheres show duty hours, orders and the channel — open them only when needed (they cost CPU).' })]));
  }
  function setTeam(open) {
    C.teamOpen = open;
    const host = Z.$('#team-body'), btn = Z.$('#team-toggle'); if (!host) return;
    btn.textContent = open ? '▾ Hide native team' : '▸ Show native team';
    btn.setAttribute('aria-expanded', String(open));
    if (team) { team.destroy(); team = null; }
    if (open && Z.SceneWidget) {
      const sw = h('div', { class: 'sw-host' });
      host.replaceChildren(sw);
      team = new Z.SceneWidget(sw, { wid: 'control-team', view: 'team', tab: 'calendar', interactive: true, fps: 'auto' });
      Z.track('reach', 'control/team-native');
    } else {
      host.replaceChildren(open ? Z.empty('Native views need web/scene.js (Z.SceneWidget).') : teamSummary(Z.overview || { agents: [] }));
    }
  }

  // ───────────── paint ─────────────
  function paint() {
    const o = Z.overview; const host = Z.$('#control'); if (!o || !host) return;
    Z.$('#now-slot').replaceChildren(nowBanner(o));
    Z.$('#feed').replaceChildren(...(o.events.length ? o.events.slice(0, 12).map((e) => Z.wcard(e, { compact: true })) : [Z.empty('No events yet.')]));
    Z.$('#machines').replaceChildren(machines());
    Z.$('#procs').replaceChildren(processes(o));
    Z.$('#needs').replaceChildren(needs(o));
    Z.$('#projects').replaceChildren(projects(o));
    if (!C.teamOpen) Z.$('#team-body').replaceChildren(teamSummary(o));
    if (mini && mini.update) { try { mini.update(o); } catch (e) { console.error(e); } }
    if (floor) floor.update(o);
  }

  Z.register('control', {
    title: 'Control room',
    async render() {
      if (!Z.graph) await Z.refreshGraph();
      const pcHost = h('div', { class: 'pc-host' });
      const pcBar = h('div', { class: 'pc-bar' });
      const nextHost = h('div', { id: 'next12', class: 'next12' });
      const teamBtn = h('button', { id: 'team-toggle', class: 'chip', type: 'button', 'aria-expanded': 'false', 'aria-controls': 'team-body', title: 'Stream the native Team spheres (duty hours, orders, channel) — uses CPU while open', text: '▸ Show native team', onclick: () => setTeam(!C.teamOpen) });
      const calBtn = Z.views.calendar ? h('button', { class: 'chip', type: 'button', text: 'Open Calendar ›', onclick: () => Z.go('calendar') }) : null;
      Z.$('#view').append(h('div', { id: 'control', class: 'control', 'data-c': 'Control' },
        h('div', { class: 'span2 control-top' },
          h('div', { class: 'now-col' }, h('div', { id: 'now-slot' }), Z.planCard ? Z.planCard({ compact: true }) : null),
          card('Next', 'plane next-panel', 'WHEN', 'next — the coming 12 hours', null, [calBtn], nextHost)),
        card('Projects', 'plane projects-panel', 'WHAT', 'to work on', null, [h('span', { class: 'pc-legend muted small', title: 'Each ring is a 24-hour clock with midnight at the top. Bright hours = when you usually work on the project (last 30 days); inner marks = today; the hand = now; a cyan ring = something runs on it; an amber dot = uncommitted changes. Scroll, drag or click a side card to turn the carousel. The swarm floor lives in Swarm.', text: 'ⓘ' }), pcBar], pcHost),
        card('Feed', 'well feed-panel', 'WHAT', 'happened — newest first', null, null, h('div', { id: 'feed', class: 'feed scroll' })),
        h('div', { class: 'span2 trio quad' },
          card('Needs', 'plane', 'WHAT', 'needs you — failures, refusals, gaps', null, null, h('div', { id: 'needs', class: 'scroll' })),
          card('Projects', 'plane', 'WHAT', 'was verified — projects, last pipeline', null, null, h('div', { id: 'projects', class: 'scroll' })),
          card('Machines', 'plane', 'WHERE', 'it runs — machines & processes', null, null, h('div', { class: 'scroll' }, h('div', { id: 'machines' }), h('div', { id: 'procs' }))),
          card('Team', 'plane team-panel', 'WHO', 'is on the team — native spheres', null, [teamBtn], h('div', { id: 'team-body', class: 'scroll team-body' })))));
      floor = null;
      carousel = Z.ProjectCarousel ? new Z.ProjectCarousel(pcHost, { bar: pcBar }) : null;
      mountNext(nextHost);
      C.teamOpen = false; // collapsed on every visit: the native stream costs CPU
      paint();
    },
    leave() {
      if (floor) floor.destroy(); floor = null;
      if (carousel) carousel.destroy(); carousel = null;
      if (team) team.destroy(); team = null;
      if (mini && mini.destroy) { try { mini.destroy(); } catch (e) { console.error(e); } }
      mini = null; clearInterval(nextTimer); nextTimer = 0;
    },
  });
  Z.hooks.push((o, changed) => { if (Z.view === 'control') { if (changed || o.runs.some((r) => r.status === 'running')) paint(); else if (floor) floor.update(o); } });
})();
