//! The core event loop: NSApplication without `[NSApp run]`.
//!
//! We own the loop so its cost is explicit: block in `nextEventMatchingMask`
//! until either input arrives or `App::next_wake` elapses (caret blink,
//! toast expiry), translate events, and repaint only when `App::dirty`.
//! Idle CPU is therefore ~0%. Painting happens in the view's `drawRect:`
//! (also invoked by AppKit during live resize) by blitting our framebuffer.
//!
//! A custom NSView subclass ("MaxnagerView") is registered at runtime and
//! adopts NSTextInputClient so dead keys and IMEs work (é, ñ, 日本語).

use super::ffi::*;
use super::gfx::Gfx;
use crate::app::{App, Effect, Key, Mods};
use crate::png;
use crate::render;
use crate::script::ScriptOp;
use crate::sysinfo::DisplaySpec;
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::time::Instant;

pub struct GuiOptions {
    pub script: Vec<ScriptOp>,
    pub snapshot: Option<PathBuf>,
    pub exit_after_ms: Option<u64>,
}

struct Runtime {
    app: App,
    gfx: Gfx,
    window: Id,
    view: Id,
    start: Instant,
    quit: bool,
    opts: GuiOptions,
    script_done: bool,
    ibeam: bool,
    marked: bool,
    clipboard: String,
}

thread_local! {
    static RT: RefCell<Option<Runtime>> = const { RefCell::new(None) };
}

/// Borrow the runtime if nobody else holds it (AppKit re-enters us).
fn with_rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> Option<R> {
    RT.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let rt = guard.as_mut()?;
        Some(f(rt))
    })
}

const EV_LEFT_DOWN: u64 = 1;
const EV_LEFT_UP: u64 = 2;
const EV_MOUSE_MOVED: u64 = 5;
const EV_OTHER_DOWN: u64 = 25;
const EV_LEFT_DRAGGED: u64 = 6;
const EV_KEY_DOWN: u64 = 10;
const EV_SCROLL: u64 = 22;

enum Disposition {
    Forward,
    Consumed,
    Interpret,
}

fn map_key(code: u16) -> Option<Key> {
    Some(match code {
        36 | 76 => Key::Enter,
        51 => Key::Backspace,
        117 => Key::Delete,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        53 => Key::Escape,
        48 => Key::Tab,
        _ => return None,
    })
}

fn mods(flags: u64) -> Mods {
    Mods { shift: flags & (1 << 17) != 0, ctrl: flags & (1 << 18) != 0, alt: flags & (1 << 19) != 0, cmd: flags & (1 << 20) != 0 }
}

impl Runtime {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    unsafe fn content_size(&self) -> (f64, f64) {
        let b = msg_rect(self.view, sel(c"bounds"));
        (b.size.width, b.size.height)
    }

    unsafe fn handle(&mut self, ev: Id) -> Disposition {
        let ty = msg![u64; ev, sel(c"type")];
        let win = msg![Id; ev, sel(c"window")];
        if win != self.window {
            return Disposition::Forward;
        }
        self.app.now = self.now();
        match ty {
            EV_KEY_DOWN => self.key_down(ev),
            EV_LEFT_DOWN | EV_LEFT_UP | EV_MOUSE_MOVED | EV_LEFT_DRAGGED => {
                let p = msg![NSPoint; ev, sel(c"locationInWindow")];
                let (_, ch) = self.content_size();
                let (x, y) = (p.x as f32, (ch - p.y) as f32);
                match ty {
                    EV_LEFT_DOWN if y >= 0.0 => {
                        let clicks = msg![isize; ev, sel(c"clickCount")].max(1) as u32;
                        self.app.on_mouse_move(x, y);
                        render::mouse_down(&mut self.app, &mut self.gfx, x, y, clicks);
                        self.drain_effects();
                    }
                    EV_LEFT_UP => {
                        self.app.on_mouse_up(x, y);
                        self.drain_effects();
                    }
                    EV_LEFT_DRAGGED => self.app.on_mouse_drag(x, y),
                    _ => {
                        let over_text = self.app.on_mouse_move(x, y);
                        self.set_cursor(over_text);
                    }
                }
                Disposition::Forward
            }
            EV_OTHER_DOWN => {
                // Button 3 = "back" on most mice.
                if msg![isize; ev, sel(c"buttonNumber")] == 3 {
                    self.app.on_mouse_back();
                }
                Disposition::Consumed
            }
            EV_SCROLL => {
                let dx = msg![f64; ev, sel(c"scrollingDeltaX")] as f32;
                let dy = msg![f64; ev, sel(c"scrollingDeltaY")] as f32;
                let precise = is_yes(msg![BOOL; ev, sel(c"hasPreciseScrollingDeltas")]);
                let k = if precise { 1.0 } else { 16.0 };
                let m = mods(msg![u64; ev, sel(c"modifierFlags")]);
                self.app.on_scroll(dx * k, dy * k, m);
                Disposition::Consumed
            }
            _ => Disposition::Forward,
        }
    }

