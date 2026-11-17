//! The unified Zorganic window: ONE native macOS window that hosts every
//! view. The core server runs in-process on a background thread; this
//! window is a WKWebView pointed at it, so the native index, workspace and
//! software renderer and the web views are the same program and the same
//! state. Developer extras are on: right-click › Inspect Element opens the
//! WebKit inspector on the app itself.

use super::ffi::*;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(img: CFTypeRef) -> usize;
    fn CGImageGetHeight(img: CFTypeRef) -> usize;
}

// libdispatch (part of libSystem): run a plain C function on the main queue.
unsafe extern "C" {
    static _dispatch_main_q: u8;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    static _NSConcreteGlobalBlock: u8;
}

static WINDOW_ID: AtomicU32 = AtomicU32::new(0);
static WEBVIEW: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

type Shot = Option<(Vec<u32>, usize, usize)>;
static SHOT: Mutex<Option<Shot>> = Mutex::new(None);
static SHOT_READY: Condvar = Condvar::new();

/// A non-capturing Objective-C block literal (`^(NSImage *, NSError *)`):
/// a global block needs no copy/dispose helpers, only isa + invoke.
#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
}

#[repr(C)]
struct BlockLiteral {
    isa: *const u8,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*const BlockLiteral, Id, Id),
    descriptor: *const BlockDescriptor,
}

struct SyncBlock(BlockLiteral);
unsafe impl Sync for SyncBlock {}

static DESCRIPTOR: BlockDescriptor = BlockDescriptor { reserved: 0, size: std::mem::size_of::<BlockLiteral>() };
const BLOCK_IS_GLOBAL: i32 = 1 << 28;
static SNAPSHOT_DONE: SyncBlock = SyncBlock(BlockLiteral { isa: &raw const _NSConcreteGlobalBlock, flags: BLOCK_IS_GLOBAL, reserved: 0, invoke: snapshot_done, descriptor: &DESCRIPTOR });

unsafe fn cgimage_argb(img: CFTypeRef) -> Shot {
    unsafe {
        let (w, h) = (CGImageGetWidth(img), CGImageGetHeight(img));
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u32; w * h];
        let cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(px.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, cs, BITMAP_ARGB32);
        if ctx.is_null() {
            CGColorSpaceRelease(cs);
            return None;
        }
        CGContextDrawImage(ctx, NSRect::new(0.0, 0.0, w as f64, h as f64), img);
        CGContextRelease(ctx);
        CGColorSpaceRelease(cs);
        Some((px, w, h))
    }
}

unsafe extern "C" fn snapshot_done(_block: *const BlockLiteral, image: Id, _error: Id) {
    let shot = if image.is_null() {
        None
    } else {
        unsafe {
            // not owned (+0): do not release
            let cg = msg![CFTypeRef; image, sel(c"CGImageForProposedRect:context:hints:"), null_mut::<c_void>() => *mut c_void, null_mut::<c_void>() => Id, null_mut::<c_void>() => Id];
            if cg.is_null() { None } else { cgimage_argb(cg) }
        }
    };
    if let Ok(mut g) = SHOT.lock() {
        *g = Some(shot);
        SHOT_READY.notify_all();
    }
}

extern "C" fn take_snapshot(_ctx: *mut c_void) {
    let web = WEBVIEW.load(Ordering::Acquire);
    if web.is_null() {
        if let Ok(mut g) = SHOT.lock() {
            *g = Some(None);
            SHOT_READY.notify_all();
        }
        return;
    }
    unsafe {
        msg![(); web as Id, sel(c"takeSnapshotWithConfiguration:completionHandler:"), null_mut::<c_void>() => Id, &SNAPSHOT_DONE.0 as *const BlockLiteral as *mut c_void => *mut c_void];
    }
}

/// What the user actually sees in the web view — the page AND the embedded
/// project preview (WebGL included) — as ARGB pixels at backing resolution.
/// WebKit renders it itself, so no Screen Recording permission is needed
/// (CGWindowListCreateImage without that permission returns only the desktop
/// wallpaper, which is the "it captures the background" bug).
pub fn snap_window() -> Shot {
    if WEBVIEW.load(Ordering::Acquire).is_null() {
        return None;
    }
    let mut g = SHOT.lock().ok()?;
    *g = None;
    unsafe {
        dispatch_async_f(&raw const _dispatch_main_q as *const c_void, null_mut(), take_snapshot);
    }
    let (mut g, _) = SHOT_READY.wait_timeout_while(g, std::time::Duration::from_secs(5), |s| s.is_none()).ok()?;
    g.take().flatten()
}

extern "C" fn should_terminate_after_last_window(_this: Id, _cmd: Sel, _app: Id) -> BOOL {
    YES
}

extern "C" fn will_terminate(_this: Id, _cmd: Sel, _note: Id) {
    crate::procs::kill_all();
}

unsafe fn delegate() -> Id {
    let mut c = cls(c"ZorganicAppDelegate");
    if c.is_null() {
        c = objc_allocateClassPair(cls(c"NSObject"), c"ZorganicAppDelegate".as_ptr(), 0);
        class_addMethod(c, sel(c"applicationShouldTerminateAfterLastWindowClosed:"), should_terminate_after_last_window as *const c_void, c"c@:@".as_ptr());
        class_addMethod(c, sel(c"applicationWillTerminate:"), will_terminate as *const c_void, c"v@:@".as_ptr());
        objc_registerClassPair(c);
    }
    msg![Id; msg![Id; c, sel(c"alloc")], sel(c"init")]
}

