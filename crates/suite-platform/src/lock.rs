//! One owner per folder.

use std::fs::{File, OpenOptions};
use std::path::Path;

/// Held until it is dropped or the process ends, however that happens.
pub struct Lock(#[allow(dead_code)] File);

/// `path` is the lock file, or a folder to lock (a file `lock` in it). None when another process or
/// `Lock` has it, or the file can't be made. The empty file stays behind; it means nothing by itself.
pub fn take(path: &Path) -> Option<Lock> {
    let path = if path.is_dir() { path.join("lock") } else { path.to_path_buf() };
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    file.try_lock().ok()?;
    Some(Lock(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_owner() {
        let dir = std::env::temp_dir().join(format!("suite-lock-{}", std::process::id()));
        let first = take(&dir.join("lock")).expect("free");
        assert!(take(&dir).is_none(), "the folder and its lock file are the same lock");
        drop(first);
        drop(take(&dir).expect("free again"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
