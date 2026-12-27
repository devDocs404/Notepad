//! Markdown as blocks for `Rich`, made to look as GitHub renders it: the same
//! rules as np_core::markdown, which writes RTF for the Win32 app. That parser
//! writes its output as it reads, so only its small parts are shared.

use crate::mdtext::{alpha, autolinks, emoji, front_matter, roman, Seg};
use crate::rich::{cell_width, local, Body, Cell, Fmt, Ink, Leaf, Marker, Rich, Run, GAP, SIZE};
use crate::{Event, View};
use np_core::frontmatter::{self, Value};
use np_core::highlight;
use np_core::mdhtml::{self, Token};
use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event as Md, Options, Parser, Tag, TagEnd, TextMergeStream};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use suite_ui::{Rect, Ui};

/// The rendered view of a Markdown text.
pub struct Markdown {
    text: String,
    /// The `<details>` blocks that the user opened or closed.
    toggled: Vec<usize>,
    rich: Rich,
}

impl Markdown {
    /// `base` is the folder of the file, for relative links and pictures.
    pub fn new(text: &[u16], base: PathBuf) -> Markdown {
        let text = String::from_utf16_lossy(text);
        let rich = Rich::new(blocks(&text, &[]), Some(base));
        Markdown { text, toggled: Vec::new(), rich }
    }

    /// The text changed. The view stays where it is.
    pub fn set_text(&mut self, text: &[u16]) {
        self.text = String::from_utf16_lossy(text);
        self.rich.set(blocks(&self.text, &self.toggled));
    }

    /// 0 at the top, 1 at the end.
    pub fn scroll_fraction(&self) -> f32 {
        self.rich.part()
    }

    pub fn set_scroll_fraction(&mut self, part: f32) {
        self.rich.set_part(part);
    }

    /// 1 is the normal size. Ctrl+wheel over the view changes it too.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.rich.zoom = zoom.clamp(0.5, 4.0);
    }

    fn follow(&mut self, url: &str) -> Option<Event> {
        if let Some(n) = url.strip_prefix(DETAILS).and_then(|n| n.parse().ok()) {
            match self.toggled.iter().position(|&t| t == n) {
                Some(i) => drop(self.toggled.remove(i)),
                None => self.toggled.push(n),
            }
            self.rich.set(blocks(&self.text, &self.toggled));
            return None;
        }
        if let Some(name) = url.strip_prefix('#') {
            let name = np_core::markdown::percent_decode(name);
            self.rich.go_to(&name);
            return None;
        }
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            return Some(Event::Link(url.into()));
        }
        // Any other address (mailto:, file:, a program's own) does nothing, as in the Win32 app.
        let path = local(url, self.rich.base.as_deref())?;
        if path.is_file() {
            return Some(Event::Open(path));
        }
        Some(Event::Message(format!("{} was not found.", path.display())))
    }
}

