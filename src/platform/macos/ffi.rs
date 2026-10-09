//! Raw declarations — the only place foreign symbols are named.
#![allow(non_upper_case_globals, non_snake_case)]

use std::ffi::{CStr, c_char, c_void};

pub type Id = *mut c_void;
pub type Sel = *const c_void;
pub type CFTypeRef = *const c_void;
pub type CGContextRef = *mut c_void;
pub type CFIndex = isize;

#[cfg(target_arch = "aarch64")]
pub type BOOL = bool;
#[cfg(target_arch = "aarch64")]
pub const YES: BOOL = true;
#[cfg(target_arch = "aarch64")]
pub const NO: BOOL = false;
#[cfg(not(target_arch = "aarch64"))]
pub type BOOL = i8;
#[cfg(not(target_arch = "aarch64"))]
pub const YES: BOOL = 1;
#[cfg(not(target_arch = "aarch64"))]
pub const NO: BOOL = 0;

#[allow(clippy::bool_comparison)]
pub fn is_yes(b: BOOL) -> bool {
    b != NO
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSRect {
    pub origin: NSPoint,
    pub size: NSSize,
}

impl NSRect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> NSRect {
        NSRect { origin: NSPoint { x, y }, size: NSSize { width: w, height: h } }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSRange {
    pub location: usize,
    pub length: usize,
}

pub const NS_NOT_FOUND: usize = isize::MAX as usize;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CGAffineTransform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

pub const IDENTITY: CGAffineTransform = CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

/// Zero-sized stand-in for C structs we only ever take the address of.
#[repr(C)]
pub struct Opaque {
    _p: [u8; 0],
}

#[link(name = "objc")]
unsafe extern "C" {
    pub fn objc_getClass(name: *const c_char) -> Id;
    pub fn objc_getProtocol(name: *const c_char) -> *mut c_void;
    pub fn sel_registerName(name: *const c_char) -> Sel;
    pub fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    pub fn objc_msgSend_stret();
    pub fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    pub fn objc_registerClassPair(cls: Id);
    pub fn class_addMethod(cls: Id, name: Sel, imp: *const c_void, types: *const c_char) -> BOOL;
    pub fn class_addProtocol(cls: Id, proto: *mut c_void) -> BOOL;
    pub fn objc_autoreleasePoolPush() -> *mut c_void;
    pub fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    pub static NSPasteboardTypeString: Id;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub static NSDefaultRunLoopMode: Id;
}

pub const kCFStringEncodingUTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub static kCFTypeDictionaryKeyCallBacks: Opaque;
    pub static kCFTypeDictionaryValueCallBacks: Opaque;
    pub static kCFBooleanTrue: CFTypeRef;
    pub fn CFRelease(cf: CFTypeRef);
    pub fn CFStringCreateWithBytes(alloc: CFTypeRef, bytes: *const u8, len: CFIndex, enc: u32, external: u8) -> CFTypeRef;
    pub fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        n: CFIndex,
        key_cb: *const Opaque,
        value_cb: *const Opaque,
    ) -> CFTypeRef;
    pub fn CFAttributedStringCreate(alloc: CFTypeRef, s: CFTypeRef, attrs: CFTypeRef) -> CFTypeRef;
}

/// kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little → u32 = 0xAARRGGBB.
pub const BITMAP_ARGB32: u32 = 2 | (2 << 12);
pub const INTERPOLATION_NONE: i32 = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub static kCGColorSpaceSRGB: CFTypeRef;
    pub fn CGColorSpaceCreateWithName(name: CFTypeRef) -> CFTypeRef;
    pub fn CGColorSpaceRelease(cs: CFTypeRef);
    pub fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bpc: usize, bpr: usize, cs: CFTypeRef, info: u32) -> CGContextRef;
    pub fn CGBitmapContextCreateImage(ctx: CGContextRef) -> CFTypeRef;
    pub fn CGImageRelease(img: CFTypeRef);
    pub fn CGContextRelease(ctx: CGContextRef);
    pub fn CGContextDrawImage(ctx: CGContextRef, rect: NSRect, img: CFTypeRef);
    pub fn CGContextSetRGBFillColor(ctx: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    pub fn CGContextSetTextPosition(ctx: CGContextRef, x: f64, y: f64);
    pub fn CGContextSetTextMatrix(ctx: CGContextRef, t: CGAffineTransform);
    pub fn CGContextSaveGState(ctx: CGContextRef);
    pub fn CGContextRestoreGState(ctx: CGContextRef);
    pub fn CGContextClipToRect(ctx: CGContextRef, r: NSRect);
    pub fn CGContextSetInterpolationQuality(ctx: CGContextRef, q: i32);
    pub fn CGContextSetShouldSmoothFonts(ctx: CGContextRef, b: bool);
}

