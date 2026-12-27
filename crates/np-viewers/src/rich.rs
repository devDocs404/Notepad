//! Documents made of text blocks: what Markdown, Word and RTF files become,
//! and the scrolling view of them. A document is a flat list of leaves (a
//! paragraph, a table row, some lines of code), each with its own indent and
//! quote bars. Only the leaves near the view are shaped; the others have an
//! estimated height until they come near, so the size of a file costs little.

use crate::bitmap::{Bitmap, Levels};
use crate::util::{ext, main_mods, mix, BAR};
use np_core::markdown::{is_unc, percent_decode};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;
use suite_theme::Theme;
use suite_ui::accesskit::{Action, Role, Toggled};
use suite_ui::{Cursor, Face, Fonts, Icon, Key, Mods, Para, Rect, Span, Style, Ui};

/// Around the document.
const PAD: f32 = 24.0;
/// The size of normal text, and the space between blocks (GitHub's).
pub const SIZE: f32 = 16.0;
pub const GAP: f32 = 16.0;
const CODE_PAD: f32 = 16.0;
const CELL_X: f32 = 13.0;
const CELL_Y: f32 = 6.0;
/// Larger picture files show as their alt text.
const MAX_PICTURE: u64 = 8 << 20;
/// Characters measured ahead in each frame, to make the scroll bar exact.
const AHEAD: usize = 4000;

/// A color by role: the theme can change under a document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Text,
    Muted,
    Link,
    Border,
    /// A role of `np_core::highlight`.
    Syntax(u8),
    /// Note, Tip, Important, Warning, Caution.
    Alert(u8),
}

