//! Small things that several views need.

use std::path::Path;
use suite_ui::accesskit::Role;
use suite_ui::{Icon, Id, Mods, Rect, Style, Ui};

/// How wide the scroll bars of `suite-ui` are.
pub const BAR: f32 = 10.0;

/// The extension in lower case, or nothing.
pub fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Command on a Mac, Ctrl elsewhere.
pub fn main_mods() -> Mods {
    let mac = cfg!(target_os = "macos");
    Mods { ctrl: !mac, logo: mac, ..Mods::default() }
}

/// 1234567 as "1,234,567".
pub fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "1 row", "1,234 rows".
pub fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", count(n), if n == 1 { "" } else { "s" })
}

pub fn part(name: &str, value: impl Into<String>) -> (String, String) {
    (name.into(), value.into())
}

/// A message in the middle of a view.
pub fn note(ui: &mut Ui, r: Rect, text: &str, style: Style) {
    let w = (r.w - 48.0).clamp(1.0, 480.0);
    let h: f32 = text.split('\n').map(|t| ui.measure(t, style, Some(w)).1).sum();
    let c = ui.theme.colors.text_2;
    ui.paragraph(r.center(w, h), text, style, c);
}

/// A scroll bar at the bottom of `r` for content `total` wide. Returns the new offset.
pub fn scroll_x(ui: &mut Ui, id: Id, r: Rect, total: f32, at: f32) -> f32 {
    let max = (total - r.w).max(0.0);
    if max == 0.0 {
        return 0.0;
    }
    let shift = ui.input.mods.shift;
    let mut at = at;
    if ui.input.wheel.0 != 0.0 || (shift && ui.input.wheel.1 != 0.0) {
        let w = ui.take_wheel(r);
        at += w.0 + if shift { w.1 } else { 0.0 };
    }
    let track = Rect::new(r.x, r.bottom() - BAR, r.w, BAR);
    let len = (r.w * r.w / total).max(24.0).min(r.w);
    let room = (r.w - len).max(1.0);
    let a = ui.interact(id, track, false);
    if a.held {
        // The middle of the thumb follows the mouse.
        at = (ui.input.mouse.0 - len / 2.0 - r.x) / room * max;
    }
    at = at.clamp(0.0, max);
    let c = ui.theme.colors;
    ui.fill(Rect::new(r.x + at / max * room, track.y + 2.0, len, BAR - 4.0), 3.0, if a.held || a.hovered { c.text_3 } else { c.border_strong });
    at
}

/// Buttons over the lower right corner of a view. Returns the one clicked.
pub fn tools(ui: &mut Ui, r: Rect, items: &[(Icon, &str)]) -> Option<usize> {
    let b = tools_rect(r, items.len());
    ui.panel(b);
    ui.begin("tools", Role::Toolbar, "View", b);
    let mut hit = None;
    for (i, (icon, label)) in items.iter().enumerate() {
        if ui.icon_button(Rect::new(b.x + 4.0 + i as f32 * 32.0, b.y + 4.0, 28.0, 28.0), *icon, label, false) {
            hit = Some(i);
        }
    }
    ui.end();
    hit
}

pub fn tools_rect(r: Rect, n: usize) -> Rect {
    let w = n as f32 * 32.0 + 4.0;
    Rect::new(r.right() - w - BAR - 12.0, r.bottom() - 36.0 - BAR - 12.0, w, 36.0)
}

/// A `file:` address. Bytes that an address cannot hold are written as `%XX`.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub fn file_url(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let s = full.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `a` with `part` of `b`, 0 to 1.
pub fn mix(a: u32, b: u32, part: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        ((x + (y - x) * part).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}
