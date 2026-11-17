// Swarm: the 15 specialists on one floor, their sub-agents (the native crew),
// their conversation, their runs, and the flow of information (who → whom).
'use strict';
(() => {
  const { h } = Z;
  const DISC = [
    ['build', 'BUILD'], ['quality', 'QUALITY'], ['design', 'DESIGN'], ['intelligence', 'INTELLIGENCE'], ['infra', 'INFRA'],
  ];
  const clip = (s, n) => { s = String(s == null ? '' : s); return s.length > n ? s.slice(0, n - 1) + '…' : s; };
  // "Anthropic · claude-opus-4" → "claude-opus-4"; "none — runs commands only" → "cmd"
  const modelShort = (m) => {
    if (!m) return '';
    if (/^none\b/.test(m)) return 'cmd';
    const s = m.split(' · ').pop().split('/').pop().replace(/\s*\(not connected\)/, ' ⊘');
    return clip(s, 16);
  };
  const NO_PAN = 'input, select, textarea, a, [data-no-pan]';
  const activate = (fn) => (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); fn(e); } };

  // Agents + sub-agents + models (GET /api/schedule), shared by every floor and
  // the Details filter; refreshed at most every ~10 s.
  const SCHED = { at: 0, agents: [], p: null };
  function schedAgents(maxAge = 9000) {
    if (Date.now() - SCHED.at < maxAge) return Promise.resolve(SCHED.agents);
    if (!SCHED.p) {
      const now = Math.floor(Date.now() / 1000);
      SCHED.p = Z.api(`/api/schedule?from=${now - 60}&to=${now + 60}`)
        .then((r) => { SCHED.agents = (r && r.agents) || []; SCHED.at = Date.now(); return SCHED.agents; })
        .catch(() => SCHED.agents)
        .finally(() => { SCHED.p = null; });
    }
    return SCHED.p;
  }

  // Row + column highlight for any table whose cells carry data-ri / data-ci.
  function crosshair(table) {
    const rows = new Map(), cols = new Map();
    for (const c of table.querySelectorAll('[data-ri],[data-ci]')) {
      if (c.dataset.ri != null) { if (!rows.has(c.dataset.ri)) rows.set(c.dataset.ri, []); rows.get(c.dataset.ri).push(c); }
      if (c.dataset.ci != null) { if (!cols.has(c.dataset.ci)) cols.set(c.dataset.ci, []); cols.get(c.dataset.ci).push(c); }
    }
    let cur = null;
    const mark = (c, on) => {
      if (!c) return;
      for (const x of rows.get(c.dataset.ri) || []) x.classList.toggle('xh-row', on);
      for (const x of cols.get(c.dataset.ci) || []) x.classList.toggle('xh-col', on);
      c.classList.toggle('xh-cell', on && c.dataset.ri != null && c.dataset.ci != null);
    };
    const over = (e) => { const c = e.target.closest('[data-ri],[data-ci]'); if (c === cur) return; mark(cur, false); cur = c; mark(cur, true); };
    table.addEventListener('mouseover', over);
    table.addEventListener('focusin', over);
    table.addEventListener('mouseleave', () => { mark(cur, false); cur = null; });
    table.classList.add('xh');
  }

  // ───────────────────────────── floor ─────────────────────────────
  // Personas sit on an ellipse grouped by discipline; the hub in the middle
  // is the project being worked on (or you, when nothing runs). The native
  // crew orbits as smaller hexagons: under its parent agent when it has one,
  // otherwise on a ring around the hub. Every new event sends a packet along
  // a curve FROM → TO and labels the edge with WHAT. Drag to pan, pinch or
  // ⌘/ctrl+scroll to zoom, hover a node to see everyone it talked to.
  class Floor {
    constructor(host, opts = {}) {
      this.host = host; this.big = !!opts.big; this.lastSeq = 0; this.packets = []; this.raf = 0;
      this.events = (Z.overview && Z.overview.events) || []; this.hoverId = null; this.sig = ''; this.dead = false;
      this.W = 1000; this.H = this.big ? 600 : 520; this.vb = [0, 0, this.W, this.H];
      this.svg = h('svg:svg', { class: 'floor', viewBox: this.vb.join(' '), role: 'img', 'aria-label': 'Swarm floor: agents, sub-agents, who is working and who talks to whom. Drag to move, pinch or ctrl+scroll to zoom.', 'data-c': 'Swarm/Floor' });
      this.world = h('svg:g', { class: 'pz-world' });
      this.gGroups = h('svg:g'); this.gLinks = h('svg:g', { class: 'sub-links' }); this.gEdges = h('svg:g', { class: 'edges' }); this.gHot = h('svg:g', { class: 'hot-edges' });
      this.gNodes = h('svg:g'); this.gSubs = h('svg:g', { class: 'subs' }); this.gPackets = h('svg:g'); this.gLabel = h('svg:g', { class: 'edge-label' });
      this.world.append(this.gGroups, this.gLinks, this.gEdges, this.gHot, this.gNodes, this.gSubs, this.gPackets);
      this.svg.append(this.world, this.gLabel);
      host.replaceChildren(this.svg);
      host.classList.add('floor-nav');
      this.pos = new Map(); this.nodes = new Map(); this.subs = new Map(); this.info = new Map();
      this.layout();
      this.nav();
      // a plain click on empty floor clears the focus (a drag never clicks)
      this.svg.addEventListener('click', (e) => {
        if (e.target.closest('.persona-node, .sub-node') || !Z.swarmFocus) return;
        Z.swarmFocus = null; this.hot(this.hoverId); this.marks();
        if (Z.view === 'swarm' && Z.views.swarm.paint) Z.views.swarm.paint();
      });
      if (SCHED.agents.length) this.buildSubs(SCHED.agents);
      this.loadSubs();
      this.timer = setInterval(() => this.loadSubs(), 10000);
    }

    // ── navigation ──
    nav() {
      if (!Z.panzoom) return;
      this.pz = Z.panzoom(this.svg, { min: 0.4, max: 6, ignore: NO_PAN, onChange: (s) => this.apply(s) });
      this.ctl = Z.zoomControl(this.pz, this.host);
      if (window.ResizeObserver) { this.ro = new ResizeObserver(() => this.apply(this.pz.state)); this.ro.observe(this.svg); }
    }
    metrics() {
      const r = this.svg.getBoundingClientRect(); const [x0, y0, w, hh] = this.vb;
      const ppu = Math.min(r.width / w, r.height / hh) || 1;
      return { r, ppu, ox: (r.width - w * ppu) / 2, oy: (r.height - hh * ppu) / 2, x0, y0 };
    }
    // panzoom works in screen px (screen = x + k·base); the world <g> works in
    // viewBox units, so convert through the viewBox scale and letterbox offset.
    apply(s) {
      const m = this.metrics(); if (!m.r.width) return;
      const tx = (s.x + (s.k - 1) * (m.ox - m.ppu * m.x0)) / m.ppu, ty = (s.y + (s.k - 1) * (m.oy - m.ppu * m.y0)) / m.ppu;
      this.world.setAttribute('transform', `translate(${tx.toFixed(2)} ${ty.toFixed(2)}) scale(${s.k.toFixed(4)})`);
      if (this.ctl) this.ctl.update(s);
      this.svg.classList.toggle('near', s.k >= 1.8);
    }
    screenOf(id) {
      const p = this.pos.get(id); if (!p || !this.pz) return null;
      const m = this.metrics(), s = this.pz.state;
      return [s.x + s.k * (m.ox + m.ppu * (p[0] - m.x0)), s.y + s.k * (m.oy + m.ppu * (p[1] - m.y0)), m];
    }
    // pan (keeping the zoom) so a clicked node that sits near an edge comes into view
    ensureVisible(id) {
      const sp = this.screenOf(id); if (!sp) return;
      const [x, y, m] = sp, W = m.r.width, H = m.r.height;
      if (x > W * 0.12 && x < W * 0.88 && y > H * 0.12 && y < H * 0.88) return;
      const s0 = Object.assign({}, this.pz.state), tx = s0.x + W / 2 - x, ty = s0.y + H / 2 - y;
      if (Z.reducedMotion()) { this.pz.set(tx, ty, s0.k); return; }
      const t0 = performance.now();
      const step = (t) => {
        if (this.dead) return;
        const u = Math.min(1, (t - t0) / 320), e = 1 - (1 - u) ** 3;
        this.pz.set(s0.x + (tx - s0.x) * e, s0.y + (ty - s0.y) * e, s0.k);
        if (u < 1) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    }
    // grow the viewBox so sub-agents that orbit outside the ellipse stay in the default view
    fit() {
      let x0 = 0, y0 = 0, x1 = this.W, y1 = this.H;
      for (const [id, [x, y]] of this.pos) {
        const sub = this.subs.has(id);
        x0 = Math.min(x0, x - (sub ? 46 : 58)); x1 = Math.max(x1, x + (sub ? 46 : 58));
        y0 = Math.min(y0, y - (sub ? 22 : 40)); y1 = Math.max(y1, y + (sub ? 40 : 82));
      }
      this.vb = [x0, y0, x1 - x0, y1 - y0];
      this.svg.setAttribute('viewBox', this.vb.map((v) => Math.round(v)).join(' '));
      if (this.pz) this.apply(this.pz.state);
    }

    // ── nodes ──
    badge(x, y) {
      const r = h('svg:rect', { x, y: y - 8.5, width: 0, height: 11, rx: 5.5, class: 'mb-bg' });
      const t = h('svg:text', { x, y, 'text-anchor': 'middle', class: 'mb-t' });
      const g = h('svg:g', { class: 'm-badge empty' }, r, t);
      g.set = (model, source) => {
        const s = modelShort(model); t.textContent = s;
        const w = s.length * 5.2 + 10; r.setAttribute('x', x - w / 2); r.setAttribute('width', w);
        g.setAttribute('class', 'm-badge' + (s ? '' : ' empty') + (s === 'cmd' ? ' cmd' : '') + (source === 'assigned' ? ' assigned' : ''));
      };
      return g;
    }
    wire(g, id) {
      g.addEventListener('click', () => this.pick(id));
      g.addEventListener('keydown', activate(() => this.pick(id)));
      g.addEventListener('mouseenter', () => { this.hoverId = id; this.hot(id); });
      g.addEventListener('mouseleave', () => { this.hoverId = null; this.hot(Z.swarmFocus || null); });
      g.addEventListener('focus', () => this.hot(id));
      g.addEventListener('blur', () => this.hot(this.hoverId || Z.swarmFocus || null));
      Z.tip(g, () => this.tipText(id));
    }
    pick(id) {
      Z.swarmFocus = id; S.pair = null; this.hot(id); this.marks(); this.ensureVisible(id);
      if (Z.view !== 'swarm') Z.go('swarm'); else if (Z.views.swarm.paint) Z.views.swarm.paint();
    }
    layout() {
      this.gGroups.replaceChildren(); this.gNodes.replaceChildren(); this.pos.clear(); this.nodes.clear();
      const ps = [...Z.personas.values()]; this.nPersonas = ps.length;
      const cx = this.W / 2, cy = this.H / 2 + 6, rx = this.W / 2 - 92, ry = this.H / 2 - 70;
      const slots = ps.length + DISC.length; // one empty slot between groups
      let i = 0;
      for (const [d, label] of DISC) {
        const members = ps.filter((p) => p.discipline === d);
        const a0 = (i / slots) * Math.PI * 2 - Math.PI / 2;
        for (const p of members) {
          const a = (i / slots) * Math.PI * 2 - Math.PI / 2;
          this.pos.set(p.id, [cx + rx * Math.cos(a), cy + ry * Math.sin(a)]);
          i++;
        }
        const a1 = ((i - 1) / slots) * Math.PI * 2 - Math.PI / 2, am = (a0 + a1) / 2;
        const lx = cx + (rx + 66) * Math.cos(am), ly = cy + (ry + 50) * Math.sin(am);
        this.gGroups.append(h('svg:text', { x: Math.max(40, Math.min(this.W - 40, lx)), y: Math.max(16, Math.min(this.H - 6, ly)), 'text-anchor': 'middle', class: 'disc-label', text: label }));
        i++;
      }
      this.hub = [cx, cy];
      // Hub: project / you
      this.hubG = h('svg:g', { class: 'hub', 'data-c': 'Swarm/Hub' });
      this.hubRing = h('svg:circle', { cx, cy, r: 62, class: 'hub-ring' });
      this.hubTitle = h('svg:text', { x: cx, y: cy - 6, 'text-anchor': 'middle', class: 'hub-title' });
      this.hubSub = h('svg:text', { x: cx, y: cy + 14, 'text-anchor': 'middle', class: 'hub-sub' });
      this.hubSub2 = h('svg:text', { x: cx, y: cy + 30, 'text-anchor': 'middle', class: 'hub-sub' });
      this.hubG.append(this.hubRing, this.hubTitle, this.hubSub, this.hubSub2);
      this.gNodes.append(this.hubG);
      for (const p of ps) {
        const [x, y] = this.pos.get(p.id);
        const ring = h('svg:circle', { cx: x, cy: y, r: 30, class: 'p-ring' });
        const spin = h('svg:circle', { cx: x, cy: y, r: 30, class: 'p-spin' });
        const glyph = Z.glyph('agent', Z.monogram(p.short), Z.hueOf(p.id), 44, { x: x - 22, y: y - 22 });
        const name = h('svg:text', { x, y: y + 44, 'text-anchor': 'middle', class: 'p-name', text: p.short });
        const badge = this.badge(x, y + 57);
        const state = h('svg:text', { x, y: y + 72, 'text-anchor': 'middle', class: 'p-state', text: 'idle' });
        const g = h('svg:g', { class: 'persona-node', 'data-agent': p.id, tabindex: 0, role: 'button', 'aria-label': `${p.name}, ${p.discipline}: hover for who it talks to, click to focus` }, ring, spin, glyph, name, badge, state);
        this.wire(g, p.id);
        this.gNodes.append(g);
        this.nodes.set(p.id, { g, state, ring, badge });
      }
      this.fit();
    }

    // ── sub-agents (native crew) ──
    async loadSubs() {
      const agents = await schedAgents();
      if (!this.dead) this.buildSubs(agents);
    }
    buildSubs(agents) {
      const sig = agents.map((a) => `${a.id}|${a.parent || ''}|${a.model}|${a.model_source}`).join(';') + '#' + this.nPersonas;
      if (sig === this.sig) return;
      this.sig = sig;
      this.info = new Map(agents.map((a) => [a.id, a]));
      for (const [id, n] of this.nodes) { const a = this.info.get(id); n.badge.set(a && a.model, a && a.model_source); }
      for (const id of this.subs.keys()) this.pos.delete(id);
      this.subs.clear(); this.gSubs.replaceChildren(); this.gLinks.replaceChildren();
      const crew = agents.filter((a) => !this.nodes.has(a.id));
      if (crew.length) this.placeCrew(crew);
      this.fit();
      this.hot(this.hoverId || Z.swarmFocus || null);
      this.marks();
    }
    placeCrew(crew) {
      const ids = new Map(crew.map((a) => [a.id, a]));
      const known = (p) => p && (ids.has(p) || this.nodes.has(p));
      // a parent chain that loops (or leaves the floor) makes the agent a root
      const parentOf = (a) => {
        if (!known(a.parent) || a.parent === a.id) return '';
        const seen = new Set([a.id]); let p = a.parent;
        while (p && ids.has(p)) { if (seen.has(p)) return ''; seen.add(p); p = ids.get(p).parent; if (!known(p)) break; }
        return a.parent;
      };
      const kids = new Map();
      for (const a of crew) { const p = parentOf(a); if (!kids.has(p)) kids.set(p, []); kids.get(p).push(a); }
      for (const l of kids.values()) l.sort((a, b) => String(a.name).localeCompare(String(b.name)));
      const placed = new Set();
      const fan = (list, x, y, ang0, R, size, depth) => {
        const n = list.length, step = Math.min(1.1, 62 / R), spread = Math.min(Math.PI * 1.5, step * (n - 1));
        list.forEach((a, i) => {
          if (placed.has(a.id)) return;
          const ang = n === 1 ? ang0 : ang0 - spread / 2 + (spread * i) / (n - 1);
          const cx = x + R * Math.cos(ang), cy = y + R * Math.sin(ang);
          this.subNode(a, cx, cy, size, x, y, false); placed.add(a.id);
          const ch = kids.get(a.id);
          if (ch && depth < 6) fan(ch, cx, cy, ang, Math.max(34, R * 0.8), Math.max(16, size - 4), depth + 1);
        });
      };
      const [hx, hy] = this.hub;
      const roots = kids.get('') || [];
      if (roots.length) {
        this.gLinks.append(h('svg:ellipse', { cx: hx, cy: hy, rx: 122, ry: 96, class: 'crew-orbit' }),
          h('svg:text', { x: hx, y: hy - 70, 'text-anchor': 'middle', class: 'crew-label', text: `NATIVE CREW · ${crew.length}` }));
        roots.forEach((a, i) => {
          const ang = ((i + 0.5) * 2 * Math.PI) / roots.length + Math.PI / 2;
          const x = hx + 122 * Math.cos(ang), y = hy + 96 * Math.sin(ang);
          this.subNode(a, x, y, 26, hx + 62 * Math.cos(ang), hy + 62 * Math.sin(ang), true); placed.add(a.id);
          const ch = kids.get(a.id);
          if (ch) fan(ch, x, y, ang, 50, 22, 1);
        });
      }
      for (const [pid] of this.nodes) {
        const ch = kids.get(pid); if (!ch) continue;
        const [px, py] = this.pos.get(pid), ang = Math.atan2(py - hy, px - hx);
        fan(ch, px, py, ang, Math.sin(ang) > 0.35 ? 98 : 70, 24, 1); // below a persona, clear its labels
      }
    }
    subNode(a, x, y, size, px, py, root) {
      this.pos.set(a.id, [x, y]);
      this.gLinks.append(h('svg:line', { x1: px, y1: py, x2: x, y2: y, class: 'sub-link' + (root ? ' root' : '') }));
      const ring = h('svg:circle', { cx: x, cy: y, r: size / 2 + 5, class: 's-ring' });
      const glyph = Z.glyph('agent', Z.monogram(a.short || a.name), Z.hueOf(a.id), size, { x: x - size / 2, y: y - size / 2 });
      const name = h('svg:text', { x, y: y + size / 2 + 11, 'text-anchor': 'middle', class: 's-name', text: clip(a.short || a.name, 16) });
      const badge = this.badge(x, y + size / 2 + 22); badge.set(a.model, a.model_source);
      const g = h('svg:g', { class: 'sub-node', 'data-agent': a.id, tabindex: 0, role: 'button', 'aria-label': `${a.name}, sub-agent of ${a.parent ? Z.nameOf(a.parent) : 'the native crew'}` }, ring, glyph, name, badge);
      this.wire(g, a.id);
      this.gSubs.append(g);
      this.subs.set(a.id, { g, ring });
    }

    // ── who talked to whom ──
    peersOf(id) {
      const m = new Map();
      for (const e of this.events) { // newest first
        let other, dir;
        if (e.from === id && e.to !== id) { other = e.to; dir = 'out'; } else if (e.to === id && e.from !== id) { other = e.from; dir = 'in'; } else continue;
        if (!m.has(other)) m.set(other, { out: 0, in: 0, last: e });
        m.get(other)[dir]++;
      }
      return m;
    }
    tipText(id) {
      const a = Z.personas.get(id), s = this.info.get(id);
      const peers = [...this.peersOf(id)].sort((x, y) => (y[1].out + y[1].in) - (x[1].out + x[1].in));
      const list = (k) => peers.filter(([, p]) => p[k]).slice(0, 4).map(([o, p]) => `${Z.nameOf(o)} ×${p[k]}`).join(', ') || 'nobody recently';
      const head = a ? `${a.name} — ${a.focus}` : s ? `${s.name} — sub-agent of ${s.parent ? Z.nameOf(s.parent) : 'the native crew'}` : Z.nameOf(id);
      const last = this.events.find((e) => e.from === id || e.to === id);
      return [head,
        s ? `model: ${s.model}${s.model_source === 'default' ? ' (default)' : ''}` : '',
        a ? `sent ${a.sent}, received ${a.received}${a.errors ? ', problems ' + a.errors : ''}` : '',
        `talked to: ${list('out')}`, `heard from: ${list('in')}`,
        last ? `last: ${clip(last.what, 70)} (${Z.ago(last.timestamp)})` : '', 'click to focus'].filter(Boolean).join(' · ');
    }
    // highlight every edge of `id` (hover or focus), dim everyone it did not talk to
    hot(id) {
      this.gHot.replaceChildren();
      const all = [...this.nodes, ...this.subs];
      this.svg.classList.toggle('hl', !!id);
      if (!id) { for (const [, n] of all) n.g.classList.remove('dim', 'peer', 'me'); if (this.hubG) this.hubG.classList.remove('peer'); return; }
      const peers = this.peersOf(id);
      for (const [nid, n] of all) { n.g.classList.toggle('me', nid === id); n.g.classList.toggle('peer', peers.has(nid)); n.g.classList.toggle('dim', nid !== id && !peers.has(nid)); }
      if (this.hubG) this.hubG.classList.toggle('peer', [...peers.keys()].some((p) => !this.pos.has(p)));
      // people, the system and "everyone" all sit at the hub: draw them as one edge
      const drawn = new Map();
      for (const [other, p] of peers) {
        const k = this.pos.has(other) ? other : '\u0000hub';
        const d = drawn.get(k) || { other, out: 0, in: 0 }; d.out += p.out; d.in += p.in; drawn.set(k, d);
      }
      for (const { other, out, in: inn } of drawn.values()) {
        const p = { out, in: inn };
        const c = this.curve(id, other); if (!c) continue;
        this.gHot.append(h('svg:path', { d: c.d, class: 'edge hot' + (p.out ? ' out' : ' in'), style: `stroke-width:${Math.min(6, 1.4 + (p.out + p.in) * 0.6).toFixed(1)}px` }));
        const [mx, my] = c.p(0.5);
        this.gHot.append(h('svg:text', { x: mx, y: my - 5, 'text-anchor': 'middle', class: 'hot-n', text: [p.out ? `→${p.out}` : '', p.in ? `←${p.in}` : ''].filter(Boolean).join(' ') }));
      }
    }
    marks() { for (const [id, n] of [...this.nodes, ...this.subs]) n.g.classList.toggle('focus', Z.swarmFocus === id); }

    at(id) { return this.pos.get(id) || this.hub; }
    curve(a, b) {
      const [x1, y1] = this.at(a), [x2, y2] = this.at(b);
      if (x1 === x2 && y1 === y2) return null;
      const mx = (x1 + x2) / 2, my = (y1 + y2) / 2;
      const qx = mx + (this.hub[0] - mx) * 0.35, qy = my + (this.hub[1] - my) * 0.35;
      return { d: `M${x1} ${y1} Q${qx} ${qy} ${x2} ${y2}`, p: (t) => [(1 - t) ** 2 * x1 + 2 * (1 - t) * t * qx + t * t * x2, (1 - t) ** 2 * y1 + 2 * (1 - t) * t * qy + t * t * y2] };
    }
    update(o) {
      if (!o || this.dead) return;
      if (Z.personas.size !== this.nPersonas) { this.layout(); this.sig = ''; this.buildSubs(SCHED.agents); }
      this.events = o.events || [];
      const run = o.runs.find((r) => r.status === 'running') || o.runs[0];
      const live = run && run.status === 'running';
      const cur = live && run.current != null ? run.steps[run.current] : null;
      this.hubRing.setAttribute('class', 'hub-ring' + (live ? ' live' : ''));
      if (run) {
        this.hubTitle.textContent = run.project_name;
        this.hubSub.textContent = live ? `run #${run.id} · step ${run.current + 1}/${run.steps.length}` : `run #${run.id} · ${run.status}`;
        this.hubSub2.textContent = cur ? `${cur.persona_name}: ${cur.title}` : (live ? '' : Z.ago(run.finished || run.started));
      } else { this.hubTitle.textContent = Z.nameOf(o.user); this.hubSub.textContent = 'no pipeline yet'; this.hubSub2.textContent = 'Swarm › Pipelines › Verify'; }
      const statusOf = new Map(o.agents.map((a) => [a.id, a.status]));
      const now = Date.now();
      for (const [id, n] of this.nodes) {
        const a = Z.personas.get(id); const st = statusOf.get(id) || 'idle';
        const working = st.startsWith('working');
        const last = a && a.last;
        const recentBad = last && ['error', 'denied'].includes(last.status) && last.from === id && now - Date.parse(last.timestamp) < 15 * 60e3;
        n.g.setAttribute('class', 'persona-node' + (working ? ' working' : '') + (recentBad ? ' failed' : '') + (Z.swarmFocus === id ? ' focus' : ''));
        let txt = 'idle';
        if (working) { const step = run && run.steps.find((s) => s.persona === id && s.status === 'running'); txt = step ? `${step.title} · ${Z.secs(now - step.started * 1000)}` : st.replace('working: ', ''); }
        else if (recentBad) txt = (last.status === 'denied' ? '⊘ ' : '✕ ') + last.what.slice(0, 24);
        else if (last && last.from === id && now - Date.parse(last.timestamp) < 30 * 60e3) txt = '✓ ' + Z.ago(last.timestamp);
        n.state.textContent = txt;
      }
      for (const [id, n] of this.subs) n.g.classList.toggle('working', (statusOf.get(id) || '').startsWith('working'));
      this.marks();
      // Edges: the last 8 events between distinct places.
      this.gEdges.replaceChildren();
      const evs = o.events.slice(0, 8).filter((e) => e.from !== e.to && e.to !== '*').reverse();
      evs.forEach((e, i) => {
        const c = this.curve(e.from, e.to); if (!c) return;
        this.gEdges.append(h('svg:path', { d: c.d, class: 'edge st-stroke-' + e.status, 'stroke-opacity': 0.15 + 0.85 * ((i + 1) / evs.length) }));
      });
      // The newest hand-off is drawn bold and captioned at the top of the
      // floor (never over the hub, which says what is being worked on).
      // prefer a specialist-to-specialist hand-off; assignments are in the NOW banner
      const lastEv = o.events.find((e) => e.from !== e.to && e.to !== '*' && e.status !== 'start') || o.events.find((e) => e.from !== e.to && e.to !== '*');
      this.gLabel.replaceChildren();
      if (lastEv) {
        const c = this.curve(lastEv.from, lastEv.to);
        if (c) this.gEdges.append(h('svg:path', { d: c.d, class: 'edge newest st-stroke-' + lastEv.status }));
        const text = `LAST: ${Z.nameOf(lastEv.from)} → ${Z.nameOf(lastEv.to)} · ${lastEv.what}`;
        this.gLabel.append(h('svg:text', { x: this.vb[0] + 12, y: this.vb[1] + 18, class: 'edge-label-text', text: text.length > 120 ? text.slice(0, 119) + '…' : text }));
      }
      // Packets for events we have not animated yet.
      const fresh = o.events.filter((e) => e.seq > this.lastSeq).reverse();
      if (this.lastSeq) for (const e of fresh.slice(-6)) this.spawn(e);
      this.lastSeq = Math.max(this.lastSeq, o.last_seq);
      this.hot(this.hoverId || Z.swarmFocus || null);
    }
    spawn(e) {
      if (Z.reducedMotion() || e.to === '*') return;
      const c = this.curve(e.from, e.to); if (!c) return;
      const dot = h('svg:circle', { r: 6, class: 'packet st-fill-' + e.status });
      this.gPackets.append(dot);
      this.packets.push({ dot, c, t0: performance.now() + this.packets.length * 120 });
      if (!this.raf) this.raf = requestAnimationFrame((t) => this.tick(t));
    }
    tick(t) {
      this.packets = this.packets.filter((p) => {
        const k = (t - p.t0) / 900;
        if (k < 0) return true;
        if (k >= 1) { p.dot.remove(); return false; }
        const e = 1 - (1 - k) ** 3; // ease-out
        const [x, y] = p.c.p(e);
        p.dot.setAttribute('transform', `translate(${x} ${y})`);
        return true;
      });
      this.raf = this.packets.length ? requestAnimationFrame((tt) => this.tick(tt)) : 0;
    }
    destroy() {
      this.dead = true; cancelAnimationFrame(this.raf); this.packets = []; clearInterval(this.timer);
      if (this.ro) this.ro.disconnect();
      if (this.pz) this.pz.destroy();
      if (this.ctl) this.ctl.remove();
    }
  }
  Z.Floor = Floor;

  // ───────────────────────────── swarm view ─────────────────────────────
  const S = { tab: localStorage.getItem('zorganic.swarm.tab') || 'summary', run: null, events: [], after: 0, floor: null, project: localStorage.getItem('zorganic.project') || '', pair: null };
  const FLOW = { pz: null, view: null };
  function setTab(k) { S.tab = k; localStorage.setItem('zorganic.swarm.tab', k); Z.track('reach', 'swarm/' + k); paint(); }

  function projects() { return (Z.graph ? Z.graph.entities : []).filter((e) => e.kind === 'project'); }
  Z.defaultProject = () => {
    const ps = projects();
    return (ps.find((p) => p.id === S.project) || ps.find((p) => p.name === 'Mytherrania') || ps.find((p) => p.props.toolchain === 'deno') || ps[0] || {}).id || '';
  };
  Z.verify = async (project) => {
    try {
      const r = await Z.api('/api/runs', { project });
      Z.status(`run #${r.id} started`, 'live'); S.run = r.id; S.tab = 'pipelines';
      localStorage.setItem('zorganic.swarm.tab', 'pipelines');
      await Z.poll();
      if (Z.view !== 'swarm') Z.go('swarm'); else Z.views.swarm.paint();
    } catch (e) { Z.status(e.message, 'warn'); }
  };

  function summary(host) {
    const o = Z.overview; const statusOf = new Map(o.agents.map((a) => [a.id, a.status]));
    const all = [...Z.personas.values()];
    const active = all.filter((p) => p.last || (statusOf.get(p.id) || '').startsWith('working')).sort((a, b) => Date.parse((b.last || {}).timestamp || 0) - Date.parse((a.last || {}).timestamp || 0));
    const quiet = all.filter((p) => !active.includes(p));
    host.replaceChildren(h('div', { class: 'persona-grid', 'data-c': 'Swarm/Summary' }, ...active.map((p) => {
      const st = statusOf.get(p.id) || 'idle', last = p.last;
      return h('article', { class: 'pcard card' + (st.startsWith('working') ? ' working' : '') + (Z.swarmFocus === p.id ? ' focus' : ''), 'data-agent': p.id, onclick: () => { Z.swarmFocus = p.id; S.pair = null; S.tab = 'details'; paint(); } },
        h('div', { class: 'row gap' }, Z.glyph('agent', Z.monogram(p.short), Z.hueOf(p.id), 30), h('div', { class: 'grow' }, h('div', { class: 'pc-name', text: p.short }), h('div', { class: 'pc-disc', text: `${p.name} · ${p.discipline} · ${p.focus}` }))),
        h('div', { class: 'pc-state' }, h('span', { class: 'wl', text: 'NOW' }), h('span', { text: st })),
        last ? h('div', { class: 'pc-last' }, h('span', { class: 'wl', text: 'LAST' }), Z.statusChip(last.status), h('span', { text: ` ${last.what.slice(0, 80)}` }), h('div', { class: 'muted small', text: `${last.from === p.id ? 'to ' + Z.nameOf(last.to) : 'from ' + Z.nameOf(last.from)} · ${Z.place(last.where)} · ${Z.clock(last.timestamp)} (${Z.ago(last.timestamp)})` }), last.why ? h('div', { class: 'small why', text: 'why: ' + last.why }) : null)
          : h('div', { class: 'pc-last muted', text: 'no messages yet' }),
        h('div', { class: 'pc-count mono', text: `sent ${p.sent} · received ${p.received}${p.errors ? ' · problems ' + p.errors : ''}` }));
    })), quiet.length ? h('div', { class: 'quiet', 'data-c': 'Swarm/Quiet' }, h('span', { class: 'wl', text: `NO ACTIVITY YET (${quiet.length})` }),
      ...quiet.map((p) => h('button', { class: 'chip', title: `${p.name} — ${p.focus}`, onclick: () => { Z.swarmFocus = p.id; S.pair = null; S.tab = 'details'; paint(); } }, Z.glyph('agent', Z.monogram(p.short), Z.hueOf(p.id), 16), ' ' + p.short))) : null);
  }

  async function details(host) {
    const m = await Z.api(`/api/mesh?after=0`);
    const crew = SCHED.agents.filter((a) => !Z.personas.has(a.id));
    const sel = h('select', { 'aria-label': 'Filter by agent', onchange: (e) => { Z.swarmFocus = e.target.value || null; S.pair = null; details(host); } },
      h('option', { value: '', text: 'all agents' }), ...[...Z.personas.values()].map((p) => h('option', { value: p.id, text: p.name, selected: !S.pair && Z.swarmFocus === p.id })),
      crew.length ? h('optgroup', { label: 'native crew (sub-agents)' }, ...crew.map((a) => h('option', { value: a.id, text: `${a.name}${a.parent ? ' ← ' + Z.nameOf(a.parent) : ''}`, selected: !S.pair && Z.swarmFocus === a.id }))) : null);
    const f = Z.swarmFocus, P = S.pair;
    const evs = m.events.filter((e) => P ? e.from === P.from && e.to === P.to : (!f || e.from === f || e.to === f || e.to === '*')).reverse();
    host.replaceChildren(h('div', { class: 'details', 'data-c': 'Swarm/Details' },
      h('div', { class: 'row gap wrap' }, h('span', { class: 'wl', text: 'FILTER' }), sel,
        P ? h('span', { class: 'pair-filter card', 'data-c': 'Swarm/PairFilter' }, h('span', { class: 'wl', text: 'PAIR' }), Z.actor(P.from, { size: 16 }), h('span', { class: 'arrow', text: '→' }), Z.actor(P.to, { size: 16 }),
          h('button', { class: 'chip', text: '✕ clear pair', title: 'show every event again', onclick: () => { S.pair = null; details(host); } }),
          h('button', { class: 'chip', text: '← back to Flow', onclick: () => setTab('flow') })) : null,
        h('span', { class: 'muted', text: `${evs.length} events · newest first` })),
      h('div', { class: 'scroll' }, h('table', { class: 'grid wtable' },
        h('tr', {}, ...['WHEN', 'WHO', 'TO', 'WHAT', 'WHERE', 'HOW', 'WHY', 'STATUS'].map((t) => h('th', { text: t }))),
        h('colgroup', {}, ...[78, 120, 120, null, 170, 160, 190, 96].map((w) => h('col', w ? { style: `width:${w}px` } : {}))),
        ...evs.slice(0, 250).map((e) => {
          const tr = h('tr', { class: 'st-row-' + e.status },
            h('td', { class: 'mono', text: Z.clock(e.timestamp) }), h('td', {}, Z.actor(e.from, { size: 16 })), h('td', {}, Z.actor(e.to, { size: 16 })),
            h('td', { text: e.what }), h('td', { class: 'mono small', title: e.where, text: Z.place(e.where) }), h('td', { class: 'small', text: e.how }), h('td', { class: 'small why', text: e.why }), h('td', {}, Z.statusChip(e.status)));
          tr.addEventListener('click', () => { const n = tr.nextElementSibling; if (n && n.classList.contains('payload')) n.remove(); else tr.after(h('tr', { class: 'payload' }, h('td', { colspan: 8 }, h('pre', { class: 'mono small', text: JSON.stringify(e, null, 2) })))); });
          return tr;
        })))));
  }

  // ───────────────────────────── flow (who → whom) ─────────────────────────────
  const MIX = ['error', 'denied', 'warn', 'start', 'running', 'ok', 'info'];
  const mixIdx = (s) => { const i = MIX.indexOf(s); return i < 0 ? MIX.length : i; };
  const mixTitle = (st) => Object.entries(st).sort(([a], [b]) => mixIdx(a) - mixIdx(b)).map(([s, n]) => `${n} ${s}`).join(', ');
  const mixBar = (st, total) => h('span', { class: 'mix', title: mixTitle(st) },
    ...Object.entries(st).sort(([a], [b]) => mixIdx(a) - mixIdx(b)).map(([s, n]) => h('i', { class: 'mx mx-' + s, style: `width:${((n / total) * 100).toFixed(1)}%` })));
  const rank = (id) => {
    const k = Z.kindOf(id); if (k === 'user') return 0; if (k === 'system') return 1;
    const p = Z.personas.get(id); if (p) return 2 + Math.max(0, DISC.findIndex(([d]) => d === p.discipline)) * 0.1;
    return k === 'agent' ? 3 : k === 'everyone' ? 9 : 5;
  };
  const sortActors = (ids) => [...ids].sort((a, b) => rank(a) - rank(b) || Z.nameOf(a).localeCompare(Z.nameOf(b)));
  const role = (id) => { const k = Z.kindOf(id); return k === 'user' ? 'owner' : k === 'system' ? 'system' : k === 'everyone' ? 'all' : k === 'agent' ? 'agent' : 'other'; };
  function filterPair(from, to) { S.pair = { from, to }; setTab('details'); }
  function focusActor(id) { Z.swarmFocus = id; S.pair = null; setTab('details'); }
  const pairBtn = (p) => h('button', { class: 'chip fpair', title: `${p.n} message(s) · ${mixTitle(p.st)} — click for Details`, onclick: () => filterPair(p.from, p.to) }, `${Z.nameOf(p.from)} → ${Z.nameOf(p.to)} ×${p.n}`);

  async function flow(host) {
    const m = await Z.api('/api/mesh?after=0');
    const evs = (m && m.events) || [];
    if (FLOW.pz) { FLOW.pz.destroy(); FLOW.pz = null; }
    if (!evs.length) { host.replaceChildren(Z.empty('No messages yet. Run a pipeline (✓ Verify) or send a prompt, then come back: this tab maps who sends what to whom.')); return; }
    const pairs = new Map(), sent = new Map(), recv = new Map();
    const inc = (mp, k) => mp.set(k, (mp.get(k) || 0) + 1);
    for (const e of evs) {
      const key = e.from + '\u0001' + e.to, st = e.status || 'info';
      let p = pairs.get(key); if (!p) pairs.set(key, p = { from: e.from, to: e.to, n: 0, st: {}, last: null });
      p.n++; p.st[st] = (p.st[st] || 0) + 1;
      if (!p.last || (e.seq || 0) >= (p.last.seq || 0)) p.last = e;
      if (e.from !== e.to) { inc(sent, e.from); inc(recv, e.to); }
    }
    const moved = evs.filter((e) => e.from !== e.to).length || 1;
    const ps = [...pairs.values()];

    // 1 · stages: you → agents → you, plus the system's own traffic
    const G = { in: [], mid: [], out: [], system: [], other: [] };
    for (const p of ps) {
      if (p.from === p.to) continue;
      const a = role(p.from), b = role(p.to);
      const k = a === 'system' || b === 'system' || b === 'all' ? 'system' : a === 'owner' && b === 'agent' ? 'in' : a === 'agent' && b === 'agent' ? 'mid' : a === 'agent' && b === 'owner' ? 'out' : 'other';
      G[k].push(p);
    }
    const stage = (k, label, q) => {
      const list = G[k].sort((x, y) => y.n - x.n), n = list.reduce((s, p) => s + p.n, 0);
      if (k === 'other' && !n) return null;
      return h('div', { class: 'fsum card' + (n ? '' : ' none'), 'data-c': 'Swarm/Flow/Stage' }, h('div', { class: 'wl', text: label }),
        h('div', { class: 'fsum-n mono', text: Z.num(n) }), h('div', { class: 'muted small', text: q }),
        h('div', { class: 'fsum-top' }, ...list.slice(0, 3).map(pairBtn)));
    };
    const stages = h('div', { class: 'fsums' },
      stage('in', 'YOU → AGENTS', 'what people ask, and of whom'), h('span', { class: 'farrow', 'aria-hidden': 'true', text: '→' }),
      stage('mid', 'AGENT → AGENT', 'hand-offs inside the swarm'), h('span', { class: 'farrow', 'aria-hidden': 'true', text: '→' }),
      stage('out', 'AGENTS → YOU', 'what comes back to people'),
      stage('system', 'SYSTEM & BROADCAST', 'Zorganic itself, and messages to everyone'),
      stage('other', 'OTHER', 'any other pairing'));

    // 2 · sources → relays → sinks
    const ids = new Set([...sent.keys(), ...recv.keys()]);
    const roleRow = (id, txt, frac) => h('button', { class: 'frole card', title: `filter Details to ${Z.fullNameOf(id)}`, onclick: () => focusActor(id) },
      Z.actor(id, { size: 16 }), h('span', { class: 'grow' }), h('span', { class: 'mono small', text: txt }), h('span', { class: 'fbar', 'aria-hidden': 'true' }, h('i', { style: `width:${Math.min(100, frac * 100).toFixed(1)}%` })));
    const col = (label, q, items) => h('div', { class: 'fcol' }, h('div', { class: 'wl', text: label }), h('div', { class: 'muted small', text: q }), ...(items.length ? items : [h('div', { class: 'muted small', text: '—' })]));
    const srcs = [...sent].sort((a, b) => b[1] - a[1]).slice(0, 8);
    const relays = [...ids].filter((id) => sent.get(id) && recv.get(id) && role(id) === 'agent').sort((a, b) => Math.min(sent.get(b), recv.get(b)) - Math.min(sent.get(a), recv.get(a))).slice(0, 8);
    const sinks = [...recv].sort((a, b) => b[1] - a[1]).slice(0, 8);
    const roles = h('div', { class: 'fcols', 'data-c': 'Swarm/Flow/Roles' },
      col('FROM', 'where information comes from', srcs.map(([id, n]) => roleRow(id, `sent ${n}`, n / moved))), h('span', { class: 'farrow', 'aria-hidden': 'true', text: '→' }),
      col('VIA', 'who receives and passes it on', relays.map((id) => roleRow(id, `in ${recv.get(id)} · out ${sent.get(id)}`, Math.min(sent.get(id), recv.get(id)) / moved))), h('span', { class: 'farrow', 'aria-hidden': 'true', text: '→' }),
      col('TO', 'where it ends up', sinks.map(([id, n]) => roleRow(id, `received ${n}`, n / moved))));

    // 3 · matrix: rows = FROM, columns = TO, cell = count + status mix
    const rows = sortActors(new Set(evs.map((e) => e.from))), cols = sortActors(new Set(evs.map((e) => e.to)));
    const max = Math.max(1, ...ps.map((p) => p.n));
    const hueOf = (id) => (Z.kindOf(id) === 'system' ? 188 : Z.hueOf(id));
    const rowSum = (r) => cols.reduce((s, c) => s + ((pairs.get(r + '\u0001' + c) || {}).n || 0), 0);
    const colSum = (c) => rows.reduce((s, r) => s + ((pairs.get(r + '\u0001' + c) || {}).n || 0), 0);
    const table = h('table', { class: 'fmatrix', 'data-c': 'Swarm/Flow/Matrix' },
      h('tr', {}, h('th', { class: 'corner', text: 'FROM ↓ · TO →' }),
        ...cols.map((c, j) => h('th', { class: 'vert', 'data-ci': j, title: `${Z.fullNameOf(c)} (${c})` }, Z.glyph(Z.kindOf(c), '', hueOf(c), 10), h('span', { text: clip(Z.nameOf(c), 16) }))),
        h('th', { class: 'tot', text: 'SENT' })),
      ...rows.map((r, i) => h('tr', {}, h('th', { class: 'rowh', 'data-ri': i }, Z.actor(r, { size: 16 })),
        ...cols.map((c, j) => {
          const p = pairs.get(r + '\u0001' + c);
          if (!p) return h('td', { class: 'fcell none', 'data-ri': i, 'data-ci': j });
          return h('td', { class: 'fcell has' + (r === c ? ' self' : ''), 'data-ri': i, 'data-ci': j, tabindex: 0, role: 'button', style: `--i:${(p.n / max).toFixed(3)}`,
            title: `${Z.nameOf(r)} → ${Z.nameOf(c)}: ${p.n} message(s) · ${mixTitle(p.st)} · last: ${clip(p.last.what, 90)} — click to see them in Details`,
            onclick: () => filterPair(r, c), onkeydown: activate(() => filterPair(r, c)) },
          h('span', { class: 'fc-n mono', text: p.n }), mixBar(p.st, p.n));
        }),
        h('td', { class: 'tot mono', text: Z.num(rowSum(r)) }))),
      h('tr', { class: 'foot' }, h('th', { class: 'rowh tot', text: 'RECEIVED' }), ...cols.map((c, j) => h('td', { class: 'tot mono', 'data-ci': j, text: Z.num(colSum(c)) })), h('td', { class: 'tot mono', text: Z.num(evs.length) })));
    crosshair(table);
    const world = h('div', { class: 'flow-world' }, table);
    const vp = h('div', { class: 'flow-vp well', 'data-c': 'Swarm/Flow/Viewport' }, world);

    // 4 · top channels
    const top = ps.filter((p) => p.from !== p.to).sort((a, b) => b.n - a.n || (b.last.seq || 0) - (a.last.seq || 0)).slice(0, 12);
    const chans = h('div', { class: 'fchans', 'data-c': 'Swarm/Flow/Channels' }, ...top.map((p, i) => h('div', { class: 'fchan card', tabindex: 0, role: 'button', title: 'show these messages in Details', onclick: () => filterPair(p.from, p.to), onkeydown: activate(() => filterPair(p.from, p.to)) },
      h('div', { class: 'row gap' }, h('span', { class: 'mono muted small', text: '#' + (i + 1) }), Z.actor(p.from, { size: 16 }), h('span', { class: 'arrow', text: '→' }), Z.actor(p.to, { size: 16 }), h('span', { class: 'grow' }), h('strong', { class: 'mono', text: '×' + p.n }), Z.statusChip(p.last.status)),
      mixBar(p.st, p.n),
      h('div', { class: 'w-row' }, h('span', { class: 'wl', text: 'LAST WHAT' }), h('span', { class: 'wv', text: clip(p.last.what, 140) })),
      p.last.why ? h('div', { class: 'w-row why' }, h('span', { class: 'wl', text: 'WHY' }), h('span', { class: 'wv', text: clip(p.last.why, 160) })) : null,
      h('div', { class: 'muted small', text: `${Z.clock(p.last.timestamp)} · ${Z.ago(p.last.timestamp)} · ${Z.place(p.last.where)}` }))));

    host.replaceChildren(h('div', { class: 'flow', 'data-c': 'Swarm/Flow' },
      h('div', { class: 'row gap wrap' }, h('span', { class: 'wl', text: 'FLOW' }),
        h('span', { text: `${Z.num(evs.length)} messages · ${pairs.size} channels · ${ids.size} actors` }),
        h('span', { class: 'muted small', text: 'where information comes from, who passes it on, where it ends up · click any cell or channel to read those messages' }),
        h('span', { class: 'grow' }), h('button', { class: 'chip', text: '↻ Refresh', title: 'reload the message log', onclick: () => flow(host) })),
      stages, roles,
      h('div', { class: 'flow-main' },
        h('section', { class: 'fsec' }, h('div', { class: 'row gap' }, h('span', { class: 'wl', text: 'WHO → WHOM' }), h('span', { class: 'muted small', text: 'rows send, columns receive · shade = how many · bar = status mix' })), vp),
        h('section', { class: 'fsec' }, h('div', { class: 'row gap' }, h('span', { class: 'wl', text: 'TOP CHANNELS' }), h('span', { class: 'muted small', text: 'busiest from → to, with the last WHAT and WHY' })), chans))));

    // pan/zoom only when the matrix does not fit
    requestAnimationFrame(() => {
      if (!Z.panzoom || !vp.isConnected || (world.scrollWidth <= vp.clientWidth + 4 && rows.length <= 14)) return;
      vp.classList.add('big');
      let ctl = null;
      const pz = FLOW.pz = Z.panzoom(vp, { min: 0.25, max: 3, ignore: NO_PAN, onChange: (s) => { FLOW.view = s; world.style.transform = `translate(${s.x}px, ${s.y}px) scale(${s.k})`; if (ctl) ctl.update(s); } });
      ctl = Z.zoomControl(pz, vp);
      ctl.append(h('button', { class: 'zc', 'aria-label': 'fit the matrix in view', title: 'fit the whole matrix', text: '⤢', onclick: () => {
        const k = Math.min(1, (vp.clientWidth - 8) / world.scrollWidth, (vp.clientHeight - 8) / world.scrollHeight); pz.set(4, 4, k);
      } }));
      if (FLOW.view) pz.set(FLOW.view.x, FLOW.view.y, FLOW.view.k);
    });
  }

  async function pipelines(host) {
    const runs = Z.overview.runs;
    if (!S.run && runs[0]) S.run = runs[0].id;
    const list = h('div', { class: 'run-list', 'data-c': 'Swarm/Runs' }, ...(runs.length ? runs.map((r) => h('button', { class: 'run-item card' + (r.id === S.run ? ' sel' : ''), onclick: () => { S.run = r.id; paint(); } },
      h('div', { class: 'row gap' }, h('strong', { text: `#${r.id} ${r.project_name}` }), h('span', { class: 'grow' }), Z.statusChip(r.status)),
      h('div', { class: 'muted small', text: `by ${Z.nameOf(r.requester)} · ${Z.ago(r.started)} · ${Z.tallyText(Z.tally(r))}` })))
      : [Z.empty('No runs yet. Pick a project above and press Verify.')]));
    const lane = h('div', { class: 'lane-wrap', 'data-c': 'Swarm/RunLane' });
    host.replaceChildren(h('div', { class: 'pipes' }, list, lane));
    if (!S.run) return;
    const r = await Z.api('/api/run?id=' + S.run);
    const steps = r.steps.map((s, i) => {
      const when = s.started ? new Date(s.started * 1000).toLocaleTimeString('en-GB') : '';
      const dur = s.ms ? Z.secs(s.ms) : s.status === 'running' ? Z.secs(Date.now() - s.started * 1000) : '';
      const card = h('div', { class: 'step card st-border-' + s.status + (s.status === 'running' ? ' running' : '') + (S.step === s.n ? ' sel' : ''), 'data-c': 'Swarm/Step', 'data-step': s.n, title: 'click for this step’s output' },
        h('span', { class: 'step-n mono', text: s.n }),
        Z.actor(s.persona, { size: 22 }),
        h('div', { class: 'step-main' },
          h('div', { class: 'row gap' }, h('span', { class: 'step-title', text: s.title }), h('span', { class: 'mono small muted', text: s.how })),
          s.status === 'pending' ? null : h('div', { class: 'step-result', text: s.denied || s.headline || (s.status === 'running' ? 'latest output: ' + (s.tail[s.tail.length - 1] || 'working…') : '—') }),
          h('div', { class: 'small why', text: 'why: ' + s.why })),
        h('div', { class: 'step-side' }, Z.statusChip(s.status), h('div', { class: 'mono small muted', text: [when, dur].filter(Boolean).join(' · ') })));
      card.addEventListener('click', () => { S.step = s.n; showLog(r, s.n); for (const c of Z.$$('.step')) c.classList.toggle('sel', c === card); });
      const next = r.steps[i + 1];
      return [card, next ? h('div', { class: 'handoff' }, h('span', { text: '↓' }), h('span', { class: 'small muted', text: ` hands off to ${Z.nameOf(next.persona)}` })) : null];
    });
    lane.replaceChildren(
      h('div', { class: 'run-head' }, h('div', { class: 'wl', text: 'PIPELINE' }), h('strong', { text: ` #${r.id} · ${r.project_name}` }), Z.statusChip(r.status), h('strong', { text: Z.tallyText(Z.tally(r)) }), h('span', { class: 'muted small', text: ' · click a step for its output' }),
        h('span', { class: 'muted', text: ` · requested by ${Z.nameOf(r.requester)} · ${new Date(r.started * 1000).toLocaleTimeString('en-GB')}${r.finished ? '–' + new Date(r.finished * 1000).toLocaleTimeString('en-GB') : ''} · ${Z.place(r.path)}` }),
        h('span', { class: 'grow' }), r.status === 'running' ? h('button', { class: 'btn', text: '■ Cancel', onclick: async () => { await Z.api('/api/runs/cancel', { id: r.id }); Z.poll(); } }) : null),
      h('div', { class: 'lane' }, steps),
      h('pre', { class: 'term hidden', id: 'step-log' }));
    if (S.step) showLog(r, S.step);
  }
  function showLog(r, n) {
    const s = r.steps[n - 1]; const pre = Z.$('#step-log'); if (!pre || !s) return;
    pre.classList.remove('hidden');
    pre.textContent = `# step ${n} · ${s.persona_name} · ${s.title} · ${s.how}\n` + (s.tail.join('\n') || '(no output)');
    pre.scrollTop = pre.scrollHeight;
  }

  let timer = 0;
  async function paint() {
    const body = Z.$('#swarm-body'); if (!body) return;
    for (const b of Z.$$('#swarm-tabs .chip')) b.setAttribute('aria-pressed', String(b.dataset.tab === S.tab));
    // Details, Flow and Pipelines need the full width; the floor stays in Summary and Control.
    const lay = Z.$('.swarm-layout'); if (lay) lay.classList.toggle('wide', S.tab !== 'summary');
    if (S.tab !== 'flow' && FLOW.pz) { FLOW.pz.destroy(); FLOW.pz = null; }
    if (S.tab === 'summary') summary(body);
    else if (S.tab === 'details') await details(body);
    else if (S.tab === 'flow') await flow(body);
    else await pipelines(body);
  }

  Z.register('swarm', {
    title: 'Swarm',
    paint,
    async render() {
      if (!Z.graph) await Z.refreshGraph();
      schedAgents();
      const tabs = h('div', { class: 'tabs', id: 'swarm-tabs', 'data-c': 'Swarm/Tabs' }, ...[['summary', 'Summary'], ['details', 'Details'], ['flow', 'Flow ⇄'], ['pipelines', 'Pipelines']].map(([k, l]) =>
        h('button', { class: 'chip', 'data-tab': k, text: l, title: k === 'flow' ? 'who sends what to whom: matrix, top channels, sources → sinks' : null, onclick: () => setTab(k) })));
      const psel = h('select', { id: 'swarm-project', 'aria-label': 'Project', onchange: (e) => { S.project = e.target.value; localStorage.setItem('zorganic.project', S.project); } },
        ...projects().map((p) => h('option', { value: p.id, text: `${p.name} (${p.props.toolchain})`, selected: p.id === Z.defaultProject() })));
      S.project = psel.value;
      Z.$('#top-extra').append(tabs, h('span', { class: 'grow' }), h('span', { class: 'wl', text: 'PROJECT' }), psel, h('button', { class: 'btn primary', text: '✓ Verify with the swarm', title: 'Run the pipeline: each specialist checks, then hands off to the next', onclick: () => Z.verify(psel.value) }));
      const floorHost = h('div', { class: 'floor-host plane' });
      Z.$('#view').append(h('div', { class: 'swarm-layout' }, floorHost, h('div', { id: 'swarm-body', class: 'swarm-body' })));
      S.floor = new Floor(floorHost, { big: false });
      S.floor.update(Z.overview);
      await paint();
      clearInterval(timer);
      timer = setInterval(() => { if (S.tab === 'pipelines' && Z.overview.runs.some((r) => r.status === 'running')) paint(); }, 1500);
    },
    leave() { clearInterval(timer); if (S.floor) S.floor.destroy(); S.floor = null; if (FLOW.pz) { FLOW.pz.destroy(); FLOW.pz = null; } },
  });
  Z.hooks.push((o, changed) => {
    if (Z.view !== 'swarm') return;
    if (S.floor) S.floor.update(o);
    if (changed && S.tab === 'summary') paint();
  });
})();
