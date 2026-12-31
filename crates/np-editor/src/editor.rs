//! The widget: what is on screen, and what keys, mouse and input methods do.
//!
//! Scrolling starts from the piece of text at the top of the view, never from a
//! total height, so opening or editing a huge file lays out one screen. A line
//! longer than `PIECE` is cut into pieces that start a new row: shaping costs
//! time for each character, and one line can be a whole 5 MB file.

mod access;
mod frame;
mod search;
mod spelling;

pub use spelling::Spelling;

use crate::doc::{lossy, Doc};
use crate::find::Query;
use crate::keys::{command, Cmd, Key, Mods, Move};
use np_core::syntax::{self, Kind};
use np_core::{lines, undo};
use std::cell::OnceCell;
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};
use suite_theme::{Colors, Syntax};
use suite_ui::{Canvas, Clipboard, Face, Fonts, Para, Rect, Row, Span, Style};

const PIECE: usize = 4096;
/// A piece ends after a space when there is one this near.
const LOOK_BACK: usize = 256;
const BLINK: Duration = Duration::from_millis(530);
/// The caret stops blinking this long after the last key, so an idle window does nothing.
const BLINK_FOR: Duration = Duration::from_secs(5);
const DRAG_STEP: Duration = Duration::from_millis(30);

/// How far up the start of a comment is looked for: as many lines as `syntax::spans` reads.
const LINES_ABOVE: usize = 200;
/// More text than this on one screen has no colors: such lines are mostly longer than `syntax` reads.
const MOST_COLORED: usize = 1 << 20;
/// How far a bracket's partner is looked for, as `lines::match_bracket` does.
const BRACKET: usize = 1 << 20;

/// A line, or a part of a very long one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    start: usize,
    end: usize,
    line: usize,
    /// Which part of the line.
    part: usize,
    /// The line ends here.
    last: bool,
}

impl Piece {
    fn new(d: &Doc, line: usize, part: usize) -> Piece {
        let (l, _) = d.line(line);
        let (start, end) = (Piece::cut(d, &l, part), Piece::cut(d, &l, part + 1));
        Piece { start, end, line, part, last: end == l.end }
    }

    /// Where part `part` of the line starts. Depends only on the text near there.
    fn cut(d: &Doc, line: &Range<usize>, part: usize) -> usize {
        let at = line.start + part * PIECE;
        if part == 0 || at >= line.end {
            return at.min(line.end);
        }
        let t = d.buffer().slice(at - LOOK_BACK..at + 1);
        // Typing further up moves the text under `at`. Not the last space but the one that
        // the text after it picks: it stays the same for many keys, and so do all pieces below.
        let pick = |i: &usize| t[i + 1..(i + 9).min(LOOK_BACK)].iter().fold(0u32, |h, &u| (h.rotate_left(5) ^ u as u32).wrapping_mul(0x9E37_79B9));
        if let Some(i) = (0..LOOK_BACK).filter(|&i| t[i] == 32 || t[i] == 9).max_by_key(pick) {
            return at - LOOK_BACK + i + 1;
        }
        at - (0xDC00..0xE000).contains(&t[LOOK_BACK]) as usize
    }

    fn at(d: &Doc, pos: usize) -> Piece {
        let line = d.buffer().line_of(pos);
        let mut p = Piece::new(d, line, (pos - d.line(line).0.start) / PIECE);
        if pos >= p.end && !p.last {
            p = Piece::new(d, line, p.part + 1);
        }
        // At the end of a line whose length is a whole number of pieces.
        if p.start == p.end && p.part > 0 {
            p = Piece::new(d, line, p.part - 1);
        }
        p
    }

    fn next(self, d: &Doc) -> Option<Piece> {
        if !self.last {
            Some(Piece::new(d, self.line, self.part + 1))
        } else {
            (self.line + 1 < d.buffer().line_count()).then(|| Piece::new(d, self.line + 1, 0))
        }
    }

    fn prev(self, d: &Doc) -> Option<Piece> {
        if self.part > 0 {
            Some(Piece::new(d, self.line, self.part - 1))
        } else {
            (self.line > 0).then(|| Piece::at(d, d.line(self.line - 1).0.end))
        }
    }
}

/// Text that an input method is still composing, shown at the caret.
struct Preedit {
    text: Vec<u16>,
    /// The caret in it, in units. None: hidden.
    caret: Option<usize>,
}

