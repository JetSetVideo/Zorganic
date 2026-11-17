//! macOS HAL: bare FFI into the Objective-C runtime, AppKit (window +
//! events + IME), CoreGraphics (bitmap context) and CoreText (glyphs).
#![allow(unsafe_op_in_unsafe_fn)]

pub mod ffi;
pub mod gfx;
pub mod shell;
pub mod webview;
pub mod window;
