//! The find and replace bar over the text.

use crate::app::App;
use crate::settings::State;
use np_editor::{Found, Query};
use suite_ui::accesskit::Role;
use suite_ui::{space, Icon, Key, Look, Mods, Rect, Ui, SMALL};

const NARROW: f32 = 520.0;
const NARROW_REPLACE: f32 = 340.0;

#[derive(Default)]
pub struct FindBar {
    pub open: bool,
    pub replace: bool,
    /// The next frame gives the keyboard to the field.
    focus: bool,
    pub query: Query,
    with: String,
    note: String,
}

impl FindBar {
    pub fn new(s: &State) -> FindBar {
        FindBar { query: Query { case: s.match_case, word: s.whole_word, regex: s.regex, wrap: true, ..Query::default() }, ..FindBar::default() }
    }
}

impl App {
    pub(crate) fn open_find(&mut self, replace: bool, ui: &mut Ui) {
        // The selected words are what is looked for.
        if let Some(d) = self.text_mut() {
            let s = d.editor.selection();
            if !s.is_empty() && s.len() < 200 {
                let t = String::from_utf16_lossy(&d.editor.text()[s]);
                if !t.contains(['\n', '\r']) {
                    self.find.query.text = t;
                }
            }
        }
        self.find.open = true;
        self.find.replace = replace;
        self.find.note.clear();
        self.find.focus = true;
        ui.out.again = true;
    }

    pub(crate) fn find_next(&mut self, back: bool) {
        let q = self.find.query.clone();
        if let Some(d) = self.text_mut() {
            let found = d.editor.find(&q, back);
            if matches!(found, Found::Hit | Found::Wrapped) {
                d.editor.pulse();
            }
            self.found(found);
        }
    }

    fn found(&mut self, f: Found) {
        self.find.note = match f {
            Found::Hit => String::new(),
            Found::Wrapped => "Went around the end".into(),
            Found::None => "No results".into(),
            Found::BadPattern(e) => e,
        };
    }

    /// How high it is in this width: in a narrow window the options go below the field.
    pub(crate) fn find_height(&self, w: f32) -> f32 {
        let rows = 1 + (w < NARROW) as u32 + self.find.replace as u32 * (1 + (w < NARROW_REPLACE) as u32);
        rows as f32 * 40.0
    }

    pub(crate) fn find_bar(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        ui.begin("find", Role::Search, "Find", r);
        ui.fill(r, 0.0, c.surface);
        ui.fill(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), 0.0, c.border);
        let mut rows = r;
        let line = |rows: &mut Rect| rows.take_top(40.0).inset(space::S8, 5.0);
        let mut a = line(&mut rows);
        if ui.icon_button(a.take_right(30.0), Icon::Close, "Close find (Escape)", false) {
            self.find.open = false;
            self.focus_text = true;
            ui.out.again = true;
        }
        let narrow = r.w < NARROW;
        let field = if narrow { (a.w - 68.0).max(60.0) } else { (a.w - 330.0).clamp(120.0, 420.0) };
        let mut f = std::mem::take(&mut self.find);
        let old = f.query.clone();
        if std::mem::take(&mut f.focus) {
            ui.focus_field("Find");
        }
        let id = ui.field_id("Find");
        let in_find = ui.mem.focus == Some(id);
        let changed = ui.text_field(a.take_left(field), "Find", "Find", &mut f.query.text);
        a.take_left(space::S4);
        let arrows = narrow.then(|| (a.take_left(30.0), a.take_left(30.0)));
        if narrow {
            a = line(&mut rows);
        }
        for (label, text, on) in [("Match case", "Aa", &mut f.query.case), ("Whole word", "W", &mut f.query.word), ("Regular expression", ".*", &mut f.query.regex)] {
            let b = a.take_left(30.0);
            if toggle(ui, b, label, text, *on) {
                *on = !*on;
                // Enter goes on to the next result.
                ui.set_focus(Some(id));
            }
            a.take_left(2.0);
        }
        let (up, down) = arrows.unwrap_or_else(|| (a.take_left(30.0), a.take_left(30.0)));
        let prev = ui.icon_button(up, Icon::Up, "Previous result (Shift+Enter)", false);
        let next = ui.icon_button(down, Icon::Down, "Next result (Enter)", false);
        a.take_left(space::S8);
        let options = f.query != old;
        self.find = f;
        if changed || options {
            // Looks from where the search began, so each letter narrows the same place.
            let q = self.find.query.clone();
            self.find.note.clear();
            if let Some(d) = self.text_mut().filter(|_| !q.text.is_empty()) {
                let s = d.editor.selection().start;
                d.editor.select(s..s);
                let found = d.editor.find(&q, false);
                self.found(found);
            }
            ui.out.again = true;
        }
        let enter = |ui: &mut Ui, shift| in_find && ui.take_key(Key::Enter, Mods { shift, ..Mods::default() });
        if next || enter(ui, false) {
            self.find_next(false);
        } else if prev || enter(ui, true) {
            self.find_next(true);
        }
        let mut note = std::mem::take(&mut self.find.note);
        let q = self.find.query.clone();
        if let Some(d) = self.text_mut().filter(|_| !q.text.is_empty() && note != "No results") {
            let n = d.editor.count(&q);
            let count = if n == 1 { "1 result".into() } else { format!("{n} results") };
            if note.is_empty() {
                ui.label(a, &count, SMALL, c.text_2);
            } else {
                ui.label(a, &note, SMALL, c.text_2);
            }
        } else if !note.is_empty() {
            ui.label(a, &note, SMALL, c.error);
        }
        if q.text.is_empty() {
            note.clear();
        }
        self.find.note = note;
        if self.find.replace {
            let mut b = line(&mut rows);
            let mut with = std::mem::take(&mut self.find.with);
            let id = ui.field_id("Replace with");
            let here = ui.mem.focus == Some(id);
            let below = r.w < NARROW_REPLACE;
            let w = if below { b.w } else if narrow { b.w - 184.0 } else { field };
            ui.text_field(b.take_left(w), "Replace with", "Replace with", &mut with);
            if below {
                b = line(&mut rows);
            } else {
                b.take_left(space::S4);
            }
            let one = ui.button(b.take_left(80.0), "Replace", Look::Normal) || here && ui.take_key(Key::Enter, Mods::default());
            b.take_left(space::S4);
            let all = ui.button(b.take_left(96.0), "Replace all", Look::Normal);
            if let Some(d) = self.text_mut().filter(|_| !q.text.is_empty()) {
                if one {
                    let f = d.editor.replace(&q, &with);
                    self.found(f);
                } else if all {
                    let n = d.editor.replace_all(&q, &with);
                    self.say(if n == 1 { "Replaced 1 result.".into() } else { format!("Replaced {n} results.") });
                }
            }
            self.find.with = with;
        }
        ui.end();
    }
}

fn toggle(ui: &mut Ui, r: Rect, label: &str, text: &str, on: bool) -> bool {
    use suite_ui::accesskit::{Action, Toggled};
    let id = ui.id(label);
    let a = ui.interact(id, r, true);
    let c = ui.theme.colors;
    let rad = ui.radius();
    ui.feel(id, r, rad, &a);
    if on {
        ui.fill(r, rad, c.selection);
        ui.frame(r, ui.radius(), c.accent);
    }
    ui.text(r, text, SMALL, if on { c.accent_text } else { c.text_2 }, 0.5);
    ui.tip(r, label);
    ui.node(id, Role::Button, label, r, |n| {
        n.add_action(Action::Click);
        n.set_toggled(if on { Toggled::True } else { Toggled::False });
    });
    a.clicked
}
