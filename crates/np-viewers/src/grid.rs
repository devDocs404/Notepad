//! A grid of cells: header with sorting and resizing, selection, copy. Only the
//! cells that show are drawn.

use crate::util::{main_mods, scroll_x, BAR};
use std::cmp::Ordering;
use std::hash::Hash;
use suite_ui::accesskit::{Action, Role, SortDirection};
use suite_ui::{height, Cursor, Icon, Key, Mods, Rect, Ui, BODY};

const HEAD: f32 = 32.0;
const ROW: f32 = height::COMPACT;
const PAD: f32 = 12.0;
const LEAST: f32 = 40.0;
/// A cell shows no more characters than this; a copy has all.
const SHOWN: usize = 400;

/// A table of text. Rows can be shorter than the header.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Columns of numbers stand at the right.
    pub right: Vec<bool>,
}

impl Sheet {
    pub fn new(name: String, head: Vec<String>, rows: Vec<Vec<String>>) -> Sheet {
        let right = (0..head.len())
            .map(|c| {
                let cells = rows.iter().take(200).filter_map(|r| r.get(c)).filter(|s| !s.trim().is_empty());
                let (mut n, mut numbers) = (0, 0);
                for s in cells {
                    n += 1;
                    numbers += number(s).is_some() as usize;
                }
                n > 0 && numbers * 10 >= n * 8
            })
            .collect();
        Sheet { name, head, rows, right }
    }

    fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map_or("", String::as_str)
    }
}

/// The value of "-1,234.50", "$12", "45%", "1e6".
pub fn number(s: &str) -> Option<f64> {
    let mut t = s.trim();
    let minus = t.starts_with('-');
    t = t.trim_start_matches(['$', '€', '£', '¥', '₱', '+', '-', ' ']).trim_end_matches(['%', ' ']);
    if !t.starts_with(|c: char| c.is_ascii_digit() || c == '.') || !t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'e' | b'E' | b'+' | b'-')) {
        return None;
    }
    let v: f64 = t.replace(',', "").parse().ok()?;
    Some(if minus { -v } else { v })
}

/// Places in the grid as it is shown: row, column.
type Place = (usize, usize);

#[derive(Default)]
pub struct Grid {
    widths: Vec<f32>,
    /// The sheet's row for each row shown.
    order: Vec<u32>,
    pub sort: Option<(usize, bool)>,
    /// Where the selection started, and its other corner.
    sel: Option<(Place, Place)>,
    x: f32,
    y: f32,
}

impl Grid {
    pub fn new(s: &Sheet) -> Grid {
        let widths = (0..s.head.len()).map(|c| wanted(s, c, 1000).min(360.0)).collect();
        Grid { widths, order: (0..s.rows.len() as u32).collect(), ..Grid::default() }
    }

    /// Sorts by a column; `None` is the file's order. Empty cells come last either way.
    /// `value` gives a number where the text of a cell is not what counts.
    pub fn sort_by(&mut self, s: &Sheet, by: Option<(usize, bool)>, value: &dyn Fn(usize, usize) -> Option<f64>) {
        self.sort = by;
        self.order = (0..s.rows.len() as u32).collect();
        self.sel = None;
        let Some((col, down)) = by else { return };
        enum Of {
            Number(f64),
            Text(String),
            Nothing,
        }
        let keys: Vec<Of> = (0..s.rows.len())
            .map(|r| {
                let t = s.cell(r, col).trim();
                match value(r, col).or_else(|| number(t)) {
                    Some(n) => Of::Number(n),
                    None if t.is_empty() => Of::Nothing,
                    None => Of::Text(t.to_lowercase()),
                }
            })
            .collect();
        self.order.sort_by(|&a, &b| {
            let o = match (&keys[a as usize], &keys[b as usize]) {
                (Of::Nothing, Of::Nothing) => Ordering::Equal,
                (Of::Nothing, _) => return Ordering::Greater,
                (_, Of::Nothing) => return Ordering::Less,
                (Of::Number(x), Of::Number(y)) => x.total_cmp(y),
                (Of::Text(x), Of::Text(y)) => x.cmp(y),
                (Of::Number(_), Of::Text(_)) => Ordering::Less,
                (Of::Text(_), Of::Number(_)) => Ordering::Greater,
            };
            if down { o.reverse() } else { o }
        });
    }

