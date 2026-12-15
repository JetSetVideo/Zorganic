// Z.modelPicker(opts) — grouped, collapsible model picker by provider.
//   opts: { current, isDefault, defaultLabel, extra:[model strings], hermes:{default,fallbacks}, onPick(model|'') }
//   Model strings are "Provider · model"; '' = default; MODEL_NONE = commands only.
//   Contract colours: subscription violet · pay-as-you-go amber · free green · none grey.
'use strict';
(() => {
  const { h } = Z;
  const MODEL_NONE = 'none — runs commands only';
  const CONTRACT = {
    sub: { label: 'subscription', color: '#a78bfa' },
    payg: { label: 'pay as you go', color: '#f5b342' },
    free: { label: 'free', color: '#4ade80' },
    none: { label: 'no LLM', color: '#8b8f98' },
  };
  // Static catalogue (owner: constants at top). match = provider-id prefixes from Hermes config.
  const GROUPS = [
    { id: 'hermes', name: 'Hermes default chain', contract: 'sub', note: 'your ~/.hermes default + fallbacks — best quality, auto-failover', match: [], models: [] },
    { id: 'claude', name: 'Claude subscription', contract: 'sub', note: 'flat monthly — top quality, rate-limited', match: ['claude', 'anthropic'],
      models: ['Claude · claude-opus-4.5', 'Claude · claude-sonnet-4.5', 'Claude · claude-haiku-4.5'] },
    { id: 'go', name: 'OpenCode Go', contract: 'sub', note: 'cheap monthly — GLM / Kimi / DeepSeek, good for bulk work', match: ['opencode-go'], models: [] },
    { id: 'zen', name: 'OpenCode Zen free', contract: 'free', note: '€0 — rotating free models, fine for drafts', match: ['opencode-zen', 'opencode'],
      models: ['OpenCode Zen · big-pickle', 'OpenCode Zen · grok-code'] },
    { id: 'or', name: 'OpenRouter', contract: 'payg', note: 'per-token — any model, watch the bill', match: ['openrouter'], models: ['OpenRouter · deepseek/deepseek-v4.1-flash'] },
    { id: 'gem', name: 'Gemini', contract: 'payg', note: 'per-token (free tier) — long context, fast', match: ['gemini', 'google'], models: ['Google · gemini-2.5-pro', 'Google · gemini-2.5-flash'] },
    { id: 'local', name: 'Local · ComfyUI / ollama', contract: 'free', note: 'runs on your GPU — private, slower, lower quality', match: ['ollama', 'local', 'comfy', 'lmstudio'],
      models: ['Local · ollama', 'Local · ComfyUI'] },
    { id: 'none', name: 'No LLM — commands only', contract: 'none', note: 'just runs shell commands, no model cost', match: [], models: [MODEL_NONE] },
  ];
  const LS_KEY = 'zorganic.modelpicker.open';
  const provOf = (m) => (String(m).includes(' · ') ? String(m).split(' · ')[0] : '');
  const modelOf = (m) => (m === MODEL_NONE ? 'commands only' : String(m).split(' · ').pop());
  const PROV_NAME = { 'opencode-go': 'OpenCode Go', openrouter: 'OpenRouter', gemini: 'Google', ollama: 'Local' };
  const fmtHermes = (f) => `${PROV_NAME[f.provider] || f.provider || 'Hermes'} · ${f.model}`;
  /** Which group a model string belongs to (by provider name / id prefix). */
  const groupOf = (m, groups) => {
    if (m === MODEL_NONE) return 'none';
    const p = provOf(m).toLowerCase().replace(/\s+/g, '-');
    const g = groups.find((x) => x.match.some((k) => p.startsWith(k)) || x.name.toLowerCase().replace(/\s+/g, '-').startsWith(p) && p);
    return g ? g.id : 'or';
  };
  /** Build groups: static entries + Hermes chain + fallbacks + extra models, deduped. */
  function buildGroups(hermes, extra) {
    const gs = GROUPS.map((g) => Object.assign({}, g, { models: g.models.slice() }));
    const byId = Object.fromEntries(gs.map((g) => [g.id, g]));
    const add = (gid, m) => { if (m && !gs.some((g) => g.models.includes(m))) byId[gid].models.push(m); };
    if (hermes && hermes.default && hermes.default.model) add('hermes', fmtHermes(hermes.default));
    for (const f of (hermes && hermes.fallbacks) || []) {
      const m = fmtHermes(f), gid = groupOf(f.provider + ' · x', gs);
      add(gid === 'or' && !/openrouter/.test(f.provider) ? 'hermes' : gid, m);
    }
    for (const m of extra || []) add(groupOf(m, gs), m);
    return gs;
  }
  const dot = (c) => h('span', { class: 'mp-dot', style: `background:${CONTRACT[c].color}`, title: CONTRACT[c].label });

  Z.modelPicker = function modelPicker(o) {
    const cur = o.isDefault ? '' : o.current;
    const groups = buildGroups(o.hermes, o.extra);
    let open = {}; try { open = JSON.parse(localStorage.getItem(LS_KEY) || '{}'); } catch (e) { /* none */ }
    const curGroup = cur ? groupOf(cur, groups) : null;
    const opt = (m, label, sub, on) => h('button', { class: 'mp-opt' + (on ? ' on' : ''), type: 'button', role: 'option', 'aria-selected': String(on), title: m || 'default', onclick: () => o.onPick(m) },
      h('span', { class: 'mp-name', text: label }), sub ? h('span', { class: 'mp-sub', text: sub }) : null);
    const section = (g) => {
      const has = g.models.includes(cur), isOpen = open[g.id] != null ? open[g.id] : has || g.id === 'hermes';
      const body = h('div', { class: 'mp-body' + (isOpen ? '' : ' hidden') },
        g.models.length ? g.models.map((m, i) => opt(m, modelOf(m), g.id === 'hermes' ? (i ? 'fallback ' + i : 'primary') : provOf(m), m === cur))
          : h('span', { class: 'mp-empty', text: 'nothing configured' }));
      const head = h('button', { class: 'mp-head', type: 'button', 'aria-expanded': String(isOpen), style: `--mp-c:${CONTRACT[g.contract].color}`,
        onclick: () => { const v = body.classList.toggle('hidden'); head.setAttribute('aria-expanded', String(!v)); open[g.id] = !v; try { localStorage.setItem(LS_KEY, JSON.stringify(open)); } catch (e) { /* */ } } },
      h('span', { class: 'mp-caret', text: '▸' }), dot(g.contract),
      h('span', { class: 'mp-gname', text: g.name }), h('span', { class: 'mp-n', text: String(g.models.length) }),
      h('span', { class: 'mp-note', text: CONTRACT[g.contract].label + ' · ' + g.note }));
      return h('div', { class: 'mp-grp' + (g.id === curGroup ? ' cur' : ''), style: `--mp-c:${CONTRACT[g.contract].color}` }, head, body);
    };
    return h('div', { class: 'mp', role: 'listbox', 'aria-label': 'models by provider', 'data-own-wheel': '' },
      h('div', { class: 'mp-grp' + (cur ? '' : ' cur'), style: `--mp-c:${CONTRACT[o.defaultContract || 'none'].color}` },
        opt('', 'Default', o.defaultLabel || 'whatever Zorganic’s AI setting answers with', !cur)),
      groups.map(section),
      h('div', { class: 'mp-legend' }, Object.keys(CONTRACT).map((k) => h('span', {}, dot(k), CONTRACT[k].label))));
  };
  Z.modelPicker.CONTRACT = CONTRACT;
  Z.modelPicker.contractOf = (m, hermes) => { const gs = buildGroups(hermes, [m]); return (GROUPS.find((g) => g.id === groupOf(m, gs)) || GROUPS[0]).contract; };
})();
