//! The bubble at a word: a slim row of words that finish the one being typed, or corrections of a
//! misspelled one. It is no menu: the text keeps the keyboard, and any key that is not for the list goes there.

use crate::app::{Act, App};
use crate::files::{Body, Show};
use np_core::words;
use np_editor::Spelling;
use std::ops::Range;
use suite_ui::accesskit::{Action, Role};
use suite_ui::{space, Cursor, Icon, Key, MenuItem, Mods, Rect, Ui, BODY, SMALL};

/// So many letters are typed before the first suggestion.
const LETTERS: usize = 3;
const ROWS: usize = 5;
/// So many fit beside each other.
const FINISH: usize = 3;
const CORRECT: usize = 4;
/// The text around the caret that words come from, on each side.
const NEAR: usize = 32 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Finish,
    Correct,
}

#[derive(Clone, PartialEq)]
enum Row {
    Word(String),
    Add,
    Ignore,
}

pub(crate) struct Popup {
    what: For,
    tab: u64,
    /// The text, and the answers of the speller, that it is for.
    key: (u64, u64),
    range: Range<usize>,
    word: String,
    rows: Vec<Row>,
    selected: Option<usize>,
    /// The user moved to it: it stays while more letters come.
    moved: bool,
    /// The mouse chose it, so it is let go when the mouse goes.
    hovered: bool,
    /// Where it was drawn, and what there is to choose.
    area: Rect,
    boxes: Vec<Rect>,
}

#[derive(Default)]
pub(crate) struct Suggest {
    popup: Option<Popup>,
    /// Escape closed the list for the word that starts here.
    dismissed: Option<(u64, usize)>,
    /// The button went down on the list, so letting go is not for the text either.
    held: bool,
    /// The word that was just corrected, and the revision of its text.
    cheer: Option<(u64, Range<usize>, u64)>,
}

#[cfg(test)]
impl Suggest {
    pub fn cheers(&self) -> bool {
        self.cheer.is_some()
    }
}

/// Up to three words: those of the text, then common ones, then those of the system's dictionary.
fn finish(app: &App, t: &[u16], at: usize, typed: &str) -> Vec<Row> {
    let mut out: Vec<String> = Vec::new();
    let code = app.tab().is_code();
    let wrong = |w: &str| !code && app.settings.spelling && app.speller.as_ref().is_some_and(|s| s.wrong(w));
    // A word that is marked as wrong is offered only when it is there again and again, as a name is.
    for (w, n) in words::in_text(t, at, typed).into_iter().take(ROWS * 2) {
        if n > 1 || !wrong(&w) {
            out.push(w);
        }
    }
    if !code && app.english {
        // The list has "behaviour" and "behavior": only what is right in the user's own English.
        out.extend(words::common(typed).into_iter().filter(|w| !app.speller.as_ref().is_some_and(|s| s.wrong(w))).take(FINISH));
    }
    let mut seen = Vec::new();
    out.retain(|w| !seen.contains(w) && { seen.push(w.clone()); true });
    if out.is_empty() && !code && typed.chars().count() > LETTERS && typed.chars().all(char::is_alphabetic) {
        if let Some(more) = app.speller.as_ref().and_then(|s| s.suggest(typed)) {
            let low = typed.to_lowercase();
            out.extend(more.into_iter().filter(|w| words::finishes(w, &low) && !w.contains(' ')));
        }
    }
    out.truncate(FINISH);
    out.into_iter().map(Row::Word).collect()
}

impl App {
    /// Corrections for the menu of a right click.
    pub(crate) fn corrections(&self) -> Vec<(MenuItem, Act)> {
        let Some((d, s)) = self.tab().text().zip(self.speller.as_ref()) else { return Vec::new() };
        let Some(r) = d.editor.misspelled_here() else { return Vec::new() };
        let word = String::from_utf16_lossy(&d.editor.slice(r.clone()));
        let item = |l: &str| MenuItem::new(l, "");
        let mut out: Vec<_> = s.suggest_now(&plain(&word)).into_iter().take(ROWS).map(|w| (item(&w), Act::Correct(r.clone(), w))).collect();
        if out.is_empty() {
            out.push((MenuItem { disabled: true, ..item("No suggestions") }, Act::Nothing));
        }
        out.push((MenuItem { separate: true, ..item("Add to dictionary") }, Act::AddWord(plain(&word))));
        out.push((item("Ignore"), Act::IgnoreWord(plain(&word))));
        out
    }

