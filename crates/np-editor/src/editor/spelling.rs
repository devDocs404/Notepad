//! Marks under misspelled words, and the word that is being typed.

use super::{Editor, MOST_COLORED};
use np_core::syntax::{self, Kind};
use np_core::words;
use std::ops::Range;
use std::rc::Rc;
use suite_ui::{Canvas, Rect};

/// Who knows the words. The editor asks again for each word that is on screen, so answers have to be at hand.
pub trait Spelling {
    /// False too while it does not know yet: then `version` changes later.
    fn wrong(&self, word: &str) -> bool;
    fn version(&self) -> u64;
}

/// More text than this on one screen is not checked.
const MOST: usize = 64 << 10;

#[derive(Default)]
pub(super) struct Spelled {
    pub by: Option<Rc<dyn Spelling>>,
    /// Leave out the code and the addresses of a Markdown text.
    markdown: bool,
    /// The revision, the text and the answers that `wrong` is for.
    key: Option<(u64, Range<usize>, u64)>,
    wrong: Vec<Range<usize>>,
}

impl Editor {
    /// Marks the words that `by` calls wrong. None: no marks.
    pub fn set_spelling(&mut self, by: Option<Rc<dyn Spelling>>, markdown: bool) {
        self.spelled = Spelled { by, markdown, ..Spelled::default() };
    }

    /// Looks up the words between these places, which are on screen.
    pub(super) fn spell(&mut self, shown: Range<usize>) {
        let Some(by) = self.spelled.by.clone() else { return };
        let key = Some((self.doc.rev, shown.clone(), by.version()));
        if self.spelled.key == key {
            return;
        }
        self.spelled.key = key;
        self.spelled.wrong.clear();
        if shown.len() > MOST.min(MOST_COLORED) {
            return;
        }
        let mut t = self.doc.buffer().slice(shown.clone());
        if self.spelled.markdown {
            for (a, b, role) in self.spans(Kind::Markdown, shown.clone()) {
                if matches!(role, syntax::STRING | syntax::COMMENT) {
                    t[a.max(shown.start) - shown.start..b.min(shown.end) - shown.start].fill(32);
                }
            }
        }
        self.spelled.wrong = words::to_check(&t).into_iter().filter(|w| by.wrong(&w.1)).map(|(r, _)| r.start + shown.start..r.end + shown.start).collect();
    }

    /// The words to mark. Not the one that is still being typed.
    pub(super) fn misspelled(&self) -> Vec<Range<usize>> {
        let caret = (self.typing && self.focused).then(|| self.doc.caret());
        self.spelled.wrong.iter().filter(|r| caret.is_none_or(|c| c < r.start || c > r.end)).cloned().collect()
    }

    /// The misspelled word around the caret.
    pub fn misspelled_here(&self) -> Option<Range<usize>> {
        let c = self.doc.caret();
        let now = self.spelled.key.as_ref().is_some_and(|k| k.0 == self.doc.rev);
        self.spelled.wrong.iter().find(|r| now && r.start <= c && c <= r.end).cloned()
    }

    /// The word that the user types just now, up to the caret at its end.
    pub fn typed_word(&self) -> Option<Range<usize>> {
        const LONGEST: usize = 64;
        if !self.typing || !self.focused || self.read_only || self.preedit.is_some() || self.doc.has_sel() {
            return None;
        }
        let (b, caret) = (self.doc.buffer(), self.doc.caret());
        if b.slice(caret..(caret + 1).min(b.len())).first().is_some_and(|&u| words::in_word(u)) {
            return None;
        }
        let from = caret.saturating_sub(LONGEST);
        let n = b.slice(from..caret).iter().rev().take_while(|&&u| words::in_word(u)).count();
        (n > 0 && n < LONGEST).then(|| caret - n..caret)
    }

    /// Puts `with` in place of a word, as one undo step. The caret goes behind it.
    pub fn replace_word(&mut self, word: Range<usize>, with: &str) {
        if self.read_only {
            return;
        }
        self.goal = None;
        self.typing = false;
        self.doc.hist.seal();
        self.doc.select(word.start, word.end);
        self.doc.paste(&with.encode_utf16().collect::<Vec<_>>());
        self.doc.hist.seal();
        self.after();
    }

    /// The misspelled word at this place in the window, in logical pixels, and its box.
    pub fn misspelled_at(&mut self, (x, y): (f32, f32)) -> Option<(Range<usize>, Rect)> {
        if self.spelled.wrong.is_empty() {
            return None;
        }
        let k = self.scale;
        let at = self.pos_at(x * k - self.corner.0, y * k - self.corner.1).0;
        let word = self.spelled.wrong.iter().find(|r| r.start <= at && at <= r.end)?.clone();
        let b = self.word_box(word.clone())?;
        b.contains((x, y)).then_some((word, b))
    }

    /// Where a word shows in the window, in logical pixels: up to its end or that of its row. None: scrolled away.
    pub fn word_box(&mut self, word: Range<usize>) -> Option<Rect> {
        let (p, row) = self.row_at(word.start, false);
        let y = self.visible().iter().find(|s| s.p == p)?.y + row as f32 * self.row_h;
        if y < -0.5 || y + self.row_h > self.view_h() + 0.5 {
            return None;
        }
        let para = self.para(p);
        let (a, b) = (para.x_of(row, word.start - p.start), para.x_of(row, (word.end.min(p.end) - p.start).min(para.rows[row].end)));
        let x = self.text_x() - self.left + a.min(b);
        if x < self.gutter() || x > self.size.0 - self.bar() {
            return None;
        }
        let k = self.scale;
        Some(Rect::new((self.corner.0 + x) / k, (self.corner.1 + y) / k, (a - b).abs() / k, self.row_h / k))
    }
}

/// A soft, round wave under a word. It runs on through the row, so it stays still while the word grows.
pub(super) fn wave(out: &mut dyn Canvas, (from, to): (f32, f32), y: f32, scale: f32, color: u32) {
    let long = 7.0 * scale;
    let steps = ((to - from) / long * 10.0).ceil().max(1.0) as usize;
    let at = |i: usize| from + (to - from) * i as f32 / steps as f32;
    let line = (0..=steps).map(at).map(|x| (x, y + scale * 1.2 * (x / long * std::f32::consts::TAU).sin())).collect();
    out.strokes(&[line], 1.5 * scale, color);
}
