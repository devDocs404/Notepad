//! Text rules: .LOG, find, replace all.

use crate::sys;

/// Documents whose first four characters are exactly ".LOG" (case-sensitive)
/// get a timestamp appended every time they are opened.
pub fn is_log_file(text: &[u16]) -> bool {
    text.starts_with(&[b'.' as u16, b'L' as u16, b'O' as u16, b'G' as u16])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub start: usize,
    pub len: usize,
    /// The search ran off one end and continued from the other.
    pub wrapped: bool,
}

/// Search, from `sel` = current
/// selection. Down searches after the selection start + 1 so repeated Find Next
/// moves forward; up searches strictly before the selection start.
pub fn find(text: &[u16], pat: &[u16], sel: (usize, usize), down: bool, match_case: bool, wrap: bool) -> Option<Hit> {
    if pat.is_empty() || text.is_empty() {
        return None;
    }
    let (sel_start, sel_end) = sel;
    if down {
        // Win10: when there's a selection, search starts at its end; else at the caret.
        let from = sel_end.min(text.len());
        if let Some((s, l)) = sys::find(&text[from..], pat, false, match_case) {
            return Some(Hit { start: from + s, len: l, wrapped: false });
        }
        if wrap {
            // Search the head up to the end of the selection so a match straddling it is found.
            let end = (sel_end + pat.len()).min(text.len());
            if let Some((s, l)) = sys::find(&text[..end], pat, false, match_case) {
                return Some(Hit { start: s, len: l, wrapped: true });
            }
        }
    } else {
        let to = sel_start.min(text.len());
        if let Some((s, l)) = sys::find(&text[..to], pat, true, match_case) {
            return Some(Hit { start: s, len: l, wrapped: false });
        }
        if wrap {
            let from = sel_start.min(text.len()).saturating_sub(pat.len());
            if let Some((s, l)) = sys::find(&text[from..], pat, true, match_case) {
                return Some(Hit { start: from + s, len: l, wrapped: true });
            }
        }
    }
    None
}

/// Every non-overlapping match replaced, start to end. Returns (new text, count).
pub fn replace_all(text: &[u16], pat: &[u16], with: &[u16], match_case: bool) -> (Vec<u16>, usize) {
    let mut out = Vec::with_capacity(text.len());
    let mut pos = 0;
    let mut count = 0;
    while pos < text.len() {
        match sys::find(&text[pos..], pat, false, match_case) {
            Some((s, l)) => {
                out.extend_from_slice(&text[pos..pos + s]);
                out.extend_from_slice(with);
                pos += s + l;
                count += 1;
            }
            None => break,
        }
    }
    out.extend_from_slice(&text[pos.min(text.len())..]);
    (out, count)
}

/// Does the selected text equal the search string (for Replace)?
pub fn selection_matches(sel: &[u16], pat: &[u16], match_case: bool) -> bool {
    !sel.is_empty() && sys::find(sel, pat, false, match_case) == Some((0, sel.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn log_needs_exact_prefix() {
        assert!(is_log_file(&w(".LOG\r\nfirst")));
        assert!(!is_log_file(&w(".log\r\n")));
        assert!(!is_log_file(&w(" .LOG")));
        assert!(!is_log_file(&w(".LO")));
    }

    #[test]
    fn find_down_and_up() {
        let t = w("one two one two");
        let p = w("two");
        assert_eq!(find(&t, &p, (0, 0), true, false, false).unwrap().start, 4);
        assert_eq!(find(&t, &p, (4, 7), true, false, false).unwrap().start, 12);
        assert_eq!(find(&t, &p, (12, 15), false, false, false).unwrap().start, 4);
    }

    #[test]
    fn find_wraps_only_when_asked() {
        let t = w("abc xyz abc");
        let p = w("xyz");
        assert_eq!(find(&t, &p, (8, 11), true, false, false), None);
        assert_eq!(find(&t, &p, (8, 11), true, false, true), Some(Hit { start: 4, len: 3, wrapped: true }));
        assert_eq!(find(&t, &p, (0, 0), false, false, true), Some(Hit { start: 4, len: 3, wrapped: true }));
    }

    #[test]
    fn find_case() {
        let t = w("Hello hello");
        assert_eq!(find(&t, &w("hello"), (0, 0), true, true, false).unwrap().start, 6);
        assert_eq!(find(&t, &w("hello"), (0, 0), true, false, false).unwrap().start, 0);
    }

    #[test]
    fn replace_all_counts() {
        let (out, n) = replace_all(&w("a-b-c"), &w("-"), &w("--"), true);
        assert_eq!((String::from_utf16(&out).unwrap(), n), ("a--b--c".into(), 2));
        let (out, n) = replace_all(&w("Cat cat"), &w("cat"), &w("dog"), false);
        assert_eq!((String::from_utf16(&out).unwrap(), n), ("dog dog".into(), 2));
    }
}
