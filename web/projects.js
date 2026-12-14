// Projects: the clock dial (Z.projectDial) and the carousel of projects to
// work on (Z.ProjectCarousel). One data source: /api/sources (git repos,
// GitHub, Drive/OneDrive/iCloud folders, Notion), refreshed by the core every
// 10 minutes in the background.
//
// The dial is a 24-hour clock around the project's icon:
//   outer ring  — 24 hour segments, brightness = how often you worked on it at
//                 that hour over the last 30 days (midnight at the top)
//   inner ring  — today's hours with activity
//   hand        — now (moves with the clock)
//   cyan ring   — something is running on it right now (pipeline / dev server / agent)
//   amber dot   — uncommitted changes
'use strict';
(() => {
  const { h } = Z;
  const S = Z.Sources = { data: null, byKey: new Map(), acts: new Map(), subs: new Set(), timer: 0, fast: 0 };
  const reduce = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

  // ───────────── data ─────────────
  S.load = async function load(force) {
    try { S.data = await Z.api('/api/sources' + (force ? '?refresh=1' : '')); } catch (e) { S.data = { error: e.message, projects: [], activity: [], status: [] }; }
    S.byKey = new Map((S.data.projects || []).map((p) => [p.key, p]));
    S.acts = new Map();
    for (const a of S.data.activity || []) { if (!S.acts.has(a.project)) S.acts.set(a.project, []); S.acts.get(a.project).push(a); }
    clearTimeout(S.fast);
    if (S.data.loading || S.data.refreshing) S.fast = setTimeout(() => S.load(false), 3000);
    for (const fn of [...S.subs]) { try { if (fn(S.data) === false) S.subs.delete(fn); } catch (e) { console.error(e); } }
    return S.data;
  };
  S.start = () => { if (!S.timer) { S.load(false); S.timer = setInterval(() => S.load(false), 120e3); } };

  /** What is live on a project right now (graph project matched by folder). */
  S.liveOf = function liveOf(p) {
    const o = Z.overview; if (!o || !Z.graph || !p.path) return null;
    const gp = Z.graph.entities.find((e) => e.kind === 'project' && e.props && e.props.path === p.path);
    if (!gp) return null;
    const run = o.runs.find((r) => r.project === gp.id && r.status === 'running');
    const proc = o.procs.find((x) => x.project === gp.id && x.status === 'running');
    return { gp, run, proc, live: !!(run || proc) };
  };

  // ───────────── the clock dial ─────────────
  const TAU = Math.PI * 2;
  const pt = (c, r, a) => [c + r * Math.sin(a), c - r * Math.cos(a)]; // a = 0 at the top, clockwise
  function arc(c, r, a0, a1) {
    const [x0, y0] = pt(c, r, a0), [x1, y1] = pt(c, r, a1);
    return `M${x0.toFixed(2)} ${y0.toFixed(2)} A${r} ${r} 0 ${a1 - a0 > Math.PI ? 1 : 0} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
  }
  const hourOf = (t) => new Date(t * 1000).getHours();
  const hourAngle = (d = new Date()) => ((d.getHours() + d.getMinutes() / 60) / 24) * TAU;

  /** Hour histogram (30 d) and today's hours for one project. */
  S.hours = function hours(key) {
    const hist = new Array(24).fill(0), today = new Array(24).fill(0);
    const day0 = new Date(); day0.setHours(0, 0, 0, 0);
    for (const a of S.acts.get(key) || []) {
      const hr = hourOf(a.t); hist[hr]++;
      if (a.t * 1000 >= day0.getTime()) today[hr]++;
    }
    return { hist, today };
  };
  S.busiest = function busiest(hist) {
    let best = -1, at = 0;
    for (let i = 0; i < 24; i++) { const v = hist[i] + hist[(i + 1) % 24]; if (v > best) { best = v; at = i; } }
    return best > 0 ? `${String(at).padStart(2, '0')}–${String((at + 2) % 24).padStart(2, '0')} h` : null;
  };

  /**
   * Z.projectDial(project, { size, animate, live, dirty }) → <svg>.
   * Static by default; `animate` draws the ring in and spins the hand up to now.
   */
  Z.projectDial = function projectDial(p, opts = {}) {
    const s = opts.size || 64, c = s / 2, w = Math.max(3, s * 0.075), R = c - w / 2 - 1.5;
    const { hist, today } = S.hours(p.key);
    const max = Math.max(1, ...hist);
    const live = opts.live != null ? opts.live : !!(S.liveOf(p) || {}).live;
    const dirty = opts.dirty != null ? opts.dirty : /uncommitted/.test(p.note || '');
    const svg = h('svg:svg', { class: 'pdial' + (live ? ' live' : '') + (opts.animate && !reduce() ? ' drawing' : ''), width: s, height: s, viewBox: `0 0 ${s} ${s}`, role: 'img',
      'aria-label': `${p.name}: activity by hour over 30 days${live ? ', running now' : ''}${dirty ? ', uncommitted changes' : ''}` });
    // track
    svg.append(h('svg:circle', { class: 'pd-track', cx: c, cy: c, r: R, 'stroke-width': w }));
    // 24 hour segments
    const gap = 0.045;
    const segs = h('svg:g', { class: 'pd-segs' });
    for (let i = 0; i < 24; i++) {
      const v = hist[i] / max;
      const seg = h('svg:path', { class: 'pd-seg' + (hist[i] ? ' on' : ''), d: arc(c, R, (i / 24) * TAU + gap, ((i + 1) / 24) * TAU - gap), 'stroke-width': w });
      seg.style.opacity = hist[i] ? String(0.22 + 0.78 * v) : '';
      if (opts.animate) seg.style.transitionDelay = `${i * 12}ms`;
      segs.append(seg);
    }
    svg.append(segs);
    // today ring
    const r2 = R - w / 2 - 2.5;
    if (s >= 40) {
      for (let i = 0; i < 24; i++) if (today[i]) svg.append(h('svg:path', { class: 'pd-today', d: arc(c, r2, (i / 24) * TAU + gap, ((i + 1) / 24) * TAU - gap) }));
    }
    // quarter ticks (00 · 06 · 12 · 18)
    if (s >= 56) for (let q = 0; q < 4; q++) { const [x0, y0] = pt(c, R + w / 2 + 0.5, q * TAU / 4), [x1, y1] = pt(c, R - w / 2 - 0.5, q * TAU / 4); svg.append(h('svg:line', { class: 'pd-tick', x1: x0, y1: y0, x2: x1, y2: y1 })); }
    // centre icon
    const inner = Math.max(12, Math.round(2 * (r2 - 3)));
    const icon = Z.glyph('default', Z.monogram(p.name), Z.hueOf(p.key), inner, { x: (s - inner) / 2, y: (s - inner) / 2, class: 'glyph pd-icon' });
    svg.append(icon);
    // the hand: a short needle across the ring, rotated around the centre
    const hand = h('svg:g', { class: 'pd-hand' }, h('svg:line', { x1: c, y1: c - r2 + 1, x2: c, y2: 1 }), h('svg:circle', { cx: c, cy: 1.5 + w / 2, r: Math.max(1.6, w * 0.38) }));
    const setHand = () => { hand.style.transform = `rotate(${(hourAngle() * 180 / Math.PI).toFixed(2)}deg)`; };
    if (opts.animate && !reduce()) { hand.style.transform = 'rotate(0deg)'; requestAnimationFrame(() => requestAnimationFrame(() => { svg.classList.remove('drawing'); setHand(); })); } else setHand();
    svg.append(hand);
    // live: a cyan dashed orbit; dirty: an amber dot at 1–2 o'clock
    if (live) svg.append(h('svg:circle', { class: 'pd-live', cx: c, cy: c, r: c - 0.9 }));
    if (dirty) { const [x, y] = pt(c, c - 3.2, TAU * 0.125); svg.append(h('svg:circle', { class: 'pd-dirty', cx: x, cy: y, r: Math.max(2.4, s * 0.055) })); }
    svg.tick = setHand;
    return svg;
  };
  // every dial's hand follows the clock
  setInterval(() => { for (const d of document.querySelectorAll('.pdial')) if (d.tick) d.tick(); }, 60e3);

  // ───────────── helpers ─────────────
  const ORIGIN = { local: 'This Mac', volume: 'Drive', github: 'GitHub', gdrive: 'Google Drive', onedrive: 'OneDrive', icloud: 'iCloud', dropbox: 'Dropbox', notion: 'Notion' };
  const KIND = { code: ['local', 'volume', 'github'], files: ['gdrive', 'onedrive', 'icloud', 'dropbox'], notion: ['notion'] };
  const agoOr = (t, none) => (t ? Z.ago(t) : none);

  // ───────────── the carousel ─────────────
  /**
   * new Z.ProjectCarousel(host) — projects to work on, most recently active
   * first. Click a side card, drag, scroll, or use ‹ › to turn it; the front
   * card shows the details and the actions for that project.
   */
  Z.ProjectCarousel = class ProjectCarousel {
    constructor(host, opts = {}) {
      this.host = host; this.i = 0; this.kind = 'code'; this.items = []; this.cards = [];
      this.drag = null; this.wheelAcc = 0; this.wheelT = 0; this.instant = false;
      this.root = h('div', { class: 'pc', 'data-c': 'ProjectCarousel', tabindex: '0', role: 'region', 'aria-roledescription': 'carousel', 'aria-label': 'Projects to work on' });
      this.stage = h('div', { class: 'pc-stage' });
      this.strip = h('div', { class: 'pc-strip', role: 'tablist', 'aria-label': 'All projects' });
      this.count = h('span', { class: 'pc-count mono small muted' });
      const nav = (d, label) => h('button', { class: 'chip pc-nav', type: 'button', 'aria-label': label, text: d < 0 ? '‹' : '›', onclick: () => this.go(this.i + d) });
      this.filters = h('div', { class: 'pc-filters', role: 'group', 'aria-label': 'Show' }, ...[['code', 'Code'], ['files', 'Drive folders'], ['notion', 'Notion'], ['all', 'All']].map(([k, label]) =>
        h('button', { class: 'chip', type: 'button', 'data-k': k, 'aria-pressed': String(k === this.kind), text: label, onclick: () => this.setKind(k) })));
      // the bar (filters · count · ‹ ›) can live in the panel header to save height
      const bar = opts.bar || h('div', { class: 'pc-bar' });
      bar.classList.add('pc-bar');
      bar.append(this.filters, h('span', { class: 'grow' }), this.count, nav(-1, 'Previous project'), nav(1, 'Next project'));
      this.root.append(opts.bar ? null : bar, this.stage, this.strip);
      host.replaceChildren(this.root);
      this.bind();
      this.unsub = () => { if (!this.root.isConnected && this.mounted) return false; this.maybeRefresh(); };
      S.subs.add(this.unsub);
      S.start();
      if (S.data) this.refresh();
      this.mounted = true;
    }

    setKind(k) {
      this.kind = k; this.i = 0;
      for (const b of this.filters.children) b.setAttribute('aria-pressed', String(b.dataset.k === k));
      this.refresh(true);
    }

    list() {
      const ps = (S.data && S.data.projects) || [];
      const keep = this.kind === 'all' ? ps : ps.filter((p) => KIND[this.kind].includes(p.origin));
      // "to work on": live first, then uncommitted changes, then most recent
      const score = (p) => ((S.liveOf(p) || {}).live ? 4e12 : 0) + (/uncommitted/.test(p.note) ? 2e12 : 0) + (p.last || 0);
      return keep.slice().sort((a, b) => score(b) - score(a));
    }

    /** Re-render only when the scan or the live set changed (keeps the front dial from replaying). */
    maybeRefresh() {
      const sig = `${(S.data && S.data.at) || 0}|${this.kind}|` + this.list().map((p) => p.key + ((S.liveOf(p) || {}).live ? '*' : '')).join(',');
      if (sig !== this.sig) this.refresh();
    }

    refresh(reset) {
      this.sig = `${(S.data && S.data.at) || 0}|${this.kind}|` + this.list().map((p) => p.key + ((S.liveOf(p) || {}).live ? '*' : '')).join(',');
      const keepKey = !reset && this.items[this.i] ? this.items[this.i].key : null;
      this.items = this.list();
      if (keepKey) { const j = this.items.findIndex((p) => p.key === keepKey); if (j >= 0) this.i = j; }
      this.i = Math.max(0, Math.min(this.i, this.items.length - 1));
      if (!this.items.length) {
        const d = S.data;
        this.stage.replaceChildren(Z.empty(!d || d.loading ? 'Looking for your projects (git repos, GitHub, Drive, Notion)…' : 'No projects of this kind found.'));
        this.strip.replaceChildren(); this.count.textContent = ''; this.cards = [];
        return;
      }
      this.cards = this.items.map((p, k) => this.card(p, k));
      this.stage.replaceChildren(...this.cards);
      this.strip.replaceChildren(...this.items.map((p, k) => {
        const b = h('button', { class: 'pc-thumb', type: 'button', role: 'tab', 'aria-label': p.name, title: `${p.name} · ${ORIGIN[p.origin] || p.origin} · ${agoOr(p.last, 'no activity')}`, onclick: () => this.go(k) });
        b.append(Z.projectDial(p, { size: 24 }));
        return b;
      }));
      this.layout(true);
    }

    card(p, k) {
      const el = h('div', { class: 'pc-card', 'data-k': String(k), role: 'group', 'aria-roledescription': 'slide', 'aria-label': p.name });
      el.addEventListener('click', (e) => { if (this.dragMoved) return; if (k !== this.i) { e.preventDefault(); this.go(k); } });
      el.append(h('div', { class: 'pc-dial' }), h('div', { class: 'pc-name', text: p.name }), h('div', { class: 'pc-sub muted small', title: p.path || p.url || '', text: `${ORIGIN[p.origin] || p.origin} · ${agoOr(p.last, 'quiet')}` }), h('div', { class: 'pc-detail' }));
      return el;
    }

    /** Fill the front card: big animated dial, facts, actions. Side cards: small static dial. */
    dress(el, p, front) {
      const dialHost = el.querySelector('.pc-dial');
      const want = front ? 'big' : 'small';
      if (dialHost.dataset.v !== want) { dialHost.dataset.v = want; dialHost.replaceChildren(Z.projectDial(p, { size: front ? 104 : 76, animate: front })); }
      const det = el.querySelector('.pc-detail');
      if (!front) { det.replaceChildren(); return; }
      const { hist } = S.hours(p.key);
      const lv = S.liveOf(p) || {};
      const facts = [
        lv.run ? h('span', { class: 'st st-running', text: `run #${lv.run.id} running` }) : lv.proc ? h('span', { class: 'st st-running', text: `dev server :${lv.proc.port || '…'}` }) : null,
        /uncommitted/.test(p.note) ? h('span', { class: 'st st-warn', text: p.note }) : null,
      ].filter(Boolean);
      const bz = S.busiest(hist);
      const acts = (S.acts.get(p.key) || []).slice(0, 2);
      const actions = [];
      if (lv.gp) actions.push(h('button', { class: 'chip', type: 'button', text: 'Verify', title: `run the build/test pipeline on ${p.name}`, onclick: (e) => { e.stopPropagation(); Z.verify(lv.gp.id); } }));
      if (lv.gp && (lv.gp.props.tasks || []).includes('dev')) actions.push(h('button', { class: 'chip', type: 'button', text: 'Studio', title: `open ${p.name}'s dev preview in Studio`, onclick: (e) => { e.stopPropagation(); Z.go('studio'); } }));
      if (p.url) actions.push(h('a', { class: 'chip', href: p.url, target: '_blank', rel: 'noopener noreferrer', title: p.url, text: 'GitHub ↗', onclick: (e) => e.stopPropagation() }));
      actions.push(h('button', { class: 'chip', type: 'button', text: 'Plan', title: `plan work on ${p.name} in Calendar`, onclick: (e) => { e.stopPropagation(); Z.go('calendar'); } }));
      det.replaceChildren(
        facts.length ? h('div', { class: 'pc-facts' }, ...facts) : null,
        h('div', { class: 'pc-meta small' },
          p.path ? h('div', { class: 'mono pc-path', title: p.path, text: Z.place(p.path) + (p.branch ? ` · ${p.branch}` : '') }) : null,
          h('div', { class: 'muted pc-path', text: [`${p.events_30d || 0} changes in 30 d`, bz ? `busiest ${bz}` : null].filter(Boolean).join(' · ') })),
        acts.length ? h('ul', { class: 'pc-acts small' }, ...acts.map((a) => h('li', { title: `${a.source} · ${a.who || ''}` }, h('span', { class: 'mono muted', text: Z.ago(a.t) }), ' ', a.title))) : null,
        h('div', { class: 'pc-actions' }, ...actions));
      // crossfade the detail in (the front changed): purpose = preventing a jarring swap
      if (!reduce() && det.animate) det.animate([{ opacity: 0, transform: 'translateY(4px)' }, { opacity: 1, transform: 'none' }], { duration: 200, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' });
    }

    /** Position every card around the front one (f may be fractional while dragging). */
    layout(full, f = this.i) {
      const n = this.items.length;
      this.root.classList.toggle('instant', this.instant || !!this.drag);
      this.cards.forEach((el, k) => {
        const o = k - f, a = Math.abs(o);
        const hidden = a > 3.6;
        el.style.transform = `translate(-50%, -50%) translateX(${(Math.sign(o) * (Math.min(a, 1) * 262 + Math.max(0, a - 1) * 112)).toFixed(1)}px) translateZ(${(-a * 70).toFixed(1)}px) rotateY(${(-Math.max(-1, Math.min(1, o)) * 32).toFixed(1)}deg)`;
        el.style.opacity = hidden ? '0' : String(Math.max(0, 1 - a * 0.2));
        el.style.zIndex = String(100 - Math.round(a * 10));
        el.style.visibility = a > 4.6 ? 'hidden' : '';
        el.style.pointerEvents = hidden ? 'none' : '';
        const front = Math.round(f) === k;
        el.classList.toggle('front', front);
        el.setAttribute('aria-hidden', String(!front));
        if (full || front !== (el.dataset.front === '1')) { el.dataset.front = front ? '1' : '0'; this.dress(el, this.items[k], front); }
      });
      this.count.textContent = n ? `${this.i + 1} / ${n}` : '';
      const thumbs = this.strip.children;
      for (let k = 0; k < thumbs.length; k++) thumbs[k].setAttribute('aria-selected', String(k === this.i));
      const t = thumbs[this.i]; if (t) t.scrollIntoView({ block: 'nearest', inline: 'center', behavior: reduce() || this.instant ? 'auto' : 'smooth' });
    }

    go(k, instant = false) {
      if (!this.items.length) return;
      const n = this.items.length;
      this.i = ((k % n) + n) % n;
      this.instant = instant;
      this.layout(false);
      this.instant = false;
      Z.track('reach', 'control/projects-carousel');
    }

    bind() {
      // keyboard: no animation (keyboard actions repeat; they should feel instant)
      this.root.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowLeft') { e.preventDefault(); this.go(this.i - 1, true); }
        else if (e.key === 'ArrowRight') { e.preventDefault(); this.go(this.i + 1, true); }
        else if (e.key === 'Home') { e.preventDefault(); this.go(0, true); }
        else if (e.key === 'End') { e.preventDefault(); this.go(this.items.length - 1, true); }
      });
      // wheel / trackpad: one card per notch, horizontal or vertical
      this.stage.addEventListener('wheel', (e) => {
        const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
        if (!d) return;
        e.preventDefault();
        this.wheelAcc += d;
        const now = performance.now();
        if (Math.abs(this.wheelAcc) > 40 && now - this.wheelT > 90) { this.go(this.i + Math.sign(this.wheelAcc)); this.wheelAcc = 0; this.wheelT = now; }
      }, { passive: false });
      // drag: the carousel follows the pointer, then settles with the flick's velocity
      this.stage.addEventListener('pointerdown', (e) => {
        if (e.button !== 0 || e.target.closest('a, button')) return;
        this.drag = { x: e.clientX, t: performance.now(), lastX: e.clientX, lastT: performance.now(), v: 0, from: this.i };
        this.dragMoved = false;
        this.stage.setPointerCapture(e.pointerId);
      });
      this.stage.addEventListener('pointermove', (e) => {
        const d = this.drag; if (!d) return;
        const dx = e.clientX - d.x;
        if (Math.abs(dx) > 4) this.dragMoved = true;
        const now = performance.now();
        d.v = (e.clientX - d.lastX) / Math.max(1, now - d.lastT); d.lastX = e.clientX; d.lastT = now;
        const n = this.items.length;
        let f = d.from - dx / 150;
        if (f < 0) f = f * 0.35; else if (f > n - 1) f = n - 1 + (f - (n - 1)) * 0.35; // friction at the ends
        this.layout(false, f);
      });
      const end = () => {
        const d = this.drag; if (!d) return;
        this.drag = null;
        const dx = d.lastX - d.x;
        const flick = Math.abs(d.v) > 0.45 ? -Math.sign(d.v) : 0; // px/ms
        const k = Math.round(d.from - dx / 150) + (Math.round(d.from - dx / 150) === d.from ? flick : 0);
        this.go(Math.max(0, Math.min(this.items.length - 1, k)));
        setTimeout(() => { this.dragMoved = false; }, 0);
      };
      this.stage.addEventListener('pointerup', end);
      this.stage.addEventListener('pointercancel', end);
    }

    destroy() { S.subs.delete(this.unsub); this.host.replaceChildren(); }
  };

  // keep the live rings honest as runs start and stop
  Z.hooks.push((o, changed) => { if (changed && S.data) for (const fn of [...S.subs]) { try { if (fn(S.data) === false) S.subs.delete(fn); } catch (e) { console.error(e); } } });
})();
