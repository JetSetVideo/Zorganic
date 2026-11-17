// Z.SceneWidget — one native view (Globe, Circles, List, Team spheres, native
// Calendar/Orders/Channel…) drawn by the Rust software renderer and streamed
// into any panel as raw RGBA frames. Mouse, trackpad and keys go back to the
// same core: one app, one state, many windows onto it.
//
//   const w = new Z.SceneWidget(host, { wid: 'files', view: 'globe', tab: '', interactive: true, fps: 'auto' });
//   w.setView('circles'); w.send({ t: 'back' }); w.refresh(); w.fullscreen(true); w.destroy();
//
// Options
//   wid          widget id; the core keeps one framebuffer per wid (max 8, [A-Za-z0-9-], ≤ 24 chars)
//   view         globe | circles | carousel | list | grid | sets | team | notes ('' = whatever the core shows)
//   tab          calendar | orders | channel (Team view only)
//   interactive  forward pointer / wheel / keys (default true)
//   fps          'auto' (redraw every frame while the core animates), a number (cap), or 0 (redraw on input only)
//   idleMs       background refresh while idle and visible (default 4000; 0 = never)
//   label        header text (default: the view's name)
//   fullscreen   show the ⤢ toggle (default true)
//
// Cost rules: one request in flight per widget; nothing is fetched while the
// widget is off-screen or the tab is hidden; when several widgets are visible,
// only the one touched last animates at full rate (others ≤ 2 fps).
'use strict';
(() => {
  const { h } = Z;
  const NAMES = { globe: 'Globe', circles: 'Circles', rings: 'Circles', carousel: 'Carousel', list: 'List', grid: 'Grid', sets: 'Sets', team: 'Team spheres', notes: 'Notes', results: 'Results' };
  const TABS = { calendar: 'Calendar', orders: 'Orders', channel: 'Channel' };
  const NAMED_KEYS = ['Enter', 'Backspace', 'Delete', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown', 'Escape', 'Tab'];
  const BROWSER_KEEPS = ['c', 'v', 'q', 'r', 'w', 't', 'l']; // ⌘/ctrl+these stay with the browser
  const live = new Set();
  let active = null; // the widget the user touched last animates at full rate

  const cleanWid = (s) => String(s || 'main').replace(/[^A-Za-z0-9-]/g, '').slice(0, 24) || 'main';
  const mods = (e) => ({ cmd: e.metaKey, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey });

  class SceneWidget {
    constructor(host, opts = {}) {
      this.o = Object.assign({ wid: 'main', view: '', tab: '', interactive: true, fps: 'auto', idleMs: 4000, label: null, fullscreen: true }, opts);
      this.host = host;
      this.wid = cleanWid(this.o.wid);
      this.view = this.o.view || '';
      this.tab = this.o.tab || '';
      this.queue = [];
      this.busy = false; this.want = false; this.anim = false; this.dead = false;
      this.framed = false;   // the core needs one frame before it accepts input for this wid
      this.visible = true; this.connectedOnce = false; this.full = false;
      this.drag = false; this.clicks = 0; this.lastDown = 0; this.lastXY = { x: -99, y: -99 };
      this.timer = 0; this.raf = 0; this.ms = 0; this.size = '';
      this.docListeners = [];
      this.build();
      if (this.o.interactive) this.bind();
      this.observe();
      live.add(this);
      Z.track('reach', `scene/${this.wid}/${this.view || 'current'}`);
      this.request();
    }

    // ───────────── DOM ─────────────
    build() {
      this.nameEl = h('span', { class: 'sw-name' });
      this.metaEl = h('span', { class: 'sw-meta mono', text: 'connecting…' });
      this.fsBtn = this.o.fullscreen ? h('button', { class: 'chip sw-fs', type: 'button', 'aria-pressed': 'false', title: 'Expand over the main area (Esc closes)', text: '⤢ Fullscreen', onclick: () => this.fullscreen() }) : null;
      this.head = h('div', { class: 'sw-head', 'data-no-pan': '' }, h('span', { class: 'wl', text: 'NATIVE' }), this.nameEl, this.metaEl, h('span', { class: 'grow' }), this.fsBtn);
      this.canvas = h('canvas', { class: 'scene' + (this.o.interactive ? ' interactive' : ''), tabindex: this.o.interactive ? 0 : -1, 'data-own-wheel': '', 'data-c': 'Scene/Canvas' });
      this.root = h('div', { class: 'scene-widget well', 'data-c': 'Scene/' + this.wid, 'data-wid': this.wid }, this.head, h('div', { class: 'sw-stage' }, this.canvas));
      this.ctx = this.canvas.getContext('2d');
      this.label();
      this.host.append(this.root);
    }
    label() {
      const name = this.o.label || ((NAMES[this.view] || (this.view ? this.view : 'Current view')) + (this.tab ? ' · ' + (TABS[this.tab] || this.tab) : ''));
      this.nameEl.textContent = name;
      this.canvas.setAttribute('aria-label', `Native ${name} view${this.o.interactive ? ' — click, drag, scroll and type as in the native app; Shift+Tab leaves' : ''}`);
      this.root.dataset.view = this.view || 'current';
    }

    // ───────────── public API ─────────────
    setView(view, tab) {
      if (view !== undefined) this.view = view || '';
      if (tab !== undefined) this.tab = tab || '';
      this.label();
      Z.track('reach', `scene/${this.wid}/${this.view || 'current'}`);
      this.request();
    }
    /** Queue one op or a list of ops for the core (same vocabulary as the native input script). */
    send(ops) { for (const op of [].concat(ops)) this.push(op); this.request(); }
    refresh() { this.request(); }
    fullscreen(force) {
      const on = force === undefined ? !this.full : !!force;
      if (on === this.full || this.dead) return;
      this.full = on;
      if (on) {
        this.placeholder = document.createComment('scene-widget ' + this.wid);
        this.root.replaceWith(this.placeholder);
        document.body.append(this.root);
        this.root.classList.add('sw-full');
        this.onEsc = (e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); this.fullscreen(false); } };
        document.addEventListener('keydown', this.onEsc, true);
        this.canvas.focus({ preventScroll: true });
        Z.track('reach', `scene/${this.wid}/fullscreen`);
      } else {
        document.removeEventListener('keydown', this.onEsc, true);
        this.root.classList.remove('sw-full');
        if (this.placeholder && this.placeholder.isConnected) this.placeholder.replaceWith(this.root); else this.root.remove();
        this.placeholder = null;
      }
      if (this.fsBtn) { this.fsBtn.textContent = on ? '✕ Close · Esc' : '⤢ Fullscreen'; this.fsBtn.setAttribute('aria-pressed', String(on)); }
      active = this;
      this.request();
    }
    destroy() {
      if (this.dead) return;
      if (this.full) this.fullscreen(false);
      this.dead = true;
      clearTimeout(this.timer); cancelAnimationFrame(this.raf);
      if (this.ro) this.ro.disconnect();
      if (this.io) this.io.disconnect();
      for (const [t, f, c] of this.docListeners) document.removeEventListener(t, f, c);
      this.docListeners = [];
      this.root.remove();
      live.delete(this);
      if (active === this) active = null;
    }

    // ───────────── input ─────────────
    push(op) {
      const last = this.queue[this.queue.length - 1];
      // coalesce pointer motion and wheel so a fast trackpad never floods the core
      if (last && (op.t === 'move' || op.t === 'drag') && last.t === op.t) { this.queue[this.queue.length - 1] = op; return; }
      if (last && op.t === 'scroll' && last.t === 'scroll' && last.cmd === op.cmd && last.ctrl === op.ctrl && last.shift === op.shift && last.alt === op.alt) { last.dx += op.dx; last.dy += op.dy; return; }
      if (this.queue.length >= 200) this.queue.shift();
      this.queue.push(op);
    }
    bind() {
      const c = this.canvas;
      // map client px → the point space of the last frame (the canvas may be
      // displayed at another size: clamped minimums, CSS not landed yet…)
      const xy = (e) => {
        const r = c.getBoundingClientRect(), s = this.s || 1;
        const kx = c.width && r.width ? (c.width / s) / r.width : 1, ky = c.height && r.height ? (c.height / s) / r.height : 1;
        return { x: Math.round((e.clientX - r.left) * kx * 10) / 10, y: Math.round((e.clientY - r.top) * ky * 10) / 10 };
      };
      const input = (op) => { active = this; this.send(op); };
      c.addEventListener('pointerdown', (e) => {
        c.focus({ preventScroll: true });
        if (e.button === 3) { e.preventDefault(); input({ t: 'back' }); return; }
        if (e.button !== 0) return;
        try { c.setPointerCapture(e.pointerId); } catch (err) { /* pointer already gone */ }
        const p = xy(e), now = performance.now();
        // count clicks ourselves: pointerdown.detail is 0 in some engines
        this.clicks = now - this.lastDown < 450 && Math.hypot(p.x - this.lastXY.x, p.y - this.lastXY.y) < 6 ? this.clicks + 1 : 1;
        this.lastDown = now; this.lastXY = p; this.drag = true;
        input(Object.assign({ t: 'down', clicks: this.clicks }, p, mods(e)));
      });
      c.addEventListener('pointermove', (e) => input(Object.assign({ t: this.drag ? 'drag' : 'move' }, xy(e))));
      const up = (e) => { if (!this.drag) return; this.drag = false; input(Object.assign({ t: 'up' }, xy(e))); };
      c.addEventListener('pointerup', up);
      c.addEventListener('pointercancel', up);
      // the mouse "back" button must not navigate the browser away
      c.addEventListener('mouseup', (e) => { if (e.button === 3 || e.button === 4) e.preventDefault(); });
      c.addEventListener('contextmenu', (e) => e.preventDefault());
      c.addEventListener('wheel', (e) => {
        e.preventDefault();
        const k = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1;
        input(Object.assign({ t: 'scroll', dx: -e.deltaX * k, dy: -e.deltaY * k }, mods(e)));
      }, { passive: false });
      c.addEventListener('keydown', (e) => {
        if (e.key === 'Tab' && e.shiftKey) return; // let focus leave the canvas
        if (e.metaKey || e.ctrlKey) {
          if (e.key.length === 1 && !BROWSER_KEEPS.includes(e.key.toLowerCase())) { e.preventDefault(); input(Object.assign({ t: 'shortcut', c: e.key.toLowerCase() }, mods(e))); }
          return;
        }
        if (NAMED_KEYS.includes(e.key)) { e.preventDefault(); input(Object.assign({ t: 'key', key: e.key }, mods(e))); }
        else if (e.key.length === 1) { e.preventDefault(); input({ t: 'text', s: e.key }); }
      });
    }

    // ───────────── visibility ─────────────
    observe() {
      this.ro = new ResizeObserver(() => this.request());
      this.ro.observe(this.canvas);
      this.io = new IntersectionObserver((ents) => { for (const en of ents) this.visible = en.isIntersecting; if (this.visible) this.request(); });
      this.io.observe(this.root);
      const vis = () => { if (!document.hidden) this.request(); };
      document.addEventListener('visibilitychange', vis);
      this.docListeners.push(['visibilitychange', vis, false]);
    }
    canRender() {
      if (this.dead) return false;
      if (this.root.isConnected) this.connectedOnce = true;
      // the view that owned us was replaced: clean up instead of leaking a poller
      if (this.connectedOnce && (!this.root.isConnected || (this.full && this.placeholder && !this.placeholder.isConnected))) { this.destroy(); return false; }
      return this.root.isConnected && this.visible && !document.hidden;
    }
    lead() {
      if (active === this) return true;
      let n = 0; for (const w of live) if (w.visible && w.root.isConnected) n++;
      return n <= 1;
    }

    // ───────────── frame loop ─────────────
    request() {
      if (this.dead) return;
      if (this.busy) { this.want = true; return; }
      clearTimeout(this.timer); cancelAnimationFrame(this.raf);
      if (!this.canRender()) { this.want = true; return; }
      this.want = false;
      this.busy = true;
      this.tick().finally(() => { this.busy = false; this.schedule(); });
    }
    schedule() {
      if (this.dead) return;
      if (this.err) { this.timer = setTimeout(() => this.request(), 3000); return; }
      if (this.want || this.queue.length) { this.raf = requestAnimationFrame(() => this.request()); return; }
      const fps = this.o.fps;
      if (this.anim && fps !== 0) {
        const lead = this.lead();
        if (fps === 'auto' && lead) { this.raf = requestAnimationFrame(() => this.request()); return; }
        const cap = typeof fps === 'number' && fps > 0 ? 1000 / fps : 0;
        this.timer = setTimeout(() => this.request(), Math.max(cap, lead ? 0 : 500));
        return;
      }
      if (this.o.idleMs > 0) this.timer = setTimeout(() => this.request(), this.o.idleMs);
    }
    params(w, hh, s) {
      const q = new URLSearchParams({ wid: this.wid, w: String(w), h: String(hh), s: String(s) });
      if (this.view) q.set('view', this.view);
      if (this.tab) q.set('tab', this.tab);
      return q.toString();
    }
    async tick() {
      const r = this.canvas.getBoundingClientRect();
      if (r.width < 2 || r.height < 2) return; // collapsed: wait for the ResizeObserver
      const s = Math.min(2, Math.max(1, devicePixelRatio || 1));
      // Guard against a feedback loop: if the canvas is laid out at its
      // intrinsic pixel size (no definite CSS height), do not ask for a
      // bigger frame each time — keep the size we already have.
      let cw = r.width, ch = r.height;
      if (s > 1 && this.canvas.width && Math.abs(cw - this.canvas.width) < 2) cw = this.canvas.width / s;
      if (s > 1 && this.canvas.height && Math.abs(ch - this.canvas.height) < 2) ch = this.canvas.height / s;
      const w = Math.max(160, Math.round(cw)), hh = Math.max(120, Math.round(ch));
      this.s = s;
      try {
        if (this.queue.length && this.framed) {
          const ops = this.queue.splice(0, 200);
          try {
            // raw fetch, not Z.api: Z.api records telemetry per call, and input flows at frame rate
            const ir = await fetch('/api/scene/input', { method: 'POST', headers: { 'X-Zorganic-Token': Z.token, 'Content-Type': 'application/json' }, body: JSON.stringify({ wid: this.wid, view: this.view || undefined, tab: this.tab || undefined, ops }) });
            const res = await ir.json().catch(() => ({}));
            if (!ir.ok) throw new Error((res && res.error) || 'input HTTP ' + ir.status);
            if (res && res.copy) { try { await navigator.clipboard.writeText(res.copy); Z.status('copied', 'ok'); } catch (e) { /* clipboard blocked */ } }
          } catch (e) {
            if (/frame first/.test(e.message)) { this.framed = false; this.queue.unshift(...ops); } else throw e;
          }
        }
        if (this.dead) return;
        const t0 = performance.now();
        const res = await fetch('/api/scene/frame?' + this.params(w, hh, s), { headers: { 'X-Zorganic-Token': Z.token } });
        if (!res.ok) throw new Error('frame HTTP ' + res.status);
        const buf = await res.arrayBuffer();
        if (this.dead) return;
        const [pw, ph] = (res.headers.get('X-Scene-Size') || '0x0').split('x').map(Number);
        this.anim = res.headers.get('X-Scene-Animating') === '1';
        if (pw && ph && buf.byteLength === pw * ph * 4) {
          if (this.canvas.width !== pw || this.canvas.height !== ph) { this.canvas.width = pw; this.canvas.height = ph; }
          this.ctx.putImageData(new ImageData(new Uint8ClampedArray(buf), pw, ph), 0, 0);
          this.framed = true;
        }
        this.ms = performance.now() - t0;
        // sampled: at 60 fps a per-frame record would outrun the telemetry flush
        if ((this.frames = (this.frames || 0) + 1) % 50 === 1) Z.track('api', '/api/scene/frame', this.wid, this.ms);
        this.err = null;
        this.root.classList.remove('sw-err');
        this.root.classList.toggle('sw-anim', this.anim);
        this.metaEl.textContent = `${pw}×${ph} · ${this.ms.toFixed(0)} ms${this.anim ? ' · animating' : ''}`;
      } catch (e) {
        this.err = e;
        this.root.classList.add('sw-err');
        this.metaEl.textContent = 'native view unavailable — ' + e.message + ' · retrying';
      }
    }
  }

  SceneWidget.all = live;
  /** Destroy every widget (or those whose wid starts with `prefix`). */
  SceneWidget.destroyAll = (prefix = '') => { for (const w of [...live]) if (w.wid.startsWith(prefix)) w.destroy(); };
  SceneWidget.views = Object.assign({}, NAMES);
  Z.SceneWidget = SceneWidget;
})();
