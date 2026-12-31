//! The window: hands events to the app and its pixels to the screen.

use crate::app::{App, Host, WindowAct, NAME, REPO};
use crate::files::TAKEN;
use crate::takeover;
use np_core::encoding::Encoding;
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use suite_platform::{dialog, lock, SystemClipboard};
use suite_ui::{Clipboard, Cursor, Fonts, Ime, Input, Key, Memory, Mods, Pixels, Ui};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, ResizeDirection, Theme, Window, WindowId};

static SANS: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/Geist.ttf");
static MONO: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");

const APP_DIR: &str = "devDocs404/Notepad";
/// Of the preview, up to 0.17.
const PREVIEW_DIR: &str = "devDocs404/Notepad Next";
/// Must match AppUserModelId in installer/Notepad.iss: the taskbar button and its list hang off it.
#[cfg(windows)]
const APP_ID: &str = "devDocs404.Notepad";

/// Without it, a start goes to the window that is already open.
const NEW_WINDOW: &str = "--new-window";
/// With a new window: the folder of the tab that moves there, and where on the screen, in pixels.
const TAB: &str = "--tab=";
const AT: &str = "--at=";
/// How a window gives a tab to another one: this, then its folder. With the second one the session is free too.
#[cfg(windows)]
const GIVEN: [&str; 2] = ["t\n", "s\n"];
/// The part of a window to drop a tab on: the row of tabs and a little more.
#[cfg(windows)]
const TOP: f32 = 56.0;

/// What comes in beside the window's own events.
enum Event {
    Access(accesskit_winit::Event),
    #[cfg(target_os = "macos")]
    App(suite_platform::macos::AppEvent),
    #[cfg(windows)]
    End(suite_platform::EndSession),
    /// A later start of the program: what `handed` wrote.
    #[cfg(windows)]
    Handed(String),
    #[cfg(windows)]
    Join(suite_platform::Join),
}

impl From<accesskit_winit::Event> for Event {
    fn from(e: accesskit_winit::Event) -> Event {
        Event::Access(e)
    }
}

struct Clip(SystemClipboard);

impl Clipboard for Clip {
    fn get(&mut self) -> Option<String> {
        self.0.get()
    }
    fn set(&mut self, text: String) {
        self.0.set(text)
    }
}

/// Shared with the app's `Host`: the window comes later than the app.
#[derive(Default)]
struct Shared {
    window: Option<Arc<Window>>,
    close: bool,
    /// See `App::must_ask`.
    ask: bool,
    /// Which windows belong together: those with the same tabs folder.
    #[cfg(windows)]
    id: String,
}

struct System(Rc<RefCell<Shared>>);

impl System {
    fn window(&self) -> Option<Arc<Window>> {
        self.0.borrow().window.clone()
    }
}

fn parent(w: &Option<Arc<Window>>) -> Option<&dyn dialog::Parent> {
    w.as_ref().map(|w| &**w as &dyn dialog::Parent)
}

