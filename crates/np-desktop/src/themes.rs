//! The user's themes: `themes/*.toml` in the settings folder.

use crate::settings::Settings;
use std::path::Path;
use suite_theme::conf::{self, Value};
use suite_theme::{App, Mode, Theme, DARK_ID, LIGHT_ID};

const MAX_BYTES: u64 = 64 * 1024;

/// The theme to use now, and what is wrong with its file.
pub fn active(s: &Settings, dir: &Path, system_dark: bool) -> (Theme, Option<String>) {
    let dark = match s.mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_dark,
    };
    let (id, mode) = if dark { (&s.dark_theme, Mode::Dark) } else { (&s.light_theme, Mode::Light) };
    load(id, mode, dir, &s.accent)
}

fn load(id: &str, mode: Mode, dir: &Path, accent: &str) -> (Theme, Option<String>) {
    let base = |m| format!("base = \"{}\"\n", if m == Mode::Dark { DARK_ID } else { LIGHT_ID });
    let mut note = None;
    let mut text = match id {
        DARK_ID => base(Mode::Dark),
        LIGHT_ID => base(Mode::Light),
        // An id is a file name, never a path.
        _ if id.contains(['/', '\\', ':']) || id.starts_with('.') => {
            note = Some(format!("Theme \"{id}\" is not a file name"));
            base(mode)
        }
        _ => {
            let p = dir.join(format!("{id}.toml"));
            let small = std::fs::metadata(&p).is_ok_and(|m| m.len() <= MAX_BYTES);
            std::fs::read(&p).ok().filter(|_| small).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_else(|| {
                note = Some(format!("Couldn't open the theme {id}"));
                base(mode)
            })
        }
    };
    if !accent.is_empty() {
        text = conf::set(&text, "colors", "accent", &Value::Str(accent.into()));
    }
    let name = match id {
        DARK_ID => "Suite dark",
        LIGHT_ID => "Suite light",
        _ => id,
    };
    let (theme, problems) = Theme::parse(App::Notepad, name, &text);
    (theme, note.or_else(|| problems.first().map(|p| format!("{id}: {p}"))))
}

/// (id, name): the built-in themes, then the user's.
pub fn list(dir: &Path) -> Vec<(String, String)> {
    let mut own: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")))
        .filter_map(|p| p.file_stem()?.to_str().map(str::to_string))
        .map(|id| (id.clone(), load(&id, Mode::Dark, dir, "").0.name))
        .collect();
    own.sort_by_key(|t| t.1.to_lowercase());
    let mut all = vec![(DARK_ID.to_string(), "Suite dark".to_string()), (LIGHT_ID.to_string(), "Suite light".to_string())];
    all.extend(own);
    all
}

/// Writes `theme` as a new file for the user to change. Its id.
pub fn create(theme: &Theme, dir: &Path) -> std::io::Result<String> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let mut n = 1;
    loop {
        let (id, name) = if n == 1 { ("my-theme".into(), "My theme".into()) } else { (format!("my-theme-{n}"), format!("My theme {n}")) };
        // create_new: never over a file that is there.
        match std::fs::File::create_new(dir.join(format!("{id}.toml"))) {
            Ok(mut f) => return f.write_all(theme.to_file(&name).as_bytes()).map(|_| id),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}
