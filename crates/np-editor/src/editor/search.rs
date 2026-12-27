//! Find and replace in the editor.

use super::Editor;
use crate::find::{Finder, Found, Query};
use std::ops::Range;

/// What `highlight` marks.
pub(super) struct Marks {
    query: Query,
    finder: Finder,
    /// The revision and the text that `hits` are for.
    key: (u64, Range<usize>),
    hits: Vec<Range<usize>>,
}

/// So much text around the screen is searched too: a hit can begin or end there.
const AROUND: usize = 1024;

impl Editor {
    /// Selects the next hit after the selection, or the one before it.
    pub fn find(&mut self, q: &Query, back: bool) -> Found {
        match Finder::new(q) {
            Ok(f) => self.find_with(&f, q.wrap, back),
            Err(e) => Found::BadPattern(e),
        }
    }

    fn find_with(&mut self, f: &Finder, wrap: bool, back: bool) -> Found {
        let t = self.doc.buffer().to_vec();
        let sel = self.doc.sel();
        // A pattern like `^` finds places. The one at the caret is where we are now.
        let here = |r: &Range<usize>| r.is_empty() && *r == sel;
        let mut hit = None;
        if back {
            f.each(&t, 0, None, |r, _| {
                let before = r.end <= sel.start;
                if before && !here(&r) {
                    hit = Some(r);
                }
                before
            });
        } else {
            f.each(&t, sel.end, None, |r, _| {
                if here(&r) {
                    return true;
                }
                hit = Some(r);
                false
            });
        }
        let wrapped = hit.is_none() && wrap;
        if wrapped {
            f.each(&t, 0, None, |r, _| {
                hit = Some(r);
                back
            });
        }
        let Some(r) = hit else { return Found::None };
        self.select(r);
        if wrapped {
            Found::Wrapped
        } else {
            Found::Hit
        }
    }

    /// Marks all hits that show on screen, until `None`.
    pub fn highlight(&mut self, q: Option<&Query>) {
        if self.marks.as_ref().map(|m| &m.query) == q {
            return;
        }
        self.marks = q.and_then(|q| Some(Marks { query: q.clone(), finder: Finder::new(q).ok()?, key: (0, 0..0), hits: Vec::new() }));
    }

    /// Looks up the hits for the text on screen. They stay in `marks`.
    pub(super) fn mark(&mut self, shown: Range<usize>) {
        let Some(m) = &mut self.marks else { return };
        let key = (self.doc.rev, shown);
        if m.key == key {
            return;
        }
        let from = key.1.start.saturating_sub(AROUND);
        let t = self.doc.buffer().slice(from..key.1.end + AROUND);
        let hits = &mut m.hits;
        hits.clear();
        m.finder.each(&t, 0, None, |r, _| {
            hits.push(from + r.start..from + r.end);
            true
        });
        m.key = key;
    }

    pub(super) fn hits(&self) -> &[Range<usize>] {
        self.marks.as_ref().map_or(&[], |m| &m.hits)
    }

    /// How many hits there are in the whole text.
    pub fn count(&mut self, q: &Query) -> usize {
        if let Some((rev, known, n)) = &self.counted {
            if *rev == self.doc.rev && known == q {
                return *n;
            }
        }
        let mut n = 0;
        if let Ok(f) = Finder::new(q) {
            f.each(&self.doc.buffer().to_vec(), 0, None, |_, _| {
                n += 1;
                true
            });
        }
        self.counted = Some((self.doc.rev, q.clone(), n));
        n
    }

    /// Replaces the selection if it is a hit, then selects the next hit.
    pub fn replace(&mut self, q: &Query, with: &str) -> Found {
        let f = match Finder::new(q) {
            Ok(f) => f,
            Err(e) => return Found::BadPattern(e),
        };
        if !self.read_only {
            let sel = self.doc.sel();
            let mut put = None;
            f.each(&self.doc.buffer().to_vec(), sel.start, Some(with), |r, w| {
                put = (r == sel).then_some(w);
                false
            });
            if let Some(w) = put {
                self.insert(&w.encode_utf16().collect::<Vec<u16>>());
            }
        }
        self.find_with(&f, q.wrap, false)
    }

    /// Replaces every hit, as one undo step. Returns how many.
    pub fn replace_all(&mut self, q: &Query, with: &str) -> usize {
        let Ok(f) = Finder::new(q) else { return 0 };
        if self.read_only {
            return 0;
        }
        let t = self.doc.buffer().to_vec();
        let mut out: Vec<u16> = Vec::new();
        let mut all: Option<Range<usize>> = None;
        let mut n = 0;
        f.each(&t, 0, Some(with), |r, w| {
            let all = all.get_or_insert(r.start..r.start);
            out.extend_from_slice(&t[all.end..r.start]);
            out.extend(self.doc.with_breaks(&w.encode_utf16().collect::<Vec<u16>>()));
            all.end = r.end;
            n += 1;
            true
        });
        if let Some(r) = all {
            self.swap(r, &out);
        }
        n
    }
}
