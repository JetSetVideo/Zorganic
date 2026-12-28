/* Terminal — N Hermes agents, each in its own terminal pane with its own
   session, messaging each other with `@Name: text`. Backend: src/term.rs. */
(() => {
  'use strict';
  const { h } = Z;

  // ───────────── constants ─────────────
  const POLL_MS = 2000;
  const MAX_AGENTS = 6;
  const PREFILL_KEY = 'zorganic.duo.prefill';
  const SEL_KEY = 'zorganic.term.sel';
  const COLS = [1, 1, 2, 3, 2, 3, 3]; // grid columns by pane count
  const KIND_MARK = { in: '❯', out: '', msg: '→', err: '✗', sys: '·' };
  const API = '/api/term/';

  const T = { list: [], sel: localStorage.getItem(SEL_KEY) || '', data: null, timer: 0, form: null, edit: '', playbooks: [], drafts: {} };

  // ───────────── small pure helpers ─────────────
  const shortDir = (p) => String(p || '').replace(/^\/home\/[^/]+/, '~').replace(/^\/Users\/[^/]+/, '~');
  const lastDir = (p) => shortDir(p).split('/').filter(Boolean).pop() || '~';
  const elapsed = (since, now) => Z.secs(Math.max(0, (now - since) * 1000));
  const cols = (n) => COLS[Math.min(n, MAX_AGENTS)] || 3;
  const modelLabel = (a) => [a.provider || 'default', a.model].filter(Boolean).join(' / ');
  const shortSid = (sid) => sid ? sid.slice(-8) : 'new';
  const api = (p, body) => Z.api(API + p, body);
  const eyebrow = (text) => h('span', { class: 'tm-eye', text });

  // ───────────── data ─────────────
  async function loadList() { T.list = await api('workspaces').catch(() => []); }
  async function loadWs() { T.data = T.sel ? await api('ws?id=' + encodeURIComponent(T.sel)).catch(() => null) : null; }
  async function loadPlaybooks() { if (!T.playbooks.length) T.playbooks = await Z.api('/api/pb/playbooks').catch(() => []); }

  function select(id) { T.sel = id; T.form = null; T.edit = ''; localStorage.setItem(SEL_KEY, id); refresh(true); }

  async function refresh(full) {
    clearTimeout(T.timer);
    if (Z.view !== 'terminal') return;
    await loadList();
    if (T.sel && !T.list.some((w) => w.id === T.sel)) T.sel = '';
    if (!T.sel && !T.form && T.list.length) T.sel = T.list[0].id;
    await loadWs();
    if (full || !Z.$('#tm-root .tm-grid') || paneCountChanged()) render(); else patch();
    T.timer = setTimeout(() => refresh(false), POLL_MS);
  }
  const paneCountChanged = () => T.data && Z.$$('#tm-root .tm-pane').length !== T.data.agents.length;

  // ───────────── render: shell ─────────────
  function render() {
    const root = Z.$('#tm-root'); if (!root) return;
    root.replaceChildren(header(), T.form ? newForm(T.form) : T.data ? grid(T.data) : Z.empty('No terminals yet — open one with + Terminal.'));
  }

  function header() {
    const d = T.data;
    const tabs = h('div', { class: 'tm-tabs' }, ...T.list.map((w) => h('button', {
      class: 'tm-tab' + (w.id === T.sel && !T.form ? ' on' : ''), title: shortDir(w.path), onclick: () => select(w.id),
    }, h('span', { text: w.title }), h('span', { class: 'tm-n', text: String(w.agents) }))));
    const ctl = d && !T.form ? [
      h('label', { class: 'tm-auto', title: 'Let @mentions run the addressed agent automatically, up to the budget' },
        h('input', { type: 'checkbox', checked: d.auto ? '' : null, onchange: (e) => api('auto', { ws: d.id, auto: e.target.checked }).then(() => refresh(false)) }),
        ' Auto ', h('span', { class: 'tm-budget', text: `${d.used || 0}/${d.budget}` })),
      h('input', { class: 'tm-num', type: 'number', min: 1, max: 100, value: d.budget, title: 'Turn budget for Auto', onchange: (e) => api('auto', { ws: d.id, budget: Number(e.target.value) }) }),
      h('button', { class: 'tm-btn danger', text: '■ Stop', title: 'Stop automatic turns and clear queues', onclick: () => api('stop', { ws: d.id }).then(() => Z.status('stopped')) }),
      h('button', { class: 'tm-btn', text: '+ Agent', disabled: d.agents.length >= MAX_AGENTS ? '' : null, onclick: () => api('agent/add', { ws: d.id }).then(() => refresh(true)) }),
      h('button', { class: 'tm-btn ghost', text: 'Archive', onclick: () => confirm('Archive this terminal group?') && api('archive', { ws: d.id }).then(() => { T.sel = ''; refresh(true); }) }),
    ] : [];
    return h('div', { class: 'tm-head' },
      h('div', { class: 'tm-titles' }, eyebrow('Terminal'), h('h2', { text: d && !T.form ? d.title : 'Hermes agents' }),
        d && !T.form ? h('span', { class: 'tm-path', text: shortDir(d.path) }) : null),
      tabs, h('span', { class: 'grow' }), ...ctl,
      h('button', { class: 'tm-btn primary', text: '+ Terminal', title: 'One Hermes terminal in a folder', onclick: () => openForm({ count: 1 }) }),
      h('button', { class: 'tm-btn', text: '+ Group', title: 'Several agents that talk to each other', onclick: () => openForm({ count: 2 }) }));
  }

  // ───────────── new terminal / group form ─────────────
  function openForm(f) { T.form = Object.assign({ title: '', path: (T.data && T.data.path) || '', count: 1, names: '', opener: '' }, f); render(); }

  function newForm(f) {
    const field = (label, el) => h('label', { class: 'tm-field' }, eyebrow(label), el);
    const inp = (k, attrs = {}) => h('input', Object.assign({ value: f[k] ?? '', oninput: (e) => { f[k] = e.target.value; } }, attrs));
    const submit = async () => {
      const names = String(f.names || '').split(',').map((x) => x.trim()).filter(Boolean);
      const count = Math.max(1, Math.min(MAX_AGENTS, Number(f.count) || 1));
      const r = await api('workspaces', { title: f.title, path: f.path, count, opener: f.opener, agents: Array.from({ length: count }, (_, i) => ({ name: names[i] || '' })) }).catch((e) => ({ error: String(e) }));
      if (r.error) return Z.status(r.error, 'warn');
      select(r.id);
    };
    return h('div', { class: 'tm-form panel' },
      h('div', { class: 'tm-titles' }, eyebrow(f.count > 1 ? 'New group' : 'New terminal'), h('h2', { text: f.count > 1 ? 'Agents that talk to each other' : 'Hermes in a folder' })),
      field('Folder', inp('path', { placeholder: '/home/you/project', class: 'mono' })),
      field('Title', inp('title', { placeholder: 'defaults to the folder name' })),
      h('div', { class: 'tm-row' },
        field('Agents', inp('count', { type: 'number', min: 1, max: MAX_AGENTS, class: 'tm-num' })),
        field('Names (comma)', inp('names', { placeholder: 'Ada, Bram' }))),
      field('Opener (first message to the first agent, optional)', h('textarea', { rows: 4, oninput: (e) => { f.opener = e.target.value; } }, f.opener || '')),
      h('div', { class: 'tm-row' }, h('button', { class: 'tm-btn primary', text: 'Open', onclick: submit }), h('button', { class: 'tm-btn ghost', text: 'Cancel', onclick: () => { T.form = null; refresh(true); } })));
  }

  // ───────────── panes ─────────────
  function grid(d) {
    return h('div', { class: 'tm-grid', style: `--tm-cols:${cols(d.agents.length)}` }, ...d.agents.map((a) => pane(d, a)));
  }

  function pane(d, a) {
    const el = h('section', { class: 'tm-pane', 'data-agent': a.name, style: `--ac:${a.color}` },
      paneHead(d, a), h('div', { class: 'tm-log' }), editor(d, a), promptLine(d, a));
    fillLog(el.querySelector('.tm-log'), d, a);
    return el;
  }

  function paneHead(d, a) {
    return h('header', { class: 'tm-ph' },
      h('span', { class: 'tm-dot' }), h('b', { class: 'tm-name', text: a.name }),
      h('span', { class: 'tm-meta', text: modelLabel(a) }),
      h('span', { class: 'tm-meta mono', title: a.cwd, text: shortDir(a.cwd) }),
      h('span', { class: 'grow' }),
      h('span', { class: 'tm-meta mono', title: 'Hermes session ' + (a.session_id || '(starts on first turn)'), text: '#' + shortSid(a.session_id) }),
      h('label', { class: 'tm-zip' + (a.compress !== false ? ' on' : ''), title: 'Compress the context sent each turn (on unless you switch it off)' },
        h('input', { type: 'checkbox', checked: a.compress !== false ? '' : null, onchange: (e) => api('agent', { ws: d.id, agent: a.name, compress: e.target.checked }).then(() => refresh(false)) }), ' zip'),
      h('button', { class: 'tm-ico', title: 'Agent behaviour', text: '⚙', onclick: () => { T.edit = T.edit === a.name ? '' : a.name; loadPlaybooks().then(render); } }),
      d.agents.length > 1 ? h('button', { class: 'tm-ico', title: 'Remove agent', text: '×', onclick: () => confirm(`Remove ${a.name}?`) && api('agent/remove', { ws: d.id, agent: a.name }).then(() => refresh(true)) }) : null);
  }

  function promptLine(d, a) {
    const key = d.id + '/' + a.name;
    const send = async (ta) => {
      const text = ta.value; ta.value = ''; T.drafts[key] = '';
      const r = await api('say', { ws: d.id, agent: a.name, text }).catch((e) => ({ error: String(e) }));
      if (r && r.error) Z.status(r.error, 'warn');
      refresh(false);
    };
    const ta = h('textarea', {
      class: 'tm-input', rows: 1, placeholder: (a.pending || []).length ? `${a.pending.length} message(s) waiting — Enter on empty runs them` : 'type a message, Enter to run',
      oninput: (e) => { T.drafts[key] = e.target.value; },
      onkeydown: (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(e.target); } },
    });
    ta.value = T.drafts[key] || '';
    return h('div', { class: 'tm-prompt' }, h('span', { class: 'tm-ps', text: `${a.name.toLowerCase()}@${lastDir(a.cwd)} ❯` }), ta);
  }

  function entryEl(e, a) {
    const mark = KIND_MARK[e.kind] ?? '';
    if (e.kind === 'msg') {
      const outgoing = e.from === a.name;
      return h('div', { class: 'tm-e tm-msg' + (outgoing ? ' out' : ' inc') },
        h('span', { class: 'tm-arrow', text: `${e.from} → ${e.to}` }), h('span', { text: ' ' + e.text }));
    }
    if (e.kind === 'in') {
      return h('div', { class: 'tm-e tm-in' },
        h('span', { class: 'tm-ps', text: e.from === 'owner' ? mark : `${e.from} → ${a.name} ${mark}` }), h('span', { text: ' ' + e.text }),
        e.tok_before ? zipChip(e) : null);
    }
    return h('div', { class: 'tm-e tm-' + e.kind },
      e.kind === 'err' ? h('span', { text: mark + ' ' }) : null, h('span', { text: e.text }),
      e.secs != null ? h('span', { class: 'tm-secs', text: ` · ${Z.secs(e.secs * 1000)}` }) : null);
  }

  function zipChip(e) {
    const label = e.compressed ? `⇣ ${e.tok_before}→${e.tok_after} tok` : `${e.tok_before} tok`;
    return h('button', { class: 'tm-chip', title: 'View the prompt that was sent', text: label, onclick: () => showPrompt(e) });
  }

  function fillLog(log, d, a) {
    const stick = log.scrollTop + log.clientHeight >= log.scrollHeight - 30;
    const kids = (a.log || []).map((e) => entryEl(e, a));
    if (a.busy_since) kids.push(h('div', { class: 'tm-e tm-working', text: `working… ${elapsed(a.busy_since, d.now)}${a.queued ? ` · ${a.queued} queued` : ''}` }));
    if (!kids.length) kids.push(h('div', { class: 'tm-e tm-sys', text: `Hermes · ${modelLabel(a)} · ${shortDir(a.cwd)}\ninbox ${shortDir(a.inbox)}` }));
    log.replaceChildren(...kids);
    if (stick) log.scrollTop = log.scrollHeight;
  }

  // Update logs/heads in place so typing and scroll survive the poll.
  function patch() {
    const d = T.data; if (!d) return;
    Z.$('#tm-root .tm-head').replaceWith(header());
    for (const a of d.agents) {
      const el = Z.$(`#tm-root .tm-pane[data-agent="${CSS.escape(a.name)}"]`); if (!el) { render(); return; }
      el.querySelector('.tm-ph').replaceWith(paneHead(d, a));
      fillLog(el.querySelector('.tm-log'), d, a);
      el.querySelector('.tm-input').placeholder = (a.pending || []).length ? `${a.pending.length} message(s) waiting — Enter on empty runs them` : 'type a message, Enter to run';
    }
  }

  // ───────────── behaviour editor ─────────────
  function editor(d, a) {
    if (T.edit !== a.name) return h('div', { class: 'tm-edit', hidden: '' });
    const v = { name: a.name, role: a.role, playbook: a.playbook, max_turns: a.max_turns, provider: a.provider, model: a.model, cwd: a.cwd, color: a.color };
    const field = (label, el) => h('label', { class: 'tm-field' }, eyebrow(label), el);
    const inp = (k, attrs = {}) => h('input', Object.assign({ value: v[k] ?? '', oninput: (e) => { v[k] = e.target.value; } }, attrs));
    const pb = h('select', { onchange: (e) => { v.playbook = e.target.value; } },
      h('option', { value: '', text: '— none —' }), ...T.playbooks.map((p) => h('option', { value: p.name, text: p.title || p.name, selected: p.name === a.playbook ? '' : null })));
    const save = async (extra = {}) => {
      const r = await api('agent', Object.assign({ ws: d.id, agent: a.name }, v, { max_turns: Number(v.max_turns) || 8 }, extra)).catch((e) => ({ error: String(e) }));
      if (r.error) return Z.status(r.error, 'warn');
      T.edit = ''; refresh(true);
    };
    return h('div', { class: 'tm-edit' },
      h('div', { class: 'tm-row' }, field('Name', inp('name')), field('Colour', inp('color', { type: 'color', class: 'tm-color' })), field('Max turns', inp('max_turns', { type: 'number', min: 1, max: 200, class: 'tm-num' }))),
      field('Role / system prompt (prepended to every turn)', h('textarea', { rows: 3, oninput: (e) => { v.role = e.target.value; } }, a.role || '')),
      field('Playbook (loaded on the first turn)', pb),
      h('div', { class: 'tm-row' }, field('Provider', inp('provider', { placeholder: 'default' })), field('Model', inp('model', { placeholder: 'default' }))),
      field('Working dir', inp('cwd', { class: 'mono' })),
      h('div', { class: 'tm-row' },
        h('button', { class: 'tm-btn primary', text: 'Save', onclick: () => save() }),
        h('button', { class: 'tm-btn', text: 'New session', title: 'Forget the Hermes session; next turn starts fresh', onclick: () => save({ reset_session: true }) }),
        h('button', { class: 'tm-btn ghost', text: 'Cancel', onclick: () => { T.edit = ''; render(); } })));
  }

  // ───────────── prompt viewer (compressed ↔ decompressed) ─────────────
  async function showPrompt(e) {
    const dec = e.compressed ? (await api('decompress', { text: e.prompt }).catch(() => ({ text: '' }))).text : e.prompt;
    const pre = h('pre', { class: 'tm-pre', text: e.compressed ? e.prompt : dec });
    let showing = 'sent';
    const toggle = h('button', { class: 'tm-btn', text: 'View decompressed', disabled: e.compressed ? null : '', onclick: () => {
      showing = showing === 'sent' ? 'readable' : 'sent';
      pre.textContent = showing === 'sent' ? e.prompt : dec;
      toggle.textContent = showing === 'sent' ? 'View decompressed' : 'View compressed';
    } });
    const close = () => modal.remove();
    const modal = h('div', { class: 'tm-modal', onclick: (ev) => { if (ev.target === modal) close(); } },
      h('div', { class: 'tm-dialog panel' },
        h('div', { class: 'tm-head' }, h('div', { class: 'tm-titles' }, eyebrow('Prompt sent'), h('h2', { text: e.compressed ? `${e.tok_before} → ${e.tok_after} tokens` : `${e.tok_before} tokens · not compressed` })),
          h('span', { class: 'grow' }), toggle, h('button', { class: 'tm-btn ghost', text: 'Close', onclick: close })), pre));
    document.body.append(modal);
  }

  // ───────────── prefill from Aim / Playbooks ─────────────
  function takePrefill() {
    const raw = localStorage.getItem(PREFILL_KEY); if (!raw) return;
    localStorage.removeItem(PREFILL_KEY);
    try {
      const p = JSON.parse(raw); const names = p.agents || [];
      openForm({ title: p.title || '', opener: p.opener || '', path: p.path || '', count: Math.max(1, Math.min(MAX_AGENTS, names.length || 2)), names: names.join(', ') });
    } catch (e) { /* bad prefill */ }
  }

  Z.register('terminal', {
    title: 'Terminal',
    async render() {
      Z.$('#view').append(h('div', { id: 'tm-root', class: 'tm' }, Z.empty('loading…')));
      takePrefill();
      refresh(true);
    },
    leave() { clearTimeout(T.timer); },
  });
})();
