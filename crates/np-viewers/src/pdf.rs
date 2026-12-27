//! The PDF viewer: pages one under the other. A thread draws the parts of
//! pages near the view and ends soon after there is nothing left to draw.

use crate::sys::{Painter, PdfError, PdfFile, PDF};
use crate::util::{file_url, main_mods, note, part, scroll_x, tools, tools_rect, BAR};
use crate::{Event, Ready, View};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use suite_ui::accesskit::Role;
use suite_ui::{Cursor, Icon, Key, Look, Mods, Rect, Ui, BODY};

const MIN: f32 = 0.25;
const MAX: f32 = 8.0;
const PAD: f32 = 20.0;
const GAP: f32 = 16.0;
/// Pages are drawn in pieces, so that a large zoom needs no large picture.
const TILE: (u32, u32) = (2048, 1024);

#[derive(Clone, Copy, PartialEq)]
enum Zoom {
    Width,
    Page,
    By(f32),
}

/// A piece of a page: page, scale as bits, column, row.
type Tile = (u32, u32, u32, u32);

#[derive(Default)]
struct Work {
    jobs: Vec<Tile>,
    busy: Option<Tile>,
    done: Vec<(Tile, Vec<u8>)>,
    running: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared(Mutex<Work>, Condvar);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Work> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

enum State {
    Open(Arc<PdfFile>),
    /// It needs a password; true: the last one was wrong.
    Locked(bool),
    /// This system draws no PDF.
    Elsewhere,
}

pub struct Pdf {
    path: PathBuf,
    state: State,
    password: String,
    zoom: Zoom,
    /// Logical pixels for one of the page, in use.
    scale: f32,
    at: (f32, f32),
    mouse: (f32, f32),
    page: usize,
    tiles: HashMap<Tile, Vec<u8>>,
    work: Arc<Shared>,
}

pub fn load(path: &Path) -> Result<Ready, String> {
    let state = if !PDF {
        State::Elsewhere
    } else {
        match PdfFile::open(path, None) {
            Ok(f) => State::Open(Arc::new(f)),
            Err(PdfError::Password) => State::Locked(false),
            Err(PdfError::Other(e)) => return Err(e),
        }
    };
    let path = path.to_path_buf();
    Ok(Box::new(move || Box::new(Pdf::new(path, state))))
}

impl Drop for Pdf {
    fn drop(&mut self) {
        self.work.lock().closed = true;
        self.work.1.notify_all();
    }
}

impl Pdf {
    fn new(path: PathBuf, state: State) -> Pdf {
        Pdf { path, state, password: String::new(), zoom: Zoom::Width, scale: 1.0, at: (0.0, 0.0), mouse: (0.0, 0.0), page: 0, tiles: HashMap::new(), work: Arc::default() }
    }

    fn elsewhere(&self, ui: &mut Ui, r: Rect) -> Option<Event> {
        let b = r.center(200.0, 36.0);
        note(ui, Rect { h: (b.y - r.y - 12.0).max(0.0) * 2.0 - 48.0, ..r }, "PDF files open in another app on this system.", BODY);
        ui.button(b, "Open in default app", Look::Primary).then(|| Event::Link(file_url(&self.path)))
    }

    fn locked(&mut self, ui: &mut Ui, r: Rect, wrong: bool) {
        let mut b = r.center(320.0, 116.0);
        let c = ui.theme.colors;
        let (text, color) = if wrong { ("That password is not right. Try again.", c.error) } else { ("This PDF needs a password.", c.text) };
        ui.label(b.take_top(28.0), text, BODY, color);
        let field = b.take_top(36.0);
        ui.password_field(field, "Password", &mut self.password);
        b.take_top(12.0);
        let enter = ui.take_key(Key::Enter, Mods::default());
        if (ui.button(b.take_top(36.0), "Open", Look::Primary) || enter) && !self.password.is_empty() {
            match PdfFile::open(&self.path, Some(&self.password)) {
                Ok(f) => {
                    self.state = State::Open(Arc::new(f));
                    self.password.clear();
                }
                Err(_) => self.state = State::Locked(true),
            }
            ui.out.again = true;
        }
    }

    /// The page and how far down it is, for a place in the document.
    fn page_at(&self, pages: &[(f32, f32)], y: f32) -> (usize, f32) {
        let mut top = PAD;
        for (i, p) in pages.iter().enumerate() {
            let h = p.1 * self.scale;
            if y < top + h + GAP || i + 1 == pages.len() {
                return (i, (y - top) / h.max(1.0));
            }
            top += h + GAP;
        }
        (0, 0.0)
    }

    fn top_of(&self, pages: &[(f32, f32)], page: usize) -> f32 {
        PAD + pages[..page].iter().map(|p| p.1 * self.scale + GAP).sum::<f32>()
    }

