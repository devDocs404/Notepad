//! The user's themes: files in `themes\` beside settings.toml, the two built-in
//! ones, and a watcher that tells the window when any of them changes.
//! crates/suite-theme reads the files; theme.rs turns the result into colors.

use crate::settings;
use crate::wide;
use std::path::PathBuf;
use suite_theme::{App, Mode, Theme, DARK_ID, LIGHT_ID};
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the main window when settings.toml or a theme file changed.
pub const WM_THEME_FILES: u32 = WM_APP + 14;
/// A theme is a page of text; anything bigger is some other file.
const MAX_BYTES: u64 = 256 * 1024;

pub fn dir() -> PathBuf {
    settings::config_dir().join("themes")
}

pub fn path(id: &str) -> PathBuf {
    dir().join(format!("{id}.toml"))
}

pub fn is_builtin(id: &str) -> bool {
    id == DARK_ID || id == LIGHT_ID
}

/// An id comes from settings.toml, which may be shared: never a path.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\', ':']) && id != ".."
}

/// The theme `id`, or the built-in one for `mode` when it cannot be read, and
/// what is wrong with it, ready to show.
pub fn load(id: &str, mode: Mode) -> (Theme, Option<String>) {
    let fallback = || Theme::builtin(App::Notepad, mode);
    match id {
        DARK_ID => return (Theme::builtin(App::Notepad, Mode::Dark), None),
        LIGHT_ID => return (Theme::builtin(App::Notepad, Mode::Light), None),
        _ if !valid_id(id) => return (fallback(), Some(format!("Theme \"{id}\" is not a file name"))),
        _ => {}
    }
    let p = path(id);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_BYTES) {
        return (fallback(), Some(format!("Theme {id} is too big to be a theme file")));
    }
    match std::fs::read(&p) {
        Ok(bytes) => {
            let (theme, problems) = Theme::parse(App::Notepad, id, &String::from_utf8_lossy(&bytes));
            let more = if problems.len() > 1 { format!(" (+{} more)", problems.len() - 1) } else { String::new() };
            (theme, problems.first().map(|p| format!("{id}.toml {p}{more}")))
        }
        Err(_) => (fallback(), Some(format!("Couldn't open the theme {id}"))),
    }
}

pub struct Choice {
    pub id: String,
    pub name: String,
    pub mode: Mode,
}

/// The built-in themes, then the user's by name, at most `max` in all.
pub fn list(max: usize) -> Vec<Choice> {
    let choice = |id: &str| {
        let t = load(id, Mode::Dark).0;
        Choice { id: id.to_string(), name: t.name, mode: t.mode }
    };
    let mut files: Vec<Choice> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(str::to_string))
        .filter(|id| !is_builtin(id))
        .take(max)
        .map(|id| choice(&id))
        .collect();
    files.sort_by_key(|c| c.name.to_lowercase());
    let mut all = vec![choice(DARK_ID), choice(LIGHT_ID)];
    all.extend(files);
    all.truncate(max);
    all
}

/// Write `theme` as a new file for the user to change. Its id.
pub fn create_from(theme: &Theme) -> std::io::Result<String> {
    use std::io::Write;
    std::fs::create_dir_all(dir())?;
    let mut n = 1;
    loop {
        let (id, name) = if n == 1 { ("my-theme".to_string(), "My theme".to_string()) } else { (format!("my-theme-{n}"), format!("My theme {n}")) };
        // create_new: never over a file that is there.
        match std::fs::File::create_new(path(&id)) {
            Ok(mut f) => return f.write_all(theme.to_file(&name).as_bytes()).map(|_| id),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Post WM_THEME_FILES to `hwnd` when something changes in the settings folder.
/// The thread sleeps in the kernel between changes, so it costs nothing.
pub fn watch(hwnd: HWND) {
    let hwnd = hwnd as usize;
    std::thread::spawn(move || unsafe {
        let dir = settings::config_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return; // no live updates; a restart still picks changes up
        }
        let w = wide(&dir.to_string_lossy());
        let h = FindFirstChangeNotificationW(w.as_ptr(), 1, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE);
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        while WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 {
            // Re-armed first, so a change during the pause is not lost. The pause
            // lets an editor finish: a save is often several writes.
            let armed = FindNextChangeNotification(h) != 0;
            std::thread::sleep(std::time::Duration::from_millis(60));
            if PostMessageW(hwnd as HWND, WM_THEME_FILES, 0, 0) == 0 || !armed {
                break; // the window is gone
            }
        }
        FindCloseChangeNotification(h);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_never_a_path() {
        for id in ["", "..", r"..\x", "a/b", "C:x"] {
            let (t, problem) = load(id, Mode::Light);
            assert_eq!(t.mode, Mode::Light, "{id}");
            assert!(problem.is_some(), "{id}");
        }
    }

    #[test]
    fn a_missing_theme_falls_back_to_the_mode_it_was_for() {
        let (t, problem) = load("no-such-theme-7f3a", Mode::Light);
        assert_eq!(t, Theme::builtin(App::Notepad, Mode::Light));
        assert!(problem.unwrap().contains("no-such-theme-7f3a"));
    }
}
