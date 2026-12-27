//! Parts of `np_core::markdown` that are private there: links in plain text,
//! emoji codes, list numbers, and cutting off front matter. The same code, so
//! that both previews agree; when np-core makes them public, this file goes.

use std::borrow::Cow;

pub enum Seg<'t> {
    Text(&'t str),
    Link(String, &'t str),
}

/// GitHub's extended autolinks: `https://`, `http://` and `www.` URLs and
/// email addresses in text become links. Trailing punctuation and an unmatched
/// closing parenthesis stay outside the link.
pub fn autolinks(t: &str) -> Vec<Seg<'_>> {
    if !t.contains(['.', '@']) {
        return vec![Seg::Text(t)];
    }
    let b = t.as_bytes();
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let boundary = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b'*' | b'_' | b'~' | b'(');
        if boundary {
            let rest = &t[i..];
            let prefix = ["https://", "http://", "www."].into_iter().find(|p| rest.len() > p.len() && rest.get(..p.len()).is_some_and(|r| r.eq_ignore_ascii_case(p)));
            if let Some(p) = prefix {
                let end = rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
                let cand = trim_url(&rest[..end]);
                let host_from = if p == "www." { 0 } else { p.len() };
                let host = cand.get(host_from..).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
                if cand.len() > p.len() && valid_domain(host) {
                    let url = if p == "www." { format!("http://{cand}") } else { cand.to_string() };
                    spans.push((i, i + cand.len(), url));
                    i += cand.len();
                    continue;
                }
            }
        }
        i += t[i..].chars().next().map_or(1, char::len_utf8);
    }
    let email_char = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-' | b'_');
    for (at, _) in t.match_indices('@') {
        if spans.iter().any(|(s, e, _)| (*s..*e).contains(&at)) {
            continue;
        }
        let mut s = at;
        while s > 0 && email_char(b[s - 1]) {
            s -= 1;
        }
        let mut e = at + 1;
        while e < b.len() && (b[e].is_ascii_alphanumeric() || matches!(b[e], b'.' | b'-' | b'_')) {
            e += 1;
        }
        while e > at + 1 && b[e - 1] == b'.' {
            e -= 1;
        }
        let domain = &t[at + 1..e];
        let ok_end = domain.as_bytes().last().is_some_and(|c| c.is_ascii_alphanumeric());
        if s < at && domain.contains('.') && ok_end && (s == 0 || !b[s - 1].is_ascii_alphanumeric() && b[s - 1] != b'/') {
            spans.push((s, e, format!("mailto:{}", &t[s..e])));
        }
    }
    if spans.is_empty() {
        return vec![Seg::Text(t)];
    }
    spans.sort_by_key(|s| s.0);
    let mut out = Vec::new();
    let mut at = 0;
    for (s, e, url) in spans {
        if s < at {
            continue;
        }
        if s > at {
            out.push(Seg::Text(&t[at..s]));
        }
        out.push(Seg::Link(url, &t[s..e]));
        at = e;
    }
    if at < t.len() {
        out.push(Seg::Text(&t[at..]));
    }
    out
}

fn trim_url(mut s: &str) -> &str {
    while let Some(c) = s.chars().last() {
        let unmatched = c == ')' && s.matches('(').count() < s.matches(')').count();
        if "?!.,:*_~'\"".contains(c) || unmatched {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

fn valid_domain(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_'))
        && parts.iter().rev().take(2).all(|p| !p.contains('_'))
}

/// `:name:` emoji codes as the emoji, from GitHub's list (assets/emoji.txt).
pub fn emoji(t: &str) -> Cow<'_, str> {
    if !t.contains(':') {
        return Cow::Borrowed(t);
    }
    static TABLE: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        include_str!("../../np-core/assets/emoji.txt")
            .lines()
            .filter_map(|l| {
                let (name, cps) = l.trim().split_once(' ')?;
                let s: Option<String> = cps.split('-').map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32)).collect();
                Some((name, s?))
            })
            .collect()
    });
    let mut out = String::new();
    let mut rest = t;
    let mut changed = false;
    while let Some(i) = rest.find(':') {
        let after = &rest[i + 1..];
        let len = after.bytes().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'-')).count();
        if len > 0 && after.as_bytes().get(len) == Some(&b':') {
            if let Ok(k) = table.binary_search_by(|(n, _)| (*n).cmp(&after[..len])) {
                out.push_str(&rest[..i]);
                out.push_str(&table[k].1);
                rest = &after[len + 1..];
                changed = true;
                continue;
            }
        }
        out.push_str(&rest[..=i]);
        rest = after;
    }
    if !changed {
        return Cow::Borrowed(t);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// CSS lower-roman: 1 to 3999, else decimal (a huge `<ol start>` must not build a huge string).
pub fn roman(mut n: u64) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    let mut s = String::new();
    for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// CSS lower-alpha: 1 is a, 27 is aa; 0 is decimal.
pub fn alpha(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Split YAML (`---` … `---` or `...`) or TOML (`+++` … `+++`) front matter off
/// the top of the file: ((its lines, is YAML), the rest). Only at the very top,
/// and the line after the opener must not be blank, so a file that starts with
/// a rule keeps its body. pulldown-cmark's metadata option would also take a
/// `---` rule pair later in the file, so it stays off.
pub fn front_matter(md: &str) -> (Option<(&str, bool)>, &str) {
    let src = md.strip_prefix('\u{FEFF}').unwrap_or(md);
    let mut lines = src.split_inclusive('\n');
    let open = lines.next().map(|l| l.trim_end()).unwrap_or("");
    let (close, yaml): (&[&str], bool) = match open {
        "---" => (&["---", "..."], true),
        "+++" => (&["+++"], false),
        _ => return (None, md),
    };
    let start = src.find('\n').map_or(src.len(), |i| i + 1);
    let mut at = start;
    for (i, line) in lines.enumerate() {
        let t = line.trim_end();
        if i == 0 && t.is_empty() {
            break;
        }
        if close.contains(&t) {
            return (Some((src[start..at].trim_end(), yaml)), &src[at + line.len()..]);
        }
        at += line.len();
    }
    (None, md)
}