impl View for Markdown {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        let url = self.rich.frame(ui, r, "Preview")?;
        ui.out.again = true;
        self.follow(&url)
    }

    fn status(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// The address of a `<details>` summary: no file name starts so.
const DETAILS: &str = "details:";
/// Lines of code in one leaf: a long block is cut, so that only what shows is shaped.
const CODE_LINES: usize = 40;
const LIST: f32 = 32.0;
const QUOTE: f32 = 20.0;
const ALERTS: [&str; 5] = ["Note", "Tip", "Important", "Warning", "Caution"];
/// The tags whose text GitHub shows as text.
const FILTERED: [&str; 9] = ["title", "textarea", "style", "xmp", "iframe", "noembed", "noframes", "script", "plaintext"];

/// The document as blocks. `toggled`: the numbers of the `<details>` blocks that
/// are not as the text says, open or closed.
pub fn blocks(text: &str, toggled: &[usize]) -> Vec<Leaf> {
    let (meta, body) = front_matter(text);
    let mut w = Writer { toggled, ..Writer::default() };
    if let Some((text, yaml)) = meta.filter(|m| !m.0.is_empty()) {
        match yaml.then(|| frontmatter::parse(text)).flatten() {
            Some(v) => w.meta(&v),
            None => w.code_block(text, if yaml { "yaml" } else { "toml" }),
        }
    }
    let o = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES | Options::ENABLE_GFM;
    for e in TextMergeStream::new(Parser::new_ext(body, o)) {
        match e {
            Md::Start(t) => w.start(t),
            Md::End(t) => w.finish(t),
            Md::Text(t) => w.text(&t),
            Md::Code(t) => w.styled(|f| f.code = true, |w| w.push(&t)),
            Md::Html(t) | Md::InlineHtml(t) => w.html(&t),
            Md::SoftBreak => w.text(" "),
            Md::HardBreak => w.push("\n"),
            Md::Rule => w.rule(),
            Md::TaskListMarker(on) => w.marker = Some(Marker::Check(on)),
            Md::FootnoteReference(l) => w.note_ref(&l),
            _ => {}
        }
    }
    w.close()
}

/// An open quote or list.
struct Open {
    list: bool,
    left: f32,
    lists: usize,
    bars: usize,
    ink: Option<Ink>,
}

struct Table {
    align: Vec<f32>,
    rows: Vec<Vec<Cell>>,
    head: bool,
}

struct Note {
    label: String,
    leaves: Vec<Leaf>,
}

#[derive(Default)]
struct Writer<'a> {
    out: Vec<Leaf>,
    /// The paragraph or cell being read.
    runs: Vec<Run>,
    fmt: Fmt,
    /// What `fmt` was before each open inline tag.
    stack: Vec<(String, Fmt)>,
    /// Space that the block before wants under it.
    gap: f32,
    left: f32,
    bars: Vec<(f32, Ink)>,
    joined: usize,
    ink: Option<Ink>,
    open: Vec<Open>,
    /// The next number of each open list; None for bullets.
    lists: Vec<Option<u64>>,
    marker: Option<Marker>,
    head: u8,
    align: Vec<f32>,
    anchors: Vec<String>,
    slugs: HashMap<String, usize>,
    /// The code block being read, and its language.
    code: Option<(String, String)>,
    /// The code block is an HTML `<pre>`.
    pre: bool,
    /// Address and alt text.
    image: Option<(String, String)>,
    table: Option<Table>,
    /// In a table cell: is it a heading, and its own alignment.
    cell: Option<(bool, f32)>,
    html: String,
    toggled: &'a [usize],
    details: usize,
    /// Number, open, and where the hidden part starts.
    folds: Vec<(usize, bool, Option<usize>)>,
    /// What a footnote interrupts: its label, the blocks, the indent, the gap.
    note: Option<(String, Vec<Leaf>, f32, f32)>,
    notes: Vec<Note>,
    note_refs: Vec<String>,
}

