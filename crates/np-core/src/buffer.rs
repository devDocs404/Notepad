//! The text of one document, for files of any size.
//!
//! The text is a list of chunks of at most `MAX` UTF-16 units. An edit moves
//! memory only inside the chunks it touches, so a key press costs the same at
//! the start of a 200 MB file as at its end. Finding a position or a line adds
//! up the chunk sizes first (about 6,000 for 200 MB), then reads one chunk.
//!
//! Units stay exactly as they were loaded: CRLF, LF and CR may be mixed, and
//! half surrogates survive. Lines end at CRLF, LF or CR. A CRLF is never split
//! over two chunks, so each chunk can count its own line breaks.

use crate::undo::Change;
use std::ops::Range;

const CR: u16 = 13;
const LF: u16 = 10;

/// Chunks are made at `FILL`, which leaves room to type before one splits.
const FILL: usize = 16 << 10;
const MAX: usize = 32 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    CrLf,
    Lf,
    Cr,
    /// The last line has no line break.
    None,
}

impl Eol {
    pub fn units(self) -> &'static [u16] {
        match self {
            Eol::CrLf => &[CR, LF],
            Eol::Lf => &[LF],
            Eol::Cr => &[CR],
            Eol::None => &[],
        }
    }
}

struct Chunk {
    text: Vec<u16>,
    /// Line breaks that end in this chunk.
    breaks: usize,
}

impl Chunk {
    fn new(text: Vec<u16>) -> Chunk {
        Chunk { breaks: count_breaks(&text), text }
    }
}

fn count_breaks(t: &[u16]) -> usize {
    // Every LF ends a line, and every CR but the one of a CRLF.
    let ends = t.iter().filter(|&&u| u == LF || u == CR).count();
    ends - t.windows(2).filter(|w| w[0] == CR && w[1] == LF).count()
}

/// The unit after the `n`th line break of `t` (from 1).
fn after_break(t: &[u16], n: usize) -> usize {
    let mut seen = 0;
    let mut i = 0;
    while i < t.len() {
        let u = t[i];
        i += 1;
        if u == CR && t.get(i) == Some(&LF) {
            i += 1;
        }
        if u == CR || u == LF {
            seen += 1;
            if seen == n {
                return i;
            }
        }
    }
    t.len()
}

/// Cuts `t` into chunks, never inside a CRLF.
fn chunks_of(t: &[u16], out: &mut Vec<Chunk>) {
    let mut rest = t;
    while !rest.is_empty() {
        let mut n = rest.len().min(FILL);
        if n < rest.len() && rest[n - 1] == CR && rest[n] == LF {
            n += 1;
        }
        out.push(Chunk::new(rest[..n].to_vec()));
        rest = &rest[n..];
    }
}

#[derive(Default)]
pub struct Buffer {
    chunks: Vec<Chunk>,
    len: usize,
    breaks: usize,
}

impl Buffer {
    pub fn new(text: &[u16]) -> Buffer {
        let mut chunks = Vec::with_capacity(text.len() / FILL + 1);
        chunks_of(text, &mut chunks);
        Buffer { len: text.len(), breaks: chunks.iter().map(|c| c.breaks).sum(), chunks }
    }

    /// Length in UTF-16 units.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// At least 1. A line break at the end starts one more, empty line.
    pub fn line_count(&self) -> usize {
        self.breaks + 1
    }

    /// The chunk that holds `pos`, and the place in it. The end of the text is
    /// the end of the last chunk.
    fn locate(&self, pos: usize) -> (usize, usize) {
        let mut at = pos;
        for (i, c) in self.chunks.iter().enumerate() {
            if at < c.text.len() {
                return (i, at);
            }
            at -= c.text.len();
        }
        match self.chunks.last() {
            Some(c) => (self.chunks.len() - 1, c.text.len()),
            None => (0, 0),
        }
    }

