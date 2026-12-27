//! macOS and Linux. They have no ANSI code page, so ANSI means Windows-1252,
//! what most such files are.

/// Bytes without a BOM that are UTF-16 LE text: whole units, no control
/// characters but line breaks and tabs, and mostly Latin letters, whose high
/// byte is zero. Text in other scripts needs its BOM, as in most editors.
pub fn is_utf16(bytes: &[u8]) -> bool {
    let (units, rest) = bytes.as_chunks::<2>();
    if units.is_empty() || !rest.is_empty() {
        return false;
    }
    let units = &units[..units.len().min(32 << 10)];
    let mut latin = 0;
    for &[lo, hi] in units {
        let u = u16::from_le_bytes([lo, hi]);
        if (u < 32 && !matches!(u, 9 | 10 | 12 | 13)) || u >= 0xFFFE {
            return false;
        }
        latin += (hi == 0) as usize;
    }
    latin * 2 > units.len()
}

pub fn utf8_to_wide(text: &str) -> Vec<u16> {
    // Never more units than bytes: one allocation.
    let mut out = Vec::with_capacity(text.len());
    out.extend(text.encode_utf16());
    out
}

/// Windows-1252, 0x80 to 0x9F. The five unused bytes keep their value, as on Windows.
const HIGH: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, //
    0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

pub fn ansi_to_wide(bytes: &[u8]) -> Vec<u16> {
    bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { HIGH[b as usize - 0x80] } else { b as u16 }).collect()
}

/// The bytes, and whether a character had no place in the code page.
pub fn wide_to_ansi(text: &[u16]) -> (Vec<u8>, bool) {
    let mut lossy = false;
    let mut out = Vec::with_capacity(text.len());
    for c in char::decode_utf16(text.iter().copied()) {
        let u = c.map_or(u32::MAX, u32::from);
        out.push(match HIGH.iter().position(|&h| h as u32 == u) {
            Some(i) => 0x80 + i as u8,
            None if u < 0x80 || (0xA0..0x100).contains(&u) => u as u8,
            None => {
                lossy = true;
                b'?'
            }
        });
    }
    (out, lossy)
}

/// A unit without its case. Characters whose lower case is longer stay as they are.
fn fold(u: u16) -> u16 {
    if u < 128 {
        return (u as u8).to_ascii_lowercase() as u16;
    }
    let Some(c) = char::from_u32(u as u32) else { return u };
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) => u16::try_from(l as u32).unwrap_or(u),
        _ => u,
    }
}

/// The first match in `hay` (the last with `from_end`): start and length.
/// Compares unit by unit. Windows also matches e + accent with é; this does not.
pub fn find(hay: &[u16], pat: &[u16], from_end: bool, match_case: bool) -> Option<(usize, usize)> {
    if pat.is_empty() || pat.len() > hay.len() {
        return None;
    }
    let key = |u: u16| if match_case { u } else { fold(u) };
    let pat: Vec<u16> = pat.iter().map(|&u| key(u)).collect();
    let hit = |i: &usize| key(hay[*i]) == pat[0] && hay[*i..*i + pat.len()].iter().zip(&pat).all(|(&h, &p)| key(h) == p);
    let mut at = 0..=hay.len() - pat.len();
    let i = if from_end { at.rev().find(hit) } else { at.find(hit) };
    i.map(|i| (i, pat.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_1252_goes_both_ways() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(wide_to_ansi(&ansi_to_wide(&all)), (all, false));
        assert_eq!(ansi_to_wide(b"\x80\x93"), [0x20AC, 0x201C]);
        assert_eq!(wide_to_ansi(&"☃😀".encode_utf16().collect::<Vec<u16>>()), (b"??".to_vec(), true));
    }
}
