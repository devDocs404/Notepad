//! The first start after an update takes over the tabs, settings and recent
//! files of the classic Windows app and of the preview. It only reads there,
//! so going back to an older version loses nothing.

use np_core::session::{self, Session};
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use suite_platform::lock;

/// Settings, keys, themes and state, once: until this app has a `state.toml`.
/// The classic app kept its settings.toml and themes in the same folder.
pub fn settings(config: &Path, preview: &Path) -> Result<()> {
    if config.join("state.toml").exists() {
        return Ok(());
    }
    std::fs::create_dir_all(config.join("themes"))?;
    #[cfg(windows)]
    if let Some(k) = classic::Key::open() {
        k.take(config)?;
    }
    let copy = |name: &Path| -> Result<()> {
        let (from, to) = (preview.join(name), config.join(name));
        if from.is_file() && !to.exists() {
            std::fs::copy(from, to)?;
        }
        Ok(())
    };
    for t in std::fs::read_dir(preview.join("themes")).into_iter().flatten().flatten() {
        copy(&Path::new("themes").join(t.file_name()))?;
    }
    for f in ["settings.toml", "keys.toml", "state.toml"] {
        copy(Path::new(f))?;
    }
    Ok(())
}

/// Adds the tabs of the session in `from` to the one in `to`, once. `classic`:
/// it is of the classic app. Ok(false): that app still runs, so try again at the next start.
pub fn tabs(from: &Path, to: &Path, classic: bool) -> Result<bool> {
    let done = to.join(if classic { "from-classic" } else { "from-preview" });
    if done.exists() {
        return Ok(true);
    }
    if from.join("session.bin").exists() {
        let Some(_lock) = lock::take(&from.join(if classic { "session.lock" } else { "lock" })) else { return Ok(false) };
        let old = session::load_manifest(from).ok_or_else(|| Error::from(ErrorKind::InvalidData))?;
        let mut new = session::load_manifest(to).unwrap_or(Session { next_buf_id: 1, ..Session::default() });
        let empty = new.tabs.is_empty();
        for (i, mut t) in old.tabs.into_iter().enumerate() {
            let id = new.next_buf_id;
            if t.has_buffer {
                match std::fs::copy(session::buffer_path(from, t.buf_id), session::buffer_path(to, id)) {
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => (t.has_buffer, t.modified) = (false, false),
                    Err(e) => return Err(e),
                }
            }
            if !t.has_buffer && (t.path.is_none() || new.tabs.iter().any(|n| n.path == t.path)) {
                continue;
            }
            t.buf_id = id;
            new.next_buf_id += 1;
            if classic {
                // A line there, a share of the text here: `restore_session` knows a line by its minus.
                t.first_visible_line = -t.first_visible_line.max(0);
            }
            if empty && i == old.active_tab {
                new.active_tab = new.tabs.len();
            }
            new.tabs.push(t);
        }
        session::save_manifest(to, &new)?;
    }
    std::fs::create_dir_all(to)?;
    std::fs::write(done, "")?;
    Ok(true)
}

/// The classic app's registry key: this computer's state, and before 0.17 the settings too.
#[cfg(windows)]
mod classic {
    use crate::settings::{Settings, State};
    use np_core::session::write_atomic;
    use std::path::Path;
    use windows_sys::Win32::System::Registry::*;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

    pub struct Key(HKEY);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    impl Key {
        /// None when there is none. With SUITE_CONFIG_DIR (tests, portable use) only the key that NOTEPAD_KEY names.
        pub fn open() -> Option<Key> {
            let path = match std::env::var("NOTEPAD_KEY") {
                Ok(k) if !k.trim().is_empty() => k,
                _ if std::env::var_os("SUITE_CONFIG_DIR").is_some_and(|d| !d.is_empty()) => return None,
                _ => r"Software\devDocs404\Notepad".into(),
            };
            let mut key: HKEY = std::ptr::null_mut();
            (unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(&path).as_ptr(), 0, KEY_READ, &mut key) } == 0).then_some(Key(key))
        }

        fn bytes(&self, name: &str, kind: REG_VALUE_TYPE) -> Option<Vec<u8>> {
            let n = wide(name);
            let (mut size, mut ty) = (0, 0);
            let mut get = |to: *mut u8, size: &mut u32| unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, to, size) };
            if get(std::ptr::null_mut(), &mut size) != 0 {
                return None;
            }
            let mut buf = vec![0; size as usize];
            let ok = get(buf.as_mut_ptr(), &mut size) == 0;
            buf.truncate(size as usize);
            (ok && ty == kind).then_some(buf)
        }

        fn number(&self, name: &str) -> Option<i32> {
            Some(i32::from_le_bytes(self.bytes(name, REG_DWORD)?.try_into().ok()?))
        }

        fn texts(&self, name: &str, kind: REG_VALUE_TYPE) -> Vec<String> {
            let units: Vec<u16> = self.bytes(name, kind).unwrap_or_default().as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            units.split(|u| *u == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
        }

        /// Writes the files that are not there yet.
        pub fn take(&self, config: &Path) -> std::io::Result<()> {
            let on = |name: &str, to: &mut bool| {
                if let Some(v) = self.number(name) {
                    *to = v != 0;
                }
            };
            // The installer makes the key too. Only the app itself writes this value.
            if self.number("fWrap").is_some() && !config.join("settings.toml").exists() {
                let mut s = Settings::default();
                for (name, to) in [
                    ("fWrap", &mut s.wrap),
                    ("StatusBar", &mut s.status_bar),
                    ("fLineNumbers", &mut s.line_numbers),
                    ("fSyntaxColors", &mut s.syntax),
                    ("fFormatJson", &mut s.format_json),
                    ("fShowHidden", &mut s.show_hidden),
                    ("fRestoreSession", &mut s.restore),
                    ("fCheckUpdates", &mut s.check_updates),
                ] {
                    on(name, to);
                }
                if let Some(dark) = self.number("fDarkMode") {
                    s.mode = if dark != 0 { "dark" } else { "light" }.into();
                }
                if let Some(f) = self.texts("lfFaceName", REG_SZ).pop() {
                    s.face = f;
                }
                if let Some(n) = self.number("iPointSize") {
                    s.size = (n as f64 / 10.0).clamp(5.0, 72.0);
                }
                s.save(&Settings::default(), &config.join("settings.toml"))?;
            }
            let mut s = State::default();
            on("fMaximized", &mut s.maximized);
            on("fFolderPane", &mut s.pane);
            on("fMatchCase", &mut s.match_case);
            if let (Some(w), Some(h)) = (self.number("iWindowPosDX"), self.number("iWindowPosDY")) {
                let scale = unsafe { GetDpiForSystem() } as f64 / 96.0;
                s.window = ((w as f64 / scale).max(360.0), (h as f64 / scale).max(240.0));
            }
            if let Some(w) = self.number("iFolderPaneWidth") {
                s.pane_width = w.clamp(140, 2000) as f32;
            }
            if let Some(n) = self.number("iMdSplitRatio") {
                s.split = (n as f32 / 1000.0).clamp(0.2, 0.8);
            }
            if self.number("fFolderRootChosen") == Some(1) {
                s.folder = self.texts("FolderRoot", REG_SZ).pop().map(Into::into);
            }
            s.recent = self.texts("RecentFiles", REG_MULTI_SZ).into_iter().map(Into::into).collect();
            if s != State::default() {
                write_atomic(&config.join("state.toml"), s.render().as_bytes())?;
            }
            Ok(())
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }
}
