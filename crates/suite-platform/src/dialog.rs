//! The system's file dialogs. Each blocks until the user is done; on macOS call them on the main thread.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::path::{Path, PathBuf};

/// The window that a dialog belongs to, such as one of winit.
pub trait Parent: HasWindowHandle + HasDisplayHandle {}
impl<T: HasWindowHandle + HasDisplayHandle> Parent for T {}

fn new(title: &str, parent: Option<&dyn Parent>, dir: Option<&Path>) -> rfd::FileDialog {
    let mut d = rfd::FileDialog::new().set_title(title);
    if let Some(p) = parent {
        d = d.set_parent(&p);
    }
    match dir {
        Some(dir) => d.set_directory(dir),
        None => d,
    }
}

/// Empty: cancelled.
pub fn open(parent: Option<&dyn Parent>, dir: Option<&Path>, many: bool) -> Vec<PathBuf> {
    let d = new("Open", parent, dir);
    if many {
        d.pick_files().unwrap_or_default()
    } else {
        d.pick_file().into_iter().collect()
    }
}

/// `name` is what the name field starts with. The system asks before a file is replaced.
pub fn save(parent: Option<&dyn Parent>, dir: Option<&Path>, name: &str) -> Option<PathBuf> {
    new("Save As", parent, dir).set_file_name(name).save_file()
}

pub fn folder(parent: Option<&dyn Parent>, dir: Option<&Path>) -> Option<PathBuf> {
    new("Open Folder", parent, dir).pick_folder()
}
