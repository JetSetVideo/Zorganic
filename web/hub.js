// Hub — accounts & usage, machines & models, assets, repos (one view, five tabs)
// Duo — two Hermes agents that talk and write into each other's space, plus templates.
(() => {
  const h = Z.h;
  const HUB = { tab: localStorage.getItem('zorganic.hub.tab') || 'usage' };
  const fmtTok = (n) => { n = Number(n || 0); return n >= 1e9 ? (n / 1e9).toFixed(1) + ' B' : n >= 1e6 ? (n / 1e6).toFixed(1) + ' M' : n >= 1e3 ? (n / 1e3).toFixed(0) + ' k' : String(n); };
  const usd = (n) => (n ? '$' + Number(n).toFixed(2) : '—');
  const ago = (t) => (t ? Z.ago(Number(t)) : 'never');
  const head = (q, t, ...extra) => h('div', { class: 'hub-head' }, h('span', { class: 'wl', text: q }), h('h2', { text: t }), h('span', { class: 'grow' }), ...extra);
  const open = (path) => Z.api('/api/hub/open', { path }).then(() => Z.status('opened ' + path, 'ok')).catch((e) => Z.status(e.message, 'error'));
  const pill = (txt, cls) => h('span', { class: 'hub-pill ' + (cls || ''), text: txt });
  const hueOf = (p) => { let x = 7; for (const c of p || '') x = (x * 31 + c.charCodeAt(0)) % 360; return x; };

  function spark(points, w = 220, hgt = 36, hue = 190) {
    if (!points.length) return h('span', { class: 'muted small hub-nospark', text: 'idle 30 d' });
    const max = Math.max(...points.map((p) => p[1]), 1);
    const d0 = Math.floor(Date.now() / 86400000) - 29;
    const bw = w / 30;
    const svg = h('svg:svg', { viewBox: `0 0 ${w} ${hgt}`, width: w, height: hgt, class: 'hub-spark' });
    for (const [day, v] of points) {
      const i = day - d0; if (i < 0 || i > 29) continue;
      const bh = Math.max(2, (v / max) * (hgt - 2));
      svg.append(h('svg:rect', { x: (i * bw + 1).toFixed(1), y: (hgt - bh).toFixed(1), width: (bw - 2).toFixed(1), height: bh.toFixed(1), rx: 1.5, style: `fill:hsl(${hue} 70% 60%)` }, h('svg:title', { text: `${new Date(day * 86400000).toDateString()}: ${fmtTok(v)} tokens` })));
    }
    return svg;
  }

  const TABS = [['usage', '◔ Usage'], ['accounts', '🔑 Accounts & sites'], ['machines', '🖥 Machines & models'], ['assets', '🗂 Assets'], ['repos', '⎇ GitHub']];

  async function renderUsage(el, force) {
    const a = await Z.api('/api/hub/accounts' + (force ? '?refresh=1' : ''));
    const u = a.usage || {};
    if (u.pending) { el.replaceChildren(Z.empty('Reading Hermes usage… (first scan)')); setTimeout(() => HUB.tab === 'usage' && paint(), 2500); return; }
    const byProv = {};
    for (const r of u.by_model || []) {
      const p = r.provider || '(unbilled)';
      const b = (byProv[p] ||= { provider: p, tokens: 0, cost: 0, calls: 0, sessions: 0, last: 0, models: [] });
      b.tokens += (r.input || 0) + (r.output || 0); b.cost += Math.max(r.cost || 0, r.est_cost || 0); b.calls += r.calls || 0; b.sessions += r.sessions || 0; b.last = Math.max(b.last, r.last_seen || 0); b.models.push(r);
    }
    const daily = {}; for (const d of u.daily || []) (daily[d.provider || '(unbilled)'] ||= []).push([d.day, d.tokens || 0]);
    const provs = Object.values(byProv).sort((x, y) => y.last - x.last);
    const maxTok = Math.max(...provs.map((p) => p.tokens), 1);
    const total = provs.reduce((s, p) => s + p.tokens, 0);
    const hm = u.hermes || {};
    // Share ring: one arc per provider.
    const ring = h('svg:svg', { viewBox: '0 0 120 120', width: 120, height: 120, class: 'hub-ring' });
    let acc = 0;
    for (const p of provs) {
      const f = p.tokens / Math.max(total, 1); if (f <= 0) continue;
      const a0 = acc * 2 * Math.PI - Math.PI / 2, a1 = (acc + f) * 2 * Math.PI - Math.PI / 2; acc += f;
      const big = f > 0.5 ? 1 : 0, R = 50;
      ring.append(h('svg:path', { d: `M ${60 + R * Math.cos(a0)} ${60 + R * Math.sin(a0)} A ${R} ${R} 0 ${big} 1 ${60 + R * Math.cos(a1)} ${60 + R * Math.sin(a1)}`, style: `stroke:hsl(${hueOf(p.provider)} 70% 58%);stroke-width:16;fill:none` }, h('svg:title', { text: `${p.provider}: ${Z.pct(f)}` })));
    }
    const ringBox = h('div', { class: 'hub-ringbox' }, ring, h('div', { class: 'hub-ringlbl' }, h('b', { text: fmtTok(total) }), h('span', { class: 'small muted', text: 'tokens, all time' })));
    el.replaceChildren(
      h('section', { class: 'panel plane hub-wide' },
        head('WHO answers', 'Hermes routing on this machine'),
        h('div', { class: 'hub-route' },
          ringBox,
          h('div', { class: 'card hub-route-main' }, h('div', { class: 'wl', text: 'DEFAULT' }), h('b', { text: (hm.default || {}).model || '?' }), h('div', { class: 'muted small', text: (hm.default || {}).provider || '' })),
          (hm.fallbacks || []).map((f, i) => h('div', { class: 'card' }, h('div', { class: 'wl', text: 'FALLBACK ' + (i + 1) }), h('b', { text: f.model }), h('div', { class: 'muted small', text: f.provider }))))),
      h('section', { class: 'panel plane hub-wide' },
        head('HOW MUCH', 'Usage per provider — totals; bars = last 30 days', h('button', { class: 'chip', text: u.refreshing ? '↻ refreshing…' : '↻ Refresh', onclick: () => paint(true) })),
        h('div', { class: 'hub-provs' }, provs.map((p) => {
          const hue = hueOf(p.provider);
          return h('details', { class: 'card hub-prov' },
            h('summary', {},
              h('span', { class: 'hub-dot', style: `background:hsl(${hue} 70% 60%)` }),
              h('b', { class: 'hub-prov-name', text: p.provider }),
              h('span', { class: 'hub-bar' }, h('span', { style: `width:${(100 * p.tokens / maxTok).toFixed(1)}%;background:hsl(${hue} 70% 55%)` })),
              h('span', { class: 'mono', text: fmtTok(p.tokens) + ' tok' }),
              h('span', { class: 'mono muted', text: Z.num(p.calls) + ' calls' }),
              h('span', { class: 'mono', text: usd(p.cost) }),
              spark(daily[p.provider] || [], 180, 28, hue),
              h('span', { class: 'muted small', text: 'last ' + ago(p.last) })),
            h('table', { class: 'hub-table' }, h('tr', {}, ['model', 'sessions', 'calls', 'input', 'output', 'cache read', 'cost', 'last used'].map((t) => h('th', { text: t }))),
              p.models.map((m) => h('tr', {}, h('td', { text: m.model }), h('td', { text: Z.num(m.sessions) }), h('td', { text: Z.num(m.calls) }), h('td', { text: fmtTok(m.input) }), h('td', { text: fmtTok(m.output) }), h('td', { text: fmtTok(m.cache_read) }), h('td', { text: usd(Math.max(m.cost || 0, m.est_cost || 0)) }), h('td', { text: ago(m.last_seen) })))));
        }))),
      h('section', { class: 'panel plane hub-wide' }, head('WHERE from', 'Hermes sessions by surface'),
        h('div', { class: 'hub-sources' }, (u.sources || []).map((s) => h('div', { class: 'card hub-src' }, h('b', { text: s.source }), h('span', { class: 'mono', text: Z.num(s.sessions) + ' sessions' }), h('span', { class: 'muted small', text: 'last ' + ago(s.last) }))))));
  }

  function entryForm(e, list, done) {
    const f = {};
    const fields = list === 'collections' ? [['name', 'Name'], ['assets', 'Asset folders (one per line)'], ['code', 'Code folders (one per line)']]
      : [['name', 'Name'], ['kind', 'Kind (website / subscription / api / machine)'], ['url', 'URL'], ['plan', 'Plan'], ['cost_month', 'Cost per month'], ['renews', 'Renews on'], ['provider', 'Hermes provider id (joins usage)'], ['env', 'Key name in ~/.hermes/.env'], ['ssh', 'ssh target (machines: user@host, or local)'], ['notes', 'Notes']];
    const form = h('form', { class: 'hub-form card' }, fields.map(([k, label]) => {
      const v = e[k];
      const multi = Array.isArray(v) || k === 'assets' || k === 'code' || k === 'notes';
      const inp = h(multi ? 'textarea' : 'input', { name: k, rows: multi ? 3 : null });
      inp.value = Array.isArray(v) ? v.join('\n') : (v == null ? '' : String(v));
      f[k] = inp; return h('label', {}, h('span', { class: 'small muted', text: label }), inp);
    }), h('div', { class: 'hub-row' }, h('button', { class: 'btn primary', type: 'submit', text: 'Save' }),
      e.id ? h('button', { class: 'btn ghost', type: 'button', text: 'Remove', onclick: async () => { if (!confirm('Remove ' + e.name + ' from the registry?')) return; await Z.api('/api/hub/registry', { list, id: e.id, delete: true }); done(); } }) : null,
      h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: () => form.remove() })));
    form.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const item = {};
      for (const [k, inp] of Object.entries(f)) item[k] = (k === 'assets' || k === 'code') ? inp.value.split('\n').map((x) => x.trim()).filter(Boolean) : k === 'cost_month' ? Number(inp.value || 0) : inp.value;
      try { await Z.api('/api/hub/registry', { list, id: e.id || '', item }); Z.status('saved', 'ok'); done(); } catch (err) { Z.status(err.message, 'error'); }
    });
    return form;
  }

  async function renderAccounts(el) {
    const a = await Z.api('/api/hub/accounts');
    const groups = { subscription: 'Subscriptions', api: 'APIs & keys', website: 'Websites', machine: 'Machines' };
    const total = (a.entries || []).reduce((s, e) => s + Number(e.cost_month || 0), 0);
    const sec = (kind) => h('section', { class: 'panel plane' }, head('WHAT', groups[kind]),
      h('div', { class: 'hub-cards' }, (a.entries || []).filter((e) => e.kind === kind).map((e) => {
        const card = h('div', { class: 'card hub-acct' },
          h('div', { class: 'hub-row' }, h('b', { text: e.name }), h('span', { class: 'grow' }),
            e.env ? pill(e.key_present ? 'key ✓' : 'no key', e.key_present ? 'ok' : 'warn') : null,
            e.plan ? pill(e.plan) : null, e.cost_month ? pill(e.cost_month + ' ' + (e.currency || '') + '/mo') : null),
          e.usage ? h('div', { class: 'small mono' }, `${fmtTok(e.usage.input + e.usage.output)} tok · ${Z.num(e.usage.calls)} calls · ${usd(e.usage.cost)} · last ${ago(e.usage.last_seen)}`) : null,
          e.usage && e.usage.models.length ? h('div', { class: 'small muted', text: 'models: ' + [...new Set(e.usage.models)].join(', ') }) : null,
          e.env ? h('div', { class: 'small mono muted', text: e.env }) : null,
          e.notes ? h('div', { class: 'small muted', text: e.notes }) : null,
          e.ssh ? h('div', { class: 'small mono', text: 'ssh: ' + e.ssh }) : null,
          h('div', { class: 'hub-row' }, e.url ? h('button', { class: 'chip', text: '↗ Open', onclick: () => open(e.url) }) : null, h('button', { class: 'chip ghost', text: '✎ Edit', onclick: () => card.append(entryForm(e, 'entries', paint)) })));
        return card;
      })));
    el.replaceChildren(
      h('section', { class: 'panel plane hub-wide' }, head('HOW MUCH', `Registry — ${(a.entries || []).length} entries · known spend ${total.toFixed(0)} /month`,
        h('button', { class: 'btn', text: '＋ Add entry', onclick: (ev) => ev.target.closest('section').append(entryForm({ kind: 'subscription' }, 'entries', paint)) })),
      h('p', { class: 'small muted', text: 'Key names come from ~/.hermes/.env — values never leave the file. Usage joins on the Hermes provider id. Fill cost and renew dates to track spend.' })),
      Object.keys(groups).map(sec));
  }

  const countModels = (s) => { const m = s.models || []; const k = m.reduce((t, c) => t + (typeof c === 'string' ? 1 : c.files.length), 0); return k + ' item' + (k === 1 ? '' : 's'); };

  async function renderMachines(el, force) {
    const m = await Z.api('/api/hub/machines' + (force ? '?refresh=1' : ''));
    if (m.pending) { el.replaceChildren(Z.empty('Probing machines…')); setTimeout(() => HUB.tab === 'machines' && paint(), 3000); return; }
    el.replaceChildren(h('section', { class: 'panel plane hub-wide' }, head('WHERE it runs', 'Machines and the models they talk to', h('button', { class: 'chip', text: m.refreshing ? '↻ probing…' : '↻ Re-probe', onclick: () => paint(true) })),
      h('div', { class: 'hub-machines' }, (m.machines || []).map((x) => h('div', { class: 'card hub-machine ' + (x.reachable ? '' : 'off') },
        h('div', { class: 'hub-row' }, h('b', { text: x.name }), h('span', { class: 'grow' }), pill(x.reachable ? 'online' : 'not connected', x.reachable ? 'live' : 'warn')),
        x.error ? h('div', { class: 'small warnc', text: x.error }) : null,
        x.os ? h('div', { class: 'small', text: x.os }) : null,
        x.cpu ? h('div', { class: 'small muted', text: `${x.cpu} · ${x.ram_gb} GB RAM` }) : null,
        x.gpu ? h('div', { class: 'small mono', text: 'GPU ' + x.gpu }) : null,
        (x.disks || []).length ? h('div', { class: 'hub-disks' }, x.disks.map((d) => h('div', { class: 'small hub-row' }, h('span', { class: 'mono hub-mount', text: d.mount }), h('span', { class: 'hub-bar' }, h('span', { style: `width:${(100 * d.used_gb / Math.max(d.size_gb, 1)).toFixed(0)}%` })), h('span', { class: 'mono muted', text: `${d.used_gb.toFixed(0)}/${d.size_gb.toFixed(0)} GB` })))) : null,
        x.hermes ? h('div', { class: 'small' }, h('span', { class: 'wl', text: 'HERMES → ' }), `${x.hermes.default.model} (${x.hermes.default.provider})`, (x.hermes.fallbacks || []).length ? ' · then ' + x.hermes.fallbacks.map((f) => f.model).join(' → ') : '') : null,
        (x.hermes_raw || []).length ? h('pre', { class: 'small mono hub-pre', text: x.hermes_raw.join('\n') }) : null,
        (x.agents || []).length ? h('div', { class: 'small' }, h('span', { class: 'wl', text: 'AGENT CLIs ' }), x.agents.join(' · ')) : null,
        (x.local_models || []).map((s) => h('details', { class: 'hub-stack' }, h('summary', {}, h('b', { text: s.stack }), ' ', s.endpoint ? h('span', { class: 'mono muted small', text: s.endpoint }) : null, ' ', h('span', { class: 'muted small', text: countModels(s) })),
          (s.models || []).map((c) => typeof c === 'string' ? h('div', { class: 'small mono', text: c }) : h('div', { class: 'small' }, h('b', { text: c.category + ': ' }), h('span', { class: 'mono muted', text: c.files.join(', ') })))))))),
      h('p', { class: 'small muted', text: 'Remote machines are probed over ssh, key auth only, read-only commands. To add the Mac M1: System Settings › Sharing › Remote Login on the Mac, then here run ssh-copy-id you@mac.local, and set the ssh target under Accounts › Machines.' })));
  }

  const pathRow = (a) => h('div', { class: 'hub-path ' + (a.exists ? '' : 'missing') },
    pill(a.store, a.store.startsWith('OneDrive') ? 'od' : a.store.startsWith('SSD') ? 'ssd' : ''),
    h('button', { class: 'linkish mono', text: a.path, title: a.abs, onclick: () => open(a.path) }),
    h('span', { class: 'grow' }),
    a.exists ? h('span', { class: 'mono small', text: a.size_gb >= 0.01 ? a.size_gb + ' GB' : '<10 MB' }) : pill('missing', 'warn'),
    a.git_branch ? pill('⎇ ' + a.git_branch + (a.dirty ? ` · ${a.dirty} changed` : ''), a.dirty ? 'warn' : 'ok') : null,
    a.git_last ? h('span', { class: 'small muted', text: 'commit ' + ago(Number(a.git_last.split('|')[0])) }) : null,
    a.exists ? h('span', { class: 'small muted', text: 'changed ' + ago(a.last_change) }) : null);

  async function renderAssets(el, force) {
    const a = await Z.api('/api/hub/assets' + (force ? '?refresh=1' : ''));
    if (a.pending) { el.replaceChildren(Z.empty('Measuring folders… the first time takes a minute.')); setTimeout(() => HUB.tab === 'assets' && paint(), 5000); return; }
    const reg = await Z.api('/api/hub/accounts');
    el.replaceChildren(
      h('section', { class: 'panel plane hub-wide' }, head('WHERE', 'Project collections — assets and code', h('button', { class: 'chip', text: a.refreshing ? '↻ measuring…' : '↻ Re-measure', onclick: () => paint(true) }), h('button', { class: 'btn', text: '＋ Collection', onclick: (ev) => ev.target.closest('section').append(entryForm({ assets: [], code: [] }, 'collections', paint)) })),
        h('div', { class: 'hub-cols' }, (a.collections || []).map((c) => {
          const regc = (reg.collections || []).find((x) => x.id === c.id) || c;
          const tot = [...c.assets, ...c.code].reduce((s, x) => s + (x.size_gb || 0), 0);
          const card = h('div', { class: 'card hub-col' }, h('div', { class: 'hub-row' }, h('b', { text: c.name }), h('span', { class: 'grow' }), h('span', { class: 'mono small', text: tot.toFixed(1) + ' GB' }), h('button', { class: 'chip ghost', text: '✎', title: 'Edit folders', onclick: () => card.append(entryForm(regc, 'collections', paint)) })),
            c.assets.length ? h('div', { class: 'wl', text: 'ASSETS' }) : null, c.assets.map(pathRow),
            c.code.length ? h('div', { class: 'wl', text: 'CODE' }) : null, c.code.map(pathRow));
          return card;
        }))),
      h('section', { class: 'panel plane hub-wide' }, head('WHAT is connected', 'Storage roots'),
        h('div', { class: 'small muted', text: 'rclone remotes: ' + ((a.rclone_remotes || []).join(' ') || 'none') + ((a.rclone_remotes || []).some((r) => /gdrive|google/i.test(r)) ? '' : ' — Google Drive is not connected here: run `rclone config` (new remote "gdrive", type drive), then `rclone mount gdrive: ~/GoogleDrive --daemon`, and add ~/GoogleDrive folders to a collection.') }),
        h('div', { class: 'hub-roots' }, (a.roots || []).map((r) => h('details', { class: 'card' }, h('summary', {}, h('b', { text: r.label }), ' ', h('span', { class: 'mono muted small', text: r.path + ' · ' + r.folders.length + ' folders' })), h('div', { class: 'hub-chips' }, r.folders.map((f) => h('button', { class: 'chip', text: f, onclick: () => open(r.path + '/' + f) }))))))));
  }

  async function renderRepos(el, force) {
    const r = await Z.api('/api/hub/repos' + (force ? '?refresh=1' : ''));
    if (r.pending) { el.replaceChildren(Z.empty('Asking GitHub and scanning clones…')); setTimeout(() => HUB.tab === 'repos' && paint(), 3000); return; }
    const repos = (r.repos || []).slice().sort((a, b) => Date.parse(b.pushedAt) - Date.parse(a.pushedAt));
    const now = Date.now();
    el.replaceChildren(h('section', { class: 'panel plane hub-wide' }, head('WHEN', `GitHub — ${repos.length} repos, newest push first`, h('button', { class: 'chip', text: r.refreshing ? '↻ …' : '↻ Refresh', onclick: () => paint(true) })),
      h('table', { class: 'hub-table hub-repos' }, h('tr', {}, ['repo', 'last push', 'freshness', 'local clone', 'local state', ''].map((t) => h('th', { text: t }))),
        repos.map((x) => {
          const days = (now - Date.parse(x.pushedAt)) / 86400000;
          const l = x.local;
          return h('tr', {},
            h('td', {}, h('b', { text: x.name }), ' ', x.visibility === 'PRIVATE' ? pill('private') : null, x.primaryLanguage ? h('span', { class: 'muted small', text: ' ' + x.primaryLanguage.name }) : null, x.description ? h('div', { class: 'small muted hub-desc', text: x.description }) : null),
            h('td', { class: 'mono small', text: new Date(x.pushedAt).toLocaleString('en-GB') }),
            h('td', {}, h('span', { class: 'hub-bar fresh' }, h('span', { style: `width:${Math.max(3, 100 - Math.min(100, days / 3.65)).toFixed(0)}%;background:${days < 7 ? 'var(--cyan)' : days < 90 ? 'var(--emerald)' : 'var(--amber)'}` })), h('div', { class: 'small muted', text: Z.ago(x.pushedAt) })),
            h('td', {}, l ? h('button', { class: 'linkish mono small', text: l.path.replace(/^\/home\/[^/]+/, '~'), onclick: () => open(l.path) }) : h('span', { class: 'muted small', text: 'not cloned here' })),
            h('td', {}, l ? [l.git_branch ? pill('⎇ ' + l.git_branch) : null, l.dirty ? pill(l.dirty + ' uncommitted', 'warn') : pill('clean', 'ok'), l.git_last ? h('div', { class: 'small muted', text: 'local commit ' + ago(Number(l.git_last.split('|')[0])) }) : null, l.git_last && Number(l.git_last.split('|')[0]) * 1000 < Date.parse(x.pushedAt) - 86400000 ? pill('GitHub is newer — pull', 'warn') : null] : null),
            h('td', {}, h('button', { class: 'chip', text: '↗', title: x.url, onclick: () => open(x.url) })));
        })),
      (r.local_only || []).length ? h('details', { class: 'card' }, h('summary', { text: `${r.local_only.length} local repos not on GitHub` }), r.local_only.map((x) => h('div', { class: 'small mono', text: x.path + (x.remote ? '  → ' + x.remote : '') }))) : null));
  }

  async function paint(force) {
    const el = Z.$('#hub-body'); if (!el) return;
    const fn = { usage: renderUsage, accounts: renderAccounts, machines: renderMachines, assets: renderAssets, repos: renderRepos }[HUB.tab] || renderUsage;
    try { await fn(el, force); } catch (e) { el.replaceChildren(Z.empty('Error: ' + e.message)); }
  }

  Z.register('hub', {
    title: 'Hub',
    async render() {
      Z.$('#top-extra').append(h('div', { class: 'hub-tabs', role: 'tablist' }, TABS.map(([id, label]) => h('button', { class: 'chip', role: 'tab', 'aria-selected': String(HUB.tab === id), text: label, onclick: (ev) => { HUB.tab = id; localStorage.setItem('zorganic.hub.tab', id); for (const b of Z.$$('.hub-tabs .chip')) b.setAttribute('aria-selected', String(b === ev.currentTarget)); paint(); } }))));
      Z.$('#view').append(h('div', { id: 'hub-body', class: 'hub' }, Z.empty('loading…')));
      paint();
    },
  });

  // ═════════════════════════════ DUO ═════════════════════════════
  const DUO = { sel: localStorage.getItem('zorganic.duo.sel') || '', timer: null, tpl: null };

  function agentFields(prefix, def) {
    const box = h('fieldset', { class: 'card hub-agent' }, h('legend', { text: 'Agent ' + prefix.toUpperCase() }),
      h('label', {}, h('span', { class: 'small muted', text: 'Name' }), h('input', { name: prefix + '_name', value: def.name })),
      h('label', {}, h('span', { class: 'small muted', text: 'Role / persona' }), h('textarea', { name: prefix + '_role', rows: 3 })),
      h('div', { class: 'hub-row' },
        h('label', { class: 'grow' }, h('span', { class: 'small muted', text: 'Provider (blank = Hermes default)' }), h('input', { name: prefix + '_provider', placeholder: 'e.g. opencode-go' })),
        h('label', { class: 'grow' }, h('span', { class: 'small muted', text: 'Model' }), h('input', { name: prefix + '_model', placeholder: 'e.g. kimi-k2.6' }))));
    box.querySelector('textarea').value = def.role || '';
    return box;
  }

  function newDuoForm(t) {
    t = t || {};
    const f = h('form', { class: 'panel plane duo-new' },
      head('NEW', t.title ? 'Launch: ' + t.title : 'Start a conversation between two agents'),
      h('div', { class: 'hub-row' },
        h('label', { class: 'grow' }, h('span', { class: 'small muted', text: 'Title' }), h('input', { name: 'title', value: t.title || '' })),
        h('label', { class: 'grow' }, h('span', { class: 'small muted', text: 'Project folder (agents work here)' }), h('input', { name: 'workdir', value: t.path || '', placeholder: '~/Desktop/…' })),
        h('label', {}, h('span', { class: 'small muted', text: 'Turns' }), h('input', { name: 'turns', type: 'number', value: 6, min: 1, max: 40 })),
        h('label', { class: 'chip' }, h('input', { type: 'checkbox', name: 'solo' }), ' Solo (one agent)')),
      h('div', { class: 'duo-agents' }, agentFields('a', { name: 'Ada', role: t.agent_a || 'Builder: does the work in the project and verifies it runs.' }), agentFields('b', { name: 'Bram', role: t.agent_b || 'Reviewer: checks the work, tests it, and hands concrete fixes back through the partner inbox.' })),
      h('label', {}, h('span', { class: 'small muted', text: 'Opening message (your order)' }), h('textarea', { name: 'opener', rows: 5 })),
      h('div', { class: 'hub-row' }, h('button', { class: 'btn primary', type: 'submit', text: '▶ Start duo' }), h('span', { class: 'small muted', text: 'Each turn runs `hermes chat -Q` in the project folder. Agents can write into each other\'s inbox/; every reply is also dropped there. Stop takes effect between turns.' })));
    f.querySelector('[name=opener]').value = t.improved || t.text || '';
    f.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const v = (k) => f.querySelector(`[name=${k}]`).value;
      const body = { title: v('title'), workdir: v('workdir'), turns: Number(v('turns')), solo: f.querySelector('[name=solo]').checked, opener: v('opener'), template: t.id || '',
        a: { name: v('a_name'), role: v('a_role'), provider: v('a_provider'), model: v('a_model') }, b: { name: v('b_name'), role: v('b_role'), provider: v('b_provider'), model: v('b_model') } };
      try { const d = await Z.api('/api/hub/duo', body); DUO.sel = d.id; localStorage.setItem('zorganic.duo.sel', d.id); DUO.tpl = null; Z.status('duo started', 'ok'); renderDuo(); } catch (e) { Z.status(e.message, 'error'); }
    });
    return f;
  }

  async function renderTemplates(el) {
    const t = await Z.api('/api/hub/templates');
    const busy = new Set(t.improving || []);
    el.replaceChildren(h('section', { class: 'panel plane' }, head('READY', 'Pre-written orders — launch as a duo, or improve them with AI first', h('button', { class: 'chip', text: '＋ New', onclick: () => editTpl({}) })),
      h('div', { class: 'duo-tpls' }, (t.templates || []).map((x) => h('div', { class: 'card duo-tpl' },
        h('div', { class: 'hub-row' }, h('b', { text: x.title }), h('span', { class: 'grow' }), pill(x.project)),
        h('div', { class: 'small mono muted', text: x.path }),
        h('div', { class: 'small duo-tpl-text', text: x.text }),
        x.improved ? h('div', { class: 'duo-improved' }, h('div', { class: 'wl', text: 'AI PROPOSAL' }), h('div', { class: 'small duo-tpl-text', text: x.improved }), h('div', { class: 'hub-row' }, h('button', { class: 'chip', text: '✓ Accept', onclick: async () => { await Z.api('/api/hub/templates', { id: x.id, accept: true }); renderDuo(); } }), h('button', { class: 'chip ghost', text: 'Use once', onclick: () => { DUO.tpl = x; renderDuo(); } }))) : null,
        x.improve_error ? h('div', { class: 'small warnc', text: 'improve failed: ' + x.improve_error }) : null,
        h('div', { class: 'hub-row' },
          h('button', { class: 'btn', text: '▶ Launch', onclick: () => { DUO.tpl = { ...x, improved: '' }; DUO.sel = ''; renderDuo(); } }),
          h('button', { class: 'chip', text: busy.has(x.id) ? '✨ improving…' : '✨ Improve with AI', disabled: busy.has(x.id), onclick: async () => { await Z.api('/api/hub/templates/improve', { id: x.id }); Z.status('an agent is rewriting it — the proposal appears on the card', 'ok'); renderDuo(); } }),
          h('button', { class: 'chip ghost', text: '✎', onclick: () => editTpl(x) }),
          (x.history || []).length ? h('span', { class: 'small muted', text: `v${x.history.length + 1}` }) : null))))));
    if (busy.size) setTimeout(() => Z.view === 'duo' && !DUO.sel && !DUO.tpl && renderDuo(), 5000);
  }

  function editTpl(x) {
    const f = h('form', { class: 'card hub-form duo-edit' }, [['title', 'Title'], ['project', 'Project'], ['path', 'Folder'], ['agent_a', 'Agent A role'], ['agent_b', 'Agent B role'], ['text', 'Order']].map(([k, l]) => { const i = h(k === 'text' || k.startsWith('agent') ? 'textarea' : 'input', { name: k, rows: k === 'text' ? 6 : 2 }); i.value = x[k] || ''; return h('label', {}, h('span', { class: 'small muted', text: l }), i); }),
      h('div', { class: 'hub-row' }, h('button', { class: 'btn primary', type: 'submit', text: 'Save' }), x.id ? h('button', { class: 'btn ghost', type: 'button', text: 'Delete', onclick: async () => { if (confirm('Delete template?')) { await Z.api('/api/hub/templates', { id: x.id, delete: true }); renderDuo(); } } }) : null, h('button', { class: 'btn ghost', type: 'button', text: 'Cancel', onclick: () => f.remove() })));
    f.addEventListener('submit', async (ev) => { ev.preventDefault(); const b = { id: x.id || '' }; for (const k of ['title', 'project', 'path', 'agent_a', 'agent_b', 'text']) b[k] = f.querySelector(`[name=${k}]`).value; try { await Z.api('/api/hub/templates', b); renderDuo(); } catch (e) { Z.status(e.message, 'error'); } });
    Z.$('#duo-main').prepend(f);
  }

  function fileList(label, files, space) {
    return h('div', { class: 'duo-space card' }, h('div', { class: 'wl', text: label }),
      files.length ? files.sort((a, b) => b.mtime - a.mtime).map((f) => h('button', { class: 'linkish small mono duo-file', text: f.path, title: `${Z.bytes(f.size)} · ${ago(f.mtime)}`, onclick: async () => { const r = await Z.api('/api/hub/file?path=' + encodeURIComponent(space + '/' + f.path)); Z.$('#duo-preview').replaceChildren(h('div', { class: 'wl', text: f.path }), h('pre', { class: 'hub-pre', text: r.text })); } })) : h('div', { class: 'small muted', text: 'empty' }));
  }

  async function renderConversation(el, id) {
    let d;
    try { d = await Z.api('/api/hub/duo?id=' + encodeURIComponent(id)); } catch (e) { DUO.sel = ''; return renderDuo(); }
    const color = (who) => who === 'a' ? 'duo-a' : who === 'b' ? 'duo-b' : who === 'owner' ? 'duo-owner' : 'duo-sys';
    const running = d.status === 'running';
    const say = h('textarea', { rows: 2, placeholder: 'Say something to the agents…' });
    const to = h('select', {}, h('option', { value: '', text: 'to both (next in turn)' }), h('option', { value: 'a', text: 'to ' + d.a.name + ' (speaks next)' }), h('option', { value: 'b', text: 'to ' + d.b.name + ' (speaks next)' }));
    const prev = Z.$('#duo-log');
    const atBottom = !prev || prev.scrollTop + prev.clientHeight >= prev.scrollHeight - 30;
    const prevScroll = prev ? prev.scrollTop : 0;
    el.replaceChildren(
      h('section', { class: 'panel plane duo-conv' },
        head('NOW', d.title,
          pill(d.status + (d.speaking ? ` · ${d[d.speaking].name} is working…` : ''), running ? 'live' : d.status === 'error' ? 'warn' : ''),
          h('span', { class: 'small mono muted', text: `turn ${d.turn}/${d.turns}` }),
          running ? h('button', { class: 'btn', text: '■ Stop', onclick: async () => { await Z.api('/api/hub/duo/stop', { id }); Z.status('stops after the current turn', 'ok'); } })
            : h('button', { class: 'btn primary', text: '▶ Resume', onclick: async () => { try { if (d.turn >= d.turns) await Z.api('/api/hub/duo/say', { id, text: '(owner) continue', add_turns: 4 }); await Z.api('/api/hub/duo/start', { id }); renderDuo(); } catch (e) { Z.status(e.message, 'error'); } } }),
          h('button', { class: 'chip ghost', text: '📂', title: d.space, onclick: () => open(d.space) }),
          !running ? h('button', { class: 'chip ghost', text: 'Archive', onclick: async () => { await Z.api('/api/hub/duo/delete', { id }); DUO.sel = ''; renderDuo(); } }) : null),
        h('div', { class: 'small mono muted', text: 'project: ' + d.workdir + (d.solo ? '' : `   ·   ${d.a.name} (${d.a.model || 'default'}) ⇄ ${d.b.name} (${d.b.model || 'default'})`) }),
        h('div', { class: 'duo-log', id: 'duo-log' }, d.transcript.map((m) => h('div', { class: 'duo-msg ' + color(m.who) + (m.kind === 'error' ? ' err' : '') },
          h('div', { class: 'duo-who' }, h('b', { text: m.name }), h('span', { class: 'small muted', text: ' ' + new Date(m.at * 1000).toLocaleTimeString('en-GB') })),
          h('div', { class: 'duo-text', text: m.text }))),
          running && d.speaking ? h('div', { class: 'duo-msg typing ' + color(d.speaking) }, h('b', { text: d[d.speaking].name }), h('span', { class: 'muted', text: ' is working in the project…' })) : null),
        h('div', { class: 'duo-say' }, say, to, h('button', { class: 'btn', text: 'Send', onclick: async () => { if (!say.value.trim()) return; await Z.api('/api/hub/duo/say', { id, text: say.value, to: to.value }); renderDuo(); } }))),
      h('section', { class: 'panel plane duo-spaces' }, head('WHERE', 'Spaces'),
        fileList(d.a.name + "'s space (A/)", d.files.A, d.space + '/A'), d.solo ? null : fileList(d.b.name + "'s space (B/)", d.files.B, d.space + '/B'), fileList('shared/', d.files.shared, d.space + '/shared'),
        h('div', { id: 'duo-preview', class: 'card duo-preview' }, h('span', { class: 'small muted', text: 'click a file to read it' }))));
    const log = Z.$('#duo-log'); if (log) log.scrollTop = atBottom ? log.scrollHeight : prevScroll;
    clearTimeout(DUO.timer);
    if (running) DUO.timer = setTimeout(() => { const typing = document.activeElement && document.activeElement.closest && document.activeElement.closest('.duo-say'); if (Z.view === 'duo' && DUO.sel === id && !typing) renderDuo(); }, 4000);
  }

  async function renderDuo() {
    const root = Z.$('#duo-root'); if (!root) return;
    // Prefill from Playbooks ("Run as Duo") or Alt-aim ("Send to agent").
    const pre = localStorage.getItem('zorganic.duo.prefill');
    if (pre) {
      localStorage.removeItem('zorganic.duo.prefill');
      try { const p = JSON.parse(pre); DUO.sel = ''; DUO.tpl = { title: p.title || '', text: p.opener || '', path: p.path || '', agent_a: (p.agents || [])[0] ? p.agents[0] + ': ' : '', agent_b: (p.agents || [])[1] ? p.agents[1] + ': ' : '' }; } catch (e) { /* bad prefill */ }
    }
    const duos = await Z.api('/api/hub/duos').catch(() => []);
    const side = h('aside', { class: 'panel plane duo-list' }, head('WHO', 'Conversations'),
      h('button', { class: 'btn primary', text: '＋ New duo', onclick: () => { DUO.sel = ''; DUO.tpl = {}; renderDuo(); } }),
      h('button', { class: 'btn', text: '☰ Templates', onclick: () => { DUO.sel = ''; DUO.tpl = null; renderDuo(); } }),
      duos.map((d) => h('button', { class: 'card duo-item', 'aria-current': String(d.id === DUO.sel), onclick: () => { DUO.sel = d.id; localStorage.setItem('zorganic.duo.sel', d.id); renderDuo(); } },
        h('div', {}, h('b', { text: d.title })), h('div', { class: 'small muted' }, `${d.a.name}${d.solo ? '' : ' ⇄ ' + d.b.name} · ${d.status} · ${d.turn}/${d.turns}`))));
    const main = h('div', { id: 'duo-main', class: 'duo-main' });
    root.replaceChildren(side, main);
    if (DUO.sel && duos.some((d) => d.id === DUO.sel)) return renderConversation(main, DUO.sel);
    if (DUO.tpl) return main.append(newDuoForm(DUO.tpl));
    return renderTemplates(main);
  }

  Z.register('duo', {
    title: 'Duo',
    async render() { Z.$('#view').append(h('div', { id: 'duo-root', class: 'duo' }, Z.empty('loading…'))); renderDuo(); },
    leave() { clearTimeout(DUO.timer); },
  });
})();