    unsafe fn key_down(&mut self, ev: Id) -> Disposition {
        let code = msg![u16; ev, sel(c"keyCode")];
        let m = mods(msg![u64; ev, sel(c"modifierFlags")]);
        if self.marked && !m.cmd {
            return Disposition::Interpret; // let the IME finish its composition
        }
        if let Some(k) = map_key(code) {
            self.app.on_key(k, m);
            return Disposition::Consumed;
        }
        if m.cmd {
            let s = nsstring_str(msg![Id; ev, sel(c"charactersIgnoringModifiers")]);
            if let Some(c) = s.chars().next() {
                let mut b = [0u8; 4];
                self.app.on_shortcut(c.encode_utf8(&mut b), m);
                self.drain_effects();
            }
            return Disposition::Consumed;
        }
        if m.ctrl {
            return Disposition::Consumed;
        }
        Disposition::Interpret
    }

    unsafe fn set_cursor(&mut self, ibeam: bool) {
        if ibeam != self.ibeam {
            self.ibeam = ibeam;
            let c = if ibeam { msg![Id; cls(c"NSCursor"), sel(c"IBeamCursor")] } else { msg![Id; cls(c"NSCursor"), sel(c"arrowCursor")] };
            msg![(); c, sel(c"set")];
        }
    }

    unsafe fn drain_effects(&mut self) {
        let mut effects = std::mem::take(&mut self.app.effects);
        for e in effects.drain(..) {
            match e {
                Effect::Quit => self.quit = true,
                Effect::Copy(s) => {
                    let pb = msg![Id; cls(c"NSPasteboard"), sel(c"generalPasteboard")];
                    msg![isize; pb, sel(c"clearContents")];
                    msg![BOOL; pb, sel(c"setString:forType:"), nsstring(&s) => Id, NSPasteboardTypeString => Id];
                    self.clipboard = s;
                }
                Effect::Paste => {
                    let pb = msg![Id; cls(c"NSPasteboard"), sel(c"generalPasteboard")];
                    let ns = msg![Id; pb, sel(c"stringForType:"), NSPasteboardTypeString => Id];
                    self.app.on_text(nsstring_str(ns));
                }
                Effect::Open(p) => super::shell::open(&p),
                Effect::Reveal(p) => super::shell::reveal(&p),
                Effect::Terminal(p) => super::shell::terminal(&p),
                Effect::Launch(dir, cmd) => {
                    if let Err(e) = super::shell::launch(&dir, &cmd) {
                        self.app.toast(format!("Launch failed: {e}"));
                    } else {
                        self.app.toast(format!("Launched `{cmd}` in Terminal at {}", dir.display()));
                    }
                }
            }
        }
        self.app.effects = effects; // hand the capacity back
    }