/// Waits until the other window took the tab. `gone`: it can't any more. True once it has it.
fn taken(tab: &Path, mut gone: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !tab.join(TAKEN).exists() {
        if start.elapsed() > Duration::from_secs(5) || gone() {
            // Without the list the other window can't take it any more. When it is gone, it just did.
            return std::fs::rename(tab.join("session.bin"), tab.join("back")).is_err() && tab.join(TAKEN).exists();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

fn text<T>(r: std::io::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

impl Host for System {
    fn speller(&mut self) -> Option<crate::spell::Make> {
        cfg!(windows).then(|| Box::new(suite_platform::spell::checker) as _)
    }
    fn english(&self) -> bool {
        suite_platform::spell::english()
    }
    fn window(&mut self, act: WindowAct) {
        let Some(w) = System::window(self) else { return };
        #[cfg(windows)]
        suite_platform::carry(&*w, act == WindowAct::Carry);
        match act {
            WindowAct::Drag | WindowAct::Carry => drop(w.drag_window()),
            WindowAct::Resize(x, y) => {
                use ResizeDirection::*;
                let to = match (x, y) {
                    (-1, -1) => NorthWest,
                    (0, -1) => North,
                    (1, -1) => NorthEast,
                    (-1, 0) => West,
                    (1, 0) => East,
                    (-1, 1) => SouthWest,
                    (0, 1) => South,
                    _ => SouthEast,
                };
                let _ = w.drag_resize_window(to);
            }
            WindowAct::Minimize => w.set_minimized(true),
            WindowAct::Maximize => w.set_maximized(!w.is_maximized()),
            WindowAct::Close => self.0.borrow_mut().close = true,
            WindowAct::New => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg(NEW_WINDOW).spawn();
                }
            }
        }
    }
    fn move_out(&mut self, tab: &Path, at: Option<(f32, f32)>) -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        let mut c = std::process::Command::new(exe);
        let mut arg = std::ffi::OsString::from(TAB);
        arg.push(tab);
        c.arg(NEW_WINDOW).arg(arg);
        if let Some((w, (x, y))) = System::window(self).zip(at) {
            // Its tab comes under the mouse.
            let k = w.scale_factor() as f32;
            if let Ok(p) = w.inner_position() {
                c.arg(format!("{AT}{},{}", p.x + ((x - 100.0) * k) as i32, p.y + ((y - 20.0) * k) as i32));
            }
        }
        let Ok(mut child) = c.spawn() else { return false };
        taken(tab, || child.try_wait().is_ok_and(|e| e.is_some()))
    }
    #[cfg(windows)]
    fn others(&mut self) -> bool {
        System::window(self).is_some_and(|w| suite_platform::others(&*w, &self.0.borrow().id))
    }
    #[cfg(windows)]
    fn over(&mut self) -> bool {
        System::window(self).is_some_and(|w| suite_platform::over(&*w, &self.0.borrow().id, TOP))
    }
    #[cfg(windows)]
    fn leave(&mut self) {
        if let Some(w) = System::window(self) {
            suite_platform::leave(&*w);
        }
    }
    #[cfg(windows)]
    fn give(&mut self, tab: &Path, dropped: bool, session: bool) -> bool {
        let Some(w) = System::window(self) else { return false };
        let text = format!("{}{}", GIVEN[session as usize], tab.display());
        let id = self.0.borrow().id.clone();
        suite_platform::give(&*w, &id, dropped, &text) && taken(tab, || false)
    }
    fn open_files(&mut self, dir: Option<&Path>) -> Vec<PathBuf> {
        dialog::open(parent(&System::window(self)), dir, true)
    }
    fn save_file(&mut self, dir: Option<&Path>, name: &str) -> Option<PathBuf> {
        dialog::save(parent(&System::window(self)), dir, name)
    }
    fn pick_folder(&mut self, dir: Option<&Path>) -> Option<PathBuf> {
        dialog::folder(parent(&System::window(self)), dir)
    }
    fn external(&mut self, target: &str) -> Result<(), String> {
        text(suite_platform::open_external(target))
    }
    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        text(suite_platform::reveal(path))
    }
    fn trash(&mut self, path: &Path) -> Result<(), String> {
        text(suite_platform::trash(path))
    }
    fn print(&mut self, title: &str, text: &str, font: &str, points: f32, wrap: bool) -> Result<bool, String> {
        let p = suite_platform::Print { title, text, font, font_data: MONO, points, margins_mm: [19.0, 25.0, 19.0, 25.0], wrap };
        suite_platform::print(parent(&System::window(self)), &p)
    }
    fn time_date(&mut self) -> String {
        suite_platform::time_date_text()
    }
    #[cfg(windows)]
    fn opened(&mut self, path: &Path) {
        // Tests and portable use leave the user's own list alone.
        if !isolated() {
            let path = path.to_path_buf();
            std::thread::spawn(move || suite_platform::add_recent(APP_ID, &path));
        }
    }
    fn latest(&mut self) -> Option<Receiver<Result<(String, String), String>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(suite_platform::latest_release(REPO, NAME)));
        Some(rx)
    }
}

#[cfg(windows)]
fn isolated() -> bool {
    std::env::var_os("SUITE_CONFIG_DIR").is_some_and(|d| !d.is_empty())
}

type Surface = softbuffer::Surface<Arc<Window>, Arc<Window>>;

/// The files of this start, for a window that is already open: how to read them, then one path a line.
#[cfg(windows)]
fn handed(files: &[PathBuf], forced: Option<Encoding>) -> String {
    let how = match forced {
        Some(Encoding::Ansi) => "a",
        Some(_) => "w",
        None => "",
    };
    let paths = files.iter().map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone()).to_string_lossy().into_owned());
    std::iter::once(how.to_string()).chain(paths).collect::<Vec<_>>().join("\n")
}