unsafe fn item(title: &str, action: &std::ffi::CStr, key: &str) -> Id {
    msg![Id; msg![Id; cls(c"NSMenuItem"), sel(c"alloc")], sel(c"initWithTitle:action:keyEquivalent:"), nsstring(title) => Id, sel(action) => Sel, nsstring(key) => Id]
}

unsafe fn submenu(bar: Id, title: &str, items: &[Id]) {
    let holder = msg![Id; msg![Id; cls(c"NSMenuItem"), sel(c"alloc")], sel(c"init")];
    let m = msg![Id; msg![Id; cls(c"NSMenu"), sel(c"alloc")], sel(c"initWithTitle:"), nsstring(title) => Id];
    for &i in items {
        msg![(); m, sel(c"addItem:"), i => Id];
    }
    msg![(); holder, sel(c"setSubmenu:"), m => Id];
    msg![(); bar, sel(c"addItem:"), holder => Id];
}

unsafe fn sep() -> Id {
    msg![Id; cls(c"NSMenuItem"), sel(c"separatorItem")]
}

unsafe fn install_menu(ns_app: Id) {
    let bar = msg![Id; msg![Id; cls(c"NSMenu"), sel(c"alloc")], sel(c"init")];
    submenu(bar, "Zorganic", &[item("About Zorganic", c"orderFrontStandardAboutPanel:", ""), sep(), item("Hide Zorganic", c"hide:", "h"), sep(), item("Quit Zorganic", c"terminate:", "q")]);
    // Without an Edit menu, ⌘C/⌘V/⌘Z never reach text fields in a WKWebView.
    submenu(
        bar,
        "Edit",
        &[item("Undo", c"undo:", "z"), item("Redo", c"redo:", "Z"), sep(), item("Cut", c"cut:", "x"), item("Copy", c"copy:", "c"), item("Paste", c"paste:", "v"), item("Select All", c"selectAll:", "a")],
    );
    submenu(bar, "View", &[item("Reload", c"reload:", "r"), item("Actual Size", c"resetPageZoom:", "0")]);
    submenu(bar, "Window", &[item("Minimize", c"performMiniaturize:", "m"), item("Zoom", c"performZoom:", ""), item("Enter Full Screen", c"toggleFullScreen:", "f")]);
    msg![(); ns_app, sel(c"setMainMenu:"), bar => Id];
}

/// Open the window on `url` and run the AppKit loop until the user quits.
pub fn run(url: &str, title: &str, size: (f64, f64)) -> Result<(), String> {
    unsafe {
        let _pool = objc_autoreleasePoolPush();
        let ns_app = msg![Id; cls(c"NSApplication"), sel(c"sharedApplication")];
        msg![BOOL; ns_app, sel(c"setActivationPolicy:"), 0isize => isize];
        install_menu(ns_app);
        let d = delegate();
        msg![(); ns_app, sel(c"setDelegate:"), d => Id];

        let frame = NSRect::new(0.0, 0.0, size.0, size.1);
        let window = msg![Id; msg![Id; cls(c"NSWindow"), sel(c"alloc")],
            sel(c"initWithContentRect:styleMask:backing:defer:"),
            frame => NSRect, 15u64 => u64, 2u64 => u64, NO => BOOL];
        if window.is_null() {
            return Err("could not create NSWindow".into());
        }
        msg![(); window, sel(c"setTitle:"), nsstring(title) => Id];
        msg![(); window, sel(c"setContentMinSize:"), NSSize { width: 900.0, height: 560.0 } => NSSize];
        msg![(); window, sel(c"center")];
        msg![BOOL; window, sel(c"setFrameAutosaveName:"), nsstring("ZorganicUnified") => Id];

        let config = msg![Id; msg![Id; cls(c"WKWebViewConfiguration"), sel(c"alloc")], sel(c"init")];
        if config.is_null() {
            return Err("WebKit is not available".into());
        }
        let prefs = msg![Id; config, sel(c"preferences")];
        let yes = msg![Id; cls(c"NSNumber"), sel(c"numberWithBool:"), YES => BOOL];
        msg![(); prefs, sel(c"setValue:forKey:"), yes => Id, nsstring("developerExtrasEnabled") => Id];
        let web = msg![Id; msg![Id; cls(c"WKWebView"), sel(c"alloc")], sel(c"initWithFrame:configuration:"), frame => NSRect, config => Id];
        if web.is_null() {
            return Err("could not create WKWebView".into());
        }
        msg![(); web, sel(c"setAutoresizingMask:"), 18u64 => u64];
        if is_yes(msg![BOOL; web, sel(c"respondsToSelector:"), sel(c"setInspectable:") => Sel]) {
            msg![(); web, sel(c"setInspectable:"), YES => BOOL];
        }
        msg![(); window, sel(c"setContentView:"), web => Id];
        WEBVIEW.store(web as *mut c_void, Ordering::Release);
        let nsurl = msg![Id; cls(c"NSURL"), sel(c"URLWithString:"), nsstring(url) => Id];
        if nsurl.is_null() {
            return Err(format!("bad URL {url}"));
        }
        let req = msg![Id; cls(c"NSURLRequest"), sel(c"requestWithURL:"), nsurl => Id];
        msg![Id; web, sel(c"loadRequest:"), req => Id];
        msg![(); window, sel(c"makeKeyAndOrderFront:"), null_mut::<c_void>() => Id];
        WINDOW_ID.store(msg![isize; window, sel(c"windowNumber")] as u32, Ordering::Relaxed);
        msg![(); ns_app, sel(c"activateIgnoringOtherApps:"), YES => BOOL];
        msg![(); ns_app, sel(c"run")];
        crate::procs::kill_all();
        Ok(())
    }
}
