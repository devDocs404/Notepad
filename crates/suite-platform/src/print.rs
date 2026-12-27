//! Prints plain text: the title on top of each page, the page number at the bottom.
//!
//! Windows shows its print dialog and gets the pages through GDI. On macOS and Linux the pages become a
//! PDF that opens in the system's viewer; the user prints with that viewer's own Print command.

use std::ops::Range;

pub struct Print<'a> {
    pub title: &'a str,
    pub text: &'a str,
    /// The font by name. Only Windows looks it up; it may be the one in `font_data` or an installed one.
    pub font: &'a str,
    /// A TrueType font file, used by the PDF; characters that it lacks show as boxes there.
    /// Windows takes missing characters from its other fonts.
    pub font_data: &'static [u8],
    pub points: f32,
    /// Left, top, right, bottom.
    pub margins_mm: [f32; 4],
    /// True breaks long lines between words, false right at the margin. Nothing is ever cut off.
    pub wrap: bool,
}

/// Ok(false): the user cancelled. Blocks while the system's dialog is open.
pub fn print(parent: Option<&dyn crate::Parent>, p: &Print) -> Result<bool, String> {
    crate::sys::print(parent, p)
}

pub(crate) const NO_ROOM: &str = "The page margins leave no room for text.";

/// A row on paper: pieces of the text with their distance from the left margin. A tab starts a new piece.
pub(crate) type Row = Vec<(f32, Range<usize>)>;

/// Breaks `text` into rows. `advances` gives the width of each character of a piece of text.
pub(crate) fn rows(text: &str, width: f32, tab: f32, words: bool, mut advances: impl FnMut(&str) -> Vec<f32>) -> Vec<Row> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let end = text[at..].find(['\r', '\n']).map_or(text.len(), |i| at + i);
        // (position, character, width); a tab's width depends on where it lands.
        let mut chars: Vec<(usize, char, f32)> = Vec::new();
        let mut from = at;
        for piece in text[at..end].split('\t') {
            if from > at {
                chars.push((from - 1, '\t', 0.0));
            }
            chars.extend(piece.char_indices().zip(advances(piece)).map(|((i, c), a)| (from + i, c, a)));
            from += piece.len() + 1;
        }
        break_line(&chars, end, width, tab, words, &mut out);
        at = end + if text[end..].starts_with("\r\n") { 2 } else { 1 };
    }
    out
}

fn break_line(chars: &[(usize, char, f32)], end: usize, width: f32, tab: f32, words: bool, out: &mut Vec<Row>) {
    // Chinese, Japanese and Korean text breaks at any character.
    let ideograph = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' | '\u{20000}'..='\u{3ffff}');
    let step = |c, a, x: f32| if c == '\t' { tab - x % tab } else { a };
    let mut start = 0;
    loop {
        let (mut x, mut i, mut cut) = (0.0, start, start);
        while let Some(&(_, c, a)) = chars.get(i) {
            let a = step(c, a, x);
            let space = matches!(c, ' ' | '\t');
            if ideograph(c) {
                cut = i;
            }
            // Spaces may hang over the edge, and an accent (no width) stays with its letter.
            if i > start && a > 0.0 && x + a > width + 0.01 && !(words && space) {
                break;
            }
            x += a;
            i += 1;
            if space || ideograph(c) {
                cut = i;
            }
        }
        let next = if i < chars.len() && words && cut > start { cut } else { i };

        let mut row = Row::new();
        let mut x = 0.0;
        let mut piece = None;
        for (i, &(at, c, a)) in chars[start..next].iter().enumerate() {
            let after = chars.get(start + i + 1).map_or(end, |n| n.0);
            if c == '\t' {
                piece = None;
            } else if let Some(p) = piece {
                let p: &mut (f32, Range<usize>) = &mut row[p];
                p.1.end = after;
            } else {
                piece = Some(row.len());
                row.push((x, at..after));
            }
            x += step(c, a, x);
        }
        out.push(row);
        if next >= chars.len() {
            return;
        }
        start = next;
    }
}

