// Files (storage explorer: SVG sunburst or the native Globe / Circles / List
// through Z.SceneWidget), Docs (rows ⇄ board), Telemetry.
// Spatial is gone as a tab: its views are components (web/scene.js) embedded
// in Files, Control and Calendar. Settings live in web/settings.js.
'use strict';
(() => {
  const { h } = Z;
  const store = { get: (k, d) => { try { return localStorage.getItem(k) || d; } catch (e) { return d; } }, set: (k, v) => { try { localStorage.setItem(k, v); } catch (e) { /* storage disabled */ } } };
  // A panel whose title is a question: [WL] title, then a one-line explanation.
  const qhead = (q, title, explain) => [h('h2', { class: 'qhead' }, h('span', { class: 'wl', text: q }), ' ', h('span', { class: 'qtitle', text: title })), explain ? h('p', { class: 'panel-explain muted small', text: explain }) : null];

  // ═════════════════════════════ FILES ═════════════════════════════
  // Config first; helpers below receive what they need as parameters.
  const FMODES = [
    { id: 'rows', icon: '☰', label: 'Rows', native: false, title: 'the space goes — expandable rows', explain: 'Click ▸ to open a folder in place, again to close. ←/→ collapse/expand, ↑/↓ move, Enter opens a folder as the new root, double-click a file to inspect it.' },
    { id: 'sunburst', icon: '◔', label: 'Sunburst', native: false, title: 'the space goes — angle = share of size', explain: 'Inner ring: this folder’s children; outer ring: their children. Hover to light a branch, click an arc to dive in, the centre to go up.' },
    { id: 'globe', icon: '🌐', label: 'Globe', native: true, title: 'the space goes — native globe', explain: 'Folders as bubbles on a sphere. Drag to orbit, scroll or pinch to zoom, double-click a bubble to open it, mouse back button goes up.' },
    { id: 'circles', icon: '◎', label: 'Circles', native: true, title: 'the space goes — native circles', explain: 'Nested circles sized by bytes. Click to select, double-click to open, mouse back button goes up.' },
    { id: 'list', icon: '▤', label: 'List', native: true, title: 'the space goes — native list', explain: 'Rows sorted by size. Scroll to move, click to select, double-click to open.' },
  ];
  const DEFAULT_MODE = 'rows';
  const MODE_KEY = 'zorganic.files.mode';
  const ROWS_OPEN_KEY = 'zorganic.files.rows.open';
  // Kinds: what a category is drawn as. [light stop, dark stop] for the radial fill.
  const KINDS = [
    { id: 'folder', label: 'Folder', stops: ['#F6CF7A', '#C98A1E'], cats: ['folder', 'storage', 'cloud'],
      // Sibling folders alternate warm shades so neighbours separate at a glance.
      shades: [['#F6CF7A', '#C98A1E'], ['#F8DC8E', '#B9922C'], ['#EBD9A0', '#A98A3A'], ['#F2C46B', '#9E6A14']] },
    { id: 'video', label: 'Video', stops: ['#F59AB0', '#C23A63'], cats: ['video'] },
    { id: 'image', label: 'Image', stops: ['#9FD8A4', '#3E9A4E'], cats: ['image', '3d'] },
    { id: 'code', label: 'Code', stops: ['#9CC2FF', '#3A6FD1'], cats: ['code', 'data', 'app'] },
    { id: 'doc', label: 'Document', stops: ['#C7B2F5', '#7650C9'], cats: ['document', 'pdf', 'sheet', 'font'] },
    { id: 'audio', label: 'Audio', stops: ['#8FE3E0', '#1F9C9A'], cats: ['audio'] },
    { id: 'archive', label: 'Archive', stops: ['#F2B08A', '#BF5E26'], cats: ['archive'] },
    { id: 'other', label: 'Other', stops: ['#C5CCD6', '#7A8596'], cats: [] },
  ];
  const SUN = { size: 560, r0: 84, r1: 178, gap: 3, r2: 262, minShare: 0.004, minOuter: 0.012, fontPx: 11, charPx: 6.4, minChars: 4, centerChars: 16 };
  const ROWS = { openKey: ROWS_OPEN_KEY, indentPx: 18, maxAgeUnits: [[31536000, 'y'], [2592000, 'mo'], [604800, 'w'], [86400, 'd'], [3600, 'h'], [60, 'm']] };

  const EX = { id: 0, node: null, query: '', results: null, mode: store.get(MODE_KEY, DEFAULT_MODE), native: null, kids: new Map(), open: loadOpen(ROWS_OPEN_KEY), focus: null };
  let fscene = null;
  const loadNode = (id, depth = 2) => Z.api(`/api/node?id=${id}&depth=${depth}`);

  // ── small pure helpers ──
  function loadOpen(key) { try { return new Set(JSON.parse(sessionStorage.getItem(key) || '[]')); } catch (e) { return new Set(); } }
  function saveOpen(key, set) { try { sessionStorage.setItem(key, JSON.stringify([...set])); } catch (e) { /* storage disabled */ } }
  const kindOf = (node, kinds) => (kinds.find((k) => k.cats.includes(node.cat)) || kinds[kinds.length - 1]).id;
  const modesFor = (modes, nativeOk) => modes.filter((m) => !m.native || nativeOk);
  const pickMode = (modes, wanted, fallback) => (modes.some((m) => m.id === wanted) ? wanted : fallback);
  const clip = (s, n) => (s.length > n ? s.slice(0, Math.max(1, n - 1)) + '…' : s);
  function ago(mtime, nowSec, units) {
    if (!mtime) return '—';
    const d = Math.max(0, nowSec - mtime);
    for (const [sec, u] of units) if (d >= sec) return `${Math.floor(d / sec)}${u} ago`;
    return 'just now';
  }
  const countLabel = (k) => (k.dir ? `${Z.num(k.files || 0)} item${k.files === 1 ? '' : 's'}` : '');
  // Native views exist only where the core can render frames (macOS); Linux answers 501.
  async function probeNative(hasWidget) {
    if (!hasWidget) return false;
    try { const r = await fetch('/api/scene/frame?w=8&h=8', { headers: { 'X-Zorganic-Token': Z.token } }); return r.ok; } catch (e) { return false; }
  }

  async function openFolder(id, user = true) {
    if (user && id !== 0) Z.track('reach', 'files/folder');
    EX.id = id; EX.results = null;
    const n = EX.node = await loadNode(id);
    if (Z.view !== 'files') return;
    crumbs(n); paintNode(n);
    Z.$('#tree-title').replaceChildren(h('span', { class: 'wl', text: 'WHAT' }), ` is inside ${n.name} — ${Z.num(n.files)} files · ${Z.bytes(n.size)}`);
    Z.$('#tree').replaceChildren(...treeRows(n.children));
    Z.$('#insp').classList.add('hidden');
  }
  function paintNode(n) {
    if (EX.mode === 'sunburst') sunburst(Z.$('#sun'), n, SUN, KINDS, openFolder, inspectNode);
    else if (EX.mode === 'rows') rowsView(Z.$('#frows'), n, EX, ROWS, KINDS);
    else syncNative(n);
  }
  function crumbs(n) {
    const c = Z.$('#crumbs'); if (!c) return;
    c.replaceChildren(h('span', { class: 'wl', text: 'WHERE' }), ...n.chain.flatMap((s, i) => [i ? h('span', { class: 'muted', text: '›' }) : null, h('button', { class: 'crumb', text: s.name, onclick: () => openFolder(s.id) })]));
  }
  function syncNative(n) { if (fscene && n && n.path) fscene.send({ t: 'open', path: n.path }); }

  // Side tree (shown next to the sunburst / native views).
  function treeRows(kids) {
    return kids.map((k) => {
      const wrap = h('div', { 'data-c': 'Files/TreeRow' });
      let open = false;
      const bar = h('div', { class: 'bar' }); bar.style.width = Math.max(1, (k.share || 0) * 100) + '%'; bar.style.background = k.color;
      const row = h('div', { class: 'trow', role: 'treeitem', tabindex: 0, 'aria-expanded': k.dir ? 'false' : null, title: k.dir ? `${k.path || k.name} — click to expand, double-click to open` : (k.path || k.name) },
        h('span', { class: 'tw', text: k.dir ? '▸' : '' }), h('span', { text: k.icon || '·' }),
        h('span', {}, h('div', { class: 'nm', text: k.name }), bar), h('span', { class: 'sz', text: Z.bytes(k.size) }), h('span', { class: 'pc', text: k.share != null ? Z.pct(k.share) : '' }));
      wrap.append(row);
      if (k.others) return wrap;
      const toggle = async () => {
        inspectNode(k); if (!k.dir) return;
        open = !open; row.firstChild.textContent = open ? '▾' : '▸'; row.setAttribute('aria-expanded', String(open));
        if (!open) { wrap.querySelector('.tkids')?.remove(); return; }
        const n = await loadNode(k.id, 1); wrap.append(h('div', { class: 'tkids' }, ...treeRows(n.children)));
      };
      row.addEventListener('click', toggle);
      row.addEventListener('dblclick', () => k.dir && openFolder(k.id));
      row.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); if (k.dir) openFolder(k.id); else inspectNode(k); } else if (e.key === ' ') { e.preventDefault(); toggle(); } });
      return wrap;
    });
  }
  function inspectNode(k) {
    const el = Z.$('#insp'); if (!el) return;
    el.replaceChildren(
      h('div', { class: 'row gap' }, h('span', { class: 'wl', text: 'WHAT' }), h('strong', { class: 'grow', text: `${k.icon || ''} ${k.name}` }), h('span', { class: 'chip static', text: k.cat })),
      h('div', { class: 'small', text: `${Z.bytes(k.size)}${k.share != null ? ' · ' + Z.pct(k.share) + ' of parent' : ''} · ${k.dir ? Z.num(k.files) + ' files' : 'file'}${k.mtime ? ' · modified ' + new Date(k.mtime * 1000).toLocaleDateString('en-GB') : ''}` }),
      ...(k.path ? [h('div', { class: 'row gap' }, h('span', { class: 'wl', text: 'WHERE' }), h('span', { class: 'mono muted small', text: k.path }))] : []),
      h('div', { class: 'row gap' },
        k.dir ? h('button', { class: 'btn primary', text: 'Open', onclick: () => openFolder(k.id) }) : null,
        !k.dir && /\.(md|markdown|txt)$/i.test(k.name) ? h('button', { class: 'btn', text: 'Open in Docs', onclick: () => { DOC.file = k.id; Z.go('docs'); } }) : null,
        h('button', { class: 'btn ghost', text: 'Close', onclick: () => el.classList.add('hidden') })));
    el.classList.remove('hidden');
  }

  // ── Rows: an in-place expandable tree ──
  // Flattens the visible tree: [{ k, depth, last: [bool per level] }].
  function visibleRows(kids, open, cache, depth = 0, guides = []) {
    return kids.flatMap((k, i) => {
      const last = i === kids.length - 1, g = [...guides, last];
      const self = { k, depth, guides: g };
      const sub = k.dir && open.has(k.id) ? cache.get(k.id) : null;
      return sub ? [self, ...visibleRows(sub, open, cache, depth + 1, g)] : [self];
    });
  }
  async function ensureKids(ids, cache) {
    const need = ids.filter((id) => !cache.has(id));
    const got = await Promise.all(need.map((id) => loadNode(id, 1).catch(() => null)));
    need.forEach((id, i) => { if (got[i]) cache.set(id, got[i].children || []); });
  }
  function rowEl(r, cfg, kinds, nowSec, focused, open) {
    const { k, depth } = r;
    const bar = h('i', { class: `fr-bar k-${kindOf(k, kinds)}` }); bar.style.width = Math.max(0.5, (k.share || 0) * 100) + '%';
    const indent = h('span', { class: 'fr-ind' }); indent.style.width = depth * cfg.indentPx + 'px';
    const el = h('div', { class: 'fr-row' + (focused ? ' focus' : '') + (k.others ? ' others' : ''), role: 'treeitem', 'aria-level': String(depth + 1), 'aria-expanded': k.dir && !k.others ? String(open) : null, 'aria-selected': String(focused), 'data-id': String(k.id), title: k.path || k.name },
      h('span', { class: 'fr-name' }, indent,
        h('button', { class: 'fr-caret', type: 'button', tabindex: -1, text: k.dir && !k.others ? (open ? '▾' : '▸') : '', 'aria-label': open ? 'Collapse' : 'Expand' }),
        h('span', { class: 'fr-ic', text: k.icon || '·' }),
        h('span', { class: 'fr-nm', text: k.name })),
      h('span', { class: 'fr-track' }, bar),
      h('span', { class: 'fr-pc', text: k.share != null ? Z.pct(k.share) : '' }),
      h('span', { class: 'fr-sz', text: Z.bytes(k.size) }),
      h('span', { class: 'fr-ct', text: countLabel(k) }),
      h('span', { class: 'fr-mt', text: ago(k.mtime, nowSec, cfg.maxAgeUnits) }));
    el.style.setProperty('--d', depth);
    return el;
  }
  async function rowsView(host, n, ex, cfg, kinds) {
    if (!host) return;
    await ensureKids([...ex.open], ex.kids);
    const list = visibleRows(n.children, ex.open, ex.kids);
    if (!list.some((r) => r.k.id === ex.focus)) ex.focus = list.length ? list[0].k.id : null;
    const nowSec = Date.now() / 1000;
    const body = h('div', { class: 'fr-body', role: 'tree', tabindex: 0, 'aria-label': `Contents of ${n.name}` },
      ...list.map((r) => rowEl(r, cfg, kinds, nowSec, r.k.id === ex.focus, r.k.dir && ex.open.has(r.k.id))));
    const head = h('div', { class: 'fr-head' }, h('span', { text: 'Name' }), h('span', { text: 'Share of parent' }), h('span'), h('span', { class: 'r', text: 'Size' }), h('span', { class: 'r', text: 'Items' }), h('span', { class: 'r', text: 'Modified' }));
    host.replaceChildren(head, n.children.length ? body : Z.empty(n.scanned ? 'Empty folder.' : 'Scanning…'));
    const byId = (id) => list.find((r) => String(r.k.id) === String(id));
    const rerender = () => rowsView(host, n, ex, cfg, kinds).then(() => host.querySelector('.fr-body')?.focus({ preventScroll: true }));
    const toggle = (k, want) => {
      if (!k.dir || k.others) return false;
      const isOpen = ex.open.has(k.id), next = want == null ? !isOpen : want;
      if (next === isOpen) return false;
      if (next) ex.open.add(k.id); else ex.open.delete(k.id);
      saveOpen(cfg.openKey, ex.open); return true;
    };
    body.addEventListener('click', (e) => {
      const row = e.target.closest('.fr-row'); if (!row) return;
      const r = byId(row.dataset.id); if (!r) return;
      ex.focus = r.k.id;
      if (e.target.closest('.fr-caret') || r.k.dir) { if (toggle(r.k)) return rerender(); }
      for (const x of body.querySelectorAll('.fr-row.focus')) x.classList.remove('focus');
      row.classList.add('focus'); body.focus({ preventScroll: true });
    });
    body.addEventListener('dblclick', (e) => {
      const r = byId(e.target.closest('.fr-row')?.dataset.id); if (!r || r.k.others) return;
      if (r.k.dir) openFolder(r.k.id); else inspectNode(r.k);
    });
    body.addEventListener('keydown', (e) => {
      const i = list.findIndex((r) => r.k.id === ex.focus); if (i < 0) return;
      const r = list[i], move = (j) => { ex.focus = list[Math.max(0, Math.min(list.length - 1, j))].k.id; rerender(); };
      if (e.key === 'ArrowDown') move(i + 1);
      else if (e.key === 'ArrowUp') move(i - 1);
      else if (e.key === 'ArrowRight') { if (!toggle(r.k, true)) move(i + 1); else rerender(); }
      else if (e.key === 'ArrowLeft') {
        if (toggle(r.k, false)) rerender();
        else { const p = list.slice(0, i).reverse().find((x) => x.depth === r.depth - 1); if (p) { ex.focus = p.k.id; rerender(); } }
      } else if (e.key === 'Enter') { if (r.k.dir && !r.k.others) openFolder(r.k.id); else inspectNode(r.k); }
      else if (e.key === ' ') { inspectNode(r.k); }
      else return;
      e.preventDefault();
    });
    host.querySelector('.fr-row.focus')?.scrollIntoView({ block: 'nearest' });
  }

  // ── Sunburst ──
  function arcPath(c, a0, a1, r0, r1) {
    if (a1 - a0 >= Math.PI * 2 - 1e-6) a1 = a0 + Math.PI * 2 - 1e-4;
    const lg = a1 - a0 > Math.PI ? 1 : 0, p = (r, a) => `${(c + r * Math.sin(a)).toFixed(2)} ${(c - r * Math.cos(a)).toFixed(2)}`;
    return `M${p(r1, a0)} A${r1} ${r1} 0 ${lg} 1 ${p(r1, a1)} L${p(r0, a1)} A${r0} ${r0} 0 ${lg} 0 ${p(r0, a0)}Z`;
  }
  // Lay children along [a0,a1] by size; drops slivers below minShare (except "others").
  function layout(kids, a0, a1, minShare) {
    const total = kids.reduce((s, k) => s + (k.size || 0), 0) || 1;
    const out = []; let a = a0;
    for (const k of kids) {
      const f = (k.size || 0) / total;
      if (f < minShare && !k.others) continue;
      const b = Math.min(a + Math.max(minShare, f) * (a1 - a0), a1);
      out.push({ k, a0: a, a1: b }); a = b;
    }
    return out;
  }
  // Text that fits along an arc at radius r, or '' when too little room.
  function fitLabel(name, a0, a1, r, cfg) {
    const chars = Math.floor(((a1 - a0) * r - 8) / cfg.charPx);
    return chars < cfg.minChars ? '' : clip(name, chars);
  }
  // One gradient per kind (and per shade for kinds that have shades).
  const gradSpecs = (kinds) => kinds.flatMap((k) => (k.shades ? k.shades.map((st, i) => ({ id: `sg-${k.id}-${i}`, stops: st })) : [{ id: `sg-${k.id}`, stops: k.stops }]));
  const fillFor = (kindId, i, kinds) => { const k = kinds.find((x) => x.id === kindId); return k && k.shades ? `url(#sg-${k.id}-${i % k.shades.length})` : `url(#sg-${kindId})`; };
  function gradientDefs(kinds, c, rOuter) {
    return h('svg:defs', {}, ...gradSpecs(kinds).map((g) => h('svg:radialGradient', { id: g.id, gradientUnits: 'userSpaceOnUse', cx: c, cy: c, r: rOuter },
      h('svg:stop', { offset: '25%', 'stop-color': g.stops[0] }), h('svg:stop', { offset: '100%', 'stop-color': g.stops[1] }))));
  }
  function arcLabel(text, a0, a1, r, c, cls) {
    const m = (a0 + a1) / 2;
    return h('svg:text', { x: (c + r * Math.sin(m)).toFixed(1), y: (c - r * Math.cos(m)).toFixed(1), 'text-anchor': 'middle', 'dominant-baseline': 'central', class: cls, text });
  }
  function legend(kinds, present) {
    return h('div', { class: 'sun-legend', role: 'list', 'aria-label': 'Colour by kind' },
      ...kinds.filter((k) => present.has(k.id)).map((k) => {
        const sw = h('i', { class: 'sw' }); sw.style.background = `radial-gradient(circle at 30% 30%, ${k.stops[0]}, ${k.stops[1]})`;
        return h('span', { class: 'sun-lg', role: 'listitem' }, sw, k.label);
      }));
  }
  function sunburst(host, n, cfg, kinds, onOpen, onInspect) {
    if (!host) return;
    const { size: S, r0, r1, r2, gap } = cfg, C = S / 2;
    const svg = h('svg:svg', { class: 'sun', viewBox: `0 0 ${S} ${S}`, role: 'img', 'aria-label': `Storage of ${n.name}` });
    const gArcs = h('svg:g', { class: 'arcs' }), gText = h('svg:g', { class: 'labels' });
    const present = new Set();
    const tip = (k) => `${k.icon || ''} ${k.name} — ${Z.bytes(k.size)}${k.share != null ? ' · ' + Z.pct(k.share) : ''}`;
    const hide = () => Z.$('#tip')?.classList.add('hidden');
    const seg = (k, a0, a1, ra, rb, grp, idx) => {
      const kind = kindOf(k, kinds); present.add(kind);
      const p = h('svg:path', { d: arcPath(C, a0, a1, ra, rb), fill: fillFor(kind, idx, kinds), class: 'arc' + (k.others ? ' others' : ''), 'data-g': String(grp), 'data-c': 'Files/Arc' });
      Z.tip(p, tip(k));
      if (!k.others) p.addEventListener('click', () => { hide(); if (k.dir) onOpen(k.id); else onInspect(k); });
      return p;
    };
    layout(n.children, 0, Math.PI * 2, cfg.minShare).forEach(({ k, a0, a1 }, i) => {
      gArcs.append(seg(k, a0, a1, r0, r1, i, i));
      const t = fitLabel(k.name, a0, a1, (r0 + r1) / 2, cfg); if (t) gText.append(arcLabel(t, a0, a1, (r0 + r1) / 2, C, 'l1'));
      if (!k.children || !k.size) return;
      layout(k.children, a0, a1, 0).forEach((c, j) => {
        if (c.a1 - c.a0 < cfg.minOuter) return;
        gArcs.append(seg(c.k, c.a0, c.a1, r1 + gap, r2, i, i + j + 1));
        const t2 = fitLabel(c.k.name, c.a0, c.a1, (r1 + gap + r2) / 2, cfg); if (t2 && c.a1 - c.a0 > 0.18) gText.append(arcLabel(t2, c.a0, c.a1, (r1 + gap + r2) / 2, C, 'l2'));
      });
    });
    // Hover lights one whole branch (inner arc + its children).
    gArcs.addEventListener('mouseover', (e) => { const g = e.target.dataset?.g; if (g == null) return; svg.classList.add('hl'); for (const p of gArcs.children) p.classList.toggle('on', p.dataset.g === g); });
    gArcs.addEventListener('mouseleave', () => svg.classList.remove('hl'));
    const up = n.chain.length > 1 ? n.chain[n.chain.length - 2].id : null;
    const center = h('svg:circle', { cx: C, cy: C, r: r0 - 6, class: 'center' + (up != null ? ' can-up' : ''), 'data-c': 'Files/Center' });
    center.addEventListener('click', () => up != null && onOpen(up));
    if (up != null) Z.tip(center, `Up to ${n.chain[n.chain.length - 2].name}`);
    svg.append(gradientDefs(kinds, C, r2), gArcs, center, gText,
      h('svg:text', { x: C, y: C - 9, 'text-anchor': 'middle', class: 'big', text: clip(n.name, cfg.centerChars) }),
      h('svg:text', { x: C, y: C + 11, 'text-anchor': 'middle', class: 'sub', text: Z.bytes(n.size) }),
      up != null ? h('svg:text', { x: C, y: C + 29, 'text-anchor': 'middle', class: 'up', text: '↑ up' }) : '');
    if (!n.children.length) svg.append(h('svg:text', { x: C, y: C + r1, 'text-anchor': 'middle', text: n.scanned ? 'empty folder' : 'scanning…' }));
    host.replaceChildren(svg, legend(kinds, present));
  }

  // Left stage: rows, the SVG sunburst, or one native view through Z.SceneWidget.
  function paintStage() {
    const st = Z.$('#files-stage'); if (!st) return;
    const m = FMODES.find((x) => x.id === EX.mode) || FMODES[0];
    for (const b of Z.$$('#files-modes [data-mode]')) b.setAttribute('aria-pressed', String(b.dataset.mode === m.id));
    Z.$('#map-title').replaceChildren(...qhead('WHERE', m.title, m.explain));
    Z.$('#files-split')?.classList.toggle('files-wide', m.id === 'rows');
    const note = Z.$('#files-note');
    if (!m.native) {
      if (fscene) { fscene.destroy(); fscene = null; }
      st.replaceChildren(m.id === 'rows' ? h('div', { class: 'frows', id: 'frows' }) : h('div', { class: 'sun-wrap', id: 'sun' }));
      if (EX.node) paintNode(EX.node);
      note.classList.add('hidden');
      return;
    }
    if (!fscene) {
      const host = h('div', { class: 'sw-host' });
      st.replaceChildren(host);
      fscene = new Z.SceneWidget(host, { wid: 'files', view: m.id, interactive: true, fps: 'auto' });
      if (EX.node) syncNative(EX.node);
    } else fscene.setView(m.id);
    note.replaceChildren(h('span', { class: 'wl', text: 'NOTE' }), ' The native view keeps its own place: navigate inside it (double-click to open, mouse back button to go up). The tree, search and breadcrumbs move the sunburst and the tree; they do not move the native view yet.',
      h('button', { class: 'chip', type: 'button', text: '◀ Native back', title: 'send “back” to the native view', onclick: () => fscene && fscene.send({ t: 'back' }) }));
    note.classList.remove('hidden');
  }
  function setMode(id) {
    if (id === EX.mode) return;
    EX.mode = id; store.set(MODE_KEY, id);
    Z.track('reach', 'files/' + id);
    paintStage();
  }
  async function search(q) {
    EX.query = q;
    if (!q.trim()) { EX.results = null; return openFolder(EX.id); }
    const t0 = performance.now();
    const r = await Z.api(`/api/search?id=${EX.id}&q=${encodeURIComponent(q)}`);
    Z.track('search', 'files', q.length + ' chars', performance.now() - t0);
    EX.results = r.results; showResults();
  }
  function showResults() {
    if (EX.mode === 'rows') { setMode('sunburst'); }
    Z.$('#tree-title').replaceChildren(h('span', { class: 'wl', text: 'WHAT' }), ` matches — ${EX.results.length} result${EX.results.length === 1 ? '' : 's'} for “${EX.query}”`);
    Z.$('#tree').replaceChildren(...(EX.results.length ? EX.results.map((k) => {
      const row = h('div', { class: 'trow', tabindex: 0, title: k.path }, h('span'), h('span', { text: k.icon }), h('span', {}, h('div', { class: 'nm', text: k.name }), h('div', { class: 'mono muted nm small', text: k.path })), h('span', { class: 'sz', text: Z.bytes(k.size) }), h('span'));
      row.addEventListener('click', () => inspectNode(k)); row.addEventListener('dblclick', () => k.dir && openFolder(k.id));
      row.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); if (k.dir) openFolder(k.id); else inspectNode(k); } });
      return row;
    }) : [Z.empty('No match here. Try kind:doc or a shorter word.')]));
  }
  Z.register('files', {
    title: 'Files',
    async render() {
      if (EX.native == null) EX.native = await probeNative(!!Z.SceneWidget);
      const modesAvail = modesFor(FMODES, EX.native);
      EX.mode = pickMode(modesAvail, EX.mode, DEFAULT_MODE);
      const s = h('input', { type: 'search', placeholder: 'Search · kind:video ext:mov size>1gb mod<7d', value: EX.query, class: 'grow', 'aria-label': 'Search files', 'data-c': 'Files/Search' });
      s.addEventListener('keydown', (e) => { if (e.key === 'Enter') search(s.value); if (e.key === 'Escape') { s.value = ''; search(''); } });
      Z.$('#top-extra').append(h('div', { id: 'crumbs', class: 'crumbs', 'data-c': 'Files/Breadcrumbs' }), s);
      const modes = h('div', { id: 'files-modes', class: 'tabs seg', role: 'group', 'aria-label': 'How to show storage', 'data-c': 'Files/ViewSwitch' },
        ...modesAvail.map((m) => h('button', { class: 'chip', type: 'button', 'data-mode': m.id, 'aria-pressed': String(m.id === EX.mode), title: m.explain, text: `${m.icon} ${m.label}`, onclick: () => setMode(m.id) })));
      Z.$('#view').append(h('div', { class: 'split files-split', id: 'files-split' },
        h('section', { class: 'panel plane files-map', 'data-c': 'Panel/Files/Map' },
          h('div', { class: 'files-map-head' }, modes, h('div', { id: 'map-title' })),
          h('div', { id: 'files-stage', class: 'files-stage' }),
          h('p', { id: 'files-note', class: 'files-note small hidden' }),
          h('div', { id: 'insp', class: 'inspector card hidden', 'data-c': 'Files/Inspector' })),
        h('section', { class: 'panel well files-side', 'data-c': 'Files/Tree' }, h('h2', { id: 'tree-title', class: 'qhead', text: 'Hierarchy' }), h('div', { class: 'scroll tree', id: 'tree', role: 'tree' }))));
      paintStage();
      if (EX.results) { const n = EX.node = await loadNode(EX.id); crumbs(n); paintNode(n); return showResults(); }
      await openFolder(EX.id, false);
    },
    leave() { if (fscene) fscene.destroy(); fscene = null; },
  });

  // ═════════════════════════════ DOCS ═════════════════════════════
  const DOC = { files: null, file: null, mode: 'rows', secs: null };
  function mdBlocks(src) {
    const lines = src.replace(/\r/g, '').split('\n');
    const secs = []; let cur = { level: 0, title: '', nodes: [] }, list = null, code = null, table = null;
    const inline = (s, el) => {
      const re = /(`[^`]+`|\*\*[^*]+\*\*|\[[^\]]+\]\([^)]+\))/g; let last = 0, m;
      while ((m = re.exec(s))) {
        if (m.index > last) el.append(s.slice(last, m.index));
        const t = m[0];
        el.append(t[0] === '`' ? h('code', { text: t.slice(1, -1) }) : t[0] === '*' ? h('strong', { text: t.slice(2, -2) }) : h('span', { class: 'link', text: t.slice(1, t.indexOf(']')) }));
        last = m.index + t.length;
      }
      el.append(s.slice(last)); return el;
    };
    const flush = () => { list = null; table = null; };
    for (const ln of lines) {
      if (code) { if (ln.startsWith('```')) { cur.nodes.push(code); code = null; } else code.textContent += ln + '\n'; continue; }
      if (ln.startsWith('```')) { flush(); code = h('pre'); continue; }
      const hd = /^(#{1,4})\s+(.*)/.exec(ln);
      if (hd) { flush(); if (cur.title || cur.nodes.length) secs.push(cur); cur = { level: hd[1].length, title: hd[2], nodes: [] }; continue; }
      if (/^\s*[-*]\s+/.test(ln)) { if (!list) { list = h('ul'); cur.nodes.push(list); } list.append(inline(ln.replace(/^\s*[-*]\s+/, ''), h('li'))); continue; }
      if (/^\|.*\|\s*$/.test(ln)) { if (/^\|[\s:|-]+\|\s*$/.test(ln)) continue; if (!table) { table = h('table'); cur.nodes.push(table); } table.append(h('tr', {}, ...ln.trim().slice(1, -1).split('|').map((c) => inline(c.trim(), h('td'))))); continue; }
      if (!ln.trim()) { flush(); continue; }
      flush(); cur.nodes.push(inline(ln, h('p')));
    }
    if (cur.title || cur.nodes.length) secs.push(cur);
    return secs;
  }
  const blockEl = (key, node, title, level) => { const el = h('div', { class: 'blk card flip', 'data-k': key, 'data-c': 'Docs/Block' }); if (title) el.append(h(level <= 2 ? 'h3' : 'h4', { text: title })); if (node) el.append(node.cloneNode(true)); return el; };
  function paintDocs() {
    const host = Z.$('#blocks'); if (!host || !DOC.secs) return;
    host.className = 'blocks ' + DOC.mode;
    if (DOC.mode === 'rows') { host.replaceChildren(...DOC.secs.flatMap((s, i) => [...(s.title ? [blockEl(`h${i}`, null, s.title, s.level)] : []), ...s.nodes.map((n, j) => blockEl(`b${i}.${j}`, n))])); return; }
    const cols = []; let col = null;
    DOC.secs.forEach((s, i) => {
      if (!col || s.level <= 2) { col = { title: s.level <= 2 ? s.title : 'Intro', key: `h${i}`, cards: [] }; cols.push(col); } else if (s.title) col.cards.push(blockEl(`h${i}`, null, s.title, s.level));
      s.nodes.forEach((n, j) => col.cards.push(blockEl(`b${i}.${j}`, n)));
    });
    host.replaceChildren(...cols.map((c) => h('div', { class: 'col well', 'data-c': 'Docs/Column' }, h('h3', { class: 'flip', 'data-k': c.key, text: c.title }), ...c.cards)));
  }
  function flipDocs() {
    const host = Z.$('#blocks');
    const first = new Map([...host.querySelectorAll('[data-k]')].map((e) => [e.dataset.k, e.getBoundingClientRect()]));
    DOC.mode = DOC.mode === 'rows' ? 'board' : 'rows';
    const t = Z.$('#docs-mode'); t.textContent = DOC.mode === 'rows' ? '⇄ Board' : '⇅ Rows'; t.setAttribute('aria-pressed', String(DOC.mode === 'board'));
    Z.track('reach', 'docs/' + DOC.mode); paintDocs();
    if (Z.reducedMotion()) return;
    for (const el of host.querySelectorAll('[data-k]')) { const f = first.get(el.dataset.k); if (!f) continue; const l = el.getBoundingClientRect(); el.style.transition = 'none'; el.style.transform = `translate3d(${f.left - l.left}px, ${f.top - l.top}px, 0)`; }
    requestAnimationFrame(() => requestAnimationFrame(() => { for (const el of host.querySelectorAll('[data-k]')) { el.style.transition = ''; el.style.transform = 'translate3d(0,0,0)'; } }));
  }
  async function openDoc(id, user = true) {
    DOC.file = id; if (user) Z.track('reach', 'docs/file');
    for (const b of Z.$$('#md-list .md-file')) b.setAttribute('aria-current', String(Number(b.dataset.id) === id));
    const f = await Z.api('/api/file?id=' + id);
    DOC.secs = mdBlocks(f.text);
    Z.$('#doc-title').textContent = `${f.name} — ${DOC.secs.length} sections`;
    Z.$('#doc-path').textContent = f.path;
    paintDocs();
  }
  Z.register('docs', {
    title: 'Docs',
    async render() {
      const toggle = h('button', { class: 'chip', id: 'docs-mode', 'aria-pressed': String(DOC.mode === 'board'), text: DOC.mode === 'rows' ? '⇄ Board' : '⇅ Rows', title: 'Rows: read top to bottom · Board: one column per ## section', 'data-c': 'Docs/Toggle', onclick: flipDocs });
      Z.$('#top-extra').append(h('span', { class: 'grow' }), toggle);
      Z.$('#view').append(h('div', { class: 'docs' },
        h('section', { class: 'panel well md-files', 'data-c': 'Docs/Files' }, ...qhead('WHAT', 'Markdown files (newest first)'), h('div', { class: 'scroll md-list', id: 'md-list' }, Z.empty('searching…'))),
        h('section', { class: 'panel plane', 'data-c': 'Docs/Document' }, h('h2', { id: 'doc-title', text: 'Pick a file' }), h('div', { id: 'doc-path', class: 'mono small muted' }), h('div', { class: 'scroll grow' }, h('div', { id: 'blocks', class: 'blocks ' + DOC.mode })))));
      if (!DOC.files) DOC.files = (await Z.api('/api/search?id=0&q=' + encodeURIComponent('ext:md'))).results.sort((a, b) => b.mtime - a.mtime).slice(0, 80);
      Z.$('#md-list').replaceChildren(...(DOC.files.length ? DOC.files.map((f) => h('button', { class: 'md-file card', type: 'button', 'data-id': f.id, 'aria-current': String(f.id === DOC.file), title: f.path, onclick: () => openDoc(f.id) }, h('div', { text: f.name }), h('div', { class: 'p small muted', text: f.path }))) : [Z.empty('No .md files indexed yet.')]));
      if (DOC.file != null) openDoc(DOC.file, false); else if (DOC.files[0]) openDoc(DOC.files[0].id, false);
    },
  });

  // ═════════════════════════════ TELEMETRY ═════════════════════════════
  // Each panel names the question it answers and how the number is made.
  const kpi = (q, v, l, cls = '') => h('div', { class: 'kpi plane' }, h('span', { class: 'wl', text: q }), h('div', { class: 'v ' + cls, text: v }), h('div', { class: 'l', text: l }));
  const KIND_MEANING = {
    click: 'a mouse click anywhere (selector + component recorded)',
    reach: 'the user arrived at a place (view, tab, folder, native view)',
    api: 'a request to the core and how long it took',
    search: 'a Files search and its duration',
  };
  const verdict = (pass) => h('span', { class: 'st ' + (pass ? 'st-ok' : 'st-error'), text: pass ? '✓ pass' : '✕ over budget' });
  Z.register('telemetry', {
    title: 'Telemetry',
    async render() {
      await Z.flushTelemetry();
      const [t, m] = await Promise.all([Z.api('/api/telemetry'), Z.api('/api/mesh?after=0')]);
      const s = Z.state || await Z.refreshState(), budget = s.root.click_budget;
      const reach = [...t.reach].sort((a, b) => (b.min_depth > budget) - (a.min_depth > budget) || b.min_depth - a.min_depth || b.count - a.count);
      const maxDepth = reach.reduce((a, r) => Math.max(a, r.min_depth), 0);
      const passing = reach.filter((r) => r.min_depth <= budget).length;
      const byDay = new Map();
      for (const e of m.events) { const n = e.payload && Number(e.payload.tokens); if (n > 0) { const d = e.timestamp.slice(0, 10); byDay.set(d, (byDay.get(d) || 0) + n); } }
      const now = new Date(), y = now.getFullYear(), mo = now.getMonth(), days = new Date(y, mo + 1, 0).getDate(), lead = (new Date(y, mo, 1).getDay() + 6) % 7;
      const mk = `${y}-${String(mo + 1).padStart(2, '0')}`;
      const monthTotal = [...byDay].filter(([d]) => d.startsWith(mk)).reduce((a, [, n]) => a + n, 0);
      const cells = [...'MTWTFSS'].map((c) => h('div', { class: 'muted small cal-h', text: c }));
      for (let i = 0; i < lead; i++) cells.push(h('div'));
      for (let d = 1; d <= days; d++) {
        const key = `${mk}-${String(d).padStart(2, '0')}`, n = byDay.get(key) || 0, f = n / s.root.token_budget_daily;
        const meter = h('i'); meter.style.width = Math.min(100, f * 100) + '%';
        cells.push(h('div', { class: 'd card' + (d === now.getDate() ? ' today' : ''), title: `${key}: ${Z.num(n)} tokens · ${Z.pct(f)} of the daily budget` }, h('div', { class: 'n', text: d }), h('div', { class: 't ' + (f > 1 ? 'warn-text' : n ? 'ok-text' : 'muted'), text: n ? Z.num(n) : '·' }), h('div', { class: 'meter' + (f > 0.8 ? ' warn' : '') }, meter)));
      }
      const auditTable = h('table', { class: 'grid hover-rows', 'data-c': 'Telemetry/Reach' },
        h('tr', {}, h('th', { text: 'destination (where the user arrived)' }), h('th', { text: 'fewest clicks' }), h('th', { text: 'budget' }), h('th', { text: 'verdict' }), h('th', { text: 'visits' })),
        ...(reach.length ? reach.map((r) => h('tr', { class: r.min_depth > budget ? 'st-row-error' : '' }, h('td', { class: 'mono', text: r.path }), h('td', { class: 'mono ' + (r.min_depth > budget ? 'warn-text' : ''), text: r.min_depth }), h('td', { class: 'mono muted', text: `≤ ${budget}` }), h('td', {}, verdict(r.min_depth <= budget)), h('td', { class: 'mono', text: Z.num(r.count) })))
          : [h('tr', {}, h('td', { colspan: 5, class: 'muted', text: 'No destinations reached yet — click around, then reopen Telemetry.' }))]));
      const kindTable = h('table', { class: 'grid hover-rows', 'data-c': 'Telemetry/Kinds' },
        h('tr', {}, h('th', { text: 'kind' }), h('th', { text: 'what it means' }), h('th', { text: 'count' }), h('th', { text: 'avg ms' })),
        ...t.kinds.map((k) => h('tr', {}, h('td', { class: 'mono', text: k.kind }), h('td', { class: 'muted', text: KIND_MEANING[k.kind] || '—' }), h('td', { class: 'mono', text: Z.num(k.count) }), h('td', { class: 'mono', text: k.avg_ms.toFixed(1) }))));
      Z.$('#view').append(h('div', { class: 'scroll stack tele' },
        h('p', { class: 'tele-intro muted small', text: 'This screen measures the interface itself: how many clicks each place costs from the rail, what kinds of interactions happen and how fast, and when AI tokens were spent. Everything is recorded locally by core.js and served by /api/telemetry.' }),
        h('div', { class: 'kpis' },
          kpi('HOW MUCH', Z.num(t.total), 'interactions recorded (clicks, arrivals, API calls)'),
          kpi('HOW DEEP', `${maxDepth} / ${budget}`, `worst destination, clicks from the rail · ${passing}/${reach.length} within budget`, maxDepth > budget ? 'warn-text' : 'ok-text'),
          kpi('WHAT', Z.num(m.last_seq), 'swarm events in the mesh log'),
          kpi('HOW MUCH', Z.num(monthTotal), `tokens this month / budget ${Z.num(s.root.token_budget_monthly)}`, monthTotal > s.root.token_budget_monthly ? 'warn-text' : '')),
        h('div', { class: 'split' },
          h('section', { class: 'panel well tele-panel', 'data-c': 'Panel/Telemetry/Audit' },
            ...qhead('HOW DEEP', `3-click audit — ${passing} of ${reach.length} places pass`, `Each row is a place the user reached. “Fewest clicks” counts clicks since the last rail button (1 = the rail itself). Budget: ${budget} clicks (root state). Over-budget places are listed first.`),
            h('div', { class: 'scroll' }, auditTable)),
          h('section', { class: 'panel plane tele-panel', 'data-c': 'Panel/Telemetry/Tokens' },
            ...qhead('WHEN', 'Token calendar · ' + now.toLocaleString('en', { month: 'long', year: 'numeric' }), `Tokens per day, summed from swarm events whose payload carries “tokens”. The bar under each day fills toward the daily budget (${Z.num(s.root.token_budget_daily)}); amber past 80 %. Empty until an agent reports usage.`),
            h('div', { class: 'cal' }, ...cells))),
        h('section', { class: 'panel plane tele-panel', 'data-c': 'Panel/Telemetry/Kinds' },
          ...qhead('WHAT', 'Interaction kinds — what the UI recorded, and how fast', 'Average milliseconds are measured in the browser (API round-trip, search time); clicks and arrivals record 0 ms.'),
          kindTable)));
    },
  });
})();