#[cfg(windows)]
fn unhanded(text: &str) -> (Vec<PathBuf>, Option<Encoding>) {
    let mut lines = text.split('\n');
    let forced = match lines.next() {
        Some("a") => Some(Encoding::Ansi),
        Some("w") => Some(Encoding::Utf16Le),
        _ => None,
    };
    (lines.filter(|l| !l.is_empty()).map(PathBuf::from).collect(), forced)
}

struct Shell {
    app: App,
    /// The session's folder, and its lock while this window has it.
    #[cfg(windows)]
    session: PathBuf,
    #[cfg(windows)]
    lock: Option<lock::Lock>,
    /// The window that had the session gave its last tab to this one and closes: wait for the lock until then.
    #[cfg(windows)]
    adopt: Option<Instant>,
    /// Where the window opens, when a tab was dropped there.
    at: Option<(i32, i32)>,
    shared: Rc<RefCell<Shared>>,
    proxy: EventLoopProxy<Event>,
    window: Option<(Arc<Window>, Surface, accesskit_winit::Adapter)>,
    clip: Clip,
    mem: Memory,
    mods: Mods,
    /// Collected until the next frame: mouse moves and wheel steps come faster than the screen shows them.
    next: Input,
    mouse: (f32, f32),
    down: bool,
    last_click: (Instant, (f32, f32), u32),
    cursor: Cursor,
    caret: (i32, i32),
    title: String,
    wake: Option<Instant>,
    /// Alt went down and nothing else since: letting go opens the menu.
    alt: bool,
    started: Instant,
    /// `--time` prints how long the first frame and each key took.
    time: bool,
}

impl Shell {
    fn input(&self) -> Input {
        Input { mouse: self.mouse, down: self.down, mods: self.mods, ..Input::default() }
    }

