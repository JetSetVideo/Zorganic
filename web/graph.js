// Graph: hardware, software, users, teams, agents, projects — and how they
// bind. Same data, five readings: Map (horizontal relations), Tree
// (vertical containment), Tables (relational), Rights (administration),
// Path (how are A and B connected).
'use strict';
(() => {
  const { h } = Z;
  const COLS = ['user', 'team', 'agent', 'project', 'software', 'service', 'device', 'storage'];
  const KIND_LABEL = { user: 'Users', team: 'Teams', agent: 'Agents', project: 'Projects', software: 'Software', service: 'Services', device: 'Devices', storage: 'Storages' };
  const AXIS = { vertical: 'contains · member of · owns · manages', horizontal: 'uses · runs on · depends on · talks to', rights: 'grants R/W/X/A' };
  const G = { tab: localStorage.getItem('zorganic.graph.tab') || 'map', sel: null, multi: new Set(), kind: 'software', showEmpty: false, showBase: false };
  const ent = (id) => Z.entities.get(id);
  // Map tuning: the owner is implicit (single account), so the user column and
  // its self-edges are hidden; chip order is per kind and survives reloads.
  const MAP = { hideKinds: ['user'], orderKey: 'zorganic.graph.order.', dragPx: 5, bandMin: 6 };
  const ownerId = () => (Z.graph && Z.graph.user) || (Z.state && Z.state.user && Z.state.user.id) || '';
  const savedOrder = (kind) => { try { return JSON.parse(localStorage.getItem(MAP.orderKey + kind) || '[]'); } catch (e) { return []; } };
  const saveOrder = (kind, ids) => localStorage.setItem(MAP.orderKey + kind, JSON.stringify(ids));
  // items in the saved order first, new ones after in their natural order
  function ordered(items, order) {
    const at = new Map(order.map((id, i) => [id, i]));
    return items.map((e, i) => [e, at.has(e.id) ? at.get(e.id) : order.length + i]).sort((a, b) => a[1] - b[1]).map(([e]) => e);
  }
  // Role-default grants: an actor granted the same rights for the same reason
  // on EVERY project is a blanket default, not a real link to each project.
  function baselineEdges(g) {
    const nProj = g.entities.filter((e) => e.kind === 'project').length, kindOf = new Map(g.entities.map((e) => [e.id, e.kind]));
    const groups = new Map();
    for (const e of g.edges) {
      if (e.rel !== 'grants' || kindOf.get(e.to) !== 'project') continue;
      const k = e.from + '\u0001' + e.rights + '\u0001' + e.why;
      if (!groups.has(k)) groups.set(k, []); groups.get(k).push(e);
    }
    return new Set([...groups.values()].filter((l) => nProj > 2 && l.length >= nProj).flat());
  }
  // the edges worth drawing on the map: no owner self-edges, no blanket defaults
  function shownEdges(g) {
    const base = G.showBase ? new Set() : baselineEdges(g), me = ownerId();
    return g.edges.filter((e) => !base.has(e) && e.from !== me && e.to !== me);
  }
  const selIds = () => (G.multi.size ? [...G.multi] : G.sel ? [G.sel] : []);

  function isOwner() { const u = Z.state && Z.state.user; return u && ['owner', 'admin'].includes(u.props.role); }
  function ago(e) { return e.updated ? Z.ago(e.updated) : ''; }
  const provBadge = (p) => h('span', { class: 'prov prov-' + p, text: p === 'declared' ? 'declared · not connected' : p });
  // Row + column highlight (crosshair) for tables whose cells carry data-ri / data-ci.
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
  function dropNav() { if (G.pz) { G.pz.destroy(); G.pz = null; } if (G.ro) { G.ro.disconnect(); G.ro = null; } }

  // ───────────────────────────── map ─────────────────────────────
  function map(host) {
    const g = Z.graph;
    const cols = COLS.filter((k) => !MAP.hideKinds.includes(k)).map((k) => {
      const items = ordered(g.entities.filter((e) => e.kind === k), savedOrder(k));
      const sub = k === 'agent' ? ` ${items.length} (${items.filter((e) => Z.personas.has(e.id)).length} swarm · ${items.filter((e) => !Z.personas.has(e.id)).length} native crew)` : ' ' + items.length;
      return h('div', { class: 'gcol', 'data-kind': k }, h('div', { class: 'gcol-head' }, h('span', { text: KIND_LABEL[k] }), h('span', { class: 'muted', text: sub })),
        ...items.map((e) => {
          const on = G.multi.has(e.id) || G.sel === e.id;
          const n = h('button', { class: 'gnode card' + (on ? ' sel on' : '') + (e.prov === 'declared' ? ' declared' : ''), 'data-id': e.id, 'data-kind': e.kind, 'aria-pressed': String(on), title: `${e.name} · ${e.kind}${e.status ? ' · ' + e.status : ''} — click to toggle · shift/ctrl+click adds · drag to reorder` },
            Z.glyph(e.kind, Z.monogram(e.name), Z.hueOf(e.id), 22), h('span', { class: 'gnode-name', text: e.name }));
          n.onkeydown = (ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); toggle(e.id, ev.shiftKey || ev.ctrlKey || ev.metaKey); } };
          return n;
        }));
    });
    const svg = h('svg:svg', { class: 'gedges' }, h('svg:defs', {}, ...['vertical', 'horizontal', 'rights'].map((a) => h('svg:marker', { id: 'arrow-' + a, viewBox: '0 0 10 10', refX: 9, refY: 5, markerWidth: 7, markerHeight: 7, orient: 'auto-start-reverse' }, h('svg:path', { d: 'M0 0 L10 5 L0 10 z', class: 'arrowhead ax-' + a })))));
    const board = h('div', { class: 'gboard', 'data-c': 'Graph/Map' }, svg, ...cols);
    // The board lives in a transformed "world" inside a fixed viewport:
    // drag empty space (or a node) to pan, pinch / ⌘-ctrl+scroll to zoom.
    const world = h('div', { class: 'gworld' }, board);
    const vp = h('div', { class: 'gvp' + (Z.panzoom ? '' : ' nopz'), 'data-c': 'Graph/Viewport' }, world);
    host.replaceChildren(h('div', { class: 'gmap' }, h('div', { class: 'legend' },
      h('span', { class: 'lg lg-vertical', text: 'vertical — ' + AXIS.vertical }), h('span', { class: 'lg lg-horizontal', text: 'horizontal — ' + AXIS.horizontal }), h('span', { class: 'lg lg-rights', text: 'rights — ' + AXIS.rights }),
      h('button', { class: 'chip gtoggle' + (G.showBase ? ' on' : ''), 'aria-pressed': String(G.showBase), title: 'role-default grants that give an agent the same rights on every project', text: G.showBase ? 'default rights shown' : 'default rights hidden', onclick: () => { G.showBase = !G.showBase; paint(); } }),
      h('span', { class: 'muted', text: selIds().length > 1 ? ` · ${selIds().length} selected` : G.sel ? ` · showing relations of ${ent(G.sel)?.name}` : ' · click a chip to toggle it' }),
      h('span', { class: 'muted small', text: ' · shift/ctrl+click adds · shift+drag on empty space selects an area · drag a chip to reorder · esc clears' })), vp));
    const ctx = { board, svg, world, vp, mini: null };
    if (Z.panzoom) {
      let ctl = null;
      G.pz = Z.panzoom(vp, { min: 0.15, max: 3, ignore: 'input, select, textarea, a, [data-no-pan], .gnode', dragTarget: (e) => !e.shiftKey, onChange: (s) => {
        G.view = s; world.style.transform = `translate(${s.x}px, ${s.y}px) scale(${s.k})`;
        if (ctl) ctl.update(s); if (ctx.mini) ctx.mini.view();
      } });
      ctl = Z.zoomControl(G.pz, vp);
      ctl.append(h('button', { class: 'zc', 'aria-label': 'fit everything in view', title: 'fit everything in view', text: '⤢', onclick: () => fit(ctx) }),
        G.sel ? h('button', { class: 'zc', 'aria-label': 'center the selection', title: 'center the selected node', text: '◎', onclick: () => centerOn(ctx, G.sel) }) : null);
      ctx.mini = minimap(ctx);
      if (G.view) G.pz.set(G.view.x, G.view.y, G.view.k); else ctl.update(G.pz.state);
    }
    const redraw = () => { if (!board.isConnected) return; drawEdges(board, svg); if (ctx.mini) ctx.mini.draw(); };
    chipDrag(board, redraw);
    rubberBand(vp, board);
    requestAnimationFrame(() => { redraw(); if (Z.panzoom && !G.view) fit(ctx, true); });
    if (window.ResizeObserver) { G.ro = new ResizeObserver(() => requestAnimationFrame(redraw)); G.ro.observe(board); }
  }
  const zoomK = () => (G.pz ? G.pz.state.k : 1);
  // ⤢ fits everything; the first visit fits the width only (tall columns stay readable)
  function fit(ctx, widthOnly) {
    if (!G.pz) return;
    const bw = ctx.board.offsetWidth, bh = ctx.board.offsetHeight, vw = ctx.vp.clientWidth, vh = ctx.vp.clientHeight;
    if (!bw || !bh) return;
    const k = Math.max(0.15, Math.min(1, (vw - 16) / bw, widthOnly ? 1 : (vh - 16) / bh));
    G.pz.set((vw - bw * k) / 2, widthOnly ? 8 : Math.max(8, (vh - bh * k) / 2), k);
  }
  // board coordinates of a node (untransformed: the transform is divided out)
  function boxOf(board, el) {
    const b = board.getBoundingClientRect(), r = el.getBoundingClientRect(), k = zoomK();
    return { x: (r.left - b.left) / k, y: (r.top - b.top) / k, w: r.width / k, h: r.height / k };
  }
  function centerOn(ctx, id) {
    const n = ctx.board.querySelector(`[data-id="${CSS.escape(id)}"]`); if (!n || !G.pz) return;
    const r = boxOf(ctx.board, n), k = Math.max(zoomK(), 1);
    G.pz.set(ctx.vp.clientWidth / 2 - k * (r.x + r.w / 2), ctx.vp.clientHeight / 2 - k * (r.y + r.h / 2), k);
  }
  function drawEdges(board, svg) {
    for (const p of svg.querySelectorAll('path.gedge')) p.remove();
    for (const n of board.querySelectorAll('.gnode.linked')) n.classList.remove('linked');
    const sel = new Set(selIds()); if (!sel.size) return;
    svg.setAttribute('width', board.offsetWidth); svg.setAttribute('height', board.offsetHeight);
    const at = (id) => { const n = board.querySelector(`[data-id="${CSS.escape(id)}"]`); if (!n) return null; const r = boxOf(board, n); return [r.x, r.y + r.h / 2, r.w]; };
    const edges = shownEdges(Z.graph).filter((e) => sel.has(e.from) || sel.has(e.to));
    for (const e of edges) {
      const a = at(e.from), c = at(e.to); if (!a || !c) continue;
      const x1 = a[0] + (a[0] < c[0] ? a[2] : 0), x2 = c[0] + (a[0] < c[0] ? 0 : c[2]);
      const dx = Math.max(40, Math.abs(x2 - x1) / 2) * (x2 > x1 ? 1 : -1);
      svg.append(h('svg:path', { d: `M${x1} ${a[1]} C${x1 + dx} ${a[1]} ${x2 - dx} ${c[1]} ${x2} ${c[1]}`, class: 'gedge ax-' + e.axis, 'marker-end': 'url(#arrow-' + e.axis + ')' }));
      for (const id of [e.from, e.to]) if (!sel.has(id)) board.querySelector(`[data-id="${CSS.escape(id)}"]`)?.classList.add('linked');
    }
  }
  // Chips: a press that moves reorders the chip inside its column (order is
  // saved per kind); a press that does not move toggles it on/off.
  function chipDrag(board, redraw) {
    board.addEventListener('pointerdown', (e) => {
      const chip = e.target.closest('.gnode'); if (!chip || e.button !== 0) return;
      e.preventDefault();
      const col = chip.parentElement, x0 = e.clientX, y0 = e.clientY, k = zoomK();
      let moving = false, ghost = null, mark = null;
      const siblings = () => [...col.querySelectorAll('.gnode')].filter((n) => n !== chip);
      const slot = (y) => siblings().find((n) => { const r = n.getBoundingClientRect(); return y < r.top + r.height / 2; }) || null;
      const move = (ev) => {
        if (!moving && Math.hypot(ev.clientX - x0, ev.clientY - y0) < MAP.dragPx) return;
        if (!moving) { moving = true; chip.classList.add('dragging'); ghost = chip.cloneNode(true); ghost.classList.add('gghost'); ghost.style.width = chip.offsetWidth + 'px'; col.append(ghost); mark = h('div', { class: 'gdrop-mark' }); }
        ghost.style.transform = `translate(${(ev.clientX - x0) / k}px, ${(ev.clientY - y0) / k + chip.offsetTop - ghost.offsetTop}px)`;
        const before = slot(ev.clientY); if (before) col.insertBefore(mark, before); else col.append(mark);
        col.append(ghost);
      };
      const up = (ev) => {
        window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up);
        if (!moving) { toggle(chip.dataset.id, ev.shiftKey || ev.ctrlKey || ev.metaKey); return; }
        ghost.remove(); chip.classList.remove('dragging');
        if (mark.parentElement) { col.insertBefore(chip, mark); mark.remove(); }
        saveOrder(chip.dataset.kind, [...col.querySelectorAll('.gnode')].map((n) => n.dataset.id));
        Z.track('reach', 'graph/reorder'); redraw();
      };
      window.addEventListener('pointermove', move); window.addEventListener('pointerup', up);
    });
  }
  // Shift+drag on empty space draws a selection band; every chip it touches is added.
  function rubberBand(vp, board) {
    vp.addEventListener('pointerdown', (e) => {
      if (!e.shiftKey || e.button !== 0 || e.target.closest('.gnode, .zoom-ctl, .gmini')) return;
      const vb = vp.getBoundingClientRect(), x0 = e.clientX, y0 = e.clientY;
      const band = h('div', { class: 'gband' }); vp.append(band);
      const rect = (ev) => ({ l: Math.min(x0, ev.clientX), t: Math.min(y0, ev.clientY), r: Math.max(x0, ev.clientX), b: Math.max(y0, ev.clientY) });
      const move = (ev) => { const r = rect(ev); Object.assign(band.style, { left: r.l - vb.left + 'px', top: r.t - vb.top + 'px', width: r.r - r.l + 'px', height: r.b - r.t + 'px' }); };
      const up = (ev) => {
        window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up); band.remove();
        const r = rect(ev); if (r.r - r.l < MAP.bandMin && r.b - r.t < MAP.bandMin) return;
        const hit = [...board.querySelectorAll('.gnode')].filter((n) => { const q = n.getBoundingClientRect(); return q.right > r.l && q.left < r.r && q.bottom > r.t && q.top < r.b; });
        if (G.sel) G.multi.add(G.sel);
        for (const n of hit) G.multi.add(n.dataset.id);
        if (hit.length) { G.sel = hit[hit.length - 1].dataset.id; paint(); }
      };
      window.addEventListener('pointermove', move); window.addEventListener('pointerup', up);
    });
  }
  // plain click: this chip alone (or off if it was the only one on); additive: toggle it in the set
  function toggle(id, additive) {
    const cur = new Set(selIds());
    if (additive) { if (cur.has(id)) cur.delete(id); else cur.add(id); } else if (cur.size === 1 && cur.has(id)) cur.clear(); else { cur.clear(); cur.add(id); }
    G.multi = cur.size > 1 ? cur : new Set();
    G.sel = cur.has(id) ? id : [...cur].pop() || null;
    Z.track('reach', 'graph/select'); paint();
  }
  function clearSel() { if (!G.sel && !G.multi.size) return; G.sel = null; G.multi = new Set(); paint(); }

  // Minimap: every node as a dot, the visible region as a frame; click or drag to move there.
  function minimap(ctx) {
    const { board, vp } = ctx;
    const nodes = h('svg:g'), frame = h('svg:rect', { class: 'mini-view', x: 0, y: 0, width: 0, height: 0 });
    const svg = h('svg:svg', { class: 'gmini', 'data-no-pan': '', role: 'img', 'aria-label': 'minimap: click or drag to move the view' }, nodes, frame);
    vp.append(svg);
    let bw = 0, bh = 0, sc = 1;
    const view = () => {
      if (!bw || !G.pz) return; const s = G.pz.state;
      frame.setAttribute('x', -s.x / s.k); frame.setAttribute('y', -s.y / s.k);
      frame.setAttribute('width', vp.clientWidth / s.k); frame.setAttribute('height', vp.clientHeight / s.k);
    };
    const draw = () => {
      bw = board.offsetWidth; bh = board.offsetHeight; if (!bw || !bh) return;
      sc = Math.min(160 / bw, 110 / bh);
      svg.setAttribute('width', Math.round(bw * sc)); svg.setAttribute('height', Math.round(bh * sc)); svg.setAttribute('viewBox', `0 0 ${bw} ${bh}`);
      nodes.replaceChildren(...[...board.querySelectorAll('.gnode')].map((n) => { const r = boxOf(board, n); return h('svg:rect', { x: r.x, y: r.y, width: r.w, height: r.h, rx: 3, class: 'mini-n' + (n.classList.contains('sel') ? ' sel' : n.classList.contains('linked') ? ' linked' : '') }); }));
      view();
    };
    const go = (e) => {
      if (!G.pz) return; const r = svg.getBoundingClientRect(), s = G.pz.state;
      const bx = (e.clientX - r.left) / sc, by = (e.clientY - r.top) / sc;
      G.pz.set(vp.clientWidth / 2 - s.k * bx, vp.clientHeight / 2 - s.k * by, s.k);
    };
    let down = false;
    svg.addEventListener('pointerdown', (e) => { down = true; try { svg.setPointerCapture(e.pointerId); } catch (err) { /* ignore */ } go(e); e.stopPropagation(); });
    svg.addEventListener('pointermove', (e) => { if (down) go(e); });
    svg.addEventListener('pointerup', () => { down = false; });
    svg.addEventListener('pointercancel', () => { down = false; });
    return { draw, view };
  }

  // ───────────────────────────── tree ─────────────────────────────
  function tree(host) {
    const g = Z.graph; const parent = new Map(); const via = new Map();
    for (const rel of ['contains', 'member_of', 'owns', 'manages']) for (const e of g.edges.filter((x) => x.rel === rel)) {
      const [p, c] = rel === 'member_of' ? [e.to, e.from] : [e.from, e.to];
      if (!parent.has(c) && p !== c) { parent.set(c, p); via.set(c, e); }
    }
    const kids = new Map();
    for (const [c, p] of parent) { if (!kids.has(p)) kids.set(p, []); kids.get(p).push(c); }
    const roots = g.entities.filter((e) => !parent.has(e.id)).map((e) => e.id);
    const node = (id, depth) => {
      const e = ent(id); if (!e || depth > 8) return null;
      const ks = (kids.get(id) || []).sort((a, b) => COLS.indexOf(ent(a)?.kind) - COLS.indexOf(ent(b)?.kind) || ent(a)?.name.localeCompare(ent(b)?.name));
      const v = via.get(id);
      return h('div', { class: 'tnode' },
        h('button', { class: 'trow2' + (G.sel === id ? ' sel' : ''), onclick: () => select(id) },
          v ? h('span', { class: 'tvia', text: v.rel.replace('_', ' ') }) : h('span', { class: 'tvia', text: 'root' }),
          Z.glyph(e.kind, Z.monogram(e.name), Z.hueOf(e.id), 18), h('span', { text: e.name }), h('span', { class: 'muted small', text: ` ${e.kind}${e.status ? ' · ' + e.status : ''}` })),
        ks.length ? h('div', { class: 'tkids2' }, ...ks.map((k) => node(k, depth + 1))) : null);
    };
    host.replaceChildren(h('div', { class: 'gtree scroll', 'data-c': 'Graph/Tree' }, h('p', { class: 'muted small', text: 'Vertical reading: each item under what contains it, the team it belongs to, or who owns it.' }), ...roots.map((r) => node(r, 0))));
  }

  // ───────────────────────────── tables ─────────────────────────────
  function tables(host) {
    const rows = Z.graph.entities.filter((e) => e.kind === G.kind);
    const cols = [...new Set(rows.flatMap((e) => Object.keys(e.props)))].slice(0, 9);
    const fmt = (v) => v == null ? '' : Array.isArray(v) ? v.join(', ') : typeof v === 'object' ? JSON.stringify(v) : String(v);
    host.replaceChildren(h('div', { class: 'gtables', 'data-c': 'Graph/Tables' },
      h('div', { class: 'tabs' }, ...COLS.map((k) => h('button', { class: 'chip', 'aria-pressed': String(G.kind === k), text: `${KIND_LABEL[k]} ${Z.graph.entities.filter((e) => e.kind === k).length}`, onclick: () => { G.kind = k; tables(host); } }))),
      h('div', { class: 'scroll' }, h('table', { class: 'grid' },
        h('tr', {}, ...['id', 'name', 'status', 'source', ...cols].map((c) => h('th', { text: c }))),
        ...rows.map((e) => h('tr', { class: G.sel === e.id ? 'sel' : '', onclick: () => select(e.id) },
          h('td', { class: 'mono small', text: e.id }), h('td', { text: e.name }), h('td', { text: e.status }), h('td', {}, provBadge(e.prov)),
          ...cols.map((c) => h('td', { class: 'small', text: fmt(e.props[c]).slice(0, 80) })))))),
      h('p', { class: 'muted small', text: `Relational reading: one table per kind, one column per property (${rows.length} rows). Same records as the map.` })));
  }

  // ───────────────────────────── rights ─────────────────────────────
  async function rights(host) {
    const m = await Z.api('/api/graph/matrix');
    const short = (id) => { const n = Z.nameOf(id).replace(/^This (Mac|PC \(Linux\)) · /, ''); return n.length > 18 ? n.slice(0, 17) + '…' : n; };
    const rows = m.actors.map((a, i) => [a, i]).filter(([, i]) => G.showEmpty || m.cells[i].some((c) => c !== '—'));
    const head = h('tr', { class: 'rhead' }, h('th', { class: 'corner', text: 'WHO ↓ · WHERE →' }), ...m.targets.map((t, j) => h('th', { class: 'vert', 'data-ci': j, title: `${Z.nameOf(t)} (${t})` }, Z.glyph(Z.kindOf(t), '', Z.hueOf(t), 10), h('span', { text: short(t) }))));
    const body = rows.map(([a, i]) => h('tr', {}, h('th', { class: 'rowh', 'data-ri': i }, Z.actor(a, { size: 16 })),
      ...m.cells[i].map((c, j) => {
        const td = h('td', { class: 'rcell' + (c === '—' ? ' none' : c.includes('A') ? ' admin' : c.includes('W') ? ' write' : ''), 'data-ri': i, 'data-ci': j, tabindex: -1, title: `${Z.nameOf(a)} on ${Z.nameOf(m.targets[j])}: ${c} — click for the chain`, text: c });
        td.addEventListener('click', () => explain(a, m.targets[j]));
        td.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); explain(a, m.targets[j]); } });
        return td;
      })));
    const hidden = m.actors.length - rows.length;
    const table = h('table', { class: 'rmatrix' }, head, ...body);
    crosshair(table);
    // one tab stop for the whole matrix; arrow keys walk the cells (roving tabindex)
    const first = table.querySelector('td.rcell'); if (first) first.tabIndex = 0;
    table.addEventListener('keydown', (e) => {
      const td = e.target.closest('td.rcell'); if (!td) return;
      const tr = td.parentElement, idx = [...tr.children].indexOf(td);
      const next = { ArrowLeft: td.previousElementSibling, ArrowRight: td.nextElementSibling, ArrowUp: tr.previousElementSibling?.children[idx], ArrowDown: tr.nextElementSibling?.children[idx] }[e.key];
      if (!next || !next.classList.contains('rcell')) return;
      e.preventDefault(); td.tabIndex = -1; next.tabIndex = 0; next.focus();
    });
    host.replaceChildren(h('div', { class: 'grights', 'data-c': 'Graph/Rights' },
      h('div', { class: 'legend' }, h('span', { class: 'wl', text: 'EFFECTIVE RIGHTS' }),
        h('span', { text: 'R read · W write · X run commands · A administer · — none' }),
        h('span', { class: 'muted', text: 'includes rights inherited through teams and containing folders; click a cell for the chain' }),
        hidden || G.showEmpty ? h('button', { class: 'chip', text: G.showEmpty ? 'Hide actors without rights' : `Show ${hidden} actors without rights`, onclick: () => { G.showEmpty = !G.showEmpty; rights(host); } }) : null),
      h('div', { class: 'scroll rscroll', 'data-own-wheel': '' }, table),
      h('div', { id: 'explain', class: 'explain card' }, h('div', { class: 'muted', text: 'Click a cell to see WHY that actor holds those rights there (the chain of grants, teams and containers).' }))));
  }
  async function explain(actor, target) {
    const r = await Z.api(`/api/graph/access?actor=${encodeURIComponent(actor)}&target=${encodeURIComponent(target)}`);
    Z.$('#explain').replaceChildren(
      h('div', { class: 'row gap' }, Z.actor(actor), h('span', { text: 'on' }), Z.actor(target), h('strong', { class: 'mono', text: ` = ${r.rights}` })),
      ...(r.proofs.length ? r.proofs.map((p) => h('div', { class: 'proof' }, h('span', { class: 'mono', text: p.rights + ' ' }), h('span', { class: 'why', text: 'because ' + p.why }))) : [h('div', { class: 'muted', text: 'No grant, ownership or containment links them: no rights.' })]));
  }

  // ───────────────────────────── path ─────────────────────────────
  function path(host) {
    const opts = (sel) => Z.graph.entities.map((e) => h('option', { value: e.id, text: `${e.name} (${e.kind})`, selected: e.id === sel }));
    const a = h('select', {}, ...opts(Z.state.user.id)), b = h('select', {}, ...opts(Z.graph.entities.find((e) => e.kind === 'software')?.id));
    const out = h('div', { class: 'path-out' });
    const go = async () => {
      try {
        const r = await Z.api(`/api/graph/path?a=${encodeURIComponent(a.value)}&b=${encodeURIComponent(b.value)}`);
        out.replaceChildren(h('p', { class: 'sentence', text: r.sentence }), h('div', { class: 'chain' }, ...r.edges.flatMap((e, i) => [i ? null : Z.actor(e.from), h('span', { class: 'chain-rel ax-' + e.axis, text: ` ${e.rel.replace('_', ' ')}${e.rights ? ' ' + e.rights : ''} → ` }), Z.actor(e.to)])));
      } catch (e) { out.replaceChildren(h('p', { class: 'muted', text: e.message })); }
    };
    a.onchange = go; b.onchange = go;
    host.replaceChildren(h('div', { class: 'gpath', 'data-c': 'Graph/Path' }, h('div', { class: 'row gap' }, h('span', { class: 'wl', text: 'FROM' }), a, h('span', { class: 'wl', text: 'TO' }), b), out));
    go();
  }

  // ───────────────────────────── inspector ─────────────────────────────
  function inspector() {
    const box = Z.$('#ginspect'); if (!box) return;
    if (G.multi.size > 1) { box.replaceChildren(...multiPanel([...G.multi].map(ent).filter(Boolean))); return; }
    const e = G.sel && ent(G.sel);
    if (!e) { box.replaceChildren(h('h2', { text: 'Inspector' }), h('p', { class: 'muted', text: 'Select an entity to see what it is, where it sits, what it relates to and why.' }), isOwner() ? createForm() : null); return; }
    const g = Z.graph;
    const out = g.edges.filter((x) => x.from === e.id), inc = g.edges.filter((x) => x.to === e.id);
    const relRow = (x, other) => h('div', { class: 'rel-row ax-' + x.axis },
      h('span', { class: 'mono small', text: x.rel.replace('_', ' ') + (x.rights ? ' ' + x.rights : '') }), Z.actor(other, { size: 16 }),
      x.why ? h('span', { class: 'why small', text: 'because ' + x.why }) : null,
      isOwner() ? h('button', { class: 'chip ghost', text: '✕', title: 'remove this relation', onclick: async () => { await Z.api('/api/graph/unlink', { from: x.from, rel: x.rel, to: x.to, why: 'removed in the inspector' }); await reload(); } }) : null);
    box.replaceChildren(
      h('div', { class: 'row gap' }, Z.glyph(e.kind, Z.monogram(e.name), Z.hueOf(e.id), 40), h('div', { class: 'grow' }, h('h3', { text: e.name }), h('div', { class: 'muted small mono', text: e.id }))),
      h('div', { class: 'row gap wrap' }, h('span', { class: 'chip', text: e.kind }), provBadge(e.prov), e.status ? h('span', { class: 'chip', text: e.status }) : null, h('span', { class: 'muted small', text: ago(e) })),
      h('h4', { text: 'Properties' }),
      h('dl', { class: 'kv' }, ...Object.entries(e.props).flatMap(([k, v]) => [h('dt', { text: k }), h('dd', { text: Array.isArray(v) ? v.join(', ') : typeof v === 'object' ? JSON.stringify(v) : String(v) })])),
      h('h4', { text: `Relations out → (${out.length})` }), ...out.map((x) => relRow(x, x.to)),
      h('h4', { text: `← Relations in (${inc.length})` }), ...inc.map((x) => relRow(x, x.from)),
      isOwner() ? editForm(e) : h('p', { class: 'muted small', text: 'Read-only: you are not an owner or admin.' }));
  }

  // Several chips on: list them and offer to put the agents (and teams) into a team.
  function multiPanel(list) {
    const agents = list.filter((e) => e.kind === 'agent' || e.kind === 'user');
    const teams = Z.graph.entities.filter((e) => e.kind === 'team');
    const pick = h('select', { 'aria-label': 'team' }, h('option', { value: '', text: '+ new team…' }), ...teams.map((t) => h('option', { value: t.id, text: t.name })));
    const name = h('input', { type: 'text', placeholder: 'new team name', value: agents.length ? agents.slice(0, 2).map((a) => a.name.split(' ')[0]).join(' & ') + ' team' : '' });
    pick.onchange = () => { name.hidden = !!pick.value; };
    const go = async () => {
      try {
        let team = pick.value;
        if (!team) { if (!name.value.trim()) { Z.status('give the new team a name', 'warn'); return; } team = (await Z.api('/api/graph/entity', { kind: 'team', name: name.value.trim(), status: 'active', props: {}, why: 'formed in Graph from a multi-selection' })).id; }
        for (const a of agents) await Z.api('/api/graph/link', { from: a.id, rel: 'member_of', to: team, rights: '', why: 'added in Graph (multi-select)' });
        Z.status(`${agents.length} agent(s) → ${Z.nameOf(team)}`, 'ok'); G.multi = new Set(); G.sel = team; await reload();
      } catch (err) { Z.status(err.message, 'warn'); }
    };
    return [h('h2', { text: 'Selection' }), h('p', { class: 'muted small', text: `${list.length} chips on · ${agents.length} agent(s) · shift/ctrl+click toggles one · esc clears` }),
      h('div', { class: 'gsel-list' }, ...list.map((e) => h('button', { class: 'chip on', title: 'toggle off', onclick: () => toggle(e.id, true) }, Z.glyph(e.kind, Z.monogram(e.name), Z.hueOf(e.id), 14), ' ' + e.name))),
      isOwner() && agents.length ? h('details', { class: 'sec', open: true }, h('summary', { text: 'Put the agents in a team' }), field('TEAM', pick), name, h('button', { class: 'btn primary', text: `Add ${agents.length} to team`, onclick: go })) : null,
      h('button', { class: 'chip', text: 'Clear selection', onclick: clearSel })];
  }

  function field(label, input) { return h('label', { class: 'field' }, h('span', { class: 'wl', text: label }), input); }
  function propsText(p) { return Object.entries(p || {}).map(([k, v]) => `${k}=${Array.isArray(v) ? v.join(',') : typeof v === 'object' ? JSON.stringify(v) : v}`).join('\n'); }
  function parseProps(t) { const o = {}; for (const l of t.split('\n')) { const i = l.indexOf('='); if (i > 0) o[l.slice(0, i).trim()] = l.slice(i + 1).trim(); } return o; }

  function editForm(e) {
    const name = h('input', { type: 'text', value: e.name }), status = h('input', { type: 'text', value: e.status }), props = h('textarea', { rows: 4, text: propsText(e.props) }), why = h('input', { type: 'text', placeholder: 'why (shown in the activity feed)' });
    const rel = h('select', {}, ...Z.graph.rels.map((r) => h('option', { value: r.id, text: r.verb })));
    const to = h('select', {}, ...Z.graph.entities.filter((x) => x.id !== e.id).map((x) => h('option', { value: x.id, text: `${x.name} (${x.kind})` })));
    const rr = h('input', { type: 'text', placeholder: 'R W X A (grants only)', size: 8 });
    let armed = false;
    const del = h('button', { class: 'btn ghost warn-text', text: 'Delete…', onclick: async () => {
      if (!armed) { armed = true; del.textContent = 'Click again to delete ' + e.name; return; }
      await Z.api('/api/graph/delete', { id: e.id, why: why.value || 'deleted in the inspector' }); G.sel = null; await reload();
    } });
    const old = new Set(Object.keys(e.props));
    return h('div', { class: 'forms' },
      h('details', { class: 'sec' }, h('summary', { text: 'Edit' }),
        field('NAME', name), field('STATUS', status), field('PROPERTIES (key=value per line)', props), field('WHY', why),
        h('div', { class: 'row gap' }, h('button', { class: 'btn primary', text: 'Save', onclick: async () => {
          const p = parseProps(props.value); for (const k of old) if (!(k in p)) p[k] = null;
          try { await Z.api('/api/graph/entity', { kind: e.kind, id: e.id, name: name.value, status: status.value, props: p, why: why.value }); await reload(); } catch (err) { Z.status(err.message, 'warn'); }
        } }), del)),
      h('details', { class: 'sec' }, h('summary', { text: '+ Relation / grant' }),
        h('div', { class: 'row gap wrap' }, h('strong', { text: e.name }), rel, to, rr), field('WHY', why),
        h('button', { class: 'btn primary', text: 'Link', onclick: async () => {
          try { await Z.api('/api/graph/link', { from: e.id, rel: rel.value, to: to.value, rights: rr.value, why: why.value }); await reload(); } catch (err) { Z.status(err.message, 'warn'); }
        } })));
  }

  function createForm() {
    const kind = h('select', {}, ...COLS.map((k) => h('option', { value: k, text: k }))), name = h('input', { type: 'text', placeholder: 'name' }), status = h('input', { type: 'text', placeholder: 'status' }), props = h('textarea', { rows: 3, placeholder: 'key=value' }), why = h('input', { type: 'text', placeholder: 'why' });
    return h('details', { class: 'sec', open: true }, h('summary', { text: '+ New entity' }),
      field('KIND', kind), field('NAME', name), field('STATUS', status), field('PROPERTIES', props), field('WHY', why),
      h('button', { class: 'btn primary', text: 'Create', onclick: async () => {
        try { const r = await Z.api('/api/graph/entity', { kind: kind.value, name: name.value, status: status.value, props: parseProps(props.value), why: why.value }); G.sel = r.id; await reload(); } catch (err) { Z.status(err.message, 'warn'); }
      } }));
  }

  async function reload() { await Z.refreshGraph(); await Z.refreshState(); paint(); Z.poll(); }
  function select(id) { G.sel = id; G.multi = new Set(); Z.track('reach', 'graph/select'); paint(); }
  const onKey = (e) => { if (e.key === 'Escape' && Z.view === 'graph' && !e.target.closest('input, textarea, select')) clearSel(); };

  async function paint() {
    const host = Z.$('#gmain'); if (!host) return;
    for (const b of Z.$$('#graph-tabs .chip')) b.setAttribute('aria-pressed', String(b.dataset.tab === G.tab));
    dropNav();
    const t = { map, tree, tables, rights, path }[G.tab];
    await t(host);
    inspector();
  }

  Z.register('graph', {
    title: 'Graph',
    async render() {
      await Z.refreshGraph();
      const counts = COLS.map((k) => { const n = Z.graph.entities.filter((e) => e.kind === k).length; const l = KIND_LABEL[k].toLowerCase(); return `${n} ${n === 1 ? l.replace(/s$/, '') : l}`; }).join(' · ');
      Z.$('#top-extra').append(
        h('div', { class: 'tabs', id: 'graph-tabs', 'data-c': 'Graph/Tabs' }, ...[['map', 'Map ↔'], ['tree', 'Tree ↕'], ['tables', 'Tables ▦'], ['rights', 'Rights ⚿'], ['path', 'Path ⇢']].map(([k, l]) =>
          h('button', { class: 'chip', 'data-tab': k, text: l, onclick: () => { G.tab = k; localStorage.setItem('zorganic.graph.tab', k); Z.track('reach', 'graph/' + k); paint(); } }))),
        h('span', { class: 'muted small grow', text: `${counts} · ${Z.graph.edges.length} relations` }));
      Z.$('#view').append(h('div', { class: 'graph-layout' }, h('div', { id: 'gmain', class: 'gmain plane' }), h('aside', { id: 'ginspect', class: 'ginspect well scroll', 'data-c': 'Graph/Inspector' })));
      document.removeEventListener('keydown', onKey); document.addEventListener('keydown', onKey);
      await paint();
    },
    leave() { dropNav(); document.removeEventListener('keydown', onKey); },
  });
})();