    /// Called from drawRect: — resize if needed, render if dirty, blit.
    unsafe fn paint(&mut self) {
        let (w, h) = self.content_size();
        let scale = msg![f64; self.window, sel(c"backingScaleFactor")] as f32;
        let (pw, ph) = ((w * scale as f64).round() as usize, (h * scale as f64).round() as usize);
        if pw != self.gfx.width() || ph != self.gfx.height() || scale != self.gfx.scale() {
            self.gfx.resize(pw, ph, scale);
            self.app.dirty = true;
        }
        if self.app.dirty {
            render::frame(&mut self.app, &mut self.gfx);
        }
        let gctx = msg![Id; cls(c"NSGraphicsContext"), sel(c"currentContext")];
        if gctx.is_null() {
            return;
        }
        let cg = msg![CGContextRef; gctx, sel(c"CGContext")];
        let img = CGBitmapContextCreateImage(self.gfx.context());
        CGContextSetInterpolationQuality(cg, INTERPOLATION_NONE);
        CGContextDrawImage(cg, NSRect::new(0.0, 0.0, w, h), img);
        CGImageRelease(img);
    }

    /// Scripted input + timed snapshot/exit for the visual Gauntlet.
    unsafe fn automation(&mut self) {
        if !self.script_done {
            self.script_done = true;
            let ops = std::mem::take(&mut self.opts.script);
            let mut clip = std::mem::take(&mut self.clipboard);
            render::frame(&mut self.app, &mut self.gfx);
            if !ops.is_empty() {
                self.app.wait_for_index(10.0);
                render::frame(&mut self.app, &mut self.gfx);
            }
            for op in &ops {
                render::apply(&mut self.app, &mut self.gfx, op, &mut clip);
                render::frame(&mut self.app, &mut self.gfx);
            }
            self.clipboard = clip;
            self.app.dirty = true;
        }
        let deadline = self.opts.exit_after_ms.or(self.opts.snapshot.as_ref().map(|_| 1200));
        if let Some(ms) = deadline {
            if self.start.elapsed().as_millis() as u64 >= ms {
                if let Some(path) = self.opts.snapshot.take() {
                    render::frame(&mut self.app, &mut self.gfx);
                    match png::write_argb(&path, self.gfx.pixels(), self.gfx.width(), self.gfx.height()) {
                        Ok(()) => eprintln!("maxnager: window frame written to {}", path.display()),
                        Err(e) => eprintln!("maxnager: snapshot failed: {e}"),
                    }
                }
                self.quit = true;
            }
        }
    }

    fn automation_wait(&self) -> Option<f64> {
        let ms = self.opts.exit_after_ms.or(self.opts.snapshot.as_ref().map(|_| 1200))?;
        Some((ms as f64 / 1000.0 - self.now()).max(0.0))
    }
}

// ───────────────────── NSView subclass (runtime-registered) ─────────────────────

extern "C" fn draw_rect(_this: Id, _cmd: Sel, _dirty: NSRect) {
    with_rt(|rt| unsafe { rt.paint() });
}

extern "C" fn yes(_this: Id, _cmd: Sel) -> BOOL {
    YES
}

extern "C" fn yes_arg(_this: Id, _cmd: Sel, _arg: Id) -> BOOL {
    YES
}

extern "C" fn ignore_event(_this: Id, _cmd: Sel, _ev: Id) {}

unsafe fn text_of<'a>(obj: Id) -> &'a str {
    if obj.is_null() {
        return "";
    }
    let is_attr = is_yes(msg![BOOL; obj, sel(c"isKindOfClass:"), cls(c"NSAttributedString") => Id]);
    nsstring_str(if is_attr { msg![Id; obj, sel(c"string")] } else { obj })
}

extern "C" fn insert_text(_this: Id, _cmd: Sel, string: Id, _replace: NSRange) {
    let s = unsafe { text_of(string) };
    with_rt(|rt| {
        rt.marked = false;
        rt.app.set_marked("");
        rt.app.on_text(s);
    });
}

extern "C" fn set_marked_text(_this: Id, _cmd: Sel, string: Id, _sel: NSRange, _replace: NSRange) {
    let s = unsafe { text_of(string) };
    with_rt(|rt| {
        rt.marked = !s.is_empty();
        rt.app.set_marked(s);
    });
}

