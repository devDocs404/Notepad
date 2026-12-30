use super::*;
use crate::harness::Harness;
use crate::text::Fonts;
use suite_theme::{App, Mode, Theme};

static SANS: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/Geist.ttf");

#[derive(Default)]
struct Demo {
    text: String,
    picks: Vec<String>,
    menu: bool,
    row: Option<usize>,
    on: bool,
    tab: usize,
    key: Option<usize>,
}

fn run(d: &mut Demo, ui: &mut Ui) {
    let menu = d.menu;
    ui.enabled = !menu;
    let tabs: Vec<Tab> = (0..3).map(|i| Tab { title: format!("tab {i}"), modified: i == 1, ..Tab::default() }).collect();
    if let (_, Some(e)) = ui.tabs(Rect::new(0.0, 0.0, 600.0, 40.0), &tabs, d.tab, "New tab") {
        d.picks.push(format!("{e:?}"));
        if let TabEvent::Select(i) = e {
            d.tab = i;
        }
    }
    ui.text_field(Rect::new(10.0, 50.0, 100.0, 32.0), "Name", "type here", &mut d.text);
    if ui.button(Rect::new(120.0, 50.0, 80.0, 32.0), "Open menu", Look::Primary) {
        d.menu = true;
    }
    ui.switch(Rect::new(220.0, 50.0, 120.0, 32.0), "Wrap", &mut d.on);
    match ui.list(Rect::new(0.0, 100.0, 200.0, 100.0), "Files", 1000, d.row, false, |i| ListRow { label: format!("file {i}"), ..ListRow::default() }) {
        Some(ListEvent::Select(i)) => d.row = Some(i),
        Some(e) => d.picks.push(format!("{e:?}")),
        None => {}
    }
    ui.enabled = true;
    if menu {
        let items = [MenuItem::new("Copy", "Ctrl+C"), MenuItem { disabled: true, ..MenuItem::new("Cut", "") }, MenuItem::new("Paste", "")];
        if let Some(e) = ui.menu("Edit", (120.0, 90.0), &items, &mut d.key) {
            d.picks.push(format!("{e:?}"));
            d.menu = false;
        }
    }
}

fn demo() -> Harness<Demo> {
    let theme = Theme::builtin(App::Notepad, Mode::Dark);
    Harness::new(Demo::default(), Fonts::new(&[SANS], "Geist", "Geist"), theme, (640, 320), run)
}

#[test]
fn a_field_types_selects_and_pastes() {
    let mut h = demo();
    h.click("Name");
    h.type_text("one two");
    assert_eq!(h.app.text, "one two");
    let shift = Mods { shift: true, ..Mods::default() };
    for _ in 0..3 {
        h.key(Key::Left, shift);
    }
    h.main_key('x');
    assert_eq!((h.app.text.as_str(), h.clip.0.as_deref()), ("one ", Some("two")));
    h.clip.0 = Some("a\nb".into());
    h.main_key('v');
    assert_eq!(h.app.text, "one a", "one line only");
    h.ime(Ime::Preedit("\u{306B}".into(), None));
    assert_eq!(h.app.text, "one a");
    assert!(h.out.ime.is_some());
    h.ime(Ime::Commit("\u{65E5}".into()));
    assert_eq!(h.app.text, "one a\u{65E5}");
    h.key(Key::Backspace, Mods::default());
    h.key(Key::Home, Mods::default());
    h.key(Key::Delete, Mods::default());
    assert_eq!(h.app.text, "ne a");
}

#[test]
fn a_menu_takes_all_input_and_skips_what_is_disabled() {
    let mut h = demo();
    h.click("Open menu");
    assert!(h.has("Copy") && h.app.menu);
    h.key(Key::Down, Mods::default());
    h.key(Key::Down, Mods::default());
    h.key(Key::Enter, Mods::default());
    assert_eq!(h.app.picks, ["Pick(2)"]);
    assert!(!h.has("Copy"));
    h.click("Open menu");
    h.click("Cut");
    assert!(h.app.menu, "disabled");
    let at = h.place("Wrap");
    h.click_at(at);
    assert!(!h.app.menu && !h.app.on, "a click outside only closes it");
    h.click("Wrap");
    assert!(h.app.on);
}