enum Drag {
    /// Selecting: what the first click took (a place, a word or a line).
    Select(Range<usize>, Grain),
    /// A scroll bar's thumb, held this far from its start.
    Vertical(f32),
    Horizontal(f32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grain {
    Char,
    Word,
    Line,
}

/// A piece as it is on screen, and for screen readers once they need it.
struct Shape {
    para: Para,
    runs: OnceCell<Vec<access::Run>>,
}

impl std::ops::Deref for Shape {
    type Target = Para;
    fn deref(&self) -> &Para {
        &self.para
    }
}

/// A piece in the view, with the top of its first row.
struct Shown {
    p: Piece,
    shape: Rc<Shape>,
    y: f32,
}

/// Two places in the text.
type Pair = Option<(usize, usize)>;

/// The colored parts of the lines on screen.
#[derive(Default)]
struct Colored {
    /// The revision and the text they are for.
    key: Option<(u64, Range<usize>)>,
    /// `syntax::Span`s, with places in the whole text.
    spans: Vec<syntax::Span>,
}

pub struct Editor {
    pub doc: Doc,
    colors: Colors,
    syntax: Option<(Kind, Syntax)>,
    colored: Colored,
    fonts: Fonts,
    read_only: bool,
    line_numbers: bool,
    /// The height of a row, in sizes of the font.
    line_height: f32,
    ligatures: bool,
    digit_w: f32,
    marks: Option<search::Marks>,
    /// The next frame starts the pulse; how much is left of it.
    pulse: (bool, f32),
    counted: Option<(u64, Query, usize)>,
    /// The bracket at the caret and its partner, for a revision and a caret.
    brackets: Option<(u64, usize, Pair)>,
    /// The text runs of the last frame, in the order of the text.
    given: Vec<access::Given>,
    /// Pixels.
    size: (f32, f32),
    scale: f32,
    points: f32,
    wrap: bool,
    row_h: f32,
    baseline: f32,
    /// The top of the view: a place in the piece shown there, and pixels scrolled off that piece.
    top: usize,
    off: f32,
    /// Pixels scrolled off on the left, without wrapping, and the widest row seen.
    left: f32,
    widest: f32,
    /// Shapes by their text, so that an edit shapes only what it changed.
    paras: FxHashMap<Vec<u16>, Rc<Shape>>,
    /// The same by where the piece starts and ends, for one revision: one frame asks many times.
    pieces: (u64, FxHashMap<(usize, usize), Rc<Shape>>),
    /// The width that they are wrapped at.
    wrapped_at: f32,
    /// Up and Down keep to this x.
    goal: Option<f32>,
    preedit: Option<Preedit>,
    drag: Option<Drag>,
    mouse: (f32, f32),
    drag_at: Option<Instant>,
    focused: bool,
    touched: Instant,
    spelled: spelling::Spelled,
    /// The last thing the user did was to type or delete.
    typing: bool,
    /// Its corner in the window. Pixels.
    corner: (f32, f32),
}

impl Editor {
    pub fn new(text: &[u16], fonts: Fonts, colors: Colors) -> Editor {
        let mut e = Editor {
            doc: Doc::new(text),
            colors,
            syntax: None,
            colored: Colored::default(),
            fonts,
            read_only: false,
            line_numbers: false,
            // The suite's text rhythm: 14 px text on 20 px rows.
            line_height: 20.0 / 14.0,
            ligatures: true,
            digit_w: 0.0,
            marks: None,
            pulse: (false, 0.0),
            counted: None,
            brackets: None,
            given: Vec::new(),
            size: (0.0, 0.0),
            scale: 1.0,
            points: 11.0,
            wrap: false,
            row_h: 1.0,
            baseline: 0.0,
            top: 0,
            off: 0.0,
            left: 0.0,
            widest: 0.0,
            paras: FxHashMap::default(),
            pieces: Default::default(),
            wrapped_at: 0.0,
            goal: None,
            preedit: None,
            drag: None,
            mouse: (0.0, 0.0),
            drag_at: None,
            focused: true,
            touched: Instant::now(),
            spelled: spelling::Spelled::default(),
            typing: false,
            corner: (0.0, 0.0),
        };
        e.measure();
        e
    }

    // ------------------------------------------------------------ the text

    pub fn text(&self) -> Vec<u16> {
        self.doc.buffer().to_vec()
    }

    /// Another document: nothing to undo, the caret at the start.
    pub fn set_text(&mut self, text: &[u16]) {
        let rev = self.doc.rev;
        self.doc = Doc::new(text);
        self.doc.rev = rev + 1;
        self.preedit = None;
        self.drag = None;
        self.goal = None;
        self.top = 0;
        self.off = 0.0;
        self.left = 0.0;
        self.relayout();
    }

    /// Changes the text to `text` as one undo step. The caret and the view keep their lines.
    pub fn replace_text(&mut self, text: &[u16]) {
        if let Some(c) = undo::diff(&self.text(), text) {
            self.swap(c.pos..c.pos + c.removed.len(), &c.inserted);
        }
    }

    /// Adds text that came into the file, which is no undo step. A view of the end stays there.
    pub fn append(&mut self, text: &[u16]) {
        let mut p = self.top_piece();
        let mut y = -self.off;
        let at_end = loop {
            y += self.height(p);
            if y > self.view_h() + 1.0 {
                break false;
            }
            match p.next(&self.doc) {
                Some(q) => p = q,
                None => break true,
            }
        };
        self.doc.append(text);
        self.settle();
        if at_end {
            self.scroll_to_end();
        }
    }

    /// Puts text in place of the selection, as one undo step and with the document's line breaks.
    pub fn insert(&mut self, text: &[u16]) {
        if !self.read_only {
            self.goal = None;
            self.typing = false;
            self.doc.paste(text);
            self.after();
        }
    }

    /// One undo step anywhere in the text: the caret and the view keep their lines.
    fn swap(&mut self, range: Range<usize>, with: &[u16]) {
        let place = |d: &Doc, pos: usize| {
            let line = d.buffer().line_of(pos);
            (line, pos - d.buffer().line_start(line))
        };
        let (caret, top) = (place(&self.doc, self.doc.caret()), place(&self.doc, self.top));
        self.goal = None;
        if !self.doc.replace(range, with) {
            return;
        }
        self.doc.shifts.clear();
        let back = |d: &Doc, (line, col): (usize, usize)| {
            let l = d.line(line.min(d.buffer().line_count() - 1)).0;
            (l.start + col).min(l.end)
        };
        let caret = back(&self.doc, caret);
        self.doc.select(caret, caret);
        self.top = back(&self.doc, top);
        self.settle();
        self.fill_bottom();
    }

    /// The text differs from what `mark_saved` or `set_text` saw last.
    pub fn modified(&self) -> bool {
        self.doc.hist.modified()
    }

    pub fn mark_saved(&mut self) {
        self.doc.hist.mark_saved();
    }

    /// No undo brings back a saved text: the file is gone or never was.
    pub fn mark_unsaved(&mut self) {
        self.doc.hist.forget_saved();
    }

    /// Another number after each edit.
    pub fn revision(&self) -> u64 {
        self.doc.rev
    }

    /// The caret's line and column, from 1. A column is a UTF-16 unit, as in Windows' Notepad.
    pub fn position(&self) -> (usize, usize) {
        let (b, caret) = (self.doc.buffer(), self.doc.caret());
        let line = b.line_of(caret);
        (line + 1, caret - b.line_start(line) + 1)
    }

    pub fn selection(&self) -> Range<usize> {
        self.doc.sel()
    }

    /// Selects and shows.
    pub fn select(&mut self, r: Range<usize>) {
        self.goal = None;
        self.typing = false;
        self.doc.select(r.start, r.end);
        self.after();
    }

    /// The caret to the start of a line, from 1. False when there is no such line.
    pub fn goto_line(&mut self, line: usize) -> bool {
        let there = (1..=self.line_count()).contains(&line);
        if there {
            let at = self.doc.buffer().line_start(line - 1);
            self.select(at..at);
        }
        there
    }

    /// In UTF-16 units.
    pub fn length(&self) -> usize {
        self.doc.buffer().len()
    }

    pub fn slice(&self, r: Range<usize>) -> Vec<u16> {
        self.doc.buffer().slice(r)
    }

    pub fn line_count(&self) -> usize {
        self.doc.buffer().line_count()
    }

    pub fn eol_label(&self) -> &'static str {
        match self.doc.eol() {
            [13, 10] => "Windows (CRLF)",
            [13] => "Macintosh (CR)",
            _ => "Unix (LF)",
        }
    }

    // ------------------------------------------------------------ settings
    // Setting what is set already costs nothing.

    /// The size in pixels, and the screen's scale (1.0 at 96 DPI).
    fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let size = (width as f32, height as f32);
        if (size, scale) == (self.size, self.scale) {
            return;
        }
        self.size = size;
        if scale != self.scale {
            self.scale = scale;
            self.measure();
            self.relayout();
        }
        self.settle();
        self.fill_bottom();
        self.scroll_x(self.left);
    }

    pub fn set_font_size(&mut self, points: f32) {
        let points = points.clamp(4.0, 200.0);
        if points != self.points {
            self.points = points;
            self.fonts_changed();
        }
    }

    /// The height of a row, in sizes of the font: 1.0 to 2.5.
    pub fn set_line_height(&mut self, factor: f32) {
        let factor = factor.clamp(1.0, 2.5);
        if factor != self.line_height {
            self.line_height = factor;
            self.fonts_changed();
        }
    }

