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
  const FMODES = [
    { id: 'sunburst', icon: '◔', label: 'Sunburst', title: 'the space goes — angle = share of size', explain: 'Inner ring: this folder’s children; outer ring: their children. Click an arc to open it, the centre to go up.' },
    { id: 'globe', icon: '🌐', label: 'Globe', title: 'the space goes — native globe', explain: 'Folders as bubbles on a sphere. Drag to orbit, scroll or pinch to zoom, double-click a bubble to open it, mouse back button goes up.' },
    { id: 'circles', icon: '◎', label: 'Circles', title: 'the space goes — native circles', explain: 'Nested circles sized by bytes. Click to select, double-click to open, mouse back button goes up.' },
    { id: 'list', icon: '☰', label: 'List', title: 'the space goes — native list', explain: 'Rows sorted by size. Scroll to move, click to select, double-click to open.' },
  ];
  const EX = { id: 0, node: null, open: new Set(), query: '', results: null, mode: store.get('zorganic.files.mode', 'sunburst') };
  if (!FMODES.some((m) => m.id === EX.mode)) EX.mode = 'sunburst';
  let fscene = null;
  const loadNode = (id, depth = 2) => Z.api(`/api/node?id=${id}&depth=${depth}`);

  async function openFolder(id, user = true) {
    if (user && id !== 0) Z.track('reach', 'files/folder');
    EX.id = id; EX.results = null;
    const n = EX.node = await loadNode(id);
    if (Z.view !== 'files') return;
    crumbs(n); sunburst(n); syncNative(n);
    Z.$('#tree-title').replaceChildren(h('span', { class: 'wl', text: 'WHAT' }), ` is inside ${n.name} — ${Z.num(n.files)} files · ${Z.bytes(n.size)}`);
    Z.$('#tree').replaceChildren(...treeRows(n.children));
    Z.$('#insp').classList.add('hidden');
  }
  function crumbs(n) {
    const c = Z.$('#crumbs'); if (!c) return;
    c.replaceChildren(h('span', { class: 'wl', text: 'WHERE' }), ...n.chain.flatMap((s, i) => [i ? h('span', { class: 'muted', text: '›' }) : null, h('button', { class: 'crumb', text: s.name, onclick: () => openFolder(s.id) })]));
  }
  // The native view keeps its own current folder. The core ignores unknown
  // ops, so this `open` op is a no-op until it learns to follow a path
  // (proposal in docs/wave5/proposals-fabric.md); the UI says so meanwhile.
  function syncNative(n) { if (fscene && n && n.path) fscene.send({ t: 'open', path: n.path }); }

  function treeRows(kids) {
    return kids.map((k) => {
      const wrap = h('div', { 'data-c': 'Files/TreeRow' });
      const open = k.id != null && EX.open.has(k.id);
      const bar = h('div', { class: 'bar' }); bar.style.width = Math.max(1, (k.share || 0) * 100) + '%'; bar.style.background = k.color;
      const row = h('div', { class: 'trow', role: 'treeitem', tabindex: 0, 'aria-expanded': k.dir ? String(open) : null, title: k.dir ? `${k.path || k.name} — click to expand, double-click to open` : (k.path || k.name) },
        h('span', { class: 'tw', text: k.dir ? (open ? '▾' : '▸') : '' }), h('span', { text: k.icon || '·' }),
        h('span', {}, h('div', { class: 'nm', text: k.name }), bar), h('span', { class: 'sz', text: Z.bytes(k.size) }), h('span', { class: 'pc', text: k.share != null ? Z.pct(k.share) : '' }));
      wrap.append(row);
      if (k.others) return wrap;
      const toggle = async () => {
        inspectNode(k); if (!k.dir) return;
        if (EX.open.has(k.id)) { EX.open.delete(k.id); wrap.querySelector('.tkids')?.remove(); row.firstChild.textContent = '▸'; row.setAttribute('aria-expanded', 'false'); return; }
        EX.open.add(k.id); row.firstChild.textContent = '▾'; row.setAttribute('aria-expanded', 'true');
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
  function sunburst(n) {
    const host = Z.$('#sun'); if (!host) return;
    const S = 520, C = S / 2, R0 = 78, R1 = 168, R2 = 246, MIN = 0.004;
    const svg = h('svg:svg', { class: 'sun', viewBox: `0 0 ${S} ${S}`, role: 'img', 'aria-label': `Storage of ${n.name}` });
    const arc = (a0, a1, r0, r1) => { if (a1 - a0 >= Math.PI * 2 - 1e-6) a1 = a0 + Math.PI * 2 - 1e-4; const lg = a1 - a0 > Math.PI ? 1 : 0, p = (r, a) => `${C + r * Math.sin(a)} ${C - r * Math.cos(a)}`; return `M${p(r1, a0)} A${r1} ${r1} 0 ${lg} 1 ${p(r1, a1)} L${p(r0, a1)} A${r0} ${r0} 0 ${lg} 0 ${p(r0, a0)}Z`; };
    const shade = (i, j = -1) => { const hue = i % 2 ? 160 : 188, l = 34 + (i * 7) % 22; return j < 0 ? `hsl(${hue} 70% ${l}%)` : `hsl(${hue} 55% ${Math.min(72, l + 10 + (j % 3) * 7)}%)`; };
    const total = n.children.reduce((s, k) => s + (k.size || 0), 0) || 1;
    let a = 0, idx = 0;
    for (const k of n.children) {
      if ((k.size || 0) / total < MIN && !k.others) continue;
      const a0 = a, a1 = Math.min(a + Math.max(MIN, (k.size || 0) / total) * Math.PI * 2, Math.PI * 2), i = idx++;
      const seg = h('svg:path', { d: arc(a0, a1, R0, R1), fill: k.dir ? shade(i) : k.color, 'fill-opacity': k.others ? 0.35 : 0.9, 'data-c': 'Files/Arc' });
      Z.tip(seg, `${k.name} — ${Z.bytes(k.size)} · ${Z.pct(k.share || 0)}`);
      if (!k.others) seg.addEventListener('click', () => { Z.$('#tip').classList.add('hidden'); inspectNode(k); if (k.dir) openFolder(k.id); });
      svg.append(seg);
      if (a1 - a0 > 0.22) { const m = (a0 + a1) / 2, r = (R0 + R1) / 2; svg.append(h('svg:text', { x: C + r * Math.sin(m), y: C - r * Math.cos(m), 'text-anchor': 'middle', 'dominant-baseline': 'middle', text: k.name.length > 14 ? k.name.slice(0, 13) + '…' : k.name })); }
      if (k.children && k.size) {
        const sub = k.children.reduce((s, c) => s + (c.size || 0), 0) || 1; let b = a0, j = 0;
        for (const c of k.children) {
          const f = (c.size || 0) / sub; if (f * (a1 - a0) < 0.012) continue;
          const b1 = b + f * (a1 - a0);
          const s2 = h('svg:path', { d: arc(b, b1, R1 + 3, R2), fill: c.dir && k.dir ? shade(i, j++) : c.color, 'fill-opacity': c.others ? 0.25 : 0.75 });
          Z.tip(s2, `${c.name} — ${Z.bytes(c.size)}`);
          if (!c.others) s2.addEventListener('click', () => { Z.$('#tip').classList.add('hidden'); if (c.dir) openFolder(c.id); else inspectNode(c); });
          svg.append(s2); b = b1;
        }
      }
      a = a1;
    }
    const up = n.chain.length > 1 ? n.chain[n.chain.length - 2].id : null;
    const center = h('svg:circle', { cx: C, cy: C, r: R0 - 6, class: 'center', 'data-c': 'Files/Center' });
    center.addEventListener('click', () => up != null && openFolder(up));
    svg.append(center, h('svg:text', { x: C, y: C - 8, 'text-anchor': 'middle', class: 'big', text: n.name.length > 16 ? n.name.slice(0, 15) + '…' : n.name }), h('svg:text', { x: C, y: C + 14, 'text-anchor': 'middle', text: up != null ? `${Z.bytes(n.size)} · ↑ up` : Z.bytes(n.size) }));
    if (!n.children.length) svg.append(h('svg:text', { x: C, y: C + R1, 'text-anchor': 'middle', text: n.scanned ? 'empty folder' : 'scanning…' }));
    host.replaceChildren(svg);
  }
  // Left stage: the SVG sunburst, or one native view through Z.SceneWidget.
  function paintStage() {
    const st = Z.$('#files-stage'); if (!st) return;
    const m = FMODES.find((x) => x.id === EX.mode) || FMODES[0];
    for (const b of Z.$$('#files-modes [data-mode]')) b.setAttribute('aria-pressed', String(b.dataset.mode === m.id));
    Z.$('#map-title').replaceChildren(...qhead('WHERE', m.title, m.explain));
    const note = Z.$('#files-note');
    if (m.id === 'sunburst' || !Z.SceneWidget) {
      if (fscene) { fscene.destroy(); fscene = null; }
      st.replaceChildren(m.id === 'sunburst' ? h('div', { class: 'sun-wrap', id: 'sun' }) : Z.empty('Native views need web/scene.js (Z.SceneWidget) — not loaded.'));
      if (EX.node) sunburst(EX.node);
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
    EX.mode = id; store.set('zorganic.files.mode', id);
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
      const s = h('input', { type: 'search', placeholder: 'Search · kind:video ext:mov size>1gb mod<7d', value: EX.query, class: 'grow', 'aria-label': 'Search files', 'data-c': 'Files/Search' });
      s.addEventListener('keydown', (e) => { if (e.key === 'Enter') search(s.value); if (e.key === 'Escape') { s.value = ''; search(''); } });
      Z.$('#top-extra').append(h('div', { id: 'crumbs', class: 'crumbs', 'data-c': 'Files/Breadcrumbs' }), s);
      const modes = h('div', { id: 'files-modes', class: 'tabs seg', role: 'group', 'aria-label': 'How to show storage', 'data-c': 'Files/ViewSwitch' },
        ...FMODES.map((m) => h('button', { class: 'chip', type: 'button', 'data-mode': m.id, 'aria-pressed': String(m.id === EX.mode), title: m.explain, text: `${m.icon} ${m.label}`, onclick: () => setMode(m.id) })));
      Z.$('#view').append(h('div', { class: 'split' },
        h('section', { class: 'panel plane files-map', 'data-c': 'Panel/Files/Map' },
          h('div', { class: 'files-map-head' }, modes, h('div', { id: 'map-title' })),
          h('div', { id: 'files-stage', class: 'files-stage' }),
          h('p', { id: 'files-note', class: 'files-note small hidden' }),
          h('div', { id: 'insp', class: 'inspector card hidden', 'data-c': 'Files/Inspector' })),
        h('section', { class: 'panel well', 'data-c': 'Files/Tree' }, h('h2', { id: 'tree-title', class: 'qhead', text: 'Hierarchy' }), h('div', { class: 'scroll tree', id: 'tree', role: 'tree' }))));
      paintStage();
      if (EX.results) { const n = EX.node = await loadNode(EX.id); crumbs(n); sunburst(n); syncNative(n); return showResults(); }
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