extern "C" fn unmark_text(_this: Id, _cmd: Sel) {
    with_rt(|rt| {
        rt.marked = false;
        rt.app.set_marked("");
    });
}

extern "C" fn has_marked_text(_this: Id, _cmd: Sel) -> BOOL {
    if with_rt(|rt| rt.marked).unwrap_or(false) { YES } else { NO }
}

extern "C" fn marked_range(_this: Id, _cmd: Sel) -> NSRange {
    with_rt(|rt| rt.app.ui.marked.encode_utf16().count())
        .filter(|&n| n > 0)
        .map_or(NSRange { location: NS_NOT_FOUND, length: 0 }, |n| NSRange { location: 0, length: n })
}

extern "C" fn selected_range(_this: Id, _cmd: Sel) -> NSRange {
    NSRange { location: 0, length: 0 }
}

extern "C" fn do_command(_this: Id, _cmd: Sel, _selector: Sel) {
    // Named keys are handled before interpretKeyEvents; nothing left to do.
}

extern "C" fn attributed_substring(_this: Id, _cmd: Sel, _r: NSRange, _actual: *mut NSRange) -> Id {
    null_mut()
}

extern "C" fn valid_attributes(_this: Id, _cmd: Sel) -> Id {
    unsafe { msg![Id; cls(c"NSArray"), sel(c"array")] }
}

/// Screen rect of the caret so IME candidate windows appear next to it.
extern "C" fn first_rect(_this: Id, _cmd: Sel, _r: NSRange, _actual: *mut NSRange) -> NSRect {
    with_rt(|rt| unsafe {
        let c = rt.app.ui.field.caret_pt;
        let (_, ch) = rt.content_size();
        let local = NSRect::new(c.x as f64, ch - (c.y + c.h) as f64, c.w as f64, c.h as f64);
        let f: unsafe extern "C" fn(Id, Sel, NSRect) -> NSRect = {
            #[cfg(target_arch = "x86_64")]
            let p = objc_msgSend_stret as *const c_void;
            #[cfg(not(target_arch = "x86_64"))]
            let p = objc_msgSend as *const c_void;
            core::mem::transmute(p)
        };
        f(rt.window, sel(c"convertRectToScreen:"), local)
    })
    .unwrap_or_default()
}

extern "C" fn char_index_for_point(_this: Id, _cmd: Sel, _p: NSPoint) -> usize {
    NS_NOT_FOUND
}

unsafe fn register_view_class() -> Id {
    let existing = cls(c"MaxnagerView");
    if !existing.is_null() {
        return existing;
    }
    let c = objc_allocateClassPair(cls(c"NSView"), c"MaxnagerView".as_ptr(), 0);
    let add = |name: &std::ffi::CStr, imp: *const c_void, types: &std::ffi::CStr| {
        class_addMethod(c, sel(name), imp, types.as_ptr());
    };
    add(c"drawRect:", draw_rect as *const c_void, c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}");
    add(c"acceptsFirstResponder", yes as *const c_void, c"c@:");
    add(c"isOpaque", yes as *const c_void, c"c@:");
    add(c"acceptsFirstMouse:", yes_arg as *const c_void, c"c@:@");
    add(c"keyDown:", ignore_event as *const c_void, c"v@:@");
    add(c"insertText:replacementRange:", insert_text as *const c_void, c"v@:@{_NSRange=QQ}");
    add(c"setMarkedText:selectedRange:replacementRange:", set_marked_text as *const c_void, c"v@:@{_NSRange=QQ}{_NSRange=QQ}");
    add(c"unmarkText", unmark_text as *const c_void, c"v@:");
    add(c"hasMarkedText", has_marked_text as *const c_void, c"c@:");
    add(c"markedRange", marked_range as *const c_void, c"{_NSRange=QQ}@:");
    add(c"selectedRange", selected_range as *const c_void, c"{_NSRange=QQ}@:");
    add(c"doCommandBySelector:", do_command as *const c_void, c"v@::");
    add(c"attributedSubstringForProposedRange:actualRange:", attributed_substring as *const c_void, c"@@:{_NSRange=QQ}^{_NSRange=QQ}");
    add(c"validAttributesForMarkedText", valid_attributes as *const c_void, c"@@:");
    add(
        c"firstRectForCharacterRange:actualRange:",
        first_rect as *const c_void,
        c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}",
    );
    add(c"characterIndexForPoint:", char_index_for_point as *const c_void, c"Q@:{CGPoint=dd}");
    let proto = objc_getProtocol(c"NSTextInputClient".as_ptr());
    if !proto.is_null() {
        class_addProtocol(c, proto);
    }
    objc_registerClassPair(c);
    c
}