impl Writer<'_> {
    fn emit(&mut self, body: Body, top: f32) {
        // The marker's own space: "li + li" is 4 px apart.
        let leaf = Leaf {
            gap: self.gap.max(top),
            left: self.left,
            bars: self.bars.clone(),
            joined: self.joined.min(self.bars.len()),
            ink: self.ink.unwrap_or(Ink::Text),
            marker: self.marker.take(),
            anchors: std::mem::take(&mut self.anchors),
            body,
        };
        self.joined = self.bars.len();
        self.gap = 0.0;
        self.out.push(leaf);
    }

    /// Ends the open paragraph, if there is one.
    fn flush(&mut self) {
        if self.cell.is_some() {
            return;
        }
        let mut runs = std::mem::take(&mut self.runs);
        trim(&mut runs);
        if runs.is_empty() && self.marker.is_none() {
            return;
        }
        let align = self.align.last().copied().unwrap_or(0.0);
        let size = match self.head {
            1 => 32.0,
            2 => 24.0,
            3 => 20.0,
            5 => 14.0,
            6 => 13.5,
            _ if self.note.is_some() => 12.0,
            _ => SIZE,
        };
        let head = self.head;
        if head > 0 {
            let name = self.slug(&runs);
            self.anchors.push(name);
        }
        let ink = self.ink;
        if head == 6 {
            self.ink = self.ink.or(Some(Ink::Muted));
        }
        self.emit(Body::Text { runs, size, head, align }, if head > 0 { 24.0 } else { 0.0 });
        self.ink = ink;
    }

    /// Ends the paragraph and every inline style that it left open.
    fn end(&mut self) {
        self.flush();
        if self.cell.is_none() {
            self.stack.clear();
            self.fmt = Fmt::default();
        }
    }

    /// GitHub's name for a heading: lower case, spaces as "-", other signs left out.
    fn slug(&mut self, runs: &[Run]) -> String {
        let all: String = runs.iter().map(|r| r.text.as_str()).collect();
        let s: String = all.trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).map(|c| if c == ' ' { '-' } else { c }).collect();
        let n = self.slugs.entry(s.clone()).or_default();
        *n += 1;
        if *n > 1 { format!("{s}-{}", *n - 1) } else { s }
    }

    // ------------------------------------------------------------ inline

    fn push(&mut self, t: &str) {
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(t);
            return;
        }
        match self.runs.last_mut() {
            Some(r) if r.fmt == self.fmt => r.text.push_str(t),
            _ => self.runs.push(Run { text: t.into(), fmt: self.fmt.clone() }),
        }
    }

    fn text(&mut self, t: &str) {
        if let Some((code, _)) = &mut self.code {
            code.push_str(t);
            return;
        }
        if self.fmt.link.is_some() || self.image.is_some() {
            return self.push(&emoji(t));
        }
        for s in autolinks(t) {
            match s {
                Seg::Text(s) => self.push(&emoji(s)),
                Seg::Link(url, shown) => self.styled(|f| f.link = Some(url.as_str().into()), |w| w.push(shown)),
            }
        }
    }

    fn styled(&mut self, f: impl FnOnce(&mut Fmt), body: impl FnOnce(&mut Self)) {
        let old = self.fmt.clone();
        f(&mut self.fmt);
        body(self);
        self.fmt = old;
    }

    fn tag(&mut self, name: &str, f: impl FnOnce(&mut Fmt)) {
        self.stack.push((name.into(), self.fmt.clone()));
        f(&mut self.fmt);
    }

    fn untag(&mut self, name: &str) {
        if let Some(i) = self.stack.iter().rposition(|s| s.0 == name) {
            self.fmt = self.stack.swap_remove(i).1;
            self.stack.truncate(i);
        }
    }

    fn picture(&mut self, url: &str, alt: &str, w: Option<f32>, h: Option<f32>) {
        // Beside text only its name shows; a picture is a block here.
        if self.cell.is_some() || local(url, Some("".as_ref())).is_none() {
            let shown = format!("\u{1F5BC}\u{FE0E} {}", if alt.is_empty() { "image" } else { alt });
            return self.styled(|f| f.ink = Some(Ink::Muted), |w| w.push(&shown));
        }
        if self.runs.iter().any(|r| !r.text.trim().is_empty()) {
            self.flush();
        }
        self.runs.clear();
        let link = self.fmt.link.clone();
        self.emit(Body::Image { url: url.into(), alt: alt.into(), w, h, link }, 0.0);
        self.gap = 8.0;
    }

    fn note_ref(&mut self, label: &str) {
        let n = self.note_refs.iter().position(|l| l == label).unwrap_or_else(|| {
            self.note_refs.push(label.into());
            self.note_refs.len() - 1
        }) + 1;
        self.anchors.push(format!("fnref-{n}"));
        let url = format!("#fn-{n}");
        self.styled(
            |f| {
                f.link = Some(url.into());
                f.small = true;
            },
            |w| w.push(&format!("[{n}]")),
        );
    }

    // ------------------------------------------------------------ blocks

    fn open(&mut self, list: bool, add: f32) {
        self.open.push(Open { list, left: self.left, lists: self.lists.len(), bars: self.bars.len(), ink: self.ink });
        self.left += add;
    }

    /// Closes the innermost open quote or list, and what is still open in it.
    fn shut(&mut self, list: bool) {
        self.end();
        let Some(i) = self.open.iter().rposition(|o| o.list == list) else { return };
        let o = self.open.swap_remove(i);
        self.open.truncate(i);
        self.left = o.left;
        self.lists.truncate(o.lists);
        self.bars.truncate(o.bars);
        self.joined = self.joined.min(o.bars);
        self.ink = o.ink;
        if !list || self.lists.is_empty() {
            self.gap = GAP;
        }
    }

    fn quote(&mut self, kind: Option<BlockQuoteKind>) {
        self.end();
        let x = self.left;
        self.open(false, QUOTE);
        let Some(k) = kind else {
            self.ink = Some(Ink::Muted);
            return self.bars.push((x, Ink::Border));
        };
        let i = match k {
            BlockQuoteKind::Note => 0,
            BlockQuoteKind::Tip => 1,
            BlockQuoteKind::Important => 2,
            BlockQuoteKind::Warning => 3,
            BlockQuoteKind::Caution => 4,
        };
        self.bars.push((x, Ink::Alert(i)));
        let fmt = Fmt { bold: true, ink: Some(Ink::Alert(i)), ..Fmt::default() };
        self.runs = vec![Run { text: ALERTS[i as usize].into(), fmt }];
        self.end();
        self.gap = 8.0;
    }

    fn list(&mut self, first: Option<u64>) {
        self.end();
        self.open(true, LIST);
        self.lists.push(first);
    }

    fn item(&mut self) {
        self.end();
        let depth = self.lists.len().max(1);
        self.gap = self.gap.max(4.0);
        self.marker = Some(match self.lists.last_mut() {
            Some(Some(n)) => {
                let v = *n;
                *n = n.saturating_add(1);
                Marker::Text(match depth {
                    1 => format!("{v}."),
                    2 => format!("{}.", roman(v)),
                    _ => format!("{}.", alpha(v)),
                })
            }
            _ => Marker::Bullet(depth.min(3) - 1),
        });
    }

    fn rule(&mut self) {
        self.end();
        self.emit(Body::Rule, 24.0);
        self.gap = 24.0;
    }

    fn code_block(&mut self, code: &str, lang: &str) {
        self.end();
        let code = code.replace("\r\n", "\n").replace('\t', "    ");
        let code = code.strip_suffix('\n').unwrap_or(&code);
        let mut parts: Vec<Vec<Run>> = vec![Vec::new()];
        let mut lines = 0;
        for (role, piece) in highlight::spans(lang, code) {
            let fmt = Fmt { code: true, ink: role.map(Ink::Syntax), ..Fmt::default() };
            for t in piece.split_inclusive('\n') {
                if lines == CODE_LINES {
                    lines = 0;
                    parts.push(Vec::new());
                }
                lines += t.ends_with('\n') as usize;
                let at_cut = lines == CODE_LINES;
                // The break itself is the end of the leaf.
                let t = if at_cut { t.trim_end_matches('\n') } else { t };
                let part = parts.last_mut().expect("a part");
                match part.last_mut() {
                    Some(r) if r.fmt == fmt => r.text.push_str(t),
                    _ => part.push(Run { text: t.into(), fmt: fmt.clone() }),
                }
            }
        }
        let n = parts.len();
        for (i, runs) in parts.into_iter().enumerate() {
            self.emit(Body::Code { runs, first: i == 0, last: i + 1 == n }, 0.0);
        }
        self.gap = GAP;
    }

    fn cell_end(&mut self) {
        let Some((head, align)) = self.cell.take() else { return };
        let mut runs = std::mem::take(&mut self.runs);
        trim(&mut runs);
        self.stack.clear();
        self.fmt = Fmt::default();
        if let Some(t) = &mut self.table {
            if t.rows.is_empty() {
                t.rows.push(Vec::new());
            }
            let row = t.rows.last_mut().expect("a row");
            let align = if align > 0.0 { align } else { t.align.get(row.len()).copied().unwrap_or(0.0) };
            row.push(Cell { runs, head: head || t.head, align });
        }
    }

    fn table_end(&mut self) {
        self.cell_end();
        if let Some(t) = self.table.take() {
            self.rows(t.rows);
        }
    }

    fn rows(&mut self, rows: Vec<Vec<Cell>>) {
        for (i, (cells, widths)) in with_widths(rows).into_iter().enumerate() {
            self.emit(Body::Row { cells, widths, first: i == 0 }, 0.0);
        }
        self.gap = GAP;
    }

    /// Front matter: a table of names and values.
    /// Ceiling: a value inside a value shows as text, not as a table in a table.
    fn meta(&mut self, v: &Value) {
        fn say(v: &Value) -> String {
            match v {
                Value::Str(s) => s.clone(),
                Value::Seq(l) => l.iter().map(say).collect::<Vec<_>>().join(", "),
                Value::Map(m) => m.iter().map(|(k, v)| format!("{k}: {}", say(v))).collect::<Vec<_>>().join("\n"),
            }
        }
        let cell = |t: &str, head| Cell { runs: vec![Run { text: t.into(), fmt: Fmt::default() }], head, align: 0.0 };
        self.rows(match v {
            Value::Map(m) => m.iter().map(|(k, v)| vec![cell(k, true), cell(&say(v), false)]).collect(),
            Value::Seq(l) => vec![l.iter().map(|v| cell(&say(v), false)).collect()],
            Value::Str(s) => vec![vec![cell(s, false)]],
        });
    }

    // ------------------------------------------------------------ HTML

    fn html(&mut self, s: &str) {
        self.html.push_str(s);
        let buf = std::mem::take(&mut self.html);
        let (tokens, used) = mdhtml::tokens(&buf);
        self.html = buf[used..].into();
        for t in tokens {
            match &t {
                Token::Text(s) => self.html_text(s),
                Token::Open { name, raw, .. } | Token::Close { name, raw } if FILTERED.contains(&name.as_str()) => self.push(raw),
                Token::Open { name, .. } if !self.pre => self.html_open(name, &t),
                Token::Close { name, .. } if !self.pre || name == "pre" => self.html_close(name),
                _ => {}
            }
        }
    }

    fn html_text(&mut self, s: &str) {
        if let Some((code, _)) = &mut self.code {
            code.push_str(s);
            return;
        }
        let mut t = String::new();
        for c in s.chars() {
            if !c.is_whitespace() || c == '\u{A0}' {
                t.push(c);
            } else if !t.ends_with(' ') {
                t.push(' ');
            }
        }
        if t != " " || !self.runs.is_empty() {
            self.text(&t);
        }
    }

    fn html_open(&mut self, name: &str, t: &Token) {
        let block = self.cell.is_none();
        let align = match t.attr("align").map(str::to_ascii_lowercase).as_deref() {
            Some("center") => 0.5,
            Some("right") => 1.0,
            _ => 0.0,
        };
        let px = |k: &str| t.attr(k).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok()).filter(|v| (1.0..1e5).contains(v));
        if let Some(id) = t.attr("id").or(t.attr("name").filter(|_| name == "a")) {
            self.anchors.push(id.into());
        }
        match name {
            "p" | "div" if block => {
                self.end();
                self.align.push(align);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if block => {
                self.end();
                self.align.push(align);
                self.head = name.as_bytes()[1] - b'0';
            }
            "br" => self.push("\n"),
            "hr" if block => self.rule(),
            "img" => self.picture(t.attr("src").unwrap_or(""), t.attr("alt").unwrap_or(""), px("width"), px("height")),
            "a" => {
                let href: Option<Rc<str>> = t.attr("href").filter(|h| !h.is_empty()).map(Into::into);
                self.tag("a", |f| f.link = href);
            }
            "b" | "strong" => self.tag(name, |f| f.bold = true),
            "i" | "em" | "cite" | "dfn" | "var" => self.tag(name, |f| f.italic = true),
            "s" | "strike" | "del" => self.tag(name, |f| f.strike = true),
            "ins" => self.tag(name, |f| f.under = true),
            "sub" | "sup" | "small" => self.tag(name, |f| f.small = true),
            "code" | "tt" | "samp" | "kbd" => self.tag(name, |f| f.code = true),
            "mark" => self.tag(name, |f| f.mark = true),
            "q" => self.push("\u{201C}"),
            "ul" if block => self.list(None),
            "ol" if block => self.list(Some(t.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1))),
            "li" if block => self.item(),
            "blockquote" if block => self.quote(None),
            "pre" if block => {
                self.end();
                self.code = Some(Default::default());
                self.pre = true;
            }
            "table" if block && self.table.is_none() => {
                self.end();
                self.table = Some(Table { align: Vec::new(), rows: Vec::new(), head: false });
            }
            "tr" | "thead" | "tbody" | "tfoot" | "td" | "th" if self.table.is_some() => {
                self.cell_end();
                let t = self.table.as_mut().expect("a table");
                match name {
                    "tr" => t.rows.push(Vec::new()),
                    "td" | "th" => {
                        self.runs.clear();
                        self.cell = Some((name == "th", align));
                    }
                    _ => t.head = name == "thead",
                }
            }
            "details" if block => {
                self.end();
                let n = self.details;
                self.details += 1;
                self.folds.push((n, t.attr("open").is_some() != self.toggled.contains(&n), None));
            }
            "summary" if block => {
                self.end();
                if let Some((n, open, _)) = self.folds.last() {
                    let url = format!("{DETAILS}{n}");
                    self.marker = Some(Marker::Fold(*open));
                    self.open(true, LIST);
                    self.tag("summary", |f| {
                        f.link = Some(url.into());
                        f.ink = Some(Ink::Text);
                    });
                }
            }
            "dt" if block => {
                self.end();
                self.tag("dt", |f| f.bold = true);
            }
            "dd" if block => {
                self.end();
                self.open(true, QUOTE);
            }
            // Other tags are left out and their content kept, as GitHub does.
            _ => {}
        }
    }

    fn html_close(&mut self, name: &str) {
        let block = self.cell.is_none();
        match name {
            "p" | "div" if block => {
                self.end();
                self.align.pop();
                if name == "p" {
                    self.gap = GAP;
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if block => {
                self.end();
                self.head = 0;
                self.align.pop();
                self.gap = GAP;
            }
            "ul" | "ol" if block => self.shut(true),
            "li" if block => self.end(),
            "blockquote" if block => self.shut(false),
            "pre" => {
                if let Some((code, _)) = self.code.take() {
                    self.pre = false;
                    self.code_block(code.strip_prefix('\n').unwrap_or(&code), "");
                }
            }
            "table" => self.table_end(),
            "td" | "th" => self.cell_end(),
            "summary" if block && !self.folds.is_empty() => {
                self.shut(true);
                self.gap = 8.0;
                let at = self.out.len();
                let f = self.folds.last_mut().expect("a block");
                if !f.1 && f.2.is_none() {
                    f.2 = Some(at);
                }
            }
            "details" if block => self.fold_end(),
            "q" => self.push("\u{201D}"),
            "dt" => self.end(),
            "dd" if block => self.shut(true),
            _ => self.untag(name),
        }
    }

    fn fold_end(&mut self) {
        self.end();
        if let Some((_, _, Some(at))) = self.folds.pop() {
            self.out.truncate(at);
        }
        self.gap = GAP;
    }

    // ------------------------------------------------------------ the parser's events

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph if self.cell.is_none() && self.marker.is_none() => self.end(),
            Tag::Heading { level, .. } => {
                self.end();
                self.head = level as u8;
            }
            Tag::BlockQuote(kind) => self.quote(kind),
            Tag::CodeBlock(kind) => {
                self.end();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split([' ', ',', '{']).next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((String::new(), lang));
            }
            Tag::HtmlBlock if self.marker.is_none() => self.end(),
            Tag::List(first) => self.list(first),
            Tag::Item => self.item(),
            Tag::FootnoteDefinition(label) => {
                self.end();
                self.note = Some((label.to_string(), std::mem::take(&mut self.out), self.left, self.gap));
                (self.left, self.gap) = (LIST, 4.0);
            }
            Tag::Table(align) => {
                self.end();
                let align = align
                    .iter()
                    .map(|a| match a {
                        Alignment::Center => 0.5,
                        Alignment::Right => 1.0,
                        _ => 0.0,
                    })
                    .collect();
                self.table = Some(Table { align, rows: Vec::new(), head: false });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = &mut self.table {
                    t.head = matches!(tag, Tag::TableHead);
                    t.rows.push(Vec::new());
                }
            }
            Tag::TableCell => self.cell = Some((false, 0.0)),
            Tag::Emphasis => self.tag("*", |f| f.italic = true),
            Tag::Strong => self.tag("**", |f| f.bold = true),
            Tag::Strikethrough => self.tag("~~", |f| f.strike = true),
            Tag::Link { dest_url, .. } => self.tag("[]", |f| f.link = Some(dest_url.as_ref().into())),
            Tag::Image { dest_url, .. } if self.image.is_none() => self.image = Some((dest_url.to_string(), String::new())),
            _ => {}
        }
    }

    fn finish(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph if self.cell.is_none() => {
                self.end();
                self.gap = GAP;
            }
            TagEnd::Heading(_) => {
                self.end();
                self.head = 0;
                self.gap = GAP;
            }
            TagEnd::BlockQuote(_) => self.shut(false),
            TagEnd::CodeBlock => {
                if let Some((code, lang)) = self.code.take() {
                    self.code_block(&code, &lang);
                }
            }
            // A tag that never closed is text.
            TagEnd::HtmlBlock => {
                let rest = std::mem::take(&mut self.html);
                self.html_text(&rest);
            }
            TagEnd::List(_) => self.shut(true),
            TagEnd::Item => self.end(),
            TagEnd::FootnoteDefinition => {
                self.end();
                if let Some((label, out, left, gap)) = self.note.take() {
                    self.notes.push(Note { label, leaves: std::mem::replace(&mut self.out, out) });
                    (self.left, self.gap) = (left, gap);
                }
            }
            TagEnd::Table => self.table_end(),
            TagEnd::TableCell => self.cell_end(),
            TagEnd::Emphasis => self.untag("*"),
            TagEnd::Strong => self.untag("**"),
            TagEnd::Strikethrough => self.untag("~~"),
            TagEnd::Link => self.untag("[]"),
            TagEnd::Image => {
                if let Some((url, alt)) = self.image.take() {
                    self.picture(&url, &alt, None, None);
                }
            }
            _ => {}
        }
    }

    /// Closes what the text left open, and adds the footnotes in the order of their numbers.
    fn close(mut self) -> Vec<Leaf> {
        if self.pre {
            self.html_close("pre");
        }
        self.table_end();
        self.end();
        while !self.folds.is_empty() {
            self.fold_end();
        }
        let refs = std::mem::take(&mut self.note_refs);
        let mut first = true;
        for (i, label) in refs.iter().enumerate() {
            let Some(at) = self.notes.iter().position(|n| n.label == *label) else { continue };
            let mut leaves = self.notes.swap_remove(at).leaves;
            if first {
                self.out.push(Leaf::new(Body::Rule, 24.0));
                first = false;
            }
            for l in &mut leaves {
                l.ink = Ink::Muted;
            }
            if let Some(l) = leaves.first_mut() {
                l.marker = Some(Marker::Text(format!("{}.", i + 1)));
                l.anchors.push(format!("fn-{}", i + 1));
            }
            if let Some(Body::Text { runs, .. }) = leaves.last_mut().map(|l| &mut l.body) {
                let fmt = Fmt { link: Some(format!("#fnref-{}", i + 1).into()), ..Fmt::default() };
                runs.push(Run { text: " \u{21A9}".into(), fmt });
            }
            self.out.append(&mut leaves);
        }
        if let Some(l) = self.out.first_mut() {
            l.gap = 24.0;
        }
        self.out
    }
}

/// No spaces at the two ends.
fn trim(runs: &mut Vec<Run>) {
    while let Some(r) = runs.first_mut() {
        let t = r.text.trim_start_matches([' ', '\n']);
        if !t.is_empty() {
            r.text = t.into();
            break;
        }
        runs.remove(0);
    }
    while let Some(r) = runs.last_mut() {
        r.text.truncate(r.text.trim_end_matches([' ', '\n']).len());
        if !r.text.is_empty() {
            break;
        }
        runs.pop();
    }
}

/// Rows with the widths that the whole table's columns would like to have.
pub fn with_widths(rows: Vec<Vec<Cell>>) -> Vec<(Vec<Cell>, Rc<Vec<f32>>)> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![cell_width(1, false); cols];
    for (w, c) in rows.iter().flat_map(|r| r.iter().enumerate()) {
        let all: String = c.runs.iter().map(|r| r.text.as_str()).collect();
        let n = all.split('\n').map(|l| l.chars().count()).max().unwrap_or(0);
        widths[w] = widths[w].max(cell_width(n, c.head));
    }
    let widths = Rc::new(widths);
    rows.into_iter()
        .map(|mut r| {
            r.resize(cols, Cell::default());
            (r, widths.clone())
        })
        .collect()
}