    /// Opens the corrections of the misspelled word at the caret. `keys`: for the keyboard. False: there is none.
    pub(crate) fn correct_here(&mut self, keys: bool) -> bool {
        let Some((d, s)) = self.tab().text().zip(self.speller.as_ref()) else { return false };
        let Some(range) = d.editor.misspelled_here() else { return false };
        let word = plain(&String::from_utf16_lossy(&d.editor.slice(range.clone())));
        let mut rows: Vec<Row> = s.suggest_now(&word).into_iter().take(CORRECT).map(Row::Word).collect();
        rows.extend([Row::Add, Row::Ignore]);
        let selected = keys.then_some(0);
        let key = (d.editor.revision(), 0);
        self.suggest.popup = Some(Popup { what: For::Correct, tab: self.tab().id, key, range, word, rows, selected, moved: false, hovered: false, area: Rect::default(), boxes: Vec::new() });
        true
    }

    pub(crate) fn close_popup(&mut self) {
        self.suggest.popup = None;
    }

    /// Before the rest of the window: keys and clicks that are for the list go no further.
    pub(crate) fn popup_input(&mut self, ui: &mut Ui) {
        if self.suggest.held {
            // The rest of a click on the list.
            self.suggest.held = !ui.input.released && ui.input.down;
            ui.input.released = false;
        }
        let Some(p) = &mut self.suggest.popup else { return };
        let mouse = ui.input.mouse;
        let inside = p.area.contains(mouse);
        let over = p.boxes.iter().position(|b| b.contains(mouse));
        if ui.input.moved && over.is_some() {
            (p.selected, p.moved, p.hovered) = (over, true, true);
        } else if ui.input.moved && p.hovered && p.what == For::Correct {
            (p.selected, p.hovered) = (None, false);
        }
        if inside {
            ui.input.wheel = (0.0, 0.0);
            ui.input.right = false;
        }
        if std::mem::take(&mut ui.input.pressed) {
            if inside {
                self.suggest.held = true;
                if let Some(i) = over {
                    self.choose(i, ui);
                }
                return;
            }
            ui.input.pressed = true;
            return self.close_popup();
        }
        if ui.input.right {
            return self.close_popup();
        }
        let Some(key) = ui.input.key else { return };
        let p = self.suggest.popup.as_mut().expect("open");
        let plain = ui.input.mods == Mods::default();
        let last = p.rows.len() - 1;
        match (key, p.selected) {
            (Key::Escape, _) if plain => {
                self.suggest.dismissed = Some((p.tab, p.range.start));
                self.close_popup();
            }
            (Key::Tab, Some(i)) if plain => self.choose(i, ui),
            (Key::Enter, Some(i)) if plain && p.what == For::Correct => self.choose(i, ui),
            // The words, and below them what else can be done.
            (Key::Down, None) if plain && p.what == For::Correct => p.selected = Some(0),
            (Key::Down, Some(i)) if plain && p.what == For::Correct => p.selected = Some(i.max(last - 1)),
            (Key::Up, Some(i)) if plain && p.what == For::Correct => p.selected = Some(if i >= last - 1 { 0 } else { i }),
            (Key::Right, Some(i)) if plain && p.what == For::Correct => p.selected = Some((i + 1).min(last)),
            (Key::Left, Some(i)) if plain && p.what == For::Correct => p.selected = Some(i.saturating_sub(1)),
            // Left and Right stay with the text here. From the first word Up goes there too.
            (Key::Down, Some(i)) if plain => (p.selected, p.moved) = (Some((i + 1).min(last)), true),
            (Key::Up, Some(i)) if plain && i > 0 => (p.selected, p.moved) = (Some(i - 1), true),
            // More letters make the list anew.
            _ if p.what == For::Finish && !ui.input.text.is_empty() => return,
            _ => return self.close_popup(),
        }
        if let Some(p) = &mut self.suggest.popup {
            p.hovered = false;
        }
        ui.input.key = None;
        ui.input.text.clear();
    }

