use crate::table::parse_text;
use crate::*;
use suite_theme::{App, Mode, Theme};
use suite_ui::accesskit::Role;
use suite_ui::{Fonts, Harness, Key, Mods};

static SANS: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/Geist.ttf");
static MONO: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");

struct Shell<V: View + ?Sized> {
    event: Option<Event>,
    view: Box<V>,
}

fn show<V: View + ?Sized>(view: Box<V>) -> Harness<Shell<V>> {
    let run = |a: &mut Shell<V>, ui: &mut Ui| {
        let r = Rect::new(0.0, 0.0, ui.size.0, ui.size.1);
        if let Some(e) = a.view.frame(ui, r) {
            a.event = Some(e);
        }
    };
    let fonts = Fonts::new(&[SANS, MONO], "Geist", "Geist Mono");
    Harness::new(Shell { event: None, view }, fonts, Theme::builtin(App::Notepad, Mode::Dark), (800, 600), run)
}

/// A folder that goes away with the test.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("np-viewers-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A 24-bit BMP: every system can read it.
fn bmp(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let mut b = b"BM".to_vec();
    for v in [54 + row * h, 0, 54, 40, w, h, 1 | 24 << 16, 0, row * h, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    for _ in 0..h {
        let mut line: Vec<u8> = (0..w).flat_map(|_| [rgb[2], rgb[1], rgb[0]]).collect();
        line.resize(row as usize, 0);
        b.extend(line);
    }
    b
}

#[test]
fn markdown_becomes_blocks() {
    let md = "---\ntitle: Notes\ntags: [a, b]\n---\n# One **two**\n\nText with `code`, *it* and www.example.com :rocket:\n\n- [x] done\n- [ ] open\n  1. inner\n\n> quote\n\n> [!TIP]\n> tip\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n<details><summary>More</summary>\n\nhidden\n\n</details>\n\nNote[^1]\n\n[^1]: The note\n\n![pic](https://x.y/z.png)\n";
    let say = |toggled: &[usize]| crate::markdown::blocks(md, toggled).iter().map(|l| l.all_text()).filter(|t| !t.is_empty()).collect::<Vec<_>>();
    let closed = say(&[]);
    assert_eq!(
        closed,
        [
            "title\tNotes", "tags\ta, b", "One two", "Text with code, it and www.example.com \u{1F680}", "done", "open", "inner", "quote", "Tip", "tip", "A\tB", "1\t2", "fn main() {}",
            "More", "Note[1]", "\u{1F5BC}\u{FE0E} pic", "The note \u{21A9}",
        ]
    );
    assert!(say(&[0]).contains(&"hidden".to_string()));
    // Broken HTML must not hang or panic.
    crate::markdown::blocks("</ul></blockquote><table><tr><td>x<table><li></details><summary><pre>a", &[]);
}

#[test]
fn markdown_links_and_scrolling() {
    let d = Dir::new("md");
    d.file("other.md", b"x");
    d.file("p.bmp", &bmp(40, 20, [200, 10, 10]));
    let long: String = (0..400).map(|i| format!("Paragraph {i}\n\n")).collect();
    let text = format!("[web](https://a.b/) [file](other.md) [down](#the-end) ![red](p.bmp)\n\n{long}## The end\n\nlast line\n");
    let mut h = show(Box::new(Markdown::new(&units(&text), d.0.clone())));
    h.click("web");
    assert_eq!(h.app.event.take(), Some(Event::Link("https://a.b/".into())));
    h.click("file");
    assert_eq!(h.app.event.take(), Some(Event::Open(d.0.join("other.md"))));
    let p = h.place("red");
    assert_eq!(h.px[p.1 as usize * 800 + p.0 as usize], 0xC80A0A);
    h.click("down");
    assert!(h.has("last line") && !h.has("Paragraph 0"));
    assert!(h.app.view.scroll_fraction() > 0.99);

    // Typing above does not move the view.
    let at = |h: &Harness<Shell<Markdown>>| h.place("last line").1;
    let y = at(&h);
    h.app.view.set_text(&units(&format!("new\n\n{text}")));
    h.idle();
    assert!((at(&h) - y).abs() < 1.0);

    h.app.view.set_scroll_fraction(0.5);
    h.idle();
    assert!((h.app.view.scroll_fraction() - 0.5).abs() < 0.02);
    // Select all and copy takes what is not on screen too.
    h.click_at((400.0, 300.0));
    h.main_key('a');
    h.main_key('c');
    let copy = h.clip.0.clone().unwrap();
    assert!(copy.contains("Paragraph 0\n\nParagraph 1\n") && copy.ends_with("last line"));
}

#[test]
fn a_part_of_a_line_can_be_copied() {
    let mut h = show(Box::new(Markdown::new(&units("abc def ghi"), PathBuf::new())));
    let y = h.place("abc def ghi").1 + 5.0;
    h.mouse_down((0.0, y), 1);
    h.mouse_move((700.0, y), true);
    h.mouse_up((700.0, y));
    h.main_key('c');
    assert_eq!(h.clip.0.as_deref(), Some("abc def ghi"));
}

#[test]
fn csv_parses_sorts_and_copies() {
    let (kind, s) = parse_text("name;n\n\"a;\"\"x\"\"\ny\";10\nb;9\nc;\n", false);
    assert_eq!((kind.as_str(), &s.rows[0][0], s.rows.len()), ("CSV (;)", &"a;\"x\"\ny".to_string(), 3));
    let mut h = show(Box::new(Table::new(kind, vec![s])));
    assert_eq!(h.labels(Role::Cell), ["a;\"x\" y", "10", "b", "9", "c"]);
    h.click("n");
    // By value, and the empty cell last.
    assert_eq!(h.labels(Role::Cell), ["b", "9", "a;\"x\" y", "10", "c"]);
    h.click("n");
    assert_eq!(h.labels(Role::Cell), ["a;\"x\" y", "10", "b", "9", "c"]);
    h.click("b");
    h.key(Key::Right, Mods { shift: true, ..Mods::default() });
    h.main_key('c');
    assert_eq!(h.clip.0.as_deref(), Some("b\t9"));
    assert_eq!(h.app.view.status()[1].1, "3 rows");
}

#[test]
fn files_open_by_name_and_first_bytes() {
    let d = Dir::new("open");
    let csv = d.file("a.csv", b"a,b\r\n1,2\r\n");
    let h = show(open(&csv).unwrap().unwrap());
    assert_eq!(h.labels(Role::ColumnHeader), ["a", "b"]);
    assert!(open(&d.file("a.md", b"# x")).is_none());
    assert!(open(&d.file("plain", b"text")).is_none());
    assert!(open(&d.file("bad.xlsx", b"no")).unwrap().is_err());
    assert!(open(&d.file("bad.png", b"no")).unwrap().is_err());

    let rtf = d.file("a.rtf", br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\b Bold\b0  caf\'e9 \u8364?5\par next\~one}");
    let h = show(open(&rtf).unwrap().unwrap());
    assert!(h.has("Bold caf\u{e9} \u{20AC}5") && h.has("next one"), "{:?}", h.labels(Role::Paragraph));
}

#[test]
fn a_picture_is_decoded_zoomed_and_turned() {
    let d = Dir::new("image");
    let mut h = show(open(&d.file("a.bmp", &bmp(64, 32, [10, 200, 30]))).unwrap().unwrap());
    let status = |h: &Harness<Shell<dyn View>>| h.app.view.status().into_iter().map(|s| s.1).collect::<Vec<_>>();
    assert_eq!(status(&h)[0], "64 x 32");
    assert_eq!(h.px[300 * 800 + 400], 0x0AC81E);
    h.click("Zoom in");
    assert_eq!(status(&h)[3], "125%");
    h.click("Rotate");
    assert_eq!(status(&h)[0], "32 x 64");
    h.click("Fit to window");
    assert_eq!(status(&h)[3], "100%");
}

#[test]
fn a_zip_lists_and_opens_a_file() {
    use std::io::Write;
    let d = Dir::new("zip");
    let p = d.0.join("a.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    w.start_file("docs/readme.md", zip::write::SimpleFileOptions::default()).unwrap();
    w.write_all(b"# hi").unwrap();
    w.finish().unwrap();
    let mut h = show(open(&p).unwrap().unwrap());
    let at = h.place("docs/readme.md");
    h.mouse_down(at, 2);
    h.mouse_up(at);
    let Some(Event::Open(to)) = h.app.event.take() else { panic!("{:?}", h.app.event) };
    assert!(to.ends_with("readme.md"));
    assert_eq!(std::fs::read(&to).unwrap(), b"# hi");
    std::fs::remove_dir_all(to.parent().unwrap().parent().unwrap()).unwrap();
}

#[test]
fn a_word_document_shows() {
    use docx_lite::{Document, Paragraph, Run};
    let p = |t: &str, style: Option<&str>| Paragraph { runs: vec![Run { text: t.into(), ..Run::default() }], style: style.map(Into::into), ..Paragraph::default() };
    let doc = Document { paragraphs: vec![p("Title", Some("Heading1")), p("Body", None)], ..Document::default() };
    let h = show(Box::new(Docx::new(&doc)));
    assert_eq!((h.labels(Role::Heading), h.labels(Role::Paragraph)), (vec!["Title".into()], vec!["Body".into()]));
}

#[cfg(windows)]
#[test]
fn a_pdf_draws_its_pages() {
    // Two pages; the first has a red box over all of it.
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 5 0 R>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]>>".into(),
        "<</Length 28>>stream\n1 0 0 rg 0 0 300 400 re f   \nendstream".into(),
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut at = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        at.push(pdf.len());
        pdf += &format!("{} 0 obj\n{p}\nendobj\n", i + 1);
    }
    let table = pdf.len();
    pdf += "xref\n0 6\n0000000000 65535 f \n";
    for a in at {
        pdf += &format!("{a:010} 00000 n \n");
    }
    pdf += &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{table}\n%%EOF");
    let d = Dir::new("pdf");
    let mut h = show(open(&d.file("a.pdf", pdf.as_bytes())).unwrap().unwrap());
    let mut n = 0;
    while h.out.wake.is_some() && n < 500 {
        std::thread::sleep(Duration::from_millis(20));
        h.idle();
        n += 1;
    }
    assert!(h.out.wake.is_none(), "still waiting");
    assert_eq!(h.app.view.status()[1].1, "1 of 2");
    assert_eq!(h.px[300 * 800 + 400], 0xFF0000);
    h.click("Fit page");
    assert!(h.app.view.status()[2].1.contains("fit page"));
    h.key(Key::End, Mods::default());
    assert!(h.has("Page 2"));
}