impl Ink {
    fn of(self, t: &Theme) -> u32 {
        let (c, s) = (&t.colors, &t.syntax);
        match self {
            Ink::Text => c.editor_text,
            Ink::Muted => c.text_2,
            Ink::Link => c.accent_text,
            Ink::Border => c.border_strong,
            Ink::Syntax(i) => [s.comment, s.keyword, s.string, s.constant, s.entity, s.variable, s.tag, s.inserted, s.deleted][i as usize % 9],
            Ink::Alert(i) => [s.constant, c.ok, s.entity, c.warn, c.error][i as usize % 5],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fmt {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub under: bool,
    pub small: bool,
    pub code: bool,
    pub mark: bool,
    pub ink: Option<Ink>,
    pub link: Option<Rc<str>>,
}

/// Text in one look. "\n" is a line break.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub fmt: Fmt,
}

/// What stands left of a list item. Drawn, so that no other font is needed.
#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    /// Filled, ring, square.
    Bullet(usize),
    Text(String),
    Check(bool),
    /// A block that opens and closes: open.
    Fold(bool),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub runs: Vec<Run>,
    pub head: bool,
    /// 0 left, 0.5 middle, 1 right.
    pub align: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text { runs: Vec<Run>, size: f32, head: u8, align: f32 },
    /// Some lines of a code block.
    Code { runs: Vec<Run>, first: bool, last: bool },
    /// `widths`: what each column of the table would like to have.
    Row { cells: Vec<Cell>, widths: Rc<Vec<f32>>, first: bool },
    Image { url: Rc<str>, alt: String, w: Option<f32>, h: Option<f32>, link: Option<Rc<str>> },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Leaf {
    /// Space above.
    pub gap: f32,
    /// From the left edge.
    pub left: f32,
    /// Quote bars: where, and their color.
    pub bars: Vec<(f32, Ink)>,
    /// How many of the bars go on from the leaf above, over the gap.
    pub joined: usize,
    pub ink: Ink,
    pub marker: Option<Marker>,
    /// Names that a link `#name` can go to.
    pub anchors: Vec<String>,
    pub body: Body,
}

impl Leaf {
    pub fn new(body: Body, gap: f32) -> Leaf {
        Leaf { gap, left: 0.0, bars: Vec::new(), joined: 0, ink: Ink::Text, marker: None, anchors: Vec::new(), body }
    }

    pub fn text(runs: Vec<Run>, gap: f32) -> Leaf {
        Leaf::new(Body::Text { runs, size: SIZE, head: 0, align: 0.0 }, gap)
    }

    /// The lines of text in it, each with the table cell that it is in.
    fn lines(&self) -> Vec<(usize, Vec<Run>)> {
        match &self.body {
            Body::Text { runs, .. } | Body::Code { runs, .. } => split_lines(runs).into_iter().map(|l| (0, l)).collect(),
            Body::Row { cells, .. } => cells.iter().enumerate().flat_map(|(i, c)| split_lines(&c.runs).into_iter().map(move |l| (i, l))).collect(),
            Body::Image { alt, .. } => vec![(0, vec![Run { text: format!("\u{1F5BC}\u{FE0E} {}", if alt.is_empty() { "image" } else { alt }), fmt: Fmt { ink: Some(Ink::Muted), ..Fmt::default() } }])],
            Body::Rule => Vec::new(),
        }
    }

    /// Its text for the clipboard and screen readers: cells are apart by a tab.
    fn plain(&self, from: (usize, usize), to: (usize, usize)) -> String {
        let mut out = String::new();
        let mut last = None;
        for (i, (cell, runs)) in self.lines().into_iter().enumerate() {
            if i < from.0 || i > to.0 {
                continue;
            }
            if let Some(l) = last {
                out.push(if l == cell { '\n' } else { '\t' });
            }
            last = Some(cell);
            let all: Vec<u16> = runs.iter().flat_map(|r| r.text.encode_utf16()).collect();
            let a = if i == from.0 { from.1.min(all.len()) } else { 0 };
            let b = if i == to.0 { to.1.min(all.len()) } else { all.len() };
            out.push_str(&String::from_utf16_lossy(&all[a..b.max(a)]));
        }
        out
    }

    fn chars(&self) -> usize {
        let n = |runs: &[Run]| runs.iter().map(|r| r.text.len()).sum::<usize>();
        match &self.body {
            Body::Text { runs, .. } | Body::Code { runs, .. } => n(runs),
            Body::Row { cells, .. } => cells.iter().map(|c| n(&c.runs)).sum(),
            _ => 0,
        }
    }

    /// Its height when nothing has been shaped yet.
    fn guess(&self, width: f32) -> f32 {
        let rows = |runs: &[Run], size: f32, w: f32| {
            let n: usize = runs.iter().map(|r| r.text.len()).sum();
            let breaks: usize = runs.iter().map(|r| r.text.matches('\n').count()).sum();
            ((n as f32 * size * 0.5 / w.max(40.0)).ceil().max(1.0) + breaks as f32) * (size * 20.0 / 14.0).round()
        };
        let w = width - self.left;
        self.gap
            + match &self.body {
                Body::Text { runs, size, head, .. } => rows(runs, *size, w) + if matches!(head, 1 | 2) { size * 0.3 } else { 0.0 },
                Body::Code { runs, .. } => rows(runs, SIZE * 0.85, 1e9),
                Body::Row { cells, widths, .. } => {
                    let ws = fit(widths, w);
                    cells.iter().zip(&ws).map(|(c, w)| rows(&c.runs, SIZE, w - CELL_X * 2.0)).fold(0.0, f32::max) + CELL_Y * 2.0
                }
                Body::Image { h, .. } => h.unwrap_or(200.0),
                Body::Rule => 4.0,
            }
    }
}

fn split_lines(runs: &[Run]) -> Vec<Vec<Run>> {
    let mut out = vec![Vec::new()];
    for r in runs {
        for (i, t) in r.text.split('\n').enumerate() {
            if i > 0 {
                out.push(Vec::new());
            }
            if !t.is_empty() {
                out.last_mut().expect("a line").push(Run { text: t.into(), fmt: r.fmt.clone() });
            }
        }
    }
    out
}

/// What a column with this many characters would like to have. Short words can be
/// all wide letters, so there is some room on top.
pub fn cell_width(chars: usize, head: bool) -> f32 {
    CELL_X * 2.0 + 14.0 + chars.clamp(1, 1000) as f32 * if head { 9.5 } else { 8.7 }
}

/// Column widths as in a browser: those that need less than an equal share get
/// what they need, the others share the rest.
fn fit(want: &[f32], room: f32) -> Vec<f32> {
    if want.iter().sum::<f32>() <= room {
        return want.to_vec();
    }
    let mut done = vec![false; want.len()];
    loop {
        let used: f32 = want.iter().zip(&done).filter(|p| *p.1).map(|p| p.0).sum();
        let open: Vec<f32> = want.iter().zip(&done).filter(|p| !*p.1).map(|p| *p.0).collect();
        let free = (room - used).max(0.0);
        let share = free / open.len().max(1) as f32;
        let total: f32 = open.iter().sum();
        let mut more = false;
        for (w, d) in want.iter().zip(&mut done) {
            if !*d && *w <= share {
                *d = true;
                more = true;
            }
        }
        if !more {
            let least = cell_width(3, false);
            return want.iter().zip(&done).map(|(w, d)| if *d { *w } else { (free * w / total).max(least.min(*w)) }).collect();
        }
    }
}

/// One line of text on its place in the leaf, in logical pixels.
struct Line {
    x: f32,
    y: f32,
    p: Para,
}

/// A leaf, shaped.
#[derive(Default)]
struct Laid {
    lines: Vec<Line>,
    /// Drawn under the text: box, corner radius, color.
    boxes: Vec<(Rect, f32, u32)>,
    /// Where each link is on screen, one box for each row.
    links: Vec<(Rect, usize)>,
    urls: Vec<(Rc<str>, String)>,
    /// Place, and real pixels.
    image: Option<(Rect, Bitmap)>,
}

struct Slot {
    h: f32,
    exact: bool,
    laid: Option<Laid>,
}

/// Leaf, line, UTF-16 unit.
type Pos = (usize, usize, usize);

enum Goto {
    Part(f32),
    Leaf(usize),
}

/// The scrolling view of a document.
pub struct Rich {
    leaves: Vec<Leaf>,
    slots: Vec<Slot>,
    /// The first leaf that shows, and how much of it is scrolled off. Not one
    /// offset for all: heights above change when they are measured.
    at: (usize, f32),
    view: f32,
    goto: Option<Goto>,
    sel: (Pos, Pos),
    /// What the slots were made for: width, scale, zoom, theme.
    made: Option<(f32, f32, f32, Theme)>,
    pub zoom: f32,
    /// The folder that relative pictures are in.
    pub base: Option<PathBuf>,
    pictures: HashMap<PathBuf, (u64, Option<SystemTime>, Option<Picture>)>,
}

#[derive(Clone)]
struct Picture {
    size: (u32, u32),
    levels: Rc<std::cell::RefCell<Levels>>,
}

impl Rich {
    pub fn new(leaves: Vec<Leaf>, base: Option<PathBuf>) -> Rich {
        let none = (0, 0, 0);
        Rich { leaves, slots: Vec::new(), at: (0, 0.0), view: 0.0, goto: None, sel: (none, none), made: None, zoom: 1.0, base, pictures: HashMap::new() }
    }

    /// New content. What did not change keeps its shape, and the view stays where it is.
    pub fn set(&mut self, leaves: Vec<Leaf>) {
        let (old, new) = (self.leaves.len(), leaves.len());
        let same = self.leaves.iter().zip(&leaves).take_while(|(a, b)| a == b).count();
        let tail = self.leaves[same..].iter().rev().zip(leaves[same..].iter().rev()).take_while(|(a, b)| a == b).count();
        if let Some((w, _, zoom, _)) = self.made {
            let fresh: Vec<Slot> = leaves[same..new - tail].iter().map(|l| Slot { h: l.guess(w / zoom) * zoom, exact: false, laid: None }).collect();
            self.slots.splice(same..old - tail, fresh);
        }
        if self.at.0 >= old - tail {
            self.at.0 = self.at.0 + new - old;
        } else if self.at.0 >= new {
            self.at = (new.saturating_sub(1), 0.0);
        }
        self.leaves = leaves;
        if same < old || same < new {
            self.sel = ((0, 0, 0), (0, 0, 0));
        }
    }

    fn above(&self, i: usize) -> f32 {
        self.slots[..i].iter().map(|s| s.h).sum()
    }

    fn total(&self) -> f32 {
        self.above(self.slots.len()) + PAD
    }

    /// 0 at the top, 1 at the end.
    pub fn part(&self) -> f32 {
        match self.goto {
            Some(Goto::Part(p)) => p,
            _ if self.slots.is_empty() => 0.0,
            _ => ((self.above(self.at.0) + self.at.1) / (self.total() - self.view).max(1.0)).clamp(0.0, 1.0),
        }
    }

    pub fn set_part(&mut self, part: f32) {
        self.goto = Some(Goto::Part(part.clamp(0.0, 1.0)));
    }

    /// Scrolls to the heading or footnote with this name.
    pub fn go_to(&mut self, anchor: &str) {
        self.goto = self.leaves.iter().position(|l| l.anchors.iter().any(|a| a == anchor)).map(Goto::Leaf);
    }

    fn lay(&mut self, i: usize, fonts: &Fonts) {
        if self.slots[i].laid.is_some() {
            return;
        }
        let Some((width, scale, zoom, theme)) = self.made.clone() else { return };
        let (laid, h) = self.shape(i, fonts, &Look { width, scale, zoom, theme: &theme });
        self.slots[i] = Slot { h, exact: true, laid: Some(laid) };
    }

    /// Scrolls by `d`, measuring what it passes.
    fn walk(&mut self, d: f32, fonts: &Fonts) {
        self.at.1 += d;
        while self.at.1 < 0.0 && self.at.0 > 0 {
            self.at.0 -= 1;
            self.lay(self.at.0, fonts);
            self.at.1 += self.slots[self.at.0].h;
        }
        self.at.1 = self.at.1.max(0.0);
        while self.at.0 + 1 < self.slots.len() {
            self.lay(self.at.0, fonts);
            let h = self.slots[self.at.0].h;
            if self.at.1 < h {
                break;
            }
            self.at = (self.at.0 + 1, self.at.1 - h);
        }
    }

    fn jump(&mut self, to: f32, fonts: &Fonts) {
        let mut y = 0.0;
        for i in 0..self.slots.len() {
            let h = self.slots[i].h;
            if y + h > to || i + 1 == self.slots.len() {
                self.lay(i, fonts);
                self.at = (i, ((to - y) / h.max(1.0)).clamp(0.0, 1.0) * self.slots[i].h);
                return;
            }
            y += h;
        }
    }

    /// Shapes what shows. Returns the leaf after the last one that shows.
    fn fill(&mut self, fonts: &Fonts) -> usize {
        for _ in 0..2 {
            let mut y = -self.at.1;
            let mut i = self.at.0;
            while i < self.slots.len() && y < self.view {
                self.lay(i, fonts);
                y += self.slots[i].h;
                i += 1;
            }
            // Past the end: move back so that the last line is at the bottom.
            let empty = self.view - y - PAD;
            if i < self.slots.len() || empty <= 0.5 || self.at == (0, 0.0) {
                return i;
            }
            self.walk(-empty, fonts);
        }
        self.slots.len()
    }

    /// Draws the document. Returns the address of a clicked link.
    pub fn frame(&mut self, ui: &mut Ui, r: Rect, label: &str) -> Option<Rc<str>> {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.editor_bg);
        if main_mods() == ui.input.mods {
            let d = ui.take_wheel(r).1;
            if d != 0.0 {
                self.zoom = (self.zoom * (-d * 0.0025).exp()).clamp(0.5, 4.0);
            }
        }
        let fonts = ui.fonts.clone();
        let width = (r.w - PAD * 2.0 - BAR).max(80.0);
        self.view = r.h;
        let same = self.made.as_ref().is_some_and(|(w, s, z, t)| (*w, *s, *z) == (width, ui.scale, self.zoom) && t == ui.theme);
        if !same {
            // Keep the same text at the top.
            let part = self.slots.get(self.at.0).map_or(0.0, |s| self.at.1 / s.h.max(1.0));
            self.made = Some((width, ui.scale, self.zoom, ui.theme.clone()));
            let z = self.zoom;
            self.slots = self.leaves.iter().map(|l| Slot { h: l.guess(width / z) * z, exact: false, laid: None }).collect();
            if self.at.0 < self.slots.len() {
                self.lay(self.at.0, &fonts);
                self.at.1 = part * self.slots[self.at.0].h;
            }
        }
        self.measure_ahead(&fonts);
        match self.goto.take() {
            Some(Goto::Part(p)) => self.jump(p * (self.total() - self.view).max(0.0), &fonts),
            Some(Goto::Leaf(i)) => self.at = (i, 0.0),
            None => {}
        }

        let id = ui.begin("document", Role::Document, label, r);
        // Enter and Space are not a click on a document.
        let key = ui.input.key.take();
        let a = ui.interact(id, r, true);
        ui.input.key = key;
        if a.focused {
            self.keys(ui, &fonts);
        }
        self.fill(&fonts);
        let pos = self.above(self.at.0) + self.at.1;
        ui.mem.scroll.insert(id, pos);
        let total = self.total();
        let to = ui.scroll(id, r, total);
        if (to - pos).abs() > r.h * 3.0 {
            self.jump(to, &fonts);
        } else if (to - pos).abs() > 0.01 {
            self.walk(to - pos, &fonts);
        }
        // Selecting past an edge scrolls while the mouse moves.
        let m = ui.input.mouse;
        let on_text = m.0 < r.right() - BAR;
        if a.held && ui.mem.active == Some(id) && ui.input.moved {
            let over = (m.1 - r.bottom()).max(0.0) + (m.1 - r.y).min(0.0);
            if over != 0.0 {
                self.walk(over.clamp(-60.0, 60.0), &fonts);
            }
        }
        let end = self.fill(&fonts);
        if a.held && ui.mem.active == Some(id) && (ui.input.moved || (ui.input.pressed && on_text)) {
            if let Some(p) = self.pos_at((m.0 - r.x - PAD, m.1 - r.y), end, ui.scale) {
                self.sel.1 = p;
                if ui.input.pressed && !ui.input.mods.shift {
                    self.sel.0 = p;
                }
            }
        }
        if a.hovered && on_text {
            ui.out.cursor = Cursor::Text;
        }

        ui.clip(r);
        let mut hit = None;
        let mut y = r.y - self.at.1;
        for i in self.at.0..end {
            let h = self.slots[i].h;
            hit = hit.or(self.draw(ui, i, Rect::new(r.x + PAD, y, width, h), r));
            y += h;
        }
        ui.unclip();
        ui.end();
        // Shapes take memory: keep those near the view.
        let near = self.at.0.saturating_sub(40)..end + 40;
        for (i, s) in self.slots.iter_mut().enumerate() {
            if !near.contains(&i) {
                s.laid = None;
            }
        }
        hit
    }

    fn measure_ahead(&mut self, fonts: &Fonts) {
        let mut left = AHEAD;
        let from = self.at.0.min(self.slots.len());
        for i in (from..self.slots.len()).chain(0..from) {
            if !self.slots[i].exact {
                self.lay(i, fonts);
                left = left.saturating_sub(self.leaves[i].chars() + 40);
                if left == 0 {
                    return;
                }
            }
        }
    }

    fn keys(&mut self, ui: &mut Ui, fonts: &Fonts) {
        let none = Mods::default();
        let page = (self.view - 40.0).max(40.0);
        for (key, d) in [(Key::Up, -40.0), (Key::Down, 40.0), (Key::PageUp, -page), (Key::PageDown, page)] {
            if ui.take_key(key, none) {
                self.walk(d, fonts);
            }
        }
        for mods in [none, main_mods()] {
            if ui.take_key(Key::Home, mods) {
                self.at = (0, 0.0);
            }
            if ui.take_key(Key::End, mods) {
                self.jump(self.total(), fonts);
            }
        }
        if ui.take_key(Key::Letter('a'), main_mods()) && !self.leaves.is_empty() {
            let last = self.leaves.len() - 1;
            self.sel = ((0, 0, 0), (last, usize::MAX, usize::MAX));
        }
        if ui.take_key(Key::Letter('c'), main_mods()) {
            let t = self.selected();
            if !t.is_empty() {
                ui.clip.set(t);
            }
        }
    }

    /// The selected text.
    pub fn selected(&self) -> String {
        let (a, b) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
        if a == b || self.leaves.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        for (i, l) in self.leaves.iter().enumerate().take(b.0.saturating_add(1)).skip(a.0) {
            if i > a.0 {
                // A blank line between blocks, none between the rows of a table or list.
                out.push_str(if l.gap >= GAP { "\n\n" } else { "\n" });
            }
            let from = if i == a.0 { (a.1, a.2) } else { (0, 0) };
            let to = if i == b.0 { (b.1, b.2) } else { (usize::MAX, usize::MAX) };
            out.push_str(&l.plain(from, to));
        }
        out
    }

    /// The text place nearest to a point of the view.
    fn pos_at(&self, p: (f32, f32), end: usize, scale: f32) -> Option<Pos> {
        let mut y = -self.at.1;
        let mut best: Option<((f32, f32), Pos)> = None;
        for (i, slot) in self.slots.iter().enumerate().take(end).skip(self.at.0) {
            for (n, l) in slot.laid.iter().flat_map(|l| &l.lines).enumerate() {
                let (w, h) = l.p.size();
                let (x0, y0, w, h) = (l.x, y + l.y, w / scale, h / scale);
                let away = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
                let d = (away(p.1, y0, y0 + h), away(p.0, x0, x0 + w));
                if best.as_ref().is_none_or(|b| d < b.0) {
                    let mut top = y0;
                    let row = l.p.rows.iter().position(|r| {
                        top += r.height / scale;
                        p.1 < top
                    });
                    let at = l.p.hit(row.unwrap_or(l.p.rows.len() - 1), (p.0 - x0) * scale).0;
                    best = Some((d, (i, n, at)));
                }
            }
            y += slot.h;
        }
        best.map(|b| b.1)
    }

    /// Draws a leaf in `b`. Returns the address of a clicked link in it.
    fn draw(&self, ui: &mut Ui, i: usize, b: Rect, view: Rect) -> Option<Rc<str>> {
        let (leaf, z) = (&self.leaves[i], self.zoom);
        let laid = self.slots[i].laid.as_ref()?;
        let gap = leaf.gap * z;
        for (k, (x, ink)) in leaf.bars.iter().enumerate() {
            let top = if k < leaf.joined { 0.0 } else { gap };
            let color = ink.of(ui.theme);
            ui.fill(Rect::new(b.x + x * z, b.y + top, 4.0 * z, b.h - top), 0.0, color);
        }
        for (r, radius, color) in &laid.boxes {
            ui.fill(Rect::new(b.x + r.x, b.y + r.y, r.w, r.h), *radius, *color);
        }
        if let Some((r, im)) = &laid.image {
            let at = Rect::new(b.x + r.x, b.y + r.y, r.w, r.h).scaled(ui.scale);
            ui.canvas.rgba(at.x.round() as i32, at.y.round() as i32, im.w as i32, im.h as i32, &im.rgba);
        }
        let (from, to) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
        let base = leaf.ink.of(ui.theme);
        for (n, l) in laid.lines.iter().enumerate() {
            let (x, y) = (b.x + l.x, b.y + l.y);
            if from < to && (i, n, usize::MAX) > from && (i, n, 0) < to {
                let a = if (i, n) == (from.0, from.1) { from.2 } else { 0 };
                let e = if (i, n) == (to.0, to.1) { to.2 } else { usize::MAX };
                let mut top = y;
                for (k, row) in l.p.rows.iter().enumerate() {
                    if let Some((x0, x1)) = extent(&l.p, k, a, e) {
                        let c = ui.theme.colors.selection;
                        ui.fill(Rect::new(x + x0 / ui.scale, top, (x1 - x0) / ui.scale, row.height / ui.scale), 0.0, c);
                    }
                    top += row.height / ui.scale;
                }
            }
            ui.para(&l.p, x, y, base);
        }
        self.marker(ui, leaf, laid, b);

        let shown = b.and(view);
        let text = leaf.plain((0, 0), (usize::MAX, usize::MAX)).replace(['\t', '\n'], " ");
        if !text.trim().is_empty() {
            let role = match &leaf.body {
                Body::Text { head: 1.., .. } => Role::Heading,
                Body::Row { .. } => Role::Row,
                Body::Code { .. } => Role::Code,
                Body::Image { .. } => Role::Image,
                _ if leaf.marker.is_some() => Role::ListItem,
                _ => Role::Paragraph,
            };
            let id = ui.id(("leaf", i));
            let name = if let Body::Image { alt, .. } = &leaf.body { alt.as_str() } else { text.trim() };
            let shown = laid.image.as_ref().map_or(shown, |(r, _)| Rect::new(b.x + r.x, b.y + r.y, r.w, r.h).and(view));
            ui.node(id, role, name, shown, |n| {
                if let Body::Text { head: h @ 1.., .. } = leaf.body {
                    n.set_level(h as usize);
                }
                if let Some(Marker::Check(on)) = leaf.marker {
                    n.set_toggled(Toggled::from(on));
                }
            });
        }
        let mut hit = None;
        let mut last = usize::MAX;
        for (k, (r, url)) in laid.links.iter().enumerate() {
            let r = Rect::new(b.x + r.x, b.y + r.y, r.w, r.h);
            let id = ui.id(("link", i, k));
            let a = ui.interact(id, r, false);
            let (to, name) = &laid.urls[*url];
            if a.hovered {
                ui.out.cursor = Cursor::Hand;
                let c = Ink::Link.of(ui.theme);
                ui.fill(Rect::new(r.x, r.bottom() - 3.0 * z, r.w, 1.0), 0.0, c);
            }
            if a.clicked {
                hit = Some(to.clone());
            }
            if *url != last && !name.is_empty() {
                ui.node(id, Role::Link, name, r.and(view), |n| {
                    n.set_url(to.to_string());
                    n.add_action(Action::Click);
                });
            }
            last = *url;
        }
        hit
    }

    fn marker(&self, ui: &mut Ui, leaf: &Leaf, laid: &Laid, b: Rect) {
        let Some(m) = &leaf.marker else { return };
        let z = self.zoom;
        let (y, h) = laid.lines.first().map_or((b.y + leaf.gap * z, 23.0 * z), |l| (b.y + l.y, l.p.rows[0].height / ui.scale));
        let r = Rect::new(b.x + (leaf.left - 28.0) * z, y, 20.0 * z, h);
        let c = leaf.ink.of(ui.theme);
        let dot = Rect::new(r.right() - 8.0 * z, r.y + (h - 6.0 * z) / 2.0, 6.0 * z, 6.0 * z);
        match m {
            Marker::Bullet(0) => ui.fill(dot, 3.0 * z, c),
            Marker::Bullet(1) => ui.frame(dot, 3.0 * z, c),
            Marker::Bullet(_) => ui.fill(dot, 0.0, c),
            Marker::Text(t) => {
                let style = Style::new(Face::Sans, if leaf.ink == Ink::Muted { 14.0 } else { SIZE } * z);
                let w = ui.measure(t, style, None).0;
                ui.text(Rect::new(r.right() - w, r.y, w + 1.0, h), t, style, c, 0.0);
            }
            Marker::Check(on) => {
                let q = Rect::new(r.right() - 14.0 * z, r.y + (h - 14.0 * z) / 2.0, 14.0 * z, 14.0 * z);
                let t = ui.theme.colors;
                if *on {
                    ui.fill(q, 3.0, t.accent);
                    ui.icon(q, Icon::Check, 12.0 * z, t.on_accent);
                } else {
                    ui.frame(q, 3.0, t.border_strong);
                }
            }
            Marker::Fold(open) => ui.icon(r, if *open { Icon::Down } else { Icon::Right }, 14.0 * z, c),
        }
    }

    // ------------------------------------------------------------ layout

    fn shape(&mut self, i: usize, fonts: &Fonts, k: &Look) -> (Laid, f32) {
        // Pictures first: they need `self`.
        let picture = match &self.leaves[i].body {
            Body::Image { url, .. } => {
                let url = url.clone();
                self.picture(&url)
            }
            _ => None,
        };
        let leaf = &self.leaves[i];
        let z = k.zoom;
        let c = &k.theme.colors;
        let mut out = Laid::default();
        let left = leaf.left * z;
        let width = (k.width - left).max(40.0 * z);
        let top = leaf.gap * z;
        let mut y = top;
        match &leaf.body {
            Body::Text { size, head, align, .. } => {
                let bold = *head > 0;
                for (_, runs) in leaf.lines() {
                    y += k.line(fonts, &mut out, &runs, Place { x: left, y, w: width, align: *align, size: *size, bold });
                }
                if matches!(head, 1 | 2) {
                    y += size * z * 0.3;
                    out.boxes.push((Rect::new(left, y - 1.0, width, 1.0), 0.0, c.border));
                }
            }
            Body::Code { first, last, .. } => {
                y += if *first { CODE_PAD * z } else { 0.0 };
                for (_, runs) in leaf.lines() {
                    y += k.line(fonts, &mut out, &runs, Place { x: left + CODE_PAD * z, y, w: width - CODE_PAD * 2.0 * z, align: 0.0, size: SIZE, bold: false });
                }
                y += if *last { CODE_PAD * z } else { 0.0 };
                // Its color is the box, not a box behind each word.
                out.boxes.clear();
                let r = Rect::new(left, top, width, y - top);
                out.boxes.push((r, if *first || *last { 6.0 } else { 0.0 }, c.surface_2));
                if *first != *last {
                    // Round only at the two ends of the block.
                    let half = r.h / 2.0;
                    out.boxes.push((Rect::new(left, if *first { top + half } else { top }, width, r.h - half), 0.0, c.surface_2));
                }
            }
            Body::Row { cells, widths, first } => {
                let ws: Vec<f32> = fit(widths, width / z).iter().map(|w| w * z).collect();
                let lines = leaf.lines();
                let mut x = left;
                for (n, w) in ws.iter().enumerate() {
                    let Some(cell) = cells.get(n) else { break };
                    let mut cy = top + CELL_Y * z;
                    for (_, runs) in lines.iter().filter(|l| l.0 == n) {
                        cy += k.line(fonts, &mut out, runs, Place { x: x + CELL_X * z, y: cy, w: w - CELL_X * 2.0 * z, align: cell.align, size: SIZE, bold: cell.head });
                    }
                    y = y.max(cy + CELL_Y * z);
                    x += w;
                }
                if *first {
                    out.boxes.push((Rect::new(left, top, x - left, 1.0), 0.0, c.border));
                }
                out.boxes.push((Rect::new(left, y - 1.0, x - left, 1.0), 0.0, c.border));
                let mut x = left;
                for w in ws.iter().chain([&0.0]) {
                    out.boxes.push((Rect::new(x, top, 1.0, y - top), 0.0, c.border));
                    x += w;
                }
            }
            Body::Image { alt, w, h, link, .. } => {
                if let Some(p) = picture {
                    let (nw, nh) = (p.size.0 as f32, p.size.1 as f32);
                    let (mut iw, mut ih) = match (*w, *h) {
                        (Some(w), Some(h)) => (w, h),
                        (Some(w), None) => (w, nh * w / nw),
                        (None, Some(h)) => (nw * h / nh, h),
                        _ => (nw, nh),
                    };
                    (iw, ih) = (iw * z, ih * z);
                    if iw > width {
                        (iw, ih) = (width, ih * width / iw);
                    }
                    let ih = ih.min(20_000.0 / k.scale);
                    let px = (((iw * k.scale).round() as u32).max(1), ((ih * k.scale).round() as u32).max(1));
                    let rgba = p.levels.borrow_mut().scaled(px, (0, 0, px.0, px.1), true);
                    let r = Rect::new(left, y, iw, ih);
                    out.image = Some((r, Bitmap { w: px.0, h: px.1, rgba }));
                    if let Some(l) = link {
                        out.links.push((r, 0));
                        out.urls.push((l.clone(), alt.clone()));
                    }
                    y += ih;
                } else {
                    for (_, mut runs) in leaf.lines() {
                        runs[0].fmt.link = link.clone();
                        y += k.line(fonts, &mut out, &runs, Place { x: left, y, w: width, align: 0.0, size: SIZE, bold: false });
                    }
                }
            }
            Body::Rule => {
                out.boxes.push((Rect::new(left, y, width, 3.0 * z), 0.0, c.border));
                y += 3.0 * z;
            }
        }
        (out, y)
    }

    /// A local picture. Nothing is loaded from the network.
    fn picture(&mut self, url: &str) -> Option<Picture> {
        let path = local(url, self.base.as_deref())?;
        let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_PICTURE)?;
        let stamp = (meta.len(), meta.modified().ok());
        if let Some(p) = self.pictures.get(&path).filter(|p| (p.0, p.1) == stamp) {
            return p.2.clone();
        }
        let known = crate::sys::IMAGES.contains(&ext(&path).as_str());
        let p = known.then(|| std::fs::read(&path).ok().and_then(|b| crate::sys::decode(&b).ok())).flatten().map(|b| {
            let size = (b.w, b.h);
            // No screen shows more: a photo from a camera would take 100 MB.
            let k = (2560.0 / b.w.max(b.h) as f32).min(1.0);
            let small = ((b.w as f32 * k).max(1.0) as u32, (b.h as f32 * k).max(1.0) as u32);
            let b = if k < 1.0 { Bitmap { w: small.0, h: small.1, rgba: Levels::new(b).scaled(small, (0, 0, small.0, small.1), true) } } else { b };
            Picture { size, levels: Rc::new(std::cell::RefCell::new(Levels::new(b))) }
        });
        self.pictures.insert(path, (stamp.0, stamp.1, p.clone()));
        p
    }
}

