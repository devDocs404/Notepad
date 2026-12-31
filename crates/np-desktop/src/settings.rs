//! `settings.toml` is what the user chose, `state.toml` what this computer
//! remembers. One table, `ITEMS`, drives the file, the Settings tab and its search.

use np_core::session::write_atomic;
use std::path::{Path, PathBuf};
use suite_theme::conf::{self, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub mode: String,
    pub dark_theme: String,
    pub light_theme: String,
    /// `#rrggbb`, or empty for the theme's.
    pub accent: String,
    pub suite_theme: bool,
    pub menu_bar: bool,
    pub status_bar: bool,
    /// always, many or never.
    pub tabs: String,
    /// left or right.
    pub pane_side: String,
    /// compact, normal or roomy.
    pub density: String,
    pub ui_font: String,
    pub face: String,
    pub size: f64,
    /// Times the font size.
    pub line_height: f64,
    pub ligatures: bool,
    pub wrap: bool,
    /// The same for code, where a line is a line.
    pub wrap_code: bool,
    pub line_numbers: bool,
    pub syntax: bool,
    pub format_json: bool,
    pub show_hidden: bool,
    /// Files that can't be shown, in the folder pane: dim or hide.
    pub unsupported: String,
    pub restore: bool,
    pub check_updates: bool,
    pub spelling: bool,
    pub suggest_words: bool,
    /// Markdown files open as the finished page.
    pub markdown_preview: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: "system".into(),
            dark_theme: suite_theme::DARK_ID.into(),
            light_theme: suite_theme::LIGHT_ID.into(),
            accent: String::new(),
            suite_theme: true,
            menu_bar: false,
            status_bar: true,
            tabs: "always".into(),
            pane_side: "left".into(),
            density: "normal".into(),
            ui_font: suite_theme::font::SANS.into(),
            face: suite_theme::font::MONO.into(),
            size: 11.0,
            line_height: 1.4,
            ligatures: true,
            wrap: true,
            wrap_code: false,
            line_numbers: true,
            syntax: true,
            format_json: true,
            show_hidden: false,
            unsupported: "dim".into(),
            restore: true,
            check_updates: true,
            spelling: true,
            suggest_words: true,
            markdown_preview: true,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    Switch(fn(&mut Settings) -> &mut bool),
    /// One of these (value, label) pairs.
    Choice(&'static [(&'static str, &'static str)], fn(&mut Settings) -> &mut String),
    /// A font of this computer.
    Font(fn(&mut Settings) -> &mut String),
    /// A theme.
    Theme(fn(&mut Settings) -> &mut String),
    /// `#rrggbb`, or empty for the theme's own.
    Color(fn(&mut Settings) -> &mut String),
    Number(fn(&mut Settings) -> &mut f64, f64, f64),
}

pub struct Item {
    pub section: &'static str,
    pub key: &'static str,
    /// The heading in the Settings tab.
    pub group: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

const fn item(section: &'static str, key: &'static str, group: &'static str, label: &'static str, kind: Kind) -> Item {
    Item { section, key, group, label, kind }
}

const LOOK: &str = "Appearance";
const TEXT: &str = "Text";
const FILES: &str = "Files";

pub const ITEMS: &[Item] = &[
    item("", "word_wrap", TEXT, "Word wrap", Kind::Switch(|s| &mut s.wrap)),
    item("", "word_wrap_code", TEXT, "Word wrap in code files", Kind::Switch(|s| &mut s.wrap_code)),
    item("", "line_numbers", TEXT, "Line numbers", Kind::Switch(|s| &mut s.line_numbers)),
    item("", "syntax_colors", TEXT, "Color the code", Kind::Switch(|s| &mut s.syntax)),
    // The other systems have no checker here yet.
    #[cfg(windows)]
    item("", "check_spelling", TEXT, "Mark misspelled words", Kind::Switch(|s| &mut s.spelling)),
    item("", "suggest_words", TEXT, "Suggest words while you type", Kind::Switch(|s| &mut s.suggest_words)),
    item("font", "face", TEXT, "Font", Kind::Font(|s| &mut s.face)),
    item("font", "size", TEXT, "Font size", Kind::Number(|s| &mut s.size, 5.0, 72.0)),
    item("font", "line_height", TEXT, "Line height", Kind::Number(|s| &mut s.line_height, 1.0, 2.5)),
    item("font", "ligatures", TEXT, "Ligatures", Kind::Switch(|s| &mut s.ligatures)),
    item("appearance", "mode", LOOK, "Light or dark", Kind::Choice(&[("system", "Same as the system"), ("light", "Light"), ("dark", "Dark")], |s| &mut s.mode)),
    item("appearance", "dark_theme", LOOK, "Dark theme", Kind::Theme(|s| &mut s.dark_theme)),
    item("appearance", "light_theme", LOOK, "Light theme", Kind::Theme(|s| &mut s.light_theme)),
    item("appearance", "accent", LOOK, "Accent color", Kind::Color(|s| &mut s.accent)),
    item("appearance", "suite_theme", LOOK, "Use the theme shared with the other apps", Kind::Switch(|s| &mut s.suite_theme)),
    item("appearance", "ui_font", LOOK, "Font of menus and tabs", Kind::Font(|s| &mut s.ui_font)),
    item("appearance", "density", LOOK, "Rows in lists and menus", Kind::Choice(&[("compact", "Compact"), ("normal", "Normal"), ("roomy", "Roomy")], |s| &mut s.density)),
    item("appearance", "tabs", LOOK, "Tabs", Kind::Choice(&[("always", "Always show"), ("many", "Show from two tabs"), ("never", "Hide")], |s| &mut s.tabs)),
    item("appearance", "folder_pane", LOOK, "Folder pane", Kind::Choice(&[("left", "On the left"), ("right", "On the right")], |s| &mut s.pane_side)),
    item("appearance", "menu_bar", LOOK, "Menu bar", Kind::Switch(|s| &mut s.menu_bar)),
    item("", "status_bar", LOOK, "Status bar", Kind::Switch(|s| &mut s.status_bar)),
    item("", "restore_session", FILES, "Reopen tabs and unsaved text at the next start", Kind::Switch(|s| &mut s.restore)),
    item("", "markdown_preview", FILES, "Open Markdown files as the finished page", Kind::Switch(|s| &mut s.markdown_preview)),
    item("", "format_json", FILES, "Format minified JSON when it opens", Kind::Switch(|s| &mut s.format_json)),
    item("", "show_hidden_files", FILES, "Show hidden files in the folder pane", Kind::Switch(|s| &mut s.show_hidden)),
    item("", "unsupported_files", FILES, "Files that Notepad can't show, in the folder pane", Kind::Choice(&[("dim", "Show them fainter"), ("hide", "Hide them")], |s| &mut s.unsupported)),
    item("", "check_updates", FILES, "Look for updates at the start", Kind::Switch(|s| &mut s.check_updates)),
];

impl Item {
    fn get(&self, s: &mut Settings) -> Value {
        match self.kind {
            Kind::Switch(f) => Value::Bool(*f(s)),
            Kind::Choice(_, f) | Kind::Font(f) | Kind::Theme(f) | Kind::Color(f) => Value::Str(f(s).clone()),
            Kind::Number(f, ..) if f(s).fract() == 0.0 => Value::Int(*f(s) as i64),
            Kind::Number(f, ..) => Value::Float(*f(s)),
        }
    }

    /// A value of the wrong kind or out of range changes nothing.
    fn set(&self, s: &mut Settings, v: &Value) {
        match (self.kind, v) {
            (Kind::Switch(f), Value::Bool(b)) => *f(s) = *b,
            (Kind::Choice(all, f), Value::Str(v)) if all.iter().any(|c| c.0 == v) => *f(s) = v.clone(),
            (Kind::Font(f) | Kind::Theme(f), Value::Str(v)) if !v.is_empty() => *f(s) = v.clone(),
            (Kind::Color(f), Value::Str(v)) => *f(s) = v.clone(),
            (Kind::Number(f, lo, hi), Value::Int(n)) if (lo..=hi).contains(&(*n as f64)) => *f(s) = *n as f64,
            (Kind::Number(f, lo, hi), Value::Float(n)) if (lo..=hi).contains(n) => *f(s) = *n,
            _ => {}
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for e in conf::parse(text).0 {
            if let Some(i) = ITEMS.iter().find(|i| i.section == e.section && i.key == e.key) {
                i.set(&mut s, &e.value);
            }
        }
        s
    }

    /// Writes only what differs from `old` into the user's file, and keeps the rest of it.
    pub fn save(&self, old: &Settings, file: &Path) -> std::io::Result<()> {
        let (mut new, mut old) = (self.clone(), old.clone());
        let mut text = std::fs::read_to_string(file).unwrap_or_default();
        for i in ITEMS {
            let v = i.get(&mut new);
            if v != i.get(&mut old) {
                text = conf::set(&text, i.section, i.key, &v);
            }
        }
        write_atomic(file, text.as_bytes())
    }
}

/// What the app remembers by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// Size of the window in logical pixels.
    pub window: (f64, f64),
    pub maximized: bool,
    pub pane: bool,
    pub pane_width: f32,
    pub folder: Option<PathBuf>,
    /// Share of the editor beside a preview.
    pub split: f32,
    pub recent: Vec<PathBuf>,
    pub pins: Vec<PathBuf>,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// The Markdown tabs of an older version, which knew no such default, were shown as pages.
    pub pages: bool,
}

impl Default for State {
    fn default() -> State {
        State { window: (1000.0, 700.0), maximized: false, pane: true, pane_width: 240.0, folder: None, split: 0.5, recent: Vec::new(), pins: Vec::new(), match_case: false, whole_word: false, regex: false, pages: false }
    }
}

const RECENT_MAX: usize = 30;

impl State {
    pub fn parse(text: &str) -> State {
        let mut s = State::default();
        for e in conf::parse(text).0 {
            match (e.key.as_str(), e.value) {
                ("width", Value::Int(n)) if (300..20000).contains(&n) => s.window.0 = n as f64,
                ("height", Value::Int(n)) if (200..20000).contains(&n) => s.window.1 = n as f64,
                ("maximized", Value::Bool(b)) => s.maximized = b,
                ("pane", Value::Bool(b)) => s.pane = b,
                ("pane_width", Value::Int(n)) if (120..2000).contains(&n) => s.pane_width = n as f32,
                ("split", Value::Float(n)) if (0.1..=0.9).contains(&n) => s.split = n as f32,
                ("folder", Value::Str(p)) if !p.is_empty() => s.folder = Some(p.into()),
                ("match_case", Value::Bool(b)) => s.match_case = b,
                ("whole_word", Value::Bool(b)) => s.whole_word = b,
                ("regex", Value::Bool(b)) => s.regex = b,
                ("markdown_pages", Value::Bool(b)) => s.pages = b,
                (_, Value::Str(p)) if e.section == "recent" => s.recent.push(p.into()),
                (_, Value::Str(p)) if e.section == "pinned" => s.pins.push(p.into()),
                _ => {}
            }
        }
        s
    }

    pub fn render(&self) -> String {
        let path = |p: &PathBuf| Value::Str(p.to_string_lossy().into_owned());
        let mut out = String::new();
        let mut put = |k: &str, v: Value| out.push_str(&format!("{k} = {}\n", v.render()));
        put("width", Value::Int(self.window.0 as i64));
        put("height", Value::Int(self.window.1 as i64));
        put("maximized", Value::Bool(self.maximized));
        put("pane", Value::Bool(self.pane));
        put("pane_width", Value::Int(self.pane_width as i64));
        put("split", Value::Float((self.split as f64 * 1000.0).round() / 1000.0));
        if let Some(f) = &self.folder {
            put("folder", path(f));
        }
        put("match_case", Value::Bool(self.match_case));
        put("whole_word", Value::Bool(self.whole_word));
        put("regex", Value::Bool(self.regex));
        put("markdown_pages", Value::Bool(self.pages));
        for (name, list) in [("pinned", &self.pins), ("recent", &self.recent)] {
            out.push_str(&format!("\n[{name}]\n"));
            for (i, p) in list.iter().enumerate() {
                out.push_str(&format!("p{i} = {}\n", path(p).render()));
            }
        }
        out
    }

    pub fn add_recent(&mut self, p: &Path) {
        self.recent.retain(|r| r != p);
        self.recent.insert(0, p.into());
        self.recent.truncate(RECENT_MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_go_through_the_file_and_the_rest_of_it_stays() {
        let dir = std::env::temp_dir().join(format!("np-settings-{}", std::process::id()));
        let file = dir.join("settings.toml");
        write_atomic(&file, b"# mine\nword_wrap = false # no\nother = 1\n").unwrap();
        let old = Settings::parse(&std::fs::read_to_string(&file).unwrap());
        let new = Settings { wrap: true, size: 12.5, mode: "dark".into(), ..old.clone() };
        new.save(&old, &file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# mine\nword_wrap = true  # no\nother = 1\n"), "{text}");
        assert_eq!(Settings::parse(&text), new);
        assert_eq!(Settings::parse("word_wrap = 3\n[font]\nsize = 900\n[appearance]\nmode = \"x\"\n"), Settings::default());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn state_survives_a_round_trip() {
        let mut s = State { folder: Some("C:\\a b".into()), pins: vec!["/x/\"y\"".into()], split: 0.25, ..State::default() };
        for i in 0..40 {
            s.add_recent(Path::new(&format!("f{}", i % 35)));
        }
        assert_eq!((s.recent.len(), s.recent[0].clone()), (30, PathBuf::from("f4")));
        assert_eq!(State::parse(&s.render()), s);
    }
}
