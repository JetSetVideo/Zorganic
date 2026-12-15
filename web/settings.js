// Settings: a navigable page. Left: sticky section nav + search (filters
// sections and individual fields by label; Enter jumps to the first match).
// Right: scrolling section cards. #settings/<section> remembers the section.
// Sections: Plans & usage (first) · You & design variant · AI provider & key ·
// Agent models · Learning · Hardware & terminals · Swarm boundaries · Security.
'use strict';
(() => {
  const { h } = Z;
  // Calendar accent: CSS var on :root, mirrored in localStorage for an instant first paint.
  const CAL_ACCENT_LS = 'zorganic.cal.accent';
  const applyCalAccent = (hex) => { if (/^#[0-9a-f]{6}$/i.test(hex || '')) { document.documentElement.style.setProperty('--cal-accent', hex); try { localStorage.setItem(CAL_ACCENT_LS, hex); } catch (_) {} } };
  Z.applyCalAccent = applyCalAccent;
  try { applyCalAccent(localStorage.getItem(CAL_ACCENT_LS)); } catch (_) {}
  const S = { root: null, main: null, nav: null, secs: {}, active: null, data: {}, q: '', hits: [], lock: 0, raf: 0 };
  const LS_KEY = 'zorganic.settings.section';

  // ─────────────────────────────── helpers ───────────────────────────────
  const ms = (t) => t == null ? NaN : typeof t === 'number' ? (t < 1e12 ? t * 1000 : t) : Date.parse(t);
  const when = (t) => { const d = new Date(ms(t)); return isNaN(d) ? String(t == null ? '—' : t) : d.toLocaleString('en-GB', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' }); };
  const ago = (t) => { const m = ms(t); return isNaN(m) ? '' : Z.ago(Math.floor(m / 1000)); };
  const isNum = (v) => typeof v === 'number' && isFinite(v);
  const compact = (n) => n >= 1e6 ? (n / 1e6).toFixed(n >= 1e7 ? 0 : 1) + 'M' : n >= 1e3 ? (n / 1e3).toFixed(n >= 1e4 ? 0 : 1) + 'k' : String(Math.round(n));
  const wl = (t) => h('span', { class: 'wl', text: t });
  const hint = (...kids) => h('p', { class: 'set-hint' }, ...kids);
  const sub = (t, ...extra) => h('div', { class: 'set-subhead' }, h('h3', { class: 'set-sub', text: t }), ...extra);
  const card = (title, ...kids) => h('div', { class: 'set-card card' }, h('h4', { class: 'set-cardtitle', text: title }), ...kids);
  const est = () => h('span', { class: 'set-est', title: 'Counted by Zorganic from text length when the provider does not report usage', text: 'estimated (~4 chars/token)' });
  const actor = (id) => Z.actor(id || 'zorganic', { size: 18 });
  const load = (k, path) => S.data[k] || (S.data[k] = Z.api(path));
  const reason = (e) => { const m = (e && e.message) || String(e); return /owner|forbidden|403|not allowed|denied|right/i.test(m) ? 'Not allowed — ' + m : m; };
  // Every datum next to its label; rows are search targets (class set-field).
  const kv = (rows) => h('dl', { class: 'kv set-kv' }, ...rows.filter(Boolean).map(([k, v, cls]) =>
    h('div', { class: 'set-kvrow set-field', 'data-label': String(k).toLowerCase() }, h('dt', { text: k }), h('dd', { class: cls || '', title: typeof v === 'string' ? v : null }, v == null || v === '' ? '—' : v))));
  let uid = 0;
  // A labelled control. `search:false` keeps form-internal fields out of the search index.
  const field = (label, control, extra = [], opts = {}) => {
    const id = 'setf' + (++uid);
    if (control && control.matches && control.matches('input,select,textarea')) control.id = id;
    return h('div', { class: (opts.search === false ? 'set-ff' : 'set-field set-ff') + (opts.cls ? ' ' + opts.cls : ''), 'data-label': label.toLowerCase() + ' ' + (opts.keys || '') },
      h('label', { class: 'wl', for: id, text: label }), h('div', { class: 'set-ctl' }, control, extra));
  };
  const inp = (type, val, attrs = {}) => h('input', Object.assign({ type, class: 'set-in', value: val == null ? '' : val }, attrs));
  const sel = (opts, cur, attrs = {}) => h('select', Object.assign({ class: 'set-in' }, attrs), ...opts.map(([v, l]) => h('option', { value: v, text: l, selected: String(cur) === String(v) })));

  // Save button with inline success/failure state (and the reason on failure).
  const saveBtn = (text, fn, cls = 'primary') => {
    const msg = h('span', { class: 'set-msg', role: 'status', 'aria-live': 'polite' });
    const b = h('button', { class: 'btn set-save ' + cls, type: 'button', text });
    let timer;
    b.addEventListener('click', async () => {
      clearTimeout(timer); b.disabled = true; b.classList.remove('is-ok', 'is-fail'); b.textContent = 'Saving…'; msg.textContent = ''; msg.className = 'set-msg';
      try {
        const note = await fn();
        b.classList.add('is-ok'); b.textContent = '✓ Saved'; msg.textContent = typeof note === 'string' ? note : ''; msg.classList.add('ok-text');
        timer = setTimeout(() => { b.classList.remove('is-ok'); b.textContent = text; msg.textContent = ''; }, 2600);
      } catch (e) {
        b.classList.add('is-fail'); b.textContent = '✕ Failed'; msg.textContent = reason(e); msg.classList.add('fail-text');
        timer = setTimeout(() => { b.classList.remove('is-fail'); b.textContent = text; }, 4000);
      } finally { b.disabled = false; }
    });
    return h('span', { class: 'set-savewrap' }, b, msg);
  };
  // Destructive: first click arms ("Click again to …"), second click acts.
  const confirmBtn = (text, fn) => {
    const b = h('button', { class: 'btn set-danger', type: 'button', text });
    let armed = false, t;
    const disarm = () => { armed = false; b.classList.remove('armed'); b.textContent = text; };
    b.addEventListener('click', async () => {
      if (!armed) { armed = true; b.classList.add('armed'); b.textContent = 'Click again to ' + text.toLowerCase(); t = setTimeout(disarm, 3500); return; }
      clearTimeout(t); armed = false; b.classList.remove('armed'); b.disabled = true; b.textContent = '…';
      try { await fn(); b.classList.add('is-ok'); b.textContent = '✓ Done'; } catch (e) { b.classList.add('is-fail'); b.textContent = '✕ ' + reason(e); }
      finally { b.disabled = false; setTimeout(() => { b.classList.remove('is-ok', 'is-fail'); b.textContent = text; }, 3200); }
    });
    b.addEventListener('blur', () => { if (armed) { clearTimeout(t); disarm(); } });
    return b;
  };
  // Meter vs a limit: amber > 80 %, red > 100 %.
  const meter = (v, limit, label) => {
    if (!isNum(limit) || limit <= 0) return h('div', { class: 'set-meter none', title: 'no limit set' }, h('i'));
    const f = (v || 0) / limit, i = h('i'); i.style.width = Math.min(100, f * 100) + '%';
    return h('div', { class: 'set-meter' + (f > 1 ? ' over' : f > 0.8 ? ' high' : ''), role: 'meter', 'aria-label': label || 'usage', 'aria-valuemin': 0, 'aria-valuemax': limit, 'aria-valuenow': v || 0, title: `${Z.num(v)} of ${Z.num(limit)} · ${Z.pct(f)}` }, i);
  };
  const fracCls = (v, b) => !isNum(b) || b <= 0 ? 'muted' : v / b > 1 ? 'fail-text' : v / b > 0.8 ? 'warn-text' : 'ok-text';
  const fracTxt = (v, b) => !isNum(b) || b <= 0 ? 'no budget set' : `${Z.pct(v / b)} of ${Z.num(b)} budget`;
  const kpi = (label, value, note, ...extra) => h('div', { class: 'set-kpi card set-field', 'data-label': label.toLowerCase() },
    wl(label), h('div', { class: 'set-kpi-v', text: value }), extra, note ? h('div', { class: 'set-kpi-n', text: note }) : null);
  // Generic "name · numbers · share bar" table.
  function shareTable(rows, o) {
    if (!rows || !rows.length) return Z.empty(o.empty || 'Nothing yet.');
    const total = rows.reduce((a, r) => a + (o.val(r) || 0), 0) || 1;
    return h('table', { class: 'grid set-table' },
      h('thead', {}, h('tr', {}, h('th', { text: o.head }), ...o.cols.map(([t]) => h('th', { class: 'num', text: t })), h('th', { text: 'share' }))),
      h('tbody', {}, ...rows.map((r) => {
        const f = (o.val(r) || 0) / total, bar = h('i'); bar.style.width = (f * 100).toFixed(1) + '%';
        return h('tr', { class: 'set-field', 'data-label': (o.label(r) + ' ' + o.head).toLowerCase() },
          h('td', {}, o.name(r)), ...o.cols.map(([, fn]) => h('td', { class: 'num mono', text: fn(r) })),
          h('td', { class: 'set-sharecell' }, h('div', { class: 'set-share', title: Z.pct(f) }, bar)));
      })));
  }

  // ─────────────────────────────── sections ───────────────────────────────
  // Collapsible groups (only General open by default); sections render as cards in a 2-column grid.
  const GROUPS = [
    { id: 'general', title: 'General', q: 'who you are', open: true },
    { id: 'appearance', title: 'Appearance', q: 'how it looks' },
    { id: 'shortcuts', title: 'Shortcuts', q: 'keyboard' },
    { id: 'aikeys', title: 'AI & keys', q: 'providers' },
    { id: 'plansg', title: 'Plans & usage', q: 'what it costs' },
    { id: 'agents', title: 'Agents', q: 'models · learning · boundaries' },
    { id: 'advanced', title: 'Advanced', q: 'machine · network' },
  ];
  const GROUP_KEY = 'zorganic.settings.groups';
  const SECTIONS = [
    { id: 'you', group: 'general', icon: '●', title: 'Active user', state: true, words: 'user person switch' },
    { id: 'appearance', group: 'appearance', icon: '◐', title: 'Design variant', state: true, wide: true, words: 'theme density accent colour color variant' },
    { id: 'calendar', group: 'appearance', icon: '▦', title: 'Calendar & Google Calendar', state: true, wide: true, words: 'calendar accent colour color google ics feed subscribe tunnel export download' },
    { id: 'shortcuts', group: 'shortcuts', icon: '⌨', title: 'Keyboard shortcuts', words: 'keys hotkey alt aim enter escape' },
    { id: 'ai', group: 'aikeys', icon: '⚿', title: 'AI provider & key', state: true, wide: true, words: 'api key keychain provider model endpoint anthropic openai openrouter rag' },
    { id: 'plans', group: 'plansg', icon: '◫', title: 'Plans & usage', keys: ['usage'], wide: true, words: 'subscriptions billing cost budget tokens consumption compute storage disk calls' },
    { id: 'models', group: 'agents', icon: '⬡', title: 'Agent models', keys: ['sched'], wide: true, words: 'agent model llm assigned default calendar' },
    { id: 'learning', group: 'agents', icon: '✎', title: 'Learning', keys: ['learn'], words: 'rules feedback corrections recipient words scores' },
    { id: 'boundaries', group: 'agents', icon: '◎', title: 'Swarm boundaries', keys: ['team'], words: 'rights territory duty agents team' },
    { id: 'hardware', group: 'advanced', icon: '■', title: 'Hardware & terminals', state: true, words: 'machine gpu cpu terminal vps ubuntu' },
    { id: 'security', group: 'advanced', icon: '⛨', title: 'Security & network', state: true, words: 'bind origin csrf token csp host guard secret hook' },
  ];
  const SHORTCUTS = [
    ['1 … 9', 'Jump to the first nine views (outside text fields)'],
    ['Alt + hover', 'Aim at a component; Alt+wheel walks its parents'],
    ['Alt + click', 'Focus that component (card with path, children, actions)'],
    ['Esc', 'Unfocus / close / clear search'],
    ['⌘/Ctrl + Enter', 'Submit in dialogs and composers'],
    ['Enter (in search)', 'Jump to the first matching setting'],
  ];
  const BODY = { calendar: secCalendar, plans: secPlans, you: secGeneral, appearance: secAppearance, shortcuts: secShortcuts, ai: secAI, models: secModels, learning: secLearn, hardware: secHardware, boundaries: secBoundaries, security: secSecurity };

  // ── (1) Plans & usage ──
  async function secPlans() {
    const u = await load('usage', '/api/usage');
    const ai = u.ai || {}, cp = u.compute || {}, st = u.storage || {}, subs = u.subscriptions || [];
    const tday = ai.tokens_today || 0, tmon = ai.tokens_month || 0;
    const dev = Array.isArray(cp.dev_servers) ? cp.dev_servers.length : cp.dev_servers;
    const out = [
      hint(`As of ${when(u.now)}. Consumption is what Zorganic itself recorded on this machine, not your providers’ billing pages.`, ai.estimated ? [' Tokens are ', est(), '.'] : null),
      h('div', { class: 'set-kpis' },
        kpi('AI calls', Z.num(ai.calls), ai.failed ? `${Z.num(ai.failed)} failed` : 'none failed'),
        kpi('Tokens today', Z.num(tday), null, meter(tday, ai.budget_daily, 'tokens today vs daily budget'), h('div', { class: 'set-kpi-n ' + fracCls(tday, ai.budget_daily), text: fracTxt(tday, ai.budget_daily) })),
        kpi('Tokens this month', Z.num(tmon), null, meter(tmon, ai.budget_monthly, 'tokens this month vs monthly budget'), h('div', { class: 'set-kpi-n ' + fracCls(tmon, ai.budget_monthly), text: fracTxt(tmon, ai.budget_monthly) })),
        kpi('Pipeline compute', Z.secs((cp.seconds || 0) * 1000), `${Z.num(cp.runs)} runs${dev ? ` · ${dev} dev server${dev > 1 ? 's' : ''}` : ''}`),
        kpi('Data on disk', Z.bytes(st.data_bytes), `${Z.num(st.data_files)} files`)),
      sub('Claude subscription', h('span', { class: 'muted small', text: 'live from Anthropic · same meter as the top bar' })),
      Z.planCard ? Z.planCard({ flat: true }) : null,
      sub('Subscriptions', h('span', { class: 'muted small', text: 'one row per service entity (Graph)' })),
      subsTable(subs),
      sub('AI usage', ai.estimated ? est() : null),
    ];
    if (!ai.calls) out.push(Z.empty('No AI calls yet — Studio › Ask with their models makes the first one.'));
    else {
      out.push(card('Tokens per day · last 30 days', dayChart(ai.by_day, ai.budget_daily)),
        h('div', { class: 'set-grid2' },
          card('By model', shareTable(ai.by_model, { head: 'model', name: (r) => h('span', { class: 'mono', text: r.model || '—' }), label: (r) => r.model || '', val: (r) => r.tokens, cols: [['calls', (r) => Z.num(r.calls)], ['tokens', (r) => Z.num(r.tokens)]] })),
          card('By agent', shareTable(ai.by_agent, { head: 'agent', name: (r) => actor(r.agent), label: (r) => Z.nameOf(r.agent || 'zorganic') + ' ' + (r.agent || ''), val: (r) => r.tokens, cols: [['calls', (r) => Z.num(r.calls)], ['tokens', (r) => Z.num(r.tokens)]] }))));
    }
    out.push(sub('Compute'),
      h('div', { class: 'set-grid2' },
        card('By project', shareTable(cp.by_project, { head: 'project', empty: 'No pipeline runs yet — Control › Run starts one.', name: (r) => h('span', { title: r.project, text: Z.place(r.project) || '—' }), label: (r) => r.project || '', val: (r) => r.seconds, cols: [['runs', (r) => Z.num(r.count)], ['time', (r) => Z.secs((r.seconds || 0) * 1000)]] })),
        card('By agent', shareTable(cp.by_agent, { head: 'agent', empty: 'No agent has run a step yet.', name: (r) => actor(r.agent), label: (r) => Z.nameOf(r.agent || 'zorganic') + ' ' + (r.agent || ''), val: (r) => r.seconds, cols: [['steps', (r) => Z.num(r.count)], ['time', (r) => Z.secs((r.seconds || 0) * 1000)]] }))),
      sub('Storage'),
      kv([['Data directory', h('span', { class: 'mono', title: st.data_dir, text: Z.place(st.data_dir) })],
        ['Event & run data', `${Z.bytes(st.data_bytes)} · ${Z.num(st.data_files)} files`],
        ['Prompt bundles', `${Z.bytes(st.prompts_bytes)} · ${Z.num(st.prompts_files)} files`],
        ['Mesh', Z.bytes(st.mesh_bytes)],
        ['Index', `${Z.num(st.index_items)} items`]]),
      sub('Recent AI calls'), recentCalls(ai.recent || []));
    return out;
  }

  function renews(d) {
    if (!isNum(d)) return '—';
    const now = new Date(), y = now.getFullYear(), m = now.getMonth();
    const at = (yy, mm) => new Date(yy, mm, Math.min(d, new Date(yy, mm + 1, 0).getDate()));
    let next = at(y, m); if (next < new Date(y, m, now.getDate())) next = at(y, m + 1);
    const days = Math.round((next - new Date(y, m, now.getDate())) / 86400000);
    return `day ${d} · ${days === 0 ? 'today' : `in ${days} d`}`;
  }

  function subsTable(subs) {
    if (!subs.length) return Z.empty('No services declared yet — add a service entity in Graph › + New entity (Claude Max, OpenRouter, …) and it appears here.');
    const me = Z.state.user || {}, role = (me.props && me.props.role) || 'member';
    const totals = {}; let unset = 0;
    for (const s of subs) { if (isNum(s.monthly_cost)) { const c = s.currency || '?'; totals[c] = (totals[c] || 0) + s.monthly_cost; } else unset++; }
    const tot = Object.entries(totals).map(([c, v]) => `${v.toFixed(2)} ${c}`).join(' + ') || '—';
    return [
      role !== 'owner' ? hint(h('span', { class: 'warn-text', text: `Editing plans is owner-only; you are ${me.name} (${role}). Switch user in “You & design variant”.` })) : null,
      h('div', { class: 'set-tablewrap' }, h('table', { class: 'grid set-table set-subs', 'data-c': 'Settings/Subscriptions' },
        h('thead', {}, h('tr', {}, ...['service', 'status', 'plan', 'monthly cost', 'token limit / month', 'renews', 'tokens this month', ''].map((t) => h('th', { text: t })))),
        h('tbody', {}, ...subs.flatMap(subRows)),
        h('tfoot', {}, h('tr', {}, h('td', { colspan: 3 }, wl('MONTHLY TOTAL')), h('td', { class: 'mono set-total', colspan: 5 }, tot, unset ? h('span', { class: 'muted', text: ` · ${unset} service${unset > 1 ? 's' : ''} without a cost` }) : null))))),
    ];
  }

  function subRows(s) {
    const declared = !s.status || /declared|not.?connected|unknown/i.test(s.status);
    const editRow = h('tr', { class: 'set-editrow', hidden: true }, h('td', { colspan: 8 }));
    const edit = h('button', { class: 'btn set-edit', type: 'button', 'aria-expanded': 'false', text: 'Edit' });
    edit.addEventListener('click', () => {
      const open = editRow.hidden;
      editRow.hidden = !open; edit.setAttribute('aria-expanded', String(open)); edit.textContent = open ? 'Close' : 'Edit';
      if (open) { editRow.firstChild.replaceChildren(subForm(s, () => edit.click())); const f = editRow.querySelector('input'); if (f) f.focus(); Z.track('reach', 'settings/plans/edit'); }
    });
    const row = h('tr', { class: 'set-field' + (declared ? ' set-declared' : ''), 'data-label': `${s.name || ''} ${s.id} ${s.plan || ''} subscription plan`.toLowerCase() },
      h('td', {}, h('span', { class: 'set-svc' }, Z.glyph('service', Z.monogram(s.name || s.id), Z.hueOf(s.id), 20), h('span', { class: 'set-svcname', text: s.name || s.id }), s.prov ? h('span', { class: 'prov prov-' + s.prov, text: s.prov }) : null), s.note ? h('div', { class: 'set-note', text: s.note }) : null),
      h('td', {}, h('span', { class: 'set-status' + (declared ? ' dashed' : ''), text: s.status || 'not connected' })),
      h('td', { class: s.plan ? '' : 'muted', text: s.plan || '—' }),
      h('td', { class: 'mono', text: isNum(s.monthly_cost) ? `${s.monthly_cost.toFixed(2)} ${s.currency || ''}` : '—' }),
      h('td', { class: 'mono', text: isNum(s.token_limit_month) ? Z.num(s.token_limit_month) : '—' }),
      h('td', { text: renews(s.renews_day) }),
      h('td', {}, h('span', { class: 'mono', text: isNum(s.tokens_this_month) ? Z.num(s.tokens_this_month) : '—' }), isNum(s.token_limit_month) ? meter(s.tokens_this_month || 0, s.token_limit_month, (s.name || s.id) + ' tokens vs limit') : null),
      h('td', {}, edit));
    return [row, editRow];
  }

  function subForm(s, close) {
    const plan = inp('text', s.plan, { placeholder: 'e.g. Max 20×', maxlength: 80 });
    const cost = inp('number', s.monthly_cost, { min: 0, step: '0.01', placeholder: '0.00', inputmode: 'decimal' });
    const cur = inp('text', s.currency || '', { maxlength: 3, size: 4, placeholder: 'USD', list: 'set-currencies', autocapitalize: 'characters', 'aria-label': 'currency', class: 'set-in set-cur' });
    const lim = inp('number', s.token_limit_month, { min: 0, step: 1, placeholder: 'no limit' });
    const day = inp('number', s.renews_day, { min: 1, max: 31, step: 1, placeholder: '1–31' });
    const stOpts = ['active', 'trial', 'paused', 'declared', 'not connected', 'cancelled'];
    if (s.status && !stOpts.includes(s.status)) stOpts.unshift(s.status);
    const status = sel([['', '— unchanged —'], ...stOpts.map((x) => [x, x])], s.status || '');
    const all = [plan, cost, cur, lim, day];
    const num = (el, name, o = {}) => {
      const raw = el.value.trim();
      if (el.validity && el.validity.badInput) throw mark(el, `${name}: not a number`);
      if (raw === '') return null;
      const n = Number(raw.replace(',', '.'));
      if (!isFinite(n)) throw mark(el, `${name}: “${raw}” is not a number`);
      if (o.int && !Number.isInteger(n)) throw mark(el, `${name} must be a whole number`);
      if (o.min != null && n < o.min) throw mark(el, `${name} must be ≥ ${o.min}`);
      if (o.max != null && n > o.max) throw mark(el, `${name} must be ≤ ${o.max}`);
      return n;
    };
    const mark = (el, m) => { el.setAttribute('aria-invalid', 'true'); el.focus(); return new Error(m); };
    const save = saveBtn('Save ' + (s.name || s.id), async () => {
      for (const el of all) el.removeAttribute('aria-invalid');
      const c = cur.value.trim().toUpperCase();
      const body = { id: s.id, plan: plan.value.trim() || null, monthly_cost: num(cost, 'Monthly cost', { min: 0 }), token_limit_month: num(lim, 'Token limit', { int: true, min: 0 }), renews_day: num(day, 'Renewal day', { int: true, min: 1, max: 31 }) };
      if (c && !/^[A-Z]{3}$/.test(c)) throw mark(cur, 'Currency must be a 3-letter code (USD, EUR…)');
      body.currency = c || (body.monthly_cost != null ? 'USD' : null);
      if (status.value) body.status = status.value;
      await Z.api('/api/subscription', body);
      setTimeout(() => reload('plans'), 900);
      return 'saved for ' + (s.name || s.id);
    });
    const clear = confirmBtn('Clear plan details', async () => {
      await Z.api('/api/subscription', { id: s.id, plan: null, monthly_cost: null, currency: null, token_limit_month: null, renews_day: null });
      setTimeout(() => reload('plans'), 700);
    });
    const form = h('form', { class: 'set-form', 'data-c': 'Settings/SubscriptionForm', onsubmit: (e) => { e.preventDefault(); save.firstChild.click(); } },
      h('div', { class: 'set-formgrid' },
        field('Plan', plan, [], { search: false }), field('Monthly cost', cost, [cur], { search: false }), field('Token limit / month', lim, [], { search: false }),
        field('Renews on day', day, [], { search: false }), field('Status', status, [], { search: false })),
      h('div', { class: 'row gap wrap set-actions' }, save, h('button', { class: 'btn', type: 'button', text: 'Cancel', onclick: close }), h('span', { class: 'grow' }), clear),
      hint('Empty fields are cleared. Owner only — the server answers 403 with the reason otherwise.'));
    form.append(h('button', { type: 'submit', hidden: true }));
    return form;
  }

  function dayChart(byDay, budget) {
    const map = new Map((byDay || []).map((d) => [String(d.day).slice(0, 10), d]));
    const pad = (n) => String(n).padStart(2, '0'), now = new Date(), days = [];
    for (let i = 29; i >= 0; i--) {
      const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i), key = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
      const v = map.get(key) || {}; days.push({ key, d, tokens: v.tokens || 0, calls: v.calls || 0 });
    }
    let max = Math.max(0, ...days.map((x) => x.tokens));
    if (!max) return Z.empty('No tokens recorded in the last 30 days.');
    const showBudget = isNum(budget) && budget > 0 && budget <= max * 1.6;
    if (showBudget) max = Math.max(max, budget);
    const W = 640, H = 150, L = 44, R = 8, T = 10, B = 22, iw = W - L - R, ih = H - T - B, bw = iw / days.length;
    const y = (v) => T + ih - (v / max) * ih;
    const svg = h('svg:svg', { class: 'set-chart', viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': 'Tokens per day over the last 30 days' });
    for (const g of [0, 0.5, 1]) svg.append(h('svg:line', { class: 'set-gl', x1: L, x2: W - R, y1: y(max * g), y2: y(max * g) }), h('svg:text', { class: 'set-axis', x: L - 6, y: y(max * g) + 3, 'text-anchor': 'end', text: compact(max * g) }));
    days.forEach((x, i) => {
      const bh = x.tokens ? Math.max(1.5, (x.tokens / max) * ih) : 0, bx = L + i * bw;
      const g = h('svg:g', { class: 'set-day' + (i === days.length - 1 ? ' today' : '') + (showBudget && x.tokens > budget ? ' over' : ''), 'aria-label': `${x.key}: ${Z.num(x.tokens)} tokens, ${x.calls} calls` },
        h('svg:rect', { class: 'set-hitcol', x: bx, y: T, width: bw, height: ih }),
        h('svg:rect', { class: 'set-bar', x: bx + 1.5, y: T + ih - bh, width: Math.max(1, bw - 3), height: bh, rx: 1.5 }));
      Z.tip(g, `${x.d.toLocaleDateString('en-GB', { weekday: 'short', day: '2-digit', month: 'short' })} · ${Z.num(x.tokens)} tokens · ${Z.num(x.calls)} calls${showBudget ? ` · ${Z.pct(x.tokens / budget)} of daily budget` : ''}`);
      svg.append(g);
      if (i % 7 === 0 || i === days.length - 1) svg.append(h('svg:text', { class: 'set-axis', x: bx + bw / 2, y: H - 6, 'text-anchor': 'middle', text: i === days.length - 1 ? 'today' : x.d.toLocaleDateString('en-GB', { day: '2-digit', month: 'short' }) }));
    });
    if (showBudget) svg.append(h('svg:line', { class: 'set-budget', x1: L, x2: W - R, y1: y(budget), y2: y(budget) }), h('svg:text', { class: 'set-axis set-budgettxt', x: W - R, y: y(budget) - 4, 'text-anchor': 'end', text: 'daily budget' }));
    const sum = days.reduce((a, x) => a + x.tokens, 0), peak = days.reduce((a, x) => (x.tokens > a.tokens ? x : a), days[0]);
    return [svg, hint(`${Z.num(sum)} tokens in 30 days · peak ${Z.num(peak.tokens)} on ${peak.key} · hover a bar for its values.`)];
  }

  function recentCalls(rec) {
    if (!rec.length) return Z.empty('No AI calls yet — Studio › Ask with their models makes the first one.');
    const rows = rec.slice().sort((a, b) => ms(b.t) - ms(a.t)).slice(0, 50);
    const tk = (n, e) => (e ? '~' : '') + Z.num(n);
    return h('div', { class: 'set-tablewrap' }, h('table', { class: 'grid set-table', 'data-c': 'Settings/RecentCalls' },
      h('thead', {}, h('tr', {}, ...['when', 'agent', 'model', 'tokens in', 'tokens out', 'time', 'result', ''].map((t, i) => h('th', { class: i >= 3 && i <= 5 ? 'num' : '', text: t })))),
      h('tbody', {}, ...rows.map((r) => h('tr', { class: 'set-field', 'data-label': `${Z.nameOf(r.agent || 'zorganic')} ${r.model || ''} ${r.provider || ''} call`.toLowerCase() },
        h('td', { class: 'mono', title: ago(r.t), text: when(r.t) }),
        h('td', {}, actor(r.agent)),
        h('td', { class: 'mono', title: r.provider || '', text: (r.provider ? r.provider + ' · ' : '') + (r.model || '—') }),
        h('td', { class: 'num mono', title: r.estimated ? 'estimated (~4 chars/token)' : 'reported by the provider', text: tk(r.tokens_in, r.estimated) }),
        h('td', { class: 'num mono', title: r.estimated ? 'estimated (~4 chars/token)' : 'reported by the provider', text: tk(r.tokens_out, r.estimated) }),
        h('td', { class: 'num mono', text: isNum(r.ms) ? Z.secs(r.ms) : '—' }),
        h('td', {}, Z.statusChip(r.ok ? 'ok' : 'error')),
        h('td', {}, r.bundle ? h('button', { class: 'btn set-link', type: 'button', title: r.bundle, text: 'open bundle →', onclick: () => { Z.studioBundle = r.bundle; Z.track('reach', 'settings/plans/open-bundle'); Z.go('studio'); } }) : h('span', { class: 'muted', text: '—' })))))),
      rec.length > 50 ? hint(`Showing the newest 50 of ${Z.num(rec.length)}.`) : null);
  }

  // ── Calendar accent + ICS feed for Google Calendar ──
  function secCalendar() {
    const c = (Z.state && Z.state.calendar) || {};
    applyCalAccent(c.accent);
    const colour = h('input', { type: 'color', class: 'set-in set-calcolour', value: c.accent || c.accent_default || '#06b6d4', 'aria-label': 'calendar accent colour' });
    const cmsg = h('span', { class: 'set-msg', role: 'status', 'aria-live': 'polite' });
    colour.addEventListener('input', () => applyCalAccent(colour.value));
    colour.addEventListener('change', async () => {
      applyCalAccent(colour.value); cmsg.textContent = 'saving…'; cmsg.className = 'set-msg';
      try { await Z.api('/api/calendar/accent', { accent: colour.value }); await Z.refreshState(); cmsg.textContent = '✓ saved'; cmsg.className = 'set-msg ok-text'; }
      catch (e) { cmsg.textContent = '✕ ' + reason(e); cmsg.className = 'set-msg fail-text'; }
    });
    const reset = h('button', { class: 'btn', type: 'button', text: 'Default', onclick: () => { colour.value = (c.accent_default || '#06B6D4').toLowerCase(); colour.dispatchEvent(new Event('change')); } });
    const box = h('div', { class: 'set-calfeed' });
    const paintFeed = (path) => {
      if (!path) { box.replaceChildren(h('span', { class: 'muted small', text: 'No feed URL yet.' }), regen('Create feed URL')); return; }
      const url = location.origin + path;
      const out = h('input', { type: 'text', class: 'set-in mono set-calurl', readonly: true, value: url, size: 48, 'aria-label': 'calendar feed URL', onfocus: (e) => e.target.select() });
      const copy = h('button', { class: 'btn', type: 'button', text: 'Copy', onclick: async () => { try { await navigator.clipboard.writeText(url); copy.textContent = '✓ copied'; } catch (_) { out.select(); copy.textContent = 'press ⌘/Ctrl+C'; } setTimeout(() => { copy.textContent = 'Copy'; }, 1600); } });
      const dl = h('a', { class: 'btn', href: path + '?download=1', download: 'zorganic.ics', text: 'Download .ics' });
      box.replaceChildren(out, copy, dl, regen('Regenerate'));
    };
    function regen(text) {
      const b = h('button', { class: 'btn' + (text === 'Regenerate' ? ' set-danger' : ' primary'), type: 'button', text, title: text === 'Regenerate' ? 'New secret — the old URL stops working everywhere' : 'Generate a secret feed URL' });
      b.addEventListener('click', async () => {
        if (text === 'Regenerate' && !confirm('Generate a new URL? Calendars subscribed to the old one stop updating.')) return;
        b.disabled = true;
        try { const r = await Z.api('/api/calendar/feed', {}); await Z.refreshState(); paintFeed(r.feed_path); }
        catch (e) { b.disabled = false; b.textContent = '✕ ' + reason(e); }
      });
      return b;
    }
    paintFeed(c.feed_path);
    return [
      h('div', { class: 'set-formgrid' }, field('Calendar accent', colour, [reset, cmsg], { keys: 'colour color calendar' })),
      sub('Google Calendar', h('span', { class: 'muted small', text: 'read-only ICS feed of plans + running AI work' })),
      field('Feed URL', box, [], { keys: 'google ics feed subscribe' }),
      hint('Zorganic only listens on 127.0.0.1, so Google’s servers cannot reach this URL as-is. Either (a) Download .ics and import it in Google Calendar › Settings › Import & export (a one-time snapshot), or (b) expose just this port through a tunnel you control — ssh -R, cloudflared or Tailscale Funnel — and add the tunnel URL with the same /cal/… path in Google Calendar › Other calendars › From URL. Google refreshes subscribed feeds every few hours. Anyone with the URL can read the feed; Regenerate revokes it. Details: docs/CALENDAR.md.'),
    ];
  }

  // ── (2) You & design variant ──
  async function secYou() {
    const s = Z.state, me = s.user || { id: 'user:?', name: '?' }, p = me.props || {};
    const users = sel(s.users.map((u) => [u.id, `${u.name} (${(u.props && u.props.role) || 'member'})`]), me.id);
    const umsg = h('span', { class: 'set-msg', role: 'status' });
    users.addEventListener('change', async () => {
      users.disabled = true; umsg.textContent = 'switching…';
      try { await Z.api('/api/user', { id: users.value }); await Z.refreshState(); S.data = {}; Z.go('settings'); }
      catch (e) { users.disabled = false; users.value = me.id; umsg.textContent = '✕ ' + reason(e); umsg.className = 'set-msg fail-text'; }
    });
    const theme = sel(['carbon', 'graphite', 'daylight', 'contrast'].map((t) => [t, t]), p.theme || 'carbon');
    const density = sel(['comfortable', 'compact'].map((t) => [t, t]), p.density || 'comfortable');
    const hue = h('input', { type: 'range', class: 'set-range', min: 0, max: 359, value: p.accent_hue || Z.hueOf(me.id), 'aria-label': 'accent hue' });
    const hueVal = h('span', { class: 'mono set-hueval' });
    const glyphBox = h('span', { class: 'set-pvglyph' });
    const dirty = h('span', { class: 'set-dirty', hidden: true }, h('span', { class: 'warn-text', text: '▲ previewing — not saved' }), ' ',
      h('button', { class: 'btn', type: 'button', text: 'Revert', onclick: () => { theme.value = p.theme || 'carbon'; density.value = p.density || 'comfortable'; hue.value = p.accent_hue || Z.hueOf(me.id); Z.applyVariant(Z.state.user); paint(false); } }));
    const paint = (isDirty) => { hueVal.textContent = hue.value + '°'; glyphBox.replaceChildren(Z.glyph('user', Z.monogram(me.name), Number(hue.value), 34)); dirty.hidden = !isDirty; };
    const preview = () => { Z.applyVariant(Object.assign({}, me, { props: Object.assign({}, p, { theme: theme.value, density: density.value, accent_hue: Number(hue.value) }) })); paint(true); };
    for (const el of [theme, density, hue]) el.addEventListener('input', preview);
    paint(false);
    const sample = h('div', { class: 'set-preview', 'aria-label': 'live preview' },
      h('div', { class: 'set-pvhead' }, glyphBox, h('div', {}, h('div', { class: 'set-pvname', text: me.name }), h('div', { class: 'muted small mono', text: me.id }))),
      h('div', { class: 'set-pvdepth' }, h('div', { class: 'well set-pvbox', text: 'well · parent' }), h('div', { class: 'plane set-pvbox', text: 'plane · sibling' }), h('div', { class: 'card set-pvbox', text: 'card · child' })),
      h('div', { class: 'row gap wrap' }, Z.statusChip('running'), Z.statusChip('ok'), Z.statusChip('warn'), Z.statusChip('error'), h('span', { class: 'btn primary set-pvbtn', 'aria-hidden': 'true', text: 'Primary' }), h('span', { class: 'btn set-pvbtn', 'aria-hidden': 'true', text: 'Button' })));
    const save = saveBtn('Save for ' + me.name, async () => {
      await Z.api('/api/graph/entity', { kind: 'user', id: me.id, name: me.name, props: Object.assign({}, p, { theme: theme.value, density: density.value, accent_hue: Number(hue.value) }), why: 'design variant' });
      await Z.refreshState(); dirty.hidden = true; return 'stored on the user entity';
    });
    return {
      general: [h('div', { class: 'set-formgrid' }, field('Active user', users, [umsg], { keys: 'switch person' })),
        hint('Actions are attributed to and rights-checked against this user. Add users in Graph › + New entity.')],
      appearance: [h('div', { class: 'set-split' },
        h('div', {}, h('div', { class: 'set-formgrid' }, field('Theme', theme), field('Density', density), field('Accent hue', hue, [hueVal], { keys: 'colour color' })),
          h('div', { class: 'row gap wrap set-actions' }, save, dirty)),
        sample),
      hint('Changes preview live across the whole app; leaving Settings without saving reverts them. The functional colours (cyan = live, amber = warning, emerald = success, red = failed) never change, so screenshots mean the same for everyone.')],
    };
  }
  // General and Appearance share one form state (preview/revert), split for the groups.
  async function secGeneral() { return (await secYou()).general; }
  async function secAppearance() { return (await secYou()).appearance; }
  function secShortcuts() {
    return h('div', { class: 'set-keys' }, ...SHORTCUTS.map(([k, v]) => h('div', { class: 'set-field set-keyrow', 'data-label': (k + ' ' + v).toLowerCase() }, h('kbd', { class: 'set-kbd', text: k }), h('span', { text: v }))));
  }

  // ── (3) AI provider & key ──
  async function secAI() {
    const s = Z.state, ai = s.ai || {};
    const prov = sel([['off', 'Offline'], ['anthropic', 'Anthropic'], ['openai', 'OpenAI-compatible / OpenRouter'], ['rag', 'RAG endpoint']], ai.provider_id || 'off');
    const model = inp('text', ai.model, { size: 30, list: 'set-models', placeholder: 'model id', spellcheck: 'false' });
    const key = h('input', { type: 'password', class: 'set-in', size: 34, autocomplete: 'new-password', spellcheck: 'false', placeholder: ai.key_in_keychain ? 'stored — type to replace' : 'paste key (goes straight to the Keychain)' });
    const keyState = h('span', { class: ai.key_in_keychain ? 'ok-text small' : 'warn-text small', text: ai.key_in_keychain ? '✓ a key is in the macOS Keychain' : '▲ no key stored' });
    load('sched', '/api/schedule').then((sc) => { const dl = Z.$('#set-models'); if (dl && sc.models) dl.replaceChildren(...sc.models.filter((m) => !/^none/.test(m)).map((m) => h('option', { value: m }))); }).catch(() => {});
    const save = saveBtn('Save AI settings', async () => {
      await Z.api('/api/ai/config', { provider: prov.value, model: model.value.trim(), key: key.value });
      key.value = ''; await Z.refreshState(); setTimeout(() => reload('ai'), 900);
      return 'provider ' + prov.value + (model.value ? ' · ' + model.value : '');
    });
    return [
      h('div', { class: 'set-formgrid' }, field('Provider', prov), field('Default model', model, [], { keys: 'llm' }), field('API key', key, [keyState], { keys: 'secret keychain token' })),
      h('div', { class: 'row gap wrap set-actions' }, save),
      hint('The key is written to the macOS Keychain and never shown again — this screen only checks that one exists. Leave the key field empty to keep the stored key. Per-agent models override the default (Agent models below).'),
      sub('Current'),
      kv([['Provider', ai.provider || ai.provider_id || '—'], ['Model', h('span', { class: 'mono', text: ai.model || '—' })], ['Endpoint', h('span', { class: 'mono', text: ai.endpoint || '—' })],
        ['Token budget', `${Z.num(s.root.token_budget_daily)} / day · ${Z.num(s.root.token_budget_monthly)} / month`]]),
    ];
  }

  // ── (4) Agent models ──
  async function secModels() {
    const sc = await load('sched', '/api/schedule');
    const agents = sc.agents || [], models = (sc.models || []).filter((m) => !/^none/.test(m));
    if (!agents.length) return Z.empty('No agents known yet — the swarm registers them when the core starts.');
    const ids = new Set(agents.map((a) => a.id)), kids = new Map();
    for (const a of agents) { const k = a.parent && ids.has(a.parent) ? a.parent : ''; if (!kids.has(k)) kids.set(k, []); kids.get(k).push(a); }
    const ordered = []; const walk = (k, d) => { for (const a of kids.get(k) || []) { ordered.push([a, d]); walk(a.id, d + 1); } }; walk('', 0);
    const tb = h('tbody');
    for (const [a, depth] of ordered) {
      const none = /^none/.test(a.model || '');
      const cur = h('span', { class: 'mono', text: a.model || '—' });
      const src = h('span', { class: 'set-src' });
      const paintSrc = (m, source) => { cur.textContent = m || '—'; src.textContent = source || 'default'; src.className = 'set-src ' + (source === 'assigned' ? 'assigned' : 'default'); };
      paintSrc(a.model, a.model_source);
      let ctl;
      if (none) ctl = h('span', { class: 'muted small', text: 'runs commands only — no LLM' });
      else {
        const opts = models.includes(a.model) || !a.model ? models : [a.model, ...models];
        const pick = sel(opts.map((m) => [m, m]), a.model, { 'aria-label': 'model for ' + a.name });
        const apply = async (m) => { const r = await Z.api('/api/agent/model', { agent: a.id, model: m }); paintSrc(r.model, r.model_source); if (r.model) pick.value = r.model; delete S.data.sched; return r.model_source === 'assigned' ? 'assigned' : 'back to default'; };
        ctl = h('span', { class: 'row gap wrap' }, pick, saveBtn('Save', () => apply(pick.value), ''), confirmBtn('Reset to default', () => apply('')));
      }
      tb.append(h('tr', { class: 'set-field' + (depth ? ' set-crew' : ''), 'data-label': `${a.name} ${a.short || ''} ${a.id} ${a.discipline || ''} ${a.model || ''} model`.toLowerCase() },
        h('td', {}, h('span', { class: 'set-indent set-d' + Math.min(depth, 3) }, depth ? h('span', { class: 'muted', text: '↳ ' }) : null, actor(a.id)), a.discipline ? h('div', { class: 'set-note', text: a.discipline }) : null),
        h('td', {}, h('span', { class: 'set-kind', text: a.kind === 'crew' ? 'sub-agent' : a.kind || 'agent' })),
        h('td', {}, cur, ' ', src),
        h('td', {}, ctl)));
    }
    return [
      h('div', { class: 'row gap wrap' }, hint('Each agent answers with its own model. “default” follows the AI provider’s default model; “assigned” is a per-agent override.'), h('span', { class: 'grow' }),
        h('button', { class: 'btn set-link', type: 'button', text: 'Open Calendar →', onclick: () => Z.go('calendar') })),
      h('div', { class: 'set-tablewrap' }, h('table', { class: 'grid set-table', 'data-c': 'Settings/AgentModels' },
        h('thead', {}, h('tr', {}, ...['agent', 'kind', 'model now', 'change'].map((t) => h('th', { text: t })))), tb)),
    ];
  }

  // ── (5) Learning ──
  async function secLearn() {
    const L = await load('learn', '/api/learn');
    const sc = await load('sched', '/api/schedule').catch(() => null);
    const agentIds = sc && sc.agents ? sc.agents.map((a) => a.id) : [...Z.personas.keys()];
    const list = (rows, render, empty) => rows && rows.length ? h('ul', { class: 'set-list' }, ...rows.map(render)) : Z.empty(empty);
    const bars = (rows, empty, name = actor, what = 'recipient') => {
      if (!rows || !rows.length) return Z.empty(empty);
      const max = Math.max(1, ...rows.map((r) => r[1]));
      return h('ul', { class: 'set-list' }, ...rows.slice(0, 10).map(([id, n]) => { const i = h('i'); i.style.width = (n / max * 100) + '%'; return h('li', { class: 'set-field set-barrow', 'data-label': (Z.nameOf(id) + ' ' + id + ' ' + what).toLowerCase() }, name(id), h('div', { class: 'set-share' }, i), h('span', { class: 'mono small', text: Z.num(n) })); }));
    };
    const agentSel = sel([['', 'everyone'], ...agentIds.map((id) => [id, Z.nameOf(id)])], '');
    const note = h('textarea', { class: 'set-in set-note-in', rows: 2, maxlength: 500, placeholder: 'e.g. Always answer in French. Never touch the deploy scripts.' });
    const add = saveBtn('Add rule', async () => {
      const n = note.value.trim();
      if (!n) { note.setAttribute('aria-invalid', 'true'); note.focus(); throw new Error('Write the rule first'); }
      note.removeAttribute('aria-invalid');
      const body = { verdict: 'rule', note: n }; if (agentSel.value) body.agent = agentSel.value;
      const prof = await Z.api('/api/learn', body);
      S.data.learn = Promise.resolve(prof); note.value = '';
      setTimeout(() => fill(SECTIONS.find((d) => d.id === 'learning')), 900);
      return 'rule stored for ' + (agentSel.value ? Z.nameOf(agentSel.value) : 'everyone');
    });
    return [
      hint('Zorganic learns from what you send and the feedback you give (👍 / 👎 / correction / rule on any event). The learned default recipient pre-selects who gets your next Studio prompt; standing rules are appended to every prompt sent to that agent (or everyone).'),
      kv([['Learned for', actor(L.user)], ['Prompts sent', Z.num(L.sent)], ['Feedback given', Z.num(L.feedback_count)],
        ['Default recipient', L.default_recipient ? actor(L.default_recipient) : h('span', { class: 'muted', text: 'not learned yet — send a few prompts from Studio' })]]),
      h('div', { class: 'set-grid2' },
        card('Top recipients', bars(L.recipients, 'No prompts sent yet.')),
        card('Agent scores (👍 − 👎)', list(L.agent_scores, ([id, n]) => h('li', { class: 'set-field set-barrow', 'data-label': (Z.nameOf(id) + ' score').toLowerCase() }, actor(id), h('span', { class: 'grow' }), h('span', { class: 'mono ' + (n > 0 ? 'ok-text' : n < 0 ? 'warn-text' : 'muted'), text: (n > 0 ? '+' : '') + n })), 'No 👍/👎 yet — use the feedback buttons on any event card.')),
        card('Frequent words', L.words && L.words.length ? h('div', { class: 'set-chips' }, ...L.words.slice(0, 30).map(([w, n]) => h('span', { class: 'set-word set-field', 'data-label': String(w).toLowerCase() + ' word', title: `${n}×`, text: `${w} · ${n}` }))) : Z.empty('No words yet.')),
        card('Views by use', bars(L.views, 'No view visits recorded yet.', (v) => h('span', { class: 'mono set-viewname', text: v }), 'view'))),
      sub('Standing rules'),
      list(L.rules, (r) => h('li', { class: 'set-field set-rule', 'data-label': `${r.note} ${Z.nameOf(r.agent || '*')} rule`.toLowerCase() },
        r.agent ? actor(r.agent) : h('span', { class: 'set-kind', text: 'everyone' }), h('span', { class: 'set-rulenote', text: r.note }), h('span', { class: 'muted small', title: when(r.t), text: ago(r.t) })), 'No standing rules yet — add one below.'),
      h('form', { class: 'set-form', 'data-c': 'Settings/AddRule', onsubmit: (e) => { e.preventDefault(); add.firstChild.click(); } },
        h('div', { class: 'set-formgrid' }, field('Rule for', agentSel, [], { keys: 'add rule agent' }), field('Rule text', note, [], { keys: 'add rule note', cls: 'set-wide' })),
        h('div', { class: 'row gap wrap set-actions' }, add)),
      sub('Corrections'),
      list(L.corrections, (c) => h('li', { class: 'set-field set-rule', 'data-label': `${(c && c.note) || ''} correction`.toLowerCase() },
        c && c.agent ? actor(c.agent) : null, h('span', { class: 'set-rulenote', text: (c && (c.note || c.text)) || JSON.stringify(c) }),
        c && c.seq != null ? h('span', { class: 'muted small mono', text: 'event #' + c.seq }) : null, c && c.t ? h('span', { class: 'muted small', text: ago(c.t) }) : null), 'No corrections yet.'),
    ];
  }

  // ── (6) Hardware & terminals ──
  async function secHardware() {
    const hw = Z.state.hardware || [];
    if (!hw.length) return Z.empty('No hardware reported.');
    const off = (v) => /not connected|declared/i.test(String(v));
    const live = hw.filter(([, v]) => !off(v)), decl = hw.filter(([, v]) => off(v));
    return [
      live.length ? [sub('This machine'), kv(live.map(([k, v]) => [k, String(v)]))] : null,
      decl.length ? [sub('Declared, not connected'), kv(decl.map(([k, v]) => [k, String(v), 'set-dashed']))] : null,
      hint('Ubuntu · RTX 3070 and the VPS are declared in Graph and stay “not connected” until a connector reports them.'),
    ];
  }

  // ── (7) Swarm boundaries ──
  async function secBoundaries() {
    const team = await load('team', '/api/team');
    const ag = team.agents || [];
    if (!ag.length) return Z.empty('No agents in the team.');
    return [
      h('div', { class: 'row gap wrap' }, hint('What each agent may do, when, and where. The proof chain of each right lives in Graph › Rights.'), h('span', { class: 'grow' }),
        h('button', { class: 'btn set-link', type: 'button', text: 'Open Graph › Rights →', onclick: () => Z.go('graph') })),
      h('div', { class: 'set-tablewrap' }, h('table', { class: 'grid set-table', 'data-c': 'Settings/Boundaries' },
        h('thead', {}, h('tr', {}, ...['agent', 'rights', 'duty', 'territory'].map((t) => h('th', { text: t })))),
        h('tbody', {}, ...ag.map((a) => h('tr', { class: 'set-field', 'data-label': `${a.name} ${(a.rights || []).join(' ')} ${(a.territory || []).join(' ')} boundary`.toLowerCase() },
          h('td', {}, a.id ? actor(a.id) : h('span', { text: a.name })),
          h('td', {}, (a.rights || []).length ? h('span', { class: 'set-chips' }, ...a.rights.map((r) => h('span', { class: 'set-right', text: r }))) : h('span', { class: 'muted', text: 'no rights' })),
          h('td', { class: a.on_duty ? 'ok-text' : 'muted', text: (a.on_duty ? '● on duty now' : '○ off duty now') + (a.hours ? ' · ' + a.hours : '') }),
          h('td', {}, (a.territory || []).length ? a.territory.map((t) => h('div', { class: 'mono small', title: t, text: Z.place(t) })) : h('span', { class: 'muted', text: 'no territory' }))))))),
    ];
  }

  // ── (8) Security & network ──
  async function secSecurity() {
    const s = Z.state.security || {};
    const onoff = (v) => v ? ['✓ on', 'ok-text'] : ['✕ off', 'warn-text'];
    const row = (k, [v, c]) => [k, v, c];
    return [
      sub('Network'), kv([['Bind', h('span', { class: 'mono', text: s.bind || '—' })], ['Preview origin', h('span', { class: 'mono', text: s.preview_origin || '—' })]]),
      sub('Guards'), kv([row('Host guard (DNS rebinding)', onoff(s.host_guard)), row('Session token (CSRF)', onoff(s.token_guard)), ['Content-Security-Policy', h('code', { class: 'set-csp', text: s.csp || '—' })]]),
      sub('Data & secrets'), kv([['Data directory', h('span', { class: 'mono', title: s.data_dir, text: Z.place(s.data_dir) })],
        ['Secret-shield pre-commit hook', s.secret_shield_hook ? '✓ installed in this repo' : '▲ not installed here — run scripts/install-hooks.sh', s.secret_shield_hook ? 'ok-text' : 'warn-text']]),
      hint('Everything binds to this machine only; every API call carries the session token, and the page runs under the CSP above.'),
    ];
  }

  // ─────────────────────────────── shell ───────────────────────────────
  async function fill(def) {
    const sec = S.secs[def.id]; if (!sec) return;
    const body = sec.querySelector('.set-body');
    body.replaceChildren(h('div', { class: 'set-loading', text: 'Loading…' }));
    try { body.replaceChildren(...[await BODY[def.id]()].flat(3)); }
    catch (e) {
      console.error(e);
      body.replaceChildren(h('div', { class: 'set-error' }, h('b', { text: 'Could not load this section: ' }), reason(e), ' ', h('button', { class: 'btn', type: 'button', text: 'Retry', onclick: () => reload(def.id) })));
    }
    applySearch();
  }
  async function reload(id) {
    const def = SECTIONS.find((d) => d.id === id); if (!def) return;
    for (const k of def.keys || []) delete S.data[k];
    if (def.state) { try { await Z.refreshState(); } catch (e) { /* section shows its own error */ } }
    return fill(def);
  }

  function setActive(id) {
    if (S.active === id || !S.nav) return;
    S.active = id;
    for (const b of Z.$$('.set-navbtn', S.nav)) { if (b.dataset.sec === id) b.setAttribute('aria-current', 'true'); else b.removeAttribute('aria-current'); }
    try { history.replaceState(null, '', '#settings/' + id); localStorage.setItem(LS_KEY, id); } catch (e) { /* storage/history disabled */ }
    Z.track('reach', 'settings/' + id, 'section');
  }
  function open(id, scroll = true) {
    const sec = S.secs[id]; if (!sec) return;
    const g = sec.closest('details'); if (g) g.open = true;
    if (scroll) { S.lock = Date.now() + 900; sec.scrollIntoView({ block: 'start', behavior: Z.reducedMotion() ? 'auto' : 'smooth' }); }
    setActive(id);
  }
  function onScroll() {
    if (S.raf) return;
    S.raf = requestAnimationFrame(() => {
      S.raf = 0; if (!S.main || Date.now() < S.lock) return;
      const vis = SECTIONS.filter((d) => !S.secs[d.id].hidden);
      if (!vis.length) return;
      let cur = vis[0].id;
      if (S.main.scrollTop + S.main.clientHeight >= S.main.scrollHeight - 4) cur = vis[vis.length - 1].id;
      else { const top = S.main.getBoundingClientRect().top + 90; for (const d of vis) if (S.secs[d.id].getBoundingClientRect().top <= top) cur = d.id; }
      setActive(cur);
    });
  }

  function applySearch() {
    if (!S.root) return;
    const q = S.q; let nSec = 0, nField = 0; S.hits = [];
    for (const d of SECTIONS) {
      const sec = S.secs[d.id], badge = sec.querySelector('.set-badge');
      const fields = Z.$$('.set-field', sec);
      for (const f of fields) f.classList.remove('set-hide', 'set-hit');
      sec.hidden = false; badge.textContent = '';
      if (!q) continue;
      const titleHit = (d.title + ' ' + d.words).toLowerCase().includes(q);
      const hits = fields.filter((f) => (f.dataset.label || '').includes(q));
      if (!titleHit && !hits.length) { sec.hidden = true; continue; }
      nSec++;
      for (const f of fields) { if (hits.includes(f)) f.classList.add('set-hit'); else if (!titleHit) f.classList.add('set-hide'); }
      nField += hits.length; badge.textContent = hits.length ? String(hits.length) : '';
      S.hits.push(...(hits.length ? hits : [sec]));
    }
    for (const g of Z.$$('.set-group', S.main)) { const secs = Z.$$('.set-sec', g); g.hidden = !!q && secs.every((x) => x.hidden); if (q && !g.hidden) g.open = true; }
    S.count.textContent = !q ? '' : nSec ? `${nSec} section${nSec > 1 ? 's' : ''} · ${nField} field${nField === 1 ? '' : 's'} · Enter jumps` : 'No match — try “token”, “model”, “key”, “rule”';
    S.count.className = 'set-count' + (q && !nSec ? ' warn-text' : '');
  }
  function jumpFirst() {
    for (const el of S.hits) { const g = el.closest('details'); if (g) g.open = true; }
    const t = S.hits.find((el) => el.getClientRects().length); if (!t) return;
    const sec = t.closest('.set-sec');
    S.lock = Date.now() + 900;
    t.scrollIntoView({ block: t === sec ? 'start' : 'center', behavior: Z.reducedMotion() ? 'auto' : 'smooth' });
    if (sec) setActive(sec.dataset.sec);
    t.classList.add('set-flash'); setTimeout(() => t.classList.remove('set-flash'), 1400);
    const f = t !== sec && t.querySelector('input,select,textarea,button'); if (f) f.focus({ preventScroll: true });
  }

  async function render() {
    S.data = {}; S.active = null; uid = 0;
    await Z.refreshState();
    const search = h('input', { type: 'search', class: 'set-search', placeholder: 'Search settings…', 'aria-label': 'Search sections and fields (Enter jumps to the first match)', spellcheck: 'false' });
    S.count = h('div', { class: 'set-count', 'aria-live': 'polite' });
    S.nav = h('div', { class: 'set-bar', 'data-c': 'Settings/Bar' },
      h('span', { class: 'wl', text: 'settings' }), h('h2', { class: 'set-title', text: 'Settings' }), h('span', { class: 'grow' }), S.count,
      h('div', { class: 'set-searchwrap' }, h('span', { class: 'set-searchico', 'aria-hidden': 'true', text: '⌕' }), search));
    S.secs = {};
    let openSet; try { openSet = JSON.parse(localStorage.getItem(GROUP_KEY) || 'null'); } catch (e) { openSet = null; }
    const isOpen = (g) => openSet ? openSet.includes(g.id) : !!g.open;
    const remember = () => { try { localStorage.setItem(GROUP_KEY, JSON.stringify(Z.$$('.set-group', S.main).filter((d) => d.open).map((d) => d.dataset.g))); } catch (e) { /* storage disabled */ } };
    const secEl = (d) => (S.secs[d.id] = h('section', { class: 'set-sec plane' + (d.wide ? ' set-wide' : ''), id: 'set-' + d.id, 'data-sec': d.id, 'data-c': 'Settings/' + d.id, 'aria-labelledby': 'seth-' + d.id },
      h('header', { class: 'set-sechead' }, h('span', { class: 'set-ico', 'aria-hidden': 'true', text: d.icon }), h('h3', { id: 'seth-' + d.id, text: d.title }), h('span', { class: 'set-badge' }), h('span', { class: 'grow' }),
        h('button', { class: 'btn ghost set-reload', type: 'button', title: 'Reload this section', 'aria-label': 'Reload ' + d.title, text: '↻', onclick: () => reload(d.id) })),
      h('div', { class: 'set-body' })));
    const groupEl = (g) => {
      const el = h('details', { class: 'set-group', 'data-g': g.id },
        h('summary', { class: 'set-gsum' }, h('span', { class: 'wl', text: g.q }), h('span', { class: 'set-gtitle', text: g.title })),
        h('div', { class: 'set-ggrid' }, ...SECTIONS.filter((d) => d.group === g.id).map(secEl)));
      el.open = isOpen(g);
      el.addEventListener('toggle', remember);
      return el;
    };
    S.main = h('div', { class: 'set-main', 'data-c': 'Settings/Main' },
      h('div', { class: 'set-wrap' }, S.nav,
        h('datalist', { id: 'set-currencies' }, ...['USD', 'EUR', 'GBP', 'CHF', 'CAD'].map((c) => h('option', { value: c }))), h('datalist', { id: 'set-models' }),
        ...GROUPS.map(groupEl)));
    S.root = h('div', { class: 'set-root', 'data-c': 'Settings' }, S.main);
    Z.$('#view').append(S.root);
    search.addEventListener('input', () => { S.q = search.value.trim().toLowerCase(); applySearch(); });
    search.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); jumpFirst(); } else if (e.key === 'Escape') { search.value = ''; S.q = ''; applySearch(); } });
    S.main.addEventListener('scroll', onScroll, { passive: true });
    if (S.q) search.value = S.q;
    let want = (location.hash.match(/^#settings\/([\w-]+)/) || [])[1];
    if (!want) { try { want = localStorage.getItem(LS_KEY); } catch (e) { /* storage disabled */ } }
    const start = SECTIONS.some((d) => d.id === want) ? want : 'you';
    setActive(start);
    await Promise.all(SECTIONS.map(fill));
    if (S.root && S.root.isConnected && location.hash.startsWith('#settings/')) open(start);
  }

  Z.register('settings', {
    title: 'Settings',
    render,
    leave() {
      if (Z.state && Z.state.user) Z.applyVariant(Z.state.user); // drop an unsaved variant preview
      try { if (/^#settings\//.test(location.hash)) history.replaceState(null, '', location.pathname + location.search); } catch (e) { /* history disabled */ }
      S.root = null; S.nav = null; S.main = null; S.secs = {};
    },
  });
  // Deep link for other views: Z.openSettings('models').
  Z.openSettings = (id) => { try { history.replaceState(null, '', '#settings/' + id); } catch (e) { /* history disabled */ } if (Z.view === 'settings' && S.root) open(id); else Z.go('settings'); };
})();
