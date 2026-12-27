//! Persistent settings, in two places:
//! - What the user chooses (theme, font, view options) is in settings.toml, a
//!   text file that can be edited, copied and synced. Saving changes only the
//!   lines whose values changed in this window, so comments, edits made
//!   meanwhile and other windows' changes stay.
//! - What this PC remembers (window place, open folder, last search, recent
//!   files) stays in our own registry key.
//!
//! Before settings.toml there was only the registry. While there is no file,
//! the choices are read from there, so an update keeps them.

use crate::wide;
use std::path::PathBuf;
use suite_theme::conf::{self, Value};
use suite_theme::{DARK_ID, LIGHT_ID};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    REG_DWORD, REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};

/// How many files File › Recent files keeps.
pub const RECENT_MAX: usize = 10;

const KEY: &str = r"Software\devDocs404\Notepad";

/// Where the folder pane's root came from. An automatic root follows the file
/// that opens; a chosen root stays where the user put it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RootKind {
    #[default]
    Automatic,
    Chosen,
}

/// The saved kind: a version before the setting has no value, so automatic.
fn root_kind(chosen: Option<i32>) -> RootKind {
    if chosen.unwrap_or(0) == 0 { RootKind::Automatic } else { RootKind::Chosen }
}

/// Test hook: NOTEPAD_KEY replaces the key, so the UI tests
/// never touch the real settings or recent files.
fn key_path() -> String {
    std::env::var("NOTEPAD_KEY")
        .unwrap_or_else(|_| KEY.to_string())
}

/// The folder of settings.toml and `themes\`. Test hook: NOTEPAD_CONFIG_DIR.
/// With only a test key set, a temp folder, so a test never meets the real one.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NOTEPAD_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    let test = std::env::var_os("NOTEPAD_KEY").is_some();
    match std::env::var_os("APPDATA") {
        Some(roaming) if !test => PathBuf::from(roaming).join("devDocs404").join("Notepad"),
        _ => std::env::temp_dir().join("notepad-test-config"),
    }
}

/// Light or dark: as Windows says, or always one of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModePref {
    System,
    Dark,
    Light,
}

impl ModePref {
    fn name(self) -> &'static str {
        match self {
            ModePref::System => "system",
            ModePref::Dark => "dark",
            ModePref::Light => "light",
        }
    }
}

/// (section, name, value) of one line in settings.toml.
type Pref = (&'static str, &'static str, Value);

const FILE_HEADER: &str = "# Notepad settings. Theme changes apply when you save this file, the rest at the next start.\n";

pub struct Settings {
    /// The choices as the file has them, as far as this window knows. Empty
    /// when there is no file yet, so the first save writes them all.
    saved: Vec<Pref>,
    pub mode: ModePref,
    /// The theme for each mode: a built-in id or a file in `themes\`.
    pub dark_theme: String,
    pub light_theme: String,
    pub face: String,
    /// Tenths of a point, like ChooseFont's iPointSize.
    pub point_size: i32,
    pub weight: i32,
    pub italic: bool,
    pub charset: u8,
    pub wrap: bool,
    pub status_bar: bool,
    /// Ask GitHub for a newer release at startup.
    pub check_updates: bool,
    /// Format a minified `.json` file when it opens.
    pub format_json: bool,
    /// Color config files (JSON, .env, INI, TOML, .properties) in the editor (View › Syntax colors).
    pub syntax: bool,
    /// Show line numbers in a gutter left of the editor (View › Line numbers).
    pub line_numbers: bool,
    pub match_case: bool,
    pub wrap_around: bool,
    pub search_up: bool,
    pub search: String,
    pub replace: String,
    pub window: Option<(i32, i32, i32, i32)>,
    pub maximized: bool,
    /// Page margins in thousandths of an inch: left, top, right, bottom.
    pub margins: [i32; 4],
    /// The folder pane shows (when its root exists).
    pub folder_pane: bool,
    /// Folder pane width at 96 DPI.
    pub folder_width: i32,
    pub folder_root: Option<String>,
    /// The root was picked on purpose and does not move to opened files.
    pub folder_root_kind: RootKind,
    /// The folder pane lists hidden and system items too.
    pub show_hidden: bool,
    /// Save open tabs and unsaved buffers across restarts.
    pub restore_session: bool,
    /// Markdown split-view editor ratio in permille (200..=800, default 500).
    pub md_split_permille: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            saved: Vec::new(),
            mode: ModePref::System,
            dark_theme: DARK_ID.into(),
            light_theme: LIGHT_ID.into(),
            face: suite_theme::font::MONO.into(),
            point_size: 110,
            weight: 400,
            italic: false,
            charset: 1, // DEFAULT_CHARSET
            wrap: false,
            status_bar: true,
            check_updates: true,
            format_json: true,
            syntax: true,
            line_numbers: true,
            match_case: false,
            wrap_around: false,
            search_up: false,
            search: String::new(),
            replace: String::new(),
            window: None,
            maximized: false,
            margins: [750, 1000, 750, 1000],
            folder_pane: true,
            folder_width: 240,
            folder_root: None,
            folder_root_kind: RootKind::Automatic,
            show_hidden: false,
            restore_session: true,
            md_split_permille: 500,
        }
    }
}