    fn choose(&mut self, i: usize, ui: &mut Ui) {
        let Some(p) = self.suggest.popup.take() else { return };
        let act = match &p.rows[i] {
            Row::Word(w) => Act::Correct(p.range, w.clone()),
            Row::Add => Act::AddWord(p.word),
            Row::Ignore => Act::IgnoreWord(p.word),
        };
        let fixed = (p.what == For::Correct).then(|| match &act {
            Act::Correct(r, w) => Some(r.start..r.start + w.encode_utf16().count()),
            _ => None,
        });
        self.act(act, ui);
        self.suggest.cheer = fixed.flatten().zip(self.tab().text()).map(|(r, d)| (p.tab, r, d.editor.revision()));
        ui.out.again = true;
    }

    /// After the text: opens, follows or closes the list, and draws it on top.
    pub(crate) fn popup(&mut self, ui: &mut Ui) {
        self.refresh_popup(ui);
        self.cheer(ui);
        self.point_at(ui);
        let Some(mut p) = self.suggest.popup.take() else { return };
        let place = self.text_mut().and_then(|d| d.editor.word_box(p.range.clone()));
        let Some(place) = place else {
            // Scrolled away. The list for a word that is still typed comes back with it.
            return;
        };
        let chosen = draw(ui, &mut p, place);
        let over = p.area.contains(ui.input.mouse);
        self.suggest.popup = Some(p);
        if over {
            ui.out.cursor = Cursor::Arrow;
        }
        if let Some(i) = chosen {
            self.choose(i, ui);
        }
    }

    /// A corrected word glows for a moment, and a small face is happy about it.
    fn cheer(&mut self, ui: &mut Ui) {
        let Some((tab, r, rev)) = self.suggest.cheer.clone() else { return };
        let id = ui.id(("cheer", tab, rev));
        let k = ui.glide_from(id, 0.0, 1.0, 1100);
        let here = self.tab().id == tab;
        let place = self.text_mut().filter(|d| here && d.editor.revision() == rev).and_then(|d| d.editor.word_box(r));
        let Some(b) = place.filter(|_| k < 1.0) else { return self.suggest.cheer = None };
        let c = ui.theme.colors;
        glow(ui, b, c.ok, 0.28 * (1.0 - k));
        ui.shift(0.0, -9.0 * k, 1.0 - k.powi(4));
        face(ui, Rect::new(b.right() - 4.0, b.y - 9.0, 16.0, 16.0), true);
        ui.unshift();
    }

    /// The marked word under the mouse, or the one that the bubble is for, stands out.
    fn point_at(&mut self, ui: &mut Ui) {
        if !self.settings.spelling || !ui.enabled || self.only_preview() {
            return;
        }
        let open = self.suggest.popup.as_ref().filter(|p| p.what == For::Correct).map(|p| p.range.clone());
        let free = ui.mem.active.is_none() && !self.suggest.popup.as_ref().is_some_and(|p| p.area.contains(ui.input.mouse));
        let mouse = ui.input.mouse;
        let Some(d) = self.text_mut() else { return };
        let over = if free { d.editor.misspelled_at(mouse) } else { None };
        let of_open = open.clone().and_then(|r| d.editor.word_box(r));
        let c = ui.theme.colors;
        if let Some(b) = of_open {
            glow(ui, b, c.error, 0.16);
        }
        if let Some((r, b)) = over.filter(|o| open.as_ref() != Some(&o.0)) {
            let id = ui.id(("over a word", r.start));
            let k = ui.glide_from(id, 0.0, 1.0, suite_ui::FAST);
            glow(ui, b, c.error, 0.16 * k);
            ui.out.cursor = Cursor::Hand;
            ui.tip(b, "Click to correct");
        }
    }