/// The PDF file. Its text can be selected and searched.
#[cfg(any(not(windows), test))]
pub(crate) fn pdf(p: &Print, paper: [f32; 2]) -> Result<Vec<u8>, String> {
    use std::collections::BTreeMap;
    use std::fmt::Write;

    let face = ttf_parser::Face::parse(p.font_data, 0).ok().filter(|f| f.tables().glyf.is_some()).ok_or("The font can't be used for printing.")?;
    let em = face.units_per_em() as f32;
    let size = p.points;
    // None: a character without a picture, such as a byte order mark.
    let glyph = |c: char| match face.glyph_index(c) {
        Some(g) => Some(g.0),
        None if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}') => None,
        None => Some(0),
    };
    let advance = |g: u16| face.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0) as f32;
    let width_of = |c: char| glyph(c).map_or(0.0, |g| advance(g) * size / em);

    let [left, top, right, bottom] = p.margins_mm.map(|mm| mm * 72.0 / 25.4);
    let width = paper[0] - left - right;
    let ascent = face.ascender() as f32 * size / em;
    let line = (face.height() + face.line_gap()) as f32 * size / em;
    // Two lines each for the title and the page number.
    let per_page = ((paper[1] - top - bottom) / line).floor() - 4.0;
    if width < size || per_page < 1.0 {
        return Err(NO_ROOM.into());
    }

    let mut used: BTreeMap<u16, char> = BTreeMap::new();
    let mut show = |out: &mut String, x: f32, y: f32, text: &str| {
        let _ = write!(out, "1 0 0 1 {x:.2} {y:.2} Tm <");
        for (g, c) in text.chars().filter_map(|c| Some((glyph(c)?, c))) {
            used.entry(g).or_insert(if g == 0 { '\u{fffd}' } else { c });
            let _ = write!(out, "{g:04X}");
        }
        out.push_str("> Tj\n");
    };

    let mut title = p.title.to_string();
    let text_width = |s: &str| s.chars().map(width_of).sum::<f32>();
    if text_width(&title) > width {
        while !title.is_empty() && text_width(&title) + width_of('…') > width {
            title.pop();
        }
        title.push('…');
    }

    let rows = rows(p.text, width, 8.0 * width_of(' '), p.wrap, |s| s.chars().map(width_of).collect());
    let mut pages: Vec<&[Row]> = rows.chunks(per_page as usize).collect();
    if pages.is_empty() {
        pages.push(&[]);
    }
    let contents: Vec<String> = pages
        .iter()
        .enumerate()
        .map(|(n, rows)| {
            let mut s = format!("BT /F {size} Tf\n");
            let first = paper[1] - top - ascent;
            show(&mut s, left + (width - text_width(&title)) / 2.0, first, &title);
            for (i, row) in rows.iter().enumerate() {
                for (x, piece) in row {
                    show(&mut s, left + x, first - line * (i + 2) as f32, &p.text[piece.clone()]);
                }
            }
            let foot = format!("Page {}", n + 1);
            show(&mut s, left + (width - text_width(&foot)) / 2.0, bottom + line - ascent, &foot);
            s + "ET"
        })
        .collect();

    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |body: String, stream: Option<&[u8]>| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", offsets.len()).bytes());
        match stream {
            None => out.extend(body.bytes()),
            Some(data) => {
                let z = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
                out.extend(format!("<</Filter/FlateDecode/Length {}{body}>>stream\n", z.len()).bytes());
                out.extend(z);
                out.extend(b"\nendstream");
            }
        }
        out.extend(b"\nendobj\n");
    };
    let utf16 = |s: &str| s.encode_utf16().fold(String::new(), |s, u| s + &format!("{u:04X}"));
    let scaled = |v: i16| (v as f32 * 1000.0 / em).round();
    let b = face.global_bounding_box();

    object("<</Type/Catalog/Pages 2 0 R/ViewerPreferences<</DisplayDocTitle true>>>>".into(), None);
    let kids: String = (0..pages.len()).map(|n| format!("{} 0 R ", 9 + 2 * n)).collect();
    object(format!("<</Type/Pages/Count {}/Kids[{kids}]/MediaBox[0 0 {} {}]/Resources<</Font<</F 3 0 R>>>>>>", pages.len(), paper[0], paper[1]), None);
    object("<</Type/Font/Subtype/Type0/BaseFont/Text/Encoding/Identity-H/DescendantFonts[4 0 R]/ToUnicode 7 0 R>>".into(), None);
    let widths: String = used.keys().map(|&g| format!("{g}[{:.0}]", advance(g) * 1000.0 / em)).collect();
    object(format!("<</Type/Font/Subtype/CIDFontType2/BaseFont/Text/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/FontDescriptor 5 0 R/CIDToGIDMap/Identity/W[{widths}]>>"), None);
    object(
        format!(
            "<</Type/FontDescriptor/FontName/Text/Flags 4/FontBBox[{} {} {} {}]/ItalicAngle 0/Ascent {}/Descent {}/CapHeight {}/StemV 80/FontFile2 6 0 R>>",
            scaled(b.x_min),
            scaled(b.y_min),
            scaled(b.x_max),
            scaled(b.y_max),
            scaled(face.ascender()),
            scaled(face.descender()),
            scaled(face.capital_height().unwrap_or(face.ascender()))
        ),
        None,
    );
    object(format!("/Length1 {}", p.font_data.len()), Some(p.font_data));
    // Which character each glyph stands for: for copying and searching.
    let mut map = "/CIDInit/ProcSet findresource begin 12 dict begin begincmap/CIDSystemInfo<</Registry(Adobe)/Ordering(UCS)/Supplement 0>>def\n\
        /CMapName/Text def/CMapType 2 def 1 begincodespacerange<0000><FFFF>endcodespacerange\n"
        .to_string();
    let used: Vec<_> = used.into_iter().collect();
    for part in used.chunks(100) {
        let _ = writeln!(map, "{} beginbfchar", part.len());
        for &(g, c) in part {
            let _ = writeln!(map, "<{g:04X}><{}>", utf16(c.encode_utf8(&mut [0; 4])));
        }
        map.push_str("endbfchar\n");
    }
    map.push_str("endcmap CMapName currentdict/CMap defineresource pop end end");
    object(String::new(), Some(map.as_bytes()));
    object(format!("<</Title<FEFF{}>>>", utf16(p.title)), None);
    for (n, content) in contents.iter().enumerate() {
        object(format!("<</Type/Page/Parent 2 0 R/Contents {} 0 R>>", 10 + 2 * n), None);
        object(String::new(), Some(content.as_bytes()));
    }

    let (table, count) = (out.len(), offsets.len() + 1);
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<</Size {count}/Root 1 0 R/Info 8 0 R>>\nstartxref\n{table}\n%%EOF\n").bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows as text, for a font whose characters are all 1 wide; combining accents have no width.
    fn broken(text: &str, width: f32, words: bool) -> Vec<String> {
        let rows = rows(text, width, 4.0, words, |s| s.chars().map(|c| if c == '\u{301}' { 0.0 } else { 1.0 }).collect());
        rows.iter().map(|r| r.iter().map(|(x, p)| format!("{x}:{}", &text[p.clone()])).collect::<Vec<_>>().join("|")).collect()
    }

    #[test]
    fn breaks_lines() {
        assert_eq!(broken("a\r\n\nb\rc\n", 9.0, true), ["0:a", "", "0:b", "0:c"]);
        assert_eq!(broken("one two  three", 7.0, true), ["0:one two  ", "0:three"]);
        assert_eq!(broken("one two", 5.0, false), ["0:one t", "0:wo"]);
        assert_eq!(broken("abcdefgh ij", 3.0, true), ["0:abc", "0:def", "0:gh ", "0:ij"]);
        assert_eq!(broken("abce\u{301}f", 4.0, false), ["0:abce\u{301}", "0:f"]);
        assert_eq!(broken("a\tb\t\tc", 20.0, true), ["0:a|4:b|12:c"]);
        assert_eq!(broken("ab漢字か", 4.0, true), ["0:ab漢字", "0:か"]);
        // Narrower than any character: still ends.
        assert_eq!(broken("ab\tc", 0.5, false).len(), 4);
        assert!(broken("", 5.0, true).is_empty());
    }

    const FONT: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");

    fn sample(text: &str) -> Vec<u8> {
        let p = Print { title: "Notes – été.txt", text, font: "", font_data: FONT, points: 11.0, margins_mm: [20.0, 25.0, 20.0, 25.0], wrap: true };
        pdf(&p, [595.0, 842.0]).unwrap()
    }

    #[test]
    fn writes_a_pdf() {
        let text = format!("Hello, wörld\tПривет\n{}", "A line that is long enough to go over the right margin of the page, twice even. ".repeat(3)) + &"row\n".repeat(120);
        let pdf = sample(&text);
        if let Some(to) = std::env::var_os("SUITE_TEST_PDF") {
            std::fs::write(to, &pdf).unwrap(); // to look at it
        }
        let find = |from: usize, what: &str| pdf[from..].windows(what.len()).position(|w| w == what.as_bytes()).map(|i| from + i);
        let tail = String::from_utf8_lossy(&pdf[pdf.len() - 200..]).into_owned();
        let table: usize = tail.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        // Each entry of the table points at its object.
        let table = String::from_utf8(pdf[table..].to_vec()).unwrap();
        let entries: Vec<&str> = table.lines().skip(3).take_while(|l| l.ends_with(" n ")).collect();
        for (n, e) in entries.iter().enumerate() {
            let at: usize = e[..10].parse().unwrap();
            assert!(pdf[at..].starts_with(format!("{} 0 obj\n", n + 1).as_bytes()), "object {}", n + 1);
        }
        assert!(find(0, "/Count 3/").is_some());
        assert_eq!(entries.len(), 8 + 2 * 3);

        // Each stream unpacks; the text comes back through the map from glyphs to characters.
        let mut streams = Vec::new();
        let mut at = 0;
        while let Some(s) = find(at, ">>stream\n") {
            let end = find(s, "\nendstream").unwrap();
            streams.push(miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[s + 9..end]).unwrap());
            at = end;
        }
        assert_eq!(streams[0], FONT);
        let map = String::from_utf8(streams[1].clone()).unwrap();
        let char_of = |g: &str| {
            let hex = map.split(&format!("<{g}><")).nth(1)?.split('>').next()?;
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)
        };
        let page = String::from_utf8(streams[2].clone()).unwrap();
        let shown: Vec<String> = page
            .lines()
            .filter_map(|l| l.split_once('<')?.1.strip_suffix("> Tj"))
            .map(|hex| hex.as_bytes().chunks(4).map(|g| char_of(std::str::from_utf8(g).unwrap()).unwrap()).collect())
            .collect();
        assert_eq!(shown[..3], ["Notes – été.txt", "Hello, wörld", "Привет"]);
        assert_eq!(shown.last().unwrap(), "Page 1");
    }

    #[test]
    fn empty_text_and_no_room() {
        let one = sample("");
        assert!(one.windows(9).any(|w| w == b"/Count 1/"));
        let p = Print { title: "", text: "a", font: "", font_data: FONT, points: 11.0, margins_mm: [110.0; 4], wrap: true };
        assert_eq!(pdf(&p, [595.0, 842.0]), Err(NO_ROOM.into()));
    }
}
