//! The words of a text: which ones the spell checker looks at, and which ones
//! can finish the word that is being typed.

use std::collections::HashMap;
use std::ops::Range;

fn is_letter(u: u16) -> bool {
    matches!(u, 0x300..=0x36F) || char::from_u32(u as u32).is_some_and(char::is_alphabetic)
}

fn is_quote(u: u16) -> bool {
    u == 39 || u == 0x2019
}

/// Part of a word that can be finished: also names in code.
pub fn in_word(u: u16) -> bool {
    u == b'_' as u16 || is_letter(u) || char::from_u32(u as u32).is_some_and(char::is_numeric)
}

fn is_space(u: u16) -> bool {
    char::from_u32(u as u32).is_some_and(char::is_whitespace)
}

/// An address, a path, a file name or a piece of code, up to the white space around it.
fn is_technical(t: &[u16]) -> bool {
    let is = |u: u16, set: &[u8]| set.iter().any(|&b| b as u16 == u);
    let starts = |s: &str| t.len() >= s.len() && s.bytes().zip(t).all(|(b, &u)| b as u16 == u);
    t.iter().any(|&u| is(u, b"@\\=<>{}$`0123456789"))
        || starts("/") || starts("./") || starts("~/")
        || t.windows(3).any(|w| is(w[0], b":") && is(w[1], b"/") && is(w[2], b"/"))
        // "file.txt" and "snake_case", but not the end of a sentence or _emphasis_.
        || t.windows(3).any(|w| is(w[1], b"._") && is_letter(w[0]) && is_letter(w[2]))
        || t.windows(2).any(|w| is(w[0], b"#") && is_letter(w[1]))
}

/// The words to check for spelling, with their places. Leaves out what is no ordinary word:
/// addresses, paths, code, single letters, and names in capitals or like `camelCase`.
pub fn to_check(t: &[u16]) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    for part in t.split(|&u| is_space(u)) {
        let start = at;
        at += part.len() + 1;
        if part.is_empty() || is_technical(part) {
            continue;
        }
        let mut i = 0;
        while i < part.len() {
            if !is_letter(part[i]) {
                i += 1;
                continue;
            }
            let from = i;
            while i < part.len() && (is_letter(part[i]) || is_quote(part[i]) && part.get(i + 1).is_some_and(|&u| is_letter(u))) {
                i += 1;
            }
            let word: String = String::from_utf16_lossy(&part[from..i]).replace('\u{2019}', "'");
            if i - from > 1 && !word.chars().skip(1).any(char::is_uppercase) {
                out.push((start + from..start + i, word));
            }
        }
    }
    out
}

/// Words of `t` that start as the word at `at` does, each with how often it is there: the most
/// frequent first, then the nearest. `at` is where the word that is being typed starts.
pub fn in_text(t: &[u16], at: usize, typed: &str) -> Vec<(String, usize)> {
    let low = typed.to_lowercase();
    let Some(first) = low.chars().next() else { return Vec::new() };
    let capital = typed.starts_with(char::is_uppercase);
    // How often, and how near.
    let mut found: HashMap<String, (usize, usize)> = HashMap::new();
    let mut i = 0;
    // The word would start a sentence, so its capital says nothing.
    let mut fresh = true;
    while i < t.len() {
        if !in_word(t[i]) {
            fresh = match t[i] {
                10 | 13 | 33 | 46 | 58 | 63 => true,
                u => fresh && !is_letter(u),
            };
            i += 1;
            continue;
        }
        let from = i;
        while i < t.len() && (in_word(t[i]) || is_quote(t[i]) && t.get(i + 1).is_some_and(|&u| is_letter(u))) {
            i += 1;
        }
        let starts = std::mem::take(&mut fresh);
        if from == at || !char::from_u32(t[from] as u32).is_some_and(|c| c.to_lowercase().next() == Some(first)) {
            continue;
        }
        let word = String::from_utf16_lossy(&t[from..i]);
        if !finishes(&word, &low) {
            continue;
        }
        let plain = !word.chars().skip(1).any(char::is_uppercase);
        let word = if starts && plain { word.to_lowercase() } else { word };
        let e = found.entry(word).or_insert((0, usize::MAX));
        *e = (e.0 + 1, e.1.min(from.abs_diff(at)));
    }
    let mut all: Vec<_> = found.into_iter().collect();
    all.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.1 .1.cmp(&b.1 .1)));
    all.into_iter().map(|(w, (n, _))| (if capital { capitalized(&w) } else { w }, n)).collect()
}

