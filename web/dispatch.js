// Dispatch: drag your agent smiley onto a project and it starts working there.
//   Drag  pick up the smiley (dock, top of the main page) and drop it on a project
//         card or a project dot of the clock (locked ones refuse). Escape puts it
//         back. Keyboard: focus the smiley, Enter, pick a project.
//   Start one small sheet (goal, turns, push) — Enter starts it. 5 s Undo.
//   Ideas type into the card of a running agent any time; they queue and the
//         agent picks them up between turns (POST /api/term/say).
// Backend: Terminal workspaces (src/term.rs) with goal / keep / push.
'use strict';
(() => {
  const { h } = Z;
  const DEFAULT_GOAL = 'Read the README, TODOs and recent commits, then do the next most valuable step for this project. Keep the docs in sync with the code.';
  const LOCKED = 'Locked: turn its green light on first';
  const LS = (k, v) => { try { if (v === undefined) return localStorage.getItem('zorganic.dispatch.' + k); localStorage.setItem('zorganic.dispatch.' + k, v); } catch (e) { /* storage off */ } return null; };
  const D = { drag: null, projects: [], onChange: () => {} };

  // Three colour schemes (web/schemes.css). One meaning per colour everywhere:
  // cyan = running, amber = next / needs you, emerald = done, red = blocked.
  Z.SCHEMES = [['night', 'Night'], ['day', 'Day'], ['signal', 'Signal']];
  Z.scheme = (k) => {
    if (k === undefined) return LS('scheme') || 'night';
    LS('scheme', k); document.documentElement.dataset.scheme = k; return k;
  };
  document.documentElement.dataset.scheme = Z.scheme();

  function me() { const u = (Z.state && Z.state.user) || {}; return { id: u.id || 'user:me', name: u.name || 'You' }; }
  /** The owner's smiley: a face in the owner's hue. */
  function smiley(size = 44) {
    const u = me(), hue = Z.hueOf(u.id), S = 'svg:';
    return h(S + 'svg', { class: 'smiley', width: size, height: size, viewBox: '0 0 44 44', 'aria-hidden': 'true' },
      h(S + 'circle', { cx: 22, cy: 22, r: 20, fill: `hsl(${hue} 72% 62%)`, stroke: `hsl(${hue} 60% 30%)`, 'stroke-width': 2 }),
      h(S + 'circle', { cx: 15, cy: 18, r: 2.6, fill: '#0B0D12' }), h(S + 'circle', { cx: 29, cy: 18, r: 2.6, fill: '#0B0D12' }),
      h(S + 'path', { d: 'M13 26 Q22 35 31 26', fill: 'none', stroke: '#0B0D12', 'stroke-width': 2.6, 'stroke-linecap': 'round' }));
  }

  // ───────────── drag ─────────────
  function target(x, y) { const el = document.elementFromPoint(x, y); return el && el.closest('[data-drop-path]'); }
  /** Locked = the owner did not turn this project's green light on. */
  function locked(el) { const p = D.projects.find((x) => x.path === el.dataset.dropPath); return p ? p.role !== 'active' : el.matches('.ext') || !!Z.$('.ext', el); }
  function lightTargets(on) { for (const el of Z.$$('[data-drop-path]')) el.classList.toggle('drop-ok', on && !locked(el)); }
  function startDrag(e, token) {
    if (e.button !== 0) return;
    e.preventDefault();
    const ghost = h('div', { class: 'dz-ghost' }, smiley(56)), tag = h('div', { class: 'dz-tag', hidden: true });
    document.body.append(ghost, tag);
    D.drag = { over: null, x0: e.clientX, y0: e.clientY, moved: false };
    const place = (x, y) => {
      ghost.style.transform = `translate(${x - 28}px, ${y - 28}px) scale(1.12) rotate(-6deg)`;
      if (tag.hidden) return;
      const w = tag.offsetWidth, left = x + 38 + w > innerWidth - 8 ? x - 38 - w : x + 38;
      tag.style.transform = `translate(${Math.max(8, left)}px, ${y - 14}px)`;
    };
    place(e.clientX, e.clientY); token.classList.add('lifted'); lightTargets(true);
    const move = (ev) => {
      D.drag.moved = D.drag.moved || Math.hypot(ev.clientX - D.drag.x0, ev.clientY - D.drag.y0) > 4;
      const t = target(ev.clientX, ev.clientY);
      if (t !== D.drag.over) {
        if (D.drag.over) D.drag.over.classList.remove('drop-hot');
        const no = t && locked(t); if (t && !no) t.classList.add('drop-hot');
        tag.hidden = !t; tag.classList.toggle('no', !!no); tag.textContent = t ? t.dataset.dropName + (no ? ' · locked' : '') : '';
        D.drag.over = t;
      }
      place(ev.clientX, ev.clientY);
    };
    const key = (k) => { if (k.key === 'Escape') { k.preventDefault(); k.stopPropagation(); up(new PointerEvent('pointercancel')); } };
    const up = (ev) => {
      document.removeEventListener('pointermove', move); document.removeEventListener('pointerup', up); document.removeEventListener('pointercancel', up); document.removeEventListener('keydown', key, true);
      const over = ev.type === 'pointerup' ? target(ev.clientX, ev.clientY) : null, no = over && locked(over), t = no ? null : over, moved = D.drag.moved;
      token.classList.remove('lifted'); lightTargets(false); if (D.drag.over) D.drag.over.classList.remove('drop-hot'); tag.remove();
      D.drag = null;
      token.focus({ preventScroll: true }); // the sheet gives the focus back to the smiley
      if (t) { ghost.classList.add('snap'); const r = t.getBoundingClientRect(); ghost.style.transform = `translate(${r.left + 12}px, ${r.top + 8}px) scale(.6)`; setTimeout(() => ghost.remove(), 180); sheet(t.dataset.dropPath, t.dataset.dropName); return; }
      ghost.classList.add('back'); const r = token.getBoundingClientRect(); ghost.style.transform = `translate(${r.left}px, ${r.top}px) scale(.8)`; setTimeout(() => ghost.remove(), 220);
      if (no) Z.toast(LOCKED, 'warn'); else if (!moved && ev.type === 'pointerup') picker();
    };
    document.addEventListener('pointermove', move); document.addEventListener('pointerup', up); document.addEventListener('pointercancel', up); document.addEventListener('keydown', key, true);
  }

  /** Keyboard / click path: choose the project from a list (workable ones only). */
  function picker() {
    const ps = D.projects.filter((p) => p.path && p.role === 'active');
    if (!ps.length) { Z.toast(D.projects.some((p) => p.path) ? 'No workable project here: turn a green light on first.' : 'No local project folder found. Add one in Projects.', 'warn'); return; }
    // An open list, not a drop-down: arrows or typing pick, Enter goes on.
    const sel = h('select', { class: 'inp dz-pick', size: Math.max(2, Math.min(10, ps.length)), 'aria-label': 'project' }, ps.map((p, i) => h('option', { value: p.path, text: p.name, selected: i === 0 || null })));
    const m = modal('Send yourself to…', [sel], 'Next', () => { const p = ps.find((x) => x.path === sel.value); if (p) sheet(p.path, p.name); });
    sel.addEventListener('dblclick', () => m.go());
  }

  // ───────────── dialogs ─────────────
  // One stack. Only the top dialog hears keys: Escape closes it, Enter in a field
  // confirms it (on a button Enter presses that button), Ctrl+Enter confirms from a
  // text box, Tab stays inside. On close the focus goes back to where it came from.
  const stack = [];
  const top = () => stack[stack.length - 1];
  const CAN = 'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, a[href], [tabindex="0"]';
  const seen = (el) => (el.checkVisibility ? el.checkVisibility() : !!el.offsetParent);
  const stops = (el) => Z.$$(CAN, el).filter(seen);
  /** What to look for when a repaint has replaced the control that opened a dialog. */
  function opener() {
    const f = document.activeElement; if (!f || f === document.body) return () => {};
    const mark = (x) => [x.tagName, x.getAttribute('aria-label') || x.textContent, (x.closest('[data-rid]') || { dataset: {} }).dataset.rid, (x.closest('[data-drop-path]') || { dataset: {} }).dataset.dropPath].join('\n'), was = mark(f), card = (f.closest('[data-drop-path]') || { dataset: {} }).dataset.dropPath;
    return () => { const x = f.isConnected ? f : Z.$$(f.tagName.toLowerCase(), top() ? top().el : document).find((y) => mark(y) === was); if (x) x.focus({ preventScroll: true }); else if (top()) top().sheet.focus(); else if (card) { const y = Z.$(`[data-drop-path="${CSS.escape(card)}"] button`); if (y) y.focus({ preventScroll: true }); } };
  }
  /** opts.hold: wait for `onOk` and stay open when it answers false (nothing typed is lost). */
  function modal(title, body, ok, onOk, opts = {}) {
    const back = opener(); let busy = false;
    const close = () => { const i = stack.indexOf(m); if (i < 0) return; stack.splice(i, 1); const f = document.activeElement, mine = !f || f === document.body || el.contains(f); el.remove(); if (mine) back(); };
    const go = async () => { if (busy) return; if (!opts.hold) { close(); onOk(); return; } busy = true; try { if (await onOk() !== false) close(); } finally { busy = false; } };
    const quiet = ok === 'Close', okB = h('button', { class: 'btn primary', type: 'button', text: ok, onclick: go });
    const sheetEl = h('div', { class: 'dz-sheet plane', role: 'dialog', 'aria-modal': 'true', 'aria-label': title, tabindex: '-1' }, h('h2', { text: title }), h('div', { class: 'dz-body' }, body),
      h('div', { class: 'dz-row' }, quiet ? null : h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: close }), okB));
    let downOn = null;
    const el = h('div', { class: 'dz-back', onpointerdown: (e) => { downOn = e.target; }, onclick: (e) => { if (e.target === el && downOn === el) close(); } }, sheetEl);
    el.addEventListener('keydown', (e) => e.stopPropagation()); // no view shortcuts (1-9, Z) behind a dialog
    const m = { el, sheet: sheetEl, close, go, quiet };
    stack.push(m); document.body.append(el);
    const f = stops(el).find((x) => /^(TEXTAREA|SELECT|INPUT)$/.test(x.tagName)); (f && !opts.plain ? f : sheetEl).focus();
    return m;
  }
  const TOASTS = '#toasts';
  document.addEventListener('keydown', (e) => {
    const m = top(); if (!m || e.isComposing) return;
    const t = e.target, inside = m.el.contains(t), toast = !!(t.closest && t.closest(TOASTS));
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); m.close(); return; }
    if (e.key === 'Tab') { // the dialog, then the Undo button of a toast, then round again
      const list = [...stops(m.el), ...Z.$$(TOASTS + ' button')], i = list.indexOf(document.activeElement);
      if (!list.length) { e.preventDefault(); return; }
      const next = i < 0 ? (e.shiftKey ? list.length - 1 : inside && t !== m.sheet ? -1 : 0) : e.shiftKey ? (i === 0 ? list.length - 1 : list[i].closest(TOASTS) ? i - 1 : -1) : i === list.length - 1 ? 0 : list[i + 1].closest(TOASTS) ? i + 1 : -1;
      if (next >= 0) { e.preventDefault(); list[next].focus(); }
      return;
    }
    if (!inside && !toast) { e.stopPropagation(); if (e.key === 'Enter' || e.key === ' ') e.preventDefault(); return; }
    if (e.key !== 'Enter' || m.quiet || toast || e.repeat || e.shiftKey) return;
    const field = t.tagName === 'INPUT' || (t.tagName === 'SELECT' && t.size > 1), ctrl = (e.ctrlKey || e.metaKey) && /^(INPUT|SELECT|TEXTAREA)$/.test(t.tagName);
    if (field || ctrl) { e.preventDefault(); m.go(); }
  }, true);

  // ───────────── start ─────────────
  function sheet(path, name) {
    const goal = h('textarea', { class: 'inp dz-goal', rows: 4, 'aria-label': 'goal' }); goal.value = LS('goal:' + path) || DEFAULT_GOAL;
    const keep = h('input', { class: 'inp', type: 'number', min: 0, max: 50, value: LS('keep') || '6', 'aria-label': 'turns' });
    const push = h('input', { type: 'checkbox' }); const pr = D.projects.find((x) => x.path === path); push.checked = pr ? !!pr.autopush : LS('push') === '1';
    modal(`Work on ${name}`, [
      h('label', { class: 'dz-l' }, h('span', { text: 'Goal' }), goal),
      h('div', { class: 'dz-row left' }, h('label', { class: 'dz-l' }, h('span', { text: 'Turns it may take by itself' }), keep),
        h('label', { class: 'dz-c' }, push, h('span', { text: 'Commit and push to GitHub after each step' }))),
      h('p', { class: 'muted small', text: 'Ctrl+Enter starts. Your ideas can be added while it runs.' }),
    ], 'Start', () => start(path, name, goal.value.trim() || DEFAULT_GOAL, Number(keep.value) || 0, push.checked));
  }
  /** A toast with one Undo button. */
  function undo(text, fn, ms = 8000) {
    const t = Z.toast(text, 'ok', ms);
    t.append(h('button', { class: 'chip', type: 'button', text: 'Undo', onclick: () => { if (t.contains(document.activeElement) && top()) top().sheet.focus(); fn(); } }));
    return t;
  }
  async function start(path, name, goal, keep, push) {
    LS('goal:' + path, goal); LS('keep', String(keep)); LS('push', push ? '1' : '0');
    try {
      const ws = await Z.api('/api/term/workspaces', { path, title: name, goal, keep, push, opener: goal, agents: [{ name: me().name.split(/\s+/)[0].replace(/[^\w-]/g, '') || 'Ada', role: 'Works on this project for the owner.' }] });
      D.onChange();
      undo(`Working on ${name}.`, () => stop(ws.id, true), 5000);
    } catch (e) { Z.toast('Could not start: ' + e.message, 'warn'); }
  }
  async function stop(ws, archive) {
    try { await Z.api('/api/term/stop', { ws }); if (archive) await Z.api('/api/term/archive', { ws }); D.onChange(); Z.toast(archive ? 'Undone.' : 'Stopped after this turn.', 'ok'); } catch (e) { Z.toast(e.message, 'warn'); }
  }
  async function idea(ws, agent, text) {
    await Z.api('/api/term/say', { ws, agent, text: 'Idea from the owner: ' + text });
    D.onChange();
  }

  /** The dock: your smiley. */
  function dock() {
    const token = h('button', { class: 'dz-token', type: 'button', title: 'Drag me onto a project to start working on it (Enter: pick a project)', 'aria-label': 'Your agent: drag onto a project, or press Enter to pick one', onpointerdown: (e) => startDrag(e, token), onkeydown: (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); picker(); } } }, smiley(44));
    return h('div', { class: 'dz-dock', 'data-c': 'Home/Dock' }, token, h('div', { class: 'dz-hint' }, h('b', { text: me().name }), h('span', { class: 'muted small', text: 'drag onto a project →' })));
  }
  /** Idea box under a running agent. */
  function ideaBox(a) {
    const t = h('input', { class: 'inp dz-idea', placeholder: `Idea for ${a.name}… (Enter)`, 'aria-label': `idea for ${a.name}` });
    t.addEventListener('keydown', async (e) => { if (e.key !== 'Enter' || !t.value.trim()) return; e.preventDefault(); const v = t.value.trim(); t.value = ''; try { await idea(a.ws, a.name, v); Z.toast('Queued: it reads it after this turn.', 'ok'); } catch (er) { t.value = v; Z.toast(er.message, 'warn'); } });
    return h('div', { class: 'dz-ideabox' }, t, a.queued ? h('span', { class: 'dz-q mono', title: 'ideas waiting for the next turn', text: `${a.queued} queued` }) : null,
      h('button', { class: 'chip ghost', type: 'button', text: '■ Stop', title: 'stop after the current turn', onclick: () => stop(a.ws, false) }));
  }

  const more = document.getElementById('rail-more');
  if (more) {
    const set = (o) => { document.getElementById('rail').classList.toggle('more-open', o); more.setAttribute('aria-expanded', String(o)); LS('more', o ? '1' : '0'); };
    set(LS('more') === '1'); more.addEventListener('click', () => set(more.getAttribute('aria-expanded') !== 'true'));
  }
  Z.dispatch = { modal, undo, LOCKED, dock, ideaBox, smiley, picker, setProjects: (ps) => { D.projects = ps; }, projects: () => D.projects, onChange: (f) => { D.onChange = f; } };
})();
