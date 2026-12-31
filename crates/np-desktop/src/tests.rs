//! The whole app without a window, the same on every system. These are the
//! checks of `tests/ui/` for the new interface.

use crate::app::{App, Host, WindowAct};
use crate::commands::Command;
use crate::files::{Body, Show};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use suite_theme::Theme;
use suite_ui::accesskit::Role;
use suite_ui::{Fonts, Harness, Input, Key, Mods, Ui};

static SANS: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/Geist.ttf");
static MONO: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");

/// What the app asked the system for, and what the test answers.
#[derive(Default)]
struct Log {
    acts: Vec<WindowAct>,
    open: Vec<PathBuf>,
    save: Option<PathBuf>,
    said: Vec<String>,
    /// A copy of the moved tab goes here; without it no window opens.
    moved: Option<PathBuf>,
    at: Option<(f32, f32)>,
    /// The mouse is over another window, which takes the tab to `moved`. What was given: dropped, session.
    over: bool,
    given: Vec<(bool, bool)>,
}

struct Fake(Rc<RefCell<Log>>);

/// Knows three mistakes, and one rare word.
struct Words;

impl suite_platform::spell::Checker for Words {
    fn wrong(&self, word: &str) -> bool {
        ["recieve", "teh", "wrold", "neighbour", "neighbourhood"].contains(&word)
    }
    fn suggest(&self, word: &str) -> Vec<String> {
        let of = match word {
            "recieve" => &["receive", "relieve"][..],
            "xylo" => &["xylophone", "silo"],
            _ => &[],
        };
        of.iter().map(|w| w.to_string()).collect()
    }
    fn add(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

impl Host for Fake {
    fn window(&mut self, act: WindowAct) {
        self.0.borrow_mut().acts.push(act);
    }
    fn move_out(&mut self, tab: &Path, at: Option<(f32, f32)>) -> bool {
        let mut log = self.0.borrow_mut();
        log.at = at;
        let Some(to) = &log.moved else { return false };
        std::fs::create_dir_all(to).unwrap();
        for f in std::fs::read_dir(tab).unwrap().flatten() {
            std::fs::copy(f.path(), to.join(f.file_name())).unwrap();
        }
        true
    }
    fn others(&mut self) -> bool {
        self.0.borrow().moved.is_some()
    }
    fn over(&mut self) -> bool {
        self.0.borrow().over
    }
    fn give(&mut self, tab: &Path, dropped: bool, session: bool) -> bool {
        self.0.borrow_mut().given.push((dropped, session));
        self.move_out(tab, None)
    }
    fn open_files(&mut self, _: Option<&Path>) -> Vec<PathBuf> {
        std::mem::take(&mut self.0.borrow_mut().open)
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        self.0.borrow_mut().save.take()
    }
    fn pick_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.borrow_mut().open.pop()
    }
    fn external(&mut self, target: &str) -> Result<(), String> {
        self.0.borrow_mut().said.push(target.into());
        Ok(())
    }
    fn reveal(&mut self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn trash(&mut self, path: &Path) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
    fn print(&mut self, title: &str, text: &str, _: &str, _: f32, _: bool) -> Result<bool, String> {
        self.0.borrow_mut().said.push(format!("print {title}: {text}"));
        Ok(true)
    }
    fn speller(&mut self) -> Option<crate::spell::Make> {
        Some(Box::new(|| Some(Box::new(Words) as _)))
    }
    fn time_date(&mut self) -> String {
        "12:00 1/2/2026".into()
    }
    fn latest(&mut self) -> Option<Receiver<Result<(String, String), String>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(("v99.0.0".into(), "https://example.com/new".into()))).unwrap();
        Some(rx)
    }
}

