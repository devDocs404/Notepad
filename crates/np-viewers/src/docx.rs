//! Word and RTF files as blocks for `Rich`.

use crate::markdown::with_widths;
use crate::rich::{Body, Cell, Fmt, Ink, Leaf, Marker, Rich, Run, GAP, SIZE};
use crate::util::{part, plural};
use crate::{Event, Ready, View};
use docx_lite::{Document, ListType, Paragraph};
use np_core::encoding::{decode, Encoding};
use std::path::Path;
use suite_ui::{Rect, Ui};

/// A Word or RTF file, to read.
pub struct Docx {
    rich: Rich,
    status: Vec<(String, String)>,
}

impl View for Docx {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        self.rich.frame(ui, r, "Document");
        None
    }

    fn status(&self) -> Vec<(String, String)> {
        self.status.clone()
    }
}

pub fn load(path: &Path) -> Result<Ready, String> {
    let doc = docx_lite::parse_document_from_path(path).map_err(|e| format!("The Word document could not be read: {e}"))?;
    Ok(Box::new(move || Box::new(Docx::new(&doc))))
}

pub fn load_rtf(path: &Path) -> Result<Ready, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if !bytes.starts_with(b"{\\rtf") {
        return Err("This is not an RTF file.".into());
    }
    Ok(Box::new(move || Box::new(Docx { rich: Rich::new(rtf_blocks(&bytes), None), status: vec![part("Type", "RTF")] })))
}

impl Docx {
    pub fn new(doc: &Document) -> Docx {
        let n = doc.paragraphs.iter().filter(|p| !p.to_text().trim().is_empty()).count();
        let mut status = vec![part("Type", "DOCX"), part("Paragraphs", plural(n, "paragraph"))];
        if !doc.tables.is_empty() {
            status.push(part("Tables", plural(doc.tables.len(), "table")));
        }
        Docx { rich: Rich::new(docx_blocks(doc), None), status }
    }
}

fn runs(p: &Paragraph) -> Vec<Run> {
    let one = |r: &docx_lite::Run| Run { text: r.text.replace('\r', ""), fmt: Fmt { bold: r.bold, italic: r.italic, under: r.underline, ..Fmt::default() } };
    p.runs.iter().map(one).collect()
}

fn empty(p: &Paragraph) -> bool {
    p.runs.iter().all(|r| r.text.trim().is_empty())
}

/// By the name of the paragraph's style.
fn heading(style: Option<&str>) -> u8 {
    let s = style.unwrap_or("").to_ascii_lowercase().replace(' ', "");
    match s.as_str() {
        "title" | "heading1" | "1" => 1,
        "subtitle" | "heading2" | "2" => 2,
        "heading3" | "3" => 3,
        s if s.starts_with("heading") => 4,
        _ => 0,
    }
}

/// Ceiling: docx-lite gives the tables apart from the text, so they come after it.
fn docx_blocks(doc: &Document) -> Vec<Leaf> {
    let mut out = Vec::new();
    let muted = |mut l: Leaf| {
        l.ink = Ink::Muted;
        l
    };
    for p in doc.headers.iter().flat_map(|h| &h.paragraphs).filter(|p| !empty(p)) {
        out.push(muted(Leaf::text(runs(p), 4.0)));
    }
    if !out.is_empty() {
        out.push(Leaf::new(Body::Rule, 8.0));
    }
    let mut lists = doc.lists.iter();
    for p in &doc.paragraphs {
        if let (Some(_), Some(level)) = (p.numbering_id, p.numbering_level) {
            let level = level.clamp(0, 8) as usize;
            let marker = match lists.next() {
                Some(i) if i.list_type == ListType::Numbered && i.number.is_some() => Marker::Text(format!("{}.", i.number.as_deref().unwrap_or(""))),
                _ => Marker::Bullet(level.min(2)),
            };
            let mut l = Leaf::text(runs(p), 6.0);
            l.left = 32.0 * (level + 1) as f32;
            l.marker = Some(marker);
            out.push(l);
        } else if !empty(p) {
            let head = heading(p.style.as_deref());
            let size = [SIZE, 28.0, 22.0, 18.0, 16.0][head as usize];
            out.push(Leaf::new(Body::Text { runs: runs(p), size, head, align: 0.0 }, if head > 0 { 24.0 } else { 10.0 }));
        }
    }
    for t in &doc.tables {
        let cell = |c: &docx_lite::TableCell, head| {
            let mut all: Vec<Run> = Vec::new();
            for (i, p) in c.paragraphs.iter().enumerate() {
                if i > 0 {
                    all.push(Run { text: "\n".into(), fmt: Fmt::default() });
                }
                all.extend(runs(p));
            }
            Cell { runs: all, head, align: 0.0 }
        };
        let rows = t.rows.iter().enumerate().map(|(i, r)| r.cells.iter().map(|c| cell(c, i == 0)).collect()).collect();
        for (i, (cells, widths)) in with_widths(rows).into_iter().enumerate() {
            out.push(Leaf::new(Body::Row { cells, widths, first: i == 0 }, if i == 0 { GAP } else { 0.0 }));
        }
    }
    if !doc.footnotes.is_empty() {
        out.push(Leaf::new(Body::Rule, 24.0));
    }
    for (i, n) in doc.footnotes.iter().enumerate() {
        let mut l = muted(Leaf::text(n.paragraphs.iter().flat_map(runs).collect(), 6.0));
        l.left = 32.0;
        l.marker = Some(Marker::Text(format!("{}.", i + 1)));
        out.push(l);
    }
    if let Some(l) = out.first_mut() {
        l.gap = 24.0;
    }
    out
}

