//! What screen readers get: the rows on screen as text runs, and the selection in them.

use super::{Editor, Shape, Shown};
use crate::doc::{class, lossy, Class};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use suite_ui::accesskit::{self, Action, ActionData, Node, NodeId, Role, ScrollUnit, TextDirection, TextPosition, TextSelection};
use suite_ui::{Id, Para, Rect, Ui};
use unicode_segmentation::UnicodeSegmentation;

/// The most characters in a run: accesskit counts them in a byte.
const RUN: usize = 255;
/// A row of more runs than this gives only those that show: the rest would cost time for each frame.
const RUNS: usize = 8;
/// A longer text is not given as one value: that would cost time for each frame.
const SHORT: usize = 4096;

/// A part of a row in one direction. All but `row` is as accesskit wants it.
pub(super) struct Run {
    row: usize,
    text: String,
    lengths: Vec<u8>,
    /// Where each character starts, in units of the piece, and the end.
    stops: Vec<usize>,
    xs: Vec<f32>,
    widths: Vec<f32>,
    words: Vec<u8>,
    rtl: bool,
    left: f32,
    right: f32,
}

/// A run as it was given out in the last frame.
pub(super) struct Given {
    id: NodeId,
    /// Where the piece starts in the text, and where the line's break after this run ends, if it has one.
    start: usize,
    after: Option<usize>,
    /// Text of an input method in the piece: where, and how long.
    composing: Option<(usize, usize)>,
    shape: Rc<Shape>,
    at: usize,
}

impl Given {
    fn run(&self) -> &Run {
        &self.shape.runs.get().expect("made before it was given out")[self.at]
    }

    /// The place in the text of a character of this run.
    fn place(&self, index: usize) -> usize {
        let r = self.run();
        match (r.stops.get(index), self.after) {
            (Some(&s), _) => {
                self.start
                    + match self.composing {
                        Some((c, n)) if s > c => s.saturating_sub(n).max(c),
                        _ => s,
                    }
            }
            (None, Some(after)) => after,
            (None, None) => self.place(r.lengths.len()),
        }
    }
}

/// A piece of text as runs: reads the glyphs once, not once for each character.
pub(super) fn runs(text: &[u16], para: &Para) -> Vec<Run> {
    let s = lossy(text);
    // Each character as the caret sees it: its unit, bytes, and if a word starts there.
    let mut chars: Vec<(usize, Range<usize>, bool)> = Vec::with_capacity(s.len());
    let mut unit = 0;
    let mut before = None;
    for (b, g) in s.grapheme_indices(true) {
        let c = g.chars().next().and_then(class).unwrap_or(Class::Other);
        let word = before.is_none_or(|p| c != Class::Space && c != p);
        before = Some(c);
        // One that is longer than a byte can say is given in parts.
        let mut from = b;
        let mut from_unit = unit;
        for (i, c) in g.char_indices() {
            if b + i + c.len_utf8() - from > u8::MAX as usize {
                chars.push((from_unit, from..b + i, word && from == b));
                (from, from_unit) = (b + i, unit);
            }
            unit += c.len_utf16();
        }
        chars.push((from_unit, from..b + g.len(), word && from == b));
    }
    let mut out = Vec::new();
    for (row, r) in para.rows.iter().enumerate() {
        let first = chars.partition_point(|c| c.0 < r.start);
        let last = if row + 1 == para.rows.len() { chars.len() } else { chars.partition_point(|c| c.0 < r.end) };
        let cs = &chars[first..last.max(first)];
        // Left, right and direction of each character.
        let mut boxes: Vec<Option<(f32, f32, bool)>> = vec![None; cs.len()];
        for g in &r.glyphs {
            // A long character in parts, or marks: glyphs can share one, and one glyph can be more.
            let a = cs.partition_point(|c| c.0 <= g.start).max(1) - 1;
            let b = cs.partition_point(|c| c.0 < g.end).max(a + 1).min(cs.len());
            let w = g.w / (b - a).max(1) as f32;
            let rtl = g.level.is_rtl();
            for (i, slot) in boxes[a.min(b)..b].iter_mut().enumerate() {
                let i = if rtl { b - a - 1 - i } else { i };
                let (x0, x1) = (g.x + w * i as f32, g.x + w * (i + 1) as f32);
                *slot = Some(slot.map_or((x0, x1, rtl), |o| (o.0.min(x0), o.1.max(x1), o.2)));
            }
        }
        // Spaces that did not fit in the row have no glyph.
        let mut prev = (0.0, 0.0, false);
        let boxes: Vec<(f32, f32, bool)> = boxes
            .into_iter()
            .map(|b| {
                let x = if prev.2 { prev.0 } else { prev.1 };
                prev = b.unwrap_or((x, x, prev.2));
                prev
            })
            .collect();
        let mut from = 0;
        loop {
            let rtl = boxes.get(from).is_some_and(|b| b.2);
            let n = boxes[from..].iter().take(RUN).take_while(|b| b.2 == rtl).count();
            let total = cs.len();
            let end = chars.get(first + from + n).map_or(text.len(), |c| c.0);
            let (cs, boxes) = (&cs[from..from + n], &boxes[from..from + n]);
            let (left, right) = if n == 0 { (0.0, 0.0) } else { boxes.iter().fold((f32::MAX, f32::MIN), |s, b| (s.0.min(b.0), s.1.max(b.1))) };
            out.push(Run {
                row,
                text: cs.first().map_or("", |c| &s[c.1.start..cs[n - 1].1.end]).into(),
                lengths: cs.iter().map(|c| c.1.len() as u8).collect(),
                stops: cs.iter().map(|c| c.0).chain([end]).collect(),
                xs: boxes.iter().map(|b| if rtl { right - b.1 } else { b.0 - left }).collect(),
                widths: boxes.iter().map(|b| b.1 - b.0).collect(),
                words: (0..n).filter(|&i| cs[i].2).map(|i| i as u8).collect(),
                rtl,
                left,
                right,
            });
            from += n;
            if from >= total {
                break;
            }
        }
    }
    out
}

