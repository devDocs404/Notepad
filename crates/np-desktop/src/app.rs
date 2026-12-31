//! The app without its window: what it knows, and `frame`, which draws it and
//! handles one event. Everything of the system goes through `Host`, so tests
//! run all of it on every system.

use crate::commands::{Command, Keymap, MENUS};
use crate::files::{Body, Closed, Show, Tab};
use crate::find::FindBar;
use crate::folder::Folder;
use crate::settings::{Settings, State};
use crate::settings_tab;
use crate::themes;
use np_core::encoding::Encoding;
use np_core::fuzzy;
use np_core::session::write_atomic;
use np_editor::keys::Cmd;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime};
use suite_theme::{App as Suite, Mode, Theme};
use suite_ui::accesskit::Role;
use suite_ui::{height, space, Cursor, Face, Fonts, Icon, Key, ListEvent, ListRow, Look, MenuEvent, MenuItem, MenuPage, Mods, Rect, TabEvent, Ui, BODY, SMALL};

pub const NAME: &str = "Notepad";
pub const REPO: &str = "devDocs404/Notepad";
const TOP: f32 = 40.0;
const BAR: f32 = 28.0;
const STATUS: f32 = 24.0;
const MAC: bool = cfg!(target_os = "macos");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAct {
    Drag,
    /// The same, by its only tab: dropped on another window, the tab goes there.
    Carry,
    /// To the left (-1) or right (1), up (-1) or down (1).
    Resize(i8, i8),
    Minimize,
    Maximize,
    Close,
    New,
}

/// What the app needs from the system.
pub trait Host {
    fn window(&mut self, act: WindowAct);
    /// A new window with the tab that is in this folder, at this place of the window. True once it has it.
    fn move_out(&mut self, tab: &Path, at: Option<(f32, f32)>) -> bool;
    /// Is there another window that can take a tab?
    fn others(&mut self) -> bool {
        false
    }
    /// Is the dragged tab over the top of such a window? That one shows it.
    fn over(&mut self) -> bool {
        false
    }
    /// The tab is no longer dragged.
    fn leave(&mut self) {}
    /// Gives the tab in this folder to the window it was dropped on, or to the one used last. True once it has it.
    /// `session`: this window closes then, and the other one can keep the tabs for the next start.
    fn give(&mut self, _tab: &Path, _dropped: bool, _session: bool) -> bool {
        false
    }
    fn open_files(&mut self, dir: Option<&Path>) -> Vec<PathBuf>;
    fn save_file(&mut self, dir: Option<&Path>, name: &str) -> Option<PathBuf>;
    fn pick_folder(&mut self, dir: Option<&Path>) -> Option<PathBuf>;
    /// A file or an address, in its default app.
    fn external(&mut self, target: &str) -> Result<(), String>;
    fn reveal(&mut self, path: &Path) -> Result<(), String>;
    fn trash(&mut self, path: &Path) -> Result<(), String>;
    /// False: cancelled.
    fn print(&mut self, title: &str, text: &str, font: &str, points: f32, wrap: bool) -> Result<bool, String>;
    fn time_date(&mut self) -> String;
    /// A file was opened or saved: for the system's own list of recent files.
    fn opened(&mut self, _: &Path) {}
    /// How to make the system's spell checker, on another thread. None: there is none.
    fn speller(&mut self) -> Option<crate::spell::Make> {
        None
    }
    /// Does the user write English?
    fn english(&self) -> bool {
        true
    }
    /// The newest release and its page, asked for in the background.
    fn latest(&mut self) -> Option<Receiver<Result<(String, String), String>>>;
}

/// What a menu item, a row of the palette or a button of a question does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Run(Command),
    Open(PathBuf),
    Pin(PathBuf),
    ClearRecent,
    /// Set the text setting at this place of `ITEMS`.
    Set(usize, String),
    Encoding(Encoding),
    Reopen(Encoding),
    Eol(&'static str),
    /// Go to this tab.
    Go(u64),
    CloseTab(u64),
    CloseOthers(u64),
    MoveOut(u64),
    Join(u64),
    /// Close it without saving, then go on with the next one.
    Discard(u64, Box<Act>),
    SaveThen(u64, Box<Act>),
    WriteLossy(u64, PathBuf, Encoding),
    Reload(u64),
    Create(PathBuf),
    Ask(Prompt),
    Trash(PathBuf),
    Reveal(PathBuf),
    Copy(String),
    External(String),
    /// Put this in place of the word there.
    Correct(std::ops::Range<usize>, String),
    AddWord(String),
    IgnoreWord(String),
}

/// A question with one line of text as its answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    Goto,
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    /// For the setting at this place of `ITEMS`.
    Color(usize),
}

struct Level {
    label: String,
    at: (f32, f32),
    items: Vec<(MenuItem, Act)>,
    selected: Option<usize>,
    /// Of `MENUS`, when it is one of them: Left and Right go to the one beside it.
    bar: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    All,
    Recent,
    /// The open tabs.
    Tabs,
    Theme(usize),
    Font(usize),
}

struct Row {
    icon: Option<Icon>,
    label: String,
    note: String,
    /// None: the name of the rows below it.
    act: Option<Act>,
}

impl Row {
    fn new(label: impl Into<String>, note: impl Into<String>, act: Act) -> Row {
        Row { icon: None, label: label.into(), note: note.into(), act: Some(act) }
    }

    fn heading(label: &str) -> Row {
        Row { icon: None, label: label.into(), note: String::new(), act: None }
    }
}

/// The first row that can be chosen.
fn first_row(rows: &[Row]) -> usize {
    rows.iter().position(|r| r.act.is_some()).unwrap_or(0)
}

enum Overlay {
    Menu(Level),
    /// All of `MENUS`, one page at a time.
    Book { at: (f32, f32), page: usize, selected: Option<usize> },
    /// `fresh`: the rows are new, so the chosen one has to come into view.
    Palette { what: Search, query: String, rows: Vec<Row>, selected: usize, fresh: bool },
    /// `about`: a small line below the title, such as a folder.
    Dialog { title: String, about: String, text: String, buttons: Vec<(String, Act)> },
    Prompt { what: Prompt, value: String, error: String },
}

pub struct App {
    pub tabs: Vec<Tab>,
    pub current: usize,
    pub settings: Settings,
    pub state: State,
    pub keys: Keymap,
    pub theme: Rc<Theme>,
    pub fonts: Fonts,
    pub maximized: bool,
    pub system_dark: bool,
    pub host: Box<dyn Host>,
    pub(crate) config: PathBuf,
    /// None: another window has the session.
    pub(crate) session: Option<PathBuf>,
    pub(crate) next_id: u64,
    pub(crate) save_at: Option<Instant>,
    pub(crate) tail_at: Instant,
    pub(crate) discarded: HashSet<u64>,
    /// The last one was closed last.
    pub(crate) closed: Vec<Closed>,
    pub(crate) find: FindBar,
    /// Only the text, until F11 again. Not remembered.
    pub(crate) focus_mode: bool,
    /// Part of a zoom step that the wheel has made.
    zoom_by: f32,
    pub(crate) folder: Folder,
    /// The next frame gives the keyboard to the text.
    pub(crate) focus_text: bool,
    pub(crate) now: Instant,
    /// The command that waits for its new key, in the Settings tab.
    pub(crate) capture: Option<Command>,
    /// A tab is held outside of the strip.
    pulled: Option<bool>,
    /// A tab of another window hangs over this one.
    pub tab_over: bool,
    message: Option<(String, Instant)>,
    overlay: Option<Overlay>,
    files: Vec<String>,
    files_of: Option<Receiver<Vec<String>>>,
    update: Option<(String, String)>,
    update_of: Option<Receiver<Result<(String, String), String>>>,
    /// Say it even when there is no update.
    update_asked: bool,
    shared_stamp: Option<(SystemTime, u64)>,
    /// The search of the Settings tab, and its open page.
    pub(crate) settings_query: String,
    pub(crate) settings_page: usize,
    pub(crate) speller: Option<Rc<crate::spell::Speller>>,
    pub(crate) english: bool,
    pub(crate) suggest: crate::suggest::Suggest,
}