    /// Changes the scale. What is `at` pixels from the view's corner stays there.
    fn set_scale(&mut self, pages: &[(f32, f32)], to: f32, at: (f32, f32)) {
        if to == self.scale {
            return;
        }
        let (page, part) = self.page_at(pages, self.at.1 + at.1);
        let k = to / self.scale;
        self.scale = to;
        self.at = ((self.at.0 + at.0 - PAD) * k + PAD - at.0, self.top_of(pages, page) + part * pages[page].1 * to - at.1);
    }

    fn pages(&mut self, ui: &mut Ui, r: Rect, file: &Arc<PdfFile>) {
        let pages = &file.pages;
        let c = ui.theme.colors;
        let widest = pages.iter().map(|p| p.0).fold(1.0, f32::max);
        let view = Rect { w: (r.w - BAR).max(1.0), ..r };

        let id = ui.begin("pdf", Role::Document, "PDF", r);
        let key = ui.input.key.take();
        let a = ui.interact(id, view, true);
        ui.input.key = key;
        let m = ui.input.mouse;
        let on_tools = tools_rect(r, 4).contains(m);
        let middle = (view.w / 2.0, view.h / 2.0);
        let mut zoom = None;
        if ui.input.mods == main_mods() {
            let d = ui.take_wheel(r).1;
            if d != 0.0 {
                zoom = Some(((-d * 0.0025).exp(), (m.0 - r.x, m.1 - r.y)));
            }
        }
        if a.focused {
            let (none, main) = (Mods::default(), main_mods());
            if ui.take_key(Key::Letter('='), main) || ui.take_key(Key::Letter('+'), main) {
                zoom = Some((1.25, middle));
            }
            if ui.take_key(Key::Letter('-'), main) {
                zoom = Some((0.8, middle));
            }
            if ui.take_key(Key::Letter('0'), main) {
                self.zoom = Zoom::Width;
            }
            for (key, d) in [(Key::Up, -48.0), (Key::Down, 48.0), (Key::PageUp, 48.0 - view.h), (Key::PageDown, view.h - 48.0), (Key::Home, -1e9), (Key::End, 1e9)] {
                if ui.take_key(key, none) {
                    self.at.1 += d;
                }
            }
            for (key, d) in [(Key::Left, -48.0), (Key::Right, 48.0)] {
                if ui.take_key(key, none) {
                    self.at.0 += d;
                }
            }
        }
        if let Some((k, at)) = zoom {
            let to = (self.scale * k).clamp(MIN, MAX);
            self.zoom = Zoom::By(to);
            self.set_scale(pages, to, at);
        }
        let width = (view.w - PAD * 2.0) / widest;
        let to = match self.zoom {
            Zoom::Width => width,
            Zoom::Page => ((view.w - PAD * 2.0) / pages[self.page].0).min((view.h - PAD * 2.0) / pages[self.page].1),
            Zoom::By(z) => z,
        };
        self.set_scale(pages, to.clamp(MIN, MAX), (view.w / 2.0, 0.0));
        if a.held && !ui.input.pressed && ui.mem.active == Some(id) {
            self.at = (self.at.0 - (m.0 - self.mouse.0), self.at.1 - (m.1 - self.mouse.1));
        }
        self.mouse = m;
        if a.hovered && !on_tools {
            ui.out.cursor = Cursor::Hand;
        }

        let all = (widest * self.scale + PAD * 2.0, self.top_of(pages, pages.len()) - GAP + PAD);
        let xid = ui.id("across");
        self.at.0 = scroll_x(ui, xid, view, all.0, self.at.0);
        ui.mem.scroll.insert(id, self.at.1);
        self.at.1 = ui.scroll(id, r, all.1);
        self.page = self.page_at(pages, self.at.1 + view.h / 2.0).0;

        // Places are whole real pixels, so that the pieces of a page fit together.
        let s = ui.scale;
        let k = self.scale * s;
        let mut want = Vec::new();
        let mut waiting = 0;
        {
            let mut w = self.work.lock();
            self.tiles.extend(w.done.drain(..));
        }
        ui.clip(view);
        let mut top = PAD;
        for (i, p) in pages.iter().enumerate() {
            let (w, h) = (p.0 * self.scale, p.1 * self.scale);
            let y = top - self.at.1;
            top += h + GAP;
            // One view above and below is drawn ahead.
            if y + h < -view.h || y > view.h * 2.0 {
                continue;
            }
            let x = (all.0.max(view.w) - w) / 2.0 - self.at.0;
            let at = (((r.x + x) * s).round(), ((r.y + y) * s).round());
            let size = (((p.0 * k).round() as u32).max(1), ((p.1 * k).round() as u32).max(1));
            let paper = Rect::new(at.0 / s, at.1 / s, size.0 as f32 / s, size.1 as f32 / s);
            let shows = y + h > 0.0 && y < view.h;
            if shows {
                ui.fill(paper, 0.0, c.surface_3);
            }
            for ty in 0..size.1.div_ceil(TILE.1) {
                for tx in 0..size.0.div_ceil(TILE.0) {
                    let (ox, oy, tw, th) = cut(size, tx, ty);
                    let b = Rect::new((at.0 + ox as f32) / s, (at.1 + oy as f32) / s, tw as f32 / s, th as f32 / s);
                    let near = Rect::new(view.x, view.y - view.h, view.w, view.h * 3.0).and(b);
                    if near.w <= 0.0 || near.h <= 0.0 {
                        continue;
                    }
                    let tile = (i as u32, k.to_bits(), tx, ty);
                    let seen = view.and(b).h > 0.0;
                    match self.tiles.get(&tile) {
                        // Empty: it could not be drawn.
                        Some(px) if seen && !px.is_empty() => ui.canvas.rgba(at.0 as i32 + ox as i32, at.1 as i32 + oy as i32, tw as i32, th as i32, px),
                        None => waiting += seen as usize,
                        _ => {}
                    }
                    want.push((!seen, tile));
                }
            }
            if shows {
                ui.frame(paper.inset(-1.0, -1.0), 0.0, c.border);
                let pid = ui.id(("page", i));
                ui.node(pid, Role::Image, &format!("Page {}", i + 1), paper.and(view), |_| {});
            }
        }
        ui.unclip();
        match tools(ui, r, &[(Icon::Minus, "Zoom out"), (Icon::Plus, "Zoom in"), (Icon::Fit, "Fit width"), (Icon::File, "Fit page")]) {
            Some(0) => self.zoom = Zoom::By((self.scale * 0.8).clamp(MIN, MAX)),
            Some(1) => self.zoom = Zoom::By((self.scale * 1.25).clamp(MIN, MAX)),
            Some(2) => self.zoom = Zoom::Width,
            Some(3) => self.zoom = Zoom::Page,
            _ => {}
        }
        ui.end();

        // What shows comes first.
        want.sort_by_key(|w| w.0);
        self.tiles.retain(|t, _| want.iter().any(|w| w.1 == *t));
        self.order(file, want.into_iter().map(|w| w.1).collect());
        if waiting > 0 {
            ui.wake_in(Duration::from_millis(20));
        }
    }

