// Alt-aim: hold Alt and hover to aim at a component (nearest [data-c]);
// Alt+wheel walks the component ancestry (pieces vs whole); Alt+click focuses
// it (dims the rest, shows a card with path, children and actions).
// Release Alt exits aim unless focused; Esc unfocuses. Default actions are
// prevented only while aiming, so normal Alt shortcuts keep working.
'use strict';
(() => {
  // ───────────── constants ─────────────
  const SEL = '[data-c]';
  const IGNORE = '.aim-ui';
  const PREFILL_KEY = 'zorganic.duo.prefill';
  const PREFILL_WAIT_MS = 4000;
  const DUO_NEW_LABEL = /New duo/; // the Duo view's button that opens its "new" form
  const CHILD_MAX = 24;
  const PAD = 3;
  const CLS = { root: 'aim-ui', reticle: 'aim-reticle', label: 'aim-label', card: 'aim-card', on: 'aim-on', focus: 'aim-focus', collapsed: 'aim-collapsed' };

  // ───────────── pure helpers ─────────────
  const ancestry = (el) => { const out = []; for (let n = el && el.closest(SEL); n; n = n.parentElement && n.parentElement.closest(SEL)) out.push(n); return out; };
  const nameOf = (el) => (el && el.dataset.c) || '';
  const pathOf = (chain, i) => chain.slice(i).reverse().map(nameOf).join(' › ');
  const sizeText = (r) => `${Math.round(r.width)}×${Math.round(r.height)}`;
  const clampDepth = (d, len) => Math.max(0, Math.min(len - 1, d));
  const OWN_UI = /^Shell\/Panels\//; // our own chrome (chevrons, menu) is not part of the component
  const childComponents = (el, max) => [...el.querySelectorAll(SEL)].filter((c) => c.parentElement.closest(SEL) === el && !OWN_UI.test(nameOf(c))).slice(0, max);
  const boxStyle = (r, pad) => ({ left: `${r.left - pad}px`, top: `${r.top - pad}px`, width: `${r.width + pad * 2}px`, height: `${r.height + pad * 2}px` });
  const labelPos = (r, vh) => (r.top > 28 ? { top: `${r.top - 24}px`, left: `${Math.max(4, r.left)}px` } : { top: `${Math.min(vh - 26, r.bottom + 4)}px`, left: `${Math.max(4, r.left)}px` });
  const cardPos = (r, vw, vh, w, h) => ({ left: `${Math.min(vw - w - 8, Math.max(8, r.right + 10 + w > vw ? r.left : r.right + 10))}px`, top: `${Math.min(vh - h - 8, Math.max(8, r.right + 10 + w > vw ? r.bottom + 10 : r.top))}px` });
  const prefillFor = (el) => ({ title: 'Work on ' + nameOf(el), opener: `Component: ${nameOf(el)}\nPath: ${pathOf(ancestry(el), 0)}\nView: ${Z.view || ''}\n\nTask: ` });

  // ───────────── state ─────────────
  const S = { aiming: false, used: false, chain: [], depth: 0, focused: null, x: -1, y: -1 };
  const target = () => S.focused || S.chain[S.depth] || null;

  // ───────────── overlay DOM ─────────────
  const ui = {};
  function mount() {
    if (ui.root) return;
    ui.reticle = Z.h('div', { class: CLS.reticle });
    ui.label = Z.h('div', { class: CLS.label });
    ui.card = Z.h('div', { class: CLS.card, role: 'dialog', 'aria-label': 'Focused component' });
    ui.root = Z.h('div', { class: CLS.root, 'aria-hidden': 'true' }, ui.reticle, ui.label, ui.card);
    document.body.append(ui.root);
  }
  const place = (el, st) => Object.assign(el.style, st);

  function paint() {
    mount();
    const el = target();
    const show = (S.aiming || S.focused) && el && el.isConnected;
    document.documentElement.classList.toggle(CLS.on, !!(S.aiming && !S.focused));
    ui.root.classList.toggle(CLS.focus, !!S.focused);
    ui.root.hidden = !show;
    if (!show) return;
    const r = el.getBoundingClientRect();
    place(ui.reticle, boxStyle(r, PAD));
    const chain = S.focused ? ancestry(S.focused) : S.chain;
    const i = S.focused ? 0 : S.depth;
    ui.label.replaceChildren(Z.h('b', { text: nameOf(el) }), Z.h('span', { class: 'aim-dim', text: ` ${sizeText(r)} · ${i + 1}/${chain.length}` }), S.focused ? null : Z.h('span', { class: 'aim-dim', text: ' · wheel ↑ whole ↓ piece · click focus' }));
    place(ui.label, labelPos(r, innerHeight));
    ui.card.hidden = !S.focused;
    if (S.focused) { fillCard(S.focused); place(ui.card, cardPos(r, innerWidth, innerHeight, ui.card.offsetWidth || 320, ui.card.offsetHeight || 240)); }
  }

  function fillCard(el) {
    const kids = childComponents(el, CHILD_MAX);
    const r = el.getBoundingClientRect();
    ui.card.replaceChildren(
      Z.h('div', { class: 'wl', text: 'COMPONENT' }),
      Z.h('div', { class: 'aim-name mono', text: nameOf(el) }),
      Z.h('div', { class: 'aim-path small muted', text: pathOf(ancestry(el), 0) + ` · ${sizeText(r)}` }),
      Z.h('div', { class: 'wl', text: `CHILDREN (${kids.length})` }),
      kids.length ? Z.h('ul', { class: 'aim-kids' }, ...kids.map((k) => Z.h('li', {}, Z.h('button', { class: 'aim-kid', type: 'button', text: nameOf(k), onclick: () => focus(k) })))) : Z.h('div', { class: 'small muted', text: 'no child components' }),
      Z.h('div', { class: 'aim-actions' },
        Z.h('button', { class: 'chip', type: 'button', text: '⧉ Copy name', onclick: () => copyName(el) }),
        Z.h('button', { class: 'chip', type: 'button', text: '⇄ Send to agent', onclick: () => sendToAgent(el) }),
        Z.h('button', { class: 'chip', type: 'button', text: '▾ Toggle collapse', onclick: () => toggleCollapse(el) }),
        el.parentElement && el.parentElement.closest(SEL) ? Z.h('button', { class: 'chip ghost', type: 'button', text: '↑ Parent', onclick: () => focus(el.parentElement.closest(SEL)) }) : null,
        Z.h('button', { class: 'chip ghost', type: 'button', text: '✕ Esc', onclick: unfocus })));
  }

  // ───────────── actions ─────────────
  async function copyName(el) {
    const name = nameOf(el);
    try { await navigator.clipboard.writeText(name); } catch (e) { const t = Z.h('textarea', {}); t.value = name; document.body.append(t); t.select(); document.execCommand('copy'); t.remove(); }
    Z.status('copied ' + name, 'ok');
  }
  function sendToAgent(el) {
    try { localStorage.setItem(PREFILL_KEY, JSON.stringify(prefillFor(el))); } catch (e) { /* storage disabled */ }
    unfocus(); Z.go('terminal'); // terminal.js reads zorganic.duo.prefill itself
  }
  // Fill the Duo "new" form when it is (or becomes) visible; the key stays for duo to consume otherwise.
  function applyPrefillWhenReady(deadline) {
    let p; try { p = JSON.parse(localStorage.getItem(PREFILL_KEY) || 'null'); } catch (e) { p = null; }
    if (!p) return;
    const f = Z.$('#view form.duo-new');
    if (f) { f.querySelector('[name=title]').value = p.title || ''; f.querySelector('[name=opener]').value = p.opener || ''; localStorage.removeItem(PREFILL_KEY); return; }
    const opener = Z.$$('#view button').find((b) => DUO_NEW_LABEL.test(b.textContent));
    if (opener && !opener.dataset.aimClicked) { opener.dataset.aimClicked = '1'; opener.click(); }
    if (Date.now() < deadline) setTimeout(() => applyPrefillWhenReady(deadline), 150);
  }
  function toggleCollapse(el) {
    const panel = el.closest('.panel');
    if (panel && Z.panels && panel.dataset.pnKey) Z.panels.toggle(panel); else el.classList.toggle(CLS.collapsed);
    requestAnimationFrame(paint);
  }
  function focus(el) { S.focused = el; S.aiming = false; paint(); }
  function unfocus() { S.focused = null; paint(); }
  function exitAim() { S.aiming = false; S.chain = []; S.depth = 0; paint(); }

  function aimAt(x, y) {
    S.x = x; S.y = y;
    const hit = document.elementFromPoint(x, y);
    if (!hit || hit.closest(IGNORE)) return;
    const chain = ancestry(hit);
    // keep the same ancestry level while hovering pieces of the same whole
    const keep = S.chain[S.depth] && chain.includes(S.chain[S.depth]) ? chain.indexOf(S.chain[S.depth]) : 0;
    S.chain = chain; S.depth = clampDepth(keep, chain.length);
    paint();
  }

  // ───────────── events ─────────────
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && S.focused) { e.preventDefault(); unfocus(); return; }
    if (e.key === 'Alt') { if (!S.aiming && !S.focused) { S.aiming = true; S.used = false; if (S.x >= 0) aimAt(S.x, S.y); } return; }
    if (S.aiming) exitAim(); // Alt+<key> is a normal shortcut: step aside
  }, true);
  addEventListener('keyup', (e) => {
    if (e.key !== 'Alt') return;
    if (S.used) e.preventDefault(); // stop the menu bar after an aim gesture only
    S.used = false;
    if (S.aiming) exitAim();
  }, true);
  addEventListener('blur', () => { if (S.aiming) exitAim(); });
  addEventListener('mousemove', (e) => {
    if (S.aiming && !e.altKey) { exitAim(); }
    if (!S.aiming && e.altKey && !S.focused) S.aiming = true;
    if (S.aiming) aimAt(e.clientX, e.clientY); else { S.x = e.clientX; S.y = e.clientY; }
  }, true);
  addEventListener('wheel', (e) => {
    if (!S.aiming || !e.altKey || !S.chain.length) return;
    e.preventDefault(); e.stopPropagation(); S.used = true;
    const dy = e.deltaY || e.deltaX; // some platforms turn Alt+wheel into horizontal scroll
    S.depth = clampDepth(S.depth + (dy < 0 ? 1 : -1), S.chain.length);
    paint();
  }, { capture: true, passive: false });
  const swallow = (e) => { if (S.aiming && e.altKey && !e.target.closest(IGNORE)) { e.preventDefault(); e.stopPropagation(); return true; } return false; };
  addEventListener('mousedown', swallow, true);
  addEventListener('click', (e) => {
    if (S.focused && !e.target.closest(IGNORE) && !e.altKey) { unfocus(); return; }
    if (swallow(e)) { S.used = true; const t = S.chain[S.depth]; if (t) focus(t); }
  }, true);
  addEventListener('scroll', () => { if (S.aiming || S.focused) paint(); }, true);
  addEventListener('resize', () => { if (S.aiming || S.focused) paint(); });

  Z.aim = { focus, unfocus, state: S, ancestry, childComponents };
})();
