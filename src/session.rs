//! Session restore and unsaved buffer persistence (hot exit).
//!
//! Stores a versioned binary manifest (`session.bin`) and raw UTF-16 buffer
//! snapshots (`buf-<id>.u16`) under `%LOCALAPPDATA%\devDocs404\Notepad\session\` (or
//! `NOTEPAD_SESSION_DIR` for isolated tests). An exclusive OS file lock
//! (`session.lock`) ensures only the primary window owns session restore and
//! autosave when multiple windows run concurrently.

use crate::wide;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, MoveFileExW, FILE_ATTRIBUTE_NORMAL, MOVEFILE_REPLACE_EXISTING, OPEN_ALWAYS,
};

/// Skip background buffer persistence above 64 MiB (32M UTF-16 units).
pub const MAX_BUFFER_CHARS: usize = 32 * 1024 * 1024;

const MAGIC: [u8; 4] = *b"RNPS";
const VERSION: u32 = 1;
const MAX_TABS: usize = 4096;
const MAX_PATH_BYTES: usize = 65536;

/// Metadata for a single tab stored in `session.bin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub buf_id: u64,
    pub path: Option<String>,
    pub has_buffer: bool,
    pub modified: bool,
    pub encoding: u8,
    pub sel_start: u32,
    pub sel_end: u32,
    pub first_visible_line: i32,
    pub zoom: i32,
    pub preview_open: bool,
    pub split_preview: bool,
    /// `(secs_since_unix_epoch, subsec_nanos, byte_len)`
    pub disk_stamp: Option<(u64, u32, u64)>,
}

/// Complete session manifest stored in `session.bin`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub active_tab: usize,
    pub next_buf_id: u64,
    pub tabs: Vec<TabEntry>,
}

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
    if let Ok(dir) = std::env::var("NOTEPAD_SESSION_DIR").or_else(|_| std::env::var("RENOTEPAD_SESSION_DIR")) {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if std::env::var("NOTEPAD_KEY")
        .or_else(|_| std::env::var("RENOTEPAD_KEY"))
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

/// Converts a file timestamp pair into a serializable `(secs, nanos, len)` tuple.
pub fn stamp_to_raw(stamp: Option<(SystemTime, u64)>) -> Option<(u64, u32, u64)> {
    let (time, len) = stamp?;
    let dur = time.duration_since(UNIX_EPOCH).ok()?;
    Some((dur.as_secs(), dur.subsec_nanos(), len))
}

/// Reconstructs a `SystemTime` stamp from a serialized `(secs, nanos, len)` tuple.
pub fn stamp_from_raw(raw: Option<(u64, u32, u64)>) -> Option<(SystemTime, u64)> {
    let (secs, nanos, len) = raw?;
    let time = UNIX_EPOCH.checked_add(Duration::new(secs, nanos))?;
    Some((time, len))
}

/// Returns the path of the UTF-16 snapshot file for `id`.
pub fn buffer_path(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("buf-{id}.u16"))
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("session.bin")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        if let Err(e) = f.write_all(bytes).and_then(|()| f.flush()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    let src = wide(&tmp.to_string_lossy());
    let dst = wide(&path.to_string_lossy());
    if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) } == 0 {
        let err = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Writes a UTF-16 buffer snapshot atomically as little-endian code units.
pub fn save_buffer(dir: &Path, id: u64, text: &[u16]) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(text.len() * 2);
    for &u in text {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    write_atomic(&buffer_path(dir, id), &bytes)
}

/// Loads a UTF-16 buffer snapshot, returning `None` if missing or malformed.
pub fn load_buffer(dir: &Path, id: u64) -> Option<Vec<u16>> {
    let bytes = std::fs::read(buffer_path(dir, id)).ok()?;
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[lo, hi] in bytes.as_chunks::<2>().0 {
        out.push(u16::from_le_bytes([lo, hi]));
    }
    Some(out)
}

/// Deletes the UTF-16 snapshot for `id` if present.
pub fn remove_buffer(dir: &Path, id: u64) {
    let _ = std::fs::remove_file(buffer_path(dir, id));
}

/// Encodes `session` into the versioned binary manifest format.
pub fn encode(session: &Session) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + session.tabs.len() * 64);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(session.active_tab as u32).to_le_bytes());
    out.extend_from_slice(&session.next_buf_id.to_le_bytes());
    out.extend_from_slice(&(session.tabs.len() as u32).to_le_bytes());
    for tab in &session.tabs {
        out.extend_from_slice(&tab.buf_id.to_le_bytes());
        let flags = (tab.has_buffer as u8)
            | ((tab.modified as u8) << 1)
            | ((tab.preview_open as u8) << 2)
            | ((tab.disk_stamp.is_some() as u8) << 3)
            | ((tab.split_preview as u8) << 4);
        out.push(flags);
        out.push(tab.encoding);
        out.extend_from_slice(&tab.sel_start.to_le_bytes());
        out.extend_from_slice(&tab.sel_end.to_le_bytes());
        out.extend_from_slice(&tab.first_visible_line.to_le_bytes());
        out.extend_from_slice(&tab.zoom.to_le_bytes());
        if let Some((secs, nanos, len)) = tab.disk_stamp {
            out.extend_from_slice(&secs.to_le_bytes());
            out.extend_from_slice(&nanos.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
        }
        match &tab.path {
            Some(p) => {
                let pb = p.as_bytes();
                let n = pb.len().min(u32::MAX as usize) as u32;
                out.extend_from_slice(&n.to_le_bytes());
                out.extend_from_slice(&pb[..n as usize]);
            }
            None => out.extend_from_slice(&0u32.to_le_bytes()),
        }
    }
    out
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.data.len() {
            return None;
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }

    fn i32(&mut self) -> Option<i32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(i32::from_le_bytes(b))
    }

    fn u64(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(b))
    }
}

