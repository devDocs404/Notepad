//! The files in a ZIP. Opening one writes it to a folder for temporary files.

use crate::grid::{Grid, Sheet};
use crate::util::{part, plural};
use crate::{Event, Ready, View};
use np_core::filekind::format_size;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use suite_ui::{Rect, Ui};
use zip::ZipArchive;

/// A small ZIP can hold terabytes of zeros.
const MAX_ENTRY: u64 = 128 << 20;

pub struct Archive {
    path: PathBuf,
    sheet: Sheet,
    grid: Grid,
    entries: Vec<Entry>,
    /// The number of bytes of all files, and what they take in the ZIP.
    total: (u64, u64),
    /// Where opened files go. Made with the first one.
    temp: Option<PathBuf>,
}

struct Entry {
    /// Its place in the ZIP.
    index: usize,
    size: u64,
    packed: u64,
    folder: bool,
}

pub fn load(path: &Path) -> Result<Ready, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let (sheet, entries) = list(file)?;
    let path = path.to_path_buf();
    Ok(Box::new(move || Box::new(Archive::new(path, sheet, entries))))
}

fn list(r: impl Read + Seek) -> Result<(Sheet, Vec<Entry>), String> {
    let mut zip = ZipArchive::new(r).map_err(|e| format!("The ZIP file could not be read: {e}"))?;
    let (mut rows, mut entries) = (Vec::new(), Vec::new());
    for index in 0..zip.len() {
        let Ok(e) = zip.by_index_raw(index) else { continue };
        let name = e.name().map_or_else(|_| String::from_utf8_lossy(e.name_raw()).into_owned(), |n| n.into_owned());
        let (size, packed, folder) = (e.size(), e.compressed_size(), e.is_dir());
        let saved = if size > 0 { (100.0 * (1.0 - packed as f64 / size as f64)).clamp(0.0, 100.0) } else { 0.0 };
        let date = e.last_modified().map(|d| format!("{:04}-{:02}-{:02} {:02}:{:02}", d.year(), d.month(), d.day(), d.hour(), d.minute()));
        rows.push(if folder {
            vec![name, "Folder".into(), String::new(), String::new(), date.unwrap_or_default()]
        } else {
            vec![name, format_size(size), format_size(packed), format!("{saved:.0}%"), date.unwrap_or_default()]
        });
        entries.push(Entry { index, size, packed, folder });
    }
    let head = ["Name", "Size", "Packed", "Saved", "Modified"].map(String::from).to_vec();
    Ok((Sheet { name: "Files".into(), head, rows, right: vec![false, true, true, true, false] }, entries))
}

impl Archive {
    fn new(path: PathBuf, sheet: Sheet, entries: Vec<Entry>) -> Archive {
        let total = entries.iter().fold((0u64, 0u64), |t, e| (t.0.saturating_add(e.size), t.1.saturating_add(e.packed)));
        Archive { path, grid: Grid::new(&sheet), sheet, entries, total, temp: None }
    }

    /// Writes one file out. Returns where it is.
    fn extract(&mut self, row: usize) -> Result<PathBuf, String> {
        let e = &self.entries[row];
        let zip = File::open(&self.path).map_err(|e| e.to_string()).and_then(|f| ZipArchive::new(f).map_err(|e| e.to_string()))?;
        let dir = match &self.temp {
            Some(d) => d.clone(),
            None => self.temp.insert(temp_folder().map_err(|e| e.to_string())?).clone(),
        };
        unpack(zip, e.index, &self.sheet.rows[row][0], &dir, MAX_ENTRY)
    }
}

/// A new folder that no other program knows the name of beforehand.
fn temp_folder() -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, RandomState};
    let dir = std::env::temp_dir().join(format!("notepad-zip-{:016x}", RandomState::new().hash_one(std::process::id())));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&dir)?;
    Ok(dir)
}

/// Writes the entry into `dir`, in a folder of its own. Only the last part of its
/// name is used, so a name like `../../autorun.bat` cannot leave `dir`.
fn unpack<R: Read + Seek>(mut zip: ZipArchive<R>, index: usize, name: &str, dir: &Path, max: u64) -> Result<PathBuf, String> {
    let entry = zip.by_index(index).map_err(|e| format!("{name} could not be opened: {e}"))?;
    let dir = dir.join(index.to_string());
    let to = dir.join(safe_name(name));
    let fail = |e: std::io::Error| format!("{name} could not be opened: {e}");
    std::fs::create_dir_all(&dir).map_err(fail)?;
    let mut out = File::create(&to).map_err(fail)?;
    // The size in the ZIP can lie: count what comes out.
    let n = std::io::copy(&mut entry.take(max + 1), &mut out);
    drop(out);
    match n {
        Ok(n) if n <= max => Ok(to),
        r => {
            let _ = std::fs::remove_file(&to);
            Err(match r {
                Err(e) => fail(e),
                Ok(_) => format!("{name} is larger than {}. Unpack the ZIP file to open it.", format_size(max)),
            })
        }
    }
}

/// The last part of an entry's name, as a file name that is safe on every system.
fn safe_name(entry: &str) -> String {
    let last = entry.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(120).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    let stem = clean.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    // Windows takes these for devices, with any extension.
    let port = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1);
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || port("COM") || port("LPT");
    if clean.is_empty() || device { format!("_{clean}") } else { clean.into() }
}

impl View for Archive {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        let e = &self.entries;
        // Sizes sort by their bytes, not by "2.0 KB".
        let value = |row: usize, col: usize| match col {
            1 if !e[row].folder => Some(e[row].size as f64),
            2 if !e[row].folder => Some(e[row].packed as f64),
            _ => None,
        };
        let row = self.grid.frame(ui, r, &self.sheet, "zip", &value)?;
        if self.entries[row].folder {
            return None;
        }
        Some(self.extract(row).map_or_else(Event::Message, Event::Open))
    }

    fn status(&self) -> Vec<(String, String)> {
        let n = self.entries.iter().filter(|e| !e.folder).count();
        vec![part("Type", "ZIP"), part("Files", plural(n, "file")), part("Size", format!("{} ({} packed)", format_size(self.total.0), format_size(self.total.1)))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    #[test]
    fn an_entry_stays_in_its_folder_and_under_the_limit() {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in [("../../evil.txt", "out"), ("C:\\Windows\\x.txt", "abs"), ("big.txt", "123456")] {
            w.start_file(name, SimpleFileOptions::default()).unwrap();
            w.write_all(text.as_bytes()).unwrap();
        }
        let data = w.finish().unwrap().into_inner();
        let open = || ZipArchive::new(Cursor::new(data.clone())).unwrap();
        let (sheet, entries) = list(Cursor::new(data.clone())).unwrap();
        assert_eq!((entries.len(), sheet.rows[2][1].as_str()), (3, "6 B"));
        let dir = temp_folder().unwrap();
        for (i, row) in sheet.rows.iter().enumerate().take(2) {
            let p = unpack(open(), i, &row[0], &dir, 5).unwrap();
            assert_eq!(p.parent().unwrap(), dir.join(i.to_string()), "{p:?}");
            assert!(p.is_file());
        }
        assert!(unpack(open(), 2, "big.txt", &dir, 5).unwrap_err().contains("larger"));
        assert!(!dir.join("2/big.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_are_safe() {
        for (from, to) in [("a/b/c.txt", "c.txt"), ("a/..", "_"), ("", "_"), ("x:y?.md", "x_y_.md"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("common.txt", "common.txt"), ("a. . ", "a")] {
            assert_eq!(safe_name(from), to, "{from}");
        }
    }
}
