//! Fixed-capacity, stack-allocated string for per-frame text (status bar,
//! HUD). Formatting into it never touches the heap; overflow truncates on a
//! char boundary instead of failing.

use std::fmt;

pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    pub const fn new() -> Self {
        StackStr { buf: [0; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        // Only ever filled from &str slices cut on char boundaries.
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Default for StackStr<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> fmt::Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut take = s.len().min(N - self.len);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

impl<const N: usize> fmt::Display for StackStr<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `format!` without the heap: `stackstr::fmt::<64>(format_args!(...))`.
pub fn fmt<const N: usize>(args: fmt::Arguments) -> StackStr<N> {
    let mut s = StackStr::<N>::new();
    let _ = fmt::write(&mut s, args);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc_count::thread_allocations;

    #[test]
    fn formats_without_allocating() {
        let before = thread_allocations();
        let s = fmt::<32>(format_args!("Ln {}, Col {} · {:.2}×", 12, 7, 1.4f32));
        assert_eq!(thread_allocations(), before);
        assert_eq!(s.as_str(), "Ln 12, Col 7 · 1.40×");
    }

    #[test]
    fn truncates_on_char_boundary() {
        let s = fmt::<5>(format_args!("abcé€"));
        assert_eq!(s.as_str(), "abcé");
    }
}
