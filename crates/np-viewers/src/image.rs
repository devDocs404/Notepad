//! The picture viewer. At 100% a pixel of the picture is a pixel of the screen.

use crate::bitmap::{Bitmap, Levels};
use crate::util::{ext, main_mods, part, tools, tools_rect};
use crate::{Event, Ready, View};
use np_core::filekind::format_size;
use std::path::Path;
use suite_ui::accesskit::Role;
use suite_ui::{Cursor, Icon, Key, Mods, Rect, Ui};

const MIN: f32 = 0.02;
const MAX: f32 = 16.0;
const PAD: f32 = 24.0;
/// Up to so many pixels the whole scaled picture is kept, so that moving it costs nothing.
const KEEP: u64 = 16 << 20;

pub struct Image {
    levels: Levels,
    opaque: bool,
    kind: String,
    bytes: u64,
    /// None: as large as fits, but not larger than 100%.
    zoom: Option<f32>,
    /// The zoom in use, for the status.
    now: f32,
    /// From the middle of the view to the middle of the picture, in real pixels.
    pan: (f32, f32),
    mouse: (f32, f32),
    /// What was drawn last.
    drawn: Option<Drawn>,
}

/// The full size, the part of it, its pixels.
type Drawn = ((u32, u32), (u32, u32, u32, u32), Vec<u8>);

pub fn load(path: &Path) -> Result<Ready, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let b = crate::sys::decode(&data)?;
    let kind = match ext(path).as_str() {
        "" => "Picture".into(),
        "jpg" | "jpeg" | "jfif" => "JPEG".into(),
        "tif" => "TIFF".into(),
        e => e.to_uppercase(),
    };
    let n = data.len() as u64;
    Ok(Box::new(move || Box::new(Image::new(b, kind, n))))
}

impl Image {
    pub(crate) fn new(b: Bitmap, kind: String, bytes: u64) -> Image {
        Image { opaque: b.opaque(), levels: Levels::new(b), kind, bytes, zoom: None, now: 1.0, pan: (0.0, 0.0), mouse: (0.0, 0.0), drawn: None }
    }

    /// Zooms so that what is at `at` (from the middle of the view) stays there.
    fn zoom_to(&mut self, to: f32, at: (f32, f32)) {
        let to = to.clamp(MIN, MAX);
        let k = to / self.now;
        self.pan = (at.0 - (at.0 - self.pan.0) * k, at.1 - (at.1 - self.pan.1) * k);
        self.zoom = Some(to);
        self.now = to;
    }

    fn fit(&mut self) {
        self.zoom = None;
        self.pan = (0.0, 0.0);
    }

    fn turn(&mut self) {
        self.levels = Levels::new(self.levels.full().turned());
        self.drawn = None;
        self.pan = (0.0, 0.0);
    }
}

