//! macOS and Linux. Small jobs go to the programs that every desktop has, with the arguments as they are: no shell.

use std::ffi::OsStr;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn home() -> PathBuf {
    std::env::home_dir().filter(|h| h.is_absolute()).unwrap_or_else(std::env::temp_dir)
}

/// Runs a program to its end.
fn run(cmd: &mut Command) -> Result<String> {
    let out = cmd.stdin(Stdio::null()).output()?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(Error::other(if why.is_empty() { format!("{} failed.", cmd.get_program().display()) } else { why }))
}

pub fn replace_file(new: &Path, target: &Path) -> Result<()> {
    // The file itself, not a link to it.
    let target = target.canonicalize()?;
    std::fs::set_permissions(new, target.metadata()?.permissions())?;
    std::fs::rename(new, target)
}

fn now() -> libc::tm {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = libc::time(std::ptr::null_mut());
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

pub fn local_time() -> (u16, u8, u8, u8, u8) {
    let t = now();
    ((t.tm_year + 1900) as u16, (t.tm_mon + 1) as u8, t.tm_mday as u8, t.tm_hour as u8, t.tm_min as u8)
}

pub fn time_date_text() -> String {
    let (y, m, d, h, min) = local_time();
    format!("{h:02}:{min:02} {y}-{m:02}-{d:02}")
}

/// Status and body. `curl` is part of macOS and of nearly every Linux desktop.
pub fn https_get(host: &str, path: &str, agent: &str) -> std::result::Result<(u32, String), String> {
    let mut curl = Command::new("curl");
    curl.args(["--silent", "--show-error", "--proto", "=https", "--connect-timeout", "10", "--max-time", "30", "--max-filesize", "4194304"]);
    curl.args(["--write-out", "\n%{http_code}", "--user-agent", agent, "--header", "Accept: application/vnd.github+json"]);
    let out = run(curl.arg(format!("https://{host}{path}"))).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "The update check needs the program curl.".to_string(),
        _ => e.to_string(),
    })?;
    let (body, status) = out.rsplit_once('\n').ok_or("The reply was empty.")?;
    Ok((status.parse().map_err(|_| "The reply was not understood.")?, body.to_string()))
}

/// Opens what was printed in the system's viewer, whose Print command does the rest.
pub fn print(_: Option<&dyn crate::Parent>, p: &crate::Print) -> std::result::Result<bool, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    // Only this user may read it, and it is never an existing file: the folder may be open to all users.
    let name: String = p.title.chars().map(|c| if c == '/' || c.is_control() { '-' } else { c }).take(60).collect();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("{} {nanos:x}.pdf", name.trim_start_matches(['.', '-'])));
    let pdf = crate::print::pdf(p, paper())?;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
    file.write_all(&pdf).map_err(|e| e.to_string())?;
    open(path.as_os_str()).map_err(|e| format!("The PDF viewer did not open: {e}"))?;
    Ok(true)
}

/// Letter or A4, in points.
fn paper() -> [f32; 2] {
    let var = |n| std::env::var(n).ok().filter(|v| !v.is_empty());
    let locale = var("LC_ALL").or_else(|| var("LC_PAPER")).or_else(|| var("LANG")).unwrap_or_default();
    if ["_US", "_CA", "_MX"].iter().any(|c| locale.contains(c)) { [612.0, 792.0] } else { [595.0, 842.0] }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    pub fn config_parent() -> PathBuf {
        home().join("Library/Application Support")
    }

    pub fn data_parent() -> PathBuf {
        config_parent()
    }

    pub fn open(target: &OsStr) -> Result<()> {
        run(Command::new("/usr/bin/open").arg(target)).map(drop)
    }

    pub fn reveal(path: &Path) -> Result<()> {
        run(Command::new("/usr/bin/open").arg("-R").arg(path)).map(drop)
    }

    pub fn trash(path: &Path) -> Result<()> {
        let path = path.to_str().ok_or_else(|| Error::other("The file name is not valid text."))?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None).map_err(|e| Error::other(e.localizedDescription().to_string()))
    }

    pub fn reduced_motion() -> bool {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
}