    /// Runs the app for the collected event and shows the result.
    fn frame(&mut self) {
        let mut input = std::mem::take(&mut self.next);
        (input.mouse, input.down, input.mods, input.now) = (self.mouse, self.down, self.mods, Instant::now());
        self.next = self.input();
        let Some((w, surface, adapter)) = &mut self.window else { return };
        let size = w.inner_size();
        let (Some(x), Some(y)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        self.app.maximized = w.is_maximized();
        if surface.resize(x, y).is_err() {
            return;
        }
        let Ok(mut px) = surface.buffer_mut() else { return };
        let scale = w.scale_factor() as f32;
        let fonts = self.app.fonts.clone();
        let mut again = 0;
        let out = loop {
            let theme = self.app.theme.clone();
            let mut canvas = Pixels::new(&mut px, size.width as usize);
            let mut ui = Ui::new(&mut canvas, (size.width, size.height), scale, &fonts, &theme, &mut input, &mut self.clip, &mut self.mem);
            self.app.frame(&mut ui);
            let out = ui.finish();
            again += 1;
            if !out.again || again == 6 {
                break out;
            }
            input = Input { mouse: input.mouse, down: self.down, mods: self.mods, ..Input::default() };
        };
        // The system moves the window itself, and takes the end of the click.
        if self.mem.active.is_none() {
            self.down = false;
        }
        w.pre_present_notify();
        let _ = px.present();
        self.wake = out.wake;
        if out.cursor != self.cursor {
            self.cursor = out.cursor;
            w.set_cursor(match out.cursor {
                Cursor::Arrow => CursorIcon::Default,
                Cursor::Text => CursorIcon::Text,
                Cursor::Hand => CursorIcon::Pointer,
                Cursor::ResizeH => CursorIcon::EwResize,
                Cursor::ResizeV => CursorIcon::NsResize,
                Cursor::ResizeNwse => CursorIcon::NwseResize,
                Cursor::ResizeNesw => CursorIcon::NeswResize,
            });
        }
        // The list of an input method opens next to the caret.
        if let Some(c) = out.ime.filter(|c| self.caret != (c.x as i32, c.y as i32)) {
            self.caret = (c.x as i32, c.y as i32);
            w.set_ime_cursor_area(PhysicalPosition::new(c.x, c.y), PhysicalSize::new(c.w.max(1.0), c.h));
        }
        self.shared.borrow_mut().ask = self.app.must_ask();
        let title = self.app.title();
        if title != self.title {
            w.set_title(&title);
            self.title = title;
        }
        adapter.update_if_active(|| out.tree_update(&self.title));
    }

    fn key(&mut self, e: KeyEvent) {
        let alt = e.logical_key == WKey::Named(NamedKey::Alt);
        if e.state != ElementState::Pressed {
            if alt && std::mem::take(&mut self.alt) && !cfg!(target_os = "macos") {
                self.next.key = Some(Key::F(10));
                self.mods = Mods::default();
                self.frame();
            }
            return;
        }
        self.alt = alt && !e.repeat && !self.mods.ctrl && !self.mods.shift;
        let start = Instant::now();
        let key = match &e.logical_key {
            WKey::Named(n) => named(*n),
            WKey::Character(s) => {
                // A Russian or Greek layout has no "c": then the place of the key counts.
                // With Shift or Alt the sign can be another one: the key still counts as its letter.
                let c = s.chars().next().filter(|c| c.is_ascii() && !self.mods.shift && !self.mods.alt).or(sign(e.physical_key)).or(s.chars().next());
                c.map(|c| Key::Letter(c.to_ascii_lowercase()))
            }
            _ => None,
        };
        self.next.key = key;
        // Alt alone is for menus, except on a Mac, where it types signs.
        let types = if cfg!(target_os = "macos") { !self.mods.logo && !self.mods.ctrl } else { self.mods.ctrl == self.mods.alt && !self.mods.logo };
        if types {
            self.next.text = e.text.as_deref().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
        }
        if key.is_none() && self.next.text.is_empty() {
            return;
        }
        self.frame();
        if self.time {
            println!("key to paint {:.2} ms", start.elapsed().as_secs_f64() * 1e3);
        }
    }

    fn redraw(&self) {
        if let Some((w, ..)) = &self.window {
            w.request_redraw();
        }
    }

    fn remember_size(&mut self) {
        if let Some((w, ..)) = &self.window {
            self.app.state.maximized = w.is_maximized();
            if !w.is_maximized() && w.is_minimized() != Some(true) {
                let s = w.inner_size().to_logical::<f64>(w.scale_factor());
                self.app.state.window = (s.width, s.height);
            }
        }
    }

    fn leave_if_closed(&mut self, el: &ActiveEventLoop) {
        if self.shared.borrow().close {
            el.exit();
        }
    }
}

fn named(n: NamedKey) -> Option<Key> {
    Some(match n {
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Insert => Key::Insert,
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Escape => Key::Escape,
        NamedKey::Space => Key::Letter(' '),
        NamedKey::F1 => Key::F(1),
        NamedKey::F2 => Key::F(2),
        NamedKey::F3 => Key::F(3),
        NamedKey::F4 => Key::F(4),
        NamedKey::F5 => Key::F(5),
        NamedKey::F6 => Key::F(6),
        NamedKey::F7 => Key::F(7),
        NamedKey::F8 => Key::F(8),
        NamedKey::F9 => Key::F(9),
        NamedKey::F10 => Key::F(10),
        NamedKey::F11 => Key::F(11),
        NamedKey::F12 => Key::F(12),
        _ => return None,
    })
}

/// The letter or digit on a key of a US keyboard.
fn sign(k: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(c) = k else { return None };
    const LETTERS: [KeyCode; 26] = {
        use KeyCode::*;
        [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ]
    };
    LETTERS.iter().position(|l| *l == c).map(|i| (b'a' + i as u8) as char)
}

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (width, height) = self.app.state.window;
        let look = Window::default_attributes().with_title(self.app.title()).with_visible(false).with_inner_size(LogicalSize::new(width, height)).with_min_inner_size(LogicalSize::new(360.0, 240.0));
        #[cfg(target_os = "macos")]
        let look = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            look.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
        };
        #[cfg(not(target_os = "macos"))]
        let look = look.with_decorations(false);
        #[cfg(windows)]
        let look = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            look.with_undecorated_shadow(true).with_corner_preference(CornerPreference::Round)
        };
        #[cfg(target_os = "linux")]
        let look = {
            // The desktop finds the icon and name by this id, in the .desktop file.
            const ID: &str = "io.github.devdocs404.notepad";
            let look = winit::platform::wayland::WindowAttributesExtWayland::with_name(look, ID, "notepad");
            winit::platform::x11::WindowAttributesExtX11::with_name(look, ID, "notepad")
        };
        let look = match self.at {
            Some((x, y)) => look.with_position(PhysicalPosition::new(x, y)),
            None => look,
        };
        let w = Arc::new(el.create_window(look).expect("a window"));
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(el, &w, self.proxy.clone());
        w.set_ime_allowed(true);
        #[cfg(windows)]
        {
            let (shared, proxy) = (self.shared.clone(), self.proxy.clone());
            suite_platform::on_end_session(&*w, move |e| {
                let _ = proxy.send_event(Event::End(e));
                !shared.try_borrow().is_ok_and(|s| s.ask)
            });
            let proxy = self.proxy.clone();
            let id = self.shared.borrow().id.clone();
            suite_platform::on_handed_over(&*w, &id, move |text| _ = proxy.send_event(Event::Handed(text)));
            let proxy = self.proxy.clone();
            suite_platform::on_join(&*w, &id, TOP, move |j| _ = proxy.send_event(Event::Join(j)));
        }
        if self.app.state.maximized {
            w.set_maximized(true);
        }
        let context = softbuffer::Context::new(w.clone()).expect("a display");
        let surface = Surface::new(&context, w.clone()).expect("a surface");
        self.shared.borrow_mut().window = Some(w.clone());
        self.app.system_dark = w.theme() != Some(Theme::Light);
        self.app.refresh_theme();
        self.window = Some((w.clone(), surface, adapter));
        // Painted before it shows, so it never flashes white.
        self.frame();
        w.set_visible(true);
        #[cfg(windows)]
        suite_platform::raise(&*w);
        if self.time {
            println!("first paint {:.1} ms after start", self.started.elapsed().as_secs_f64() * 1e3);
        }
        self.app.start_update_check();
        self.redraw();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, e: Event) {
        #[allow(clippy::infallible_destructuring_match)] // macOS has a second kind
        let e = match e {
            Event::Access(e) => e,
            #[cfg(target_os = "macos")]
            Event::App(e) => {
                match e {
                    suite_platform::macos::AppEvent::Open(files) => files.iter().for_each(|f| self.app.open_argument(f, None)),
                    suite_platform::macos::AppEvent::Quit => self.app.close_window(),
                }
                self.redraw();
                return self.leave_if_closed(el);
            }
            // The user signs out, or an installer needs the program closed.
            #[cfg(windows)]
            Event::End(e) => {
                match e {
                    suite_platform::EndSession::Asked if self.app.must_ask() => self.app.close_window(),
                    suite_platform::EndSession::Asked => _ = self.app.save_session(),
                    suite_platform::EndSession::Now => el.exit(),
                }
                return self.redraw();
            }
            #[cfg(windows)]
            Event::Join(suite_platform::Join::Over(on)) => {
                self.app.tab_over = on;
                return self.redraw();
            }
            #[cfg(windows)]
            Event::Join(suite_platform::Join::Dropped) => {
                self.app.join_other(self.app.tab().id, true);
                self.redraw();
                return self.leave_if_closed(el);
            }
            #[cfg(windows)]
            Event::Handed(text) => {
                if let Some(k) = GIVEN.iter().position(|g| text.starts_with(g)) {
                    if self.app.add_tab(Path::new(&text[GIVEN[k].len()..])) && k == 1 && self.lock.is_none() {
                        self.adopt = Some(Instant::now() + Duration::from_secs(5));
                    }
                    return self.redraw();
                }
                let (files, forced) = unhanded(&text);
                self.app.open_from_outside(&files, forced);
                return self.redraw();
            }
        };
        let _ = el;
        match e.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {}
            accesskit_winit::WindowEvent::ActionRequested(a) => self.next.action = Some(a),
            accesskit_winit::WindowEvent::AccessibilityDeactivated => return,
        }
        self.frame();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.leave_if_closed(el);
        if self.wake.is_some_and(|t| t <= Instant::now()) {
            self.wake = None;
            self.redraw();
        }
        #[cfg(windows)]
        if let Some(end) = self.adopt {
            self.lock = lock::take(&self.session.join("lock"));
            if self.lock.is_some() {
                self.app.keep_session(self.session.clone());
            }
            if self.lock.is_some() || Instant::now() > end {
                self.adopt = None;
                self.redraw();
            } else {
                let soon = Instant::now() + Duration::from_millis(30);
                self.wake = Some(self.wake.map_or(soon, |t| t.min(soon)));
            }
        }
        el.set_control_flow(self.wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.remember_size();
        self.app.save_session();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        if let Some((w, _, adapter)) = &mut self.window {
            adapter.process_event(w, &e);
        }
        match e {
            WindowEvent::CloseRequested => {
                self.app.close_window();
                self.redraw();
            }
            WindowEvent::RedrawRequested => self.frame(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.remember_size();
                self.redraw();
            }
            WindowEvent::ThemeChanged(t) => {
                self.app.system_dark = t == Theme::Dark;
                self.app.refresh_theme();
                self.redraw();
            }
            WindowEvent::Focused(on) => {
                if on {
                    self.app.focused();
                } else {
                    self.alt = false;
                    self.down = false;
                    self.app.save_session();
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                let m = m.state();
                self.mods = Mods { shift: m.shift_key(), ctrl: m.control_key(), alt: m.alt_key(), logo: m.super_key() };
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => self.key(event),
            WindowEvent::Ime(ime) => {
                self.next.ime = match ime {
                    winit::event::Ime::Preedit(text, caret) => Some(Ime::Preedit(text, caret)),
                    winit::event::Ime::Commit(text) => Some(Ime::Commit(text)),
                    winit::event::Ime::Disabled => Some(Ime::Preedit(String::new(), None)),
                    winit::event::Ime::Enabled => return,
                };
                self.frame();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let k = self.window.as_ref().map_or(1.0, |w| w.0.scale_factor());
                self.mouse = ((position.x / k) as f32, (position.y / k) as f32);
                self.next.moved = true;
                // Else the other window would have the mouse.
                self.app.tab_over = false;
                self.redraw();
            }
            WindowEvent::CursorLeft { .. } if !self.down => {
                self.mouse = Input::default().mouse;
                self.redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.alt = false;
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        self.down = down;
                        self.next.pressed = down;
                        self.next.released = !down;
                        if down {
                            let (at, (x, y), n) = self.last_click;
                            let near = (x - self.mouse.0).abs() < 4.0 && (y - self.mouse.1).abs() < 4.0;
                            let n = if near && at.elapsed() < Duration::from_millis(500) { n % 3 + 1 } else { 1 };
                            self.last_click = (Instant::now(), self.mouse, n);
                            self.next.clicks = n;
                        }
                    }
                    MouseButton::Right => self.next.right = !down,
                    MouseButton::Middle => self.next.middle = down,
                    _ => return,
                }
                self.frame();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                const STEP: f32 = 54.0;
                let k = self.window.as_ref().map_or(1.0, |w| w.0.scale_factor() as f32);
                let (mut x, mut y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (-x * STEP, -y * STEP),
                    MouseScrollDelta::PixelDelta(p) => (-p.x as f32 / k, -p.y as f32 / k),
                };
                if self.mods.shift && x == 0.0 {
                    (x, y) = (y, 0.0);
                }
                self.next.wheel.0 += x;
                self.next.wheel.1 += y;
                self.redraw();
            }
            WindowEvent::DroppedFile(p) => {
                self.app.open_argument(&p, None);
                self.redraw();
            }
            _ => {}
        }
        self.leave_if_closed(el);
    }
}

