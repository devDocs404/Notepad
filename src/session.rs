//! Where sessions live on Windows, and which window owns them. The files
//! themselves are np-core's: `%LOCALAPPDATA%\devDocs404\Notepad\session\`, or
//! `NOTEPAD_SESSION_DIR` for isolated tests.

use crate::wide;
pub use np_core::session::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_ALWAYS};

/// Exclusive OS lock held by the primary window for session ownership.
pub struct SessionLock(HANDLE);

impl SessionLock {
    /// Tries to acquire an exclusive lock on `<dir>\session.lock`.
    /// Returns `None` if another Notepad process already holds the lock.
    pub fn try_acquire(dir: &Path) -> Option<Self> {
        std::fs::create_dir_all(dir).ok()?;
        let lock_path = wide(&dir.join("session.lock").to_string_lossy());
        let handle = unsafe {
            CreateFileW(
                lock_path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(SessionLock(handle))
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Resolves the directory where session manifests and buffer backups live.
pub fn session_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("NOTEPAD_SESSION_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if std::env::var("NOTEPAD_KEY")
        .is_ok_and(|k| !k.trim().is_empty())
    {
        return std::env::temp_dir().join("Notepad-session-test");
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("devDocs404").join("Notepad").join("session");
        }
    }
    std::env::temp_dir().join("devDocs404").join("Notepad").join("session")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("notepad-session-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn session_lock_is_exclusive_until_dropped() {
        let dir = TempDir::new("lock");
        let lock1 = SessionLock::try_acquire(&dir.0).expect("first lock succeeds");
        assert!(SessionLock::try_acquire(&dir.0).is_none(), "second lock blocked");
        drop(lock1);
        assert!(SessionLock::try_acquire(&dir.0).is_some(), "lock available after drop");
    }
}