    /// Where line `line` (from 0) starts. Past the last line: the end of the text.
    pub fn line_start(&self, line: usize) -> usize {
        let mut left = line;
        let mut pos = 0;
        if left == 0 {
            return 0;
        }
        for c in &self.chunks {
            if left <= c.breaks {
                return pos + after_break(&c.text, left);
            }
            left -= c.breaks;
            pos += c.text.len();
        }
        self.len
    }

    /// The line (from 0) that holds `pos`. Between CR and LF is still that line.
    pub fn line_of(&self, pos: usize) -> usize {
        let (chunk, at) = self.locate(pos.min(self.len));
        let before: usize = self.chunks[..chunk].iter().map(|c| c.breaks).sum();
        let Some(c) = self.chunks.get(chunk) else { return 0 };
        let split = at > 0 && c.text[at - 1] == CR && c.text.get(at) == Some(&LF);
        before + count_breaks(&c.text[..at]) - split as usize
    }

    /// The line without its line break, and the break.
    pub fn line(&self, line: usize) -> (Range<usize>, Eol) {
        let start = self.line_start(line);
        let end = self.line_start(line + 1);
        if line >= self.breaks {
            return (start..end, Eol::None);
        }
        // A break lies in one chunk, so its two units can be read there.
        let (chunk, at) = self.locate(end - 1);
        let t = &self.chunks[chunk].text;
        match t[at] {
            CR => (start..end - 1, Eol::Cr),
            _ if at > 0 && t[at - 1] == CR => (start..end - 2, Eol::CrLf),
            _ => (start..end - 1, Eol::Lf),
        }
    }

    /// The text of `range`, piece by piece, without a copy.
    pub fn pieces(&self, range: Range<usize>) -> impl Iterator<Item = &[u16]> {
        let end = range.end.min(self.len);
        let start = range.start.min(end);
        let (first, at) = self.locate(start);
        let mut from = at;
        let mut left = end - start;
        self.chunks[first.min(self.chunks.len())..].iter().map_while(move |c| {
            if left == 0 {
                return None;
            }
            let t = &c.text[from..];
            let t = &t[..t.len().min(left)];
            left -= t.len();
            from = 0;
            Some(t)
        })
    }

    pub fn slice(&self, range: Range<usize>) -> Vec<u16> {
        let mut out = Vec::with_capacity(range.end.min(self.len).saturating_sub(range.start));
        self.pieces(range).for_each(|p| out.extend_from_slice(p));
        out
    }

    /// The whole text, to save or search it.
    pub fn to_vec(&self) -> Vec<u16> {
        self.slice(0..self.len)
    }

    /// Replaces `range` with `with` and returns the change for `undo::History`.
    pub fn replace(&mut self, range: Range<usize>, with: &[u16]) -> Change {
        let end = range.end.min(self.len);
        let start = range.start.min(end);
        let removed = self.slice(start..end);
        self.splice(start, end, with);
        Change { pos: start, removed, inserted: with.to_vec() }
    }

    /// Plays a change again (redo).
    pub fn apply(&mut self, c: &Change) {
        self.splice(c.pos, c.pos + c.removed.len(), &c.inserted);
    }

    /// Takes a change back (undo).
    pub fn revert(&mut self, c: &Change) {
        self.splice(c.pos, c.pos + c.inserted.len(), &c.removed);
    }