/// Decodes a binary session manifest, returning `None` if truncated or invalid.
pub fn decode(data: &[u8]) -> Option<Session> {
    let mut r = Reader { data, pos: 0 };
    if r.take(4)? != MAGIC {
        return None;
    }
    if r.u32()? != VERSION {
        return None;
    }
    let active_tab = r.u32()? as usize;
    let next_buf_id = r.u64()?;
    let count = r.u32()? as usize;
    if count > MAX_TABS {
        return None;
    }
    let mut tabs = Vec::with_capacity(count);
    for _ in 0..count {
        let buf_id = r.u64()?;
        let flags = r.u8()?;
        let encoding = r.u8()?;
        let sel_start = r.u32()?;
        let sel_end = r.u32()?;
        let first_visible_line = r.i32()?;
        let zoom = r.i32()?;
        let disk_stamp = if (flags & 0x08) != 0 {
            Some((r.u64()?, r.u32()?, r.u64()?))
        } else {
            None
        };
        let path_len = r.u32()? as usize;
        if path_len > MAX_PATH_BYTES {
            return None;
        }
        let path = if path_len == 0 {
            None
        } else {
            let bytes = r.take(path_len)?;
            Some(String::from_utf8(bytes.to_vec()).ok()?)
        };
        tabs.push(TabEntry {
            buf_id,
            path,
            has_buffer: (flags & 0x01) != 0,
            modified: (flags & 0x02) != 0,
            preview_open: (flags & 0x04) != 0,
            split_preview: (flags & 0x10) != 0,
            encoding,
            sel_start,
            sel_end,
            first_visible_line,
            zoom,
            disk_stamp,
        });
    }
    Some(Session {
        active_tab,
        next_buf_id,
        tabs,
    })
}

/// Atomically writes `session` to `<dir>\session.bin`.
pub fn save_manifest(dir: &Path, session: &Session) -> std::io::Result<()> {
    write_atomic(&manifest_path(dir), &encode(session))
}

/// Loads and validates `<dir>\session.bin`.
pub fn load_manifest(dir: &Path) -> Option<Session> {
    let bytes = std::fs::read(manifest_path(dir)).ok()?;
    decode(&bytes)
}

fn parse_buf_id(name: &str) -> Option<u64> {
    let mid = name.strip_prefix("buf-")?.strip_suffix(".u16")?;
    mid.parse().ok()
}