pub fn run() {
    let started = Instant::now();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |names: &[&str]| {
        let n = args.len();
        args.retain(|a| !names.iter().any(|f| a.eq_ignore_ascii_case(f)));
        args.len() < n
    };
    let time = flag(&["--time"]);
    let new_window = flag(&[NEW_WINDOW]);
    let mut value = |name: &str| args.iter().position(|a| a.starts_with(name)).map(|i| args.remove(i)[name.len()..].to_string());
    let moved = value(TAB).map(PathBuf::from);
    let at = value(AT).and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))));
    let mut flag = |names: &[&str]| {
        let n = args.len();
        args.retain(|a| !names.iter().any(|f| a.eq_ignore_ascii_case(f)));
        args.len() < n
    };
    // The installers up to 0.17 started the classic app this way, without a window.
    if flag(&["/ImportNotepadPins", "/ImportNotepadRecent"]) {
        return;
    }
    let print = cfg!(windows) && flag(&["/p"]);
    let forced = if cfg!(windows) && flag(&["/a"]) {
        Some(Encoding::Ansi)
    } else if cfg!(windows) && flag(&["/w"]) {
        Some(Encoding::Utf16Le)
    } else {
        None
    };
    // Windows Notepad takes "my notes.txt" without quotes.
    let joined = args.join(" ");
    let files: Vec<PathBuf> = if args.len() > 1 && !Path::new(&args[0]).exists() && Path::new(&joined).exists() { vec![joined.into()] } else { args.iter().map(PathBuf::from).collect() };

    let config = suite_platform::config_dir(APP_DIR);
    // The classic app's folder is "session".
    let session = suite_platform::data_dir(APP_DIR).join("tabs");
    let _ = std::fs::create_dir_all(&session);
    #[cfg(windows)]
    if !isolated() {
        suite_platform::set_app_id(APP_ID);
    }
    #[cfg(windows)]
    let id = session.to_string_lossy().to_lowercase();
    // One window keeps the session; the others ask before they lose text.
    // So does one that got a tab: the session's own tabs don't belong there.
    let take = || lock::take(&session.join("lock")).filter(|_| moved.is_none());
    #[cfg(not(windows))]
    let (_, lock) = (new_window, take());
    #[cfg(windows)]
    let lock = if new_window || print {
        take()
    } else {
        loop {
            match suite_platform::hand_over(&id, &handed(&files, forced)) {
                Some(true) => return,
                Some(false) => break take(),
                // Several files opened at once start this program several times: the first one's window is on its way.
                None => match take() {
                    None if started.elapsed() < Duration::from_secs(3) => std::thread::sleep(Duration::from_millis(20)),
                    lock => break lock,
                },
            }
        }
    };
    let mut problem = None;
    if lock.is_some() {
        if let Err(e) = takeover::settings(&config, &suite_platform::config_dir(PREVIEW_DIR)) {
            problem = Some(format!("Couldn't take over your settings: {e}"));
        }
        for (dir, classic) in [(APP_DIR, true), (PREVIEW_DIR, false)] {
            match takeover::tabs(&suite_platform::data_dir(dir).join("session"), &session, classic) {
                Ok(true) => {}
                Ok(false) => problem = Some("The old Notepad is still open. Close both, then start Notepad again to get its tabs.".into()),
                Err(e) => problem = Some(format!("Couldn't take over the tabs of the old Notepad: {e}")),
            }
        }
    }
    let shared = Rc::new(RefCell::new(Shared {
        #[cfg(windows)]
        id,
        ..Shared::default()
    }));
    let fonts = Fonts::new(&[SANS, MONO], suite_theme::font::SANS, suite_theme::font::MONO);
    let mut app = App::new(config, lock.is_some().then(|| session.clone()), fonts, true, Box::new(System(shared.clone())));
    if let Some(dir) = &moved {
        if !app.take_tab(dir) {
            return;
        }
        app.state.maximized = false;
    }
    if let Some(p) = problem {
        app.say(p);
    }
    for f in &files {
        app.open_argument(f, forced);
    }
    if print {
        app.print();
        return;
    }
    let el = EventLoop::with_user_event().build().expect("an event loop");
    let proxy = el.create_proxy();
    #[cfg(target_os = "macos")]
    {
        let proxy = proxy.clone();
        suite_platform::macos::on_app_event(move |e| _ = proxy.send_event(Event::App(e)));
    }
    let mut shell = Shell {
        app,
        #[cfg(windows)]
        session,
        #[cfg(windows)]
        lock,
        #[cfg(windows)]
        adopt: None,
        at,
        shared,
        proxy,
        window: None,
        clip: Clip(SystemClipboard::new()),
        mem: {
            let mut m = Memory::default();
            m.still = suite_platform::reduced_motion();
            m
        },
        mods: Mods::default(),
        next: Input::default(),
        mouse: Input::default().mouse,
        down: false,
        last_click: (started, (0.0, 0.0), 0),
        cursor: Cursor::Arrow,
        caret: (-1, -1),
        title: String::new(),
        wake: None,
        alt: false,
        started,
        time,
    };
    el.run_app(&mut shell).expect("the event loop");
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn files_reach_the_open_window_as_they_were_given() {
        let files = [PathBuf::from(r"C:\my notes\ü 漢.txt"), PathBuf::from(r"D:\b")];
        assert_eq!(unhanded(&handed(&files, Some(Encoding::Utf16Le))), (files.to_vec(), Some(Encoding::Utf16Le)));
        assert_eq!(unhanded(&handed(&[], None)), (vec![], None));
        assert!(unhanded(&handed(&["a.txt".into()], None)).0[0].is_absolute(), "the open window has another current folder");
    }
}
