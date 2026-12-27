//! CSV and TSV files, and spreadsheets through calamine.

use crate::grid::{number, Grid, Sheet};
use crate::util::{count, ext, part, plural};
use crate::{Event, Ready, View};
use calamine::{Data, Reader};
use np_core::encoding::{decode, detect};
use std::path::Path;
use suite_ui::accesskit::{Action, Role};
use suite_ui::{Rect, Ui, BODY};

const TABS: f32 = 32.0;

/// A CSV file or a spreadsheet, to read.
pub struct Table {
    kind: String,
    sheets: Vec<Sheet>,
    grids: Vec<Grid>,
    current: usize,
    /// How far the sheet tabs are scrolled.
    tabs: f32,
}

pub fn load_text(path: &Path) -> Result<Ready, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf16_lossy(&decode(&bytes, detect(&bytes)));
    drop(bytes);
    let (kind, sheet) = parse_text(&text, ext(path) == "tsv");
    Ok(Box::new(move || Box::new(Table::new(kind, vec![sheet]))))
}

pub fn load_sheets(path: &Path) -> Result<Ready, String> {
    let mut book = calamine::open_workbook_auto(path).map_err(|e| format!("The spreadsheet could not be read: {e}"))?;
    let mut sheets = Vec::new();
    for name in book.sheet_names() {
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let width = range.get_size().1;
        let mut rows: Vec<Vec<String>> = range.rows().map(|r| r.iter().map(say).collect()).collect();
        // The first row is the header when it has words in it.
        let named = rows.first().is_some_and(|r| r.iter().any(|c| !c.trim().is_empty() && number(c).is_none()));
        let first = if named { rows.remove(0) } else { Vec::new() };
        let head = (0..width.max(1)).map(|c| first.get(c).map(|s| s.trim()).filter(|s| !s.is_empty()).map_or_else(|| letters(c), Into::into)).collect();
        sheets.push(Sheet::new(name, head, rows));
    }
    if sheets.is_empty() {
        return Err("The spreadsheet has no tables.".into());
    }
    let kind = ext(path).to_uppercase();
    Ok(Box::new(move || Box::new(Table::new(kind, sheets))))
}

/// Text with commas, semicolons or tabs. Returns its kind and the table.
pub fn parse_text(text: &str, tsv: bool) -> (String, Sheet) {
    let by = delimiter(text, tsv);
    let mut rows = split(text, by);
    let width = rows.iter().map(Vec::len).max().unwrap_or(1);
    let first = if rows.is_empty() { Vec::new() } else { rows.remove(0) };
    let head = (0..width).map(|c| first.get(c).map(|s| s.trim()).filter(|s| !s.is_empty()).map_or_else(|| format!("Column {}", c + 1), Into::into)).collect();
    let kind = match by {
        b'\t' => "TSV",
        b';' => "CSV (;)",
        _ => "CSV (,)",
    };
    (kind.into(), Sheet::new("Table".into(), head, rows))
}

/// The sign that cuts the first lines into the same number of parts.
fn delimiter(text: &str, tsv: bool) -> u8 {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(20).collect();
    let mut best = (0, if tsv { b'\t' } else { b',' });
    for by in *b"\t,;" {
        let counts: Vec<usize> = lines
            .iter()
            .map(|l| {
                let mut quoted = false;
                l.bytes()
                    .filter(|&b| {
                        quoted ^= b == b'"';
                        b == by && !quoted
                    })
                    .count()
            })
            .collect();
        let with = counts.iter().filter(|&&c| c > 0).count();
        let same = counts.iter().filter(|&&c| c > 0 && c == counts[0]).count();
        let score = same * 1000 + with * 100 + counts.iter().sum::<usize>() + if tsv && by == b'\t' && with > 0 { 500 } else { 0 };
        if with > 0 && score > best.0 {
            best = (score, by);
        }
    }
    best.1
}

