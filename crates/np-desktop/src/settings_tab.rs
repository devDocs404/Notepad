//! The Settings tab: every setting and every key, on four pages, with a search over all of them.

use crate::app::{Act, App, Prompt, Search};
use crate::commands::{Command, Keymap, Shortcut, ALL};
use crate::settings::{Kind, ITEMS};
use np_core::session::write_atomic;
use suite_ui::accesskit::Role;
use suite_theme::{App as Suite, Theme};
use suite_ui::accesskit::{Action, Toggled};
use suite_ui::{space, Icon, Key, Look, MenuItem, Mods, Rect, Ui, BODY, SMALL};

const ROW: f32 = 44.0;
const SEARCH: &str = "Search settings";
const KEYS: &str = "Shortcuts";
/// The pages: the groups of `ITEMS` and the keys.
const PAGES: [&str; 4] = ["Appearance", "Text", "Files", KEYS];
const SIDE: f32 = 148.0;

enum Line {
    Heading(&'static str),
    Setting(usize),
    Keys(Command),
    Buttons(&'static [Command]),
}

/// For what has no row of its own.
fn buttons(page: &str) -> &'static [Command] {
    match page {
        "Appearance" => &[Command::NewTheme, Command::ThemesFolder],
        "Files" => &[Command::SettingsFile],
        KEYS => &[Command::KeysFile],
        _ => &[],
    }
}

pub fn frame(app: &mut App, ui: &mut Ui, r: Rect) {
    let c = ui.theme.colors;
    let mut area = r.inset(((r.w - 820.0) / 2.0).max(space::S16), 0.0);
    area.take_top(space::S16);
    let mut q = std::mem::take(&mut app.settings_query);
    ui.text_field(area.take_top(32.0), SEARCH, SEARCH, &mut q);
    area.take_top(space::S12);
    let low = q.trim().to_lowercase();
    app.settings_query = q;
    let has = |s: &str| s.to_lowercase().contains(&low);
    pages(app, ui, &mut area, low.is_empty());

    let mut lines = Vec::new();
    // A search looks on all pages.
    let shown = if low.is_empty() { &PAGES[app.settings_page..=app.settings_page] } else { &PAGES[..] };
    for page in shown {
        let all = low.is_empty() || has(page);
        let mut found: Vec<Line> = if *page == KEYS {
            ALL.iter().filter(|k| all || has(k.label()) || has(&app.keys.text(**k))).map(|k| Line::Keys(*k)).collect()
        } else {
            (0..ITEMS.len()).filter(|&i| ITEMS[i].group == *page && (all || has(ITEMS[i].label))).map(Line::Setting).collect()
        };
        if low.is_empty() {
            let b = buttons(page);
            if !b.is_empty() {
                // Above the long list of keys, below the few settings.
                found.insert(if *page == KEYS { 0 } else { found.len() }, Line::Buttons(b));
            }
        } else if !found.is_empty() {
            lines.push(Line::Heading(page));
        }
        lines.extend(found);
    }
    if lines.is_empty() {
        ui.label(Rect { h: ROW, ..area }, "No setting has that name.", BODY, c.text_2);
    }

    capture(app, ui);

    let id = ui.begin(("settings", if low.is_empty() { app.settings_page } else { PAGES.len() }), Role::Group, "Settings", area);
    let whole = Rect { w: r.right() - area.x, ..area };
    let off = ui.scroll(id, whole, lines.len() as f32 * ROW + space::S24);
    ui.clip(area);
    let mut doing = None;
    for (n, line) in lines.iter().enumerate() {
        let b = Rect::new(area.x, area.y + n as f32 * ROW - off, area.w - space::S12, ROW);
        if b.bottom() < area.y || b.y > area.bottom() {
            continue;
        }
        match line {
            Line::Heading(h) => ui.label(Rect { y: b.y + 8.0, h: ROW - 8.0, ..b }, h, BODY.weight(600), c.text),
            Line::Setting(i) => setting(app, ui, *i, b),
            Line::Buttons(all) => {
                let mut row = b.inset(0.0, 6.0);
                for &k in *all {
                    let w = ui.measure(k.label(), BODY.weight(500), None).0 + space::S24;
                    if ui.button(row.take_left(w), k.label(), Look::Normal) {
                        doing = Some(Act::Run(k));
                    }
                    row.take_left(space::S8);
                }
            }
            Line::Keys(k) => {
                let waits = app.capture == Some(*k);
                let mut row = b.inset(0.0, 6.0);
                let text = app.keys.text(*k);
                let shown = if waits { "Press the new keys" } else if text.is_empty() { "None" } else { &text };
                let button = row.take_right(170.0);
                ui.begin(k.name(), Role::Group, k.label(), b);
                if ui.button(button, shown, if waits { Look::Primary } else { Look::Normal }) {
                    app.capture = if waits { None } else { Some(*k) };
                    ui.out.again = true;
                }
                ui.end();
                ui.label(row, k.label(), BODY, c.text);
            }
        }
        if !matches!(line, Line::Heading(_) | Line::Buttons(_)) {
            ui.fill(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), 0.0, c.border);
        }
    }
    ui.unclip();
    ui.end();
    if let Some(a) = doing {
        app.act(a, ui);
    }
}

