// Collapsible panels: every `section.panel` (or form/aside .panel) with a
// heading gets a chevron; collapsed/hidden state persists per view+panel.
// A per-view "Panels" menu in #top-extra picks which modules appear.
// Works for every view through a MutationObserver on #view — no view edits.
'use strict';
(() => {
  // ───────────── constants (root-declared, passed down) ─────────────
  const STORE_KEY = 'zorganic.panels';
  const PANEL_SEL = '#view .panel';
  // tried in order: the first selector that matches is the panel heading
  const HEAD_SELS = [':scope > .hub-head', ':scope > .panel-head h2', ':scope > h2', ':scope > .files-map-head h2', ':scope > .panel-head', ':scope > header h2'];
  const KEY_MAX = 48;
  // Secondary modules start collapsed (matched against the panel key, case-insensitive).
  const DEFAULT_COLLAPSED = {
    control: [/^Panel\/Control\/(Machines|Team|Feed|Projects#2)$/],
    hub: [/^Hermes routing/i, /sessions by surface/i, /^Registry/i, /^APIs & keys$/i, /^Websites$/i, /^Machines$/i, /^Storage roots$/i],
  };
  const CLS = { collapsed: 'pn-collapsed', hidden: 'pn-hidden', chev: 'pn-chev', menu: 'pn-menu' };

  // ───────────── pure helpers ─────────────
  // numbers are live counts ("Registry — 12 entries"): normalise them so the key is stable
  const slug = (s) => String(s || '').replace(/\d[\d.,]*/g, '#').replace(/\s+/g, ' ').trim().slice(0, KEY_MAX);
  const headOf = (panel) => HEAD_SELS.reduce((found, sel) => found || panel.querySelector(sel), null);
  const titleNode = (head) => (head && head.matches('.hub-head') && head.querySelector('h2')) || head;
  const CHEV_TEXT = /[▸▾]/g; // our chevron lives inside the heading; never part of a title
  const rawTitle = (panel) => String((titleNode(headOf(panel)) || {}).textContent || '').replace(CHEV_TEXT, '').replace(/\s+/g, ' ').trim();
  const titleOf = (panel) => slug(rawTitle(panel));
  // panels a view left unnamed get an auto data-c (for Alt-aim); their key stays the title
  const baseKey = (panel) => (panel.dataset.cAuto ? titleOf(panel) : panel.dataset.c || titleOf(panel));
  const pascal = (s) => String(s || '').split(/\s[—–-]\s|[:·(]/)[0].replace(/[^\p{L}\p{N} ]/gu, ' ').split(/\s+/).filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join('');
  const autoName = (viewTitle, panel) => `Panel/${pascal(viewTitle)}/${pascal(titleOf(panel).replace(/#/g, '')) || 'Untitled'}`;
  // duplicate names (two Panel/Control/Projects) get an occurrence suffix: "#2"
  const uniqueKeys = (list) => { const seen = {}; return list.map((p) => { const b = baseKey(p); seen[b] = (seen[b] || 0) + 1; return seen[b] > 1 ? `${b}#${seen[b]}` : b; }); };
  const keyOf = (panel) => panel.dataset.pnKey || baseKey(panel);
  const isDefaultCollapsed = (defaults, view, key) => (defaults[view] || []).some((re) => re.test(key));
  const stateFor = (store, view, key, defaults) => {
    const s = (store[view] || {})[key];
    return { collapsed: s && 'collapsed' in s ? s.collapsed : isDefaultCollapsed(defaults, view, key), hidden: !!(s && s.hidden) };
  };
  const withState = (store, view, key, patch) => ({ ...store, [view]: { ...(store[view] || {}), [key]: { ...((store[view] || {})[key] || {}), ...patch } } });

  // ───────────── storage ─────────────
  const load = (k) => { try { return JSON.parse(localStorage.getItem(k) || '{}') || {}; } catch (e) { return {}; } };
  const save = (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* storage disabled */ } };

  const viewId = () => Z.view || '';
  const panels = () => Z.$$(PANEL_SEL).filter((p) => headOf(p) && !p.parentElement.closest('.panel'));

  function setPanel(view, key, patch) {
    save(STORE_KEY, withState(load(STORE_KEY), view, key, patch));
    apply();
  }

  function decorate(panel, view, key, st) {
    panel.classList.toggle(CLS.collapsed, st.collapsed);
    panel.classList.toggle(CLS.hidden, st.hidden);
    panel.dataset.pnKey = key;
    if (!panel.dataset.c) { panel.dataset.c = autoName((Z.views[view] || {}).title || view, panel); panel.dataset.cAuto = '1'; }
    const head = headOf(panel);
    let chev = panel.querySelector(':scope .' + CLS.chev);
    if (!chev) {
      chev = Z.h('button', { class: CLS.chev, type: 'button', 'data-c': 'Shell/Panels/Chevron' });
      chev.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); setPanel(viewId(), panel.dataset.pnKey, { collapsed: !panel.classList.contains(CLS.collapsed) }); });
      head.prepend(chev);
    }
    chev.textContent = st.collapsed ? '▸' : '▾';
    chev.title = (st.collapsed ? 'Expand ' : 'Collapse ') + (rawTitle(panel) || key);
    chev.setAttribute('aria-expanded', String(!st.collapsed));
  }

  function menuItem(view, p, st) {
    const key = keyOf(p);
    const cb = Z.h('input', { type: 'checkbox' }); cb.checked = !st.hidden;
    cb.addEventListener('change', () => setPanel(view, key, { hidden: !cb.checked }));
    const lbl = rawTitle(p) || key;
    return Z.h('label', { class: 'pn-item', title: key }, cb, Z.h('span', { text: lbl }));
  }

  function buildMenu(view, list, store) {
    const pop = Z.h('div', { class: 'pn-pop', 'data-c': 'Shell/Panels/Menu' },
      Z.h('div', { class: 'wl', text: 'SHOW PANELS' }),
      ...list.map((p) => menuItem(view, p, stateFor(store, view, keyOf(p), DEFAULT_COLLAPSED))),
      Z.h('button', { class: 'chip', type: 'button', text: 'Reset layout', onclick: () => { const s = load(STORE_KEY); delete s[view]; save(STORE_KEY, s); apply(); } }));
    return pop;
  }

  function ensureMenu(view, list, store) {
    const extra = Z.$('#top-extra'); if (!extra) return;
    let m = extra.querySelector('.' + CLS.menu);
    if (!list.length) { if (m) m.remove(); return; }
    if (!m) {
      m = Z.h('details', { class: CLS.menu, 'data-c': 'Shell/Panels' }, Z.h('summary', { class: 'chip' }));
      extra.append(m);
    }
    const hidden = list.filter((p) => p.classList.contains(CLS.hidden)).length;
    m.querySelector('summary').textContent = `▤ Panels ${list.length - hidden}/${list.length}`;
    if (!m.open) { const old = m.querySelector('.pn-pop'); const pop = buildMenu(view, list, store); if (old) old.replaceWith(pop); else m.append(pop); }
  }

  function apply() {
    const view = viewId(), store = load(STORE_KEY), list = panels();
    const keys = uniqueKeys(list);
    list.forEach((p, i) => decorate(p, view, keys[i], stateFor(store, view, keys[i], DEFAULT_COLLAPSED)));
    ensureMenu(view, list, store);
  }

  let queued = false;
  const schedule = () => { if (queued) return; queued = true; requestAnimationFrame(() => { queued = false; obs.disconnect(); try { apply(); } finally { observe(); } }); };
  const obs = new MutationObserver(schedule);
  const observe = () => { for (const sel of ['#view', '#top-extra']) { const el = Z.$(sel); if (el) obs.observe(el, { childList: true, subtree: true }); } };
  document.addEventListener('click', (e) => { const m = Z.$('#top-extra .' + CLS.menu); if (m && m.open && !m.contains(e.target)) m.open = false; });

  Z.panels = { apply, keyOf, setPanel: (key, patch) => setPanel(viewId(), key, patch), toggle: (panel) => setPanel(viewId(), keyOf(panel), { collapsed: !panel.classList.contains(CLS.collapsed) }) };
  observe(); schedule();
})();
