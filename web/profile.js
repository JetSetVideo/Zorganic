// Profile drawer: who you are, what you work on (with sizes), your rights
// (from the graph) and a side-by-side comparison with a peer — another
// person's Zorganic registered in hub/peers.json. Opens from the WHO button
// (#me) in the top bar. Also hosts the peer mailbox (send / inbox / outbox).
'use strict';
(() => {
  const { h } = Z;

  // ── constants ──
  const RIGHT_LETTERS = ['R', 'W', 'X', 'A'];
  const RIGHT_NAMES = { R: 'read', W: 'write', X: 'execute', A: 'admin' };
  // relation → rights it implies for the actor (graph.rs: owns ⇒ all, manages ⇒ admin)
  const REL_RIGHTS = { owns: 'RWXA', manages: 'RWXA', grants: null, uses: 'RX', member_of: 'R' };
  const REL_LABEL = { owns: 'owner', manages: 'manager', grants: 'granted', uses: 'user', member_of: 'member' };
  const RIGHTS_KINDS = ['project', 'team', 'device', 'service', 'storage', 'software'];
  const REPOS_SHOWN = 14;
  const API = { state: '/api/state', graph: '/api/graph', assets: '/api/hub/assets', repos: '/api/hub/repos', peers: '/api/hub/peers', send: '/api/hub/peers/send', messages: '/api/hub/peers/messages' };
  const PEER_KEY = 'zorganic.profile.peer';

  // ── pure helpers ──
  const gb = (v) => v == null ? '—' : v >= 100 ? v.toFixed(0) + ' GB' : v >= 1 ? v.toFixed(1) + ' GB' : Math.round(v * 1000) + ' MB';
  const normRights = (s) => RIGHT_LETTERS.filter((l) => String(s || '').toUpperCase().includes(l)).join('');
  const mergeRights = (a, b) => normRights(String(a || '') + String(b || ''));

  /** My rights per target from direct graph edges: [{id, name, kind, rights, via}] */
  function rightsOf(graph, userId, kinds) {
    const ents = new Map((graph.entities || []).map((e) => [e.id, e]));
    const out = new Map();
    for (const e of graph.edges || []) {
      if (e.from !== userId || !(e.rel in REL_RIGHTS)) continue;
      const t = ents.get(e.to); if (!t || !kinds.includes(t.kind)) continue;
      const r = REL_RIGHTS[e.rel] == null ? e.rights : REL_RIGHTS[e.rel];
      const prev = out.get(e.to) || { id: e.to, name: t.name, kind: t.kind, rights: '', via: [] };
      prev.rights = mergeRights(prev.rights, r);
      prev.via.push(REL_LABEL[e.rel] || e.rel);
      out.set(e.to, prev);
    }
    return [...out.values()].sort((a, b) => kinds.indexOf(a.kind) - kinds.indexOf(b.kind) || a.name.localeCompare(b.name));
  }

  /** Collections with summed sizes: [{name, gb, items, missing}] */
  const collectionSizes = (assets) => ((assets && assets.collections) || []).map((c) => {
    const all = [...(c.assets || []), ...(c.code || [])];
    return { name: c.name, gb: all.reduce((a, x) => a + (x.size_gb || 0), 0), items: all.length, missing: all.filter((x) => !x.exists).length };
  }).sort((a, b) => b.gb - a.gb);

  const repoRows = (repos, n) => ((repos && repos.repos) || []).slice()
    .sort((a, b) => String(b.pushedAt).localeCompare(String(a.pushedAt))).slice(0, n)
    .map((r) => ({ name: r.name, lang: (r.primaryLanguage && r.primaryLanguage.name) || '', pushed: r.pushedAt, gb: r.local ? r.local.size_gb : null, local: !!r.local, vis: r.visibility }));

  /** Comparison rows: union of my targets and the peer's granted spaces. */
  const compareRows = (mine, peer) => {
    const theirs = (peer && peer.rights) || {};
    const ids = new Set([...mine.map((m) => m.id), ...Object.keys(theirs)]);
    const byId = new Map(mine.map((m) => [m.id, m]));
    return [...ids].map((id) => ({ id, name: (byId.get(id) || {}).name || id, me: (byId.get(id) || {}).rights || '', peer: normRights(theirs[id]) }))
      .sort((a, b) => (b.peer ? 1 : 0) - (a.peer ? 1 : 0) || a.name.localeCompare(b.name));
  };

  // "project:zorganic:RW, team:x:R" → {"project:zorganic":"RW", ...} (rights after the LAST colon)
  const splitLast = (s) => { const i = s.lastIndexOf(':'); return i < 0 ? [s.trim(), ''] : [s.slice(0, i).trim(), s.slice(i + 1).trim()]; };
  const parseRightsText = (txt) => Object.fromEntries(String(txt || '').split(/[,\n]/).map(splitLast).filter(([k, v]) => k && normRights(v)).map(([k, v]) => [k, normRights(v)]));
  const rightsText = (obj) => Object.entries(obj || {}).map(([k, v]) => `${k}:${v}`).join(', ');

  // ── small views ──
  const badges = (r) => h('span', { class: 'rbadges', 'aria-label': r ? RIGHT_LETTERS.filter((l) => r.includes(l)).map((l) => RIGHT_NAMES[l]).join(', ') : 'no rights' },
    ...RIGHT_LETTERS.map((l) => h('span', { class: 'rb' + (r.includes(l) ? ' on rb-' + l : ''), text: l, title: RIGHT_NAMES[l] })));
  const section = (label, title, ...kids) => h('section', { class: 'pf-sec' }, h('h3', { class: 'qhead' }, h('span', { class: 'wl', text: label }), ' ', h('span', { class: 'qtitle', text: title })), ...kids);
  const kv = (pairs) => h('dl', { class: 'pf-kv' }, ...pairs.filter(([, v]) => v != null && v !== '').flatMap(([k, v]) => [h('dt', { text: k }), h('dd', { text: String(v) })]));

  function whoView(st, mine, cols, repos) {
    const u = st.user || {}; const p = u.props || {};
    return section('WHO', u.name || '—',
      h('div', { class: 'pf-who' }, Z.glyph ? Z.glyph('user', Z.monogram(u.name || '?'), Z.hueOf(u.id || 'x'), 44) : null,
        kv([['id', u.id], ['login', p.login], ['role', p.role || 'member'], ['status', u.status], ['Zorganic', st.version],
          ['projects owned', mine.filter((m) => m.kind === 'project' && m.rights.includes('A')).length],
          ['collections', cols.length], ['GitHub repos', (repos && repos.repos || []).length]])));
  }

  function workView(cols, repos) {
    const maxGb = Math.max(0.001, ...cols.map((c) => c.gb));
    return section('WHAT', 'Software & projects you work on',
      h('div', { class: 'pf-two' },
        h('div', {}, h('div', { class: 'wlabel', text: 'MEDIA COLLECTIONS · size on disk' }),
          cols.length ? h('ul', { class: 'pf-list' }, ...cols.map((c) => {
            const bar = h('span', { class: 'pf-bar' }, h('span', {})); bar.firstChild.style.transform = `scaleX(${c.gb / maxGb})`;
            return h('li', {}, h('span', { class: 'grow ell', text: c.name, title: c.name }), bar, h('span', { class: 'mono small', text: gb(c.gb) }), c.missing ? h('span', { class: 'red-text small', text: `${c.missing} offline` }) : null);
          })) : h('div', { class: 'muted small', text: 'no collections in the hub registry' })),
        h('div', {}, h('div', { class: 'wlabel', text: 'GITHUB · latest pushes' }),
          repos.length ? h('ul', { class: 'pf-list' }, ...repos.map((r) => h('li', {},
            h('span', { class: 'grow ell', text: r.name, title: r.name }), h('span', { class: 'muted small', text: r.lang }),
            h('span', { class: 'mono small', text: !r.local ? 'no clone' : r.gb ? gb(r.gb) : 'cloned', title: r.local && !r.gb ? 'local clone (size not measured for repos)' : null }), h('span', { class: 'muted small', text: r.pushed ? Z.ago(r.pushed) : '' })))) : h('div', { class: 'muted small', text: 'gh repo list returned nothing (yet)' }))));
  }

  function rightsView(mine) {
    return section('RIGHTS', 'What you may do (graph)',
      h('table', { class: 'pf-table' },
        h('thead', {}, h('tr', {}, h('th', { text: 'space' }), h('th', { text: 'kind' }), h('th', { text: 'R W X A' }), h('th', { text: 'because' }))),
        h('tbody', {}, ...mine.map((m) => h('tr', {}, h('td', { class: 'ell', text: m.name }), h('td', { class: 'muted', text: m.kind }), h('td', {}, badges(m.rights)), h('td', { class: 'muted small', text: [...new Set(m.via)].join(', ') }))))));
  }

  function compareView(mine, peers, sel, onSel) {
    const peer = peers.find((p) => p.id === sel);
    const pick = h('select', { class: 'chip', 'aria-label': 'Peer to compare', onchange: (e) => onSel(e.target.value) },
      h('option', { value: '', text: peers.length ? 'choose a peer…' : 'no peers yet' }),
      ...peers.map((p) => h('option', { value: p.id, text: p.name, selected: p.id === sel })));
    const rows = peer ? compareRows(mine, peer) : [];
    return section('VS', 'You compared with a peer', h('div', { class: 'pf-row' }, pick, peer ? h('span', { class: 'muted small', text: `${Object.keys(peer.rights || {}).length} spaces granted to ${peer.name}` }) : null),
      peer ? h('table', { class: 'pf-table' },
        h('thead', {}, h('tr', {}, h('th', { text: 'space' }), h('th', { text: 'you' }), h('th', { text: peer.name }), h('th', { text: '' }))),
        h('tbody', {}, ...rows.map((r) => h('tr', { class: r.peer ? '' : 'dim' }, h('td', { class: 'ell', text: r.name }), h('td', {}, badges(r.me)), h('td', {}, badges(r.peer)),
          h('td', { class: 'small muted', text: !r.peer ? 'not shared' : r.peer === r.me ? 'same' : r.peer.length < r.me.length ? 'less than you' : 'differs' })))))
        : null);
  }

  function peersView(data, mine, onSaved, sel) {
    const peers = data.peers || [];
    const f = { name: h('input', { placeholder: 'name (e.g. Alice)' }), url: h('input', { placeholder: 'http://127.0.0.1:17171 (ssh tunnel)' }), ssh: h('input', { placeholder: 'or ssh target alice@192.168.1.20' }), token: h('input', { type: 'password', placeholder: 'shared token (agree on one)', autocomplete: 'off' }), rights: h('input', { placeholder: 'project:zorganic:RW, project:grancia:R' }) };
    const msg = h('div', { class: 'small muted' });
    const fill = (p) => { f.name.value = p.name; f.url.value = p.url || ''; f.ssh.value = p.ssh || ''; f.token.value = ''; f.rights.value = rightsText(p.rights); };
    const save = async (e) => {
      e.preventDefault();
      const rights = parseRightsText(f.rights.value);
      try { await Z.api(API.peers, { name: f.name.value, url: f.url.value, ssh: f.ssh.value, token: f.token.value, rights }); msg.textContent = 'saved'; onSaved(); } catch (err) { msg.textContent = err.message; }
    };
    const list = peers.length ? h('ul', { class: 'pf-list' }, ...peers.map((p) => h('li', {},
      h('span', { class: 'grow ell' }, h('strong', { text: p.name }), h('span', { class: 'muted small', text: ' ' + (p.url || p.ssh || 'local only') })),
      h('span', { class: 'small ' + (p.token_set ? 'muted' : 'red-text'), text: p.token_set ? 'token set' : 'no token' }),
      h('span', { class: 'small mono', text: `in ${p.inbox} · out ${p.outbox}` }),
      h('button', { class: 'chip', type: 'button', text: 'edit', onclick: () => fill(p) }),
      h('button', { class: 'chip', type: 'button', text: '✕', title: 'remove peer (mailbox folder is kept)', onclick: async () => { await Z.api(API.peers, { id: p.id, delete: true }); onSaved(); } })))) : h('div', { class: 'muted small', text: 'No peers yet. A peer is another person\'s Zorganic you exchange messages and files with.' });
    return section('PEERS', 'Other Zorganic installs', list,
      h('form', { class: 'pf-form', onsubmit: save }, f.name, f.url, f.ssh, f.token, f.rights, h('button', { class: 'chip primary', type: 'submit', text: 'Save peer' }), msg),
      h('details', { class: 'small muted' }, h('summary', { text: 'How to connect (the core listens on 127.0.0.1 only)' }),
        h('p', { text: 'Never open the bind. Tunnel instead: on your machine run  ssh -N -L 17171:127.0.0.1:7171 alice@her-host  and set her url to http://127.0.0.1:17171. Both sides store the same shared token for each other. Messages go to hub/peers/<id>/outbox, then to her /api/hub/peers/receive; if only an ssh target is set they are dropped into her hub/peers/drop over ssh.' }),
        h('p', { class: 'mono', text: data.dir || '' })),
      sel ? mailboxView(peers.find((p) => p.id === sel)) : null);
  }

  function mailboxView(peer) {
    if (!peer) return null;
    const box = h('div', { class: 'pf-mail', 'aria-live': 'polite' }, h('div', { class: 'muted small', text: 'loading mailbox…' }));
    const text = h('textarea', { rows: '2', placeholder: `message to ${peer.name}` });
    const file = h('input', { type: 'file' });
    const load = async () => {
      const m = await Z.api(API.messages + '?id=' + encodeURIComponent(peer.id));
      const all = [...m.inbox.map((x) => ({ ...x, dir: 'in' })), ...m.outbox.map((x) => ({ ...x, dir: 'out' }))].sort((a, b) => a.at - b.at);
      box.replaceChildren(...(all.length ? all.slice(-12).map((x) => h('div', { class: 'pf-msg ' + x.dir },
        h('span', { class: 'muted small mono', text: `${x.dir === 'in' ? '← ' + x.from : '→ ' + peer.name} · ${Z.ago(x.at)} · ${x.status}` }),
        h('div', { text: x.text || '' }), x.file ? h('div', { class: 'small mono', text: '📎 ' + x.file.name })  : null)) : [h('div', { class: 'muted small', text: 'no messages yet' })]));
    };
    const send = async (e) => {
      e.preventDefault();
      const fl = file.files[0];
      const body = { id: peer.id, text: text.value, file: fl ? { name: fl.name, text: await fl.text() } : null };
      try { await Z.api(API.send, body); text.value = ''; file.value = ''; } catch (err) { Z.status && Z.status(err.message, 'warn'); }
      load(); setTimeout(load, 2500);
    };
    load();
    return h('div', { class: 'pf-mailbox' }, h('div', { class: 'wlabel', text: `MAILBOX · ${peer.name}` }), box,
      h('form', { class: 'pf-send', onsubmit: send }, text, file, h('button', { class: 'chip primary', type: 'submit', text: 'Send' })));
  }

  // ── drawer ──
  let drawer = null;
  async function open() {
    if (drawer) { close(); return; }
    const body = h('div', { class: 'pf-body' }, h('div', { class: 'muted', text: 'loading…' }));
    drawer = h('aside', { class: 'pf-drawer plane', role: 'dialog', 'aria-label': 'Your profile', 'data-c': 'Shell/Profile' },
      h('div', { class: 'panel-head' }, h('h2', { class: 'qhead grow' }, h('span', { class: 'wl', text: 'PROFILE' }), ' ', h('span', { class: 'qtitle', text: 'You, your work, your rights' })),
        h('button', { class: 'chip', type: 'button', text: '✕', 'aria-label': 'Close profile', onclick: close })), body);
    document.body.append(drawer);
    Z.track('reach', 'shell/profile');
    const get = (u) => Z.api(u).catch((e) => ({ error: e.message }));
    const [st, graph, assets, repos] = await Promise.all([Z.state || get(API.state), Z.graph || get(API.graph), get(API.assets), get(API.repos)]);
    let sel = localStorage.getItem(PEER_KEY) || '';
    const paint = async () => {
      if (!drawer) return;
      const peers = await get(API.peers);
      const user = st.user || {};
      const mine = rightsOf(graph, user.id, RIGHTS_KINDS);
      const cols = collectionSizes(assets);
      const onSel = (id) => { sel = id; localStorage.setItem(PEER_KEY, id); paint(); };
      body.replaceChildren(whoView(st, mine, cols, repos), workView(cols, repoRows(repos, REPOS_SHOWN)), rightsView(mine),
        compareView(mine, peers.peers || [], sel, onSel), peersView(peers, mine, paint, sel));
    };
    paint();
  }
  function close() { if (!drawer) return; const d = drawer; drawer = null; d.classList.add('out'); setTimeout(() => d.remove(), 130); }

  function mount() {
    const me = Z.$('#me'); if (!me) return;
    me.setAttribute('aria-haspopup', 'dialog');
    me.addEventListener('click', (e) => { e.stopPropagation(); open(); });
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') close(); });
    document.addEventListener('click', (e) => { if (drawer && !drawer.contains(e.target) && e.target.isConnected) close(); });
  }
  Z.Profile = { open, close, rightsOf, compareRows, parseRightsText };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', mount); else mount();
})();
