// Zorganic inspector — injected by the preview proxy into the user's project.
// Talks ONLY to the Zorganic Studio window that embeds it, via postMessage
// with an origin check on both sides. It never calls the network.
(() => {
  'use strict';
  if (window.__ZORGANIC_INSPECTOR__) return;
  const me = document.currentScript;
  const PARENT = (me && me.dataset.zorganicParent) || '';
  const embedded = window.parent !== window;
  const S = { on: false, pins: [], hover: null, errors: [] };
  window.__ZORGANIC_INSPECTOR__ = S;

  // WebGL canvases keep their last frame so a capture is not black.
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, attrs) {
    if (/webgl/i.test(String(type))) attrs = Object.assign({}, attrs || {}, { preserveDrawingBuffer: true });
    return getContext.call(this, type, attrs);
  };

  const send = (msg) => { if (embedded && PARENT) window.parent.postMessage(Object.assign({ source: 'zorganic-inspector' }, msg), PARENT); };

  // Console + error capture (what the developer would see in DevTools).
  const ce = console.error.bind(console), cw = console.warn.bind(console);
  const note = (level, text) => {
    const e = { level, text: String(text).slice(0, 400), t: Date.now() };
    S.errors.push(e); if (S.errors.length > 50) S.errors.shift();
    send({ type: 'zorganic:console', entry: e });
  };
  console.error = (...a) => { note('error', a.map(String).join(' ')); ce(...a); };
  console.warn = (...a) => { note('warn', a.map(String).join(' ')); cw(...a); };
  window.addEventListener('error', (e) => note('error', `${e.message} @ ${(e.filename || '').split('/').pop()}:${e.lineno}`));
  window.addEventListener('unhandledrejection', (e) => note('error', 'unhandled rejection: ' + (e.reason && e.reason.message || e.reason)));

  let reticle, label;
  const el = (cls) => { const d = document.createElement('div'); d.className = cls; document.documentElement.appendChild(d); return d; };
  const place = (box, r) => Object.assign(box.style, { left: r.left - 2 + 'px', top: r.top - 2 + 'px', width: r.width + 4 + 'px', height: r.height + 4 + 'px' });

  function selectorOf(node) {
    const parts = [];
    for (let e = node; e && e.nodeType === 1 && e !== document.documentElement && parts.length < 6; e = e.parentElement) {
      let p = e.tagName.toLowerCase();
      if (e.id) { parts.unshift(p + '#' + CSS.escape(e.id)); break; }
      const cls = [...e.classList].filter((c) => !c.startsWith('zorganic')).slice(0, 2);
      if (cls.length) p += '.' + cls.map((c) => CSS.escape(c)).join('.');
      const sib = e.parentElement ? [...e.parentElement.children].filter((x) => x.tagName === e.tagName) : [];
      if (sib.length > 1) p += `:nth-of-type(${sib.indexOf(e) + 1})`;
      parts.unshift(p);
    }
    return parts.join(' > ');
  }

  // Framework component chain when the page exposes one (React dev, Vue 3).
  function components(node) {
    const out = [];
    for (let e = node; e && out.length < 8; e = e.parentElement) {
      const fk = Object.keys(e).find((k) => k.startsWith('__reactFiber$'));
      if (fk) {
        for (let f = e[fk]; f && out.length < 8; f = f.return) {
          const t = f.type; const n = t && (t.displayName || t.name);
          if (n && typeof t !== 'string' && !out.includes(n)) out.push(n);
        }
        break;
      }
      const v = e.__vueParentComponent;
      if (v) { for (let c = v; c && out.length < 8; c = c.parent) { const n = c.type && (c.type.name || c.type.__name); if (n) out.push(n); } break; }
      if (e.dataset && e.dataset.component) out.push(e.dataset.component);
    }
    return out;
  }

  const STYLE_KEYS = ['display', 'position', 'width', 'height', 'margin', 'padding', 'color', 'background-color', 'font-family', 'font-size', 'font-weight', 'line-height', 'border-radius', 'z-index', 'opacity', 'transform'];
  function describe(node, x, y) {
    const r = node.getBoundingClientRect();
    const cs = getComputedStyle(node);
    const attrs = {};
    for (const a of node.attributes) if (!a.name.startsWith('on') && a.name !== 'style') attrs[a.name] = a.value.slice(0, 160);
    const d = {
      selector: selectorOf(node), tag: node.tagName.toLowerCase(), id: node.id || '', classes: [...node.classList].filter((c) => !c.startsWith('zorganic')),
      text: (node.innerText || node.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 200),
      attrs, components: components(node),
      rect: [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)],
      point: [Math.round(x), Math.round(y)],
      styles: Object.fromEntries(STYLE_KEYS.map((k) => [k, cs.getPropertyValue(k)])),
      ancestors: (() => { const a = []; for (let e = node.parentElement; e && e !== document.body && a.length < 4; e = e.parentElement) a.push(e.tagName.toLowerCase() + (e.id ? '#' + e.id : '') + (e.classList[0] ? '.' + e.classList[0] : '')); return a; })(),
    };
    if (node.tagName === 'CANVAS') {
      d.canvas = { width: node.width, height: node.height, local: [Math.round(x - r.left), Math.round(y - r.top)] };
      // Optional app hook: globalThis.__ZORGANIC_PICK__(x, y) → what is drawn there.
      try { if (typeof window.__ZORGANIC_PICK__ === 'function') d.pick = JSON.parse(JSON.stringify(window.__ZORGANIC_PICK__(x, y) ?? null)); } catch (err) { d.pick = { error: String(err.message || err) }; }
    }
    return d;
  }

  function onMove(e) {
    if (!S.on) return;
    const t = document.elementFromPoint(e.clientX, e.clientY);
    if (!t || t === reticle || t === label) return;
    S.hover = t;
    const r = t.getBoundingClientRect();
    place(reticle, r);
    label.textContent = `${selectorOf(t)} · ${Math.round(r.width)}×${Math.round(r.height)}`;
    Object.assign(label.style, { left: Math.max(2, r.left) + 'px', top: Math.max(2, r.top - 22) + 'px' });
  }
  function swallow(e) { if (S.on) { e.preventDefault(); e.stopImmediatePropagation(); } }
  function onClick(e) {
    if (!S.on) return;
    swallow(e);
    const t = document.elementFromPoint(e.clientX, e.clientY) || e.target;
    const d = describe(t, e.clientX, e.clientY);
    const pin = el('zorganic-pin'); place(pin, t.getBoundingClientRect());
    const badge = el('zorganic-pin-badge'); badge.textContent = String(S.pins.length + 1);
    const r = t.getBoundingClientRect(); Object.assign(badge.style, { left: r.left - 9 + 'px', top: r.top - 9 + 'px' });
    S.pins.push({ node: t, pin, badge });
    send({ type: 'zorganic:picked', n: S.pins.length, element: d, page: pageInfo() });
  }
  function pageInfo() {
    return { url: location.href, title: document.title, viewport: [innerWidth, innerHeight], dpr: devicePixelRatio, scroll: [Math.round(scrollX), Math.round(scrollY)] };
  }
  function refreshPins() {
    for (const p of S.pins) { const r = p.node.getBoundingClientRect(); place(p.pin, r); Object.assign(p.badge.style, { left: r.left - 9 + 'px', top: r.top - 9 + 'px' }); }
  }
  function setOn(on) {
    S.on = on;
    if (on && !reticle) { reticle = el('zorganic-reticle'); label = el('zorganic-reticle-label'); }
    document.documentElement.classList.toggle('zorganic-inspecting', on);
    if (reticle) reticle.style.display = label.style.display = on ? '' : 'none';
  }
  function clearPins() { for (const p of S.pins) { p.pin.remove(); p.badge.remove(); } S.pins = []; }
  function showPins(show) { S.hidden = !show; for (const p of S.pins) p.pin.style.display = p.badge.style.display = show && !p.gone ? '' : 'none'; if (reticle) reticle.style.display = label.style.display = show && S.on ? '' : 'none'; }
  // Studio: a chip in the prompt was removed → hide its pin (numbers stay stable).
  function unpin(n) { const p = S.pins[n - 1]; if (!p) return; p.gone = true; p.pin.style.display = p.badge.style.display = 'none'; }
  // Studio: a chip in the prompt was clicked → bring its element into view and flash the pin.
  function highlight(n) {
    const p = S.pins[n - 1]; if (!p || !p.node.isConnected) { send({ type: 'zorganic:highlight', n, ok: false }); return; }
    p.gone = false;
    try { p.node.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'smooth' }); } catch (err) { p.node.scrollIntoView(); }
    const flash = (on) => {
      p.pin.style.display = p.badge.style.display = on || !S.hidden ? '' : 'none';
      p.pin.style.boxShadow = on ? '0 0 0 4px rgba(245,158,11,.55), 0 0 24px rgba(245,158,11,.6)' : '';
      p.pin.style.background = on ? 'rgba(245,158,11,.16)' : '';
      p.badge.style.transform = on ? 'scale(1.35)' : '';
    };
    flash(true); let k = 0;
    const tick = setInterval(() => { refreshPins(); if (++k > 12) { clearInterval(tick); flash(false); } }, 120);
    send({ type: 'zorganic:highlight', n, ok: true });
  }

  // Fallback capture (browser mode): visible canvases/images/videos only.
  function capture() {
    const dpr = Math.min(2, devicePixelRatio || 1);
    const c = document.createElement('canvas');
    c.width = Math.round(innerWidth * dpr); c.height = Math.round(innerHeight * dpr);
    const g = c.getContext('2d'); g.scale(dpr, dpr);
    g.fillStyle = getComputedStyle(document.body).backgroundColor || '#000'; g.fillRect(0, 0, innerWidth, innerHeight);
    let drawn = 0;
    for (const m of document.querySelectorAll('canvas, img, video')) {
      if (m.classList.contains('zorganic-pin')) continue;
      const r = m.getBoundingClientRect(); if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) continue;
      try { g.drawImage(m, r.left, r.top, r.width, r.height); drawn++; } catch (err) { /* tainted cross-origin media */ }
    }
    try { return { dataUrl: c.toDataURL('image/png'), drawn, partial: true }; } catch (err) { return { error: String(err.message || err) }; }
  }

  addEventListener('mousemove', onMove, true);
  addEventListener('pointerdown', swallow, true);
  addEventListener('mousedown', swallow, true);
  addEventListener('mouseup', swallow, true);
  addEventListener('click', onClick, true);
  addEventListener('scroll', refreshPins, true);
  addEventListener('resize', refreshPins);
  addEventListener('keydown', (e) => { if (S.on && e.key === 'Escape') { setOn(false); send({ type: 'zorganic:inspect-off' }); } }, true);

  addEventListener('message', (e) => {
    if (e.origin !== PARENT || !e.data || e.data.target !== 'zorganic-inspector') return;
    const m = e.data;
    if (m.type === 'inspect') setOn(!!m.on);
    else if (m.type === 'clear') clearPins();
    else if (m.type === 'pins') showPins(!!m.show);
    else if (m.type === 'highlight') highlight(Number(m.n));
    else if (m.type === 'unpin') unpin(Number(m.n));
    else if (m.type === 'capture') send({ type: 'zorganic:capture', id: m.id, result: capture(), page: pageInfo() });
    else if (m.type === 'info') send({ type: 'zorganic:info', page: pageInfo(), errors: S.errors.slice(-20) });
  });
  send({ type: 'zorganic:ready', page: pageInfo() });
})();
