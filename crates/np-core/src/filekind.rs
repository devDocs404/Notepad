//! What kind of file this is before it is opened: text, binary or very large.

use std::io::Read;

/// Number of leading bytes sniffed to detect binary content.
const SNIFF_BYTES: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateKind {
    Large,
    Binary { also_large: bool },
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Known non-text / binary extensions (archives, Office docs, executables,
/// compiled objects, audio/video, fonts, databases, raw binaries).
/// Note: `.ts` is deliberately excluded because it is TypeScript source.
pub fn is_known_binary_ext(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        // Archives & packages
        "zip" | "7z" | "rar" | "gz" | "gzip" | "bz2" | "xz" | "zst" | "tar" | "cab"
        | "iso" | "img" | "dmg" | "nupkg" | "vsix" | "crx" | "apk" | "ipa" | "jar"
        | "war" | "ear" | "whl" | "egg" | "deb" | "rpm" | "msi" | "msix" | "appx"
        // Executables, libraries, compiled & debug artifacts
        | "exe" | "dll" | "sys" | "drv" | "ocx" | "cpl" | "scr" | "com" | "efi"
        | "pdb" | "obj" | "o" | "lib" | "a" | "so" | "dylib" | "rlib" | "rmeta"
        | "pyc" | "pyo" | "class" | "wasm" | "node" | "lnk" | "dmp" | "etl" | "evtx" | "pf"
        // Office & binary documents
        | "xlsx" | "xls" | "xlsm" | "xlsb" | "xltx" | "docx" | "doc" | "docm" | "dotx"
        | "pptx" | "ppt" | "pptm" | "odt" | "ods" | "odp" | "pdf" | "chm" | "hlp"
        | "epub" | "mobi" | "one" | "pub" | "vsdx"
        // Audio & video
        | "mp3" | "wav" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wma"
        | "mid" | "midi" | "mp4" | "m4v" | "mkv" | "avi" | "mov" | "wmv" | "webm"
        | "flv" | "mpg" | "mpeg" | "3gp"
        // Fonts
        | "ttf" | "otf" | "woff" | "woff2" | "eot" | "fon"
        // Databases, design & raw binary
        | "sqlite" | "sqlite3" | "db" | "db-wal" | "db-shm" | "mdb" | "accdb"
        | "psd" | "ai" | "indd" | "sketch" | "fig" | "blend" | "fbx" | "glb" | "3ds"
        | "bin" | "dat" | "pak" | "rom" | "cur" | "ani"
    )
}

/// What a file that is not text is, by its name. The second value: another app can open it as a document.
/// False for programs, which would run, and for what no app is made for.
pub fn describe(path: &str) -> (&'static str, bool) {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "exe" | "com" | "scr" | "cpl" | "msi" | "msix" | "appx" | "apk" | "ipa" | "jar" | "deb" | "rpm" | "efi" => ("Program", false),
        "lnk" => ("Shortcut", false),
        "dll" | "sys" | "drv" | "ocx" | "so" | "dylib" | "lib" | "a" | "o" | "obj" | "rlib" | "rmeta" | "pdb" | "pyc" | "pyo" | "class" | "wasm" | "node" => ("Part of a program", false),
        "zip" | "7z" | "rar" | "gz" | "gzip" | "bz2" | "xz" | "zst" | "tar" | "cab" => ("Archive", true),
        "iso" | "img" | "dmg" => ("Disk image", false),
        "doc" | "docm" | "dotx" | "docx" | "odt" | "pdf" | "epub" | "mobi" | "one" | "pub" | "vsdx" => ("Document", true),
        "xlsx" | "xls" | "xlsm" | "xlsb" | "xltx" | "ods" => ("Spreadsheet", true),
        "pptx" | "ppt" | "pptm" | "odp" => ("Presentation", true),
        "mp3" | "wav" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wma" | "mid" | "midi" => ("Sound", true),
        "mp4" | "m4v" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "mpg" | "mpeg" | "3gp" => ("Video", true),
        "ttf" | "otf" | "woff" | "woff2" | "eot" | "fon" => ("Font", true),
        "sqlite" | "sqlite3" | "db" | "mdb" | "accdb" => ("Database", false),
        "psd" | "ai" | "indd" | "sketch" | "fig" | "blend" | "fbx" | "glb" | "3ds" => ("Design file", true),
        _ => ("Data file", false),
    }
}

fn is_text_control_u16(u: u16) -> bool {
    matches!(u, 0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x1B)
}

fn sniff_utf16_units(bytes: &[u8], le: bool) -> bool {
    let pairs = bytes.len() / 2;
    if pairs == 0 {
        return false;
    }
    let mut ctrl = 0usize;
    for &chunk in bytes.as_chunks::<2>().0 {
        let u = if le {
            u16::from_le_bytes([chunk[0], chunk[1]])
        } else {
            u16::from_be_bytes([chunk[0], chunk[1]])
        };
        if u == 0 {
            return true;
        }
        if u < 0x20 && !is_text_control_u16(u) {
            ctrl += 1;
        }
    }
    ctrl * 10 > pairs
}

