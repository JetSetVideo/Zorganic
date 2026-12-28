// Projects: every folder (this computer + GitHub), the agents on it, the zones
// they may change, their goals step by step, and the relay that pushes the steps.
// Data: GET /api/fleet (src/serve/fleet.rs). Words and shapes: docs/FLEET.md.
//   Z.stepMark(state, opts)  the shape language, shared with the Calendar
//   Z.fleetDraft = {path, title, detail, zone, …}; Z.go('fleet')  opens the goal form
'use strict';
(() => {
  const { h } = Z;
  const POLL_MS = 2000;
  const PRIO = [[1, 'Urgent'], [2, 'High'], [3, 'Normal'], [4, 'Low']];
  const MODE = { edit: ['edits', 'may change files in its zone'], check: ['checks', 'runs builds and tests, never edits'], read: ['reads', 'reads and reports, never edits'] };
  const TIER = { lead: 'Lead', core: 'Core', support: 'Support' };
  const PARTS = ['Reliable', 'Rights', 'Feedback', 'Experience'];
  const LS = (k, v) => { try { if (v === undefined) return localStorage.getItem('zorganic.fleet.' + k); localStorage.setItem('zorganic.fleet.' + k, v); } catch (e) { /* storage disabled */ } return null; };
  const F = { d: null, src: LS('src') || 'computer', key: LS('project') || '', q: '', trees: new Map(), zone: new Set(), form: null, open: new Set(), logs: new Map(), timer: 0, tick: 0, sig: {}, ui: null, busy: false, more: false };

  // ───────────── small helpers ─────────────
  const now = () => Date.now() / 1000;
  const hm = (t) => new Date(t * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  const day = (t) => (new Date(t * 1000).toDateString() === new Date().toDateString() ? '' : new Date(t * 1000).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' }) + ' ');
  const dur = (s) => { const m = Math.max(0, Math.round(s / 60)); return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ' ' + (m % 60) + ' min' : ''}`; };
  const mmss = (s) => { s = Math.max(0, Math.round(s)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
  const hue = (id) => `hsl(${Z.hueOf(id)} 65% 62%)`;
  const agent = (id) => ((F.d && F.d.agents) || []).find((a) => a.id === id);
  const short = (id) => { const a = agent(id); return a ? a.short : Z.nameOf(id); };
  const runner = (s) => s.by || s.agent;
  const hex = (id, size = 18) => { const n = short(id); return Z.glyph('agent', Z.monogram(n), Z.hueOf(id), size); };
  const curStep = (g) => g.steps.findIndex((s) => !['done', 'skipped'].includes(s.status));
  const goalsOf = (p) => (p.path ? F.d.goals.filter((g) => g.path === p.path) : []);
  const project = () => F.d && (F.d.projects.find((p) => p.key === F.key) || sorted()[0]);
  const inZone = (dir, zone) => zone.some((z) => dir === z || dir.startsWith(z + '/'));
  async function post(path, body, okText) {
    try { const r = await Z.api('/api/fleet/' + path, body); if (okText) Z.status(okText, 'ok'); await refresh(); return r; } catch (e) { Z.toast(e.message, 'warn', 8000); return null; }
  }
  const act = (g, a, okText) => post('act', { goal: g.id, act: a }, okText);

  // ───────────── the shape language ─────────────
  // Shape = where the step is in time. Colour = status, except “next”, which
  // wears the colour of the agent who will do it.
  //   done ● · running ⬡ with a countdown ring · next ◆ n · later ○ · blocked ⯃ ! · skipped –
  Z.stepMark = function stepMark(state, { n = '', color = 'var(--fg2)', frac = 0, size = 26, title } = {}) {
    const c = size / 2, r = c - 2.5, S = 'svg:';
    const pts = (k, rr, rot) => Array.from({ length: k }, (_, i) => { const a = rot + i * 2 * Math.PI / k; return `${(c + rr * Math.cos(a)).toFixed(1)},${(c + rr * Math.sin(a)).toFixed(1)}`; }).join(' ');
    const txt = (t, cls = '') => h(S + 'text', { x: c, y: c + size * 0.14, 'text-anchor': 'middle', 'font-size': size * 0.4, class: 'sm-t ' + cls, text: t });
    const kids = {
      done: () => [h(S + 'circle', { cx: c, cy: c, r, class: 'sm-done' }), h(S + 'path', { d: `M${c - r * 0.45} ${c} l${r * 0.33} ${r * 0.35} l${r * 0.6} ${-r * 0.7}`, class: 'sm-check' })],
      running: () => [h(S + 'polygon', { points: pts(6, r * 0.78, Math.PI / 6), class: 'sm-run' }), h(S + 'circle', { cx: c, cy: c, r: r + 0.5, class: 'sm-ring0' }),
        h(S + 'circle', { cx: c, cy: c, r: r + 0.5, class: 'sm-ring', pathLength: 100, 'stroke-dasharray': `${Math.max(2, Math.min(100, frac * 100))} 100`, transform: `rotate(-90 ${c} ${c})` })],
      next: () => [h(S + 'polygon', { points: pts(4, r + 1, 0), class: 'sm-next', style: `--ag:${color}` }), txt(n, 'dark')],
      blocked: () => [h(S + 'polygon', { points: pts(8, r + 0.5, Math.PI / 8), class: 'sm-block' }), txt('!', 'dark')],
      skipped: () => [h(S + 'line', { x1: c - r * 0.6, x2: c + r * 0.6, y1: c, y2: c, class: 'sm-skip' })],
      later: () => [h(S + 'circle', { cx: c, cy: c, r: r * 0.6, class: 'sm-later' })],
    };
    return h(S + 'svg', { class: 'sm sm-' + state, width: size, height: size, viewBox: `0 0 ${size} ${size}`, role: 'img', 'aria-label': title || state }, (kids[state] || kids.later)(), title ? h(S + 'title', {}, title) : null);
  };
  /** State of a step for the shape language, with its place in the queue. */
  function stateOf(g, i) {
    const s = g.steps[i];
    if (s.status === 'done' || s.status === 'skipped' || s.status === 'blocked') return { state: s.status };
    if (s.status === 'running') return { state: 'running', frac: (now() - s.started) / (s.minutes * 60) };
    if (s.status === 'queued') return { state: 'next', n: '▸', color: hue(runner(s)) };
    const q = F.d.queue.findIndex((x) => x.goal === g.id && x.step === i);
    return q >= 0 ? { state: 'next', n: String(q + 1), color: hue(runner(s)) } : { state: 'later' };
  }
  const mark = (g, i, size) => Z.stepMark(stateOf(g, i).state, { ...stateOf(g, i), size });

  // ───────────── relay bar: previous → now → next, across all projects ─────────────
  function relayBar() {
    const d = F.d, s = d.settings, flat = d.goals.flatMap((g) => g.steps.map((x, i) => ({ g, i, x })));
    const prev = flat.filter((e) => e.x.status === 'done' && e.x.ended).sort((a, b) => b.x.ended - a.x.ended).slice(0, 2).reverse();
    const run = flat.filter((e) => ['running', 'queued'].includes(e.x.status));
    const stuck = flat.filter((e) => e.x.status === 'blocked');
    const next = d.queue.map((q) => { const g = d.goals.find((x) => x.id === q.goal); return g && { g, i: q.step, x: g.steps[q.step], ready: q.ready }; }).filter(Boolean).slice(0, 5);
    const item = (e, when, cls) => h('button', { class: 'rl-item ' + cls, type: 'button', style: `--ag:${hue(runner(e.x))}`, title: `${e.x.title}\n${short(runner(e.x))} · ${e.g.name} · ${e.g.title}`, onclick: () => { select(e.g.path); F.open.add(e.g.id + ':' + e.i); paint(true); } },
      mark(e.g, e.i, 28), h('span', { class: 'rl-txt' }, h('b', { text: e.x.title }), h('span', {}, short(runner(e.x)), ' · ', e.g.name, ' · ', when)));
    const waiting = !d.settings.runner ? 'Claude Code is not installed, so no agent can run.' : d.goals.length ? 'Nothing is waiting. Start a goal to feed the relay.' : 'Choose a project, set a goal, then start it. Agents take the steps one after the other.';
    const on = !s.paused;
    return [
      h('div', { class: 'rl-ctl' },
        h('button', { class: 'btn rl-switch' + (on ? ' on' : ''), type: 'button', role: 'switch', 'aria-checked': String(on), title: on ? 'The timer starts each next step. Click to hold every next step; running steps finish.' : 'No new step starts. Click to let the timer run.', onclick: () => post('settings', { paused: on }, on ? 'relay held' : 'relay running') }, h('i', { 'aria-hidden': 'true' }), on ? (s.in_shift ? 'Relay on' : 'Outside work hours') : 'Relay held'),
        h('label', { class: 'rl-slots', title: 'How many agents may work at the same time. The lead may hold up to half of the places.' }, h('span', { text: `${run.length} of` }),
          h('select', { 'aria-label': 'agents at the same time', onchange: (e) => post('settings', { max_parallel: Number(e.target.value) }) }, ...[1, 2, 3, 4, 5, 6, 8].map((n) => h('option', { value: n, selected: n === s.max_parallel, text: String(n) }))), h('span', { text: 'agents working' }))),
      h('div', { class: 'rl-track', 'data-scroll': '' },
        prev.map((e) => item(e, Z.ago(e.x.ended), 'was')),
        stuck.map((e) => item(e, 'needs you', 'stuck')),
        run.map((e) => item(e, e.x.status === 'queued' ? 'starting' : h('span', { class: 'mono', 'data-left': e.x.started + e.x.minutes * 60 }), 'now')),
        next.map((e) => item(e, e.ready ? 'next' : `at ${day(e.g.start)}${hm(e.g.start)}`, 'next')),
        !prev.length && !run.length && !next.length && !stuck.length ? h('span', { class: 'muted rl-empty', text: waiting }) : null)];
  }

  // ───────────── project list ─────────────
  const weight = (p) => { const gs = goalsOf(p); return (gs.some((g) => g.status === 'armed') ? 4 : gs.some((g) => g.status !== 'done') ? 3 : 0) + (p.proc ? 2 : 0) + (p.id ? 1 : 0); };
  const sorted = () => [...F.d.projects].sort((a, b) => weight(b) - weight(a) || (Number(b.last) || 0) - (Number(a.last) || 0) || a.name.localeCompare(b.name));
  function projectRow(p) {
    const gs = goalsOf(p).filter((g) => g.status !== 'done'), team = [...new Set(gs.flatMap((g) => g.steps.filter((s) => !['done', 'skipped'].includes(s.status)).map(runner)))];
    const sel = project() && project().key === p.key;
    return h('div', { class: 'pj' + (sel ? ' sel' : '') + (p.path ? '' : ' cloud'), 'data-key': p.key },
      h('button', { class: 'pj-main', type: 'button', 'aria-current': sel ? 'true' : null, title: p.path || 'only on GitHub', onclick: () => select(p.key) },
        h('span', { class: 'pj-ico', 'aria-hidden': 'true' }, folderIcon(p)),
        h('span', { class: 'pj-txt' }, h('span', { class: 'pj-name', text: p.name }),
          h('span', { class: 'pj-sub', text: gs.length ? `${gs.length} goal${gs.length > 1 ? 's' : ''}, ${gs.reduce((n, g) => n + g.steps.filter((s) => s.status === 'done').length, 0)}/${gs.reduce((n, g) => n + g.steps.length, 0)} steps` : !p.path ? 'on GitHub only' : p.last ? 'changed ' + Z.ago(Number(p.last)) : p.role === 'readonly' ? 'read-only' : 'no goal yet' })),
        h('span', { class: 'pj-team' }, team.slice(0, 3).map((a) => hex(a, 18)), team.length > 3 ? h('span', { class: 'small muted', text: '+' + (team.length - 3) }) : null)),
      p.path ? h('button', { class: 'pj-go' + (p.proc ? ' live' : ''), type: 'button', title: p.proc ? 'running — open it with Inspect on' : p.launch ? `launch with Inspect on\n${p.launch.cmd}` : 'no start command found yet — open the project to set one', 'aria-label': 'launch ' + p.name, text: '▶', onclick: () => launch(p) }) : null);
  }
  function folderIcon(p) {
    const cloud = !p.path;
    return h('svg:svg', { viewBox: '0 0 20 20', width: 18, height: 18, class: 'fi' + (cloud ? ' cloud' : '') + (p.role === 'readonly' ? ' ro' : '') },
      h('svg:path', { d: cloud ? 'M5.5 15.5h9a3.3 3.3 0 0 0 .5-6.55A5 5 0 0 0 5.4 8.1 3.75 3.75 0 0 0 5.5 15.5z' : 'M2.5 5.2c0-.7.5-1.2 1.2-1.2h3.9l1.7 2h7c.7 0 1.2.5 1.2 1.2v7.6c0 .7-.5 1.2-1.2 1.2H3.7c-.7 0-1.2-.5-1.2-1.2z' }));
  }
  function list() {
    const q = F.q.toLowerCase(), all = sorted().filter((p) => !q || p.name.toLowerCase().includes(q) || p.key.toLowerCase().includes(q));
    const cloud = F.src === 'github', set = all.filter((p) => (cloud ? p.github : p.path));
    const here = set.filter((p) => p.path && p.role !== 'readonly'), ro = set.filter((p) => p.path && p.role === 'readonly'), gh = set.filter((p) => !p.path);
    const sec = (label, ps, open) => (ps.length ? h('details', { class: 'pj-sec', open: open || q || ps.some((p) => p.key === F.key) || null }, h('summary', {}, label, h('span', { class: 'muted', text: ' ' + ps.length })), ps.map(projectRow)) : null);
    const tab = (k, l, n) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(F.src === k), text: `${l} ${n}`, onclick: () => { F.src = k; LS('src', k); paint(true); } });
    return [h('div', { class: 'pj-tabs', role: 'group', 'aria-label': 'where the projects are' }, tab('computer', 'Computer', F.d.projects.filter((p) => p.path).length), tab('github', 'GitHub', F.d.projects.filter((p) => p.github).length)),
      sec('Only on GitHub', gh, true), sec(cloud ? 'Also on this computer' : 'Yours', here, true), sec('Read-only', ro, false), set.length ? null : h('p', { class: 'muted small', text: F.q ? `No project matches “${F.q}”.` : 'No GitHub repository found. Connect an account in Hub, or sign in with the `gh` command.' })];
  }
  function select(key) { if (F.key !== key) { F.key = key; F.zone.clear(); F.form = null; F.sig.side = ''; LS('project', key); } paint(true); loadTree(); }
  async function launch(p) {
    if (!p.launch && !p.proc) { select(p.key); const i = Z.$('#fl-cmd'); if (i) i.focus(); return; }
    await Z.launch(p.path);
  }

  // ───────────── zone map: folders wearing the colour of their agents ─────────────
  async function loadTree() {
    const p = project(); if (!p || F.trees.has(p.key)) return;
    F.trees.set(p.key, { loading: true }); let t;
    try {
      t = await Z.api('/api/fleet/tree?' + (p.path ? 'path=' + encodeURIComponent(p.path) : 'github=' + encodeURIComponent(p.github)));
      for (let i = 0; t.pending && i < 20; i++) { await new Promise((r) => setTimeout(r, 700)); t = await Z.api('/api/fleet/tree?github=' + encodeURIComponent(p.github)); }
      if (t.pending) t = { error: 'GitHub did not answer in time' };
    } catch (e) { t = { error: e.message }; }
    F.trees.set(p.key, t); paint(true);
  }
  /** Open edit steps of the project, one entry per agent and zone. */
  function claims(p) {
    return goalsOf(p).filter((g) => g.status !== 'done').flatMap((g) => g.steps.filter((s) => s.mode === 'edit' && !['done', 'skipped'].includes(s.status)).map((s) => ({ agent: runner(s), zone: s.zone, goal: g, live: s.status === 'running' })));
  }
  function zoneMap(p) {
    const t = F.trees.get(p.key);
    if (!t || t.loading) return h('p', { class: 'muted small', text: 'Reading the folders…' });
    if (t.error) return h('p', { class: 'muted small' }, 'Folders could not be read: ' + t.error + '. ', h('button', { class: 'chip', type: 'button', text: 'Try again', onclick: () => { F.trees.delete(p.key); paint(true); loadTree(); } }));
    const cl = claims(p), touched = new Set(goalsOf(p).filter((g) => g.status !== 'done').flatMap((g) => g.touched));
    const whole = cl.filter((c) => !c.zone.length);
    const tile = (d, depth) => {
      const on = cl.filter((c) => c.zone.length && inZone(d.path, c.zone)), agents = [...new Set(on.map((c) => c.agent))], clash = new Set(on.map((c) => c.goal.id)).size > 1;
      const picked = F.zone.has(d.path), under = !picked && inZone(d.path, [...F.zone]), n = [...touched].filter((f) => f.startsWith(d.path + '/')).length;
      const btn = h('button', { class: 'zt-name', type: 'button', disabled: !p.path || null, 'aria-pressed': String(picked || under), title: `${d.path} · ${d.files} files${agents.length ? '\nzone of ' + agents.map(short).join(', ') : ''}${clash ? '\n▲ two goals change this folder: their branches may conflict' : ''}${p.path ? '\nclick to use it as the zone of a new goal' : ''}`, onclick: () => toggleZone(d.path) },
        h('span', { class: 'zt-t', text: d.name }), n ? h('span', { class: 'zt-n', title: `${n} file(s) changed by agents`, text: `${n} changed` }) : null, clash ? h('span', { class: 'zt-clash', text: '▲' }) : null, agents.map((a) => hex(a, 16)));
      return h('div', { class: `zt d${depth}` + (agents.length ? ' has' : '') + (on.some((c) => c.live) ? ' live' : '') + (picked ? ' pick' : under ? ' under' : ''), style: agents.length ? `--ag:${hue(agents[0])};--ag2:${hue(agents[agents.length - 1])}` : null },
        btn, depth < 2 && d.dirs.length ? h('div', { class: 'zt-kids' }, d.dirs.slice(0, 14).map((k) => tile(k, depth + 1)), d.dirs.length > 14 ? h('span', { class: 'muted small', text: `+${d.dirs.length - 14} more` }) : null) : null);
    };
    return [
      whole.length ? h('p', { class: 'zone-all small' }, [...new Set(whole.map((c) => c.agent))].map((a) => hex(a, 16)), ' ', [...new Set(whole.map((c) => short(c.agent)))].join(', '), ' may change the whole project.') : null,
      t.dirs.length ? h('div', { class: 'zones' }, t.dirs.map((d) => tile(d, 0))) : h('p', { class: 'muted small', text: 'No sub-folders.' })];
  }
  function toggleZone(path) {
    if (F.zone.has(path)) F.zone.delete(path);
    else { for (const z of [...F.zone]) if (z.startsWith(path + '/') || path.startsWith(z + '/')) F.zone.delete(z); F.zone.add(path); }
    if (F.form && F.form.setZone) F.form.setZone([...F.zone]);
    paint(true);
  }

  // ───────────── goals ─────────────
  const STATE = { draft: ['Not started', 'pending'], armed: ['On the relay', 'running'], paused: ['Paused', 'skipped'], blocked: ['Needs you', 'warn'], done: ['Finished', 'ok'] };
  function goalCard(g) {
    const i = curStep(g), cur = g.steps[i], live = cur && ['running', 'queued'].includes(cur.status), [label, st] = STATE[g.status] || STATE.draft;
    const first = g.steps[0], last = g.steps[g.steps.length - 1];
    const btn = (text, a, title, cls = '') => h('button', { class: 'btn ' + cls, type: 'button', text, title, onclick: () => act(g, a) });
    const del = h('button', { class: 'chip ghost', type: 'button', text: 'Delete', title: 'remove the goal; its branch and files stay', onclick: (e) => Z.confirm2(e.currentTarget, 'Delete it?', () => act(g, 'delete', 'goal deleted')) });
    return h('article', { class: `gl card s-${g.status}`, 'data-c': 'Fleet/Goal', 'data-goal': g.id },
      h('header', { class: 'gl-head' },
        h('span', { class: `prio p${g.priority}`, title: PRIO[g.priority - 1][1] + ' priority', 'aria-label': PRIO[g.priority - 1][1] + ' priority' }, h('i'), h('i'), h('i')),
        h('div', { class: 'grow' }, h('h3', { text: g.title }), h('div', { class: 'gl-when small muted' }, g.status === 'done' ? `finished ${Z.ago(g.updated)}` : `${first.estimated ? 'about ' : ''}${day(first.from)}${hm(first.from)} to ${day(last.to)}${hm(last.to)}`, g.why ? ' · ' + g.why : '')),
        h('span', { class: 'st st-' + st, text: label }),
        g.status === 'done' ? null : g.status === 'armed' ? btn(live ? 'Pause after this step' : 'Pause', 'pause', 'the running step finishes, the next one waits') : btn(g.status === 'blocked' ? 'Try again' : '▶ Start', 'start', 'the relay runs the steps one after the other', 'primary'),
        live && cur.status === 'running' ? btn('■ Stop', 'stop', 'end the running agent now') : null),
      h('ol', { class: 'gl-track' }, g.steps.map((s, k) => stepItem(g, s, k))),
      g.steps.map((s, k) => (F.open.has(g.id + ':' + k) || s.status === 'blocked' ? stepDetail(g, s, k) : null)),
      h('footer', { class: 'gl-foot' },
        g.branch ? h('button', { class: 'chip', type: 'button', text: `See the changes (${g.touched.length} file${g.touched.length === 1 ? '' : 's'})`, onclick: () => showDiff(g) }) : null,
        g.branch ? h('span', { class: 'small muted ellip', title: g.workdir }, 'on branch ', h('span', { class: 'mono', text: g.branch })) : g.git || g.direct ? null : h('label', { class: 'small warn-text gl-direct' }, h('input', { type: 'checkbox', checked: g.direct, onchange: (e) => post('goal', { id: g.id, direct: e.target.checked }) }), ' No git here: let agents edit the folder itself'),
        g.direct && !g.git ? h('span', { class: 'small warn-text', text: '▲ agents edit this folder directly' }) : null,
        h('span', { class: 'grow' }), live ? null : h('button', { class: 'chip ghost', type: 'button', text: 'Edit', onclick: () => openForm(g) }), live ? null : del));
  }
  function stepItem(g, s, k) {
    const st = stateOf(g, k), key = g.id + ':' + k, who = runner(s);
    return h('li', { class: 'stp is-' + st.state, style: `--ag:${hue(who)}` },
      h('button', { class: 'stp-b', type: 'button', 'aria-expanded': String(F.open.has(key)), title: `${s.title}\n${short(who)} ${MODE[s.mode][0]}${s.zone.length ? ' ' + s.zone.join(', ') : ''}`, onclick: () => { if (F.open.has(key)) F.open.delete(key); else { F.open.add(key); loadLog(s); } paint(true); } },
        h('span', { class: 'stp-m' }, mark(g, k, 28)),
        h('span', { class: 'stp-t', text: s.title }),
        h('span', { class: 'stp-w' }, hex(who, 16), h('span', { class: 'ellip', text: short(who) + (s.by && s.by !== s.agent ? ' helps ' + short(s.agent) : '') })),
        h('span', { class: 'stp-h mono' }, s.status === 'running' ? h('span', { class: 'live-text', 'data-left': s.started + s.minutes * 60 }) : s.status === 'done' ? `${hm(s.ended)} · ${s.ended - s.started < 60 ? 'under 1 min' : dur(s.ended - s.started)}` : s.status === 'skipped' ? 'skipped' : `${hm(s.from)} · ${dur(s.minutes * 60)}`)));
  }
  function stepDetail(g, s, k) {
    const log = F.logs.get(s.mission), isCur = curStep(g) === k;
    return h('section', { class: 'sd well' + (s.status === 'blocked' ? ' stuck' : ''), 'data-c': 'Fleet/Step' },
      h('div', { class: 'sd-head' }, mark(g, k, 20), h('strong', { text: `${k + 1}. ${s.title}` }), h('span', { class: 'grow' }),
        h('span', { class: 'small muted', text: `${short(runner(s))} ${MODE[s.mode][0]} ${s.mode === 'edit' ? (s.zone.length ? s.zone.join(', ') : 'the whole project') : ''}${s.model ? ' · ' + s.model : ''}` })),
      s.note ? h('p', { class: s.status === 'blocked' ? 'warn-text' : 'muted small', text: s.note }) : null,
      s.status === 'running' && s.live ? h('p', { class: 'small mono live-text', text: s.live }) : null,
      s.detail ? h('details', {}, h('summary', { class: 'small', text: 'Instructions' }), h('pre', { class: 'sd-pre', text: s.detail })) : null,
      s.report ? h('details', { open: s.status === 'blocked' || s.status === 'done' || null }, h('summary', { class: 'small', text: 'Report (the baton for the next step)' }), h('pre', { class: 'sd-pre', text: s.report })) : null,
      log && log.length ? h('details', { open: s.status === 'running' || null }, h('summary', { class: 'small', text: `What it did · ${log.length} lines` }), h('pre', { class: 'sd-pre mono', text: log.slice(-40).join('\n') })) : null,
      isCur && !['running', 'queued'].includes(s.status) ? h('div', { class: 'row gap wrap' },
        s.status === 'blocked' ? h('button', { class: 'btn', type: 'button', text: 'Accept and continue', title: 'count this step as done', onclick: () => act(g, 'accept') }) : null,
        h('button', { class: 'chip', type: 'button', text: 'Skip this step', onclick: () => act(g, 'skip') })) : null);
  }
  async function loadLog(s) {
    if (!s.mission) return;
    try { F.logs.set(s.mission, (await Z.api('/api/fleet/log?mission=' + s.mission)).log); paint(); } catch (e) { /* the run folder was removed */ }
  }
  async function showDiff(g) {
    let d; try { d = await Z.api('/api/fleet/diff?goal=' + g.id); } catch (e) { Z.toast(e.message, 'warn'); return; }
    const merge = `git -C '${g.path.replace(/'/g, "'\\''")}' merge ${g.branch}`;
    const dlg = h('dialog', { class: 'fl-dlg plane', 'aria-label': 'changes of ' + g.title }, h('header', { class: 'row gap' }, h('h3', { class: 'grow', text: g.title }), h('button', { class: 'btn ghost', type: 'button', text: '✕', 'aria-label': 'close', onclick: () => dlg.close() })),
      h('p', { class: 'small muted', text: `${d.files.length} file(s) on ${d.branch}. Your own folder is unchanged until you merge.` }),
      d.uncommitted ? h('p', { class: 'small warn-text', text: 'Some changes are not committed on that branch yet, so a merge would miss them. Commit them in the working copy first.' }) : null,
      h('div', { class: 'row gap wrap' }, h('code', { class: 'fl-code', text: merge }), h('button', { class: 'chip', type: 'button', text: 'Copy', onclick: () => navigator.clipboard.writeText(merge).then(() => Z.status('copied', 'ok'), () => Z.status('select the command to copy it', 'warn')) }),
        h('button', { class: 'chip', type: 'button', text: 'Open the working copy', onclick: () => Z.api('/api/hub/open', { path: d.workdir }).catch((e) => Z.toast(e.message, 'warn')) })),
      h('pre', { class: 'fl-diff' }, d.diff ? d.diff.split('\n').map((l) => h('span', { class: l.startsWith('+') ? 'a' : l.startsWith('-') ? 'r' : l.startsWith('@@') ? 'h' : '', text: l + '\n' })) : 'New files only: ' + d.files.join(', '), d.cut ? '\n… cut here; open the working copy for the rest' : ''));
    dlg.addEventListener('close', () => dlg.remove()); document.body.append(dlg); dlg.showModal();
  }

  // ───────────── goal form ─────────────
  function openForm(g, draft = {}) {
    const p = project(); if (!p || !p.path) return;
    F.zone = new Set(draft.zone || (g ? [] : [...F.zone]));
    F.form = { goal: g || null, el: null, setZone: null };
    F.form.el = buildForm(p, g, draft); F.sig.side = '';
    paint(true); const t = Z.$('.gf [name=title]'); if (t) t.focus();
  }
  const closeForm = () => { F.form = null; F.sig.side = ''; paint(true); };
  function buildForm(p, g, draft) {
    const field = (l, el, hint) => h('label', { class: 'gf-f' }, h('span', { class: 'gf-l', text: l }), el, hint ? h('span', { class: 'small muted', text: hint }) : null);
    const title = h('input', { type: 'text', name: 'title', maxlength: 160, required: true, value: g ? g.title : draft.title || '', placeholder: 'e.g. Show the file size on each card' });
    const why = h('input', { type: 'text', maxlength: 600, value: g ? g.why : draft.why || '', placeholder: 'the reason; agents read it' });
    let prio = g ? g.priority : draft.priority || 3;
    const prioB = PRIO.map(([v, l]) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(v === prio), text: l, onclick: () => { prio = v; prioB.forEach((b, i) => b.setAttribute('aria-pressed', String(i + 1 === v))); } }));
    const local = (t) => { const d = new Date(t * 1000 - new Date(t * 1000).getTimezoneOffset() * 60000); return d.toISOString().slice(0, 16); };
    const st0 = g ? g.start : draft.start || 0;
    const start = h('input', { type: 'datetime-local', value: st0 > now() ? local(st0) : '' });
    const err = h('p', { class: 'err-text small', role: 'alert' });
    const common = () => ({ title: title.value.trim(), why: why.value.trim(), priority: prio, start: start.value ? Math.round(new Date(start.value).getTime() / 1000) : 0 });
    const send = async (body, startIt) => {
      err.textContent = '';
      try {
        const r = await Z.api('/api/fleet/goal', body);
        // A calendar block that became a goal is replaced by the goal's steps.
        if (draft.plan) { await Z.api('/api/plan/delete', { id: draft.plan }); draft.plan = 0; }
        if (startIt) await Z.api('/api/fleet/act', { goal: r.id, act: 'start' });
        Z.track('reach', 'fleet/goal'); F.zone.clear();
        await refresh();
        if (g || startIt) closeForm(); else openForm(F.d.goals.find((x) => x.id === r.id));
      } catch (e) { err.textContent = e.message; await refresh(); }
    };
    let body, footer;
    if (!g) {
      const recipe = h('select', {}, F.d.recipes.map((r) => h('option', { value: r.id, selected: r.id === (draft.recipe || 'feature'), text: `${r.label} · ${r.steps} step${r.steps > 1 ? 's' : ''}` })));
      const detail = h('textarea', { rows: draft.detail ? 8 : 4, maxlength: 12000, placeholder: 'What exactly should be different when it is done?' }); detail.value = draft.detail || '';
      const zone = h('div', { class: 'gf-zone' });
      F.form.setZone = (z) => zone.replaceChildren(...(z.length ? z.map((d) => h('span', { class: 'chip static' }, d, h('button', { class: 'gf-x', type: 'button', 'aria-label': 'remove ' + d, text: '×', onclick: () => toggleZone(d) }))) : [h('span', { class: 'small muted', text: 'The whole project. Click folders on the map to limit it.' })]));
      F.form.setZone([...F.zone]);
      const make = (startIt) => {
        const b = { ...common(), path: p.path, zone: [...F.zone], direct: false };
        if (draft.agent) b.steps = [{ title: b.title, detail: detail.value, agent: draft.agent, mode: 'edit', skill: 'build', zone: b.zone, minutes: draft.minutes || 30 }];
        else Object.assign(b, { recipe: recipe.value, detail: detail.value });
        return send(b, startIt);
      };
      body = [field('What', detail), draft.agent ? field('Who', h('span', { class: 'row gap' }, hex(draft.agent), short(draft.agent), h('span', { class: 'small muted', text: `${draft.minutes || 30} min` }))) : field('How', recipe, 'Zorganic picks the best agent for each step. You can change them next.'), h('div', { class: 'gf-f' }, h('span', { class: 'gf-l', text: 'Where (zone)' }), zone)];
      footer = [h('button', { class: 'btn primary', type: 'submit', text: draft.agent ? 'Create' : 'Create and review the steps' }), h('button', { class: 'btn', type: 'button', text: draft.agent ? 'Create and start' : 'Create and start now', onclick: () => { if (form.reportValidity()) make(true); } })];
      var submit = () => make(false);
    } else {
      const steps = g.steps.map((s) => ({ ...s, zone: [...s.zone] })), box = h('div', { class: 'gf-steps' });
      const draw = () => box.replaceChildren(...steps.map((s, i) => {
        const fixed = ['done', 'skipped'].includes(s.status);
        const move = (d) => { const j = i + d; if (j < 0 || j >= steps.length || ['done', 'skipped'].includes(steps[j].status)) return; [steps[i], steps[j]] = [steps[j], steps[i]]; draw(); };
        return h('fieldset', { class: 'gf-step card', disabled: fixed || null, style: `--ag:${hue(s.agent)}` },
          h('div', { class: 'row gap' }, h('b', { class: 'gf-n', text: String(i + 1) }), h('input', { type: 'text', class: 'grow', maxlength: 160, value: s.title, 'aria-label': `title of step ${i + 1}`, oninput: (e) => { s.title = e.target.value; } }),
            h('button', { class: 'chip ghost', type: 'button', text: '↑', 'aria-label': 'earlier', onclick: () => move(-1) }), h('button', { class: 'chip ghost', type: 'button', text: '↓', 'aria-label': 'later', onclick: () => move(1) }), h('button', { class: 'chip ghost', type: 'button', text: '×', 'aria-label': 'remove step', onclick: () => { steps.splice(i, 1); draw(); } })),
          h('div', { class: 'gf-row' },
            h('select', { 'aria-label': 'agent', onchange: (e) => { s.agent = e.target.value; draw(); } }, F.d.agents.map((a) => h('option', { value: a.id, selected: a.id === s.agent, text: `${a.rank}. ${a.short}` }))),
            h('select', { 'aria-label': 'what it may do', onchange: (e) => { s.mode = e.target.value; } }, Object.entries(MODE).map(([m, [l]]) => h('option', { value: m, selected: m === s.mode, text: l }))),
            h('span', { class: 'row' }, h('input', { type: 'number', min: 1, max: 600, value: s.minutes, 'aria-label': 'minutes', oninput: (e) => { s.minutes = Number(e.target.value); } }), h('span', { class: 'small muted', text: ' min' }))),
          h('input', { type: 'text', class: 'mono small', value: s.zone.join(', '), placeholder: 'zone: folders, separated by commas (empty = whole project)', 'aria-label': 'zone', oninput: (e) => { s.zone = e.target.value.split(',').map((x) => x.trim()).filter(Boolean); } }),
          h('details', {}, h('summary', { class: 'small muted', text: s.detail ? 'Instructions' : 'Add instructions' }), h('textarea', { rows: 5, maxlength: 12000, text: s.detail, 'aria-label': 'instructions', oninput: (e) => { s.detail = e.target.value; } })));
      }), h('button', { class: 'chip', type: 'button', text: '+ Step', onclick: () => { steps.push({ title: '', detail: '', agent: F.d.agents[0].id, mode: 'edit', skill: 'build', zone: [], minutes: 30, status: 'todo' }); draw(); } }));
      draw();
      body = [h('div', { class: 'gf-f' }, h('span', { class: 'gf-l', text: 'Steps' }), box)];
      const upd = () => ({ ...common(), id: g.id, steps });
      footer = [h('button', { class: 'btn primary', type: 'button', text: '▶ Save and start', onclick: () => { if (form.reportValidity()) send(upd(), true); } }), h('button', { class: 'btn', type: 'submit', text: 'Save' })];
      submit = () => send(upd(), false);
    }
    const form = h('form', { class: 'gf', 'data-c': 'Fleet/GoalForm', onsubmit: (e) => { e.preventDefault(); submit(); } },
      h('div', { class: 'row gap' }, h('h3', { class: 'grow', text: g ? 'Edit the goal' : `New goal in ${p.name}` }), h('button', { class: 'btn ghost', type: 'button', text: '✕', 'aria-label': 'close the form', onclick: closeForm })),
      field('Goal', title), body, field('Why', why), h('div', { class: 'gf-f' }, h('span', { class: 'gf-l', text: 'Priority' }), h('span', { class: 'row gap wrap' }, prioB)),
      field('Not before', start, 'Empty: as soon as you start it.'), err, h('div', { class: 'row gap wrap gf-foot' }, footer),
      h('p', { class: 'small muted', text: 'Agents run on your Claude plan, in a separate copy of the project. Nothing is pushed or merged for you.' }));
    return form;
  }

  // ───────────── power: who leads, who helps ─────────────
  function powerPanel() {
    const as = F.d.agents, busy = as.filter((a) => a.share > 0);
    const steps = F.d.goals.filter((g) => ['armed', 'blocked'].includes(g.status)).flatMap((g) => g.steps.filter((s) => !['done', 'skipped'].includes(s.status)).map((s) => ({ g, s })));
    const row = (a) => {
      const mine = steps.filter((x) => runner(x.s) === a.id), cur = mine.find((x) => x.s.status === 'running') || mine[0];
      return h('li', { class: 'pw' + (a.rank === 1 ? ' lead' : '') + (a.running ? ' live' : ''), style: `--ag:${hue(a.id)}`, 'data-agent': a.id },
        h('span', { class: 'pw-rank', text: String(a.rank) }), hex(a.id, a.rank === 1 ? 34 : 24),
        h('div', { class: 'pw-main' }, h('div', { class: 'row gap' }, h('strong', { class: 'ellip', text: a.short }), a.rank === 1 ? h('span', { class: 'pw-tier', text: TIER.lead }) : null, h('span', { class: 'grow' }), h('span', { class: 'mono small', title: `quality ${a.quality} of 100\n` + a.parts.map((v, i) => `${PARTS[i]} ${v}%`).join(' · '), text: a.share ? Math.round(a.share * 100) + '%' : `q ${Math.round(a.quality)}` })),
          h('div', { class: 'pw-bar', 'aria-hidden': 'true' }, h('i', { style: `width:${a.share ? a.share * 100 : 0}%` })),
          h('div', { class: 'small muted ellip', title: cur ? `${cur.s.title} · ${cur.g.name}` : '' }, cur ? `${cur.s.title} · ${cur.g.name}` : `${a.model} · ${a.skills.slice(0, 2).join(', ')}`)),
        a.rank === 1 ? (F.d.settings.lead ? h('button', { class: 'chip ghost', type: 'button', text: 'Auto', title: 'let the best quality lead again', onclick: () => post('settings', { lead: '' }, 'the best agent leads') }) : null)
          : h('button', { class: 'chip ghost pw-pin', type: 'button', text: 'Lead', title: `make ${a.short} number one`, onclick: () => post('settings', { lead: a.id }, `${a.short} leads now`) }));
    };
    const shown = F.more ? as : as.filter((a) => a.rank <= 5 || a.share > 0);
    return [h('h2', { text: 'Agents by power' }),
      busy.length ? h('div', { class: 'pw-split', role: 'img', 'aria-label': 'power: ' + busy.map((a) => `${a.short} ${Math.round(a.share * 100)}%`).join(', ') }, busy.map((a) => h('i', { style: `flex:${a.share};--ag:${hue(a.id)}`, title: `${a.short} ${Math.round(a.share * 100)}%` }))) : null,
      h('ol', { class: 'pw-list' }, shown.map(row)),
      h('button', { class: 'chip ghost', type: 'button', text: F.more ? 'Show fewer' : `Show all ${as.length}`, onclick: () => { F.more = !F.more; F.sig.side = ''; paint(); } }),
      h('p', { class: 'small muted', text: 'Number one gets the strongest model, the first choice of steps and up to half of the places. The rank comes from finished work, rights and your 👍 👎.' })];
  }

  // ───────────── selected project ─────────────
  function projectHead(p) {
    const cmd = h('input', { id: 'fl-cmd', type: 'text', class: 'mono', maxlength: 400, placeholder: 'command that starts it, e.g. npm start', 'aria-label': 'start command' });
    return h('header', { class: 'fp-head' },
      h('div', { class: 'grow' }, h('h2', { class: 'fp-name', text: p.name }), h('div', { class: 'small muted ellip', title: p.path }, p.path ? Z.place(p.path).replace(/^\/home\/[^/]+\//, '~/') : 'only on GitHub', p.branch ? ' · ' + p.branch : '', p.note ? ' · ' + p.note : '')),
      p.path && (p.launch || p.proc) ? h('button', { class: 'btn primary', type: 'button', text: p.proc && p.proc.port ? '⌖ Open and inspect' : '▶ Launch and inspect', title: p.launch ? p.launch.cmd : '', onclick: () => Z.launch(p.path) })
        : p.path ? h('form', { class: 'row gap', onsubmit: (e) => { e.preventDefault(); if (cmd.value.trim()) Z.launch(p.path, { cmd: cmd.value.trim() }); } }, cmd, h('button', { class: 'btn', type: 'submit', text: '▶ Launch' }))
          : p.proc ? h('span', { class: 'live-text small', text: 'cloning…' }) : h('button', { class: 'btn primary', type: 'button', text: '⬇ Clone to this computer', title: `git clone ${p.github} next to your other projects`, onclick: async (e) => { e.currentTarget.disabled = true; const r = await post('clone', { github: p.github }, 'cloning…'); if (r) F.cloning = r.path; } }),
      p.path ? h('button', { class: 'btn', type: 'button', text: 'Open folder', onclick: () => Z.api('/api/hub/open', { path: p.path }).catch((e) => Z.toast(e.message, 'warn')) }) : null,
      p.github ? h('button', { class: 'btn', type: 'button', text: 'GitHub ↗', title: p.url, onclick: () => Z.api('/api/hub/open', { path: p.url }).catch((e) => Z.toast(e.message, 'warn')) }) : null);
  }
  function centre(p) {
    const gs = goalsOf(p).sort((a, b) => (a.status === 'done') - (b.status === 'done') || a.priority - b.priority || a.id - b.id);
    return [projectHead(p),
      h('section', { class: 'fp-sec', 'data-c': 'Fleet/Zones' }, h('div', { class: 'fp-sh' }, h('h3', { text: 'Folders and zones' }), h('span', { class: 'small muted grow', text: F.zone.size ? `${F.zone.size} folder${F.zone.size > 1 ? 's' : ''} chosen` : p.path ? 'A folder wears the colour of the agent who may change it.' : 'Clone it to put agents on it.' }),
        p.path && p.role !== 'readonly' && !F.form ? h('button', { class: 'btn', type: 'button', text: F.zone.size ? '⚑ New goal here' : '⚑ New goal', onclick: () => openForm(null) }) : p.role === 'readonly' ? h('span', { class: 'small muted', text: 'Read-only project: agents may only read it.' }) : null), zoneMap(p)),
      h('section', { class: 'fp-sec', 'data-c': 'Fleet/Goals' }, h('div', { class: 'fp-sh' }, h('h3', { text: 'Goals' }), h('span', { class: 'grow' }), gs.length ? legend() : null),
        gs.length ? gs.map(goalCard) : h('p', { class: 'muted small', text: p.path ? 'No goal yet. Choose folders above if the work should stay inside them, then press New goal.' : 'No goal: this repository is not on this computer.' }))];
  }
  const legend = () => h('span', { class: 'lgd small muted' }, [['done', 'done'], ['running', 'now', { frac: 0.6 }], ['next', 'next', { n: '1', color: 'var(--fg2)' }], ['later', 'later'], ['blocked', 'needs you']].map(([s, l, o]) => h('span', {}, Z.stepMark(s, { ...o, size: 16 }), l)));

  // ───────────── painting: each area repaints only when its data changed ─────────────
  function area(name, el, sig, make, force) {
    if (!force && F.sig[name] === sig) return;
    if (!force && el.contains(document.activeElement) && document.activeElement.matches('input, textarea, select')) return;
    F.sig[name] = sig;
    const top = el.scrollTop; el.replaceChildren(...[make()].flat(2).filter(Boolean)); el.scrollTop = top;
  }
  function paint(force) {
    const u = F.ui, d = F.d; if (!u || !u.root.isConnected || !d) return;
    const p = project(); if (p && F.key !== p.key && !F.key) F.key = p.key;
    const minute = Math.floor(now() / 15), goals = JSON.stringify([d.goals, d.queue]);
    area('relay', u.relay, goals + JSON.stringify(d.settings) + minute, relayBar, force);
    area('list', u.list, JSON.stringify(d.projects) + goals + F.q + F.key, list, force);
    if (p) area('main', u.main, F.key + goals + JSON.stringify([p, [...F.zone], !!F.form, [...F.open], [...F.logs].map(([k, v]) => [k, v.length])]) + minute + (F.trees.get(p.key) ? JSON.stringify(F.trees.get(p.key)).length : 0), () => centre(p), force);
    if (F.form) { if (F.sig.side !== 'form') { F.sig.side = 'form'; u.side.replaceChildren(F.form.el); u.side.scrollTop = 0; } } else area('side', u.side, JSON.stringify(d.agents) + goals + F.more, powerPanel, F.sig.side === '');
    tick();
  }
  /** Countdowns, once a second. */
  function tick() { for (const el of Z.$$('[data-left]')) { const s = Number(el.dataset.left) - now(); el.textContent = s > 0 ? mmss(s) + ' left' : 'time is up'; } }
  async function refresh() {
    if (F.busy) return; F.busy = true;
    try {
      const d = await Z.api('/api/fleet'); F.d = d;
      if (F.cloning && d.projects.some((p) => p.path === F.cloning)) { F.key = F.cloning; F.cloning = null; loadTree(); }
      paint();
      for (const s of d.goals.flatMap((g) => g.steps.filter((x, i) => x.status === 'running' && F.open.has(g.id + ':' + i)))) loadLog(s);
    } catch (e) { Z.status('projects: ' + e.message, 'warn'); } finally { F.busy = false; }
  }
  Z.fleet = { refresh, data: () => F.d, select, hue };

  Z.register('fleet', {
    title: 'Projects',
    async render() {
      F.sig = {};
      const search = h('input', { type: 'search', placeholder: 'Find a project', 'aria-label': 'find a project', value: F.q, oninput: (e) => { F.q = e.target.value; F.sig.list = ''; paint(); } });
      const u = F.ui = { relay: h('section', { class: 'fl-relay plane', 'data-c': 'Fleet/Relay', 'aria-label': 'relay: previous, current and next steps' }), list: h('div', { class: 'fl-list scroll' }), main: h('main', { class: 'fl-main scroll', 'data-c': 'Fleet/Project' }), side: h('aside', { class: 'fl-side well scroll', 'data-c': 'Fleet/Power' }) };
      u.root = h('div', { class: 'fl', 'data-c': 'Fleet' }, u.relay, h('nav', { class: 'fl-nav well', 'data-c': 'Fleet/Projects', 'aria-label': 'projects' }, search, u.list), u.main, u.side);
      u.main.append(h('p', { class: 'muted', text: 'Reading your projects…' }));
      Z.$('#view').append(u.root);
      const draft = Z.fleetDraft; Z.fleetDraft = null;
      if (draft && draft.path) { F.key = draft.path; F.form = null; }
      F.busy = false; await refresh();
      if (draft && draft.path) openForm(null, draft);
      if (F.form) paint(true);
      loadTree();
      clearInterval(F.timer); F.timer = setInterval(() => { if (!document.hidden) refresh(); }, POLL_MS);
      clearInterval(F.tick); F.tick = setInterval(tick, 1000);
    },
    leave() { clearInterval(F.timer); clearInterval(F.tick); F.ui = null; },
  });
  document.addEventListener('keydown', (e) => { if (e.key === '0' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.target.closest('input,textarea,select,[contenteditable]')) Z.go('fleet', { instant: true }); });
})();
