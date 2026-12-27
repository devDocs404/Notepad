//! The text, the selection and undo, without layout. Positions are UTF-16
//! units, as in `np_core::buffer`.

use np_core::buffer::{Buffer, Eol};
use np_core::lines;
use np_core::undo::{Change, History};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const CR: u16 = 13;
const LF: u16 = 10;

/// Units to a string of the same positions: half surrogates become U+FFFD,
/// which is one unit too.
pub(crate) fn lossy(t: &[u16]) -> String {
    char::decode_utf16(t.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    Space,
    Word,
    Other,
}

/// None: a mark that belongs to the character before it.
pub(crate) fn class(c: char) -> Option<Class> {
    match c {
        '\u{300}'..='\u{36F}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' => None,
        _ if c.is_whitespace() => Some(Class::Space),
        _ if c.is_alphanumeric() || c == '_' => Some(Class::Word),
        _ => Some(Class::Other),
    }
}

/// An edit as the view needs it, to keep its place: at `pos`, `removed` units became `inserted`.
pub(crate) struct Shift {
    pub pos: usize,
    pub removed: usize,
    pub inserted: usize,
}

pub struct Doc {
    buf: Buffer,
    pub hist: History,
    anchor: usize,
    caret: usize,
    /// At a place where a row wraps, the caret shows at the end of the upper row.
    pub(crate) upstream: bool,
    pub(crate) shifts: Vec<Shift>,
    /// Another one after each edit.
    pub(crate) rev: u64,
    /// Lines looked up since the text before their end changed: one repaint asks
    /// for the same screen of lines many times, and the buffer has to search for them.
    lines: RefCell<HashMap<usize, (Range<usize>, Eol)>>,
}

impl Doc {
    pub fn new(text: &[u16]) -> Doc {
        let mut hist = History::default();
        hist.reset();
        Doc { buf: Buffer::new(text), hist, anchor: 0, caret: 0, upstream: false, shifts: Vec::new(), rev: 0, lines: RefCell::default() }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buf
    }

    /// `buffer().line()`, fast for lines near each other.
    pub fn line(&self, n: usize) -> (Range<usize>, Eol) {
        let mut known = self.lines.borrow_mut();
        if let Some(l) = known.get(&n) {
            return l.clone();
        }
        let before = n.checked_sub(1).and_then(|p| known.get(&p));
        let near = before.and_then(|(r, eol)| {
            let start = r.end + eol.units().len();
            let t = self.buf.slice(start..start + 1024);
            let i = t.iter().position(|&u| u == CR || u == LF)?;
            let eol = match (t[i], t.get(i + 1)) {
                (LF, _) => Eol::Lf,
                (_, Some(&LF)) => Eol::CrLf,
                (_, Some(_)) => Eol::Cr,
                (_, None) => return None,
            };
            Some((start..start + i, eol))
        });
        let l = near.unwrap_or_else(|| self.buf.line(n));
        if known.len() > 4096 {
            known.clear();
        }
        known.insert(n, l.clone());
        l
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// The selection, first unit to last. Empty at the caret when nothing is selected.
    pub fn sel(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn has_sel(&self) -> bool {
        self.anchor != self.caret
    }

    pub fn selected(&self) -> Vec<u16> {
        self.buf.slice(self.sel())
    }

    pub fn select(&mut self, anchor: usize, caret: usize) {
        self.anchor = self.snap(anchor);
        self.caret = self.snap(caret);
        self.upstream = false;
        self.hist.caret_moved(self.caret);
    }

    pub fn move_to(&mut self, pos: usize, extend: bool) {
        let anchor = if extend { self.anchor } else { pos };
        self.select(anchor, pos);
    }

    /// Never inside a CRLF or a surrogate pair.
    fn snap(&self, pos: usize) -> usize {
        let pos = pos.min(self.buf.len());
        if pos == 0 || pos == self.buf.len() {
            return pos;
        }
        let t = self.buf.slice(pos - 1..pos + 1);
        let inside = (t[0] == CR && t[1] == LF) || ((0xD800..0xDC00).contains(&t[0]) && (0xDC00..0xE000).contains(&t[1]));
        pos - inside as usize
    }

    /// The line break that Enter and Paste use: the first one in the text, else the system's.
    pub fn eol(&self) -> &'static [u16] {
        match self.buf.line(0).1 {
            Eol::None if cfg!(windows) => Eol::CrLf.units(),
            Eol::None => Eol::Lf.units(),
            e => e.units(),
        }
    }

    // ------------------------------------------------------------ edits

    fn edit(&mut self, range: Range<usize>, with: &[u16]) -> bool {
        if range.is_empty() && with.is_empty() {
            return false;
        }
        let c = self.buf.replace(range, with);
        self.shift(c.pos, c.removed.len(), c.inserted.len());
        self.hist.record(c);
        true
    }

    /// Replaces `range`, wherever the selection is.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &[u16]) -> bool {
        self.hist.seal();
        let done = self.edit(range, with);
        self.hist.seal();
        done
    }

    /// Adds text at the end that is not the user's: no undo step, and the selection stays.
    pub(crate) fn append(&mut self, text: &[u16]) {
        let end = self.buf.len();
        self.buf.replace(end..end, text);
        self.changed(end);
        // The end may have been between a CR and its LF.
        (self.anchor, self.caret) = (self.snap(self.anchor), self.snap(self.caret));
    }

    /// The text from `pos` on is another one.
    fn changed(&mut self, pos: usize) {
        self.rev += 1;
        // A CR just before the edit may have got its LF.
        self.lines.get_mut().retain(|_, (r, eol)| r.end + eol.units().len() < pos);
    }

    fn shift(&mut self, pos: usize, removed: usize, inserted: usize) {
        self.shifts.push(Shift { pos, removed, inserted });
        self.changed(pos);
        self.caret = pos + inserted;
        self.anchor = self.caret;
        self.upstream = false;
    }

    /// Replaces the selection. Line breaks in `text` stay as they are.
    pub fn insert(&mut self, text: &[u16]) -> bool {
        self.edit(self.sel(), text)
    }

    /// `text` with the document's line breaks.
    pub(crate) fn with_breaks(&self, text: &[u16]) -> Vec<u16> {
        let eol = self.eol();
        let mut out = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            match text[i] {
                CR | LF => {
                    i += (text[i] == CR && text.get(i + 1) == Some(&LF)) as usize;
                    out.extend_from_slice(eol);
                }
                u => out.push(u),
            }
            i += 1;
        }
        out
    }

    /// Replaces the selection with text from elsewhere: its line breaks become the document's.
    pub fn paste(&mut self, text: &[u16]) -> bool {
        self.replace(self.sel(), &self.with_breaks(text))
    }

    /// A copy of the selected lines goes below them, and the selection moves into it.
    pub(crate) fn duplicate(&mut self) -> bool {
        let sel = self.sel();
        let (first, mut last) = (self.buf.line_of(sel.start), self.buf.line_of(sel.end));
        // A selection that ends at the start of a line leaves that line out.
        last -= (last > first && self.buf.line_start(last) == sel.end) as usize;
        let end = self.buf.line(last).0.end;
        let mut with = self.eol().to_vec();
        with.extend(self.buf.slice(self.buf.line_start(first)..end));
        let (anchor, caret) = (self.anchor + with.len(), self.caret + with.len());
        let done = self.replace(end..end, &with);
        self.select(anchor, caret);
        done
    }

    pub fn enter(&mut self) -> bool {
        self.insert(self.eol())
    }

    /// Tab indents the selected lines when they are more than one, else goes to
    /// the next stop. Shift+Tab takes one step of indent off.
    pub fn tab(&mut self, outdent: bool) -> bool {
        let sel = self.sel();
        let unit = lines::indent_unit(&self.buf.slice(0..64 << 10));
        let (first, last) = (self.buf.line_of(sel.start), self.buf.line_of(sel.end));
        let start = self.buf.line_start(first);
        if outdent || first != last {
            let t = self.buf.slice(start..self.buf.line(last).0.end);
            let Some(e) = lines::indent(&t, sel.start - start, sel.end - start, &unit, outdent) else { return false };
            self.edit(start + e.start..start + e.end, &e.with);
            self.anchor = start + e.sel.0;
            self.caret = start + e.sel.1;
            return true;
        }
        match lines::spaces_for_tab(&unit, sel.start - start) {
            Some(n) => self.insert(&vec![32; n]),
            None => self.insert(&[9]),
        }
    }

    /// Backspace and Delete: the selection, or one character or word.
    pub fn delete(&mut self, back: bool, word: bool) -> bool {
        let range = if self.has_sel() {
            self.sel()
        } else {
            let to = match (back, word) {
                // Backspace takes the last mark off a letter that was typed in
                // parts, but an emoji or a line break goes whole.
                (true, false) => self.back_one(),
                (true, true) => self.prev_word(self.caret),
                (false, false) => self.next_char(self.caret),
                (false, true) => self.next_word(self.caret),
            };
            to.min(self.caret)..to.max(self.caret)
        };
        self.edit(range, &[])
    }

    fn back_one(&self) -> usize {
        let at = self.prev_char(self.caret);
        let t = lossy(&self.buf.slice(at..self.caret));
        match t.chars().next_back() {
            Some(last @ '\u{300}'..='\u{36F}') => self.caret - last.len_utf16(),
            _ => at,
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(c) = self.hist.pop_undo() else { return false };
        self.buf.revert(&c);
        self.shift(c.pos, c.inserted.len(), c.removed.len());
        self.hist.undone(c);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(c): Option<Change> = self.hist.pop_redo() else { return false };
        self.buf.apply(&c);
        self.shift(c.pos, c.removed.len(), c.inserted.len());
        self.hist.redone(c);
        true
    }

    // ------------------------------------------------------------ places

    /// The next caret place: over a whole character as people see it, or a line break.
    pub fn next_char(&self, pos: usize) -> usize {
        if pos >= self.buf.len() {
            return self.buf.len();
        }
        let (line, eol) = self.buf.line(self.buf.line_of(pos));
        if pos >= line.end {
            return line.end + eol.units().len();
        }
        let mut n = 64;
        loop {
            let end = (pos + n).min(line.end);
            let t = lossy(&self.buf.slice(pos..end));
            let g = t.graphemes(true).next().map_or(1, units);
            if pos + g < end || end == line.end {
                return pos + g;
            }
            n *= 4;
        }
    }

    pub fn prev_char(&self, pos: usize) -> usize {
        let pos = pos.min(self.buf.len());
        if pos == 0 {
            return 0;
        }
        let n = self.buf.line_of(pos);
        let start = self.buf.line_start(n);
        if pos == start {
            return self.buf.line(n - 1).0.end;
        }
        let mut n = 256;
        loop {
            let from = pos.saturating_sub(n).max(start);
            let t = lossy(&self.buf.slice(from..pos));
            let g = t.graphemes(true).next_back().map_or(1, units);
            if pos - g > from || from == start {
                return pos - g;
            }
            n *= 4;
        }
    }

    /// From `pos` over the characters that `f` accepts, not past `end`.
    fn skip(&self, mut pos: usize, end: usize, f: impl Fn(char) -> bool) -> usize {
        while pos < end {
            let mut to = (pos + 512).min(end);
            let mut t = self.buf.slice(pos..to);
            if to < end && t.len() > 1 && (0xD800..0xDC00).contains(&t[t.len() - 1]) {
                t.pop();
                to -= 1;
            }
            for c in lossy(&t).chars() {
                if !f(c) {
                    return pos;
                }
                pos += c.len_utf16();
            }
            pos = to;
        }
        end
    }

    /// Back from `pos` over the characters that `f` accepts, not past `start`.
    fn skip_back(&self, mut pos: usize, start: usize, f: impl Fn(char) -> bool) -> usize {
        while pos > start {
            let mut from = pos.saturating_sub(512).max(start);
            let mut t = self.buf.slice(from..pos);
            if from > start && t.len() > 1 && (0xDC00..0xE000).contains(&t[0]) {
                t.remove(0);
                from += 1;
            }
            for c in lossy(&t).chars().rev() {
                if !f(c) {
                    return pos;
                }
                pos -= c.len_utf16();
            }
            pos = from;
        }
        start
    }

    fn class_at(&self, pos: usize) -> Option<Class> {
        lossy(&self.buf.slice(pos..pos + 2)).chars().next().map(|c| class(c).unwrap_or(Class::Other))
    }

    /// The start of the next word, as on Windows. A line end is a stop.
    pub fn next_word(&self, pos: usize) -> usize {
        let (line, _) = self.buf.line(self.buf.line_of(pos));
        if pos >= line.end {
            return self.next_char(pos);
        }
        let own = self.class_at(pos);
        let end = if own == Some(Class::Space) { pos } else { self.skip(pos, line.end, |c| class(c).is_none() || class(c) == own) };
        self.skip(end, line.end, |c| class(c) == Some(Class::Space))
    }

    pub fn prev_word(&self, pos: usize) -> usize {
        let start = self.buf.line_start(self.buf.line_of(pos));
        if pos <= start {
            return self.prev_char(pos);
        }
        let end = self.skip_back(pos, start, |c| class(c) == Some(Class::Space));
        if end == start {
            return start;
        }
        let own = self.class_at(self.prev_char(end));
        self.skip_back(end, start, |c| class(c).is_none() || class(c) == own)
    }

    /// The word, run of spaces or run of signs around `pos` (double-click).
    pub fn word_at(&self, pos: usize) -> Range<usize> {
        let (line, _) = self.buf.line(self.buf.line_of(pos));
        if line.is_empty() {
            return line;
        }
        // At a line end it is the word before.
        let at = if pos >= line.end { self.prev_char(line.end) } else { pos };
        let own = self.class_at(at);
        let same = |c: char| class(c).is_none() || class(c) == own;
        self.skip_back(at, line.start, same)..self.skip(at, line.end, same)
    }

    /// The line around `pos` with its line break (triple-click).
    pub fn line_at(&self, pos: usize) -> Range<usize> {
        let n = self.buf.line_of(pos);
        self.buf.line_start(n)..self.buf.line_start(n + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn doc(s: &str, at: usize) -> Doc {
        let mut d = Doc::new(&w(s));
        d.select(at, at);
        d
    }

    fn text(d: &Doc) -> String {
        String::from_utf16(&d.buf.to_vec()).unwrap()
    }

    #[test]
    fn typing_joins_into_words_for_undo() {
        let mut d = doc("", 0);
        for c in "one two".encode_utf16() {
            d.insert(&[c]);
        }
        assert_eq!(text(&d), "one two");
        d.undo();
        assert_eq!((text(&d).as_str(), d.caret()), ("one ", 4));
        d.undo();
        assert_eq!(text(&d), "");
        d.redo();
        d.redo();
        assert_eq!((text(&d).as_str(), d.caret()), ("one two", 7));
        assert!(!d.redo());
    }

    #[test]
    fn typing_replaces_the_selection_and_undo_brings_it_back() {
        let mut d = doc("hello world", 0);
        d.select(11, 6);
        d.insert(&w("X"));
        assert_eq!((text(&d).as_str(), d.caret()), ("hello X", 7));
        d.undo();
        assert_eq!(text(&d), "hello world");
    }

    #[test]
    fn enter_and_paste_use_the_line_break_of_the_text() {
        let mut d = doc("a\nb", 3);
        d.enter();
        d.paste(&w("x\r\ny\rz"));
        assert_eq!(text(&d), "a\nb\nx\ny\nz");
        let mut d = doc("a\r\nb\nc", 0);
        d.enter();
        assert_eq!(text(&d), "\r\na\r\nb\nc", "the other breaks stay");
    }

    #[test]
    fn the_caret_steps_over_whole_characters() {
        // A family emoji, e + accent, a flag, CRLF.
        let s = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}e\u{301}\u{1F1EF}\u{1F1F5}\r\nz";
        let d = doc(s, 0);
        let mut stops = vec![0];
        while *stops.last().unwrap() < d.buf.len() {
            stops.push(d.next_char(*stops.last().unwrap()));
        }
        assert_eq!(stops, [0, 8, 10, 14, 16, 17]);
        let mut back = vec![17];
        while *back.last().unwrap() > 0 {
            back.push(d.prev_char(*back.last().unwrap()));
        }
        back.reverse();
        assert_eq!(back, stops);
        assert_eq!(d.snap(1), 0, "not inside a pair");
        assert_eq!(d.snap(15), 14, "not inside a CRLF");
    }

    #[test]
    fn backspace_takes_a_mark_an_emoji_or_a_line_break() {
        let mut d = doc("e\u{301}", 2);
        d.delete(true, false);
        assert_eq!(text(&d), "e");
        let mut d = doc("a\u{1F468}\u{200D}\u{1F469}", 6);
        d.delete(true, false);
        assert_eq!(text(&d), "a");
        let mut d = doc("a\r\nb", 3);
        d.delete(true, false);
        assert_eq!(text(&d), "ab");
        let mut d = doc("a\r\nb", 1);
        d.delete(false, false);
        assert_eq!(text(&d), "ab");
        assert!(!doc("a", 0).delete(true, false));
        assert!(!doc("a", 1).delete(false, false));
    }

    #[test]
    fn words_as_on_windows() {
        let s = "let foo_1 = (bar);  \nnext";
        let d = doc(s, 0);
        let mut p = 0;
        let mut stops = Vec::new();
        while p < d.buf.len() {
            p = d.next_word(p);
            stops.push(p);
        }
        assert_eq!(stops, [4, 10, 12, 13, 16, 20, 21, 25]);
        let mut stops = Vec::new();
        while p > 0 {
            p = d.prev_word(p);
            stops.push(p);
        }
        assert_eq!(stops, [21, 20, 16, 13, 12, 10, 4, 0]);
        assert_eq!(d.word_at(6), 4..9);
        assert_eq!(d.word_at(25), 21..25);
        assert_eq!(d.line_at(3), 0..21);
    }

    #[test]
    fn a_long_word_is_one_word() {
        let s = format!("{} x", "\u{1D400}b".repeat(3000));
        let d = doc(&s, 0);
        assert_eq!(d.next_word(0), 9001);
        assert_eq!(d.prev_word(9000), 0);
        assert_eq!(d.word_at(4500), 0..9000);
    }

    #[test]
    fn duplicate_copies_whole_lines_and_moves_into_them() {
        let mut d = doc("a\nbc\nd", 0);
        d.select(3, 5);
        d.duplicate();
        assert_eq!((text(&d).as_str(), d.sel()), ("a\nbc\nbc\nd", 6..8));
        let mut d = doc("a\nbc", 3);
        d.duplicate();
        assert_eq!((text(&d).as_str(), d.caret()), ("a\nbc\nbc", 6));
    }

    #[test]
    fn tab_indents_lines_or_goes_to_the_next_stop() {
        let mut d = doc("a\n  b\n  c\nd", 6);
        d.select(6, 11);
        d.tab(false);
        assert_eq!(text(&d), "a\n  b\n    c\n  d");
        d.tab(true);
        assert_eq!(text(&d), "a\n  b\n  c\nd");
        let mut d = doc("ab", 1);
        d.tab(false);
        assert_eq!(text(&d), "a\tb");
        assert!(!doc("ab", 1).tab(true));
    }
}