    fn splice(&mut self, start: usize, end: usize, with: &[u16]) {
        let end = end.min(self.len);
        let start = start.min(end);
        if start == end && with.is_empty() {
            return;
        }
        if self.chunks.is_empty() {
            *self = Buffer::new(with);
            return;
        }
        let (mut a, from) = self.locate(start);
        // The chunk of the last removed unit, so an edit that ends at a chunk's
        // end leaves the next one alone.
        let (mut b, to) = if end > start {
            let (b, at) = self.locate(end - 1);
            (b, at + 1)
        } else {
            (a, from)
        };
        let head = &self.chunks[a].text[..from];
        let tail = &self.chunks[b].text[to..];
        // Only a changed chunk edge can bring a CR and an LF together there.
        let first = head.first().or(with.first()).or(tail.first()).copied();
        let last = tail.last().or(with.last()).or(head.last()).copied();
        let join_before = a > 0 && first.is_none_or(|u| u == LF) && self.chunks[a - 1].text.last() == Some(&CR);
        let join_after = b + 1 < self.chunks.len() && last.is_none_or(|u| u == CR) && self.chunks[b + 1].text.first() == Some(&LF);

        if a == b && !join_before && !join_after && head.len() + with.len() + tail.len() <= MAX && !(head.is_empty() && with.is_empty() && tail.is_empty()) {
            // The usual edit: inside one chunk.
            let c = &mut self.chunks[a];
            let old = c.breaks;
            c.text.splice(from..to, with.iter().copied());
            c.breaks = count_breaks(&c.text);
            self.breaks = self.breaks - old + self.chunks[a].breaks;
        } else {
            let mut text = Vec::with_capacity(head.len() + with.len() + tail.len());
            if join_before {
                a -= 1;
                text.extend_from_slice(&self.chunks[a].text);
            }
            text.extend_from_slice(head);
            text.extend_from_slice(with);
            text.extend_from_slice(tail);
            if join_after {
                b += 1;
                text.extend_from_slice(&self.chunks[b].text);
            }
            let mut new = Vec::with_capacity(text.len() / FILL + 1);
            chunks_of(&text, &mut new);
            self.breaks += new.iter().map(|c| c.breaks).sum::<usize>();
            self.breaks -= self.chunks.splice(a..=b, new).map(|c| c.breaks).sum::<usize>();
        }
        self.len = self.len - (end - start) + with.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invariants::Rng;
    use crate::undo::History;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// Lines the slow, obvious way: (start, end without the break, break).
    fn lines(t: &[u16]) -> Vec<(usize, usize, Eol)> {
        let mut out = Vec::new();
        let (mut start, mut i) = (0, 0);
        while i < t.len() {
            let eol = match t[i] {
                CR if t.get(i + 1) == Some(&LF) => Eol::CrLf,
                CR => Eol::Cr,
                LF => Eol::Lf,
                _ => {
                    i += 1;
                    continue;
                }
            };
            out.push((start, i, eol));
            i += eol.units().len();
            start = i;
        }
        out.push((start, t.len(), Eol::None));
        out
    }

    fn check(b: &Buffer, t: &[u16]) {
        assert_eq!(b.len(), t.len());
        assert!(b.to_vec() == t, "text differs");
        assert_eq!(b.breaks, b.chunks.iter().map(|c| c.breaks).sum::<usize>());
        for c in &b.chunks {
            assert!(!c.text.is_empty() && c.text.len() <= MAX, "chunk of {}", c.text.len());
            assert_eq!(c.breaks, count_breaks(&c.text));
        }
        for p in b.chunks.windows(2) {
            assert!(!(p[0].text.last() == Some(&CR) && p[1].text[0] == LF), "a CRLF is split");
        }
        assert_eq!(b.line_count(), lines(t).len());
    }

    #[test]
    fn mixed_line_endings_stay_and_count() {
        let t = w("a\r\nb\nc\rd\r\r\n\n");
        let b = Buffer::new(&t);
        check(&b, &t);
        for (n, &(s, e, eol)) in lines(&t).iter().enumerate() {
            assert_eq!(b.line(n), (s..e, eol), "line {n}");
            assert_eq!(b.line_start(n), s);
        }
        assert_eq!(b.line_of(2), 0, "between CR and LF");
        assert_eq!(b.line_of(3), 1);
        assert_eq!(b.line_start(99), t.len());
        assert_eq!(b.line_of(999), 6);
    }

    #[test]
    fn an_empty_buffer_has_one_line() {
        let mut b = Buffer::default();
        assert_eq!((b.line_count(), b.line(0), b.line_of(0)), (1, (0..0, Eol::None), 0));
        assert!(b.to_vec().is_empty());
        let c = b.replace(0..0, &w("x\n"));
        check(&b, &w("x\n"));
        b.revert(&c);
        check(&b, &[]);
        assert_eq!(b.line_count(), 1);
    }

    #[test]
    fn half_surrogates_survive() {
        let t = [0xD83D, 10, 0xDE00, 0xD83D, 0xDE00, 0];
        assert_eq!(Buffer::new(&t).to_vec(), t);
    }

    /// Random edits against a plain vector, over several chunks, with CR and LF
    /// at the edges on purpose. Then all of it undone and done again.
    #[test]
    fn random_edits_match_a_plain_vector() {
        let atoms = ["\r", "\n", "\r\n", "x", "ab\rc", "\n\n", "\u{1F600}", "line\r\n"];
        for seed in 0..12 {
            let mut rng = Rng::new(0xB0FF_0000 + seed);
            let mut t: Vec<u16> = Vec::new();
            while t.len() < FILL * 3 {
                t.extend(rng.pick(&atoms).encode_utf16());
            }
            let first = t.clone();
            let mut b = Buffer::new(&t);
            let mut hist = History::default();
            hist.reset();
            let mut done = Vec::new();
            for step in 0..250 {
                // Every third edit is at a chunk edge.
                let pos = if step % 3 == 0 && !b.chunks.is_empty() {
                    let n = rng.usize(b.chunks.len()) + 1;
                    b.chunks[..n].iter().map(|c| c.text.len()).sum::<usize>() - rng.usize(2)
                } else {
                    rng.usize(t.len() + 1)
                };
                let cut = match rng.usize(12) {
                    0 => rng.usize(FILL * 2),
                    n => n % 3,
                };
                let end = (pos + cut).min(t.len());
                let mut with = Vec::new();
                let size = if rng.usize(25) == 0 { FILL * 2 } else { rng.usize(4) };
                while with.len() < size {
                    with.extend(rng.pick(&atoms).encode_utf16());
                }
                let c = b.replace(pos..end, &with);
                assert!(c.removed == t[pos..end]);
                t.splice(pos..end, with);
                check(&b, &t);
                let all = lines(&t);
                for _ in 0..4 {
                    let n = rng.usize(all.len());
                    assert_eq!(b.line(n), (all[n].0..all[n].1, all[n].2));
                    let p = rng.usize(t.len() + 1);
                    assert_eq!(b.line_of(p), all.partition_point(|l| l.0 <= p) - 1, "pos {p}");
                    let q = p + rng.usize(t.len() - p + 1);
                    assert!(b.slice(p..q) == t[p..q]);
                }
                done.push(c);
            }
            for c in done.iter().rev() {
                b.revert(c);
            }
            check(&b, &first);
            for c in &done {
                b.apply(c);
            }
            check(&b, &t);
        }
    }

    /// Report: `cargo test -p np-core --release buffer_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn buffer_speed() {
        use std::time::Instant;
        let t = w(&"The quick brown fox jumps over the lazy dog, again and again.\r\n".repeat(1_600_000));
        println!("{} MB as UTF-8, {} lines", t.len() >> 20, t.len() / 63);
        let at = Instant::now();
        let mut b = Buffer::new(&t);
        println!("load        {:>9.2} ms", at.elapsed().as_secs_f64() * 1e3);
        let mut rng = Rng::new(7);
        let mut time = |name: &str, f: &mut dyn FnMut(&mut Buffer, usize)| {
            let mut all: Vec<f64> = (0..2000)
                .map(|_| {
                    let p = rng.usize(b.len());
                    let at = Instant::now();
                    f(&mut b, p);
                    at.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            all.sort_by(f64::total_cmp);
            println!("{name:<11} {:>9.4} ms median {:>9.4} ms worst", all[1000], all[1999]);
        };
        time("type", &mut |b, p| {
            b.replace(p..p, &[b'x' as u16]);
        });
        time("delete", &mut |b, p| {
            b.replace(p..p + 1, &[]);
        });
        time("line of pos", &mut |b, p| {
            std::hint::black_box(b.line_of(p));
        });
        time("60 lines", &mut |b, p| {
            let n = b.line_of(p);
            for l in n..n + 60 {
                std::hint::black_box(b.slice(b.line(l).0));
            }
        });
    }
}
