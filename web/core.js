// Zorganic UI core: state root, DOM helpers, API, identity + W-grammar
// components, shell and polling. No build step, no remote code.
'use strict';

const Z = window.Z = {
  token: document.querySelector('meta[name="zorganic-token"]').content,
  previewPort: Number(document.querySelector('meta[name="zorganic-preview"]').content),
  // ── root state (top-down: everything below reads from here) ──
  state: null,        // /api/state — palette, budgets, user, security, ai
  overview: null,     // /api/overview — runs, procs, events, activity
  graph: null,        // /api/graph — entities + edges
  view: 'control',
  clickDepth: 0,
  views: {},
  hooks: [],          // functions called after each overview poll
  personas: new Map(),
  entities: new Map(),
};

// ─────────────────────────────── DOM ───────────────────────────────
// replaceChildren/append turn `null` into the text "null"; conditional
// children are idiomatic here, so drop null/false/undefined everywhere.
for (const name of ['replaceChildren', 'append']) {
  const orig = Element.prototype[name];
  Element.prototype[name] = function (...kids) { return orig.apply(this, kids.flat(3).filter((k) => k != null && k !== false)); };
}
Z.h = function h(tag, attrs, ...kids) {
  const svg = tag.startsWith('svg:');
  const el = document.createElementNS(svg ? 'http://www.w3.org/2000/svg' : 'http://www.w3.org/1999/xhtml', svg ? tag.slice(4) : tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
    else if (k === 'text') el.textContent = v;
    else if (k === 'style') el.style.cssText = v; // CSSOM: allowed under style-src 'self'
    else el.setAttribute(k, v === true ? '' : v);
  }
  for (const c of kids.flat(3)) if (c != null && c !== false) el.append(c.nodeType ? c : document.createTextNode(String(c)));
  return el;
};
const h = Z.h;
Z.$ = (s, el = document) => el.querySelector(s);
Z.$$ = (s, el = document) => [...el.querySelectorAll(s)];

