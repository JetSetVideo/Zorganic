//! TextBuffer — the editable document behind the centered field.
//!
//! One contiguous UTF-8 `String` plus a line-start index. The cursor is a
//! byte offset that is always on a char boundary. Edits are O(n) memmoves,
//! which is the right trade below a few MB (cache-friendly, no node
//! pointers). Reads (line slices, cursor line) are O(1) / O(log n).

pub const MAX_DOC_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct TextBuffer {
    text: String,
    cursor: usize,
    line_starts: Vec<usize>,
    generation: u64,
    goal_col: Option<usize>,
    chars: usize,
    words: usize,
}

impl TextBuffer {
    pub fn new(initial: &str) -> TextBuffer {
        let mut b = TextBuffer {
            text: String::with_capacity(initial.len() + 4096),
            cursor: 0,
            line_starts: Vec::with_capacity(256),
            generation: 0,
            goal_col: None,
            chars: 0,
            words: 0,
        };
        b.insert_str(initial);
        b.reindex();
        b
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Bumped on every content change; render caches key off it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn char_count(&self) -> usize {
        self.chars
    }

    pub fn word_count(&self) -> usize {
        self.words
    }

    pub fn line(&self, i: usize) -> &str {
        let start = self.line_starts[i];
        let end = if i + 1 < self.line_starts.len() { self.line_starts[i + 1] - 1 } else { self.text.len() };
        &self.text[start..end]
    }

    pub fn cursor_line(&self) -> usize {
        match self.line_starts.binary_search(&self.cursor) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    /// (line index, byte offset within that line).
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let l = self.cursor_line();
        (l, self.cursor - self.line_starts[l])
    }

    /// 0-based column counted in chars (what the status bar shows).
    pub fn cursor_col_chars(&self) -> usize {
        let l = self.cursor_line();
        self.text[self.line_starts[l]..self.cursor].chars().count()
    }

    fn reindex(&mut self) {
        self.line_starts.clear();
        self.line_starts.push(0);
        let mut chars = 0;
        let mut words = 0;
        let mut in_word = false;
        for (i, c) in self.text.char_indices() {
            chars += 1;
            if c == '\n' {
                self.line_starts.push(i + 1);
            }
            let ws = c.is_whitespace();
            if !ws && !in_word {
                words += 1;
            }
            in_word = !ws;
        }
        self.chars = chars;
        self.words = words;
        self.generation += 1;
    }

    /// Insert at the cursor. Normalises CR/CRLF → LF, TAB → 4 spaces, drops
    /// other control chars and AppKit function-key private-use chars.
    /// Returns bytes inserted (capped by [`MAX_DOC_BYTES`]).
    pub fn insert_str(&mut self, s: &str) -> usize {
        let room = MAX_DOC_BYTES.saturating_sub(self.text.len());
        if room == 0 || s.is_empty() {
            return 0;
        }
        let clean = s.chars().all(|c| (c >= ' ' && c != '\u{7f}' && !is_function_key(c)) || c == '\n');
        let inserted = if clean {
            let take = floor_boundary(s, room);
            self.text.insert_str(self.cursor, &s[..take]);
            take
        } else {
            let mut norm = String::with_capacity(s.len() + 8);
            let mut it = s.chars().peekable();
            while let Some(c) = it.next() {
                match c {
                    '\r' => {
                        if it.peek() == Some(&'\n') {
                            it.next();
                        }
                        norm.push('\n');
                    }
                    '\n' => norm.push('\n'),
                    '\t' => norm.push_str("    "),
                    c if c < ' ' || c == '\u{7f}' || is_function_key(c) => {}
                    c => norm.push(c),
                }
            }
            let take = floor_boundary(&norm, room);
            self.text.insert_str(self.cursor, &norm[..take]);
            take
        };
        if inserted > 0 {
            self.cursor += inserted;
            self.goal_col = None;
            self.reindex();
        }
        inserted
    }

    fn remove(&mut self, start: usize, end: usize) -> bool {
        if start >= end {
            return false;
        }
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.goal_col = None;
        self.reindex();
        true
    }

    pub fn backspace(&mut self) -> bool {
        self.remove(self.prev_boundary(self.cursor), self.cursor)
    }

    pub fn delete_forward(&mut self) -> bool {
        let end = self.next_boundary(self.cursor);
        let start = self.cursor;
        self.remove(start, end)
    }

    pub fn delete_word_left(&mut self) -> bool {
        self.remove(self.word_left_pos(), self.cursor)
    }

    pub fn delete_to_line_start(&mut self) -> bool {
        let ls = self.line_starts[self.cursor_line()];
        let start = if ls == self.cursor { self.prev_boundary(ls) } else { ls };
        self.remove(start, self.cursor)
    }

    fn prev_boundary(&self, i: usize) -> usize {
        self.text[..i].chars().next_back().map_or(0, |c| i - c.len_utf8())
    }

    fn next_boundary(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(self.text.len(), |c| i + c.len_utf8())
    }

    fn word_left_pos(&self) -> usize {
        let mut it = self.text[..self.cursor].char_indices().rev().peekable();
        while it.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let mut pos = it.peek().map_or(0, |(i, c)| i + c.len_utf8());
        while let Some((i, _)) = it.next_if(|(_, c)| !c.is_whitespace()) {
            pos = i;
        }
        pos
    }

    fn word_right_pos(&self) -> usize {
        let base = self.cursor;
        let mut it = self.text[base..].char_indices().peekable();
        while it.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        while it.next_if(|(_, c)| !c.is_whitespace()).is_some() {}
        it.peek().map_or(self.text.len(), |(i, _)| base + i)
    }

    fn jump(&mut self, to: usize) {
        self.cursor = to;
        self.goal_col = None;
    }

    pub fn move_left(&mut self) {
        self.jump(self.prev_boundary(self.cursor));
    }

    pub fn move_right(&mut self) {
        self.jump(self.next_boundary(self.cursor));
    }

    pub fn word_left(&mut self) {
        self.jump(self.word_left_pos());
    }

    pub fn word_right(&mut self) {
        self.jump(self.word_right_pos());
    }

    pub fn line_home(&mut self) {
        self.jump(self.line_starts[self.cursor_line()]);
    }

    pub fn line_end(&mut self) {
        let l = self.cursor_line();
        self.jump(self.line_starts[l] + self.line(l).len());
    }

    pub fn doc_start(&mut self) {
        self.jump(0);
    }

    pub fn doc_end(&mut self) {
        self.jump(self.text.len());
    }

    /// Move `delta` lines, remembering the desired column across short lines.
    pub fn move_vertical(&mut self, delta: isize) {
        let (l, _) = self.cursor_line_col();
        let goal = self.goal_col.unwrap_or_else(|| self.cursor_col_chars());
        let last = self.line_count() - 1;
        let target = l as isize + delta;
        if target < 0 {
            self.cursor = 0;
        } else if target as usize > last {
            self.cursor = self.text.len();
        } else {
            let t = target as usize;
            let line = self.line(t);
            let byte = line.char_indices().nth(goal).map_or(line.len(), |(b, _)| b);
            self.cursor = self.line_starts[t] + byte;
        }
        self.goal_col = Some(goal);
    }

    pub fn set_cursor(&mut self, byte: usize) {
        let mut b = byte.min(self.text.len());
        while !self.text.is_char_boundary(b) {
            b -= 1;
        }
        self.jump(b);
    }

    pub fn set_cursor_line_byte(&mut self, line: usize, byte_in_line: usize) {
        let l = line.min(self.line_count() - 1);
        let text = self.line(l);
        let mut b = byte_in_line.min(text.len());
        while !text.is_char_boundary(b) {
            b -= 1;
        }
        self.jump(self.line_starts[l] + b);
    }
}

fn is_function_key(c: char) -> bool {
    ('\u{F700}'..='\u{F8FF}').contains(&c)
}

fn floor_boundary(s: &str, max: usize) -> usize {
    if s.len() <= max {
        return s.len();
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// UTF-16 length of a UTF-8 slice (CoreText indexes in UTF-16 units).
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Byte offset of the char at UTF-16 index `idx` (clamped to `s.len()`).
pub fn byte_at_utf16(s: &str, idx: usize) -> usize {
    let mut u = 0;
    for (b, c) in s.char_indices() {
        if u >= idx {
            return b;
        }
        u += c.len_utf16();
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_and_lines() {
        let mut b = TextBuffer::new("");
        assert_eq!(b.line_count(), 1);
        assert_eq!(b.line(0), "");
        b.insert_str("hello\nwörld");
        assert_eq!(b.line_count(), 2);
        assert_eq!(b.line(1), "wörld");
        assert_eq!(b.cursor_line_col(), (1, "wörld".len()));
        assert_eq!(b.cursor_col_chars(), 5);
        assert_eq!(b.word_count(), 2);
        assert_eq!(b.char_count(), 11);
    }

    #[test]
    fn normalisation() {
        let mut b = TextBuffer::new("");
        b.insert_str("a\r\nb\rc\td\u{1}\u{F702}e");
        assert_eq!(b.text(), "a\nb\nc    de");
    }

    #[test]
    fn backspace_across_multibyte_and_lines() {
        let mut b = TextBuffer::new("é🦀\nx");
        let g = b.generation();
        assert!(b.backspace());
        assert!(b.generation() > g);
        assert!(b.backspace()); // removes '\n'
        assert_eq!(b.text(), "é🦀");
        assert!(b.backspace());
        assert_eq!(b.text(), "é");
        b.doc_start();
        assert!(!b.backspace());
        assert!(b.delete_forward());
        assert_eq!(b.text(), "");
    }

    #[test]
    fn vertical_motion_keeps_goal_column() {
        let mut b = TextBuffer::new("abcdef\nab\nabcdef");
        b.doc_start();
        for _ in 0..5 {
            b.move_right();
        }
        b.move_vertical(1);
        assert_eq!(b.cursor_line_col(), (1, 2));
        b.move_vertical(1);
        assert_eq!(b.cursor_line_col(), (2, 5));
        b.move_vertical(5);
        assert_eq!(b.cursor(), b.text().len());
        b.move_vertical(-9);
        assert_eq!(b.cursor(), 0);
    }

    #[test]
    fn word_motion_and_deletes() {
        let mut b = TextBuffer::new("alpha  beta gamma");
        b.word_left();
        assert_eq!(&b.text()[b.cursor()..], "gamma");
        b.word_left();
        assert_eq!(&b.text()[b.cursor()..], "beta gamma");
        b.word_right();
        assert_eq!(&b.text()[b.cursor()..], " gamma");
        b.doc_end();
        assert!(b.delete_word_left());
        assert_eq!(b.text(), "alpha  beta ");
        assert!(b.delete_to_line_start());
        assert_eq!(b.text(), "");
    }

    #[test]
    fn home_end_and_cursor_clamping() {
        let mut b = TextBuffer::new("one\ntwo🦀");
        b.line_home();
        assert_eq!(b.cursor_line_col(), (1, 0));
        b.line_end();
        assert_eq!(b.cursor_line_col(), (1, "two🦀".len()));
        b.set_cursor_line_byte(1, 4); // inside the 4-byte crab → floors to its start
        assert_eq!(b.cursor_line_col(), (1, 3));
        b.set_cursor(10_000);
        assert_eq!(b.cursor(), b.text().len());
    }

    #[test]
    fn utf16_mapping() {
        let s = "aé🦀b";
        assert_eq!(utf16_len(s), 5);
        assert_eq!(byte_at_utf16(s, 0), 0);
        assert_eq!(byte_at_utf16(s, 2), 3);
        assert_eq!(byte_at_utf16(s, 4), 7);
        assert_eq!(byte_at_utf16(s, 99), s.len());
    }

    #[test]
    fn respects_document_cap() {
        let mut b = TextBuffer::new("");
        let big = "x".repeat(MAX_DOC_BYTES + 10);
        assert_eq!(b.insert_str(&big), MAX_DOC_BYTES);
        assert_eq!(b.insert_str("more"), 0);
    }
}
