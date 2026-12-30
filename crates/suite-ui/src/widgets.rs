//! The widgets. All sizes are logical pixels.

use crate::canvas::Rect;
use crate::icon::Icon;
use crate::input::{Cursor, Ime, Key, Mods};
use crate::motion::{part, rest, BASE, FAST, STEP};
use crate::text::{Face, Style};
use crate::ui::{Field, Id, Response, Strip, Ui};
use accesskit::{Action, Role, Toggled};
use suite_theme::ink_tab;
use suite_tokens::{space, text_size};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

pub const BODY: Style = Style::new(Face::Sans, text_size::SM);
pub const SMALL: Style = Style::new(Face::Sans, text_size::XS);
pub const TITLE: Style = Style::new(Face::Sans, text_size::LG).weight(600);
const BAR: f32 = 10.0;
/// The room of a line between the items of a menu, and of the text below them.
const MENU_GAP: f32 = 9.0;
const MENU_FOOT: f32 = 32.0;
const MENU_HINT_W: f32 = 460.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The one main action.
    Primary,
    Normal,
    /// No border until the mouse is over it.
    Quiet,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub keys: String,
    pub checked: Option<bool>,
    pub disabled: bool,
    /// A line above it.
    pub separate: bool,
    /// What it does, in plain words. Shows below the menu while the item is chosen.
    pub hint: String,
    /// One of several, only one of which is on: a check mark, not a box to switch.
    pub one_of: bool,
    /// The name of the items below it. Nothing to click; also set `disabled`.
    pub heading: bool,
}

/// A page of a `menu_book`.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuPage {
    pub icon: Icon,
    pub label: String,
    pub items: Vec<MenuItem>,
}

impl MenuItem {
    pub fn new(label: impl Into<String>, keys: impl Into<String>) -> MenuItem {
        MenuItem { label: label.into(), keys: keys.into(), ..MenuItem::default() }
    }

