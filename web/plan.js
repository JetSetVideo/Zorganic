// Claude plan meter: how much of the Claude subscription is used and when
// each limit resets. One data source (/api/claude/plan, refreshed by the core
// every minute) and one component used in three places:
//   · the top-bar pill (every view) — click it for the full card in a popover
//   · Control room, under NOW
//   · Settings › Plans & usage
'use strict';
(() => {
  const { h } = Z;
  const P = Z.Plan = { data: null, painters: new Set(), timer: 0, fast: 0, accounts: null };

  // ── accounts selector: constants ──
  // Contract type → colour class (plan.css) and label. "attention" is not a
  // type but an outline on top of it (no key, expired, needs validation).
  const CONTRACTS = {
    subscription: { label: 'Flat plan', cls: 'ct-sub' },
    payg: { label: 'Pay-as-you-go', cls: 'ct-payg' },
    free: { label: 'Free tier', cls: 'ct-free' },
  };
  const ACCOUNT_KINDS = ['subscription', 'api'];
  const ACTIVE_KEY = 'zorganic.plan.active';
  const CLAUDE_ID = 'claude-anthropic';
  const WINDOW_DAYS = 30;
  const ACCOUNTS_POLL_MS = 5 * 60e3;

  // ── formatting ──
  const tok = (n) => {
    n = Number(n || 0);
    if (n >= 1e9) return (n / 1e9).toFixed(2) + ' B';
    if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e8 ? 0 : 1) + ' M';
    if (n >= 1e3) return (n / 1e3).toFixed(n >= 1e5 ? 0 : 1) + ' k';
    return String(Math.round(n));
  };
  const dur = (s) => {
    s = Math.max(0, Math.round(s || 0));
    const d = Math.floor(s / 86400), hh = Math.floor(s % 86400 / 3600), m = Math.floor(s % 3600 / 60);
    if (d) return `${d} d ${hh} h`;
    if (hh) return `${hh} h ${String(m).padStart(2, '0')} min`;
    return `${m} min`;
  };
  const at = (unix) => new Date(unix * 1000).toLocaleString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
  const pctTxt = (p) => (p >= 10 || p === 0 ? Math.round(p) : p.toFixed(1)) + '%';
  P.fmt = { tok, dur, at, pctTxt };

  // reset countdowns tick locally between polls
  const leftNow = (l) => l.resets_at ? Math.max(0, l.resets_at - Date.now() / 1000) : null;
  const weekOf = (d) => (d.limits || []).find((l) => l.id === 'seven_day' && l.open);
  const sessOf = (d) => (d.limits || []).find((l) => l.id === 'five_hour');

  // ── data ──
  P.load = async function load(force) {
    try {
      P.data = await Z.api('/api/claude/plan' + (force ? '?refresh=1' : ''));
    } catch (e) {
      P.data = { ok: false, error: 'Zorganic core unreachable: ' + e.message };
    }
    // the core answers from its cache and refreshes in the background:
    // poll quickly while it is still asking Anthropic
    clearTimeout(P.fast);
    if (P.data.loading || P.data.refreshing) P.fast = setTimeout(() => P.load(false), 2500);
    P.paint();
    return P.data;
  };
  P.paint = function paint() {
    for (const fn of [...P.painters]) { try { if (fn() === false) P.painters.delete(fn); } catch (e) { console.error(e); } }
  };
  P.start = function start() {
    if (P.timer) return;
    P.load(false);
    P.timer = setInterval(() => P.load(false), 30e3);
    setInterval(P.paint, 20e3); // keep "resets in" honest between polls
  };

  // ── one limit row ──
  function row(l, d) {
    if (!l.open) {
      return h('div', { class: 'plan-row closed', 'data-c': 'ClaudePlan/Limit/' + l.id },
        h('div', { class: 'plan-row-head' }, h('strong', { text: l.label }), h('span', { class: 'plan-pct muted', text: 'not metered' })),
        h('div', { class: 'plan-bar idle', role: 'img', 'aria-label': `${l.label}: not metered right now` }),
        h('div', { class: 'plan-row-foot muted small', text: 'Anthropic reports no 5-hour session limit on your plan right now — only the weekly limit below can stop you.' }));
    }
    const left = leftNow(l);
    const sev = l.severity || 'normal';
    const bar = h('div', { class: 'plan-bar', role: 'meter', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(l.percent), 'aria-label': `${l.label}: ${pctTxt(l.percent)} used` },
      h('div', { class: 'plan-fill sev-' + sev }),
      h('div', { class: 'plan-mark warn' }), h('div', { class: 'plan-mark crit' }));
    bar.firstChild.style.transform = `scaleX(${Math.min(1, Math.max(0.005, l.percent / 100))})`;
    bar.children[1].style.left = (d.warning_at || 75) + '%';
    bar.children[2].style.left = (d.critical_at || 90) + '%';
    bar.children[1].title = `warning at ${d.warning_at || 75}%`;
    bar.children[2].title = `critical at ${d.critical_at || 90}%`;
    const foot = [];
    if (l.tokens != null) {
      const split = (l.by_source || []).filter((s) => s.tokens > 0).map((s) => `${s.name} ${tok(s.tokens)}`).join(' · ');
      foot.push(h('span', { title: `input + cache writes + output, counted on this machine since ${at(l.window_start)}; cache reads (${tok(l.tokens_cache_read)}) are cheap and listed apart` },
        h('strong', { text: tok(l.tokens) }), ' tokens used',
        h('span', { class: 'muted', text: ` on this machine${split ? ' (' + split + ')' : ''} · + ${tok(l.tokens_cache_read)} cache reads` })));
      if (l.tokens_left_est != null) foot.push(h('span', { class: 'plan-left' }, '≈ ', h('strong', { text: tok(l.tokens_left_est) }), ' left', h('span', { class: 'muted', text: ` of ≈ ${tok(l.tokens_limit_est)} (estimate)` })));
      else if (l.percent < 1) foot.push(h('span', { class: 'muted', text: 'too little used yet to estimate what is left' }));
    }
    return h('div', { class: 'plan-row sev-' + sev, 'data-c': 'ClaudePlan/Limit/' + l.id },
      h('div', { class: 'plan-row-head' },
        h('strong', { text: l.label }),
        h('span', { class: 'plan-pct', text: pctTxt(l.percent) + ' used' }),
        h('span', { class: 'grow' }),
        left != null ? h('span', { class: 'plan-reset', title: 'resets ' + at(l.resets_at) }, h('span', { class: 'wl', text: 'RESETS IN' }), ' ', h('strong', { class: 'mono', text: dur(left) }), h('span', { class: 'muted', text: ' · ' + at(l.resets_at) })) : null),
      bar,
      h('div', { class: 'plan-row-foot small' }, ...foot));
  }

  // ── the full card ──
  Z.planCard = function planCard(opts = {}) {
    const el = h('section', { class: 'panel plane plan-card' + (opts.flat ? ' flat' : '') + (opts.compact ? ' compact' : ''), 'data-c': 'Panel/ClaudePlan', 'aria-live': 'polite' });
    const refresh = h('button', { class: 'chip', type: 'button', text: '↻ Refresh usage', title: 'Ask Anthropic again now (otherwise every minute)', onclick: () => { refresh.disabled = true; P.load(true).finally(() => { refresh.disabled = false; }); } });
    const paint = () => {
      if (!el.isConnected && el.dataset.mounted) return false;
      const d = P.data;
      const headTitle = d && d.ok ? [h('span', { class: 'qtitle', text: d.plan }), d.multiplier ? h('span', { class: 'plan-mult', text: `Max ${d.multiplier}` }) : null] : [h('span', { class: 'qtitle', text: 'Claude plan' })];
      const head = h('div', { class: 'panel-head' }, h('h2', { class: 'qhead grow' }, h('span', { class: 'wl', text: 'HOW MUCH' }), ' ', ...headTitle), refresh);
      if (!d || !d.ok) {
        el.replaceChildren(head, h('div', { class: 'plan-msg ' + (d && d.loading ? 'muted' : 'st-border-warn'), text: d ? d.error : 'loading…' }));
        return;
      }
      // compact (Control room): open limits only; the rest folds into one line
      const shown = (d.limits || []).filter((l) => l.open || !opts.compact);
      const folded = (d.limits || []).filter((l) => !l.open && opts.compact).map((l) => `${l.label}: not metered`);
      const meta = [
        ...folded,
        (d.breakdown || []).filter((b) => b.percent_of_limit > 0).map((b) => `${b.name} ${pctTxt(b.percent_of_limit)} of the week`).join(' · '),
        `Extra usage ${d.extra_usage ? 'on' : 'off'}`,
        d.last_activity ? `last Claude Code message ${Z.ago(d.last_activity)}` : null,
        `checked ${new Date(d.checked * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}${d.refreshing ? ' · refreshing…' : ''}`,
      ].filter(Boolean);
      const staleNote = d.stale && opts.compact ? h('div', { class: 'plan-msg plan-stale st-border-warn small', title: d.warning || '' },
        h('strong', { class: 'warn-text', text: 'Not current · ' }), `numbers from ${new Date(d.checked * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}${d.retry_at ? ` · retry in ${dur(d.retry_at - Date.now() / 1000)}` : ''} · ${/rate/i.test(d.warning || '') ? 'Anthropic rate limit' : 'refresh failed'}`)
        : d.stale ? h('div', { class: 'plan-msg st-border-warn small' },
        h('strong', { class: 'warn-text', text: 'Not current · ' }),
        `${d.warning || 'refresh failed'} — showing the numbers from ${new Date(d.checked * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`,
        d.retry_at ? `; next try in ${dur(d.retry_at - Date.now() / 1000)}` : '') : null;
      el.replaceChildren(head, staleNote,
        h('div', { class: 'plan-rows' }, ...shown.map((l) => row(l, d))),
        h('div', { class: 'plan-meta muted small', text: meta.join(' · '), title: opts.compact ? d.source : null }),
        opts.compact ? null : h('div', { class: 'plan-src muted small', text: d.source }));
    };
    el.dataset.mounted = '';
    P.painters.add(paint);
    paint();
    if (!P.data || Date.now() / 1000 - (P.data.checked || 0) > 60) P.load(false);
    requestAnimationFrame(() => { el.dataset.mounted = '1'; });
    return el;
  };

  // ── accounts selector: pure helpers ──
  const contractOf = (e) => /free/i.test(e.plan || '') && !/pay|credit/i.test(e.plan || '') ? 'free'
    : e.kind === 'subscription' ? 'subscription' : 'payg';
  const attentionOf = (e, nowMs) => {
    if (e.key_present === false) return 'no key';
    const r = e.renews ? Date.parse(e.renews) : NaN;
    if (!isNaN(r) && r < nowMs) return 'expired';
    if (e.env && e.key_present == null) return 'needs validation';
    return '';
  };
  const tokens30d = (e, daily, day0) => !e.provider ? null : (daily || [])
    .filter((d) => d.day > day0 - WINDOW_DAYS && String(d.provider).includes(e.provider))
    .reduce((a, d) => a + (d.tokens || 0), 0);
  const money = (v) => v ? '$' + Number(v).toFixed(v >= 100 ? 0 : 2) : '—';
  // One row model per account: everything the popover and the pill show.
  const accountRows = (j, nowMs, kinds) => {
    const day0 = Math.floor(nowMs / 86400e3);
    const daily = (j && j.usage && j.usage.daily) || [];
    return ((j && j.entries) || []).filter((e) => kinds.includes(e.kind)).map((e) => ({
      id: e.id, name: e.name, plan: e.plan || '', kind: e.kind, url: e.url || '',
      contract: contractOf(e), attention: attentionOf(e, nowMs),
      tokens: tokens30d(e, daily, day0), cost: (e.usage && e.usage.cost) || 0, fee: e.cost_month || 0,
      renews: e.renews || '', key: e.env ? (e.key_present ? 'key set' : 'no key') : 'no key needed', env: e.env || '',
      last: e.usage && e.usage.last_seen,
    }));
  };
  P.activeId = () => localStorage.getItem(ACTIVE_KEY) || CLAUDE_ID;
  P.setActive = (id) => { localStorage.setItem(ACTIVE_KEY, id); P.paint(); };
  P.loadAccounts = async function loadAccounts() {
    try { P.accounts = await Z.api('/api/hub/accounts'); } catch (e) { P.accounts = { error: e.message, entries: [] }; }
    P.paint();
    return P.accounts;
  };
  P.accountRows = () => accountRows(P.accounts, Date.now(), ACCOUNT_KINDS);
  P.contracts = CONTRACTS;

  function accountRow(r, maxTok, active, onPick) {
    const c = CONTRACTS[r.contract];
    const bar = h('div', { class: 'acct-bar', role: 'img', 'aria-label': `${r.tokens == null ? 'no usage tracked' : tok(r.tokens) + ' tokens in ' + WINDOW_DAYS + ' days'}` }, h('div', { class: 'acct-fill' }));
    bar.firstChild.style.transform = `scaleX(${r.tokens && maxTok ? Math.max(0.01, r.tokens / maxTok) : 0})`;
    return h('button', {
      class: `acct-row ${c.cls}${r.attention ? ' attn' : ''}${active ? ' active' : ''}`, type: 'button', role: 'option',
      'aria-selected': active ? 'true' : 'false', 'data-c': 'ClaudePlan/Account/' + r.id,
      title: `${r.name} — ${c.label}${r.attention ? ' · ' + r.attention : ''}${r.env ? ' · ' + r.env : ''}. Click to show it in the top bar.`,
      onclick: (e) => { e.stopPropagation(); onPick(r.id); },
    },
      h('span', { class: 'acct-dot', 'aria-hidden': 'true' }),
      h('span', { class: 'acct-name' }, h('strong', { text: r.name }), h('span', { class: 'muted small', text: r.plan || c.label })),
      h('span', { class: 'acct-use' }, bar, h('span', { class: 'small mono', text: r.tokens == null ? 'not tracked' : tok(r.tokens) + ' · ' + WINDOW_DAYS + 'd' })),
      h('span', { class: 'acct-cost small mono', text: r.fee ? money(r.fee) + '/mo' : money(r.cost) }),
      h('span', { class: 'acct-renew small muted', text: r.renews ? '↻ ' + r.renews : '—' }),
      h('span', { class: 'acct-key small ' + (r.attention ? 'red-text' : 'muted'), text: r.attention || r.key }));
  }

  Z.accountsCard = function accountsCard(onPick) {
    const el = h('section', { class: 'panel plane acct-card', 'data-c': 'Panel/Accounts' });
    const paint = () => {
      if (!el.isConnected && el.dataset.mounted) return false;
      const rows = P.accountRows();
      const maxTok = Math.max(0, ...rows.map((r) => r.tokens || 0));
      const legend = h('div', { class: 'acct-legend small muted' },
        ...Object.values(CONTRACTS).map((c) => h('span', { class: c.cls }, h('span', { class: 'acct-dot' }), ' ' + c.label)),
        h('span', { class: 'attn-l' }, h('span', { class: 'acct-dot' }), ' needs attention'));
      el.replaceChildren(
        h('div', { class: 'panel-head' }, h('h2', { class: 'qhead grow' }, h('span', { class: 'wl', text: 'WHICH' }), ' ', h('span', { class: 'qtitle', text: `Subscriptions & APIs · ${rows.length}` })), legend),
        !P.accounts ? h('div', { class: 'plan-msg muted', text: 'loading…' })
          : P.accounts.error ? h('div', { class: 'plan-msg st-border-warn', text: P.accounts.error })
          : h('div', { class: 'acct-list', role: 'listbox', 'aria-label': 'Account shown in the top bar' },
            h('div', { class: 'acct-row acct-headrow small muted', 'aria-hidden': 'true' }, h('span'), h('span', { text: 'name · plan' }), h('span', { text: `tokens ${WINDOW_DAYS} d` }), h('span', { text: 'cost' }), h('span', { text: 'renews' }), h('span', { text: 'key' })),
            ...rows.map((r) => accountRow(r, maxTok, r.id === P.activeId(), onPick))));
    };
    el.dataset.mounted = '';
    P.painters.add(paint);
    paint();
    requestAnimationFrame(() => { el.dataset.mounted = '1'; });
    return el;
  };

  // ── the top-bar pill (every view) ──
  function mountPill() {
    const slot = Z.$('#plan-pill'); if (!slot) return;
    const btn = h('button', { class: 'plan-pill', type: 'button', 'aria-haspopup': 'dialog', 'aria-expanded': 'false' });
    let pop = null;
    // exit the way it entered, faster (motion.css .plan-pop.out)
    const close = () => {
      if (!pop) return;
      const p = pop; pop = null; btn.setAttribute('aria-expanded', 'false');
      p.classList.add('out');
      setTimeout(() => p.remove(), 130);
    };
    const openPop = () => {
      if (pop) { close(); return; }
      pop = h('div', { class: 'plan-pop', role: 'dialog', 'aria-label': 'Subscriptions, APIs and Claude plan usage' },
        Z.accountsCard((id) => { P.setActive(id); Z.track('reach', 'shell/plan-active/' + id); }),
        Z.planCard({ flat: true }));
      P.loadAccounts();
      slot.append(pop);
      btn.setAttribute('aria-expanded', 'true');
      Z.track('reach', 'shell/claude-plan');
    };
    btn.addEventListener('click', (e) => { e.stopPropagation(); openPop(); });
    document.addEventListener('click', (e) => { if (pop && !slot.contains(e.target)) close(); });
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') close(); });
    slot.replaceChildren(btn);
    P.painters.add(() => {
      const other = P.activeId() !== CLAUDE_ID && P.accountRows().find((r) => r.id === P.activeId());
      if (other) { paintOther(btn, other); return; }
      const d = P.data;
      if (!d || !d.ok) {
        btn.replaceChildren(h('span', { class: 'wlabel', text: 'CLAUDE' }), h('span', { class: 'plan-pill-v muted', text: d && !d.loading ? 'usage unavailable' : '…' }));
        btn.title = d ? d.error : 'loading Claude plan usage';
        btn.className = 'plan-pill' + (d && !d.loading ? ' warn' : '');
        return;
      }
      const w = weekOf(d), s = sessOf(d);
      const worst = (d.limits || []).filter((l) => l.open).reduce((a, l) => (l.percent > (a ? a.percent : -1) ? l : a), null);
      const mini = h('span', { class: 'plan-mini' }, h('span', { class: 'plan-mini-fill sev-' + ((worst && worst.severity) || 'normal') }));
      mini.firstChild.style.transform = `scaleX(${Math.min(1, worst ? worst.percent / 100 : 0)})`;
      const next = w ? leftNow(w) : null;
      btn.className = 'plan-pill sev-' + ((worst && worst.severity) || 'normal') + (d.stale ? ' warn' : '');
      btn.replaceChildren(
        h('span', { class: 'wlabel', text: 'CLAUDE · ' + String(d.plan).replace(/ plan$/i, '') }),
        h('span', { class: 'plan-pill-v' },
          s && s.open ? [h('span', { class: 'muted', text: '5h ' }), h('strong', { text: pctTxt(s.percent) }), h('span', { class: 'muted', text: ' · ' })] : null,
          h('span', { class: 'muted', text: 'week ' }), h('strong', { text: w ? pctTxt(w.percent) + ' used' : '—' }),
          mini,
          next != null ? h('span', { class: 'muted mono', text: '↻ ' + dur(next) }) : null));
      btn.title = (d.limits || []).map((l) => l.open ? `${l.label}: ${pctTxt(l.percent)} used, resets in ${dur(leftNow(l))} (${at(l.resets_at)})${l.tokens_left_est != null ? ` · ≈ ${tok(l.tokens_left_est)} tokens left (estimate)` : ''}` : `${l.label}: not metered right now`).join('\n') + (d.stale ? `\nNot current: ${d.warning}` : '') + '\nClick for details.';
    });
  }

  // pill for a non-Claude account: tokens over the window + contract colour
  function paintOther(btn, r) {
    const c = CONTRACTS[r.contract];
    const maxTok = Math.max(1, ...P.accountRows().map((x) => x.tokens || 0));
    const mini = h('span', { class: 'plan-mini' }, h('span', { class: 'plan-mini-fill acct-fill' }));
    mini.firstChild.style.transform = `scaleX(${Math.min(1, (r.tokens || 0) / maxTok)})`;
    btn.className = `plan-pill acct-pill ${c.cls}${r.attention ? ' attn' : ''}`;
    btn.replaceChildren(
      h('span', { class: 'wlabel' }, h('span', { class: 'acct-dot' }), ' ' + (r.name + (r.plan ? ' · ' + r.plan : '')).toUpperCase()),
      h('span', { class: 'plan-pill-v' },
        h('strong', { text: r.tokens == null ? '—' : tok(r.tokens) }), h('span', { class: 'muted', text: ` tok · ${WINDOW_DAYS}d` }), mini,
        h('span', { class: r.attention ? 'red-text' : 'muted', text: r.attention || (r.fee ? money(r.fee) + '/mo' : money(r.cost)) })));
    btn.title = `${r.name} — ${c.label}${r.attention ? ' · ' + r.attention : ''}. Click to switch account (Claude stays the default).`;
  }

  function boot() { P.loadAccounts(); setInterval(P.loadAccounts, ACCOUNTS_POLL_MS); }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => { mountPill(); P.start(); boot(); });
  else { mountPill(); P.start(); boot(); }
})();
