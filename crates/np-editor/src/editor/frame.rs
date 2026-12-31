//! The editor in a `Ui`: input in, pixels, caret and tree out.

use super::Editor;
use suite_ui::{Cursor, Ime, Rect, Ui};

/// Milliseconds.
const PULSE: u64 = 350;

impl Editor {
    /// Draws the eye to the selection once, such as a result that was jumped to.
    pub fn pulse(&mut self) {
        self.pulse.0 = true;
    }

    /// Runs and draws the editor in `r`. Returns true when the text changed.
    /// It does not ask for another run: draw what shows its state (a status bar) after it, or set `out.again`.
    pub fn frame(&mut self, ui: &mut Ui, r: Rect, label: &str) -> bool {
        let id = ui.id(("editor", label));
        let px = r.scaled(ui.scale);
        let (x, y) = (px.x.round(), px.y.round());
        let px = Rect::new(x, y, px.right().round() - x, px.bottom().round() - y);
        self.resize(px.w as u32, px.h as u32, ui.scale);
        self.corner = (x, y);
        let before = self.doc.rev;
        let now = ui.input.now;

        if ui.enabled {
            self.asked(ui, id);
        }
        // Not focusable for `Ui`: Tab and Enter are text here.
        ui.interact(id, r, false);
        let over = ui.mouse_in(r);
        if over && (ui.input.pressed || ui.input.right) {
            ui.set_focus(Some(id));
        }
        let focused = ui.enabled && ui.mem.focus == Some(id);
        if focused != self.focused {
            self.set_focus(focused);
        }
        let (mx, my) = (ui.input.mouse.0 * ui.scale - x, ui.input.mouse.1 * ui.scale - y);
        if over && ui.input.pressed {
            self.mouse_down(mx, my, ui.input.mods.shift, ui.input.clicks);
        } else if over && ui.input.right {
            self.right_down(mx, my);
        } else if self.drag.is_some() && ui.input.down {
            self.mouse_move(mx, my);
        }
        if !ui.input.down {
            self.mouse_up();
        }
        // With Ctrl the wheel changes the size: that is for the app.
        if !ui.input.mods.main() {
            let (dx, dy) = ui.take_wheel(r);
            if (dx, dy) != (0.0, 0.0) {
                self.scroll(dx * ui.scale, dy * ui.scale);
            }
        }
        if focused {
            self.typed(ui);
        }
        self.tick(now);
        let pulse = ui.id(("pulse", label));
        if std::mem::take(&mut self.pulse.0) {
            ui.kick(pulse, PULSE);
        }
        self.pulse.1 = ui.glide(pulse, 0.0, PULSE);

        ui.canvas.push(px, true);
        let shown = self.paint(ui.canvas, now);
        ui.canvas.pop();
        self.nodes(ui, id, label, r, px, &shown);

        let selects = matches!(self.drag, Some(super::Drag::Select(..)));
        let on_text = mx >= self.gutter() && mx < self.size.0 - self.bar() && my < self.view_h();
        if selects || (over && on_text && self.drag.is_none()) {
            ui.out.cursor = Cursor::Text;
        }
        if focused && !self.read_only {
            let (cx, cy, w, h) = self.caret_box();
            ui.out.ime = Some(Rect::new(x + cx, y + cy.clamp(0.0, self.size.1), w, h));
        }
        if let Some(t) = self.wake(now) {
            ui.wake_in(t.saturating_duration_since(now));
        }
        self.doc.rev != before
    }

    /// Gives it the keyboard. In the same group and with the same label as `frame`.
    pub fn focus(&self, ui: &mut Ui, label: &str) {
        let id = ui.id(("editor", label));
        ui.set_focus(Some(id));
    }

    fn typed(&mut self, ui: &mut Ui) {
        match ui.input.ime.take() {
            Some(Ime::Preedit(text, caret)) => self.compose(&text, caret),
            Some(Ime::Commit(text)) => self.commit(&text),
            None => {}
        }
        let m = ui.input.mods;
        let command = ui.input.key.is_some_and(|k| self.key(k, m, ui.clip));
        // Ctrl+Alt is AltGr, and Option types signs on a Mac. The rest are shortcuts for the app.
        let types = if cfg!(target_os = "macos") { !m.ctrl && !m.logo } else { m.ctrl == m.alt && !m.logo };
        if command || (types && self.type_text(&ui.input.text)) {
            ui.input.key = None;
            ui.input.text.clear();
        }
    }
}