pub const UI_FONT_SYSTEM: u32 = 2;
pub const UI_FONT_EMPHASIZED: u32 = 3;
pub const UI_FONT_FIXED: u32 = 1;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    pub static kCTFontAttributeName: CFTypeRef;
    pub static kCTForegroundColorFromContextAttributeName: CFTypeRef;
    pub static kCTFontFamilyNameAttribute: CFTypeRef;
    pub fn CTFontCreateWithName(name: CFTypeRef, size: f64, m: *const CGAffineTransform) -> CFTypeRef;
    pub fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, lang: CFTypeRef) -> CFTypeRef;
    pub fn CTFontDescriptorCreateWithAttributes(attrs: CFTypeRef) -> CFTypeRef;
    pub fn CTFontCreateWithFontDescriptor(d: CFTypeRef, size: f64, m: *const CGAffineTransform) -> CFTypeRef;
    pub fn CTFontGetAscent(f: CFTypeRef) -> f64;
    pub fn CTFontGetDescent(f: CFTypeRef) -> f64;
    pub fn CTLineCreateWithAttributedString(a: CFTypeRef) -> CFTypeRef;
    pub fn CTLineGetTypographicBounds(l: CFTypeRef, a: *mut f64, d: *mut f64, lead: *mut f64) -> f64;
    pub fn CTLineGetOffsetForStringIndex(l: CFTypeRef, idx: CFIndex, secondary: *mut f64) -> f64;
    pub fn CTLineGetStringIndexForPosition(l: CFTypeRef, p: NSPoint) -> CFIndex;
    pub fn CTLineDraw(l: CFTypeRef, ctx: CGContextRef);
}

pub fn sel(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub fn cls(name: &CStr) -> Id {
    unsafe { objc_getClass(name.as_ptr()) }
}

/// Typed `objc_msgSend`: `msg![Ret; receiver, selector, arg => Type, ...]`.
/// Each call site states the exact C signature, so the ABI is explicit.
macro_rules! msg {
    ($ret:ty; $obj:expr, $sel:expr $(, $arg:expr => $t:ty)* $(,)?) => {{
        let f: unsafe extern "C" fn($crate::platform::macos::ffi::Id, $crate::platform::macos::ffi::Sel $(, $t)*) -> $ret =
            core::mem::transmute($crate::platform::macos::ffi::objc_msgSend as *const core::ffi::c_void);
        f($obj, $sel $(, $arg)*)
    }};
}
pub(crate) use msg;

/// Struct-returning send for NSRect (needs `_stret` on x86_64).
pub unsafe fn msg_rect(obj: Id, s: Sel) -> NSRect {
    #[cfg(target_arch = "x86_64")]
    let f: unsafe extern "C" fn(Id, Sel) -> NSRect = core::mem::transmute(objc_msgSend_stret as *const c_void);
    #[cfg(not(target_arch = "x86_64"))]
    let f: unsafe extern "C" fn(Id, Sel) -> NSRect = core::mem::transmute(objc_msgSend as *const c_void);
    f(obj, s)
}

/// Autoreleased NSString from UTF-8.
pub unsafe fn nsstring(s: &str) -> Id {
    let alloc = msg![Id; cls(c"NSString"), sel(c"alloc")];
    let ns = msg![Id; alloc, sel(c"initWithBytes:length:encoding:"), s.as_ptr() as *const c_void => *const c_void, s.len() => usize, 4usize => usize];
    msg![Id; ns, sel(c"autorelease")]
}

/// Borrow an NSString's UTF-8 bytes (valid until the enclosing pool drains).
pub unsafe fn nsstring_str<'a>(ns: Id) -> &'a str {
    if ns.is_null() {
        return "";
    }
    let p = msg![*const c_char; ns, sel(c"UTF8String")];
    if p.is_null() {
        return "";
    }
    CStr::from_ptr(p).to_str().unwrap_or("")
}

/// CFString from UTF-8 (+1 retained; caller releases).
pub unsafe fn cfstring(s: &str) -> CFTypeRef {
    CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as CFIndex, kCFStringEncodingUTF8, 0)
}