/// The names of the pages, beside the settings or above them in a narrow window.
fn pages(app: &mut App, ui: &mut Ui, area: &mut Rect, on_page: bool) {
    let c = ui.theme.colors;
    let beside = area.w >= 560.0;
    let mut place = if beside { area.take_left(SIDE) } else { area.take_top(36.0) };
    if beside {
        area.take_left(space::S24);
    } else {
        area.take_top(space::S8);
    }
    let w = place.w / PAGES.len() as f32;
    ui.begin("pages", Role::Group, "Pages", place);
    for (i, name) in PAGES.iter().enumerate() {
        let b = if beside { place.take_top(34.0).inset(0.0, 1.0) } else { place.take_left(w).inset(1.0, 2.0) };
        let id = ui.id(i);
        let a = ui.interact(id, b, true);
        let on = on_page && app.settings_page == i;
        if on || a.hovered || a.focused {
            ui.fill(b, ui.radius(), if on { c.selection } else { c.surface_2 });
        }
        let style = BODY.weight(if on { 600 } else { 400 });
        ui.text(b.inset(if beside { space::S12 } else { 2.0 }, 0.0), name, style, if on { c.text } else { c.text_2 }, if beside { 0.0 } else { 0.5 });
        ui.node(id, Role::Button, name, b, |n| {
            n.add_action(Action::Click);
            n.set_toggled(if on { Toggled::True } else { Toggled::False });
        });
        if a.clicked {
            app.settings_page = i;
            app.settings_query.clear();
            app.capture = None;
        }
    }
    ui.end();
}

/// Colors to click: the theme's own, those of the suite's apps, and one that the user typed.
fn colors(app: &mut App, ui: &mut Ui, i: usize, label: &str, now: &str, r: Rect) {
    const NAMES: [(Suite, &str); 6] = [(Suite::Notepad, "Amber"), (Suite::Clip, "Red"), (Suite::Forma, "Purple"), (Suite::Pandora, "Blue"), (Suite::Calculator, "Teal"), (Suite::Shelf, "Green")];
    let c = ui.theme.colors;
    let mode = ui.theme.mode;
    let chosen = suite_theme::parse_hex(now);
    let mut all: Vec<(Option<u32>, String)> = vec![(None, "The theme's own color".into())];
    all.extend(NAMES.map(|(a, n)| (Some(Theme::builtin(a, mode).colors.accent), n.into())));
    if chosen.is_some() && !all.iter().any(|s| s.0 == chosen) {
        all.push((chosen, "Your own color".into()));
    }
    ui.begin("colors", Role::Group, label, r);
    let mut row = r;
    let more = row.take_right(28.0);
    let mut doing = None;
    if ui.icon_button(more.center(28.0, 28.0), Icon::Plus, "Another color...", false) {
        doing = Some(Act::Ask(Prompt::Color(i)));
    }
    let mut row = row.take_right(all.len() as f32 * 28.0);
    for (color, name) in &all {
        let b = row.take_left(28.0).center(28.0, 28.0);
        let id = ui.id(name);
        let a = ui.interact(id, b, true);
        let on = *color == chosen;
        let dot = b.center(18.0, 18.0);
        match color {
            Some(v) => ui.fill(dot, 9.0, *v),
            None => {
                ui.frame(dot, 9.0, c.border_strong);
                ui.text(dot, "A", SMALL.weight(600), c.text_2, 0.5);
            }
        }
        if on || a.hovered || a.focused {
            ui.frame(b.center(24.0, 24.0), 12.0, if on { c.text } else { c.border_strong });
        }
        ui.node(id, Role::RadioButton, name, b, |n| {
            n.add_action(Action::Click);
            n.set_toggled(if on { Toggled::True } else { Toggled::False });
        });
        ui.tip(b, name);
        if a.clicked {
            doing = Some(Act::Set(i, color.map_or(String::new(), |v| format!("#{v:06X}"))));
        }
    }
    ui.end();
    if let Some(a) = doing {
        app.act(a, ui);
    }
}