/// Removes any `buf-<id>.u16` files in `dir` whose ID is not in `keep_ids`.
pub fn cleanup_orphans(dir: &Path, keep_ids: &[u64]) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(id) = parse_buf_id(&name) {
            if !keep_ids.contains(&id) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Removes `session.bin` and all buffer snapshots from `dir`, leaving `session.lock` intact.
pub fn clear_session(dir: &Path) {
    let _ = std::fs::remove_file(manifest_path(dir));
    let _ = std::fs::remove_file(dir.join("session.bin.tmp"));
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("buf-") && (name.ends_with(".u16") || name.ends_with(".u16.tmp")) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("renotepad-session-{tag}-{}-{n}", std::process::id()));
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
    fn manifest_roundtrip_preserves_all_fields() {
        let dir = TempDir::new("manifest");
        let sess = Session {
            active_tab: 1,
            next_buf_id: 42,
            tabs: vec![
                TabEntry {
                    buf_id: 3,
                    path: None,
                    has_buffer: true,
                    modified: true,
                    encoding: 4,
                    sel_start: 10,
                    sel_end: 25,
                    first_visible_line: 4,
                    zoom: 120,
                    preview_open: false,
                    split_preview: true,
                    disk_stamp: None,
                },
                TabEntry {
                    buf_id: 7,
                    path: Some(r"C:\Users\demo\notes — café.md".into()),
                    has_buffer: true,
                    modified: true,
                    encoding: 3,
                    sel_start: 0,
                    sel_end: 0,
                    first_visible_line: 18,
                    zoom: 100,
                    preview_open: true,
                    split_preview: false,
                    disk_stamp: Some((1_700_000_123, 456_789_000, 9876)),
                },
                TabEntry {
                    buf_id: 9,
                    path: Some(r"D:\data\clean.json".into()),
                    has_buffer: false,
                    modified: false,
                    encoding: 4,
                    sel_start: 5,
                    sel_end: 5,
                    first_visible_line: 0,
                    zoom: 90,
                    preview_open: false,
                    split_preview: false,
                    disk_stamp: Some((1_650_000_000, 0, 128)),
                },
            ],
        };
        save_manifest(&dir.0, &sess).unwrap();
        let loaded = load_manifest(&dir.0).expect("manifest loads");
        assert_eq!(loaded, sess);
    }

    #[test]
    fn corrupt_or_truncated_manifest_returns_none() {
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(b"BAD!"), None);
        let mut valid = encode(&Session {
            active_tab: 0,
            next_buf_id: 2,
            tabs: vec![TabEntry {
                buf_id: 1,
                path: Some("a.txt".into()),
                has_buffer: false,
                modified: false,
                encoding: 4,
                sel_start: 0,
                sel_end: 0,
                first_visible_line: 0,
                zoom: 100,
                preview_open: false,
                split_preview: false,
                disk_stamp: None,
            }],
        });
        // Wrong version
        let mut bad_ver = valid.clone();
        bad_ver[4] = 99;
        assert_eq!(decode(&bad_ver), None);
        // Truncated at every prefix
        for len in 0..valid.len() {
            assert_eq!(decode(&valid[..len]), None, "len={len}");
        }
        // Absurd path length
        let n = valid.len();
        valid[n - 9..n - 5].copy_from_slice(&(1_000_000u32).to_le_bytes());
        assert_eq!(decode(&valid), None);
    }

    #[test]
    fn buffer_roundtrip_preserves_mixed_eol_and_unicode() {
        let dir = TempDir::new("buf");
        let text: Vec<u16> = "Line1\r\nLine2\nLine3\rCafé 🚀\r\n".encode_utf16().collect();
        save_buffer(&dir.0, 12, &text).unwrap();
        assert_eq!(load_buffer(&dir.0, 12), Some(text));

        // Empty buffer roundtrip
        save_buffer(&dir.0, 13, &[]).unwrap();
        assert_eq!(load_buffer(&dir.0, 13), Some(Vec::new()));

        remove_buffer(&dir.0, 12);
        assert_eq!(load_buffer(&dir.0, 12), None);
    }

    #[test]
    fn cleanup_orphans_and_clear_session() {
        let dir = TempDir::new("cleanup");
        save_buffer(&dir.0, 1, &[65]).unwrap();
        save_buffer(&dir.0, 2, &[66]).unwrap();
        save_buffer(&dir.0, 3, &[67]).unwrap();
        save_manifest(&dir.0, &Session::default()).unwrap();

        cleanup_orphans(&dir.0, &[2]);
        assert!(!buffer_path(&dir.0, 1).exists());
        assert!(buffer_path(&dir.0, 2).exists());
        assert!(!buffer_path(&dir.0, 3).exists());
        assert!(manifest_path(&dir.0).exists());

        clear_session(&dir.0);
        assert!(!buffer_path(&dir.0, 2).exists());
        assert!(!manifest_path(&dir.0).exists());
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