    pub fn heading(label: impl Into<String>) -> MenuItem {
        MenuItem { label: label.into(), heading: true, disabled: true, ..MenuItem::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    Pick(usize),
    Close,
    /// Left or Right: the menu bar opens the menu beside it.
    Beside(i32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub title: String,
    pub hint: String,
    pub modified: bool,
    /// The same tab in every run, wherever it is; 0 when tabs never move.
    pub key: u64,
    /// It was saved then: a check mark says so for a moment.
    pub saved: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent {
    Select(usize),
    Close(usize),
    New,
    /// Dragged from one place to another.
    Move(usize, usize),
    /// Held outside of the strip. Comes as long as it is there.
    Pull(usize),
    /// Let go there.
    Out(usize),
    /// Right click.
    Menu(usize),
    /// The button for all tabs, which is there when they don't fit.
    List,
}

/// A row of a `list`.
#[derive(Clone, Debug, Default)]
pub struct ListRow {
    pub icon: Option<Icon>,
    pub label: String,
    /// Quiet text on the right.
    pub note: String,
    /// Steps from the left.
    pub depth: u32,
    /// Folders: open or closed.
    pub open: Option<bool>,
    /// Shown fainter: it can't be used here.
    pub dim: bool,
    /// A frame around it: its menu is open.
    pub marked: bool,
    /// The name of the rows below it. It can't be chosen.
    pub heading: bool,
    /// `note` is a path: its end is what shows.
    pub path: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEvent {
    /// Click, or the arrow keys while the list has the focus.
    Select(usize),
    /// Double-click or Enter.
    Open(usize),
    Menu(usize),
}

impl Ui<'_> {
    fn focus_ring(&mut self, r: Rect, focused: bool) {
        if focused && self.mem.by_key {
            let c = self.theme.colors.accent;
            self.frame(r.inset(-2.0, -2.0), self.radius() + 2.0, c);
        }
    }

    pub fn label(&mut self, r: Rect, text: &str, style: Style, color: u32) {
        self.text(r, text, style, color, 0.0);
        let id = self.id(("label", text, r.x as i32, r.y as i32));
        self.node(id, Role::Label, text, r, |n| n.set_value(text));
    }

    /// Text that wraps. Returns its height.
    pub fn paragraph(&mut self, r: Rect, text: &str, style: Style, color: u32) -> f32 {
        let mut y = r.y;
        for part in text.split('\n') {
            let p = self.shape(part, style, Some(r.w));
            self.para(&p, r.x, y, color);
            y += p.size().1 / self.scale;
        }
        let id = self.id(("text", text));
        self.node(id, Role::Label, text, Rect { h: y - r.y, ..r }, |n| n.set_value(text));
        y - r.y
    }

    pub fn button(&mut self, r: Rect, label: &str, look: Look) -> bool {
        let id = self.id(("button", label));
        let a = self.interact(id, r, true);
        let c = self.theme.colors;
        let rad = self.radius();
        // It gets a little smaller while it is pressed.
        let (over, press) = self.felt(id, &a);
        let b = r.inset(press.round(), press.round());
        let fg = match look {
            Look::Primary => {
                self.fill(b, rad, c.accent);
                self.shift(0.0, 0.0, over);
                self.frame(b, rad, c.text);
                self.unshift();
                c.on_accent
            }
            Look::Normal => {
                let ground = suite_theme::mix(c.surface, c.surface_2, over);
                self.fill(b, rad, suite_theme::mix(ground, c.surface_3, press));
                self.frame(b, rad, c.border_strong);
                c.text
            }
            Look::Quiet => {
                self.feel(id, b, rad, &a);
                suite_theme::mix(c.text_2, c.text, over)
            }
        };
        self.focus_ring(r, a.focused);
        self.text(r.inset(space::S8, 0.0), label, BODY.weight(500), fg, 0.5);
        self.node(id, Role::Button, label, r, |n| n.add_action(Action::Click));
        a.clicked
    }

    /// `label` is for screen readers. `on` marks a button that is switched on.
    pub fn icon_button(&mut self, r: Rect, icon: Icon, label: &str, on: bool) -> bool {
        self.icon_button_at(r, r.x, icon, label, on)
    }

    /// `x`: where it is drawn while it moves to its place `r`. The plus turns when it is clicked.
    fn icon_button_at(&mut self, r: Rect, x: f32, icon: Icon, label: &str, on: bool) -> bool {
        let id = self.id(("icon", label));
        let a = self.interact(id, r, true);
        let c = self.theme.colors;
        let b = Rect { x, ..r };
        if on {
            self.fill(b, self.radius(), c.surface_2);
        }
        let rad = self.radius();
        let press = self.feel(id, b, rad, &a);
        self.focus_ring(b, a.focused);
        let mut turn = 0.0;
        if icon == Icon::Plus {
            if a.clicked {
                self.kick(part(id, 3), 200);
            }
            turn = -0.25 * self.glide(part(id, 3), 0.0, 200);
        }
        self.icon_turned(b, icon, 16.0 - 3.0 * press, if on { c.accent_text } else if a.hovered { c.text } else { c.text_2 }, turn);
        self.node(id, Role::Button, label, r, |n| {
            n.add_action(Action::Click);
            if on {
                n.set_toggled(Toggled::True);
            }
        });
        self.tip(r, label);
        a.clicked
    }

    /// A switch with its label on the left of `r`. True when it was changed.
    pub fn switch(&mut self, r: Rect, label: &str, on: &mut bool) -> bool {
        let id = self.id(("switch", label));
        let a = self.interact(id, r, true);
        if a.clicked {
            *on = !*on;
        }
        let c = self.theme.colors;
        let s = Rect::new(r.right() - 36.0, r.y + (r.h - 20.0) / 2.0, 36.0, 20.0);
        self.text(Rect { w: r.w - 44.0, ..r }, label, BODY, c.text, 0.0);
        let k = self.glide(id, *on as u32 as f32, BASE);
        self.fill(s, 10.0, suite_theme::mix(c.surface_3, c.accent, k));
        if k < 1.0 {
            self.frame(s, 10.0, suite_theme::mix(c.border_strong, c.accent, k));
        }
        self.fill(Rect::new(s.x + 3.0 + 16.0 * k, s.y + 3.0, 14.0, 14.0), 7.0, suite_theme::mix(c.text_2, c.on_accent, k));
        self.focus_ring(s, a.focused);
        let state = if *on { Toggled::True } else { Toggled::False };
        self.node(id, Role::Switch, label, r, |n| {
            n.add_action(Action::Click);
            n.set_toggled(state);
        });
        a.clicked
    }

    /// Shows the choice made; a click asks the app to open a menu at `r`.
    pub fn select(&mut self, r: Rect, label: &str, value: &str) -> bool {
        let id = self.id(("select", label));
        let a = self.interact(id, r, true);
        let c = self.theme.colors;
        let (over, _) = self.felt(id, &a);
        self.fill(r, self.radius(), suite_theme::mix(c.surface, c.surface_2, over));
        self.frame(r, self.radius(), c.border_strong);
        self.focus_ring(r, a.focused);
        self.text(Rect::new(r.x + space::S8, r.y, r.w - 32.0, r.h), value, BODY, c.text, 0.0);
        self.icon(Rect::new(r.right() - 24.0, r.y, 20.0, r.h), Icon::Down, 12.0, c.text_2);
        self.node(id, Role::ComboBox, label, r, |n| {
            n.add_action(Action::Click);
            n.set_value(value);
        });
        a.clicked
    }

    /// Places of a panel in the middle of the window, over a dimmed window. Escape is the app's.
    pub fn dialog(&mut self, title: &str, w: f32, h: f32) -> Rect {
        let c = self.theme.colors;
        let all = Rect::new(0.0, 0.0, self.size.0, self.size.1);
        self.canvas.shade(all.scaled(self.scale), 0, 110);
        let r = all.center(w.min(self.size.0 - 16.0), h.min(self.size.1 - 16.0));
        self.panel(r);
        let mut inner = r.inset(space::S24, space::S20);
        self.begin(("dialog", title), Role::Dialog, title, r);
        let t = inner.take_top(28.0);
        self.text(t, title, TITLE, c.text, 0.0);
        inner.take_top(space::S8);
        inner
    }

    /// The box of menus, dialogs and the palette.
    pub fn panel(&mut self, r: Rect) {
        let c = self.theme.colors;
        let rad = self.theme.radius as f32;
        // It falls a little down, so the panel stands off the text.
        self.canvas.shadow(Rect { y: r.y + 4.0, ..r }.scaled(self.scale), rad * self.scale, 18.0 * self.scale, 46);
        self.fill(r, rad, c.surface);
        self.frame(r, rad, c.border_strong);
    }

    // ------------------------------------------------------------ text field

    /// One line of text. True when it changed. Enter, Escape, Up and Down are left to the app.
    pub fn text_field(&mut self, r: Rect, label: &str, hint: &str, text: &mut String) -> bool {
        self.field(r, label, hint, text, false)
    }

    /// A text field that shows dots, also to screen readers, and copies nothing.
    pub fn password_field(&mut self, r: Rect, label: &str, text: &mut String) -> bool {
        self.field(r, label, "", text, true)
    }

    fn field(&mut self, r: Rect, label: &str, hint: &str, text: &mut String, secret: bool) -> bool {
        let id = self.field_id(label);
        let mut a = self.interact_field(id, r);
        let before = text.clone();
        let len = text.encode_utf16().count();
        let mut f = self.mem.fields.get(&id).copied().unwrap_or(Field { anchor: 0, caret: len, scroll: 0.0 });
        f.anchor = f.anchor.min(len);
        f.caret = f.caret.min(len);
        let inner = r.inset(space::S8, 0.0);
        if a.focused {
            if secret && self.input.mods.main() && matches!(self.input.key, Some(Key::Letter('c' | 'x'))) {
                self.input.key = None;
            }
            self.field_keys(text, &mut f);
            let asked = self.input.action.take_if(|q| q.target_node == id && q.action == Action::SetValue);
            if let Some(accesskit::ActionData::Value(v)) = asked.and_then(|q| q.data) {
                *text = v.into();
                f.caret = text.encode_utf16().count();
                f.anchor = f.caret;
            }
        }
        // What shows: with the text of an input method in it.
        let pre: Vec<u16> = if a.focused { self.mem.preedit.encode_utf16().collect() } else { Vec::new() };
        let mut shown: Vec<u16> = text.encode_utf16().collect();
        let at = f.caret.min(shown.len());
        shown.splice(at..at, pre.iter().copied());
        let shown = if secret { "\u{2022}".repeat(shown.len()) } else { String::from_utf16_lossy(&shown) };
        let p = self.shape(&shown, BODY, None);
        let sc = self.scale;
        if a.hovered {
            self.out.cursor = Cursor::Text;
        }
        if a.held || (self.input.pressed && a.hovered) {
            let (pos, _) = p.hit(0, (self.input.mouse.0 - inner.x + f.scroll) * sc);
            f.caret = pos;
            if self.input.pressed && !self.input.mods.shift {
                f.anchor = pos;
            }
            if a.double {
                let (s, e) = word_at(text, pos);
                (f.anchor, f.caret) = (s, e);
                self.mem.active = None;
                a.held = false;
            }
        }
        let caret_x = p.x_of(0, f.caret + pre.len()) / sc;
        f.scroll = f.scroll.clamp((caret_x - inner.w + 2.0).max(0.0), caret_x.max(0.0));
        let c = self.theme.colors;
        let rad = self.radius();
        self.fill(r, rad, c.editor_bg);
        self.frame(r, rad, if a.focused { c.accent } else { c.border_strong });
        self.clip(inner.inset(-2.0, 0.0));
        let x = inner.x - f.scroll;
        let y = r.y + (r.h - 20.0) / 2.0;
        if text.is_empty() && pre.is_empty() {
            // Beside the caret, not under it.
            self.text(Rect { x: inner.x + 3.0, w: inner.w - 3.0, ..inner }, hint, BODY, c.text_3, 0.0);
        } else {
            let (s, e) = (f.anchor.min(f.caret), f.anchor.max(f.caret));
            if a.focused && s != e {
                let (x0, x1) = (p.x_of(0, s) / sc, p.x_of(0, e) / sc);
                self.fill(Rect::new(x + x0.min(x1), y, (x1 - x0).abs(), 20.0), 0.0, c.selection);
            }
            self.para(&p, x, r.y + (r.h - p.size().1 / sc) / 2.0, c.text);
            if !pre.is_empty() {
                let x0 = p.x_of(0, f.caret) / sc;
                self.fill(Rect::new(x + x0, y + 18.0, caret_x - x0, 1.0), 0.0, c.text);
            }
        }
        if a.focused {
            let caret = Rect::new(x + caret_x, y + 1.0, 1.5, 18.0);
            self.fill(caret, 0.0, c.accent);
            self.ime_at(caret);
        }
        self.unclip();
        self.mem.fields.insert(id, f);
        let value = if secret { "\u{2022}".repeat(text.encode_utf16().count()) } else { text.clone() };
        self.node(id, if secret { Role::PasswordInput } else { Role::TextInput }, label, r, |n| {
            n.set_value(value);
            n.set_placeholder(hint);
            n.add_action(Action::Focus);
            n.add_action(Action::SetValue);
        });
        let changed = *text != before;
        self.out.again |= changed;
        changed
    }

    /// The id of `text_field(label)` in the open group, to give it the focus.
    pub fn field_id(&self, label: &str) -> Id {
        self.id(("field", label))
    }

    /// Gives a field the focus and selects all of its text.
    pub fn focus_field(&mut self, label: &str) {
        let id = self.field_id(label);
        self.mem.fields.insert(id, Field { anchor: 0, caret: usize::MAX, scroll: 0.0 });
        self.set_focus(Some(id));
    }

    // Space and Enter are not clicks here.
    fn interact_field(&mut self, id: Id, r: Rect) -> Response {
        let key = self.input.key.take();
        let text = std::mem::take(&mut self.input.text);
        let a = self.interact(id, r, true);
        self.input.key = key;
        self.input.text = text;
        a
    }

    fn field_keys(&mut self, text: &mut String, f: &mut Field) {
        let mut u: Vec<u16> = text.encode_utf16().collect();
        match self.take_ime() {
            Some(Ime::Preedit(s, _)) => {
                self.mem.preedit = s;
                self.out.again = true;
            }
            Some(Ime::Commit(s)) => {
                self.mem.preedit.clear();
                put(&mut u, f, &s);
            }
            None => {}
        }
        let m = self.input.mods;
        let mac = cfg!(target_os = "macos");
        let word = if mac { m.alt } else { m.ctrl };
        let s = String::from_utf16_lossy(&u);
        let mut stops: Vec<usize> = vec![0];
        for g in s.graphemes(true) {
            stops.push(stops[stops.len() - 1] + g.encode_utf16().count());
        }
        let prev = |p: usize| if word { word_edge(&s, p, false) } else { stops.iter().rev().find(|&&x| x < p).copied().unwrap_or(0) };
        let next = |p: usize| if word { word_edge(&s, p, true) } else { stops.iter().find(|&&x| x > p).copied().unwrap_or(p) };
        let sel = (f.anchor.min(f.caret), f.anchor.max(f.caret));
        let mut used = true;
        let go = |f: &mut Field, to: usize| {
            f.caret = to;
            if !m.shift {
                f.anchor = to;
            }
        };
        match self.input.key {
            Some(Key::Left) if sel.0 != sel.1 && !m.shift => go(f, sel.0),
            Some(Key::Right) if sel.0 != sel.1 && !m.shift => go(f, sel.1),
            Some(Key::Left) if mac && m.logo => go(f, 0),
            Some(Key::Right) if mac && m.logo => go(f, u.len()),
            Some(Key::Left) => go(f, prev(f.caret)),
            Some(Key::Right) => go(f, next(f.caret)),
            Some(Key::Home) => go(f, 0),
            Some(Key::End) => go(f, u.len()),
            Some(Key::Backspace) => {
                if sel.0 == sel.1 {
                    f.anchor = prev(f.caret);
                }
                put(&mut u, f, "");
            }
            Some(Key::Delete) => {
                if sel.0 == sel.1 {
                    f.anchor = next(f.caret);
                }
                put(&mut u, f, "");
            }
            Some(Key::Letter(c @ ('a' | 'c' | 'x' | 'v'))) if m.main() && !m.shift && !(m.ctrl && m.alt) => match c {
                'a' => (f.anchor, f.caret) = (0, u.len()),
                'v' => {
                    if let Some(t) = self.clip.get() {
                        put(&mut u, f, t.lines().next().unwrap_or(""));
                    }
                }
                _ if sel.0 != sel.1 => {
                    self.clip.set(String::from_utf16_lossy(&u[sel.0..sel.1]));
                    if c == 'x' {
                        put(&mut u, f, "");
                    }
                }
                _ => {}
            },
            _ => {
                let typed: String = self.input.text.chars().filter(|c| !c.is_control()).collect();
                used = !typed.is_empty();
                if used {
                    put(&mut u, f, &typed);
                }
            }
        }
        if used {
            self.input.key = None;
            self.input.text.clear();
        }
        *text = String::from_utf16_lossy(&u);
    }

    // ------------------------------------------------------------ scrolling and lists

    /// A scroll bar at the right of `r` for content `total` high. Returns how far it is scrolled.
    pub fn scroll(&mut self, id: Id, r: Rect, total: f32) -> f32 {
        let max = (total - r.h).max(0.0);
        let mut at = self.mem.scroll.get(&id).copied().unwrap_or(0.0) + self.take_wheel(r).1;
        if max > 0.0 {
            let track = Rect::new(r.right() - BAR, r.y, BAR, r.h);
            let len = (r.h * r.h / total).max(24.0).min(r.h);
            let room = (r.h - len).max(1.0);
            let bar = Id::from(id.0 ^ 0x5C);
            let a = self.interact(bar, track, false);
            let y = r.y + at.clamp(0.0, max) / max * room;
            if self.input.pressed && a.held {
                let on = self.input.mouse.1 >= y && self.input.mouse.1 < y + len;
                self.mem.grab = if on { self.input.mouse.1 - y } else { len / 2.0 };
            }
            if a.held {
                at = (self.input.mouse.1 - self.mem.grab - r.y) / room * max;
            }
            at = at.clamp(0.0, max);
            let c = self.theme.colors;
            let y = r.y + at / max * room;
            self.fill(Rect::new(track.x + 2.0, y, BAR - 4.0, len), 3.0, if a.held || a.hovered { c.text_3 } else { c.border_strong });
        }
        let at = at.clamp(0.0, max);
        self.mem.scroll.insert(id, at);
        at
    }

    /// Scrolls `id` so that `y..y + h` of its content shows in a view `view` high.
    pub fn scroll_to(&mut self, id: Id, y: f32, h: f32, view: f32) {
        let at = self.mem.scroll.entry(id).or_default();
        *at = at.min(y).max(y + h - view).max(0.0);
    }

    /// Rows of the same height; `row` is asked only for those that show.
    /// `keys`: Up, Down, Home, End and Enter work even without the focus (the palette).
    pub fn list(&mut self, r: Rect, label: &str, count: usize, selected: Option<usize>, keys: bool, mut row: impl FnMut(usize) -> ListRow) -> Option<ListEvent> {
        let row_h = self.mem.row_height();
        let id = self.begin(("list", label), Role::ListBox, label, r);
        let mut event = None;
        // The list itself takes the focus, not each row.
        let key = self.input.key.take();
        let a = self.interact(id, r, !keys);
        self.input.key = key;
        if (a.focused || keys) && self.enabled && count > 0 && self.input.mods == Mods::default() {
            let at = selected.unwrap_or(0).min(count - 1);
            let page = ((r.h / row_h) as usize).max(1);
            let mut to = match self.input.key {
                Some(Key::Up) => Some(at.saturating_sub(1)),
                Some(Key::Down) => Some(if selected.is_none() { 0 } else { (at + 1).min(count - 1) }),
                Some(Key::PageUp) => Some(at.saturating_sub(page)),
                Some(Key::PageDown) => Some((at + page).min(count - 1)),
                Some(Key::Home) if !keys => Some(0),
                Some(Key::End) if !keys => Some(count - 1),
                _ => None,
            };
            // Past a heading, in the same direction; back when there is nothing behind it.
            if let Some(t) = to.filter(|&t| row(t).heading) {
                let down = t > at || selected.is_none();
                let next = if down { (t + 1..count).find(|&i| !row(i).heading) } else { (0..t).rev().find(|&i| !row(i).heading) };
                to = next.or(Some(at)).filter(|&i| !row(i).heading);
            }
            if let Some(to) = to {
                event = Some(ListEvent::Select(to));
                self.scroll_to(id, to as f32 * row_h, row_h, r.h);
            } else if self.input.key == Some(Key::Enter) && selected.is_some() {
                event = Some(ListEvent::Open(at));
            }
            if event.is_some() {
                self.input.key = None;
                self.input.text.clear();
            }
        }
        let off = self.scroll(id, r, count as f32 * row_h);
        let bar = if count as f32 * row_h > r.h { BAR } else { 0.0 };
        self.clip(r);
        let c = self.theme.colors;
        let first = (off / row_h) as usize;
        let last = (((off + r.h) / row_h).ceil() as usize).min(count);
        let faint = suite_theme::mix(c.text_3, c.bg, 0.45);
        for i in first..last {
            let b = Rect::new(r.x, r.y + i as f32 * row_h - off, r.w - bar, row_h);
            let item = row(i);
            let on = selected == Some(i);
            let rid = self.id(i);
            if item.heading {
                self.text(Rect::new(b.x + space::S12, b.y + 3.0, b.w - space::S24, row_h - 3.0), &item.label, SMALL.weight(600), c.text_3, 0.0);
                self.node(rid, Role::Label, &item.label, b.and(r), |n| n.set_value(item.label.as_str()));
                continue;
            }
            let a = self.interact(rid, b, false);
            if a.right {
                event = Some(ListEvent::Menu(i));
            } else if a.double {
                event = Some(ListEvent::Open(i));
            } else if a.clicked {
                event = event.or(Some(ListEvent::Select(i)));
            }
            if on || a.hovered {
                self.fill(b, 0.0, if on { c.selection } else { c.surface_2 });
            }
            if on {
                self.fill(Rect::new(b.x, b.y + ink_tab::INSET, ink_tab::THICKNESS, row_h - ink_tab::INSET * 2.0), ink_tab::RADIUS, c.accent);
            }
            if item.marked {
                self.frame(b.inset(2.0, 1.0), self.radius(), c.accent);
            }
            let mut x = b.x + space::S12 + item.depth as f32 * space::S12;
            if let Some(open) = item.open {
                self.icon(Rect::new(x - 2.0, b.y, 12.0, row_h), if open { Icon::Down } else { Icon::Right }, 10.0, c.text_3);
            }
            if item.open.is_some() || item.depth > 0 {
                x += space::S12;
            }
            if let Some(ic) = item.icon {
                self.icon(Rect::new(x, b.y, 16.0, row_h), ic, 14.0, if item.dim { faint } else { c.text_2 });
                x += 22.0;
            }
            let mut right = b.right() - space::S8;
            let mut cut = false;
            if !item.note.is_empty() {
                let all = self.measure(&item.note, SMALL, None).0;
                let w = all.min(b.w / 2.0);
                cut = all > w;
                right -= w;
                let note = if item.path { self.text_end(&item.note, SMALL, w) } else { item.note.clone() };
                self.text(Rect::new(right, b.y, w, row_h), &note, SMALL, c.text_3, 1.0);
                right -= space::S8;
            }
            if a.hovered {
                let long = self.measure(&item.label, BODY, None).0 > right - x;
                self.tip(b, &match (long, cut) {
                    (_, true) => format!("{}\n{}", item.label, item.note),
                    (true, _) => item.label.clone(),
                    _ => String::new(),
                });
            }
            self.text(Rect::new(x, b.y, right - x, row_h), &item.label, BODY, if on { c.text } else if item.dim { faint } else { c.text_2 }, 0.0);
            self.node(rid, Role::ListBoxOption, &item.label, b.and(r), |n| {
                n.set_selected(on);
                n.set_position_in_set(i);
                n.set_size_of_set(count);
                n.add_action(Action::Click);
                if let Some(o) = item.open {
                    n.set_expanded(o);
                }
            });
        }
        self.unclip();
        self.end();
        self.out.again |= event.is_some();
        event
    }

    // ------------------------------------------------------------ menus

    /// A menu that opens at the corner `at` and stays in the window. Draw it last,
    /// with the rest not `enabled`. `selected` is the row the arrow keys are on.
    pub fn menu(&mut self, label: &str, at: (f32, f32), items: &[MenuItem], selected: &mut Option<usize>) -> Option<MenuEvent> {
        let foot = Self::menu_foot_height(items);
        let w = self.menu_width(items).max(if foot > 0.0 { MENU_HINT_W } else { 0.0 }).min(self.size.0 - 8.0);
        let h = self.menu_full_height(items).min(self.size.1 - 8.0);
        let r = self.menu_place(at, w, h);
        let event = self.menu_keys(r, items, selected);
        self.panel(r);
        let id = self.begin(("menu", label), Role::Menu, label, r);
        let mut view = r;
        if foot > 0.0 {
            let f = view.take_bottom(foot);
            self.menu_foot(f, items, *selected);
        }
        let event = self.menu_rows(id, view.inset(4.0, 4.0), items, selected).or(event);
        self.end();
        self.out.again |= event.is_some();
        event
    }

    /// All menus of an app in one panel: their names stay on the left, the items of `page` are beside them.
    /// It keeps its size, so nothing moves when another page opens. Left and Right turn the pages.
    pub fn menu_book(&mut self, label: &str, at: (f32, f32), pages: &[MenuPage], page: &mut usize, selected: &mut Option<usize>) -> Option<MenuEvent> {
        let row_h = self.mem.row_height().max(30.0);
        // In a narrow window the icons have to do.
        let side = if self.size.0 < 520.0 { 44.0 } else { 136.0 };
        let wide = pages.iter().map(|p| self.menu_width(&p.items)).fold(MENU_HINT_W - side, f32::max);
        let tall = pages.iter().map(|p| self.menu_height(&p.items)).fold(pages.len() as f32 * row_h, f32::max);
        let w = (side + wide).min(self.size.0 - 8.0);
        let h = (tall + 8.0 + MENU_FOOT).min(self.size.1 - 8.0);
        let r = self.menu_place(at, w, h);
        *page = (*page).min(pages.len() - 1);
        let mut event = self.menu_keys(r, &pages[*page].items, selected);
        if let Some(MenuEvent::Beside(by)) = event {
            *page = (*page as i32 + by).rem_euclid(pages.len() as i32) as usize;
            *selected = pages[*page].items.iter().position(|i| !i.disabled);
            event = None;
            self.out.again = true;
        }
        self.panel(r);
        self.begin(("menu", label), Role::Menu, label, r);
        let c = self.theme.colors;
        let mut view = r;
        let foot = view.take_bottom(MENU_FOOT);
        let left = view.take_left(side);
        self.fill(Rect::new(left.right() - 1.0, left.y + 1.0, 1.0, left.h - 1.0), 0.0, c.border);
        self.clip(left);
        let mut names = left.inset(4.0, 4.0);
        for (i, p) in pages.iter().enumerate() {
            let b = names.take_top(row_h);
            let pid = self.id(("page", i));
            let a = self.interact(pid, b, false);
            if a.clicked && *page != i {
                *page = i;
                *selected = None;
                self.out.again = true;
            }
            let on = *page == i;
            if on || a.hovered {
                self.fill(b, self.radius(), if on { c.selection } else { c.surface_2 });
            }
            let fg = if on { c.text } else { c.text_2 };
            self.icon(Rect::new(b.x + 8.0, b.y, 20.0, b.h), p.icon, 15.0, if on { c.accent_text } else { c.text_2 });
            if side > 60.0 {
                self.text(Rect::new(b.x + 36.0, b.y, b.w - 40.0, b.h), &p.label, BODY.weight(if on { 600 } else { 400 }), fg, 0.0);
            }
            self.node(pid, Role::MenuItem, &p.label, b, |n| {
                n.add_action(Action::Click);
                n.set_expanded(on);
            });
        }
        self.unclip();
        let items = &pages[*page].items;
        self.menu_foot(foot, items, *selected);
        let sub = self.begin(("page items", *page), Role::Group, &format!("{} menu", pages[*page].label), view);
        let event = self.menu_rows(sub, view.inset(4.0, 4.0), items, selected).or(event);
        self.end();
        self.end();
        self.out.again |= event.is_some();
        event
    }

    fn menu_width(&mut self, items: &[MenuItem]) -> f32 {
        let mut w: f32 = 180.0;
        for i in items {
            let keys = if i.keys.is_empty() { 0.0 } else { self.measure(&i.keys, SMALL, None).0 + space::S24 };
            w = w.max(self.measure(&i.label, BODY, None).0 + keys + 28.0 + space::S16 + 8.0);
        }
        w
    }

    fn menu_height(&self, items: &[MenuItem]) -> f32 {
        items.iter().map(|i| self.mem.row_height() + if i.separate { MENU_GAP } else { 0.0 }).sum()
    }

    fn menu_foot_height(items: &[MenuItem]) -> f32 {
        if items.iter().any(|i| !i.hint.is_empty()) { MENU_FOOT } else { 0.0 }
    }

    /// The height of `menu` with these items, to open it above something.
    pub fn menu_full_height(&self, items: &[MenuItem]) -> f32 {
        self.menu_height(items) + 8.0 + Self::menu_foot_height(items)
    }

    fn menu_place(&self, at: (f32, f32), w: f32, h: f32) -> Rect {
        Rect::new(at.0.min(self.size.0 - w - 4.0).max(4.0), at.1.min(self.size.1 - h - 4.0).max(4.0), w, h)
    }

    /// The keyboard, and a click outside of `r`.
    fn menu_keys(&mut self, r: Rect, items: &[MenuItem], selected: &mut Option<usize>) -> Option<MenuEvent> {
        if !self.enabled {
            return None;
        }
        let step = |from: Option<usize>, by: i32| {
            let n = items.len() as i32;
            let mut i = from.map_or(if by > 0 { -1 } else { n }, |f| f as i32);
            for _ in 0..n {
                i = (i + by).rem_euclid(n);
                if !items[i as usize].disabled {
                    return Some(i as usize);
                }
            }
            None
        };
        let mut event = None;
        let mut used = true;
        match self.input.key {
            Some(Key::Down) => *selected = step(*selected, 1),
            Some(Key::Up) => *selected = step(*selected, -1),
            Some(Key::Home) => *selected = step(None, 1),
            Some(Key::End) => *selected = step(None, -1),
            Some(Key::Left) => event = Some(MenuEvent::Beside(-1)),
            Some(Key::Right) => event = Some(MenuEvent::Beside(1)),
            Some(Key::Escape) => event = Some(MenuEvent::Close),
            Some(Key::Enter) => event = selected.filter(|&i| !items[i].disabled).map(MenuEvent::Pick),
            Some(Key::Letter(c)) if self.input.mods == Mods::default() => {
                // A letter goes to the next item that starts with it.
                let n = items.len();
                let from = selected.map_or(0, |s| s + 1);
                let hit = (0..n).map(|i| (from + i) % n).find(|&i| !items[i].disabled && items[i].label.to_lowercase().starts_with(c));
                *selected = hit.or(*selected);
            }
            _ => used = false,
        }
        if used {
            self.input.key = None;
            self.input.text.clear();
            self.out.again = true;
        }
        if (self.input.pressed || self.input.right) && !r.contains(self.input.mouse) {
            event = Some(MenuEvent::Close);
        }
        event
    }

    /// What the chosen item does.
    fn menu_foot(&mut self, r: Rect, items: &[MenuItem], selected: Option<usize>) {
        let c = self.theme.colors;
        self.fill(Rect::new(r.x + 1.0, r.y, r.w - 2.0, 1.0), 0.0, c.border);
        let hint = selected.and_then(|i| items.get(i)).map_or("", |i| i.hint.as_str());
        let (text, fg) = if hint.is_empty() { ("Point at an item to see what it does.", c.text_3) } else { (hint, c.text_2) };
        self.text(r.inset(space::S12, 0.0), text, SMALL, fg, 0.0);
    }

    fn menu_rows(&mut self, id: Id, view: Rect, items: &[MenuItem], selected: &mut Option<usize>) -> Option<MenuEvent> {
        let row_h = self.mem.row_height();
        let c = self.theme.colors;
        let mut event = None;
        let off = self.scroll(id, view, self.menu_height(items));
        self.clip(view);
        let mut y = view.y - off;
        for (i, item) in items.iter().enumerate() {
            if item.separate {
                self.fill(Rect::new(view.x + space::S8, y + 4.0, view.w - space::S16, 1.0), 0.0, c.border);
                y += MENU_GAP;
            }
            let b = Rect::new(view.x, y, view.w, row_h);
            y += row_h;
            let mid = self.id(i);
            if item.heading {
                self.text(Rect::new(b.x + space::S8, b.y + 2.0, b.w - space::S16, row_h - 2.0), &item.label, SMALL.weight(600), c.text_3, 0.0);
                self.node(mid, Role::Label, &item.label, b, |n| n.set_value(item.label.as_str()));
                continue;
            }
            let over = self.input.moved && self.mouse_in(b);
            let a = if item.disabled { Response::default() } else { self.interact(mid, b, false) };
            // One that can't be used still says why.
            if (a.hovered && self.input.moved || over && !item.hint.is_empty()) && *selected != Some(i) {
                *selected = Some(i);
                self.out.again |= !item.hint.is_empty();
            }
            if a.clicked {
                event = Some(MenuEvent::Pick(i));
            }
            if *selected == Some(i) && !item.disabled {
                self.fill(b, self.radius(), if a.held { c.surface_3 } else { c.surface_2 });
            }
            let mark = Rect::new(b.x + 4.0, b.y, 20.0, row_h);
            match item.checked {
                // Something to switch: an empty box says so while it is off.
                Some(on) if !item.hint.is_empty() && !item.one_of => {
                    let q = mark.center(14.0, 14.0);
                    if on {
                        self.fill(q, 3.0, c.accent);
                        self.icon(q, Icon::Check, 12.0, c.on_accent);
                    } else {
                        self.frame(q, 3.0, if item.disabled { c.border } else { c.border_strong });
                    }
                }
                Some(true) => self.icon(mark, Icon::Check, 14.0, c.accent_text),
                _ => {}
            }
            let fg = if item.disabled { c.text_3 } else { c.text };
            let line = Rect::new(b.x + 28.0, b.y, b.w - 28.0 - space::S8, row_h);
            self.text(line, &item.label, BODY, fg, 0.0);
            self.text(line, &item.keys, SMALL, c.text_3, 1.0);
            let role = if item.one_of { Role::MenuItemRadio } else if item.checked.is_some() { Role::MenuItemCheckBox } else { Role::MenuItem };
            self.node(mid, role, &item.label, b, |n| {
                n.add_action(Action::Click);
                if let Some(on) = item.checked {
                    n.set_toggled(if on { Toggled::True } else { Toggled::False });
                }
                if item.disabled {
                    n.set_disabled();
                }
                if !item.keys.is_empty() {
                    n.set_keyboard_shortcut(item.keys.as_str());
                }
                if !item.hint.is_empty() {
                    n.set_description(item.hint.as_str());
                }
            });
        }
        self.unclip();
        event
    }

    // ------------------------------------------------------------ tabs

    /// The tabs from the left of `r`, then a button for a new one. Returns the
    /// width used too: what is right of it can move the window. `new_tip` is for the button.
    pub fn tabs(&mut self, r: Rect, tabs: &[Tab], current: usize, new_tip: &str) -> (f32, Option<TabEvent>) {
        const PLUS: f32 = 36.0;
        /// Narrower than this a name can't be read: the strip scrolls instead.
        const NAME: f32 = 140.0;
        let c = self.theme.colors;
        let mut event = None;
        let count = tabs.len().max(1) as f32;
        let mut buttons = PLUS;
        let mut new = true;
        let mut w = ((r.w - PLUS) / count).clamp(NAME, 200.0);
        let list = w * count > r.w - PLUS + 0.5 && tabs.len() > 1;
        if list {
            buttons += 32.0;
            // The name needs the room more: a new tab also comes from the menu and the keys.
            if r.w - buttons < 100.0 {
                buttons = 32.0;
                new = false;
            }
        }
        w = w.min((r.w - buttons).max(56.0));
        let all = w * tabs.len() as f32;
        let id = self.begin("tabs", Role::TabList, "Tabs", r);
        let view = Rect { w: (r.w - buttons).min(all).max(0.0), ..r };
        let max = (all - view.w).max(0.0);
        let wheel = self.take_wheel(view);
        // Brings the current tab into view when it changes, not after each scroll.
        let last = Id::from(id.0 ^ 1);
        let mut off = self.mem.scroll.get(&id).copied().unwrap_or(0.0) + wheel.0 + wheel.1;
        // Also when the strip got another width.
        let now = current as f32 + tabs.len() as f32 * 1000.0 + (view.w / 4.0).floor() / 1024.0;
        if self.mem.scroll.insert(last, now) != Some(now) {
            let x = current as f32 * w;
            off = off.min(x).max(x + w - view.w);
        }
        let off = off.clamp(0.0, max);
        self.mem.scroll.insert(id, off);
        // Where each one is drawn, on its way to its place. Not while the window changes its width.
        let run = self.mem.run;
        let mut old = std::mem::take(&mut self.mem.strip);
        let moves = !self.mem.still && run.wrapping_sub(old.run) <= 1 && old.width == r.w;
        let key = |i: usize| if tabs[i].key != 0 { tabs[i].key } else { i as u64 + 1 };
        let mut places: Vec<(f32, f32)> = Vec::with_capacity(tabs.len());
        for i in 0..tabs.len() {
            let (left, right) = (i as f32 * w, (i + 1) as f32 * w);
            let (one, two) = (self.id(("left", key(i))), self.id(("right", key(i))));
            if !moves {
                self.put(one, left);
                self.put(two, right);
            }
            // A new one grows out of the plus.
            let from = if i + 1 == tabs.len() { old.end.min(left + w) } else { left };
            places.push((self.glide_from(one, from, left, BASE), self.glide_from(two, from, right, BASE)));
        }
        let now = self.input.now;
        const LEAVE: Duration = Duration::from_millis(BASE);
        old.gone.retain(|g| now < g.3 + LEAVE);
        let closed: Vec<_> = old.tabs.iter().filter(|o| !(0..tabs.len()).any(|i| key(i) == o.0)).collect();
        if moves && closed.len() < 4 {
            old.gone.extend(closed.into_iter().map(|(_, title, left, right)| (title.clone(), *left, *right, now)));
        }
        let (ink_id, end_id, view_id) = (self.id("ink"), self.id("end"), self.id("view"));
        if !moves {
            self.put(ink_id, current as f32 * w);
            self.put(end_id, view.w);
            self.put(view_id, view.w);
        }
        let end = self.glide(end_id, view.w, BASE);
        // What each one looks like: its number, the mouse on it and on its close button.
        let mut looks: Vec<(usize, Response, bool)> = Vec::new();
        let mut dragged = None;
        self.clip(view);
        for (i, t) in tabs.iter().enumerate() {
            let b = Rect::new(r.x + i as f32 * w - off, r.y, w, r.h);
            if b.right() < view.x || b.x > view.right() {
                looks.push((i, Response::default(), false));
                continue;
            }
            let on = i == current;
            let tid = self.id(i);
            let close = Rect::new(b.right() - 28.0, b.y + (b.h - 20.0) / 2.0, 20.0, 20.0);
            let over_close = (on || w > 90.0) && self.mouse_in(close) && self.mouse_in(view);
            let drag = self.mem.active == Some(tid);
            let a = self.interact(tid, b, false);
            let (x, y) = self.input.mouse;
            if self.input.pressed && a.held && !over_close {
                self.mem.grab = x - b.x;
                self.mem.grabbed = true;
            }
            let grabbed = self.mem.grabbed;
            let out = drag && (y < r.y - 20.0 || y > r.bottom() + 24.0 || x < -20.0 || x > self.size.0 + 20.0);
            if out && a.held && self.input.key == Some(Key::Escape) {
                self.input.key = None;
                self.mem.active = None;
            } else if out && (a.held || self.input.released) {
                event = Some(if a.held { TabEvent::Pull(i) } else { TabEvent::Out(i) });
            } else if a.middle {
                event = Some(TabEvent::Close(i));
            } else if a.right {
                event = Some(TabEvent::Menu(i));
            } else if self.input.pressed && self.mouse_in(b) && !over_close && !on {
                event = Some(TabEvent::Select(i));
            } else if a.clicked && (over_close && !grabbed || self.input.action.is_some()) {
                event = Some(if over_close { TabEvent::Close(i) } else { TabEvent::Select(i) });
            }
            if a.held && grabbed && self.mem.active == Some(tid) {
                self.mem.lifted |= (x - self.mem.grab - b.x).abs() > 4.0 && tabs.len() > 1;
                if self.mem.lifted {
                    dragged = Some(i);
                    // It stays under the mouse, between the first and the last place.
                    let left = (x - self.mem.grab - r.x + off).clamp(0.0, all - w);
                    places[i] = (left, left + w);
                    let (one, two) = (self.id(("left", key(i))), self.id(("right", key(i))));
                    self.put(one, left);
                    self.put(two, left + w);
                }
            }
            if a.held && self.input.moved && grabbed && !out {
                let to = (((self.input.mouse.0 - r.x + off) / w).max(0.0) as usize).min(tabs.len() - 1);
                // Only once the mouse is well inside the other tab.
                let inside = ((self.input.mouse.0 - r.x + off) / w).fract();
                if (to > i && inside > 0.4) || (to < i && inside < 0.6) {
                    event = Some(TabEvent::Move(i, to));
                    // The mouse holds the tab, not its old place.
                    self.mem.active = Some(self.id(to));
                }
            }
            if over_close {
                self.tip(close, "Close tab");
            } else {
                self.tip(b.and(view), if t.hint.is_empty() { &t.title } else { &t.hint });
            }
            looks.push((i, a, over_close));
            self.node(tid, Role::Tab, &t.title, b.and(view), |n| {
                n.set_selected(on);
                n.set_position_in_set(i);
                n.set_size_of_set(tabs.len());
                n.add_action(Action::Click);
                if !t.hint.is_empty() {
                    n.set_description(t.hint.as_str());
                }
                if t.modified {
                    n.set_state_description("not saved");
                }
            });
        }
        self.unclip();
        // The room for them, with one that is just closing.
        self.clip(Rect { w: view.w.max(end), ..view });
        for (title, left, right, at) in &old.gone {
            let left_over = rest(now - *at, LEAVE);
            let b = Rect::new(r.x + left - off, r.y, (right - left) * left_over, r.h);
            self.clip(b);
            self.shift(0.0, 0.0, left_over);
            self.text(Rect::new(b.x + space::S12, b.y + 2.0, right - left - space::S12 - 32.0, b.h - 2.0), title, BODY, c.text_2, 0.0);
            self.unshift();
            self.unclip();
            self.wake_in(STEP);
        }
        // The one that the mouse holds lies over the others.
        looks.sort_by_key(|l| Some(l.0) == dragged);
        for (i, a, over_close) in looks {
            let (left, right) = places[i];
            let b = Rect::new(r.x + left - off, r.y, right - left, r.h);
            if b.right() < view.x || b.x > view.right() || b.w < 1.0 {
                continue;
            }
            self.tab_drawn(&tabs[i], b, self.id(("look", key(i))), &a, over_close, i == current, i + 1 < tabs.len() && i + 1 != current, dragged == Some(i));
        }
        // The line of the current tab goes from the old one to the new one.
        if tabs.get(current).is_some() {
            let to = current as f32 * w;
            if dragged == Some(current) {
                self.put(ink_id, places[current].0);
            }
            let left = if dragged == Some(current) { places[current].0 } else { self.glide(ink_id, to, BASE) };
            let line = Rect::new(r.x + left - off + 2.0 + space::S12, r.y + 5.0, w - 4.0 - space::S24, 2.0);
            self.fill(line, 1.0, c.accent);
        }
        self.unclip();
        let titles = tabs.iter().enumerate().map(|(i, t)| (key(i), t.title.clone(), places[i].0, places[i].1)).collect();
        self.mem.strip = Strip { run, width: r.w, end: all, tabs: titles, gone: old.gone };
        let plus = Rect::new(view.right() + 4.0, r.y + 6.0, 28.0, 28.0);
        let by = end - view.w;
        if new {
            if self.icon_button_at(plus, plus.x + by, Icon::Plus, "New tab", false) {
                event = Some(TabEvent::New);
            }
            self.tip(plus, new_tip);
        }
        if list {
            let b = Rect::new(view.right() + if new { 36.0 } else { 4.0 }, r.y + 6.0, 28.0, 28.0);
            if self.icon_button_at(b, b.x + by, Icon::Down, "All open tabs", false) {
                event = Some(TabEvent::List);
            }
        }
        self.end();
        self.out.again |= event.is_some_and(|e| !matches!(e, TabEvent::Pull(_)));
        (view.w + buttons, event)
    }

    #[allow(clippy::too_many_arguments)]
    fn tab_drawn(&mut self, t: &Tab, b: Rect, id: Id, a: &Response, over_close: bool, on: bool, line: bool, held: bool) {
        /// How long the check mark stays, and how long it comes and goes.
        const SAVED: Duration = Duration::from_millis(900);
        const GO: Duration = Duration::from_millis(FAST);
        let c = self.theme.colors;
        let top = Rect::new(b.x + 2.0, b.y + 5.0, b.w - 4.0, b.h);
        let lift = self.glide(part(id, 4), held as u32 as f32, FAST);
        if lift > 0.0 {
            let s = top.scaled(self.scale);
            self.canvas.shadow(s, self.theme.radius as f32 * self.scale, 12.0 * self.scale, (90.0 * lift) as u8);
        }
        if on || held {
            self.fill(top, self.theme.radius as f32, c.editor_bg);
        } else {
            let rad = self.radius();
            let quiet = Response { held: false, ..*a };
            self.feel(id, Rect { h: b.h - 10.0, ..top }, rad, &quiet);
            if line && !a.hovered {
                self.fill(Rect::new(b.right() - 1.0, b.y + 13.0, 1.0, b.h - 24.0), 0.0, c.border);
            }
        }
        self.clip(b);
        let close = Rect::new(b.right() - 28.0, b.y + (b.h - 20.0) / 2.0, 20.0, 20.0);
        let label = Rect::new(b.x + space::S12, b.y + 2.0, (b.w - space::S12 - 32.0).max(0.0), b.h - 2.0);
        if label.w > 16.0 {
            self.text(label, &t.title, BODY, if on { c.text } else { c.text_2 }, 0.0);
        }
        let now = self.input.now;
        let since = t.saved.map(|at| now.saturating_duration_since(at)).filter(|d| *d < SAVED && !self.mem.still);
        if t.modified && !a.hovered {
            self.fill(close.center(7.0, 7.0), 4.0, c.accent);
        } else if let Some(d) = since.filter(|_| !a.hovered) {
            let left = SAVED - d;
            let solid = (d.min(left).as_secs_f32() / GO.as_secs_f32()).min(1.0);
            self.shift(0.0, 0.0, solid);
            self.icon(close, Icon::Check, 8.0 + 6.0 * if d < GO { solid } else { 1.0 }, c.accent_text);
            self.unshift();
            let next = if d < GO || left <= GO { STEP } else { left - GO };
            self.wake_in(next);
        } else if (on || a.hovered) && b.w > 40.0 {
            if over_close {
                self.fill(close, 4.0, c.surface_3);
            }
            self.icon(close, Icon::Close, 12.0, c.text_2);
        }
        self.unclip();
    }

    /// A part of the status bar, right of `x`. With `click` it is a button. Returns its width.
    pub fn status(&mut self, x: f32, bar: Rect, name: &str, value: &str, click: bool) -> (f32, bool) {
        let c = self.theme.colors;
        let w = self.measure(value, SMALL, None).0 + space::S16;
        let r = Rect::new(x, bar.y, w, bar.h);
        let id = self.id(("status", name));
        let a = if click { self.interact(id, r, false) } else { Response::default() };
        self.feel(id, r.inset(0.0, 2.0), 4.0, &a);
        self.text(r, value, SMALL, if a.hovered { c.text } else { c.text_2 }, 0.5);
        self.node(id, if click { Role::Button } else { Role::Label }, name, r, |n| {
            n.set_value(value);
            if click {
                n.add_action(Action::Click);
            }
        });
        (w, a.clicked)
    }

    /// The line between two panes: drag it. Returns how far it moved in this event.
    pub fn splitter(&mut self, r: Rect, label: &str) -> f32 {
        let id = self.id(("splitter", label));
        let a = self.interact(id, r.inset(-3.0, 0.0), false);
        let c = self.theme.colors;
        self.fill(r, 0.0, if a.held || a.hovered { c.accent } else { c.border });
        if a.held || a.hovered {
            self.out.cursor = Cursor::ResizeH;
        }
        self.node(id, Role::Splitter, label, r, |_| {});
        if a.held { self.input.mouse.0 - r.x } else { 0.0 }
    }
}

fn put(u: &mut Vec<u16>, f: &mut Field, s: &str) {
    let (a, b) = (f.anchor.min(f.caret).min(u.len()), f.anchor.max(f.caret).min(u.len()));
    let new: Vec<u16> = s.encode_utf16().collect();
    f.caret = a + new.len();
    f.anchor = f.caret;
    u.splice(a..b, new);
}

/// The words of `s` with their places in UTF-16 units.
fn words(s: &str) -> Vec<(usize, usize, bool)> {
    let mut at = 0;
    let each = |w: &str| {
        let from = at;
        at += w.encode_utf16().count();
        (from, at, w.trim().is_empty())
    };
    s.split_word_bounds().map(each).collect()
}

fn word_at(s: &str, pos: usize) -> (usize, usize) {
    words(s).into_iter().rev().find(|w| w.0 <= pos).map_or((0, 0), |w| (w.0, w.1))
}

fn word_edge(s: &str, pos: usize, forward: bool) -> usize {
    let w = words(s);
    if forward {
        w.iter().find(|w| w.0 > pos && !w.2).map(|w| w.0).unwrap_or_else(|| s.encode_utf16().count())
    } else {
        w.iter().rev().find(|w| w.0 < pos && !w.2).map_or(0, |w| w.0)
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
