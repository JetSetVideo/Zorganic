// Studio: run a project (Deno 2, npm), see it live, point at anything in it,
// draw on it (live, before capture) and on captures (one browser-like tab per
// capture), and hand a precise prompt — chips, notes, picture — to the agents
// you choose; each answers with its own model.
'use strict';
(() => {
  const { h } = Z;
  const ORIGIN = `http://127.0.0.1:${Z.previewPort}`;
  const COLORS = [['#F59E0B', 'amber'], ['#06B6D4', 'cyan'], ['#10B981', 'emerald'], ['#F1F5F9', 'white'], ['#F43F5E', 'red']];
  const WIDTHS = [[2, 'S'], [4, 'M'], [8, 'L']];
  const TOOLS = [
    ['pen', '✎', 'Pen', 'P', 'free drawing'], ['hl', '▬', 'Highlight', 'H', 'wide translucent marker'],
    ['arrow', '➚', 'Arrow', 'A', 'drag to point at something'], ['box', '▭', 'Box', 'B', 'drag to frame an area'],
    ['note', 'T', 'Note', 'N', 'click to place a numbered note for the agents'],
    ['eraser', '⌫', 'Erase', 'E', 'removes every whole mark or note it touches'], ['pixel', '◌', 'Rub out', 'X', 'pixel eraser: rubs out ink only, never the screenshot'],
  ];
  const NONE = /^none/i;
  const T = {
    project: '', console: [], page: null, inspecting: false, ready: false, loadId: 0, pins: 0, pending: null,
    tabs: [], cur: 'live', lastCap: null, seq: 0, noteSeq: 0,
    tool: 'pen', color: '#F59E0B', width: 4,
    live: { on: false, shapes: [], undo: [], redo: [], k: 1, px: 1, uw: 1, uh: 1, canvas: null },
    agents: null, learn: null, to: null, bundle: null, bundleSig: '', asks: null, cmp: [], savedCount: null,
    ed: null, ui: null, ro: null, capPz: null, lastPort: null,
    places: new Map(), exact: null, exactSig: '', exactT: 0, autoInspect: false,
  };

  const projects = () => T.projects || [];
  const current = () => projects().find((p) => p.id === T.project);
  const send = (msg) => { const f = Z.$('#preview'); if (f && f.contentWindow) f.contentWindow.postMessage(Object.assign({ target: 'zorganic-inspector' }, msg), ORIGIN); };
  const hhmmss = (d) => d.toLocaleTimeString('en-GB');
  const loadImg = (src) => new Promise((res, rej) => { const i = new Image(); i.onload = () => res(i); i.onerror = () => rej(new Error('image did not load')); i.src = src; });
  const frames = (n) => new Promise((r) => { const f = () => (--n <= 0 ? setTimeout(r, 60) : requestAnimationFrame(f)); requestAnimationFrame(f); });
  const tabById = (id) => T.tabs.find((t) => t.id === id);
  const noteId = (tab, n) => `note:${tab.id}:${n.n}`;
  const shortModel = (m) => String(m || '').split(' · ').pop();
  const agentOf = (id) => (T.agents || []).find((a) => a.id === id);
  // Second click confirms: every destructive button goes through this.
  function confirm2(btn, armedText, fn) {
    if (btn.dataset.armed) { delete btn.dataset.armed; fn(); return; }
    const old = btn.textContent; btn.dataset.armed = '1'; btn.textContent = armedText || 'Click again to delete'; btn.classList.add('armed');
    setTimeout(() => { if (btn.dataset.armed) { delete btn.dataset.armed; btn.textContent = old; btn.classList.remove('armed'); } }, 3000);
  }

  // ───────────────────────────── inspector protocol ─────────────────────────────
  window.addEventListener('message', (e) => {
    if (e.origin !== ORIGIN || !e.data || e.data.source !== 'zorganic-inspector') return;
    const m = e.data;
    if (m.type === 'zorganic:ready') { T.ready = true; if (T.autoInspect) { T.autoInspect = false; T.inspecting = true; } T.page = m.page; T.console = []; T.pins = 0; T.loadId++; staleElements(); if (T.inspecting) startInspect(); paintBar(); paintTabs(); }
    else if (m.type === 'zorganic:picked') { T.pins = m.n; T.page = m.page; pickChip(m); Z.track('inspect', m.element.selector, 'picked'); paintBar(); }
    else if (m.type === 'zorganic:console') { T.console.push(m.entry); if (T.console.length > 50) T.console.shift(); paintBar(); }
    else if (m.type === 'zorganic:inspect-off') { T.inspecting = false; paintBar(); }
    else if (m.type === 'zorganic:highlight' && !m.ok) Z.status(`pin ${m.n} is no longer on the page`, 'warn');
    else if (m.type === 'zorganic:capture' && T.pending) { T.pending(m); T.pending = null; }
  });
  function elementLabel(el) {
    const last = String(el.selector || el.tag || 'element').split(' > ').pop().replace(/:nth-of-type\(\d+\)/g, '');
    // What a person would call it: component and its text, else a clean selector.
    const comp = (el.components || [])[0], said = String(el.own_text || (el.attrs || {})['aria-label'] || '').replace(/[[\]]/g, '').slice(0, 24).trim();
    const neat = last.replace(/\.[A-Za-z0-9-]+_([A-Za-z0-9-]+)__[\w-]{5}\b/g, '.$1');
    let l = comp ? `${comp} ${said ? `“${said}”` : '› ' + neat}` : neat;
    if (l.length > 46) l = l.slice(0, 45) + '…';
    const used = new Set(T.ed.getChips().map((c) => c.label)); let i = 2; const b = l;
    while (used.has(l)) l = `${b} (${i++})`;
    return l;
  }
  function pickChip(m) {
    const id = `el:${T.loadId}:${m.n}`, have = T.ed.chip(id), label = have ? have.label : elementLabel(m.element);
    T.ed.addChip({ id, kind: 'element', label, badge: m.n, sum: params(m.element).slice(0, 3).map((p) => p.short).join(' · '), detail: Object.assign({ n: m.n, loadId: T.loadId }, m.element, { label }) });
  }

  // ── parameters of a target, as tags: name, value, and a short form for the chip ──
  const toHex = (c) => { const m = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?/.exec(c || ''); return !m || m[4] === '0' ? '' : '#' + [1, 2, 3].map((i) => Number(m[i]).toString(16).padStart(2, '0')).join('') + (m[4] ? ` ${Math.round(m[4] * 100)}%` : ''); };
  const BORING = new Set(['', 'none', 'normal', 'auto', '0px', 'static', 'visible', 'relative', 'start', 'fill', 'all 0s ease 0s', 'all', 'matrix(1, 0, 0, 1, 0, 0)']);
  function params(d) {
    const s = d.styles || {}, out = [];
    const add = (name, value, short, color) => { if (value && !BORING.has(value)) out.push({ name, value, short: short || value, color }); };
    if (d.rect) add('size', `${d.rect[2]}×${d.rect[3]} px`, `${d.rect[2]}×${d.rect[3]}`);
    if (d.media) { if (d.media.bytes) add('weight', Z.bytes(d.media.bytes)); if (d.media.width) add('natural size', `${d.media.width}×${d.media.height}`); add('fit', d.media.fit); }
    if (d.own_text || !d.media) { add('font-size', s['font-size']); add('font-weight', s['font-weight'] === '400' ? '' : s['font-weight']); }
    const col = toHex(s.color); if (d.own_text || (d.text && !d.media)) add('color', col, col, col);
    const bg = toHex(s['background-color']); add('background', bg, bg, bg);
    add('display', s.display === 'block' ? '' : s.display); add('position', s.position);
    for (const k of ['flex-direction', 'align-items', 'justify-content', 'gap', 'padding', 'margin', 'border-radius', 'box-shadow', 'z-index', 'transform']) add(k, k === 'flex-direction' && s[k] === 'row' ? '' : s[k]);
    if (s.border && !s.border.startsWith('0px')) add('border', s.border);
    if (s.opacity !== '1') add('opacity', s.opacity);
    if (d.own_text) { add('line-height', s['line-height']); add('font-family', (s['font-family'] || '').split(',')[0].replace(/"/g, '')); }
    for (const [k, v] of Object.entries(d.props || {}).slice(0, 6)) add('prop ' + k, String(v));
    return out;
  }
  /** One line per target, used when a part of the prompt is copied by hand. */
  function describeChip(c) {
    const d = c.detail || {};
    if (c.kind === 'note') return `- @[${c.label}]: ${d.text || '(empty note)'}`;
    if (c.kind !== 'element') return '';
    const at = T.places.get(c.id);
    return `- @[${c.label}]: ${at && at[0] ? `${at[0].path}:${at[0].line}; ` : ''}selector ${d.selector}; ${params(d).map((p) => `${p.name} ${p.value}`).join('; ')}`;
  }
  const elementChips = () => T.ed.getChips().filter((c) => c.kind === 'element');
  function paintTargets() {
    const box = T.ui && T.ui.targets; if (!box) return;
    const cs = elementChips();
    box.replaceChildren(...cs.map((c) => {
      const at = T.places.get(c.id), p0 = at && at[0], ps = params(c.detail);
      return h('div', { class: 'tg card' + (c.detail.stale ? ' stale' : ''), 'data-c': 'Studio/Target' },
        h('div', { class: 'tg-head' }, h('span', { class: 'pchip-n', text: String(c.badge) }), h('button', { class: 'tg-name', type: 'button', title: 'show it in the preview', text: c.label, onclick: () => onChipClick(c) }),
          h('span', { class: 'tg-src mono' + (p0 ? '' : ' muted'), title: at && at.length ? at.map((x) => `${x.path}:${x.line} — ${x.why}`).join('\n') : '', text: p0 ? `${p0.path.split('/').slice(-2).join('/')}:${p0.line}` : at ? 'source not found' : 'finding the source…' })),
        h('div', { class: 'tg-tags' }, ...ps.map((p) => h('button', { class: 'ptag', type: 'button', title: `${p.name}: ${p.value} — click to write “change it to …” in the prompt`, onclick: () => T.ed.insertText(` @[${c.label}] ${p.name} from ${p.value} to `) },
          p.color ? h('i', { class: 'ptag-c', style: `background:${p.color.split(' ')[0]}` }) : null, h('span', { class: 'ptag-k', text: p.name }), h('span', { class: 'ptag-v', text: p.value })))));
    }));
    box.classList.toggle('hidden', !cs.length);
  }
  function staleElements() { for (const c of T.ed.getChips()) if (c.kind === 'element' && c.detail.loadId !== T.loadId && !c.detail.stale) T.ed.updateChip(c.id, { detail: Object.assign({}, c.detail, { stale: true }) }); }

  // ───────────────────────────── project controls ─────────────────────────────
  async function refreshProjects() { T.projects = await Z.api('/api/projects'); return T.projects; }
  const pathOf = () => (current() || { props: {} }).props.path;
  /** Start a project's page and show it here. Used by every “Launch” button. */
  async function startDev({ inspect = false, external = false, cmd, path } = {}) {
    const id = T.project;
    try {
      const r = await Z.api('/api/fleet/launch', Object.assign({ path: path || pathOf() }, cmd !== undefined ? { cmd } : {}));
      Z.status(`starting ${Z.nameOf(id)}…`, 'live');
      for (let i = 0, port = r.port; i < 180; i++) { // up to 90 s for build + serve
        if (!port) {
          await new Promise((ok) => setTimeout(ok, 500));
          const ps = (await Z.api('/api/procs')).filter((x) => x.project === id), p = ps.find((x) => x.status === 'running');
          renderLog(ps[0]);
          if (!p) { Z.toast(`${Z.nameOf(id)} stopped before it was ready — see Dev server output`, 'error'); const log = Z.$('.devlog-wrap'); if (log) log.open = true; break; }
          port = p.port; if (!port) continue;
        }
        try { await Z.api('/api/preview', { port, project: id }); T.lastPort = port; } catch (e) { await new Promise((ok) => setTimeout(ok, 500)); continue; }
        if (T.project !== id) return; // the owner moved on to another project
        T.autoInspect = inspect; reloadPreview(); if (external) openExternal(port);
        Z.status(`previewing ${Z.nameOf(id)} on :${port}`, 'ok'); break;
      }
    } catch (e) { Z.toast(e.message, 'warn', 8000); }
    await paintTop();
  }
  /** Launch any project folder, open it in Studio and switch Inspect on. */
  Z.launch = async function launch(path, opts = {}) {
    let id;
    try { id = (await Z.api('/api/fleet/launch', Object.assign({ path }, opts.cmd !== undefined ? { cmd: opts.cmd } : {}))).project; } catch (e) { Z.toast(e.message, 'warn', 8000); return false; }
    await Promise.all([Z.refreshGraph(), refreshProjects()]); // a folder launched for the first time just got its id
    T.project = id; try { localStorage.setItem('zorganic.studio', id); } catch (e) { /* storage disabled */ }
    T.cur = 'live';
    Z.go('studio');
    await startDev({ inspect: true, path });
    return true;
  };
  // Open the running dev server in the system browser too (xdg-open / open via the core).
  const EXTERNAL_HOST = 'http://127.0.0.1:';
  function openExternal(port, host = EXTERNAL_HOST) { return Z.api('/api/hub/open', { path: host + port }).catch((e) => Z.status('browser: ' + e.message, 'warn')); }
  Z.studioOpenExternal = openExternal;
  async function attach(port) {
    try { await Z.api('/api/preview', { port: Number(port), project: T.project }); reloadPreview(); Z.status(`previewing :${port}`, 'ok'); } catch (e) { Z.status(e.message, 'warn'); }
    await paintTop();
  }
  async function stopDev() {
    const p = (current()?.procs || []).find((x) => x.status === 'running');
    if (p) await Z.api('/api/procs/stop', { id: p.id });
    await Z.api('/api/preview', { port: 0 });
    reloadPreview(); await paintTop();
  }
  function reloadPreview() {
    const old = Z.$('#preview'); if (!old) return;
    T.ready = false; T.inspecting = false; T.pins = 0;
    old.replaceWith(h('iframe', { id: 'preview', src: ORIGIN + '/', title: 'Project preview', 'data-c': 'Studio/Preview' }));
    T.loadId++; staleElements(); paintBar(); paintTabs();
  }
  function renderLog(p) {
    const pre = Z.$('#devlog'); if (!pre) return;
    pre.textContent = p ? `$ ${p.cmd}   (${p.status}${p.port ? ', port ' + p.port : ''})\n` + (p.log || []).join('\n') : 'No dev server for this project.';
    pre.scrollTop = pre.scrollHeight;
  }
  async function paintTop() {
    await refreshProjects();
    const p = current(); const bar = Z.$('#studio-controls'); if (!bar || !p) return;
    const running = (p.procs || []).find((x) => x.status === 'running');
    const cmd = h('button', { class: 'chip ghost', type: 'button', text: '⚙ command', title: 'set the command that starts this project', onclick: () => editCommand(cmd) });
    const port = h('input', { type: 'text', size: 5, placeholder: 'port', value: p.dev_port || '', 'aria-label': 'port to attach' });
    bar.replaceChildren(
      running ? h('button', { class: 'btn', text: '■ Stop', title: 'stop the dev server', onclick: stopDev })
        : h('button', { class: 'btn primary', title: `start ${p.name} and show it below`, text: '▶ Launch', onclick: () => startDev() }),
      h('span', { class: 'wl', text: 'OR ATTACH' }), port, h('button', { class: 'btn', text: 'Attach', title: 'preview a server that is already running', onclick: () => attach(port.value) }),
      p.dev_port_open ? h('span', { class: 'chip ok-text', text: `:${p.dev_port} is up` }) : null,
      (running && running.port) || p.dev_port_open ? h('button', { class: 'btn', text: '↗ Open in browser', title: 'open the dev server in your system browser', onclick: () => openExternal((running && running.port) || p.dev_port) }) : null,
      h('button', { class: 'btn', text: '✓ Verify', title: 'the swarm checks this project step by step', onclick: () => Z.verify(T.project) }), running ? null : cmd);
    renderLog(running || (p.procs || [])[0]);
  }

  function editCommand(btn) {
    const inp = h('input', { type: 'text', class: 'mono', size: 34, maxlength: 400, placeholder: 'e.g. node server/index.js — empty = automatic', 'aria-label': 'launch command' });
    const form = h('form', { class: 'row gap', onsubmit: (e) => { e.preventDefault(); startDev({ cmd: inp.value.trim() }); } }, inp, h('button', { class: 'btn', type: 'submit', text: 'Save and launch' }));
    btn.replaceWith(form); inp.focus();
  }

  // ───────────────────────────── ink engine (vector) ─────────────────────────────
  // A "doc" is {shapes, notes?, undo, redo, k, px, uw, uh, canvas}: shapes live in
  // doc units (image px for captures, CSS px for the live overlay) so erase/undo
  // work on whole marks, and the PNG is composited only when sending.
  function drawShape(g, s) {
    g.save(); g.lineCap = g.lineJoin = 'round'; g.strokeStyle = g.fillStyle = s.c || '#000'; g.lineWidth = s.w;
    if (s.t === 'erase') g.globalCompositeOperation = 'destination-out';
    if (s.t === 'hl') g.globalAlpha = 0.34;
    if (s.pts) {
      if (s.pts.length === 1) { g.beginPath(); g.arc(s.pts[0][0], s.pts[0][1], s.w / 2, 0, Math.PI * 2); g.fill(); }
      else { g.beginPath(); s.pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))); g.stroke(); }
    } else if (s.t === 'box') g.strokeRect(Math.min(s.x0, s.x1), Math.min(s.y0, s.y1), Math.abs(s.x1 - s.x0), Math.abs(s.y1 - s.y0));
    else if (s.t === 'arrow') {
      const a = Math.atan2(s.y1 - s.y0, s.x1 - s.x0), L = Math.max(12, s.w * 3.6);
      g.beginPath(); g.moveTo(s.x0, s.y0); g.lineTo(s.x1 - Math.cos(a) * L * 0.6, s.y1 - Math.sin(a) * L * 0.6); g.stroke();
      g.beginPath(); g.moveTo(s.x1, s.y1); g.lineTo(s.x1 - L * Math.cos(a - 0.45), s.y1 - L * Math.sin(a - 0.45)); g.lineTo(s.x1 - L * Math.cos(a + 0.45), s.y1 - L * Math.sin(a + 0.45)); g.closePath(); g.fill();
    }
    g.restore();
  }
  const seg = (px, py, ax, ay, bx, by) => { const dx = bx - ax, dy = by - ay, l = dx * dx + dy * dy; const t = l ? Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / l)) : 0; return Math.hypot(px - ax - t * dx, py - ay - t * dy); };
  function hits(s, x, y, tol) {
    const t = tol + s.w / 2;
    if (s.pts) return s.pts.length === 1 ? Math.hypot(x - s.pts[0][0], y - s.pts[0][1]) < t : s.pts.some((p, i) => i && seg(x, y, s.pts[i - 1][0], s.pts[i - 1][1], p[0], p[1]) < t);
    if (s.t === 'arrow') return seg(x, y, s.x0, s.y0, s.x1, s.y1) < t;
    const [a, b, c, d] = [Math.min(s.x0, s.x1), Math.min(s.y0, s.y1), Math.max(s.x0, s.x1), Math.max(s.y0, s.y1)];
    return seg(x, y, a, b, c, b) < t || seg(x, y, c, b, c, d) < t || seg(x, y, c, d, a, d) < t || seg(x, y, a, d, a, b) < t;
  }
  function redraw(doc) {
    const cv = doc.canvas; if (!cv) return; const g = cv.getContext('2d');
    g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, cv.width, cv.height); g.setTransform(doc.px, 0, 0, doc.px, 0, 0);
    for (const s of doc.shapes) drawShape(g, s);
  }
  const snap = (doc) => JSON.stringify({ s: doc.shapes, n: doc.notes || null });
  function snapshot(doc) { doc.undo.push(snap(doc)); if (doc.undo.length > 80) doc.undo.shift(); doc.redo = []; }
  function restore(doc, str) { const o = JSON.parse(str); doc.shapes = o.s; if (doc.notes) { doc.notes = o.n || []; renderNotes(doc); syncNoteChips(doc); } redraw(doc); changed(); }
  function undo(doc) { if (!doc || !doc.undo.length) return; doc.redo.push(snap(doc)); restore(doc, doc.undo.pop()); }
  function redo(doc) { if (!doc || !doc.redo.length) return; doc.undo.push(snap(doc)); restore(doc, doc.redo.pop()); }
  function clearDoc(doc) { if (!doc.shapes.length && !(doc.notes || []).length) return; snapshot(doc); doc.shapes = []; if (doc.notes) { doc.notes = []; renderNotes(doc); syncNoteChips(doc); } redraw(doc); changed(); }
  function changed() { syncTools(); paintImageLine(); }
  const activeDoc = () => (tabById(T.cur) || (T.cur === 'live' && T.live.on ? T.live : null));

  function attachInk(cv, doc, host) {
    let cur = null, snapped = false;
    const pt = (e) => { const r = cv.getBoundingClientRect(); return [(e.clientX - r.left) * doc.uw / r.width, (e.clientY - r.top) * doc.uh / r.height]; };
    function eraseAt(x, y, e) {
      const tol = 9 * doc.k; let hit = false;
      const keep = doc.shapes.filter((s) => { const on = s.t !== 'erase' && hits(s, x, y, tol); hit = hit || on; return !on; });
      const gone = (doc.notes || []).filter((n) => { const el = doc.notesEl && doc.notesEl.querySelector(`[data-n="${n.n}"]`); if (!el) return false; const r = el.getBoundingClientRect(); return e.clientX >= r.left - 4 && e.clientX <= r.right + 4 && e.clientY >= r.top - 4 && e.clientY <= r.bottom + 4; });
      if (!hit && !gone.length) return;
      if (!snapped) { snapshot(doc); snapped = true; }
      doc.shapes = keep;
      if (gone.length) { doc.notes = doc.notes.filter((n) => !gone.includes(n)); for (const n of gone) T.ed.removeChip(noteId(doc, n)); renderNotes(doc); }
      redraw(doc);
    }
    cv.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || (host && host.classList.contains('pz-space'))) return;
      const [x, y] = pt(e), k = doc.k, tool = T.tool;
      if (tool === 'note') { if (doc.notes) addNote(doc, x, y); return; }
      e.preventDefault(); cv.setPointerCapture(e.pointerId);
      if (tool === 'eraser') { cur = { erasing: true }; snapped = false; eraseAt(x, y, e); return; }
      snapshot(doc);
      cur = tool === 'pixel' ? { t: 'erase', w: T.width * 3 * k, pts: [[x, y]] }
        : tool === 'pen' || tool === 'hl' ? { t: tool, c: T.color, w: T.width * (tool === 'hl' ? 3.5 : 1) * k, pts: [[x, y]] }
          : { t: tool, c: T.color, w: T.width * k, x0: x, y0: y, x1: x, y1: y };
      doc.shapes.push(cur); redraw(doc);
    });
    cv.addEventListener('pointermove', (e) => {
      if (!cur) return; const [x, y] = pt(e);
      if (cur.erasing) { eraseAt(x, y, e); return; }
      if (cur.pts) { const l = cur.pts[cur.pts.length - 1]; if (Math.hypot(x - l[0], y - l[1]) < 0.8 * doc.k) return; cur.pts.push([x, y]); } else { cur.x1 = x; cur.y1 = y; }
      redraw(doc);
    });
    const end = () => {
      if (!cur) return;
      if (!cur.erasing && !cur.pts && Math.hypot(cur.x1 - cur.x0, cur.y1 - cur.y0) < 3 * doc.k) { doc.shapes.pop(); doc.undo.pop(); redraw(doc); }
      cur = null; changed();
    };
    cv.addEventListener('pointerup', end); cv.addEventListener('pointercancel', end);
  }

  // ── notes (numbered markers with an editable pill; chips in the prompt) ──
  const noteDetail = (tab, n) => ({ tab: tab.id, n: n.n, text: n.text, capture: tab.title.replace(/^(Capture|Saved) /, '') });
  function noteChip(tab, n) { T.ed.addChip({ id: noteId(tab, n), kind: 'note', label: `note ${n.n}`, detail: noteDetail(tab, n) }); }
  function syncNoteChips(tab) {
    const have = new Set(tab.notes.map((n) => n.n));
    for (const c of T.ed.getChips()) if (c.kind === 'note' && c.detail.tab === tab.id && !have.has(c.detail.n)) T.ed.removeChip(c.id);
    for (const n of tab.notes) if (T.ed.hasChip(noteId(tab, n))) T.ed.updateChip(noteId(tab, n), { detail: noteDetail(tab, n) }); else noteChip(tab, n);
  }
  function addNote(tab, x, y) {
    snapshot(tab);
    const n = { n: ++T.noteSeq, x, y, text: '', c: T.color };
    tab.notes.push(n); renderNotes(tab); noteChip(tab, n); changed();
    const inp = tab.notesEl && tab.notesEl.querySelector(`[data-n="${n.n}"] input`); if (inp) inp.focus();
  }
  function renderNotes(tab) {
    const layer = tab.notesEl; if (!layer) return;
    layer.replaceChildren(...tab.notes.map((n) => {
      const inp = h('input', { type: 'text', class: 'ink-note-t', value: n.text, placeholder: 'note for the agents…', maxlength: 400, size: Math.max(12, Math.min(48, n.text.length + 2)), 'aria-label': `note ${n.n} text` });
      let before = null;
      inp.addEventListener('focus', () => { before = snap(tab); });
      inp.addEventListener('input', () => { n.text = inp.value; inp.size = Math.max(12, Math.min(48, n.text.length + 2)); T.ed.updateChip(noteId(tab, n), { detail: noteDetail(tab, n) }); paintImageLine(); });
      inp.addEventListener('change', () => { if (before) { tab.undo.push(before); tab.redo = []; before = snap(tab); syncTools(); } });
      inp.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === 'Escape') inp.blur(); });
      const num = h('span', { class: 'ink-note-n', text: String(n.n), title: `note ${n.n} — drag to move` });
      num.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return; e.preventDefault(); e.stopPropagation(); num.setPointerCapture(e.pointerId); snapshot(tab);
        const mv = (ev) => { const r = tab.stage.getBoundingClientRect(); n.x = Math.max(0, Math.min(tab.w, (ev.clientX - r.left) * tab.w / r.width)); n.y = Math.max(0, Math.min(tab.h, (ev.clientY - r.top) * tab.h / r.height)); el.style.left = n.x / tab.w * 100 + '%'; el.style.top = n.y / tab.h * 100 + '%'; };
        const up = () => { num.removeEventListener('pointermove', mv); num.removeEventListener('pointerup', up); syncTools(); };
        num.addEventListener('pointermove', mv); num.addEventListener('pointerup', up);
      });
      const x = h('button', { class: 'ink-note-x', type: 'button', title: 'delete this note', 'aria-label': `delete note ${n.n}`, text: '×', onclick: () => { snapshot(tab); tab.notes = tab.notes.filter((o) => o !== n); T.ed.removeChip(noteId(tab, n)); renderNotes(tab); changed(); } });
      const el = h('div', { class: 'ink-note', 'data-n': n.n }, num, inp, x);
      el.style.left = n.x / tab.w * 100 + '%'; el.style.top = n.y / tab.h * 100 + '%'; el.style.setProperty('--nc', n.c);
      return el;
    }));
  }
  function wrapLines(g, text, max) {
    const out = []; let line = '';
    for (const w of text.split(/\s+/)) { const t = line ? line + ' ' + w : w; if (g.measureText(t).width > max && line) { out.push(line); line = w; } else line = t; }
    if (line) out.push(line); return out.slice(0, 6);
  }
  function pill(g, x, y, w, hh, r) { g.beginPath(); g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + hh, r); g.arcTo(x + w, y + hh, x, y + hh, r); g.arcTo(x, y + hh, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath(); }
  function drawNotes(g, tab) {
    const k = tab.k;
    for (const n of tab.notes) {
      const r = 11 * k; g.save();
      const text = n.text.trim();
      if (text) {
        g.font = `600 ${14 * k}px -apple-system, "SF Pro Text", sans-serif`;
        const lines = wrapLines(g, text, 380 * k), lh = 19 * k, ph = lines.length * lh + 8 * k;
        const pw = Math.max(...lines.map((l) => g.measureText(l).width)) + 18 * k, px = n.x + r + 4 * k, py = n.y - Math.min(ph / 2, 12 * k);
        pill(g, px, py, pw, ph, Math.min(12 * k, ph / 2)); g.fillStyle = 'rgba(11,15,25,.88)'; g.fill(); g.lineWidth = 1.5 * k; g.strokeStyle = n.c; g.stroke();
        g.fillStyle = '#F1F5F9'; g.textBaseline = 'middle'; lines.forEach((l, i) => g.fillText(l, px + 9 * k, py + 4 * k + lh * (i + 0.5)));
      }
      g.beginPath(); g.arc(n.x, n.y, r, 0, Math.PI * 2); g.fillStyle = n.c; g.fill(); g.lineWidth = 2 * k; g.strokeStyle = 'rgba(11,15,25,.9)'; g.stroke();
      g.fillStyle = '#0B0F19'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.font = `800 ${12 * k}px -apple-system, sans-serif`; g.fillText(String(n.n), n.x, n.y + 0.5 * k);
      g.restore();
    }
  }
  function composite(tab) {
    const ink = h('canvas'); ink.width = tab.w; ink.height = tab.h; const gi = ink.getContext('2d'); for (const s of tab.shapes) drawShape(gi, s);
    const c = h('canvas'); c.width = tab.w; c.height = tab.h; const g = c.getContext('2d');
    g.drawImage(tab.img, 0, 0); g.drawImage(ink, 0, 0); drawNotes(g, tab);
    return c.toDataURL('image/png');
  }

  // ── tool bars (shared by the live overlay and the capture tabs) ──
  function setTool(t) { T.tool = t; syncTools(); }
  function syncTools() {
    for (const b of Z.$$('.tool[data-tool]')) { const on = b.dataset.tool === T.tool; b.classList.toggle('on', on); b.setAttribute('aria-pressed', String(on)); }
    for (const b of Z.$$('.swatch[data-color]')) { const on = b.dataset.color === T.color; b.classList.toggle('on', on); b.setAttribute('aria-pressed', String(on)); }
    for (const b of Z.$$('.wbtn[data-w]')) { const on = Number(b.dataset.w) === T.width; b.classList.toggle('on', on); b.setAttribute('aria-pressed', String(on)); }
    for (const c of Z.$$('canvas.ink-ink, canvas.live-ink')) c.dataset.tool = T.tool;
    for (const s of Z.$$('.ink-stage')) s.classList.toggle('erasing', T.tool === 'eraser' || T.tool === 'pixel');
    const d = activeDoc();
    for (const b of Z.$$('[data-act="undo"]')) b.disabled = !(d && d.undo.length);
    for (const b of Z.$$('[data-act="redo"]')) b.disabled = !(d && d.redo.length);
  }
  function toolbar(doc, live) {
    const tools = TOOLS.filter(([t]) => !(live && t === 'note')).map(([t, ico, name, key, tip]) =>
      h('button', { class: 'tool' + (T.tool === t ? ' on' : ''), type: 'button', 'data-tool': t, 'aria-pressed': String(T.tool === t), title: `${name} (${key}) — ${tip}`, onclick: () => setTool(t) },
        h('span', { class: 'tool-ico', text: ico }), h('span', { class: 'tool-lbl', text: name })));
    const sw = COLORS.map(([c, name]) => h('button', { class: 'swatch' + (T.color === c ? ' on' : ''), type: 'button', 'data-color': c, 'aria-pressed': String(T.color === c), title: name, 'aria-label': 'colour ' + name, style: `background:${c}`, onclick: () => { T.color = c; syncTools(); } }));
    const ws = WIDTHS.map(([w, l]) => h('button', { class: 'wbtn' + (T.width === w ? ' on' : ''), type: 'button', 'data-w': w, 'aria-pressed': String(T.width === w), title: `stroke ${l}`, 'aria-label': `stroke width ${l}`, onclick: () => { T.width = w; syncTools(); } }, h('span', { class: 'wdot w' + w })));
    const clr = h('button', { class: 'chip', type: 'button', text: live ? '✕ Clear ink' : '✕ Clear drawings', title: live ? 'remove all live ink (asks twice)' : 'remove every mark and note but keep the picture (asks twice; Undo brings them back) — to remove the picture use 🗑 Delete capture', onclick: () => confirm2(clr, 'Click again to clear', () => clearDoc(doc)) });
    return h('div', { class: 'ink-bar', role: 'toolbar', 'aria-label': live ? 'live ink tools' : 'capture tools', 'data-no-pan': '' },
      h('div', { class: 'tgroup' }, ...tools), h('div', { class: 'tgroup' }, ...sw), h('div', { class: 'tgroup' }, ...ws),
      h('div', { class: 'tgroup' },
        h('button', { class: 'chip', type: 'button', 'data-act': 'undo', text: '↶ Undo', title: 'undo (⌘Z)', disabled: !doc.undo.length || null, onclick: () => undo(doc) }),
        h('button', { class: 'chip', type: 'button', 'data-act': 'redo', text: '↷ Redo', title: 'redo (⇧⌘Z)', disabled: !doc.redo.length || null, onclick: () => redo(doc) }), clr));
  }

  // ───────────────────────────── live tab: preview bar + ink overlay ─────────────────────────────
  function paintBar() {
    const bar = Z.$('#pbar'); if (!bar) return;
    const errs = T.console.filter((c) => c.level === 'error').length, warns = T.console.length - errs;
    const port = Z.overview && Z.overview.preview && Z.overview.preview.port;
    bar.replaceChildren(
      h('span', { class: 'wl', text: 'WHERE' }), h('span', { class: 'mono small grow ellip', title: T.page ? T.page.url : '', text: T.page ? `dev server :${port} (via inspector proxy :${Z.previewPort}) · “${T.page.title}” · ${T.page.viewport.join('×')}` : (port ? 'loading…' : 'no preview — start or attach a dev server') }),
      h('button', { class: 'chip', type: 'button', text: '⟳', title: 'reload preview', 'aria-label': 'reload preview', onclick: reloadPreview }),
      h('button', { class: 'chip' + (T.inspecting ? ' on' : ''), type: 'button', 'aria-pressed': String(T.inspecting), disabled: !T.ready || null, text: T.inspecting ? '⌖ Inspecting' : '⌖ Inspect', title: 'point at elements (I): click or Enter puts one in the prompt with its values · ↑ ↓ ← → move to parent, child, siblings · Tab reaches what is behind · Esc stops', onclick: toggleInspect }),
      h('button', { class: 'chip ink-toggle' + (T.live.on ? ' on' : ''), type: 'button', 'aria-pressed': String(T.live.on), text: '✎ Ink', title: 'draw on the live preview before capturing (Esc stops); the marks move into the capture, still erasable', onclick: () => toggleInk() }),
      h('button', { class: 'chip', type: 'button', disabled: !T.ready || null, text: '📷 Capture', title: 'screenshot exactly what the preview shows into a new tab here, saved to disk at once (key C)', onclick: capture }),
      h('button', { class: 'chip', type: 'button', disabled: !T.pins || null, text: 'Clear pins', title: 'remove every pin in the preview and its chip in the prompt', onclick: clearPins }),
      h('span', { class: 'chip static' + (errs ? ' warn-text' : ''), tabindex: '0', title: T.console.map((c) => `[${c.level}] ${c.text}`).slice(-8).join('\n') || 'no console messages', text: `console ${errs ? '✕' + errs : '✓'}${warns ? ' ▲' + warns : ''}` }));
    const ib = Z.$('#live-inkbar');
    if (ib) { ib.classList.toggle('hidden', !T.live.on); if (T.live.on) ib.replaceChildren(toolbar(T.live, true), h('span', { class: 'muted small', text: 'Marks stay on screen while the page scrolls; 📷 Capture moves them into the capture.' })); }
    const cv = T.live.canvas; if (cv) cv.classList.toggle('on', T.live.on);
  }
  function clearPins() {
    send({ type: 'clear' }); T.pins = 0;
    for (const c of T.ed.getChips()) if (c.kind === 'element' && c.detail.loadId === T.loadId) T.ed.removeChip(c.id);
    paintBar();
  }
  function startInspect() { send({ type: 'inspect', on: true }); const f = Z.$('#preview'); if (f && f.contentWindow) f.contentWindow.focus(); /* arrow keys go to the page */ }
  function toggleInspect() { T.inspecting = !T.inspecting; if (T.inspecting && T.live.on) toggleInk(false); if (T.inspecting) startInspect(); else send({ type: 'inspect', on: false }); Z.track('reach', 'studio/inspect'); paintBar(); }
  function toggleInk(on = !T.live.on) {
    T.live.on = on;
    if (on) { if (T.inspecting) { T.inspecting = false; send({ type: 'inspect', on: false }); } if (T.tool === 'note') T.tool = 'pen'; Z.track('reach', 'studio/live-ink'); }
    paintBar(); syncTools();
  }
  function sizeLive() {
    const cv = T.live.canvas; if (!cv) return; const r = cv.parentElement.getBoundingClientRect(), dpr = devicePixelRatio || 1;
    if (!r.width || !r.height) return;
    cv.width = Math.round(r.width * dpr); cv.height = Math.round(r.height * dpr); Object.assign(T.live, { px: dpr, uw: r.width, uh: r.height }); redraw(T.live);
  }

  async function capture() {
    const f = Z.$('#preview'); if (!f) return;
    const r = f.getBoundingClientRect(), live = T.live.shapes.slice(), lc = T.live.canvas;
    let dataUrl = null, partial = false;
    if (Z.ChipEditor.hideCard) Z.ChipEditor.hideCard();
    if (Z.state.native) {
      // the live ink is carried over as vectors (still erasable), so keep it out of the pixels
      if (lc && live.length) { lc.style.visibility = 'hidden'; await frames(2); }
      try { const s = await Z.api('/api/snap', { rect: [r.left, r.top, r.width, r.height], viewport: [innerWidth, innerHeight] }); dataUrl = s.dataUrl; } catch (e) { Z.status('native capture failed: ' + e.message, 'warn'); }
      finally { if (lc) lc.style.visibility = ''; }
    }
    if (!dataUrl) {
      const m = await new Promise((res) => { T.pending = res; send({ type: 'capture', id: Date.now() }); setTimeout(() => res(null), 4000); });
      if (m && m.result && m.result.dataUrl) { dataUrl = m.result.dataUrl; partial = true; }
    }
    if (!dataUrl) { Z.status('capture failed', 'warn'); return; }
    const img = await loadImg(dataUrl);
    const tab = newCapture({ dataUrl, img, partial, page: T.page });
    // write it to disk at once so the picture is a real file with a known place
    try {
      const saved = await Z.api('/api/capture', { shot: dataUrl, page: T.page, project: T.project });
      tab.savedDir = saved.dir; tab.file = saved.file;
      Z.status(`capture saved · ${Z.place(saved.file)}`, 'ok');
      refreshSavedCount();
    } catch (e) { Z.status('capture kept in this window only — saving failed: ' + e.message, 'warn'); }
    if (live.length && r.width) {
      const sx = tab.w / r.width, sy = tab.h / r.height;
      tab.shapes = live.map((s) => Object.assign({}, s, s.pts ? { pts: s.pts.map(([x, y]) => [x * sx, y * sy]) } : { x0: s.x0 * sx, y0: s.y0 * sy, x1: s.x1 * sx, y1: s.y1 * sy }, { w: s.w * sx }));
      T.live.shapes = []; T.live.undo = []; T.live.redo = []; redraw(T.live);
      Z.status(`your live ink moved into ${tab.title} — still erasable`, 'ok');
    }
    Z.track('reach', 'studio/capture');
    openTab(tab.id);
  }
  function thumbOf(img) { const c = h('canvas'); c.width = 240; c.height = Math.max(1, Math.round(240 * img.naturalHeight / img.naturalWidth)); c.getContext('2d').drawImage(img, 0, 0, c.width, c.height); return c.toDataURL('image/jpeg', 0.75); }
  function newCapture({ dataUrl, img, partial = false, page = null, at = new Date(), savedDir = null, kind = 'Capture', title = '' }) {
    const tab = { id: 'cap' + (++T.seq), title: `${kind} ${hhmmss(at)}`, long: title, at, shot: dataUrl, img, w: img.naturalWidth, h: img.naturalHeight, k: img.naturalWidth / 900, px: 1, uw: img.naturalWidth, uh: img.naturalHeight, partial, page, shapes: [], notes: [], undo: [], redo: [], savedDir, thumb: thumbOf(img), canvas: null, pz: null };
    T.tabs.push(tab); captureChip(tab); paintCompare();
    return tab;
  }
  function captureChip(tab) {
    T.ed.addChip({ id: 'cap:' + tab.id, kind: 'capture', label: tab.title.replace(/^Capture/, 'capture').replace(/^Saved/, 'saved'), detail: { tab: tab.id, src: tab.thumb, at: tab.at.toLocaleString('en-GB'), url: tab.page && tab.page.url, size: `${tab.w}×${tab.h}`, partial: tab.partial } });
  }

  // ───────────────────────────── tabs ─────────────────────────────
  function paintTabs() {
    const strip = Z.$('#tabs'); if (!strip) return;
    const tab = (id, kids, title, cls = '') => h('div', { class: 'tab' + cls + (T.cur === id ? ' on' : ''), role: 'tab', tabindex: '0', 'aria-selected': String(T.cur === id), title, 'data-tab': id,
      onclick: () => openTab(id), onkeydown: (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openTab(id); } } }, ...kids);
    strip.replaceChildren(
      tab('live', [h('span', { class: 'tab-dot' + (T.ready ? ' live' : '') }), h('span', { class: 'tab-t', text: 'Live' })], T.ready ? 'the running preview (live)' : 'the preview — no page loaded yet'),
      ...T.tabs.map((t) => {
        const x = h('button', { class: 'tab-x', type: 'button', text: '×', 'aria-label': 'delete ' + t.title, title: t.savedDir ? `delete this capture AND its saved bundle ${Z.place(t.savedDir)} (click twice)` : 'delete this capture (click twice)',
          onclick: (e) => { e.stopPropagation(); confirm2(x, '✕ delete?', () => deleteTab(t)); } });
        return tab(t.id, [h('img', { class: 'tab-thumb', src: t.thumb, alt: '' }), h('span', { class: 'tab-t', text: t.title }), t.savedDir ? h('span', { class: 'tab-saved', text: '✓', title: 'saved: ' + Z.place(t.savedDir) }) : null, x],
          `${t.long || t.title} · ${t.w}×${t.h}${t.savedDir ? ' · saved' : ' · not saved yet'}`);
      }),
      tab('saved', [h('span', { class: 'tab-t', text: '🖼 All pictures' + (T.savedCount != null ? ` (${T.savedCount})` : '') })], 'every capture taken, saved on disk — open, find in Finder, delete', ' tab-end'));
  }
  function openTab(id) {
    if (id !== 'live' && id !== 'saved' && !tabById(id)) id = 'live';
    const prev = tabById(T.cur); if (prev && prev.pz) prev.pzs = Object.assign({}, prev.pz.state);
    T.cur = id; if (tabById(id)) T.lastCap = id;
    const lp = Z.$('#tab-live'), cp = Z.$('#tab-cap'), sp = Z.$('#tab-saved'); if (!lp) return;
    lp.classList.toggle('hidden', id !== 'live'); cp.classList.toggle('hidden', !tabById(id)); sp.classList.toggle('hidden', id !== 'saved');
    if (T.capPz) { T.capPz.destroy(); T.capPz = null; }
    if (tabById(id)) renderCapture(tabById(id)); else cp.replaceChildren();
    if (id === 'saved') paintSaved();
    if (id === 'live') requestAnimationFrame(sizeLive);
    paintTabs(); syncTools(); paintImageLine();
  }
  function renderCapture(tab) {
    const pane = Z.$('#tab-cap'); if (!pane) return;
    const base = h('canvas', { class: 'ink-base' }); base.width = tab.w; base.height = tab.h; base.getContext('2d').drawImage(tab.img, 0, 0);
    const ink = h('canvas', { class: 'ink-ink', 'data-tool': T.tool, 'aria-label': 'drawing surface for ' + tab.title });
    ink.width = tab.w; ink.height = tab.h;
    const notes = h('div', { class: 'ink-notes' });
    const stage = h('div', { class: 'ink-stage' }, base, ink, notes); stage.style.aspectRatio = `${tab.w} / ${tab.h}`;
    const view = h('div', { class: 'ink-view well', 'data-c': 'Studio/Ink' }, stage);
    Object.assign(tab, { canvas: ink, notesEl: notes, stage });
    attachInk(ink, tab, view);
    let ctl = null;
    const pz = Z.panzoom(view, { min: 0.25, max: 6, ignore: 'button, input, select, textarea, a, [data-no-pan], canvas, .ink-note', dragTarget: () => false,
      onChange: (s) => { stage.style.transform = `translate(${s.x}px, ${s.y}px) scale(${s.k})`; if (ctl) ctl.update(s); } });
    ctl = Z.zoomControl(pz, view); tab.pz = pz; T.capPz = pz;
    const inPrompt = T.ed.hasChip('cap:' + tab.id);
    const del = h('button', { class: 'btn danger', type: 'button', text: '🗑 Delete capture', title: tab.savedDir ? 'delete this capture and its saved bundle (click twice)' : 'delete this capture (click twice)', onclick: () => confirm2(del, 'Click again to delete', () => deleteTab(tab)) });
    pane.replaceChildren(
      toolbar(tab, false),
      view,
      h('div', { class: 'cap-foot' },
        h('span', { class: 'wl', text: 'WHEN' }), h('span', { class: 'mono small', text: tab.at.toLocaleString('en-GB') }),
        h('span', { class: 'wl', text: 'WHERE' }), h('span', { class: 'mono small ellip grow', title: tab.page ? tab.page.url : '', text: tab.page ? `${tab.page.url} · ${tab.w}×${tab.h}` : `${tab.w}×${tab.h}` }),
        tab.partial ? h('span', { class: 'chip static warn-text', title: 'In browser mode only canvases and images are captured (page text is missing). In the Zorganic app the capture is pixel-exact.', text: '▲ partial capture' }) : null,
        tab.savedDir ? h('span', { class: 'chip static ok-text', title: tab.savedDir, text: '✓ on disk' }) : null,
        tab.savedDir ? h('button', { class: 'btn', type: 'button', title: tab.file || tab.savedDir, text: '📂 Show in Finder', onclick: () => reveal(tab.savedDir) }) : null,
        h('button', { class: 'btn', type: 'button', disabled: inPrompt || null, text: inPrompt ? '🖼 in the prompt' : '📎 Use in prompt', title: 'the last capture chip in the prompt is the picture that is sent', onclick: () => { captureChip(tab); renderCapture(tab); paintImageLine(); } }),
        del),
      h('div', { class: 'muted small hint', text: 'Space+drag or middle-drag pans · ⌘/pinch zooms · 0 resets · ⌘Z undo · ⇧⌘Z redo · P H A B N E X pick tools' }));
    renderNotes(tab); redraw(tab);
    if (tab.pzs) pz.set(tab.pzs.x, tab.pzs.y, tab.pzs.k);
    else requestAnimationFrame(() => { // first open: fit a tall capture into the view
      const vr = view.getBoundingClientRect(), sh = stage.offsetHeight;
      if (vr.height > 40 && sh > vr.height) { const k = Math.max(0.25, (vr.height - 8) / sh); pz.set((vr.width - vr.width * k) / 2, 4, k); }
    });
  }
  async function deleteTab(tab) {
    if (tab.savedDir) {
      try { await Z.api('/api/prompts/delete', { dir: tab.savedDir }); forgetInk(tab.savedDir); Z.status('deleted the capture and its saved bundle', 'ok'); }
      catch (e) { Z.status('could not delete the saved bundle: ' + e.message, 'warn'); return; }
      if (T.bundle && T.bundle.dir === tab.savedDir) { T.bundle = null; paintBundle(); }
      refreshSavedCount();
    }
    closeTab(tab);
  }
  function closeTab(tab) {
    T.ed.removeChip('cap:' + tab.id); for (const n of tab.notes) T.ed.removeChip(noteId(tab, n));
    const i = T.tabs.indexOf(tab); T.tabs = T.tabs.filter((t) => t !== tab); T.cmp = T.cmp.filter((x) => x !== tab.id);
    if (T.lastCap === tab.id) T.lastCap = null;
    if (T.cur === tab.id) openTab((T.tabs[i] || T.tabs[i - 1] || { id: 'live' }).id); else paintTabs();
    paintCompare(); paintImageLine();
  }

  // ── saved bundles ──
  const INK_KEY = 'zorganic.ink.';
  function saveInk(dir, tab) {
    try {
      const v = JSON.stringify({ w: tab.w, h: tab.h, shapes: tab.shapes, notes: tab.notes }); if (v.length > 400000) return;
      localStorage.setItem(INK_KEY + dir, v);
      const idx = JSON.parse(localStorage.getItem(INK_KEY + 'index') || '[]').filter((d) => d !== dir); idx.push(dir);
      while (idx.length > 20) localStorage.removeItem(INK_KEY + idx.shift());
      localStorage.setItem(INK_KEY + 'index', JSON.stringify(idx));
    } catch (e) { /* storage full or disabled: the PNG is still saved */ }
  }
  function forgetInk(dir) { try { localStorage.removeItem(INK_KEY + dir); } catch (e) { /* storage disabled */ } }
  function loadInk(dir) { try { return JSON.parse(localStorage.getItem(INK_KEY + dir) || 'null'); } catch (e) { return null; } }
  const imgUrl = (b, f) => `/api/prompts/image?dir=${encodeURIComponent(b.dir)}&f=${f}`;
  async function reveal(dir) {
    try { const r = await Z.api('/api/prompts/reveal', { dir: dir || '' }); Z.status('opened in Finder · ' + Z.place(r.path), 'ok'); }
    catch (e) { Z.status('could not open Finder: ' + e.message, 'warn'); }
  }
  async function refreshSavedCount() { try { T.savedCount = (await Z.api('/api/prompts')).length; } catch (e) { /* listing failed */ } paintTabs(); }
  async function paintSaved() {
    const pane = Z.$('#tab-saved'); if (!pane) return;
    pane.replaceChildren(h('div', { class: 'muted small', text: 'loading saved bundles…' }));
    let list;
    try { list = await Z.api('/api/prompts'); } catch (e) { pane.replaceChildren(Z.empty('Could not list saved bundles: ' + e.message)); return; }
    T.savedCount = list.length; paintTabs();
    const folder = (Z.state.security && Z.state.security.data_dir ? Z.state.security.data_dir + '/prompts' : 'prompts');
    const head = h('div', { class: 'saved-head' },
      h('span', { class: 'wl', text: 'WHERE' }), h('span', { class: 'mono small grow', title: folder, text: Z.place(folder) + ` · ${list.length} picture folder${list.length === 1 ? '' : 's'}` }),
      h('button', { class: 'btn', type: 'button', text: '📂 Open folder in Finder', onclick: () => reveal('') }));
    if (!list.length) { pane.replaceChildren(head, Z.empty('No captures yet. Press 📷 Capture in the Live tab — each capture is saved here at once.')); return; }
    pane.replaceChildren(head, h('div', { class: 'saved-grid' }, ...list.map((b) => {
      const img = (b.images || []).includes('annotated.png') ? 'annotated.png' : (b.images || []).includes('shot.png') ? 'shot.png' : null;
      const del = h('button', { class: 'btn danger', type: 'button', text: '🗑 Delete', title: 'delete this bundle folder (click twice)', onclick: () => confirm2(del, 'Click again to delete', async () => {
        try { await Z.api('/api/prompts/delete', { dir: b.dir }); forgetInk(b.dir); for (const t of T.tabs.filter((x) => x.savedDir === b.dir)) closeTab(t); if (T.bundle && T.bundle.dir === b.dir) { T.bundle = null; paintBundle(); } Z.status('bundle deleted', 'ok'); paintSaved(); }
        catch (e) { Z.status(e.message, 'warn'); }
      }) });
      const when = typeof b.t === 'number' ? (b.t < 1e12 ? b.t : b.t / 1000) : b.t;
      return h('article', { class: 'saved card', 'data-c': 'Studio/Saved' },
        img ? h('img', { class: 'saved-img', src: imgUrl(b, img), alt: 'bundle picture', loading: 'lazy' }) : h('div', { class: 'saved-img none', text: 'no picture' }),
        h('div', { class: 'saved-meta' },
          h('div', { class: 'saved-title', title: b.title || b.name, text: b.title || b.name }),
          h('div', { class: 'row gap wrap' }, h('span', { class: 'wl', text: 'TO' }), ...(b.to || []).slice(0, 4).map((a) => Z.actor(a, { size: 16 })), (b.to || []).length > 4 ? h('span', { class: 'small muted', text: `+${b.to.length - 4}` }) : null),
          h('div', { class: 'row gap wrap small' },
            h('span', { class: 'wl', text: 'ANSWERS' }), h('span', { class: (b.answers || []).length ? 'ok-text' : 'muted', title: (b.answers || []).join('\n') || 'no answers yet', text: String((b.answers || []).length) }),
            h('span', { class: 'wl', text: 'SIZE' }), h('span', { class: 'mono', text: Z.bytes(b.bytes) }),
            h('span', { class: 'wl', text: 'WHEN' }), h('span', { title: b.name, text: Z.ago(when) }))),
        h('div', { class: 'row gap' }, h('button', { class: 'btn', type: 'button', disabled: !img || null, text: '↗ Open', title: 'open as a capture tab you can draw and write on', onclick: () => openSaved(b) }), del));
    })));
  }
  async function openSaved(b) {
    const have = T.tabs.find((t) => t.savedDir === b.dir); if (have) { openTab(have.id); return; }
    const ink = loadInk(b.dir), imgs = b.images || [];
    const f = ink && imgs.includes('shot.png') ? 'shot.png' : imgs.includes('annotated.png') ? 'annotated.png' : 'shot.png';
    try {
      const im = await loadImg(imgUrl(b, f));
      const c = h('canvas'); c.width = im.naturalWidth; c.height = im.naturalHeight; c.getContext('2d').drawImage(im, 0, 0);
      const dataUrl = c.toDataURL('image/png'), img = await loadImg(dataUrl);
      const at = typeof b.t === 'number' ? new Date(b.t < 1e12 ? b.t * 1000 : b.t) : new Date();
      const tab = newCapture({ dataUrl, img, at, savedDir: b.dir, kind: 'Saved', title: b.title || b.name });
      if (ink && f === 'shot.png' && ink.w === tab.w) { tab.shapes = ink.shapes || []; tab.notes = (ink.notes || []).map((n) => Object.assign({}, n, { n: ++T.noteSeq })); syncNoteChips(tab); }
      else if (f === 'annotated.png') Z.status('opened the annotated picture — earlier marks are part of the image now', 'ok');
      openTab(tab.id);
    } catch (e) { Z.status('could not open the bundle: ' + e.message, 'warn'); }
  }

  // ───────────────────────────── compare ─────────────────────────────
  async function compare(a, b) {
    const [A, B] = [a.img, b.img];
    const w = Math.min(A.naturalWidth, B.naturalWidth, 900), hgt = Math.round(w * A.naturalHeight / A.naturalWidth);
    const ctx = (img) => { const c = h('canvas'); c.width = w; c.height = hgt; c.getContext('2d').drawImage(img, 0, 0, w, hgt); return c; };
    const ca = ctx(A), cb = ctx(B), diff = h('canvas'); diff.width = w; diff.height = hgt;
    const da = ca.getContext('2d').getImageData(0, 0, w, hgt).data, db = cb.getContext('2d').getImageData(0, 0, w, hgt).data;
    const g = diff.getContext('2d'); g.drawImage(cb, 0, 0); g.fillStyle = 'rgba(11,15,25,.55)'; g.fillRect(0, 0, w, hgt);
    const out = g.getImageData(0, 0, w, hgt); let changedPx = 0;
    for (let i = 0; i < da.length; i += 4) {
      if (Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]) > 48) { changedPx++; out.data[i] = 245; out.data[i + 1] = 158; out.data[i + 2] = 11; out.data[i + 3] = 255; }
    }
    g.putImageData(out, 0, 0);
    return h('div', { class: 'cmp', 'data-c': 'Studio/Compare' }, h('div', { class: 'row gap wrap' }, h('strong', { text: `${(changedPx / (w * hgt) * 100).toFixed(2)}% of pixels changed` }), h('span', { class: 'muted small', text: `${hhmmss(a.at)} → ${hhmmss(b.at)} · amber = changed` })), h('div', { class: 'cmp-grid' }, ca, cb, diff));
  }
  function paintCompare() {
    const box = T.ui && T.ui.cmp; if (!box) return;
    if (T.tabs.length < 2) { box.replaceChildren(); return; }
    const out = h('div', { class: 'cmp-out' });
    box.replaceChildren(h('div', { class: 'wl', text: 'COMPARE — pick two captures (pixel diff)' }),
      h('div', { class: 'thumbs' }, ...T.tabs.map((t) => h('button', { class: 'thumb-btn' + (T.cmp.includes(t.id) ? ' on' : ''), type: 'button', 'aria-pressed': String(T.cmp.includes(t.id)), title: t.title, onclick: () => { T.cmp = T.cmp.includes(t.id) ? T.cmp.filter((x) => x !== t.id) : [...T.cmp, t.id].slice(-2); paintCompare(); } },
        h('img', { class: 'thumb', src: t.thumb, alt: t.title }), h('span', { class: 'small mono', text: hhmmss(t.at) })))), out);
    if (T.cmp.length === 2) { const [a, b] = T.cmp.map(tabById).sort((x, y) => x.at - y.at); compare(a, b).then((el) => out.replaceChildren(el)); }
  }

  // ───────────────────────────── composer ─────────────────────────────
  function imageTab() {
    const caps = T.ed.getChips().filter((c) => c.kind === 'capture').map((c) => tabById(c.detail.tab)).filter(Boolean);
    return caps.length ? caps[caps.length - 1] : tabById(T.cur) || null;
  }
  function paintImageLine() {
    const el = T.ui && T.ui.img; if (!el) return;
    const tab = imageTab(), n = T.ed.getChips().filter((c) => c.kind === 'capture').length;
    el.replaceChildren(h('span', { class: 'wl', text: 'PICTURE' }), tab
      ? h('span', { class: 'small', text: `${tab.title} · ${tab.shapes.length} mark${tab.shapes.length === 1 ? '' : 's'} · ${tab.notes.length} note${tab.notes.length === 1 ? '' : 's'}${n > 1 ? ' · the last capture chip is sent (one picture per bundle)' : ''}` })
      : h('span', { class: 'small muted', text: 'none — 📷 Capture adds one (optional)' }));
    paintActions();
  }
  const sig = () => { const t = imageTab(); return JSON.stringify([T.ed.getText(), T.ui.why.value, T.to, t && t.id, t && snap(t)]); };
  function selectedModels() { return (T.to || []).map((id) => ({ id, a: agentOf(id) })).map(({ id, a }) => ({ id, model: a ? a.model : '' })); }
  function paintActions() {
    const u = T.ui; if (!u) return;
    const ai = Z.state.ai || {}, keyOk = ai.key_in_keychain;
    const able = selectedModels().filter((m) => m.model && !NONE.test(m.model));
    u.send.disabled = !(T.to || []).length;
    u.ask.disabled = !able.length || !keyOk;
    u.ask.title = !keyOk ? `no ${ai.provider || 'AI'} key in the Keychain — Settings › AI` : able.length ? 'each agent answers with its own model: ' + able.map((m) => `${Z.nameOf(m.id)} → ${shortModel(m.model)}`).join(' · ') : 'none of the chosen agents has an AI model (they only run commands)';
    u.ask.textContent = able.length ? `✨ Ask with their models (${able.length})` : '✨ Ask with their models';
  }
  async function loadAgents() {
    const [sch, learn] = await Promise.all([Z.api('/api/schedule').catch(() => null), Z.api('/api/learn').catch(() => null)]);
    T.agents = sch && sch.agents ? sch.agents : [...Z.personas.values()].map((p) => ({ id: p.id, name: p.name, short: p.short, kind: 'swarm', model: '', parent: null }));
    T.learn = learn;
    if (!T.to) {
      let stored = null; try { stored = JSON.parse(localStorage.getItem('zorganic.studio.to') || 'null'); } catch (e) { /* ignore */ }
      const ok = (id) => T.agents.some((a) => a.id === id);
      T.to = (stored || []).filter(ok);
      if (!T.to.length) { const d = learn && learn.default_recipient; T.to = [ok(d) ? d : ok('agent:programmer') ? 'agent:programmer' : (T.agents[0] || {}).id].filter(Boolean); }
    }
    paintRecipients();
  }
  function toggleTo(id) {
    T.to = T.to.includes(id) ? T.to.filter((x) => x !== id) : [...T.to, id];
    try { localStorage.setItem('zorganic.studio.to', JSON.stringify(T.to)); } catch (e) { /* ignore */ }
    paintRecipients();
  }
  function rcpt(a, sub) {
    const on = T.to.includes(a.id), none = !a.model || NONE.test(a.model), first = T.to[0] === a.id;
    return h('button', { class: 'rcpt' + (on ? ' on' : '') + (none ? ' nomodel' : '') + (sub ? ' sub' : ''), type: 'button', 'aria-pressed': String(on),
      title: none ? `${a.name} — ${a.model || 'no model'}: this agent cannot answer with AI; it will receive the bundle as a task` : `${a.name}${a.focus ? ' · ' + a.focus : ''} · answers with ${a.model} (${a.model_source || 'default'})${on ? (first ? ' · gets it as TO' : ' · gets it as ALSO') : ''}`,
      onclick: () => toggleTo(a.id) },
      on ? h('span', { class: 'rcpt-role', text: first ? 'TO' : '+' }) : null,
      Z.glyph('agent', Z.monogram(a.short || a.name), Z.hueOf(a.id), 16),
      h('span', { class: 'rcpt-n', text: (sub ? '↳ ' : '') + (a.short || a.name) }),
      h('span', { class: 'rcpt-m mono', text: none ? (a.model || 'none — runs commands only') : shortModel(a.model) }));
  }
  function paintRecipients() {
    const u = T.ui; if (!u || !T.agents) return;
    const top = T.agents.filter((a) => !a.parent), subs = T.agents.filter((a) => a.parent);
    const open = subs.some((a) => T.to.includes(a.id));
    u.rcpts.replaceChildren(h('div', { class: 'rcpt-row' }, ...top.map((a) => rcpt(a, false))),
      subs.length ? h('details', { class: 'rcpt-subs', open: open || null }, h('summary', { text: `Sub-agents (${subs.length})` }), h('div', { class: 'rcpt-row' }, ...subs.map((a) => rcpt(a, true)))) : null);
    const rules = ((T.learn && T.learn.rules) || []).filter((r) => !r.agent || r.agent === T.to[0]);
    u.rules.replaceChildren(rules.length
      ? h('span', { class: 'small learn-line', tabindex: '0', title: rules.map((r) => `• ${r.note}${r.agent ? ' (for ' + Z.nameOf(r.agent) + ')' : ''}`).join('\n'), text: `📘 ${rules.length} learned rule${rules.length === 1 ? '' : 's'} will be attached` })
      : h('span', { class: 'small muted', text: 'No learned rules yet — 👍 / 👎 / correction / rule on any event teaches Zorganic.' }));
    paintActions();
  }

  /** Everything the composer knows, in the shape /api/prompt expects. */
  function promptBody(withImages) {
    const to = (T.to || []).filter(Boolean), tab = imageTab(), chips = T.ed.getChips();
    const notes = tab ? tab.notes.filter((n) => n.text.trim()) : [];
    const extra = chips.filter((c) => c.kind === 'note' && (!tab || c.detail.tab !== tab.id) && (c.detail.text || '').trim());
    let note = T.ed.getText();
    if (notes.length || extra.length) note += '\n\nNotes on the picture (numbered markers):\n' + notes.map((n) => `${n.n}. ${n.text.trim()}`).join('\n') + (extra.length ? '\n' + extra.map((c) => `${c.detail.n}. ${c.detail.text.trim()} (on capture ${c.detail.capture}, not in this picture)`).join('\n') : '');
    const elements = elementChips().map((c) => { const { n, stale, loadId, ...el } = c.detail; return el; });
    const marked = tab && (tab.shapes.length || tab.notes.length);
    return { dir: tab ? tab.savedDir || '' : '', project: T.project, to: to[0] || '', also: to.slice(1), note: note.trim(), why: T.ui.why.value, elements, page: (tab && tab.page) || T.page, console: T.console.slice(-20),
      shot: withImages && tab ? tab.shot : '', annotated: withImages && marked ? composite(tab) : '' };
  }
  // ── the exact prompt: always ready to copy, rebuilt when you stop typing ──
  async function buildExact() {
    const body = promptBody(false), key = JSON.stringify(body);
    if (T.exact && T.exactSig === key) return T.exact;
    const ids = elementChips().map((c) => c.id), r = await Z.api('/api/prompt/preview', body);
    ids.forEach((id, i) => T.places.set(id, r.places[i] || []));
    T.exact = r; T.exactSig = key;
    paintTargets(); paintExact();
    return r;
  }
  function queueExact() {
    clearTimeout(T.exactT);
    paintTargets();
    if (!T.ed.getText()) { T.exact = null; T.exactSig = ''; paintExact(); return; }
    T.exactT = setTimeout(() => { if (Z.view === 'studio') buildExact().catch((e) => Z.status('prompt: ' + e.message, 'warn')); }, 450);
  }
  function paintExact() {
    const u = T.ui; if (!u) return;
    const has = !!T.ed.getText();
    u.copy.disabled = u.goal.disabled = !has;
    u.exact.querySelector('summary').textContent = T.exact ? `Exact prompt · ${Z.num(T.exact.markdown.length)} characters` : 'Exact prompt';
    u.exactText.textContent = T.exact ? T.exact.markdown : 'Write what should change, and pick elements with ⌖ Inspect.';
  }
  async function copyExact() {
    try {
      const r = await buildExact();
      try { await navigator.clipboard.writeText(r.markdown); }
      catch (e) { // clipboard API refused: select a hidden text area instead
        const t = h('textarea', { class: 'offscreen' }); t.value = r.markdown; document.body.append(t); t.select(); const ok = document.execCommand('copy'); t.remove(); if (!ok) throw new Error('the browser blocked the clipboard — open “Exact prompt” and copy it there');
      }
      Z.toast(`Prompt copied · ${elementChips().length} target(s)`, 'ok'); Z.track('reach', 'studio/copy');
    } catch (e) { Z.toast(e.message, 'warn'); }
  }
  /** Hand the prompt to the relay: opens the goal form with everything filled in. */
  async function toGoal() {
    try {
      const r = await buildExact(), first = T.ed.getText().split('\n')[0].replace(/@\[([^\]]+)\]/g, '$1');
      const dirs = [...new Set(r.places.map((p) => p[0]).filter(Boolean).map((p) => p.path.split('/').slice(0, -1).join('/')).filter(Boolean))];
      Z.fleetDraft = { path: pathOf(), title: first.slice(0, 120), why: T.ui.why.value, detail: r.markdown, zone: dirs, recipe: 'one' };
      Z.go('fleet');
    } catch (e) { Z.toast(e.message, 'warn'); }
  }

  async function save(mode = 'send') {
    const to = (T.to || []).filter(Boolean);
    if (!to.length) { Z.status('choose at least one agent under SEND TO', 'warn'); return null; }
    const tab = imageTab(), body = promptBody(true);
    if (!body.note && !body.elements.length && !body.shot) { Z.status('nothing to send yet — type, pick an element or capture', 'warn'); return null; }
    T.ui.send.disabled = true;
    try {
      const b = await Z.api('/api/prompt', body);
      T.bundle = Object.assign(b, { to, tab: tab && tab.id, at: new Date() }); T.bundleSig = sig();
      if (tab) { tab.savedDir = b.dir; saveInk(b.dir, tab); }
      if (mode === 'send') Z.status(`sent to ${to.map(Z.nameOf).join(', ')}`, 'ok');
      Z.track('reach', 'studio/prompt');
      paintBundle(); paintTabs(); refreshSavedCount(); Z.poll();
      return T.bundle;
    } catch (e) { Z.status(e.message, 'warn'); return null; }
    finally { paintActions(); }
  }
  async function askAll() {
    if (!T.bundle || T.bundleSig !== sig()) { if (!await save('quiet')) return; }
    const sel = selectedModels(), able = sel.filter((m) => m.model && !NONE.test(m.model)).map((m) => m.id);
    const tasks = sel.filter((m) => !m.model || NONE.test(m.model)).map((m) => ({ agent: m.id, model: m.model || 'none', state: 'task' }));
    const dir = T.bundle.dir, after = (Z.overview && Z.overview.last_seq) || 0;
    if (!able.length) { T.asks = { dir, after, error: 'none of the chosen agents has an AI model — they received the bundle as a task', rows: tasks }; paintAsks(); return; }
    try {
      const r = await Z.api('/api/prompt/ask', { dir, agents: able });
      T.asks = { dir, after, rows: (r.pending || []).map((p) => ({ agent: p.agent, model: p.model, state: 'pending', t0: Date.now(), text: '' })).concat(tasks) };
      Z.status(`asked ${T.asks.rows.filter((x) => x.state === 'pending').length} agent(s) — answers arrive in the feed`, 'live');
      Z.track('reach', 'studio/ask');
    } catch (e) { T.asks = { dir, after, error: e.message, rows: tasks }; Z.status(e.message, 'warn'); }
    paintAsks();
  }
  function onOverview(o) {
    if (o.preview && o.preview.port !== T.lastPort) {
      const had = T.lastPort !== undefined; T.lastPort = o.preview.port;
      // the preview target changed (attached / started elsewhere): load it now instead of showing the stale page
      if (Z.view === 'studio') { if (had) reloadPreview(); paintBar(); }
    }
    if (!T.asks || !T.asks.rows.some((r) => r.state === 'pending')) return;
    let ch = false;
    for (const e of o.events || []) {
      if (e.seq <= T.asks.after || (e.where !== T.asks.dir && !(e.payload && e.payload.bundle === T.asks.dir))) continue;
      const row = T.asks.rows.find((r) => r.agent === e.from && r.state === 'pending'); if (!row) continue;
      if (e.status === 'ok') { row.state = 'answered'; row.text = e.what; row.why = e.why; ch = true; }
      else if (['error', 'denied', 'warn'].includes(e.status)) { row.state = 'failed'; row.text = e.what; ch = true; }
    }
    if (ch || Z.view === 'studio') paintAsks();
  }
  function paintAsks() {
    const box = T.ui && T.ui.asks; if (!box) return;
    if (!T.asks) { box.replaceChildren(); return; }
    const st = { pending: 'pending', answered: 'ok', failed: 'error', task: 'info' };
    box.replaceChildren(h('div', { class: 'wl', text: 'ANSWERS — each agent with its own model' }),
      T.asks.error ? h('div', { class: 'small warn-text', text: T.asks.error }) : null,
      ...T.asks.rows.map((r) => h('div', { class: 'ask-row card st-border-' + st[r.state] },
        h('div', { class: 'row gap' }, Z.actor(r.agent, { size: 16 }), h('span', { class: 'mono small model-badge', text: shortModel(r.model) }), h('span', { class: 'grow' }), Z.statusChip(st[r.state]),
          r.state === 'pending' ? h('span', { class: 'mono small muted', text: Z.secs(Date.now() - r.t0) }) : null),
        h('div', { class: 'small' + (r.state === 'task' ? ' muted' : ''), text: r.state === 'task' ? 'no AI model — received the bundle as a task' : r.state === 'pending' ? 'asking…' : r.text }),
        r.why ? h('div', { class: 'small why', text: r.why }) : null)));
  }
  function paintBundle() {
    const box = T.ui && T.ui.bundle; if (!box) return;
    const b = T.bundle; if (!b) { box.replaceChildren(); return; }
    box.replaceChildren(h('div', { class: 'bundle card' },
      h('div', { class: 'row gap wrap' }, h('span', { class: 'wl', text: 'SAVED' }), h('span', { class: 'ok-text small', text: '✓ ' + hhmmss(b.at) }), h('span', { class: 'wl', text: 'TO' }), ...b.to.map((a) => Z.actor(a, { size: 16 }))),
      h('div', { class: 'mono small ellip', title: b.dir, text: Z.place(b.dir) }),
      h('div', { class: 'wl', text: `SOURCE CANDIDATES (${(b.sources || []).length})${(b.terms || []).length ? ' for: ' + b.terms.join(', ') : ''}` }),
      ...(b.sources || []).map((s) => h('div', { class: 'mono small src', text: `${s.path.split('/').slice(-3).join('/')}:${s.line} — ${s.text}` })),
      h('details', {}, h('summary', { text: 'prompt.md' }), h('pre', { class: 'md small', text: b.markdown }))));
  }
  function paintChanges() {
    if (!T.ui) return;
    Z.api('/api/project/changes?project=' + encodeURIComponent(T.project)).then((c) => { T.ui.changes.textContent = `HEAD ${c.head}\n${c.status || '(clean)'}\n${c.diffstat}`; }).catch((e) => { T.ui.changes.textContent = 'working tree unavailable: ' + e.message; });
  }
  function onChipClick(c) {
    if (c.kind === 'element') {
      if (c.detail.stale || c.detail.loadId !== T.loadId) { Z.status('the preview reloaded since this pick — its pin is gone (hover the chip for its details)', 'warn'); return; }
      openTab('live'); send({ type: 'highlight', n: c.detail.n });
    } else if (c.kind === 'note' || c.kind === 'capture') {
      if (!tabById(c.detail.tab)) { Z.status('that capture tab was closed', 'warn'); return; }
      openTab(c.detail.tab);
      if (c.kind === 'note') { const el = Z.$(`.ink-note[data-n="${c.detail.n}"]`); if (el) { el.classList.remove('flash'); void el.offsetWidth; el.classList.add('flash'); const i = el.querySelector('input'); if (i) i.focus(); } }
    }
  }
  function buildComposer() {
    const host = h('div', { class: 'prompt-box', 'data-c': 'Studio/Prompt' });
    T.ed = Z.ChipEditor(host, {
      placeholder: 'What should change? Pick elements with ⌖ Inspect, then write around them: “make [save button] bigger”',
      label: 'prompt: what should change',
      describe: describeChip,
      onChange: () => { if (!T.chgRaf) T.chgRaf = requestAnimationFrame(() => { T.chgRaf = 0; paintImageLine(); queueExact(); }); },
      onRemove: (c) => { if (c.kind === 'element' && c.detail.loadId === T.loadId && !c.detail.stale) send({ type: 'unpin', n: c.detail.n }); },
      onChipClick, onSubmit: () => save('send'),
    });
    const why = h('input', { type: 'text', placeholder: 'WHY (optional): the reason the agent should know', 'aria-label': 'why' });
    const sendB = h('button', { class: 'btn primary', type: 'button', text: 'Save & send', title: 'writes prompt.md + pictures and posts it to every chosen agent (⌘↩ in the prompt)', onclick: () => save('send') });
    const askB = h('button', { class: 'btn', type: 'button', text: '✨ Ask with their models', onclick: askAll });
    why.addEventListener('input', () => queueExact());
    const copyB = h('button', { class: 'btn primary', type: 'button', text: '⧉ Copy exact prompt', title: 'the task, each target with its values and source line, the rules — ready to paste into any AI', disabled: true, onclick: copyExact });
    const goalB = h('button', { class: 'btn', type: 'button', text: '⚑ Make it a goal', title: 'give it to the relay: agents do it step by step', disabled: true, onclick: toGoal });
    const exactText = h('pre', { class: 'md small exact-t', tabindex: '0' });
    const u = T.ui = { why, send: sendB, ask: askB, copy: copyB, goal: goalB, exactText, exact: h('details', { class: 'sec exact' }, h('summary', { text: 'Exact prompt' }), exactText), targets: h('div', { class: 'tgs hidden' }), img: h('div', { class: 'row gap wrap img-line' }), rcpts: h('div', { class: 'rcpts' }), rules: h('div', { class: 'rules-line' }), asks: h('div', { class: 'asks' }), bundle: h('div'), cmp: h('div', { class: 'cmp-sec' }), changes: h('pre', { class: 'small term', text: '…' }) };
    u.root = h('aside', { id: 'composer', class: 'composer well scroll', 'data-c': 'Studio/Composer' },
      h('h2', { text: 'Prompt' }),
      host, u.targets, u.img,
      h('label', { class: 'field' }, h('span', { class: 'wl', text: 'WHY' }), why),
      h('div', { class: 'row gap wrap' }, copyB, goalB,
        h('button', { class: 'btn ghost', type: 'button', text: 'Clear', title: 'empty the prompt box (pins and captures stay)', onclick: (e) => confirm2(e.currentTarget, 'Click again to clear', () => { T.ed.clear(); paintImageLine(); }) })),
      u.exact,
      h('details', { class: 'sec' }, h('summary', { text: 'Send it to agents as a message' }), u.rcpts, u.rules, h('div', { class: 'row gap wrap' }, sendB, askB)),
      u.asks, u.bundle, u.cmp,
      h('details', { class: 'sec' }, h('summary', { text: 'Working tree — what you changed' }), u.changes));
  }

  // ───────────────────────────── keyboard ─────────────────────────────
  document.addEventListener('keydown', (e) => {
    if (Z.view !== 'studio' || e.target.closest('input,textarea,select,[contenteditable]')) return;
    const doc = activeDoc();
    if ((e.metaKey || e.ctrlKey) && (e.key === 'z' || e.key === 'Z')) { if (doc) { e.preventDefault(); (e.shiftKey ? redo : undo)(doc); } return; }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if ((e.key === 'i' || e.key === 'I') && T.cur === 'live' && T.ready) { toggleInspect(); return; }
    if ((e.key === 'c' || e.key === 'C') && T.cur === 'live' && T.ready) { e.preventDefault(); capture(); return; }
    if (e.key === 'Escape' && T.live.on && T.cur === 'live') { toggleInk(false); return; }
    if (!doc) return;
    const t = TOOLS.find((x) => x[3] === e.key.toUpperCase()); if (t && !(doc === T.live && t[0] === 'note')) { e.preventDefault(); setTool(t[0]); }
  });
  Z.hooks.push(onOverview);

  // ───────────────────────────── view ─────────────────────────────
  Z.register('studio', {
    title: 'Studio',
    async render() {
      if (!Z.graph) await Z.refreshGraph();
      await refreshProjects();
      if (!T.ui) buildComposer();
      const deno = T.projects.filter((p) => p.props.toolchain === 'deno');
      T.project = T.project || localStorage.getItem('zorganic.studio') || (deno.find((p) => p.name === 'Mytherrania') || deno[0] || T.projects[0] || {}).id;
      const psel = h('select', { 'aria-label': 'Project', onchange: async (e) => { T.project = e.target.value; localStorage.setItem('zorganic.studio', T.project); await paintTop(); paintChanges(); } },
        ...['deno', 'npm', 'cargo', 'folder'].flatMap((tc) => { const ps = T.projects.filter((p) => p.props.toolchain === tc); return ps.length ? [h('optgroup', { label: tc === 'deno' ? 'Deno 2' : tc }, ...ps.map((p) => h('option', { value: p.id, text: p.name, selected: p.id === T.project })))] : []; }));
      Z.$('#top-extra').append(h('span', { class: 'wl', text: 'PROJECT' }), psel);
      const liveInk = h('canvas', { id: 'live-ink', class: 'live-ink' + (T.live.on ? ' on' : ''), 'data-tool': T.tool, 'aria-label': 'ink over the live preview' });
      T.live.canvas = liveInk; attachInk(liveInk, T.live, null);
      const wrap = h('div', { class: 'live-wrap' }, h('iframe', { id: 'preview', src: ORIGIN + '/', title: 'Project preview', 'data-c': 'Studio/Preview' }), liveInk);
      T.ready = false; T.inspecting = false; T.pins = 0; T.loadId++; staleElements();
      Z.$('#view').append(h('div', { class: 'studio studio5' },
        h('div', { class: 'stage5 plane' },
          h('div', { id: 'tabs', class: 'tabs', role: 'tablist', 'aria-label': 'Live preview and captures' }),
          h('div', { id: 'tab-live', class: 'tabpane live-pane', role: 'tabpanel' },
            h('div', { id: 'studio-controls', class: 'studio-controls' }), h('div', { id: 'pbar', class: 'pbar' }), h('div', { id: 'live-inkbar', class: 'live-inkbar hidden' }), wrap,
            h('details', { class: 'devlog-wrap' }, h('summary', { text: 'Dev server output' }), h('pre', { id: 'devlog', class: 'term small' }))),
          h('div', { id: 'tab-cap', class: 'tabpane cap-pane hidden', role: 'tabpanel' }),
          h('div', { id: 'tab-saved', class: 'tabpane saved-pane scroll hidden', role: 'tabpanel' })),
        T.ui.root));
      if (T.ro) T.ro.disconnect();
      T.ro = new ResizeObserver(sizeLive); T.ro.observe(wrap);
      await paintTop(); paintBar(); openTab(T.cur);
      paintTargets(); paintExact(); paintRecipients(); paintAsks(); paintBundle(); paintCompare(); paintChanges(); paintImageLine();
      loadAgents(); refreshSavedCount();
    },
    leave() {
      if (T.inspecting) { T.inspecting = false; send({ type: 'inspect', on: false }); }
      if (T.capPz) { T.capPz.destroy(); T.capPz = null; }
      if (T.ro) { T.ro.disconnect(); T.ro = null; }
      if (Z.ChipEditor.hideCard) Z.ChipEditor.hideCard();
    },
  });
})();