    /// Off: signs like `=>` and `!=` stay apart in fonts that join them.
    pub fn set_ligatures(&mut self, on: bool) {
        if on != self.ligatures {
            self.ligatures = on;
            self.relayout();
        }
    }

    /// Another font: measures and lays out again.
    pub fn fonts_changed(&mut self) {
        self.measure();
        self.relayout();
    }

    pub fn set_colors(&mut self, colors: Colors) {
        self.colors = colors;
    }

    /// Colors for code. None: plain text.
    pub fn set_syntax(&mut self, kind: Option<Kind>, colors: Syntax) {
        if self.syntax.map(|s| s.0) != kind {
            self.colored = Colored::default();
        }
        self.syntax = kind.map(|k| (k, colors));
    }

    pub fn set_line_numbers(&mut self, on: bool) {
        self.line_numbers = on;
        self.settle();
    }

    /// The text can be read, selected and copied, but the user cannot change it.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
        if on {
            self.preedit = None;
        }
    }

    pub fn wrap(&self) -> bool {
        self.wrap
    }

    pub fn set_wrap(&mut self, on: bool) {
        if on != self.wrap {
            self.wrap = on;
            self.left = 0.0;
            self.relayout();
        }
    }

    fn set_focus(&mut self, on: bool) {
        self.focused = on;
        self.typing = false;
        self.preedit = None;
        self.drag = None;
        self.touched = Instant::now();
    }

    fn px(&self) -> f32 {
        self.points * 96.0 / 72.0 * self.scale
    }

    fn measure(&mut self) {
        let size = self.px();
        let (up, down) = self.fonts.metrics(Style::new(Face::Mono, size));
        self.row_h = (size * self.line_height).max(up + down).round();
        self.baseline = ((self.row_h - up - down) / 2.0 + up).round();
        self.digit_w = self.fonts.para(&[b'9' as u16], Style::new(Face::Mono, size), None).size().0;
    }

    /// Everything on screen has another shape. The text at the top stays there.
    fn relayout(&mut self) {
        self.paras.clear();
        self.pieces.1.clear();
        self.wrapped_at = self.view_w();
        self.widest = 0.0;
        let p = Piece::at(&self.doc, self.top);
        let row = self.para(p).row_of(self.top - p.start, false);
        self.set_top(p, row as f32 * self.row_h);
        self.fill_bottom();
    }

    /// After an edit or a new size: the top of the view is a row of its piece, wrapped as wide as the view is now.
    fn settle(&mut self) {
        if self.wrap && self.wrapped_at != self.view_w() {
            return self.relayout();
        }
        let p = self.top_piece();
        let h = self.height(p);
        self.set_top(p, self.off.min(h - self.row_h));
    }

    /// The width of the line numbers. Room for three digits, so that it seldom changes.
    fn gutter(&self) -> f32 {
        if !self.line_numbers {
            return 0.0;
        }
        let digits = self.line_count().ilog10().max(2) + 1;
        (22.0 * self.scale + digits as f32 * self.digit_w).ceil() + 1.0
    }

    /// Where a row starts that is not scrolled sideways.
    fn text_x(&self) -> f32 {
        self.gutter() + self.pad()
    }

    fn pad(&self) -> f32 {
        (8.0 * self.scale).round()
    }

    fn bar(&self) -> f32 {
        (12.0 * self.scale).round()
    }

    fn view_w(&self) -> f32 {
        (self.size.0 - self.gutter() - self.pad() * 2.0 - self.bar()).max(self.row_h)
    }

    /// The height for text. The row for the horizontal bar is always kept without wrapping.
    fn view_h(&self) -> f32 {
        (self.size.1 - if self.wrap { 0.0 } else { self.bar() }).max(self.row_h)
    }

    // ------------------------------------------------------------ layout

    /// The composed text of an input method, if it is in this piece: where, and how long.
    fn composing(&self, p: Piece) -> Option<(usize, usize)> {
        let e = self.preedit.as_ref()?;
        let c = self.doc.caret();
        (Piece::at(&self.doc, c) == p).then(|| (c - p.start, e.text.len()))
    }

    /// The text of a piece, with what an input method composes in it.
    fn shown_text(&self, p: Piece) -> Vec<u16> {
        let mut text = self.doc.buffer().slice(p.start..p.end);
        if let (Some((at, _)), Some(e)) = (self.composing(p), &self.preedit) {
            text.splice(at..at, e.text.iter().copied());
        }
        text
    }

    fn para(&mut self, p: Piece) -> Rc<Shape> {
        if self.composing(p).is_some() {
            return self.shape(self.shown_text(p));
        }
        if self.pieces.0 != self.doc.rev || self.pieces.1.len() > 512 {
            self.pieces = (self.doc.rev, FxHashMap::default());
        }
        if let Some(s) = self.pieces.1.get(&(p.start, p.end)) {
            return s.clone();
        }
        let s = self.shape(self.shown_text(p));
        self.pieces.1.insert((p.start, p.end), s.clone());
        s
    }

    fn shape(&mut self, text: Vec<u16>) -> Rc<Shape> {
        if let Some(para) = self.paras.get(&text) {
            return para.clone();
        }
        let wrap = self.wrap.then(|| self.view_w());
        let style = Style::new(Face::Mono, self.px());
        let para = if self.ligatures { self.fonts.para(&text, style, wrap) } else { self.fonts.rich(&apart(&lossy(&text), style), wrap) };
        let para = Rc::new(Shape { para, runs: OnceCell::new() });
        self.widest = para.rows.iter().fold(self.widest, |w, r| w.max(r.width));
        self.paras.insert(text, para.clone());
        para
    }

    fn height(&mut self, p: Piece) -> f32 {
        self.para(p).rows.len() as f32 * self.row_h
    }

    /// The piece and row of a place in the text.
    fn row_at(&mut self, pos: usize, upstream: bool) -> (Piece, usize) {
        let d = &self.doc;
        let mut p = Piece::at(d, pos);
        if upstream && pos == p.start && p.part > 0 {
            p = Piece::new(d, p.line, p.part - 1);
        }
        let mut at = pos - p.start;
        if let Some((c, n)) = self.composing(p) {
            at += if at > c { n } else if at == c { self.preedit.as_ref().and_then(|e| e.caret).unwrap_or(n) } else { 0 };
        }
        let row = self.para(p).row_of(at, upstream);
        (p, row)
    }

    /// The caret: its piece, row and x in the row.
    fn caret_at(&mut self) -> (Piece, usize, f32) {
        let (caret, up) = (self.doc.caret(), self.doc.upstream);
        let (p, row) = self.row_at(caret, up);
        let mut at = caret - p.start;
        if let Some((_, n)) = self.composing(p) {
            at += self.preedit.as_ref().and_then(|e| e.caret).unwrap_or(n);
        }
        (p, row, self.para(p).x_of(row, at))
    }

    /// The place nearest to `x` in a row.
    fn place(&mut self, p: Piece, row: usize, x: f32) -> (usize, bool) {
        let para = self.para(p);
        let (mut at, mut up) = para.hit(row, x);
        if let Some((c, n)) = self.composing(p) {
            at = if at <= c { at } else { at.saturating_sub(n).max(c) };
            up = false;
        }
        // The end of a piece is the start of the next.
        (p.start + at, up || (!p.last && p.start + at == p.end))
    }

    // ------------------------------------------------------------ scrolling

    fn set_top(&mut self, p: Piece, off: f32) {
        self.top = p.start;
        self.off = off;
    }

    fn top_piece(&self) -> Piece {
        Piece::at(&self.doc, self.top)
    }

    /// `off` pixels from the start of `p`, as a piece and the pixels into it.
    fn walk(&mut self, mut p: Piece, mut off: f32) -> (Piece, f32) {
        while off < 0.0 {
            let Some(q) = p.prev(&self.doc) else { return (p, 0.0) };
            p = q;
            off += self.height(p);
        }
        loop {
            let h = self.height(p);
            if off < h {
                return (p, off);
            }
            let Some(q) = p.next(&self.doc) else { return (p, h - self.row_h) };
            p = q;
            off -= h;
        }
    }

    /// Down (or up, below 0) by pixels.
    fn scroll(&mut self, dx: f32, dy: f32) {
        if dy != 0.0 {
            let (p, off) = self.walk(self.top_piece(), self.off + dy);
            self.set_top(p, off);
            self.fill_bottom();
        }
        self.scroll_x(self.left + dx);
    }

    fn scroll_x(&mut self, to: f32) {
        let max = if self.wrap { 0.0 } else { (self.widest + self.pad() - self.view_w()).max(0.0) };
        self.left = to.clamp(0.0, max).round();
    }

    /// No empty space below the last line while there is text above the view.
    fn fill_bottom(&mut self) {
        let mut p = self.top_piece();
        let mut y = -self.off;
        loop {
            y += self.height(p);
            if y >= self.view_h() {
                return;
            }
            let Some(q) = p.next(&self.doc) else { break };
            p = q;
        }
        let (p, off) = self.walk(self.top_piece(), self.off - (self.view_h() - y));
        self.set_top(p, off);
    }

    /// Scrolls to a place that does not show, and leaves the caret where it is.
    fn show(&mut self, pos: usize) {
        let (p, row) = self.row_at(pos, false);
        let shown = self.visible();
        let y = shown.iter().find(|s| s.p == p).map(|s| s.y + row as f32 * self.row_h);
        if !y.is_some_and(|y| y >= 0.0 && y + self.row_h <= self.view_h()) {
            self.set_top(p, row as f32 * self.row_h);
            self.fill_bottom();
        }
    }

    /// Scrolls as little as needed to show the caret.
    fn reveal(&mut self) {
        let (cp, row, x) = self.caret_at();
        let in_piece = row as f32 * self.row_h;
        let room = self.view_h() - self.row_h;
        let mut p = self.top_piece();
        if (cp.start, in_piece) < (p.start, self.off) {
            self.set_top(cp, in_piece);
        } else {
            let mut y = -self.off;
            while p != cp && y <= room {
                y += self.height(p);
                let Some(q) = p.next(&self.doc) else { break };
                p = q;
            }
            if p != cp || y + in_piece > room {
                let (p, off) = self.walk(cp, in_piece - room);
                self.set_top(p, off);
            }
        }
        self.fill_bottom();
        if !self.wrap {
            let w = self.view_w();
            let near = (self.row_h * 2.0).min(w / 4.0);
            if x < self.left {
                self.scroll_x(x - near);
            } else if x > self.left + w {
                self.widest = self.widest.max(x);
                self.scroll_x(x - w + near);
            } else {
                self.scroll_x(self.left);
            }
        }
    }

    /// A place as a number of lines: within a line by units.
    fn lines_to(&self, pos: usize) -> f64 {
        let b = self.doc.buffer();
        let line = b.line_of(pos);
        let (l, _) = b.line(line);
        line as f64 + (pos - l.start) as f64 / (l.len() + 1) as f64
    }

    /// How far down the text a place is, 0 to 1.
    fn fraction(&self, pos: usize) -> f32 {
        (self.lines_to(pos) / self.line_count() as f64) as f32
    }

    /// The row at so many lines comes to the top.
    fn scroll_to_lines(&mut self, at: f64) {
        // A fraction that went through an f32 comes back a little off.
        let at = if (at - at.round()).abs() < 0.01 { at.round() } else { at };
        let line = (at.max(0.0) as usize).min(self.line_count() - 1);
        let (l, _) = self.doc.buffer().line(line);
        let part = (at - line as f64).clamp(0.0, 1.0);
        let pos = l.start + ((part * (l.len() + 1) as f64).round() as usize).min(l.len());
        let (p, row) = self.row_at(pos, false);
        self.set_top(p, row as f32 * self.row_h);
        self.fill_bottom();
    }

    fn scroll_to_end(&mut self) {
        let p = Piece::at(&self.doc, self.doc.buffer().len());
        let h = self.height(p);
        self.set_top(p, h - self.row_h);
        self.fill_bottom();
    }

    /// The place where the row starts that is `off` pixels down in `p`.
    fn row_start(&mut self, p: Piece, off: f32) -> usize {
        let para = self.para(p);
        let row = ((off / self.row_h) as usize).min(para.rows.len() - 1);
        p.start + para.rows[row].start.min(p.end - p.start)
    }

    /// The last place that can be at the top of the view, in lines.
    fn lowest_top(&mut self) -> f64 {
        let last = Piece::at(&self.doc, self.doc.buffer().len());
        let h = self.height(last);
        let (p, off) = self.walk(last, h - self.view_h());
        let at = self.row_start(p, off);
        self.lines_to(at)
    }

    /// How far the text is scrolled: 0 at the start, 1 when the end shows.
    pub fn scroll_fraction(&mut self) -> f32 {
        let max = self.lowest_top();
        let top = self.row_start(self.top_piece(), self.off);
        if max > 0.0 { (self.lines_to(top) / max).min(1.0) as f32 } else { 0.0 }
    }

    pub fn set_scroll_fraction(&mut self, f: f32) {
        if f >= 1.0 {
            return self.scroll_to_end();
        }
        let max = self.lowest_top();
        self.scroll_to_lines(f.clamp(0.0, 1.0) as f64 * max);
    }

    /// Start and length of the vertical thumb. None when all text shows.
    fn v_thumb(&mut self) -> Option<(f32, f32)> {
        let p = self.top_piece();
        let from = self.row_start(p, self.off);
        let from = self.fraction(from);
        let (mut q, mut y) = (p, -self.off);
        let to = loop {
            let h = self.height(q);
            if y + h > self.view_h() {
                let at = self.row_start(q, self.view_h() - y);
                break self.fraction(at);
            }
            y += h;
            match q.next(&self.doc) {
                Some(n) => q = n,
                None => break 1.0,
            }
        };
        if from <= 0.0 && to >= 1.0 && self.off == 0.0 {
            return None;
        }
        Some(thumb(from, to, self.view_h(), self.bar() * 2.0))
    }

    fn h_thumb(&self) -> Option<(f32, f32)> {
        let all = self.widest + self.pad();
        let w = self.view_w();
        (!self.wrap && all > w).then(|| thumb(self.left / all, (self.left + w) / all, self.size.0 - self.bar(), self.bar() * 2.0))
    }

    fn drag_thumb(&mut self) {
        match self.drag {
            Some(Drag::Vertical(held)) => {
                let len = self.v_thumb().map_or(0.0, |t| t.1);
                let room = self.view_h() - len;
                let f = ((self.mouse.1 - held) / room.max(1.0)).clamp(0.0, 1.0);
                // The end of the track is the end of the text.
                self.scroll_to_lines(f as f64 * self.line_count() as f64);
            }
            Some(Drag::Horizontal(held)) => {
                let len = self.h_thumb().map_or(0.0, |t| t.1);
                let room = (self.size.0 - self.bar() - len).max(1.0);
                self.scroll_x((self.mouse.0 - held) / room * (self.widest + self.pad() - self.view_w()));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ keys

    /// After an edit or a caret move: keep the view's place, show the caret.
    fn after(&mut self) {
        for s in std::mem::take(&mut self.doc.shifts) {
            if s.pos + s.removed <= self.top && s.pos < self.top {
                self.top = self.top - s.removed + s.inserted;
            } else if s.pos < self.top {
                self.top = s.pos;
                self.off = 0.0;
            }
        }
        // An edit above may have moved the start of the piece.
        self.settle();
        self.touched = Instant::now();
        self.reveal();
    }

    /// Text from the keyboard. Control characters are left out.
    fn type_text(&mut self, text: &str) -> bool {
        let t: Vec<u16> = text.chars().filter(|c| !c.is_control()).collect::<String>().encode_utf16().collect();
        if t.is_empty() || self.read_only {
            return false;
        }
        self.goal = None;
        self.doc.insert(&t);
        self.typing = true;
        self.after();
        true
    }

    /// A key press. True when it was a command; else type its text.
    fn key(&mut self, key: Key, mods: Mods, clip: &mut dyn Clipboard) -> bool {
        match command(key, mods, cfg!(target_os = "macos")) {
            Some(c) => {
                self.run(c, clip);
                true
            }
            None => false,
        }
    }

    pub fn run(&mut self, cmd: Cmd, clip: &mut dyn Clipboard) {
        self.typing = matches!(cmd, Cmd::Delete { .. });
        if self.read_only && !matches!(cmd, Cmd::Move { .. } | Cmd::Scroll(_) | Cmd::SelectAll | Cmd::Copy) {
            return;
        }
        if !matches!(cmd, Cmd::Move { to: Move::Up | Move::Down | Move::PageUp | Move::PageDown, .. } | Cmd::Scroll(_) | Cmd::Copy) {
            self.goal = None;
        }
        match cmd {
            Cmd::Move { to, extend } => self.go(to, extend),
            Cmd::Scroll(rows) => return self.scroll(0.0, rows as f32 * self.row_h),
            Cmd::SelectAll => {
                // The view stays where it is.
                self.doc.select(0, self.doc.buffer().len());
                return;
            }
            Cmd::Delete { back, word } => {
                self.doc.delete(back, word);
            }
            Cmd::DeleteToRowStart => {
                if !self.doc.has_sel() {
                    self.go(Move::RowStart, true);
                }
                self.doc.delete(true, false);
            }
            Cmd::Enter => {
                self.doc.enter();
            }
            Cmd::Tab { outdent } => {
                self.doc.tab(outdent);
            }
            Cmd::Copy | Cmd::Cut => {
                if !self.doc.has_sel() {
                    return;
                }
                clip.set(String::from_utf16_lossy(&self.doc.selected()));
                if cmd == Cmd::Copy {
                    return;
                }
                self.doc.hist.seal();
                self.doc.delete(true, false);
            }
            Cmd::Paste => {
                let Some(t) = clip.get().filter(|t| !t.is_empty()) else { return };
                self.doc.paste(&t.encode_utf16().collect::<Vec<u16>>());
            }
            Cmd::DuplicateLines => {
                self.doc.duplicate();
            }
            Cmd::Undo => {
                self.doc.undo();
            }
            Cmd::Redo => {
                self.doc.redo();
            }
        }
        self.after();
    }

    fn go(&mut self, to: Move, extend: bool) {
        let d = &self.doc;
        let (sel, caret) = (d.sel(), d.caret());
        let (pos, up) = match to {
            // Without Shift, Left and Right first go to the end of the selection on that side.
            Move::Left if d.has_sel() && !extend => (sel.start, false),
            Move::Right if d.has_sel() && !extend => (sel.end, false),
            Move::Left => (d.prev_char(caret), false),
            Move::Right => (d.next_char(caret), false),
            Move::WordLeft => (d.prev_word(caret), false),
            Move::WordRight => (d.next_word(caret), false),
            Move::Start => (0, false),
            Move::End => (d.buffer().len(), false),
            Move::RowStart | Move::RowEnd => {
                let (p, row, _) = self.caret_at();
                let para = self.para(p);
                let r = &para.rows[row];
                if to == Move::RowStart {
                    (p.start + r.start, false)
                } else {
                    (p.start + r.end, row + 1 < para.rows.len() || !p.last)
                }
            }
            Move::Up => self.up_down(-1),
            Move::Down => self.up_down(1),
            Move::PageUp | Move::PageDown => {
                let rows = ((self.view_h() / self.row_h) as i32 - 1).max(1);
                let rows = if to == Move::PageUp { -rows } else { rows };
                let place = self.up_down(rows);
                self.scroll(0.0, rows as f32 * self.row_h);
                place
            }
        };
        self.doc.move_to(pos, extend);
        self.doc.upstream = up;
    }

    fn up_down(&mut self, by: i32) -> (usize, bool) {
        let (mut p, row, x) = self.caret_at();
        let x = *self.goal.get_or_insert(x);
        let mut row = row as i64 + by as i64;
        while row < 0 {
            let Some(q) = p.prev(&self.doc) else { return (0, false) };
            p = q;
            row += self.para(p).rows.len() as i64;
        }
        loop {
            let n = self.para(p).rows.len() as i64;
            if row < n {
                return self.place(p, row as usize, x);
            }
            let Some(q) = p.next(&self.doc) else { return (self.doc.buffer().len(), false) };
            p = q;
            row -= n;
        }
    }

    // ------------------------------------------------------------ input methods

    /// Text that is being composed, with the caret in it as a byte range. Empty: nothing any more.
    fn compose(&mut self, text: &str, caret: Option<(usize, usize)>) {
        if self.read_only {
            return;
        }
        self.goal = None;
        if text.is_empty() {
            self.preedit = None;
        } else {
            if self.preedit.is_none() && self.doc.has_sel() {
                self.doc.hist.seal();
                self.doc.delete(true, false);
            }
            let units = |to: usize| text.get(..to).map_or(0, |s| s.encode_utf16().count());
            self.preedit = Some(Preedit { text: text.encode_utf16().collect(), caret: caret.map(|c| units(c.1)) });
        }
        self.after();
    }

    /// The input method is done: `text` goes in as one undo step.
    fn commit(&mut self, text: &str) {
        self.preedit = None;
        self.doc.hist.seal();
        self.type_text(text);
        self.doc.hist.seal();
    }

    /// The caret's box: left, top, width, height. Input methods open their list next to it.
    fn caret_box(&mut self) -> (f32, f32, f32, f32) {
        let (cp, row, x) = self.caret_at();
        let mut p = self.top_piece();
        let mut y = -self.off;
        while p.start < cp.start && y < self.size.1 {
            y += self.height(p);
            match p.next(&self.doc) {
                Some(q) => p = q,
                None => break,
            }
        }
        if p != cp {
            y = if cp.start < p.start { -self.row_h * 2.0 } else { self.size.1 };
        }
        let w = (self.scale * 1.5).round().max(1.0);
        let x = if self.wrap { x.min(self.view_w()) } else { x - self.left };
        (self.text_x() + x, y + row as f32 * self.row_h, w, self.row_h)
    }

    // ------------------------------------------------------------ mouse

    /// The place under the mouse, or the nearest one.
    fn pos_at(&mut self, x: f32, y: f32) -> (usize, bool) {
        let y = y.clamp(0.0, self.view_h() - 1.0);
        let (mut p, mut top) = (self.top_piece(), -self.off);
        loop {
            let h = self.height(p);
            let next = if y < top + h { None } else { p.next(&self.doc) };
            let Some(q) = next else { break };
            top += h;
            p = q;
        }
        let rows = self.para(p).rows.len();
        let row = (((y - top) / self.row_h).max(0.0) as usize).min(rows - 1);
        if x < self.gutter() {
            // The line numbers stand for the start of their row.
            return (p.start + self.para(p).rows[row].start, false);
        }
        self.place(p, row, x - self.text_x() + self.left)
    }

    /// `clicks`: 1, or 2 for a double click, 3 for a triple one.
    fn mouse_down(&mut self, x: f32, y: f32, shift: bool, clicks: u32) {
        self.typing = false;
        self.mouse = (x, y);
        if x >= self.size.0 - self.bar() {
            if let Some((at, len)) = self.v_thumb() {
                let on = (at..at + len).contains(&y);
                self.drag = Some(Drag::Vertical(if on { y - at } else { len / 2.0 }));
                self.drag_thumb();
            }
            return;
        }
        if !self.wrap && y >= self.view_h() {
            if let Some((at, len)) = self.h_thumb() {
                let on = (at..at + len).contains(&x);
                self.drag = Some(Drag::Horizontal(if on { x - at } else { len / 2.0 }));
                self.drag_thumb();
            }
            return;
        }
        self.goal = None;
        self.touched = Instant::now();
        let (pos, up) = self.pos_at(x, y);
        let (range, grain) = match clicks {
            0 | 1 => (pos..pos, Grain::Char),
            2 => (self.doc.word_at(pos), Grain::Word),
            _ => (self.doc.line_at(pos), Grain::Line),
        };
        if grain == Grain::Char {
            self.doc.move_to(pos, shift);
            self.doc.upstream = up;
        } else {
            self.doc.select(range.start, range.end);
        }
        let from = if shift && grain == Grain::Char { self.doc.anchor()..self.doc.anchor() } else { range };
        self.drag = Some(Drag::Select(from, grain));
    }

    /// A right click keeps the selection it is on; elsewhere it moves the caret, so Paste goes there.
    fn right_down(&mut self, x: f32, y: f32) {
        self.typing = false;
        if x >= self.size.0 - self.bar() || y >= self.view_h() {
            return;
        }
        let (pos, up) = self.pos_at(x, y);
        let sel = self.doc.sel();
        if sel.is_empty() || !(sel.start..=sel.end).contains(&pos) {
            self.goal = None;
            self.doc.move_to(pos, false);
            self.doc.upstream = up;
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        match self.drag {
            None => {}
            Some(Drag::Select(..)) => self.drag_select(),
            Some(_) => self.drag_thumb(),
        }
    }

    fn mouse_up(&mut self) {
        self.drag = None;
        self.drag_at = None;
    }

    fn drag_select(&mut self) {
        let (pos, up) = self.pos_at(self.mouse.0, self.mouse.1);
        let Some(Drag::Select(from, grain)) = &self.drag else { return };
        let to = match grain {
            Grain::Char => pos..pos,
            Grain::Word => self.doc.word_at(pos),
            Grain::Line => self.doc.line_at(pos),
        };
        let (anchor, caret) = if to.start < from.start { (from.end, to.start) } else { (from.start, to.end.max(from.end)) };
        let (anchor, caret) = if *grain == Grain::Char { (from.start, pos) } else { (anchor, caret) };
        self.doc.select(anchor, caret);
        self.doc.upstream = up && caret == pos;
        self.touched = Instant::now();
    }

    /// How far the mouse is outside the text while selecting: that way it scrolls.
    fn drag_out(&self) -> (f32, f32) {
        if !matches!(self.drag, Some(Drag::Select(..))) {
            return (0.0, 0.0);
        }
        let out = |v: f32, start: f32, end: f32| if v < start { v - start } else { (v - end).max(0.0) };
        (if self.wrap { 0.0 } else { out(self.mouse.0, self.gutter(), self.size.0 - self.bar()) }, out(self.mouse.1, 0.0, self.view_h()))
    }

    // ------------------------------------------------------------ time

    /// When to call `tick`. None: not until something happens.
    fn wake(&self, now: Instant) -> Option<Instant> {
        if self.drag_out() != (0.0, 0.0) {
            return Some(self.drag_at.map_or(now, |t| t + DRAG_STEP));
        }
        let since = now.saturating_duration_since(self.touched);
        if !self.focused || since >= BLINK_FOR {
            return None;
        }
        Some(self.touched + BLINK * (since.as_millis() / BLINK.as_millis() + 1) as u32)
    }

    fn tick(&mut self, now: Instant) {
        let (dx, dy) = self.drag_out();
        if (dx, dy) != (0.0, 0.0) && self.drag_at.is_none_or(|t| now >= t + DRAG_STEP) {
            self.drag_at = Some(now);
            // Faster the further out.
            self.scroll(dx.clamp(-120.0, 120.0) / 2.0, dy.clamp(-120.0, 120.0) / 2.0);
            self.drag_select();
        }
    }

    fn caret_shows(&self, now: Instant) -> bool {
        let since = now.saturating_duration_since(self.touched);
        self.focused && (since >= BLINK_FOR || (since.as_millis() / BLINK.as_millis()).is_multiple_of(2))
    }

    // ------------------------------------------------------------ drawing

    /// The pieces in the view, from the top.
    fn visible(&mut self) -> Vec<Shown> {
        let mut all = Vec::new();
        let (mut p, mut y) = (self.top_piece(), -self.off);
        loop {
            let shape = self.para(p);
            let h = shape.rows.len() as f32 * self.row_h;
            all.push(Shown { p, shape, y });
            y += h;
            match p.next(&self.doc) {
                Some(q) if y < self.view_h() => p = q,
                _ => return all,
            }
        }
    }

    /// Looks up the code colors of the lines on screen. They stay in `colored`.
    fn color(&mut self, shown: Range<Piece>) {
        let Some((kind, _)) = self.syntax else { return };
        let b = self.doc.buffer();
        let (from, to) = (b.line_start(shown.start.line), self.doc.line(shown.end.line).0.end);
        let key = Some((self.doc.rev, from..to));
        if self.colored.key == key {
            return;
        }
        self.colored.key = key;
        self.colored.spans = self.spans(kind, from..to);
    }

    /// The colored parts of these whole lines, with places in the whole text.
    fn spans(&self, kind: Kind, lines: Range<usize>) -> Vec<syntax::Span> {
        let (b, from, to) = (self.doc.buffer(), lines.start, lines.end);
        if to - from > MOST_COLORED {
            return Vec::new();
        }
        let first = b.line_of(from);
        // `spans` reads no further up than this, so it needs no copy of the whole text.
        let mut above = LINES_ABOVE;
        let mut start = b.line_start(first.saturating_sub(above));
        while from - start > MOST_COLORED {
            above /= 2;
            start = b.line_start(first.saturating_sub(above));
        }
        let spans = syntax::spans(kind, &b.slice(start..to), from - start, to - start);
        spans.into_iter().map(|(a, b, role)| (a + start, b + start, role)).collect()
    }

    /// The bracket at the caret and its partner.
    fn bracket_pair(&mut self) -> Pair {
        if self.doc.has_sel() || self.preedit.is_some() {
            return None;
        }
        let caret = self.doc.caret();
        let rev = self.doc.rev;
        if let Some((r, c, pair)) = self.brackets {
            if (r, c) == (rev, caret) {
                return pair;
            }
        }
        let b = self.doc.buffer();
        let is = |at: usize, set: &[u8]| b.slice(at..at + 1).first().is_some_and(|&u| set.iter().any(|&s| s as u16 == u));
        // First the one before the caret. Each looks only at the text on the side of its partner.
        let pair = [caret.checked_sub(1), Some(caret)].into_iter().flatten().find_map(|at| {
            if is(at, b"([{") {
                lines::match_bracket(&b.slice(at..at + 1 + BRACKET), 0).map(|(_, m)| (at, at + m))
            } else if is(at, b")]}") {
                let from = at.saturating_sub(BRACKET);
                lines::match_bracket(&b.slice(from..at + 1), at + 1 - from).map(|(_, m)| (at, from + m))
            } else {
                None
            }
        });
        self.brackets = Some((rev, caret, pair));
        pair
    }

    /// Draws the whole widget from (0, 0), as large as `resize` said. Returns what shows.
    fn paint(&mut self, out: &mut dyn Canvas, now: Instant) -> Vec<Shown> {
        let c = self.colors;
        let fill = |out: &mut dyn Canvas, x: f32, y: f32, w: f32, h: f32, color: u32| out.fill(Rect::new(x, y, w, h), 0.0, color);
        fill(out, 0.0, 0.0, self.size.0, self.size.1, c.editor_bg);
        let shown = self.visible();
        let (first, last) = (shown[0].p, shown[shown.len() - 1].p);
        self.color(first..last);
        self.mark(first.start..last.end);
        self.spell(self.doc.buffer().line_start(first.line)..self.doc.line(last.line).0.end);
        let wrong = self.misspelled();
        let pair = self.bracket_pair();
        let code = self.syntax.map(|(_, s)| [c.editor_text, s.tag, s.string, s.constant, s.comment, s.keyword, s.entity, s.variable]);
        let gutter = self.gutter();
        if gutter > 0.0 {
            self.paint_numbers(&shown, out);
        }
        let view = Rect::new(gutter, 0.0, (self.size.0 - self.bar() - gutter).max(0.0), self.view_h());
        out.push(view, false);
        let sel = self.doc.sel();
        let x = self.text_x() - self.left;
        let line_w = self.scale.round().max(1.0);
        for Shown { p, shape: para, y } in &shown {
            let composing = self.composing(*p);
            for (i, whole) in para.rows.iter().enumerate() {
                let y = y + i as f32 * self.row_h;
                if y >= self.view_h() {
                    break;
                }
                if y + self.row_h <= 0.0 {
                    continue;
                }
                let row = &in_view(whole, (view.x - x, view.right() - x));
                // Nothing is selected while an input method composes, so no place needs to move.
                if !sel.is_empty() && sel.start <= p.end && sel.end > p.start {
                    for (a, b) in boxes(row, p.start, std::slice::from_ref(&sel)) {
                        fill(out, x + a, y, (x + b).round() - (x + a).round(), self.row_h, c.selection);
                    }
                    // The line break is selected too.
                    if p.last && i + 1 == para.rows.len() && sel.end > p.end {
                        fill(out, x + para.x_of(i, row.end), y, self.row_h / 3.0, self.row_h, c.selection);
                    }
                }
                let color = |unit: usize| {
                    let Some(code) = &code else { return c.editor_text };
                    let at = p.start
                        + match composing {
                            Some((at, n)) if unit >= at + n => unit - n,
                            Some((at, _)) if unit >= at => return c.editor_text,
                            _ => unit,
                        };
                    // On the selection the code colors may be hard to read.
                    if sel.contains(&at) {
                        return c.editor_text;
                    }
                    let spans = &self.colored.spans;
                    match spans.get(spans.partition_point(|s| s.1 <= at)) {
                        Some(s) if s.0 <= at => code[s.2 as usize & 7],
                        _ => c.editor_text,
                    }
                };
                self.fonts.draw(row, x, y + self.baseline, color, out);
                if let Some((at, n)) = composing {
                    for (a, b) in para.spans(i, at, at + n) {
                        fill(out, x + a, y + self.baseline + line_w * 2.0, b - a, line_w, c.editor_text);
                    }
                    continue;
                }
                for (a, b) in boxes(row, p.start, &wrong) {
                    spelling::wave(out, (x + a, x + b), y + self.baseline + 3.0 * self.scale, self.scale, c.error);
                }
                for (a, b) in boxes(row, p.start, self.hits()) {
                    out.frame(Rect::new(x + a, y, b - a, self.row_h), 0.0, line_w, c.accent);
                }
                if let Some((a, b)) = pair {
                    let both = [a.min(b)..a.min(b) + 1, a.max(b)..a.max(b) + 1];
                    for (a, b) in boxes(row, p.start, &both) {
                        out.frame(Rect::new(x + a, y, b - a, self.row_h), 0.0, line_w, c.text_2);
                    }
                }
            }
        }
        if self.pulse.1 > 0.0 && !sel.is_empty() {
            // Rings that grow out of the result and fade.
            let old = out.opacity((255.0 * self.pulse.1.sqrt()) as u8);
            let grow = (1.0 - self.pulse.1) * 9.0 * self.scale;
            for Shown { p, shape: para, y } in &shown {
                if sel.start > p.end || sel.end <= p.start {
                    continue;
                }
                for (i, row) in para.rows.iter().enumerate() {
                    for (a, b) in boxes(row, p.start, std::slice::from_ref(&sel)) {
                        let r = Rect::new(x + a, y + i as f32 * self.row_h, b - a, self.row_h);
                        out.frame(r.inset(-grow, -grow), 3.0 * self.scale + grow, 2.0 * self.scale, c.accent);
                    }
                }
            }
            out.opacity(old);
        }
        let hidden = self.preedit.as_ref().is_some_and(|e| e.caret.is_none());
        if self.caret_shows(now) && !hidden {
            let (x, y, w, h) = self.caret_box();
            fill(out, x, y, w, h, c.accent);
        }
        out.pop();
        let (bar, gap) = (self.bar(), (3.0 * self.scale).round());
        if let Some((at, len)) = self.v_thumb() {
            let held = matches!(self.drag, Some(Drag::Vertical(_)));
            fill(out, self.size.0 - bar + gap, at, bar - gap * 2.0, len, if held { c.text_3 } else { c.border_strong });
        }
        if let Some((at, len)) = self.h_thumb() {
            let held = matches!(self.drag, Some(Drag::Horizontal(_)));
            fill(out, at, self.size.1 - bar + gap, len, bar - gap * 2.0, if held { c.text_3 } else { c.border_strong });
        }
        if self.paras.len() > 512 {
            // What shows is still held by `shown`.
            self.pieces.1.clear();
            self.given.clear();
            self.paras.retain(|_, s| Rc::strong_count(s) > 1);
        }
        shown
    }

    /// The numbers of the file's lines, each at the line's first row.
    fn paint_numbers(&mut self, shown: &[Shown], out: &mut dyn Canvas) {
        let c = self.colors;
        let line_w = self.scale.round().max(1.0);
        let right = self.gutter() - line_w;
        out.fill(Rect::new(right, 0.0, line_w, self.size.1), 0.0, c.border);
        let current = self.doc.buffer().line_of(self.doc.caret());
        out.push(Rect::new(0.0, 0.0, right, self.view_h()), false);
        for s in shown {
            if s.p.part > 0 || s.y + self.row_h <= 0.0 {
                continue;
            }
            let text: Vec<u16> = (s.p.line + 1).to_string().encode_utf16().collect();
            let n = self.shape(text);
            let x = (right - 10.0 * self.scale - n.rows[0].width).round();
            let color = if s.p.line == current { c.text_2 } else { c.text_3 };
            self.fonts.draw(&n.rows[0], x, s.y + self.baseline, |_| color, out);
        }
        out.pop();
    }
}

/// Spans that keep signs next to each other from joining. `suite_ui` has no switch for font
/// features, but text of another weight is shaped apart, and one step of 900 cannot be seen.
fn apart(s: &str, style: Style) -> Vec<Span<'_>> {
    let mut out = Vec::new();
    let (mut from, mut weight, mut sign) = (0, style.weight, false);
    for (i, b) in s.bytes().enumerate() {
        let is = b.is_ascii_punctuation();
        if is && sign {
            out.push(Span { text: &s[from..i], style: style.weight(weight), color: None });
            (from, weight) = (i, style.weight * 2 + 1 - weight);
        }
        sign = is;
    }
    out.push(Span { text: &s[from..], style: style.weight(weight), color: None });
    out
}

enum Visible<'a> {
    All(&'a Row),
    Part(Row),
}

impl std::ops::Deref for Visible<'_> {
    type Target = Row;
    fn deref(&self) -> &Row {
        match self {
            Visible::All(r) => r,
            Visible::Part(r) => r,
        }
    }
}

/// A row with only the glyphs that show between two x: drawing reads them all, and a row can
/// be thousands long.
fn in_view(row: &Row, (from, to): (f32, f32)) -> Visible<'_> {
    if row.glyphs.len() < 512 {
        return Visible::All(row);
    }
    // They are sorted by x. A glyph can be drawn a little outside of its own box.
    let near = row.height * 4.0;
    let a = row.glyphs.partition_point(|g| g.x < from - near);
    let b = row.glyphs.partition_point(|g| g.x <= to + near);
    Visible::Part(Row { glyphs: row.glyphs[a..b.max(a)].to_vec(), ..*row })
}