/// Takes the next keys for the command that waits. Escape leaves it; Backspace takes its keys away.
fn capture(app: &mut App, ui: &mut Ui) {
    let (Some(cmd), Some(key), true) = (app.capture, ui.input.key, ui.enabled) else { return };
    let mods = ui.input.mods;
    ui.input.key = None;
    ui.input.text.clear();
    ui.out.again = true;
    app.capture = None;
    if key == Key::Escape {
        return;
    }
    let plain = mods == Mods::default() || mods == Mods { shift: true, ..Mods::default() };
    let new = Shortcut { key, mods };
    let clear = key == Key::Backspace && plain;
    if plain && !clear && !matches!(key, Key::F(_)) {
        return app.say("Use Ctrl, Alt or a function key: a letter alone is for typing.");
    }
    if let Some(other) = app.keys.command(key, mods).filter(|o| *o != cmd && !clear) {
        app.say(format!("{} was the key of \"{}\", which has none now.", new.text(), other.label()));
    }
    let file = app.config.join("keys.toml");
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let mut text = Keymap::set(&old, cmd, (!clear).then_some(new));
    // Another command that has it in the file would keep it.
    if let Some(other) = app.keys.command(key, mods).filter(|o| *o != cmd && !clear) {
        text = Keymap::set(&text, other, None);
    }
    match write_atomic(&file, text.as_bytes()) {
        Ok(()) => app.keys = Keymap::parse(&text),
        Err(e) => app.error(e.to_string()),
    }
}

fn setting(app: &mut App, ui: &mut Ui, i: usize, b: Rect) {
    let c = ui.theme.colors;
    let item = &ITEMS[i];
    let mut row = b.inset(0.0, 6.0);
    let mut s = app.settings.clone();
    if let Kind::Switch(f) = item.kind {
        if ui.switch(row, item.label, f(&mut s)) {
            app.change(|t| *t = s);
        }
        return;
    }
    let right = row.take_right(if matches!(item.kind, Kind::Color(_)) { 256.0_f32.min(b.w * 0.75) } else { 220.0_f32.min(b.w * 0.6) });
    ui.text(row, item.label, BODY, c.text, 0.0);
    match item.kind {
        Kind::Switch(_) => {}
        Kind::Choice(all, f) => {
            let now = f(&mut s).clone();
            let shown = all.iter().find(|v| v.0 == now).map_or("", |v| v.1);
            if ui.select(right, item.label, shown) {
                let items = all.iter().map(|v| (MenuItem { checked: Some(v.0 == now), ..MenuItem::new(v.1, "") }, Act::Set(i, v.0.into()))).collect();
                app.menu(item.label, (right.x, right.bottom() + 2.0), items);
            }
        }
        Kind::Font(f) => {
            if ui.select(right, item.label, &f(&mut s).clone()) {
                app.palette(Search::Font(i), ui);
            }
        }
        Kind::Theme(f) => {
            let id = f(&mut s).clone();
            let name = match id.as_str() {
                suite_theme::DARK_ID => "Suite dark",
                suite_theme::LIGHT_ID => "Suite light",
                other => other,
            };
            if ui.select(right, item.label, name) {
                app.palette(Search::Theme(i), ui);
            }
        }
        Kind::Color(f) => {
            let now = f(&mut s).clone();
            colors(app, ui, i, item.label, &now, right);
        }
        Kind::Number(f, lo, hi) => {
            let v = *f(&mut s);
            let mut cell = right;
            let mut to = v;
            ui.begin(item.key, Role::Group, item.label, right);
            if ui.icon_button(cell.take_right(30.0), suite_ui::Icon::Plus, "More", false) {
                to = (v + 1.0).min(hi);
            }
            if ui.icon_button(cell.take_right(30.0), suite_ui::Icon::Minus, "Less", false) {
                to = (v - 1.0).max(lo);
            }
            cell.take_right(space::S8);
            ui.text(cell, &format!("{v}"), SMALL, c.text, 1.0);
            ui.end();
            if to != v {
                app.change(|t| *f(t) = to);
            }
        }
    }
}