/// The text of an RTF file with bold, italic and underline.
/// Ceiling: no fonts, colors, tables or pictures.
fn rtf_blocks(b: &[u8]) -> Vec<Leaf> {
    #[derive(Clone, Default)]
    struct State {
        fmt: Fmt,
        /// In a part that is not text, such as the list of fonts.
        skip: bool,
        /// How many characters stand after each \u for old readers.
        uc: usize,
    }
    let mut out: Vec<Leaf> = Vec::new();
    let mut line: Vec<Run> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut units: Vec<u16> = Vec::new();
    let mut now = State { uc: 1, ..State::default() };
    let mut stack: Vec<State> = Vec::new();
    let mut drop = 0;
    let mut i = 0;

    fn say(line: &mut Vec<Run>, t: &str, fmt: &Fmt) {
        match line.last_mut() {
            Some(r) if r.fmt == *fmt => r.text.push_str(t),
            _ => line.push(Run { text: t.into(), fmt: fmt.clone() }),
        }
    }
    // Text waits as bytes or UTF-16 units: a character can take several of them.
    macro_rules! settle {
        () => {
            if !bytes.is_empty() {
                let t = String::from_utf16_lossy(&decode(&bytes, Encoding::Ansi));
                say(&mut line, &t, &now.fmt);
                bytes.clear();
            }
            if !units.is_empty() {
                say(&mut line, &String::from_utf16_lossy(&units), &now.fmt);
                units.clear();
            }
        };
    }
    macro_rules! byte {
        ($c:expr) => {
            if drop > 0 {
                drop -= 1;
            } else if !now.skip {
                if !units.is_empty() {
                    settle!();
                }
                bytes.push($c);
            }
        };
    }
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            b'{' => {
                settle!();
                stack.push(now.clone());
                drop = 0;
            }
            b'}' => {
                settle!();
                drop = 0;
                match stack.pop() {
                    Some(s) => now = s,
                    None => break,
                }
            }
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&n) = b.get(i) else { break };
                if !n.is_ascii_alphabetic() {
                    i += 1;
                    match n {
                        b'\'' => {
                            let hex = |c: Option<&u8>| c.and_then(|c| (*c as char).to_digit(16));
                            if let (Some(h), Some(l)) = (hex(b.get(i)), hex(b.get(i + 1))) {
                                byte!((h * 16 + l) as u8);
                            }
                            i += 2;
                        }
                        b'*' => now.skip = true,
                        b'~' => byte!(b' '),
                        b'_' => byte!(b'-'),
                        b'\\' | b'{' | b'}' => byte!(n),
                        b'\n' | b'\r' if !now.skip => {
                            settle!();
                            out.push(Leaf::text(std::mem::take(&mut line), 0.0));
                        }
                        _ => {}
                    }
                    continue;
                }
                let from = i;
                while b.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                let word = &b[from..i];
                let num = i;
                if b.get(i) == Some(&b'-') {
                    i += 1;
                }
                while b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let n: Option<i64> = std::str::from_utf8(&b[num..i]).ok().and_then(|s| s.parse().ok());
                if b.get(i) == Some(&b' ') {
                    i += 1;
                }
                let on = n != Some(0);
                match word {
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"header" | b"headerl" | b"headerr" | b"headerf" | b"footer" | b"footerl" | b"footerr" | b"footerf"
                    | b"object" | b"themedata" | b"listtable" | b"listoverridetable" | b"generator" | b"fldinst" => now.skip = true,
                    b"bin" => i = i.saturating_add(n.unwrap_or(0).max(0) as usize),
                    b"uc" => now.uc = n.unwrap_or(1).clamp(0, 16) as usize,
                    b"u" => {
                        if !now.skip {
                            if !bytes.is_empty() {
                                settle!();
                            }
                            units.push(n.unwrap_or(0) as u16);
                        }
                        drop = now.uc;
                    }
                    _ if now.skip => {}
                    b"par" | b"sect" | b"page" | b"row" => {
                        settle!();
                        out.push(Leaf::text(std::mem::take(&mut line), 0.0));
                    }
                    b"line" => {
                        settle!();
                        say(&mut line, "\n", &now.fmt);
                    }
                    b"tab" | b"cell" => byte!(b'\t'),
                    b"b" | b"i" | b"ul" | b"ulnone" | b"plain" => {
                        settle!();
                        match word {
                            b"b" => now.fmt.bold = on,
                            b"i" => now.fmt.italic = on,
                            b"ul" => now.fmt.under = on,
                            b"ulnone" => now.fmt.under = false,
                            _ => now.fmt = Fmt::default(),
                        }
                    }
                    _ => {
                        let sign = match word {
                            b"emdash" => 0x2014,
                            b"endash" => 0x2013,
                            b"bullet" => 0x2022,
                            b"lquote" => 0x2018,
                            b"rquote" => 0x2019,
                            b"ldblquote" => 0x201C,
                            b"rdblquote" => 0x201D,
                            _ => continue,
                        };
                        if !bytes.is_empty() {
                            settle!();
                        }
                        units.push(sign);
                    }
                }
            }
            _ => byte!(c),
        }
    }
    settle!();
    if !line.is_empty() {
        out.push(Leaf::text(line, 0.0));
    }
    // The whole file is in one group, so what ends a paragraph is seen; space above the first one only.
    if let Some(l) = out.first_mut() {
        l.gap = 24.0;
    }
    out
}