/// Sniffs a file prefix (up to 8 KB) to determine if it is binary.
/// Handles empty files, UTF-8/UTF-16 BOMs, BOM-less UTF-16 text, and ANSI logs.
pub fn sniff_binary(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    // UTF-16 LE / BE BOM: inspect as 16-bit code units so ASCII NUL high-bytes do not false-positive.
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return sniff_utf16_units(&bytes[2..], true);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        return sniff_utf16_units(&bytes[2..], false);
    }
    let slice = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        bytes
    };
    if slice.is_empty() {
        return false;
    }
    // BOM-less UTF-16 heuristic (common on Windows): one byte parity is mostly 0x00
    // while the other parity is overwhelmingly printable ASCII / whitespace.
    if slice.len() >= 4 && slice.len() % 2 == 0 {
        let pairs = slice.len() / 2;
        let (mut even_nul, mut odd_nul, mut even_txt, mut odd_txt) = (0usize, 0usize, 0usize, 0usize);
        for &chunk in slice.as_chunks::<2>().0 {
            if chunk[0] == 0 { even_nul += 1; }
            if chunk[1] == 0 { odd_nul += 1; }
            if (0x20..=0x7E).contains(&chunk[0]) || is_text_control_u16(chunk[0] as u16) { even_txt += 1; }
            if (0x20..=0x7E).contains(&chunk[1]) || is_text_control_u16(chunk[1] as u16) { odd_txt += 1; }
        }
        if (odd_nul * 10 >= pairs * 3 && even_txt * 100 >= pairs * 85)
            || (even_nul * 10 >= pairs * 3 && odd_txt * 100 >= pairs * 85)
        {
            return sniff_utf16_units(slice, odd_nul >= even_nul);
        }
    }
    // Non-UTF-16: any NUL byte is a definitive binary indicator (same rule as Git & VS Code).
    let mut ctrl = 0usize;
    for &b in slice {
        if b == 0 {
            return true;
        }
        if b < 0x20 && !is_text_control_u16(b as u16) {
            ctrl += 1;
        }
    }
    ctrl * 10 > slice.len()
}

/// Classifies whether a file should show an in-tab gate before loading.
/// `large` is the size from which a file counts as large.
/// Reads at most 8 KB from disk when extension alone is not decisive.
pub fn classify(path: &str, size: u64, large: u64) -> Option<GateKind> {
    let also_large = size >= large;
    if is_known_binary_ext(path) {
        return Some(GateKind::Binary { also_large });
    }
    if size > 0 {
        if let Ok(f) = std::fs::File::open(path) {
            let mut buf = Vec::with_capacity(SNIFF_BYTES.min(size as usize));
            if f.take(SNIFF_BYTES as u64).read_to_end(&mut buf).is_ok() && sniff_binary(&buf) {
                return Some(GateKind::Binary { also_large });
            }
        }
    }
    if also_large {
        Some(GateKind::Large)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_size_scales_cleanly() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn known_binary_exts_and_text_exclusions() {
        for f in ["book.xlsx", "arch.ZIP", "app.exe", "lib.dll", "doc.pdf", "vid.mp4", "font.woff2", "data.sqlite", "mod.wasm"] {
            assert!(is_known_binary_ext(f), "{f} should be known binary");
        }
        for f in ["main.ts", "notes.txt", "lib.rs", "data.csv", "config.json", "README.md", "run.ps1", "Makefile"] {
            assert!(!is_known_binary_ext(f), "{f} should NOT be known binary");
        }
    }

    #[test]
    fn a_program_is_never_offered_to_run() {
        for f in ["a.EXE", "a.msi", "a.lnk", "a.scr", "a.com", "a.cpl", "a.jar", "a.bat", "a.ps1", "a"] {
            assert!(!describe(f).1, "{f}");
        }
        assert_eq!(describe("C:\\x\\song.MP3"), ("Sound", true));
    }

    #[test]
    fn sniff_binary_handles_text_utf16_ansi_and_binaries() {
        assert!(!sniff_binary(b""));
        assert!(!sniff_binary(b"Hello, world!\r\nLine 2\tTabbed\n"));
        assert!(!sniff_binary("Kamusta mundo! 日本語 🚀".as_bytes()));
        assert!(!sniff_binary(b"\xEF\xBB\xBFhello utf8 bom"));
        // UTF-16 LE with BOM: "Hi\r\n"
        assert!(!sniff_binary(&[0xFF, 0xFE, b'H', 0, b'i', 0, 0x0D, 0, 0x0A, 0]));
        // UTF-16 BE with BOM: "Hi"
        assert!(!sniff_binary(&[0xFE, 0xFF, 0, b'H', 0, b'i']));
        // BOM-less UTF-16 LE text
        assert!(!sniff_binary(&[b'H', 0, b'e', 0, b'l', 0, b'l', 0, b'o', 0, b'!', 0]));
        // ANSI color escape log
        assert!(!sniff_binary(b"\x1b[32mINFO\x1b[0m server started\n"));
        // ZIP / XLSX magic with NUL bytes
        assert!(sniff_binary(b"PK\x03\x04\x14\x00\x06\x00\x08\x00"));
        // PE / EXE header
        assert!(sniff_binary(b"MZ\x90\x00\x03\x00\x00\x00\x04\x00"));
        // Non-NUL control-heavy binary
        assert!(sniff_binary(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x0E, 0x0F]));
    }
}