/// The file of a link or picture without a scheme. No network path: opening one
/// can send the user's Windows password to that computer.
pub fn local(url: &str, base: Option<&Path>) -> Option<PathBuf> {
    let scheme = url.find(':').is_some_and(|i| i > 1 && url[..i].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')));
    let path = percent_decode(url.split(['#', '?']).next().unwrap_or(""));
    if scheme || path.is_empty() || is_unc(&path) {
        return None;
    }
    let p = Path::new(&path);
    if p.is_absolute() { Some(p.into()) } else { Some(base?.join(p)) }
}

/// From where to where, in real pixels, the units `a..b` are in a row.
fn extent(p: &Para, row: usize, a: usize, b: usize) -> Option<(f32, f32)> {
    let mut out: Option<(f32, f32)> = None;
    for (x0, x1) in p.spans(row, a, b) {
        out = Some(out.map_or((x0, x1), |o| (o.0.min(x0), o.1.max(x1))));
    }
    out
}

/// What a layout depends on besides the text.
struct Look<'a> {
    width: f32,
    scale: f32,
    zoom: f32,
    theme: &'a Theme,
}

/// Where a line of text goes, and its look. `size` without the zoom.
struct Place {
    x: f32,
    y: f32,
    w: f32,
    align: f32,
    size: f32,
    bold: bool,
}

