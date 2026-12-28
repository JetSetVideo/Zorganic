// Z.ChipEditor — a prompt box where references are small inline chips
// (Cursor-style @-mentions). The host is contenteditable; each chip is a
// contenteditable=false <span>. Hovering a chip shows a floating card with
// every detail; Backspace removes the chip before the caret; clicking a chip
// calls opts.onChipClick(chip). getText() returns the text with @[label]
// tokens where the chips sit, so the agent sees what refers to what.
//
//   const ed = Z.ChipEditor(host, { placeholder, onChange, onRemove, onChipClick, onSubmit, card })
//   ed.addChip({ id, label, kind: 'element'|'note'|'capture'|'file', detail: {...} })
//   ed.updateChip(id, patch) · ed.removeChip(id) · ed.hasChip(id)
//   ed.getText() · ed.getChips() · ed.clear() · ed.focus() · ed.el
'use strict';
(() => {
  const { h } = Z;
  const ICON = { element: '⌖', note: '✎', capture: '🖼', file: '📄' };
  const STYLE_SHOW = ['display', 'position', 'width', 'height', 'color', 'background-color', 'font-size', 'font-weight', 'padding', 'margin', 'border-radius', 'z-index'];

  // The hover card: one per page, reused by every editor.
  let card = null, cardFor = null;
  const cardEl = () => card || (card = h('div', { class: 'pchip-card hidden', role: 'tooltip', 'data-c': 'Studio/ChipCard' }));
  function hideCard() { if (card) card.classList.add('hidden'); cardFor = null; }
  function showCard(chipEl, kids) {
    const c = cardEl(); if (!c.isConnected) document.body.append(c);
    c.replaceChildren(...kids); c.classList.remove('hidden');
    const r = chipEl.getBoundingClientRect(), cw = Math.min(360, innerWidth - 16);
    c.style.maxWidth = cw + 'px';
    const ch = c.getBoundingClientRect().height;
    const left = Math.max(8, Math.min(innerWidth - cw - 8, r.left));
    const top = r.top - ch - 8 > 8 ? r.top - ch - 8 : r.bottom + 8;
    c.style.left = left + 'px'; c.style.top = Math.min(innerHeight - ch - 8, top) + 'px';
    cardFor = chipEl;
  }
  addEventListener('scroll', hideCard, true);

  const row = (label, value, cls = '') => value == null || value === '' ? null
    : h('div', { class: 'pc-row' }, h('span', { class: 'wl', text: label }), h('span', { class: 'pc-v ' + cls, text: String(value) }));

  // Default card bodies per kind (opts.card(chip) can override / extend).
  function defaultCard(chip) {
    const d = chip.detail || {};
    const head = h('div', { class: 'pc-head' }, h('span', { class: 'pchip-ico', text: ICON[chip.kind] || '•' }), h('strong', { text: chip.label }), h('span', { class: 'grow' }), h('span', { class: 'wl', text: chip.kind }));
    if (chip.kind === 'element') {
      const st = d.styles || {};
      return [head,
        row('WHERE', d.selector, 'mono'),
        row('WHAT', `<${d.tag || '?'}>${d.id ? ' #' + d.id : ''}${(d.classes || []).length ? ' .' + d.classes.join(' .') : ''}`, 'mono'),
        row('CHAIN', (d.components || []).length ? d.components.join(' ‹ ') : null),
        row('RECT', d.rect ? `x ${d.rect[0]} · y ${d.rect[1]} · ${d.rect[2]}×${d.rect[3]} px` : null, 'mono'),
        d.canvas ? row('CANVAS', `${d.canvas.width}×${d.canvas.height} @ ${d.canvas.local.join(',')}`, 'mono') : null,
        d.pick ? row('PICK', JSON.stringify(d.pick).slice(0, 160), 'mono') : null,
        row('TEXT', d.text ? '“' + d.text.slice(0, 160) + '”' : null),
        (d.ancestors || []).length ? row('INSIDE', d.ancestors.join(' ‹ '), 'mono') : null,
        Object.keys(st).length ? h('div', { class: 'pc-styles mono' }, ...STYLE_SHOW.filter((k) => st[k] && st[k] !== 'normal' && st[k] !== 'auto' && st[k] !== 'none').map((k) => h('div', {}, h('span', { class: 'pc-k', text: k + ': ' }), h('span', { text: st[k] })))) : null,
        d.stale ? h('div', { class: 'pc-warn small', text: 'The preview reloaded since this pick — its pin is gone.' }) : h('div', { class: 'muted small', text: `pin ${d.n || '?'} · click to highlight it in the preview` })];
    }
    if (chip.kind === 'note') {
      return [head, h('div', { class: 'pc-note', text: d.text || '(empty note — type on the picture)' }),
        row('WHERE', d.capture ? `marker ${d.n} on capture ${d.capture}` : null), h('div', { class: 'muted small', text: 'click to show the marker' })];
    }
    if (chip.kind === 'capture') {
      return [head, d.src ? h('img', { class: 'pc-thumb', src: d.src, alt: 'capture ' + chip.label }) : null,
        row('WHEN', d.at), row('WHERE', d.url, 'mono'), row('SIZE', d.size, 'mono'),
        d.partial ? h('div', { class: 'pc-warn small', text: 'browser-mode capture: canvases and images only' }) : null,
        h('div', { class: 'muted small', text: 'click to open its tab' })];
    }
    return [head, row('WHERE', d.path, 'mono'), row('WHAT', d.text)];
  }

  Z.ChipEditor = function ChipEditor(host, opts = {}) {
    const o = Object.assign({ placeholder: '', onChange() {}, onRemove() {}, onChipClick() {}, onSubmit: null, card: null }, opts);
    const chips = new Map(); // id → { chip, el }
    let saved = null; // last caret range inside the host
    host.classList.add('chip-ed');
    host.setAttribute('contenteditable', 'true');
    host.setAttribute('role', 'textbox');
    host.setAttribute('aria-multiline', 'true');
    host.setAttribute('spellcheck', 'true');
    host.dataset.placeholder = o.placeholder;
    if (o.label) host.setAttribute('aria-label', o.label);

    const inHost = (n) => n && (n === host || host.contains(n));
    const save = () => { const s = getSelection(); if (s.rangeCount && inHost(s.getRangeAt(0).startContainer)) saved = s.getRangeAt(0).cloneRange(); };
    document.addEventListener('selectionchange', () => { if (document.activeElement === host) save(); });
    const empty = () => host.classList.toggle('is-empty', !host.textContent.trim() && !host.querySelector('.pchip'));

    function chipEl(chip) {
      const x = h('button', { class: 'pchip-x', type: 'button', tabindex: '-1', title: 'remove from the prompt', 'aria-label': 'remove ' + chip.label, text: '×' });
      const el = h('span', { class: 'pchip k-' + chip.kind, contenteditable: 'false', 'data-chip-id': chip.id, 'data-kind': chip.kind, tabindex: '-1', role: 'button', 'aria-label': `${chip.kind} ${chip.label}` },
        h('span', { class: 'pchip-ico', text: ICON[chip.kind] || '•' }),
        chip.badge != null ? h('span', { class: 'pchip-n', text: String(chip.badge) }) : null,
        h('span', { class: 'pchip-lbl', text: chip.label }), chip.sum ? h('span', { class: 'pchip-sum', text: chip.sum }) : null, x);
      x.addEventListener('mousedown', (e) => e.preventDefault());
      x.addEventListener('click', (e) => { e.stopPropagation(); api.removeChip(chip.id); });
      el.addEventListener('mousedown', (e) => e.preventDefault()); // keep the caret where it was
      el.addEventListener('click', () => { const c = chips.get(chip.id); if (c) o.onChipClick(c.chip); });
      el.addEventListener('mouseenter', () => { const c = chips.get(chip.id); if (c) showCard(el, (o.card && o.card(c.chip)) || defaultCard(c.chip)); });
      el.addEventListener('mouseleave', hideCard);
      return el;
    }

    // Keep the map in sync with the DOM (cut, select-all + delete, undo…).
    const mo = new MutationObserver(() => {
      for (const [id, c] of [...chips]) if (!host.contains(c.el)) { chips.delete(id); if (cardFor === c.el) hideCard(); o.onRemove(c.chip); }
      empty(); o.onChange();
    });
    mo.observe(host, { childList: true, subtree: true, characterData: true });

    // The node right before / after a collapsed caret, skipping empty text.
    function neighbour(back) {
      const s = getSelection(); if (!s.rangeCount || !s.isCollapsed) return null;
      let n = s.anchorNode, off = s.anchorOffset;
      if (n.nodeType === 3) {
        if (back ? off > 0 && n.data.slice(0, off).replace(/\u200b/g, '') !== '' : off < n.data.length) return null;
        n = back ? n.previousSibling : n.nextSibling;
      } else n = n.childNodes[back ? off - 1 : off];
      while (n && n.nodeType === 3 && !n.data.replace(/\u200b/g, '')) n = back ? n.previousSibling : n.nextSibling;
      return n && n.nodeType === 1 && n.classList.contains('pchip') ? n : null;
    }
    host.addEventListener('keydown', (e) => {
      if ((e.key === 'Backspace' || e.key === 'Delete') && !e.metaKey && !e.altKey) {
        const n = neighbour(e.key === 'Backspace');
        if (n) { e.preventDefault(); api.removeChip(n.dataset.chipId); }
      } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && o.onSubmit) { e.preventDefault(); o.onSubmit(); }
      else if (e.key === 'Escape') host.blur();
    });
    host.addEventListener('paste', (e) => { // plain text only
      e.preventDefault();
      const t = (e.clipboardData || window.clipboardData).getData('text/plain');
      const s = getSelection(); if (!s.rangeCount) return;
      const r = s.getRangeAt(0); r.deleteContents(); const tn = document.createTextNode(t); r.insertNode(tn);
      r.setStartAfter(tn); r.collapse(true); s.removeAllRanges(); s.addRange(r); save();
    });
    // Copy / cut: the browser drops the chips (they are not text), which left
    // holes in the pasted sentence. Write them as @[name] plus their details.
    const onCopy = (e) => {
      const s = getSelection(); if (!s.rangeCount || s.isCollapsed || !inHost(s.anchorNode)) return;
      const box = h('div'); box.append(s.getRangeAt(0).cloneContents());
      const picked = [...box.querySelectorAll('.pchip')].map((el) => chips.get(el.dataset.chipId)).filter(Boolean).map((c) => c.chip);
      if (!picked.length) return;
      e.preventDefault();
      const about = o.describe ? picked.map(o.describe).filter(Boolean) : [];
      e.clipboardData.setData('text/plain', textOf(box) + (about.length ? '\n\nTargets:\n' + about.join('\n') : ''));
      if (e.type === 'cut') s.deleteFromDocument();
    };
    host.addEventListener('copy', onCopy); host.addEventListener('cut', onCopy);
    host.addEventListener('drop', (e) => e.preventDefault());
    host.addEventListener('blur', () => { save(); hideCard(); });

    /** Plain text of a node of the editor, chips written as @[label]. */
    function textOf(root) {
      let out = '';
      const walk = (n) => {
        for (const k of n.childNodes) {
          if (k.nodeType === 3) out += k.data.replace(/\u00a0/g, ' ').replace(/\u200b/g, '');
          else if (k.nodeType !== 1) continue;
          else if (k.classList.contains('pchip')) { const c = chips.get(k.dataset.chipId); if (c) out += `@[${c.chip.label}]`; }
          else if (k.nodeName === 'BR') out += '\n';
          else { if ((k.nodeName === 'DIV' || k.nodeName === 'P') && out && !out.endsWith('\n')) out += '\n'; walk(k); }
        }
      };
      walk(root);
      return out.replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
    }

    function insertAtCaret(node) {
      const sp = document.createTextNode('\u00a0');
      let r = saved && inHost(saved.startContainer) && host.isConnected ? saved : null;
      if (r) {
        r = r.cloneRange(); r.collapse(false);
        r.insertNode(sp); r.insertNode(node);
      } else {
        // trim a trailing <br> left by the browser, then append
        if (host.lastChild && host.lastChild.nodeName === 'BR') host.lastChild.remove();
        host.append(node, sp);
      }
      const after = document.createRange(); after.setStartAfter(sp); after.collapse(true); saved = after;
      if (document.activeElement === host) { const s = getSelection(); s.removeAllRanges(); s.addRange(after); }
    }

    const api = {
      el: host,
      addChip(chip) {
        const c = Object.assign({ kind: 'file', detail: {} }, chip);
        const have = chips.get(c.id);
        if (have) { api.updateChip(c.id, c); have.el.classList.remove('flash'); void have.el.offsetWidth; have.el.classList.add('flash'); return have.el; }
        const el = chipEl(c); chips.set(c.id, { chip: c, el });
        insertAtCaret(el); empty(); o.onChange();
        return el;
      },
      updateChip(id, patch) {
        const c = chips.get(id); if (!c) return;
        Object.assign(c.chip, patch);
        const l = c.el.querySelector('.pchip-lbl'); if (l) l.textContent = c.chip.label;
        const sm = c.el.querySelector('.pchip-sum'); if (sm) sm.textContent = c.chip.sum || '';
        const b = c.el.querySelector('.pchip-n'); if (b && c.chip.badge != null) b.textContent = String(c.chip.badge);
        c.el.classList.toggle('stale', !!(c.chip.detail && c.chip.detail.stale));
        if (cardFor === c.el) showCard(c.el, (o.card && o.card(c.chip)) || defaultCard(c.chip));
      },
      removeChip(id) { const c = chips.get(id); if (!c) return; const nx = c.el.nextSibling; if (nx && nx.nodeType === 3 && nx.data === '\u00a0') nx.remove(); c.el.remove(); /* the observer fires onRemove */ },
      hasChip: (id) => chips.has(id),
      chip: (id) => (chips.get(id) || {}).chip,
      getChips: () => [...host.querySelectorAll('.pchip')].map((el) => chips.get(el.dataset.chipId)).filter(Boolean).map((c) => c.chip),
      getText: () => textOf(host),
      insertText(t) { api.focus(); document.execCommand('insertText', false, t); save(); },
      setText(t) { host.replaceChildren(document.createTextNode(t || '')); saved = null; },
      clear() { host.replaceChildren(); saved = null; empty(); },
      focus() {
        host.focus();
        const s = getSelection(); s.removeAllRanges();
        if (saved && inHost(saved.startContainer)) s.addRange(saved);
        else { const r = document.createRange(); r.selectNodeContents(host); r.collapse(false); s.addRange(r); }
      },
      destroy() { mo.disconnect(); hideCard(); },
    };
    empty();
    return api;
  };
  Z.ChipEditor.hideCard = hideCard;
  Z.ChipEditor.ICON = ICON;
})();