impl App {
    /// Reads the settings in `config`. `session`: the folder of the open tabs.
    pub fn new(config: PathBuf, session: Option<PathBuf>, fonts: Fonts, system_dark: bool, mut host: Box<dyn Host>) -> App {
        let read = |f: &str| std::fs::read_to_string(config.join(f)).unwrap_or_default();
        let settings = Settings::parse(&read("settings.toml"));
        let state = State::parse(&read("state.toml"));
        let keys = Keymap::parse(&read("keys.toml"));
        let now = Instant::now();
        let speller = host.speller().map(|m| Rc::new(crate::spell::Speller::new(m)));
        let english = host.english();
        let mut app = App {
            speller,
            english,
            suggest: Default::default(),
            tabs: Vec::new(),
            current: 0,
            find: FindBar::new(&state),
            folder: Folder::default(),
            maximized: state.maximized,
            theme: Rc::new(Theme::builtin(Suite::Notepad, Mode::Dark)),
            settings,
            state,
            keys,
            fonts,
            system_dark,
            host,
            config,
            session,
            next_id: 1,
            save_at: None,
            tail_at: now,
            discarded: HashSet::new(),
            closed: Vec::new(),
            focus_text: true,
            now,
            capture: None,
            focus_mode: false,
            zoom_by: 0.0,
            pulled: None,
            tab_over: false,
            message: None,
            overlay: None,
            files: Vec::new(),
            files_of: None,
            update: None,
            update_of: None,
            update_asked: false,
            shared_stamp: None,
            settings_query: String::new(),
            settings_page: 0,
        };
        if !app.keys.problems.is_empty() {
            app.say(format!("keys.toml: {}", app.keys.problems[0]));
        }
        app.fonts.set_family(Face::Sans, &app.settings.ui_font);
        app.fonts.set_family(Face::Mono, &app.settings.face);
        app.folder.hide_unsupported = app.settings.unsupported == "hide";
        app.refresh_theme();
        app.restore_session();
        if app.tabs.is_empty() {
            app.new_tab();
        }
        app.follow_tab();
        app
    }

