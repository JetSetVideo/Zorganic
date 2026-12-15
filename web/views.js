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
    { id: 'mixed', label: 'Mixed', stops: ['#D9D3C4', '#8C8574'], cats: ['mixed'] },
    { id: 'other', label: 'Other', stops: ['#C5CCD6', '#7A8596'], cats: [] },
  ];
  // Code folders take their language hue instead of the generic code blue.
  const LANGS = {
    Rust: ['#F3A27A', '#B6532A'], TypeScript: ['#8EB8F5', '#2F6CC4'], JavaScript: ['#F4E27A', '#B59A16'],
    Python: ['#9BC7E8', '#3A76A8'], Go: ['#8FE0EC', '#1D93A8'], Swift: ['#F7A58A', '#D04A2A'], 'C/C++': ['#A9B5D9', '#55648F'],
    JVM: ['#E8B48A', '#A45E2C'], Ruby: ['#EE8F8F', '#AF2B2B'], Shell: ['#B7E39A', '#5A9A34'], Web: ['#F0A6D6', '#B0458C'],
  };
  // Age fade: recent folders vivid, old ones desaturated. [max age s, saturate, opacity].
  const AGE = [[7 * 86400, 1, 1], [60 * 86400, 0.8, 0.95], [365 * 86400, 0.5, 0.85], [Infinity, 0.22, 0.75]];
  const AGE_CLASS = [[7 * 86400, 'age-new'], [60 * 86400, 'age-mid'], [365 * 86400, 'age-old'], [Infinity, 'age-dead']];
  // Storage roots by name → icon (computer, home, cloud, drive).
  const ROOT_ICONS = [[/onedrive|icloud|dropbox|drive\b(?!.*ssd)|cloud|gdrive/i, '☁️'], [/home/i, '🏠'], [/maxpc|desktop|computer/i, '🖥️'], [/ssd|disk|volume|drive|hdd|usb/i, '💽']];
  const SUN = { size: 560, r0: 84, r1: 178, gap: 3, r2: 262, minShare: 0.004, minOuter: 0.012, fontPx: 11, charPx: 6.4, minChars: 4, centerChars: 16 };
  const ROWS = { openKey: ROWS_OPEN_KEY, indentPx: 18, maxAgeUnits: [[31536000, 'y'], [2592000, 'mo'], [604800, 'w'], [86400, 'd'], [3600, 'h'], [60, 'm']] };

  const EX = { id: 0, node: null, query: '', results: null, mode: store.get(MODE_KEY, DEFAULT_MODE), native: null, kids: new Map(), open: loadOpen(ROWS_OPEN_KEY), focus: null };
  let fscene = null;
  const loadNode = (id, depth = 2) => Z.api(`/api/node?id=${id}&depth=${depth}`);

  // ── small pure helpers ──
  function loadOpen(key) { try { return new Set(JSON.parse(sessionStorage.getItem(key) || '[]')); } catch (e) { return new Set(); } }
  function saveOpen(key, set) { try { sessionStorage.setItem(key, JSON.stringify([...set])); } catch (e) { /* storage disabled */ } }
  // A folder is drawn as what it mostly contains (backend `kind`), files by their own category.
  const kindOf = (node, kinds) => { const c = node.dir && node.kind ? node.kind : node.cat; return (kinds.find((k) => k.cats.includes(c)) || kinds[kinds.length - 1]).id; };
  const kindLabel = (node, kinds) => { const k = kinds.find((x) => x.id === kindOf(node, kinds)); return node.lang && k.id === 'code' ? node.lang : k.label; };
  const lastUsed = (k) => Math.max(k.newest || 0, k.mtime || 0);
  const ageRow = (mtime, nowSec, table) => table.find((r) => nowSec - mtime <= r[0]);
  const rootIcon = (k, table) => (k.cat === 'storage' || k.cat === 'cloud' ? (table.find(([re]) => re.test(k.name)) || [0, k.icon])[1] : k.icon);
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
      const bar = h('div', { class: 'bar' }); bar.style.width = Math.max(1, (k.share || 0) * 100) + '%'; bar.classList.add('k-' + kindOf(k, KINDS));
      const row = h('div', { class: 'trow', role: 'treeitem', tabindex: 0, 'aria-expanded': k.dir ? 'false' : null, title: k.dir ? `${k.path || k.name} — click to expand, double-click to open` : (k.path || k.name) },
        h('span', { class: 'tw', text: k.dir ? '▸' : '' }), h('span', { text: rootIcon(k, ROOT_ICONS) || '·' }),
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
    const kind = kindOf(k, kinds), used = lastUsed(k);
    const bar = h('i', { class: `fr-bar k-${kind}` }); bar.style.width = Math.max(0.5, (k.share || 0) * 100) + '%';
    const indent = h('span', { class: 'fr-ind' }); indent.style.width = depth * cfg.indentPx + 'px';
    const el = h('div', { class: 'fr-row' + (focused ? ' focus' : '') + (k.others ? ' others' : ''), role: 'treeitem', 'aria-level': String(depth + 1), 'aria-expanded': k.dir && !k.others ? String(open) : null, 'aria-selected': String(focused), 'data-id': String(k.id), title: k.path || k.name },
      h('span', { class: 'fr-name' }, indent,
        h('button', { class: 'fr-caret', type: 'button', tabindex: -1, text: k.dir && !k.others ? (open ? '▾' : '▸') : '', 'aria-label': open ? 'Collapse' : 'Expand' }),
        h('span', { class: 'fr-ic', text: rootIcon(k, ROOT_ICONS) || '·' }),
        h('span', { class: 'fr-nm', text: k.name })),
      h('span', { class: `fr-kind k-${kind}`, text: k.others ? '' : kindLabel(k, kinds) }),
      h('span', { class: 'fr-sz', text: Z.bytes(k.size) }),
      h('span', { class: 'fr-share' }, h('span', { class: 'fr-track' }, bar), h('span', { class: 'fr-pc', text: k.share != null ? Z.pct(k.share) : '' })),
      h('span', { class: 'fr-ct', text: countLabel(k) }),
      h('span', { class: 'fr-mt ' + (used ? ageRow(used, nowSec, AGE_CLASS)[1] : ''), text: ago(used, nowSec, cfg.maxAgeUnits) }));
    if (k.lang && kind === 'code' && LANGS[k.lang]) el.children[1].style.background = LANGS[k.lang][1];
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
    const head = h('div', { class: 'fr-head' }, h('span', { text: 'Name' }),
      h('span', { text: 'Kind', title: 'What it mostly contains, by bytes (code folders show their main language). Mixed = no kind holds half.' }),
      h('span', { class: 'r', text: 'Size', title: 'Absolute size on disk, including everything inside' }),
      h('span', { text: 'Share of parent', title: 'Fraction of the folder one level up that this item takes' }),
      h('span', { class: 'r', text: 'Items', title: 'Files inside (all levels)' }),
      h('span', { class: 'r', text: 'Last used', title: 'Newest modification anywhere inside. Green < 1 week, grey < 2 months, amber < 1 year, red older' }));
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
  const langId = (l) => 'sg-lang-' + l.replace(/[^a-z]/gi, '');
  const gradSpecs = (kinds, langs) => [...kinds.flatMap((k) => (k.shades ? k.shades.map((st, i) => ({ id: `sg-${k.id}-${i}`, stops: st })) : [{ id: `sg-${k.id}`, stops: k.stops }])),
    ...Object.entries(langs).map(([l, st]) => ({ id: langId(l), stops: st }))];
  const fillFor = (kindId, i, kinds, lang) => { if (kindId === 'code' && lang && LANGS[lang]) return `url(#${langId(lang)})`; const k = kinds.find((x) => x.id === kindId); return k && k.shades ? `url(#sg-${k.id}-${i % k.shades.length})` : `url(#sg-${kindId})`; };
  const ageStyle = (mtime, nowSec, table) => { if (!mtime) return ''; const [, sat, op] = ageRow(mtime, nowSec, table); return `filter:saturate(${sat});opacity:${op}`; };
  function gradientDefs(kinds, c, rOuter) {
    return h('svg:defs', {}, ...gradSpecs(kinds, LANGS).map((g) => h('svg:radialGradient', { id: g.id, gradientUnits: 'userSpaceOnUse', cx: c, cy: c, r: rOuter },
      h('svg:stop', { offset: '25%', 'stop-color': g.stops[0] }), h('svg:stop', { offset: '100%', 'stop-color': g.stops[1] }))));
  }
  function arcLabel(text, a0, a1, r, c, cls) {
    const m = (a0 + a1) / 2;
    return h('svg:text', { x: (c + r * Math.sin(m)).toFixed(1), y: (c - r * Math.cos(m)).toFixed(1), 'text-anchor': 'middle', 'dominant-baseline': 'central', class: cls, text });
  }
  const swatch = (label, stops) => { const sw = h('i', { class: 'sw' }); sw.style.background = `radial-gradient(circle at 30% 30%, ${stops[0]}, ${stops[1]})`; return h('span', { class: 'sun-lg', role: 'listitem' }, sw, label); };
  function legend(kinds, present, langs) {
    return h('div', { class: 'sun-legend', role: 'list', 'aria-label': 'Colour by what a folder mostly contains' },
      ...kinds.filter((k) => present.has(k.id)).map((k) => swatch(k.label, k.stops)),
      ...[...langs].filter((l) => LANGS[l]).map((l) => swatch(l, LANGS[l])),
      h('span', { class: 'sun-lg muted', text: 'faded = not used for a long time' }));
  }
  function sunburst(host, n, cfg, kinds, onOpen, onInspect) {
    if (!host) return;
    const { size: S, r0, r1, r2, gap } = cfg, C = S / 2;
    const svg = h('svg:svg', { class: 'sun', viewBox: `0 0 ${S} ${S}`, role: 'img', 'aria-label': `Storage of ${n.name}` });
    const gArcs = h('svg:g', { class: 'arcs' }), gText = h('svg:g', { class: 'labels' });
    const present = new Set(), langs = new Set();
    const nowSec = Date.now() / 1000;
    const tip = (k) => `${rootIcon(k, ROOT_ICONS) || ''} ${k.name} — ${Z.bytes(k.size)}${k.share != null ? ' · ' + Z.pct(k.share) + ' of parent' : ''} · ${kindLabel(k, kinds)} · last used ${ago(lastUsed(k), nowSec, ROWS.maxAgeUnits)}`;
    const hide = () => Z.$('#tip')?.classList.add('hidden');
    const seg = (k, a0, a1, ra, rb, grp, idx) => {
      const kind = kindOf(k, kinds); present.add(kind); if (kind === 'code' && k.lang) langs.add(k.lang);
      const p = h('svg:path', { d: arcPath(C, a0, a1, ra, rb), fill: fillFor(kind, idx, kinds, k.lang), style: ageStyle(lastUsed(k), nowSec, AGE), class: 'arc' + (k.others ? ' others' : ''), 'data-g': String(grp), 'data-c': 'Files/Arc' });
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
    host.replaceChildren(svg, legend(kinds, present, langs));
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
  const DOC = { files: null, file: null, mode: 'rows', secs: null, q: '', folder: '', sort: 'new' };
  const DOC_CFG = { maxFiles: 400, sorts: [['new', 'Newest'], ['old', 'Oldest'], ['big', 'Largest'], ['name', 'Name']] };
  const DOC_SORT = { new: (a, b) => b.mtime - a.mtime, old: (a, b) => a.mtime - b.mtime, big: (a, b) => b.size - a.size, name: (a, b) => a.name.localeCompare(b.name) };
  // Longest shared directory prefix of all paths ('' when none).
  function commonDir(paths) {
    if (!paths.length) return '';
    let parts = paths[0].split('/').slice(0, -1);
    for (const p of paths) { const q = p.split('/'); let i = 0; while (i < parts.length && parts[i] === q[i]) i++; parts = parts.slice(0, i); }
    return parts.length ? parts.join('/') + '/' : '';
  }
  const relPath = (path, prefix) => path.startsWith(prefix) ? path.slice(prefix.length) : path;
  const topFolder = (rel) => (rel.includes('/') ? rel.split('/')[0] : '(top level)');
  const docFilter = (files, f) => files.filter((x) => (!f.q || (x.name + ' ' + x.path).toLowerCase().includes(f.q.toLowerCase())) && (!f.folder || topFolder(relPath(x.path, f.prefix)) === f.folder)).sort(DOC_SORT[f.sort] || DOC_SORT.new);
  function mdBlocks(src) {
    const lines = src.replace(/\r/g, '').split('\n');
    const secs = []; let cur = { level: 0, title: '', nodes: [] }, list = null, code = null, table = null;
    const inline = (s, el) => {
      const re = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*\s][^*]*\*|\[[^\]]+\]\([^)]+\))/g; let last = 0, m;
      while ((m = re.exec(s))) {
        if (m.index > last) el.append(s.slice(last, m.index));
        const t = m[0];
        el.append(t[0] === '`' ? h('code', { text: t.slice(1, -1) }) : t.startsWith('**') ? h('strong', { text: t.slice(2, -2) }) : t[0] === '*' ? h('em', { text: t.slice(1, -1) }) : h('span', { class: 'link', title: t.slice(t.indexOf('](') + 2, -1), text: t.slice(1, t.indexOf(']')) }));
        last = m.index + t.length;
      }
      el.append(s.slice(last)); return el;
    };
    const flush = () => { list = null; table = null; };
    for (const ln of lines) {
      if (code) { if (ln.startsWith('```')) { cur.nodes.push(code); code = null; } else code.textContent += ln + '\n'; continue; }
      if (ln.startsWith('```')) { flush(); code = h('pre', { class: 'md-code' }); continue; }
      const hd = /^(#{1,4})\s+(.*)/.exec(ln);
      if (hd) { flush(); if (cur.title || cur.nodes.length) secs.push(cur); cur = { level: hd[1].length, title: hd[2], nodes: [] }; continue; }
      if (/^\s*([-*]|\d+[.)])\s+/.test(ln)) { const ord = /^\s*\d/.test(ln); if (!list) { list = h(ord ? 'ol' : 'ul'); cur.nodes.push(list); } list.append(inline(ln.replace(/^\s*([-*]|\d+[.)])\s+/, ''), h('li'))); continue; }
      if (/^>\s?/.test(ln)) { flush(); cur.nodes.push(inline(ln.replace(/^>\s?/, ''), h('blockquote'))); continue; }
      if (/^\s*(---|\*\*\*)\s*$/.test(ln)) { flush(); cur.nodes.push(h('hr')); continue; }
      if (/^\|.*\|\s*$/.test(ln)) { if (/^\|[\s:|-]+\|\s*$/.test(ln)) continue; const head = !table; if (!table) { table = h('table'); cur.nodes.push(table); } table.append(h('tr', {}, ...ln.trim().slice(1, -1).split('|').map((c) => inline(c.trim(), h(head ? 'th' : 'td'))))); continue; }
      if (!ln.trim()) { flush(); continue; }
      flush(); cur.nodes.push(inline(ln, h('p')));
    }
    if (cur.title || cur.nodes.length) secs.push(cur);
    return secs;
  }
  const blockEl = (key, node, title, level) => { const el = h('div', { class: 'blk card flip', 'data-k': key, 'data-c': 'Docs/Block' }); if (title) el.append(h(level <= 2 ? 'h3' : 'h4', { text: title })); if (node) el.append(node.cloneNode(true)); return el; };
  // One clean section: a heading with content folds (<details>), a bare heading stays plain.
  function mdSection(sec) {
    const body = sec.nodes.map((n) => n.cloneNode(true));
    const hd = h('h' + Math.min(6, Math.max(1, sec.level)), { class: 'md-h', text: sec.title });
    if (!sec.title) return h('div', { class: 'md-sec' }, ...body);
    if (!body.length) return h('div', { class: 'md-sec md-l' + sec.level }, hd);
    return h('details', { class: 'md-sec md-l' + sec.level, open: '' }, h('summary', {}, hd), ...body);
  }
  function paintDocs() {
    const host = Z.$('#blocks'); if (!host || !DOC.secs) return;
    host.className = 'blocks ' + DOC.mode;
    if (DOC.mode === 'rows') { host.replaceChildren(...DOC.secs.map(mdSection)); return; }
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
    Z.$('#doc-path').textContent = DOC.prefix ? relPath(f.path, DOC.prefix) : f.path;
    paintDocs();
  }
  function docFilters() {
    const folders = [...new Set(DOC.files.map((f) => topFolder(relPath(f.path, DOC.prefix))))].sort();
    const q = h('input', { type: 'search', placeholder: 'Filter by name…', value: DOC.q, 'aria-label': 'Filter Markdown files by name', 'data-c': 'Docs/Filter' });
    q.addEventListener('input', () => { DOC.q = q.value; paintDocList(); });
    const sel = (opts, val, set, label) => { const el = h('select', { 'aria-label': label }, ...opts.map(([v, t]) => h('option', { value: v, text: t }))); el.value = val; el.addEventListener('change', () => { set(el.value); paintDocList(); }); return el; };
    Z.$('#md-filters').replaceChildren(q,
      sel([['', 'All folders'], ...folders.map((f) => [f, f])], DOC.folder, (v) => { DOC.folder = v; }, 'Folder or project'),
      sel(DOC_CFG.sorts, DOC.sort, (v) => { DOC.sort = v; }, 'Sort'));
    Z.$('#md-prefix').textContent = DOC.prefix ? 'in ' + DOC.prefix : '';
    Z.$('#md-prefix').title = 'Common folder of every file below; rows show the path relative to it';
  }
  function paintDocList() {
    const list = docFilter(DOC.files, { q: DOC.q, folder: DOC.folder, sort: DOC.sort, prefix: DOC.prefix }), nowSec = Date.now() / 1000;
    Z.$('#md-list').replaceChildren(...(list.length ? list.map((f) => h('button', { class: 'md-file', type: 'button', 'data-id': f.id, 'aria-current': String(f.id === DOC.file), title: f.path, onclick: () => openDoc(f.id) },
      h('div', { class: 'md-fn' }, h('span', { text: f.name }), h('span', { class: 'mono small muted', text: `${ago(f.mtime, nowSec, ROWS.maxAgeUnits)} · ${Z.bytes(f.size)}` })),
      h('div', { class: 'p small muted mono', text: relPath(f.path, DOC.prefix) }))) : [Z.empty(DOC.files.length ? 'No file matches the filters.' : 'No .md files indexed yet.')]));
  }
  Z.register('docs', {
    title: 'Docs',
    async render() {
      const toggle = h('button', { class: 'chip', id: 'docs-mode', 'aria-pressed': String(DOC.mode === 'board'), text: DOC.mode === 'rows' ? '⇄ Board' : '⇅ Rows', title: 'Rows: read top to bottom · Board: one column per ## section', 'data-c': 'Docs/Toggle', onclick: flipDocs });
      Z.$('#top-extra').append(h('span', { class: 'grow' }), toggle);
      Z.$('#view').append(h('div', { class: 'docs' },
        h('section', { class: 'panel well md-files', 'data-c': 'Docs/Files' }, ...qhead('WHAT', 'Markdown files'), h('div', { id: 'md-filters', class: 'md-filters' }), h('div', { id: 'md-prefix', class: 'md-prefix mono small' }), h('div', { class: 'scroll md-list', id: 'md-list' }, Z.empty('searching…'))),
        h('section', { class: 'panel plane md-docpane', 'data-c': 'Docs/Document' }, h('h2', { id: 'doc-title', text: 'Pick a file' }), h('div', { id: 'doc-path', class: 'mono small muted' }), h('div', { class: 'scroll grow' }, h('div', { id: 'blocks', class: 'blocks ' + DOC.mode })))));
      if (!DOC.files) { DOC.files = (await Z.api('/api/search?id=0&q=' + encodeURIComponent('ext:md'))).results.filter((f, i, all) => all.findIndex((g) => g.path === f.path) === i).sort(DOC_SORT.new).slice(0, DOC_CFG.maxFiles); DOC.prefix = commonDir(DOC.files.map((f) => f.path)); }
      docFilters(); paintDocList();
      if (DOC.file != null) openDoc(DOC.file, false); else if (DOC.files[0]) openDoc(DOC.files[0].id, false);
    },
  });

  // ═════════════════════════════ TELEMETRY ═════════════════════════════
  // One KPI row, a grouped fix list, a real 7-column token calendar, and a
  // compact digest that agents can read to learn what is slow / used / broken.
  const TELE = { weekdays: 'MTWTFSS', topN: 5, slowMs: 150, warnFrac: 0.8 };
  const kpi = (label, v, meaning, cls = '') => h('div', { class: 'tel-kpi' }, h('span', { class: 'tel-eb', text: label }), h('div', { class: 'tel-v ' + cls, text: v }), h('div', { class: 'tel-m', text: meaning }));
  // Over-budget places grouped by their top-level area (files/…, docs/…).
  function overBudget(reach, budget) {
    const groups = new Map();
    for (const r of reach.filter((x) => x.min_depth > budget)) { const g = r.path.split('/')[0]; groups.set(g, [...(groups.get(g) || []), r]); }
    return [...groups].map(([area, rows]) => ({ area, rows, worst: Math.max(...rows.map((r) => r.min_depth)), visits: rows.reduce((a, r) => a + r.count, 0) })).sort((a, b) => b.visits - a.visits);
  }
  // Average ms per path for one kind, slowest first.
  function slowest(recent, kind, n) {
    const m = new Map();
    for (const e of recent) if (e.kind === kind) { const x = m.get(e.path) || { path: e.path, n: 0, ms: 0 }; x.n++; x.ms += e.ms; m.set(e.path, x); }
    return [...m.values()].map((x) => ({ path: x.path, avg_ms: Math.round(x.ms / x.n), n: x.n })).sort((a, b) => b.avg_ms - a.avg_ms).slice(0, n);
  }
  function tokenDays(events) {
    const byDay = new Map();
    for (const e of events) { const n = e.payload && Number(e.payload.tokens); if (n > 0) { const d = e.timestamp.slice(0, 10); byDay.set(d, (byDay.get(d) || 0) + n); } }
    return byDay;
  }
  function tokenCalendar(byDay, now, dailyBudget, cfg) {
    const y = now.getFullYear(), mo = now.getMonth(), days = new Date(y, mo + 1, 0).getDate(), lead = (new Date(y, mo, 1).getDay() + 6) % 7;
    const mk = `${y}-${String(mo + 1).padStart(2, '0')}`;
    const cells = [...cfg.weekdays].map((c) => h('div', { class: 'tel-wd', text: c }));
    for (let i = 0; i < lead; i++) cells.push(h('div', { class: 'tel-day blank' }));
    for (let d = 1; d <= days; d++) {
      const key = `${mk}-${String(d).padStart(2, '0')}`, n = byDay.get(key) || 0, f = n / dailyBudget;
      const meter = h('i'); meter.style.width = Math.min(100, f * 100) + '%';
      cells.push(h('div', { class: 'tel-day' + (d === now.getDate() ? ' today' : '') + (f > 1 ? ' over' : f > cfg.warnFrac ? ' warn' : n ? ' used' : ''), title: `${key}: ${Z.num(n)} tokens · ${Z.pct(f)} of the daily budget` },
        h('span', { class: 'tel-dn', text: d }), h('span', { class: 'tel-dt', text: n ? Z.num(n) : '' }), h('span', { class: 'tel-meter' }, meter)));
    }
    return { grid: h('div', { class: 'tel-cal' }, ...cells), total: [...byDay].filter(([d]) => d.startsWith(mk)).reduce((a, [, n]) => a + n, 0) };
  }
  function digest(t, reach, groups, budget, cfg) {
    const errs = t.recent.filter((e) => /err|fail/i.test(e.kind) || /err|fail/i.test(e.fn || ''));
    return {
      interactions: t.total,
      click_budget: budget,
      slow_api_ms: slowest(t.recent, 'api', cfg.topN).filter((x) => x.avg_ms >= cfg.slowMs / 3).map((x) => `${x.path} ${x.avg_ms}ms ×${x.n}`),
      most_used: [...reach].sort((a, b) => b.count - a.count).slice(0, cfg.topN).map((r) => `${r.path} ×${r.count}`),
      too_deep: groups.map((g) => `${g.area}: ${g.rows.length} places, worst ${g.worst} clicks`),
      errors: errs.slice(0, cfg.topN).map((e) => `${e.kind} ${e.path}`),
    };
  }
  Z.register('telemetry', {
    title: 'Telemetry',
    async render() {
      await Z.flushTelemetry();
      const [t, m] = await Promise.all([Z.api('/api/telemetry'), Z.api('/api/mesh?after=0')]);
      const s = Z.state || await Z.refreshState(), budget = s.root.click_budget;
      const reach = t.reach || [], passing = reach.filter((r) => r.min_depth <= budget).length;
      const groups = overBudget(reach, budget), now = new Date();
      const cal = tokenCalendar(tokenDays(m.events), now, s.root.token_budget_daily, TELE);
      const api = (t.kinds || []).find((k) => k.kind === 'api');
      const dg = digest(t, reach, groups, budget, TELE), dgText = '{\n' + Object.entries(dg).map(([k, v]) => ` "${k}": ${JSON.stringify(v)}`).join(',\n') + '\n}';
      const fixList = groups.length ? h('ul', { class: 'tel-fix' }, ...groups.map((g) => h('li', {},
        h('strong', { text: g.area }), ` — ${g.rows.length} place${g.rows.length === 1 ? '' : 's'} need up to ${g.worst} clicks (budget ${budget}), ${Z.num(g.visits)} visits. `,
        h('span', { class: 'muted', text: 'Fix: add a direct shortcut or rail entry for ' + g.rows.slice(0, 3).map((r) => r.path).join(', ') + (g.rows.length > 3 ? '…' : '') }))))
        : h('p', { class: 'muted small', text: `Every place is reachable in ≤ ${budget} clicks.` });
      const copy = h('button', { class: 'chip', type: 'button', text: 'Copy', title: 'Copy the digest JSON', onclick: () => navigator.clipboard?.writeText(dgText) });
      Z.$('#view').append(h('div', { class: 'scroll tele tel', 'data-c': 'Panel/Telemetry' },
        h('div', { class: 'tel-kpis' },
          kpi('interactions', Z.num(t.total), 'clicks, arrivals and API calls recorded'),
          kpi('within click budget', `${passing}/${reach.length}`, `places reachable in ≤ ${budget} clicks`, groups.length ? 'warn-text' : 'ok-text'),
          kpi('api speed', api ? `${api.avg_ms.toFixed(0)} ms` : '—', 'average round-trip to the core', api && api.avg_ms > TELE.slowMs ? 'warn-text' : ''),
          kpi('tokens this month', Z.num(cal.total), `of ${Z.num(s.root.token_budget_monthly)} budget`, cal.total > s.root.token_budget_monthly ? 'warn-text' : ''),
          kpi('swarm events', Z.num(m.last_seq), 'messages in the agent mesh log')),
        h('div', { class: 'tel-grid' },
          h('section', { class: 'panel well tel-panel', 'data-c': 'Telemetry/Fix' },
            h('h2', { class: 'tel-h' }, h('span', { class: 'tel-eb', text: 'what to fix' }), ` Too many clicks · ${groups.length} area${groups.length === 1 ? '' : 's'}`), fixList),
          h('section', { class: 'panel plane tel-panel', 'data-c': 'Telemetry/Tokens' },
            h('h2', { class: 'tel-h' }, h('span', { class: 'tel-eb', text: 'when' }), ' Tokens · ' + now.toLocaleString('en', { month: 'long', year: 'numeric' })),
            cal.grid),
          h('section', { class: 'panel well tel-panel tel-digest-p', 'data-c': 'Telemetry/Digest' },
            h('h2', { class: 'tel-h' }, h('span', { class: 'tel-eb', text: 'for agents' }), ' Digest ', copy),
            h('pre', { class: 'tel-digest', id: 'tele-digest', text: dgText })))));
    },
  });
})();
