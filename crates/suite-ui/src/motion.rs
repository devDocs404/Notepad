//! Small movements. They only change how something is drawn: the mouse and
//! screen readers always meet it at its final place, so nobody waits for one.
//! `Memory::still` turns them off, and nothing runs when none is under way.

use crate::canvas::Rect;
use crate::ui::{Id, Response, Ui};
use std::time::{Duration, Instant};

/// Milliseconds: for a color or a press, and for something that moves.
pub const FAST: u64 = 120;
pub const BASE: u64 = 160;
/// The time between two pictures.
pub(crate) const STEP: Duration = Duration::from_millis(12);

pub(crate) struct Move {
    from: f32,
    to: f32,
    at: Instant,
    len: Duration,
    pub run: u32,
}

impl Move {
    fn value(&self, now: Instant) -> f32 {
        let gone = now.saturating_duration_since(self.at);
        if gone >= self.len {
            return self.to;
        }
        self.to + (self.from - self.to) * rest(gone, self.len)
    }
}

/// How much is left of a way, 1 to 0: quick at first, then slower.
pub(crate) fn rest(gone: Duration, len: Duration) -> f32 {
    (1.0 - gone.as_secs_f32() / len.as_secs_f32().max(0.001)).clamp(0.0, 1.0).powi(3)
}

/// Another id that belongs to a widget.
pub(crate) fn part(id: Id, n: u64) -> Id {
    Id::from(id.0 ^ (n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

impl Ui<'_> {
    /// A number on its way to `to`. What was not there in the last run starts at its end.
    pub fn glide(&mut self, id: Id, to: f32, ms: u64) -> f32 {
        self.glide_from(id, to, to, ms)
    }

    /// The same, but something new starts at `from`.
    pub fn glide_from(&mut self, id: Id, from: f32, to: f32, ms: u64) -> f32 {
        if self.mem.still {
            return to;
        }
        let (now, run) = (self.input.now, self.mem.run);
        let new = Move { from, to: from, at: now, len: Duration::ZERO, run };
        let m = self.mem.moves.entry(id).or_insert(Move { ..new });
        if run.wrapping_sub(m.run) > 1 {
            *m = new;
        }
        if m.to != to {
            *m = Move { from: m.value(now), to, at: now, len: Duration::from_millis(ms), run };
        }
        m.run = run;
        let (v, moves) = (m.value(now), now < m.at + m.len);
        if moves {
            self.wake_in(STEP);
        }
        v
    }

    /// Puts it there at once, such as something that the mouse holds.
    pub(crate) fn put(&mut self, id: Id, to: f32) {
        if !self.mem.still {
            let m = Move { from: to, to, at: self.input.now, len: Duration::ZERO, run: self.mem.run };
            self.mem.moves.insert(id, m);
        }
    }

    /// Something happened: `glide(id, 0.0, ..)` starts again at 1.
    pub fn kick(&mut self, id: Id, ms: u64) {
        if !self.mem.still {
            let m = Move { from: 1.0, to: 0.0, at: self.input.now, len: Duration::from_millis(ms), run: self.mem.run };
            self.mem.moves.insert(id, m);
        }
    }

    /// The ground of something to click: it fades in under the mouse and is darker while held.
    /// Returns how far it is pressed, 0 to 1.
    pub fn feel(&mut self, id: Id, r: Rect, radius: f32, a: &Response) -> f32 {
        let (over, press) = self.felt(id, a);
        if over > 0.0 {
            let c = self.theme.colors;
            let color = suite_theme::mix(c.surface_2, c.surface_3, press);
            self.shift(0.0, 0.0, over);
            self.fill(r, radius, color);
            self.unshift();
        }
        press
    }

    /// How much the mouse is on it, and how far it is pressed.
    pub fn felt(&mut self, id: Id, a: &Response) -> (f32, f32) {
        let over = self.glide(part(id, 1), (a.hovered || a.held) as u32 as f32, FAST);
        // Down at once, so a quick click shows too.
        let press = self.glide(part(id, 2), a.held as u32 as f32, if a.held { 30 } else { BASE });
        (over, press)
    }

    /// Until `unshift`: draws this far from its place, and only so solid (0 to 1).
    pub fn shift(&mut self, dx: f32, dy: f32, solid: f32) {
        let r = Rect::new(dx, dy, self.size.0 + dx.abs(), self.size.1 + dy.abs());
        self.canvas.push(r.scaled(self.scale), true);
        let old = self.canvas.opacity(255);
        self.canvas.opacity((old as f32 * solid.clamp(0.0, 1.0)).round() as u8);
        self.solid.push(old);
    }

    pub fn unshift(&mut self) {
        if let Some(old) = self.solid.pop() {
            self.canvas.opacity(old);
            self.canvas.pop();
        }
    }
}
