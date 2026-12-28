// Calendar: WHO (agent) does WHAT, WHEN, with WHICH MODEL and WHY — a team timeline.
//   Z.Timeline      lanes × time. Its own camera (no Z.panzoom): drag / wheel pans,
//                   ⌘/ctrl-scroll or pinch zooms about the cursor, every change glides
//                   with the smoothing law below. Horizontal or vertical orientation,
//                   linear or logarithmic time, a live NOW anchor in --cal-accent.
//   Z.miniTimeline  compact read-only "Next 12 h" strip other views embed.
//   view 'calendar' toolbar (zoom 1 day · 3 days · week · ∞ loops), agent palette
//                   (drag an agent anywhere on the calendar → its lane appears),
//                   team blocks (work · break · exchange · deadline), ↻ recurring blocks,
//                   ∞ = 24 h clock: one ring per agent, routines and repeating blocks as arcs, past turns faint.
//   trails (kind 'turn' = a finished or running agent turn, kind 'order' from a routine): agent colour,
//                   outcome mark, project; a minimum size and up to 4 tracks keep short turns readable.
//   goal steps (kind 'goal', from the relay): agent colour + step shape (Z.stepMark),
//                   hand-off lines between steps, drag = move the goal. Lanes by
//                   agent (power order) or by project. Words: docs/FLEET.md.
//
// ── THE MATHS (all tunables live in CAM / LOOP below and are passed down as params) ──
//  Time is stored relative to NOW, so the present is the anchor and stays put on screen:
//     d = t − now                                   (seconds; past < 0 < future)
//  Perceived time u = warp(d):
//     linear  warp(d) = d
//     log     warp(d) = sgn(d) · T · ln(1 + |d|/T)    T = CAM.logKnee
//             ≈ linear within ±T of now (detail), logarithmic beyond (far future compressed);
//             inverse  d = sgn(u) · T · (e^{|u|/T} − 1).
//  Camera: the lane shows u ∈ [v0, v0 + V] over L pixels:
//     p = (u − v0) / V · L          u = v0 + p / L · V
//  Smoothing (frame-rate independent exponential approach = a critically-damped
//  first-order system with time constant τ = CAM.tau):
//     x ← x* + (x − x*) · e^{−dt/τ}       ~95 % of the way after 3τ
//  applied to ln V (zoom feels uniform per factor) and to v0 (pan).
//  Zoom about a point: with the cursor at fraction f = p/L over u_c, we keep
//     v0 = u_c − f · V   on every frame, so the point under the cursor never moves.
//  Wheel / pinch zoom factor = e^{deltaY · CAM.wheelK}.
'use strict';
(() => {
  const { h } = Z;
  const MIN = 60, HOUR = 3600, DAY = 86400;
  const MAXW = 62 * DAY - 120;                        // server window limit
  /** Camera tunables — see THE MATHS above. */
  const CAM = {
    tau: 0.12,              // s, smoothing time constant
    logKnee: 2 * HOUR,      // T: span around now that stays (almost) linear in log mode
    minSpan: 20 * MIN,      // narrowest view (perceived seconds)
    maxSpan: MAXW,          // widest view
    nowFrac: 1 / 2,         // where NOW sits when a zoom preset is chosen: as much past (trails) as future (plans)
    wheelK: 0.0022,         // wheel/pinch zoom gain
    eps: 1e-3,              // settle threshold (relative)
  };
  const ZOOMS = [['6h', '6 hours', 6 * HOUR], ['1d', '1 day', DAY], ['3d', '3 days', 3 * DAY], ['1w', 'week', 7 * DAY], ['loop', '∞ loops', 0]];
  const STEPS = [5 * MIN, 10 * MIN, 15 * MIN, 30 * MIN, HOUR, 2 * HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR, DAY, 2 * DAY, 7 * DAY];
  const LOG_TICKS = [0, 15 * MIN, 30 * MIN, HOUR, 2 * HOUR, 4 * HOUR, 8 * HOUR, 12 * HOUR, DAY, 2 * DAY, 3 * DAY, 7 * DAY, 14 * DAY, 28 * DAY, 56 * DAY];
  const DISC = [['build', 'Build'], ['quality', 'Quality'], ['design', 'Design'], ['intelligence', 'Intelligence'], ['infra', 'Infra']];
  const MODEL_NONE = 'none — runs commands only';
  const ACCENT_DEFAULT = '#06B6D4';                    // the blue NOW line the owner likes
  // Plan-editing knobs.
  const SNAP_MIN = 15, MIN_PLAN_MIN = 15, MAX_PLAN_MIN = 24 * 60, NEW_BLOCK_MIN = 60, DRAG_PX = 4;
  const PLAN_COLORS = { sat: 62, light: 56, alpha: 0.9 };
  const MAX_FOLDERS = 12;                              // mirrors schedule::MAX_FOLDERS
  const DROP_LENS = [15, 30, 60, 120, 240];
  const BLOCK_KINDS = [['work', 'work'], ['break', 'break'], ['exchange', 'exchange ⇄'], ['deadline', 'deadline ◆']];
  const REPEATS = [['', 'one-off', null], ['60', 'every hour', { every_min: 60 }], ['120', 'every 2 h', { every_min: 120 }], ['240', 'every 4 h', { every_min: 240 }],
    ['1440', 'daily', { every_min: 1440 }], ['wd', 'weekdays', { every_min: 1440, days: [0, 1, 2, 3, 4] }], ['10080', 'weekly', { every_min: 10080 }]];
  const MAX_OCC = 400;                                 // client-side expansion cap per plan
  /** ∞ loop view geometry (px in the SVG's own coordinates). */
  const LOOP = { size: 560, r0: 80, rMax: 236, ring: 22, gap: 3, labelR: 0, maxRings: 12 };
  /** Trails (agent turns, routine runs): narrowest painted size per status in px, and how many tracks a crowded lane may use. */
  const TRAIL = { min: 7, failed: 12, running: 16, interrupted: 12, planned: 16, tracks: 4 };

  // ── pure maths ──
  const clampNum = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
  const snapTime = (t, snapSecs) => Math.round(t / snapSecs) * snapSecs;
  /** warp(d): perceived offset from now (see THE MATHS). */
  const warp = (d, T, log) => (log ? Math.sign(d) * T * Math.log1p(Math.abs(d) / T) : d);
  const unwarp = (u, T, log) => (log ? Math.sign(u) * T * Math.expm1(Math.abs(u) / T) : u);
  /** Exponential approach of x to target after dt seconds with time constant tau. */
  const smooth = (x, target, dt, tau) => target + (x - target) * Math.exp(-dt / tau);
  const toPx = (u, v0, V, L) => (u - v0) / V * L;
  const fromPx = (p, v0, V, L) => v0 + p / L * V;
  /** Move [s0,e0] by dt seconds, start snapped; duration kept. */
  const moveSpan = (s0, e0, dt, snapSecs) => { const ns = snapTime(s0 + dt, snapSecs); return [ns, ns + (e0 - s0)]; };
  /** Drag one edge ('l' | 'r') by dt seconds; snapped, duration clamped to [minSecs, maxSecs]. */
  const resizeSpan = (s0, e0, dt, edge, snapSecs, minSecs, maxSecs) => (edge === 'l'
    ? [clampNum(snapTime(s0 + dt, snapSecs), e0 - maxSecs, e0 - minSecs), e0]
    : [s0, clampNum(snapTime(e0 + dt, snapSecs), s0 + minSecs, s0 + maxSecs)]);
  const spanMinutes = (a, b, minMin, maxMin) => clampNum(Math.round((b - a) / 60), minMin, maxMin);
  /**
   * Occurrences of a repeating plan that overlap [from, to].
   * k-th candidate start s_k = start + k·Δ, Δ = every_min·60. A candidate is kept when its
   * local weekday ∈ days (if set) and s_k ≤ until (if set); at most `count` kept (if set).
   * Returns [{k, start, end}] (k = 0 is the plan itself), capped at maxN.
   */
  function expandRepeat(p, from, to, maxN) {
    const r = p && p.repeat;
    if (!r || !(r.every_min > 0)) return [];
    const step = r.every_min * 60, len = (p.minutes || 0) * 60, out = [];
    const days = Array.isArray(r.days) && r.days.length ? new Set(r.days) : null;
    const limit = r.until ? Math.min(to, r.until) : to;
    let k = r.count || days ? 0 : Math.max(0, Math.floor((from - len - p.start) / step));
    let kept = 0, guard = 0;
    for (; guard < 20000 && out.length < maxN; k++, guard++) {
      const s = p.start + k * step;
      if (s > limit) break;
      if (days && !days.has(isoDay(s))) continue;
      kept++;
      if (r.count && kept > r.count) break;
      if (s + len >= from) out.push({ k, start: s, end: s + len });
    }
    return out;
  }
  /** "every 2 h · Mon–Fri · ×10 · until 20 Dec" */
  /** ISO weekday 0 = Monday … 6 = Sunday, same numbering as the backend (src/schedule.rs). */
  const isoDay = (unix) => (new Date(unix * 1000).getDay() + 6) % 7;
  function repeatText(r) {
    if (!r || !(r.every_min > 0)) return 'one-off';
    const m = r.every_min, dn = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']; // ISO: 0 = Monday (matches src/schedule.rs)
    const ev = m === 1440 ? 'daily' : m === 10080 ? 'weekly' : m % 1440 === 0 ? `every ${m / 1440} d` : m % 60 === 0 ? `every ${m / 60} h` : `every ${m} min`;
    const ds = Array.isArray(r.days) && r.days.length ? (r.days.join() === '0,1,2,3,4' ? 'Mon–Fri' : r.days.map((d) => dn[d]).join(',')) : '';
    return [ev, ds, r.count ? '×' + r.count : '', r.until ? 'until ' + new Date(r.until * 1000).toLocaleDateString('en-GB', { day: '2-digit', month: 'short' }) : ''].filter(Boolean).join(' · ');
  }
  /** Seconds since local midnight → angle on a 24 h clock (0 h at the top, clockwise). */
  const dayAngle = (secOfDay) => secOfDay / DAY * 2 * Math.PI - Math.PI / 2;
  const secOfDay = (t) => { const d = new Date(t * 1000); return d.getHours() * HOUR + d.getMinutes() * MIN + d.getSeconds(); };
  const polar = (cx, cy, r, a) => [cx + r * Math.cos(a), cy + r * Math.sin(a)];
  /** SVG path of an annular sector between angles a0 → a1 (clockwise), radii r0 < r1. */
  function arcPath(cx, cy, r0, r1, a0, a1) {
    const span = Math.min(a1 - a0, 2 * Math.PI - 1e-4), large = span > Math.PI ? 1 : 0, b = a0 + span;
    const [x0, y0] = polar(cx, cy, r1, a0), [x1, y1] = polar(cx, cy, r1, b), [x2, y2] = polar(cx, cy, r0, b), [x3, y3] = polar(cx, cy, r0, a0);
    return `M${x0} ${y0}A${r1} ${r1} 0 ${large} 1 ${x1} ${y1}L${x2} ${y2}A${r0} ${r0} 0 ${large} 0 ${x3} ${y3}Z`;
  }
  const agentColor = (hue, c) => `hsl(${hue} ${c.sat}% ${c.light}% / ${c.alpha})`;

  // ── text helpers ──
  const durOf = (s) => dur(s);
  /** When does the block pop out: "in 2 h 5 min" · "running · 20 min left" · "ended 1 h ago". */
  const popText = (start, end, now) => (start > now ? '⏱ in ' + durOf(start - now) : end > now ? '▶ ' + durOf(end - now) + ' left' : '✓ ended ' + durOf(now - end) + ' ago');
  const folderLabel = (f) => String(f).replace(/\/+$/, '').split('/').pop() || f;
  const KIND = { run_step: 'Pipeline step', order: 'Standing order', plan: 'Plan', goal: 'Goal step', turn: 'Agent turn' };
  const PK = { work: 'Work', break: 'Break', exchange: 'Exchange', deadline: 'Deadline' };
  const CHIP = { done: 'ok', running: 'running', planned: 'pending', failed: 'error', skipped: 'skipped', denied: 'denied', 'done?': 'info', 'running?': 'pending', waiting: 'skipped', blocked: 'warn', interrupted: 'warn' };
  const WORD = { done: '✓ done', running: '▶ running', planned: '… planned', failed: '✕ failed', skipped: '↷ skipped', denied: '⊘ denied', 'done?': '? time passed', 'running?': '? due now', waiting: '○ goal not started', blocked: '! needs you', interrupted: '‖ interrupted' };
  const SYM = { done: '✓ ', running: '▶ ', failed: '✕ ', skipped: '↷ ', denied: '⊘ ', 'done?': '? ', 'running?': '? ', interrupted: '‖ ' };
  const LEGEND = [['pk-work', 'work'], ['pk-break', 'break'], ['pk-exchange', 'exchange ⇄'], ['pk-deadline', 'deadline ◆']];
  const TRAIL_LEGEND = [['k-turn tlc-done', '✓ agent turn'], ['k-turn tlc-running', '▶ running'], ['k-turn tlc-failed', '✕ failed'], ['k-turn tlc-interrupted', '‖ interrupted'], ['k-order tlc-planned', '↻ planned routine']];
  const MARKS = [['done', 'done'], ['running', 'now', { frac: 0.6 }], ['next', 'next', { n: '1' }], ['later', 'later'], ['blocked', 'needs you']];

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
  const relShort = (d) => { const a = Math.abs(d), s = d < 0 ? '−' : '+'; return a < HOUR ? s + Math.round(a / MIN) + 'm' : a < DAY ? s + Math.round(a / HOUR) + 'h' : a < 14 * DAY ? s + Math.round(a / DAY) + 'd' : s + Math.round(a / 7 / DAY) + 'w'; };
  const rel = (t, now) => { const d = t - now; return Math.abs(d) < 60 ? 'now' : d > 0 ? 'in ' + dur(d) : dur(-d) + ' ago'; };
  const whenText = (it, now) => {
    const end = it.status === 'running' ? Math.max(it.end, now) : it.end;
    const span = `${sameDay(it.start, now) ? 'today' : dayLabel(it.start)} ${hm(it.start)}–${sameDay(it.start, end) ? '' : dayLabel(end) + ' '}${hm(end)} · ${dur(end - it.start)}`;
    const r = it.start > now ? 'starts ' + rel(it.start, now) : end < now ? 'ended ' + rel(end, now) : it.status === 'running' ? 'running for ' + dur(now - it.start) : 'in its window now';
    return span + ' · ' + r;
  };
  // ── identity ──
  // One key per block. Turns, pipeline steps and orders also carry their start, so items that share a
  // source never collapse into one bar. Plans and goals move when dragged: their key must NOT hold the start.
  const TIMED = new Set(['turn', 'run_step', 'order']);
  const baseKey = (it) => it.source + '|' + it.agent;
  const keyOf = (it) => baseKey(it) + (TIMED.has(it.kind) ? '|' + Math.round(it.start) : '');
  /** The source alone names one occurrence ("routine r1#4", "agent turn w@17…"): follow it when its start shifts. */
  const ownSource = (it) => TIMED.has(it.kind) && /[#@]\d+/.test(it.source || '');
  /** Item for a key. An overdue routine's start moves with the clock, so fall back to the same occurrence. */
  function findItem(items, key) {
    if (!key) return null;
    return items.find((i) => keyOf(i) === key) || items.find((i) => ownSource(i) && baseKey(i) === key.replace(/\|-?\d+$/, '')) || null;
  }
  const routineId = (it) => { const m = it.kind === 'order' && /^routine ([^#@\s]+)/.exec(it.source || ''); return m ? m[1] : ''; };
  /** Work of the terminal agents: past turns and planned routine runs. */
  const isTrail = (it) => it.kind === 'turn' || !!routineId(it);
  const minPx = (it) => (isTrail(it) ? TRAIL[it.status] || TRAIL.min : 4);
  const isTerm = (id) => String(id || '').startsWith('term:');
  const plainName = (id) => String(Z.nameOf(id)).replace(/^term:/, '');
  const planId = (it) => { const m = /plan #(\d+)/.exec(it.source || ''); return m ? Number(m[1]) : 0; };
  const goalRef = (it) => { const m = /goal #(\d+) step (\d+)/.exec(it.source || ''); return m ? { id: Number(m[1]), i: Number(m[2]) - 1 } : null; };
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
  // rows:  [{key, kind:'agent'|'group'|'drop', id?, ids:[agentIds], label?, compact?}]
  // items: schedule items ({agent, kind, title, start, end, status, pk?, with?, repeat?, mirror?…})
  class Timeline {
    constructor(host, opts = {}) {
      const o = this.o = Object.assign({ rows: [], items: [], labelW: 300, labelH: 64, colW: 168, rowH: 44, groupH: 30, nav: true, readOnly: false, compact: false, vertical: false, log: false, cam: CAM }, opts);
      this.vert = !!o.vertical; this.log = !!o.log; this.c = o.cam;
      this.skew = o.now != null ? o.now - Date.now() / 1000 : 0;
      this.v = { v0: -6 * HOUR, V: DAY, tv0: -6 * HOUR, tV: DAY, anchor: null };
      this.L = 800; this.rowEls = new Map(); this.selKey = null; this.busy = false; this.dirty = false;
      this.raf = 0; this.lastTs = 0; this.live = []; this.ghosts = new Set(); this.flashUntil = 0;
      this.axis = h('div', { class: 'tl-axis', 'data-c': 'Timeline/Axis', title: 'WHEN — drag to move in time · pinch or ⌘/ctrl+scroll to zoom' });
      this.corner = h('div', { class: 'tl-corner' }, o.corner || null);
      this.bg = h('div', { class: 'tl-bg', 'aria-hidden': 'true' });
      this.links = h('div', { class: 'tl-links', 'aria-hidden': 'true' });
      this.nowEl = h('div', { class: 'tl-now' });
      this.nowLbl = h('span', { class: 'tl-now-lbl mono' });
      this.nowAx = h('div', { class: 'tl-now-ax' }, this.nowLbl);
      this.rowsEl = h('div', { class: 'tl-rows', role: 'list' });
      this.scroll = h('div', { class: 'tl-scroll', 'data-c': 'Timeline/Rows' }, this.rowsEl);
      this.hint = h('div', { class: 'tl-hint hidden', 'aria-live': 'polite' });
      this.tip = h('div', { class: 'tl-tip hidden', role: 'tooltip' });
      this.root = h('div', { class: 'tl' + (o.compact ? ' tl-compact' : '') + (o.readOnly ? ' tl-ro' : '') + (this.vert ? ' vert' : ' horiz') + (this.log ? ' log' : ''), 'data-c': 'Timeline', tabindex: '0',
        'aria-label': 'Timeline: lanes are agents, time runs ' + (this.vert ? 'top to bottom' : 'left to right') + '. ← → move, + − zoom, T jumps to now.' },
      h('div', { class: 'tl-top' }, this.corner, this.axis), this.scroll, this.hint, this.tip);
      this.root.style.setProperty('--tl-label-w', o.labelW + 'px');
      this.root.style.setProperty('--tl-label-h', o.labelH + 'px');
      this.root.style.setProperty('--tl-row-h', o.rowH + 'px');
      this.root.style.setProperty('--tl-col-w', o.colW + 'px');
      host.append(this.root);
      if (o.nav) {
        this.onWheel = (e) => this.wheel(e);
        this.root.addEventListener('wheel', this.onWheel, { passive: false });
        this.root.addEventListener('pointerdown', (e) => this.panDown(e));
        this.onKey = (e) => this.key(e);
        document.addEventListener('keydown', this.onKey);
      }
      this.ro = new ResizeObserver(() => this.schedule());
      this.ro.observe(this.root);
      this.tickT = setInterval(() => { if (!document.hidden) this.schedule(); }, 1000);
      this.setRange(o.from != null ? o.from : this.now() - 6 * HOUR, o.to != null ? o.to : this.now() + 18 * HOUR);
      this.renderRows();
    }

    // ── camera (see THE MATHS) ──
    now() { return Date.now() / 1000 + this.skew; }
    w(d) { return warp(d, this.c.logKnee, this.log); }
    uw(u) { return unwarp(u, this.c.logKnee, this.log); }
    xOf(t) { return toPx(this.w(t - this.now()), this.v.v0, this.v.V, this.L); }
    tOf(p) { return this.now() + this.uw(fromPx(p, this.v.v0, this.v.V, this.L)); }
    range() { return [this.tOf(0), this.tOf(this.L)]; }
    pps() { return this.L / this.v.V; }                         // exact in linear mode
    clampV(V) { return clampNum(V, this.c.minSpan, this.w(this.c.maxSpan)); }
    /** Show real times [a, b]; glides there when animate. */
    setRange(a, b, animate) {
      if (!(b > a)) return;
      const n = this.now(), u0 = this.w(a - n), V = this.clampV(this.w(b - n) - u0), cam = this.v;
      cam.tv0 = u0; cam.tV = V; cam.anchor = null;
      if (!animate) { cam.v0 = u0; cam.V = V; }
      this.schedule();
    }
    /** Zoom preset: span s seconds with NOW at nowFrac. */
    span(s, animate = true) { const n = this.now(), f = this.c.nowFrac; this.setRange(n - s * f, n + s * (1 - f), animate); }
    today() { const [a, b] = this.range(); this.span(b - a); }
    pan(frac) { const cam = this.v; cam.tv0 += frac * cam.tV; cam.anchor = null; this.schedule(); }
    /** Multiply the target span by factor keeping the time at pixel p fixed. */
    zoomAt(p, factor) {
      const cam = this.v;
      cam.anchor = { uc: fromPx(p, cam.v0, cam.V, this.L), f: p / this.L };
      cam.tV = this.clampV(cam.tV * factor);
      this.schedule();
    }
    /** Zoom about NOW when it is on screen, otherwise about the centre. */
    zoom(factor) { const x = this.xOf(this.now()); this.zoomAt(x >= 0 && x <= this.L ? x : this.L / 2, factor); }
    /** Slider: set the span (perceived seconds) directly, anchored like zoom(). */
    setSpanU(V) { this.zoom(this.clampV(V) / this.v.tV); }
    setLog(log) {
      const [a, b] = this.range(), [ta, tb] = [this.now() + this.uw(this.v.tv0), this.now() + this.uw(this.v.tv0 + this.v.tV)];
      this.log = !!log; this.root.classList.toggle('log', this.log);
      this.setRange(a, b, false); this.setRange(ta, tb, true);
    }
    /** One animation step; returns true while still moving. */
    step(dt) {
      const cam = this.v, tau = this.c.tau, eps = this.c.eps;
      cam.V = Math.exp(smooth(Math.log(cam.V), Math.log(cam.tV), dt, tau));
      if (cam.anchor) { cam.v0 = cam.anchor.uc - cam.anchor.f * cam.V; cam.tv0 = cam.anchor.uc - cam.anchor.f * cam.tV; }
      else cam.v0 = smooth(cam.v0, cam.tv0, dt, tau);
      const done = Math.abs(Math.log(cam.tV / cam.V)) < eps && Math.abs(cam.tv0 - cam.v0) < cam.V * eps;
      if (done) { cam.V = cam.tV; cam.v0 = cam.tv0; cam.anchor = null; }
      return !done;
    }
    snapStep() { return (this.o.snapMin || SNAP_MIN) * MIN; }
    snap(t) { return snapTime(t, this.snapStep()); }
    along(ev, box) { return this.vert ? ev.clientY - box.top : ev.clientX - box.left; }
    laneBox() { const re = [...this.rowEls.values()].find((r) => r.row.kind !== 'group'); return (re ? re.lane : this.axis).getBoundingClientRect(); }

    // ── input ──
    wheel(e) {
      if (e.target.closest('[data-own-wheel], .cal-pop')) return;
      const box = this.laneBox(), p = this.along(e, box);
      if (e.ctrlKey || e.metaKey) {                              // pinch arrives as ctrl+wheel
        e.preventDefault(); this.hideTip();
        this.zoomAt(clampNum(p, 0, this.L), Math.exp(e.deltaY * this.c.wheelK));
        return;
      }
      const main = this.vert ? e.deltaY : e.deltaX, cross = this.vert ? e.deltaX : e.deltaY;
      if (Math.abs(main) <= Math.abs(cross)) return;             // native scroll through lanes
      e.preventDefault(); this.hideTip();
      const cam = this.v; cam.anchor = null; cam.tv0 += main / this.L * cam.tV; this.schedule();
    }
    panDown(e) {
      if (e.defaultPrevented || (e.button !== 0 && e.button !== 1)) return;
      const t = e.target;
      if (t.closest('button, input, select, textarea, a, [data-no-pan], .tl-bar, .tl-label, .tl-tip')) return;
      const onLane = t.closest('.tl-lane');
      if (onLane && e.button === 0 && !e.shiftKey && onLane._re && onLane._re.row.kind === 'agent' && !onLane._re.row.fixed && !this.o.readOnly && this.o.onPlan) return;
      if (!onLane && !t.closest('.tl-axis, .tl-corner')) return;
      e.preventDefault();
      const p0 = this.vert ? e.clientY : e.clientX, v00 = this.v.v0;
      let moved = false;
      try { this.root.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      const move = (ev) => {
        const dp = (this.vert ? ev.clientY : ev.clientX) - p0;
        if (!moved && Math.abs(dp) < DRAG_PX) return;
        if (!moved) { moved = true; this.root.classList.add('panning'); this.hideTip(); }
        const cam = this.v; cam.anchor = null; cam.v0 = cam.tv0 = v00 - dp / this.L * cam.V; this.schedule();
      };
      const up = () => { this.root.removeEventListener('pointermove', move); this.root.removeEventListener('pointerup', up); this.root.removeEventListener('pointercancel', up); this.root.classList.remove('panning'); };
      this.root.addEventListener('pointermove', move); this.root.addEventListener('pointerup', up); this.root.addEventListener('pointercancel', up);
    }
    key(e) {
      if (e.metaKey || e.ctrlKey || e.altKey || e.target.closest('input, textarea, select, [contenteditable]')) return;
      const hover = this.root.matches(':hover'), focus = this.root.contains(document.activeElement);
      if (!hover && !focus) return;
      const back = this.vert ? 'ArrowUp' : 'ArrowLeft', fwd = this.vert ? 'ArrowDown' : 'ArrowRight';
      if (e.key === back || e.key === fwd) { e.preventDefault(); this.pan(e.key === back ? -0.25 : 0.25); }
      else if (e.key === '+' || e.key === '=') this.zoom(0.8);
      else if (e.key === '-') this.zoom(1.25);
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
      for (const it of items) { const k = this.o.laneOf ? this.o.laneOf(it) : it.agent; if (k == null) continue; if (!by.has(k)) by.set(k, []); by.get(k).push(it); }
      const seen = new Set(), order = [];
      this.live = [];
      for (const r of rows) {
        const re = this.rowEls.get(r.key) || this.makeRow(r);
        re.row = r; seen.add(r.key); order.push(re.el);
        const group = r.kind === 'group';
        re.el.className = 'tl-row ' + (r.kind || 'agent') + (r.collapsed ? ' collapsed' : '') + (r.depth ? ' sub' : '') + (r.fresh ? ' fresh' : '');
        const size = group ? this.o.groupH : this.vert ? this.o.colW : this.o.rowH;
        re.el.style[this.vert ? 'width' : 'height'] = size + 'px';
        const sig = (this.o.labelSig ? this.o.labelSig(r) : r.key + '|' + (r.label || '')) + this.vert;
        if (re.sig !== sig) { re.sig = sig; re.label.replaceChildren(this.o.label ? this.o.label(r, this.vert) : h('span', { class: 'tl-lbl-text', text: r.label || r.key })); }
        const its = [];
        for (const id of r.ids || []) for (const it of by.get(id) || []) its.push(it);
        its.sort((a, b) => a.start - b.start);
        this.syncBars(re, its, group || !!r.compact, size);
      }
      for (const [k, re] of this.rowEls) if (!seen.has(k)) { re.el.remove(); this.rowEls.delete(k); }
      const cur = [...this.rowsEl.children].filter((c) => c.classList.contains('tl-row'));
      if (cur.length !== order.length || cur.some((c, i) => c !== order[i])) this.rowsEl.replaceChildren(this.bg, this.links, ...order);
      else if (!this.bg.parentNode) this.rowsEl.prepend(this.bg, this.links);
      if (!rows.some((r) => r.kind !== 'drop')) {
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
    /** Cross-axis placement: top/height (horizontal) or left/width (vertical). */
    cross(el, off, size) { el.style[this.vert ? 'left' : 'top'] = off + 'px'; el.style[this.vert ? 'width' : 'height'] = size + 'px'; }
    syncBars(re, its, compact, H) {
      const keep = new Set(), keys = new Set(its.map(keyOf));
      for (const it of its) {
        const key = keyOf(it); keep.add(key);
        let b = re.bars.get(key);
        if (!b && ownSource(it)) {                         // same occurrence, new start: keep its bar (focus, selection)
          const old = [...re.bars].find(([k, x]) => !keys.has(k) && ownSource(x._it) && baseKey(x._it) === baseKey(it));
          if (old) { b = old[1]; re.bars.delete(old[0]); re.bars.set(key, b); if (this.selKey === old[0]) this.selKey = key; }
        }
        if (!b) { b = this.makeBar(); re.bars.set(key, b); re.lane.append(b); }
        b._it = it;
        const movable = !compact && !this.o.readOnly && !!this.o.onMove && !it.mirror && (it.kind === 'plan' || (it.kind === 'goal' && !!this.o.canMove && this.o.canMove(it)));
        const pk = it.kind === 'plan' ? ' pk-' + (it.pk || 'work') : '';
        b.className = 'tl-bar tlc-' + stCls(it.status) + ' k-' + it.kind + pk + (it.mirror ? ' mirror' : '') + (it.repeat ? ' rec' : '') + (it.estimated ? ' est' : '') + (isTrail(it) ? ' is-trail' : '') + (compact ? ' tl-mark' : '') + (movable ? ' tl-movable' : '') + (key === this.selKey ? ' sel' : '');
        const text = (it.estimated && it.kind !== 'goal' ? '≈ ' : '') + (it.kind === 'goal' ? '' : SYM[it.status] || '') + (it.pk === 'exchange' ? '⇄ ' : '') + it.title;
        const extra = !compact && (it.kind === 'plan' || it.kind === 'goal') && this.o.barInfo ? this.o.barInfo(it) : null;
        const mk = extra && extra.mark, grips = movable && it.kind === 'plan';
        const pop = extra ? popText(it.start, it.end, this.now()) : '', trail = isTrail(it) ? this.trailInfo(it) : null;
        if (trail) b.style.setProperty('--agent-c', trail.color);
        const sig = compact ? '' : text + '|' + movable + '|' + it.kind + '|' + pop + '|' + !!it.repeat + '|' + (mk ? JSON.stringify([mk.state, mk.n, Math.round((mk.frac || 0) * 50)]) : '') + '|' + (extra ? extra.agentName + extra.withName + extra.folders.join('\u0001') : '') + (trail ? '|' + trail.mark + trail.place + trail.title : '');
        if (extra) { b.style.setProperty('--agent-c', agentColor(extra.hue, this.o.planColors || PLAN_COLORS)); b.classList.add('k-plan-rich'); }
        if (b._sig !== sig) {
          b._sig = sig;
          const grip = (edge) => h('span', { class: 'tl-grip ' + edge, 'data-edge': edge, title: edge === 'l' ? 'drag to change the start' : 'drag to change the end' });
          const rec = it.repeat ? h('span', { class: 'tl-rec', title: repeatText(it.repeat), text: '↻' }) : null;
          if (trail && !compact) b.replaceChildren(h('span', { class: 'tn-o', text: trail.mark }), h('span', { class: 'tn-b' }, h('span', { class: 'tn-p', text: trail.place }), h('span', { class: 'tn-t', text: trail.title })));
          else b.replaceChildren(mk ? Z.stepMark(mk.state, Object.assign({ size: 18 }, mk)) : compact || extra ? null : icon(it.kind),
            compact ? null : extra
              ? h('span', { class: 'tl-bar-body' },
                h('span', { class: 'tl-bar-l1' }, rec, h('span', { class: 'tl-bar-t', text }), h('span', { class: 'tl-bar-pop mono', text: pop })),
                h('span', { class: 'tl-bar-l2' }, h('span', { class: 'tl-bar-who', text: extra.agentName + (extra.withName ? ' ⇄ ' + extra.withName : '') }),
                  extra.folders.map((f) => h('span', { class: 'tl-fchip', title: f, text: '📁 ' + folderLabel(f) }))))
              : h('span', { class: 'tl-bar-t', text }),
            grips ? grip('l') : null, grips ? grip('r') : null);
        }
        const who = this.o.who ? this.o.who(it.agent).name : plainName(it.agent);
        b.setAttribute('aria-label', `${(it.kind === 'plan' && PK[it.pk]) || (it.kind === 'turn' ? 'Agent turn, ' : '') + (WORD[it.status] || it.status)} · ${who}${trail && it.project ? ' · ' + it.project : ''} · ${it.title} · ${hm(it.start)}–${hm(it.end)}`);
        if (it.status === 'running') this.live.push(b);
      }
      for (const [k, b] of re.bars) if (!keep.has(k)) { b.remove(); re.bars.delete(k); }
      re.its = its; re.compact = compact; re.H = H;
      this.layout(re);
    }
    /** What a trail block says: outcome, project (the agent in project lanes), what was asked. */
    trailInfo(it) {
      return { mark: it.kind === 'order' ? '↻' : (SYM[it.status] || '✓').trim(), place: (this.o.trailPlace && this.o.trailPlace(it)) || it.project || 'no project',
        title: routineId(it) ? String(it.title || '').replace(/^↻\s*/, '').replace(' · ' + it.project, '') : it.title, color: agentColor(Z.hueOf(it.agent), this.o.planColors || PLAN_COLORS) };
    }
    /**
     * Greedy tracks keep overlaps visible. Trail blocks have a minimum painted size, so overlap is judged in
     * pixels at the zoom being glided to; in a lane with trails only the crowded stretches are split into tracks.
     */
    layout(re) {
      const { its = [], compact, H } = re, cam = this.v, now = this.now();
      re.laidV = cam.tV; re.laidL = this.L;
      const px = (t) => toPx(this.w(t - now), 0, cam.tV, this.L), trails = its.some(isTrail), cap = trails ? TRAIL.tracks : 3, put = [];
      let g = { ends: [] }, reach = -Infinity;
      for (const it of its) {
        const a = px(it.start), z = Math.max(px(it.status === 'running' ? Math.max(it.end, now) : it.end), trails ? a + minPx(it) : a);
        if (trails && a >= reach) g = { ends: [] };
        const ends = g.ends;
        let t = ends.findIndex((e) => e <= a);
        if (t < 0) { if (ends.length < cap) { t = ends.length; ends.push(-Infinity); } else t = ends.indexOf(Math.min(...ends)); }
        ends[t] = Math.max(ends[t], z); reach = Math.max(reach, z); put.push([it, t, g, a, z]);
      }
      const padY = this.o.compact ? 3 : 6, gap = 2;
      const next = new Map(); let after = null, afterAt = Infinity;                 // free room behind each block, for its label
      for (let k = put.length - 1; k >= 0; k--) {
        const [it, t, own, a, z] = put[k], { ends } = own;
        const b = re.bars.get(keyOf(it)); if (!b) continue;
        if (after !== own) { afterAt = next.size ? Math.min(...next.values()) : Infinity; next.clear(); after = own; }
        const free = (next.has(t) ? next.get(t) : afterAt) - z; next.set(t, a);
        const out = !compact && isTrail(it) && (this.vert ? z - a < 14 && free >= 18 : z - a < 60 && free >= 48);
        b.classList.toggle('out', out); b.style.setProperty('--free', out ? Math.min(150, free - 6) + 'px' : '0px');
        const bh = compact ? 6 : Math.max(8, Math.floor((H - padY * 2 - gap * (ends.length - 1)) / ends.length));
        this.cross(b, compact ? Math.round((H - bh) / 2) : padY + t * (bh + gap), bh);
      }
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
      if (it && (it.end < a || it.start > b)) { const s = b - a, m = it.start + Math.min(it.end - it.start, s / 2) / 2; this.setRange(m - s / 3, m + s * 2 / 3, true); }
      for (const re of this.rowEls.values()) {
        const bar = re.bars.get(key); if (!bar) continue;
        re.el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
        bar.classList.add('flash'); setTimeout(() => bar.classList.remove('flash'), 1400);
        break;
      }
    }

    // ── pointer: move / resize plans (dt measured through tOf so log mode stays exact) ──
    barDown(e, b) {
      const it = b._it;
      if (e.button !== 0 || !b.classList.contains('tl-movable')) return;
      e.stopPropagation(); e.preventDefault();
      const g = e.target.closest('.tl-grip'), edge = g ? g.dataset.edge : null;
      const box = b.parentNode.getBoundingClientRect(), p0 = this.along(e, box), t0 = this.tOf(p0);
      const s0 = it.start, e0 = it.end, snapS = this.snapStep();
      const minS = (this.o.minPlanMin || MIN_PLAN_MIN) * MIN, maxS = (this.o.maxPlanMin || MAX_PLAN_MIN) * MIN;
      let ns = s0, ne = e0, moved = false, ghost = null;
      try { b.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      const move = (ev) => {
        const p = this.along(ev, box);
        if (!moved && Math.abs(p - p0) < DRAG_PX) return;
        if (!moved) {
          moved = true; this.busy = true; b.classList.add('dragging');
          ghost = h('div', { class: 'tl-ghost tl-ghost-orig' });
          this.cross(ghost, parseFloat(b.style[this.vert ? 'left' : 'top']) || 0, parseFloat(b.style[this.vert ? 'width' : 'height']) || 10);
          ghost._a = s0; ghost._b = e0; b.parentNode.insertBefore(ghost, b); this.ghosts.add(ghost); this.placeBar(ghost, s0, e0);
        }
        const dt = this.tOf(p) - t0;
        [ns, ne] = edge ? resizeSpan(s0, e0, dt, edge, snapS, minS, maxS) : moveSpan(s0, e0, dt, snapS);
        this.placeBar(b, ns, ne);
        this.showTip(Object.assign({}, it, { start: ns, end: ne }), ev, `${dayLabel(ns)} ${hm(ns)}–${hm(ne)} · ${dur(ne - ns)} — release to ${edge ? 'set the duration' : 'move it here'} · Esc cancels`);
      };
      const finish = (cancel) => {
        b.removeEventListener('pointermove', move); b.removeEventListener('pointerup', up); b.removeEventListener('pointercancel', cx);
        document.removeEventListener('keydown', esc, true);
        try { b.releasePointerCapture(e.pointerId); } catch (err) { /* already released */ }
        b.classList.remove('dragging'); this.busy = false;
        if (ghost) { ghost.remove(); this.ghosts.delete(ghost); }
        if (moved) {
          this.justDragged = true; setTimeout(() => { this.justDragged = false; }, 350);
          this.hideTip();
          if (cancel) this.placeBar(b, s0, e0);
          else if (ns !== s0 || ne !== e0) {
            const old = { start: s0, end: e0 };
            it.start = ns; it.end = ne;
            this.o.onMove(it, { start: Math.round(ns), minutes: spanMinutes(ns, ne, 1, MAX_PLAN_MIN), old });
          }
        }
        if (this.dirty) { this.dirty = false; this.renderRows(); }
      };
      const up = () => finish(false), cx = () => finish(true);
      const esc = (ev) => { if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); finish(true); } };
      b.addEventListener('pointermove', move); b.addEventListener('pointerup', up); b.addEventListener('pointercancel', cx);
      document.addEventListener('keydown', esc, true);
    }
    // ── palette agent dragged ANYWHERE on the calendar → new block; its lane appears ──
    agentDrag(e, agentId, onDrop, minutes, meta = {}) {
      if (e.button !== 0 || this.o.readOnly) return;
      e.preventDefault(); e.stopPropagation();
      const snapM = this.o.snapMin || SNAP_MIN, lo = this.o.minPlanMin || MIN_PLAN_MIN, hi = this.o.maxPlanMin || MAX_PLAN_MIN;
      const own = () => [...this.rowEls.values()].find((r) => r.row.kind === 'agent' && r.row.id === agentId);
      const drop = () => [...this.rowEls.values()].find((r) => r.row.kind === 'drop');
      const name = this.o.who ? this.o.who(agentId).name : agentId, col = meta.color || 'var(--fg)';
      const ghost = h('div', { class: 'tl-ghost tl-ghost-new' }), float = h('div', { class: 'tl-agent-float' });
      ghost.style.setProperty('--ag', col); float.style.setProperty('--ag', col);
      document.body.append(float);
      let t = null, moved = false, mins = minutes, target = null;
      const src = e.currentTarget;
      try { src.setPointerCapture(e.pointerId); } catch (err) { /* pointer gone */ }
      const where = meta.where ? ' · ' + meta.where : '';
      const paintG = () => {
        const span = mins * MIN, lane = target && target.row.kind === 'drop' ? ' · new lane' : '';
        float.replaceChildren(h('b', { text: name }), ` ${t == null ? 'drop anywhere on the calendar' : `${dayLabel(t)} ${hm(t)}–${hm(t + span)}`} · ${dur(span)}${where}${t == null ? '' : lane}`, h('small', { text: 'scroll or ↑ ↓ changes the length · Esc cancels' }));
        if (t == null) return;
        ghost._a = t; ghost._b = t + span; this.placeBar(ghost, t, t + span);
        ghost.replaceChildren(h('span', { class: 'tl-ghost-t', text: `${hm(t)}–${hm(t + span)}` }), h('span', { class: 'tl-ghost-d', text: name + ' · ' + dur(span) + where }));
      };
      const move = (ev) => {
        if (!moved && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < DRAG_PX) return;
        if (!moved) { moved = true; this.busy = true; this.root.classList.add('tl-dropping'); }
        float.style.left = ev.clientX + 14 + 'px'; float.style.top = ev.clientY + 10 + 'px';
        const sb = this.scroll.getBoundingClientRect();
        const inside = ev.clientX > sb.left && ev.clientX < sb.right && ev.clientY > sb.top && ev.clientY < sb.bottom;
        target = own() || drop();
        const box = target ? target.lane.getBoundingClientRect() : null, p = box ? this.along(ev, box) : -1;
        if (!inside || !target || p < 0 || p > this.L) { t = null; ghost.remove(); this.ghosts.delete(ghost); paintG(); return; }
        t = this.snap(this.tOf(p));
        if (ghost.parentNode !== target.lane) { target.lane.append(ghost); this.ghosts.add(ghost); }
        paintG();
      };
      const resize = (d) => { mins = clampNum(mins + d * snapM, lo, hi); paintG(); };
      const wheel = (ev) => { if (!moved) return; ev.preventDefault(); ev.stopPropagation(); resize(ev.deltaY < 0 ? 1 : -1); };
      const finish = (cancel) => {
        src.removeEventListener('pointermove', move); src.removeEventListener('pointerup', up); src.removeEventListener('pointercancel', cx);
        document.removeEventListener('keydown', esc, true); window.removeEventListener('wheel', wheel, { capture: true });
        ghost.remove(); this.ghosts.delete(ghost); float.remove(); this.busy = false; this.root.classList.remove('tl-dropping');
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
      paintG();
    }
    // ── pointer: drag along an agent lane draws a plan draft ──
    laneDown(e, re) {
      if (e.button !== 0 || e.shiftKey || e.target.closest('.tl-bar') || this.o.readOnly || !this.o.onPlan || re.row.kind !== 'agent' || re.row.fixed) return;
      e.preventDefault();
      const lane = re.lane, box = lane.getBoundingClientRect();
      const t0 = this.snap(this.tOf(this.along(e, box)));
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
        if (!moved && Math.abs(this.along(ev, box) - this.along(e, box)) < 5) return;
        if (!moved) { moved = true; lane.append(ghost); this.ghosts.add(ghost); this.hideTip(); }
        t1 = this.snap(this.tOf(this.along(ev, box)));
        if (t1 === t0) t1 = t0 + this.snapStep();
        if (Math.abs(t1 - t0) > DAY) t1 = t0 + Math.sign(t1 - t0) * DAY;
        upd();
      };
      const end = (ev, cancel) => {
        lane.removeEventListener('pointermove', move); lane.removeEventListener('pointerup', up); lane.removeEventListener('pointercancel', cx);
        this.busy = false;
        if (!moved || cancel) {
          ghost.remove(); this.ghosts.delete(ghost);
          if (!cancel) { clearTimeout(this.flashT); this.flashT = setTimeout(() => this.flash('Drag along the lane to draw a block · Shift+drag pans.'), 320); }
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
    schedule() {
      if (this.raf) return;
      this.raf = requestAnimationFrame((ts) => {
        this.raf = 0;
        const dt = this.lastTs ? Math.min(0.05, (ts - this.lastTs) / 1000) : 1 / 60;
        const moving = this.step(dt);
        this.lastTs = moving ? ts : 0;
        this.paint();
        if (moving) this.schedule();
        if (this.o.onRange) this.o.onRange(this.range(), moving);
      });
    }
    measure() { const L = this.vert ? this.axis.clientHeight : this.axis.clientWidth; if (L > 0) this.L = L; }
    /** Time-axis placement of el for [a, e]; hidden when off screen. */
    placeBar(b, a, e) {
      const deadline = b._it && b._it.pk === 'deadline';
      let l = this.xOf(a), r = deadline ? l : this.xOf(e);
      const min = b._it ? minPx(b._it) : 4;
      if (deadline) { l -= 8; r += 8; } else r = Math.max(r, l + min);
      const vis = r >= -2 && l <= this.L + 2;
      b.classList.toggle('off', !vis);
      if (!vis) return;
      const L0 = deadline ? l : Math.max(-2, l);         // clamp so labels stay readable at the edge
      b.style[this.vert ? 'top' : 'left'] = L0 + 'px';
      b.style[this.vert ? 'height' : 'width'] = Math.max(4, deadline ? r - l : Math.min(r, this.L + 2) - L0) + 'px';
    }
    paint() {
      this.measure();
      this.drawAxis();
      const n = this.now();
      this.visible = 0;
      if (!this.busy) for (const re of this.rowEls.values()) if (re.its && (re.laidV !== this.v.tV || re.laidL !== this.L)) this.layout(re);
      for (const re of this.rowEls.values()) for (const b of re.bars.values()) {
        if (b.classList.contains('dragging')) continue;
        const it = b._it;
        this.placeBar(b, it.start, it.status === 'running' ? Math.max(it.end, n) : it.end);
        if (!b.classList.contains('off')) this.visible++;
      }
      for (const g of this.ghosts) this.placeBar(g, g._a, g._b);
      this.drawLinks();
      this.tickNow();
      this.paintHint();
    }
    /** Exchange blocks: a connector between the two agents' lanes at the block's midpoint. */
    drawLinks() {
      const out = [], half = (this.vert ? this.o.colW : this.o.rowH) / 2;
      const lanePos = new Map();
      for (const re of this.rowEls.values()) if (re.row.kind === 'agent') lanePos.set(re.row.id, (this.vert ? re.el.offsetLeft : re.el.offsetTop) + half);
      for (const re of this.rowEls.values()) for (const b of re.bars.values()) {
        const it = b._it;
        if (it.pk !== 'exchange' || it.mirror || !it.with || b.classList.contains('off')) continue;
        const a = lanePos.get(it.agent), c = lanePos.get(it.with);
        if (a == null || c == null) continue;
        const p = this.xOf((it.start + it.end) / 2), lo = Math.min(a, c), len = Math.abs(a - c);
        const el = h('div', { class: 'tl-link' });
        el.style.cssText = this.vert ? `top:${p}px;left:${lo}px;width:${len}px` : `left:${p}px;top:${lo}px;height:${len}px`;
        out.push(el);
      }
      const svg = this.handoffs(); if (svg) out.push(svg);
      this.links.replaceChildren(...out);
    }
    /** Goal steps: a line from the end of each step to the start of the next one. */
    handoffs() {
      const at = new Map();
      for (const re of this.rowEls.values()) for (const b of re.bars.values()) {
        const g = goalRef(b._it); if (!g || b.classList.contains('tl-mark')) continue;
        const lane = this.vert ? re.el.offsetLeft : re.el.offsetTop, off = parseFloat(b.style[this.vert ? 'left' : 'top']) || 0, size = parseFloat(b.style[this.vert ? 'width' : 'height']) || 0;
        at.set(g.id + ':' + g.i, { it: b._it, y: lane + off + size / 2 });
      }
      const paths = [];
      for (const [k, a] of at) {
        const [id, i] = k.split(':'), b = at.get(id + ':' + (Number(i) + 1)); if (!b) continue;
        const x0 = this.xOf(a.it.end), x1 = this.xOf(b.it.start);
        if (Math.max(x0, x1) < 0 || Math.min(x0, x1) > this.L || (Math.abs(a.y - b.y) < 1 && x1 - x0 < 8)) continue;
        const p = (x, y) => (this.vert ? `${y.toFixed(1)} ${x.toFixed(1)}` : `${x.toFixed(1)} ${y.toFixed(1)}`), bend = Math.max(14, Math.abs(x1 - x0) / 2);
        paths.push(h('svg:path', { d: `M${p(x0, a.y)} C${p(x0 + bend, a.y)} ${p(x1 - bend, b.y)} ${p(x1, b.y)}`, class: 'tl-hand' + (a.it.status === 'done' ? ' done' : '') }));
      }
      return paths.length ? h('svg:svg', { class: 'tl-hands' }, paths) : null;
    }
    paintHint() {
      let t = '';
      if (Date.now() < this.flashUntil) t = this.flashText;
      else if (this.o.rows.some((r) => r.kind === 'agent') && !this.visible && this.o.hintEmpty) t = this.o.hintEmpty(this.range());
      this.hint.textContent = t; this.hint.classList.toggle('hidden', !t);
    }
    mk(cls, p, text) { const el = h('div', { class: cls, text }); el.style[this.vert ? 'top' : 'left'] = p + 'px'; return el; }
    block(cls, a, b) {
      const l = Math.max(-2, this.xOf(a)), r = Math.min(this.L + 2, this.xOf(b));
      if (!(r > l)) return null;
      const el = h('div', { class: cls }); el.style[this.vert ? 'top' : 'left'] = l + 'px'; el.style[this.vert ? 'height' : 'width'] = r - l + 'px';
      return el;
    }
    drawAxis() {
      const [t0, t1] = this.range(), L = this.L, n = this.now();
      const mid = (t) => { const d = new Date(t * 1000); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };
      const addDay = (t, k) => { const d = new Date(t * 1000); d.setDate(d.getDate() + k); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };
      const bg = [this.block('tl-past', t0, n), this.block('tl-present', n - this.uw(Math.min(this.v.V * 0.03, HOUR)), n)], ax = [];
      const minGap = this.o.compact ? 56 : this.vert ? 34 : 70;
      let guard = 0;
      for (let d = mid(t0); d < t1 && guard < 400; d = addDay(d, 1), guard++) {      // shading: weekends, nights
        const wd = new Date(d * 1000).getDay(), next = addDay(d, 1);
        if (wd === 0 || wd === 6) bg.push(this.block('tl-wkend', d, next));
        if (this.xOf(d + HOUR) - this.xOf(d) >= 2.5) bg.push(this.block('tl-night', d, d + 7 * HOUR), this.block('tl-night', d + 22 * HOUR, next));
      }
      if (this.log) {                                       // relative ticks: +15m … +4w from NOW
        let lastP = -1e9, lastN = 1e9;
        for (const dd of LOG_TICKS) for (const s of dd ? [1, -1] : [1]) {
          const t = n + s * dd, p = this.xOf(t);
          if (p < 0 || p > L) continue;
          if (s > 0 ? p - lastP < minGap : lastN - p < minGap) continue;
          if (s > 0) lastP = p; else lastN = p;
          bg.push(this.mk('tl-gl' + (dd >= DAY ? ' major' : ''), p));
          ax.push(this.mk('tl-tick mono' + (dd >= DAY ? ' major' : ''), p, dd ? relShort(s * dd) + (dd >= DAY ? ' · ' + new Date(t * 1000).toLocaleDateString('en-GB', { day: '2-digit', month: 'short' }) : ' ' + hm(t)) : ''));
        }
        ax.push(this.mk('tl-day', 0, 'log time · detail near now'));
      } else {
        const pps = this.pps(), step = STEPS.find((s) => s * pps >= minGap) || 7 * DAY;
        if (step < DAY) {
          for (let d = mid(t0), g = 0; d < t1 && g < 400; d = addDay(d, 1), g++) {
            const wk = [0, 6].includes(new Date(d * 1000).getDay()), x = this.xOf(d), xn = this.xOf(addDay(d, 1)), l = Math.max(0, x);
            if (xn > 0 && x < L) { const el = this.mk('tl-day' + (wk ? ' wk' : ''), l, dayLabel(d) + (wk ? ' · weekend' : '')); el.style[this.vert ? 'maxHeight' : 'maxWidth'] = Math.max(0, xn - l) + 'px'; ax.push(el); }
          }
          let t = mid(t0);
          while (t + step < t0) t += step;
          for (let g = 0; t <= t1 + step && g < 600; t += step, g++) {
            const x = this.xOf(t), dd = new Date(t * 1000), major = dd.getHours() === 0 && dd.getMinutes() === 0;
            bg.push(this.mk('tl-gl' + (major ? ' major' : ''), x));
            ax.push(this.mk('tl-tick mono' + (major ? ' major' : ''), x, hm(t)));
          }
        } else {
          const k = step / DAY;
          let d = mid(t0);
          if (k === 7) d = addDay(d, -((new Date(d * 1000).getDay() + 6) % 7));
          for (let g = 0; d <= t1 && g < 400; d = addDay(d, k), g++) {
            const x = this.xOf(d);
            bg.push(this.mk('tl-gl major', x));
            ax.push(this.mk('tl-tick mono major', x, new Date(d * 1000).toLocaleDateString('en-GB', { weekday: 'short', day: '2-digit' })));
          }
        }
      }
      this.bg.replaceChildren(...bg.filter(Boolean), this.nowEl);
      this.axis.replaceChildren(...ax, this.nowAx);
    }
    tickNow() {
      const n = this.now(), x = this.xOf(n), vis = x >= 0 && x <= this.L;
      this.nowEl.classList.toggle('hidden', !vis); this.nowAx.classList.toggle('hidden', !vis);
      const k = this.vert ? 'top' : 'left';
      this.nowEl.style[k] = x + 'px'; this.nowAx.style[k] = x + 'px';
      this.nowAx.classList.toggle('flip', x > this.L - 110);
      this.nowLbl.textContent = (this.vert ? '' : 'NOW ') + new Date(n * 1000).toLocaleTimeString('en-GB', this.vert ? { hour: '2-digit', minute: '2-digit' } : undefined);
    }

    // ── tooltip: the W-card as text ──
    showTip(it, e, note) {
      if (!it) return;
      const key = keyOf(it) + '|' + it.start + '|' + it.end + '|' + (note || '');
      if (this.tipKey !== key) {
        this.tipKey = key;
        const who = this.o.who ? this.o.who(it.agent) : { name: plainName(it.agent) };
        const row = (l, v, cls) => (v ? h('div', { class: 'tl-tip-row' + (cls ? ' ' + cls : '') }, h('span', { class: 'wl', text: l }), h('span', { class: 'wv', text: v })) : null);
        const goal = it.kind === 'goal', movable = !this.o.readOnly && this.o.onMove && !it.mirror && (it.kind === 'plan' || (goal && this.o.canMove && this.o.canMove(it)));
        const info = this.o.barInfo && it.kind === 'plan' ? this.o.barInfo(it) : null;
        this.tip.replaceChildren(
          h('div', { class: 'tl-tip-head' }, chip(it.status), h('span', { class: 'muted', text: it.kind === 'plan' ? PK[it.pk || 'work'] : routineId(it) ? 'Routine' : KIND[it.kind] || it.kind }), it.repeat ? h('span', { class: 'tl-rec', text: '↻ ' + repeatText(it.repeat) }) : null),
          row('WHO', who.name + (who.model ? ' · ' + who.model : '') + (info && info.withName ? ' ⇄ ' + info.withName : '')),
          row('WHAT', (it.estimated ? '≈ ' : '') + it.title, 'what'),
          row('WHERE', [it.project, ...((info && info.folders) || [])].filter(Boolean).join(' · ') || '— no project'),
          row('WHEN', whenText(it, this.now())),
          row(it.kind === 'turn' ? 'REPLY' : 'HOW', it.how), it.kind === 'turn' ? null : row('WHY', it.why, 'why'), it.kind === 'turn' ? null : row('SOURCE', it.source, 'mono'),
          h('div', { class: 'tl-tip-note', text: note || (this.o.readOnly ? 'click to open in Calendar' : goal ? 'click for details' + (movable ? ' · drag to move the whole goal' : '') : it.kind !== 'plan' ? 'click for details' : 'click to edit' + (movable ? ' · drag to move · drag either edge to resize · Esc cancels' : '')) }));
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
      if (this.onKey) document.removeEventListener('keydown', this.onKey);
      if (this.ro) this.ro.disconnect();
      this.root.remove();
    }
  }
  Z.Timeline = Timeline;
  Z.calMath = { warp, unwarp, smooth, toPx, fromPx, expandRepeat, repeatText, dayAngle, arcPath, CAM, LOOP };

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
  const C = { tl: null, d: null, sd: null, from: 0, to: 0, skew: 0, timer: 0, refreshT: 0, sel: null, seq: 0, pop: null,
    root: null, insp: null, strip: null, rangeLbl: null, zoomBtns: [], slider: null, lastHook: 0, err: '', inspSig: '',
    byId: new Map(), byAgent: new Map(), collapsed: new Set(), pinned: new Set(),
    zoom: LS('zoom') || '1d', by: LS('by') || 'agent', fleet: null, vert: LS('vert') === '1', log: LS('log') === '1' };
  const nowS = () => Date.now() / 1000 + C.skew;
  const planById = (id) => ((C.d && C.d.plans) || []).find((x) => x.id === id);
  const planOf = (it) => planById(planId(it));
  const nameOf = (id) => { const a = C.byId.get(id); return a ? a.short || a.name : plainName(id); };
  // ── the relay: goals, ranks, models (GET /api/fleet) ──
  const powerOf = (id) => ((C.fleet && C.fleet.agents) || []).find((a) => a.id === id);
  const goalOf = (it) => { const r = goalRef(it); return r && C.fleet ? C.fleet.goals.find((g) => g.id === r.id) : null; };
  const isActive = (g) => g.steps.some((x) => x.status === 'running' || x.status === 'queued');
  function markOf(it) {
    const r = goalRef(it), g = goalOf(it), st = g && g.steps[r.i];
    if (it.status === 'running') return { state: 'running', frac: st ? (nowS() - st.started) / (st.minutes * 60) : 0 };
    if (['done', 'blocked', 'skipped'].includes(it.status)) return { state: it.status };
    const q = C.fleet ? C.fleet.queue.findIndex((x) => x.goal === r.id && x.step === r.i) : -1;
    return q >= 0 ? { state: 'next', n: String(q + 1), color: agentColor(Z.hueOf(it.agent), PLAN_COLORS) } : { state: 'later' };
  }
  const canMove = (it) => { const g = goalOf(it); return !!g && ['planned', 'waiting'].includes(it.status) && !isActive(g); };
  const byRank = (x, y) => ((powerOf(x.id) || {}).rank || 99) - ((powerOf(y.id) || {}).rank || 99) || ((x.short || x.name).toLowerCase() < (y.short || y.name).toLowerCase() ? -1 : 1);
  const barInfo = (it) => {
    if (it.kind === 'goal') return { agentName: C.by === 'project' ? nameOf(it.agent) : it.project, withName: '', hue: Z.hueOf(it.agent), folders: [], mark: markOf(it) };
    const p = planOf(it); return { agentName: nameOf(it.agent), withName: it.with && !it.mirror ? nameOf(it.with) : it.mirror ? nameOf(it.with) : '', hue: Z.hueOf(it.agent), folders: (p && p.folders) || [] };
  };
  const who = (id) => {
    const a = C.byId.get(id), p = a && a.parent && C.byId.get(a.parent);
    return { name: a ? (a.short || a.name) + (p ? ` (sub-agent of ${p.short || p.name})` : '') : plainName(id), model: a && a.model ? a.model + (a.model_source === 'assigned' ? '' : ' (default)') : '' };
  };
  const whoEl = (id) => {
    const a = C.byId.get(id), n = a ? a.short || a.name : plainName(id);
    return h('span', { class: 'actor', title: isTerm(id) ? n + ' · terminal agent' : a ? `${a.name} · ${a.id}` : id }, Z.glyph('agent', Z.monogram(n), Z.hueOf(id), 20), h('span', { class: 'actor-name', text: n }));
  };
  const entName = (id) => { const e = ((Z.graph && Z.graph.entities) || []).find((x) => x.id === id); return e ? e.name : String(id || '').replace(/^project:/, ''); };
  /** An agent's project: explicit field, else its latest plan's project, else its team. */
  const agentProject = (a, plans) => {
    if (a.project) return entName(a.project);
    const p = (plans || []).filter((x) => x.agent === a.id && x.project && !x.deleted).sort((x, y) => y.start - x.start)[0];
    return p ? entName(p.project) : a.team ? entName(a.team) : '';
  };
  const contractColor = (m) => (Z.modelPicker ? Z.modelPicker.CONTRACT[Z.modelPicker.contractOf(m, C.hermes)].color : 'var(--fg2)');
  const hueColor = (id) => agentColor(Z.hueOf(id), PLAN_COLORS);
  const dropWhere = (proj, ents) => { const e = (ents || []).find((x) => x.id === proj); return e ? '📁 ' + e.name : ''; };
  /** Accent of the live NOW anchor: setting (Z.state.calendar_accent) › localStorage › default blue. */
  const accentOf = () => (Z.state && Z.state.calendar_accent) || LS('accent') || ACCENT_DEFAULT;
  const applyAccent = () => { if (C.root) C.root.style.setProperty('--cal-accent', accentOf()); };

  // ── data shaping (pure given d) ──
  /** Status of a projected occurrence relative to now. */
  const occStatus = (s, e, now) => (s > now ? 'planned' : e < now ? 'done?' : 'running?');
  /**
   * Enrich schedule items with the plan's team fields and add (a) repeat occurrences —
   * server-provided `occurrences` when present, else expanded client-side — and
   * (b) a mirror of every exchange block on the partner's lane.
   */
  function decorate(d, from, to, now) {
    for (const it of d.items || []) if (it.kind === 'run_step' && /^agent turn/.test(it.source || '')) it.kind = 'turn'; // servers before kind "turn"
    const plans = new Map((d.plans || []).map((p) => [p.id, p]));
    const out = [], perPlan = new Map();
    for (const it of d.items || []) {
      if (it.kind === 'plan') { const id = planId(it); perPlan.set(id, (perPlan.get(id) || 0) + 1); }
    }
    const enrich = (it, p) => Object.assign(it, { pk: (p && p.kind) || it.pk || 'work', with: (p && p.with) || it.with || '', repeat: (p && p.repeat) || it.repeat || null });
    for (const it of d.items || []) out.push(it.kind === 'plan' ? enrich(it, plans.get(planId(it))) : it);
    const occ = Array.isArray(d.occurrences) ? d.occurrences : null;
    for (const p of plans.values()) {
      if (p.deleted || !p.repeat || perPlan.get(p.id) > 1) continue;
      const step = p.repeat.every_min * 60 || 1;
      const list = occ ? occ.filter((o) => (o.plan_id ?? o.plan ?? o.id) === p.id).map((o) => ({ k: Math.round((o.start - p.start) / step), start: o.start, end: o.end || o.start + p.minutes * 60 }))
        : expandRepeat(p, from, to, MAX_OCC);
      for (const o of list) {
        if (Math.abs(o.start - p.start) < 1) continue;          // the plan itself is already an item
        out.push(enrich({ kind: 'plan', agent: p.agent, title: p.title, start: o.start, end: o.end, status: occStatus(o.start, o.end, now), why: p.why || '', project: entName(p.project), source: `plan #${p.id} ↻${o.k}`, occ: o.k }, p));
      }
    }
    for (const it of out.slice()) {
      if (it.pk === 'exchange' && it.with && it.with !== it.agent) out.push(Object.assign({}, it, { agent: it.with, with: it.agent, source: it.source + ' ⇄', mirror: true }));
    }
    return out;
  }
  /** Terminal and routine agents (term:<Name>) are not graph entities: list them with the others. */
  function addTermAgents(d) {
    const have = new Set(d.agents.map((a) => a.id));
    for (const id of [...new Set(d.items.map((i) => i.agent))].filter((x) => isTerm(x) && !have.has(x)).sort()) d.agents.push({ id, name: id.slice(5), kind: 'agent', status: 'idle', props: {} });
  }
  /** Lanes appear for agents that have work in the window (or were just dropped); one drop lane closes the list. */
  function lanesOf(d, pinned) {
    const busy = new Set(d.items.map((i) => i.agent));
    for (const id of pinned) busy.add(id);
    if (C.by === 'project') {
      const names = [...new Set(d.items.filter((i) => !i.mirror).map((i) => i.project || ''))].sort((a, b) => (a === '') - (b === '') || a.localeCompare(b));
      return [...names.map((n) => ({ key: 'p:' + n, kind: 'project', ids: [n], label: n, depth: 0 })), { key: 'drop', kind: 'drop', ids: [] }];
    }
    const rows = d.agents.filter((a) => busy.has(a.id) && !isTerm(a.id)).sort(byRank)
      .map((a) => ({ key: 'a:' + a.id, kind: 'agent', id: a.id, agent: a, ids: [a.id], depth: 0, fresh: !d.items.some((i) => i.agent === a.id) }));
    // Terminal / routine agents (term:<Name>) are not graph entities: give each its own lane (trails + planned routines).
    for (const a of d.agents.filter((x) => isTerm(x.id) && busy.has(x.id))) rows.push({ key: 'a:' + a.id, kind: 'agent', id: a.id, agent: a, ids: [a.id], depth: 0, fresh: false, fixed: true });
    rows.push({ key: 'drop', kind: 'drop', ids: [] });
    return rows;
  }

  function nowLine(a) {
    const now = nowS(), its = C.byAgent.get(a.id) || [];
    const run = its.find((i) => i.status === 'running');
    if (run) return ['live', `▶ ${run.title}`];
    if (/^working/.test(a.status || '')) return ['live', '▶ ' + (a.status.replace(/^working:?\s*/, '') || 'working')];
    const next = its.filter((i) => i.start > now && (i.status === 'planned' || i.status === 'waiting')).sort((x, y) => x.start - y.start)[0];
    if (next) return ['', `next ${sameDay(next.start, now) ? hm(next.start) : dayLabel(next.start) + ' ' + hm(next.start)} · ${next.title}`];
    return ['muted', a.status && a.status !== 'idle' ? a.status : 'idle'];
  }
  const startAgentDrag = (e, id) => {
    if (!C.tl || C.zoom === 'loop') { Z.status('switch to 1 day, 3 days or week to drop agents on the timeline', 'info'); return; }
    C.tl.agentDrag(e, id, createBlock, C.dropMin, { color: hueColor(id), where: dropWhere(C.dropProj, Z.graph && Z.graph.entities) });
  };

  // ── palette: who · model · project; drag onto the calendar ──
  function palette() {
    const agents = ((C.d && C.d.agents) || []).filter((a) => a.kind !== 'group' && !isTerm(a.id)).sort(byRank);
    const lanes = new Set(((C.d && C.d.items) || []).map((i) => i.agent));
    const lens = DROP_LENS.map((m) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(C.dropMin === m), text: m < 60 ? m + 'm' : m / 60 + 'h',
      onclick: () => { C.dropMin = m; LS('dropMin', m); paintPalette(); } }));
    const projs = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project');
    const proj = h('select', { class: 'cal-in cal-pal-proj', 'aria-label': 'project for new blocks', onchange: () => { C.dropProj = proj.value; } },
      h('option', { value: '', text: '— no project' }), projs.map((e) => h('option', { value: e.id, selected: e.id === C.dropProj, text: e.name })));
    const plans = (C.d && C.d.plans) || [];
    return [
      h('div', { class: 'cal-pal-head' }, h('span', { class: 'eyebrow', text: 'agents' }), h('span', { class: 'grow' }),
        h('button', { class: 'btn cal-new', type: 'button', text: '+ New agent', onclick: (e) => openNewAgent(e.currentTarget) })),
      h('div', { class: 'eyebrow cal-pal-hint', text: 'drag an agent onto the calendar' }),
      h('div', { class: 'cal-pal-list', 'data-own-wheel': '' }, agents.length ? agents.map((a) => {
        const pj = agentProject(a, plans), name = a.short || a.name, pw = powerOf(a.id);
        return h('div', { class: 'cal-pal-item' + (lanes.has(a.id) ? ' has-lane' : ''), 'data-no-pan': '', 'data-agent': a.id, style: `--ag:${hueColor(a.id)}`, role: 'button', tabindex: '0',
          title: `drag ${a.name} onto the calendar · ${dur(C.dropMin * MIN)} block · ${modelText(a)}`, onpointerdown: (e) => startAgentDrag(e, a.id) },
        h('span', { class: 'cal-pal-rank', text: pw ? String(pw.rank) : '' }), h('span', { class: 'cal-pal-dot' }),
        h('span', { class: 'cal-pal-who' }, h('span', { class: 'cal-pal-name', text: name }),
          pw && pw.share ? h('span', { class: 'cal-pal-pw', title: `${Math.round(pw.share * 100)}% of the power` }, h('i', { style: `width:${pw.share * 100}%` })) : h('span', { class: 'cal-pal-proj-t', text: pw ? pw.skills.slice(0, 3).join(', ') : pj || '' })),
        pw && pw.share ? h('span', { class: 'mono small', text: Math.round(pw.share * 100) + '%' }) : null);
      }) : h('p', { class: 'muted small', text: 'No agents yet — create one.' })),
      h('div', { class: 'cal-pal-foot' }, h('span', { class: 'eyebrow', text: 'length' }), h('span', { class: 'cal-seg' }, lens)),
      h('div', { class: 'cal-pal-foot' }, h('span', { class: 'eyebrow', text: 'project' }), proj)];
  }
  function paintPalette() { if (C.pal) C.pal.replaceChildren(...palette()); }
  function openNewAgent(anchor) {
    const projs = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project');
    const name = h('input', { class: 'cal-in', type: 'text', maxlength: 60, placeholder: 'e.g. Reviewer', 'aria-label': 'agent name' });
    const project = h('select', { class: 'cal-in' }, h('option', { value: '', text: '— no project' }), projs.map((e) => h('option', { value: e.id, text: e.name })));
    const model = h('select', { class: 'cal-in' }, h('option', { value: '', text: 'Zorganic default' }), ((C.d && C.d.models) || []).map((m) => h('option', { value: m, text: m })));
    const err = h('div', { class: 'cal-err', role: 'alert' });
    const form = h('form', { class: 'cal-form', onsubmit: async (e) => {
      e.preventDefault(); err.textContent = '';
      const n = name.value.trim(); if (!n) { err.textContent = 'Give the agent a name.'; name.focus(); return; }
      try {
        const r = await Z.api('/api/graph/entity', { kind: 'agent', name: n, status: 'idle', props: project.value ? { project: project.value } : {}, why: 'created from the Calendar' });
        if (model.value) await Z.api('/api/agent/model', { agent: r.id, model: model.value });
        C.pinned.add(r.id); closePop();
        Z.status(`agent “${n}” created — drag it onto the calendar`, 'ok'); Z.track('reach', 'calendar/agent-created');
        await refresh();
      } catch (ex) { err.textContent = '✕ ' + ex.message; }
    } }, field('NAME', name), field('PROJECT', project), field('MODEL', model), err,
    h('div', { class: 'cal-actions' }, h('button', { class: 'btn primary', type: 'submit', text: 'Create agent' }), h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: closePop })));
    openPop(anchor, [h('div', { class: 'cal-pop-head' }, h('span', { class: 'eyebrow', text: 'new agent' })), form], 'cal-newagent');
  }
  /** Without an assigned model, the relay picks one from the agent's power tier. */
  const modelText = (a) => { const pw = powerOf(a.id); return a.model === MODEL_NONE && pw ? pw.model : shortModel(a.model); };
  function modelBadge(a) {
    const dflt = a.model_source !== 'assigned', relay = a.model === MODEL_NONE && powerOf(a.id);
    const b = h('button', { class: 'cal-model' + (dflt ? ' dflt' : '') + (a.model === MODEL_NONE && !relay ? ' none' : ''), type: 'button', 'aria-haspopup': 'dialog', 'data-c': 'Calendar/Model',
      title: relay ? `on the relay: ${relay.model} (from its power) · click to choose another` : `MODEL: ${a.model}${dflt ? ' — the default' : ''} · click to change`,
      onclick: () => { if (C.pop && C.pop.anchor === b) closePop(); else openModelPicker(a, b); } },
    h('span', { class: 'cal-model-dot', style: `background:${contractColor(a.model)}` }), h('span', { class: 'cal-model-v', text: modelText(a) }));
    return b;
  }
  function labelOf(r, vert) {
    if (r.kind === 'drop') return h('div', { class: 'tl-dropzone' }, h('span', { class: 'eyebrow', text: '＋ new lane' }), h('span', { class: 'muted small', text: vert ? 'drop an agent' : 'drop an agent anywhere — its lane appears' }));
    if (r.kind === 'project') {
      const gs = C.fleet ? C.fleet.goals.filter((g) => g.name === r.label && g.status !== 'done') : [], team = [...new Set(C.d.items.filter((i) => (i.project || '') === r.label).map((i) => i.agent))];
      return h('div', { class: 'tl-agent' + (vert ? ' v' : '') }, h('div', { class: 'tl-who' },
        h('div', { class: 'tl-line1' }, h('button', { class: 'tl-name', type: 'button', text: r.label || 'No project', disabled: !gs.length || null, title: gs.length ? 'open it in Projects' : '', onclick: () => { Z.go('fleet'); if (Z.fleet.data()) Z.fleet.select(gs[0].path); } }), h('span', { class: 'grow' }), team.slice(0, 4).map((id) => Z.glyph('agent', Z.monogram(nameOf(id)), Z.hueOf(id), 16))),
        h('div', { class: 'tl-line2', text: gs.length ? gs.map((g) => g.title).join(' · ') : '' })));
    }
    const a = r.agent, [cls, txt] = nowLine(a), pj = agentProject(a, C.d && C.d.plans), pw = powerOf(a.id);
    return h('div', { class: 'tl-agent' + (vert ? ' v' : '') },
      isTerm(a.id) ? Z.glyph('agent', Z.monogram(a.name), Z.hueOf(a.id), vert ? 18 : 22) : h('span', { class: 'tl-drag-agent', 'data-no-pan': '', title: `drag ${a.short || a.name} to plan a ${dur(C.dropMin * MIN)} block`, onpointerdown: (e) => startAgentDrag(e, a.id) },
        Z.glyph('agent', Z.monogram(a.short || a.name), Z.hueOf(a.id), vert ? 18 : 22)),
      h('div', { class: 'tl-who' },
        h('div', { class: 'tl-line1' },
          h('button', { class: 'tl-name', type: 'button', text: a.short || a.name, onclick: () => selectAgent(a.id), title: `${a.name}${isTerm(a.id) ? '' : ' · ' + a.id} · click for everything this agent did, does and plans` }),
          pw ? h('span', { class: 'tl-rank' + (pw.rank === 1 ? ' lead' : ''), title: `rank ${pw.rank}, quality ${pw.quality}, ${Math.round(pw.share * 100)}% of the power`, text: '#' + pw.rank }) : null,
          isTerm(a.id) ? null : modelBadge(a)),
        h('div', { class: 'tl-line2 ' + cls, title: txt, text: txt })));
  }
  const labelSig = (r) => (r.kind === 'project' ? r.key + JSON.stringify([C.fleet && C.fleet.goals.map((g) => g.title + g.status), C.d.items.filter((i) => (i.project || '') === r.label).map((i) => i.agent)]) : r.kind !== 'agent' ? r.key : `${r.key}|${r.agent.model}|${r.agent.model_source}|${!!C.hermes}|${nowLine(r.agent)[1]}|${JSON.stringify([(powerOf(r.agent.id) || {}).rank, (powerOf(r.agent.id) || {}).share, (powerOf(r.agent.id) || {}).model])}|${agentProject(r.agent, C.d && C.d.plans)}`);

  // ── popovers (model picker, new plan, new agent) ──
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
      h('div', { class: 'cal-pop-head' }, h('span', { class: 'eyebrow', text: 'model' }), whoEl(a.id)),
      h('div', { class: 'cal-pop-sub' }, 'now: ', h('strong', { text: a.model }), dflt ? h('span', { class: 'muted', text: ' (default)' }) : null),
      Z.modelPicker ? Z.modelPicker({ current: a.model, isDefault: dflt, hermes: C.hermes, extra: models, onPick: save, defaultLabel: 'Zorganic default', defaultContract: dflt ? Z.modelPicker.contractOf(a.model, C.hermes) : 'none' })
        : h('div', { class: 'muted', text: 'model picker not loaded' }),
      h('form', { class: 'cal-inline', onsubmit: (e) => { e.preventDefault(); const v = input.value.trim(); if (!v) { err.textContent = 'Type a model name, or pick one above.'; input.focus(); return; } save(v); } },
        input, h('button', { class: 'btn primary', type: 'submit', text: 'Save' })),
      h('div', { class: 'cal-actions' },
        h('button', { class: 'btn', type: 'button', text: '↺ Reset to default', disabled: dflt, onclick: () => save('') }),
        h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: closePop })),
      err], 'cal-picker');
  }
  const field = (l, el) => h('label', { class: 'cal-field' }, h('span', { class: 'eyebrow', text: l.toLowerCase() }), el);
  /** Repeat select value ↔ backend `repeat` object. */
  const repeatKey = (r) => { if (!r || !(r.every_min > 0)) return ''; if (r.days && r.days.join() === '0,1,2,3,4') return 'wd'; const k = String(r.every_min); return REPEATS.some((x) => x[0] === k) ? k : 'custom'; };
  function planForm(p, o = {}) {
    const agents = ((C.d && C.d.agents) || []).filter((a) => !isTerm(a.id)).sort((x, y) => ((x.short || x.name) < (y.short || y.name) ? -1 : 1));
    const opts = (sel) => agents.map((a) => h('option', { value: a.id, selected: a.id === sel, text: a.short || a.name }));
    const title = h('input', { class: 'cal-in', type: 'text', maxlength: 160, placeholder: 'what should happen, e.g. Review the login flow', value: p.title || '' });
    const agent = h('select', { class: 'cal-in' }, opts(p.agent));
    const kind = h('select', { class: 'cal-in' }, BLOCK_KINDS.map(([k, l]) => h('option', { value: k, selected: k === (p.kind || 'work'), text: l })));
    const withSel = h('select', { class: 'cal-in' }, h('option', { value: '', text: '— pick the other agent' }), opts(p.with));
    const withF = field('WITH (exchange)', withSel);
    const start = h('input', { class: 'cal-in', type: 'datetime-local', step: 60, value: toLocalInput(p.start) });
    const mins = h('input', { class: 'cal-in cal-num', type: 'number', min: 1, max: 1440, step: 1, value: Math.max(1, Math.round(p.minutes || 30)) });
    const rk = repeatKey(p.repeat);
    const rep = h('select', { class: 'cal-in' }, REPEATS.map(([k, l]) => h('option', { value: k, selected: k === rk, text: l })),
      rk === 'custom' ? h('option', { value: 'custom', selected: true, text: repeatText(p.repeat) }) : null);
    const until = h('input', { class: 'cal-in', type: 'date', value: p.repeat && p.repeat.until ? toLocalInput(p.repeat.until).slice(0, 10) : '' });
    const why = h('textarea', { class: 'cal-in', rows: 2, maxlength: 240, placeholder: 'why — the reason the agent will see', text: p.why || '' });
    const projs = (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project');
    const project = h('select', { class: 'cal-in' }, h('option', { value: '', text: '— no project' }), projs.map((e) => h('option', { value: e.id, selected: e.id === p.project, text: e.name })));
    const folders = folderPicker(p.folders || [], () => { if (o.onDirty) o.onDirty(); }, MAX_FOLDERS);
    const err = h('div', { class: 'cal-err', role: 'alert' });
    const save = h('button', { class: 'btn primary', type: 'submit', text: p.id ? 'Save changes' : 'Add block' });
    const quick = [15, 30, 60, 120, 240].map((m) => h('button', { class: 'chip', type: 'button', text: m < 60 ? m + ' min' : m / 60 + ' h', onclick: () => { mins.value = m; if (o.onDirty) o.onDirty(); } }));
    const syncKind = () => { withF.classList.toggle('hidden', kind.value !== 'exchange'); };
    kind.addEventListener('change', syncKind); syncKind();
    const repeatVal = () => {
      if (rep.value === 'custom') return p.repeat;
      const base = (REPEATS.find((x) => x[0] === rep.value) || [])[2];
      if (!base) return null;
      const u = until.value ? Date.parse(until.value + 'T23:59:59') / 1000 : null;
      return { every_min: base.every_min, until: u, count: null, days: base.days || null };
    };
    const form = h('form', { class: 'cal-form', 'data-c': 'Calendar/PlanForm', onsubmit: async (e) => {
      e.preventDefault(); err.textContent = '';
      const t = fromLocalInput(start.value), m = Number(mins.value);
      if (!title.value.trim()) { err.textContent = 'Give the block a title (WHAT).'; title.focus(); return; }
      if (t == null) { err.textContent = 'Pick a start time (WHEN).'; start.focus(); return; }
      if (!(m >= 1 && m <= 1440)) { err.textContent = 'Duration must be 1 to 1440 minutes.'; mins.focus(); return; }
      if (kind.value === 'exchange' && (!withSel.value || withSel.value === agent.value)) { err.textContent = 'An exchange needs a second agent.'; withSel.focus(); return; }
      save.disabled = true;
      try {
        const body = { agent: agent.value, title: title.value.trim(), start: Math.round(t), minutes: Math.round(m), why: why.value.trim(), project: project.value, folders: folders.value(),
          kind: kind.value, with: kind.value === 'exchange' ? withSel.value : '', repeat: repeatVal() };
        if (p.id) body.id = p.id;
        const r = await Z.api('/api/plan', body);
        Z.status(`“${r.title}” saved for ${nameOf(r.agent)} at ${hm(r.start)}`, 'ok');
        Z.track('reach', p.id ? 'calendar/plan-edited' : 'calendar/plan-added');
        if (o.onSaved) o.onSaved(r);
      } catch (ex) { err.textContent = '✕ ' + ex.message; } finally { save.disabled = false; }
    } },
    field('WHAT', title), h('div', { class: 'cal-form-2' }, field('WHO', agent), field('KIND', kind)), withF,
    h('div', { class: 'cal-form-2' }, field('WHEN (start)', start), field('HOW LONG (min)', mins)),
    h('div', { class: 'cal-quick' }, quick),
    h('div', { class: 'cal-form-2' }, field('REPEAT ↻', rep), field('UNTIL', until)),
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
    const input = h('input', { class: 'cal-in', type: 'text', list: dl.id, placeholder: 'project or path — Enter adds', 'aria-label': 'add folder' });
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
      C.pinned.add(m.agent);
      const r = await Z.api('/api/plan', { agent: m.agent, title: `Task for ${nameOf(m.agent)}`, start: m.start, minutes: m.minutes, why: '', project: C.dropProj || '', folders: [], kind: 'work', with: '', repeat: null });
      Z.status(`new ${dur(m.minutes * 60)} block for ${nameOf(m.agent)} at ${hm(m.start)} — describe it in the panel`, 'ok');
      Z.track('reach', 'calendar/agent-dropped');
      C.sel = { item: `plan #${r.id}|${r.agent}` };
      await refresh();
      if (C.tl) C.tl.mark(C.sel && C.sel.item);
      renderInsp(true);
    } catch (e) { Z.status('could not create the block: ' + e.message, 'warn'); }
  }
  function openDraft(p) {
    const form = planForm({ agent: p.agent, start: p.start, minutes: p.minutes, title: '', why: '' }, {
      onCancel: closePop,
      onSaved: (r) => { closePop(); C.sel = { item: `plan #${r.id}|${r.agent}` }; refresh().then(() => { if (C.tl) C.tl.mark(C.sel && C.sel.item); renderInsp(true); }); },
    });
    openPop({ x: p.x, y: p.y }, [
      h('div', { class: 'cal-pop-head' }, h('span', { class: 'eyebrow', text: 'new block' }), h('span', { class: 'muted', text: ` ${nameOf(p.agent)} · ${hm(p.start)} · ${dur(p.minutes * 60)}` })),
      form], 'cal-draft', p.done);
  }
  function newPlanFor(id, anchor) {
    const s = Math.ceil(nowS() / (15 * MIN)) * 15 * MIN, r = anchor.getBoundingClientRect();
    openDraft({ agent: id, start: s, minutes: 30, x: r.left, y: r.bottom });
  }
  /** Moving one step moves its whole goal: the steps follow each other. */
  async function moveGoal(it, m) {
    const g = goalOf(it), cur = g && g.steps.find((x) => !['done', 'skipped'].includes(x.status));
    if (!cur) { refresh(); return; }
    const start = Math.round(Math.max(g.start, cur.from) + m.start - m.old.start), later = start > nowS() + 60;
    try {
      await Z.api('/api/fleet/goal', { id: g.id, start: later ? start : 0 });
      Z.status(later ? `“${g.title}” moved to ${dayLabel(start)} ${hm(start)}` : `“${g.title}” may start now`, 'ok');
      Z.track('reach', 'calendar/goal-moved');
    } catch (e) { Z.toast('could not move the goal: ' + e.message, 'warn'); }
    await refresh();
  }
  /** Moving an occurrence shifts the whole series by the same delta. */
  async function movePlan(it, m) {
    if (it.kind === 'goal') return moveGoal(it, m);
    const pid = planId(it), p = planById(pid);
    if (!p) { Z.status('that plan is gone — refreshing', 'warn'); refresh(); return; }
    const start = it.occ ? Math.round(p.start + (m.start - m.old.start)) : m.start;
    try {
      await Z.api('/api/plan', { id: pid, agent: p.agent, title: p.title, start, minutes: m.minutes, why: p.why, project: p.project, folders: p.folders || [], kind: p.kind || 'work', with: p.with || '', repeat: p.repeat || null });
      Z.status(`moved “${p.title}” to ${hm(m.start)} · ${dur(m.minutes * 60)}${it.occ ? ' (whole series)' : ''}`, 'ok');
      Z.track('reach', 'calendar/plan-moved');
    } catch (e) { Z.status('could not move the plan: ' + e.message, 'warn'); }
    await refresh();
    if (C.sel && C.sel.item === keyOf(it)) renderInsp(true);
  }
  function deleteBtn(pid) {
    let armed = 0;
    const b = h('button', { class: 'btn cal-del', type: 'button', text: 'Delete', onclick: async () => {
      if (!armed) {
        b.textContent = 'Click again to delete'; b.classList.add('armed');
        armed = setTimeout(() => { armed = 0; b.textContent = 'Delete'; b.classList.remove('armed'); }, 4000);
        return;
      }
      clearTimeout(armed); armed = 0; b.disabled = true;
      try {
        await Z.api('/api/plan/delete', { id: pid });
        Z.status('block deleted', 'ok'); Z.track('reach', 'calendar/plan-deleted');
        C.sel = null; renderInsp(true); refresh();
      } catch (e) { b.disabled = false; b.classList.remove('armed'); b.textContent = '✕ ' + e.message; }
    } });
    return b;
  }
  /** Turn a reserved block into work for the relay: opens the goal form filled in. */
  function blockToGoal(p) {
    const e = ((Z.graph && Z.graph.entities) || []).find((x) => x.id === p.project), path = e && e.props && e.props.path;
    if (!path) { Z.toast('Choose the project of this block (WHERE) and save, then make it a goal', 'warn', 6000); return; }
    const zone = (p.folders || []).filter((f) => f.startsWith(path + '/')).map((f) => f.slice(path.length + 1));
    Z.fleetDraft = { path, title: p.title, why: p.why || '', detail: '', agent: p.agent, minutes: p.minutes, start: p.start, zone, plan: p.repeat ? 0 : p.id };
    Z.go('fleet');
  }
  /** Folder of the project a turn or a routine run belongs to: workspace id › routine id › last 12 h of trails › unique folder name. */
  async function projectPath(it, home) {
    const m = /^agent turn (.+)@\d+$/.exec(it.source || ''), rid = routineId(it);
    if (m) { const l = await Z.api('/api/term/workspaces').catch(() => null), w = Array.isArray(l) && l.find((x) => x.id === m[1]); if (w) return w.path; }
    if (rid) { const g = C.game || (Z.game && Z.game.data()) || await Z.api('/api/game').catch(() => null), x = g && (g.routines || []).find((y) => y.id === rid); if (x) return x.path; }
    const t = it.kind === 'turn' && (home.trails || []).find((x) => 'term:' + x.agent === it.agent && Math.abs(x.start - it.start) < 1);
    if (t) return t.path;
    const same = (home.projects || []).filter((p) => p.path && folderLabel(p.path) === it.project);
    return same.length === 1 ? same[0].path : '';
  }
  async function openHistory(it, btn) {
    if (btn) btn.disabled = true;
    try {
      const home = await Z.api('/api/home'), path = await projectPath(it, home);
      if (!path) { Z.toast(`“${it.project || 'This project'}” is not in the project list any more`, 'warn'); return; }
      Z.track('reach', 'calendar/project-history');
      if (Z.game && Z.game.refresh && !Z.game.data()) await Z.game.refresh();       // the history also lists the project's routines
      const p = (home.projects || []).find((x) => x.path === path) || { path, name: it.project || folderLabel(path), role: '' };
      if (Z.routines && Z.routines.project) await Z.routines.project(p, home);
      else { Z.go('fleet'); if (Z.fleet) Z.fleet.select(path); }
    } catch (e) { Z.toast('could not open the history: ' + e.message, 'warn'); } finally { if (btn) btn.disabled = false; }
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
  function focusItem(it) { if (C.zoom === 'loop') setZoom('1d'); if (C.tl) C.tl.reveal(keyOf(it), it); select(it); }
  function closeInsp() { C.sel = null; if (C.tl) C.tl.mark(null); renderInsp(true); }
  function renderInsp(force) {
    const box = C.insp; if (!box) return;
    if (!C.sel) { box.classList.add('hidden'); box.replaceChildren(); delete box.dataset.dirty; C.inspSig = ''; return; }
    let it = C.sel.item && C.d ? findItem(C.d.items, C.sel.item) : null;
    if (it) C.sel.item = keyOf(it);                                              // same run, new start: stay on it
    if (!it && C.sel.snap) it = C.sel.snap;
    if (!it && C.sel.plan) { const p = planById(C.sel.plan); if (p) it = { kind: 'plan', agent: p.agent, title: p.title, start: p.start, end: p.start + p.minutes * 60, status: occStatus(p.start, p.start + p.minutes * 60, nowS()), why: p.why, project: entName(p.project), source: `plan #${p.id}`, pk: p.kind || 'work', with: p.with || '', repeat: p.repeat || null }; }
    const a = C.byId.get(C.sel.agent || (it && it.agent));
    const sig = JSON.stringify([C.sel, it, a, C.sel.agent ? C.byAgent.get(C.sel.agent) : 0]);
    if (!force && (sig === C.inspSig || box.contains(document.activeElement) || box.dataset.dirty)) return;
    C.inspSig = sig; delete box.dataset.dirty;
    box.classList.remove('hidden');
    const head = (title, sub) => h('div', { class: 'cal-insp-head' }, h('div', { class: 'grow' }, h('div', { class: 'eyebrow', text: sub.toLowerCase() }), h('h2', { text: title })),
      h('button', { class: 'btn ghost cal-x', type: 'button', 'aria-label': 'close the inspector', title: 'close (Esc)', text: '✕', onclick: closeInsp }));
    const kv = (l, v, cls) => [h('span', { class: 'wl', text: l }), v && v.nodeType ? h('span', { class: 'wv' }, v) : h('span', { class: 'wv ' + (cls || ''), text: v })];
    if (C.sel.agent) {
      if (!a) { box.replaceChildren(head('Agent', 'WHO'), Z.empty('This agent is no longer in the graph.')); return; }
      const now = nowS(), its = (C.byAgent.get(a.id) || []).slice().sort((x, y) => x.start - y.start);
      const list = (title, xs, empty) => [h('h3', { class: 'cal-h3', text: title }),
        xs.length ? h('div', { class: 'cal-list' }, xs.map((i) => h('button', { class: 'cal-li card', type: 'button', title: whenText(i, now), onclick: () => focusItem(i) },
          chip(i.status), h('span', { class: 'cal-li-t', text: (i.repeat ? '↻ ' : '') + i.title }), h('span', { class: 'muted mono', text: (sameDay(i.start, now) ? '' : dayLabel(i.start) + ' ') + hm(i.start) }))))
          : h('p', { class: 'muted small', text: empty })];
      box.replaceChildren(head(a.short || a.name, a.kind === 'swarm' ? 'swarm persona · ' + a.discipline : 'agent'),
        h('div', { class: 'cal-kv' }, kv('WHO', whoEl(a.id)), isTerm(a.id) ? kv('PROJECTS', [...new Set(its.map((i) => i.project).filter(Boolean))].join(', ') || '— none') : [kv('ID', a.id, 'mono'), kv('PROJECT', agentProject(a, C.d.plans) || '— none')], a.focus ? kv('FOCUS', a.focus) : null,
          isTerm(a.id) ? null : [kv('MODEL', modelBadge(a)), kv('STATUS', a.status || 'idle')]),
        list('DOING NOW', its.filter((i) => i.start <= now && (i.status === 'running' ? true : i.end >= now)), 'Nothing running right now.'),
        list('PLANNED NEXT', its.filter((i) => i.start > now).slice(0, 10), isTerm(a.id) ? 'No routine run planned in the loaded window.' : 'Nothing planned. Drag this agent onto the calendar.'),
        list('DID', its.filter((i) => i.end < now && i.status !== 'running').reverse().slice(0, 10), 'Nothing finished in the loaded window.'),
        isTerm(a.id) ? null : h('div', { class: 'cal-actions' }, h('button', { class: 'btn', type: 'button', text: '+ Block for this agent', onclick: (e) => newPlanFor(a.id, e.currentTarget) })));
      return;
    }
    if (!it) { box.replaceChildren(head('Item', 'WHAT'), Z.empty('This item is outside the loaded window now.')); return; }
    let actions = null;
    const goal = goalOf(it);
    if (it.kind === 'goal') {
      const st = goal && goal.steps[goalRef(it).i], open = () => { Z.go('fleet'); if (goal) Z.fleet.select(goal.path); };
      const act = (a, l, cls) => h('button', { class: 'btn ' + (cls || ''), type: 'button', text: l, onclick: async () => { try { await Z.api('/api/fleet/act', { goal: goal.id, act: a }); await refresh(); renderInsp(true); } catch (e) { Z.toast(e.message, 'warn', 8000); } } });
      actions = [goal ? h('ol', { class: 'cal-relay' }, goal.steps.map((x, k) => { const ref = { status: x.status === 'todo' ? 'planned' : x.status, source: `goal #${goal.id} step ${k + 1}`, agent: x.by || x.agent }; return h('li', { class: k === goalRef(it).i ? 'cur' : '' }, Z.stepMark(markOf(ref).state, Object.assign(markOf(ref), { size: 20 })), h('span', { class: 'grow', text: x.title }), h('span', { class: 'muted small', text: nameOf(ref.agent) })); })) : null,
        st && st.note ? h('p', { class: 'small', text: st.note }) : null,
        st && st.report ? h('details', {}, h('summary', { class: 'small', text: 'Report' }), h('pre', { class: 'sd-pre', text: st.report })) : null,
        h('div', { class: 'cal-actions' }, goal && goal.status === 'armed' ? act('pause', 'Pause the goal') : goal && goal.status !== 'done' ? act('start', '▶ Start the goal', 'primary') : null, h('button', { class: 'btn', type: 'button', text: 'Open in Projects', onclick: open }))];
    } else if (it.kind === 'plan') {
      const pid = planId(it);
      const p = planById(pid) || { id: pid, agent: it.agent, title: it.title, start: it.start, minutes: (it.end - it.start) / 60, why: it.why, project: '', folders: [] };
      actions = h('div', { class: 'cal-edit' }, h('h3', { class: 'cal-h3', text: it.occ ? 'EDIT THE SERIES ↻' : 'EDIT THIS BLOCK' }),
        (it.pk || 'work') === 'work' ? h('div', { class: 'cal-togoal' }, h('span', { class: 'small muted', text: 'A block only reserves time. Make it a goal and the agent does the work.' }), h('button', { class: 'btn primary', type: 'button', text: '⚑ Make it a goal', onclick: () => blockToGoal(p) })) : null,
        planForm(p, { extra: deleteBtn(pid), onDirty: () => { box.dataset.dirty = '1'; },
          onSaved: (r) => { delete box.dataset.dirty; C.sel = { item: `plan #${r.id}|${r.agent}` }; refresh().then(() => { if (C.tl) C.tl.mark(C.sel && C.sel.item); renderInsp(true); }); } }));
    } else if (isTrail(it)) {
      actions = h('div', { class: 'cal-actions' }, h('button', { class: 'btn primary', type: 'button', text: 'Project history and routines', onclick: (e) => openHistory(it, e.currentTarget) }),
        h('button', { class: 'btn', type: 'button', text: 'Agent’s schedule', onclick: () => selectAgent(it.agent) }));
    } else if (it.kind === 'run_step') {
      actions = h('div', { class: 'cal-actions' }, h('button', { class: 'btn primary', type: 'button', text: 'Open in Swarm › Pipelines', onclick: () => openSwarm(it) }),
        h('button', { class: 'btn', type: 'button', text: 'Agent’s schedule', onclick: () => selectAgent(it.agent) }));
    } else {
      actions = [h('p', { class: 'muted small', text: 'Standing orders are set in the native Team view; the calendar shows when the next one fires.' }),
        h('div', { class: 'cal-actions' }, h('button', { class: 'btn', type: 'button', text: 'Agent’s schedule', onclick: () => selectAgent(it.agent) }))];
    }
    box.replaceChildren(head(it.title, it.kind === 'plan' ? PK[it.pk || 'work'] : (routineId(it) ? 'Routine' : KIND[it.kind] || it.kind)),
      h('div', { class: 'cal-insp-st' }, chip(it.status), it.repeat ? h('span', { class: 'tl-rec', text: '↻ ' + repeatText(it.repeat) }) : null),
      h('div', { class: 'cal-kv' },
        kv('WHO', whoEl(it.agent)), it.with ? kv('WITH', whoEl(it.with)) : null, a && !isTerm(a.id) ? kv('MODEL', it.kind === 'goal' && goal && goal.steps[goalRef(it).i].model ? goal.steps[goalRef(it).i].model : modelBadge(a)) : null,
        kv('WHAT', it.title, 'what'), goal ? kv('GOAL', goal.title) : null, kv('WHERE', it.project || '— no project'),
        it.kind === 'plan' ? kv('POPS OUT', popText(it.start, it.end, nowS())) : null,
        kv('WHEN', whenText(it, nowS())), it.how ? kv(it.kind === 'turn' ? 'REPLY' : 'HOW', it.how) : null,
        isTrail(it) ? null : [kv('WHY', it.why || '— no reason given', 'why'), kv('SOURCE', it.source, 'mono')]),
      actions);
  }

  // ── NOW strip ──
  function paintStrip() {
    const d = C.sd || C.d; if (!C.strip) return;
    if (!d) { C.strip.replaceChildren(h('span', { class: C.err ? 'cal-errline' : 'muted', text: C.err ? `✕ Could not load the schedule: ${C.err}. Retrying every 5 s.` : 'Loading the schedule…' })); return; }
    const now = nowS();
    const running = d.items.filter((i) => i.status === 'running');
    const next24 = d.items.filter((i) => i.status === 'planned' && !i.mirror && i.start > now && i.start <= now + DAY).sort((a, b) => a.start - b.start);
    const nx = next24[0];
    C.strip.replaceChildren(
      h('span', { class: 'eyebrow', text: 'now' }),
      h('span', { class: 'cal-n' + (running.length ? ' live' : ''), text: `${running.length} running` }),
      running.slice(0, 3).map((i) => h('button', { class: 'chip cal-run', type: 'button', onclick: () => focusItem(i) }, '▶ ', h('strong', { text: nameOf(i.agent) }), ' ', h('span', { class: 'cal-run-t', text: i.title }))),
      h('span', { class: 'cal-dot', text: '·' }),
      h('span', { class: 'cal-n', text: `${next24.length} next 24 h` }),
      nx ? h('button', { class: 'chip cal-next', type: 'button', onclick: () => focusItem(nx) }, h('strong', { text: nameOf(nx.agent) }), ' ', nx.title, h('span', { class: 'muted', text: ` ${rel(nx.start, now)}` })) : null,
      h('span', { class: 'grow' }),
      h('span', { class: 'muted small', text: C.err ? '✕ ' + C.err : `updated ${new Date(C.d ? C.d.now * 1000 : Date.now()).toLocaleTimeString('en-GB')}` }));
  }

  // ── ∞ loops: 24 h clock ring, recurring blocks as arcs ──
  /**
   * Routines shown in the loop view: the server's list when loaded, otherwise read back from the planned runs.
   * next = start of the next run (0 = none); off = why it will not run by itself.
   */
  function routinesOf(d, game, now) {
    const runs = (d.items || []).filter((i) => routineId(i) && i.end > now).sort((x, y) => x.start - y.start);
    if (game && Array.isArray(game.routines)) {
      const label = (k) => ((game.kinds || []).find((x) => x.id === k) || {}).label || k;
      return game.routines.map((x) => {
        const cycle = x.cycle || [], off = x.locked ? 'locked' : x.enabled === false ? 'paused' : '', first = runs.find((i) => routineId(i) === x.id);
        return { id: x.id, agent: 'term:' + x.agent, project: x.name, title: label(cycle.length ? x.now_kind || x.kind : x.kind), every: repeatText({ every_min: x.every_h * 60 }),
          loop: cycle.length > 1 ? cycle.map(label).join(' → ') : '', off, next: off ? 0 : first ? first.start : x.next || 0 };
      });
    }
    const by = new Map();
    for (const i of runs) if (!by.has(routineId(i))) by.set(routineId(i), { id: routineId(i), agent: i.agent, project: i.project, title: String(i.title).replace(/^↻\s*/, '').split(' · ')[0], every: '', loop: '', off: '', next: i.start });
    return [...by.values()];
  }
  /**
   * Build the loop view: one ring per agent (inner → outer). A block starting at local second s of the day
   * spans angle dayAngle(s) for len/DAY·2π. Repeating calendar blocks fill the ring; terminal agents split
   * theirs: planned routine runs of the coming 24 h outside, turns of the last 24 h faint inside.
   * A loop that does not fire in the coming 24 h shows its next run dashed. One-off blocks sit on a thin outer ring.
   */
  function loopView(d, now, geo, game, on) {
    const recurring = (d.plans || []).filter((p) => !p.deleted && p.repeat && p.repeat.every_min > 0);
    const routines = routinesOf(d, game, now);
    const runs = (d.items || []).filter((i) => routineId(i) && i.end > now && i.start <= now + DAY);
    const turns = (d.items || []).filter((i) => i.kind === 'turn' && i.start <= now && (i.status === 'running' || i.end > now - DAY));
    const every = [...new Set([...recurring.map((p) => p.agent), ...routines.filter((x) => !x.off).map((x) => x.agent), ...runs.map((i) => i.agent), ...turns.map((i) => i.agent)])];
    const agents = every.slice(0, geo.maxRings), n = Math.max(1, agents.length), ring = Math.min(geo.ring, (geo.rMax - geo.r0) / n - geo.gap);
    const outer = geo.r0 + n * (ring + geo.gap), S = geo.size, cx = S / 2, cy = S / 2;
    const labelR = Math.max(outer + 30, geo.labelR), rad = (secs) => secs / DAY * 2 * Math.PI;
    const kids = [h('svg:circle', { cx, cy, r: outer + 14, class: 'lp-face' })];
    for (let i = 0; i < 24; i++) {                                 // hour ticks + labels every 3 h
      const a = dayAngle(i * HOUR), [x0, y0] = polar(cx, cy, outer + 6, a), [x1, y1] = polar(cx, cy, outer + (i % 3 ? 10 : 16), a);
      kids.push(h('svg:line', { x1: x0, y1: y0, x2: x1, y2: y1, class: 'lp-tick' + (i % 6 ? '' : ' major') }));
      if (i % 3 === 0) { const [lx, ly] = polar(cx, cy, labelR, a); kids.push(h('svg:text', { x: lx, y: ly + 4, class: 'lp-hour', 'text-anchor': 'middle' }, pad(i))); }
    }
    const arc = (r0, r1, start, end, least, cls, id, tip, pick) => {
      const a0 = dayAngle(secOfDay(start));
      kids.push(h('svg:path', { d: arcPath(cx, cy, r0, r1, a0, a0 + Math.max(least, rad(end - start))), class: cls, style: `--ag:${hueColor(id)}`, onclick: pick }, h('svg:title', {}, tip)));
    };
    agents.forEach((id, i) => {
      const r0 = geo.r0 + i * (ring + geo.gap), r1 = r0 + ring, mid = r0 + ring * 0.42;
      kids.push(h('svg:circle', { cx, cy, r: (r0 + r1) / 2, class: 'lp-track', 'stroke-width': ring }));
      for (const p of recurring.filter((x) => x.agent === id)) {
        let occ = expandRepeat(p, now, now + DAY, 96), dim = false;              // the coming cycle (24 h from now)
        if (!occ.length) { occ = expandRepeat(p, now, now + 8 * DAY, 1); dim = true; }
        for (const o of occ) arc(r0 + 1, r1 - 1, o.start, o.end, 0.025, `lp-arc pk-${p.kind || 'work'}${dim ? ' dim' : ''}${o.start <= now && now < o.end ? ' live' : ''}`, id, `${nameOf(id)} · ${p.title} · ${hm(o.start)}–${hm(o.end)} · ↻ ${repeatText(p.repeat)}`, () => on.plan(p));
      }
      const loud = (t) => (t.status === 'done' ? 0 : t.status === 'failed' ? 2 : 1);    // failed ones are drawn last, on top
      for (const t of turns.filter((x) => x.agent === id).sort((x, y) => loud(x) - loud(y))) {
        const s = Math.max(t.start, now - DAY), e = t.status === 'running' ? now : t.end;
        arc(r0 + 1, mid - 0.5, s, e, loud(t) ? 0.035 : 0.014, `lp-turn s-${stCls(t.status)}`, id, `${nameOf(id)} · ${t.project} · ${t.title} · ${WORD[t.status] || t.status} · ${hm(t.start)}–${hm(e)}`, () => on.item(t));
      }
      for (const o of runs.filter((x) => x.agent === id)) arc(mid + 0.5, r1 - 1, o.start, o.end, 0.03, 'lp-arc lp-run', id, `${nameOf(id)} · ${o.title} · planned ${hm(o.start)}`, () => on.item(o));
      for (const x of routines.filter((y) => y.agent === id && !y.off && y.next > now + DAY)) arc(mid + 0.5, r1 - 1, x.next, x.next + 25 * MIN, 0.05, 'lp-arc lp-run dim', id, `${nameOf(id)} · ${x.title} · ${x.project} · next ${dayLabel(x.next)} ${hm(x.next)}`, () => on.routine(x));
    });
    const oneOff = (d.items || []).filter((i) => i.kind === 'plan' && !i.repeat && !i.mirror && i.end > now && i.start < now + DAY);
    for (const it of oneOff) arc(outer + 1, outer + 5, it.start, it.end, 0.02, 'lp-once', it.agent, `${nameOf(it.agent)} · ${it.title} · ${hm(it.start)} (one-off)`, () => on.item(it));
    const an = dayAngle(secOfDay(now)), [hx, hy] = polar(cx, cy, outer + 18, an), [hx0, hy0] = polar(cx, cy, geo.r0 - 12, an);
    kids.push(h('svg:line', { x1: hx0, y1: hy0, x2: hx, y2: hy, class: 'lp-now' }), h('svg:circle', { cx: hx, cy: hy, r: 4.5, class: 'lp-now-dot' }),
      h('svg:text', { x: cx, y: cy - 4, class: 'lp-clock', 'text-anchor': 'middle' }, hm(now)),
      h('svg:text', { x: cx, y: cy + 16, class: 'lp-sub', 'text-anchor': 'middle' }, '24 h cycle'));
    const svg = h('svg:svg', { class: 'lp-svg', viewBox: `0 0 ${S} ${S}`, role: 'img', 'aria-label': `24 hour clock, one ring per agent: ${runs.length} planned routine runs, ${turns.length} turns of the last 24 hours` }, kids);
    const nextOf = (p) => (expandRepeat(p, now, now + 60 * DAY, 1)[0] || {}).start;
    const row = (id, title, sub, right, pick, cls, tip) => h('button', { class: 'lp-item' + (cls || ''), type: 'button', title: tip || null, style: `--ag:${hueColor(id)}`, onclick: pick },
      h('span', { class: 'lp-badge', text: '↻' }), h('span', { class: 'lp-item-main' }, h('span', { class: 'lp-item-t', text: title }), h('span', { class: 'lp-item-s', text: sub })), h('span', { class: 'lp-item-n mono', text: right }));
    const list = [
      ...routines.map((x) => [x.next || 9e15, () => row(x.agent, `${x.title} · ${x.project}`, [nameOf(x.agent), x.every, x.loop && 'loop: ' + x.loop].filter(Boolean).join(' · '), x.off || (x.next ? (x.next <= now ? 'due' : rel(x.next, now)) : '—'), () => on.routine(x), x.off ? ' off' : '', x.loop)]),
      ...recurring.map((p) => { const nx = nextOf(p); return [nx || 9e15, () => row(p.agent, p.title, `${nameOf(p.agent)}${p.with ? ' ⇄ ' + nameOf(p.with) : ''} · ${hm(p.start)} · ${dur(p.minutes * 60)} · ${repeatText(p.repeat)}`, nx ? rel(nx, now) : 'ended', () => on.plan(p))]; }),
    ].sort((x, y) => x[0] - y[0]).map((x) => x[1]());
    const say = (id) => { const ts = turns.filter((t) => t.agent === id), bad = ts.filter((t) => t.status === 'failed').length; return nameOf(id) + (ts.length ? ` · ${ts.length} turn${ts.length > 1 ? 's' : ''}${bad ? `, ${bad} failed` : ''}` : ''); };
    return h('div', { class: 'lp', 'data-c': 'Calendar/Loops' },
      h('div', { class: 'lp-ring' }, svg),
      h('div', { class: 'lp-side' }, h('div', { class: 'eyebrow', text: 'routines and repeating blocks, next first' }),
        list.length ? h('div', { class: 'lp-list' }, list) : h('p', { class: 'muted small', text: 'Nothing repeats yet. Create a routine on the main page (Routines › + Routine…) and its agent works on a project every hour, day or week. Or open a block in the calendar and set REPEAT ↻. Both show up here as loops.' }),
        agents.length ? h('div', { class: 'eyebrow lp-gap', text: 'rings, inside to outside' }) : null,
        agents.length ? h('div', { class: 'lp-legend' }, agents.map((id, i) => h('span', { style: `--ag:${hueColor(id)}` }, h('span', { class: 'cal-pal-dot' }), `${i + 1} · ${say(id)}`)), every.length > agents.length ? h('span', { text: `${every.length - agents.length} more agents have no ring` }) : null) : null,
        agents.length ? h('div', { class: 'lp-legend' }, [['run', 'planned, next 24 h'], ['later', 'next run is later'], ['past', 'turn, last 24 h'], ['bad', 'failed turn'], ['cut', 'interrupted']].map(([c, t]) => h('span', {}, h('i', { class: 'lp-key ' + c }), t))) : null));
  }
  function paintLoop() {
    if (!C.loopEl || C.zoom !== 'loop') return;
    if (!C.d) { C.loopEl._sig = ''; C.loopEl.replaceChildren(h('p', { class: 'muted', text: 'Loading…' })); return; }
    const now = nowS(), sig = JSON.stringify([Math.floor(now / 60), C.d.items.map((i) => [keyOf(i), i.status]), C.d.plans, C.game && C.game.routines]);
    if (C.loopEl._sig === sig) return;                       // rebuilt once a minute or on change, so hover and focus survive the 5 s refresh
    C.loopEl._sig = sig;
    C.loopEl.replaceChildren(loopView(C.d, now, LOOP, C.game, {
      plan: (p) => { C.sel = { item: `plan #${p.id}|${p.agent}`, plan: p.id }; renderInsp(true); },
      item: (it) => { C.sel = { item: keyOf(it), snap: it }; renderInsp(true); },
      routine: (x) => {
        const run = C.d.items.filter((i) => routineId(i) === x.id && i.end > now).sort((a, b) => a.start - b.start)[0];
        const it = run || { kind: 'order', agent: x.agent, title: `↻ ${x.title} · ${x.project}`, project: x.project, start: x.next || now, end: (x.next || now) + 25 * MIN, status: x.off ? 'skipped' : 'planned', estimated: true, how: x.off ? `This routine is ${x.off}: it does not run by itself.` : '', source: 'routine ' + x.id };
        C.sel = { item: keyOf(it), snap: it }; renderInsp(true);
      },
    }));
  }

  function paint() {
    if (!C.tl) return;
    applyAccent();
    const d = C.d;
    if (!d) { C.tl.setData({ rows: [], items: [] }); paintStrip(); return; }
    addTermAgents(d);
    C.byId = new Map(d.agents.map((a) => [a.id, a]));
    const palSig = d.agents.map((a) => a.id + a.model).join() + JSON.stringify(((C.fleet && C.fleet.agents) || []).map((a) => [a.rank, a.share])) + !!C.hermes + (d.plans || []).length + d.items.map((i) => i.agent).join();
    if (C.pal && C.pal._sig !== palSig) { C.pal._sig = palSig; paintPalette(); }
    C.byAgent = new Map();
    for (const i of d.items) { if (!C.byAgent.has(i.agent)) C.byAgent.set(i.agent, []); C.byAgent.get(i.agent).push(i); }
    C.tl.setData({ rows: lanesOf(d, C.pinned), items: d.items, now: nowS() });
    paintStrip(); paintLoop();
    renderInsp(false);
  }
  async function refresh() {
    if (!C.tl) return;
    const [a, b] = C.tl.range(), s = b - a;
    let from = Math.floor(a - s / 2), to = Math.ceil(b + s / 2);
    const loop = C.zoom === 'loop';
    if (loop) { from = Math.floor(nowS() - DAY); to = Math.ceil(nowS() + DAY + MIN); }   // the clock shows ±24 h, wherever the timeline is
    if (to - from > MAXW) { const m = (a + b) / 2; from = Math.floor(m - MAXW / 2); to = from + MAXW; }
    const seq = ++C.seq;
    try {
      const [d, fl, game] = await Promise.all([Z.api(`/api/schedule?from=${from}&to=${to}`), Z.api('/api/fleet').catch(() => null), loop ? Z.api('/api/game').catch(() => null) : null]);
      if (seq !== C.seq || !C.tl) return;
      if (fl) C.fleet = fl;
      if (game) C.game = game;
      C.skew = d.now - Date.now() / 1000; C.err = '';
      d.items = decorate(d, from, to, d.now);
      let sd = d;
      if (!(from <= d.now - 60 && to >= d.now + DAY)) {
        try { sd = await Z.api(`/api/schedule?from=${Math.floor(d.now - HOUR)}&to=${Math.ceil(d.now + DAY)}`); sd.items = decorate(sd, d.now - HOUR, d.now + DAY, d.now); } catch (e) { sd = null; }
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
  /** Slider position s ∈ [0, 1000] ↔ perceived span V, logarithmic: V = exp(lnMin + s/1000·(lnMax − lnMin)). */
  const sliderToSpan = (s, lo, hi) => Math.exp(Math.log(lo) + s / 1000 * (Math.log(hi) - Math.log(lo)));
  const spanToSlider = (V, lo, hi) => 1000 * (Math.log(V) - Math.log(lo)) / (Math.log(hi) - Math.log(lo));
  const spanBounds = () => [CAM.minSpan, C.tl ? C.tl.w(CAM.maxSpan) : CAM.maxSpan];
  function onRange([a, b], moving) {
    if (C.rangeLbl) C.rangeLbl.textContent = `${dayLabel(a)} ${hm(a)} → ${sameDay(a, b) ? '' : dayLabel(b) + ' '}${hm(b)} · ${dur(b - a)}`;
    if (C.slider && document.activeElement !== C.slider) { const [lo, hi] = spanBounds(); C.slider.value = String(Math.round(1000 - spanToSlider(C.tl.v.tV, lo, hi))); /* left = compressed (long span), right = expanded (detail) */ }
    if (C.zoom !== 'loop') {
      const z = ZOOMS.find(([id, , s]) => s && Math.abs(Math.log((b - a) / s)) < 0.06);
      for (const btn of C.zoomBtns) btn.setAttribute('aria-pressed', String(z ? btn.dataset.zoom === z[0] : false));
      if (!moving) { clearTimeout(C.spanT); C.spanT = setTimeout(() => { if (C.zoom === 'loop') return; LS('span', String(Math.round(b - a))); LS('zoom', z ? z[0] : 'free'); }, 400); }
    }
    if (!moving && C.zoom !== 'loop' && C.d && (a < C.from || b > C.to)) { clearTimeout(C.refreshT); C.refreshT = setTimeout(refresh, 250); }
  }
  function setZoom(id) {
    C.zoom = id; LS('zoom', id);
    for (const btn of C.zoomBtns) btn.setAttribute('aria-pressed', String(btn.dataset.zoom === id));
    const loop = id === 'loop';
    C.host.classList.toggle('hidden', loop); C.loopEl.classList.toggle('hidden', !loop);
    C.root.classList.toggle('is-loop', loop);
    if (loop) { C.loopEl._sig = ''; paintLoop(); refresh(); Z.track('reach', 'calendar/loops'); return; }
    const z = ZOOMS.find((x) => x[0] === id);
    if (z && C.tl) C.tl.span(z[2], true);
  }
  function makeTimeline(range) {
    if (C.tl) C.tl.destroy();
    C.tl = new Timeline(C.host, {
      labelW: 260, labelH: 64, colW: 170, rowH: 62, groupH: 30, vertical: C.vert, log: C.log, from: range[0], to: range[1],
      corner: null,
      label: labelOf, labelSig, who, onSelect: select, onPlan: openDraft, onMove: movePlan, canMove, laneOf: (it) => (C.by === 'project' ? (it.mirror ? null : it.project || '') : it.agent), onRange, barInfo,
      trailPlace: (it) => (C.by === 'project' ? nameOf(it.agent) : it.project),
      snapMin: SNAP_MIN, minPlanMin: MIN_PLAN_MIN, maxPlanMin: MAX_PLAN_MIN, planColors: PLAN_COLORS,
      hintEmpty: ([a, b]) => `Nothing scheduled ${hm(a)} – ${sameDay(a, b) ? hm(b) : dayLabel(b) + ' ' + hm(b)}. Drag an agent from the list onto the calendar.`,
      emptyText: () => (C.err ? `✕ The schedule could not be loaded (${C.err}). Retrying every 5 s.`
        : !C.d ? 'Loading the schedule…' : 'No agent has work in this window. Drag an agent from the list onto the calendar — its lane appears.'),
    });
    paint();
  }
  function setOrientation(vert) {
    C.vert = vert; LS('vert', vert ? '1' : '0');
    for (const b of Z.$$('[data-orient]', C.root)) b.setAttribute('aria-pressed', String((b.dataset.orient === 'v') === vert));
    makeTimeline(C.tl ? C.tl.range() : [nowS() - 4 * HOUR, nowS() + 20 * HOUR]);
  }
  function setLog(log) {
    C.log = log; LS('log', log ? '1' : '0');
    for (const b of Z.$$('[data-scale]', C.root)) b.setAttribute('aria-pressed', String((b.dataset.scale === 'log') === log));
    if (C.tl) C.tl.setLog(log);
  }
  function onEsc(e) {
    if (e.key !== 'Escape') return;
    if (C.pop) { e.preventDefault(); closePop(); return; }
    if (C.sel && !e.target.closest('input, textarea, select')) closeInsp();
  }
  const onStorage = (e) => { if (e.key === 'zorganic.cal.accent') applyAccent(); };

  async function render() {
    leave();
    Z.track('reach', 'calendar');
    C.root = h('div', { class: 'cal', 'data-c': 'Calendar' });
    applyAccent();
    C.strip = h('div', { class: 'cal-strip', 'data-c': 'Calendar/Now', 'aria-live': 'polite' });
    C.rangeLbl = h('span', { class: 'cal-range mono', title: 'the time window on screen' });
    C.zoomBtns = ZOOMS.map(([id, l, s]) => h('button', { class: 'chip', type: 'button', 'data-zoom': id, 'aria-pressed': String(C.zoom === id), text: l,
      title: s ? `show ${l} with now in the middle` : 'routines and repeating blocks on a 24 h clock', onclick: () => setZoom(id) }));
    C.slider = h('input', { class: 'cal-slider', type: 'range', min: 0, max: 1000, step: 1, 'aria-label': 'compress or expand the timeline',
      title: 'compress ← → expand (also ⌘/ctrl-scroll or pinch)', oninput: () => { const [lo, hi] = spanBounds(); if (C.tl) C.tl.setSpanU(sliderToSpan(1000 - Number(C.slider.value), lo, hi)); } });
    const seg = (label, kids) => h('span', { class: 'cal-grp' }, h('span', { class: 'eyebrow', text: label }), h('span', { class: 'cal-seg', role: 'group', 'aria-label': label }, kids));
    const tb = (attrs, text, title, onclick) => h('button', Object.assign({ class: 'chip', type: 'button', text, title, onclick }, attrs));
    const bar = h('div', { class: 'cal-bar', 'data-c': 'Calendar/Toolbar' },
      h('button', { class: 'btn', type: 'button', text: 'Now', title: 'glide back to now (T)', onclick: () => { if (C.zoom === 'loop') setZoom('1d'); else if (C.tl) C.tl.today(); } }),
      h('span', { class: 'cal-seg' }, tb({ 'aria-label': 'earlier' }, '‹', 'earlier (←)', () => C.tl && C.tl.pan(-0.5)), tb({ 'aria-label': 'later' }, '›', 'later (→)', () => C.tl && C.tl.pan(0.5))),
      seg('zoom', C.zoomBtns),
      seg('lanes', [['agent', 'agents'], ['project', 'projects']].map(([k, l]) => tb({ 'data-by': k, 'aria-pressed': String(C.by === k) }, l, `one lane per ${k}`, () => { C.by = k; LS('by', k); for (const b of Z.$$('[data-by]', C.root)) b.setAttribute('aria-pressed', String(b.dataset.by === k)); paint(); }))),
      h('span', { class: 'cal-grp' }, C.slider),
      tb({ 'data-scale': 'log', 'aria-pressed': String(C.log) }, 'near-now focus', 'logarithmic time: detail near now, the far future compressed', () => setLog(!C.log)),
      tb({ 'data-orient': 'v', 'aria-pressed': String(C.vert) }, 'vertical', 'time runs top to bottom, lanes become columns', () => setOrientation(!C.vert)),
      h('span', { class: 'grow' }), C.rangeLbl);
    const legend = h('div', { class: 'cal-legend', 'aria-label': 'legend' },
      MARKS.map(([st, txt, o]) => h('span', { class: 'cal-lg' }, Z.stepMark(st, Object.assign({ size: 15 }, o)), txt)), h('span', { class: 'cal-dot', text: '·' }),
      LEGEND.map(([cls, txt]) => h('span', { class: 'cal-lg' }, h('span', { class: 'cal-sw tl-bar k-plan ' + cls }), txt)),
      h('span', { class: 'cal-lg' }, h('span', { class: 'tl-rec', text: '↻' }), 'recurring'), h('span', { class: 'cal-dot', text: '·' }),
      TRAIL_LEGEND.map(([cls, txt]) => h('span', { class: 'cal-lg' }, h('span', { class: 'cal-sw tl-bar is-trail ' + cls }), txt)),
      h('span', { class: 'grow' }),
      h('span', { class: 'muted small', text: 'drag time axis or Shift+drag to pan · ⌘/ctrl-scroll or pinch zooms at the cursor' }));
    C.host = h('div', { class: 'cal-host well', 'data-c': 'Calendar/Grid' });
    C.loopEl = h('div', { class: 'cal-loop well hidden', 'data-c': 'Calendar/Loop' });
    C.insp = h('aside', { class: 'cal-insp well hidden', 'data-c': 'Calendar/Inspector', 'aria-label': 'details' });
    C.dropMin = clampNum(Number(LS('dropMin')) || NEW_BLOCK_MIN, MIN_PLAN_MIN, MAX_PLAN_MIN); C.dropProj = C.dropProj || '';
    C.pal = h('aside', { class: 'cal-pal well', 'data-c': 'Calendar/Agents' });
    loadHermes().then(() => { if (C.pal) C.pal._sig = ''; if (C.tl) paint(); });
    C.root.append(bar, C.strip, h('div', { class: 'cal-main' }, C.pal, h('div', { class: 'cal-center' }, C.host, C.loopEl, legend), C.insp));
    Z.$('#view').replaceChildren(C.root);
    const z = ZOOMS.find((x) => x[0] === C.zoom);
    const span = z && z[2] ? z[2] : Math.min(31 * DAY, Math.max(HOUR, Number(LS('span')) || DAY)), now = Date.now() / 1000;
    makeTimeline([now - span * CAM.nowFrac, now + span * (1 - CAM.nowFrac)]);
    paintPalette();
    if (C.zoom === 'loop') setZoom('loop');
    onRange(C.tl.range(), false);
    Z.api('/api/sources').then((d) => { C.sources = (d.projects || []).filter((x) => x.path).map((x) => ({ name: x.name, path: x.path })); }).catch(() => { C.sources = []; });
    document.addEventListener('keydown', onEsc);
    addEventListener('storage', onStorage);
    await refresh();
    if (Z.calendarFocus && C.d) {
      const k = Z.calendarFocus; Z.calendarFocus = null;
      const it = findItem(C.d.items, k);
      if (it) focusItem(it);
    }
    C.timer = setInterval(() => { if (Z.view === 'calendar' && !document.hidden && C.tl && !C.tl.busy) refresh(); }, 5000);
  }
  function leave() {
    clearInterval(C.timer); clearTimeout(C.refreshT); C.timer = 0;
    closePop();
    document.removeEventListener('keydown', onEsc);
    removeEventListener('storage', onStorage);
    if (C.tl) { C.tl.destroy(); C.tl = null; }
    C.sel = null; C.d = null; C.sd = null; C.game = null; C.err = ''; C.inspSig = ''; C.seq++;
  }
  Z.register('calendar', { title: 'Calendar', render, leave });
  Z.calendar = { refresh: () => refresh(), keyOf, focus: (key) => { Z.calendarFocus = key; Z.go('calendar'); }, applyAccent, _state: () => C };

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
      who: (id) => { const a = map.get(id); return { name: a ? a.short || a.name : plainName(id), model: a ? a.model + (a.model_source === 'assigned' ? '' : ' (default)') : '' }; },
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
