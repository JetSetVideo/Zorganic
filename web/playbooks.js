// Playbooks — reusable Markdown orders (front matter + {{vars}} + {{#if}} blocks)
// and the Design swarm that reviews real screenshots of Zorganic.
(() => {
  const h = Z.h;
  // ─────────────── settings (top) ───────────────
  const POLL_MS = 4000;
  const PREVIEW_DEBOUNCE_MS = 250;
  const DEFAULT_MEMBERS = ['Critic', 'Designer', 'Simplifier', 'Moderator'];
  const STORE_KEY = 'zorganic.pb.sel';
  const PB = { list: [], sel: localStorage.getItem(STORE_KEY) || '', tab: 'playbooks', swarm: '', timer: null, creating: false };

  const head = (q, t, ...extra) => h('div', { class: 'hub-head' }, h('span', { class: 'wl', text: q }), h('h2', { text: t }), h('span', { class: 'grow' }), ...extra);
  const pill = (txt, cls) => h('span', { class: 'hub-pill ' + (cls || ''), text: txt });
  const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };

  const USED_KEY = 'zorganic.pb.used';
  const STARTERS = [
    { id: 'blank', label: 'Blank', seed: '', agents: 'Builder, Reviewer', purpose: 'Describe in one line what the agents should achieve.' },
    { id: 'improve', label: 'Improve a project', seed: 'docs-then-improve' },
    { id: 'review', label: 'Review design', seed: 'design-review' },
    { id: 'inventory', label: 'Inventory assets', seed: 'asset-inventory' },
    { id: 'style', label: 'Code style pass', seed: 'code-style-pass' },
  ];
  const INTRO = [
    ['Playbook', 'a reusable written order for agents — a Markdown file with {{blanks}} you fill in before running.'],
    ['Run with agents', 'Hermes agents in the Terminal view read the filled-in order and do the work in your project.'],
    ['Design swarm', 'agents take screenshots of Zorganic, debate the design in turns and write decisions to DECISIONS.md.'],
  ];

  // ── tiny pure helpers: front matter <-> fields ──
  const usedMap = () => { try { return JSON.parse(localStorage.getItem(USED_KEY) || '{}'); } catch { return {}; } };
  const markUsed = (name) => localStorage.setItem(USED_KEY, JSON.stringify({ ...usedMap(), [name]: Date.now() }));
  const ago = (ms) => { if (!ms) return 'never used'; const m = Math.round((Date.now() - ms) / 60000); return m < 60 ? `used ${m} min ago` : m < 1440 ? `used ${Math.round(m / 60)} h ago` : `used ${Math.round(m / 1440)} d ago`; };
  function splitFront(text) {
    const m = /^---\n([\s\S]*?)\n---\n?/.exec(text || '');
    const meta = {};
    if (m) for (const l of m[1].split('\n')) { const i = l.indexOf(':'); if (i > 0) meta[l.slice(0, i).trim()] = l.slice(i + 1).trim(); }
    return { meta, body: m ? text.slice(m[0].length) : (text || '') };
  }
  const parseVars = (spec) => { const o = {}; let last = ''; for (const part of (spec || '').split(',')) { const i = part.indexOf('='); if (i > 0) { last = part.slice(0, i).trim(); o[last] = part.slice(i + 1).trim(); } else if (last) o[last] += ',' + part.trim(); } return o; };
  const joinVars = (o) => Object.entries(o).map(([k, v]) => `${k}=${v}`).join(', ');
  const buildText = (meta, body) => '---\n' + Object.entries(meta).filter(([, v]) => v !== '' && v != null).map(([k, v]) => `${k}: ${v}`).join('\n') + '\n---\n' + body;
  const firstLine = (pb) => pb.purpose || (splitFront(pb.text).body.split('\n').find((l) => l.trim()) || '').replace(/[#*`]/g, '').trim();
  const field = (label, el) => h('label', { class: 'pb-field' }, h('span', { class: 'wl', text: label }), el);

  async function renderPreview(text, vals, out) {
    try {
      const r = await Z.api('/api/pb/render', { text, vars: vals });
      out.replaceChildren(r.missing.length ? h('div', { class: 'small warnc', text: 'still blank: ' + r.missing.join(', ') }) : null, h('pre', { class: 'hub-pre pb-out', text: r.text }));
      return r;
    } catch (e) { out.replaceChildren(h('div', { class: 'small warnc', text: e.message })); return null; }
  }

  // Structured view: Title / Purpose / Agents / Variables / Steps, all writing back into one MD text.
  function structured(st, onChange) {
    const set = (k) => (e) => { st.meta[k] = e.target.value; onChange(); };
    const inp = (k, ph) => h('input', { value: st.meta[k] || '', placeholder: ph, oninput: set(k) });
    const vars = parseVars(st.meta.vars);
    const names = [...new Set([...Object.keys(vars), ...[...st.body.matchAll(/\{\{(?:#if |#unless )?([a-zA-Z_][\w-]*)\}\}/g)].map((m) => m[1])])];
    const varBox = h('div', { class: 'pb-vars' }, names.length ? names.map((k) => {
      const i = h('input', { value: vars[k] ?? '', placeholder: 'empty = off for {{#if}}' });
      i.addEventListener('input', () => { vars[k] = i.value; st.meta.vars = joinVars(vars); onChange(); });
      return h('label', {}, h('span', { class: 'small mono', text: '{{' + k + '}}' }), i);
    }) : h('span', { class: 'small muted', text: 'No blanks. Write {{name}} in the steps to add one.' }));
    const steps = h('textarea', { class: 'pb-text pb-steps mono', spellcheck: 'false' }); steps.value = st.body;
    steps.addEventListener('input', () => { st.body = steps.value; onChange(); });
    return h('div', { class: 'pb-struct' },
      h('div', { class: 'pb-row2' }, field('Title', inp('title', 'Short name')), field('Agents (roles, comma separated)', inp('agents', 'Builder, Reviewer'))),
      field('What it does (one line)', inp('purpose', 'e.g. Agents fix the top 3 doc gaps in a project')),
      field('Blanks to fill (default values)', varBox),
      field('Steps — the order the agents receive', steps));
  }

  function editor(pb) {
    const st = splitFront(pb.text);
    const text = () => buildText(st.meta, st.body);
    const vals = () => parseVars(st.meta.vars);
    const out = h('div', { class: 'pb-preview' });
    const refresh = debounce(() => renderPreview(text(), vals(), out), PREVIEW_DEBOUNCE_MS);
    const body = h('div', { class: 'pb-body' });
    let mode = 'struct';
    const tabs = h('div', { class: 'hub-tabs pb-mode' });
    const paintBody = () => {
      for (const b of tabs.children) b.setAttribute('aria-selected', String(b.dataset.m === mode));
      if (mode === 'struct') { body.replaceChildren(structured(st, refresh)); return; }
      const ta = h('textarea', { class: 'pb-text mono', spellcheck: 'false' }); ta.value = text();
      ta.addEventListener('input', () => { Object.assign(st, splitFront(ta.value)); refresh(); });
      body.replaceChildren(h('div', { class: 'small muted', text: 'Raw Markdown: {{var}} · {{#if var}}…{{/if}} · {{#unless var}}…{{/unless}}' }), ta);
    };
    tabs.append(...[['struct', 'Structured'], ['raw', 'Raw MD']].map(([m, l]) => h('button', { class: 'chip', 'data-m': m, text: l, onclick: () => { mode = m; paintBody(); } })));
    paintBody(); refresh();
    const save = async (fork) => {
      try { const r = await Z.api('/api/pb/playbooks', fork ? { name: pb.name, text: text(), fork } : { name: pb.name, text: text() }); Z.status(fork ? 'copied as ' + r.name : 'saved (previous version kept in .history)', 'ok'); PB.sel = r.name; localStorage.setItem(STORE_KEY, r.name); paint(); } catch (e) { Z.status(e.message, 'error'); }
    };
    const agents = () => (st.meta.agents || '').split(',').map((a) => a.trim()).filter(Boolean);
    const runDuo = async () => {
      const r = await renderPreview(text(), vals(), out); if (!r) return;
      markUsed(pb.name);
      localStorage.setItem('zorganic.duo.prefill', JSON.stringify({ title: r.title || st.meta.title, opener: r.text, path: vals().path || '', agents: agents() }));
      Z.go('terminal');
    };
    const runSwarm = async () => {
      const members = (agents().length >= 2 ? agents() : DEFAULT_MEMBERS).map((name) => ({ name, provider: '', model: '' }));
      try { await save(); markUsed(pb.name); const s = await Z.api('/api/pb/swarm', { playbook: pb.name, title: st.meta.title || pb.title, vars: vals(), members, rounds: 1 }); PB.tab = 'swarms'; PB.swarm = s.id; paint(); Z.status('design review started: screenshots, then each agent speaks', 'live'); } catch (e) { Z.status(e.message, 'error'); }
    };
    return h('section', { class: 'panel plane pb-editor' },
      head('edit', pb.title, tabs, h('span', { class: 'small mono muted pb-path', text: pb.name + '.md', title: pb.path })),
      h('div', { class: 'pb-grid' },
        h('div', { class: 'pb-col' }, body),
        h('div', { class: 'pb-col' }, h('div', { class: 'wl', text: 'what the agents will receive' }), out)),
      h('div', { class: 'hub-row' },
        h('button', { class: 'btn primary', text: 'Save', onclick: () => save() }),
        h('button', { class: 'btn', text: '⑂ Copy as…', onclick: () => { const n = prompt('Name for the copy (original is kept):', pb.name + '-2'); if (n) save(n); } }),
        h('span', { class: 'grow' }),
        h('button', { class: 'btn', text: '▶ Run with agents in Terminal', title: 'Opens the Terminal with this order filled in; the agents execute it', onclick: runDuo }),
        h('button', { class: 'btn', text: '⬡ Run design review', title: 'Agents screenshot Zorganic, debate and write DECISIONS.md', onclick: runSwarm })));
  }

  // Guided "new playbook" form: starter → name → agents → project → generated MD.
  async function newForm() {
    let projects = [];
    try { projects = ((await Z.api('/api/sources')).projects || []).filter((x) => x.path); } catch { projects = []; }
    const f = { starter: STARTERS[0], name: '', agents: STARTERS[0].agents, project: '' };
    const seedOf = (s) => PB.list.find((p) => p.name === s.seed);
    const nameI = h('input', { placeholder: 'e.g. fix-docs-zorganic' });
    const agentsI = h('input', { value: f.agents });
    const projS = h('select', {}, h('option', { value: '', text: '— none / fill in later —' }), projects.map((p) => h('option', { value: p.path, text: p.name + ' — ' + p.path })));
    const hint = h('div', { class: 'small muted' });
    const chips = h('div', { class: 'pb-starters' });
    const pick = (s) => {
      f.starter = s; const seed = seedOf(s);
      agentsI.value = seed ? seed.agents.join(', ') : s.agents;
      hint.textContent = seed ? firstLine(seed) : s.purpose;
      for (const c of chips.children) c.setAttribute('aria-selected', String(c.dataset.id === s.id));
    };
    chips.append(...STARTERS.map((s) => h('button', { class: 'chip', 'data-id': s.id, text: s.label, onclick: () => pick(s) })));
    pick(STARTERS[0]);
    const create = async () => {
      const name = nameI.value.trim(); if (!name) { Z.status('give it a name', 'error'); nameI.focus(); return; }
      const seed = seedOf(f.starter);
      const st = seed ? splitFront(seed.text) : { meta: { purpose: '', vars: 'project=, path=' }, body: 'Project {{project}} in {{path}}.\n1. \n2. \n' };
      const proj = projects.find((p) => p.path === projS.value);
      const vars = parseVars(st.meta.vars);
      if (proj) { if ('project' in vars || !seed) vars.project = proj.name; if ('path' in vars || 'folder' in vars || !seed) vars['folder' in vars ? 'folder' : 'path'] = proj.path; }
      const meta = { title: name, purpose: st.meta.purpose || (seed ? firstLine(seed) : ''), agents: agentsI.value, ...Object.fromEntries(Object.entries(st.meta).filter(([k]) => !['title', 'purpose', 'agents', 'vars'].includes(k))), vars: joinVars(vars) };
      try { const r = await Z.api('/api/pb/playbooks', { name, text: buildText(meta, st.body) }); PB.sel = r.name; PB.creating = false; localStorage.setItem(STORE_KEY, r.name); paint(); } catch (e) { Z.status(e.message, 'error'); }
    };
    return h('section', { class: 'panel plane pb-editor pb-new' },
      head('new', 'New playbook'),
      field('1 · Start from', h('div', {}, chips, hint)),
      h('div', { class: 'pb-row2' }, field('2 · Name', nameI), field('3 · Agents / roles (comma separated)', agentsI)),
      field('4 · Project folder', projS),
      h('div', { class: 'hub-row' }, h('button', { class: 'btn primary', text: 'Create playbook', onclick: create }), h('button', { class: 'btn ghost', text: 'Cancel', onclick: () => { PB.creating = false; paint(); } }),
        h('span', { class: 'small muted', text: 'Generates the Markdown; you can edit every line afterwards.' })));
  }

  function intro() {
    return h('div', { class: 'pb-intro' }, INTRO.map(([k, v]) => h('div', {}, h('b', { text: k }), h('span', { class: 'small muted', text: ' — ' + v }))));
  }

  async function paintPlaybooks(main) {
    PB.list = await Z.api('/api/pb/playbooks');
    const cur = PB.list.find((p) => p.name === PB.sel) || PB.list[0];
    const used = usedMap();
    main.replaceChildren(
      h('aside', { class: 'panel plane pb-list' }, head('what', 'Playbooks', h('button', { class: 'btn primary', text: '＋ New', onclick: () => { PB.creating = true; paint(); } })),
        PB.list.map((p) => h('button', { class: 'card duo-item pb-card', 'aria-current': String(!PB.creating && cur && p.name === cur.name), onclick: () => { PB.creating = false; PB.sel = p.name; localStorage.setItem(STORE_KEY, p.name); paint(); } },
          h('b', { text: p.title }), h('div', { class: 'small pb-purpose', text: firstLine(p) }), h('div', { class: 'small muted', text: (p.agents.join(', ') || 'no agents') + ' · ' + ago(used[p.name]) })))),
      PB.creating ? await newForm() : cur ? editor(cur) : Z.empty('No playbooks yet.'));
  }

  async function paintSwarms(main) {
    const list = await Z.api('/api/pb/swarms');
    if (!PB.swarm && list[0]) PB.swarm = list[0].id;
    const side = h('aside', { class: 'panel plane pb-list' }, head('WHO', 'Design swarms'),
      h('p', { class: 'small muted', text: 'Start one from a playbook (⬡ Run design review). Each round: screenshots of the views, then every member speaks; the last one writes decisions.' }),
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
    const root = Z.$('#pb-root'); if (!root) return;
    const main = h('div', { class: 'pb' });
    root.replaceChildren(intro(), main);
    for (const b of Z.$$('.pb-tabs .chip')) b.setAttribute('aria-selected', String(b.dataset.tab === PB.tab));
    try { await (PB.tab === 'swarms' ? paintSwarms(main) : paintPlaybooks(main)); } catch (e) { main.replaceChildren(Z.empty('Error: ' + e.message)); }
  }

  Z.register('playbooks', {
    title: 'Playbooks',
    async render() {
      Z.$('#top-extra').append(h('div', { class: 'pb-tabs hub-tabs' }, [['playbooks', '▤ Playbooks (MD)'], ['swarms', '⬡ Design swarms']].map(([id, l]) => h('button', { class: 'chip', 'data-tab': id, text: l, onclick: () => { PB.tab = id; paint(); } }))));
      Z.$('#view').append(h('div', { id: 'pb-root', class: 'pb-root' }));
      paint();
    },
    leave() { clearTimeout(PB.timer); },
  });
})();
