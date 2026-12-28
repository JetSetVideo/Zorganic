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

  let reticle, label, marginBox, padBox;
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

  // Where the framework says the element was written, and with which props.
  // React ≤ 18 dev builds: fiber._debugSource · Vue dev builds: type.__file.
  const fiberOf = (node) => { for (let e = node; e; e = e.parentElement) { const k = Object.keys(e).find((x) => x.startsWith('__reactFiber$')); if (k) return e[k]; } return null; };
  function sourceOf(node) {
    for (let f = fiberOf(node), i = 0; f && i < 30; f = f.return, i++) if (f._debugSource) return { file: f._debugSource.fileName, line: f._debugSource.lineNumber };
    for (let e = node; e; e = e.parentElement) { const v = e.__vueParentComponent; if (v) return v.type && v.type.__file ? { file: v.type.__file, line: 1 } : null; }
    return null;
  }
  const plain = (v) => (typeof v === 'string' ? v.slice(0, 80) : typeof v === 'number' || typeof v === 'boolean' ? v : undefined);
  function propsOf(node) {
    let p = null;
    for (let f = fiberOf(node); f && !p; f = f.return) if (typeof f.type === 'function' || (f.type && typeof f.type === 'object')) p = f.memoizedProps;
    if (!p) for (let e = node; e && !p; e = e.parentElement) if (e.__vueParentComponent) p = e.__vueParentComponent.props;
    const out = {};
    for (const [k, v] of Object.entries(p || {})) { const x = plain(v); if (x !== undefined && k !== 'children' && k !== 'className' && Object.keys(out).length < 14) out[k] = x; }
    return out;
  }

  // The style rules that really set this element, and the variables they use.
  function rulesOf(node) {
    const out = [], vars = {}, cs = getComputedStyle(node);
    const walk = (rules, sheet) => {
      for (const r of rules) {
        if (r.selectorText) {
          let hit = false; try { hit = node.matches(r.selectorText); } catch (err) { /* selector this engine cannot match */ }
          if (!hit || /^(\*|:root|html|body)/.test(r.selectorText) || !r.style || !r.style.cssText) continue;
          out.push({ selector: r.selectorText.slice(0, 160), css: r.style.cssText.slice(0, 300), sheet });
          for (const m of r.style.cssText.matchAll(/var\((--[\w-]+)/g)) vars[m[1]] = cs.getPropertyValue(m[1]).trim().slice(0, 80);
        } else if (r.cssRules && (!r.media || matchMedia(r.media.mediaText).matches)) walk(r.cssRules, sheet);
      }
    };
    for (const st of document.styleSheets) {
      let rules; try { rules = st.cssRules; } catch (err) { continue; } // another origin
      walk(rules, st.href ? new URL(st.href).pathname.split('/').pop() : '');
    }
    return { rules: out.slice(-5).reverse(), vars: Object.fromEntries(Object.entries(vars).slice(0, 10)) };
  }

  // Picture or video: natural size and weight (from the browser's own timing log).
  function mediaOf(node, cs) {
    const bg = /url\("?([^")]+)"?\)/.exec(cs.backgroundImage || '');
    const src = node.currentSrc || (node.tagName === 'IMG' && node.src) || (bg && bg[1]) || '';
    if (!src || src.startsWith('data:')) return null;
    let bytes = 0;
    try { const t = performance.getEntriesByName(new URL(src, location.href).href).pop(); bytes = t ? t.encodedBodySize || t.decodedBodySize || 0 : 0; } catch (err) { /* not a URL */ }
    const u = new URL(src, location.href);
    return { src: u.origin === location.origin ? u.pathname + u.search : u.href, width: node.naturalWidth || node.videoWidth || 0, height: node.naturalHeight || node.videoHeight || 0, bytes, fit: bg && !node.currentSrc ? 'background ' + cs.backgroundSize : cs.objectFit };
  }
  const kb = (n) => (n >= 1e6 ? (n / 1e6).toFixed(1) + ' MB' : n >= 1e3 ? Math.round(n / 1e3) + ' KB' : n + ' B');

  const STYLE_KEYS = ['display', 'position', 'flex-direction', 'align-items', 'justify-content', 'grid-template-columns', 'gap', 'overflow', 'z-index', 'width', 'height', 'margin', 'padding', 'color', 'background-color', 'background-image', 'border', 'border-radius', 'box-shadow', 'opacity', 'backdrop-filter', 'font-family', 'font-size', 'font-weight', 'line-height', 'letter-spacing', 'text-align', 'transform', 'transition', 'animation-name'];
  function describe(node, x, y) {
    const r = node.getBoundingClientRect();
    const cs = getComputedStyle(node);
    const attrs = {};
    for (const a of node.attributes) if (!a.name.startsWith('on') && a.name !== 'style') attrs[a.name] = a.value.slice(0, 160);
    const d = {
      selector: selectorOf(node), tag: node.tagName.toLowerCase(), id: node.id || '', classes: [...node.classList].filter((c) => !c.startsWith('zorganic')),
      text: (node === document.body ? '' : node.innerText || node.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 200),
      own_text: [...node.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data).join(' ').trim().replace(/\s+/g, ' ').slice(0, 120),
      role: node.getAttribute('role') || '', source: sourceOf(node), props: propsOf(node), media: mediaOf(node, cs), ...rulesOf(node),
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

  // Colours as #rrggbb in the label: shorter, and what people type.
  const hex = (c) => { const m = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?/.exec(c); return !m || m[4] === '0' ? '' : '#' + [1, 2, 3].map((i) => Number(m[i]).toString(16).padStart(2, '0')).join(''); };
  const sides = (cs, p) => ['top', 'right', 'bottom', 'left'].map((x) => parseFloat(cs.getPropertyValue(`${p}-${x}`)) || 0);
  function show(t) {
    S.hover = t;
    const r = t.getBoundingClientRect(), cs = getComputedStyle(t), m = sides(cs, 'margin').map((v) => Math.max(0, v)), p = sides(cs, 'padding');
    place(reticle, r);
    Object.assign(marginBox.style, { left: r.left - m[3] + 'px', top: r.top - m[0] + 'px', width: r.width + m[1] + m[3] + 'px', height: r.height + m[0] + m[2] + 'px', borderWidth: m.map((v) => v + 'px').join(' ') });
    Object.assign(padBox.style, { left: r.left + 'px', top: r.top + 'px', width: r.width + 'px', height: r.height + 'px', borderWidth: p.map((v) => v + 'px').join(' ') });
    const comp = components(t)[0], media = mediaOf(t, cs), bg = hex(cs.backgroundColor);
    const name = document.createElement('b'); name.textContent = (comp ? comp + ' › ' : '') + t.tagName.toLowerCase() + (t.id ? '#' + t.id : t.classList[0] ? '.' + t.classList[0] : '');
    const vals = [`${Math.round(r.width)}×${Math.round(r.height)}`, `${cs.fontSize} ${cs.fontWeight}`, hex(cs.color) + (bg ? ' on ' + bg : ''), p.some(Boolean) ? 'pad ' + cs.padding : '', parseFloat(cs.borderRadius) ? 'radius ' + cs.borderRadius : '', media ? `${media.width ? media.width + '×' + media.height + ' ' : ''}${media.bytes ? kb(media.bytes) : ''}` : ''].filter(Boolean).join(' · ');
    const keys = document.createElement('i'); keys.textContent = '↑ parent  ↓ child  ←→ siblings  Tab behind  Enter picks';
    label.replaceChildren(name, document.createTextNode(vals), keys);
    const lh = label.offsetHeight;
    Object.assign(label.style, { left: Math.max(2, Math.min(innerWidth - label.offsetWidth - 2, r.left)) + 'px', top: (r.top - lh - 6 > 2 ? r.top - lh - 6 : Math.min(innerHeight - lh - 2, r.bottom + 6)) + 'px' });
  }
  const ours = (t) => t && t.classList && [...t.classList].some((c) => c.startsWith('zorganic-') && c !== 'zorganic-inspecting');
  function onMove(e) {
    if (!S.on) return;
    // After a keyboard step the choice holds until the mouse really moves away.
    if (S.nav && Math.hypot(e.clientX - S.nav[0], e.clientY - S.nav[1]) < 14) return;
    S.nav = null; S.at = [e.clientX, e.clientY];
    const t = document.elementFromPoint(e.clientX, e.clientY);
    if (t && !ours(t) && t !== S.hover) show(t);
  }
  function step(key, back) {
    const t = S.hover; if (!t) return;
    const kids = (n) => [...n.children].filter((c) => !ours(c) && c.getBoundingClientRect().width > 0);
    let n = null;
    if (key === 'ArrowUp') { n = t.parentElement; if (n) S.trail = [...(S.trail || []), t].slice(-30); }
    else if (key === 'ArrowDown') { const last = (S.trail || []).pop(); n = last && last.parentElement === t ? last : kids(t)[0]; }
    else if (key === 'Tab') { const st = document.elementsFromPoint(...S.at).filter((x) => !ours(x) && x !== document.documentElement); n = st[(st.indexOf(t) + (back ? st.length - 1 : 1)) % st.length]; }
    else if (t.parentElement) { const st = kids(t.parentElement), i = st.indexOf(t) + (key === 'ArrowRight' ? 1 : -1); n = st[(i + st.length) % st.length]; }
    if (n && n !== document.documentElement) { S.nav = S.at; show(n); }
  }
  function swallow(e) { if (S.on) { e.preventDefault(); e.stopImmediatePropagation(); } }
  function onClick(e) {
    if (!S.on) return;
    swallow(e);
    pick(S.nav && S.hover ? S.hover : document.elementFromPoint(e.clientX, e.clientY) || e.target, e.clientX, e.clientY);
  }
  function pick(t, x, y) {
    if (t === document.documentElement) t = document.body;
    const had = S.pins.findIndex((p) => p.node === t && !p.gone);
    if (had >= 0) { send({ type: 'zorganic:picked', n: had + 1, element: describe(t, x, y), page: pageInfo() }); return; } // refresh its values
    const pin = el('zorganic-pin'); place(pin, t.getBoundingClientRect());
    const badge = el('zorganic-pin-badge'); badge.textContent = String(S.pins.length + 1);
    const r = t.getBoundingClientRect(); Object.assign(badge.style, { left: Math.max(0, r.left - 9) + 'px', top: Math.max(0, r.top - 9) + 'px' });
    S.pins.push({ node: t, pin, badge });
    send({ type: 'zorganic:picked', n: S.pins.length, element: describe(t, x, y), page: pageInfo() });
  }
  function pageInfo() {
    return { url: location.href, title: document.title, viewport: [innerWidth, innerHeight], dpr: devicePixelRatio, scroll: [Math.round(scrollX), Math.round(scrollY)] };
  }
  function refreshPins() {
    for (const p of S.pins) { const r = p.node.getBoundingClientRect(); place(p.pin, r); Object.assign(p.badge.style, { left: r.left - 9 + 'px', top: r.top - 9 + 'px' }); }
  }
  function setOn(on) {
    S.on = on;
    if (on && !reticle) { marginBox = el('zorganic-box zorganic-margin'); padBox = el('zorganic-box zorganic-pad'); reticle = el('zorganic-reticle'); label = el('zorganic-reticle-label'); }
    if (on) { S.hover = S.nav = null; try { window.focus(); } catch (err) { /* not focusable */ } }
    document.documentElement.classList.toggle('zorganic-inspecting', on);
    if (reticle) overlay(on);
  }
  const overlay = (on) => { for (const x of [reticle, label, marginBox, padBox]) x.style.display = on ? '' : 'none'; };
  function clearPins() { for (const p of S.pins) { p.pin.remove(); p.badge.remove(); } S.pins = []; }
  function showPins(show) { S.hidden = !show; for (const p of S.pins) p.pin.style.display = p.badge.style.display = show && !p.gone ? '' : 'none'; if (reticle) overlay(show && S.on); }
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
  addEventListener('keydown', (e) => {
    if (!S.on || e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === 'Escape') { swallow(e); setOn(false); send({ type: 'zorganic:inspect-off' }); }
    else if (/^Arrow/.test(e.key) || e.key === 'Tab') { swallow(e); step(e.key, e.shiftKey); }
    else if (e.key === 'Enter' && S.hover) { swallow(e); const r = S.hover.getBoundingClientRect(); pick(S.hover, r.left + r.width / 2, r.top + r.height / 2); }
  }, true);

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