    fn refresh_popup(&mut self, ui: &mut Ui) {
        let tab = self.tab().id;
        let version = self.speller.as_ref().map_or(0, |s| s.version());
        let focus = self.tab().editor_id.is_some() && ui.mem.focus == self.tab().editor_id;
        let Some(d) = self.tab().text().filter(|d| focus && d.show != Show::Full && !self.asking()) else { return self.close_popup() };
        let (rev, plain_click) = (d.editor.revision(), ui.input.released && d.editor.selection().is_empty());
        let word = d.editor.misspelled_here();
        if self.suggest.popup.as_ref().is_some_and(|p| p.tab != tab || p.what == For::Correct && p.key.0 != rev) {
            self.close_popup();
        }
        // A click on a marked word, not one that selects.
        if plain_click && self.settings.spelling {
            let mouse = ui.input.mouse;
            let hit = word.and_then(|w| self.text_mut()?.editor.word_box(w)).is_some_and(|b| b.contains(mouse));
            if hit {
                self.correct_here(false);
            }
            return;
        }
        if self.suggest.popup.as_ref().is_some_and(|p| p.what == For::Correct) {
            return;
        }
        let d = self.tab().text().expect("checked");
        let typed = d.editor.typed_word().filter(|r| self.settings.suggest_words && self.suggest.dismissed != Some((tab, r.start)));
        let Some(range) = typed else { return self.close_popup() };
        let word = String::from_utf16_lossy(&d.editor.slice(range.clone()));
        let from = range.start.saturating_sub(NEAR);
        let old = self.suggest.popup.take();
        if let Some(p) = old.as_ref().filter(|p| p.key == (rev, version)) {
            debug_assert!(p.range == range);
            self.suggest.popup = old;
            return;
        }
        self.suggest.dismissed = None;
        if word.chars().filter(|c| c.is_alphabetic()).count() < LETTERS || !word.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            return;
        }
        let near = self.tab().text().expect("checked").editor.slice(from..range.end + NEAR);
        let rows = finish(self, &near, range.start - from, &word);
        if rows.is_empty() {
            return;
        }
        // What the user moved to stays chosen.
        let kept = old.filter(|p| p.moved).and_then(|p| p.selected.map(|i| p.rows[i].clone())).and_then(|r| rows.iter().position(|x| *x == r));
        // Asking for the words may have brought nothing new, but the answers come with another version.
        self.suggest.popup = Some(Popup { what: For::Finish, tab, key: (rev, version), range, word, rows, selected: Some(kept.unwrap_or(0)), moved: kept.is_some(), hovered: false, area: Rect::default(), boxes: Vec::new() });
    }

    pub(crate) fn correct(&mut self, r: Range<usize>, with: &str) {
        if let Body::Text(d) = &mut self.tabs[self.current].body {
            d.editor.replace_word(r, with);
            self.focus_text = true;
            self.save_at = Some(self.now + std::time::Duration::from_secs(2));
        }
    }
}

/// As the checker knows it: with a straight apostrophe.
fn plain(word: &str) -> String {
    word.replace('\u{2019}', "'")
}

fn glow(ui: &mut Ui, word: Rect, color: u32, solid: f32) {
    ui.shift(0.0, 0.0, solid);
    let r = round(ui, 10.0);
    ui.fill(word.inset(-3.0, 1.0), r, color);
    ui.unshift();
}

/// Rounder than a button, as far as the theme is round at all.
fn round(ui: &Ui, h: f32) -> f32 {
    (ui.theme.radius as f32 * 1.7).min(h / 2.0)
}

/// Happy, or puzzled.
fn face(ui: &mut Ui, r: Rect, happy: bool) {
    let c = ui.theme.colors;
    ui.fill(r, r.w / 2.0, c.accent);
    let k = r.w / 16.0 * ui.scale;
    let (x, y) = (r.x * ui.scale, r.y * ui.scale);
    let at = |px: f32, py: f32| (x + px * k, y + py * k);
    let eye = |px: f32, py: f32| vec![at(px, py), at(px, py + 1.3)];
    let (eyes, mouth) = if happy {
        let smile = (0..=8).map(|i| (25.0 + 130.0 * i as f32 / 8.0f32).to_radians()).map(|a| at(8.0 + 3.6 * a.cos(), 7.6 + 3.6 * a.sin())).collect();
        ([eye(5.7, 5.5), eye(10.3, 5.5)], smile)
    } else {
        ([eye(6.4, 5.0), eye(11.0, 5.0)], vec![at(6.2, 11.2), at(8.4, 10.4), at(10.6, 10.8)])
    };
    ui.canvas.strokes(&eyes, 1.7 * k, c.on_accent);
    ui.canvas.strokes(&[mouth], 1.35 * k, c.on_accent);
}

/// Inside a word's pill.
const SIDE: f32 = 10.0;
const GAP: f32 = 4.0;

