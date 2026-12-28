// Main page (the Z button): who works now, on what, and how far each plan is.
//   Clock   one full turn = 1 hour (or 12). Each running agent has a ring: its
//           arc starts where the agent started and ends at the hand (now).
//           Subagents ride thinner rings right outside their agent. The centre
//           counts the projects; every dot around it is one project.
//   Plans   top to bottom: goals, task lists of running agents, calendar
//           blocks, checklist files, each with its estimated percentage.
// Data: GET /api/home (src/serve/home.rs, src/live.rs). Words: docs/HOME.md.
'use strict';
(() => {
  const { h } = Z;
  const POLL_MS = 2500, C = 320, R = { num: 246, rim: 276, out: 236, in: 150, trail: 147, dots: 132, core: 108 };
  const DIALS = { '1h': 3600, '12h': 43200 };
  const LS = (k, v) => { try { if (v === undefined) return localStorage.getItem('zorganic.home.' + k); localStorage.setItem('zorganic.home.' + k, v); } catch (e) { /* storage disabled */ } return null; };
  const H = { mine: LS('mine') !== '0', thumbs: new Map(), d: null, dial: DIALS[LS('dial')] ? LS('dial') : '1h', skew: 0, ui: null, timer: 0, tick: 0, moves: [], hand: null, fresh: true, calm: false, spin: false, sig: {}, open: new Set(), files: LS('files') === '1', busy: false, err: '' };

  // ───────────── helpers ─────────────
  const now = () => Date.now() / 1000 + H.skew;
  const hm = (t) => new Date(t * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  const hmDay = (t) => new Date(t * 1000).toLocaleString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
  const span = (s) => { s = Math.max(0, Math.round(s)); const m = Math.floor(s / 60); return m < 1 ? `${s} s` : m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')}`; };
  const pct = (p) => Math.round(p * 100) + '%';
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
  const hue = (a) => Z.hueOf(a.agent || a.id);
  const ink = (hu) => `hsl(${hu} 70% var(--agl, 66%))`; // agent colour, darker on the light scheme
  const color = (a) => ink(hue(a));
  const model = (m) => String(m || '').replace(/^claude-/, '').replace(/\[.*\]$/, '');
  /** Angle of a moment on the dial; 0 = top, clockwise, radians. */
  const angle = (t) => { const d = new Date(t * 1000), s = d.getHours() * 3600 + d.getMinutes() * 60 + d.getSeconds() + d.getMilliseconds() / 1000; return (s % DIALS[H.dial]) / DIALS[H.dial] * 2 * Math.PI; };
  const at = (r, a) => [C + r * Math.sin(a), C - r * Math.cos(a)];
  const xy = (p) => p.map((v) => v.toFixed(2)).join(' ');
  function arc(r, from, to) {
    const len = to - from, dial = DIALS[H.dial];
    if (len >= dial) return `M${xy(at(r, 0))} A${r} ${r} 0 1 1 ${xy(at(r, Math.PI))} A${r} ${r} 0 1 1 ${xy(at(r, 0))}`;
    // Both ends from the wall clock, so the arc meets the hand after a time change too.
    const a0 = angle(from), a1 = a0 + Math.max(0.004, (angle(to) - a0 + 2 * Math.PI) % (2 * Math.PI));
    return `M${xy(at(r, a0))} A${r} ${r} 0 ${a1 - a0 > Math.PI ? 1 : 0} 1 ${xy(at(r, a1))}`;
  }
  const deg360 = (d) => ((d % 360) + 360) % 360;
  /** A tooltip written when the pointer arrives, so its times are right and nothing is rewritten meanwhile. */
  function tip(el, text) {
    const svg = el.namespaceURI.endsWith('svg'), t = svg ? h('svg:title') : null; if (t) el.prepend(t);
    el.addEventListener('pointerenter', () => { const s = text(); if (t) t.textContent = s; else el.title = s; });
    return el;
  }
  function openProject(path) { if (!path) return; Z.go('fleet'); Z.fleet.select(path); }

  // ───────────── clock ─────────────
  /** Ring radius and thickness of every agent, from the inside out. */
  function rings(agents) {
    const units = agents.reduce((n, a) => n + (a.parent ? 0.62 : 1), 0), pitch = Math.min(34, (R.out - R.in) / Math.max(1, units));
    let r = R.in; // few agents sit close to the projects they turn around
    return agents.map((a) => { const w = pitch * (a.parent ? 0.62 : 1); r += w; return { a, r: r - w / 2, w }; });
  }
  /** Rotating bezel: drag to turn (inertia + 2.5° detents), click to set, double-click to clear.
      The ▼ marks a check-in: one moment, stored as such; its angle follows from the dial in use. */
  function bezel() {
    const S = 'svg:', rIn = R.rim + 4, rOut = R.rim + 22, rot = h(S + 'g');
    const g = h(S + 'g', { class: 'ck-bz', role: 'slider', tabindex: 0, 'aria-label': 'check-in time: arrow keys move it, Delete clears it', 'aria-valuemin': 0, 'aria-valuemax': 359 },
      h(S + 'circle', { cx: C, cy: C, r: (rIn + rOut) / 2, class: 'ck-bz-ring', 'stroke-width': rOut - rIn }),
      h(S + 'circle', { cx: C, cy: C, r: rOut - 0.6, class: 'ck-bz-edge' }), h(S + 'circle', { cx: C, cy: C, r: rIn + 0.6, class: 'ck-bz-edge in' }), rot);
    for (let i = 0; i < 120; i++) { const a = i / 120 * 2 * Math.PI, big = i % 10 === 0; if (i) rot.append(h(S + 'path', { class: 'ck-bz-k' + (big ? ' big' : ''), d: `M${xy(at(rIn + (big ? 4 : 9), a))} L${xy(at(rOut - 3, a))}` })); }
    const [tx, ty] = at(rIn + 9, 0);
    rot.append(h(S + 'path', { class: 'ck-bz-tri', d: `M${tx - 7.5} ${ty - 6} L${tx + 7.5} ${ty - 6} L${tx} ${ty + 7}Z` }));
    const label = h(S + 'text', { class: 'ck-bz-l', x: C, y: C + 62, 'text-anchor': 'middle' });
    const stored = () => Number(LS('checkin') || 0), angleOf = (t) => (t ? angle(t) * 180 / Math.PI : 0);
    let deg = angleOf(stored()), set = stored() > 0, vel = 0, drag = null, raf = 0;
    /** The next moment the ▼ stands for. */
    const markT = () => { const t = now(); return t + deg360(deg - angleOf(t)) / 360 * DIALS[H.dial]; };
    const show = () => {
      const free = !drag && !raf; if (free) { set = stored() > 0; deg = angleOf(stored()); }
      const t = free ? stored() : markT();
      rot.setAttribute('transform', `rotate(${deg.toFixed(2)} ${C} ${C})`); g.classList.toggle('set', set || !free);
      const text = set || !free ? `check-in ${hm(t)} · in ${span(t - now())}` : 'turn the bezel to set a check-in';
      if (label.textContent !== text) label.textContent = text;
      const val = set || !free ? `check-in at ${hm(t)}` : 'no check-in set';
      if (g.getAttribute('aria-valuetext') !== val) { g.setAttribute('aria-valuetext', val); g.setAttribute('aria-valuenow', Math.round(deg360(deg)) % 360); }
    };
    const save = () => { LS('checkin', String(markT())); set = true; };
    const clear = () => { cancelAnimationFrame(raf); raf = 0; H.spin = false; LS('checkin', ''); show(); };
    const land = () => { deg = Math.round(deg / 2.5) * 2.5; raf = 0; H.spin = false; if (g.ownerSVGElement) g.ownerSVGElement.classList.remove('turning'); save(); show(); };
    const settle = () => { // inertia, then snap to the nearest detent with a small spring
      vel *= 0.88; deg += vel;
      if (Math.abs(vel) < 0.05) { const to = Math.round(deg / 2.5) * 2.5; deg += (to - deg) * 0.35; if (Math.abs(to - deg) < 0.02) { land(); return; } }
      raf = requestAnimationFrame(settle); show();
    };
    const ang = (e) => { const r = g.ownerSVGElement.getBoundingClientRect(); return Math.atan2(e.clientX - (r.left + r.width / 2), -(e.clientY - (r.top + r.height / 2))) * 180 / Math.PI; };
    g.addEventListener('pointerdown', (e) => { if (e.button !== 0) return; e.preventDefault(); g.focus({ preventScroll: true }); cancelAnimationFrame(raf); raf = 0; vel = 0; H.spin = false; g.setPointerCapture(e.pointerId); drag = { last: ang(e), t: performance.now(), x: e.clientX, y: e.clientY, far: false }; });
    g.addEventListener('pointermove', (e) => {
      if (!drag) return;
      if (!drag.far) { if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 4) return; drag.far = true; g.classList.add('grab'); g.ownerSVGElement.classList.add('turning'); }
      const a = ang(e), n = performance.now(); let da = a - drag.last; if (da > 180) da -= 360; if (da < -180) da += 360;
      vel = Math.max(-4, Math.min(4, da * 16.7 / Math.max(8, n - drag.t))); drag.t = n; drag.last = a; deg += da; show();
    });
    const end = (e) => {
      if (!drag) return; const d = drag, n = performance.now(); drag = null; g.classList.remove('grab');
      if (!d.far) { // a click: set the mark here; the second click of a double-click clears it
        if (e.type !== 'pointerup') return;
        const p = H.bzClick; H.bzClick = { t: n, x: e.clientX, y: e.clientY };
        if (p && n - p.t < 400 && Math.hypot(p.x - e.clientX, p.y - e.clientY) < 8) { H.bzClick = null; clear(); return; }
        deg = ang(e); land(); return;
      }
      if (n - d.t > 60) vel = 0;
      if (H.calm) { land(); return; }
      H.spin = true; raf = requestAnimationFrame(settle);
    };
    g.addEventListener('pointerup', end); g.addEventListener('pointercancel', end);
    g.addEventListener('keydown', (e) => {
      if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); clear(); return; }
      const k = { ArrowRight: 2.5, ArrowUp: 2.5, ArrowLeft: -2.5, ArrowDown: -2.5, PageUp: 15, PageDown: -15 }[e.key];
      if (k) { e.preventDefault(); if (!set) deg = angleOf(now()); deg += k; land(); }
    });
    H.moves.push(() => { if (!drag && !raf) show(); });
    tip(g, () => (set ? `check-in at ${hm(stored())}\ndouble-click: clear` : 'turn or click: set a check-in time'));
    show(); H.bezelLabel = label;
    return g;
  }
  // The check-in rings in every view, once.
  setInterval(() => { const t = Number(LS('checkin') || 0); if (t && now() >= t) { LS('checkin', ''); Z.toast(`⏰ Check-in time (${hm(t)}): look at what your agents did and feed them ideas.`, 'live', 8000); } }, 1000);

  /** Past turns: 3 lanes, the first free one wins; failures are drawn last, so they stay on top. */
  function trailLanes(list, min) {
    const free = [0, 0, 0];
    return list.slice().sort((a, b) => a.start - b.start).map((t) => {
      let lane = free.findIndex((end) => end <= t.start); if (lane < 0) lane = free.indexOf(Math.min(...free));
      free[lane] = t.status === 'running' ? Infinity : Math.max(t.end, t.start + min); return { t, lane };
    }).sort((a, b) => (a.t.status === 'failed') - (b.t.status === 'failed'));
  }
  function clock() {
    const d = H.d, dial = H.dial, dialS = DIALS[dial], S = 'svg:', kids = [];
    H.moves = [];
    const stop = (offset, cls) => h(S + 'stop', { offset, class: cls });
    kids.push(h(S + 'defs', {},
      h(S + 'radialGradient', { id: 'ckFace', cx: '50%', cy: '42%', r: '62%' }, stop('0%', 'ck-g0'), stop('100%', 'ck-g1')),
      h(S + 'radialGradient', { id: 'ckCore', cx: '42%', cy: '24%', r: '82%' }, stop('0%', 'ck-c0'), stop('55%', 'ck-c1'), stop('100%', 'ck-c2')),
      h(S + 'radialGradient', { id: 'ckFlow', cx: '30%', cy: '30%', r: '65%' }, stop('0%', 'ck-f0'), stop('55%', 'ck-f1'), stop('100%', 'ck-f2')),
      h(S + 'radialGradient', { id: 'ckGloss', cx: '50%', cy: '30%', r: '60%' }, stop('0%', 'ck-s0'), stop('100%', 'ck-s1')),
      h(S + 'linearGradient', { id: 'ckMetal', gradientUnits: 'userSpaceOnUse', x1: C - 210, y1: C - 210, x2: C + 210, y2: C + 210 }, stop('0%', 'ck-m0'), stop('30%', 'ck-m1'), stop('52%', 'ck-m2'), stop('72%', 'ck-m1'), stop('100%', 'ck-m3')),
      h(S + 'linearGradient', { id: 'ckRim', gradientUnits: 'userSpaceOnUse', x1: C - 76, y1: C - 76, x2: C + 76, y2: C + 76 }, stop('0%', 'ck-r0'), stop('50%', 'ck-r1'), stop('100%', 'ck-r2')),
      h(S + 'clipPath', { id: 'ckClip' }, h(S + 'circle', { cx: C, cy: C, r: R.core })),
      // inner shadow of the core: blur the inverted disc, keep it inside
      h(S + 'filter', { id: 'ckInner', x: '-20%', y: '-20%', width: '140%', height: '140%' },
        h(S + 'feOffset', { dx: 0, dy: 4 }), h(S + 'feGaussianBlur', { stdDeviation: 6, result: 'b' }),
        h(S + 'feComposite', { operator: 'out', in: 'SourceGraphic', in2: 'b', result: 'i' }), h(S + 'feFlood', { class: 'ck-e-in' }),
        h(S + 'feComposite', { operator: 'in', in2: 'i' }), h(S + 'feComposite', { operator: 'in', in2: 'SourceGraphic' })),
      h(S + 'filter', { id: 'ckOuter', x: '-30%', y: '-30%', width: '160%', height: '160%' }, h(S + 'feDropShadow', { dx: 0, dy: 8, stdDeviation: 12, class: 'ck-e-out' })),
      // engraved text: dark cut above, light lip below
      h(S + 'filter', { id: 'ckEngrave' }, h(S + 'feOffset', { in: 'SourceAlpha', dx: 0, dy: -1.2, result: 'up' }), h(S + 'feFlood', { class: 'ck-e-dark' }), h(S + 'feComposite', { operator: 'in', in2: 'up', result: 'dark' }),
        h(S + 'feOffset', { in: 'SourceAlpha', dx: 0, dy: 1.2, result: 'dn' }), h(S + 'feFlood', { class: 'ck-e-lip' }), h(S + 'feComposite', { operator: 'in', in2: 'dn', result: 'lite' }),
        h(S + 'feMerge', {}, h(S + 'feMergeNode', { in: 'lite' }), h(S + 'feMergeNode', { in: 'dark' }), h(S + 'feMergeNode', { in: 'SourceGraphic' })))));
    // the bezel: knurled ring you can turn like a dive watch; its ▼ marks a check-in time
    kids.push(bezel());
    kids.push(h(S + 'circle', { cx: C, cy: C, r: R.rim, class: 'ck-face' }), h(S + 'circle', { cx: C, cy: C, r: R.rim - 1.5, class: 'ck-rehaut' }),
      h(S + 'circle', { cx: C, cy: C, r: R.dots, class: 'ck-track' }));
    const nt = dial === '1h' ? 60 : 48, step = dial === '1h' ? 5 : 4;
    for (let i = 0; i < nt; i++) { const a = i / nt * 2 * Math.PI, big = i % step === 0; kids.push(h(S + 'path', { d: `M${xy(at(R.rim - 4, a))} L${xy(at(R.rim - (big ? 13 : 8), a))}`, class: 'ck-tick' + (big ? ' big' : '') })); }
    // the elapsed part of the current turn, as a soft wedge behind everything
    const wedge = h(S + 'path', { class: 'ck-wedge' }); kids.push(wedge);
    H.moves.push((t) => { const a1 = angle(t); if (a1 < 0.01) { wedge.setAttribute('d', ''); return; } const [x0, y0] = at(R.rim - 16, 0), [x1, y1] = at(R.rim - 16, a1); wedge.setAttribute('d', `M${C} ${C} L${x0} ${y0} A${R.rim - 16} ${R.rim - 16} 0 ${a1 > Math.PI ? 1 : 0} 1 ${x1} ${y1}Z`); });
    for (let i = 1; i <= 12; i++) { const [x, y] = at(R.num, i / 12 * 2 * Math.PI); kids.push(h(S + 'text', { x, y: y + 5, class: 'ck-num' + (i % 3 === 0 ? ' q' : ''), 'text-anchor': 'middle', text: dial === '1h' ? (i === 12 ? '00' : String(i * 5)) : String(i) })); }

    // trails: every agent turn inside this dial, on a thin band just outside the project nodes.
    // Each one leaves by itself when it gets too old: no rebuild needed.
    kids.push(h(S + 'circle', { cx: C, cy: C, r: R.trail, class: 'ck-trail-track' }));
    const minS = dialS / 450, trails = trailLanes((d.trails || []).filter((t) => t.status === 'running' || t.end > now() - dialS), minS).map(({ t, lane }) => {
      const el = tip(h(S + 'path', { class: 'ck-trail s-' + t.status, style: `--ag:${ink(Z.hueOf('term:' + t.agent))}` }), () => { const end = t.status === 'running' ? now() : t.end; return `${t.agent} · ${t.title}\n${hm(t.start)}–${t.status === 'running' ? 'now' : hm(t.end)} (${span(end - t.start)}) · ${TURN[t.status] ? TURN[t.status][1] : t.status}\n${t.reply || ''}`; });
      kids.push(el); return { t, el, r: R.trail + (lane - 1) * 3.6, on: null, min: -1 };
    });
    H.moves.push((n) => {
      const m = Math.floor(n / 60);
      for (const x of trails) {
        const run = x.t.status === 'running', end = run ? n : x.t.end, on = end > n - dialS;
        if (on !== x.on) { x.on = on; x.el.style.display = on ? '' : 'none'; }
        if (!on || (x.min >= 0 && !run && (x.min === m || x.t.start > n - dialS))) continue;
        x.min = m; const from = Math.max(x.t.start, n - dialS + 1); x.el.setAttribute('d', arc(x.r, from, Math.max(end, from + minS)));
      }
    });
    // what comes next: calendar blocks (filled) and routine runs (hollow) as diamonds on the rim, shown while they are ahead
    const soon = d.plans.filter((x) => x.status === 'next').map((p) => p.tasks.find((x) => x.status === 'todo')).filter((t) => t && t.start).map((t) => ({ t: t.start, r: R.rim - 1, s: 7, cls: 'ck-next', style: `--ag:${ink(Z.hueOf(t.who))}`, text: () => `${hm(t.start)} ${Z.nameOf(t.who)}: ${t.title}` }))
      .concat((d.upcoming || []).filter((u) => u.t > now() + DUE_S).map((u) => ({ t: u.t, r: R.rim - 8, s: 6, cls: 'ck-routine', text: () => `${hm(u.t)} ↻ ${kindLabel(u.kind)} · ${u.name} (${u.agent})` })))
      .map((x) => { const [px, py] = at(x.r, angle(x.t)), el = tip(h(S + 'path', { d: `M${px} ${py - x.s} l${x.s} ${x.s} l${-x.s} ${x.s} l${-x.s} ${-x.s}z`, class: x.cls, style: x.style || null }), x.text); kids.push(el); return { t: x.t, el, on: null }; });
    H.moves.push((n) => { for (const x of soon) { const on = x.t > n && x.t < n + dialS * 0.98; if (on !== x.on) { x.on = on; x.el.style.display = on ? '' : 'none'; } } });
    // routines that are due and wait for a free agent ride with the hand
    const due = (d.upcoming || []).filter((u) => u.t <= now() + DUE_S);
    if (due.length) { const el = tip(h(S + 'path', { d: `M${C} ${C - R.rim + 2} l6 6 l-6 6 l-6 -6z`, class: 'ck-routine due' }), () => `${plural(due.length, 'routine')} due:\n${due.map((u) => `↻ ${kindLabel(u.kind)} · ${u.name} (${u.agent})`).join('\n')}`); kids.push(el); H.moves.push((t) => el.setAttribute('transform', `rotate(${(angle(t) * 180 / Math.PI).toFixed(2)} ${C} ${C})`)); }

    const orbit = rings(d.agents);
    for (const { r } of orbit) kids.push(h(S + 'circle', { cx: C, cy: C, r, class: 'ck-ring' }));
    // the hands, under the agents that ride them: curved leaves whose tips stay on the true angle
    const hand = h(S + 'g', { class: 'ck-hand' }, h(S + 'path', { class: 'ck-hand-b', d: `M${C - 4} ${C - 102} C${C + 9} ${C - 140} ${C + 15} ${C - 190} ${C} ${C - 260} C${C + 5} ${C - 190} ${C - 3} ${C - 140} ${C - 10} ${C - 102}Z` }));
    kids.push(hand);
    H.moves.push((t) => hand.setAttribute('transform', `rotate(${(angle(t) * 180 / Math.PI).toFixed(3)} ${C} ${C})`));
    const sl = R.rim - 34, sec = h(S + 'g', { class: 'ck-sec' },
      h(S + 'path', { class: 'ck-sec-n', d: `M${C - 1.8} ${C - 100} C${C + 6} ${C - 165} ${C + 5} ${C - 225} ${C} ${C - 272} C${C + 9} ${C - 225} ${C + 10} ${C - 165} ${C + 1.8} ${C - 100}Z` }),
      h(S + 'circle', { class: 'ck-sec-l', cx: C + 4, cy: C - sl, r: 5.5 }), h(S + 'circle', { class: 'ck-sec-lc', cx: C + 4, cy: C - sl, r: 2.2 }));
    kids.push(sec);
    H.hand = (t) => sec.setAttribute('transform', `rotate(${((t % 60) * 6).toFixed(3)} ${C} ${C})`); // the only thing drawn every frame

    for (const { a, r, w } of orbit) {
      const thick = Math.max(2, w * (a.parent ? 0.34 : 0.42)), g = h(S + 'g', { class: 'ck-ag' + (a.parent ? ' sub' : '') + (a.ws ? ' live' : ''), 'data-agent': a.id, style: `--ag:${color(a)}` });
      const path = h(S + 'path', { class: 'ck-arc', 'stroke-width': thick }), plan = a.until > now() ? h(S + 'path', { class: 'ck-until', 'stroke-width': Math.max(1.5, thick / 3) }) : null;
      const size = Math.max(9, Math.min(30, w * 0.96)), badge = Z.glyph('agent', size >= 16 ? Z.monogram(a.name) : '', hue(a), size);
      g.append(plan, path, badge);
      kids.push(tip(g, () => `${a.name}: ${a.what}\n${a.project_name || 'no project'}${doneOf(a) ? '\n' + doneOf(a) : ''}\nsince ${hm(a.started)}, ${span(now() - a.started)}`));
      H.moves.push((t) => {
        path.setAttribute('d', arc(r, a.started, t));
        if (plan) plan.setAttribute('d', a.until > t ? arc(r, t, Math.min(a.until, t + dialS - 1)) : '');
        const [x, y] = at(r, angle(t)); badge.setAttribute('x', x - size / 2); badge.setAttribute('y', y - size / 2);
      });
    }

    // the projects: one node each. Green = workable (mine), hollow = not mine,
    // amber with a number = in the queue, cyan = an agent works on it now.
    const q = queueItems(), qi = new Map(); q.forEach((x, i) => { if (!qi.has(x.path)) qi.set(x.path, i + 1); });
    const ps = [...d.projects].filter((p) => !H.mine || p.role === 'active' || p.agents || qi.has(p.path)).sort((a, b) => b.agents - a.agents || (qi.get(a.path) || 99) - (qi.get(b.path) || 99) || (b.role === 'active') - (a.role === 'active') || b.goals - a.goals || b.here - a.here);
    const live = ps.filter((p) => p.agents).length;
    ps.forEach((p, i) => {
      const [x, y] = at(R.dots, i / Math.max(1, ps.length) * 2 * Math.PI), on = p.agents > 0, n = qi.get(p.path), mine = p.role === 'active', off = syncInfo(p).k === 'off';
      const go = () => openProject(p.key), r = on ? 8 : n ? 7.5 : mine ? 5.5 : 4, st = on ? 'on' : n ? 'queued' : mine ? 'mine' : 'ext';
      const state = () => `${p.name}${on ? `, ${plural(p.agents, 'agent')} working` : ''}${n ? `, #${n} in the queue` : ''}${mine ? (on || n ? '' : ', workable') : ', locked: agents may not work here'}${p.here ? '' : ', only on GitHub'}, ${syncInfo(p).t}`;
      const node = h(S + 'g', { class: 'ck-node', 'data-project': p.key, 'data-drop-path': p.path || null, 'data-drop-name': p.path ? p.name : null, 'data-locked': mine ? null : '1', role: 'button', tabindex: 0, 'aria-label': state(), onclick: go, onpointerdown: (e) => { if (mine && p.path) dragProject(e, p, node, true); }, onkeydown: (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(); } } },
        h(S + 'circle', { cx: x, cy: y, r: Math.min(14, Math.PI * R.dots / Math.max(1, ps.length)), class: 'ck-hit' }),
        off ? h(S + 'circle', { cx: x, cy: y, r: r + 3.5, class: 'ck-unsync' }) : null,
        off && !on ? null : h(S + 'circle', { cx: x, cy: y, r: r + 4, class: 'ck-halo ' + st }),
        h(S + 'circle', { cx: x, cy: y, r, class: `ck-dot ${st}${p.here ? '' : ' cloud'}` }),
        st === 'ext' ? null : h(S + 'circle', { cx: x - 1.6, cy: y - 1.8, r: 1.6, class: 'ck-shine' }),
        n ? h(S + 'text', { x, y: y + 3.5, class: 'ck-qn', 'text-anchor': 'middle', text: String(n) }) : null);
      kids.push(tip(node, () => { const plan = planOf(p); return `${state()}${p.autopush ? '\n⇅ auto-sync on' : ''}\n${plan.icon} ${plan.text} · last worked ${on ? 'now' : ago(p.worked)}`; }));
    });
    // centre, above everything: a domed core with engraved time and a slow flowing shade.
    // More agents = brighter and a little quicker, but never fast (12.7 s at 1, 7.5 s at 13).
    const na = d.agents.length, k = 1 - Math.exp(-na / 5);
    kids.push(h(S + 'g', { class: 'ck-core' },
      h(S + 'circle', { cx: C, cy: C, r: R.core, class: 'ck-in', filter: 'url(#ckOuter)' }),
      h(S + 'g', { class: 'ck-flow', opacity: (0.45 + 0.55 * k).toFixed(2) }, h(S + 'circle', { cx: C, cy: C, r: R.core - 4, fill: 'url(#ckFlow)' })),
      h(S + 'g', { 'clip-path': 'url(#ckClip)' }, h(S + 'circle', { cx: C, cy: C, r: R.core - 2, class: 'ck-pulse' })),
      h(S + 'circle', { cx: C, cy: C, r: R.core, class: 'ck-inner', filter: 'url(#ckInner)' }),
      h(S + 'ellipse', { cx: C, cy: C - 58, rx: 70, ry: 40, class: 'ck-gloss' }),
      h(S + 'circle', { cx: C, cy: C, r: R.core - 1, class: 'ck-lip' })));
    const tm = h(S + 'text', { x: C, y: C - 4, class: 'ck-time', 'text-anchor': 'middle', filter: 'url(#ckEngrave)' }), sc = h(S + 'text', { x: C, y: C - 4, class: 'ck-time-s', 'text-anchor': 'start' });
    H.measure = true;
    H.moves.push((t) => {
      const s = hm(t); if (tm.textContent !== s) { tm.textContent = s; H.measure = true; }
      if (H.measure) { H.measure = false; sc.setAttribute('x', C + tm.getComputedTextLength() / 2 + 3); }
      sc.textContent = String(new Date(t * 1000).getSeconds()).padStart(2, '0');
    });
    kids.push(tm, sc,
      h(S + 'text', { x: C, y: C + 20, class: 'ck-word', 'text-anchor': 'middle', text: live ? `${plural(live, 'project')} running` : na ? `${plural(na, 'agent')} running` : 'nothing running' }),
      H.bezelLabel,
      h(S + 'text', { x: C, y: C + 40, class: 'ck-live' + (q.length ? ' on' : ''), 'text-anchor': 'middle', text: q.length ? `next: ${q[0].name || q[0].path.split('/').pop()}${q.length > 1 ? ` +${q.length - 1}` : ''}` : 'drop a project here' }),
      h(S + 'circle', { cx: C, cy: C, r: R.rim, class: 'ck-dropzone' }));
    const mains = d.agents.filter((a) => !a.parent).length, subs = na - mains;
    // --t0 ties the slow shade to the wall clock, so a rebuild never restarts it
    return h(S + 'svg', { class: 'ck', viewBox: '0 0 640 640', role: 'group', style: `--pulse:${(14 - 7 * k).toFixed(2)}s;--glow:${(0.12 + 0.5 * k).toFixed(2)};--t0:-${(Date.now() / 1000 % 1e5).toFixed(1)}s`, 'aria-label': `Clock: ${plural(mains, 'agent')} and ${plural(subs, 'subagent')} running, ${plural(ps.length, 'project')}` }, kids);
  }
  /** Every frame: the seconds hand. Once a second: everything else. With reduced motion: all of it once a second. */
  function move() {
    const t = now(), s = Math.floor(t);
    if (H.hand && !H.calm) H.hand(t);
    if (s === H.lastSec && !H.fresh) return;
    H.fresh = false; H.lastSec = s; H.calm = Z.reducedMotion();
    if (H.hand) H.hand(H.calm ? s : t);
    for (const f of H.moves) f(t);
    for (const el of Z.$$('.hm [data-since]')) { const x = span(t - Number(el.dataset.since)); if (el.textContent !== x) el.textContent = x; }
    if (s % 10 === 0) for (const el of Z.$$('.hm [data-when]')) { const x = when(Number(el.dataset.when)); if (el.textContent !== x) el.textContent = x; }
  }
  /** Point at the same agent on the clock and in the list. */
  function light(id) { for (const el of Z.$$('.hm [data-agent]')) el.classList.toggle('lit', el.dataset.agent === id); const u = H.ui; if (u) u.clock.classList.toggle('dim', !!id); }

  // ───────────── who is running ─────────────
  function agentRow(a, last) {
    const where = a.project_name ? (a.guessed ? '≈ ' : '') + a.project_name : 'no project';
    return h('li', { class: 'ar' + (a.parent ? ' sub' + (last ? ' last' : '') : ''), 'data-agent': a.id, style: `--ag:${color(a)}`, onpointerenter: () => light(a.id), onpointerleave: () => light(null) },
      h('button', { class: 'ar-b', type: 'button', disabled: !a.project || null, title: [a.what, a.doing, a.model, a.guessed ? 'project worked out from the files it touches' : ''].filter(Boolean).join('\n'), onclick: () => openProject(a.project), onfocus: () => light(a.id), onblur: () => light(null) },
        Z.glyph('agent', Z.monogram(a.name), hue(a), a.parent ? 20 : 28),
        h('span', { class: 'ar-t' }, h('span', { class: 'ar-n' }, h('b', { text: a.name }), h('span', { text: where }), a.model ? h('span', { class: 'mono', text: model(a.model) }) : null), h('span', { class: 'ar-w', text: a.what || a.doing || 'working' })),
        doneOf(a) ? h('span', { class: 'ar-p mono', title: 'tasks of its plan', text: doneOf(a) }) : h('span', { class: 'ar-p mono', title: 'estimated progress', text: a.progress == null ? '' : '≈ ' + pct(a.progress) }),
        h('span', { class: 'ar-s mono live-text', title: 'since ' + hm(a.started), 'data-since': a.started, text: span(now() - a.started) })),
      a.ws ? Z.dispatch.ideaBox(a) : null);
  }
  function agentList() {
    const as = H.d.agents, mains = as.filter((a) => !a.parent).length, subs = as.length - mains;
    return [h('div', { class: 'hm-h' }, h('h2', { text: 'Running now' }), h('span', { class: 'muted small', text: as.length ? plural(mains, 'agent') + (subs ? `, ${plural(subs, 'subagent')}` : '') : '' })),
      as.length ? h('ol', { class: 'ars' }, as.map((a, i) => agentRow(a, !(as[i + 1] && as[i + 1].parent))))
        : h('p', { class: 'hm-none' }, H.d.ready ? 'No agent is running. ' : 'Looking for running agents… ', H.d.ready ? h('button', { class: 'btn', type: 'button', text: 'Set a goal', onclick: () => Z.go('fleet') }) : null)];
  }

  // ───────────── projects: drop targets, with who works and the next tasks ─────────────
  const SHOW_PROJECTS = 8;
  function projectCard(p) {
    const as = H.d.agents.filter((a) => a.project && a.project === p.path), on = as.length > 0;
    const c = Z.game.catOf(p.category), mine = p.role === 'active', q = queueItems(), qi = queued(p);
    const img = h('div', { class: 'pj-img', 'aria-hidden': 'true' }, h('span', { text: Z.monogram(p.name) }));
    thumb(p.path, img);
    const names = as.map((a) => a.name + (doneOf(a) ? ` (${doneOf(a)})` : '')).join(', ');
    const card = h('article', { class: `pj card st-${on ? 'running' : p.goals ? 'next' : 'idle'}` + (p.priority >= 3 ? ' pj-hi' : '') + (mine ? ' mine' : ' ext') + (qi >= 0 ? ' inq' : ''), style: `--ch:${c.hue}`, 'data-project': p.path, 'data-drop-path': p.path, 'data-drop-name': p.name, 'data-locked': mine ? null : '1', 'data-c': 'Home/Project',
      onpointerdown: (e) => { if (mine && !e.target.closest('button, input, select, a')) dragProject(e, p, card); } },
      img,
      h('div', { class: 'pj-body' },
        h('header', { class: 'pj-h' },
          h('button', { class: 'pj-go' + (mine ? ' on' : ''), type: 'button', role: 'switch', 'data-f': 'switch', 'aria-checked': String(mine), 'aria-label': `agents may work on ${p.name}`, title: mine ? 'workable: agents may work here (click to lock)' : 'locked: agents leave it alone (click to allow them)', onclick: () => setRole(p, !mine) }, h('i')),
          h('button', { class: 'pj-n', type: 'button', 'data-f': 'name', text: p.name, title: `${p.name}\nopen the project`, onclick: () => openProject(p.key) }),
          on ? h('span', { class: 'pj-as', role: 'img', 'aria-label': `${plural(as.length, 'agent')} working: ${names}`, title: `${plural(as.length, 'agent')} working: ${names}` }, as.slice(0, 3).map((a) => Z.glyph('agent', Z.monogram(a.name), hue(a), 22)), as.length > 3 ? h('b', { text: `+${as.length - 3}` }) : null) : null,
          h('button', { class: 'pj-e', type: 'button', 'data-f': 'menu', title: 'category, deadline, priority', 'aria-label': 'plan ' + p.name, text: '⋯', onclick: () => Z.game.edit(p) })),
        h('div', { class: 'pj-l2' }, syncChip(p, as), planChip(p),
          h('span', { class: 'pj-ago', title: 'last worked on (commit or agent turn)' + (p.worked ? ': ' + hmDay(p.worked) : '') }, on ? h('b', { text: 'working now' }) : p.worked ? h('span', { 'data-when': p.worked, text: ago(p.worked) }) : 'never worked on'))),
      changeLine(p),
      h('div', { class: 'pj-more' },
        qi >= 0 ? h('button', { class: 'pj-b inq', type: 'button', 'data-f': 'queue', title: 'remove from the queue', 'aria-label': `${p.name} is #${qi + 1} in the queue: remove it`, text: `#${qi + 1} in queue ✕`, onclick: () => unqueue(q[qi]) })
          : mine && !on ? h('button', { class: 'pj-b', type: 'button', 'data-f': 'queue', title: 'add to the agents\' queue (or drag the card onto the clock)', 'aria-label': `queue ${p.name}`, text: '+ queue', onclick: () => enqueue(p) }) : null,
        h('button', { class: 'pj-b', type: 'button', 'data-f': 'history', title: 'history, routines and agents of this project', 'aria-label': 'history of ' + p.name, text: '⏱ history', onclick: () => Z.routines.project(p, H.d) }),
        Z.game.deadlineChip(p), p.priority ? h('span', { class: 'gm-pr', role: 'img', 'aria-label': `priority ${p.priority} of 3`, title: 'priority', text: '★'.repeat(p.priority) }) : null, Z.game.catChip(p), Z.routines.agentChips(p)));
    return card;
  }
  function legend() {
    const q = H.d.queue || { items: [], parallel: 1 }, items = queueItems();
    const set = async (body) => { try { H.d.queue = await Z.api('/api/game/queue/set', body); } catch (e) { Z.toast(e.message, 'warn'); } paint(true); };
    const key = (c, t) => h('span', { class: 'lgd' }, h('i', { class: 'lgd-' + c }), t);
    const pick = (k, label, title, now_, opts) => { const el = h('select', { class: 'inp lgd-sel', 'data-f': k, 'aria-label': label, title }, opts.map(([v, text]) => h('option', { value: v, text, selected: v === now_ || null }))); el.addEventListener('change', () => set({ [k]: Number(el.value) })); return el; };
    const limit = Number(q.day_limit) || 0, limits = [...new Set([0, 5, 10, 20, 50, limit])].sort((a, b) => a - b);
    return [h('div', { class: 'lgd-row' }, key('run', 'running'), key('q', 'queued'), key('mine', 'workable'), key('ext', 'not mine'), h('span', { class: 'grow' }), h('span', { class: 'muted', text: 'sweep = this ' + (H.dial === '1h' ? 'hour' : 'half-day') })),
      h('div', { class: 'lgd-row q' }, h('b', { text: `Queue ${items.length}` }),
        items.length ? h('ol', { class: 'lgd-list' }, items.map((x, i) => { const name = x.name || x.path.split('/').pop(); return h('li', {}, h('span', { class: 'mono', text: `${i + 1}` }), h('span', { class: 'ellip', text: name, title: x.goal }), h('button', { class: 'lgd-x', type: 'button', 'aria-label': 'remove ' + name, text: '✕', onclick: () => unqueue(x) })); })) : h('span', { class: 'muted grow', text: 'Drag a green project card onto the clock to queue it.' }),
        pick('parallel', 'agents in parallel', 'how many queued projects run at the same time', Number(q.parallel || 1), [1, 2, 3, 4].map((n) => [n, `${n} at a time`])),
        'day_limit' in q ? pick('day_limit', 'automatic turns per project and day', 'how many turns agents may take by themselves, per project and day', limit, limits.map((n) => [n, n ? `max ${n} turns a day per project` : 'no daily limit'])) : null,
        h('button', { class: 'chip', type: 'button', 'data-f': 'pause', 'aria-pressed': String(!!q.paused), text: q.paused ? '▶ Resume queue' : '⏸ Pause queue', onclick: () => set({ paused: !q.paused }) })),
      q.last_error ? h('p', { class: 'lgd-err', role: 'status', title: q.last_error }, h('b', { text: 'Last start failed: ' }), q.last_error) : null];
  }
  // ───────────── sync, plan, last and next change ─────────────
  const DUE_S = 90; // a run this close (or overdue) counts as due
  const amount = (s) => (s < 3600 ? `${Math.max(1, Math.round(s / 60))} min` : s < 86400 ? `${Math.round(s / 3600)} h` : `${Math.round(s / 86400)} d`);
  const ago = (t) => { if (!t) return 'never'; const s = now() - t; return s < 90 ? 'just now' : amount(s) + ' ago'; };
  /** A moment in words, past or future; kept fresh by `move` through data-when. */
  const when = (t) => (t > now() + DUE_S ? 'in ' + amount(t - now()) : ago(t));
  const TURN = { done: ['✓', 'done'], ok: ['•', 'turn finished, the work goes on'], failed: ['✕', 'failed'], running: ['▸', 'running now'], interrupted: ['‖', 'interrupted'], commit: ['◆', 'commit'] };
  const gameData = () => Z.game.data() || {};
  const kindLabel = (id) => ((gameData().kinds || []).find((k) => k.id === id) || { label: id }).label;
  const queueItems = () => (H.d.queue && H.d.queue.items) || [];
  const fresh = (p) => H.d.projects.find((x) => x.key === p.key) || p;
  /** "5 of 8 done", when the server counts the agent's own plan file. */
  const doneOf = (a) => { const done = Number(a.plan_done) || 0, all = done + (Number(a.plan_open) || 0); return all ? `${done} of ${all} done` : ''; };
  /** GitHub state: ok · off (ahead / behind / uncommitted) · unk (not checked yet) · third (not ours) · none (no GitHub). */
  function syncInfo(p) {
    if (!p.here) return { k: 'none', t: 'only on GitHub, no local copy' };
    if (p.sync === 'none' || (p.sync == null && !p.github)) return { k: 'none', t: 'no GitHub remote' };
    if (p.sync == null) return { k: 'unk', t: 'not checked yet' };
    if (p.sync === 'third') return { k: 'third', t: 'someone else\'s repository' };
    const parts = [];
    if (p.ahead) parts.push(`${plural(p.ahead, 'commit')} not pushed`); else if (p.sync === 'ahead') parts.push('commits not pushed');
    if (p.dirty) parts.push(`${p.dirty} uncommitted`);
    if (p.behind) parts.push(`${plural(p.behind, 'commit')} to pull`); else if (p.sync === 'behind') parts.push('GitHub is newer');
    return parts.length ? { k: 'off', t: 'not synced: ' + parts.join(', ') } : { k: 'ok', t: 'in sync with GitHub' };
  }
  async function setAutopush(p, on) {
    try { await Z.api('/api/game/project', { path: p.path, autopush: on }); p.autopush = on; Z.toast(on ? `${p.name}: agents will commit and push after each step.` : `${p.name}: agents will not push.`, 'ok'); refresh(); } catch (e) { Z.toast(e.message, 'warn'); }
  }
  function syncChip(p, as) {
    const s = syncInfo(p), can = p.role === 'active' && !['none', 'third'].includes(s.k), auto = !!p.autopush;
    const pushing = as.some((a) => a.ws && (a.push == null ? auto : a.push)); // turns only while an agent that may push works here
    const word = s.k === 'none' ? 'no GitHub' : s.k === 'third' ? 'not mine' : auto ? 'auto' : 'manual';
    const click = () => {
      if (!can) { Z.toast(p.role === 'active' ? `${p.name}: ${s.t}.` : `${p.name} is locked: turn its green light on first.`, 'warn'); return; }
      if (auto) { setAutopush(p, false); return; }
      Z.dispatch.modal(`Auto-sync ${p.name}?`, [h('p', { text: `Agents that work on ${p.name} will then commit and push to GitHub by themselves, after each step, without asking you.` }), h('p', { class: 'muted small', text: 'Click the same button again to stop it.' })], 'Let agents push', () => setAutopush(p, true));
    };
    const b = h('button', { class: `pj-sync s-${s.k}${auto ? ' auto' : ''}${pushing ? ' busy' : ''}`, type: 'button', 'data-f': 'sync', 'aria-disabled': can ? null : 'true', 'aria-label': `${p.name}: ${s.t}; auto-sync ${auto ? 'on' : 'off'}`, onclick: click },
      h('svg:svg', { viewBox: '0 0 24 24', width: 15, height: 15, 'aria-hidden': 'true' }, h('svg:path', { d: 'M4 9a8 8 0 0 1 14-3l2 2M20 4v4h-4M20 15a8 8 0 0 1-14 3l-2-2M4 20v-4h4' })), h('span', { text: word }));
    return tip(b, () => { const x = fresh(p); return [syncInfo(x).t, x.sync_at ? 'checked ' + ago(x.sync_at) : '', !can ? '' : auto ? 'auto: agents commit and push by themselves (click to stop)' : 'manual: agents do not push (click to let them)'].filter(Boolean).join('\n'); });
  }
  /** What agents will do here: the open tasks of its goals and checklists, its routines, or their own choice. Same answer on card and dot. */
  function planOf(p) {
    const plans = p.path ? H.d.plans.filter((x) => x.project === p.path && ['goal', 'file'].includes(x.kind)).sort((a, b) => (a.kind === 'file') - (b.kind === 'file')) : [];
    const open = plans.flatMap((x) => x.tasks.filter((t) => t.status !== 'done' && t.status !== 'skipped').map((t) => t.title));
    const rs = p.path ? (gameData().routines || []).filter((r) => r.path === p.path && r.enabled !== false) : [], n = open.length || p.goals || 0;
    const text = [n ? `${n} planned` : '', rs.length ? plural(rs.length, 'routine') : ''].filter(Boolean).join(' + ');
    return { open, set: !!text, icon: text ? '☰' : '✦', text: text || 'agent decides' };
  }
  function planChip(p) {
    const plan = planOf(p);
    return tip(h('span', { class: 'pj-plan ' + (plan.set ? 'set' : 'free') }, plan.icon + ' ' + plan.text), () => (plan.open.length ? 'agents work through this list:\n' + plan.open.slice(0, 6).map((t) => '· ' + t).join('\n') + (plan.open.length > 6 ? `\n… ${plan.open.length - 6} more` : '') : plan.set ? 'agents follow the goals and routines set for this project' : 'no list: the agent reads the project and decides what to do'));
  }
  /** One line: the last change and the next one. */
  function changeLine(p) {
    const last = (p.recent || [])[0], next = (p.next || [])[0];
    if (!p.recent && !p.next) { const tl = Z.routines.timeline && Z.routines.timeline(p, H.d); if (tl) return h('div', { class: 'pj-l3 old' }, tl); }
    const one = (cls, mark, text, t, title, word) => h('span', { class: 'pj-ch ' + cls, title }, h('i', { 'aria-hidden': 'true', text: mark }), h('span', { class: 'ellip', text }), t ? h('small', word ? { text: word } : { 'data-when': t, text: when(t) }) : null);
    const [mark, word] = last ? TURN[last.status] || TURN.ok : [];
    return h('div', { class: 'pj-l3' },
      last ? one('past s-' + last.status, mark, `${last.who}: ${String(last.text || word).replace(/\s+/g, ' ')}`, last.t, (p.recent || []).map((r) => `${r.who}, ${(TURN[r.status] || TURN.ok)[1]}, ${hmDay(r.t)}\n${r.text || ''}`).join('\n\n'), last.status === 'running' ? 'now' : '') : one('none', '', 'no change recorded yet', 0, ''),
      h('span', { class: 'pj-to', 'aria-hidden': 'true', text: '→' }),
      next ? one('next', '↻', `${kindLabel(next.kind)}, ${next.agent}`, next.t, (p.next || []).map((u) => `${u.t <= now() + DUE_S ? 'due' : hmDay(u.t)}: ${kindLabel(u.kind)} by ${u.agent}`).join('\n'), next.t <= now() + DUE_S ? 'due' : '') : one('none', '', queueItems().some((x) => x.path === p.path) ? 'queued' : 'nothing planned', 0, ''));
  }
  // ───────────── thumbnails, workable switch, queue ─────────────
  function thumb(path, el) {
    const put = (v) => { if (v && v.data) { el.style.backgroundImage = `url("${v.data}")`; el.classList.add('has'); el.title = v.file; } };
    if (H.thumbs.has(path)) { const v = H.thumbs.get(path); if (v && v.then) v.then(put); else put(v); return; }
    const pr = Z.api('/api/game/thumb?path=' + encodeURIComponent(path)).catch(() => null).then((v) => { H.thumbs.set(path, v); return v; });
    H.thumbs.set(path, pr); pr.then(put);
  }
  function toastUndo(text, undo) {
    Z.toast(text, 'ok', 7000); const t = Z.$('#toasts') && Z.$('#toasts').lastElementChild;
    if (t) t.append(h('button', { class: 'chip', type: 'button', text: 'Undo', onclick: (e) => { e.stopPropagation(); t.remove(); undo(); } }));
  }
  async function setRole(p, on, back) {
    try {
      const waiting = on ? [] : queueItems().map((x, at) => ({ ...x, at })).filter((x) => x.path === p.path);
      await Z.api('/api/pm/role', { path: p.path, role: on ? 'active' : 'readonly' }); p.role = on ? 'active' : 'readonly';
      if (waiting.length) H.d.queue = await Z.api('/api/game/queue/remove', { path: p.path });
      for (const x of back || []) H.d.queue = await Z.api('/api/game/queue/add', x); // Undo: put its queue entries back where they were
      if (on) Z.toast(`${p.name}: agents may work here.`, 'ok'); else toastUndo(`${p.name}: locked, agents leave it alone.`, () => setRole(p, true, waiting));
      refresh();
    } catch (e) { Z.toast(e.message, 'warn'); }
  }
  /** Place of a project in the queue: the owner's own entry first, else a routine's. -1 = not queued. */
  function queued(p, own) { const q = queueItems(), i = q.findIndex((x) => x.path === p.path && !x.rid); return i >= 0 || own ? i : q.findIndex((x) => x.path === p.path); }
  async function enqueue(p) {
    const was = queued(p, true); if (was >= 0) { Z.toast(`${p.name} is already #${was + 1} in the queue.`, 'ok'); return; }
    const todo = planOf(p).open.slice(0, 10);
    const goal = todo.length ? `Work through the planned tasks of this project, in this order:\n${todo.map((t, i) => `${i + 1}. ${t}`).join('\n')}\nFinish one before you start the next, and tick it off where it is listed. Keep the docs in sync with the code.` : undefined;
    try { H.d.queue = await Z.api('/api/game/queue/add', { path: p.path, name: p.name, goal }); paint(true); Z.toast(`${p.name} queued #${queued(p, true) + 1}. An agent picks it up when one is free.`, 'ok'); } catch (e) { Z.toast(e.message, 'warn'); }
  }
  /** Take one queue entry out: path + routine id ('' = the owner's own). */
  async function unqueue(x) { try { H.d.queue = await Z.api('/api/game/queue/remove', x.rid === undefined ? { path: x.path } : { path: x.path, rid: x.rid }); paint(true); } catch (e) { Z.toast(e.message, 'warn'); } }
  /** Is the point inside the clock face? */
  function overClock(x, y, core) {
    const svg = Z.$('.hm-clock .ck'); if (!svg) return false;
    const r = svg.getBoundingClientRect(), s = Math.min(r.width, r.height) / 640, cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    return Math.hypot(x - cx, y - cy) <= (core ? R.core : R.rim + 14) * s;
  }
  function dragProject(e, p, card, dot) {
    if (e.button !== 0) return;
    e.preventDefault(); // no text selection while dragging
    const x0 = e.clientX, y0 = e.clientY; let ghost = null; const clock = H.ui.clock, img = card.querySelector('.pj-img'), [ready, hot] = dot ? ['core-ready', 'core-hot'] : ['drop-ready', 'drop-hot']; // a dot already sits on the face: its target is the core
    const key = (k) => { if (k.key === 'Escape' && ghost) { k.preventDefault(); k.stopPropagation(); up(new PointerEvent('pointercancel')); } };
    const move = (ev) => {
      if (!ghost) { if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return; ghost = h('div', { class: 'pj-ghost' }, img ? img.cloneNode(true) : null, h('b', { text: p.name })); document.body.append(ghost); card.classList.add('lifted'); clock.classList.add(ready); }
      ghost.style.transform = `translate(${ev.clientX - 30}px, ${ev.clientY - 30}px) rotate(-4deg)`;
      clock.classList.toggle(hot, overClock(ev.clientX, ev.clientY, dot));
    };
    const up = (ev) => {
      document.removeEventListener('pointermove', move); document.removeEventListener('pointerup', up); document.removeEventListener('pointercancel', up); document.removeEventListener('keydown', key, true);
      if (!ghost) return;
      const hit = ev.type === 'pointerup' && overClock(ev.clientX, ev.clientY, dot);
      card.classList.remove('lifted'); clock.classList.remove(ready, hot);
      ghost.classList.add(hit ? 'in' : 'back'); setTimeout(() => ghost.remove(), 220);
      if (hit) enqueue(p);
      // swallow the click that follows a drag
      if (ev.type !== 'pointerup') return;
      const eat = (c) => { c.stopPropagation(); c.preventDefault(); }; document.addEventListener('click', eat, { capture: true, once: true }); setTimeout(() => document.removeEventListener('click', eat, true), 0);
    };
    document.addEventListener('pointermove', move); document.addEventListener('pointerup', up); document.addEventListener('pointercancel', up); document.addEventListener('keydown', key, true);
  }
  function projectList() {
    const inCat = (p) => (!H.cat || p.category === H.cat) && (!H.mine || p.role === 'active' || p.agents), urgent = (p) => { const n = p.deadline ? (new Date(p.deadline) - Date.now()) / 864e5 : 1e9; return n; };
    const all = H.d.projects.filter((p) => p.path && inCat(p) && (p.agents || p.goals || p.role === 'active' || p.deadline)).sort((a, b) => b.agents - a.agents || (b.priority || 0) - (a.priority || 0) || urgent(a) - urgent(b) || b.goals - a.goals || a.name.localeCompare(b.name));
    const rest = H.d.projects.filter((p) => p.path && inCat(p) && !all.includes(p));
    const used = Z.game.cats().filter((c) => H.d.projects.some((p) => p.path && p.category === c.id));
    const ext = H.d.projects.filter((p) => p.path && p.role !== 'active').length;
    const filt = h('div', { class: 'gm-cats', role: 'group', 'aria-label': 'category' }, [
      h('button', { class: 'chip gm-mine', type: 'button', 'aria-pressed': String(H.mine), title: 'only projects agents may work on (green light on)', text: H.mine ? `● Mine only · ${ext} hidden` : '○ Showing all', onclick: () => { H.mine = !H.mine; LS('mine', H.mine ? '1' : '0'); paint(true); } }),
      h('button', { class: 'chip', type: 'button', 'aria-pressed': String(!H.cat), text: 'All', onclick: () => { H.cat = ''; paint(true); } }),
      ...used.map((c) => h('button', { class: 'chip gm-catb', type: 'button', style: `--ch:${c.hue}`, 'aria-pressed': String(H.cat === c.id), text: `${c.label} ${H.d.projects.filter((p) => p.path && p.category === c.id).length}`, onclick: () => { H.cat = H.cat === c.id ? '' : c.id; paint(true); } }))]);
    Z.dispatch.setProjects(H.d.projects.filter((p) => p.path));
    const shown = H.allProjects ? [...all, ...rest] : all.slice(0, SHOW_PROJECTS), more = all.length + rest.length - shown.length;
    return [h('div', { class: 'hm-h' }, h('h2', { text: 'Projects' }), h('span', { class: 'muted small grow', text: 'drop your smiley on one to start' })), filt,
      h('div', { class: 'pjs' }, shown.map(projectCard)),
      more > 0 || H.allProjects ? h('button', { class: 'chip ghost', type: 'button', text: H.allProjects ? 'Show fewer' : `${more} more projects`, onclick: () => { H.allProjects = !H.allProjects; paint(true); } }) : null];
  }

  // ───────────── plans, top to bottom ─────────────
  const WORD = { goal: 'Goal', check: 'Project check', agent: 'Task list', block: 'Reserved time', file: 'Checklist' };
  const STATUS = { blocked: ['Needs you', 'warn'], running: ['Running', 'running'], next: ['Next', 'pending'], waiting: ['Not started', 'skipped'], done: ['Finished', 'ok'] };
  const SHOW_LATER = 5, SHOW_DONE = 2;
  function taskRow(p, t, next) {
    const st = t.status === 'todo' ? (next ? 'next' : 'later') : t.status, who = t.who && t.who.startsWith('agent:') ? Z.nameOf(t.who) : '';
    const right = t.status === 'running' ? (p.kind === 'agent' ? 'now' : '≈ ' + pct(t.progress)) : t.status === 'done' ? (t.end ? hm(t.end) : '') : t.start && t.start >= now() - 60 && p.status !== 'waiting' ? hm(t.start) : '';
    return h('li', { class: `tk is-${st} d${t.depth}` }, h('span', { class: 'tk-m' }, Z.stepMark(st, { size: 20, frac: t.progress, color: t.who ? ink(Z.hueOf(t.who)) : 'var(--fg2)' })),
      h('span', { class: 'tk-t' }, t.title, t.note ? h('span', { class: 'tk-note', text: t.note }) : null), who ? h('span', { class: 'tk-w' }, Z.glyph('agent', Z.monogram(who), Z.hueOf(t.who), 16), who) : null, h('span', { class: 'tk-r mono' + (t.status === 'running' ? ' live-text' : ''), text: right }));
  }
  function planCard(p) {
    const all = H.open.has(p.id), next = p.tasks.findIndex((t) => t.status === 'todo'), first = p.tasks.findIndex((t) => t.status !== 'done' && t.status !== 'skipped');
    // Closed: the last finished tasks, what runs, and the next few.
    const from = all || p.tasks.length <= SHOW_DONE + SHOW_LATER + 1 ? 0 : Math.max(0, (first < 0 ? p.tasks.length : first) - SHOW_DONE), to = all ? p.tasks.length : Math.min(p.tasks.length, from + SHOW_DONE + SHOW_LATER + 1);
    const cut = p.tasks.length - (to - from), [label, cls] = STATUS[p.status] || STATUS.waiting;
    const toggle = () => { if (all) H.open.delete(p.id); else H.open.add(p.id); paint(true); };
    const meta = [WORD[p.kind], p.kind !== 'block' && p.who, p.project_name, p.kind === 'block' ? null : `${p.done} of ${p.total} done`, p.end && ['running', 'next'].includes(p.status) ? `ends about ${hm(p.end)}` : null].filter(Boolean).join(' · ');
    const exact = p.counted || p.status === 'done' || p.progress === 0;
    return h('article', { class: `pl card s-${p.status} k-${p.kind}`, 'data-plan': p.id, 'data-c': 'Home/Plan' },
      h('header', { class: 'pl-h' }, h('div', { class: 'grow' }, h('h3', { text: p.title }), h('div', { class: 'small muted ellip', title: meta, text: meta })),
        h('span', { class: 'st st-' + cls, text: label }),
        h('span', { class: 'pl-pct', title: p.kind === 'block' ? 'time used' : exact ? 'finished tasks' : 'estimate: finished tasks, plus the time used by the running one', text: (exact ? '' : '≈ ') + pct(p.progress) })),
      h('div', { class: 'pl-bar', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-valuenow': Math.round(p.progress * 100), 'aria-label': 'progress of ' + p.title }, h('i', { style: `transform:scaleX(${p.progress})` })),
      p.kind === 'block' ? null : h('ol', { class: 'tks' }, from ? h('li', { class: 'tk-more' }, h('button', { class: 'chip ghost', type: 'button', text: `${from} earlier`, onclick: toggle })) : null,
        p.tasks.slice(from, to).map((t, i) => taskRow(p, t, from + i === next)), p.tasks.length > to ? h('li', { class: 'tk-more' }, h('button', { class: 'chip ghost', type: 'button', text: `${p.tasks.length - to} more`, onclick: toggle })) : null),
      p.project && ['goal', 'file'].includes(p.kind) || (all && cut === 0 && p.tasks.length > 8) ? h('footer', { class: 'pl-f' },
        p.kind === 'goal' ? h('button', { class: 'chip', type: 'button', text: p.status === 'waiting' ? 'Open and start' : 'Open the goal', onclick: () => openProject(p.project) }) : null,
        p.kind === 'file' ? h('button', { class: 'chip', type: 'button', text: 'Open the file', title: p.id.slice(5), onclick: () => Z.api('/api/hub/open', { path: p.id.slice(5) }).catch((e) => Z.toast(e.message, 'warn')) }) : null,
        all && p.tasks.length > 8 ? h('button', { class: 'chip ghost', type: 'button', text: 'Show fewer', onclick: toggle }) : null) : null);
  }
  function planList() {
    const ps = H.d.plans, work = ps.filter((p) => p.kind !== 'file'), files = ps.filter((p) => p.kind === 'file'), tasks = work.filter((p) => p.kind !== 'block');
    const done = tasks.reduce((n, p) => n + p.done, 0), total = tasks.reduce((n, p) => n + p.total, 0), openFiles = H.files || !work.length;
    return [h('div', { class: 'hm-h' }, h('h2', { text: 'Plans' }), h('span', { class: 'muted small grow', text: total ? `${done} of ${total} tasks done` : '' }), h('button', { class: 'btn', type: 'button', text: '⚑ New goal', onclick: () => Z.go('fleet') })),
      work.length ? work.map(planCard) : h('p', { class: 'hm-none', text: 'No plan is in progress. Goals, calendar blocks and the task lists of running agents appear here.' }),
      files.length ? h('details', { class: 'hm-files', open: openFiles || null, ontoggle: (e) => { if (e.target.open !== openFiles) { H.files = e.target.open; LS('files', H.files ? '1' : '0'); } } }, h('summary', {}, h('b', { text: 'Checklists in your projects' }), h('span', { class: 'muted small', text: ` ${files.length} files` })), files.map(planCard)) : null];
  }

  // ───────────── painting ─────────────
  /** Remember the focused control (its box + its name or place in it); returns how to focus it again. */
  function focusKey(el) {
    const f = document.activeElement; if (!f || f === el || !el.contains(f)) return null;
    const ATTRS = ['project', 'agent', 'plan', 'routine'], box = f.closest(ATTRS.map((a) => `[data-${a}]`).join()), attr = box && el.contains(box) ? ATTRS.find((a) => box.dataset[a] != null) : null;
    const sel = attr ? `[data-${attr}="${CSS.escape(box.dataset[attr])}"]` : null, name = f.dataset.f, all = (root) => [root, ...Z.$$('button, summary, [tabindex="0"]', root)], i = all(sel ? box : el).indexOf(f);
    return () => { const root = sel ? Z.$(sel, el) : el, x = root && (name ? Z.$(`[data-f="${name}"]`, root) : all(root)[i]); if (x) x.focus({ preventScroll: true }); };
  }
  function area(name, sig, make, force) {
    if (!force && H.sig[name] === sig) return;
    H.sig[name] = sig; const el = H.ui[name], top = el.scrollTop, back = focusKey(el);
    el.replaceChildren(...[make()].flat(3).filter(Boolean)); el.scrollTop = top;
    if (back) back();
  }
  function paintGame() {
    const u = H.ui, d = H.d; if (!u || !u.game.isConnected || H.down) return;
    const live = d ? d.agents.filter((a) => !a.parent).length : 0;
    const kids = [Z.game.hud(live), d ? Z.routines.panel(d) : null, d ? Z.game.deadlines(d.projects) : null].filter(Boolean);
    // Same picture and same routines behind it: keep what is there, with its focus and animations.
    const g = gameData(), sig = kids.map((x) => x.outerHTML).join('') + JSON.stringify([(g.routines || []).map((r) => ({ ...r, next: 0 })), g.agents, g.sync && g.sync.dir, d && d.projects.map((p) => [p.path, p.name, p.role])]);
    area('game', sig, () => kids);
  }
  /** Planned runs without the drift of overdue ones: the server moves those along with the clock on every poll. */
  function runsKey(us) {
    const first = {}; for (const u of us || []) { const id = u.id || `${u.path}|${u.agent}`; first[id] = Math.min(first[id] || Infinity, u.t); }
    return (us || []).map((u) => { const late = first[u.id || `${u.path}|${u.agent}`] <= now() + DUE_S; return [u.id, u.path, u.kind, u.agent, u.name, late ? (u.t <= now() + DUE_S ? 'due' : 'late' + Math.round(u.t / 300)) : Math.round(u.t / 60)]; });
  }
  /** Everything about projects that shows; times that move by themselves are left out. */
  const projectsKey = (ps) => ps.map((p) => ({ ...p, sync_at: 0, recent: p.recent && p.recent.map((r) => (r.status === 'running' ? { ...r, t: 0 } : r)), next: p.next && runsKey(p.next.map((u) => ({ path: p.path, ...u }))) }));
  function paint(force) {
    const u = H.ui, d = H.d; if (!u || !u.root.isConnected) return;
    const msg = H.err ? `Not up to date: ${H.err}. Trying again.` : '';
    if (u.err.textContent !== msg) { u.err.textContent = msg; u.err.classList.toggle('hidden', !msg); } // announced once
    if ((H.down || H.spin) && !force) return; // never swap a button out from under a click, nor the bezel while it turns
    if (!d) return;
    // Times move by themselves (`move`); rebuild only when the facts change.
    const who = JSON.stringify(d.agents.map((a) => [a.id, a.parent, a.name, a.what, a.project_name, a.started, a.until, a.plan_open, a.plan_done])), queue = JSON.stringify(d.queue);
    const trails = JSON.stringify((d.trails || []).map((t) => (t.status === 'running' ? { ...t, end: 0 } : t))), runs = JSON.stringify(runsKey(d.upcoming)), projects = JSON.stringify(projectsKey(d.projects));
    const plans = JSON.stringify(d.plans.map((p) => [p.project, p.kind, p.status, p.tasks.map((t) => [t.status, t.title, t.start])])), routines = JSON.stringify((gameData().routines || []).map((r) => [r.id, r.agent, r.path, r.enabled, r.now_kind, r.locked]));
    area('clock', who + H.dial + H.mine + queue + trails + runs + projects + plans + routines, clock, force);
    area('legend', queue + H.dial, legend, force);
    area('agents', who + d.ready + JSON.stringify(d.agents.map((a) => [a.progress, a.queued, a.doing])), agentList, force);
    if (!H.gameOnce) { H.gameOnce = true; paintGame(); }
    area('projects', H.cat + H.mine + queue + trails + runs + routines + projects + who + plans + H.allProjects, projectList, force);
    area('plans', JSON.stringify(d.plans) + [...H.open].join(), planList, force);
    H.fresh = true; move();
  }
  async function refresh() {
    if (H.busy) return; H.busy = true;
    try { const d = await Z.api('/api/home'); H.skew = Math.abs(d.now - Date.now() / 1000) > 3 ? d.now - Date.now() / 1000 : 0; const first = !H.d || !H.d.ready; H.d = d; H.err = ''; if (first && !d.ready) setTimeout(refresh, 700); } catch (e) { H.err = e.message; } finally { H.busy = false; }
    paint();
  }

  const stopFrames = () => { cancelAnimationFrame(H.tick); clearTimeout(H.tock); };
  function frame() {
    if (!H.ui) return;
    if (!document.hidden) move();
    if (H.calm) H.tock = setTimeout(frame, 1000 - now() * 1000 % 1000); else H.tick = requestAnimationFrame(frame);
  }

  Z.register('home', {
    title: 'Main page',
    async render() {
      H.sig = {};
      const dial = (k, l) => h('button', { class: 'chip', type: 'button', 'data-dial': k, 'aria-pressed': String(H.dial === k), title: `one full turn is ${l}`, text: l, onclick: () => { H.dial = k; LS('dial', k); for (const b of Z.$$('.hm [data-dial]')) b.setAttribute('aria-pressed', String(b.dataset.dial === k)); paint(true); } });
      const u = H.ui = { game: h('section', { class: 'hm-game', 'data-c': 'Home/Game' }), clock: h('div', { class: 'hm-clock' }), legend: h('div', { class: 'hm-legend', 'data-c': 'Home/Queue' }), agents: h('section', { class: 'hm-agents scroll', 'data-c': 'Home/Agents' }), projects: h('section', { class: 'hm-projects', 'data-c': 'Home/Projects' }), plans: h('section', { class: 'hm-plans', 'data-c': 'Home/Plans', tabindex: '-1' }), err: h('p', { class: 'hm-err warn-text small hidden', role: 'status' }) };
      Z.dispatch.onChange(() => setTimeout(refresh, 300));
      const scheme = (k, l) => h('button', { class: 'chip', type: 'button', 'data-scheme-pick': k, 'aria-pressed': String(Z.scheme() === k), title: 'colour scheme: ' + l, text: l, onclick: () => { Z.scheme(k); for (const b of Z.$$('[data-scheme-pick]')) b.setAttribute('aria-pressed', String(b.dataset.schemePick === k)); } });
      u.clock.addEventListener('pointerover', (e) => { const g = e.target.closest('[data-agent]'); light(g ? g.dataset.agent : null); });
      u.clock.addEventListener('pointerleave', () => light(null));
      u.root = h('div', { class: 'hm', 'data-c': 'Home' }, h('div', { class: 'hm-left plane', 'data-c': 'Home/Clock' },
        h('div', { class: 'hm-top' }, Z.dispatch.dock(), h('div', { class: 'hm-dial', role: 'group', 'aria-label': 'length of one turn' }, dial('1h', '1 hour'), dial('12h', '12 hours')),
          h('div', { class: 'hm-schemes', role: 'group', 'aria-label': 'colour scheme' }, Z.SCHEMES.map(([k, l]) => scheme(k, l)))),
        u.err, u.clock, u.legend, u.agents), h('div', { class: 'hm-right scroll' }, u.game, u.projects, u.plans));
      u.root.addEventListener('pointerdown', () => { H.down = true; });
      Z.$('#view').append(u.root);
      H.size = new ResizeObserver(() => { H.measure = true; H.fresh = true; }); H.size.observe(u.clock); // text sizes follow the size of the dial
      H.down = H.spin = false; H.calm = Z.reducedMotion();
      if (H.d) paint(true); else u.agents.append(h('p', { class: 'hm-none', text: 'Looking for running agents…' }));
      clearInterval(H.timer); H.timer = setInterval(() => { if (!document.hidden) refresh(); }, POLL_MS);
      stopFrames(); frame();
      Z.game.onPaint(() => paintGame()); Z.game.onChange(() => setTimeout(refresh, 200)); Z.game.start();
      await refresh();
    },
    leave() { clearInterval(H.timer); stopFrames(); H.size.disconnect(); Z.game.stop(); H.ui = null; H.moves = []; H.hand = null; H.spin = false; },
  });
  for (const t of ['pointerup', 'pointercancel']) document.addEventListener(t, () => { H.down = false; }, true);
  document.addEventListener('keydown', (e) => { if (e.key.toLowerCase() === 'z' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.target.closest('input,textarea,select,[contenteditable]')) Z.go('home', { instant: true }); });
})();
