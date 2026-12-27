//! Search in a text, the same on every system.

use crate::doc::{class, Class};
use regex_lite::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Clone, Default, PartialEq)]
pub struct Query {
    pub text: String,
    /// Upper and lower case are different.
    pub case: bool,
    /// Whole words only.
    pub word: bool,
    /// `text` is a pattern; `$1` in a replacement is what its first group found.
    pub regex: bool,
    /// Go on from the other end of the text.
    pub wrap: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Hit,
    /// Found after going on from the other end.
    Wrapped,
    None,
    /// The pattern is not valid, and why.
    BadPattern(String),
}

enum What {
    Plain(Vec<u16>, bool),
    Pattern(Regex),
}

/// A query, ready to search with.
pub(crate) struct Finder {
    what: What,
    word: bool,
}

/// Lower case, where that is one unit too.
fn fold(u: u16) -> u16 {
    match u {
        0..=0x7F => (u as u8).to_ascii_lowercase() as u16,
        // Chinese, Japanese, Korean and half surrogates have no case.
        0x2E80..=0xA63F | 0xAC00..=0xDFFF => u,
        _ => {
            let mut low = char::from_u32(u as u32).unwrap_or('\0').to_lowercase();
            match (low.next(), low.next()) {
                (Some(l), None) => u16::try_from(l as u32).unwrap_or(u),
                _ => u,
            }
        }
    }
}

/// The unit at `i` is in a letter, digit, `_` or a mark on one.
fn in_word(t: &[u16], i: usize) -> bool {
    let from = i - (i > 0 && (0xDC00..0xE000).contains(&t[i])) as usize;
    let c = char::decode_utf16(t[from..].iter().copied()).next();
    c.and_then(Result::ok).is_some_and(|c| matches!(class(c), None | Some(Class::Word)))
}

/// No word goes on over `i`.
fn edge(t: &[u16], i: usize) -> bool {
    i == 0 || i >= t.len() || !in_word(t, i - 1) || !in_word(t, i)
}

/// The text for a pattern: every line break is one `\n`, so that `$`, `.` and `\n` work in all files.
struct Lines {
    s: String,
    /// The bytes where a `\n` was a CRLF.
    crlf: Vec<usize>,
}

impl Lines {
    fn new(t: &[u16]) -> Lines {
        let mut l = Lines { s: String::with_capacity(t.len() + t.len() / 8), crlf: Vec::new() };
        let mut cr = false;
        for c in char::decode_utf16(t.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)) {
            match c {
                '\n' if cr => l.crlf.push(l.s.len() - 1),
                '\r' => l.s.push('\n'),
                c => l.s.push(c),
            }
            cr = c == '\r';
        }
        l
    }

    /// The first byte at or after unit `unit`.
    fn byte_of(&self, unit: usize) -> usize {
        let (mut at, mut crlf) = (0, self.crlf.iter().peekable());
        for (b, c) in self.s.char_indices() {
            if at >= unit {
                return b;
            }
            at += c.len_utf16() + crlf.next_if(|&&n| n == b).is_some() as usize;
        }
        self.s.len()
    }

    /// The unit of byte `to`, going on from an earlier `(byte, unit)`.
    fn unit_of(&self, last: &mut (usize, usize), to: usize) -> usize {
        let breaks = |b: usize| self.crlf.partition_point(|&n| n < b);
        last.1 += self.s[last.0..to].encode_utf16().count() + breaks(to) - breaks(last.0);
        last.0 = to;
        last.1
    }
}

