// Routines: periodic work per project (explore · refine · test · optimise · check · docs ·
// ux · security · deps · a11y · balance · refactor), each with an attributed specialist agent
// and the playbook in docs/routines/<kind>.md. When due, a routine goes into the queue.
// Project history: commits, agent turns (trails), agent log, routines.
// Data: GET /api/game (routines, kinds) · POST /api/game/routine/{save,toggle,remove,restore,run,here}
//       GET /api/game/changes?path= (commits, turns, next)
// The document event `z-routines` (game.js) says the facts changed: open dialogs redraw their
// lists, never the fields the owner is typing in.
'use strict';
(() => {
  const { h } = Z;
  const EVERY = [[1, 'every hour'], [3, 'every 3 h'], [6, 'every 6 h'], [12, 'twice a day'], [24, 'daily'], [72, 'every 3 days'], [168, 'weekly']];
  const hm = (t) => new Date(t * 1000).toLocaleString('en-GB', { weekday: 'short', hour: '2-digit', minute: '2-digit' });
  const ago = (t) => { const s = Date.now() / 1000 - t; return s < 3600 ? `${Math.max(1, Math.round(s / 60))} min ago` : s < 86400 ? `${Math.round(s / 3600)} h ago` : `${Math.round(s / 86400)} d ago`; };
  const inT = (t) => { const s = t - Date.now() / 1000; return s <= 60 ? 'now' : s < 3600 ? `in ${Math.round(s / 60)} min` : s < 86400 ? `in ${Math.round(s / 3600)} h` : `in ${Math.round(s / 86400)} d`; };
  const every = (n) => (EVERY.find((e) => e[0] === n) || [0, n < 1 ? `every ${Math.round(n * 60)} min` : n % 24 ? `every ${n} h` : `every ${n / 24} days`])[1];
  const gd = () => Z.game.data() || { routines: [], kinds: [] };
  const all = () => gd().routines || [];
  const kindOf = (id) => (gd().kinds || []).find((k) => k.id === id) || { id, label: id, agent: 'Scout', what: '' };
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
  /** Agent names as the server keeps them: letters, digits, - and _, 24 at most. */
  const clean = (s) => [...String(s || '').replace(/[^\p{L}\p{N}_-]/gu, '')].slice(0, 24).join('');
  const projOf = (path) => (Z.routines.projects || []).find((p) => p.path === path);
  const isLocked = (r) => { if (typeof r.locked === 'boolean') return r.locked; const p = projOf(r.path); return !!p && p.role !== 'active'; };
  const dayLimit = () => { const q = gd().queue || {}; return typeof q.day_limit === 'number' ? q.day_limit : null; };
  async function op(name, body) { try { const r = await Z.api('/api/game/routine/' + name, body); await Z.game.refresh(); return r; } catch (e) { Z.toast(e.message, 'warn'); return null; } }
  const spec = (r) => ({ path: r.path, name: r.name, kind: r.kind, every_h: r.every_h, agent: r.agent, notes: r.notes || '', enabled: r.enabled !== false, cycle: r.cycle || [] });

  /** Delete with Undo: the server keeps deleted routines, so the same one comes back, loop position included. */
  async function del(r) {
    if (!await op('remove', { id: r.id })) return;
    Z.dispatch.undo(`${kindOf(r.kind).label} on ${r.name} deleted.`, async () => { if (await op('restore', { id: r.id })) Z.toast('Routine is back.', 'ok'); });
  }

  /** Draw `make()` into `host`, and again whenever the facts change; keeps focus, scroll and a click in progress. */
  function follow(host, make) {
    let down = false, late = false;
    const draw = () => {
      if (down) { late = true; return; }
      late = false;
      const f = document.activeElement, had = f && host.contains(f), row = had && f.closest('[data-rid], [data-name]'), act = had && f.dataset.act, top = host.scrollTop;
      const same = (a, b) => a.dataset.rid === b.dataset.rid && a.dataset.name === b.dataset.name;
      host.replaceChildren(...make().filter(Boolean)); host.scrollTop = top;
      if (!had) return;
      const again = row && Z.$$('[data-rid], [data-name]', host).find((x) => same(x, row)), btn = again && (act ? Z.$(`[data-act="${act}"]`, again) : again);
      (btn || Z.$('button', host) || host.closest('.dz-sheet')).focus({ preventScroll: true });
    };
    host.addEventListener('pointerdown', () => {
      down = true; const up = () => { for (const t of ['pointerup', 'pointercancel']) document.removeEventListener(t, up, true); setTimeout(() => { down = false; if (late) draw(); }, 0); };
      for (const t of ['pointerup', 'pointercancel']) document.addEventListener(t, up, true);
    });
    const on = () => { if (host.isConnected) draw(); else document.removeEventListener('z-routines', on); };
    document.addEventListener('z-routines', on); draw();
    return draw;
  }

  /** Create or edit a routine. Every current value is an option, so saving an untouched form changes nothing. */
  function edit(r, projects, path) {
    r = r || {};
    const want = r.path || path || '', mine = projects.filter((p) => p.path && p.role === 'active').map((p) => ({ path: p.path, name: p.name }));
    if (want && !mine.some((p) => p.path === want)) { const p = projects.find((x) => x.path === want); mine.unshift({ path: want, name: `${(p && p.name) || r.name || want.split('/').pop()} (locked)` }); }
    if (!mine.length) { Z.toast('No workable project: turn a green light on first.', 'warn'); return; }
    const opts = (list, cur) => list.map(([v, l]) => h('option', { value: v, text: l, selected: v === cur || null }));
    const kinds = (gd().kinds || []).map((k) => [k.id, `${k.label} — ${k.what}`]); if (r.kind && !kinds.some((k) => k[0] === r.kind)) kinds.unshift([r.kind, r.kind]);
    const evs = r.every_h && !EVERY.some((e) => e[0] === r.every_h) ? [[r.every_h, every(r.every_h)], ...EVERY] : EVERY;
    const cyc = (r.cycle || []).join(','), loops = [['', 'single kind (no loop)'], ...(gd().patterns || []).map((p) => [p.kinds.join(','), `${p.label}: ${p.kinds.join(' → ')}`])];
    if (cyc && !loops.some((l) => l[0] === cyc)) loops.push([cyc, `custom: ${r.cycle.join(' → ')}`]);
    const proj = h('select', { class: 'inp', 'aria-label': 'project' }, opts(mine.map((p) => [p.path, p.name]), want));
    const kind = h('select', { class: 'inp', 'aria-label': 'kind' }, opts(kinds, r.kind || 'explore'));
    const ev = h('select', { class: 'inp', 'aria-label': 'frequency' }, opts(evs, r.every_h || 24));
    const loop = h('select', { class: 'inp', 'aria-label': 'loop pattern' }, opts(loops, cyc));
    const agent = h('input', { class: 'inp', value: r.agent || kindOf(kind.value).agent, 'aria-label': 'agent', placeholder: 'agent name', title: 'letters, digits, - and _, 24 at most' });
    kind.addEventListener('change', () => { if (!r.agent) agent.value = kindOf(kind.value).agent; });
    agent.addEventListener('change', () => { agent.value = clean(agent.value); });
    const notes = h('textarea', { class: 'inp', rows: 3, placeholder: 'Extra focus for this project (optional): files, features, constraints…' }); notes.value = r.notes || '';
    const on = h('input', { type: 'checkbox' }); on.checked = r.enabled !== false;
    const kindL = h('label', { class: 'dz-l' }, h('span', { text: 'Kind of work' }), kind), help = h('p', { class: 'rt-help small', role: 'status' });
    const lim = dayLimit(), limT = lim ? `the daily limit of ${lim} automatic turns per project` : lim === 0 ? 'the daily turn limit (none is set now)' : 'the daily turn limit';
    const say = () => {
      const n = loop.value ? loop.value.split(',').length : 0; kindL.classList.toggle('hidden', !!n);
      help.textContent = n ? `The loop goes on to its next step as soon as one is finished, until ${limT}. “How often” is the pause between two full loops of ${n} steps.` : `Runs one job each time: ${ev.selectedOptions[0].text}. It counts towards ${limT}.`;
    };
    loop.addEventListener('change', say); ev.addEventListener('change', say); say();
    Z.dispatch.modal(r.id ? 'Edit routine' : 'New routine', [
      h('label', { class: 'dz-l' }, h('span', { text: 'Project' }), proj),
      h('label', { class: 'dz-l' }, h('span', { text: 'Loop pattern' }), loop), kindL,
      h('div', { class: 'ws-g' }, h('label', { class: 'dz-l' }, h('span', { text: 'How often' }), ev), h('label', { class: 'dz-l' }, h('span', { text: 'Specialist agent' }), agent)),
      help,
      h('label', { class: 'dz-l' }, h('span', { text: 'Notes' }), notes),
      h('label', { class: 'dz-c' }, on, h('span', { text: 'Active (runs by itself when due)' })),
      h('p', { class: 'muted small', text: 'The agent follows the playbook of the kind (docs/routines/<kind>.md) and writes docs/agent-log.md in the project.' }),
    ], r.id ? 'Save' : 'Create', async () => !!await op('save', { id: r.id || '', path: proj.value, kind: kind.value, every_h: Number(ev.value), agent: clean(agent.value), notes: notes.value.trim(), enabled: on.checked, cycle: loop.value ? loop.value.split(',') : [] }), { hold: true });
  }

  /** Automatic turns this project used today, against the daily limit. */
  function turnsToday(path) {
    const day = gd().day; if (!day) return null;
    const n = Number(day[path]) || 0, lim = dayLimit(), full = lim > 0 && n >= lim; if (!n && !lim) return null;
    return h('span', { class: 'rt-day' + (full ? ' full' : ''), title: 'automatic agent turns on this project today' + (full ? ': the limit is reached, it goes on tomorrow' : ''), text: `${lim ? `${n}/${lim}` : n} turns today` });
  }
  /** A routine runs on one machine only. `from_host` names it when it is not this one. */
  function row(r, compact) {
    const k = kindOf(r.kind), on = r.enabled !== false, lock = isLocked(r), n = (r.cycle || []).length, step = n ? (Number(r.runs) || 0) % n : 0, now = kindOf(r.now_kind || (n ? r.cycle[step] : r.kind));
    const act = (id, text, title, fn) => h('button', { class: 'chip ghost', type: 'button', 'data-act': id, title, 'aria-label': `${title}: ${k.label} on ${r.name}`, text, onclick: fn });
    const run = () => { if (lock) { Z.toast(Z.dispatch.LOCKED, 'warn'); return; } op('run', { id: r.id }).then((x) => x && Z.toast(`${now.label} on ${r.name} queued.`, 'ok')); };
    const here = () => op('here', { id: r.id }).then((x) => x && Z.toast(`${k.label} on ${r.name} now runs on this computer.`, 'ok'));
    return h('div', { class: 'rt-r' + (on ? '' : ' off') + (lock ? ' lock' : ''), 'data-rid': r.id },
      h('button', { class: 'pj-go' + (on ? ' on' : ''), type: 'button', role: 'switch', 'data-act': 'on', 'aria-checked': String(on), 'aria-label': `${k.label} on ${r.name} active`, title: on ? 'active: pause it' : 'paused: activate it', onclick: () => op('toggle', { id: r.id }) }, h('i')),
      Z.glyph('agent', Z.monogram(r.agent), Z.hueOf('term:' + r.agent), 22),
      h('div', { class: 'rt-t' },
        h('b', { class: 'ellip', title: n ? 'loop: ' + r.cycle.map((x) => kindOf(x).label).join(' → ') : k.what, text: n ? `⟳ step ${step + 1} of ${n} · ${now.label}` : k.label }),
        h('span', { class: 'muted small ellip', text: `${compact ? '' : r.name + ' · '}${r.agent} · ${n ? 'full loop ' : ''}${every(r.every_h)}` }),
        h('span', { class: 'rt-tags small' },
          lock ? h('span', { class: 'rt-lock', title: 'the project is locked: turn its green light on and this routine goes on', text: 'locked project' }) : null,
          r.from_host ? h('span', { class: 'rt-host', title: `${r.from_host} runs this routine, this computer does not. “Run here” moves it.`, text: `runs on ${r.from_host}` }) : null,
          r.fails > 0 ? h('span', { class: 'rt-fail', title: 'runs in a row that ended without finishing the step', text: `${r.fails} × not finished` }) : null,
          r.from_host ? null : turnsToday(r.path))),
      h('span', { class: 'rt-n small mono', title: r.last ? 'last run ' + hm(r.last) : 'never ran', text: !on ? 'paused' : lock ? 'waits' : r.next <= Date.now() / 1000 + 60 ? 'due' : inT(r.next) }),
      r.from_host ? act('here', 'Run here', `move it from ${r.from_host} to this computer`, here) : act('run', '▶', 'run now (goes to the queue)', run), act('edit', '✎', 'edit', () => edit(r, Z.routines.projects || [])), act('del', '✕', 'delete', () => del(r)));
  }

  /** Main page panel: routines grouped by agent = each agent's list of future work. */
  function panel(d) {
    Z.routines.projects = d.projects;
    const rs = (gd().routines || []).slice().sort((a, b) => (a.enabled === false) - (b.enabled === false) || a.next - b.next);
    const agents = [...new Set(rs.map((r) => clean(r.agent)))];
    const quick = (kind) => h('button', { class: 'chip', type: 'button', text: '+ ' + kindOf(kind).label, title: kindOf(kind).what, onclick: () => edit({ kind }, d.projects) });
    return h('div', { class: 'rt card', 'data-c': 'Home/Routines' },
      h('div', { class: 'gm-qh small muted rt-head' }, h('b', { text: 'Routines' }), h('span', { class: 'grow', text: ` · ${rs.filter((r) => r.enabled !== false).length} active · periodic work the agents do by themselves` }),
        syncBadge(), h('button', { class: 'chip', type: 'button', text: '⚒ Agent workshop', onclick: () => workshop() })),
      rs.length ? agents.map((a) => h('div', { class: 'rt-g' }, h('div', { class: 'rt-gh small' }, h('b', { text: a }), h('span', { class: 'muted', text: ' — ' + [...new Set(rs.filter((r) => clean(r.agent) === a).map((r) => kindOf(r.kind).label))].join(', ') })), rs.filter((r) => clean(r.agent) === a).map((r) => row(r))))
        : h('p', { class: 'muted small', text: 'No routine yet. Most projects only need to be dug into regularly: explore, refine definitions, test, optimise.' }),
      h('div', { class: 'rt-add' }, ['explore', 'refine', 'test', 'optimise', 'check'].map(quick), h('button', { class: 'chip primary', type: 'button', text: '+ Routine…', onclick: () => edit(null, d.projects) })));
  }

  /** A reply on one line, without the status word the loop reads. */
  const said = (s) => String(s || '').replace(/\**STATUS:\s*\w+\**\s*$/i, '').replace(/\s+/g, ' ').trim();
  const MARK = { failed: ['✕', 'failed'], running: ['▶', 'running'], interrupted: ['‖', 'interrupted'], done: ['✓', 'goal done'], ok: ['✓', 'finished'] };
  /** One project: what comes, what agents did, what changed; its routines and agent log. */
  async function project(p, d) {
    Z.routines.projects = d.projects;
    const get = () => Z.api('/api/game/changes?path=' + encodeURIComponent(p.path)).catch(() => null);
    let c = await get();
    // An older server sends neither `next` nor `turns`: use what the clock knows (12 h).
    const next = () => (c && c.next) || (d.upcoming || []).filter((u) => u.path === p.path && (!u.id || all().some((r) => r.id === u.id && r.enabled !== false))).sort((a, b) => a.t - b.t).slice(0, 10);
    const turns = () => (c && c.turns) || (d.trails || []).filter((t) => t.path === p.path).slice(-50).reverse();
    const list = (title, items, li, none) => [h('h3', {}, title, h('span', { class: 'muted small', text: items.length ? String(items.length) : '' })), items.length ? h('ol', { class: 'rt-list' }, items.map(li)) : h('p', { class: 'muted small', text: none })];
    const line = (cls, mark, word, who, t, text, tip) => h('li', { class: cls, title: tip || null }, h('i', { role: 'img', 'aria-label': word, title: word, text: mark }), h('div', { class: 'rt-li' }, h('div', { class: 'rt-lh small' }, h('b', { text: who }), h('span', { class: 'muted', text: t })), h('div', { class: 'rt-lt', text })));
    const time = (t) => new Date(t * 1000).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
    const coming = h('section', { 'aria-label': 'Upcoming' }), did = h('section', { 'aria-label': 'Agent turns' }), diff = h('section', { 'aria-label': 'Changes' }), mine = h('div');
    const draws = [
      follow(coming, () => list('Upcoming', next(), (u) => line('is-next', '↻', 'planned', u.agent, `${inT(u.t)} · ${hm(u.t)}`, `${kindOf(u.kind).label}: ${kindOf(u.kind).what}`), p.role === 'active' ? 'Nothing planned. Add a routine below.' : 'Nothing will run while the project is locked.')),
      follow(did, () => list(c && c.turns ? 'Agent turns' : 'Agent turns, last 12 h', turns(), (t) => { const m = MARK[t.status] || MARK.ok; return line('s-' + t.status, m[0], m[1], t.agent, t.status === 'running' ? `running since ${time(t.start)}` : `${ago(t.end || t.start)}${t.status === 'interrupted' ? ' · interrupted' : t.status === 'failed' ? ' · failed' : ''}`, said(t.reply || t.input || t.title), [t.title, `${time(t.start)}${t.end ? '–' + time(t.end) : ''}`, t.input, t.reply].filter(Boolean).join('\n')); }, 'No agent turn yet.')),
      follow(diff, () => list('Changes', (c && c.commits) || [], (x) => line('is-commit', '●', 'commit', x.hash, ago(x.t), x.subject, `${x.author} · ${time(x.t)}`), c ? 'No git history.' : 'Could not read the history.')),
    ];
    follow(mine, () => { const rs = all().filter((r) => r.path === p.path); return [h('h3', {}, 'Routines', h('span', { class: 'muted small', text: rs.length ? String(rs.length) : '' })), ...(rs.length ? rs.map((r) => row(r, true)) : [h('p', { class: 'muted small', text: 'None.' })])]; });
    const m = Z.dispatch.modal(`${p.name} — history and routines`, [
      h('div', { class: 'rt-hist' }, coming, did, diff),
      h('section', { class: 'rt-mine' }, mine, p.role === 'active' ? h('button', { class: 'chip primary', type: 'button', text: '+ Routine for ' + p.name, onclick: () => edit(null, Z.routines.projects || [], p.path) }) : h('p', { class: 'muted small', text: 'Locked project: turn its green light on to add routines.' })),
      c && c.agent_log ? h('details', {}, h('summary', { text: 'docs/agent-log.md' }), h('pre', { class: 'rt-log', tabindex: '0', text: c.agent_log })) : null,
    ], 'Close', () => {}, { plain: true });
    const on = async () => { if (!m.el.isConnected) { document.removeEventListener('z-routines', on); return; } const x = await get(); if (x) { c = x; for (const f of draws) f(); } };
    document.addEventListener('z-routines', on);
  }

  // ───────────── agents attributed to a project ─────────────
  /** The saved choice is fresher in /api/game than on the page's project list. */
  const defaultOf = (p) => clean(((gd().plans || {})[p.path] || {}).agent) || clean(p.agent) || kindOf('explore').agent;
  /** Agents with a routine here, plus the project's default agent (it takes "+ queue" and drops on the clock). */
  function agentsOf(p) {
    const rs = all().filter((r) => r.path === p.path), names = [...new Set(rs.map((r) => clean(r.agent)))], def = defaultOf(p);
    const out = names.map((n) => ({ name: n, def: false, rs: rs.filter((r) => clean(r.agent) === n) }));
    if (!names.length || (def !== kindOf('explore').agent && !names.includes(def))) out.unshift({ name: def, def: true, rs: [] });
    return out;
  }
  function agentChips(p) {
    return h('span', { class: 'rt-chips' }, agentsOf(p).map((a) => h('button', { class: 'rt-chip' + (a.def ? ' def' : ''), type: 'button',
      title: a.def ? `${a.name} is the default agent of this project: it takes what you queue here. Click to change it or assign work.` : `${a.name}: ${a.rs.map((r) => kindOf(r.now_kind || r.kind).label).join(', ')}. Click to see and change the list.`,
      onclick: (e) => { e.stopPropagation(); workshop(a.name, p.path); } }, Z.glyph('agent', Z.monogram(a.name), Z.hueOf('term:' + a.name), 18), h('span', { text: a.name }))));
  }
  /** Previous and upcoming changes of a project, for its card. */
  function timeline(p, d) {
    Z.routines.projects = d.projects;
    const past = p.recent ? p.recent.slice(0, 2) : (d.trails || []).filter((t) => t.path === p.path).slice(-2).reverse().map((t) => ({ t: t.end, who: t.agent, text: t.reply || t.input, status: t.status }));
    const next = (p.next || (d.upcoming || []).filter((u) => u.path === p.path)).slice(0, 2);
    if (!past.length && !next.length) return null;
    return h('ol', { class: 'rt-tl' },
      past.map((t) => { const m = t.status === 'commit' ? ['●', 'commit'] : MARK[t.status] || MARK.ok, text = said(t.text); return h('li', { class: 'past s-' + t.status, title: `${m[1]}: ${text}` }, h('i', { text: m[0] }), h('span', { class: 'ellip grow', text: `${t.who}: ${text}` }), h('small', { text: t.status === 'running' ? 'now' : ago(t.t) })); }),
      next.map((u) => h('li', { class: 'next', title: kindOf(u.kind).what }, h('i', { text: '↻' }), h('span', { class: 'ellip grow', text: `${u.agent}: ${kindOf(u.kind).label}` }), h('small', { text: inT(u.t) }))));
  }

  // ───────────── workshop: agents, their profile and their list of work; sync ─────────────
  const builtIn = (n) => (gd().kinds || []).some((k) => k.agent === n);
  const workOf = (n) => all().filter((r) => clean(r.agent) === n);
  function allAgents(extra) {
    return [...new Set([...(gd().kinds || []).map((k) => k.agent), ...Object.keys(gd().agents || {}), ...all().map((r) => clean(r.agent)), extra])].filter(Boolean).sort((a, b) => a.localeCompare(b));
  }
  /** The role an agent gets when its profile has no text: from the server, or worked out here for an older one. */
  function defaultSpec(name) {
    const d = (gd().default_specialty || {})[name]; if (d) return d;
    const ks = (gd().kinds || []).filter((k) => k.agent === name).map((k) => k.label);
    return ks.length ? `Specialist in ${ks.join(', ').toLowerCase()}. Follows best practices, measures before and after, keeps going through docs/agent-plan.md.` : '';
  }
  function workshop(sel, path) {
    const drafts = new Map(); // text not saved yet, per agent, as long as the workshop is open
    let cur = clean(sel) || allAgents()[0], drawNav = null;
    const names = h('div', { class: 'ws-names' }), right = h('section', { class: 'ws-r' }), here = () => projOf(path);
    const pick = (n) => { cur = n; drawNav(); paint(); };

    const fresh = h('input', { class: 'inp', placeholder: 'New agent name', 'aria-label': 'new agent name', maxlength: 60, autocomplete: 'off' }), as = h('small', { class: 'muted', role: 'status' });
    fresh.addEventListener('input', () => { const n = clean(fresh.value); as.textContent = n && n !== fresh.value ? `saved as ${n}` : ''; });
    const add = async () => {
      const n = clean(fresh.value); if (!n) { fresh.focus(); as.textContent = 'letters, digits, - and _'; return; }
      if (!allAgents().includes(n)) { try { await Z.api('/api/game/agent', { name: n, specialty: '' }); } catch (e) { Z.toast(e.message, 'warn'); return; } await Z.game.refresh(); }
      fresh.value = ''; as.textContent = ''; pick(n); const t = Z.$('textarea', right); if (t) t.focus();
    };
    fresh.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); add(); } });

    function paint() {
      const name = cur, prof = (gd().agents || {})[name] || {}, def = defaultSpec(name), dr = drafts.get(name) || {};
      const keep = (k, el, v) => { el.value = dr[k] ?? v ?? ''; el.addEventListener('input', () => drafts.set(name, { ...drafts.get(name), [k]: el.value })); return el; };
      const role = keep('specialty', h('textarea', { class: 'inp', rows: 3, placeholder: 'Speciality and style, sent as the agent\'s role' }), prof.specialty || def);
      const prov = keep('provider', h('input', { class: 'inp', placeholder: 'empty = Hermes default' }), prof.provider);
      const model = keep('model', h('input', { class: 'inp', placeholder: 'e.g. claude-sonnet-4-6, kimi-k2.6' }), prof.model);
      const turns = keep('max_turns', h('input', { class: 'inp', type: 'number', min: 0, max: 60, placeholder: 'default 8' }), prof.max_turns || '');
      const comp = keep('compress', h('select', { class: 'inp' }, [['', 'auto: strong for automatic turns, light for yours'], ['false', 'never compress']].map(([v, l]) => h('option', { value: v, text: l }))), prof.compress === false ? 'false' : '');
      const save = async () => {
        const text = role.value.trim(), live = (gd().default_specialty || {})[name] === text; // the server's own text stays the server's
        try { await Z.api('/api/game/agent', { name, specialty: live ? '' : text, provider: prov.value.trim(), model: model.value.trim(), max_turns: Number(turns.value) || 0, compress: comp.value === 'false' ? false : null }); drafts.delete(name); Z.toast(`${name} saved. It applies to the next run.`, 'ok'); Z.game.refresh(); } catch (e) { Z.toast(e.message, 'warn'); }
      };
      const field = (l, el) => h('label', { class: 'dz-l' }, h('span', { text: l }), el);
      const own = h('div', { class: 'ws-own' }), work = h('div', { class: 'ws-work' });
      right.replaceChildren(
        h('div', { class: 'ws-h' }, h('h3', {}, Z.glyph('agent', Z.monogram(name), Z.hueOf('term:' + name), 28), name), own),
        field('Speciality', role),
        h('div', { class: 'ws-g' }, field('Provider', prov), field('Model', model), field('Tool turns per reply', turns), field('Prompt compression', comp)),
        h('div', { class: 'ws-save' }, h('button', { class: 'btn primary', type: 'button', text: 'Save profile', onclick: save }), h('span', { class: 'muted small', text: 'A change applies to the next run, not to one that is already going.' })),
        work,
        h('div', {}, h('button', { class: 'chip primary', type: 'button', text: `+ Assign work to ${name}${path ? ' on this project' : ''}`, onclick: () => edit({ agent: name, kind: ((gd().kinds || []).find((k) => k.agent === name) || { id: 'explore' }).id }, Z.routines.projects || [], path) })));
      follow(own, () => {
        const p = here(), stored = !!(gd().agents || {})[name];
        return [p && p.agent !== undefined ? (defaultOf(p) === name ? h('span', { class: 'ws-def small', text: `✓ default for ${p.name}` }) : h('button', { class: 'chip', type: 'button', 'data-act': 'def', title: `what you queue on ${p.name} goes to ${name}`, text: 'Make default for this project', onclick: () => makeDefault(p, name) })) : null,
          builtIn(name) ? (stored ? h('button', { class: 'chip ghost', type: 'button', 'data-act': 'reset', text: 'Reset profile', onclick: () => drop(name) }) : null) : h('button', { class: 'chip danger', type: 'button', 'data-act': 'drop', text: 'Delete agent', onclick: () => drop(name) })];
      });
      follow(work, () => { const rs = workOf(name), l = path ? [...rs.filter((r) => r.path === path), ...rs.filter((r) => r.path !== path)] : rs; return [h('h3', { text: `List of work (${rs.length})` }), ...(l.length ? l.map((r) => row(r)) : [h('p', { class: 'muted small', text: 'No work assigned yet.' })])]; });
    }
    async function makeDefault(p, name) {
      try { await Z.api('/api/game/project', { path: p.path, agent: name }); } catch (e) { Z.toast(e.message, 'warn'); return; }
      p.agent = name; await Z.game.refresh(); Z.game.changed(); Z.toast(`${name} now takes what you queue on ${p.name}.`, 'ok');
    }
    /** Delete an agent, or put a built-in one back to its default profile. */
    function drop(name) {
      const rs = workOf(name), keep = builtIn(name), ps = (Z.routines.projects || []).filter((p) => p.path && defaultOf(p) === name);
      const what = h('select', { class: 'inp', 'aria-label': 'its routines' }, h('option', { value: 'give', text: `Give ${rs.length === 1 ? 'it' : 'them'} to the usual agent for that work` }), h('option', { value: 'delete', text: `Delete ${rs.length === 1 ? 'it' : 'them'} too` }));
      const body = keep ? [h('p', { text: 'Speciality, provider, model, tool turns and compression go back to the defaults.' }), h('p', { class: 'muted small', text: rs.length ? `${name} keeps its ${plural(rs.length, 'routine')}; the next run uses the default profile.` : `${name} has no routines.` })]
        : [h('p', { text: `The profile of ${name} is removed.${ps.length ? ` ${ps.map((p) => p.name).join(', ')} ${ps.length === 1 ? 'goes' : 'go'} back to the default agent.` : ''}` }), rs.length ? h('label', { class: 'dz-l' }, h('span', { text: `What happens to its ${plural(rs.length, 'routine')}?` }), what) : h('p', { class: 'muted small', text: 'It has no routines.' })];
      Z.dispatch.modal(keep ? `Reset ${name}` : `Delete ${name}`, body, keep ? 'Reset profile' : 'Delete agent', async () => {
        try {
          if (!keep) for (const r of rs) await (what.value === 'delete' ? Z.api('/api/game/routine/remove', { id: r.id }) : Z.api('/api/game/routine/save', { id: r.id, ...spec(r), agent: kindOf(r.kind).agent }));
          if (!keep) for (const p of ps) { await Z.api('/api/game/project', { path: p.path, agent: '' }); p.agent = ''; }
          await Z.api('/api/game/agent', { name, delete: true });
        } catch (e) { Z.toast(e.message, 'warn'); await Z.game.refresh(); return false; }
        drafts.delete(name); await Z.game.refresh(); if (!keep && ps.length) Z.game.changed();
        pick(keep ? name : allAgents()[0]); Z.toast(keep ? `${name} is back to its default profile.` : `${name} deleted.`, 'ok');
        return true;
      }, { hold: true, plain: true });
    }

    drawNav = follow(names, () => allAgents(cur).map((n) => { const k = workOf(n).length; return h('button', { class: 'ws-a' + (n === cur ? ' on' : ''), type: 'button', 'data-name': n, 'aria-current': n === cur ? 'true' : null, title: k ? plural(k, 'routine') : 'no routine', onclick: () => pick(n) }, Z.glyph('agent', Z.monogram(n), Z.hueOf('term:' + n), 22), h('span', { class: 'ellip', text: n }), h('small', { class: 'muted', text: k ? String(k) : '' })); }));
    paint();
    Z.dispatch.modal('Agent workshop', [h('div', { class: 'ws' }, h('nav', { class: 'ws-l', 'aria-label': 'Agents' }, names, h('div', { class: 'ws-new' }, fresh, h('button', { class: 'chip', type: 'button', text: 'Add', onclick: add }), as)), right), syncBox()], 'Close', () => {}, { plain: true });
  }

  // ───────────── multi-machine sync ─────────────
  const peerWord = (p) => (p.trusted === false ? 'not paired' : p.online ? 'online' : 'offline');
  function syncBadge() {
    const s = gd().sync || {}; if (!s.dir) return null;
    const on = (s.peers || []).filter((p) => p.online), warn = s.warning || on.some((p) => p.trusted === false);
    return h('span', { class: 'rt-sync' + (warn ? ' warn' : on.length ? ' on' : ''), title: [s.warning, `sync folder ${s.dir}`, `this machine: ${s.host}`, ...(s.peers || []).map((p) => `${p.host}: ${peerWord(p)}, ${p.running.length} running, ${p.queue} queued`)].filter(Boolean).join('\n'), text: `⇄ ${plural(on.length + 1, 'machine')}${warn ? ' · check sync' : ''}` });
  }
  function syncBox() {
    const s = gd().sync || {}, sum = h('summary'), state = h('div', { class: 'ws-peers' });
    const dir = h('input', { class: 'inp', value: s.dir || '', placeholder: '/home/you/OneDrive/Zorganic-sync (a folder every machine can see)' });
    const host = h('input', { class: 'inp', value: s.host || '', placeholder: 'this machine\'s name' });
    const code = h('input', { class: 'inp', type: 'password', autocomplete: 'new-password', 'aria-describedby': 'sync-code-help' });
    const send = async (body, said) => { // the code goes out only when typed, and never comes back
      try { await Z.api('/api/sync', { dir: dir.value.trim(), host: host.value.trim(), ...body }); code.value = ''; await Z.game.refresh(); Z.toast(said, 'ok'); } catch (e) { Z.toast(e.message, 'warn'); }
    };
    const save = () => { const c = code.value.trim(); if (c && [...c].length < 8) { Z.toast('The pairing code needs at least 8 characters.', 'warn'); code.focus(); return; } send(c ? { code: c } : {}, 'Sync saved.'); };
    follow(sum, () => { const x = gd().sync || {}, n = (x.peers || []).filter((p) => p.online).length + 1; return [`Machines and sync — ${x.dir ? `${n} online${x.warning ? ', needs attention' : ''}` : 'off'}`]; });
    follow(state, () => {
      const x = gd().sync || {}, ps = x.peers || [];
      code.placeholder = x.paired ? 'saved: leave empty to keep it' : 'at least 8 characters';
      return [x.warning ? h('p', { class: 'ws-warn small', role: 'status', text: x.warning[0].toUpperCase() + x.warning.slice(1) + '.' }) : null,
        ps.length ? h('ul', { class: 'rt-list' }, ps.map((p) => h('li', {}, h('b', { text: p.host }), h('span', { class: p.trusted === false ? 'ws-warn' : p.online ? '' : 'muted', title: p.trusted === false ? 'its pairing code is missing or different: you see it, but nothing is shared' : null, text: p.trusted === false ? `not paired, nothing is shared${p.online ? '' : ' · offline'}` : peerWord(p) }), h('span', { class: 'grow muted small ellip', text: p.running.map((r) => `${r.agent} on ${r.path}`).join(', ') || 'idle' }), h('small', { class: 'muted', text: ago(p.at) })))) : null,
        x.paired ? h('button', { class: 'chip ghost', type: 'button', 'data-act': 'unpair', text: 'Remove the pairing code', onclick: () => send({ code: '' }, 'Pairing code removed.') }) : null];
    });
    const field = (l, el) => h('label', { class: 'dz-l' }, h('span', { text: l }), el);
    return h('details', { class: 'ws-sync', open: !!s.dir || null }, sum,
      h('p', { class: 'muted small', text: 'Point every Zorganic at the same shared folder (OneDrive, Syncthing, a network drive). A routine runs on one machine only, and a project one machine works on is skipped by the others.' }),
      h('div', { class: 'ws-g3' }, field('Shared folder', dir), field('Machine name', host), field('Pairing code', code)),
      h('p', { class: 'muted small', id: 'sync-code-help', text: 'Type the same code on every machine. Without it they only see each other; with it, routines, locks, agent profiles and deadlines are shared.' }),
      state, h('div', {}, h('button', { class: 'btn', type: 'button', text: 'Save sync', onclick: save })));
  }

  Z.routines = { panel, edit, project, workshop, agentChips, timeline, projects: [] };
})();