    /// Gives the thread its jobs, and starts it when there are some.
    fn order(&self, file: &Arc<PdfFile>, want: Vec<Tile>) {
        let mut w = self.work.lock();
        let busy = w.busy;
        // The thread takes the last one first.
        w.jobs = want.into_iter().rev().filter(|t| !self.tiles.contains_key(t) && busy != Some(*t)).collect();
        if w.jobs.is_empty() {
            return;
        }
        if w.running {
            self.work.1.notify_all();
            return;
        }
        w.running = true;
        let (work, file) = (self.work.clone(), file.clone());
        std::thread::spawn(move || paint(&work, &file));
    }
}

/// The part of a page of this size that a tile covers.
fn cut(size: (u32, u32), tx: u32, ty: u32) -> (u32, u32, u32, u32) {
    let (x, y) = (tx * TILE.0, ty * TILE.1);
    (x, y, TILE.0.min(size.0 - x), TILE.1.min(size.1 - y))
}

/// The thread. It waits a moment for more before it ends: a new one takes time to start.
fn paint(work: &Shared, file: &PdfFile) {
    let painter = Painter::new();
    let mut w = work.lock();
    loop {
        if w.closed {
            break;
        }
        let Some(t) = w.jobs.pop() else {
            let (g, time) = work.1.wait_timeout_while(w, Duration::from_secs(2), |w| w.jobs.is_empty() && !w.closed).unwrap_or_else(|e| e.into_inner());
            w = g;
            if time.timed_out() && w.jobs.is_empty() {
                break;
            }
            continue;
        };
        w.busy = Some(t);
        drop(w);
        let k = f32::from_bits(t.1);
        let p = file.pages[t.0 as usize];
        let size = (((p.0 * k).round() as u32).max(1), ((p.1 * k).round() as u32).max(1));
        let px = painter.as_ref().ok().and_then(|p| p.paint(file, t.0 as usize, k, cut(size, t.2, t.3)).ok());
        w = work.lock();
        w.busy = None;
        w.done.push((t, px.unwrap_or_default()));
    }
    w.running = false;
}

impl View for Pdf {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        let c = ui.theme.colors.bg;
        ui.fill(r, 0.0, c);
        match &self.state {
            State::Elsewhere => return self.elsewhere(ui, r),
            State::Locked(wrong) => {
                let wrong = *wrong;
                self.locked(ui, r, wrong);
            }
            State::Open(f) if f.pages.is_empty() => note(ui, r, "This PDF has no pages.", BODY),
            State::Open(f) => {
                let f = f.clone();
                self.pages(ui, r, &f);
            }
        }
        None
    }

    fn status(&self) -> Vec<(String, String)> {
        match &self.state {
            State::Open(f) if !f.pages.is_empty() => {
                let how = match self.zoom {
                    Zoom::Width => " (fit width)",
                    Zoom::Page => " (fit page)",
                    Zoom::By(_) => "",
                };
                vec![part("Type", "PDF"), part("Page", format!("{} of {}", self.page + 1, f.pages.len())), part("Zoom", format!("{:.0}%{how}", self.scale * 100.0))]
            }
            _ => vec![part("Type", "PDF")],
        }
    }
}