// ─────────────────────────────── API ───────────────────────────────
Z.api = async function api(path, body) {
  const t0 = performance.now();
  const r = await fetch(path, {
    method: body === undefined ? 'GET' : 'POST',
    headers: { 'X-Zorganic-Token': Z.token, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const ct = r.headers.get('content-type') || '';
  const j = ct.includes('json') ? await r.json() : await r.arrayBuffer();
  Z.track('api', path.split('?')[0], 'fetch', performance.now() - t0);
  if (r.status === 403 && j && /token/.test(j.error || '') && !Z.reloading) {
    // The core restarted and issued a new session token: reload once to pick it up.
    Z.reloading = true; Z.status('core restarted — reconnecting…', 'warn'); setTimeout(() => location.reload(), 800);
  }
  if (!r.ok) throw new Error((j && j.error) || ('HTTP ' + r.status));
  return j;
};

// ─────────────────────────────── format ───────────────────────────────
Z.num = (n) => Number(n || 0).toLocaleString('en-US');
Z.bytes = (n) => { if (!n) return '0 B'; const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0; while (n >= 1000 && i < 4) { n /= 1000; i++; } return (n >= 100 || i === 0 ? n.toFixed(0) : n.toFixed(1)) + ' ' + u[i]; };
Z.pct = (s) => (s * 100 >= 10 ? (s * 100).toFixed(0) : (s * 100).toFixed(1)) + '%';
Z.secs = (ms) => ms < 1000 ? `${Math.round(ms)} ms` : ms >= 60000 ? `${Math.floor(ms / 60000)}m ${Math.round(ms % 60000 / 1000)}s` : `${(ms / 1000).toFixed(1)} s`;
Z.clock = (iso) => { const d = new Date(iso); return isNaN(d) ? iso : d.toLocaleTimeString('en-GB'); };
Z.ago = (unixOrIso) => {
  const t = typeof unixOrIso === 'number' ? unixOrIso * 1000 : Date.parse(unixOrIso);
  const s = Math.max(0, Math.round((Date.now() - t) / 1000));
  return s < 5 ? 'just now' : s < 60 ? `${s} s ago` : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? `${Math.floor(s / 3600)} h ago` : `${Math.floor(s / 86400)} d ago`;
};
// Messages from actions (saved, learned, failed…) stay readable for 4 s; the
// 1.5 s poll only repaints the idle/running summary once they have aged.
let statusHold = 0;
const setStatus = (text, cls) => { const s = Z.$('#status'); if (!s) return; s.textContent = text; s.title = text; s.className = 'pill ' + cls; };
Z.status = (text, cls = '') => { statusHold = Date.now() + 4000; setStatus(text, cls); };
const pollStatus = (text, cls = '') => { if (Date.now() >= statusHold) setStatus(text, cls); };

// ─────────────────────────────── identity ───────────────────────────────
// WHO is carried by SHAPE (kind) + MONOGRAM + an identity hue taken from a
// spectrum that never overlaps the functional colours (cyan/amber/emerald).
// Identity hues stay out of the functional bands (cyan ~188, emerald ~160,
// amber ~38, red ~350) so WHO is never mistaken for STATUS.
const ID_HUES = [265, 318, 222, 100, 290, 245, 335, 210, 275, 300, 232, 120];
Z.hueOf = (id) => { let x = 0; for (const c of String(id)) x = (x * 31 + c.charCodeAt(0)) >>> 0; return ID_HUES[x % ID_HUES.length]; };
Z.kindOf = (id) => id === 'zorganic' ? 'system' : id === '*' ? 'everyone' : String(id).split(':')[0];
Z.nameOf = (id) => {
  if (id === 'zorganic') return 'Zorganic';
  if (id === '*') return 'everyone';
  const p = Z.personas.get(id); if (p) return p.short || p.name;
  const e = Z.entities.get(id); if (e) return e.name;
  return id;
};
Z.fullNameOf = (id) => { const p = Z.personas.get(id); return p ? p.name : Z.nameOf(id); };
// Two words → initials ("Red team" → RT); one word → first two letters
// ("Artist" → Ar, "AI" → AI, "UI/UX" → UI), so short names do not collide.
Z.monogram = (name) => {
  const words = String(name).split(/[\s·—-]+/).map((w) => w.replace(/[^\p{L}\p{N}]/gu, '')).filter(Boolean);
  if (!words.length) return '?';
  if (words.length === 1) { const w = words[0]; return w.length <= 2 ? w.toUpperCase() : w[0].toUpperCase() + (w[1] === w[1].toUpperCase() ? w[1] : w[1].toLowerCase()); }
  return (words[0][0] + words[1][0]).toUpperCase();
};
// Paths read better relative to home; the full path stays in the tooltip.
Z.place = (p) => String(p || '').replace(/^\/Users\/[^/]+\//, '~/');

// Kind shapes: user ● · team ◎ · agent ⬡ · device ■ · software ◆ · service ▭ · project ▤ · storage ⛁ · system ✦
Z.glyph = function glyph(kind, label, hue, size = 28, extra = {}) {
  const s = size, c = s / 2, r = s / 2 - 2;
  const fill = `hsl(${hue} 42% 26%)`, stroke = `hsl(${hue} 70% 68%)`;
  const g = h('svg:svg', Object.assign({ class: 'glyph', width: s, height: s, viewBox: `0 0 ${s} ${s}`, 'aria-hidden': 'true', 'data-kind': kind }, extra));
  const poly = (pts) => h('svg:polygon', { points: pts.map((p) => p.join(',')).join(' '), fill, stroke, 'stroke-width': 1.5 });
  const hex = (rr) => Array.from({ length: 6 }, (_, i) => [c + rr * Math.cos(Math.PI / 6 + i * Math.PI / 3), c + rr * Math.sin(Math.PI / 6 + i * Math.PI / 3)]);
  switch (kind) {
    case 'agent': g.append(poly(hex(r))); break;
    case 'team': g.append(h('svg:circle', { cx: c, cy: c, r, fill: 'none', stroke, 'stroke-width': 1.5 }), h('svg:circle', { cx: c, cy: c, r: Math.max(1, r * 0.7), fill, stroke, 'stroke-width': 1 })); break;
    case 'device': g.append(h('svg:rect', { x: 2, y: 2, width: s - 4, height: s - 4, rx: 2, fill, stroke, 'stroke-width': 1.5 })); break;
    case 'software': g.append(poly([[c, 1.5], [s - 1.5, c], [c, s - 1.5], [1.5, c]])); break;
    case 'service': g.append(h('svg:rect', { x: 1.5, y: s * 0.2, width: s - 3, height: s * 0.6, rx: s * 0.3, fill, stroke, 'stroke-width': 1.5 })); break;
    case 'project': g.append(h('svg:path', { d: `M2 ${s * 0.25} h${s * 0.38} l${s * 0.08} ${s * 0.1} h${s * 0.46} v${s * 0.6} h${-(s - 4)} z`, fill, stroke, 'stroke-width': 1.5 })); break;
    case 'storage': g.append(h('svg:path', { d: `M2 ${s * 0.22} a${c - 2} ${s * 0.12} 0 0 1 ${s - 4} 0 v${s * 0.56} a${c - 2} ${s * 0.12} 0 0 1 ${-(s - 4)} 0 z`, fill, stroke, 'stroke-width': 1.5 })); break;
    case 'system': g.append(poly([[c, 1], [c + 4, c - 4], [s - 1, c], [c + 4, c + 4], [c, s - 1], [c - 4, c + 4], [1, c], [c - 4, c - 4]])); break;
    case 'everyone': g.append(h('svg:circle', { cx: c, cy: c, r, fill: 'none', stroke, 'stroke-dasharray': '3 2', 'stroke-width': 1.5 })); break;
    default: g.append(h('svg:circle', { cx: c, cy: c, r, fill, stroke, 'stroke-width': 1.5 }));
  }
  if (label) g.append(h('svg:text', { x: c, y: c + s * 0.13, 'text-anchor': 'middle', 'font-size': s * (label.length > 1 ? 0.34 : 0.42), 'font-weight': 700, fill: 'currentColor', text: label }));
  return g;
};

Z.actor = function actor(id, opts = {}) {
  const name = Z.nameOf(id), kind = Z.kindOf(id);
  return h('span', { class: 'actor', 'data-actor': id, title: `${Z.fullNameOf(id)} · ${id}` },
    Z.glyph(kind, Z.monogram(name), kind === 'system' ? 188 : Z.hueOf(id), opts.size || 20),
    h('span', { class: 'actor-name', text: name }));
};

const STATUS_LABEL = { start: '▶ started', ok: '✓ ok', warn: '▲ warning', error: '✕ failed', denied: '⊘ denied', info: '• info', running: '▶ running', pending: '… pending', skipped: '↷ skipped', queued: '… queued', cancelled: '■ cancelled' };
Z.statusChip = (st) => h('span', { class: 'st st-' + (st || 'info'), text: STATUS_LABEL[st] || st || 'info' });

// The W-card: every event answers WHO→TO, WHAT, WHERE, WHEN, HOW, WHY.
// Feeds repaint every poll, so a card only plays its arrival animation the
// first time its seq is seen (otherwise the whole feed flickers while a run is live).
const SEEN = new Set();
Z.wcard = function wcard(e, opts = {}) {
  const row = (label, value, cls = '', title) => value ? h('div', { class: 'w-row ' + cls }, h('span', { class: 'wl', text: label }), h('span', { class: 'wv', title: title || null, text: value })) : null;
  const fresh = e.seq != null && !SEEN.has(e.seq); if (e.seq != null) SEEN.add(e.seq);
  const card = h('article', { class: 'wcard card st-border-' + (e.status || 'info') + (opts.compact ? ' compact' : '') + (fresh ? ' fresh' : ''), 'data-c': 'WCard', 'data-seq': e.seq },
    h('div', { class: 'w-head' },
      h('span', { class: 'wl', text: 'WHO' }), Z.actor(e.from), h('span', { class: 'arrow', text: '→' }), h('span', { class: 'wl', text: 'TO' }), Z.actor(e.to),
      h('span', { class: 'grow' }), Z.statusChip(e.status),
      h('span', { class: 'when', title: e.timestamp }, h('span', { class: 'wl', text: 'WHEN' }), ` ${Z.clock(e.timestamp)} · ${Z.ago(e.timestamp)}`)),
    h('div', { class: 'w-what' }, h('span', { class: 'wl', text: 'WHAT' }), h('span', { class: 'wv', text: e.what })),
    opts.compact ? h('div', { class: 'w-row' }, h('span', { class: 'wl', text: 'WHERE' }), h('span', { class: 'wv where', title: e.where, text: Z.place(e.where) }), e.why ? h('span', { class: 'wl', text: ' WHY' }) : null, e.why ? h('span', { class: 'wv why', text: e.why }) : null)
      : [row('WHERE', Z.place(e.where), 'where', e.where), row('HOW', e.how), row('WHY', e.why, 'why')],
    e.run ? h('div', { class: 'w-run mono', text: `run #${e.run}${e.step ? ' · step ' + e.step : ''}` }) : null);
  if (e.seq != null && opts.learn !== false) card.append(learnRow(e));
  return card;
};

// ── learning feedback on any event (POST /api/learn) ──
// The feed repaints every poll; verdicts and half-typed notes live here, keyed
// by seq, so a repaint never loses them.
Z.learned = new Map();     // seq → verdict already sent
const DRAFT = { seq: null, verdict: null, note: '', focus: false };
const LEARN = [
  ['up', '👍', 'Good — do more of this'],
  ['down', '👎', 'Bad — do less of this'],
  ['correct', '✎', 'Correct it: say what should have happened'],
  ['rule', '⚑', 'Standing rule: injected into every future prompt to this agent'],
];
const LEARN_DONE = { up: '👍 learned', down: '👎 learned', correct: '✎ correction learned', rule: '⚑ rule learned' };
const LEARN_SAID = { up: '👍 more of this', down: '👎 less of this', correct: '✎ a correction', rule: '⚑ a standing rule' };
function learnAgent(e) { return Z.kindOf(e.from) === 'agent' ? e.from : e.to; }
async function sendLearn(e, verdict, note, rowEl) {
  const agent = learnAgent(e);
  rowEl.classList.add('busy');
  try {
    await Z.api('/api/learn', { agent, seq: e.seq, verdict, note: note || undefined });
    Z.learned.set(e.seq, verdict);
    if (DRAFT.seq === e.seq) Object.assign(DRAFT, { seq: null, verdict: null, note: '', focus: false });
    Z.status(`learned · ${Z.nameOf(agent)} got ${LEARN_SAID[verdict]}`, 'ok');
    // repaint every visible copy of this card's row (feed + details may both show it)
    for (const r of Z.$$(`.wcard[data-seq="${CSS.escape(String(e.seq))}"] > .w-learn`)) r.replaceWith(learnRow(e));
    if (rowEl.isConnected) rowEl.replaceWith(learnRow(e));
  } catch (err) {
    rowEl.classList.remove('busy');
    Z.status('learn: ' + err.message, 'warn'); Z.toast('Could not save feedback: ' + err.message, 'warn');
  }
}
function learnRow(e) {
  const done = Z.learned.get(e.seq);
  const agent = learnAgent(e);
  const rowEl = h('div', { class: 'w-learn' + (done ? ' done' : ''), 'data-c': 'WCard/Learn', role: 'group', 'aria-label': 'Teach ' + Z.nameOf(agent) });
  if (done) {
    rowEl.append(h('span', { class: 'learn-ok', title: `sent to ${Z.fullNameOf(agent)} · it shapes future prompts`, text: '✓ ' + LEARN_DONE[done] }));
    return rowEl;
  }
  const open = DRAFT.seq === e.seq ? DRAFT.verdict : null;
  if (open) {
    // the old card is still in the DOM while its replacement is built: keep focus across repaints
    const act = document.activeElement;
    const hadFocus = !!(act && act.classList && act.classList.contains('learn-note') && act.closest('.wcard')?.dataset.seq === String(e.seq));
    const input = h('input', { type: 'text', class: 'learn-note', maxlength: 400, value: DRAFT.note,
      placeholder: open === 'rule' ? `Rule for ${Z.nameOf(agent)}: always / never …` : 'What should have happened?',
      'aria-label': open === 'rule' ? 'Standing rule' : 'Correction',
      oninput: (ev) => { DRAFT.note = ev.target.value; },
      onkeydown: (ev) => {
        if (ev.key === 'Enter' && input.value.trim()) { ev.preventDefault(); sendLearn(e, open, input.value.trim(), rowEl); }
        else if (ev.key === 'Escape') { ev.preventDefault(); Object.assign(DRAFT, { seq: null, verdict: null, note: '', focus: false }); rowEl.replaceWith(learnRow(e)); }
        ev.stopPropagation();
      } });
    const save = h('button', { class: 'chip learn-save', text: '↵ Save', title: 'Enter', onclick: (ev) => { ev.stopPropagation(); if (input.value.trim()) sendLearn(e, open, input.value.trim(), rowEl); else input.focus(); } });
    const cancel = h('button', { class: 'chip ghost', text: '✕', title: 'Cancel (Esc)', 'aria-label': 'Cancel', onclick: (ev) => { ev.stopPropagation(); Object.assign(DRAFT, { seq: null, verdict: null, note: '', focus: false }); rowEl.replaceWith(learnRow(e)); } });
    rowEl.classList.add('open');
    rowEl.append(h('span', { class: 'wl', text: open === 'rule' ? 'RULE' : 'CORRECT' }), input, save, cancel);
    if (DRAFT.focus || hadFocus) {
      const caret = hadFocus ? act.selectionStart : input.value.length;
      DRAFT.focus = false;
      requestAnimationFrame(() => { if (input.isConnected) { input.focus(); input.setSelectionRange(caret, caret); } });
    }
    return rowEl;
  }
  rowEl.append(h('span', { class: 'wl', text: 'TEACH' }), ...LEARN.map(([v, ico, tip]) => h('button', {
    class: 'learn-btn', 'data-verdict': v, title: `${tip} (${Z.nameOf(agent)})`, 'aria-label': tip, text: ico,
    onclick: (ev) => {
      ev.stopPropagation();
      if (v === 'up' || v === 'down') { sendLearn(e, v, '', rowEl); return; }
      Object.assign(DRAFT, { seq: e.seq, verdict: v, note: '', focus: true });
      rowEl.replaceWith(learnRow(e));
    } })));
  return rowEl;
}

// One-line sentence of an event (latest-event strip, tooltips).
Z.sentence = (e) => `${Z.clock(e.timestamp)} · ${Z.nameOf(e.from)} → ${Z.nameOf(e.to)} · ${e.what} · in ${Z.place(e.where)}${e.why ? ' · because ' + e.why : ''}`;
// One honest tally for a run: passed / skipped / failed / denied of N checks.
// Counts over ALL steps of the run (the same N as "step x/N").
Z.tally = (run) => {
  const n = (k) => run.steps.filter((s) => k.includes(s.status)).length;
  return { total: run.steps.length, ok: n(['ok', 'warn']), skipped: n(['skipped']), failed: n(['error']), denied: n(['denied']), running: n(['running']), pending: n(['pending', 'queued']) };
};
Z.tallyText = (t) => [`${t.total} steps: ${t.ok} passed`, t.skipped && `${t.skipped} skipped`, t.failed && `${t.failed} failed`, t.denied && `${t.denied} denied`, t.running && `${t.running} running`, t.pending && `${t.pending} waiting`].filter(Boolean).join(' · ');

// The strip is one line that must survive narrow windows: each answer is a
// segment (label + value) that shrinks and ellipsizes; WHY goes first, then
// WHERE; the full sentence is always the strip's tooltip.
const seg = (cls, label, value, title) => h('span', { class: 'seg ' + cls }, label ? h('span', { class: 'wl', text: label }) : null, h('span', { class: 'seg-v', title: title || value, text: value }));
Z.paintStrip = function paintStrip() {
  const ev = Z.overview && Z.overview.events[0];
  const s = Z.$('#wstrip');
  const run = Z.overview && Z.overview.runs.find((r) => r.status === 'running');
  const cur = run && run.current != null ? run.steps[run.current] : null;
  s.classList.toggle('live', !!cur);
  if (cur) {
    const what = `${cur.title} · ${Z.secs(Date.now() - cur.started * 1000)} · step ${run.current + 1}/${run.steps.length} of run #${run.id}`;
    s.title = `NOW ${Z.nameOf(cur.persona)} · ${what} · in ${run.project_name} (${Z.place(run.path)})${cur.why ? ' · because ' + cur.why : ''}`;
    s.replaceChildren(h('span', { class: 'wl', text: 'NOW' }), Z.statusChip('running'), Z.actor(cur.persona, { size: 18 }),
      seg('strip-what', '', what),
      seg('strip-where', 'WHERE', `${run.project_name} · ${Z.place(run.path)}`, run.path),
      cur.why ? seg('strip-why', 'WHY', cur.why) : null);
    return;
  }
  if (!ev) { s.title = ''; s.replaceChildren(h('span', { class: 'muted', text: 'No activity yet.' })); return; }
  s.title = Z.sentence(ev);
  s.replaceChildren(
    h('span', { class: 'wl', text: 'LATEST' }), Z.statusChip(ev.status),
    h('span', { class: 'mono strip-when', text: Z.clock(ev.timestamp) }),
    h('span', { class: 'strip-who' }, Z.actor(ev.from, { size: 18 }), h('span', { class: 'arrow', text: '→' }), Z.actor(ev.to, { size: 18 })),
    seg('strip-what', '', ev.what),
    seg('strip-where', 'WHERE', Z.place(ev.where), ev.where),
    ev.why ? seg('strip-why', 'WHY', ev.why) : null);
};

// ─────────────────────────────── telemetry ───────────────────────────────
const tbuf = [];
Z.track = (kind, path, fn = '', ms = 0, depth = Z.clickDepth) => tbuf.push({ t: Date.now(), kind, path: String(path).slice(0, 250), fn: String(fn).slice(0, 60), ms: Math.round(ms * 100) / 100, depth });
Z.flushTelemetry = async () => {
  if (!tbuf.length) return;
  const batch = tbuf.splice(0, 200);
  try { await fetch('/api/telemetry', { method: 'POST', headers: { 'X-Zorganic-Token': Z.token, 'Content-Type': 'application/json' }, body: JSON.stringify(batch) }); }
  catch (e) { console.error('telemetry flush failed', e); }
};
setInterval(Z.flushTelemetry, 3000);
Z.selectorOf = (el) => {
  if (!(el instanceof Element)) return '';
  const parts = [];
  for (let e = el; e && e !== document.body && parts.length < 5; e = e.parentElement) {
    let p = e.tagName.toLowerCase();
    if (e.id) { parts.unshift(p + '#' + e.id); break; }
    const cls = [...e.classList].slice(0, 2); if (cls.length) p += '.' + cls.join('.');
    parts.unshift(p);
  }
  return parts.join(' > ');
};
document.addEventListener('click', (e) => {
  if (e.target.closest('#rail [data-view]')) Z.clickDepth = 1; else Z.clickDepth++;
  Z.track('click', Z.selectorOf(e.target), e.target.closest('[data-c]')?.dataset.c || '');
}, true);

// ─────────────────────────────── shell ───────────────────────────────
Z.register = (id, def) => { Z.views[id] = def; };
Z.go = function go(view, opts = {}) {
  const def = Z.views[view]; if (!def) { Z.status(`${view}: this view is not loaded`, 'warn'); return; }
  if (Z.views[Z.view] && Z.views[Z.view].leave) Z.views[Z.view].leave();
  Z.view = view;
  for (const b of Z.$$('#rail [data-view]')) { if (b.dataset.view === view) b.setAttribute('aria-current', 'page'); else b.removeAttribute('aria-current'); }
  Z.$('#view-title').textContent = def.title;
  Z.$('#top-extra').replaceChildren();
  const v = Z.$('#view'); v.replaceChildren(); v.dataset.c = 'View/' + def.title; v.className = 'view-' + view;
  Z.track('reach', view, 'go');
  try { sessionStorage.setItem('zorganic.view', view); } catch (e) { /* storage disabled */ }
  // panels rise in (motion.css); keyboard switches stay instant
  if (!opts.instant) { v.classList.add('v-enter'); clearTimeout(Z.enterT); Z.enterT = setTimeout(() => v.classList.remove('v-enter'), 700); }
  Promise.resolve(def.render()).catch((e) => { console.error(e); Z.status(def.title + ': ' + e.message, 'warn'); });
};
for (const b of Z.$$('#rail [data-view]')) b.addEventListener('click', () => Z.go(b.dataset.view));
// Rail order (CONTRACT.md): keys 1–9 follow the rail top to bottom.
const KEYS = ['control', 'swarm', 'calendar', 'graph', 'studio', 'files', 'docs', 'telemetry', 'settings'];
Z.railKeys = KEYS;
// After every lane script has registered, a rail button without a view says so instead of doing nothing.
document.addEventListener('DOMContentLoaded', () => {
  for (const b of Z.$$('#rail [data-view]')) if (!Z.views[b.dataset.view]) { b.setAttribute('aria-disabled', 'true'); b.title += ' (not loaded)'; }
});
document.addEventListener('keydown', (e) => {
  if (e.target.closest('input,textarea,select,[contenteditable],canvas.scene') || e.metaKey || e.ctrlKey || e.altKey) return;
  const i = Number(e.key);
  if (i >= 1 && i <= 9) { Z.clickDepth = 1; Z.go(KEYS[i - 1], { instant: true }); }
});

Z.applyVariant = function applyVariant(user) {
  const p = (user && user.props) || {};
  const root = document.documentElement;
  root.dataset.theme = p.theme || 'carbon';
  root.dataset.density = p.density || 'comfortable';
  const hue = Number(p.accent_hue) || Z.hueOf(user ? user.id : 'x');
  root.style.setProperty('--me-hue', hue);
  const me = Z.$('#me');
  me.replaceChildren(Z.glyph('user', Z.monogram(user ? user.name : '?'), hue, 22), h('span', { text: user ? user.name : '—' }));
  me.title = user ? `${user.name} · ${user.id} · role ${p.role || 'member'} · theme ${root.dataset.theme}` : '';
};

Z.refreshState = async function refreshState() {
  const s = await Z.api('/api/state');
  Z.state = s;
  for (const [k, v] of Object.entries(s.root.palette)) document.documentElement.style.setProperty('--' + k, v);
  Z.applyVariant(s.user);
  return s;
};

Z.refreshGraph = async function refreshGraph() {
  Z.graph = await Z.api('/api/graph');
  Z.entities = new Map(Z.graph.entities.map((e) => [e.id, e]));
  return Z.graph;
};

Z.poll = async function poll() {
  try {
    const o = await Z.api('/api/overview');
    const changed = !Z.overview || o.last_seq !== Z.overview.last_seq;
    Z.overview = o;
    for (const p of o.activity) Z.personas.set(p.id, p);
    Z.paintStrip();
    const running = o.runs.filter((r) => r.status === 'running');
    document.documentElement.toggleAttribute('data-live', running.length > 0);
    if (running.length) pollStatus(`▶ running: ${running.map((r) => r.project_name).join(', ')}`, 'live');
    else pollStatus(`idle · ${Z.num(o.index_items)} files indexed · ${Z.num(o.relations)} relations`, '');
    for (const f of Z.hooks) { try { f(o, changed); } catch (e) { console.error(e); } }
  } catch (e) { Z.status('core unreachable', 'warn'); }
};
setInterval(() => { if (Z.overview && Z.overview.runs.some((r) => r.status === 'running')) Z.paintStrip(); }, 1000);
setInterval(() => { const c = Z.$('#clock'); if (c) c.textContent = new Date().toLocaleString('en-GB', { weekday: 'short', day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', second: '2-digit' }); }, 1000);

Z.tip = (el, text) => {
  const tip = Z.$('#tip');
  el.addEventListener('mousemove', (e) => { tip.textContent = typeof text === 'function' ? text() : text; tip.style.left = Math.min(innerWidth - 320, e.clientX + 14) + 'px'; tip.style.top = e.clientY + 14 + 'px'; tip.classList.remove('hidden'); });
  el.addEventListener('mouseleave', () => tip.classList.add('hidden'));
};

Z.panel = (title, cls, ...kids) => h('section', { class: 'panel ' + (cls || 'plane'), 'data-c': 'Panel/' + title }, h('h2', { text: title }), ...kids);
Z.empty = (text) => h('div', { class: 'empty', text });
Z.reducedMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

// ─────────────────────────────── interaction helpers ───────────────────────────────
// Two-click destructive actions. First click arms the button (amber, label
// "Click again to …") for 4 s; the second click returns true.
//   onclick: (ev) => { if (!Z.confirm2(ev.currentTarget, 'Click again to delete')) return; … }
// Optional third argument: a function run on the confirming click.
const ARMED = new WeakMap();
Z.confirm2 = function confirm2(button, label, fn) {
  const st = ARMED.get(button);
  if (st) {
    clearTimeout(st.timer); ARMED.delete(button);
    button.classList.remove('armed'); button.replaceChildren(...st.kids); button.removeAttribute('aria-live');
    if (typeof fn === 'function') fn();
    return true;
  }
  const kids = [...button.childNodes];
  const disarm = () => { if (!ARMED.has(button)) return; ARMED.delete(button); button.classList.remove('armed'); button.replaceChildren(...kids); button.removeEventListener('blur', disarm); };
  ARMED.set(button, { kids, timer: setTimeout(disarm, 4000) });
  button.classList.add('armed'); button.setAttribute('aria-live', 'assertive');
  button.textContent = label || 'Click again to confirm';
  button.addEventListener('blur', disarm, { once: true });
  return false;
};

// Toasts: a stack in the bottom-right corner, newest last; click to dismiss.
// cls: '' | 'ok' | 'warn' | 'error' | 'live'.
Z.toast = function toast(text, cls = '', ms = 4200) {
  let host = Z.$('#toasts');
  if (!host) { host = h('div', { id: 'toasts', role: 'status', 'aria-live': 'polite', 'data-c': 'Shell/Toasts' }); document.body.append(host); }
  const ico = { ok: '✓', warn: '▲', error: '✕', live: '▶' }[cls] || '•';
  const t = h('div', { class: 'toast ' + cls, title: 'click to dismiss' }, h('span', { class: 'toast-ico', 'aria-hidden': 'true', text: ico }), h('span', { class: 'toast-t', text }));
  const bye = () => { if (!t.isConnected || t.classList.contains('out')) return; t.classList.add('out'); setTimeout(() => t.remove(), Z.reducedMotion() ? 0 : 220); };
  t.addEventListener('click', bye);
  host.append(t);
  while (host.children.length > 5) host.firstElementChild.remove();
  setTimeout(bye, ms);
  return t;
};

// Model pill for an agent: assigned → solid, default → dim italic,
// "none — runs commands only" → greyed "cmd" (the agent never calls an LLM).
Z.modelBadge = function modelBadge(model, source) {
  const m = String(model || '');
  if (!m) return h('span', { class: 'mb mb-none', title: 'no model known', text: '—' });
  if (/^none\b/i.test(m)) return h('span', { class: 'mb mb-cmd', title: 'none — runs commands only: this agent never calls an LLM', text: 'cmd' });
  const dflt = source === 'default';
  return h('span', { class: 'mb ' + (dflt ? 'mb-default' : 'mb-assigned'), title: `${m} · ${dflt ? 'default model (not assigned to this agent)' : 'assigned to this agent'}`, text: m });
};

// Keyboard hint: Z.kbd('⌘K'), Z.kbd('Esc').
Z.kbd = (text) => h('kbd', { class: 'kbd', text });

// A long path that ellipsizes in place; the full path is the tooltip.
Z.pathSpan = (p, cls = '') => h('span', { class: 'path ' + cls, title: String(p || ''), text: Z.place(p) });

// Scroll affordance: scroll areas get .can-up / .can-down (or -left/-right)
// so CSS can fade the edge that hides more content. Recomputed on scroll,
// resize, view change and after every poll repaint.
const SCROLLERS = '.scroll, .lane, .swarm-body, .gmain, .run-list, .term, .md, .md-list, .next-strip, .blocks.board, [data-scroll]';
const edgeOf = (el) => {
  const y = el.scrollHeight - el.clientHeight > 2, x = !y && el.scrollWidth - el.clientWidth > 2;
  el.classList.toggle('can-up', y && el.scrollTop > 1);
  el.classList.toggle('can-down', y && el.scrollTop + el.clientHeight < el.scrollHeight - 1);
  el.classList.toggle('can-left', x && el.scrollLeft > 1);
  el.classList.toggle('can-right', x && el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
};
let edgeQueued = false, edgeLast = 0;
Z.edges = () => {
  if (edgeQueued) return; edgeQueued = true;
  const run = () => requestAnimationFrame(() => { edgeQueued = false; edgeLast = performance.now(); for (const el of Z.$$(SCROLLERS)) edgeOf(el); });
  const wait = 250 - (performance.now() - edgeLast); // at most 4 passes a second, whatever mutates the DOM
  if (wait > 0) setTimeout(run, wait); else run();
};
document.addEventListener('scroll', (e) => { const el = e.target; if (el instanceof Element && el.matches(SCROLLERS)) edgeOf(el); }, true);
addEventListener('resize', Z.edges);
Z.hooks.push(() => Z.edges());
new MutationObserver(Z.edges).observe(Z.$('#view') || document.body, { childList: true, subtree: true });
