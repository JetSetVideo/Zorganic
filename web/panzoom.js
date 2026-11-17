// Z.panzoom — shared mouse + trackpad navigation for any 2-D surface.
//   drag (primary button, or space+drag) pans · wheel / two-finger scroll pans
//   ctrl/⌘+wheel and trackpad pinch (ctrl-wheel in browsers) zoom at the cursor
//   double-click zooms in at the cursor (shift+double-click zooms out) · 0 resets
// The caller owns rendering: `onChange({x, y, k})` fires on every change and
// the caller applies it (SVG viewBox/transform, CSS transform, timeline scale).
'use strict';
(() => {
  Z.panzoom = function panzoom(el, opts = {}) {
    const o = Object.assign({ min: 0.25, max: 8, axis: 'xy', wheelPans: true, ignore: 'button, input, select, textarea, a, [data-no-pan]', onChange: () => {} }, opts);
    const st = { x: 0, y: 0, k: 1 };
    let drag = null, moved = false, space = false;
    const emit = () => o.onChange(Object.assign({}, st));
    const clampK = (k) => Math.max(o.min, Math.min(o.max, k));
    const zoomAt = (cx, cy, f) => {
      const k2 = clampK(st.k * f); const r = k2 / st.k;
      if (o.axis !== 'y') st.x = cx - (cx - st.x) * r;
      if (o.axis !== 'x') st.y = cy - (cy - st.y) * r;
      st.k = k2; emit();
    };
    const local = (e) => { const b = el.getBoundingClientRect(); return [e.clientX - b.left, e.clientY - b.top]; };
    const down = (e) => {
      if (e.button !== 0 && e.button !== 1) return;
      if (!space && e.button === 0 && e.target.closest(o.ignore)) return;
      if (!space && e.button === 0 && o.dragTarget && !o.dragTarget(e)) return;
      drag = { x: e.clientX, y: e.clientY, sx: st.x, sy: st.y, id: e.pointerId }; moved = false;
      el.classList.add('pz-dragging');
    };
    const move = (e) => {
      if (!drag) return;
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (!moved && Math.hypot(dx, dy) < 4) return;
      if (!moved) { moved = true; try { el.setPointerCapture(drag.id); } catch (err) { /* already released */ } }
      if (o.axis !== 'y') st.x = drag.sx + dx;
      if (o.axis !== 'x') st.y = drag.sy + dy;
      emit();
    };
    const up = () => { if (!drag) return; drag = null; el.classList.remove('pz-dragging'); };
    // swallow the click that ends a drag so nodes under the cursor do not open
    const click = (e) => { if (moved) { e.stopPropagation(); e.preventDefault(); moved = false; } };
    const wheel = (e) => {
      if (e.target.closest('[data-own-wheel]')) return;
      e.preventDefault();
      const [cx, cy] = local(e);
      if (e.ctrlKey || e.metaKey || !o.wheelPans) {
        zoomAt(cx, cy, Math.exp(-e.deltaY * (e.ctrlKey && !e.metaKey ? 0.01 : 0.002)));
      } else {
        if (o.axis !== 'y') st.x -= e.deltaX || (o.axis === 'x' ? e.deltaY : 0);
        if (o.axis !== 'x') st.y -= e.deltaY;
        emit();
      }
    };
    const dbl = (e) => { if (e.target.closest(o.ignore)) return; const [cx, cy] = local(e); zoomAt(cx, cy, e.shiftKey ? 1 / 1.6 : 1.6); };
    const key = (e) => {
      if (e.target.closest('input, textarea, select, [contenteditable]')) return;
      if (e.code === 'Space') { space = e.type === 'keydown'; el.classList.toggle('pz-space', space); }
      if (e.type !== 'keydown' || !el.matches(':hover')) return;
      const b = el.getBoundingClientRect();
      if (e.key === '0') api.reset();
      else if (e.key === '+' || e.key === '=') zoomAt(b.width / 2, b.height / 2, 1.25);
      else if (e.key === '-') zoomAt(b.width / 2, b.height / 2, 0.8);
    };
    el.classList.add('pz');
    el.addEventListener('pointerdown', down);
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
    el.addEventListener('click', click, true);
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('dblclick', dbl);
    document.addEventListener('keydown', key);
    document.addEventListener('keyup', key);
    const api = {
      state: st,
      set(x, y, k) { st.x = x; st.y = y; st.k = clampK(k ?? st.k); emit(); },
      zoomAt,
      reset() { st.x = 0; st.y = 0; st.k = 1; emit(); },
      destroy() {
        document.removeEventListener('keydown', key); document.removeEventListener('keyup', key);
        el.removeEventListener('wheel', wheel); el.removeEventListener('pointerdown', down);
      },
    };
    return api;
  };

  // A small floating control: − 100% + ⟲ (and the gesture hint on hover).
  Z.zoomControl = function zoomControl(pz, host) {
    const { h } = Z;
    const pct = h('span', { class: 'zc-pct mono', text: '100%' });
    const b = host.getBoundingClientRect.bind(host);
    const el = h('div', { class: 'zoom-ctl', 'data-no-pan': '', title: 'drag to move · pinch or ⌘/ctrl+scroll to zoom · double-click zooms in · 0 resets' },
      h('button', { class: 'zc', 'aria-label': 'zoom out', text: '−', onclick: () => pz.zoomAt(b().width / 2, b().height / 2, 0.8) }),
      pct,
      h('button', { class: 'zc', 'aria-label': 'zoom in', text: '+', onclick: () => pz.zoomAt(b().width / 2, b().height / 2, 1.25) }),
      h('button', { class: 'zc', 'aria-label': 'reset view', text: '⟲', onclick: () => pz.reset() }));
    el.update = (s) => { pct.textContent = Math.round(s.k * 100) + '%'; };
    host.append(el);
    return el;
  };
})();