/// `word` starts with `low` and saves at least two letters.
pub fn finishes(word: &str, low: &str) -> bool {
    let w = word.to_lowercase();
    w.starts_with(low) && w.chars().count() >= low.chars().count() + 2
}

pub fn capitalized(w: &str) -> String {
    let mut c = w.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Common English words that start as `typed` does. A test spells them all.
pub fn common(typed: &str) -> Vec<String> {
    let low = typed.to_lowercase();
    let capital = typed.starts_with(char::is_uppercase);
    COMMON.split_whitespace().filter(|w| finishes(w, &low)).map(|w| if capital { capitalized(w) } else { w.into() }).collect()
}

pub const COMMON: &str = include_str!("common_words.txt");

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn only_ordinary_words_are_checked() {
        let words = |s: &str| to_check(&w(s)).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(words("I don\u{2019}t (realy) know, it's 'fine'."), ["don't", "realy", "know", "it's", "fine"]);
        assert_eq!(words("see https://exmple.com/abc www.exmple.com a@b.cd C:\\temq ./srcc /etcc file.txtt snake_case"), ["see"]);
        assert_eq!(words("NASA camelCase iPhone x2 abc123 `code` #tagg <divv>"), Vec::<String>::new());
        assert_eq!(words("**bold** _soft_ well-known and/or"), ["bold", "soft", "well", "known", "and", "or"]);
        let t = w("😀 ünd\n\tteh");
        for (r, word) in to_check(&t) {
            assert_eq!(String::from_utf16_lossy(&t[r]), word, "the place is that of the word");
        }
    }

    #[test]
    fn a_word_is_finished_from_the_text() {
        let words = |s: &str, typed: &str| in_text(&w(&format!("{s} {typed}")), s.encode_utf16().count() + 1, typed).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(words("notebook nothing nothing now", "not"), ["nothing", "notebook"], "the most frequent first");
        assert_eq!(words("notebook, nothing", "not"), ["nothing", "notebook"], "then the nearest");
        assert_eq!(words("Tomorrow we meet in London", "tom"), ["tomorrow"], "a capital that only starts the sentence");
        assert_eq!(words("We meet in London", "lon"), ["London"], "a name keeps its capital");
        assert_eq!(words("say nothing", "Not"), ["Nothing"]);
        assert_eq!(words("names name", "name"), Vec::<String>::new(), "one letter is not worth it");
        assert_eq!(words("let row_count = 2", "row"), ["row_count"]);
    }

    /// Runs at each letter: `cargo test --release -p np-core speed_of_a_letter -- --ignored --nocapture`.
    #[test]
    #[ignore = "speed, release build only"]
    fn speed_of_a_letter() {
        let t = w(&"The meeting about the report starts tomorrow, please bring the notes. ".repeat(950));
        let mut times: Vec<_> = (0..100)
            .map(|_| {
                let now = std::time::Instant::now();
                assert!(!in_text(&t, t.len() / 2, "the").is_empty() || !in_text(&t, t.len() / 2, "tom").is_empty());
                assert!(!common("bec").is_empty());
                now.elapsed()
            })
            .collect();
        times.sort();
        println!("median {:?}, worst {:?}", times[50], times[99]);
        assert!(times[50].as_millis() < 4);
    }

    #[test]
    fn common_words_help_in_an_empty_text() {
        assert_eq!(common("beca")[0], "because");
        assert_eq!(common("Tom"), ["Tomorrow"]);
        assert!(common("").len() > 2000);
    }
}
