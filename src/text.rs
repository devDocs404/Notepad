//! The command line, and time and date the way Windows writes them.
//! Find, replace and .LOG are in np-core.

pub use np_core::text::*;
use windows_sys::Win32::Globalization::{GetDateFormatW, GetTimeFormatW};

const LOCALE_USER_DEFAULT: u32 = 0x400;
const DATE_SHORTDATE: u32 = 1;
const TIME_NOSECONDS: u32 = 2;

/// "h:mm tt M/d/yyyy" in the user's locale: time without seconds, short date.
/// F5 inserts it bare; the .LOG feature wraps it in CRLFs.
pub fn timestamp(for_log: bool) -> Vec<u16> {
    let mut time = [0u16; 80];
    let mut date = [0u16; 80];
    unsafe {
        let t = GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, std::ptr::null(), std::ptr::null(), time.as_mut_ptr(), 80);
        let d = GetDateFormatW(LOCALE_USER_DEFAULT, DATE_SHORTDATE, std::ptr::null(), std::ptr::null(), date.as_mut_ptr(), 80);
        let crlf = [13u16, 10];
        let mut out = Vec::new();
        if for_log {
            out.extend_from_slice(&crlf);
        }
        out.extend_from_slice(&time[..(t.max(1) - 1) as usize]);
        out.push(b' ' as u16);
        out.extend_from_slice(&date[..(d.max(1) - 1) as usize]);
        if for_log {
            out.extend_from_slice(&crlf);
        }
        out
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// /A or /W: force ANSI / UTF-16 LE when opening.
    pub force_ansi: bool,
    pub force_unicode: bool,
    /// /P: print the file to the default printer and exit.
    pub print: bool,
    /// /ImportNotepadPins: copy Notepad's jump list pins, no window (not in Windows Notepad).
    pub import_pins: bool,
    /// /ImportNotepadRecent: add Notepad's recent files to ours, no window (not in Windows Notepad).
    pub import_recent: bool,
    /// /PinToJumpList file: pin the file to the jump list, no window (not in Windows Notepad).
    pub pin: bool,
    pub file: Option<String>,
}

/// The long switch at the start of `rest`, if it's `name` as a whole word:
/// what follows it.
fn long_switch<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    let (head, tail) = (rest.get(..name.len())?, rest.get(name.len()..)?);
    (head.eq_ignore_ascii_case(name) && tail.chars().next().is_none_or(|c| c == ' ' || c == '\t')).then_some(tail)
}

/// Notepad takes the rest of the command line as one filename, quoted or not
/// ("notepad my notes.txt" works), after optional /A, /W or /P switches.
pub fn parse_args(cmdline: &str) -> Args {
    let mut rest = skip_program_name(cmdline).trim_start();
    let mut args = Args::default();
    loop {
        if let Some(tail) = long_switch(rest, "/ImportNotepadPins") {
            args.import_pins = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/ImportNotepadRecent") {
            args.import_recent = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/PinToJumpList") {
            args.pin = true;
            rest = tail.trim_start();
            continue;
        }
        let lower = rest.get(..2).map(str::to_ascii_lowercase);
        let switch_end = rest.as_bytes().get(2).is_none_or(|c| *c == b' ' || *c == b'\t');
        match lower.as_deref() {
            Some("/a") if switch_end => args.force_ansi = true,
            Some("/w") if switch_end => args.force_unicode = true,
            Some("/p") if switch_end => args.print = true,
            _ => break,
        }
        rest = rest[2..].trim_start();
    }
    let file = rest.trim();
    let file = file.strip_prefix('"').map_or(file, |f| f.strip_suffix('"').unwrap_or(f));
    if !file.is_empty() {
        args.file = Some(file.to_string());
    }
    args
}

fn skip_program_name(cmdline: &str) -> &str {
    let s = cmdline.trim_start();
    if let Some(r) = s.strip_prefix('"') {
        r.find('"').map_or("", |i| &r[i + 1..])
    } else {
        s.find([' ', '\t']).map_or("", |i| &s[i..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_shapes() {
        let bare = String::from_utf16(&timestamp(false)).unwrap();
        assert!(!bare.contains('\n') && bare.contains(' '), "{bare:?}");
        let log = String::from_utf16(&timestamp(true)).unwrap();
        assert!(log.starts_with("\r\n") && log.ends_with("\r\n"));
    }

    #[test]
    fn args_quoted_and_unquoted() {
        assert_eq!(parse_args(r#""C:\x\np.exe" "C:\my notes.txt""#).file.as_deref(), Some(r"C:\my notes.txt"));
        assert_eq!(parse_args(r#"np.exe my notes.txt"#).file.as_deref(), Some("my notes.txt"));
        assert_eq!(parse_args(r#"np.exe"#).file, None);
        let a = parse_args(r#"np.exe /A /p "f.txt""#);
        assert!(a.force_ansi && a.print && a.file.as_deref() == Some("f.txt"));
        // a path starting with /a... is not a switch
        assert_eq!(parse_args("np.exe /apple.txt").file.as_deref(), Some("/apple.txt"));
    }

    #[test]
    fn import_pins_switch() {
        let a = parse_args(r#""C:\x\Notepad.exe" /ImportNotepadPins"#);
        assert!(a.import_pins && a.file.is_none());
        assert!(parse_args("np.exe /importnotepadpins").import_pins);
        let a = parse_args(r#""C:\x\Notepad.exe" /ImportNotepadRecent"#);
        assert!(a.import_recent && !a.import_pins && a.file.is_none());
        // only as a whole word: a file name that starts with it stays a file
        let a = parse_args("np.exe /ImportNotepadPins.txt");
        assert!(!a.import_pins && a.file.as_deref() == Some("/ImportNotepadPins.txt"));
    }

    #[test]
    fn pin_switch_takes_the_file() {
        let a = parse_args(r#""C:\x\Notepad.exe" /PinToJumpList "C:\my notes.txt""#);
        assert!(a.pin && a.file.as_deref() == Some(r"C:\my notes.txt"));
        assert!(!parse_args("np.exe /PinToJumpListX.txt").pin);
    }
}