impl View for Image {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.editor_bg);
        let s = ui.scale;
        let (iw, ih) = (self.levels.full().w as f32, self.levels.full().h as f32);
        let best = |r: Rect| (((r.w - PAD * 2.0) * s / iw).min((r.h - PAD * 2.0) * s / ih)).clamp(MIN, 1.0);
        self.now = self.zoom.unwrap_or_else(|| best(r));

        let id = ui.id("picture");
        let key = ui.input.key.take();
        let a = ui.interact(id, r, true);
        ui.input.key = key;
        let m = ui.input.mouse;
        let from_middle = ((m.0 - r.x - r.w / 2.0) * s, (m.1 - r.y - r.h / 2.0) * s);
        let on_tools = tools_rect(r, 5).contains(m);
        if ui.input.mods == main_mods() {
            let d = ui.take_wheel(r).1;
            if d != 0.0 {
                self.zoom_to(self.now * (-d * 0.0025).exp(), from_middle);
            }
        }
        let w = ui.take_wheel(r);
        self.pan = (self.pan.0 - w.0 * s, self.pan.1 - w.1 * s);
        if a.double && !on_tools {
            if self.zoom.is_none() {
                self.zoom_to(1.0, from_middle);
            } else {
                self.fit();
            }
        } else if a.held && !ui.input.pressed && ui.mem.active == Some(id) {
            self.pan = (self.pan.0 + (m.0 - self.mouse.0) * s, self.pan.1 + (m.1 - self.mouse.1) * s);
        }
        self.mouse = m;
        if a.focused {
            // With Ctrl too: the keys that people know from a browser.
            for mods in [Mods::default(), main_mods()] {
                if ui.take_key(Key::Letter('='), mods) || ui.take_key(Key::Letter('+'), mods) {
                    self.zoom_to(self.now * 1.25, (0.0, 0.0));
                }
                if ui.take_key(Key::Letter('-'), mods) {
                    self.zoom_to(self.now / 1.25, (0.0, 0.0));
                }
                if ui.take_key(Key::Letter('0'), mods) {
                    self.fit();
                }
                if ui.take_key(Key::Letter('1'), mods) {
                    self.zoom_to(1.0, (0.0, 0.0));
                }
            }
        }
        // Before drawing, so that a click shows at once.
        ui.clip(r);
        let shown = self.now;
        self.now = self.zoom.unwrap_or_else(|| best(r));
        ui.out.again |= shown != self.now;
        let full = (((iw * self.now).round() as u32).max(1), ((ih * self.now).round() as u32).max(1));
        // The picture's middle stays where some of it shows.
        let room = |size: u32, view: f32| ((size as f32 - view * s) / 2.0 + PAD * s).max(0.0);
        let (rx, ry) = (room(full.0, r.w), room(full.1, r.h));
        self.pan = (self.pan.0.clamp(-rx, rx), self.pan.1.clamp(-ry, ry));
        if (a.hovered || a.held) && !on_tools && (rx > 0.0 || ry > 0.0) {
            ui.out.cursor = Cursor::Hand;
        }
        let x = ((r.x + r.w / 2.0) * s + self.pan.0 - full.0 as f32 / 2.0).round();
        let y = ((r.y + r.h / 2.0) * s + self.pan.1 - full.1 as f32 / 2.0).round();
        let place = Rect::new(x, y, full.0 as f32, full.1 as f32);
        let vis = place.and(r.scaled(s));
        if vis.w >= 1.0 && vis.h >= 1.0 {
            self.draw(ui, place, vis);
        }
        let b = Rect::new(place.x / s, place.y / s, place.w / s, place.h / s);
        ui.frame(b.inset(-1.0, -1.0), 0.0, c.border);
        ui.unclip();
        let name = format!("Picture, {} by {} pixels", iw, ih);
        ui.node(id, Role::Image, &name, b.and(r), |_| {});

        match tools(ui, r, &[(Icon::Minus, "Zoom out"), (Icon::Plus, "Zoom in"), (Icon::Fit, "Fit to window"), (Icon::Maximize, "Actual size"), (Icon::Rotate, "Rotate")]) {
            Some(0) => self.zoom_to(self.now / 1.25, (0.0, 0.0)),
            Some(1) => self.zoom_to(self.now * 1.25, (0.0, 0.0)),
            Some(2) => self.fit(),
            Some(3) => self.zoom_to(1.0, (0.0, 0.0)),
            Some(4) => self.turn(),
            _ => {}
        }
        None
    }

    fn status(&self) -> Vec<(String, String)> {
        let b = self.levels.full();
        vec![part("Size", format!("{} x {}", b.w, b.h)), part("Type", &*self.kind), part("File size", format_size(self.bytes)), part("Zoom", format!("{:.0}%", self.now * 100.0))]
    }
}

impl Image {
    /// `place`: the whole picture on screen, `vis`: what shows of it, both in real pixels.
    fn draw(&mut self, ui: &mut Ui, place: Rect, vis: Rect) {
        let c = ui.theme.colors;
        if !self.opaque {
            // The checker pattern stands still on the picture.
            let t = (8.0 * ui.scale).round().max(4.0);
            ui.canvas.fill(vis, 0.0, c.surface_2);
            let (from, to) = (((vis.x - place.x) / t) as i32, ((vis.right() - place.x) / t).ceil() as i32);
            for row in ((vis.y - place.y) / t) as i32..((vis.bottom() - place.y) / t).ceil() as i32 {
                for col in (from..to).filter(|col| (col ^ row) & 1 == 1) {
                    let q = Rect::new(place.x + col as f32 * t, place.y + row as f32 * t, t, t);
                    ui.canvas.fill(q.and(vis), 0.0, c.surface_3);
                }
            }
        }
        let full = (place.w as u32, place.h as u32);
        let part = if full.0 as u64 * full.1 as u64 <= KEEP {
            (0, 0, full.0, full.1)
        } else {
            // Whole pixels, inside the picture.
            let (x, y) = ((vis.x - place.x).floor() as u32, (vis.y - place.y).floor() as u32);
            (x, y, (vis.w.ceil() as u32 + 1).min(full.0 - x), (vis.h.ceil() as u32 + 1).min(full.1 - y))
        };
        if self.drawn.as_ref().is_none_or(|d| (d.0, d.1) != (full, part)) {
            // Far in, the pixels themselves are what people want to see.
            let px = self.levels.scaled(full, part, self.now < 3.0);
            self.drawn = Some((full, part, px));
        }
        if let Some((_, _, px)) = &self.drawn {
            ui.canvas.rgba(place.x as i32 + part.0 as i32, place.y as i32 + part.1 as i32, part.2 as i32, part.3 as i32, px);
        }
    }
}