/// Where the parts of a row that lie in `parts` (sorted places in the text) show, as x ranges.
fn boxes(row: &Row, start: usize, parts: &[Range<usize>]) -> Vec<(f32, f32)> {
    let mut out: Vec<(usize, f32, f32)> = Vec::new();
    if parts.is_empty() {
        return Vec::new();
    }
    for g in &row.glyphs {
        let (from, to) = (start + g.start, start + g.end);
        let units = (to - from).max(1) as f32;
        for (i, r) in parts.iter().enumerate().skip(parts.partition_point(|r| r.end <= from)).take_while(|(_, r)| r.start < to) {
            // A ligature is one glyph of several characters.
            let (mut a, mut b) = ((r.start.max(from) - from) as f32 / units, (r.end.min(to) - from) as f32 / units);
            if g.level.is_rtl() {
                (a, b) = (1.0 - b, 1.0 - a);
            }
            let (a, b) = (g.x + g.w * a, g.x + g.w * b);
            match out.last_mut() {
                Some(l) if l.0 == i && (l.2 - a).abs() < 0.5 => l.2 = b,
                Some(l) if l.0 == i && (l.1 - b).abs() < 0.5 => l.1 = a,
                _ => out.push((i, a, b)),
            }
        }
    }
    out.into_iter().map(|(_, a, b)| (a, b)).collect()
}

/// Start and length of a thumb on a track, at least `min` long.
fn thumb(from: f32, to: f32, track: f32, min: f32) -> (f32, f32) {
    let len = ((to - from) * track).max(min).min(track);
    let room = (1.0 - (to - from)).max(f32::EPSILON);
    ((from / room).min(1.0) * (track - len), len)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