impl Editor {
    /// Adds the editor and the rows on screen to the tree. `px` is the editor in real pixels.
    pub(super) fn nodes(&mut self, ui: &mut Ui, id: Id, label: &str, r: Rect, px: Rect, shown: &[Shown]) {
        let mut nodes: Vec<(NodeId, Node)> = Vec::new();
        self.given.clear();
        let x = px.x + self.text_x() - self.left;
        for s in shown {
            let composing = self.composing(s.p);
            if s.shape.runs.get().is_none() {
                let _ = s.shape.runs.set(runs(&self.shown_text(s.p), &s.shape));
            }
            let all = s.shape.runs.get().expect("just made");
            let (end, brk) = self.doc.line(s.p.line);
            let brk = if s.p.last { brk.units().len() } else { 0 };
            let mut row = None;
            for (at, run) in all.iter().enumerate() {
                let y = s.y + run.row as f32 * self.row_h;
                if y + self.row_h <= 0.0 || y >= self.view_h() {
                    continue;
                }
                if all.len() > RUNS && !self.wrap && (x + run.right < px.x || x + run.left > px.right()) {
                    continue;
                }
                let mut h = DefaultHasher::new();
                (id.0, s.p.line, s.p.part, at).hash(&mut h);
                let node_id = NodeId(h.finish() | 1 << 63);
                let ends = brk > 0 && at + 1 == all.len();
                let mut n = Node::new(Role::TextRun);
                let (mut text, mut lengths, mut xs, mut widths) = (run.text.clone(), run.lengths.clone(), run.xs.clone(), run.widths.clone());
                if ends {
                    // Every kind of break is one character that ends in LF.
                    text.push_str(if brk == 2 { "\r\n" } else { "\n" });
                    lengths.push(brk as u8);
                    xs.push(run.right - run.left);
                    widths.push(self.row_h / 3.0);
                }
                n.set_value(text);
                n.set_character_lengths(lengths);
                n.set_character_positions(xs);
                n.set_character_widths(widths);
                n.set_word_starts(run.words.clone());
                n.set_text_direction(if run.rtl { TextDirection::RightToLeft } else { TextDirection::LeftToRight });
                let (top, tail) = ((px.y + y) as f64, if ends { self.row_h / 3.0 } else { 0.0 });
                let (left, right) = if run.rtl { (x + run.left - tail, x + run.right) } else { (x + run.left, x + run.right + tail) };
                n.set_bounds(accesskit::Rect::new(left as f64, top, right as f64, top + self.row_h as f64));
                n.add_action(Action::ScrollIntoView);
                if let (Some((before, node)), true) = (nodes.last_mut(), row == Some(run.row)) {
                    node.set_next_on_line(node_id);
                    n.set_previous_on_line(*before);
                }
                row = Some(run.row);
                nodes.push((node_id, n));
                self.given.push(Given { id: node_id, start: s.p.start, after: ends.then_some(end.end + brk), composing, shape: s.shape.clone(), at });
            }
        }
        let (anchor, caret) = (self.doc.anchor(), self.doc.caret());
        let focus = self.text_position(caret, self.doc.upstream);
        let anchor = if anchor == caret { focus } else { self.text_position(anchor, false) };
        let b = self.doc.buffer();
        let value = (b.len() <= SHORT).then(|| lossy(&b.to_vec()));
        let role = if self.read_only { Role::Document } else { Role::MultilineTextInput };
        ui.node(id, role, label, r, |n| {
            n.set_children(nodes.iter().map(|n| n.0).collect::<Vec<_>>());
            if let (Some(anchor), Some(focus)) = (anchor, focus) {
                n.set_text_selection(TextSelection { anchor, focus });
            }
            if let Some(v) = value {
                n.set_value(v);
            }
            for a in [Action::Focus, Action::SetTextSelection, Action::ScrollUp, Action::ScrollDown] {
                n.add_action(a);
            }
            if self.read_only {
                n.set_read_only();
            } else {
                n.add_action(Action::ReplaceSelectedText);
                n.add_action(Action::SetValue);
            }
        });
        ui.add_nodes(nodes);
    }

