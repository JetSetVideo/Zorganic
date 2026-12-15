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

  // ───────────── owner-editable tables ─────────────
  /** Category look: hue (OKLCH-ish HSL hue), chip label, 24×24 glyph path. */
  const PALETTE = {
    web:     { hue: 205, sat: 85, label: 'Website',  glyph: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm-9 9h18M12 3c2.6 2.6 3.6 5.6 3.6 9s-1 6.4-3.6 9c-2.6-2.6-3.6-5.6-3.6-9s1-6.4 3.6-9Z' },
    game:    { hue: 275, sat: 80, label: 'Game',     glyph: 'M7 8h10a4 4 0 0 1 4 4v1.5a3 3 0 0 1-5.4 1.8L14.5 14h-5l-1.1 1.3A3 3 0 0 1 3 13.5V12a4 4 0 0 1 4-4Zm0 2.5v3M5.5 12h3M15.5 11.2v.1M17.8 13v.1' },
    media:   { hue: 325, sat: 80, label: 'Media',    glyph: 'M4 9v6M8 6v12M12 3v18M16 7v10M20 10v4' },
    trading: { hue: 150, sat: 70, label: 'Trading',  glyph: 'M3 17l5-5 4 3 8-9M15 6h5v5' },
    film:    { hue: 32,  sat: 90, label: 'Film',     glyph: 'M4 6h16v12H4zM4 9.5h16M4 14.5h16M8 6v3.5M12 6v3.5M16 6v3.5M8 14.5V18M12 14.5V18M16 14.5V18' },
    tool:    { hue: 185, sat: 75, label: 'Tool',     glyph: 'M14.5 4.5a4 4 0 0 0-5 5L4 15l2.5 2.5 2.5 2.5 5.5-5.5a4 4 0 0 0 5-5l-2.5 2.5-2.5-.5-.5-2.5 2.5-2.5Z' },
    other:   { hue: 220, sat: 18, label: 'Project',  glyph: 'M4 7h6l2 2h8v9H4z' },
  };
  /** First matching rule wins; tested against "name · note · path · github". */
  const CATEGORY_RULES = [
    ['film',    /InternetProphet|LouisRobertPelletier|\bmovie\b|\bfilm\b(?! production)/i],
    ['trading', /trader|strades|finance|trading|\bstock|crypto/i],
    ['game',    /tcg|mytherrania|genemon|combatoperation|darkestlight|staticwars|\bgame\b|\brts\b|fighter|shooter|battler|dungeon|spider/i],
    ['media',   /arstechnic|stemdeck|voicebox|comfyui|voxcpm|stable-diffusion|spooty|\baudio\b|\bvideo\b|avatar|vfx|\bnft\b|film production/i],
    ['web',     /page_perso|website|next\.?js|nuxt/i],
    ['tool',    /zorganic|cognee|chatdev|scrapper|datamanager|notion workspace|k0dx/i],
  ];
  /** Sizes (px) for dials and the carousel geometry. */
  const SIZES = { dialFront: 92, dialSide: 46, thumb: 26, spread1: 226, spreadN: 56, depth: 60, tilt: 28, sideFade: 0.1, visible: 4.6 };
  /** GitHub sync badge per projmeta state: [css tone, text(st)]. */
  const SYNC = {
    ok:     ['ok',   () => '✓ on GitHub, up to date'],
    ahead:  ['warn', (st) => `↑ ${st.ahead} local commit${st.ahead === 1 ? '' : 's'} not pushed`],
    behind: ['info', () => '↓ GitHub newer — pull'],
    none:   ['mute', () => 'not on GitHub'],
    third:  ['third', (st) => `third-party repo · ${st.owner}`],
  };
  /** Project roles (projmeta.rs): key, short label, long hint, glyph. */
  const ROLES = [
    ['active',   'Active',      'Active — agents work on it',               '●'],
    ['product',  'Product',     "Product — keep updated, don't touch",      '🔒'],
    ['readonly', 'Third-party', 'Third-party — read only',                  '👁'],
  ];
  const HOME_RE = /^\/(home|Users)\/[^/]+/;

  // ───────────── category: small pure functions ─────────────
  /** Name, note, the last two path segments (never the home dir: it holds the user name) and the repo name (not the owner). */
  const tailOf = (path, n = 2) => (path || '').split('/').filter(Boolean).slice(-n).join('/');
  const haystack = (p) => [p.name, p.note, tailOf(p.path), tailOf(p.github, 1)].filter(Boolean).join(' · ');
  const categoryOf = (p, rules = CATEGORY_RULES) => (rules.find(([, re]) => re.test(haystack(p))) || ['other'])[0];
  const lookOf = (p, rules = CATEGORY_RULES, palette = PALETTE) => ({ id: categoryOf(p, rules), ...palette[categoryOf(p, rules)] });
  const hsl = (look, l, a = 1) => `hsl(${look.hue} ${look.sat}% ${l}% / ${a})`;
  const lookVars = (look) => ({ '--cat-h': String(look.hue), '--cat-s': `${look.sat}%` });
  const uncommitted = (p) => { const m = /(\d+) uncommitted/.exec(p.note || ''); return m ? Number(m[1]) : 0; };
  const filesSeen = (p) => { const m = /([\d,]+) file\(s\) seen/.exec(p.note || ''); return m ? Number(m[1].replace(/,/g, '')) : 0; };
  const describe = (p) => (/uncommitted|file\(s\) seen/.test(p.note || '') ? '' : p.note || '');
  const lastOf = (acts, source) => acts.find((a) => a.source === source) || null;
  let gradSeq = 0;

  /**
   * projectIcon(name, look, size) → <svg:g>: radial-gradient disc, linear sheen,
   * a crisp 1.5px ring in the category hue, monogram (or glyph when tiny).
   */
  function projectIcon(name, look, size, at = { x: 0, y: 0 }) {
    const id = `pi${++gradSeq}`, c = size / 2, r = c - 1;
    const tiny = size < 22;
    const g = h('svg:g', { class: 'pi', transform: `translate(${at.x} ${at.y})` });
    g.append(h('svg:defs', null,
      h('svg:radialGradient', { id: `${id}r`, cx: '35%', cy: '28%', r: '80%' },
        h('svg:stop', { offset: '0', 'stop-color': hsl(look, 72) }),
        h('svg:stop', { offset: '.55', 'stop-color': hsl(look, 38) }),
        h('svg:stop', { offset: '1', 'stop-color': hsl(look, 14) })),
      h('svg:linearGradient', { id: `${id}l`, x1: '0', y1: '0', x2: '0', y2: '1' },
        h('svg:stop', { offset: '0', 'stop-color': '#fff', 'stop-opacity': '.32' }),
        h('svg:stop', { offset: '.5', 'stop-color': '#fff', 'stop-opacity': '0' }))));
    g.append(h('svg:circle', { cx: c, cy: c, r, fill: `url(#${id}r)` }));
    g.append(h('svg:ellipse', { cx: c, cy: c * 0.62, rx: r * 0.78, ry: r * 0.5, fill: `url(#${id}l)` }));
    g.append(h('svg:circle', { class: 'pi-ring', cx: c, cy: c, r: r - 0.25, fill: 'none', stroke: hsl(look, 70), 'stroke-width': 1.5 }));
    if (tiny) {
      const k = size / 24 * 0.62;
      g.append(h('svg:path', { d: look.glyph, fill: 'none', stroke: '#fff', 'stroke-width': 2.2, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', transform: `translate(${c - 12 * k} ${c - 12 * k}) scale(${k})` }));
    } else {
      g.append(h('svg:text', { x: c, y: c, 'text-anchor': 'middle', 'dominant-baseline': 'central', class: 'pi-mono', 'font-size': (size * 0.36).toFixed(1), fill: '#fff' }, Z.monogram(name)));
      const b = size * 0.42, k = b / 24 * 0.66, bx = size - b * 0.72, by = size - b * 0.72;
      g.append(h('svg:circle', { cx: bx, cy: by, r: b / 2, fill: hsl(look, 20), stroke: hsl(look, 78), 'stroke-width': 1.4 }));
      g.append(h('svg:path', { d: look.glyph, fill: 'none', stroke: '#fff', 'stroke-width': 2.3, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', transform: `translate(${bx - 12 * k} ${by - 12 * k}) scale(${k})` }));
    }
    return g;
  }

  /** Card x-offset / depth / tilt for slot offset o (pure). */
  const cardPose = (o, sz = SIZES) => {
    const a = Math.abs(o);
    const x = Math.sign(o) * (Math.min(a, 1) * sz.spread1 + Math.max(0, a - 1) * sz.spreadN);
    return `translate(-50%, -50%) translateX(${x.toFixed(1)}px) translateZ(${(-a * sz.depth).toFixed(1)}px) rotateY(${(-Math.max(-1, Math.min(1, o)) * sz.tilt).toFixed(1)}deg)`;
  };
  const S = Z.Sources = { data: null, byKey: new Map(), acts: new Map(), subs: new Set(), timer: 0, fast: 0 };
  const reduce = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  /** projmeta: GitHub status + roles, keyed by local path. */
  const M = Z.ProjMeta = { repos: {}, roles: {}, subs: new Set() };
  M.load = async function load() {
    try { const [st, ro] = await Promise.all([Z.api('/api/pm/status'), Z.api('/api/pm/roles')]); M.repos = st.repos || {}; M.roles = ro.roles || {}; if (st.busy) setTimeout(M.load, 5000); } catch (e) { console.warn('projmeta', e); }
    for (const fn of M.subs) fn();
  };
  M.setRole = async function setRole(path, role) {
    M.roles[path] = role; for (const fn of M.subs) fn();
    try { const ro = await Z.api('/api/pm/role', { path, role }); M.roles = ro.roles || M.roles; } catch (e) { console.warn(e); }
    for (const fn of M.subs) fn();
  };
  const roleOf = (p) => (p.path && M.roles[p.path]) || (p.origin === 'github' && p.github && !p.github.toLowerCase().startsWith('jetsetvideo/') ? 'readonly' : 'active');
  const tildePath = (path) => (path || '').replace(HOME_RE, '~');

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
    const look = opts.look || lookOf(p);
    const svg = h('svg:svg', { class: 'pdial' + (live ? ' live' : '') + (opts.animate && !reduce() ? ' drawing' : ''), width: s, height: s, viewBox: `0 0 ${s} ${s}`, role: 'img',
      'aria-label': `${p.name}: activity by hour over 30 days${live ? ', running now' : ''}${dirty ? ', uncommitted changes' : ''}` });
    for (const [k, v] of Object.entries(lookVars(look))) svg.style.setProperty(k, v);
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
    svg.append(projectIcon(p.name, look, inner, { x: (s - inner) / 2, y: (s - inner) / 2 }));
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
  Z.projectLook = (p) => lookOf(p);
  setInterval(() => { for (const d of document.querySelectorAll('.pdial')) if (d.tick) d.tick(); }, 60e3);

  // ───────────── helpers ─────────────
  const ORIGIN = { local: /Mac/.test(navigator.platform) ? 'This Mac' : 'This PC', volume: 'Drive', github: 'GitHub', gdrive: 'Google Drive', onedrive: 'OneDrive', icloud: 'iCloud', dropbox: 'Dropbox', notion: 'Notion' };
  const KIND = { code: ['local', 'volume', 'github'], files: ['gdrive', 'onedrive', 'icloud', 'dropbox'], notion: ['notion'] };
  const agoOr = (t, none) => (t ? Z.ago(t) : none);

  const fact = (label, value, cls = '') => (value ? h('div', { class: 'pc-fact ' + cls }, h('span', { class: 'pc-fk', text: label }), h('span', { class: 'pc-fv', text: value, title: value })) : null);
  const fmtCount = (n) => n.toLocaleString();

  /** Front-card body: facts grid, recent activity, actions (pure → nodes). */
  /** GitHub sync badge for a project (null when unknown). */
  function syncBadge(p, repos = M.repos, sync = SYNC) {
    const st = p.path ? repos[p.path] : null;
    if (!st) return p.origin === 'github' ? h('span', { class: 'pm-badge pm-ok', text: 'on GitHub only' }) : null;
    const [tone, text] = sync[st.state] || sync.none;
    const tip = [st.github && `github.com/${st.github}`, st.pushed_t ? `last push ${Z.ago(st.pushed_t)}` : '', st.dirty ? `${st.dirty} uncommitted` : ''].filter(Boolean).join(' · ');
    return h('span', { class: `pm-badge pm-${tone}`, text: text(st), title: tip });
  }
  const roleBadge = (role, roles = ROLES) => { const r = roles.find((x) => x[0] === role) || roles[0]; return h('span', { class: `pm-role pm-role-${r[0]}`, title: r[2], text: `${r[3]} ${r[1]}` }); };
  /** Segmented control that sets the project's role. */
  function roleControl(p, role, roles = ROLES) {
    return h('div', { class: 'pm-seg', role: 'radiogroup', 'aria-label': 'Role for agents' }, h('span', { class: 'pm-seg-k', text: 'role' }),
      ...roles.map(([k, label, hint]) => h('button', { type: 'button', role: 'radio', class: `pm-seg-b pm-role-${k}`, 'aria-checked': String(k === role), title: hint, text: label,
        onclick: (e) => { e.stopPropagation(); if (p.path) M.setRole(p.path, k); } })));
  }

  function frontDetail(p, lv, acts, hist) {
    const dirty = uncommitted(p), files = filesSeen(p), bz = S.busiest(hist);
    const st = (p.path && M.repos[p.path]) || {};
    const commit = lastOf(acts, 'git'), push = p.github || p.origin === 'github' ? lastOf(acts, 'github') : null;
    const status = [
      lv.run ? h('span', { class: 'st st-running', text: `run #${lv.run.id} running` }) : lv.proc ? h('span', { class: 'st st-running', text: `dev server :${lv.proc.port || '…'}` }) : null,
      dirty ? h('span', { class: 'st st-warn', text: `${fmtCount(dirty)} uncommitted` }) : null,
    ].filter(Boolean);
    const grid = h('div', { class: 'pc-facts-grid small' },
      fact('Path', p.path ? tildePath(p.path) : p.github || p.url || '', 'mono wide'),
      fact('Branch', p.branch ? `⎇ ${p.branch}` : '', 'mono'),
      fact('Remote', st.github || p.github || ''),
      fact('Commit', commit ? `${Z.ago(commit.t)} — ${commit.title}` : '', 'wide'),
      fact('Push', st.pushed_t ? Z.ago(st.pushed_t) : push ? Z.ago(push.t) : p.origin === 'github' && p.last ? Z.ago(p.last) : ''),
      fact('Size', files ? `${fmtCount(files)} files` : ''),
      fact('30 d', `${p.events_30d || 0} changes${bz ? ` · ${bz}` : ''}`));
    const actions = [];
    if (lv.gp) actions.push(h('button', { class: 'chip pc-act-main', type: 'button', text: 'Verify', title: `run the build/test pipeline on ${p.name}`, onclick: (e) => { e.stopPropagation(); Z.verify(lv.gp.id); } }));
    if (lv.gp && (lv.gp.props.tasks || []).includes('dev')) actions.push(h('button', { class: 'chip', type: 'button', text: 'Studio', title: `open ${p.name}'s dev preview in Studio`, onclick: (e) => { e.stopPropagation(); Z.go('studio'); } }));
    if (p.url) actions.push(h('a', { class: 'chip', href: p.url, target: '_blank', rel: 'noopener noreferrer', title: p.url, text: (p.origin === 'notion' ? 'Notion' : /github/.test(p.url) ? 'GitHub' : 'Open') + ' ↗', onclick: (e) => e.stopPropagation() }));
    actions.push(h('button', { class: 'chip', type: 'button', text: 'Plan', title: `plan work on ${p.name} in Calendar`, onclick: (e) => { e.stopPropagation(); Z.go('calendar'); } }));
    return [grid, p.path ? roleControl(p, roleOf(p)) : null, h('div', { class: 'pc-actions' }, ...status, h('span', { class: 'grow' }), ...actions)].filter(Boolean);
  }

  /** Large faded category glyph used as the card background. */
  const watermark = (look) => h('svg:svg', { class: 'pc-wm', viewBox: '0 0 24 24', 'aria-hidden': 'true' }, h('svg:path', { d: look.glyph }));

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
      this.metaSub = () => { if (this.root.isConnected) this.layout(true); };
      M.subs.add(this.metaSub); M.load();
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
        b.append(Z.projectDial(p, { size: SIZES.thumb }));
        for (const [n, v] of Object.entries(lookVars(lookOf(p)))) b.style.setProperty(n, v);
        return b;
      }));
      this.layout(true);
    }

    card(p, k) {
      const look = lookOf(p);
      const el = h('div', { class: `pc-card cat-${look.id}`, 'data-k': String(k), role: 'group', 'aria-roledescription': 'slide', 'aria-label': `${p.name} · ${look.label}` });
      for (const [n, v] of Object.entries(lookVars(look))) el.style.setProperty(n, v);
      el.addEventListener('click', (e) => { if (this.dragMoved) return; if (k !== this.i) { e.preventDefault(); this.go(k); } });
      const chip = h('span', { class: 'pc-cat' }, h('svg:svg', { viewBox: '0 0 24 24', width: 10, height: 10, 'aria-hidden': 'true' }, h('svg:path', { d: look.glyph })), look.label);
      const role = roleOf(p);
      el.classList.toggle('locked', role !== 'active');
      el.append(...[watermark(look),
        role !== 'active' ? h('span', { class: 'pc-lock', title: (ROLES.find((r) => r[0] === role) || ROLES[0])[2], text: '🔒' }) : null,
        h('div', { class: 'pc-name', text: p.name }),
        h('div', { class: 'pc-head' }, chip, h('span', { class: 'pc-origin', text: ORIGIN[p.origin] || p.origin }), h('span', { class: 'pc-tags' })),
        h('div', { class: 'pc-dial' }),
        h('div', { class: 'pc-sub small', title: [describe(p), p.path || p.url].filter(Boolean).join('\n'), text: [describe(p), agoOr(p.last, 'quiet')].filter(Boolean).join(' · ') }),
        h('div', { class: 'pc-detail' })].filter(Boolean));
      return el;
    }

    /** Fill the front card: big animated dial, facts, actions. Side cards: small static dial. */
    dress(el, p, front) {
      const dialHost = el.querySelector('.pc-dial');
      const want = front ? 'big' : 'small';
      if (dialHost.dataset.v !== want) { dialHost.dataset.v = want; dialHost.replaceChildren(Z.projectDial(p, { size: front ? SIZES.dialFront : SIZES.dialSide, animate: front })); }
      const det = el.querySelector('.pc-detail');
      const role = roleOf(p);
      el.classList.toggle('locked', role !== 'active');
      el.querySelector('.pc-tags').replaceChildren(...(front ? [roleBadge(role), syncBadge(p)].filter(Boolean) : []));
      if (!front) { det.replaceChildren(); return; }
      det.replaceChildren(...frontDetail(p, S.liveOf(p) || {}, S.acts.get(p.key) || [], S.hours(p.key).hist));
      // crossfade the detail in (the front changed): purpose = preventing a jarring swap
      if (!reduce() && det.animate) det.animate([{ opacity: 0, transform: 'translateY(4px)' }, { opacity: 1, transform: 'none' }], { duration: 200, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' });
    }

    /** Position every card around the front one (f may be fractional while dragging). */
    layout(full, f = this.i) {
      const n = this.items.length;
      this.root.classList.toggle('instant', this.instant || !!this.drag);
      this.cards.forEach((el, k) => {
        const o = k - f, a = Math.abs(o);
        const hidden = a > SIZES.visible;
        el.style.transform = cardPose(o);
        el.style.opacity = hidden ? '0' : String(Math.max(0, 1 - a * SIZES.sideFade));
        el.style.zIndex = String(100 - Math.round(a * 10));
        el.style.visibility = a > SIZES.visible + 1 ? 'hidden' : '';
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
        const hit = e.target.closest('.pc-card');
        this.drag = { card: hit ? Number(hit.dataset.k) : -1, x: e.clientX, t: performance.now(), lastX: e.clientX, lastT: performance.now(), v: 0, from: this.i };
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
        // a click (no drag) on a side card: bring that card to the centre
        if (!this.dragMoved && d.card >= 0 && d.card !== this.i) { this.go(d.card); setTimeout(() => { this.dragMoved = false; }, 0); return; }
        if (!this.dragMoved) { this.layout(false); return; }
        const dx = d.lastX - d.x;
        const flick = Math.abs(d.v) > 0.45 ? -Math.sign(d.v) : 0; // px/ms
        const k = Math.round(d.from - dx / 150) + (Math.round(d.from - dx / 150) === d.from ? flick : 0);
        this.go(Math.max(0, Math.min(this.items.length - 1, k)));
        setTimeout(() => { this.dragMoved = false; }, 0);
      };
      this.stage.addEventListener('pointerup', end);
      this.stage.addEventListener('pointercancel', end);
    }

    destroy() { S.subs.delete(this.unsub); M.subs.delete(this.metaSub); this.host.replaceChildren(); }
  };

  // keep the live rings honest as runs start and stop
  Z.hooks.push((o, changed) => { if (changed && S.data) for (const fn of [...S.subs]) { try { if (fn(S.data) === false) S.subs.delete(fn); } catch (e) { console.error(e); } } });
})();
