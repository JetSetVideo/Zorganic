// Playbooks — reusable Markdown orders (front matter + {{vars}} + {{#if}} blocks)
// and the Design swarm that reviews real screenshots of Zorganic.
(() => {
  const h = Z.h;
  // ─────────────── settings (top) ───────────────
  const POLL_MS = 4000;
  const PREVIEW_DEBOUNCE_MS = 250;
  const DEFAULT_MEMBERS = ['Critic', 'Designer', 'Simplifier', 'Moderator'];
  const STORE_KEY = 'zorganic.pb.sel';
  const PB = { list: [], sel: localStorage.getItem(STORE_KEY) || '', tab: 'playbooks', swarm: '', timer: null, vals: {} };

  const head = (q, t, ...extra) => h('div', { class: 'hub-head' }, h('span', { class: 'wl', text: q }), h('h2', { text: t }), h('span', { class: 'grow' }), ...extra);
  const pill = (txt, cls) => h('span', { class: 'hub-pill ' + (cls || ''), text: txt });
  const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };

  // Variables shown as fields: defaults from front matter, then whatever the body uses.
  function varFields(pb, vals, onChange) {
    const names = [...new Set([...Object.keys(pb.vars || {}), ...(pb.used || [])])];
    return h('div', { class: 'pb-vars' }, names.length ? names.map((k) => {
      const inp = h('input', { value: vals[k] ?? (pb.vars || {})[k] ?? '', placeholder: '(empty = off for conditions)' });
      inp.addEventListener('input', () => { vals[k] = inp.value; onChange(); });
      return h('label', {}, h('span', { class: 'small mono', text: '{{' + k + '}}' }), inp);
    }) : h('span', { class: 'small muted', text: 'No variables. Add {{name}} in the text and name=default under vars: in the front matter.' }));
  }

  async function renderPreview(text, vals, out) {
    try {
      const r = await Z.api('/api/pb/render', { text, vars: vals });
      out.replaceChildren(r.missing.length ? h('div', { class: 'small warnc', text: 'unset: ' + r.missing.join(', ') }) : null, h('pre', { class: 'hub-pre pb-out', text: r.text }));
      return r;
    } catch (e) { out.replaceChildren(h('div', { class: 'small warnc', text: e.message })); return null; }
  }

  function editor(pb) {
    const vals = PB.vals[pb.name] ||= {};
    const ta = h('textarea', { class: 'pb-text mono', spellcheck: 'false' }); ta.value = pb.text;
    const out = h('div', { class: 'pb-preview' });
    const refresh = debounce(() => renderPreview(ta.value, vals, out), PREVIEW_DEBOUNCE_MS);
    const varsBox = h('div');
    const paintVars = () => varsBox.replaceChildren(varFields(pb, vals, refresh));
    ta.addEventListener('input', refresh);
    paintVars(); refresh();
    const save = async (fork) => {
      try { const r = await Z.api('/api/pb/playbooks', fork ? { name: pb.name, text: ta.value, fork } : { name: pb.name, text: ta.value }); Z.status(fork ? 'forked as ' + r.name : 'saved (previous version kept in .history)', 'ok'); PB.sel = r.name; localStorage.setItem(STORE_KEY, r.name); paint(); } catch (e) { Z.status(e.message, 'error'); }
    };
    const runDuo = async () => {
      const r = await renderPreview(ta.value, vals, out); if (!r) return;
      localStorage.setItem('zorganic.duo.prefill', JSON.stringify({ title: r.title || pb.title, opener: r.text, path: vals.path || '' , agents: pb.agents }));
      Z.go('duo');
    };
    const runSwarm = async () => {
      const members = (pb.agents.length >= 2 ? pb.agents : DEFAULT_MEMBERS).map((name) => ({ name, provider: '', model: '' }));
      try { const s = await Z.api('/api/pb/swarm', { playbook: pb.name, title: pb.title, vars: vals, members, rounds: 1 }); PB.tab = 'swarms'; PB.swarm = s.id; paint(); Z.status('swarm started: screenshots, then each member speaks', 'live'); } catch (e) { Z.status(e.message, 'error'); }
    };
    return h('section', { class: 'panel plane pb-editor' },
      head('EDIT', pb.title, pill(pb.agents.join(' · ') || 'no agents'), h('span', { class: 'small mono muted', text: pb.path })),
      h('div', { class: 'pb-grid' },
        h('div', { class: 'pb-col' }, h('div', { class: 'wl', text: 'MARKDOWN — change any sentence; {{var}} · {{#if var}}…{{/if}} · {{#unless var}}…{{/unless}}' }), ta),
        h('div', { class: 'pb-col' }, h('div', { class: 'wl', text: 'VARIABLES' }), varsBox, h('div', { class: 'wl', text: 'RENDERED ORDER' }), out)),
      h('div', { class: 'hub-row' },
        h('button', { class: 'btn primary', text: 'Save', onclick: () => save() }),
        h('button', { class: 'btn', text: '⑂ Fork as…', onclick: () => { const n = prompt('New playbook name (copy keeps the original):', pb.name + '-2'); if (n) save(n); } }),
        h('button', { class: 'btn', text: '⇄ Run as Duo', title: 'open Duo with this order filled in', onclick: runDuo }),
        h('button', { class: 'btn', text: '⬡ Run as swarm', title: 'screenshots + every agent in turn', onclick: runSwarm })));
  }

  async function paintPlaybooks(main) {
    PB.list = await Z.api('/api/pb/playbooks');
    const cur = PB.list.find((p) => p.name === PB.sel) || PB.list[0];
    main.replaceChildren(
      h('aside', { class: 'panel plane pb-list' }, head('WHAT', 'Playbooks'),
        h('button', { class: 'btn', text: '＋ New', onclick: async () => { const n = prompt('Playbook name:'); if (!n) return; await Z.api('/api/pb/playbooks', { name: n, text: `---\ntitle: ${n}\nagents: A, B\nvars: project=\n---\nWork on {{project}}.\n` }); PB.sel = n.toLowerCase().replace(/[^a-z0-9]+/g, '-'); paint(); } }),
        PB.list.map((p) => h('button', { class: 'card duo-item', 'aria-current': String(cur && p.name === cur.name), onclick: () => { PB.sel = p.name; localStorage.setItem(STORE_KEY, p.name); paint(); } }, h('b', { text: p.title }), h('div', { class: 'small muted', text: p.name + '.md · ' + p.agents.join(', ') })))),
      cur ? editor(cur) : Z.empty('No playbooks yet.'));
  }

  async function paintSwarms(main) {
    const list = await Z.api('/api/pb/swarms');
    if (!PB.swarm && list[0]) PB.swarm = list[0].id;
    const side = h('aside', { class: 'panel plane pb-list' }, head('WHO', 'Design swarms'),
      h('p', { class: 'small muted', text: 'Start one from a playbook (⬡ Run as swarm). Each round: screenshots of the views, then every member speaks; the last one writes decisions.' }),
      list.map((s) => h('button', { class: 'card duo-item', 'aria-current': String(s.id === PB.swarm), onclick: () => { PB.swarm = s.id; paint(); } }, h('b', { text: s.title }), h('div', { class: 'small muted', text: `${s.status} · round ${s.round}/${s.rounds}` }))));
    if (!PB.swarm) { main.replaceChildren(side, Z.empty('No swarm yet.')); return; }
    const d = await Z.api('/api/pb/swarm?id=' + encodeURIComponent(PB.swarm));
    const running = d.status === 'running';
    const shots = (d.shots || []).map((p) => h('a', { class: 'pb-shot card', href: '#', title: p, onclick: (e) => { e.preventDefault(); Z.api('/api/hub/open', { path: p }); } }, h('img', { src: '/api/pb/shot?t=' + Z.token + '&path=' + encodeURIComponent(p), alt: p.split('/').pop(), loading: 'lazy' }), h('span', { class: 'small mono', text: p.split('/').pop() })));
    main.replaceChildren(side,
      h('section', { class: 'panel plane pb-swarm' },
        head('NOW', d.title, pill(d.status + (d.speaking ? ' · ' + d.speaking : ''), running ? 'live' : d.status === 'error' ? 'warn' : ''), h('span', { class: 'small mono muted', text: `round ${d.round}/${d.rounds}` }),
          running ? h('button', { class: 'btn', text: '■ Stop', onclick: async () => { await Z.api('/api/pb/swarm/stop', { id: d.id }); Z.status('stops after the current turn', 'ok'); } }) : null,
          h('button', { class: 'chip ghost', text: '📂', title: d.space, onclick: () => Z.api('/api/hub/open', { path: d.space }) })),
        shots.length ? h('div', { class: 'pb-shots' }, shots) : null,
        h('div', { class: 'duo-log' }, d.transcript.map((m, i) => h('div', { class: 'duo-msg ' + (m.who === 'You' ? 'duo-owner' : m.who === 'Zorganic' ? 'duo-sys' : i % 2 ? 'duo-b' : 'duo-a') + (m.kind === 'error' ? ' err' : '') }, h('div', { class: 'duo-who' }, h('b', { text: m.who }), h('span', { class: 'small muted', text: ` round ${m.round} · ${new Date(m.at * 1000).toLocaleTimeString('en-GB')}` })), h('div', { class: 'duo-text', text: m.text }))))),
      h('section', { class: 'panel plane pb-decisions' }, head('DECIDED', 'DECISIONS.md'), h('pre', { class: 'hub-pre', text: d.decisions || '' })));
    clearTimeout(PB.timer);
    if (running) PB.timer = setTimeout(() => Z.view === 'playbooks' && PB.tab === 'swarms' && paint(), POLL_MS);
  }

  async function paint() {
    const main = Z.$('#pb-root'); if (!main) return;
    for (const b of Z.$$('.pb-tabs .chip')) b.setAttribute('aria-selected', String(b.dataset.tab === PB.tab));
    try { await (PB.tab === 'swarms' ? paintSwarms(main) : paintPlaybooks(main)); } catch (e) { main.replaceChildren(Z.empty('Error: ' + e.message)); }
  }

  Z.register('playbooks', {
    title: 'Playbooks',
    async render() {
      Z.$('#top-extra').append(h('div', { class: 'pb-tabs hub-tabs' }, [['playbooks', '▤ Playbooks (MD)'], ['swarms', '⬡ Design swarms']].map(([id, l]) => h('button', { class: 'chip', 'data-tab': id, text: l, onclick: () => { PB.tab = id; paint(); } }))));
      Z.$('#view').append(h('div', { id: 'pb-root', class: 'pb' }));
      paint();
    },
    leave() { clearTimeout(PB.timer); },
  });
})();
