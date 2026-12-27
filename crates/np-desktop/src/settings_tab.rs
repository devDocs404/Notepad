//! The Settings tab: every setting and every key, with a search.

use crate::app::{Act, App, Search};
use crate::commands::{Command, Keymap, Shortcut, ALL};
use crate::settings::{Kind, ITEMS};
use np_core::session::write_atomic;
use suite_ui::accesskit::Role;
use suite_ui::{space, Key, Look, MenuItem, Mods, Rect, Ui, BODY, SMALL};

const ROW: f32 = 44.0;
const SEARCH: &str = "Search settings";

enum Line {
    Heading(&'static str),
    Setting(usize),
    Keys(Command),
    Buttons,
}

pub fn frame(app: &mut App, ui: &mut Ui, r: Rect) {
    let c = ui.theme.colors;
    let mut area = r.inset(((r.w - 680.0) / 2.0).max(space::S16), 0.0);
    area.take_top(space::S16);
    let mut q = std::mem::take(&mut app.settings_query);
    ui.text_field(area.take_top(32.0).inset(0.0, 0.0), SEARCH, SEARCH, &mut q);
    area.take_top(space::S8);
    let low = q.trim().to_lowercase();
    app.settings_query = q;
    let has = |s: &str| low.is_empty() || s.to_lowercase().contains(&low);

    let mut lines = Vec::new();
    let mut group = "";
    // Appearance first: it is what people look for most.
    let mut order: Vec<usize> = (0..ITEMS.len()).collect();
    order.sort_by_key(|&i| ["Appearance", "Text", "Files"].iter().position(|g| *g == ITEMS[i].group));
    for i in order {
        if has(ITEMS[i].label) || has(ITEMS[i].group) {
            if ITEMS[i].group != group {
                group = ITEMS[i].group;
                lines.push(Line::Heading(group));
            }
            lines.push(Line::Setting(i));
        }
    }
    if low.is_empty() {
        lines.push(Line::Buttons);
    }
    let keys: Vec<Command> = ALL.iter().copied().filter(|k| has(k.label()) || has("Keyboard shortcuts") || (!low.is_empty() && app.keys.text(*k).to_lowercase().contains(&low))).collect();
    if !keys.is_empty() {
        lines.push(Line::Heading("Keyboard shortcuts"));
        lines.extend(keys.into_iter().map(Line::Keys));
    }
    if lines.is_empty() {
        ui.label(area.take_top(ROW), "No setting has that name.", BODY, c.text_2);
    }

    capture(app, ui);

    let id = ui.begin("settings", Role::Group, "Settings", area);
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
            Line::Buttons => {
                let mut row = b.inset(0.0, 6.0);
                for k in [Command::NewTheme, Command::ThemesFolder, Command::SettingsFile, Command::KeysFile] {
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
        if !matches!(line, Line::Heading(_) | Line::Buttons) {
            ui.fill(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), 0.0, c.border);
        }
    }
    ui.unclip();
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
    let right = row.take_right(220.0);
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
        Kind::Text(f, hint) => {
            let mut v = app.settings_draft.take().unwrap_or_else(|| f(&mut s).clone());
            ui.text_field(right, item.label, hint, &mut v);
            if v.is_empty() || suite_theme::parse_hex(&v).is_some() {
                app.change(|t| *f(t) = v);
            } else {
                app.settings_draft = Some(v);
            }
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
