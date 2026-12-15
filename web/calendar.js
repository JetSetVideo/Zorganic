// Calendar: WHO (agent / sub-agent) does WHAT, WHEN, with WHICH MODEL and WHY.
//   Z.Timeline      reusable rows × time grid: drag-pan + pinch/⌘-scroll zoom on time
//                   (Z.panzoom, x axis; vertical scroll moves rows), ticks that adapt
//                   to zoom, weekend/night shading, a live NOW line, status bars,
//                   drag-to-plan, plan move/resize, hover W-card tooltips.
//   Z.miniTimeline  compact read-only "Next 12 h" strip other views can embed.
//   view 'calendar' rows = swarm personas by discipline + the native crew tree.
'use strict';
(() => {
  const { h } = Z;
  const MIN = 60, HOUR = 3600, DAY = 86400;
  const BASE = DAY;                                   // span shown at zoom k = 1
  const KMIN = 0.012, KMAX = 64;                      // ≈ 80 days … ≈ 20 min across
  const MAXW = 62 * DAY - 120;                        // server window limit
  const RANGES = [['6h', 6 * HOUR], ['1d', DAY], ['3d', 3 * DAY], ['1w', 7 * DAY]];
  const STEPS = [5 * MIN, 10 * MIN, 15 * MIN, 30 * MIN, HOUR, 2 * HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR, DAY, 2 * DAY, 7 * DAY];
  const DISC = [['build', 'Build'], ['quality', 'Quality'], ['design', 'Design'], ['intelligence', 'Intelligence'], ['infra', 'Infra']];
  const MODEL_NONE = 'none — runs commands only';
  // Plan-editing knobs (owner style: constants here, passed into functions as params).
  const SNAP_MIN = 15;                                 // every drag/resize snaps to this
  const MIN_PLAN_MIN = 15;                             // shortest block a resize allows
  const MAX_PLAN_MIN = 24 * 60;                        // longest block (server limit)
  const NEW_BLOCK_MIN = 60;                            // agent dropped on the grid → 1 h block
  const DRAG_PX = 4;                                   // movement before a press becomes a drag
  const PX_PER_HOUR_DEFAULT = 1000 / 24;               // k = 1 → BASE (1 day) spans 1000 px
  const PLAN_COLORS = { sat: 62, light: 56, alpha: 0.9 }; // agent colour on plan blocks
  const MAX_FOLDERS = 12;
  const DROP_LENS = [15, 30, 60, 120, 240];              // palette block-length presets (min)                              // mirrors schedule::MAX_FOLDERS
  // ── small pure time↔px maths ──
  const secsToPx = (secs, pxPerSec) => secs * pxPerSec;
  const pxToSecs = (px, pxPerSec) => px / pxPerSec;
  const snapTime = (t, snapSecs) => Math.round(t / snapSecs) * snapSecs;
  const clampNum = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
  /** Move [s0,e0] by dt seconds, start snapped; duration kept. */
  const moveSpan = (s0, e0, dt, snapSecs) => { const ns = snapTime(s0 + dt, snapSecs); return [ns, ns + (e0 - s0)]; };
  /** Drag one edge ('l' | 'r') by dt seconds; snapped, duration clamped to [minSecs, maxSecs]. */
  const resizeSpan = (s0, e0, dt, edge, snapSecs, minSecs, maxSecs) => (edge === 'l'
    ? [clampNum(snapTime(s0 + dt, snapSecs), e0 - maxSecs, e0 - minSecs), e0]
    : [s0, clampNum(snapTime(e0 + dt, snapSecs), s0 + minSecs, s0 + maxSecs)]);
  const spanMinutes = (a, b, minMin, maxMin) => clampNum(Math.round((b - a) / 60), minMin, maxMin);
  const agentColor = (hue, c) => `hsl(${hue} ${c.sat}% ${c.light}% / ${c.alpha})`;
  /** When does the block pop out: "in 2 h 5 min" · "running · 20 min left" · "ended 1 h ago". */
  const popText = (start, end, now) => (start > now ? '⏱ in ' + durOf(start - now) : end > now ? '▶ ' + durOf(end - now) + ' left' : '✓ ended ' + durOf(now - end) + ' ago');
  const folderLabel = (f) => String(f).replace(/\/+$/, '').split('/').pop() || f;
  const KIND = { run_step: 'Pipeline step', order: 'Standing order', plan: 'Plan' };
  const CHIP = { done: 'ok', running: 'running', planned: 'pending', failed: 'error', skipped: 'skipped', denied: 'denied', 'done?': 'info', 'running?': 'pending' };
  const WORD = { done: '✓ done', running: '▶ running', planned: '… planned', failed: '✕ failed', skipped: '↷ skipped', denied: '⊘ denied', 'done?': '? time passed', 'running?': '? due now' };
  const SYM = { done: '✓ ', running: '▶ ', failed: '✕ ', skipped: '↷ ', denied: '⊘ ', 'done?': '? ', 'running?': '? ' };
  const LEGEND = [['tlc-done', 'done'], ['tlc-running', 'running'], ['tlc-planned', 'planned'], ['tlc-planned est', '≈ estimated'], ['tlc-failed', 'failed'], ['tlc-skipped', 'skipped / denied'], ['tlc-planned k-plan', 'plan', 'plan'], ['tlc-planned k-order', 'order', 'order']];

  const LS = (k, v) => {
    try { if (v === undefined) return localStorage.getItem('zorganic.cal.' + k); localStorage.setItem('zorganic.cal.' + k, v); } catch (e) { /* storage disabled */ }
    return null;
  };
  const pad = (n) => String(n).padStart(2, '0');
  const hm = (t) => { const d = new Date(t * 1000); return pad(d.getHours()) + ':' + pad(d.getMinutes()); };
  const dayLabel = (t) => new Date(t * 1000).toLocaleDateString('en-GB', { weekday: 'short', day: '2-digit', month: 'short' });
  const sameDay = (a, b) => new Date(a * 1000).toDateString() === new Date(b * 1000).toDateString();
  const dur = (s) => {
    s = Math.max(0, Math.round(s));
    if (s < 60) return s + ' s';
    const m = Math.round(s / 60); if (m < 60) return m + ' min';
    const hh = Math.floor(m / 60), mm = m % 60;
    return hh < 48 ? hh + ' h' + (mm ? ' ' + mm + ' min' : '') : Math.round(hh / 2.4) / 10 + ' d';
  };
  const durOf = (s) => dur(s);
  const rel = (t, now) => { const d = t - now; return Math.abs(d) < 60 ? 'now' : d > 0 ? 'in ' + dur(d) : dur(-d) + ' ago'; };
  const whenText = (it, now) => {
    const end = it.status === 'running' ? Math.max(it.end, now) : it.end;
    const span = `${sameDay(it.start, now) ? 'today' : dayLabel(it.start)} ${hm(it.start)}–${sameDay(it.start, end) ? '' : dayLabel(end) + ' '}${hm(end)} · ${dur(end - it.start)}`;
    const r = it.start > now ? 'starts ' + rel(it.start, now) : end < now ? 'ended ' + rel(end, now) : it.status === 'running' ? 'running for ' + dur(now - it.start) : 'in its window now';
    return span + ' · ' + r;
  };
  const keyOf = (it) => it.source + '|' + it.agent;
  const planId = (it) => { const m = /plan #(\d+)/.exec(it.source || ''); return m ? Number(m[1]) : 0; };
  const runOf = (it) => { const m = /run #(\d+)/.exec(it.source || ''); return m ? Number(m[1]) : 0; };
  const stCls = (s) => String(s || 'planned').replace('?', '-q');
  const shortModel = (m) => (m === MODEL_NONE ? 'no LLM' : String(m || '—').split(' · ').pop());
  const toLocalInput = (t) => { const d = new Date(t * 1000); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const fromLocalInput = (s) => { const t = Date.parse(s); return isNaN(t) ? null : t / 1000; };
  const chip = (st) => h('span', { class: 'st st-' + (CHIP[st] || 'info'), text: WORD[st] || st });
  const icon = (kind) => {
    const a = { class: 'tl-ico', viewBox: '0 0 12 12', width: 11, height: 11, 'aria-hidden': 'true' };
    if (kind === 'plan') return h('svg:svg', a, h('svg:circle', { cx: 6, cy: 4.3, r: 2.8, class: 'tl-ico-fill' }), h('svg:path', { d: 'M6 7.1 V11.6' }));
    if (kind === 'order') return h('svg:svg', a, h('svg:circle', { cx: 6, cy: 6, r: 4.8 }), h('svg:path', { d: 'M6 3.2 V6 L8.1 7.4' }));
    return null;
  };

  // ───────────────────────────── Z.Timeline ─────────────────────────────
  // rows:  [{key, kind:'group'|'agent', id?, ids:[agentIds], label?, compact?}]
  // items: schedule items ({agent, kind, title, start, end, status, estimated, …})
  // Time mapping follows Z.panzoom's (x, k): world w = (t−origin)·pps1 + labelW and
  // root-x = x + w·k, so zooming at the cursor keeps the time under it fixed.
  class Timeline {
    constructor(host, opts = {}) {
      const o = this.o = Object.assign({ rows: [], items: [], labelW: 300, rowH: 44, groupH: 30, nav: true, readOnly: false, mode: 'plan', compact: false }, opts);
      this.skew = o.now != null ? o.now - Date.now() / 1000 : 0;
      this.origin = o.from != null ? o.from : this.now() - 6 * HOUR;
      this.pps1 = secsToPx(PX_PER_HOUR_DEFAULT, 1) / HOUR;            // px per second at k = 1
      this.st = { x: 0, y: 0, k: 1 };
      this.W = 800; this.rowEls = new Map(); this.selKey = null; this.busy = false; this.dirty = false;
      this.lock = null; this.raf = 0; this.live = []; this.ghosts = new Set(); this.flashUntil = 0;
      this.axis = h('div', { class: 'tl-axis', 'data-c': 'Timeline/Axis', title: 'WHEN — drag to move in time · pinch or ⌘/ctrl+scroll to zoom · double-click zooms in' });
      this.corner = h('div', { class: 'tl-corner' }, o.corner || null);
      this.bg = h('div', { class: 'tl-bg', 'aria-hidden': 'true' });
      this.nowEl = h('div', { class: 'tl-now' });
      this.nowLbl = h('span', { class: 'tl-now-lbl mono' });
      this.nowAx = h('div', { class: 'tl-now-ax' }, this.nowLbl);
      this.rowsEl = h('div', { class: 'tl-rows', role: 'list' });
      this.scroll = h('div', { class: 'tl-scroll', 'data-c': 'Timeline/Rows' }, this.rowsEl);
      this.hint = h('div', { class: 'tl-hint hidden', 'aria-live': 'polite' });
      this.tip = h('div', { class: 'tl-tip hidden', role: 'tooltip' });
      this.root = h('div', { class: 'tl' + (o.compact ? ' tl-compact' : '') + (o.readOnly ? ' tl-ro' : ''), 'data-c': 'Timeline', tabindex: '0',
        'aria-label': 'Timeline: rows are agents, left to right is time. ← → move, + − zoom, T jumps to now.' },
      h('div', { class: 'tl-top' }, this.corner, this.axis), this.scroll, this.hint, this.tip);
      this.root.style.setProperty('--tl-label-w', o.labelW + 'px');
      this.root.style.setProperty('--tl-row-h', o.rowH + 'px');
      this.setMode(o.mode);
      host.append(this.root);
      if (o.nav) {
        this.pz = Z.panzoom(this.root, {
          axis: 'x', min: KMIN, max: KMAX,
          ignore: 'button, input, select, textarea, a, [data-no-pan], .tl-label, .tl-movable, .tl-tip',
          dragTarget: (e) => this.canPan(e), onChange: (s) => this.onPZ(s),
        });
        this.ctl = Z.zoomControl(this.pz, this.root);
        // vertical wheel scrolls rows; horizontal swipe and ⌘/ctrl/pinch go to panzoom
        this.onWheel = (e) => {
          if (e.ctrlKey || e.metaKey || Math.abs(e.deltaY) <= Math.abs(e.deltaX) || e.target.closest('[data-own-wheel]')) return;
          e.preventDefault(); e.stopImmediatePropagation(); this.scroll.scrollTop += e.deltaY; this.hideTip();
        };
        this.root.addEventListener('wheel', this.onWheel, { capture: true, passive: false });
        this.onKey = (e) => this.key(e);
        document.addEventListener('keydown', this.onKey);
      }
      this.root.addEventListener('dblclick', () => clearTimeout(this.flashT));
      this.ro = new ResizeObserver(() => {
        const w = this.axis.clientWidth;
        if (w > 0 && Math.abs(w - this.W) > 1) { this.W = w; if (this.lock) this.setRange(this.lock[0], this.lock[1]); else this.schedule(); }
      });
      this.ro.observe(this.root);
      this.tickT = setInterval(() => { if (!document.hidden) this.tickNow(); }, 1000);
      this.setRange(o.from != null ? o.from : this.now() - 6 * HOUR, o.to != null ? o.to : this.now() + 18 * HOUR);
      this.renderRows();
    }

    // ── time mapping ──
    now() { return Date.now() / 1000 + this.skew; }
    pps() { return this.st.k * this.pps1; }
    xOf(t) { const L = this.o.labelW; return ((t - this.origin) * this.pps1 + L) * this.st.k + this.st.x - L; }
    tOf(gx) { const L = this.o.labelW; return this.origin + ((L + gx - this.st.x) / this.st.k - L) / this.pps1; }
    range() { return [this.tOf(0), this.tOf(this.W)]; }
    setRange(a, b) {
      if (!(b > a)) return;
      const L = this.o.labelW;
      const k = Math.max(KMIN, Math.min(KMAX, this.W / (b - a) / this.pps1));
      const x = L - ((a - this.origin) * this.pps1 + L) * k;
      this.lock = [a, b];
      if (this.pz) { this.setting = true; this.pz.set(x, 0, k); this.setting = false; } else { this.st = { x, y: 0, k }; this.schedule(); }
    }
    pan(f) { const [a, b] = this.range(), d = (b - a) * f; this.setRange(a + d, b + d); }
    zoom(f) { if (this.pz) this.pz.zoomAt(this.o.labelW + this.W / 2, 0, f); }
    span(s) { const n = this.now(); this.setRange(n - s / 4, n + s * 3 / 4); }
    today() { const [a, b] = this.range(); this.span(b - a); }
    snapStep() { return (this.o.snapMin || SNAP_MIN) * MIN; }
    snap(t) { return snapTime(t, this.snapStep()); }

    onPZ(s) {
      this.st = s;
      if (!this.setting) this.lock = null;
      if (this.ctl) this.ctl.update(s);
      this.hideTip(); this.schedule();
      if (this.o.onRange) this.o.onRange(this.range());
    }
    setMode(m) {
      this.mode = m === 'pan' ? 'pan' : 'plan';
      const can = !this.o.readOnly && !!this.o.onPlan;
      this.root.classList.toggle('mode-plan', can && this.mode === 'plan');
      this.root.classList.toggle('mode-pan', !can || this.mode === 'pan');
    }
    wantPlan(e) { return (this.mode === 'plan') !== !!e.shiftKey; }
    canPan(e) {
      const t = e.target;
      if (t.closest('.tl-axis, .tl-corner')) return true;
      const lane = t.closest('.tl-lane');
      if (!lane || t.closest('.tl-bar')) return true;          // movable bars are in `ignore`
      const re = lane._re;
      if (!re || re.row.kind !== 'agent' || this.o.readOnly || !this.o.onPlan) return true;
      return !this.wantPlan(e);
    }
    key(e) {
      if (e.metaKey || e.ctrlKey || e.altKey || e.target.closest('input, textarea, select, [contenteditable]')) return;
      const hover = this.root.matches(':hover'), focus = this.root.contains(document.activeElement);
      if (!hover && !focus) return;
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); this.pan(e.key === 'ArrowLeft' ? -0.25 : 0.25); }
      else if (!hover && (e.key === '+' || e.key === '=')) this.zoom(1.25);      // on hover panzoom handles +/−
      else if (!hover && e.key === '-') this.zoom(0.8);
      else if (e.key === 't' || e.key === 'T') this.today();
    }

    // ── data ──
    setData(d = {}) {
      if (d.now != null) this.skew = d.now - Date.now() / 1000;
      if (d.rows) this.o.rows = d.rows;
      if (d.items) this.o.items = d.items;
      if (this.busy) { this.dirty = true; return; }
      this.renderRows();
    }
    renderRows() {
      const { rows, items } = this.o;
      const by = new Map();
      for (const it of items) { if (!by.has(it.agent)) by.set(it.agent, []); by.get(it.agent).push(it); }
      const seen = new Set(), order = [];
      this.live = [];
      for (const r of rows) {
        const re = this.rowEls.get(r.key) || this.makeRow(r);
        re.row = r; seen.add(r.key); order.push(re.el);
        const group = r.kind === 'group';
        re.el.className = 'tl-row ' + (group ? 'group' : 'agent') + (r.collapsed ? ' collapsed' : '') + (r.depth ? ' sub' : '');
        re.el.style.height = (group ? this.o.groupH : this.o.rowH) + 'px';
        const sig = this.o.labelSig ? this.o.labelSig(r) : r.key + '|' + (r.label || '');
        if (re.sig !== sig) { re.sig = sig; re.label.replaceChildren(this.o.label ? this.o.label(r) : h('span', { class: 'tl-lbl-text', text: r.label || r.key })); }
        const its = [];
        for (const id of r.ids || []) for (const it of by.get(id) || []) its.push(it);
        its.sort((a, b) => a.start - b.start);
        this.syncBars(re, its, group || !!r.compact);
      }
      for (const [k, re] of this.rowEls) if (!seen.has(k)) { re.el.remove(); this.rowEls.delete(k); }
      const cur = [...this.rowsEl.children].filter((c) => c.classList.contains('tl-row'));
      if (cur.length !== order.length || cur.some((c, i) => c !== order[i])) this.rowsEl.replaceChildren(this.bg, ...order);
      else if (!this.bg.parentNode) this.rowsEl.prepend(this.bg);
      if (!rows.length) {
        if (!this.emptyEl) this.emptyEl = h('div', { class: 'tl-empty' });
        const t = typeof this.o.emptyText === 'function' ? this.o.emptyText() : (this.o.emptyText || 'Nothing to show.');
        this.emptyEl.replaceChildren(t);
        this.rowsEl.append(this.emptyEl);
      } else if (this.emptyEl) this.emptyEl.remove();
      this.paint();
    }
    makeRow(r) {
      const label = h('div', { class: 'tl-label' });
      const lane = h('div', { class: 'tl-lane' });
      const el = h('div', { class: 'tl-row', role: 'listitem' }, label, lane);
      const re = { el, label, lane, bars: new Map(), row: r, sig: null };
      lane._re = re;
      lane.addEventListener('pointerdown', (e) => this.laneDown(e, re));
      this.rowEls.set(r.key, re);
      return re;
    }
    syncBars(re, its, compact) {
      const H = compact ? this.o.groupH : this.o.rowH;
      const ends = [];                                    // greedy tracks (≤ 3) keep overlaps visible
      for (const it of its) {
        let t = ends.findIndex((e) => e <= it.start);
        if (t < 0) { if (ends.length < 3) { t = ends.length; ends.push(0); } else t = ends.indexOf(Math.min(...ends)); }
        ends[t] = Math.max(ends[t], it.end); it._track = t;
      }
      const n = Math.max(1, ends.length), padY = this.o.compact ? 3 : 6, gap = 2;
      const bh = compact ? 6 : Math.max(8, Math.floor((H - padY * 2 - gap * (n - 1)) / n));
      const keep = new Set();
      for (const it of its) {
        const key = keyOf(it); keep.add(key);
        let b = re.bars.get(key);
        if (!b) { b = this.makeBar(); re.bars.set(key, b); re.lane.append(b); }
        b._it = it;
        const movable = !compact && !this.o.readOnly && !!this.o.onMove && it.kind === 'plan';
        b.className = 'tl-bar tlc-' + stCls(it.status) + ' k-' + it.kind + (it.estimated ? ' est' : '') + (compact ? ' tl-mark' : '') + (movable ? ' tl-movable' : '') + (key === this.selKey ? ' sel' : '');
        b.style.top = (compact ? Math.round((H - bh) / 2) : padY + it._track * (bh + gap)) + 'px';
        b.style.height = bh + 'px';
        const text = (it.estimated ? '≈ ' : '') + (SYM[it.status] || '') + it.title;
        const extra = !compact && it.kind === 'plan' && this.o.barInfo ? this.o.barInfo(it) : null;
        const pop = extra ? popText(it.start, it.end, this.now()) : '';
        const sig = compact ? '' : text + '|' + movable + '|' + it.kind + '|' + pop + '|' + (extra ? extra.agentName + extra.folders.join('\u0001') : '');
        if (extra) { b.style.setProperty('--agent-c', agentColor(extra.hue, this.o.planColors || PLAN_COLORS)); b.classList.add('k-plan-rich'); }
        if (b._sig !== sig) {
          b._sig = sig;
          const grip = (edge) => h('span', { class: 'tl-grip ' + edge, 'data-edge': edge, title: edge === 'l' ? 'drag to change the start' : 'drag to change the end' });
          b.replaceChildren(compact ? null : icon(it.kind),
            compact ? null : extra
              ? h('span', { class: 'tl-bar-body' },
                h('span', { class: 'tl-bar-l1' }, h('span', { class: 'tl-bar-t', text }), h('span', { class: 'tl-bar-pop mono', text: pop })),
                h('span', { class: 'tl-bar-l2' }, h('span', { class: 'tl-bar-who', text: extra.agentName }), extra.folders.length ? extra.folders.map((f) => h('span', { class: 'tl-fchip', title: f, text: '📁 ' + folderLabel(f) })) : h('span', { class: 'tl-fchip none', text: 'no folders' })))
              : h('span', { class: 'tl-bar-t', text }),
            movable ? grip('l') : null, movable ? grip('r') : null);
        }
        const who = this.o.who ? this.o.who(it.agent).name : it.agent;
        b.setAttribute('aria-label', `${WORD[it.status] || it.status} · ${who} · ${it.title} · ${hm(it.start)}–${hm(it.end)}`);
        if (it.status === 'running') this.live.push(b);
      }
      for (const [k, b] of re.bars) if (!keep.has(k)) { b.remove(); re.bars.delete(k); }
    }
    makeBar() {
      const b = h('div', { class: 'tl-bar', tabindex: '0', role: 'button' });
      b.addEventListener('pointerenter', (e) => this.showTip(b._it, e));
      b.addEventListener('pointermove', (e) => { if (!this.busy) this.showTip(b._it, e); });
      b.addEventListener('pointerleave', () => { if (!this.busy) this.hideTip(); });
      b.addEventListener('pointerdown', (e) => this.barDown(e, b));
      b.addEventListener('click', (e) => { e.stopPropagation(); if (this.justDragged) { this.justDragged = false; return; } this.select(b._it); });
      b.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); this.select(b._it); } });
      b.addEventListener('focus', () => { const r = b.getBoundingClientRect(); this.showTip(b._it, { clientX: r.left, clientY: r.bottom }); });
      b.addEventListener('blur', () => this.hideTip());
      return b;
    }
    select(it) { this.mark(it ? keyOf(it) : null); this.hideTip(); if (it && this.o.onSelect) this.o.onSelect(it); }
    mark(key) { this.selKey = key; for (const re of this.rowEls.values()) for (const [k, b] of re.bars) b.classList.toggle('sel', k === key); }
    reveal(key, it) {
      const [a, b] = this.range();
      if (it && (it.end < a || it.start > b)) { const s = b - a, m = it.start + Math.min(it.end - it.start, s / 2) / 2; this.setRange(m - s / 3, m + s * 2 / 3); }
      for (const re of this.rowEls.values()) {
        const bar = re.bars.get(key); if (!bar) continue;
        re.el.scrollIntoView({ block: 'nearest' });
        bar.classList.add('flash'); setTimeout(() => bar.classList.remove('flash'), 1400);
        break;
      }
    }

    // ── pointer: move / resize plans ──
    barDown(e, b) {
      const it = b._it;
      if (e.button !== 0 || !b.classList.contains('tl-movable')) return;
      e.stopPropagation(); e.preventDefault();
      const g = e.target.closest('.tl-grip'), edge = g ? g.dataset.edge : null;
      const x0 = e.clientX, s0 = it.start, e0 = it.end, snapS = this.snapStep();
      const minS = (this.o.minPlanMin || MIN_PLAN_MIN) * MIN, maxS = (this.o.maxPlanMin || MAX_PLAN_MIN) * MIN;
      let ns = s0, ne = e0, moved = false, ghost = null;
      try { b.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      const move = (ev) => {
        const dx = ev.clientX - x0;
        if (!moved && Math.abs(dx) < DRAG_PX) return;
        if (!moved) {                                   // ghost marks where the block was
          moved = true; this.busy = true; b.classList.add('dragging');
          ghost = h('div', { class: 'tl-ghost tl-ghost-orig', style: `top:${b.style.top};height:${b.style.height};bottom:auto` });
          ghost._a = s0; ghost._b = e0; b.parentNode.insertBefore(ghost, b); this.ghosts.add(ghost); this.placeBar(ghost, s0, e0);
        }
        const dt = pxToSecs(dx, this.pps());
        [ns, ne] = edge ? resizeSpan(s0, e0, dt, edge, snapS, minS, maxS) : moveSpan(s0, e0, dt, snapS);
        this.placeBar(b, ns, ne);
        b.dataset.drag = `${hm(ns)}–${hm(ne)}`;
        this.showTip(Object.assign({}, it, { start: ns, end: ne }), ev, `${dayLabel(ns)} ${hm(ns)}–${hm(ne)} · ${dur(ne - ns)} — release to ${edge ? 'set the duration' : 'move it here'} · Esc cancels`);
      };
      const finish = (cancel) => {
        b.removeEventListener('pointermove', move); b.removeEventListener('pointerup', up); b.removeEventListener('pointercancel', cx);
        document.removeEventListener('keydown', esc, true);
        try { b.releasePointerCapture(e.pointerId); } catch (err) { /* already released */ }
        b.classList.remove('dragging'); delete b.dataset.drag; this.busy = false;
        if (ghost) { ghost.remove(); this.ghosts.delete(ghost); }
        if (moved) {
          this.justDragged = true; setTimeout(() => { this.justDragged = false; }, 350);
          this.hideTip();
          if (cancel) this.placeBar(b, s0, e0);
          else if (ns !== s0 || ne !== e0) {
            it.start = ns; it.end = ne;
            this.o.onMove(it, { start: Math.round(ns), minutes: spanMinutes(ns, ne, 1, MAX_PLAN_MIN) });
          }
        }
        if (this.dirty) { this.dirty = false; this.renderRows(); }
      };
      const up = () => finish(false), cx = () => finish(true);
      const esc = (ev) => { if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); finish(true); } };
      b.addEventListener('pointermove', move); b.addEventListener('pointerup', up); b.addEventListener('pointercancel', cx);
      document.addEventListener('keydown', esc, true);
    }
    // ── agent label dragged onto the grid → new block in that agent's row ──
    agentDrag(e, agentId, onDrop, minutes, meta = {}) {
      if (e.button !== 0 || this.o.readOnly) return;
      e.preventDefault(); e.stopPropagation();
      const snapM = this.o.snapMin || SNAP_MIN, lo = this.o.minPlanMin || MIN_PLAN_MIN, hi = this.o.maxPlanMin || MAX_PLAN_MIN;
      const re = [...this.rowEls.values()].find((r) => r.row.kind === 'agent' && r.row.id === agentId);
      if (!re) return;
      const name = this.o.who ? this.o.who(agentId).name : agentId, col = meta.color || 'var(--fg)';
      const ghost = h('div', { class: 'tl-ghost tl-ghost-new' }), float = h('div', { class: 'tl-agent-float' });
      ghost.style.setProperty('--ag', col); float.style.setProperty('--ag', col);
      document.body.append(float);
      let t = null, moved = false, mins = minutes, last = e;
      const src = e.currentTarget;
      try { src.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      const where = meta.where ? ' · ' + meta.where : '';
      const paintG = () => {
        const span = mins * MIN;
        float.replaceChildren(h('b', { text: name }), ` ${t == null ? 'drop on the timeline' : `${dayLabel(t)} ${hm(t)}–${hm(t + span)}`} · ${dur(span)}${where}`, h('small', { text: 'scroll or ↑ ↓ changes the length · Esc cancels' }));
        if (t == null) return;
        ghost._a = t; ghost._b = t + span; this.placeBar(ghost, t, t + span);
        ghost.replaceChildren(h('span', { class: 'tl-ghost-t', text: `${hm(t)}–${hm(t + span)}` }), h('span', { class: 'tl-ghost-d', text: dur(span) + where }));
      };
      const move = (ev) => {
        last = ev;
        if (!moved && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < DRAG_PX) return;
        moved = true; this.busy = true;
        float.style.left = ev.clientX + 14 + 'px'; float.style.top = ev.clientY + 10 + 'px';
        const box = re.lane.getBoundingClientRect(), gx = ev.clientX - box.left;
        const over = ev.clientX > box.left && ev.clientX < box.right && ev.clientY > this.scroll.getBoundingClientRect().top;
        if (!over) { t = null; ghost.remove(); this.ghosts.delete(ghost); paintG(); return; }
        t = this.snap(this.tOf(gx));
        if (!ghost.isConnected) { re.lane.append(ghost); this.ghosts.add(ghost); re.el.scrollIntoView({ block: 'nearest' }); }
        paintG();
      };
      const resize = (d) => { mins = clampNum(mins + d * snapM, lo, hi); paintG(); };
      const wheel = (ev) => { if (!moved) return; ev.preventDefault(); ev.stopPropagation(); resize(ev.deltaY < 0 ? 1 : -1); };
      const finish = (cancel) => {
        src.removeEventListener('pointermove', move); src.removeEventListener('pointerup', up); src.removeEventListener('pointercancel', cx);
        document.removeEventListener('keydown', esc, true); window.removeEventListener('wheel', wheel, { capture: true });
        ghost.remove(); this.ghosts.delete(ghost); float.remove(); this.busy = false;
        if (!cancel && moved && t != null) { this.justDragged = true; setTimeout(() => { this.justDragged = false; }, 350); onDrop({ agent: agentId, start: Math.round(t), minutes: mins }); }
        if (this.dirty) { this.dirty = false; this.renderRows(); }
      };
      const up = () => finish(false), cx = () => finish(true);
      const esc = (ev) => {
        if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); finish(true); }
        else if (ev.key === 'ArrowUp' || ev.key === 'ArrowDown') { ev.preventDefault(); ev.stopPropagation(); resize(ev.key === 'ArrowUp' ? 1 : -1); }
      };
      src.addEventListener('pointermove', move); src.addEventListener('pointerup', up); src.addEventListener('pointercancel', cx);
      document.addEventListener('keydown', esc, true); window.addEventListener('wheel', wheel, { capture: true, passive: false });
      paintG(); void last;
    }
    // ── pointer: drag on an empty lane draws a plan draft ──
    laneDown(e, re) {
      if (e.button !== 0 || e.target.closest('.tl-bar') || this.o.readOnly || !this.o.onPlan || re.row.kind !== 'agent') return;
      if (this.root.classList.contains('pz-space') || !this.wantPlan(e)) return;
      e.preventDefault();
      const lane = re.lane, box = lane.getBoundingClientRect();
      const t0 = this.snap(this.tOf(e.clientX - box.left));
      let t1 = t0, moved = false;
      const ghost = h('div', { class: 'tl-ghost' });
      const upd = () => {
        const a = Math.min(t0, t1), b = Math.max(t0, t1);
        ghost._a = a; ghost._b = b; this.placeBar(ghost, a, b);
        ghost.textContent = `${hm(a)}–${hm(b)} · ${dur(b - a)}`;
      };
      try { lane.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      this.busy = true;
      const move = (ev) => {
        if (!moved && Math.abs(ev.clientX - e.clientX) < 5) return;
        if (!moved) { moved = true; lane.append(ghost); this.ghosts.add(ghost); this.hideTip(); }
        t1 = this.snap(this.tOf(ev.clientX - box.left));
        if (t1 === t0) t1 = t0 + this.snapStep();
        if (Math.abs(t1 - t0) > DAY) t1 = t0 + Math.sign(t1 - t0) * DAY;
        upd();
      };
      const end = (ev, cancel) => {
        lane.removeEventListener('pointermove', move); lane.removeEventListener('pointerup', up); lane.removeEventListener('pointercancel', cx);
        this.busy = false;
        if (!moved || cancel) {
          ghost.remove(); this.ghosts.delete(ghost);
          // delayed so a double-click (zoom) does not flash the hint
          if (!cancel) { clearTimeout(this.flashT); this.flashT = setTimeout(() => this.flash('Drag along the row to draw a plan: press where it starts, release where it ends.'), 320); }
        } else {
          const a = Math.min(t0, t1), b = Math.max(t0, t1);
          const done = () => { ghost.remove(); this.ghosts.delete(ghost); };
          this.o.onPlan({ agent: re.row.id, row: re.row, start: a, minutes: Math.max(1, Math.round((b - a) / 60)), x: ev.clientX, y: ev.clientY, done });
        }
        if (this.dirty) { this.dirty = false; this.renderRows(); }
      };
      const up = (ev) => end(ev, false);
      const cx = (ev) => end(ev, true);
      lane.addEventListener('pointermove', move); lane.addEventListener('pointerup', up); lane.addEventListener('pointercancel', cx);
    }
    flash(text) { this.flashText = text; this.flashUntil = Date.now() + 2600; this.paintHint(); setTimeout(() => this.paintHint(), 2700); }

    // ── painting ──
    schedule() { if (!this.raf) this.raf = requestAnimationFrame(() => { this.raf = 0; this.paint(); }); }
    placeBar(b, a, e) {
      const l = this.xOf(a), r = this.xOf(e), vis = r >= -2 && l <= this.W + 2;
      b.classList.toggle('off', !vis);
      if (!vis) return;
      const L = Math.max(-2, l);                         // clamp so labels stay readable at the edge
      b.style.left = L + 'px';
      b.style.width = Math.max(4, Math.min(r, this.W + 2) - L) + 'px';
    }
    paint() {
      const w = this.axis.clientWidth; if (w > 0) this.W = w;
      this.drawAxis();
      const n = this.now();
      this.visible = 0;
      for (const re of this.rowEls.values()) for (const b of re.bars.values()) {
        const it = b._it;
        this.placeBar(b, it.start, it.status === 'running' ? Math.max(it.end, n) : it.end);
        if (!b.classList.contains('off')) this.visible++;
      }
      for (const g of this.ghosts) this.placeBar(g, g._a, g._b);
      this.tickNow();
      this.paintHint();
    }
    paintHint() {
      let t = '';
      if (Date.now() < this.flashUntil) t = this.flashText;
      else if (this.o.rows.length && !this.visible && this.o.hintEmpty) t = this.o.hintEmpty(this.range());
      this.hint.textContent = t; this.hint.classList.toggle('hidden', !t);
    }
    block(cls, a, b) {
      const l = Math.max(-2, this.xOf(a)), r = Math.min(this.W + 2, this.xOf(b));
      return r > l ? h('div', { class: cls, style: `left:${l}px;width:${r - l}px` }) : null;
    }
    drawAxis() {
      const [t0, t1] = this.range(), pps = this.pps(), W = this.W;
      const step = STEPS.find((s) => s * pps >= (this.o.compact ? 56 : 70)) || 7 * DAY;
      const mid = (t) => { const d = new Date(t * 1000); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };
      const addDay = (t, k) => { const d = new Date(t * 1000); d.setDate(d.getDate() + k); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };
      const bg = [], ax = [];
      if (DAY * pps >= 3) {
        for (let d = mid(t0); d < t1; d = addDay(d, 1)) {
          const wd = new Date(d * 1000).getDay(), next = addDay(d, 1), wk = wd === 0 || wd === 6;
          if (wk) bg.push(this.block('tl-wkend', d, next));
          if (HOUR * pps >= 2.5) bg.push(this.block('tl-night', d, d + 7 * HOUR), this.block('tl-night', d + 22 * HOUR, next));
          if (step < DAY) {
            const x = this.xOf(d), xn = this.xOf(next), l = Math.max(0, x);
            if (xn > 0 && x < W) ax.push(h('div', { class: 'tl-day' + (wk ? ' wk' : ''), style: `left:${l}px;max-width:${Math.max(0, xn - l)}px`, text: dayLabel(d) + (wk ? ' · weekend' : '') }));
          }
        }
      }
      if (step < DAY) {
        let t = mid(t0);
        while (t + step < t0) t += step;
        for (; t <= t1 + step; t += step) {
          const x = this.xOf(t), dd = new Date(t * 1000), major = dd.getHours() === 0 && dd.getMinutes() === 0;
          bg.push(h('div', { class: 'tl-gl' + (major ? ' major' : ''), style: `left:${x}px` }));
          ax.push(h('div', { class: 'tl-tick mono' + (major ? ' major' : ''), style: `left:${x}px`, text: hm(t) }));
        }
      } else {
        const k = step / DAY;
        let d = mid(t0);
        if (k === 7) d = addDay(d, -((new Date(d * 1000).getDay() + 6) % 7));
        ax.push(h('div', { class: 'tl-day', style: 'left:0', text: new Date(Math.max(t0, d) * 1000).toLocaleDateString('en-GB', { month: 'long', year: 'numeric' }) }));
        for (; d <= t1; d = addDay(d, k)) {
          const x = this.xOf(d), dt = new Date(d * 1000);
          bg.push(h('div', { class: 'tl-gl major', style: `left:${x}px` }));
          ax.push(h('div', { class: 'tl-tick mono major', style: `left:${x}px`, text: dt.toLocaleDateString('en-GB', { weekday: 'short', day: '2-digit' }) }));
          if (dt.getDate() === 1 && x > 60) ax.push(h('div', { class: 'tl-day', style: `left:${x}px`, text: dt.toLocaleDateString('en-GB', { month: 'long' }) }));
        }
      }
      this.bg.replaceChildren(...bg, this.nowEl);
      this.axis.replaceChildren(...ax, this.nowAx);
    }
    tickNow() {
      const n = this.now(), x = this.xOf(n), vis = x >= 0 && x <= this.W;
      this.nowEl.classList.toggle('hidden', !vis); this.nowAx.classList.toggle('hidden', !vis);
      this.nowEl.style.left = x + 'px'; this.nowAx.style.left = x + 'px';
      this.nowAx.classList.toggle('flip', x > this.W - 110);
      this.nowLbl.textContent = 'NOW ' + new Date(n * 1000).toLocaleTimeString('en-GB');
      for (const b of this.live) if (b.isConnected && !b.classList.contains('dragging')) this.placeBar(b, b._it.start, Math.max(b._it.end, n));
    }

    // ── tooltip: the W-card as text ──
    showTip(it, e, note) {
      if (!it) return;
      const key = keyOf(it) + '|' + it.start + '|' + it.end + '|' + (note || '');
      if (this.tipKey !== key) {
        this.tipKey = key;
        const who = this.o.who ? this.o.who(it.agent) : { name: it.agent };
        const row = (l, v, cls) => (v ? h('div', { class: 'tl-tip-row' + (cls ? ' ' + cls : '') }, h('span', { class: 'wl', text: l }), h('span', { class: 'wv', text: v })) : null);
        const movable = !this.o.readOnly && this.o.onMove && it.kind === 'plan';
        this.tip.replaceChildren(
          h('div', { class: 'tl-tip-head' }, chip(it.status), h('span', { class: 'muted', text: KIND[it.kind] || it.kind })),
          row('WHO', who.name + (who.model ? ' · ' + who.model : '')),
          row('WHAT', (it.estimated ? '≈ ' : '') + it.title, 'what'),
          row('WHERE', [it.project, ...((this.o.barInfo && it.kind === 'plan' && this.o.barInfo(it).folders) || [])].filter(Boolean).join(' · ') || '— no project'),
          row('WHEN', whenText(it, this.now())),
          row('HOW', it.how), row('WHY', it.why, 'why'), row('SOURCE', it.source, 'mono'),
          it.estimated ? h('div', { class: 'tl-tip-note', text: '≈ times are estimated from typical durations' }) : null,
          h('div', { class: 'tl-tip-note', text: note || (this.o.readOnly ? 'click to open in Calendar' : 'click to edit' + (movable ? ' · drag to move · drag either edge to resize · Esc cancels' : '')) }));
      }
      this.tip.classList.remove('hidden');
      const tw = this.tip.offsetWidth, th = this.tip.offsetHeight;
      let x = e.clientX + 14, y = e.clientY + 16;
      if (x + tw > innerWidth - 8) x = e.clientX - tw - 14;
      if (y + th > innerHeight - 8) y = e.clientY - th - 12;
      this.tip.style.left = Math.max(8, x) + 'px'; this.tip.style.top = Math.max(8, y) + 'px';
    }
    hideTip() { this.tip.classList.add('hidden'); this.tipKey = null; }

    destroy() {
      clearInterval(this.tickT); cancelAnimationFrame(this.raf);
      if (this.pz) this.pz.destroy();
      if (this.onKey) document.removeEventListener('keydown', this.onKey);
      if (this.ro) this.ro.disconnect();
      this.root.remove();
    }
  }
  Z.Timeline = Timeline;

  // ───────────────────────────── rows from /api/schedule ─────────────────────────────
  // Swarm personas grouped by discipline, then the native crew as a tree
  // (sub-agents under the agent that manages them). `flat` = mini timeline.
  function buildRows(d, opt = {}) {
    const busy = new Set(d.items.map((i) => i.agent));
    const nm = (a) => (a.short || a.name || a.id).toLowerCase();
    const byName = (x, y) => (nm(x) < nm(y) ? -1 : nm(x) > nm(y) ? 1 : 0);
    const swarm = d.agents.filter((a) => a.kind === 'swarm'), crew = d.agents.filter((a) => a.kind !== 'swarm');
    const discs = DISC.slice();
    for (const a of swarm) if (!discs.some(([k]) => k === a.discipline)) discs.push([a.discipline, a.discipline || 'Other']);
    const groups = [];
    for (const [k, label] of discs) {
      const ms = swarm.filter((a) => a.discipline === k).sort(byName);
      if (ms.length) groups.push({ key: 'g:' + k, label, list: ms.map((a) => ({ a, depth: 0, last: true, kids: [] })) });
    }
    const crewIds = new Set(crew.map((a) => a.id)), kids = new Map();
    for (const a of crew) {
      const p = a.parent && a.parent !== a.id && crewIds.has(a.parent) ? a.parent : '';
      if (!kids.has(p)) kids.set(p, []);
      kids.get(p).push(a);
    }
    const flat = [], seen = new Set();
    const walk = (p, depth) => {
      const ks = (kids.get(p) || []).slice().sort(byName);
      ks.forEach((a, i) => {
        if (seen.has(a.id)) return;
        seen.add(a.id);
        flat.push({ a, depth, last: i === ks.length - 1, kids: kids.get(a.id) || [] });
        walk(a.id, depth + 1);
      });
    };
    walk('', 0);
    for (const a of crew) if (!seen.has(a.id)) { seen.add(a.id); flat.push({ a, depth: 0, last: true, kids: [] }); } // cycles
    if (flat.length) groups.push({ key: 'g:crew', label: 'Native crew', list: flat });
    const desc = (id) => {
      const out = [], st = [id], s = new Set([id]);
      while (st.length) for (const k of kids.get(st.pop()) || []) if (!s.has(k.id)) { s.add(k.id); out.push(k.id); st.push(k.id); }
      return out;
    };
    const rows = [];
    for (const g of groups) {
      const ids = g.list.map((n) => n.a.id), idSet = new Set(ids);
      const nItems = d.items.filter((i) => idSet.has(i.agent)).length;
      let list = g.list;
      if (opt.flat) list = list.filter((n) => busy.has(n.a.id));
      else if (opt.busyOnly) list = list.filter((n) => busy.has(n.a.id) || desc(n.a.id).some((x) => busy.has(x)));
      if (!list.length && (opt.flat || opt.busyOnly)) continue;
      const gc = !opt.flat && C.collapsed.has(g.key);
      if (!opt.flat) rows.push({ key: g.key, kind: 'group', label: g.label, ids: gc ? ids : [], count: g.list.length, nItems, collapsed: gc });
      if (gc) continue;
      let hideBelow = Infinity;
      for (const n of list) {
        if (n.depth > hideBelow) continue;
        hideBelow = Infinity;
        const ac = !opt.flat && n.kids.length > 0 && C.collapsed.has('a:' + n.a.id);
        if (ac) hideBelow = n.depth;
        rows.push({ key: 'a:' + n.a.id, kind: 'agent', id: n.a.id, agent: n.a, depth: opt.flat ? 0 : n.depth, last: n.last, hasKids: n.kids.length > 0,
          nKids: n.kids.length, collapsed: ac, ids: ac ? [n.a.id, ...desc(n.a.id)] : [n.a.id], parent: n.a.parent });
      }
    }
    return rows;
  }

  // ───────────────────────────── calendar view ─────────────────────────────
  const C = { tl: null, d: null, sd: null, from: 0, to: 0, skew: 0, timer: 0, refreshT: 0, spanT: 0, sel: null, seq: 0, pop: null,
    root: null, insp: null, strip: null, rangeLbl: null, spanBtns: [], lastHook: 0, err: '', inspSig: '',
    byId: new Map(), byAgent: new Map(), collapsed: new Set(), mode: LS('mode') === 'pan' ? 'pan' : 'plan', busyOnly: LS('busy') === '1' };
  try { C.collapsed = new Set(JSON.parse(LS('collapsed') || '[]')); } catch (e) { /* corrupt → none */ }
  const nowS = () => Date.now() / 1000 + C.skew;
  const planOf = (it) => ((C.d && C.d.plans) || []).find((x) => x.id === planId(it));
  const barInfo = (it) => { const a = C.byId.get(it.agent), p = planOf(it); return { agentName: a ? a.short || a.name : Z.nameOf(it.agent), hue: Z.hueOf(it.agent), folders: (p && p.folders) || [] }; };
  const nameOf = (id) => { const a = C.byId.get(id); return a ? a.short || a.name : Z.nameOf(id); };
  const who = (id) => {
    const a = C.byId.get(id), p = a && a.parent && C.byId.get(a.parent);
    return { name: a ? (a.short || a.name) + (p ? ` (sub-agent of ${p.short || p.name})` : '') : Z.nameOf(id), model: a ? a.model + (a.model_source === 'assigned' ? '' : ' (default)') : '' };
  };
  const whoEl = (id) => {
    const a = C.byId.get(id), n = a ? a.short || a.name : Z.nameOf(id);
    return h('span', { class: 'actor', title: a ? `${a.name} · ${a.id}` : id }, Z.glyph('agent', Z.monogram(n), Z.hueOf(id), 20), h('span', { class: 'actor-name', text: n }));
  };

  function nowLine(a) {
    const now = nowS(), its = C.byAgent.get(a.id) || [];
    const run = its.find((i) => i.status === 'running');
    if (run) return ['live', `▶ ${run.title} · since ${hm(run.start)}`];
    if (/^working/.test(a.status || '')) return ['live', '▶ ' + (a.status.replace(/^working:?\s*/, '') || 'working')];
    const next = its.filter((i) => i.start > now && i.status === 'planned').sort((x, y) => x.start - y.start)[0];
    if (next) return ['', `next ${sameDay(next.start, now) ? hm(next.start) : dayLabel(next.start) + ' ' + hm(next.start)} · ${next.title}`];
    const last = its.filter((i) => i.end <= now && i.kind === 'run_step').sort((x, y) => y.end - x.end)[0];
    if (last) return [last.status === 'failed' ? 'bad' : 'muted', `${SYM[last.status] || ''}${last.title} · ${Z.ago(Math.round(last.end))}`];
    return ['muted', a.status && a.status !== 'idle' ? a.status : 'idle · nothing in this window'];
  }
  const contractColor = (m) => (Z.modelPicker ? Z.modelPicker.CONTRACT[Z.modelPicker.contractOf(m, C.hermes)].color : 'var(--fg2)');
  const hueColor = (id) => agentColor(Z.hueOf(id), PLAN_COLORS);
  /** Label for the drop target folder/project shown on the ghost while dragging. */
  const dropWhere = (proj, ents) => { const e = (ents || []).find((x) => x.id === proj); return e ? '📁 ' + e.name : ''; };
  const startAgentDrag = (e, id) => C.tl && C.tl.agentDrag(e, id, createBlock, C.dropMin, { color: hueColor(id), where: dropWhere(C.dropProj, Z.graph && Z.graph.entities) });
  /** Palette: every agent as a draggable chip in its colour + block length + project. */
  function palette() {
    const agents = ((C.d && C.d.agents) || []).filter((a) => a.kind !== 'group');
    const lens = DROP_LENS.map((m) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(C.dropMin === m), text: m < 60 ? m + 'm' : m / 60 + 'h',
      onclick: () => { C.dropMin = m; LS('dropMin', m); paintPalette(); } }));
    const projs = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project');
    const proj = h('select', { class: 'cal-in cal-pal-proj', 'aria-label': 'project for new blocks', onchange: () => { C.dropProj = proj.value; paintPalette(); } },
      h('option', { value: '', text: '— no project' }), projs.map((e) => h('option', { value: e.id, selected: e.id === C.dropProj, text: e.name })));
    return [h('span', { class: 'wl', text: 'drag an agent onto its row' }),
      h('div', { class: 'cal-pal-chips', 'data-own-wheel': '' }, agents.map((a) => h('span', { class: 'cal-pal-chip', 'data-no-pan': '', style: `--ag:${hueColor(a.id)}`, title: `drag ${a.name} onto the timeline · ${dur(C.dropMin * MIN)} block · ${a.model}`,
        onpointerdown: (e) => startAgentDrag(e, a.id) }, h('span', { class: 'cal-pal-dot' }), a.short || a.name, h('span', { class: 'cal-model-dot', style: `background:${contractColor(a.model)}` })))),
      h('span', { class: 'wl', text: 'length' }), h('span', { class: 'cal-seg' }, lens), h('span', { class: 'wl', text: 'project' }), proj];
  }
  function paintPalette() { if (C.pal) C.pal.replaceChildren(...palette()); }
  function modelBadge(a) {
    const dflt = a.model_source !== 'assigned';
    const b = h('button', { class: 'cal-model' + (dflt ? ' dflt' : '') + (a.model === MODEL_NONE ? ' none' : ''), type: 'button', 'aria-haspopup': 'dialog', 'data-c': 'Calendar/Model',
      title: `MODEL: ${a.model}${dflt ? ' — the default, not assigned to this agent' : ''}${a.model === MODEL_NONE ? ' (never calls an LLM)' : ''} · click to change`,
      onclick: () => { if (C.pop && C.pop.anchor === b) closePop(); else openModelPicker(a, b); } },
    h('span', { class: 'cal-model-dot', style: `background:${contractColor(a.model)}` }), h('span', { class: 'wl', text: 'MODEL' }), h('span', { class: 'cal-model-v', text: shortModel(a.model) }), dflt ? h('span', { class: 'cal-dflt', text: '(default)' }) : null);
    return b;
  }
  function labelOf(r) {
    if (r.kind === 'group') {
      return h('button', { class: 'tl-grp', type: 'button', 'aria-expanded': String(!r.collapsed), title: `${r.collapsed ? 'Show' : 'Hide'} the ${r.label} agents`, onclick: () => toggle(r.key) },
        h('span', { class: 'tl-caret', text: r.collapsed ? '▸' : '▾' }), h('span', { class: 'tl-grp-name', text: r.label }),
        h('span', { class: 'tl-grp-n', text: `${r.count} agent${r.count === 1 ? '' : 's'} · ${r.nItems} item${r.nItems === 1 ? '' : 's'}` }));
    }
    const a = r.agent, [cls, txt] = nowLine(a), par = r.parent && C.byId.get(r.parent);
    const el = h('div', { class: 'tl-agent' + (r.depth ? ' sub' : '') },
      r.depth ? h('span', { class: 'tl-tree' + (r.last ? '' : ' mid') }) : null,
      r.hasKids ? h('button', { class: 'tl-caret-btn', type: 'button', 'aria-expanded': String(!r.collapsed), title: `${r.collapsed ? 'Show' : 'Hide'} ${r.nKids} sub-agent${r.nKids === 1 ? '' : 's'}`, text: r.collapsed ? '▸' : '▾', onclick: () => toggle('a:' + a.id) })
        : h('span', { class: 'tl-caret-sp' }),
      h('span', { class: 'tl-drag-agent', 'data-no-pan': '', title: `drag ${a.short || a.name} onto the timeline to plan a ${dur(C.dropMin * MIN)} block (scroll while dragging to change the length)`,
        onpointerdown: (e) => startAgentDrag(e, a.id) }, Z.glyph('agent', Z.monogram(a.short || a.name), Z.hueOf(a.id), 22)),
      h('div', { class: 'tl-who' },
        h('div', { class: 'tl-line1' },
          h('button', { class: 'tl-name', type: 'button', text: a.short || a.name, onclick: () => selectAgent(a.id),
            title: `WHO: ${a.name} · ${a.id}${a.focus ? ' — ' + a.focus : ''}${par ? ' · sub-agent of ' + (par.short || par.name) : ''} · click for everything this agent did, does and plans` }),
          r.depth ? h('span', { class: 'tl-sub', text: 'sub', title: par ? 'sub-agent of ' + (par.short || par.name) : 'sub-agent' }) : null,
          r.collapsed ? h('span', { class: 'tl-sub', text: `+${r.ids.length - 1}`, title: 'items of hidden sub-agents are shown on this row' }) : null,
          modelBadge(a)),
        h('div', { class: 'tl-line2 ' + cls, title: txt, text: txt })));
    el.style.setProperty('--depth', r.depth);
    return el;
  }
  const labelSig = (r) => (r.kind === 'group' ? `${r.key}|${r.collapsed}|${r.count}|${r.nItems}`
    : `${r.key}|${r.collapsed}|${r.depth}|${r.last}|${r.hasKids}|${r.ids.length}|${r.agent.model}|${r.agent.model_source}|${!!C.hermes}|${nowLine(r.agent)[1]}`);
  function toggle(key) {
    if (C.collapsed.has(key)) C.collapsed.delete(key); else C.collapsed.add(key);
    LS('collapsed', JSON.stringify([...C.collapsed]));
    paint();
  }
  function setMode(m) {
    C.mode = m; LS('mode', m);
    if (C.tl) C.tl.setMode(m);
    for (const b of Z.$$('[data-mode]', C.root)) b.setAttribute('aria-pressed', String(b.dataset.mode === m));
  }

  // ── popovers (model picker, new plan) ──
  function openPop(anchor, kids, cls, onClose) {
    closePop();
    const el = h('div', { class: 'cal-pop card ' + (cls || ''), role: 'dialog', 'data-no-pan': '' }, kids);
    C.root.append(el);
    const r = anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : { left: anchor.x, top: anchor.y, bottom: anchor.y };
    const w = el.offsetWidth, ht = el.offsetHeight;
    let y = r.bottom + 6;
    if (y + ht > innerHeight - 8) y = Math.max(8, r.top - ht - 6);
    el.style.left = Math.max(8, Math.min(r.left, innerWidth - w - 8)) + 'px';
    el.style.top = y + 'px';
    const outside = (e) => { if (!el.contains(e.target) && !(anchor.contains && anchor.contains(e.target))) closePop(); };
    setTimeout(() => { if (C.pop && C.pop.el === el) document.addEventListener('pointerdown', outside, true); }, 0);
    C.pop = { el, outside, onClose, anchor, cls };
    const f = el.querySelector('input[type=text], input:not([type]), select, textarea, button');
    if (f) setTimeout(() => f.focus(), 0);
  }
  function closePop() {
    const p = C.pop; if (!p) return;
    C.pop = null;
    document.removeEventListener('pointerdown', p.outside, true);
    p.el.remove();
    if (p.onClose) p.onClose();
  }
  async function loadHermes() {
    if (C.hermes !== undefined) return C.hermes;
    try { const r = await Z.api('/api/hub/accounts'); C.hermes = (r.usage && r.usage.hermes) || r.hermes || null; } catch (e) { C.hermes = null; }
    return C.hermes;
  }
  async function openModelPicker(a, btn) {
    await loadHermes();
    const dflt = a.model_source !== 'assigned', models = (C.d && C.d.models) || [];
    const err = h('div', { class: 'cal-err', role: 'alert' });
    const input = h('input', { class: 'cal-in', type: 'text', maxlength: 120, placeholder: 'other model, e.g. Anthropic · claude-sonnet-4', value: dflt ? '' : a.model, 'aria-label': 'model name' });
    const save = async (m) => {
      err.textContent = '';
      try {
        const r = await Z.api('/api/agent/model', { agent: a.id, model: m });
        a.model = r.model; a.model_source = r.model_source;
        Z.status(`${a.short || a.name}: ${r.model_source === 'assigned' ? 'model set to ' + r.model : 'model reset to the default'}`, 'ok');
        Z.track('reach', 'calendar/model-saved');
        closePop(); paint(); C.inspSig = ''; renderInsp(false);
      } catch (e) { err.textContent = '✕ ' + e.message; }
    };
    openPop(btn, [
      h('div', { class: 'cal-pop-head' }, h('span', { class: 'wl', text: 'WHO' }), whoEl(a.id), h('span', { class: 'grow' }), h('span', { class: 'wl', text: 'MODEL' })),
      h('div', { class: 'cal-pop-sub' }, 'now: ', h('strong', { text: a.model }), dflt ? h('span', { class: 'muted', text: ' (default)' }) : null),
      Z.modelPicker ? Z.modelPicker({ current: a.model, isDefault: dflt, hermes: C.hermes, extra: models, onPick: save, defaultLabel: 'Zorganic default', defaultContract: dflt ? Z.modelPicker.contractOf(a.model, C.hermes) : 'none' })
        : h('div', { class: 'muted', text: 'model picker not loaded' }),
      h('form', { class: 'cal-inline', onsubmit: (e) => { e.preventDefault(); const v = input.value.trim(); if (!v) { err.textContent = 'Type a model name, or pick one above.'; input.focus(); return; } save(v); } },
        input, h('button', { class: 'btn primary', type: 'submit', text: 'Save' })),
      h('div', { class: 'cal-actions' },
        h('button', { class: 'btn', type: 'button', text: '↺ Reset to default', disabled: dflt, title: dflt ? 'already using the default' : 'remove the assignment; the default model answers', onclick: () => save('') }),
        h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: closePop })),
      err], 'cal-picker');
  }
  const field = (l, el) => h('label', { class: 'cal-field' }, h('span', { class: 'wl', text: l }), el);
  function planForm(p, o = {}) {
    const agents = ((C.d && C.d.agents) || []).slice().sort((x, y) => ((x.short || x.name) < (y.short || y.name) ? -1 : 1));
    const title = h('input', { class: 'cal-in', type: 'text', maxlength: 160, placeholder: 'what should happen, e.g. Review the login flow', value: p.title || '' });
    const agent = h('select', { class: 'cal-in' }, agents.map((a) => h('option', { value: a.id, selected: a.id === p.agent, text: (a.short || a.name) + (a.kind === 'crew' ? ' · crew' : '') })));
    const start = h('input', { class: 'cal-in', type: 'datetime-local', step: 60, value: toLocalInput(p.start) });
    const mins = h('input', { class: 'cal-in cal-num', type: 'number', min: 1, max: 1440, step: 1, value: Math.max(1, Math.round(p.minutes || 30)) });
    const why = h('textarea', { class: 'cal-in', rows: 2, maxlength: 240, placeholder: 'why — the reason the agent will see', text: p.why || '' });
    const projs = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project');
    const project = h('select', { class: 'cal-in' }, h('option', { value: '', text: '— no project' }), projs.map((e) => h('option', { value: e.id, selected: e.id === p.project, text: e.name })));
    const folders = folderPicker(p.folders || [], () => { if (o.onDirty) o.onDirty(); }, MAX_FOLDERS);
    const err = h('div', { class: 'cal-err', role: 'alert' });
    const save = h('button', { class: 'btn primary', type: 'submit', text: p.id ? 'Save changes' : 'Add plan' });
    const quick = [15, 30, 60, 120, 240].map((m) => h('button', { class: 'chip', type: 'button', text: m < 60 ? m + ' min' : m / 60 + ' h', onclick: () => { mins.value = m; if (o.onDirty) o.onDirty(); } }));
    const form = h('form', { class: 'cal-form', 'data-c': 'Calendar/PlanForm', onsubmit: async (e) => {
      e.preventDefault(); err.textContent = '';
      const t = fromLocalInput(start.value), m = Number(mins.value);
      if (!title.value.trim()) { err.textContent = 'Give the plan a title (WHAT).'; title.focus(); return; }
      if (t == null) { err.textContent = 'Pick a start time (WHEN).'; start.focus(); return; }
      if (!(m >= 1 && m <= 1440)) { err.textContent = 'Duration must be 1 to 1440 minutes.'; mins.focus(); return; }
      save.disabled = true;
      try {
        const body = { agent: agent.value, title: title.value.trim(), start: Math.round(t), minutes: Math.round(m), why: why.value.trim(), project: project.value, folders: folders.value() };
        if (p.id) body.id = p.id;
        const r = await Z.api('/api/plan', body);
        Z.status(`plan “${r.title}” saved for ${nameOf(r.agent)} at ${hm(r.start)}`, 'ok');
        Z.track('reach', p.id ? 'calendar/plan-edited' : 'calendar/plan-added');
        if (o.onSaved) o.onSaved(r);
      } catch (ex) { err.textContent = '✕ ' + ex.message; } finally { save.disabled = false; }
    } },
    field('WHAT', title), field('WHO', agent),
    h('div', { class: 'cal-form-2' }, field('WHEN (start)', start), field('HOW LONG (min)', mins)),
    h('div', { class: 'cal-quick' }, quick),
    field('WHY', why), field('WHERE', project), field('FOLDERS', folders.el), err,
    h('div', { class: 'cal-actions' }, save, o.onCancel ? h('button', { class: 'btn', type: 'button', text: 'Cancel', onclick: o.onCancel }) : null, o.extra || null));
    form.addEventListener('input', () => { if (o.onDirty) o.onDirty(); });
    form.addEventListener('keydown', (e) => { if (e.key === 'Escape' && o.onCancel) { e.preventDefault(); e.stopPropagation(); o.onCancel(); } });
    return form;
  }
  // Folder chips + a text input that suggests known projects (/api/sources) or takes a typed path.
  function folderPicker(initial, onChange, max) {
    const list = initial.slice();
    const chips = h('div', { class: 'cal-fchips' });
    const dl = h('datalist', { id: 'cal-src-' + Math.random().toString(36).slice(2) },
      (C.sources || []).map((s) => h('option', { value: s.path, text: s.name })));
    const input = h('input', { class: 'cal-in', type: 'text', list: dl.id, placeholder: 'project or path, e.g. ~/Desktop/Zorganic/src — Enter adds', 'aria-label': 'add folder' });
    const draw = () => chips.replaceChildren(...(list.length ? list.map((f, i) => h('span', { class: 'tl-fchip', title: f },
      '📁 ' + f, h('button', { class: 'cal-fx', type: 'button', 'aria-label': 'remove ' + f, text: '×', onclick: () => { list.splice(i, 1); draw(); onChange(); } })))
      : [h('span', { class: 'muted small', text: 'no folders yet' })]));
    const add = () => { const v = input.value.trim(); if (v && !list.includes(v) && list.length < max) { list.push(v); draw(); onChange(); } input.value = ''; };
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); add(); } });
    input.addEventListener('change', () => { if ((C.sources || []).some((s) => s.path === input.value)) add(); });
    draw();
    return { el: h('div', { class: 'cal-folders' }, chips, input, dl), value: () => { add(); return list.slice(); } };
  }
  async function createBlock(m) {
    try {
      const r = await Z.api('/api/plan', { agent: m.agent, title: `Task for ${nameOf(m.agent)}`, start: m.start, minutes: m.minutes, why: '', project: C.dropProj || '', folders: [] });
      Z.status(`new ${dur(m.minutes * 60)} block for ${nameOf(m.agent)} at ${hm(m.start)} — describe the task in the panel`, 'ok');
      Z.track('reach', 'calendar/agent-dropped');
      C.sel = { item: `plan #${r.id}|${r.agent}` };
      await refresh(true);
      if (C.tl) C.tl.mark(C.sel && C.sel.item);
      renderInsp(true);
    } catch (e) { Z.status('could not create the block: ' + e.message, 'warn'); }
  }
  function openDraft(p) {
    const form = planForm({ agent: p.agent, start: p.start, minutes: p.minutes, title: '', why: '' }, {
      onCancel: closePop,
      onSaved: (r) => { closePop(); C.sel = { item: `plan #${r.id}|${r.agent}` }; refresh(true).then(() => { if (C.tl) C.tl.mark(C.sel && C.sel.item); renderInsp(true); }); },
    });
    openPop({ x: p.x, y: p.y }, [
      h('div', { class: 'cal-pop-head' }, h('strong', { text: 'New plan' }), h('span', { class: 'muted', text: ` · ${nameOf(p.agent)} · ${hm(p.start)} · ${dur(p.minutes * 60)}` })),
      form], 'cal-draft', p.done);
  }
  function newPlanFor(id, anchor) {
    const s = Math.ceil(nowS() / (15 * MIN)) * 15 * MIN, r = anchor.getBoundingClientRect();
    openDraft({ agent: id, start: s, minutes: 30, x: r.left, y: r.bottom });
  }
  async function movePlan(it, m) {
    const pid = planId(it), p = ((C.d && C.d.plans) || []).find((x) => x.id === pid);
    if (!p) { Z.status('that plan is gone — refreshing', 'warn'); refresh(true); return; }
    try {
      await Z.api('/api/plan', { id: pid, agent: p.agent, title: p.title, start: m.start, minutes: m.minutes, why: p.why, project: p.project, folders: p.folders || [] });
      Z.status(`moved “${p.title}” to ${hm(m.start)} · ${dur(m.minutes * 60)}`, 'ok');
      Z.track('reach', 'calendar/plan-moved');
    } catch (e) { Z.status('could not move the plan: ' + e.message, 'warn'); }
    await refresh(true);
    if (C.sel && C.sel.item === keyOf(it)) renderInsp(true);
  }
  function deleteBtn(pid) {
    let armed = 0;
    const b = h('button', { class: 'btn cal-del', type: 'button', text: 'Delete plan', onclick: async () => {
      if (!armed) {
        b.textContent = 'Click again to delete'; b.classList.add('armed');
        armed = setTimeout(() => { armed = 0; b.textContent = 'Delete plan'; b.classList.remove('armed'); }, 4000);
        return;
      }
      clearTimeout(armed); armed = 0; b.disabled = true;
      try {
        await Z.api('/api/plan/delete', { id: pid });
        Z.status('plan deleted', 'ok'); Z.track('reach', 'calendar/plan-deleted');
        C.sel = null; renderInsp(true); refresh(true);
      } catch (e) { b.disabled = false; b.classList.remove('armed'); b.textContent = '✕ ' + e.message; }
    } });
    return b;
  }
  function openSwarm(it) {
    try { localStorage.setItem('zorganic.swarm.tab', 'pipelines'); } catch (e) { /* storage disabled */ }
    Z.swarmTab = 'pipelines'; Z.swarmRun = runOf(it) || null;
    Z.track('reach', 'calendar/open-swarm');
    Z.go('swarm');
  }

  // ── inspector ──
  function select(it) { C.sel = { item: keyOf(it) }; if (C.tl) C.tl.mark(C.sel.item); renderInsp(true); Z.track('reach', 'calendar/item/' + it.kind); }
  function selectAgent(id) { C.sel = { agent: id }; if (C.tl) C.tl.mark(null); renderInsp(true); Z.track('reach', 'calendar/agent'); }
  function focusItem(it) { if (C.tl) C.tl.reveal(keyOf(it), it); select(it); }
  function closeInsp() { C.sel = null; if (C.tl) C.tl.mark(null); renderInsp(true); }
  function renderInsp(force) {
    const box = C.insp; if (!box) return;
    if (!C.sel) { box.classList.add('hidden'); box.replaceChildren(); delete box.dataset.dirty; C.inspSig = ''; return; }
    const it = C.sel.item && C.d ? C.d.items.find((i) => keyOf(i) === C.sel.item) : null;
    const a = C.byId.get(C.sel.agent || (it && it.agent));
    const sig = JSON.stringify([C.sel, it, a, C.sel.agent ? C.byAgent.get(C.sel.agent) : 0]);
    if (!force && (sig === C.inspSig || box.contains(document.activeElement) || box.dataset.dirty)) return;
    C.inspSig = sig; delete box.dataset.dirty;
    box.classList.remove('hidden');
    const head = (title, sub) => h('div', { class: 'cal-insp-head' }, h('div', { class: 'grow' }, h('div', { class: 'wl', text: sub }), h('h2', { text: title })),
      h('button', { class: 'btn ghost cal-x', type: 'button', 'aria-label': 'close the inspector', title: 'close (Esc)', text: '✕', onclick: closeInsp }));
    const kv = (l, v, cls) => [h('span', { class: 'wl', text: l }), v && v.nodeType ? h('span', { class: 'wv' }, v) : h('span', { class: 'wv ' + (cls || ''), text: v })];
    if (C.sel.agent) {
      if (!a) { box.replaceChildren(head('Agent', 'WHO'), Z.empty('This agent is no longer in the graph.')); return; }
      const now = nowS(), its = (C.byAgent.get(a.id) || []).slice().sort((x, y) => x.start - y.start);
      const par = a.parent && C.byId.get(a.parent), subs = C.d.agents.filter((x) => x.parent === a.id);
      const list = (title, xs, empty) => [h('h3', { class: 'cal-h3', text: title }),
        xs.length ? h('div', { class: 'cal-list' }, xs.map((i) => h('button', { class: 'cal-li card', type: 'button', title: whenText(i, now), onclick: () => focusItem(i) },
          chip(i.status), h('span', { class: 'cal-li-t', text: (i.estimated ? '≈ ' : '') + i.title }), h('span', { class: 'muted mono', text: (sameDay(i.start, now) ? '' : dayLabel(i.start) + ' ') + hm(i.start) }))))
          : h('p', { class: 'muted small', text: empty })];
      box.replaceChildren(head(a.short || a.name, a.kind === 'swarm' ? 'SWARM PERSONA · ' + a.discipline : (par ? 'SUB-AGENT' : 'NATIVE CREW')),
        h('div', { class: 'cal-kv' }, kv('WHO', whoEl(a.id)), kv('ID', a.id, 'mono'), a.focus ? kv('FOCUS', a.focus) : null,
          par ? kv('REPORTS TO', whoEl(par.id)) : null, subs.length ? kv('SUB-AGENTS', subs.map((s) => s.short || s.name).join(', ')) : null,
          kv('MODEL', modelBadge(a)), kv('STATUS', a.status || 'idle')),
        list('DOING NOW', its.filter((i) => i.start <= now && (i.status === 'running' ? true : i.end >= now)), 'Nothing running right now.'),
        list('PLANNED NEXT', its.filter((i) => i.start > now).slice(0, 10), 'Nothing planned. Drag on this agent’s row to plan something.'),
        list('DID', its.filter((i) => i.end < now && i.status !== 'running').reverse().slice(0, 10), 'Nothing finished in the loaded window — zoom out or press ‹ to look further back.'),
        h('div', { class: 'cal-actions' }, h('button', { class: 'btn', type: 'button', text: '+ Plan for this agent', onclick: (e) => newPlanFor(a.id, e.currentTarget) })));
      return;
    }
    if (!it) { box.replaceChildren(head('Item', 'WHAT'), Z.empty('This item is outside the loaded window now. Press Today, or click another bar.')); return; }
    let actions = null;
    if (it.kind === 'plan') {
      const pid = planId(it);
      const p = ((C.d && C.d.plans) || []).find((x) => x.id === pid) || { id: pid, agent: it.agent, title: it.title, start: it.start, minutes: (it.end - it.start) / 60, why: it.why, project: '', folders: [] };
      actions = h('div', { class: 'cal-edit' }, h('h3', { class: 'cal-h3', text: 'EDIT THIS PLAN' }),
        planForm(p, { extra: deleteBtn(pid), onDirty: () => { box.dataset.dirty = '1'; },
          onSaved: (r) => { delete box.dataset.dirty; C.sel = { item: `plan #${r.id}|${r.agent}` }; refresh(true).then(() => { if (C.tl) C.tl.mark(C.sel && C.sel.item); renderInsp(true); }); } }));
    } else if (it.kind === 'run_step') {
      actions = h('div', { class: 'cal-actions' }, h('button', { class: 'btn primary', type: 'button', text: 'Open in Swarm › Pipelines', title: `open run #${runOf(it)} in Swarm`, onclick: () => openSwarm(it) }),
        h('button', { class: 'btn', type: 'button', text: 'Agent’s schedule', onclick: () => selectAgent(it.agent) }));
    } else {
      actions = [h('p', { class: 'muted small', text: 'Standing orders are set in the native Team view; the calendar shows when the next one fires.' }),
        h('div', { class: 'cal-actions' }, h('button', { class: 'btn', type: 'button', text: 'Agent’s schedule', onclick: () => selectAgent(it.agent) }))];
    }
    box.replaceChildren(head(it.title, (KIND[it.kind] || it.kind).toUpperCase()),
      h('div', { class: 'cal-insp-st' }, chip(it.status), it.estimated ? h('span', { class: 'cal-est', text: '≈ estimated' }) : null),
      h('div', { class: 'cal-kv' },
        kv('WHO', whoEl(it.agent)), a ? kv('MODEL', modelBadge(a)) : null,
        kv('WHAT', it.title, 'what'), kv('WHERE', it.project || '— no project'),
        it.kind === 'plan' ? kv('FOLDERS', (planOf(it) || {}).folders && planOf(it).folders.length ? planOf(it).folders.join(' · ') : '— none') : null,
        it.kind === 'plan' ? kv('POPS OUT', popText(it.start, it.end, nowS())) : null,
        kv('WHEN', whenText(it, nowS())), it.how ? kv('HOW', it.how) : null,
        kv('WHY', it.why || '— no reason given', 'why'), kv('SOURCE', it.source, 'mono')),
      it.estimated ? h('p', { class: 'cal-note', text: it.status === 'running' ? '≈ The end is estimated from how long this step usually takes in this project.' : '≈ Start and end are projected from typical durations (history); they move as the run progresses.' }) : null,
      actions);
  }

  // ── NOW strip ──
  function paintStrip() {
    const d = C.sd || C.d; if (!C.strip) return;
    if (!d) { C.strip.replaceChildren(h('span', { class: C.err ? 'cal-errline' : 'muted', text: C.err ? `✕ Could not load the schedule: ${C.err}. Retrying every 5 s.` : 'Loading the schedule…' })); return; }
    const now = nowS();
    const running = d.items.filter((i) => i.status === 'running'), due = d.items.filter((i) => i.status === 'running?');
    const next24 = d.items.filter((i) => i.status === 'planned' && i.start > now && i.start <= now + DAY).sort((a, b) => a.start - b.start);
    const nx = next24[0];
    C.strip.replaceChildren(
      h('span', { class: 'wl big', text: 'NOW' }),
      h('span', { class: 'cal-n' + (running.length ? ' live' : ''), text: `${running.length} running` }),
      running.slice(0, 4).map((i) => h('button', { class: 'chip cal-run', type: 'button', title: `${nameOf(i.agent)} · ${i.title} · since ${hm(i.start)} — show it`, onclick: () => focusItem(i) },
        '▶ ', h('strong', { text: nameOf(i.agent) }), ' ', h('span', { class: 'cal-run-t', text: i.title }))),
      due.length ? h('span', { class: 'muted', text: `(+${due.length} plan${due.length === 1 ? '' : 's'} due now, not confirmed)` }) : null,
      h('span', { class: 'cal-dot', text: '·' }),
      h('span', { class: 'cal-n', text: `${next24.length} planned next 24 h` }),
      h('span', { class: 'cal-dot', text: '·' }),
      h('span', { class: 'wl', text: 'NEXT' }),
      nx ? h('button', { class: 'chip cal-next', type: 'button', title: 'show it on the timeline', onclick: () => focusItem(nx) },
        h('strong', { text: nameOf(nx.agent) }), ' ', nx.title, h('span', { class: 'muted', text: ` at ${hm(nx.start)} (${rel(nx.start, now)})` }))
        : h('span', { class: 'muted', text: 'nothing planned — drag on an agent’s row to plan something' }),
      h('span', { class: 'grow' }),
      h('span', { class: 'muted small', title: 'refreshes every 5 s while this view is open', text: C.err ? '✕ ' + C.err : `updated ${new Date(C.d ? C.d.now * 1000 : Date.now()).toLocaleTimeString('en-GB')}` }));
  }

  function paint() {
    if (!C.tl) return;
    const d = C.d;
    if (!d) { C.tl.setData({ rows: [], items: [] }); paintStrip(); return; }
    C.byId = new Map(d.agents.map((a) => [a.id, a]));
    const palSig = d.agents.map((a) => a.id + a.model).join() + !!C.hermes;
    if (C.pal && C.pal._sig !== palSig) { C.pal._sig = palSig; paintPalette(); }
    C.byAgent = new Map();
    for (const i of d.items) { if (!C.byAgent.has(i.agent)) C.byAgent.set(i.agent, []); C.byAgent.get(i.agent).push(i); }
    C.tl.setData({ rows: buildRows(d, { busyOnly: C.busyOnly }), items: d.items, now: nowS() });
    paintStrip();
    renderInsp(false);
  }
  async function refresh() {
    if (!C.tl) return;
    const [a, b] = C.tl.range(), s = b - a;
    let from = Math.floor(a - s / 2), to = Math.ceil(b + s / 2);
    if (to - from > MAXW) { const m = (a + b) / 2; from = Math.floor(m - MAXW / 2); to = from + MAXW; }
    const seq = ++C.seq;
    try {
      const d = await Z.api(`/api/schedule?from=${from}&to=${to}`);
      if (seq !== C.seq || !C.tl) return;
      C.skew = d.now - Date.now() / 1000; C.err = '';
      let sd = d;
      if (!(from <= d.now - 60 && to >= d.now + DAY)) {
        try { sd = await Z.api(`/api/schedule?from=${Math.floor(d.now - HOUR)}&to=${Math.ceil(d.now + DAY)}`); } catch (e) { sd = null; }
        if (seq !== C.seq || !C.tl) return;
      }
      C.d = d; C.sd = sd; C.from = from; C.to = to;
      paint();
    } catch (e) {
      if (seq !== C.seq || !C.tl) return;
      C.err = e.message;
      if (!C.d) paint(); else paintStrip();
    }
  }
  function onRange([a, b]) {
    if (C.rangeLbl) C.rangeLbl.textContent = `${dayLabel(a)} ${hm(a)} → ${sameDay(a, b) ? '' : dayLabel(b) + ' '}${hm(b)} · ${dur(b - a)}`;
    for (const btn of C.spanBtns) btn.setAttribute('aria-pressed', String(Math.abs(Number(btn.dataset.span) - (b - a)) / (b - a) < 0.04));
    clearTimeout(C.spanT); C.spanT = setTimeout(() => LS('span', String(Math.round(b - a))), 400);
    if (C.d && (a < C.from || b > C.to)) { clearTimeout(C.refreshT); C.refreshT = setTimeout(refresh, 250); }
  }
  function onEsc(e) {
    if (e.key !== 'Escape') return;
    if (C.pop) { e.preventDefault(); closePop(); return; }
    if (C.sel && !e.target.closest('input, textarea, select')) closeInsp();
  }

  async function render() {
    leave();
    Z.track('reach', 'calendar');
    C.root = h('div', { class: 'cal', 'data-c': 'Calendar' });
    C.strip = h('div', { class: 'cal-strip plane', 'data-c': 'Calendar/Now', 'aria-live': 'polite' });
    C.rangeLbl = h('span', { class: 'cal-range mono', title: 'the time window on screen' });
    C.spanBtns = RANGES.map(([l, s]) => h('button', { class: 'chip', type: 'button', 'data-span': s, 'aria-pressed': 'false', title: `show ${l} around now`, text: l, onclick: () => C.tl && C.tl.span(s) }));
    const modeBtns = [['plan', '✎ Plan', 'drag on a row draws a plan (hold Shift to pan instead)'], ['pan', '✋ Pan', 'drag on a row moves through time (hold Shift to plan instead)']]
      .map(([m, l, t]) => h('button', { class: 'chip', type: 'button', 'data-mode': m, 'aria-pressed': String(C.mode === m), title: t, text: l, onclick: () => setMode(m) }));
    const busyBtn = h('button', { class: 'chip', type: 'button', 'aria-pressed': String(C.busyOnly), title: 'hide agents that have nothing in the loaded window', text: 'Only busy agents',
      onclick: () => { C.busyOnly = !C.busyOnly; busyBtn.setAttribute('aria-pressed', String(C.busyOnly)); LS('busy', C.busyOnly ? '1' : '0'); paint(); } });
    const bar = h('div', { class: 'cal-bar', 'data-c': 'Calendar/Toolbar' },
      h('button', { class: 'btn', type: 'button', text: 'Today', title: 'jump to now (T)', onclick: () => C.tl && C.tl.today() }),
      h('button', { class: 'btn cal-arrow', type: 'button', text: '‹', 'aria-label': 'earlier', title: 'earlier (←)', onclick: () => C.tl && C.tl.pan(-0.5) }),
      h('button', { class: 'btn cal-arrow', type: 'button', text: '›', 'aria-label': 'later', title: 'later (→)', onclick: () => C.tl && C.tl.pan(0.5) }),
      h('span', { class: 'cal-seg', role: 'group', 'aria-label': 'time range' }, C.spanBtns),
      C.rangeLbl, h('span', { class: 'grow' }),
      h('span', { class: 'wl', text: 'DRAG ON ROWS' }), h('span', { class: 'cal-seg', role: 'group', 'aria-label': 'what dragging on a row does' }, modeBtns),
      busyBtn);
    const legend = h('div', { class: 'cal-legend', 'aria-label': 'legend' },
      LEGEND.map(([cls, txt, ic]) => h('span', { class: 'cal-lg' }, h('span', { class: 'cal-sw ' + cls }, ic ? icon(ic) : null), txt)),
      h('span', { class: 'grow' }),
      h('span', { class: 'muted', text: 'drag the time axis · ← → or ‹ › move · pinch / ⌘-scroll zoom · scroll for more agents' }));
    const host = h('div', { class: 'cal-host well', 'data-c': 'Calendar/Grid' });
    C.insp = h('aside', { class: 'cal-insp well hidden', 'data-c': 'Calendar/Inspector', 'aria-label': 'details' });
    C.dropMin = clampNum(Number(LS('dropMin')) || NEW_BLOCK_MIN, MIN_PLAN_MIN, MAX_PLAN_MIN); C.dropProj = C.dropProj || '';
    C.pal = h('div', { class: 'cal-pal', 'data-c': 'Calendar/Palette' });
    loadHermes().then(() => { paintPalette(); if (C.tl) paint(); });
    C.root.append(C.strip, bar, C.pal, legend, h('div', { class: 'cal-main' }, host, C.insp));
    Z.$('#view').replaceChildren(C.root);
    const span = Math.min(31 * DAY, Math.max(HOUR, Number(LS('span')) || DAY)), now = Date.now() / 1000;
    C.tl = new Timeline(host, {
      labelW: 300, rowH: 52, groupH: 30, mode: C.mode, from: now - span / 4, to: now + span * 3 / 4,
      corner: [h('span', { class: 'wl', text: 'WHO · MODEL · NOW' }), h('span', { class: 'grow' }), h('span', { class: 'wl', text: 'WHEN →' })],
      label: labelOf, labelSig, who, onSelect: select, onPlan: openDraft, onMove: movePlan, onRange, barInfo,
      snapMin: SNAP_MIN, minPlanMin: MIN_PLAN_MIN, maxPlanMin: MAX_PLAN_MIN, planColors: PLAN_COLORS,
      hintEmpty: ([a, b]) => `Nothing scheduled ${sameDay(a, b) ? hm(a) : dayLabel(a) + ' ' + hm(a)} – ${sameDay(a, b) ? hm(b) : dayLabel(b) + ' ' + hm(b)}. ${C.mode === 'plan' ? 'Drag' : 'Shift+drag'} on an agent’s row to plan something, or zoom out (pinch, ⌘-scroll, 1w) to find past work.`,
      emptyText: () => (C.err ? `✕ The schedule could not be loaded (${C.err}). The core may be restarting; this retries every 5 s.`
        : !C.d ? 'Loading the schedule…'
          : C.busyOnly ? 'No agent has anything in this window. Turn off “Only busy agents”, press 1w, or zoom out.'
            : h('span', {}, 'No agents yet. Agents come from the graph: the Swarm personas and the native crew (sub-agents nest under their manager). ',
              h('button', { class: 'btn', type: 'button', text: 'Open Swarm', onclick: () => Z.go('swarm') }))),
    });
    onRange(C.tl.range());
    Z.api('/api/sources').then((d) => { C.sources = (d.projects || []).filter((x) => x.path).map((x) => ({ name: x.name, path: x.path })); }).catch(() => { C.sources = []; });
    document.addEventListener('keydown', onEsc);
    paint();
    await refresh();
    if (Z.calendarFocus && C.d) {
      const k = Z.calendarFocus; Z.calendarFocus = null;
      const it = C.d.items.find((i) => keyOf(i) === k);
      if (it) focusItem(it);
    }
    C.timer = setInterval(() => { if (Z.view === 'calendar' && !document.hidden && C.tl && !C.tl.busy) refresh(); }, 5000);
  }
  function leave() {
    clearInterval(C.timer); clearTimeout(C.refreshT); C.timer = 0;
    closePop();
    document.removeEventListener('keydown', onEsc);
    if (C.tl) { C.tl.destroy(); C.tl = null; }
    C.sel = null; C.d = null; C.sd = null; C.err = ''; C.inspSig = ''; C.seq++;
  }
  Z.register('calendar', { title: 'Calendar', render, leave });
  Z.calendar = { refresh: () => refresh(), keyOf, focus: (key) => { Z.calendarFocus = key; Z.go('calendar'); } };

  // ───────────────────────────── Z.miniTimeline ─────────────────────────────
  // "Next 12 h" for other views (Control): only agents that have something,
  // read-only; clicking a bar or a name opens the Calendar on that item.
  const minis = new Set();
  Z.miniTimeline = function miniTimeline(host, opts = {}) {
    const hours = opts.hours || 12;
    const sum = h('span', { class: 'mini-sum muted', text: 'loading…' });
    const body = h('div', { class: 'mini-body' });
    const el = h('div', { class: 'mini-tl', 'data-c': `Calendar/Next${hours}h` },
      h('div', { class: 'mini-head' }, h('span', { class: 'wl', text: `NEXT ${hours} H` }), sum, h('span', { class: 'grow' }),
        h('button', { class: 'btn ghost', type: 'button', text: 'Open Calendar ›', onclick: () => Z.go('calendar') })), body);
    host.append(el);
    let map = new Map(), seq = 0;
    const born = Date.now();
    const tl = new Timeline(body, {
      nav: false, readOnly: true, compact: true, labelW: opts.labelW || 150, rowH: 26, groupH: 26,
      who: (id) => { const a = map.get(id); return { name: a ? a.short || a.name : Z.nameOf(id), model: a ? a.model + (a.model_source === 'assigned' ? '' : ' (default)') : '' }; },
      label: (r) => {
        const a = r.agent;
        return h('button', { class: 'mini-who', type: 'button', title: `${a.name} · MODEL ${a.model}${a.model_source === 'assigned' ? '' : ' (default)'} · open the Calendar`, onclick: () => Z.go('calendar') },
          Z.glyph('agent', Z.monogram(a.short || a.name), Z.hueOf(a.id), 16), h('span', { class: 'mini-name', text: a.short || a.name }),
          h('span', { class: 'mini-model' + (a.model_source === 'assigned' ? '' : ' dflt'), text: shortModel(a.model) }));
      },
      labelSig: (r) => r.key + '|' + r.agent.model + '|' + r.agent.model_source,
      onSelect: (it) => { Z.calendarFocus = keyOf(it); Z.go('calendar'); },
      emptyText: () => h('span', {}, `Nothing scheduled in the next ${hours} h. `, h('button', { class: 'btn', type: 'button', text: 'Plan something in Calendar ›', onclick: () => Z.go('calendar') })),
    });
    const m = {
      el, tl, last: 0,
      async refresh() {
        if (!el.isConnected) { if (Date.now() - born > 5000) m.destroy(); return; }
        const s = ++seq; m.last = Date.now();
        const now = Date.now() / 1000, from = Math.floor(now - 30 * MIN), to = Math.ceil(now + hours * HOUR);
        try {
          const d = await Z.api(`/api/schedule?from=${from}&to=${to}`);
          if (s !== seq) return;
          map = new Map(d.agents.map((a) => [a.id, a]));
          const rows = buildRows(d, { flat: true });
          tl.setRange(d.now - 30 * MIN, d.now + hours * HOUR);
          tl.setData({ rows, items: d.items, now: d.now });
          const run = d.items.filter((i) => i.status === 'running').length, plan = d.items.filter((i) => i.status === 'planned' && i.start > d.now).length;
          sum.textContent = `${run} running · ${plan} planned · ${rows.length} agent${rows.length === 1 ? '' : 's'}`;
        } catch (e) { if (s === seq) sum.textContent = '✕ schedule unavailable: ' + e.message; }
      },
      destroy() { clearInterval(m.timer); minis.delete(m); tl.destroy(); el.remove(); },
    };
    m.timer = setInterval(() => { if (!document.hidden) m.refresh(); }, 15000);
    minis.add(m);
    m.refresh();
    return m;
  };

  // Refresh when the overview says something changed (new events / runs).
  Z.hooks.push((o, changed) => {
    if (!changed) return;
    const t = Date.now();
    if (Z.view === 'calendar' && C.tl && !C.tl.busy && t - C.lastHook > 1500) { C.lastHook = t; refresh(); }
    for (const m of [...minis]) if (t - m.last > 3000) m.refresh();
  });
})();
