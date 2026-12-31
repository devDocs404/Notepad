//! What each system does its own way, behind the same functions. Knows no app.

use std::path::{Path, PathBuf};

pub mod dialog;
pub mod lock;
#[cfg(target_os = "macos")]
pub mod macos;
mod print;
pub mod spell;
mod update;

#[cfg(unix)]
#[path = "unix.rs"]
mod sys;
#[cfg(windows)]
#[path = "windows.rs"]
mod sys;

pub use dialog::Parent;
pub use print::{print, Print};
#[cfg(windows)]
pub use sys::{add_recent, carry, give, hand_over, leave, on_end_session, on_handed_over, on_join, others, over, raise, set_app_id, EndSession, Join};
pub use update::{is_newer, latest_release};

/// Where settings go. The folder may not exist yet.
/// The environment variable SUITE_CONFIG_DIR replaces its parent (tests, portable use).
pub fn config_dir(app: &str) -> PathBuf {
    in_parent(app, sys::config_parent)
}

/// Where this computer's own state goes, such as sessions. Same override as `config_dir`.
pub fn data_dir(app: &str) -> PathBuf {
    in_parent(app, sys::data_parent)
}

fn in_parent(app: &str, parent: fn() -> PathBuf) -> PathBuf {
    let parent = std::env::var_os("SUITE_CONFIG_DIR").filter(|d| !d.is_empty()).map_or_else(parent, PathBuf::from);
    // The custom for folders on Linux.
    parent.join(if cfg!(all(unix, not(target_os = "macos"))) { app.to_lowercase() } else { app.to_string() })
}

/// The clipboard's text. Opened on first use, as that takes a while on Linux.
///
/// On Linux the text belongs to the app that copied it. Drop this value before the process ends
/// (`std::process::exit` doesn't): that hands the text to the desktop's clipboard manager.
#[derive(Default)]
pub struct SystemClipboard(Option<arboard::Clipboard>);

impl SystemClipboard {
    pub fn new() -> Self {
        Self(None)
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Option<T> {
        if self.0.is_none() {
            self.0 = arboard::Clipboard::new().ok();
        }
        let r = f(self.0.as_mut()?);
        // It has no text, or another app holds it: fine. Anything else may be a lost connection: open it anew next time.
        if matches!(r, Err(arboard::Error::Unknown { .. })) {
            self.0 = None;
        }
        r.ok()
    }

    /// None when there is no text in it.
    pub fn get(&mut self) -> Option<String> {
        self.with(|c| c.get_text())
    }

    pub fn set(&mut self, text: String) {
        self.with(|c| c.set_text(text));
    }
}

/// Opens a file or folder, or an http(s) or file URL, in its default app. Never through a shell.
/// A program is started, so ask first about files that a document links to.
pub fn open_external(target: &str) -> std::io::Result<()> {
    let is = |scheme: &str| target.get(..scheme.len()).is_some_and(|t| t.eq_ignore_ascii_case(scheme));
    if is("http://") || is("https://") || is("file://") {
        if target.contains(|c: char| c.is_control() || c == '"') {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Not a valid address."));
        }
        return sys::open(target.as_ref());
    }
    // Absolute, so that a name such as "-x" or "mailto:a" can only be a file.
    let path = std::path::absolute(target)?;
    path.metadata()?;
    sys::open(path.as_os_str())
}

/// Shows a file selected in Explorer, Finder or the file manager.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    let path = std::path::absolute(path)?;
    path.symlink_metadata()?;
    sys::reveal(&path)
}

/// Moves a file or folder to the recycle bin. An error when there is none for it: it is never deleted for good.
pub fn trash(path: &Path) -> std::io::Result<()> {
    let path = std::path::absolute(path)?;
    path.symlink_metadata()?;
    sys::trash(&path)
}

/// Moves the finished copy `new` over the existing `target` in one step. The target keeps its rights, and
/// a link keeps pointing at it. On an error both files stay as they are.
pub fn replace_file(new: &Path, target: &Path) -> std::io::Result<()> {
    sys::replace_file(new, target)
}

/// Year, month, day, hour and minute on the user's clock.
pub fn local_time() -> (u16, u8, u8, u8, u8) {
    sys::local_time()
}

/// Time and date as F5 inserts them: the user's own format on Windows, `15:04 2026-12-31` elsewhere.
pub fn time_date_text() -> String {
    sys::time_date_text()
}

/// Does the user want no animations? Ask once at the start: on Linux it runs a program.
pub fn reduced_motion() -> bool {
    sys::reduced_motion()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_follow_the_override() {
        // The only test that reads or sets this variable.
        std::env::remove_var("SUITE_CONFIG_DIR");
        assert!(config_dir("My App").is_absolute());
        assert!(data_dir("My App").is_absolute());
        let dir = std::env::temp_dir();
        std::env::set_var("SUITE_CONFIG_DIR", &dir);
        assert_eq!(config_dir("My App").parent(), Some(dir.as_path()));
        assert_eq!(config_dir("My App"), data_dir("My App"));
    }

    #[test]
    fn opens_only_files_and_web_addresses() {
        for bad in ["", "calc.exe", "mailto:a@example.com", "ms-settings:about", "--help", "https://a\"b", "http://a\nb"] {
            assert!(open_external(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn time_and_date() {
        let (y, m, d, h, min) = local_time();
        assert!(y > 2024 && (1..=12).contains(&m) && (1..=31).contains(&d) && h < 24 && min < 60);
        let t = time_date_text();
        assert!(t.contains(' ') && t.contains(&format!("{:02}", y % 100)), "{t}");
    }

    #[test]
    fn replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("suite-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (new, target) = (dir.join("new"), dir.join("ü.txt"));
        std::fs::write(&new, "new").unwrap();
        assert!(replace_file(&new, &target).is_err(), "there is nothing to replace");
        std::fs::write(&target, "old").unwrap();
        replace_file(&new, &target).unwrap();
        assert!(!new.exists());
        assert!(replace_file(&new, &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Uses the real recycle bin: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn trash_a_file() {
        let f = std::env::temp_dir().join(format!("suite platform ü {}.txt", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        trash(&f).unwrap();
        assert!(!f.exists());
        assert!(trash(&f).is_err());
    }
}