impl Look<'_> {
    /// Shapes one line of runs, wrapped, with its boxes and links. Returns its height.
    fn line(&self, fonts: &Fonts, out: &mut Laid, runs: &[Run], at: Place) -> f32 {
        let (s, z) = (self.scale, self.zoom);
        let style = |f: &Fmt| {
            let size = at.size * z * s * if f.code { 0.85 } else { 1.0 } * if f.small { 0.85 } else { 1.0 };
            let weight = if f.bold || at.bold { 600 } else { 400 };
            Style { italic: f.italic, ..Style::new(if f.code { Face::Mono } else { Face::Sans }, size).weight(weight) }
        };
        let empty = [Run { text: String::new(), fmt: Fmt::default() }];
        let runs = if runs.is_empty() { &empty[..] } else { runs };
        let ink = |f: &Fmt| f.ink.or(f.link.is_some().then_some(Ink::Link)).map(|i| i.of(self.theme));
        let spans: Vec<Span> = runs.iter().map(|r| Span { text: &r.text, style: style(&r.fmt), color: ink(&r.fmt) }).collect();
        let p = fonts.rich(&spans, Some((at.w * s).max(1.0)));
        let (pw, ph) = p.size();
        let x = at.x + (at.w - pw / s).max(0.0) * at.align;
        let c = &self.theme.colors;
        let mut from = 0;
        for r in runs {
            let to = from + r.text.encode_utf16().count();
            let f = &r.fmt;
            if f.code || f.mark || f.strike || f.under || f.link.is_some() {
                let link = f.link.as_ref().map(|l| {
                    // The runs of one link, such as a bold word in it, are one link.
                    match out.urls.last_mut() {
                        Some(u) if Rc::ptr_eq(&u.0, l) => u.1.push_str(&r.text),
                        _ => out.urls.push((l.clone(), r.text.clone())),
                    }
                    out.urls.len() - 1
                });
                let mut y = at.y;
                for (k, row) in p.rows.iter().enumerate() {
                    let h = row.height / s;
                    if let Some((x0, x1)) = extent(&p, k, from, to) {
                        let b = Rect::new(x + x0 / s, y, (x1 - x0) / s, h);
                        if f.code {
                            out.boxes.push((b.inset(-2.0 * z, 2.0 * z), 4.0 * z, c.surface_2));
                        }
                        if f.mark {
                            out.boxes.push((b, 0.0, mix(c.editor_bg, c.warn, 0.25)));
                        }
                        let color = ink(f).unwrap_or(c.editor_text);
                        if f.strike {
                            out.boxes.push((Rect::new(b.x, y + h * 0.55, b.w, 1.0), 0.0, color));
                        }
                        if f.under {
                            out.boxes.push((Rect::new(b.x, y + row.baseline / s + 2.0, b.w, 1.0), 0.0, color));
                        }
                        if let Some(l) = link {
                            out.links.push((b, l));
                        }
                    }
                    y += h;
                }
            }
            from = to;
        }
        out.lines.push(Line { x, y: at.y, p });
        ph / s
    }
}

/// Only for tests: what a leaf says.
#[cfg(test)]
impl Leaf {
    pub fn all_text(&self) -> String {
        self.plain((0, 0), (usize::MAX, usize::MAX))
    }
}