/// RFC 4180: a quoted field can hold the delimiter, line breaks and `""`.
fn split(text: &str, by: u8) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            _ if quoted => field.push(c),
            '"' if field.is_empty() => quoted = true,
            '\r' | '\n' => {
                if c == '\r' && it.peek() == Some(&'\n') {
                    it.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ if c == by as char => row.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    while rows.last().is_some_and(|r: &Vec<String>| r.len() == 1 && r[0].is_empty()) {
        rows.pop();
    }
    rows
}

/// A, B ... Z, AA: the names of columns in a spreadsheet.
fn letters(mut i: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return out;
        }
        i = i / 26 - 1;
    }
}

fn say(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Data::DateTime(d) => date(d.as_f64()),
        Data::Error(e) => e.to_string(),
    }
}

/// A spreadsheet's date: days since 1900, which it takes for a leap year.
fn date(serial: f64) -> String {
    let days = serial.floor() as i64;
    let z = days - if days >= 60 { 2 } else { 1 } - 25567 + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    let s = ((serial - days as f64) * 86400.0).round() as i64;
    if s == 0 {
        return format!("{y:04}-{m:02}-{d:02}");
    }
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

impl Table {
    pub fn new(kind: String, sheets: Vec<Sheet>) -> Table {
        let grids = sheets.iter().map(Grid::new).collect();
        Table { kind, sheets, grids, current: 0, tabs: 0.0 }
    }

    fn sheet_tabs(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.surface);
        ui.fill(Rect::new(r.x, r.y, r.w, 1.0), 0.0, c.border);
        let widths: Vec<f32> = self.sheets.iter().map(|s| ui.measure(&s.name, BODY, None).0.min(200.0) + 28.0).collect();
        let w = ui.take_wheel(r);
        self.tabs = (self.tabs + w.0 + w.1).clamp(0.0, (widths.iter().sum::<f32>() - r.w).max(0.0));
        ui.begin("sheets", Role::TabList, "Sheets", r);
        ui.clip(r);
        let mut x = r.x - self.tabs;
        for (i, w) in widths.iter().enumerate() {
            let b = Rect::new(x, r.y + 1.0, *w, r.h - 1.0);
            x += w;
            if b.right() < r.x || b.x > r.right() {
                continue;
            }
            let id = ui.id(i);
            let a = ui.interact(id, b, true);
            let on = i == self.current;
            if on || a.hovered {
                ui.fill(b, 0.0, if on { c.editor_bg } else { c.surface_2 });
            }
            if on {
                ui.fill(Rect::new(b.x, b.y, b.w, 2.0), 0.0, c.accent);
            }
            let name = &self.sheets[i].name;
            ui.text(b.inset(14.0, 0.0), name, BODY, if on { c.text } else { c.text_2 }, 0.5);
            if a.focused {
                ui.frame(b.inset(1.0, 1.0), 2.0, c.accent);
            }
            ui.node(id, Role::Tab, name, b.and(r), |n| {
                n.set_selected(on);
                n.add_action(Action::Click);
            });
            if a.clicked {
                self.current = i;
            }
        }
        ui.unclip();
        ui.end();
    }
}

impl View for Table {
    fn frame(&mut self, ui: &mut Ui, mut r: Rect) -> Option<Event> {
        if self.sheets.len() > 1 {
            let b = r.take_bottom(TABS);
            self.sheet_tabs(ui, b);
        }
        let i = self.current;
        self.grids[i].frame(ui, r, &self.sheets[i], i, &|_, _| None);
        None
    }

    fn status(&self) -> Vec<(String, String)> {
        let s = &self.sheets[self.current];
        let mut out = vec![part("Type", &*self.kind)];
        if self.sheets.len() > 1 {
            out.push(part("Sheet", format!("{} ({} of {})", s.name, self.current + 1, count(self.sheets.len()))));
        }
        out.push(part("Rows", plural(s.rows.len(), "row")));
        out.push(part("Columns", plural(s.head.len(), "column")));
        out
    }
}