/// Returns what a screen reader clicked.
fn draw(ui: &mut Ui, p: &mut Popup, word: Rect) -> Option<usize> {
    let c = ui.theme.colors;
    let correct = p.what == For::Correct;
    let pad = if correct { 10.0 } else { 5.0 };
    let strong = BODY.weight(600);
    let pill = ui.mem.row_height() - 2.0;
    let most = 440.0f32.min(ui.size.0 - 8.0);
    let tab_w = ui.measure("Tab", SMALL, None).0 + 12.0;
    let has_words = matches!(p.rows[0], Row::Word(_));
    let title = if has_words { "Did you mean" } else { "Hmm, I don't know this word" };

    // How wide each is, and with that the whole. Words that find no room stay away.
    let mut widths: Vec<f32> = p.rows.iter().map(|r| match r {
        Row::Word(w) => ui.measure(w, strong, None).0.ceil() + 2.0 * SIDE,
        Row::Add => ui.measure("Add to dictionary", SMALL, None).0.ceil() + 2.0 * SIDE + 16.0,
        Row::Ignore => ui.measure("Ignore", SMALL, None).0.ceil() + 2.0 * SIDE + 16.0,
    }).collect();
    let tail = if correct { 0.0 } else { tab_w + space::S8 + 4.0 };
    let sum = |w: &[f32]| w.iter().sum::<f32>() + GAP * w.len().saturating_sub(1) as f32 + 2.0 * pad;
    loop {
        let n = p.rows.iter().filter(|r| matches!(r, Row::Word(_))).count();
        if n < 2 || sum(&widths[..n]) + tail <= most {
            break;
        }
        p.rows.remove(n - 1);
        widths.remove(n - 1);
        p.selected = p.selected.map(|i| if i >= n - 1 { i.saturating_sub(1) } else { i });
    }
    let n = p.rows.iter().filter(|r| matches!(r, Row::Word(_))).count();
    let head = if correct { 27.0 } else { 0.0 };
    let words_h = if n > 0 { pill } else { 0.0 };
    let foot = if correct { pill - 4.0 + if n > 0 { 12.0 } else { 0.0 } } else { 0.0 };
    let mut w = sum(&widths[..n]) + tail;
    if correct {
        w = w.max(ui.measure(title, BODY, None).0 + 18.0 + space::S8 + 2.0 * pad).max(sum(&widths[n..]));
    }
    let w = w.min(most);
    let h = head + words_h + foot + 2.0 * pad;

    // Below the word, or above it when there is no room.
    let off = if correct { 9.0 } else { 5.0 };
    let above = word.bottom() + off + h + 4.0 > ui.size.1;
    let y = if above { (word.y - h - off).max(4.0) } else { word.bottom() + off };
    // Corrections are around the middle of the word. The typed letters are below each other.
    let mid = word.x + word.w / 2.0;
    let x = if correct { mid - (w / 2.0).min(56.0) } else { word.x - SIDE - pad };
    let x = x.min(ui.size.0 - w - 4.0).max(4.0);
    p.area = Rect::new(x, y, w, h);

    let own = ui.id(("bubble", correct, p.tab, p.range.start));
    // It hops out of the word: a little too far, and back.
    let k = ui.glide_from(own, 0.0, 1.0, if correct { 220 } else { 140 });
    let hop = -7.0 * (1.0 - k) + if correct { 2.5 * (k * std::f32::consts::PI).sin() } else { 0.0 };
    ui.shift(0.0, if above { -hop } else { hop }, k);
    let rad = if correct { (ui.theme.radius as f32 * 1.5).min(16.0) } else { round(ui, h) };
    ui.canvas.shadow(Rect { y: y + 4.0, ..p.area }.scaled(ui.scale), rad * ui.scale, 20.0 * ui.scale, 46);
    ui.fill(p.area, rad, c.surface);
    ui.frame(p.area, rad, c.border_strong);
    if correct {
        beak(ui, p.area, mid.clamp(x + rad + 8.0, x + w - rad - 8.0), above);
    }

    // Where each one is.
    let words_y = y + pad + head;
    let foot_y = y + h - pad - pill + 4.0;
    p.boxes.clear();
    let mut at = x + pad;
    for (i, &wide) in widths.iter().enumerate() {
        if i == n {
            // These have no ground, so their signs stand nearer to the edge.
            at = x + pad - 6.0;
        }
        p.boxes.push(Rect::new(at, if i < n { words_y } else { foot_y }, wide.min(w - 2.0 * pad), pill));
        at += wide + GAP;
    }

    ui.begin("popup", Role::ListBox, if correct { "Corrections" } else { "Suggestions" }, p.area);
    if correct {
        let mut t = Rect::new(x + pad, y + pad - 3.0, w - 2.0 * pad, head);
        let f = t.take_left(18.0).center(18.0, 18.0);
        face(ui, f, has_words);
        t.take_left(space::S8);
        ui.label(t, title, BODY, c.text_2);
        if n > 0 {
            ui.fill(Rect::new(x + pad, foot_y - 5.0, w - 2.0 * pad, 1.0), 0.0, c.border);
        }
        for b in &p.boxes[..n] {
            let r = round(ui, pill);
            ui.fill(*b, r, c.surface_2);
        }
    } else {
        let mut t = p.area.inset(pad, 0.0);
        t.take_right(2.0);
        let key = t.take_right(tab_w).center(tab_w, 18.0);
        ui.frame(key, round(ui, 10.0), c.border_strong);
        ui.text(key, "Tab", SMALL, c.text_2, 0.5);
    }
    // One light that slides from word to word.
    if let Some(b) = p.selected.map(|i| p.boxes[i]) {
        let to = |ui: &mut Ui, name: &str, v: f32| {
            let id = ui.id((name, correct, p.range.start));
            ui.glide(id, v, suite_ui::FAST)
        };
        let b = Rect::new(to(ui, "x", b.x), to(ui, "y", b.y), to(ui, "w", b.w), b.h);
        let r = round(ui, pill);
        ui.fill(b, r, c.selection);
    }
    let mut clicked = None;
    for (i, r) in p.rows.iter().enumerate() {
        let b = p.boxes[i];
        let on = p.selected == Some(i);
        let mut t = b.inset(SIDE, 0.0);
        let text = match r {
            Row::Word(w) => w.as_str(),
            Row::Add => "Add to dictionary",
            Row::Ignore => "Ignore",
        };
        match r {
            Row::Word(_) if correct => ui.text(t, text, strong, c.text, 0.5),
            Row::Word(w) => {
                // What is typed already steps back: the new part is what matters.
                let n = p.word.chars().count();
                let (head, tail) = w.split_at(w.char_indices().nth(n).map_or(w.len(), |x| x.0));
                let head_w = ui.shape(head, BODY, None).size().0 / ui.scale;
                ui.text(t, head, BODY, c.text_2, 0.0);
                ui.text(Rect { x: t.x + head_w, w: (t.w - head_w + 2.0).max(0.0), ..t }, tail, strong, c.text, 0.0);
            }
            Row::Add | Row::Ignore => {
                let color = if on { c.text } else { c.text_2 };
                ui.icon(t.take_left(11.0), if *r == Row::Add { Icon::Plus } else { Icon::Close }, 11.0, color);
                t.take_left(5.0);
                ui.text(t, text, SMALL, color, 0.0);
            }
        }
        let id = ui.id(("row", i));
        // The mouse was handled before the text got it.
        if ui.interact(id, b, false).clicked {
            clicked = Some(i);
        }
        ui.node(id, Role::ListBoxOption, text, b, |n| {
            n.set_selected(on);
            n.add_action(Action::Click)
        });
    }
    ui.end();
    ui.unshift();
    clicked
}

/// The point of the bubble, towards the word. It opens the border where it stands.
fn beak(ui: &mut Ui, area: Rect, mid: f32, above: bool) {
    let c = ui.theme.colors;
    let k = ui.scale;
    const HALF: f32 = 7.0;
    const LONG: f32 = 6.0;
    let line = k.round().max(1.0);
    // The inner side of the border, and which way is out. Pixels.
    let (base, out) = if above { (area.bottom() * k - line, 1.0) } else { (area.y * k + line, -1.0) };
    let (mid, half, long) = (mid * k, HALF * k, LONG * k + line);
    for i in 0..long as i32 {
        let wide = half * (1.0 - i as f32 / long);
        let y = if above { base + i as f32 } else { base - i as f32 - 1.0 };
        ui.canvas.fill(Rect::new(mid - wide, y, 2.0 * wide, 1.0), 0.0, c.surface);
    }
    let foot = base - out * line / 2.0 + out * line;
    ui.canvas.strokes(&[vec![(mid - half, foot), (mid, base + out * long), (mid + half, foot)]], line, c.border_strong);
}