const FILE: &str = "settings.toml";

/// settings.toml's text; Ok(None) when there is no file.
fn read_file() -> std::io::Result<Option<String>> {
    match std::fs::read(config_dir().join(FILE)) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The lines of a file that are settings we know. Others stay in the file untouched.
fn file_prefs(text: &str) -> Vec<Pref> {
    let known = Settings::default().prefs();
    conf::parse(text).0.into_iter().filter_map(|e| known.iter().find(|k| k.0 == e.section && k.1 == e.key).map(|k| (k.0, k.1, e.value))).collect()
}

struct Key(HKEY);

impl Key {
    fn open(write: bool) -> Option<Key> {
        let mut hkey: HKEY = std::ptr::null_mut();
        let access = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
        let path = wide(&key_path());
        // Reads only open the key; it is created on the first save.
        let rc = unsafe {
            if write {
                RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, access, std::ptr::null(), &mut hkey, std::ptr::null_mut())
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut hkey)
            }
        };
        (rc == 0).then_some(Key(hkey))
    }

    fn dword(&self, name: &str) -> Option<i32> {
        let mut v: u32 = 0;
        let mut size = 4u32;
        let mut ty = 0u32;
        let n = wide(name);
        let rc = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, (&mut v as *mut u32).cast(), &mut size) };
        (rc == 0 && ty == REG_DWORD).then_some(v as i32)
    }

    fn string(&self, name: &str) -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let mut ty = 0u32;
        let n = wide(name);
        let rc = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr().cast(), &mut size) };
        if rc != 0 || ty != REG_SZ {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    fn multi_string(&self, name: &str) -> Vec<String> {
        let n = wide(name);
        let (mut size, mut ty) = (0u32, 0u32);
        let query = |buf: *mut u8, size: &mut u32, ty: &mut u32| unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), ty, buf, size) };
        if query(std::ptr::null_mut(), &mut size, &mut ty) != 0 || ty != REG_MULTI_SZ {
            return Vec::new();
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        if query(buf.as_mut_ptr().cast(), &mut size, &mut ty) != 0 {
            return Vec::new();
        }
        buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }

    fn set_multi_string(&self, name: &str, v: &[String]) {
        let n = wide(name);
        let mut data: Vec<u16> = v.iter().flat_map(|s| s.encode_utf16().chain(std::iter::once(0))).collect();
        data.push(0);
        unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_MULTI_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
    }

    fn set_dword(&self, name: &str, v: i32) {
        let n = wide(name);
        unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_DWORD, (&v as *const i32).cast(), 4) };
    }

    fn set_string(&self, name: &str, v: &str) {
        let n = wide(name);
        let data = wide(v);
        unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::from_registry();
        if let Some(text) = read_file().unwrap_or_default() {
            // The file has the last word. A line it lacks means the default, not
            // the registry's old value.
            s.set_prefs(&Settings::default().prefs());
            s.set_prefs(&file_prefs(&text));
            s.saved = s.prefs();
        }
        s
    }

    /// The choices, in the order the file lists them.
    fn prefs(&self) -> Vec<Pref> {
        let text = |s: &str| Value::Str(s.into());
        let size = if self.point_size % 10 == 0 { Value::Int(self.point_size as i64 / 10) } else { Value::Float(self.point_size as f64 / 10.0) };
        vec![
            ("", "word_wrap", Value::Bool(self.wrap)),
            ("", "status_bar", Value::Bool(self.status_bar)),
            ("", "line_numbers", Value::Bool(self.line_numbers)),
            ("", "syntax_colors", Value::Bool(self.syntax)),
            ("", "format_json", Value::Bool(self.format_json)),
            ("", "show_hidden_files", Value::Bool(self.show_hidden)),
            ("", "restore_session", Value::Bool(self.restore_session)),
            ("", "check_updates", Value::Bool(self.check_updates)),
            ("appearance", "mode", text(self.mode.name())),
            ("appearance", "dark_theme", text(&self.dark_theme)),
            ("appearance", "light_theme", text(&self.light_theme)),
            ("font", "face", text(&self.face)),
            ("font", "size", size),
            ("font", "weight", Value::Int(self.weight as i64)),
            ("font", "italic", Value::Bool(self.italic)),
            ("font", "charset", Value::Int(self.charset as i64)),
        ]
    }

    /// Take over values. One of the wrong kind or out of range changes nothing.
    fn set_prefs(&mut self, prefs: &[Pref]) {
        for (_, name, value) in prefs {
            match (*name, value) {
                ("word_wrap", Value::Bool(b)) => self.wrap = *b,
                ("status_bar", Value::Bool(b)) => self.status_bar = *b,
                ("line_numbers", Value::Bool(b)) => self.line_numbers = *b,
                ("syntax_colors", Value::Bool(b)) => self.syntax = *b,
                ("format_json", Value::Bool(b)) => self.format_json = *b,
                ("show_hidden_files", Value::Bool(b)) => self.show_hidden = *b,
                ("restore_session", Value::Bool(b)) => self.restore_session = *b,
                ("check_updates", Value::Bool(b)) => self.check_updates = *b,
                ("mode", Value::Str(s)) => {
                    if let Some(m) = [ModePref::System, ModePref::Dark, ModePref::Light].into_iter().find(|m| m.name() == s) {
                        self.mode = m;
                    }
                }
                ("dark_theme", Value::Str(s)) if !s.is_empty() => self.dark_theme = s.clone(),
                ("light_theme", Value::Str(s)) if !s.is_empty() => self.light_theme = s.clone(),
                ("face", Value::Str(s)) if !s.is_empty() => self.face = s.clone(),
                ("size", Value::Int(n)) if (1..=720).contains(n) => self.point_size = *n as i32 * 10,
                ("size", Value::Float(n)) if (1.0..=720.0).contains(n) => self.point_size = (n * 10.0).round() as i32,
                ("weight", Value::Int(n)) if (1..=1000).contains(n) => self.weight = *n as i32,
                ("italic", Value::Bool(b)) => self.italic = *b,
                ("charset", Value::Int(n)) if (0..=255).contains(n) => self.charset = *n as u8,
                _ => {}
            }
        }
    }

    /// settings.toml changed on disk: take its appearance values that differ
    /// from what this window last knew. The rest applies at the next start.
    pub fn reload_appearance(&mut self) {
        let Ok(Some(text)) = read_file() else { return };
        let mut on_disk = Settings::default();
        on_disk.set_prefs(&file_prefs(&text));
        for new in on_disk.prefs().into_iter().filter(|p| p.0 == "appearance") {
            if !self.saved.contains(&new) {
                self.set_prefs(std::slice::from_ref(&new));
                self.saved.retain(|p| (p.0, p.1) != (new.0, new.1));
                self.saved.push(new);
            }
        }
    }

    /// Write the choices that changed in this window to settings.toml.
    pub fn save_choices(&mut self) {
        // A file that is there but cannot be read is left alone.
        let Ok(old) = read_file() else { return };
        let mut text = old.clone().unwrap_or_else(|| FILE_HEADER.into());
        let now = self.prefs();
        for p in &now {
            if old.is_none() || !self.saved.contains(p) {
                text = conf::set(&text, p.0, p.1, &p.2);
            }
        }
        let dir = config_dir();
        let written = old.as_deref() == Some(text.as_str()) || std::fs::create_dir_all(&dir).and_then(|_| crate::session::write_atomic(&dir.join(FILE), text.as_bytes())).is_ok();
        if written {
            self.saved = now;
        }
    }

    /// The registry's values: this PC's state, and the choices from before settings.toml.
    fn from_registry() -> Settings {
        let mut s = Settings::default();
        let Some(k) = Key::open(false) else { return s };
        let flag = |name: &str, def: bool| k.dword(name).map_or(def, |v| v != 0);
        if let Some(f) = k.string("lfFaceName").filter(|f| !f.is_empty()) {
            s.face = f;
        }
        s.point_size = k.dword("iPointSize").filter(|v| (10..=7200).contains(v)).unwrap_or(s.point_size);
        s.weight = k.dword("lfWeight").unwrap_or(s.weight);
        s.italic = flag("lfItalic", s.italic);
        s.charset = k.dword("lfCharSet").map_or(s.charset, |v| v as u8);
        s.wrap = flag("fWrap", s.wrap);
        s.status_bar = flag("StatusBar", s.status_bar);
        s.mode = match k.dword("fDarkMode") {
            None => s.mode,
            Some(0) => ModePref::Light,
            Some(_) => ModePref::Dark,
        };
        s.check_updates = flag("fCheckUpdates", s.check_updates);
        s.format_json = flag("fFormatJson", s.format_json);
        s.syntax = flag("fSyntaxColors", s.syntax);
        s.line_numbers = flag("fLineNumbers", s.line_numbers);
        s.match_case = flag("fMatchCase", s.match_case);
        s.wrap_around = flag("fWrapAround", s.wrap_around);
        s.search_up = flag("fReverse", s.search_up);
        s.search = k.string("searchString").unwrap_or_default();
        s.replace = k.string("replaceString").unwrap_or_default();
        if let (Some(x), Some(y), Some(dx), Some(dy)) =
            (k.dword("iWindowPosX"), k.dword("iWindowPosY"), k.dword("iWindowPosDX"), k.dword("iWindowPosDY"))
        {
            if dx > 100 && dy > 100 {
                s.window = Some((x, y, dx, dy));
            }
        }
        s.maximized = flag("fMaximized", false);
        for (i, name) in ["iMarginLeft", "iMarginTop", "iMarginRight", "iMarginBottom"].iter().enumerate() {
            if let Some(v) = k.dword(name) {
                s.margins[i] = v;
            }
        }
        s.folder_pane = flag("fFolderPane", s.folder_pane);
        s.folder_width = k.dword("iFolderPaneWidth").filter(|v| (100..=4000).contains(v)).unwrap_or(s.folder_width);
        s.folder_root = k.string("FolderRoot").filter(|r| !r.is_empty());
        s.folder_root_kind = root_kind(k.dword("fFolderRootChosen"));
        s.show_hidden = flag("fShowHidden", s.show_hidden);
        s.restore_session = flag("fRestoreSession", s.restore_session);
        s.md_split_permille = k.dword("iMdSplitRatio").filter(|v| (200..=800).contains(v)).unwrap_or(s.md_split_permille);
        s
    }

    /// Save everything: the choices to the file, this PC's state to the registry.
    pub fn save(&mut self) {
        self.save_choices();
        let Some(k) = Key::open(true) else { return };
        k.set_dword("fMatchCase", self.match_case as i32);
        k.set_dword("fWrapAround", self.wrap_around as i32);
        k.set_dword("fReverse", self.search_up as i32);
        k.set_string("searchString", &self.search);
        k.set_string("replaceString", &self.replace);
        if let Some((x, y, dx, dy)) = self.window {
            k.set_dword("iWindowPosX", x);
            k.set_dword("iWindowPosY", y);
            k.set_dword("iWindowPosDX", dx);
            k.set_dword("iWindowPosDY", dy);
        }
        k.set_dword("fMaximized", self.maximized as i32);
        for (i, name) in ["iMarginLeft", "iMarginTop", "iMarginRight", "iMarginBottom"].iter().enumerate() {
            k.set_dword(name, self.margins[i]);
        }
        k.set_dword("fFolderPane", self.folder_pane as i32);
        k.set_dword("iFolderPaneWidth", self.folder_width);
        k.set_string("FolderRoot", self.folder_root.as_deref().unwrap_or(""));
        k.set_dword("fFolderRootChosen", (self.folder_root_kind == RootKind::Chosen) as i32);
        k.set_dword("iMdSplitRatio", self.md_split_permille);
    }
}