    /// The selected cells as a spreadsheet takes them: tabs and lines.
    pub fn copy(&self, s: &Sheet) -> String {
        let Some((a, b)) = self.sel else { return String::new() };
        let mut out = String::new();
        let rows = &self.order[a.0.min(b.0)..=a.0.max(b.0)];
        for (i, &r) in rows.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            for c in a.1.min(b.1)..=a.1.max(b.1) {
                if c > a.1.min(b.1) {
                    out.push('\t');
                }
                let t = s.cell(r as usize, c);
                if t.contains(['\t', '\n', '"']) && a != b {
                    out.push_str(&format!("\"{}\"", t.replace('"', "\"\"")));
                } else {
                    out.push_str(t);
                }
            }
        }
        out
    }

    /// Draws the grid. Returns the sheet's row that was opened with a double-click or Enter.
    pub fn frame(&mut self, ui: &mut Ui, r: Rect, s: &Sheet, name: impl Hash, value: &dyn Fn(usize, usize) -> Option<f64>) -> Option<usize> {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.editor_bg);
        let id = ui.begin(("grid", name), Role::Grid, &s.name, r);
        let all_w: f32 = self.widths.iter().sum();
        let all_h = self.order.len() as f32 * ROW;
        let mut body = r;
        let head = body.take_top(HEAD);
        if all_w > body.w - BAR {
            body.h = (body.h - BAR).max(0.0);
        }
        // A row's own width: without the scroll bar.
        let view = Rect { w: (body.w - BAR).max(0.0), ..body };

        let key = ui.input.key.take();
        let a = ui.interact(id, view, true);
        ui.input.key = key;
        let mut opened = None;
        if a.focused {
            opened = self.keys(ui, s, view);
        }
        let xid = ui.id("across");
        self.x = scroll_x(ui, xid, Rect::new(r.x, r.y, view.w, r.h), all_w, self.x);
        ui.mem.scroll.insert(id, self.y);
        self.y = ui.scroll(id, body, all_h);

        if a.held && ui.mem.active == Some(id) && !self.order.is_empty() && !self.widths.is_empty() {
            let m = ui.input.mouse;
            let row = (((m.1 - view.y + self.y) / ROW).max(0.0) as usize).min(self.order.len() - 1);
            let mut x = view.x - self.x;
            let col = self.widths.iter().take_while(|w| {
                x += **w;
                x <= m.0
            });
            let at = (row, col.count().min(self.widths.len() - 1));
            let below = m.1 >= view.y + all_h - self.y;
            if ui.input.pressed && below {
                self.sel = None;
            } else if ui.input.pressed && !ui.input.mods.shift {
                self.sel = Some((at, at));
                if a.double {
                    opened = Some(self.order[row] as usize);
                }
            } else if let Some(sel) = &mut self.sel {
                sel.1 = at;
                self.show(at, view);
            }
        }

        // Only the columns and rows that show.
        let mut cols = Vec::new();
        let mut x = r.x - self.x;
        for (i, w) in self.widths.iter().enumerate() {
            if x + w > view.x && x < view.right() {
                cols.push((i, x, *w));
            }
            x += w;
        }
        let first = (self.y / ROW) as usize;
        let last = (((self.y + view.h) / ROW).ceil() as usize).min(self.order.len());
        ui.clip(view);
        for row in first..last {
            let y = view.y + (row as f64 * ROW as f64 - self.y as f64) as f32;
            for &(col, x, w) in &cols {
                let b = Rect::new(x, y, w, ROW);
                let on = self.sel.is_some_and(|(p, q)| (p.0.min(q.0)..=p.0.max(q.0)).contains(&row) && (p.1.min(q.1)..=p.1.max(q.1)).contains(&col));
                if on {
                    ui.fill(b, 0.0, c.selection);
                }
                ui.fill(Rect::new(b.right() - 1.0, y, 1.0, ROW), 0.0, c.border);
                let t = s.cell(self.order[row] as usize, col);
                if t.is_empty() {
                    continue;
                }
                let t = short(t);
                ui.text(b.inset(PAD, 0.0), &t, BODY, c.editor_text, if s.right[col] { 1.0 } else { 0.0 });
                let cid = ui.id((row, col));
                ui.node(cid, Role::Cell, &t, b.and(view), |n| {
                    n.set_row_index(row);
                    n.set_column_index(col);
                    n.set_selected(on);
                });
            }
            ui.fill(Rect::new(view.x, y + ROW - 1.0, (r.x + all_w - self.x - view.x).min(view.w), 1.0), 0.0, c.border);
        }
        ui.unclip();
        self.header(ui, head, s, &cols, value);
        ui.end();
        ui.out.again |= opened.is_some();
        opened
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, s: &Sheet, cols: &[(usize, f32, f32)], value: &dyn Fn(usize, usize) -> Option<f64>) {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.surface_2);
        ui.fill(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), 0.0, c.border_strong);
        ui.clip(r);
        let mut sort = None;
        for &(col, x, w) in cols {
            let b = Rect::new(x, r.y, w, r.h - 1.0);
            let id = ui.id(("head", col));
            let a = ui.interact(id, b, false);
            if a.hovered {
                ui.fill(b, 0.0, c.surface_3);
            }
            let by = self.sort.filter(|s| s.0 == col);
            let mut t = b.inset(PAD, 0.0);
            if let Some((_, down)) = by {
                let i = t.take_right(14.0);
                ui.icon(i, if down { Icon::Down } else { Icon::Up }, 12.0, c.text_2);
            }
            let name = short(&s.head[col]);
            ui.text(t, &name, BODY.weight(600), c.text, if s.right[col] { 1.0 } else { 0.0 });
            ui.node(id, Role::ColumnHeader, &name, b.and(r), |n| {
                n.add_action(Action::Click);
                n.set_column_index(col);
                if let Some((_, down)) = by {
                    n.set_sort_direction(if down { SortDirection::Descending } else { SortDirection::Ascending });
                }
            });
            if a.clicked {
                // Up, down, then the file's order again.
                sort = Some(match by {
                    None => Some((col, false)),
                    Some((_, false)) => Some((col, true)),
                    Some(_) => None,
                });
            }
        }
        // The edges come after the names, so that they are on top.
        for &(col, x, w) in cols {
            let edge = Rect::new(x + w - 5.0, r.y, 10.0, r.h);
            ui.fill(Rect::new(x + w - 1.0, r.y + 6.0, 1.0, r.h - 12.0), 0.0, c.border_strong);
            let id = ui.id(("edge", col));
            let a = ui.interact(id, edge, false);
            if a.hovered || a.held {
                ui.out.cursor = Cursor::ResizeH;
            }
            if a.double {
                self.widths[col] = wanted(s, col, usize::MAX).min(1000.0);
                ui.out.again = true;
            } else if a.held && ui.input.moved {
                self.widths[col] = (ui.input.mouse.0 - x).clamp(LEAST, 2000.0);
                ui.out.again = true;
            }
        }
        ui.unclip();
        if let Some(by) = sort {
            self.sort_by(s, by, value);
        }
    }

    fn keys(&mut self, ui: &mut Ui, s: &Sheet, view: Rect) -> Option<usize> {
        let main = main_mods();
        if self.order.is_empty() || self.widths.is_empty() {
            return None;
        }
        let end = (self.order.len() - 1, self.widths.len() - 1);
        if ui.take_key(Key::Letter('a'), main) {
            self.sel = Some(((0, 0), end));
        }
        if self.sel.is_some() && ui.take_key(Key::Letter('c'), main) {
            ui.clip.set(self.copy(s));
        }
        let none = Mods::default();
        let page = ((view.h / ROW) as usize).max(2) - 1;
        let at = self.sel.map(|s| s.1);
        for mods in [none, Mods { shift: true, ..none }, main, Mods { shift: true, ..main }] {
            let far = mods.ctrl || mods.logo;
            let p = at.unwrap_or((0, 0));
            for (key, to) in [
                (Key::Up, (if far { 0 } else { p.0.saturating_sub(1) }, p.1)),
                (Key::Down, (if far { end.0 } else { p.0 + at.is_some() as usize }, p.1)),
                (Key::Left, (p.0, if far { 0 } else { p.1.saturating_sub(1) })),
                (Key::Right, (p.0, if far { end.1 } else { p.1 + at.is_some() as usize })),
                (Key::PageUp, (p.0.saturating_sub(page), p.1)),
                (Key::PageDown, (p.0 + page, p.1)),
                (Key::Home, if far { (0, 0) } else { (p.0, 0) }),
                (Key::End, if far { end } else { (p.0, end.1) }),
            ] {
                if ui.take_key(key, mods) {
                    let to = (to.0.min(end.0), to.1.min(end.1));
                    let from = self.sel.filter(|_| mods.shift).map_or(to, |s| s.0);
                    self.sel = Some((from, to));
                    self.show(to, view);
                }
            }
        }
        let row = at?.0;
        ui.take_key(Key::Enter, none).then(|| self.order[row] as usize)
    }

    /// Scrolls so that a cell shows.
    fn show(&mut self, at: Place, view: Rect) {
        let y = at.0 as f32 * ROW;
        self.y = self.y.min(y).max(y + ROW - view.h).max(0.0);
        let x: f32 = self.widths[..at.1].iter().sum();
        self.x = self.x.max(x + self.widths[at.1] - view.w).min(x).max(0.0);
    }
}

/// One line for a cell.
fn short(t: &str) -> String {
    t.chars().take(SHOWN).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// About the width that shows a column whole, from its first `rows` rows.
fn wanted(s: &Sheet, col: usize, rows: usize) -> f32 {
    let n = (0..s.rows.len().min(rows)).map(|r| s.cell(r, col).chars().take(SHOWN).count()).max().unwrap_or(0);
    // Room for the arrow beside the name.
    let n = n.max(s.head[col].chars().take(SHOWN).count() + 3);
    (n as f32 * 7.6 + 6.0 + PAD * 2.0).max(LEAST + 16.0)
}