/// `$1` is group 1, whatever follows. `regex_lite` would read `$1st` as a group named "1st".
fn template(with: &str) -> String {
    let mut out = String::with_capacity(with.len());
    let mut s = with;
    while let Some(i) = s.find('$') {
        let digits = s[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
        let to = i + 1 + digits;
        if digits > 0 {
            out.push_str(&format!("{}${{{}}}", &s[..i], &s[i + 1..to]));
            s = &s[to..];
        } else {
            // Another sign, or `$$` for the sign itself: as it is.
            let to = to + s[to..].starts_with('$') as usize;
            out.push_str(&s[..to]);
            s = &s[to..];
        }
    }
    out + s
}

impl Finder {
    pub fn new(q: &Query) -> Result<Finder, String> {
        let what = if q.regex && !q.text.is_empty() {
            // Line breaks are one character here, see `Lines`.
            let p = q.text.replace("\\r\\n", "\\n");
            What::Pattern(RegexBuilder::new(&p).case_insensitive(!q.case).multi_line(true).build().map_err(|e| e.to_string())?)
        } else {
            let key = |u| if q.case { u } else { fold(u) };
            What::Plain(q.text.encode_utf16().map(key).collect(), q.case)
        };
        Ok(Finder { what, word: q.word })
    }

    /// Calls `f` for each hit from `from` on, until it returns false. With `with`, `f`
    /// also gets what to put in place of the hit.
    pub fn each(&self, t: &[u16], from: usize, with: Option<&str>, mut f: impl FnMut(Range<usize>, String) -> bool) {
        let ok = |r: &Range<usize>| !self.word || (edge(t, r.start) && edge(t, r.end));
        match &self.what {
            What::Plain(p, case) => {
                let Some(&first) = p.first() else { return };
                let key = |u: u16| if *case { u } else { fold(u) };
                let mut i = from;
                while i + p.len() <= t.len() {
                    let r = i..i + p.len();
                    if key(t[i]) == first && t[r.clone()].iter().zip(p).all(|(&u, &p)| key(u) == p) && ok(&r) {
                        i = r.end;
                        if !f(r, with.unwrap_or("").into()) {
                            return;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            What::Pattern(re) => {
                let l = Lines::new(t);
                let with = with.map(template);
                let mut at = l.byte_of(from);
                let mut last = (0, 0);
                let mut end = None;
                loop {
                    let mut put = String::new();
                    let (a, b) = if let Some(with) = &with {
                        let Some(c) = re.captures_at(&l.s, at) else { return };
                        let Some(m) = c.get(0) else { return };
                        c.expand(with, &mut put);
                        (m.start(), m.end())
                    } else {
                        let Some(m) = re.find_at(&l.s, at) else { return };
                        (m.start(), m.end())
                    };
                    // Nothing right after a hit is no hit of its own.
                    if a < b || end != Some(a) {
                        let start = l.unit_of(&mut last, a);
                        let r = start..l.unit_of(&mut last, b);
                        if ok(&r) && !f(r, put) {
                            return;
                        }
                    }
                    end = Some(b);
                    at = b;
                    if a == b {
                        let Some(c) = l.s[b..].chars().next() else { return };
                        at += c.len_utf8();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(q: Query, t: &str) -> Vec<(usize, usize)> {
        let t: Vec<u16> = t.encode_utf16().collect();
        let mut out = Vec::new();
        Finder::new(&q).unwrap().each(&t, 0, None, |r, _| {
            out.push((r.start, r.end));
            true
        });
        out
    }

    fn q(text: &str) -> Query {
        Query { text: text.into(), ..Query::default() }
    }

    #[test]
    fn plain_case_and_word() {
        let t = "\u{C4}pfel \u{E4}pfel \u{1F600}\u{E4}pfelb _\u{E4}pfel";
        assert_eq!(hits(q("\u{C4}PFEL"), t), [(0, 5), (6, 11), (14, 19), (22, 27)]);
        assert_eq!(hits(Query { case: true, ..q("\u{E4}pfel") }, t).len(), 3);
        assert_eq!(hits(Query { word: true, ..q("\u{E4}pfel") }, t), [(0, 5), (6, 11)]);
        assert_eq!(hits(q(""), t), []);
        assert_eq!(hits(q("aa"), "aaaa"), [(0, 2), (2, 4)]);
    }

    #[test]
    fn patterns_see_every_line_break_as_one() {
        let r = |p: &str| Query { regex: true, ..q(p) };
        let t = "\u{1F600}a\r\nb\rc\n\r\nd";
        // Units: emoji 0..2, a 2, CRLF 3..5, b 5, CR 6, c 7, LF 8, CRLF 9..11, d 11.
        assert_eq!(hits(r(".$"), t), [(2, 3), (5, 6), (7, 8), (11, 12)]);
        assert_eq!(hits(r("a\\r\\nb"), t), [(2, 6)]);
        assert_eq!(hits(r("\\n"), t), [(3, 5), (6, 7), (8, 9), (9, 11)]);
        assert_eq!(hits(r("^"), t), [(0, 0), (5, 5), (7, 7), (9, 9), (11, 11)]);
        assert!(Finder::new(&r("(")).is_err());
    }
}
