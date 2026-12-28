// Game layer of the main page: XP, levels, streaks, daily quests, combos,
// achievements, celebrations, idle nudges; plus categories and deadlines.
// Every point comes from real agent activity (GET /api/game reads the
// Terminal workspace logs), nothing is granted for opening the page.
//   XP     dispatch 15 · finished turn 10 · idea 5 · order 5 · goal done 50
//   Combo  turns less than 15 min apart chain: ×1.5 at 3, ×2 at 6
//   Level  L = floor(sqrt(xp / 40)) + 1
//   Streak consecutive days with at least one finished turn
'use strict';
(() => {
  const { h } = Z;
  const XP = { dispatch: 15, turn: 10, idea: 5, order: 5, done: 50, error: 0 };
  const COMBO_GAP = 15 * 60;
  const LS = (k, v) => { try { if (v === undefined) return localStorage.getItem('zorganic.game.' + k); localStorage.setItem('zorganic.game.' + k, v); } catch (e) { /* off */ } return null; };
  const G = { d: null, s: null, last: Number(LS('last') || 0), seen: new Set(JSON.parse(LS('ach') || '[]')), timer: 0, live: 0, onPaint: () => {}, sig: '', asked: 0, got: 0, down: false };
  for (const t of ['pointerdown', 'pointerup', 'pointercancel']) document.addEventListener(t, () => { G.down = t === 'pointerdown'; }, true);

  const dayKey = (t) => { const d = new Date(t * 1000); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };
  const levelOf = (xp) => Math.floor(Math.sqrt(xp / 40)) + 1;
  const xpFor = (l) => 40 * (l - 1) * (l - 1);

  /** Pure: events → stats. */
  function stats(ev, now) {
    let xp = 0, combo = 0, best = 0, prevTurn = 0;
    const days = {}, today = dayKey(now), tday = { dispatch: 0, idea: 0, turn: 0, done: 0, projects: new Set() }, count = { dispatch: 0, turn: 0, idea: 0, done: 0, order: 0, error: 0 };
    let night = false;
    for (const e of ev) {
      let g = XP[e.k] || 0;
      if (e.k === 'turn') { combo = e.t - prevTurn < COMBO_GAP ? combo + 1 : 1; prevTurn = e.t; best = Math.max(best, combo); g *= combo >= 6 ? 2 : combo >= 3 ? 1.5 : 1; const hr = new Date(e.t * 1000).getHours(); if (hr < 5) night = true; days[dayKey(e.t)] = (days[dayKey(e.t)] || 0) + 1; }
      xp += g; count[e.k] = (count[e.k] || 0) + 1;
      if (dayKey(e.t) === today) { if (tday[e.k] !== undefined) tday[e.k]++; if (e.p) tday.projects.add(e.p); }
    }
    if (now - prevTurn >= COMBO_GAP) combo = 0;
    let streak = 0; const d = new Date(now * 1000);
    if (!days[today]) d.setDate(d.getDate() - 1); // today still counts until midnight
    while (days[dayKey(d.getTime() / 1000)]) { streak++; d.setDate(d.getDate() - 1); }
    const week = Array.from({ length: 7 }, (_, i) => { const x = new Date(now * 1000); x.setDate(x.getDate() - 6 + i); return { k: dayKey(x.getTime() / 1000), n: days[dayKey(x.getTime() / 1000)] || 0, wd: x.toLocaleDateString('en-GB', { weekday: 'narrow' }) }; });
    xp = Math.round(xp);
    return { xp, level: levelOf(xp), streak, combo, best, count, tday, week, night, activeToday: !!days[today], comboLeft: prevTurn ? Math.max(0, COMBO_GAP - (now - prevTurn)) : 0 };
  }

  const QUESTS = [
    { id: 'q-dispatch', label: 'Send your agent to a project', goal: 1, of: (s) => s.tday.dispatch, xp: 20 },
    { id: 'q-ideas', label: 'Feed 3 ideas to running agents', goal: 3, of: (s) => s.tday.idea, xp: 20 },
    { id: 'q-turns', label: 'Get 8 turns finished', goal: 8, of: (s) => s.tday.turn, xp: 30 },
    { id: 'q-multi', label: 'Move 2 different projects', goal: 2, of: (s) => s.tday.projects.size, xp: 25 },
  ];
  const ACH = [
    ['first', '🚀', 'Lift-off', 'first dispatch', (s) => s.count.dispatch >= 1],
    ['t10', '⚙️', 'Warmed up', '10 turns finished', (s) => s.count.turn >= 10],
    ['t100', '🏭', 'Factory', '100 turns finished', (s) => s.count.turn >= 100],
    ['t1000', '🌌', 'Perpetual motion', '1000 turns finished', (s) => s.count.turn >= 1000],
    ['done1', '🏁', 'Finisher', 'an agent declared a goal done', (s) => s.count.done >= 1],
    ['done10', '🏆', 'Closer', '10 goals done', (s) => s.count.done >= 10],
    ['idea25', '💡', 'Idea machine', '25 ideas sent', (s) => s.count.idea >= 25],
    ['s3', '🔥', 'On fire', '3-day streak', (s) => s.streak >= 3],
    ['s7', '📅', 'Week warrior', '7-day streak', (s) => s.streak >= 7],
    ['s30', '👑', 'Unstoppable', '30-day streak', (s) => s.streak >= 30],
    ['combo6', '⚡', 'Chain reaction', 'a 6-turn combo', (s) => s.best >= 6],
    ['crew3', '👥', 'Crew', '3 agents running at once', () => G.live >= 3],
    ['night', '🦉', 'Night shift', 'a turn finished between 0 and 5 am', (s) => s.night],
    ['lvl5', '⭐', 'Level 5', 'reach level 5', (s) => s.level >= 5],
  ];

  // ───────────── juice ─────────────
  function pop(text, cls = '') {
    const host = Z.$('.hm-clock') || document.body, r = host.getBoundingClientRect();
    const el = h('div', { class: 'gm-pop ' + cls, text });
    el.style.left = `${r.left + r.width / 2}px`; el.style.top = `${r.top + r.height / 2}px`;
    document.body.append(el); setTimeout(() => el.remove(), 1400);
  }
  function confetti(n = 40) {
    if (Z.reducedMotion && Z.reducedMotion()) return;
    const host = Z.$('.hm-clock'), r = host ? host.getBoundingClientRect() : { left: innerWidth / 2, top: innerHeight / 2, width: 0, height: 0 };
    for (let i = 0; i < n; i++) {
      const c = h('i', { class: 'gm-conf' }), a = Math.random() * Math.PI * 2, v = 90 + Math.random() * 180;
      c.style.left = `${r.left + r.width / 2}px`; c.style.top = `${r.top + r.height / 2}px`;
      c.style.setProperty('--dx', `${Math.cos(a) * v}px`); c.style.setProperty('--dy', `${Math.sin(a) * v - 60}px`);
      c.style.setProperty('--h', String(Math.floor(Math.random() * 360))); c.style.setProperty('--r', `${Math.random() * 720 - 360}deg`);
      document.body.append(c); setTimeout(() => c.remove(), 1300);
    }
  }
  function celebrate(fresh, before, after) {
    let gain = 0; const kinds = {};
    for (const e of fresh) { gain += XP[e.k] || 0; kinds[e.k] = (kinds[e.k] || 0) + 1; }
    if (gain) pop(`+${gain} XP${kinds.turn ? ` · ${kinds.turn} turn${kinds.turn > 1 ? 's' : ''} done` : ''}`);
    if (kinds.done) { confetti(70); Z.toast('🏁 An agent finished its goal. +50 XP', 'ok'); }
    if (before && after.level > before.level) { confetti(90); setTimeout(() => pop(`LEVEL ${after.level}!`, 'big'), 300); }
    if (before && after.combo >= 3 && after.combo > before.combo) setTimeout(() => pop(`COMBO ×${after.combo}`, 'combo'), 500);
    const pulse = Z.$('.ck-hand'); if (pulse && kinds.turn) { pulse.classList.remove('ping'); void pulse.getBBox(); pulse.classList.add('ping'); }
  }
  function unlocks(s) {
    const fresh = ACH.filter((a) => a[4](s) && !G.seen.has(a[0]));
    if (!fresh.length) return;
    const first = !LS('ach'); // the first load only records, never floods
    for (const a of fresh) { G.seen.add(a[0]); if (!first) { Z.toast(`${a[1]} Achievement: ${a[2]} — ${a[3]}`, 'ok', 6000); confetti(50); } }
    LS('ach', JSON.stringify([...G.seen]));
  }

  /** The facts on screen, without what only moves with the clock: same text = nothing to repaint. */
  function signature(d) {
    const ev = d.events || [], ps = Z.dispatch.projects().map((p) => [p.path, p.name, p.role, p.agents, p.deadline, p.agent]);
    const facts = JSON.stringify({ ...d, now: 0, events: [ev.length, ev.length ? ev[ev.length - 1].t : 0] }, (k, v) => (k === 'at' ? undefined : k === 'next' && typeof v === 'number' ? (v <= d.now + 60 ? 0 : v) : v));
    return Math.floor(d.now / 60) + facts + JSON.stringify(ps);
  }
  async function refresh() {
    const n = ++G.asked;
    try {
      const d = await Z.api('/api/game'), before = G.s;
      if (n < G.got) return; // a slower, older answer
      G.got = n;
      G.d = d; G.s = stats(d.events, d.now);
      const fresh = d.events.filter((e) => e.t > G.last);
      if (G.last && fresh.length) celebrate(fresh, before, G.s);
      G.last = d.events.length ? d.events[d.events.length - 1].t : G.last || d.now; LS('last', String(G.last));
      unlocks(G.s);
      const sig = signature(d); if (sig === G.sig) return;
      G.sig = G.down ? '' : sig; // pressed right now: the page may skip this paint, so offer it again
      G.onPaint(); document.dispatchEvent(new Event('z-routines'));
    } catch (e) { /* the page keeps the last numbers */ }
  }

  // ───────────── HUD ─────────────
  function hud(live) {
    G.live = live;
    const s = G.s; if (!s) return h('div', { class: 'gm-hud card' }, h('span', { class: 'muted small', text: 'Loading your progress…' }));
    const into = s.xp - xpFor(s.level), need = xpFor(s.level + 1) - xpFor(s.level);
    const mm = Math.ceil(s.comboLeft / 60);
    const nudge = !live ? h('div', { class: 'gm-nudge' }, Z.dispatch.smiley(26), h('span', {}, s.activeToday ? 'Your agents are idle. Drag your smiley onto a project to keep the chain going.' : s.streak ? `Your ${s.streak}-day streak ends at midnight. One finished turn keeps it.` : 'Nothing is running. Drag your smiley onto a project to start a streak.'))
      : s.combo >= 1 && s.comboLeft ? h('div', { class: 'gm-nudge on' }, h('b', { text: `Combo ×${s.combo}` }), h('span', { text: ` next turn within ${mm} min keeps it — feed an idea.` })) : null;
    return h('div', { class: 'gm-hud card', 'data-c': 'Home/Game' },
      h('div', { class: 'gm-row' },
        h('div', { class: 'gm-lvl', title: `${s.xp} XP in total` }, h('span', { class: 'gm-lv', text: String(s.level) }), h('span', { class: 'small muted', text: 'level' })),
        h('div', { class: 'gm-xp grow' }, h('div', { class: 'gm-xpt small' }, h('b', { text: `${s.xp} XP` }), h('span', { class: 'muted', text: ` · ${need - into} to level ${s.level + 1}` })),
          h('div', { class: 'gm-bar', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': need, 'aria-valuenow': into, 'aria-label': 'XP to next level' }, h('i', { style: `transform:scaleX(${Math.min(1, into / need)})` }))),
        h('div', { class: 'gm-streak' + (s.activeToday ? ' lit' : ''), title: s.activeToday ? 'today counts' : 'no finished turn yet today' }, h('span', { class: 'gm-fire', text: '🔥' }), h('b', { text: String(s.streak) }), h('span', { class: 'small muted', text: 'day streak' })),
        h('div', { class: 'gm-week', 'aria-label': 'turns per day, last 7 days' }, s.week.map((w) => h('span', { class: 'gm-d' + (w.n ? ' on' : ''), title: `${w.k}: ${w.n} turns` }, h('i', { style: `--n:${Math.min(1, w.n / 10)}` }), h('small', { text: w.wd }))))),
      nudge,
      h('div', { class: 'gm-quests' }, h('div', { class: 'gm-qh small muted' }, h('b', { text: 'Daily quests' }), ` · reset at midnight`),
        QUESTS.map((q) => { const v = Math.min(q.goal, q.of(s)), ok = v >= q.goal; return h('div', { class: 'gm-q' + (ok ? ' ok' : '') }, h('span', { class: 'gm-qm', text: ok ? '✓' : '' }), h('span', { class: 'grow', text: q.label }), h('span', { class: 'mono small', text: `${v}/${q.goal}` }), h('span', { class: 'gm-qx small', text: `+${q.xp}` })); })),
      h('div', { class: 'gm-ach', 'aria-label': 'achievements' }, ACH.map((a) => h('span', { class: 'gm-a' + (G.seen.has(a[0]) ? ' got' : ''), title: `${a[2]} — ${a[3]}${G.seen.has(a[0]) ? ' ✓' : ''}`, text: a[1] }))));
  }

  // ───────────── categories & deadlines ─────────────
  const cats = () => (G.d && G.d.categories) || [{ id: 'other', label: 'Other', hue: 0 }];
  const catOf = (id) => cats().find((c) => c.id === id) || cats()[cats().length - 1];
  function daysLeft(d) { if (!d) return null; const t = new Date(d + 'T23:59:59'); return Math.ceil((t - Date.now()) / 86400000); }
  function deadlineChip(p) {
    const n = daysLeft(p.deadline); if (n == null) return null;
    const cls = n < 0 ? 'over' : n <= 3 ? 'hot' : n <= 14 ? 'soon' : '';
    return h('span', { class: 'gm-dl ' + cls, title: 'deadline ' + p.deadline, text: n < 0 ? `${-n} d late` : n === 0 ? 'due today' : `${n} d left` });
  }
  function catChip(p) { const c = catOf(p.category); return h('span', { class: 'gm-cat', style: `--ch:${c.hue}`, text: c.label }); }
  function edit(p) {
    const cat = h('select', { class: 'inp', 'aria-label': 'category' }, cats().map((c) => h('option', { value: c.id, text: c.label, selected: c.id === p.category || null })));
    const dl = h('input', { class: 'inp', type: 'date', value: p.deadline || '', 'aria-label': 'deadline' });
    const pr = h('select', { class: 'inp', 'aria-label': 'priority' }, ['none', 'low', 'medium', 'high'].map((l, i) => h('option', { value: i, text: l, selected: i === Number(p.priority || 0) || null })));
    Z.dispatch.modal(`Plan ${p.name}`, [h('label', { class: 'dz-l' }, h('span', { text: 'Category' }), cat), h('label', { class: 'dz-l' }, h('span', { text: 'Deadline' }), dl), h('label', { class: 'dz-l' }, h('span', { text: 'Priority' }), pr)], 'Save', async () => {
      try { await Z.api('/api/game/project', { path: p.path, category: cat.value, deadline: dl.value, priority: Number(pr.value) }); Z.toast('Saved.', 'ok'); G.onChange(); } catch (e) { Z.toast(e.message, 'warn'); }
    });
  }
  /** Deadlines, soonest first. */
  function deadlines(ps) {
    const list = ps.filter((p) => p.deadline).sort((a, b) => a.deadline.localeCompare(b.deadline));
    if (!list.length) return null;
    return h('div', { class: 'gm-dls card' }, h('div', { class: 'gm-qh small muted' }, h('b', { text: 'Deadlines' })), list.map((p) => h('div', { class: 'gm-dlr' }, catChip(p), h('span', { class: 'grow ellip', text: p.name }), h('span', { class: 'mono small muted', text: p.deadline }), deadlineChip(p))));
  }

  Z.game = { data: () => G.d, hud, deadlineChip, catChip, edit, deadlines, cats, catOf, stats, onPaint: (f) => { G.onPaint = f; G.sig = ''; }, onChange: (f) => { G.onChange = f; }, changed: () => G.onChange(), start() { clearInterval(G.timer); G.sig = ''; refresh(); G.timer = setInterval(() => { if (!document.hidden) refresh(); }, 5000); }, stop() { clearInterval(G.timer); }, refresh };
  G.onChange = () => {};
})();