#[test]
fn tab_walks_the_widgets_and_space_presses() {
    let mut h = demo();
    let tab = |h: &mut Harness<Demo>| h.key(Key::Tab, Mods::default());
    for _ in 0..3 {
        tab(&mut h);
    }
    h.type_text(" ");
    assert!(h.app.menu, "New tab, Name, Open menu");
}

#[test]
fn a_long_list_shows_only_what_fits() {
    let mut h = demo();
    assert!(h.labels(Role::ListBoxOption).len() < 6);
    h.click("file 1");
    assert_eq!(h.app.row, Some(1));
    for _ in 0..10 {
        h.key(Key::Down, Mods::default());
    }
    assert_eq!(h.app.row, Some(11));
    assert!(h.has("file 11") && !h.has("file 1"), "scrolled with it");
    h.key(Key::Enter, Mods::default());
    assert_eq!(h.app.picks, ["Open(11)"]);
}

#[test]
fn tabs_select_close_and_move() {
    let mut h = demo();
    h.click("tab 2");
    let (x, y) = h.place("tab 2");
    h.click_at((x + 85.0, y));
    let (x1, _) = h.place("tab 1");
    h.mouse_down((x1, y), 1);
    h.mouse_move((h.place("tab 0").0, y), true);
    h.mouse_up((x1, y));
    assert_eq!(h.app.picks, ["Select(2)", "Close(2)", "Select(1)", "Move(1, 0)"]);
}

#[test]
fn a_password_shows_to_nobody() {
    let mut h = Harness::new(Demo::default(), Fonts::new(&[SANS], "Geist", "Geist"), Theme::builtin(App::Notepad, Mode::Dark), (300, 100), |d: &mut Demo, ui: &mut Ui| {
        ui.password_field(Rect::new(10.0, 10.0, 200.0, 32.0), "Password", &mut d.text);
    });
    h.click("Password");
    h.type_text("secret");
    h.main_key('a');
    h.main_key('c');
    assert_eq!(h.app.text, "secret");
    assert!(h.clip.0.is_none());
    let node = h.out.tree.iter().find(|n| n.1.label() == Some("Password")).unwrap();
    assert!(!node.1.value().unwrap().contains('s'));
}

struct Book {
    page: usize,
    at: Option<usize>,
    events: Vec<MenuEvent>,
}

#[test]
fn a_menu_book_turns_its_pages_and_explains_the_items() {
    fn run(b: &mut Book, ui: &mut Ui) {
        let item = |l: &str, hint: &str, disabled| MenuItem { hint: hint.into(), disabled, ..MenuItem::new(l, "") };
        let pages = [
            MenuPage { icon: Icon::File, label: "File".into(), items: vec![item("New", "Starts a text", false), item("Save", "Needs a text", true)] },
            MenuPage { icon: Icon::Eye, label: "View".into(), items: vec![MenuItem { checked: Some(false), ..item("Wrap", "Folds lines", false) }] },
        ];
        if let Some(e) = ui.menu_book("Menu", (10.0, 10.0), &pages, &mut b.page, &mut b.at) {
            b.events.push(e);
        }
    }
    let theme = Theme::builtin(App::Notepad, Mode::Dark);
    let mut h = Harness::new(Book { page: 0, at: None, events: vec![] }, Fonts::new(&[SANS], "Geist", "Geist"), theme, (640, 320), run);
    h.click("Save");
    assert!(h.app.events.is_empty(), "disabled");
    h.mouse_move(h.place("Save"), false);
    assert_eq!(h.app.at, Some(1), "but it says why");
    h.click("View");
    assert!(h.has("Wrap") && !h.has("New") && h.app.events.is_empty());
    h.key(Key::Left, Mods::default());
    h.key(Key::Enter, Mods::default());
    h.click_at((600.0, 300.0));
    assert_eq!(h.app.events, [MenuEvent::Pick(0), MenuEvent::Close]);
    h.size = (360, 240);
    h.idle();
    h.click("View");
    assert!(h.has("Wrap"), "a small window has room for it too");
}