unsafe fn install_menu(ns_app: Id) {
    let new = |class: &std::ffi::CStr| msg![Id; msg![Id; cls(class), sel(c"alloc")], sel(c"init")];
    let bar = new(c"NSMenu");
    let app_item = new(c"NSMenuItem");
    msg![(); bar, sel(c"addItem:"), app_item => Id];
    let menu = msg![Id; msg![Id; cls(c"NSMenu"), sel(c"alloc")], sel(c"initWithTitle:"), nsstring("Maxnager") => Id];
    // performClose: closes the window → our loop saves and exits cleanly
    // (terminate: would skip the save).
    let quit = msg![Id; msg![Id; cls(c"NSMenuItem"), sel(c"alloc")],
        sel(c"initWithTitle:action:keyEquivalent:"),
        nsstring("Quit Maxnager") => Id, sel(c"performClose:") => Sel, nsstring("q") => Id];
    msg![(); menu, sel(c"addItem:"), quit => Id];
    msg![(); app_item, sel(c"setSubmenu:"), menu => Id];
    msg![(); ns_app, sel(c"setMainMenu:"), bar => Id];
}

/// Open the window and run the loop until the user quits.
pub fn run(mut app: App, opts: GuiOptions) -> Result<(), String> {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let ns_app = msg![Id; cls(c"NSApplication"), sel(c"sharedApplication")];
        msg![BOOL; ns_app, sel(c"setActivationPolicy:"), 0isize => isize];
        install_menu(ns_app);

        let view_class = register_view_class();
        let (w, h) = (app.cfg.window_w as f64, app.cfg.window_h as f64);
        let frame = NSRect::new(0.0, 0.0, w, h);
        let window = msg![Id; msg![Id; cls(c"NSWindow"), sel(c"alloc")],
            sel(c"initWithContentRect:styleMask:backing:defer:"),
            frame => NSRect, 15u64 => u64, 2u64 => u64, NO => BOOL];
        if window.is_null() {
            return Err("could not create NSWindow".into());
        }
        msg![(); window, sel(c"setReleasedWhenClosed:"), NO => BOOL];
        msg![(); window, sel(c"setTitle:"), nsstring(&format!("Maxnager — v{}", crate::config::APP_VERSION)) => Id];
        msg![(); window, sel(c"setContentMinSize:"), NSSize { width: 760.0, height: 440.0 } => NSSize];
        msg![(); window, sel(c"setAcceptsMouseMovedEvents:"), YES => BOOL];
        let view = msg![Id; msg![Id; view_class, sel(c"alloc")], sel(c"initWithFrame:"), frame => NSRect];
        msg![(); window, sel(c"setContentView:"), view => Id];
        msg![BOOL; window, sel(c"makeFirstResponder:"), view => Id];
        msg![(); window, sel(c"center")];
        msg![(); window, sel(c"makeKeyAndOrderFront:"), null_mut::<c_void>() => Id];
        msg![(); ns_app, sel(c"finishLaunching")];
        msg![(); ns_app, sel(c"activateIgnoringOtherApps:"), YES => BOOL];

        if app.cfg.keyboard_auto {
            let ctx = msg![Id; view, sel(c"inputContext")];
            if !ctx.is_null() {
                let src = nsstring_str(msg![Id; ctx, sel(c"selectedKeyboardInputSource")]);
                let layout = crate::shortcuts::Layout::detect(src);
                if layout != app.cfg.shortcuts.layout {
                    app.cfg.shortcuts = crate::shortcuts::Shortcuts::defaults(layout);
                    app.toast(format!("Keyboard detected: {} — shortcuts adapted (Settings › Shortcuts)", layout.name()));
                }
            }
        }
        let screen = msg![Id; window, sel(c"screen")];
        if !screen.is_null() {
            let f = msg_rect(screen, sel(c"frame"));
            let sc = msg![f64; screen, sel(c"backingScaleFactor")];
            app.specs.display = Some(DisplaySpec { width_pt: f.size.width as u32, height_pt: f.size.height as u32, scale: sc as f32 });
            app.refresh_rows();
        }
        let scale = msg![f64; window, sel(c"backingScaleFactor")] as f32;
        let gfx = Gfx::new((w * scale as f64) as usize, (h * scale as f64) as usize, scale);
        RT.with(|c| {
            *c.borrow_mut() = Some(Runtime {
                app,
                gfx,
                window,
                view,
                start: Instant::now(),
                quit: false,
                opts,
                script_done: false,
                ibeam: false,
                marked: false,
                clipboard: String::new(),
            })
        });
        objc_autoreleasePoolPop(pool);

        let distant_past = msg![Id; cls(c"NSDate"), sel(c"distantPast")];
        let next_event = |until: Id| -> Id {
            msg![Id; ns_app, sel(c"nextEventMatchingMask:untilDate:inMode:dequeue:"),
                u64::MAX => u64, until => Id, NSDefaultRunLoopMode => Id, YES => BOOL]
        };

        loop {
            let pool = objc_autoreleasePoolPush();
            let wait = with_rt(|rt| {
                let w = rt.app.next_wake(rt.now());
                rt.automation_wait().map_or(w, |a| w.min(a))
            })
            .unwrap_or(0.5);
            let until = msg![Id; cls(c"NSDate"), sel(c"dateWithTimeIntervalSinceNow:"), wait => f64];
            let mut ev = next_event(until);
            while !ev.is_null() {
                match with_rt(|rt| rt.handle(ev)).unwrap_or(Disposition::Forward) {
                    Disposition::Forward => msg![(); ns_app, sel(c"sendEvent:"), ev => Id],
                    Disposition::Consumed => {}
                    Disposition::Interpret => {
                        let events = msg![Id; cls(c"NSArray"), sel(c"arrayWithObject:"), ev => Id];
                        msg![(); view, sel(c"interpretKeyEvents:"), events => Id];
                    }
                }
                ev = next_event(distant_past);
            }
            msg![(); ns_app, sel(c"updateWindows")];

            let visible = is_yes(msg![BOOL; window, sel(c"isVisible")]);
            let key = is_yes(msg![BOOL; window, sel(c"isKeyWindow")]);
            let (quit, dirty) = with_rt(|rt| {
                let now = rt.now();
                rt.app.now = now;
                rt.app.set_focused(key || rt.opts.snapshot.is_some());
                rt.automation();
                rt.drain_effects();
                rt.app.tick(now);
                (rt.quit || !visible, rt.app.dirty)
            })
            .unwrap_or((true, false));
            if dirty && !quit {
                msg![(); view, sel(c"setNeedsDisplay:"), YES => BOOL];
                msg![(); view, sel(c"displayIfNeeded")];
            }
            objc_autoreleasePoolPop(pool);
            if quit {
                break;
            }
        }

        let pool = objc_autoreleasePoolPush();
        let result = with_rt(|rt| {
            let (w, h) = rt.content_size();
            rt.app.shutdown(Some((w.round() as u32, h.round() as u32)))
        });
        if is_yes(msg![BOOL; window, sel(c"isVisible")]) {
            msg![(); window, sel(c"close")];
        }
        RT.with(|c| c.borrow_mut().take());
        objc_autoreleasePoolPop(pool);
        match result {
            Some(Err(e)) => Err(format!("saving on exit failed: {e}")),
            _ => Ok(()),
        }
    }
}