// File › Recent files lives in the registry, not in Settings: every window is its
// own process, and each one saves Settings when it closes. Reading and writing
// the list at each change keeps the windows from undoing each other.

/// Recent files, most recent first.
pub fn recent() -> Vec<String> {
    Key::open(false).map(|k| k.multi_string("RecentFiles")).unwrap_or_default()
}

pub fn set_recent(list: &[String]) {
    if let Some(k) = Key::open(true) {
        k.set_multi_string("RecentFiles", &list[..list.len().min(RECENT_MAX)]);
    }
}

/// Put `path` at the top of the recent files.
pub fn add_recent(path: &str) {
    set_recent(&merge_recent(&[path.to_string()], &recent()));
}

pub fn remove_recent(path: &str) {
    let list: Vec<String> = recent().into_iter().filter(|p| !p.eq_ignore_ascii_case(path)).collect();
    set_recent(&list);
}

/// Notepad's recent files were imported (or the import was started once).
pub fn recent_imported() -> bool {
    Key::open(false).and_then(|k| k.dword("fRecentImported")).is_some_and(|v| v != 0)
}

pub fn set_recent_imported() {
    if let Some(k) = Key::open(true) {
        k.set_dword("fRecentImported", 1);
    }
}

/// `first`, then the entries of `then` that aren't already listed (paths compare
/// case-insensitively, like NTFS), cut to RECENT_MAX.
pub fn merge_recent(first: &[String], then: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in first.iter().chain(then) {
        if out.len() < RECENT_MAX && !out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
            out.push(p.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn merge_puts_first_on_top_and_drops_duplicates() {
        let got = merge_recent(&s(&[r"C:\b.txt"]), &s(&[r"C:\a.txt", r"c:\B.TXT", r"C:\c.txt"]));
        assert_eq!(got, s(&[r"C:\b.txt", r"C:\a.txt", r"C:\c.txt"]));
    }

    #[test]
    fn merge_keeps_at_most_recent_max() {
        let many: Vec<String> = (0..25).map(|i| format!(r"C:\{i}.txt")).collect();
        let got = merge_recent(&s(&[r"C:\new.txt"]), &many);
        assert_eq!(got.len(), RECENT_MAX);
        assert_eq!(got[0], r"C:\new.txt");
        assert_eq!(got[1], r"C:\0.txt");
    }

    #[test]
    fn choices_survive_a_round_trip_through_the_file() {
        let a = Settings { mode: ModePref::Light, dark_theme: "harbour".into(), face: "Cascadia Code".into(), point_size: 105, wrap: true, ..Default::default() };
        let text = a.prefs().iter().fold(String::new(), |t, p| conf::set(&t, p.0, p.1, &p.2));
        assert!(text.contains("size = 10.5"), "{text}");
        let mut b = Settings::default();
        b.set_prefs(&file_prefs(&text));
        assert_eq!(a.prefs(), b.prefs());
    }

    #[test]
    fn bad_values_in_the_file_change_nothing() {
        let mut s = Settings::default();
        s.set_prefs(&file_prefs("word_wrap = 3\nunknown = 1\n[appearance]\nmode = \"sepia\"\n[font]\nsize = 9999\nface = \"\"\ncharset = 300\n"));
        assert_eq!(s.prefs(), Settings::default().prefs());
    }

    #[test]
    fn a_root_with_no_saved_kind_is_automatic() {
        assert_eq!(root_kind(None), RootKind::Automatic);
        assert_eq!(root_kind(Some(0)), RootKind::Automatic);
        assert_eq!(root_kind(Some(1)), RootKind::Chosen);
        assert_eq!(Settings::default().folder_root_kind, RootKind::Automatic);
    }
}