    /// A place in the text as the tree has it. Off screen: the start or end of what shows.
    fn text_position(&self, pos: usize, upstream: bool) -> Option<TextPosition> {
        let i = self.given.partition_point(|g| g.place(0) <= pos);
        let mut g = self.given.get(i.max(1) - 1)?;
        if upstream && i > 1 && g.place(0) == pos {
            g = &self.given[i - 2];
        }
        let n = g.run().lengths.len() + g.after.is_some() as usize;
        let index = if i == 0 { 0 } else { (1..=n).take_while(|&k| g.place(k) <= pos).last().unwrap_or(0) };
        Some(TextPosition { node: g.id, character_index: index })
    }

    /// Does what a screen reader asks for. False when it asks for something else.
    pub(super) fn asked(&mut self, ui: &mut Ui, id: Id) {
        let run = |n: NodeId| self.given.iter().find(|g| g.id == n);
        let Some(q) = ui.input.action.take_if(|q| q.target_node == id || run(q.target_node).is_some()) else { return };
        let place = |p: TextPosition| run(p.node).map(|g| g.place(p.character_index));
        match (q.action, q.data) {
            (Action::Focus | Action::Click, _) => ui.set_focus(Some(id)),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(s))) => {
                if let (Some(a), Some(c)) = (place(s.anchor), place(s.focus)) {
                    self.doc.select(a, c);
                    self.after();
                }
            }
            (Action::ReplaceSelectedText, Some(ActionData::Value(v))) => self.insert(&v.encode_utf16().collect::<Vec<u16>>()),
            (Action::SetValue, Some(ActionData::Value(v))) if !self.read_only => {
                let v = self.doc.with_breaks(&v.encode_utf16().collect::<Vec<u16>>());
                self.replace_text(&v);
            }
            (Action::ScrollIntoView, _) => match run(q.target_node).map(|g| g.place(0)) {
                Some(pos) => self.show(pos),
                None => self.reveal(),
            },
            (a @ (Action::ScrollUp | Action::ScrollDown), unit) => {
                let by = if unit == Some(ActionData::ScrollUnit(ScrollUnit::Item)) { self.row_h } else { (self.view_h() - self.row_h).max(self.row_h) };
                self.scroll(0.0, if a == Action::ScrollUp { -by } else { by });
            }
            _ => {}
        }
    }
}