    pub fn start_update_check(&mut self) {
        if self.settings.check_updates {
            self.update_of = self.host.latest();
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }

    pub fn title(&self) -> String {
        let t = self.tab();
        format!("{}{} - {NAME}", if t.modified() { "*" } else { "" }, t.title())
    }

    /// A short note at the left of the status bar.
    pub fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), self.now + Duration::from_secs(8)));
    }

    pub(crate) fn message_clear(&mut self) {
        self.message = None;
    }

    pub(crate) fn dialog(&mut self, title: &str, text: impl Into<String>, buttons: Vec<(&str, Act)>) {
        self.dialog_about(title, "", text, buttons);
    }

    pub(crate) fn dialog_about(&mut self, title: impl Into<String>, about: impl Into<String>, text: impl Into<String>, buttons: Vec<(&str, Act)>) {
        self.overlay = Some(Overlay::Dialog { title: title.into(), about: about.into(), text: text.into(), buttons: buttons.into_iter().map(|(l, a)| (l.to_string(), a)).collect() });
    }

    pub(crate) fn error(&mut self, text: impl Into<String>) {
        self.dialog(NAME, text, vec![("OK", Act::Nothing)]);
    }

    pub(crate) fn asking(&self) -> bool {
        self.overlay.is_some()
    }

    // ------------------------------------------------------------ settings

    pub(crate) fn themes_dir(&self) -> PathBuf {
        self.config.join("themes")
    }

    pub(crate) fn refresh_theme(&mut self) {
        let (mut theme, problem) = themes::active(&self.settings, &self.themes_dir(), self.system_dark);
        // A theme that the user picked for this app stays: the shared one replaces the built-in ones.
        let builtin = [suite_theme::DARK_ID, suite_theme::LIGHT_ID];
        let own = if theme.mode == Mode::Dark { &self.settings.dark_theme } else { &self.settings.light_theme };
        if self.settings.suite_theme && self.settings.accent.is_empty() && builtin.contains(&own.as_str()) {
            self.shared_stamp = suite_theme::shared::stamp();
            if let Some((shared, _)) = suite_theme::shared::load(Suite::Notepad) {
                theme = shared.theme(Suite::Notepad, theme.mode);
            }
        }
        if let Some(p) = problem {
            self.say(p);
        }
        self.theme = Rc::new(theme);
        for t in &mut self.tabs {
            if let Body::Text(d) = &mut t.body {
                d.editor.set_colors(self.theme.colors);
            }
        }
        self.configure_tabs();
    }

    /// Changes settings: the file, the theme and the open tabs follow.
    pub(crate) fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let old = self.settings.clone();
        f(&mut self.settings);
        if self.settings == old {
            return;
        }
        if let Err(e) = self.settings.save(&old, &self.config.join("settings.toml")) {
            self.say(format!("Couldn't save the settings: {e}"));
        }
        self.settings_changed(&old);
    }

    fn settings_changed(&mut self, old: &Settings) {
        if self.settings.ui_font != old.ui_font && !self.fonts.set_family(Face::Sans, &self.settings.ui_font) {
            self.say(format!("There is no font {}", self.settings.ui_font));
        }
        if self.settings.face != old.face {
            if !self.fonts.set_family(Face::Mono, &self.settings.face) {
                self.say(format!("There is no font {}", self.settings.face));
            }
            for t in &mut self.tabs {
                if let Body::Text(d) = &mut t.body {
                    d.editor.fonts_changed();
                }
            }
        }
        self.folder.hide_unsupported = self.settings.unsupported == "hide";
        if self.settings.show_hidden != old.show_hidden || self.settings.unsupported != old.unsupported {
            self.folder.refresh(self.settings.show_hidden);
        }
        self.refresh_theme();
    }

    /// After the user saved one of the app's own files in a tab or elsewhere.
    pub(crate) fn reload_config(&mut self) {
        let config = self.config.clone();
        let read = |f: &str| std::fs::read_to_string(config.join(f));
        if let Ok(text) = read("settings.toml") {
            let new = Settings::parse(&text);
            if new != self.settings {
                let old = std::mem::replace(&mut self.settings, new);
                self.settings_changed(&old);
            }
        }
        self.keys = Keymap::parse(&read("keys.toml").unwrap_or_default());
        if let Some(p) = self.keys.problems.first() {
            self.say(format!("keys.toml: {p}"));
        }
        self.refresh_theme();
    }

    pub(crate) fn save_state(&mut self) {
        self.state.match_case = self.find.query.case;
        self.state.whole_word = self.find.query.word;
        self.state.regex = self.find.query.regex;
        let _ = write_atomic(&self.config.join("state.toml"), self.state.render().as_bytes());
    }

    /// The window got the focus: files may have changed meanwhile.
    pub fn focused(&mut self) {
        self.now = Instant::now();
        self.folder.refresh(self.settings.show_hidden);
        if self.settings.suite_theme && suite_theme::shared::stamp() != self.shared_stamp {
            self.refresh_theme();
        }
        if !self.asking() {
            self.check_external_change();
        }
    }

    // ------------------------------------------------------------ commands

    fn checked(&self, c: Command) -> Option<bool> {
        let s = &self.settings;
        let text = self.tab().text();
        Some(match c {
            Command::Wrap if self.tab().is_code() => s.wrap_code,
            Command::Wrap => s.wrap,
            Command::LineNumbers => s.line_numbers,
            Command::Syntax => s.syntax,
            Command::Spelling => s.spelling,
            Command::SuggestWords => s.suggest_words,
            Command::StatusBar => s.status_bar,
            Command::MenuBar => s.menu_bar,
            Command::FolderPane => self.state.pane,
            Command::FocusMode => self.focus_mode,
            Command::Preview => text.map_or(matches!(self.tab().body, Body::View(_)), |d| d.show == Show::Full),
            Command::SplitPreview => text.is_some_and(|d| d.show == Show::Split),
            Command::FollowTail => text.is_some_and(|d| d.follow),
            _ => return None,
        })
    }

    fn can(&self, c: Command) -> bool {
        use Command::*;
        let t = self.tab();
        let text = t.text().is_some();
        match c {
            // The text does not show, so nobody would see what changed.
            Undo | Redo | Cut | Paste | Delete | TimeDate | Duplicate | CorrectWord if self.only_preview() => false,
            Spelling => self.speller.as_ref().is_some_and(|s| s.works()),
            CorrectWord => text && self.settings.spelling && self.can(Spelling),
            Undo | Redo | Cut | Paste | Delete | TimeDate | Duplicate | FormatJson => t.text().is_some_and(|d| !d.read_only),
            Copy | SelectAll | Find | FindNext | FindPrevious | Goto | Print => text,
            Replace => t.text().is_some_and(|d| !d.read_only),
            Save | SaveAs => t.text().is_some_and(|d| !d.read_only),
            Reveal | FollowTail => t.path.is_some() && (c == Reveal || text),
            MoveTab => self.can_move(self.current),
            ReopenTab => !self.closed.is_empty(),
            Preview => t.can_preview(),
            SplitPreview => t.is_markdown(),
            _ => true,
        }
    }

    pub fn run(&mut self, c: Command, ui: &mut Ui) {
        if !self.can(c) {
            if c.is_edit() && self.only_preview() {
                self.say_preview();
            }
            return;
        }
        use Command::*;
        // These work in the text, so it has to show.
        if matches!(c, Command::Find | Replace | FindNext | FindPrevious | Goto) && self.only_preview() {
            self.toggle_preview(Show::Full);
        }
        match c {
            New => self.new_tab(),
            NewWindow => self.host.window(WindowAct::New),
            MoveTab => self.move_out(self.tab().id, None),
            ReopenTab => self.reopen_tab(),
            Open => {
                let dir = self.dir();
                for p in self.host.open_files(dir.as_deref()) {
                    self.open_file(&p, None);
                }
            }
            OpenFolder => {
                let dir = self.dir();
                if let Some(p) = self.host.pick_folder(dir.as_deref()) {
                    self.set_folder(p);
                }
            }
            Recent => self.palette(Search::Recent, ui),
            Save => {
                self.save(self.current);
            }
            SaveAs => {
                self.save_as(self.current);
            }
            SaveAll => {
                for i in 0..self.tabs.len() {
                    if self.tabs[i].modified() && !self.save(i) {
                        self.current = i;
                        break;
                    }
                }
            }
            Print => self.print(),
            CloseTab => self.act(Act::CloseTab(self.tab().id), ui),
            CloseWindow => self.close_window(),
            Undo => self.edit(Cmd::Undo, ui),
            Redo => self.edit(Cmd::Redo, ui),
            Cut => self.edit(Cmd::Cut, ui),
            Copy => self.edit(Cmd::Copy, ui),
            Paste => self.edit(Cmd::Paste, ui),
            Delete => self.edit(Cmd::Delete { back: false, word: false }, ui),
            SelectAll => self.edit(Cmd::SelectAll, ui),
            Duplicate => self.edit(Cmd::DuplicateLines, ui),
            Command::Find | Replace => self.open_find(c == Replace, ui),
            FindNext | FindPrevious if self.find.query.text.is_empty() => self.open_find(false, ui),
            FindNext => self.find_next(false),
            FindPrevious => self.find_next(true),
            Goto => self.prompt(Prompt::Goto, ui),
            TimeDate => {
                let t: Vec<u16> = self.host.time_date().encode_utf16().collect();
                if let Some(d) = self.text_mut() {
                    d.editor.insert(&t);
                }
            }
            FormatJson => self.format_json(),
            Spelling => self.change(|s| s.spelling = !s.spelling),
            SuggestWords => self.change(|s| s.suggest_words = !s.suggest_words),
            CorrectWord => {
                if !self.correct_here(true) {
                    self.say("The word at the cursor is not marked as misspelled.");
                }
            }
            ZoomIn => self.zoom(self.tab().zoom + 10),
            ZoomOut => self.zoom(self.tab().zoom - 10),
            ZoomReset => self.zoom(100),
            // Code and other text each have their own.
            Wrap if self.tab().is_code() => self.change(|s| s.wrap_code = !s.wrap_code),
            Wrap => self.change(|s| s.wrap = !s.wrap),
            LineNumbers => self.change(|s| s.line_numbers = !s.line_numbers),
            Syntax => self.change(|s| s.syntax = !s.syntax),
            StatusBar => self.change(|s| s.status_bar = !s.status_bar),
            MenuBar => self.change(|s| s.menu_bar = !s.menu_bar),
            FocusMode => {
                self.focus_mode = !self.focus_mode;
                self.configure_tabs();
                ui.out.again = true;
            }
            FolderPane => {
                self.state.pane = !self.state.pane;
                self.focus_text = true;
                self.follow_tab();
            }
            Reveal => {
                self.state.pane = true;
                self.follow_tab();
            }
            Preview => self.toggle_preview(Show::Full),
            SplitPreview => self.toggle_preview(Show::Split),
            FollowTail => {
                let now = self.now;
                if let Some(d) = self.text_mut() {
                    d.follow = !d.follow;
                    let end = d.editor.text().len();
                    d.editor.select(end..end);
                    let on = d.follow;
                    self.tail_at = now;
                    self.say(if on { "Following the end of the file." } else { "Stopped following." });
                }
            }
            NextTab => self.select((self.current + 1) % self.tabs.len()),
            PreviousTab => self.select((self.current + self.tabs.len() - 1) % self.tabs.len()),
            Palette => self.palette(Search::All, ui),
            Menu => self.overlay = Some(Overlay::Book { at: (space::S8, TOP), page: 0, selected: Some(0) }),
            Command::Settings => self.open_settings(),
            DarkMode => {
                let to = if self.theme.mode == Mode::Dark { "light" } else { "dark" };
                self.change(|s| s.mode = to.into());
            }
            Command::Theme => {
                let key = if self.theme.mode == Mode::Dark { "dark_theme" } else { "light_theme" };
                let i = crate::settings::ITEMS.iter().position(|i| i.key == key).expect("item");
                self.palette(Search::Theme(i), ui);
            }
            NewTheme => match themes::create(&self.theme, &self.themes_dir()) {
                Ok(id) => {
                    let dark = self.theme.mode == Mode::Dark;
                    let file = self.themes_dir().join(format!("{id}.toml"));
                    self.change(|s| if dark { s.dark_theme = id } else { s.light_theme = id });
                    self.open_path(&file, None);
                    self.say("Change a color and save: the app follows.");
                }
                Err(e) => self.error(format!("Couldn't write the theme: {e}")),
            },
            ThemesFolder => {
                let dir = self.themes_dir();
                let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| self.host.external(&dir.to_string_lossy()));
                self.report(r);
            }
            SettingsFile | KeysFile => self.open_own_file(c == KeysFile),
            Updates => {
                self.update_asked = true;
                self.update_of = self.host.latest();
                self.say("Looking for updates...");
            }
            About => {
                let text = format!("Version {}\n\nA fast text editor and document viewer for Windows, macOS and Linux.\nMIT licensed.", env!("CARGO_PKG_VERSION"));
                self.dialog(NAME, text, vec![("Close", Act::Nothing), ("Website", Act::External(format!("https://github.com/{REPO}")))]);
            }
        }
        ui.out.again = true;
    }

    fn edit(&mut self, cmd: Cmd, ui: &mut Ui) {
        if let Body::Text(d) = &mut self.tabs[self.current].body {
            d.editor.run(cmd, ui.clip);
        }
    }

    pub(crate) fn report(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.error(e);
        }
    }

    pub(crate) fn act(&mut self, a: Act, ui: &mut Ui) {
        ui.out.again = true;
        match a {
            Act::Nothing => {}
            Act::Run(c) => self.run(c, ui),
            Act::Open(p) => self.open_path(&p, None),
            Act::Pin(p) => {
                match self.state.pins.iter().position(|x| *x == p) {
                    Some(i) => drop(self.state.pins.remove(i)),
                    None => self.state.pins.push(p),
                }
                self.save_state();
            }
            Act::ClearRecent => {
                self.state.recent.clear();
                self.save_state();
            }
            Act::Set(i, v) => self.change(|s| {
                use crate::settings::Kind;
                if let Kind::Choice(_, f) | Kind::Font(f) | Kind::Theme(f) | Kind::Color(f) = crate::settings::ITEMS[i].kind {
                    *f(s) = v;
                }
            }),
            Act::Encoding(e) => {
                if let Some(d) = self.text_mut() {
                    if d.encoding != e {
                        d.encoding = e;
                        d.editor.mark_unsaved();
                        self.say(format!("Save writes the file as {}.", e.label()));
                    }
                }
            }
            Act::Reopen(e) => {
                if self.tab().modified() {
                    self.say("Save or undo your changes first.");
                } else {
                    self.reload(self.current, Some(e));
                }
            }
            Act::Eol(eol) => {
                if let Some(d) = self.text_mut() {
                    let t = String::from_utf16_lossy(&d.editor.text()).replace("\r\n", "\n").replace('\r', "\n").replace('\n', eol);
                    d.editor.replace_text(&t.encode_utf16().collect::<Vec<_>>());
                }
            }
            Act::Go(id) => {
                if let Some(i) = self.index(id) {
                    self.select(i);
                }
            }
            Act::CloseTab(id) => self.close_tab(id),
            Act::MoveOut(id) => self.move_out(id, None),
            Act::Join(id) => self.join_other(id, false),
            Act::CloseOthers(id) => {
                let next = self.tabs.iter().find(|t| t.id != id).map(|t| t.id);
                if let Some(other) = next {
                    let before = self.tabs.len();
                    self.close_tab(other);
                    if self.tabs.len() < before {
                        self.act(Act::CloseOthers(id), ui);
                    }
                }
            }
            Act::Discard(id, then) => {
                self.discarded.insert(id);
                self.act(*then, ui);
            }
            Act::SaveThen(id, then) => {
                if let Some(i) = self.index(id) {
                    if self.save(i) {
                        self.act(*then, ui);
                    }
                }
            }
            Act::WriteLossy(id, p, e) => {
                if let Some(i) = self.index(id) {
                    self.write(i, &p, e, true);
                }
            }
            Act::Reload(id) => {
                if let Some(i) = self.index(id) {
                    let e = self.tabs[i].text().map(|d| d.encoding);
                    self.reload(i, e);
                }
            }
            Act::Create(p) => match std::fs::File::create_new(&p) {
                Ok(_) => self.open_path(&p, None),
                Err(e) => self.error(format!("{}\n{e}", p.display())),
            },
            Act::Ask(p) => self.prompt(p, ui),
            Act::Trash(p) => {
                let r = self.host.trash(&p);
                self.report(r);
                self.folder.refresh(self.settings.show_hidden);
            }
            Act::Reveal(p) => {
                let r = self.host.reveal(&p);
                self.report(r);
            }
            Act::Copy(t) => ui.clip.set(t),
            Act::Correct(r, with) => self.correct(r, &with),
            Act::AddWord(w) => {
                if let Some(s) = &self.speller {
                    s.add(&w);
                    self.say(format!("“{w}” is in your dictionary now."));
                }
            }
            Act::IgnoreWord(w) => {
                if let Some(s) = &self.speller {
                    s.ignore(&w);
                    self.say(format!("“{w}” is ignored until you close Notepad."));
                }
            }
            Act::External(t) => {
                let r = self.host.external(&t);
                self.report(r);
            }
        }
    }

    // ------------------------------------------------------------ overlays

    fn close_overlay(&mut self) {
        self.overlay = None;
        self.focus_text = true;
    }

    pub(crate) fn menu(&mut self, label: &str, at: (f32, f32), items: Vec<(MenuItem, Act)>) {
        self.overlay = Some(Overlay::Menu(Level { label: label.into(), at, items, selected: None, bar: None }));
    }

    /// A menu that ends just above this place: the status bar has no room below it.
    fn menu_above(&mut self, label: &str, at: (f32, f32), items: Vec<(MenuItem, Act)>, ui: &Ui) {
        let all: Vec<MenuItem> = items.iter().map(|i| i.0.clone()).collect();
        self.menu(label, (at.0, at.1 - ui.menu_full_height(&all) - 4.0), items);
    }

    /// Menus and the palette, not the questions that wait for an answer.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn close_menus(&mut self) {
        if matches!(self.overlay, Some(Overlay::Menu(_) | Overlay::Book { .. } | Overlay::Palette { .. })) {
            self.close_overlay();
        }
    }

    fn menu_items(&self, m: usize) -> Vec<(MenuItem, Act)> {
        let mut items = Vec::new();
        let mut line = false;
        for c in MENUS[m].2 {
            match c {
                None => line = true,
                Some(c) => {
                    let mut i = MenuItem::new(c.label(), self.keys.text(*c));
                    (i.checked, i.disabled, i.separate) = (self.checked(*c), !self.can(*c), line);
                    i.hint = if i.disabled { self.why_not(*c) } else { c.hint() }.into();
                    items.push((i, Act::Run(*c)));
                    line = false;
                }
            }
        }
        items
    }

    /// Why a command can't be used now.
    fn why_not(&self, c: Command) -> &'static str {
        match (c, &self.tab().body) {
            (Command::MoveTab, Body::Settings) => "The settings stay in this window.",
            (Command::MoveTab, _) => "It is the only tab, so it already has its own window.",
            (Command::ReopenTab, _) => "You have not closed a tab yet.",
            (Command::SplitPreview, Body::Text(_)) => "Only for Markdown files (.md).",
            (Command::Preview, Body::Text(_)) => "Only for Markdown, table and RTF files.",
            (Command::Spelling, _) if cfg!(windows) => "Windows has no dictionary for your language yet.",
            (Command::Spelling, _) => "Only on Windows so far.",
            (Command::CorrectWord, Body::Text(_)) if !self.settings.spelling || !self.can(Command::Spelling) => "Turn on Check spelling first.",
            (_, Body::Text(_)) if self.only_preview() => "Show the text first: this is only its preview.",
            (Command::FollowTail, Body::Text(_)) => "Save the text as a file first.",
            (_, Body::Text(d)) if d.read_only => "This view can't be changed.",
            _ => "Only while a text is open in this tab.",
        }
    }

    fn menu_of(&self, m: usize, at: (f32, f32)) -> Level {
        Level { label: MENUS[m].0.into(), at, items: self.menu_items(m), selected: None, bar: Some(m) }
    }

    pub(crate) fn palette(&mut self, what: Search, ui: &mut Ui) {
        if what == Search::All {
            self.collect_files();
        }
        let rows = self.palette_rows(what, "");
        let selected = if what == Search::Tabs { self.current } else { first_row(&rows) };
        self.overlay = Some(Overlay::Palette { what, query: String::new(), rows, selected, fresh: true });
        ui.focus_field("Search");
    }

    /// Lists the folder's files in the background: it can be a big one.
    fn collect_files(&mut self) {
        let Some(root) = self.folder.root().map(Path::to_path_buf) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let hidden = self.settings.show_hidden;
        std::thread::spawn(move || {
            let mut files = fuzzy::collect_files(&root, hidden, 50_000);
            files.retain(|f| !crate::folder::unsupported(f));
            tx.send(files)
        });
        self.files_of = Some(rx);
    }

    fn palette_rows(&self, what: Search, query: &str) -> Vec<Row> {
        const MAX: usize = 100;
        let file = |p: &PathBuf, icon| Row {
            icon: Some(icon),
            label: p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()),
            note: p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned()),
            act: Some(Act::Open(p.clone())),
        };
        let only_commands = query.strip_prefix('>');
        let q = only_commands.unwrap_or(query).trim();
        let low = q.to_ascii_lowercase();
        let score = |s: &str| fuzzy::fuzzy_score_lower(low.as_bytes(), s);
        let ranked = |rows: Vec<Row>| {
            let mut r: Vec<(i32, Row)> = rows.into_iter().filter_map(|r| Some((score(&r.label)?, r))).collect();
            if !q.is_empty() {
                r.sort_by_key(|r| -r.0);
            }
            r.into_iter().map(|r| r.1).take(MAX).collect::<Vec<_>>()
        };
        let recent = || {
            let pins = self.state.pins.iter().map(|p| file(p, Icon::Pin));
            pins.chain(self.state.recent.iter().filter(|p| !self.state.pins.contains(p)).map(|p| file(p, Icon::File))).collect::<Vec<_>>()
        };
        match what {
            Search::Recent => {
                let mut r = ranked(recent());
                if q.is_empty() && !self.state.recent.is_empty() {
                    r.push(Row { icon: Some(Icon::Close), ..Row::new("Clear this list", "Pinned files stay", Act::ClearRecent) });
                }
                r
            }
            Search::Theme(i) => ranked(themes::list(&self.themes_dir()).into_iter().map(|(id, name)| Row::new(name, "", Act::Set(i, id))).collect()),
            Search::Font(i) => ranked(self.fonts.families().into_iter().map(|f| Row::new(f.clone(), "", Act::Set(i, f))).collect()),
            Search::All => {
                let commands = crate::commands::ALL.iter().filter(|c| self.can(**c));
                let mut commands = ranked(commands.map(|c| Row::new(c.label(), self.keys.text(*c), Act::Run(*c))).collect());
                if only_commands.is_some() {
                    return commands;
                }
                // A name that fits a file well is more often a file than a command.
                let mut files: Vec<Row> = match self.folder.root() {
                    _ if q.is_empty() => recent().into_iter().take(5).collect(),
                    Some(root) => fuzzy::filter_files(&self.files, q, MAX).into_iter().map(|f| file(&root.join(f), Icon::File)).collect(),
                    None => Vec::new(),
                };
                let mut more = Vec::new();
                if !q.is_empty() && !files.is_empty() {
                    commands.truncate(6);
                    if !commands.is_empty() {
                        more = files.split_off(files.len().min(8));
                    }
                }
                let mut rows = Vec::new();
                for (name, part) in [(if q.is_empty() { "Recent files" } else { "Files" }, files), ("Commands", commands), ("More files", more)] {
                    if !part.is_empty() {
                        rows.push(Row::heading(name));
                        rows.extend(part);
                    }
                }
                rows
            }
            Search::Tabs => ranked(self.tabs.iter().enumerate().map(|(i, t)| Row {
                icon: Some(if i == self.current { Icon::Check } else if t.modified() { Icon::Pencil } else { Icon::File }),
                ..Row::new(t.title(), t.path.as_deref().and_then(Path::parent).map_or(String::new(), |p| p.to_string_lossy().into_owned()), Act::Go(t.id))
            }).collect()),
        }
    }

    pub(crate) fn prompt(&mut self, what: Prompt, ui: &mut Ui) {
        let value = match &what {
            Prompt::Goto => self.tab().text().map_or(String::new(), |d| d.editor.position().0.to_string()),
            Prompt::Rename(p) => p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()),
            Prompt::Color(_) => format!("#{:06X}", self.theme.colors.accent),
            _ => String::new(),
        };
        self.overlay = Some(Overlay::Prompt { what, value, error: String::new() });
        ui.focus_field("Value");
    }

    /// Runs the answer to a prompt. An error keeps it open.
    fn answer(&mut self, what: &Prompt, value: &str) -> Result<(), String> {
        let name = value.trim();
        let good = |n: &str| if n.is_empty() || n.contains(['/', '\\']) || n == "." || n == ".." { Err("That is not a name.".to_string()) } else { Ok(()) };
        match what {
            Prompt::Goto => {
                let line = name.parse().map_err(|_| "Type a line number.".to_string())?;
                let ok = self.text_mut().is_some_and(|d| d.editor.goto_line(line));
                if ok { Ok(()) } else { Err("The line number is beyond the total number of lines.".into()) }
            }
            Prompt::Color(i) => {
                let color = suite_theme::parse_hex(name).ok_or_else(|| format!("Type a color like #{:06X}.", self.theme.colors.accent))?;
                self.change(|s| {
                    if let crate::settings::Kind::Color(f) = crate::settings::ITEMS[*i].kind {
                        *f(s) = format!("#{color:06X}");
                    }
                });
                Ok(())
            }
            Prompt::NewFile(dir) | Prompt::NewFolder(dir) => {
                good(name)?;
                let p = dir.join(name);
                if matches!(what, Prompt::NewFolder(_)) {
                    std::fs::create_dir(&p).map_err(|e| e.to_string())?;
                } else {
                    std::fs::File::create_new(&p).map_err(|e| e.to_string())?;
                    self.open_path(&p, None);
                }
                self.folder.refresh(self.settings.show_hidden);
                Ok(())
            }
            Prompt::Rename(from) => {
                good(name)?;
                let to = from.with_file_name(name);
                if to == *from {
                    return Ok(());
                }
                // Another name that differs only in case is the same file on Windows and macOS.
                if to.exists() && !to.to_string_lossy().eq_ignore_ascii_case(&from.to_string_lossy()) {
                    return Err("There is already a file with that name.".into());
                }
                std::fs::rename(from, &to).map_err(|e| e.to_string())?;
                self.moved(from, &to);
                self.folder.refresh(self.settings.show_hidden);
                Ok(())
            }
        }
    }

    fn draw_overlay(&mut self, ui: &mut Ui) {
        let Some(mut o) = self.overlay.take() else { return };
        let mut done: Option<Act> = None;
        // Menus and the search box come down a little; a question comes with the dimmed window.
        let (name, drop) = match &o {
            Overlay::Menu(_) | Overlay::Book { .. } => ("menu", 6.0),
            Overlay::Palette { .. } => ("palette", 6.0),
            _ => ("question", 0.0),
        };
        let id = ui.id(("comes", name));
        let k = ui.glide_from(id, 0.0, 1.0, suite_ui::BASE);
        // Solid sooner than it arrives, so the text under it does not mix with its own.
        ui.shift(0.0, (k - 1.0) * drop, 1.0 - (1.0 - k).powi(2));
        match &mut o {
            Overlay::Menu(l) => {
                let items: Vec<MenuItem> = l.items.iter().map(|i| i.0.clone()).collect();
                match ui.menu(&l.label, l.at, &items, &mut l.selected) {
                    Some(MenuEvent::Pick(i)) => done = Some(l.items[i].1.clone()),
                    Some(MenuEvent::Close) => done = Some(Act::Nothing),
                    Some(MenuEvent::Beside(d)) => {
                        if let Some(b) = l.bar {
                            let to = (b as i32 + d).rem_euclid(MENUS.len() as i32) as usize;
                            let at = self.bar_at(to, ui);
                            *l = self.menu_of(to, at);
                            l.selected = l.items.iter().position(|i| !i.0.disabled);
                        }
                    }
                    None => {}
                }
            }
            Overlay::Book { at, page, selected } => {
                let acts: Vec<Vec<(MenuItem, Act)>> = (0..MENUS.len()).map(|m| self.menu_items(m)).collect();
                let pages: Vec<MenuPage> = MENUS.iter().zip(&acts).map(|(m, a)| MenuPage { icon: m.1, label: m.0.into(), items: a.iter().map(|i| i.0.clone()).collect() }).collect();
                match ui.menu_book("Menu", *at, &pages, page, selected) {
                    Some(MenuEvent::Pick(i)) => done = Some(acts[*page][i].1.clone()),
                    Some(MenuEvent::Close) => done = Some(Act::Nothing),
                    _ => {}
                }
            }
            Overlay::Palette { what, query, rows, selected, fresh } => {
                let w = (ui.size.0 - 32.0).min(620.0);
                // As high as its rows need, so few results are not lost in a big box.
                let need = height::CONTROL + space::S8 * 3.0 + rows.len().max(1) as f32 * ui.mem.row_height();
                let h = (ui.size.1 - 80.0).min(440.0).min(need);
                let r = Rect::new((ui.size.0 - w) / 2.0, 48.0, w, h);
                if (ui.input.pressed && !r.contains(ui.input.mouse)) || ui.take_key(Key::Escape, Mods::default()) {
                    done = Some(Act::Nothing);
                }
                ui.panel(r);
                let mut inner = r.inset(space::S8, space::S8);
                // Also when a button inside another part of the window opened it.
                if ui.mem.focus != Some(ui.field_id("Search")) {
                    ui.focus_field("Search");
                }
                let hint = match what {
                    Search::All => "Search files and commands (> for commands only)",
                    Search::Recent => "Search recent files (right-click pins one)",
                    Search::Tabs => "Search the open tabs",
                    Search::Theme(_) => "Search themes",
                    Search::Font(_) => "Search fonts",
                };
                let field = inner.take_top(height::CONTROL);
                inner.take_top(space::S8);
                if std::mem::take(fresh) {
                    let (id, h) = (ui.id(("list", "Results")), ui.mem.row_height());
                    ui.mem.scroll.insert(id, 0.0);
                    ui.scroll_to(id, *selected as f32 * h, h, inner.h);
                }
                let event = ui.list(inner, "Results", rows.len(), Some(*selected).filter(|s| *s < rows.len()), true, |i| ListRow {
                    icon: rows[i].icon,
                    label: rows[i].label.clone(),
                    note: rows[i].note.clone(),
                    heading: rows[i].act.is_none(),
                    path: matches!(rows[i].act, Some(Act::Open(_) | Act::Go(_))),
                    ..ListRow::default()
                });
                if rows.is_empty() {
                    ui.label(inner.inset(space::S12, 0.0), "Nothing found.", BODY, ui.theme.colors.text_3);
                }
                let changed = ui.text_field(field, "Search", hint, query);
                match event {
                    Some(ListEvent::Select(i)) => {
                        *selected = i;
                        if ui.input.released {
                            done = rows[i].act.clone();
                        }
                    }
                    Some(ListEvent::Open(i)) => done = rows[i].act.clone(),
                    Some(ListEvent::Menu(i)) => {
                        if let Some(Act::Open(p)) = rows[i].act.clone() {
                            self.act(Act::Pin(p), ui);
                            *rows = self.palette_rows(*what, query);
                        }
                    }
                    None => {}
                }
                if changed {
                    *rows = self.palette_rows(*what, query);
                    *selected = first_row(rows);
                    *fresh = true;
                }
            }
            Overlay::Dialog { title, about, text, buttons } => {
                let w = (ui.measure(title, suite_ui::TITLE, None).0 + 2.0 * space::S24).clamp(440.0, 640.0);
                let small = if about.is_empty() { 0.0 } else { 28.0 };
                let (_, th) = ui.measure(text, BODY, Some(w - 2.0 * space::S24));
                let lines = text.matches('\n').count() as f32 * 4.0;
                let mut inner = ui.dialog(title, w, th + lines + 132.0 + small);
                if small > 0.0 {
                    let line = Rect { h: 18.0, ..inner.take_top(small) };
                    let shown = ui.text_end(about, SMALL, line.w);
                    ui.label(line, &shown, SMALL, ui.theme.colors.text_3);
                    if shown != *about {
                        ui.tip(line, about);
                    }
                }
                let mut row = inner.take_bottom(height::CONTROL);
                ui.paragraph(inner, text, BODY, ui.theme.colors.text_2);
                for (i, (label, act)) in buttons.iter().enumerate().rev() {
                    let w = (ui.measure(label, BODY, None).0 + space::S32).max(88.0);
                    let b = row.take_right(w);
                    row.take_right(space::S8);
                    if ui.button(b, label, if i == 0 { Look::Primary } else { Look::Normal }) {
                        done = Some(act.clone());
                    }
                }
                if ui.take_key(Key::Escape, Mods::default()) {
                    done = Some(Act::Nothing);
                } else if ui.input.key == Some(Key::Enter) {
                    ui.input.key = None;
                    done = Some(buttons[0].1.clone());
                }
                ui.end();
            }
            Overlay::Prompt { what, value, error } => {
                let (title, ok) = match what {
                    Prompt::Goto => ("Go to line", "Go to"),
                    Prompt::NewFile(_) => ("New file", "Create"),
                    Prompt::NewFolder(_) => ("New folder", "Create"),
                    Prompt::Rename(_) => ("Rename", "Rename"),
                    Prompt::Color(_) => ("Your own color", "Use it"),
                };
                let mut inner = ui.dialog(title, 360.0, 190.0);
                let id = ui.field_id("Value");
                if ui.mem.focus.is_none_or(|f| f != id) && error.is_empty() && !ui.input.pressed && ui.input.key.is_none() {
                    ui.focus_field("Value");
                }
                ui.text_field(inner.take_top(height::CONTROL), "Value", "", value);
                if !error.is_empty() {
                    let line = inner.take_top(24.0);
                    ui.label(line, error, SMALL, ui.theme.colors.error);
                }
                let mut row = inner.take_bottom(height::CONTROL);
                let go = ui.button(row.take_right(96.0), ok, Look::Primary) || ui.take_key(Key::Enter, Mods::default());
                row.take_right(space::S8);
                if ui.button(row.take_right(88.0), "Cancel", Look::Normal) || ui.take_key(Key::Escape, Mods::default()) {
                    done = Some(Act::Nothing);
                } else if go {
                    match self.answer(what, value) {
                        Ok(()) => done = Some(Act::Nothing),
                        Err(e) => *error = e,
                    }
                    ui.out.again = true;
                }
                ui.end();
            }
        }
        ui.unshift();
        match done {
            None => self.overlay = Some(o),
            Some(a) => {
                // An answer may already have opened the next question.
                let next = self.overlay.take();
                self.close_overlay();
                self.overlay = next;
                self.act(a, ui);
            }
        }
    }

    // ------------------------------------------------------------ the frame

    /// Takes one event and draws the window.
    pub fn frame(&mut self, ui: &mut Ui) {
        self.now = ui.input.now;
        self.poll(ui);
        let clicked = ui.input.pressed || ui.input.key.is_some();
        self.edges(ui);
        if self.overlay.is_none() {
            self.popup_input(ui);
        }
        if self.overlay.is_none() && self.capture.is_none() {
            self.shortcuts(ui);
            if ui.input.mods.main() && ui.input.wheel.1 != 0.0 && self.tab().text().is_some() {
                // One notch of a mouse wheel is a step; a touchpad adds up to one.
                self.zoom_by -= std::mem::take(&mut ui.input.wheel.1) / 54.0;
                let steps = self.zoom_by.trunc();
                self.zoom_by -= steps;
                if steps != 0.0 {
                    self.zoom((self.tab().zoom as f32 + steps * 10.0).max(0.0) as _);
                }
            }
        }
        let overlay = self.overlay.is_some();
        ui.enabled = !overlay;
        let c = ui.theme.colors;
        ui.mem.row = match self.settings.density.as_str() {
            "compact" => 24.0,
            "roomy" => 34.0,
            _ => 0.0,
        };
        // Focus mode leaves the text, its name and the window buttons.
        let bars = !self.focus_mode;
        let mut all = Rect::new(0.0, 0.0, ui.size.0, ui.size.1);
        ui.fill(all, 0.0, c.bg);
        let top = all.take_top(TOP);
        self.top_bar(ui, top);
        if bars && self.settings.menu_bar {
            let r = all.take_top(BAR);
            self.menu_bar(ui, r);
        }
        let status = (bars && self.settings.status_bar).then(|| all.take_bottom(STATUS));
        // The folder pane and the find bar slide. The text takes its final place at once and is only
        // drawn on its way there, so its lines are not broken anew for each picture.
        let whole = all;
        ui.clip(whole);
        let (mut dx, mut dy) = (0.0, 0.0);
        // The part of the right side where a pane still slides away.
        let mut cut = 0.0;
        let open = bars && self.state.pane && self.folder.root().is_some() && all.w > 400.0;
        let id = ui.id("pane slides");
        let k = ui.glide(id, open as u32 as f32, suite_ui::BASE);
        if open || k > 0.0 {
            // In a small window the text keeps most of the room.
            let most = if all.w < 700.0 { (all.w * 0.4).max(140.0) } else { all.w - 240.0 };
            let w = self.state.pane_width.clamp(140.0, most);
            let right = self.settings.pane_side == "right";
            let mut rest = all;
            let r = if right { rest.take_right(w) } else { rest.take_left(w) };
            let line = if right { rest.take_right(1.0) } else { rest.take_left(1.0) };
            let away = (w + 1.0) * if right { 1.0 } else { -1.0 };
            if open {
                all = rest;
                dx = away * (1.0 - k);
            } else {
                ui.enabled = false;
                dx = -away * k;
            }
            if right {
                // The text stays where it is.
                dx = 0.0;
                cut = if open { 0.0 } else { away * k };
            }
            ui.fill(whole, 0.0, c.editor_bg);
            ui.shift(away * (1.0 - k), 0.0, 1.0);
            self.folder_pane(ui, r);
            let by = ui.splitter(line, "Width of the folder pane");
            ui.unshift();
            ui.enabled = !overlay;
            if by != 0.0 {
                self.state.pane_width = (if right { w - by } else { w + by }).clamp(140.0, all.w.max(140.0));
                ui.out.again = true;
            }
        }
        let text = self.tab().text().is_some();
        let open = self.find.open && text;
        let h = if open { self.find_height(all.w) } else { 0.0 };
        // Another tab has its bar at once.
        let id = ui.id(("find slides", self.tab().id));
        let shown = ui.glide(id, h, suite_ui::BASE);
        if open || text && shown > 0.0 {
            let r = Rect { h: self.find_height(all.w), ..all };
            all.take_top(h);
            dy = shown - h;
            let part = Rect { x: r.x + dx, w: r.w - cut, h: shown.round(), ..r };
            ui.fill(part, 0.0, c.surface);
            ui.clip(part);
            ui.shift(dx, 0.0, 1.0);
            ui.enabled = open && !overlay;
            self.find_bar(ui, r);
            ui.enabled = !overlay;
            ui.unshift();
            ui.unclip();
        }
        if dy < 0.0 {
            ui.fill(Rect { y: all.bottom() + dy, h: -dy, ..all }, 0.0, c.editor_bg);
        }
        if (dx, dy, cut) == (0.0, 0.0, 0.0) {
            self.content(ui, all);
        } else {
            // Below the find bar, beside the pane.
            let top = whole.y + shown.round();
            ui.clip(Rect { x: all.x + dx, y: top, w: all.w - cut, h: whole.bottom() - top });
            ui.shift(dx, dy, 1.0);
            self.content(ui, all);
            ui.unshift();
            ui.unclip();
        }
        ui.unclip();
        // After the text: it shows where this event put the caret.
        if let Some(r) = status {
            self.status_bar(ui, r);
        }
        ui.enabled = true;
        self.popup(ui);
        if let Some(over) = self.pulled {
            let note = if over { "Let go to move it to that window" } else { "Let go to open it in a new window" };
            let (w, h) = (ui.measure(note, BODY, None).0 + space::S24, 32.0);
            let (x, y) = ui.input.mouse;
            let b = Rect::new((x + 14.0).min(ui.size.0 - w - 8.0).max(8.0), (y + 14.0).min(ui.size.1 - h - 8.0).max(8.0), w, h);
            ui.panel(b);
            ui.label(b.inset(space::S12, 0.0), note, BODY, c.text);
        }
        if self.tab_over {
            const NOTE: &str = "Let go to add the tab here";
            ui.frame(Rect::new(2.0, 2.0, ui.size.0 - 4.0, 38.0), ui.radius(), c.accent);
            let b = Rect::new(space::S12, 46.0, ui.measure(NOTE, BODY, None).0 + space::S24, 32.0);
            ui.panel(b);
            ui.label(b.inset(space::S12, 0.0), NOTE, BODY, c.text);
        }
        // Only what was open before this event: the click that opened it is not for it.
        if overlay {
            self.draw_overlay(ui);
        } else if self.overlay.is_some() {
            ui.out.again = true;
        }
        if clicked && self.save_at.is_none() {
            self.save_at = Some(self.now + Duration::from_secs(2));
        }
        if ui.out.again || self.overlay.is_none() && ui.mem.focus.is_none() {
            self.focus_text |= ui.mem.focus.is_none();
            ui.out.again |= self.focus_text && self.tab().text().is_some();
        }
        // The words that this picture asked about.
        if self.speller.as_ref().is_some_and(|s| s.waits()) {
            ui.wake_in(Duration::from_millis(15));
        }
    }

    fn poll(&mut self, ui: &mut Ui) {
        const POLL: Duration = Duration::from_millis(40);
        if let Some(Err(e)) = self.speller.as_ref().map(|s| s.poll()) {
            self.say(format!("Couldn't add the word to the dictionary: {e}"));
        }
        if let Some(rx) = &self.files_of {
            match rx.try_recv() {
                Ok(files) => {
                    self.files = files;
                    self.files_of = None;
                    if let Some(Overlay::Palette { what: what @ Search::All, query, .. }) = &self.overlay {
                        let new = self.palette_rows(*what, query);
                        if let Some(Overlay::Palette { rows, selected, .. }) = &mut self.overlay {
                            // What the user moved to stays chosen; else the best result is.
                            let old = rows.get(*selected).and_then(|r| r.act.clone()).filter(|_| *selected != first_row(rows));
                            *selected = old.and_then(|a| new.iter().position(|r| r.act.as_ref() == Some(&a))).unwrap_or(first_row(&new));
                            *rows = new;
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.wake_in(POLL),
                Err(_) => self.files_of = None,
            }
        }
        if let Some(rx) = &self.update_of {
            match rx.try_recv() {
                Ok(r) => {
                    self.update_of = None;
                    self.update_answer(r);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.wake_in(POLL * 5),
                Err(_) => self.update_of = None,
            }
        }
        if let Some((_, until)) = &self.message {
            if self.now >= *until {
                self.message = None;
            } else {
                ui.wake_in(*until - self.now);
            }
        }
        if let Some(at) = self.save_at {
            if self.now >= at {
                self.save_at = None;
                self.save_session();
            } else {
                ui.wake_in(at - self.now);
            }
        }
        if self.tabs.iter().any(|t| t.text().is_some_and(|d| d.follow)) {
            if self.now >= self.tail_at {
                self.tail_at = self.now + Duration::from_millis(500);
                self.poll_tail();
            }
            ui.wake_in(self.tail_at.saturating_duration_since(self.now));
        }
    }

    fn update_answer(&mut self, r: Result<(String, String), String>) {
        let asked = std::mem::take(&mut self.update_asked);
        match r {
            Ok((tag, page)) if suite_platform::is_newer(&tag, env!("CARGO_PKG_VERSION")) => {
                if asked {
                    self.dialog("Update available", format!("Version {tag} is available. You have {}.", env!("CARGO_PKG_VERSION")), vec![("Open the download page", Act::External(page.clone())), ("Later", Act::Nothing)]);
                }
                self.update = Some((tag, page));
            }
            Ok(_) if asked => self.dialog(NAME, "You have the newest version.", vec![("OK", Act::Nothing)]),
            Err(e) if asked => self.error(format!("Couldn't look for updates.\n{e}")),
            _ => {}
        }
    }

    /// The window has no frame of its own on Windows and Linux: its edges resize it.
    fn edges(&mut self, ui: &mut Ui) {
        if MAC || self.maximized || ui.input.down && !ui.input.pressed {
            return;
        }
        let (x, y) = ui.input.mouse;
        let (w, h) = ui.size;
        if x < 0.0 || y < 0.0 || x > w || y > h {
            return;
        }
        let side = |v: f32, max: f32, e: f32| if v < e { -1 } else if v > max - e { 1 } else { 0 };
        let (mut dx, mut dy) = (side(x, w, 4.0), side(y, h, 4.0));
        if dx != 0 || dy != 0 {
            // Corners are easier to hit.
            (dx, dy) = (side(x, w, 12.0), side(y, h, 12.0));
        } else {
            return;
        }
        ui.out.cursor = match (dx, dy) {
            (_, 0) => Cursor::ResizeH,
            (0, _) => Cursor::ResizeV,
            (a, b) if a == b => Cursor::ResizeNwse,
            _ => Cursor::ResizeNesw,
        };
        if ui.input.pressed {
            ui.input.pressed = false;
            self.host.window(WindowAct::Resize(dx, dy));
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let Some(key) = ui.input.key else { return };
        if key == Key::Escape && self.find.open {
            ui.input.key = None;
            self.find.open = false;
            self.focus_text = true;
            ui.out.again = true;
            return;
        }
        let Some(c) = self.keys.command(key, ui.input.mods) else { return };
        // In a field, its own keys work on it.
        if c.is_edit() && !self.text_focused(ui) {
            return;
        }
        ui.input.key = None;
        ui.input.text.clear();
        self.run(c, ui);
    }

    fn text_focused(&self, ui: &Ui) -> bool {
        // Any widget of the tab may have it; a field of the find bar or the settings does not count.
        self.tab().text().is_some() && ui.mem.focus.is_none_or(|f| self.tab().editor_id == Some(f))
    }

    fn top_bar(&mut self, ui: &mut Ui, mut r: Rect) {
        let c = ui.theme.colors;
        ui.begin("top", Role::TitleBar, "", r);
        let whole = r;
        if MAC {
            r.take_left(76.0);
        } else {
            for (icon, label, act) in [
                (Icon::Close, "Close window", WindowAct::Close),
                (if self.maximized { Icon::Restore } else { Icon::Maximize }, if self.maximized { "Restore" } else { "Maximize" }, WindowAct::Maximize),
                (Icon::Minus, "Minimize", WindowAct::Minimize),
            ] {
                let b = r.take_right(44.0);
                let id = ui.id(label);
                let a = ui.interact(id, b, false);
                let red = act == WindowAct::Close && a.hovered;
                if red {
                    let over = ui.felt(id, &a).0;
                    ui.fill(b, 0.0, suite_theme::mix(c.bg, c.error, over));
                } else {
                    ui.feel(id, b, 0.0, &a);
                }
                ui.icon(b, icon, 14.0, if red { suite_theme::ink_on(c.error) } else { c.text_2 });
                ui.node(id, Role::Button, label, b, |n| n.add_action(suite_ui::accesskit::Action::Click));
                ui.tip(b, label);
                if a.clicked {
                    if act == WindowAct::Close { self.close_window() } else { self.host.window(act) }
                }
            }
        }
        r.take_left(space::S4);
        if !self.settings.menu_bar {
            let b = r.take_left(36.0).center(30.0, 30.0);
            if ui.icon_button(b, Icon::Menu, "Menu", false) {
                self.overlay = Some(Overlay::Book { at: (b.x, b.bottom() + 4.0), page: 0, selected: None });
            }
            ui.tip(b, &self.tip(Command::Menu, "Menu"));
        }
        // In a very narrow window the name of the tab needs the room; the menu has the search too.
        let search = !self.focus_mode && ui.size.0 >= 420.0;
        let find = if search { r.take_right(36.0).center(30.0, 30.0) } else { Rect::default() };
        if search && ui.icon_button(find, Icon::Search, "Search files and commands", false) {
            self.run(Command::Palette, ui);
        }
        if search {
            ui.tip(find, &self.tip(Command::Palette, "Search files and commands"));
        }
        if search && self.tab().is_markdown() {
            let page = self.tab().text().is_some_and(|d| d.show != Show::Text);
            let b = r.take_right(36.0).center(30.0, 30.0);
            let (icon, label) = if page { (Icon::Pencil, "Edit the text") } else { (Icon::Eye, "Show the finished page") };
            let c = if self.tab().text().is_some_and(|d| d.show == Show::Split) { Command::SplitPreview } else { Command::Preview };
            if ui.icon_button(b, icon, label, false) {
                self.run(c, ui);
            }
            ui.tip(b, &self.tip(c, label));
        }
        // Some room is always left to move the window by.
        let room = Rect { w: (r.w - 48.0).max(100.0), ..r };
        let tabs: Vec<suite_ui::Tab> = self.tabs.iter().map(|t| suite_ui::Tab { title: t.title(), hint: t.path.as_ref().map_or(String::new(), |p| p.to_string_lossy().into_owned()), modified: t.modified(), key: t.id, saved: t.saved }).collect();
        let hide = self.focus_mode || self.settings.tabs == "never" || self.settings.tabs == "many" && tabs.len() < 2;
        let (used, event) = if hide {
            let t = &tabs[self.current];
            let name = if t.modified { format!("{} (not saved)", t.title) } else { t.title.clone() };
            ui.label(Rect { x: room.x + space::S8, w: room.w - space::S8, ..room }, &name, BODY, c.text_2);
            (0.0, None)
        } else {
            ui.tabs(room, &tabs, self.current, &self.tip(Command::New, "New tab"))
        };
        let dragged = self.pulled.take().is_some();
        match event {
            // The only tab takes its window along.
            Some(TabEvent::Pull(_)) if self.tabs.len() == 1 => {
                ui.mem.active = None;
                let settings = matches!(self.tab().body, Body::Settings);
                self.host.window(if settings { WindowAct::Drag } else { WindowAct::Carry });
            }
            Some(TabEvent::Pull(i)) if self.can_move(i) => self.pulled = Some(self.host.over()),
            Some(TabEvent::Pull(_)) => {}
            Some(TabEvent::Out(i)) if self.can_move(i) && self.host.over() => self.join_other(self.tabs[i].id, true),
            Some(TabEvent::Out(i)) => self.move_out(self.tabs[i].id, Some(ui.input.mouse)),
            Some(TabEvent::Select(i)) => self.select(i),
            Some(TabEvent::Close(i)) => self.close_tab(self.tabs[i].id),
            Some(TabEvent::New) => self.new_tab(),
            Some(TabEvent::List) => self.palette(Search::Tabs, ui),
            Some(TabEvent::Move(a, b)) => {
                let t = self.tabs.remove(a);
                self.tabs.insert(b, t);
                self.current = b;
            }
            Some(TabEvent::Menu(i)) => {
                let t = &self.tabs[i];
                let has = t.path.is_none();
                let path = t.path.clone().unwrap_or_default();
                let on = |l: &str, off| MenuItem { disabled: off, ..MenuItem::new(l, "") };
                let mut items = vec![
                    (MenuItem::new("Close tab", ""), Act::CloseTab(t.id)),
                    (on("Move to a new window", !self.can_move(i)), Act::MoveOut(t.id)),
                    (on("Close other tabs", self.tabs.len() < 2), Act::CloseOthers(t.id)),
                    (MenuItem { keys: self.keys.text(Command::ReopenTab), ..on("Reopen closed tab", self.closed.is_empty()) }, Act::Run(Command::ReopenTab)),
                    (MenuItem { separate: true, ..on("Copy path", has) }, Act::Copy(path.to_string_lossy().into_owned())),
                    (on("Show in the file manager", has), Act::Reveal(path.clone())),
                    (on("Rename...", has), Act::Ask(Prompt::Rename(path))),
                ];
                if !matches!(t.body, Body::Settings) && self.host.others() {
                    items.insert(2, (MenuItem::new("Move to the other window", ""), Act::Join(t.id)));
                }
                self.menu("Tab", ui.input.mouse, items);
            }
            None => {}
        }
        if dragged && self.pulled.is_none() {
            self.host.leave();
        }
        r.take_left(used);
        let id = ui.id("drag");
        let free = Rect { h: whole.h, ..r };
        let a = ui.interact(id, free, false);
        if a.double {
            self.host.window(WindowAct::Maximize);
        } else if ui.input.pressed && a.held {
            ui.mem.active = None;
            self.host.window(WindowAct::Drag);
        }
        ui.end();
    }

    /// A tip with the keys of the command.
    fn tip(&self, c: Command, text: &str) -> String {
        let keys = self.keys.text(c);
        if keys.is_empty() { text.into() } else { format!("{text} ({keys})") }
    }

    fn bar_at(&self, i: usize, ui: &mut Ui) -> (f32, f32) {
        let mut x = space::S4;
        for m in &MENUS[..i] {
            x += ui.measure(m.0, BODY, None).0 + space::S20;
        }
        (x, TOP + BAR)
    }

    fn menu_bar(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        ui.begin("menus", Role::MenuBar, "Menu bar", r);
        for (i, m) in MENUS.iter().enumerate() {
            let at = self.bar_at(i, ui);
            let b = Rect::new(at.0, r.y, ui.measure(m.0, BODY, None).0 + space::S20, r.h);
            let id = ui.id(i);
            let a = ui.interact(id, b, false);
            ui.feel(id, b.inset(0.0, 2.0), 4.0, &a);
            ui.text(b, m.0, BODY, c.text, 0.5);
            ui.node(id, Role::MenuItem, m.0, b, |n| n.add_action(suite_ui::accesskit::Action::Click));
            if a.clicked {
                self.overlay = Some(Overlay::Menu(self.menu_of(i, at)));
            }
        }
        ui.end();
    }

    fn status_bar(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.surface);
        ui.fill(Rect { h: 1.0, ..r }, 0.0, c.border);
        ui.begin("status", Role::Status, "Status bar", r);
        // (name, value, what a click does), from the right.
        let mut parts: Vec<(String, String, Option<Act>)> = Vec::new();
        let words = self.words(ui);
        let t = self.tab();
        match &t.body {
            Body::Text(d) => {
                let (line, col) = d.editor.position();
                parts.push(("Encoding".into(), d.encoding.label().into(), Some(Act::Nothing)));
                parts.push(("Line ends".into(), d.editor.eol_label().into(), Some(Act::Nothing)));
                parts.push(("Zoom".into(), format!("{}%", t.zoom), Some(Act::Run(Command::ZoomReset))));
                parts.push(("Position".into(), format!("Ln {line}, Col {col}"), Some(Act::Run(Command::Goto))));
                parts.extend(words.map(|w| ("Words".into(), w, None)));
                if t.is_markdown() {
                    let now = match d.show {
                        Show::Full => "Preview",
                        Show::Split => "Side by side",
                        Show::Text => "Text",
                    };
                    parts.push(("View".into(), now.into(), Some(Act::Run(if d.show == Show::Split { Command::SplitPreview } else { Command::Preview }))));
                }
            }
            Body::View(v) => parts.extend(v.status().into_iter().rev().map(|(n, v)| (n, v, None))),
            _ => {}
        }
        let mut x = r.right() - space::S8;
        let mut clicked = None;
        for (name, value, act) in &parts {
            x -= ui.measure(value, SMALL, None).0 + space::S16;
            if x <= 60.0 {
                continue;
            }
            let (w, hit) = ui.status(x, r, name, value, act.is_some());
            if hit {
                clicked = Some((name.clone(), act.clone(), x));
            }
            let tip = match name.as_str() {
                "Encoding" => "How the file stores its letters. Click to change it.".into(),
                "Line ends" => "How the file marks the end of a line. Click to change it.".into(),
                "Zoom" => self.tip(Command::ZoomReset, "Back to normal size"),
                "View" if value == "Text" => self.tip(Command::Preview, "Show the finished page"),
                "View" => self.tip(if value == "Preview" { Command::Preview } else { Command::SplitPreview }, "Edit the text"),
                "Position" => self.tip(Command::Goto, "Go to a line"),
                _ => String::new(),
            };
            ui.tip(Rect::new(x, r.y, w, r.h), &tip);
        }
        if let Some((tag, page)) = &self.update {
            let text = format!("Update to {tag}");
            x -= ui.measure(&text, SMALL, None).0 + space::S16;
            if ui.status(x, r, "Update", &text, true).1 {
                clicked = Some((String::new(), Some(Act::External(page.clone())), x));
            }
        }
        if let Some((m, _)) = &self.message {
            let at = Rect::new(r.x + space::S12, r.y, (x - r.x - space::S16).max(0.0), r.h);
            ui.label(at, m, SMALL, c.text_2);
        }
        ui.end();
        match clicked {
            Some((n, _, x)) if n == "Encoding" => {
                let now = self.tab().text().map(|d| d.encoding);
                // The one that fits nearly every file comes first.
                const ALL: [(Encoding, &str); 5] = [
                    (Encoding::Utf8, "Works everywhere and has every letter. Best for most files."),
                    (Encoding::Utf8Bom, "UTF-8 with a mark at the start, for some older Windows programs."),
                    (Encoding::Utf16Le, "Used by some Windows programs. The file is often larger."),
                    (Encoding::Utf16Be, "Rare. Only when another program asks for it."),
                    (Encoding::Ansi, "The old Windows format. Letters of other languages can get lost."),
                ];
                let name = |e: Encoding| if e == Encoding::Utf8 { "UTF-8 (best for most files)" } else { e.label() };
                let mut items = vec![(MenuItem::heading("When you save, write the file as"), Act::Nothing)];
                items.extend(ALL.map(|(e, hint)| (MenuItem { checked: Some(Some(e) == now), one_of: true, hint: hint.into(), ..MenuItem::new(name(e), "") }, Act::Encoding(e))));
                if self.tab().path.is_some() {
                    items.push((MenuItem { separate: true, ..MenuItem::heading("Letters look wrong? Read the file again as") }, Act::Nothing));
                    items.extend(ALL.map(|(e, _)| (MenuItem { hint: format!("Shows the same file, read as {}. The file does not change.", e.label()), ..MenuItem::new(e.label(), "") }, Act::Reopen(e))));
                }
                self.menu_above("Encoding", (x, r.y), items, ui);
            }
            Some((n, _, x)) if n == "Line ends" => {
                let now = self.tab().text().map_or("", |d| d.editor.eol_label());
                let items = [("Windows (CRLF)", "\r\n", "What Windows programs write."), ("Unix (LF)", "\n", "What macOS, Linux and most code use."), ("Macintosh (CR)", "\r", "Only for very old Mac files.")];
                self.menu_above("Line ends", (x, r.y), items.map(|(l, e, hint)| (MenuItem { checked: Some(l == now), one_of: true, hint: hint.into(), ..MenuItem::new(l, "") }, Act::Eol(e))).into(), ui);
            }
            Some((_, Some(act), _)) => self.act(act, ui),
            _ => {}
        }
    }

    fn content(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.editor_bg);
        let id = self.tab().id;
        ui.begin(("tab", id), Role::TabPanel, &self.tab().title(), r);
        match &self.tab().body {
            Body::Text(_) => self.text_tab(ui, r),
            Body::Settings => settings_tab::frame(self, ui, r),
            Body::Gate(..) => self.gate(ui, r),
            Body::View(_) => {
                let Body::View(v) = &mut self.tabs[self.current].body else { unreachable!() };
                let e = v.frame(ui, r);
                self.view_event(e, ui);
            }
        }
        ui.end();
    }

    pub(crate) fn view_event(&mut self, e: Option<np_viewers::Event>, ui: &mut Ui) {
        match e {
            Some(np_viewers::Event::Open(p)) => self.act(Act::Open(p), ui),
            Some(np_viewers::Event::Link(u)) => self.act(Act::External(u), ui),
            Some(np_viewers::Event::Message(m)) => self.say(m),
            None => return,
        }
        ui.out.again = true;
    }
}