struct Test {
    h: Harness<App>,
    log: Rc<RefCell<Log>>,
    dir: PathBuf,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn picture(h: &Harness<App>, to: &Path) {
    let (w, height) = h.size;
    let mut b = b"BM".to_vec();
    b.extend([54 + w * height * 4, 0, 54, 40, w, height.wrapping_neg(), 32 << 16 | 1, 0, 0, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
    b.extend(h.px.iter().flat_map(|p| p.to_le_bytes()));
    std::fs::write(to, b).unwrap();
}

fn frame(app: &mut App, ui: &mut Ui) {
    app.frame(ui);
}

fn start(dir: &Path, log: &Rc<RefCell<Log>>) -> Harness<App> {
    let fonts = Fonts::new(&[SANS, MONO], "Geist", "Geist Mono");
    let mut app = App::new(dir.join("config"), Some(dir.join("session")), fonts.clone(), true, Box::new(Fake(log.clone())));
    app.settings.suite_theme = false;
    app.refresh_theme();
    let theme: Theme = (*app.theme).clone();
    Harness::new(app, fonts, theme, (1000, 700), frame)
}

impl Test {
    fn new(name: &str) -> Test {
        let dir = std::env::temp_dir().join(format!("np-next-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let log = Rc::new(RefCell::new(Log::default()));
        Test { h: start(&dir, &log), log, dir }
    }

    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let p = self.dir.join("work").join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    /// Through the Open dialog, as a user does.
    fn open(&mut self, p: &Path) {
        self.log.borrow_mut().open = vec![p.into()];
        self.h.main_key('o');
    }

    /// Opens the folder pane with the work folder.
    fn folder(&mut self) {
        let dir = self.dir.join("work");
        self.h.app.set_folder(dir);
        self.h.idle();
    }

    fn text(&self) -> String {
        String::from_utf16_lossy(&self.h.app.tab().text().expect("a text tab").editor.text())
    }

    /// The middle of a tab: its file can be in the folder pane too.
    fn tab_at(&self, name: &str) -> (f32, f32) {
        let n = self.h.out.tree.iter().find(|n| n.1.role() == Role::Tab && n.1.label() == Some(name)).expect(name);
        let b = n.1.bounds().unwrap();
        (((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    /// Until the speller has answered everything.
    fn answers(&mut self) {
        for _ in 0..500 {
            self.h.idle_there();
            if !self.h.app.speller.as_ref().unwrap().waits() {
                return self.h.idle_there();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("the speller does not answer");
    }

    /// The words that are marked in the open text.
    fn marked(&mut self, at: usize) -> Option<String> {
        self.answers();
        let e = &mut self.h.app.text_mut().unwrap().editor;
        e.select(at..at);
        self.h.idle();
        let e = &self.h.app.tab().text().unwrap().editor;
        e.misspelled_here().map(|r| String::from_utf16_lossy(&e.slice(r)))
    }

    fn at_word(&mut self, at: usize) -> (f32, f32) {
        let b = self.h.app.text_mut().unwrap().editor.word_box(at..at + 2).unwrap();
        (b.x + b.w / 2.0, b.y + b.h / 2.0)
    }

    /// Runs a command from the palette.
    fn command(&mut self, c: Command) {
        self.keys("Mod+Shift+P");
        self.h.type_text(&format!(">{}", c.label()));
        self.h.key(Key::Enter, Mods::default());
    }

    fn keys(&mut self, k: &str) {
        let s = crate::commands::Shortcut::parse(k).unwrap();
        self.h.key(s.key, s.mods);
    }

    fn restart(&mut self) {
        self.h.app.close_window();
        assert_eq!(self.log.borrow_mut().acts.pop(), Some(WindowAct::Close));
        self.h = start(&self.dir, &self.log);
    }
}

#[test]
fn type_save_and_open_again() {
    let mut t = Test::new("save");
    t.h.type_text("hello");
    assert_eq!(t.text(), "hello");
    assert!(t.h.app.title().starts_with("*Untitled"));
    let p = t.dir.join("work").join("a.txt");
    t.log.borrow_mut().save = Some(p.clone());
    t.keys("Mod+S");
    assert_eq!(std::fs::read(&p).unwrap(), b"hello");
    assert_eq!(t.h.app.title(), "a.txt - Notepad");
    // The untouched tab is used up; an open file is not opened twice.
    let b = t.file("b.txt", "\u{feff}x\r\ny");
    t.open(&b);
    t.open(&p);
    t.open(&b);
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt"]);
    t.h.type_text("z");
    t.keys("Mod+S");
    assert_eq!(std::fs::read(&b).unwrap(), "\u{feff}zx\r\ny".as_bytes(), "encoding and line ends stay");
    assert!(!b.with_extension(format!("txt.{}.tmp", std::process::id())).exists());
}

#[test]
fn unsaved_text_comes_back_and_a_closed_tab_asks() {
    let mut t = Test::new("session");
    t.h.type_text("draft");
    let p = t.file("a.md", "# Title\n\ntext\n");
    t.open(&p);
    t.keys("Mod+Alt+M");
    t.restart();
    assert_eq!(t.h.labels(Role::Tab), ["Untitled", "a.md"]);
    assert!(t.h.app.tab().text().is_some_and(|d| d.show == Show::Split), "the split preview is back");
    t.h.click("Untitled");
    assert_eq!(t.text(), "draft");
    t.keys("Mod+W");
    assert!(t.h.has("Save changes to Untitled?"));
    t.h.click("Cancel");
    assert_eq!(t.h.app.tabs.len(), 2);
    t.keys("Mod+W");
    t.h.click("Don't save");
    assert_eq!(t.h.labels(Role::Tab), ["a.md"]);
    t.restart();
    assert_eq!(t.h.labels(Role::Tab), ["a.md"], "what was thrown away stays away");
}

#[test]
fn without_a_session_closing_asks_for_each_tab() {
    let mut t = Test::new("nosession");
    t.h.app.session = None;
    t.h.type_text("one");
    t.keys("Mod+N");
    t.h.type_text("two");
    t.h.app.close_window();
    t.h.idle();
    t.h.click("Don't save");
    assert!(t.log.borrow().acts.is_empty());
    let p = t.dir.join("work").join("two.txt");
    t.log.borrow_mut().save = Some(p.clone());
    t.h.click("Save");
    assert_eq!(std::fs::read(&p).unwrap(), b"two");
    assert_eq!(t.log.borrow().acts, [WindowAct::Close]);
}

#[test]
fn find_replace_and_go_to_line() {
    let mut t = Test::new("find");
    let p = t.file("a.txt", "one two\none three\nOne");
    t.open(&p);
    t.keys("Mod+F");
    t.h.type_text("one");
    assert!(t.h.has("3 results"));
    t.h.click("Match case");
    assert!(t.h.has("2 results"));
    t.h.key(Key::Enter, Mods::default());
    t.keys("Mod+H");
    t.h.click("Replace with");
    t.h.type_text("1");
    t.h.click("Replace all");
    assert_eq!(t.text(), "1 two\n1 three\nOne");
    t.h.key(Key::Escape, Mods::default());
    assert!(!t.h.has("Find next") && !t.h.app.find.open);
    t.keys("Mod+Z");
    assert_eq!(t.text(), "one two\none three\nOne", "one step back, and the text has the keyboard again");
    t.keys("Mod+G");
    t.h.type_text("99");
    t.h.key(Key::Enter, Mods::default());
    assert!(t.h.has("The line number is beyond the total number of lines."));
    t.h.main_key('a');
    t.h.type_text("3");
    t.h.key(Key::Enter, Mods::default());
    assert_eq!(t.h.app.tab().text().unwrap().editor.position(), (3, 1));
}

#[test]
fn menus_palette_and_changed_keys_run_commands() {
    let mut t = Test::new("commands");
    t.h.click("Menu");
    t.h.click("View");
    t.h.click("Word wrap");
    assert!(!t.h.app.settings.wrap);
    assert!(std::fs::read_to_string(t.dir.join("config/settings.toml")).unwrap().contains("word_wrap = false"));
    t.command(Command::MenuBar);
    t.h.click("Edit");
    assert!(t.h.has("Undo"));
    t.h.key(Key::Right, Mods::default());
    assert!(t.h.has("Word wrap") && !t.h.has("Undo"), "Right opens the menu beside it");
    t.h.key(Key::Escape, Mods::default());
    t.keys("Mod+,");
    t.h.click("Search settings");
    t.h.type_text("time and");
    t.h.click("F5");
    t.keys("Ctrl+Alt+T");
    t.keys("Mod+N");
    t.keys("Ctrl+Alt+T");
    assert_eq!(t.text(), "12:00 1/2/2026");
}

#[test]
fn a_theme_choice_changes_the_colors() {
    let mut t = Test::new("theme");
    let before = t.h.app.theme.colors.bg;
    t.command(Command::DarkMode);
    assert_ne!(t.h.app.theme.colors.bg, before);
    t.command(Command::NewTheme);
    assert_eq!(t.h.app.tab().title(), "my-theme.toml");
    let text = t.text().replace(&format!("#{:06X}", t.h.app.theme.colors.accent), "#ff0088");
    t.h.main_key('a');
    t.h.clip.0 = Some(text);
    t.h.main_key('v');
    t.keys("Mod+S");
    assert_eq!(t.h.app.theme.colors.accent, 0xff0088, "saving the file changes the app at once");
}

#[test]
fn files_that_are_not_text_ask_first_or_show_in_a_viewer() {
    let mut t = Test::new("kinds");
    let p = t.file("x.bin", b"\0\x01abc\0\0\0\0\0\0\0\0\0\0\0\0");
    t.open(&p);
    assert!(t.h.has("Notepad can't show this file"));
    t.h.click("Show the bytes");
    assert!(t.text().starts_with("00000000  00 01 61 62"));
    t.h.type_text("q");
    assert!(t.text().starts_with("00000000"), "read only");
    let p = t.file("t.csv", "name,age\nAnn,3\n");
    t.open(&p);
    assert!(matches!(t.h.app.tab().body, Body::View(_)));
    t.keys("Mod+Shift+M");
    assert_eq!(t.text(), "name,age\nAnn,3\n");
    let p = t.file("m.json", "{\"a\":[1,2]}");
    t.open(&p);
    assert!(t.text().lines().count() > 3 && !t.h.app.tab().modified(), "minified JSON opens formatted");
    let p = t.file("l.txt", ".LOG\n");
    t.open(&p);
    assert_eq!(t.text(), ".LOG\n\n12:00 1/2/2026\n");
}

#[test]
fn a_change_by_another_program_is_noticed() {
    let mut t = Test::new("change");
    let p = t.file("a.txt", "one");
    t.open(&p);
    std::fs::write(&p, "one two").unwrap();
    t.h.app.focused();
    t.h.idle();
    assert_eq!(t.text(), "one two");
    t.h.type_text("mine ");
    std::fs::write(&p, "theirs, longer").unwrap();
    t.h.app.focused();
    t.h.idle();
    t.h.click("Keep mine");
    assert_eq!(t.text(), "mine one two");
    // Following the end of a log.
    let p = t.file("log.txt", "a\n");
    t.open(&p);
    t.command(Command::FollowTail);
    std::fs::write(&p, "a\nb\n").unwrap();
    t.h.now += Duration::from_secs(1);
    t.h.idle();
    assert_eq!(t.text(), "a\nb\n");
}

#[test]
fn the_folder_pane_opens_makes_and_renames_files() {
    let mut t = Test::new("folder");
    std::fs::create_dir(t.dir.join("work/sub")).unwrap();
    t.file("sub/deep.txt", "deep");
    let p = t.file("a.txt", "a");
    t.open(&p);
    assert_eq!(t.h.labels(Role::ListBoxOption), ["sub", "a.txt"]);
    t.h.click("sub");
    t.h.click("deep.txt");
    assert_eq!(t.text(), "deep");
    let node = t.h.out.tree.iter().find(|n| n.1.label() == Some("deep.txt") && n.1.role() == Role::ListBoxOption).unwrap();
    let row = (100.0, node.1.bounds().unwrap().y0 as f32 + 14.0);
    t.h.send(Input { mouse: row, right: true, ..Input::default() });
    t.h.click("Rename...");
    t.h.main_key('a');
    t.h.type_text("new.txt");
    t.h.key(Key::Enter, Mods::default());
    assert!(t.dir.join("work/sub/new.txt").exists());
    assert_eq!(t.h.app.tab().title(), "new.txt", "the open tab follows");
    // The palette finds files of the folder.
    t.keys("Mod+Shift+P");
    for _ in 0..500 {
        t.h.idle();
        if t.h.out.wake.is_none_or(|w| w > t.h.now + Duration::from_millis(100)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    t.h.type_text("a.txt");
    t.h.key(Key::Enter, Mods::default());
    assert_eq!(t.h.app.tab().title(), "a.txt");
}

#[test]
fn an_update_shows_in_the_status_bar() {
    let mut t = Test::new("update");
    t.h.app.start_update_check();
    t.h.idle();
    t.h.click("Update");
    assert_eq!(t.log.borrow().said, ["https://example.com/new"]);
}

#[test]
fn layout_choices_move_and_hide_the_parts() {
    let mut t = Test::new("layout");
    let file = t.file("a.txt", "one");
    t.open(&file);
    let pane = |t: &Test| t.h.out.tree.iter().find(|n| n.1.label() == Some("Folder pane")).and_then(|n| n.1.bounds()).map(|b| b.x0);
    assert_eq!(pane(&t), Some(0.0));
    t.h.app.change(|s| {
        s.pane_side = "right".into();
        s.tabs = "never".into();
        s.density = "compact".into();
    });
    t.h.idle();
    assert!(pane(&t).unwrap() > 300.0);
    assert!(!t.h.has("New tab"));
    let row = t.h.out.tree.iter().find(|n| n.1.role() == Role::ListBoxOption).unwrap().1.bounds().unwrap();
    assert_eq!(row.height(), 24.0);
    t.keys("F11");
    assert!(pane(&t).is_none() && !t.h.has("Status bar"));
    // A Mac draws this button itself.
    assert_eq!(t.h.has("Close window"), !cfg!(target_os = "macos"));
    t.h.type_text("x");
    t.keys("F11");
    assert!(pane(&t).is_some() && t.h.app.tab().modified(), "typing goes on in focus mode");
}

#[test]
fn the_wheel_zooms_with_the_main_key() {
    let mut t = Test::new("wheel");
    let mods = if cfg!(target_os = "macos") { Mods { logo: true, ..Mods::default() } } else { Mods { ctrl: true, ..Mods::default() } };
    for (notches, zoom) in [(-1.0, 110), (-0.5, 110), (-0.5, 120), (2.0, 100)] {
        t.h.send(Input { mods, wheel: (0.0, notches * 54.0), mouse: (600.0, 300.0), ..Input::default() });
        assert_eq!(t.h.app.tab().zoom, zoom);
    }
}

#[test]
fn the_first_start_takes_over_the_classic_tabs_once() {
    use crate::takeover;
    use np_core::session::{self, Session, TabEntry};
    let t = Test::new("takeover");
    let long = t.file("long.txt", "line\n".repeat(500));
    let (from, to) = (t.dir.join("classic"), t.dir.join("session"));
    let tab = |buf_id, path: Option<&Path>, has_buffer, line| TabEntry { buf_id, path: path.map(|p| p.to_string_lossy().into_owned()), has_buffer, modified: has_buffer, encoding: 4, sel_start: 2, sel_end: 4, first_visible_line: line, zoom: 120, preview_open: false, split_preview: false, disk_stamp: None };
    let old = Session { active_tab: 2, next_buf_id: 10, tabs: vec![tab(1, None, true, 0), tab(3, None, false, 0), tab(4, Some(&long), false, 250), tab(9, None, true, 0)] };
    session::save_manifest(&from, &old).unwrap();
    session::save_buffer(&from, 1, &"my notes ü".encode_utf16().collect::<Vec<_>>()).unwrap();
    session::save_buffer(&from, 9, &"more".encode_utf16().collect::<Vec<_>>()).unwrap();
    let before = std::fs::read(from.join("session.bin")).unwrap();
    // This window already has a tab with unsaved text: it stays.
    session::save_manifest(&to, &Session { active_tab: 0, next_buf_id: 5, tabs: vec![tab(4, None, true, 0)] }).unwrap();
    session::save_buffer(&to, 4, &"mine".encode_utf16().collect::<Vec<_>>()).unwrap();

    // The classic app still runs.
    let lock = suite_platform::lock::take(&from.join("session.lock")).unwrap();
    assert!(!takeover::tabs(&from, &to, true).unwrap());
    drop(lock);
    assert!(takeover::tabs(&from, &to, true).unwrap());
    assert!(takeover::tabs(&from, &to, true).unwrap());

    let mut h = start(&t.dir, &t.log);
    let texts: Vec<String> = h.app.tabs.iter().map(|t| String::from_utf16_lossy(&t.text().unwrap().editor.text())).collect();
    assert_eq!((texts.len(), texts[0].as_str(), texts[1].as_str(), texts[3].as_str()), (4, "mine", "my notes ü", "more"));
    assert!(h.app.tabs[1].modified() && !h.app.tabs[2].modified());
    assert_eq!((h.app.tabs[2].path.as_ref(), h.app.tabs[2].zoom), (Some(&long), 120));
    let Body::Text(d) = &mut h.app.tabs[2].body else { panic!() };
    assert!((0.4..0.6).contains(&d.editor.scroll_fraction()), "{}", d.editor.scroll_fraction());
    // The old session is as it was, for a way back.
    assert_eq!(std::fs::read(from.join("session.bin")).unwrap(), before);
    assert!(session::load_buffer(&from, 1).is_some());

    // The user closes it: it doesn't come back.
    h.app.save_session();
    assert!(takeover::tabs(&from, &to, true).unwrap());
    assert_eq!(session::load_manifest(&to).unwrap().tabs.len(), 4);
}

#[test]
fn a_session_that_cannot_be_read_is_tried_again() {
    let t = Test::new("takeover-bad");
    let (from, to) = (t.dir.join("classic"), t.dir.join("session"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::write(from.join("session.bin"), "RNPS?").unwrap();
    assert!(crate::takeover::tabs(&from, &to, true).is_err());
    assert!(!to.join("from-classic").exists());
    // Nothing to take over at all.
    assert!(crate::takeover::tabs(&t.dir.join("none"), &to, false).unwrap());
}

#[test]
fn a_right_click_in_the_text_opens_its_menu() {
    let mut t = Test::new("textmenu");
    let p = t.file("a.txt", "one two");
    t.open(&p);
    let at = (320.0, 52.0);
    let right = |t: &mut Test| t.h.send(Input { mouse: at, right: true, ..Input::default() });
    right(&mut t);
    let off = |t: &Test, l: &str| t.h.find(l).unwrap().1.is_disabled();
    assert!(off(&t, "Cut") && off(&t, "Copy") && !off(&t, "Paste"), "nothing is selected");
    t.h.click("Select all");
    right(&mut t);
    assert!(!off(&t, "Copy"), "a right click on the selection keeps it");
    t.h.click("Cut");
    assert_eq!((t.text().as_str(), t.h.clip.0.as_deref()), ("", Some("one two")));
    right(&mut t);
    t.h.click("Paste");
    t.h.type_text("!");
    assert_eq!(t.text(), "one two!", "the text has the keyboard again");
}

#[test]
fn a_closed_tab_comes_back_with_its_text() {
    let mut t = Test::new("reopen");
    let (a, b) = (t.file("a.txt", "a"), t.file("b.txt", "b"));
    t.open(&a);
    t.open(&b);
    t.keys("Mod+N");
    t.h.type_text("draft");
    t.keys("Mod+W");
    t.h.click("Don't save");
    t.h.click_at(t.tab_at("a.txt"));
    t.keys("Mod+W");
    assert_eq!(t.h.labels(Role::Tab), ["b.txt"]);
    t.keys("Mod+Shift+T");
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt"], "in its old place");
    assert_eq!(t.h.app.tab().title(), "a.txt");
    t.keys("Mod+Shift+T");
    assert_eq!((t.text().as_str(), t.h.app.tab().modified()), ("draft", true), "also what was not saved");
    t.keys("Mod+W");
    assert!(t.h.has("Save changes to Untitled?"), "and it asks again");
    t.h.click("Cancel");
    // An open file comes back only once.
    t.h.click_at(t.tab_at("a.txt"));
    t.keys("Mod+W");
    t.open(&a);
    t.keys("Mod+Shift+T");
    assert_eq!(t.h.labels(Role::Tab).iter().filter(|l| *l == "a.txt").count(), 1);
}

#[test]
fn the_folder_pane_marks_the_open_file_and_sees_new_ones() {
    let mut t = Test::new("pane");
    let p = t.file("a.txt", "a");
    t.file("b.txt", "b");
    t.open(&p);
    let chosen = |t: &Test| t.h.out.tree.iter().filter(|n| n.1.role() == Role::ListBoxOption && n.1.is_selected() == Some(true)).filter_map(|n| n.1.label().map(str::to_string)).collect::<Vec<_>>();
    assert_eq!(chosen(&t), ["a.txt"]);
    let at = t.h.place("b.txt");
    t.h.send(Input { mouse: at, right: true, ..Input::default() });
    assert_eq!(chosen(&t), ["a.txt"], "a right click is not a choice");
    t.h.key(Key::Escape, Mods::default());
    // Another program makes a file.
    t.file("c.txt", "c");
    for _ in 0..500 {
        t.h.now += Duration::from_millis(500);
        t.h.idle();
        if t.h.has("c.txt") {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("the new file never shows");
}

/// No two buttons or fields lie on each other, and none leaves the window.
fn apart(t: &Test, what: &str) {
    let (w, h) = t.h.size;
    let boxes: Vec<_> = t.h.out.tree.iter().filter(|n| matches!(n.1.role(), Role::Button | Role::TextInput | Role::Tab) && !n.1.is_disabled()).map(|n| (n.1.label().unwrap_or("").to_string(), n.1.bounds().unwrap())).filter(|b| b.1.width() > 0.0).collect();
    for (i, (name, a)) in boxes.iter().enumerate() {
        assert!(a.x0 >= -0.5 && a.x1 <= w as f64 + 0.5 && a.y1 <= h as f64 + 0.5, "{what}: {name} is outside: {a:?}");
        for (other, b) in &boxes[..i] {
            let over = a.x0 + 0.5 < b.x1 && b.x0 + 0.5 < a.x1 && a.y0 + 0.5 < b.y1 && b.y0 + 0.5 < a.y1;
            assert!(!over, "{what}: {name} is on {other}");
        }
    }
}

#[test]
fn find_and_tabs_fit_in_a_small_window() {
    let mut t = Test::new("small");
    for i in 0..15 {
        let p = t.file(&format!("a long file name {i}.txt"), "one two one");
        t.open(&p);
    }
    let width = |t: &Test| t.h.out.tree.iter().filter(|n| n.1.role() == Role::Tab).map(|n| n.1.bounds().unwrap()).filter(|b| b.width() > 0.0).map(|b| b.width() as i32).max().unwrap();
    assert!(width(&t) >= 120, "a name can be read");
    // The button for all tabs finds one that is out of sight.
    t.h.click("All open tabs");
    t.h.type_text("name 3");
    t.h.key(Key::Enter, Mods::default());
    assert_eq!(t.h.app.tab().title(), "a long file name 3.txt");
    t.keys("Mod+H");
    t.h.type_text("one");
    for w in [1000, 700, 520, 480, 360] {
        t.h.size = (w, 500);
        t.h.idle();
        t.h.idle();
        assert!(t.h.has("Replace all") && t.h.has("Next result (Enter)"));
        apart(&t, &format!("{w} wide"));
    }
    t.h.click("Replace with");
    t.h.type_text("1");
    t.h.click("Replace all");
    assert_eq!(t.text(), "1 two 1");
}

#[test]
fn the_search_groups_its_results() {
    let mut t = Test::new("groups");
    let p = t.file("a.txt", "a");
    t.open(&p);
    t.keys("Mod+Shift+P");
    assert!(t.h.has("Recent files") && t.h.has("Commands"));
    let high = |t: &Test| t.h.find("Results").unwrap().1.bounds().unwrap().height();
    let all = high(&t);
    t.h.type_text("word wrap");
    assert!(high(&t) < all / 2.0, "the box fits its rows");
    // The heading is skipped: Enter runs the first result.
    t.h.key(Key::Up, Mods::default());
    t.h.key(Key::Enter, Mods::default());
    assert!(!t.h.app.settings.wrap);
    t.keys("Mod+Shift+P");
    t.h.type_text("qqqq");
    assert!(t.h.has("Nothing found."));
    t.h.key(Key::Enter, Mods::default());
    t.h.key(Key::Escape, Mods::default());
    // From the button too the keyboard is in the search.
    t.h.click("Search files and commands");
    t.h.type_text("dark");
    assert!(t.text() == "a" && !t.h.has("Recent files"));
}

#[test]
fn a_button_says_what_it_does_when_the_mouse_rests() {
    let mut t = Test::new("tips");
    let p = t.file("a.txt", "a");
    t.open(&p);
    let tips = |t: &Test| t.h.labels(Role::Tooltip);
    let rest = |t: &mut Test, at| {
        t.h.mouse_move(at, false);
        assert_eq!(tips(t), [""; 0], "not at once");
        t.h.now += Duration::from_secs(1);
        t.h.send(Input { mouse: at, ..Input::default() });
    };
    let at = t.h.place("New tab");
    rest(&mut t, at);
    assert!(tips(&t)[0].starts_with("New tab ("), "{:?}", tips(&t));
    let at = t.tab_at("a.txt");
    rest(&mut t, at);
    assert_eq!(tips(&t), [p.to_string_lossy()]);
    // A click means that the user knows it. The mouse has to leave first.
    t.h.click_at(at);
    t.h.now += Duration::from_secs(1);
    t.h.send(Input { mouse: at, ..Input::default() });
    assert_eq!(tips(&t), [""; 0]);
}

#[test]
fn the_settings_have_pages_and_colors_to_click() {
    let mut t = Test::new("pages");
    t.keys("Mod+,");
    assert!(t.h.has("Accent color") || t.h.has("Purple"));
    assert!(!t.h.has("Word wrap in code files"));
    t.h.click("Purple");
    let purple = Theme::builtin(suite_theme::App::Forma, t.h.app.theme.mode).colors.accent;
    assert_eq!(t.h.app.theme.colors.accent, purple);
    t.h.click("The theme's own color");
    assert_ne!(t.h.app.theme.colors.accent, purple);
    t.h.click("Another color...");
    t.h.type_text("#12");
    t.h.click("Use it");
    assert!(t.h.app.settings.accent.is_empty(), "not a color yet");
    t.h.main_key('a');
    t.h.type_text("#336699");
    t.h.click("Use it");
    assert_eq!(t.h.app.settings.accent, "#336699");
    assert!(t.h.has("Your own color"));
    for page in ["Text", "Files", "Shortcuts"] {
        t.h.click(page);
        for w in [1000, 480, 360] {
            t.h.size = (w, 500);
            t.h.idle();
            t.h.idle();
        }
        t.h.size = (1000, 700);
        t.h.idle();
    }
    assert!(t.h.has("Save all"));
    // The search looks on every page.
    t.h.click("Search settings");
    t.h.type_text("code");
    assert!(t.h.has("Word wrap in code files") && t.h.has("Color the code"));
}

#[test]
fn text_wraps_and_counts_its_words_but_code_does_not() {
    let mut t = Test::new("words");
    let p = t.file("a.txt", "one two\n three 漢字");
    t.open(&p);
    let wraps = |t: &Test| t.h.app.tab().text().unwrap().editor.wrap();
    assert!(wraps(&t));
    assert!(t.h.has("5 words"));
    t.keys("Shift+Right");
    assert!(t.h.has("1 of 5 words"));
    t.keys("End");
    t.h.type_text(" x");
    assert!(t.h.has("5 words"), "typing goes first");
    t.h.now += Duration::from_secs(1);
    t.h.idle();
    assert!(t.h.has("6 words"));
    let p = t.file("a.rs", "fn main() {}");
    t.open(&p);
    assert!(!wraps(&t) && !t.h.has("Words"));
    t.keys("Alt+Z");
    assert!(wraps(&t) && t.h.app.settings.wrap && t.h.app.settings.wrap_code, "each has its own switch");
}

#[test]
fn the_encoding_menu_explains_itself() {
    let mut t = Test::new("encoding");
    let p = t.file("a.txt", "caf\u{e9}");
    t.open(&p);
    t.h.click("Encoding");
    t.h.click("UTF-8 with BOM");
    // The last one is the group that reads the file again; the text was not changed, so nothing is asked.
    assert_eq!(t.h.app.tab().text().unwrap().encoding.label(), "UTF-8 with BOM");
    t.h.click("Line ends");
    t.h.click("Windows (CRLF)");
    t.h.idle();
    apart(&t, "status bar");
}

/// Alone in the environment variable: no other test reads it.
#[cfg(windows)]
#[test]
fn the_first_start_takes_over_the_classic_settings() {
    use crate::settings::{Settings, State};
    let t = Test::new("takeover-settings");
    let key = format!(r"Software\devDocs404\NotepadTest-{}", std::process::id());
    let reg = |args: &[&str]| assert!(std::process::Command::new("reg").args(args).output().unwrap().status.success(), "{args:?}");
    let full = format!(r"HKCU\{key}");
    for (name, kind, value) in [("fWrap", "REG_DWORD", "1"), ("fDarkMode", "REG_DWORD", "0"), ("lfFaceName", "REG_SZ", "Consolas"), ("iPointSize", "REG_DWORD", "125"), ("iFolderPaneWidth", "REG_DWORD", "300"), ("FolderRoot", "REG_SZ", r"C:\a b"), ("fFolderRootChosen", "REG_DWORD", "1"), ("RecentFiles", "REG_MULTI_SZ", r"C:\1 ü.txt\0C:\2.txt")] {
        reg(&["add", &full, "/v", name, "/t", kind, "/d", value, "/f"]);
    }
    std::env::set_var("NOTEPAD_KEY", &key);
    let (config, preview) = (t.dir.join("new"), t.dir.join("preview"));
    std::fs::create_dir_all(preview.join("themes")).unwrap();
    std::fs::write(preview.join("themes").join("mine.toml"), "x").unwrap();
    std::fs::write(preview.join("keys.toml"), "k").unwrap();
    std::fs::write(preview.join("settings.toml"), "word_wrap = false\n").unwrap();
    let done = crate::takeover::settings(&config, &preview);
    reg(&["delete", &full, "/f"]);
    std::env::remove_var("NOTEPAD_KEY");
    done.unwrap();
    let read = |f: &str| std::fs::read_to_string(config.join(f)).unwrap();
    assert_eq!(Settings::parse(&read("settings.toml")), Settings { wrap: true, mode: "light".into(), face: "Consolas".into(), size: 12.5, ..Settings::default() });
    let s = State::parse(&read("state.toml"));
    assert_eq!((s.pane_width, s.folder, s.recent), (300.0, Some(PathBuf::from(r"C:\a b")), vec![PathBuf::from(r"C:\1 ü.txt"), PathBuf::from(r"C:\2.txt")]));
    assert_eq!((read("keys.toml").as_str(), read("themes/mine.toml").as_str()), ("k", "x"));
}

#[test]
fn files_from_a_second_start_open_as_tabs_here() {
    let mut t = Test::new("handed");
    let (a, b) = (t.file("a.txt", "one"), t.file("b.txt", "two"));
    t.h.app.open_from_outside(std::slice::from_ref(&a), None);
    t.h.type_text("x");
    t.h.click("Menu");
    t.h.app.open_from_outside(&[b, a], None);
    t.h.idle();
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt"], "nothing opens twice");
    assert_eq!(t.text(), "xone", "typed text stays");
    assert!(!t.h.has("Recent files..."), "an open menu doesn't cover the file");
    // Started without a file: one empty tab, not one more each time.
    t.h.app.open_from_outside(&[], None);
    t.h.app.open_from_outside(&[], None);
    t.h.idle();
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt", "Untitled"]);
}

#[test]
fn files_that_cannot_be_shown_stay_out_of_the_way() {
    let mut t = Test::new("unsupported");
    let (note, song, tool) = (t.file("a.txt", "a"), t.file("song.mp3", b"\0\0"), t.file("tool.exe", b"MZ\0\0"));
    t.file("b.txt", "b");
    t.open(&note);
    t.open(&song);
    t.h.click("Open in another app");
    assert_eq!(t.log.borrow().said, [song.to_string_lossy()]);
    t.open(&tool);
    assert!(!t.h.has("Open in another app"), "a program would run");
    t.h.click("b.txt");
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt"], "looking at one leaves no tab behind");
    assert!(!t.h.app.state.recent.contains(&song) && !t.h.app.state.recent.contains(&tool));
    t.h.app.change(|s| s.unsupported = "hide".into());
    t.h.idle();
    assert_eq!(t.h.labels(Role::ListBoxOption), ["a.txt", "b.txt"]);
}

#[test]
fn a_tab_moves_to_its_own_window_with_its_text() {
    let mut t = Test::new("move");
    let (a, b) = (t.file("a.txt", "one"), t.file("b.txt", "two"));
    t.open(&a);
    let mv = Command::MoveTab;
    assert!(!t.h.app.can_move(0), "the only tab stays");
    t.open(&b);
    t.h.type_text("new ");
    let from = t.tab_at("b.txt");
    // No window came: nothing is lost.
    t.command(mv);
    t.h.click("OK");
    assert_eq!(t.text(), "new two");
    let to = t.dir.join("moved");
    t.log.borrow_mut().moved = Some(to.clone());
    // Let go in the strip, or Escape: it stays.
    let out = (from.0, 300.0);
    t.h.mouse_down(from, 1);
    t.h.mouse_move(out, true);
    assert!(t.h.has("Let go to open it in a new window"));
    t.h.mouse_move(from, true);
    assert!(!t.h.has("Let go to open it in a new window"));
    t.h.mouse_up(from);
    t.h.mouse_down(from, 1);
    t.h.mouse_move(out, true);
    t.h.send(Input { mouse: out, down: true, key: Some(Key::Escape), ..Input::default() });
    t.h.mouse_up(out);
    assert_eq!(t.h.labels(Role::Tab), ["a.txt", "b.txt"]);
    t.h.mouse_down(from, 1);
    t.h.mouse_move(out, true);
    t.h.mouse_up(out);
    assert_eq!(t.h.labels(Role::Tab), ["a.txt"]);
    assert_eq!(t.log.borrow().at, Some(out));
    assert!(!t.h.app.config.join("moving").read_dir().unwrap().any(|_| true), "no copy of the text stays");
    t.restart();
    assert_eq!(t.h.labels(Role::Tab), ["a.txt"], "it doesn't come back here");
    // The new window.
    t.h.app.session = None;
    assert!(t.h.app.take_tab(&to));
    t.h.idle();
    assert_eq!(t.h.labels(Role::Tab), ["b.txt"]);
    assert_eq!((t.text().as_str(), t.h.app.tab().modified(), t.h.app.must_ask()), ("new two", true, true));
    assert!(!t.h.app.take_tab(&to), "only one window gets it");
    assert_eq!(std::fs::read(&b).unwrap(), b"two", "the file is as it was");
}

#[test]
fn a_tab_joins_another_window_with_its_text() {
    let mut t = Test::new("join");
    let (a, b) = (t.file("a.txt", "one"), t.file("b.txt", "two"));
    t.open(&a);
    t.open(&b);
    t.h.type_text("new ");
    let (from, out) = (t.tab_at("b.txt"), (300.0, 300.0));
    let drop_it = |t: &mut Test| {
        t.h.mouse_down(from, 1);
        t.h.mouse_move(out, true);
        assert!(t.h.has("Let go to move it to that window"));
        t.h.mouse_up(out);
    };
    // The other window did not take it: nothing is lost.
    t.log.borrow_mut().over = true;
    drop_it(&mut t);
    t.h.click("OK");
    assert_eq!((t.text().as_str(), t.h.app.tabs.len()), ("new two", 2));
    let to = t.dir.join("moved");
    t.log.borrow_mut().moved = Some(to.clone());
    drop_it(&mut t);
    assert_eq!(t.h.labels(Role::Tab), ["a.txt"]);
    assert_eq!(t.log.borrow().given, [(true, false); 2]);
    assert!(!t.log.borrow().acts.contains(&WindowAct::Close));

    // The other window, which has the same file open.
    let mut o = Test::new("join2");
    o.open(&a);
    o.open(&b);
    o.h.app.tab_over = true;
    o.h.idle();
    assert!(o.h.has("Let go to add the tab here"));
    assert!(o.h.app.add_tab(&to));
    o.h.idle();
    assert!(!o.h.has("Let go to add the tab here"));
    assert_eq!(o.h.labels(Role::Tab), ["a.txt", "b.txt", "Untitled"], "the text that is not in the file has no name");
    assert_eq!((o.text().as_str(), o.h.app.tab().modified()), ("new two", true));
    assert!(!o.h.app.add_tab(&to), "only once");
    let mut ids: Vec<u64> = o.h.app.tabs.iter().map(|t| t.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 3);
    o.restart();
    assert_eq!(o.text(), "new two", "it stays for the next start");

    // The last tab, from the menu: its window closes, and leaves nothing for the next start.
    std::fs::remove_dir_all(&to).unwrap();
    t.h.send(Input { mouse: t.h.place("a.txt"), ..Input::default() });
    let at = t.tab_at("a.txt");
    t.h.send(Input { mouse: at, right: true, ..Input::default() });
    t.h.click("Move to the other window");
    assert_eq!(t.log.borrow().given.last(), Some(&(false, true)));
    assert_eq!(t.log.borrow().acts.last(), Some(&WindowAct::Close));
    t.restart();
    assert_eq!(t.h.labels(Role::Tab), ["Untitled"]);
    // A window with only an empty tab gets it in its place, and now keeps the session.
    let session = t.dir.join("other-session");
    t.h.app.session = None;
    assert!(t.h.app.add_tab(&to));
    assert_eq!(t.h.app.tabs.len(), 1);
    t.h.type_text("x");
    t.h.app.keep_session(session.clone());
    assert!(!t.h.app.must_ask() && session.join("session.bin").exists());
}

#[test]
fn an_empty_tab_moves_and_the_only_one_drags_its_window() {
    let mut t = Test::new("moveempty");
    t.h.app.settings.menu_bar = false;
    let at = t.tab_at("Untitled");
    t.h.mouse_down(at, 1);
    t.h.mouse_move((at.0, 300.0), true);
    assert_eq!(t.log.borrow().acts, [WindowAct::Carry]);
    t.h.mouse_up(at);
    t.keys("Mod+N");
    let to = t.dir.join("moved");
    t.log.borrow_mut().moved = Some(to.clone());
    t.command(Command::MoveTab);
    assert_eq!(t.h.app.tabs.len(), 1);
    assert!(t.h.app.take_tab(&to));
    assert_eq!(t.h.app.tabs.len(), 1);
}

#[test]
fn a_dragged_tab_stays_under_the_mouse() {
    let mut t = Test::new("reorder");
    for n in ["a.txt", "b.txt", "c.txt"] {
        let p = t.file(n, n);
        t.open(&p);
    }
    let (a, c) = (t.tab_at("a.txt"), t.tab_at("c.txt"));
    t.h.mouse_down(a, 1);
    for i in 0..=20 {
        t.h.mouse_move((a.0 + (c.0 - a.0) * i as f32 / 20.0, a.1), true);
    }
    for i in 0..5 {
        t.h.mouse_move((c.0 + i as f32, c.1), true);
        assert_eq!(t.h.labels(Role::Tab), ["b.txt", "c.txt", "a.txt"]);
    }
    t.h.mouse_up(c);
    assert_eq!(t.text(), "a.txt");
}

/// Pictures to look at, in the folder NP_PICTURES: `cargo test -p np-desktop pictures -- --ignored`.
#[test]
#[ignore]
fn pictures() {
    let to = PathBuf::from(std::env::var_os("NP_PICTURES").expect("NP_PICTURES"));
    let save = |t: &Test, name: &str| picture(&t.h, &to.join(format!("{name}.bmp")));
    for mode in ["dark", "light"] {
        let mut t = Test::new(&format!("pictures-{mode}"));
        t.h.app.change(|s| s.mode = mode.into());
        t.h.theme = (*t.h.app.theme).clone();
        for f in ["app.exe", "song.mp3", "photo.png", "sheet.csv", "setup.msi"] {
            t.file(f, b"\0\0\0\0");
        }
        let p = t.file("notes.md", "# Notes\n\nSome text to look at.\n\n- one\n- two\n");
        t.open(&p);
        t.h.click("Menu");
        save(&t, &format!("{mode}-menu"));
        t.h.click("View");
        t.h.mouse_move(t.h.place("Word wrap"), false);
        save(&t, &format!("{mode}-view"));
        t.h.key(Key::Escape, Mods::default());
        let p = t.dir.join("work").join("setup.msi");
        t.open(&p);
        save(&t, &format!("{mode}-gate"));
        let p = t.dir.join("work").join("song.mp3");
        t.open(&p);
        save(&t, &format!("{mode}-song"));
        let at = t.tab_at("song.mp3");
        t.h.mouse_down(at, 1);
        t.h.mouse_move((at.0 + 60.0, 160.0), true);
        save(&t, &format!("{mode}-pull"));
        t.h.mouse_move(at, true);
        t.h.mouse_up(at);
        t.h.send(Input { mouse: at, right: true, ..Input::default() });
        save(&t, &format!("{mode}-tabmenu"));
        t.h.key(Key::Escape, Mods::default());
        let shot = |t: &mut Test, name: &str| save(t, &format!("{mode}-{name}"));
        let rest = |t: &mut Test, at| {
            t.h.mouse_move(at, false);
            t.h.now += Duration::from_secs(1);
            t.h.send(Input { mouse: at, ..Input::default() });
        };
        let p = t.file("Meeting notes.md", "# Meeting notes\n\nWe met on **Tuesday** to talk about the *new design*. Everyone agreed that long lines should wrap at the edge of the window, so that nobody has to scroll sideways to read them.\n\n## To do\n\n- [x] Pick the colors\n- [ ] Ask `design` for icons\n- See the [plan](https://example.com)\n\n> Keep it simple.\n\n```rust\nfn main() {}\n```\n");
        t.open(&p);
        t.keys("Down");
        t.h.key(Key::End, Mods { shift: true, ..Mods::default() });
        t.h.send(Input { mouse: (520.0, 100.0), right: true, ..Input::default() });
        shot(&mut t, "textmenu");
        t.h.key(Key::Escape, Mods::default());
        t.h.type_text("x");
        t.keys("Mod+W");
        shot(&mut t, "save");
        t.h.click("Cancel");
        t.keys("Mod+Shift+P");
        shot(&mut t, "search");
        t.h.type_text("wrap");
        shot(&mut t, "found");
        t.h.key(Key::Escape, Mods::default());
        t.h.click("Encoding");
        t.h.mouse_move(t.h.place("UTF-16 LE"), false);
        shot(&mut t, "encoding");
        t.h.key(Key::Escape, Mods::default());
        t.h.click("Line ends");
        shot(&mut t, "ends");
        t.h.key(Key::Escape, Mods::default());
        t.keys("Mod+,");
        for page in ["Appearance", "Text", "Files", "Shortcuts"] {
            t.h.click(page);
            if page == "Appearance" {
                t.h.click("Teal");
                t.h.theme = (*t.h.app.theme).clone();
                let at = t.h.place("Purple");
                rest(&mut t, at);
            }
            shot(&mut t, &format!("settings-{page}"));
        }
        t.h.click("Search settings");
        t.h.type_text("font");
        shot(&mut t, "settings-search");
        t.keys("Mod+W");
        for i in 0..14 {
            let p = t.file(&format!("Chapter {i}.txt"), "one two three one");
            t.open(&p);
        }
        let at = t.tab_at("Chapter 12.txt");
        rest(&mut t, at);
        shot(&mut t, "many");
        t.h.click("All open tabs");
        shot(&mut t, "alltabs");
        t.h.key(Key::Escape, Mods::default());
        let at = t.h.out.tree.iter().find(|n| n.1.role() == Role::ListBoxOption && n.1.label() == Some("Chapter 3.txt")).unwrap().1.bounds().unwrap();
        t.h.send(Input { mouse: (90.0, at.y0 as f32 + 10.0), right: true, ..Input::default() });
        shot(&mut t, "panemenu");
        t.h.key(Key::Escape, Mods::default());
        t.keys("Mod+H");
        t.h.type_text("one");
        shot(&mut t, "find");
        for w in [480, 360] {
            t.h.size = (w, 480);
            t.h.idle();
            t.h.idle();
            shot(&mut t, &format!("small{w}"));
        }
        t.keys("Mod+,");
        t.h.idle();
        shot(&mut t, "small-settings");
        t.h.size = (1000, 700);
        t.h.app.settings.menu_bar = true;
        t.h.idle();
        t.h.click("File");
        save(&t, &format!("{mode}-bar"));
    }
}

/// Every movement ends in the picture that is there at once without movements, soon, and then nothing runs.
/// With `NP_PICTURES` it also writes pictures of the way there.
#[test]
fn movements_end_where_they_would_without_them() {
    type Step = fn(&mut Test);
    fn over(t: &mut Test, label: &str) {
        let at = t.h.place(label);
        t.h.mouse_move(at, false);
    }
    // A name, what comes first, what moves, and until when (milliseconds).
    let all: &[(&str, Step, Step, u64)] = &[
        ("new", |t| over(t, "New tab"), |t| t.h.click("New tab"), 300),
        ("close", |t| t.keys("Mod+N"), |t| t.keys("Mod+W"), 300),
        ("switch", |t| t.keys("Mod+N"), |t| { let at = t.tab_at("one.txt"); t.h.mouse_down(at, 1) }, 300),
        ("hover", |_| {}, |t| over(t, "Menu"), 300),
        ("press", |t| over(t, "New tab"), |t| { let at = t.h.place("New tab"); t.h.mouse_down(at, 1) }, 300),
        ("menu", |_| {}, |t| t.h.click("Menu"), 300),
        ("search", |_| {}, |t| t.keys("Mod+Shift+P"), 300),
        ("question", |t| t.h.type_text("x"), |t| t.keys("Mod+W"), 300),
        ("pane", |t| t.folder(), |t| t.h.app.state.pane = false, 300),
        ("pane-back", |t| { t.folder(); t.h.app.state.pane = false }, |t| t.h.app.state.pane = true, 300),
        ("pane-right", |t| { t.h.app.settings.pane_side = "right".into(); t.folder() }, |t| t.h.app.state.pane = false, 300),
        ("find", |_| {}, |t| t.keys("Mod+F"), 300),
        ("replace", |t| t.keys("Mod+F"), |t| t.keys("Mod+H"), 300),
        ("find-shut", |t| t.keys("Mod+H"), |t| t.h.key(Key::Escape, Mods::default()), 300),
        ("switches", |t| { t.keys("Mod+,"); t.h.click("Text") }, |t| t.h.click("Word wrap"), 300),
        ("saved", |t| t.h.type_text("x"), |t| t.keys("Mod+S"), 1000),
        ("result", |t| { t.keys("Mod+F"); t.h.type_text("line") }, |t| t.h.key(Key::Enter, Mods::default()), 450),
    ];
    let to = std::env::var_os("NP_PICTURES").map(PathBuf::from);
    let to = &to;
    let one = |(name, first, then, most): &(&str, Step, Step, u64)| {
        let [moving, still] = [false, true].map(|still| {
            let mut t = Test::new(&format!("move-{name}"));
            t.h.size = (720, 420);
            t.h.mem.still = still;
            for f in ["one.txt", "two.txt"] {
                let p = t.file(f, "a first line\nand a second line\nand a third line\n".repeat(20));
                t.open(&p);
            }
            t.h.now += Duration::from_secs(1);
            first(&mut t);
            for _ in 0..3 {
                t.h.idle_there();
                t.h.now += Duration::from_secs(1);
            }
            t.h.idle_there();
            let before = t.h.px.clone();
            then(&mut t);
            let mut runs = 0;
            let mut seen = 0;
            for ms in (0..1200).step_by(12) {
                t.h.idle_there();
                // A movement asks for exactly this step; the caret and tips have times of their own.
                if t.h.out.wake == Some(t.h.now + Duration::from_millis(12)) {
                    runs += 1;
                    assert!(ms <= *most, "{name}: still moves after {ms} ms");
                }
                if let Some(to) = to.as_ref().filter(|_| !still && [36, 72].contains(&ms)) {
                    picture(&t.h, &to.join(format!("move-{name}-{ms}.bmp")));
                }
                seen += (t.h.px != before) as u32;
                t.h.now += Duration::from_millis(12);
            }
            assert!(seen > 0, "{name}: nothing happened");
            assert_eq!(runs > 0, !still, "{name}: {runs} pictures");
            // The caret blinks by the real clock; by then it has stopped.
            t.h.now += Duration::from_secs(120);
            t.h.idle_there();
            t.h.idle_there();
            t.h.px.clone()
        });
        let n = moving.iter().zip(&still).filter(|(a, b)| a != b).count();
        assert_eq!(n, 0, "{name}: ends in another picture");
    };
    // Side by side, a few at a time: each has its own folder.
    std::thread::scope(|s| {
        for part in all.chunks(all.len().div_ceil(4)) {
            s.spawn(move || part.iter().for_each(one));
        }
    });
}

#[test]
fn a_held_tab_follows_the_mouse() {
    let mut t = Test::new("lift");
    for f in ["one.txt", "two.txt", "three.txt"] {
        let p = t.file(f, "text");
        t.open(&p);
    }
    t.h.mem.still = false;
    let (from, to) = (t.tab_at("one.txt"), t.tab_at("three.txt"));
    t.h.mouse_down(from, 1);
    for i in 1..=10 {
        t.h.now += Duration::from_millis(16);
        t.h.mouse_move((from.0 + (to.0 - from.0) * i as f32 / 10.0, from.1), true);
        if let Some(dir) = std::env::var_os("NP_PICTURES").filter(|_| i == 5) {
            picture(&t.h, &PathBuf::from(dir).join("move-drag.bmp"));
        }
    }
    t.h.mouse_up(to);
    let names: Vec<String> = t.h.app.tabs.iter().map(|t| t.title()).collect();
    assert_eq!(names.last().map(String::as_str), Some("one.txt"), "{names:?}");
    t.h.now += Duration::from_secs(1);
    t.h.idle_there();
    let a = t.h.px.clone();
    t.h.mem.still = true;
    t.h.idle_there();
    assert!(a == t.h.px, "the tabs came to rest in their places");
}

/// How long one picture takes while the folder pane slides, in a big window.
#[test]
#[ignore = "speed, in release: cargo test --release -p np-desktop picture_time -- --ignored --nocapture"]
fn picture_time() {
    let mut t = Test::new("speed");
    let p = t.file("one.md", "Some words of a line that is as long as most lines are.\n".repeat(2000));
    t.open(&p);
    for size in [(1000, 700), (1920, 1080), (3840, 2160)] {
        t.h.size = size;
        t.h.idle_there();
        t.h.mem.still = false;
        t.folder();
        t.h.idle_there();
        t.h.app.state.pane = false;
        let start = std::time::Instant::now();
        for _ in 0..20 {
            t.h.idle_there();
            t.h.now += Duration::from_millis(8);
        }
        println!("{size:?}: {:.1} ms a picture", start.elapsed().as_secs_f32() * 50.0);
    }
}

#[test]
fn markdown_opens_as_the_finished_page() {
    let mut t = Test::new("page");
    let p = t.file("a.md", "# Title\n\nsome text\n");
    t.open(&p);
    let show = |t: &Test| t.h.app.tab().text().unwrap().show;
    assert_eq!(show(&t), Show::Full);
    assert!(t.h.has("Preview") && !t.h.has("Text editor"));
    t.h.type_text("x");
    t.h.clip.0 = Some("y".into());
    t.keys("Mod+V");
    t.keys("Mod+Z");
    assert_eq!(t.text(), "# Title\n\nsome text\n", "nothing changes a text that does not show");
    assert!(t.h.has("This is the preview. Press Ctrl+Shift+M to edit the text.") || cfg!(target_os = "macos"));
    t.keys("Mod+Shift+M");
    assert_eq!(show(&t), Show::Text);
    t.h.type_text("x");
    assert!(t.text().starts_with("x#"), "the text has the keyboard");
    t.keys("Mod+Shift+M");
    t.keys("Mod+F");
    assert_eq!(show(&t), Show::Text, "Find shows its results in the text");
    t.h.key(Key::Escape, Mods::default());

    let p = t.file("empty.md", "");
    t.open(&p);
    assert_eq!(show(&t), Show::Text, "an empty file is there to be written");
    let p = t.file("a.txt", "# text");
    t.open(&p);
    assert_eq!(show(&t), Show::Text);
    t.h.app.change(|s| s.markdown_preview = false);
    let p = t.file("b.md", "text");
    t.open(&p);
    assert_eq!(show(&t), Show::Text);
}

#[test]
fn a_misspelled_word_is_marked_and_corrected() {
    let mut t = Test::new("spelling");
    let p = t.file("a.txt", "I recieve teh mail, teh wrold");
    t.open(&p);
    assert_eq!(t.marked(4).as_deref(), Some("recieve"));
    assert_eq!(t.marked(16), None);
    let at = t.at_word(4);
    t.h.click_at(at);
    // The folder pane has rows too.
    let rows: Vec<String> = t.h.labels(Role::ListBoxOption).into_iter().filter(|l| l != "a.txt").collect();
    assert_eq!(rows, ["receive", "relieve", "Add to dictionary", "Ignore"]);
    t.h.click("receive");
    assert_eq!(t.text(), "I receive teh mail, teh wrold");
    assert!(!t.h.has("Corrections"));
    t.keys("Mod+Z");
    assert_eq!(t.text(), "I recieve teh mail, teh wrold", "one step back");

    // The keyboard does it too, and other keys go on to the text.
    t.marked(4);
    t.keys("Mod+.");
    t.h.key(Key::Right, Mods::default());
    t.h.key(Key::Enter, Mods::default());
    assert_eq!(t.text(), "I relieve teh mail, teh wrold");
    t.marked(10);
    t.keys("Mod+.");
    assert!(t.h.has("Hmm, I don't know this word"));
    t.h.type_text("x");
    assert!(!t.h.has("Corrections") && t.text().contains("xteh"));
    t.keys("Mod+Z");

    // The menu of a right click has the same; both words lose their marks.
    t.marked(0);
    let at = t.at_word(11);
    t.h.send(Input { mouse: at, right: true, ..Input::default() });
    t.h.click("Ignore");
    assert_eq!((t.marked(11), t.marked(21)), (None, None));
    assert_eq!(t.marked(26).as_deref(), Some("wrold"));
    t.keys("Mod+.");
    t.h.click("Add to dictionary");
    assert_eq!(t.marked(26), None);
}

#[test]
fn code_and_markdown_code_are_not_checked() {
    let mut t = Test::new("nocheck");
    let p = t.file("a.rs", "// teh wrold\n");
    t.open(&p);
    assert_eq!(t.marked(4), None);
    t.h.app.change(|s| s.markdown_preview = false);
    let p = t.file("a.md", "teh `teh` [teh](teh)\n\n```\nteh\n```\n");
    t.open(&p);
    let marks: Vec<usize> = [1, 6, 12, 17, 28].into_iter().filter(|&i| t.marked(i).is_some()).collect();
    assert_eq!(marks, [1, 12]);
    t.h.app.change(|s| s.spelling = false);
    assert_eq!(t.marked(1), None);
}

#[test]
fn a_word_is_not_marked_while_it_is_typed() {
    let mut t = Test::new("typing");
    t.h.app.change(|s| s.suggest_words = false);
    t.h.type_text("teh");
    t.answers();
    let typed = t.h.px.clone();
    t.h.app.change(|s| s.spelling = false);
    t.h.idle();
    assert!(typed == t.h.px, "no mark yet");
    t.h.app.change(|s| s.spelling = true);
    t.h.type_text(" ");
    t.answers();
    let marked = t.h.px.clone();
    t.h.app.change(|s| s.spelling = false);
    t.h.idle();
    assert!(marked != t.h.px, "now it is marked");
}

#[test]
fn words_are_suggested_while_typing() {
    let mut t = Test::new("suggest");
    let rows = |t: &Test| t.h.labels(Role::ListBoxOption);
    t.h.type_text("Zanzibar be");
    assert!(rows(&t).is_empty(), "two letters are too few");
    t.h.type_text("ca");
    assert_eq!(rows(&t)[0], "because");
    t.h.key(Key::Tab, Mods::default());
    assert_eq!(t.text(), "Zanzibar because");
    assert!(rows(&t).is_empty());
    t.h.key(Key::Tab, Mods::default());
    assert_eq!(t.text(), "Zanzibar because\t", "without a list Tab is a tab");
    t.h.type_text("zan");
    assert_eq!(rows(&t), ["zanzibar"], "words of the text come first");
    t.h.key(Key::Escape, Mods::default());
    t.h.type_text("z");
    assert!(rows(&t).is_empty(), "Escape counts for the whole word");
    t.h.type_text(" thi");
    assert!(rows(&t).len() > 1);
    let second = rows(&t)[1].clone();
    t.h.key(Key::Down, Mods::default());
    t.h.key(Key::Tab, Mods::default());
    assert!(t.text().ends_with(&format!(" {second}")));
    t.h.type_text(" thi");
    t.h.key(Key::Enter, Mods::default());
    assert!(t.text().ends_with(" thi\n") || t.text().ends_with(" thi\r\n"), "Enter is a new line");
    t.h.type_text("xylo");
    t.answers();
    assert_eq!(rows(&t), ["xylophone"], "the system's dictionary, for rare words");
    t.h.click("xylophone");
    assert!(t.text().ends_with("xylophone"));
    t.h.type_text(" neighb");
    t.answers();
    assert_eq!(rows(&t), ["neighbor", "neighborhood"], "not the spelling that would be marked as wrong");
    t.h.app.change(|s| s.suggest_words = false);
    t.h.type_text(" beca");
    assert!(rows(&t).is_empty());
}

/// Pictures of the marks and the lists: `NP_PICTURES=folder cargo test -p np-desktop word_pictures -- --ignored`.
#[test]
#[ignore]
fn word_pictures() {
    let to = PathBuf::from(std::env::var_os("NP_PICTURES").expect("NP_PICTURES"));
    for mode in ["dark", "light"] {
        let mut t = Test::new(&format!("words-{mode}"));
        (t.h.size, t.h.scale) = ((1440, 840), 2.0);
        t.h.app.change(|s| s.mode = mode.into());
        t.h.theme = (*t.h.app.theme).clone();
        let p = t.file("Letter.txt", "Dear Anna,\n\nI hope to recieve teh parcel tomorrow. The whole wrold is waiting for it.\n\nWith kind regards\n");
        t.open(&p);
        t.marked(0);
        let at = t.at_word(24);
        t.h.click_at(at);
        t.h.mouse_move(t.h.place("receive"), false);
        picture(&t.h, &to.join(format!("{mode}-correct.bmp")));
        t.h.key(Key::Escape, Mods::default());
        let other = t.at_word(30);
        t.h.click_at(other);
        picture(&t.h, &to.join(format!("{mode}-unknown.bmp")));
        t.h.key(Key::Escape, Mods::default());
        t.h.mouse_move(at, false);
        picture(&t.h, &to.join(format!("{mode}-over.bmp")));
        // Just after the word was corrected.
        t.h.click_at(at);
        t.h.mem.still = false;
        t.h.click("receive");
        for _ in 0..12 {
            t.h.now += Duration::from_millis(12);
            t.h.send(Input::default());
        }
        picture(&t.h, &to.join(format!("{mode}-fixed.bmp")));
        t.h.mem.still = true;
        t.h.send(Input { mouse: at, right: true, ..Input::default() });
        picture(&t.h, &to.join(format!("{mode}-rightclick.bmp")));
        t.h.key(Key::Escape, Mods::default());
        t.marked(88);
        t.h.key(Key::End, Mods { ctrl: true, ..Mods::default() });
        t.h.type_text("Tomorrow we meet bec");
        picture(&t.h, &to.join(format!("{mode}-finish.bmp")));
        let p = t.file("notes.md", "# Notes\n\nSome **text** to look at.\n\n- one\n- two\n");
        t.open(&p);
        picture(&t.h, &to.join(format!("{mode}-page.bmp")));
    }
}

/// The list of common words, and the way to the system's checker.
#[cfg(windows)]
#[test]
fn windows_knows_the_common_words() {
    let Some(c) = suite_platform::spell::checker().filter(|_| suite_platform::spell::english()) else { return };
    // Right in British or in American English only.
    let either = "behavio defen favo labo licen neighbo organi programme reali recogni cent colo hono judg theat travel cancelled";
    let bad: Vec<_> = np_core::words::COMMON.split_whitespace().filter(|w| c.wrong(w) && !either.split(' ').any(|e| w.starts_with(e))).collect();
    assert!(bad.is_empty(), "{bad:?}");
    assert!(c.wrong("recieve") && c.suggest("recieve").contains(&"receive".to_string()));
    assert!(!c.wrong("привет") && !c.wrong("नमस्ते"), "no dictionary for these letters");
}

#[test]
fn the_bubble_stays_in_the_window_and_the_fix_is_seen() {
    let mut t = Test::new("bubble");
    let p = t.file("a.txt", "\n".repeat(40) + "teh recieve");
    t.open(&p);
    t.marked(0);
    let end = 47;
    t.h.app.text_mut().unwrap().editor.select(end..end);
    t.h.idle();
    t.marked(end);
    let at = t.at_word(end);
    t.h.mouse_move(at, false);
    assert_eq!(t.h.out.cursor, suite_ui::Cursor::Hand, "a marked word asks for a click");
    t.h.click_at(at);
    let b = t.h.out.tree.iter().find(|n| n.1.label() == Some("Corrections")).unwrap().1.bounds().unwrap();
    assert!(b.x0 >= 0.0 && b.y0 >= 0.0 && b.x1 <= t.h.size.0 as f64 && b.y1 <= t.h.size.1 as f64, "{b:?}");

    // The happy moment ends by itself.
    t.h.mem.still = false;
    t.h.click("receive");
    assert!(t.h.app.suggest.cheers());
    for _ in 0..30 {
        t.h.now += Duration::from_millis(50);
        t.h.idle_there();
    }
    assert!(!t.h.app.suggest.cheers());
}

#[test]
fn markdown_tabs_of_an_older_version_show_as_pages_once() {
    let mut t = Test::new("oldpages");
    let (a, b) = (t.file("a.md", "# A"), t.file("b.md", "# B"));
    t.open(&a);
    t.open(&b);
    let show = |t: &Test, i: usize| t.h.app.tabs[i].text().unwrap().show;
    // As the older version left them: text, and one with changes.
    t.keys("Mod+Shift+M");
    t.h.type_text("x");
    t.h.app.select(0);
    t.keys("Mod+Shift+M");
    t.h.app.state.pages = false;
    t.restart();
    assert_eq!((show(&t, 0), show(&t, 1)), (Show::Full, Show::Text), "the changed one stays as it is");

    // From now on the user's choice counts.
    t.h.app.select(0);
    t.h.idle();
    t.h.click("Edit the text");
    assert_eq!(show(&t, 0), Show::Text);
    t.restart();
    assert_eq!(show(&t, 0), Show::Text);

    // Going to the tab leaves it; opening the file again shows the page.
    t.h.app.open_path(&a, None);
    assert_eq!(show(&t, 0), Show::Text);
    t.open(&a);
    assert_eq!(show(&t, 0), Show::Full);
    t.open(&b);
    assert_eq!(show(&t, 1), Show::Text, "not while it has changes");
    t.h.idle();
    t.h.click("Show the finished page");
    assert_eq!(show(&t, 1), Show::Full);
}