#[cfg(not(target_os = "macos"))]
mod os {
    use super::*;
    use std::os::unix::ffi::OsStrExt;

    /// A folder of the XDG rules, which say to ignore relative ones.
    fn xdg(var: &str, default: &str) -> PathBuf {
        std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(default))
    }

    pub fn config_parent() -> PathBuf {
        xdg("XDG_CONFIG_HOME", ".config")
    }

    pub fn data_parent() -> PathBuf {
        xdg("XDG_STATE_HOME", ".local/state")
    }

    pub fn open(target: &OsStr) -> Result<()> {
        let mut child = Command::new("xdg-open").arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        // It may last as long as the app that it opens. Waiting for it leaves no dead process behind.
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    pub fn reveal(path: &Path) -> Result<()> {
        let shown = run(Command::new("dbus-send")
            .args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1"])
            .arg("org.freedesktop.FileManager1.ShowItems")
            .arg(format!("array:string:file://{}", encoded(path)))
            .arg("string:"));
        // No file manager that can select: at least show the folder.
        shown.map(drop).or_else(|_| open(path.parent().unwrap_or(path).as_os_str()))
    }

    /// Percent-encoded, commas too: dbus-send splits at them.
    fn encoded(path: &Path) -> String {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"/-_.~".contains(&b);
        path.as_os_str().as_bytes().iter().map(|&b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
    }

    pub fn trash(path: &Path) -> Result<()> {
        match run(Command::new("gio").arg("trash").arg(path)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => trash_at_home(path, &xdg("XDG_DATA_HOME", ".local/share").join("Trash")),
            r => r.map(drop),
        }
    }

    /// The FreeDesktop trash of the home folder, for a system without `gio`. Files on other drives give an error.
    fn trash_at_home(path: &Path, trash: &Path) -> Result<()> {
        let name = path.file_name().ok_or_else(|| Error::other("This can't be moved to the trash."))?;
        let (files, infos) = (trash.join("files"), trash.join("info"));
        std::fs::create_dir_all(&files)?;
        std::fs::create_dir_all(&infos)?;
        let (y, m, d, h, min) = local_time();
        let text = format!("[Trash Info]\nPath={}\nDeletionDate={y}-{m:02}-{d:02}T{h:02}:{min:02}:00\n", encoded(path));
        for n in 1.. {
            let mut to = name.to_os_string();
            if n > 1 {
                to.push(format!(".{n}"));
            }
            let mut info = to.clone();
            info.push(".trashinfo");
            let info = infos.join(info);
            // The info file claims the name.
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&info) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
                Ok(mut f) => {
                    let to = files.join(to);
                    if to.symlink_metadata().is_ok() {
                        std::fs::remove_file(&info)?;
                        continue;
                    }
                    let r = std::io::Write::write_all(&mut f, text.as_bytes()).and_then(|()| std::fs::rename(path, to));
                    if r.is_err() {
                        std::fs::remove_file(&info).ok();
                    }
                    return r;
                }
            }
        }
        unreachable!()
    }

    pub fn reduced_motion() -> bool {
        run(Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"])).is_ok_and(|s| s.trim() == "false")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn trash_without_gio() {
            let dir = std::env::temp_dir().join(format!("suite-trash-{}", std::process::id()));
            let (file, trash) = (dir.join("a, b.txt"), dir.join("Trash"));
            for text in ["one", "two"] {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, text).unwrap();
                trash_at_home(&file, &trash).unwrap();
                assert!(!file.exists());
            }
            assert_eq!(std::fs::read_to_string(trash.join("files/a, b.txt")).unwrap(), "one");
            assert_eq!(std::fs::read_to_string(trash.join("files/a, b.txt.2")).unwrap(), "two");
            assert!(std::fs::read_to_string(trash.join("info/a, b.txt.trashinfo")).unwrap().contains("/a%2C%20b.txt\n"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

pub use os::*;
