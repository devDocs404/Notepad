//! Tabs and their files: open, save, reload, close, and the session.

use crate::app::{Act, App, Host, WindowAct, NAME};
use np_core::encoding::{self, Encoding};
use np_core::filekind::{self, GateKind};
use np_core::session::{self, Session, TabEntry};
use np_core::{json, markdown, syntax, text};
use np_editor::Editor;
use np_viewers::{Markdown, View};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use suite_ui::accesskit::Role;
use suite_ui::{space, Icon, Id, Look, MenuItem, Rect, Ui, BODY, SMALL, TITLE};

const MAX_FILE: u64 = 1 << 30;
const LARGE: u64 = 10 * 1024 * 1024;
const HEX_MAX: usize = 1024 * 1024;
/// The new window renames the list of a moved tab to this once it has the text.
pub const TAKEN: &str = "taken";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Text,
    /// The preview instead of the text, or beside it.
    Full,
    Split,
}

pub struct Doc {
    pub editor: Editor,
    pub encoding: Encoding,
    pub show: Show,
    pub follow: bool,
    pub read_only: bool,
    preview: Option<Markdown>,
    preview_rev: u64,
    preview_at: Option<Instant>,
    /// Where the text was scrolled to when the preview last followed it.
    scrolled: f32,
    words: Words,
}

/// The word count and what it is for.
#[derive(Default)]
struct Words {
    rev: Option<u64>,
    all: usize,
    sel: (Range<usize>, usize),
    due: Option<Instant>,
}

/// Words between white space. Chinese and Japanese write none, so there each character counts.
fn count_words(t: &[u16]) -> usize {
    let mut inside = false;
    let mut n = 0;
    for &u in t {
        let alone = matches!(u, 0x3041..=0x30FF | 0x3400..=0x9FFF);
        let space = char::from_u32(u as u32).is_some_and(char::is_whitespace);
        n += (alone || !space && !inside) as usize;
        inside = !alone && !space;
    }
    n
}

/// A tab that was closed, to bring it back.
pub struct Closed {
    at: usize,
    path: Option<PathBuf>,
    /// None: too big to keep, so it opens from its file.
    tab: Option<Tab>,
}

/// So many closed tabs are kept, and only texts up to this size.
const CLOSED: usize = 10;
const CLOSED_TEXT: usize = 1 << 20;
/// Longer texts have no word count: it would slow down the typing.
const WORDS_MAX: usize = 1 << 20;

pub enum Body {
    Text(Box<Doc>),
    View(Box<dyn View>),
    /// Asks before it opens a file that is not text, or a big one.
    Gate(GateKind, u64),
    Settings,
}

pub struct Tab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub body: Body,
    /// Percent.
    pub zoom: i32,
    pub(crate) editor_id: Option<Id>,
    /// When its changes were written: the tab shows a check mark for a moment.
    pub(crate) saved: Option<std::time::Instant>,
    stamp: Option<(SystemTime, u64)>,
    /// The text that the session's copy has.
    kept: Option<u64>,
}

impl Tab {
    pub fn title(&self) -> String {
        match (&self.path, &self.body) {
            (_, Body::Settings) => "Settings".into(),
            (Some(p), _) => p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()),
            _ => "Untitled".into(),
        }
    }

    pub fn text(&self) -> Option<&Doc> {
        match &self.body {
            Body::Text(d) => Some(d),
            _ => None,
        }
    }

    pub fn modified(&self) -> bool {
        self.text().is_some_and(|d| d.editor.modified() && !d.read_only)
    }

    /// An empty Untitled tab that nobody typed in.
    fn untouched(&self) -> bool {
        self.path.is_none() && self.text().is_some_and(|d| !d.editor.modified() && d.editor.line_count() <= 1)
    }

    fn unsupported(&self) -> bool {
        matches!(self.body, Body::Gate(GateKind::Binary { .. }, _))
    }

    /// Code by its name, or the bytes of a file: line breaks have a meaning there.
    pub fn is_code(&self) -> bool {
        self.text().is_some_and(|d| d.read_only) || self.path.as_ref().and_then(|p| syntax::kind(&p.to_string_lossy())).is_some_and(|k| k != syntax::Kind::Markdown)
    }

    pub fn is_markdown(&self) -> bool {
        self.text().is_some() && self.path.as_ref().is_some_and(|p| markdown::is_markdown(&p.to_string_lossy()))
    }

    /// A Markdown text, or a table that can show as text and back.
    pub fn can_preview(&self) -> bool {
        self.is_markdown() || self.path.as_ref().is_some_and(|p| p.extension().is_some_and(|e| ["csv", "tsv", "rtf"].iter().any(|t| e.eq_ignore_ascii_case(t))))
    }
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// A long name without its middle: the start and the type say which file it is.
fn short_name(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    if c.len() <= 40 {
        return name.into();
    }
    c[..24].iter().chain(&['…']).chain(&c[c.len() - 14..]).collect()
}

fn lossy(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The text of a file. NUL shows as a space, as in Windows Notepad.
fn read_text(p: &Path, forced: Option<Encoding>) -> Result<(Vec<u16>, Encoding), String> {
    let bytes = std::fs::read(p).map_err(|e| format!("{}\n{e}", p.display()))?;
    let enc = forced.unwrap_or_else(|| encoding::detect(&bytes));
    let mut t = encoding::decode(&bytes, enc);
    for u in t.iter_mut().filter(|u| **u == 0) {
        *u = 32;
    }
    Ok((t, enc))
}

/// Through a copy beside the file, so a failed save leaves the old one. The
/// file keeps its rights; a link stays a link.
fn write_file(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let Ok(meta) = std::fs::metadata(&real) else { return std::fs::write(p, bytes) };
    if meta.permissions().readonly() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let tmp = PathBuf::from(format!("{}.{}.tmp", real.display(), std::process::id()));
    if let Ok(mut f) = std::fs::File::create_new(&tmp) {
        let done = f.write_all(bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = done {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        if std::fs::set_permissions(&tmp, meta.permissions()).is_ok() && suite_platform::replace_file(&tmp, &real).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(&real, bytes)
}

impl App {
    pub(crate) fn index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub(crate) fn text_mut(&mut self) -> Option<&mut Doc> {
        match &mut self.tabs[self.current].body {
            Body::Text(d) => Some(d),
            _ => None,
        }
    }

    /// The folder that dialogs open in.
    pub(crate) fn dir(&self) -> Option<PathBuf> {
        self.tab().path.as_ref().and_then(|p| p.parent()).or(self.folder.root()).map(Path::to_path_buf)
    }

    fn doc(&self, text: &[u16], enc: Encoding) -> Doc {
        let editor = Editor::new(text, self.fonts.clone(), self.theme.colors);
        Doc { editor, encoding: enc, show: Show::Text, follow: false, read_only: false, preview: None, preview_rev: 0, preview_at: None, scrolled: 0.0, words: Words::default() }
    }

    fn push(&mut self, path: Option<PathBuf>, body: Body) {
        let id = self.next_id;
        self.next_id += 1;
        let stamp = path.as_deref().and_then(stamp);
        self.tabs.push(Tab { id, path, body, zoom: 100, editor_id: None, saved: None, stamp, kept: None });
        self.select(self.tabs.len() - 1);
        self.configure_tabs();
    }

    fn add_recent(&mut self, path: &Path) {
        self.state.add_recent(path);
        self.host.opened(path);
    }

    pub(crate) fn new_tab(&mut self) {
        let d = self.doc(&[], Encoding::Utf8);
        self.push(None, Body::Text(Box::new(d)));
    }

    pub(crate) fn open_settings(&mut self) {
        match self.tabs.iter().position(|t| matches!(t.body, Body::Settings)) {
            Some(i) => self.select(i),
            None => self.push(None, Body::Settings),
        }
    }

    pub fn select(&mut self, i: usize) {
        self.current = i;
        self.focus_text = true;
        self.capture = None;
        self.follow_tab();
        self.check_external_change();
    }

    /// Settings that every editor follows.
    pub(crate) fn configure_tabs(&mut self) {
        let (s, theme, focus) = (&self.settings, self.theme.clone(), self.focus_mode);
        for t in &mut self.tabs {
            let kind = t.path.as_ref().and_then(|p| syntax::kind(&p.to_string_lossy()));
            let code = t.is_code();
            let wrap = if code { s.wrap_code } else { s.wrap };
            if let Body::Text(d) = &mut t.body {
                d.editor.set_font_size(s.size as f32 * t.zoom as f32 / 100.0);
                d.editor.set_line_height(s.line_height as f32);
                d.editor.set_ligatures(s.ligatures);
                d.editor.set_wrap(wrap && !d.read_only);
                d.editor.set_line_numbers(s.line_numbers && !focus);
                d.editor.set_read_only(d.read_only);
                d.editor.set_syntax(kind.filter(|_| s.syntax), theme.syntax);
                let by = self.speller.clone().filter(|_| s.spelling && !code && !d.read_only);
                d.editor.set_spelling(by.map(|b| b as _), kind == Some(syntax::Kind::Markdown));
            }
        }
    }

    pub(crate) fn zoom(&mut self, percent: i32) {
        self.tabs[self.current].zoom = percent.clamp(10, 500);
        self.configure_tabs();
    }

    // ------------------------------------------------------------ open

    /// From the command line, a drop or a link to a folder.
    pub fn open_argument(&mut self, p: &Path, forced: Option<Encoding>) {
        let mut path = std::path::absolute(p).unwrap_or_else(|_| p.into());
        if path.is_dir() {
            return self.set_folder(path);
        }
        if !path.exists() && path.extension().is_none() {
            path.set_extension("txt");
        }
        if path.exists() {
            self.open_file(&path, forced);
        } else {
            let text = format!("Cannot find the {} file.\n\nDo you want to create a new file?", path.display());
            self.dialog(NAME, text, vec![("Create", Act::Create(path)), ("Cancel", Act::Nothing)]);
        }
    }

    /// The program was started again while this window is open. No files: the user wants an empty tab.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn open_from_outside(&mut self, files: &[PathBuf], forced: Option<Encoding>) {
        self.close_menus();
        if files.is_empty() {
            match self.tabs.iter().position(Tab::untouched) {
                Some(i) => self.select(i),
                None => self.new_tab(),
            }
        }
        for f in files {
            self.open_argument(f, forced);
        }
    }

    /// Opens a file in its own tab: goes to it when it is open, and uses up an empty Untitled tab.
    /// The user opens this file, and does not just go to its tab: the page shows again too.
    pub fn open_file(&mut self, path: &Path, forced: Option<Encoding>) {
        self.open_path(path, forced);
        self.show_page(self.current);
    }

    pub fn open_path(&mut self, path: &Path, forced: Option<Encoding>) {
        let same = |t: &Tab| t.path.as_deref().is_some_and(|p| p == path || cfg!(not(target_os = "linux")) && lossy(p).eq_ignore_ascii_case(&lossy(path)));
        if let Some(i) = self.tabs.iter().position(same) {
            self.select(i);
            if !self.tab().unsupported() {
                self.add_recent(path);
            }
            if forced.is_some() && !self.tab().modified() {
                self.reload(i, forced);
            }
            return;
        }
        match self.load(path, forced) {
            Ok(body) => {
                // A file that can't be shown leaves nothing behind when the next one opens.
                let t = self.tab();
                let old = (t.unsupported() || self.tabs.len() == 1 && t.untouched()).then_some(t.id);
                self.push(Some(path.into()), body);
                self.show_page(self.current);
                if let Some(i) = old.and_then(|id| self.index(id)) {
                    self.tabs.remove(i);
                    self.select(self.tabs.len() - 1);
                }
                if !self.tab().unsupported() {
                    self.add_recent(path);
                }
                self.stamp_log();
            }
            Err(e) => {
                self.state.recent.retain(|r| r != path);
                self.error(e);
            }
        }
        self.save_state();
    }

    fn load(&mut self, path: &Path, forced: Option<Encoding>) -> Result<Body, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}\n{e}", path.display()))?;
        if meta.len() >= MAX_FILE {
            return Err(format!("The file {} is too large for {NAME}.", path.display()));
        }
        if forced.is_none() {
            if let Some(v) = np_viewers::open(path) {
                return v.map(Body::View).map_err(|e| format!("{}\n{e}", path.display()));
            }
            if let Some(kind) = filekind::classify(&lossy(path), meta.len(), LARGE) {
                return Ok(Body::Gate(kind, meta.len()));
            }
        }
        self.load_text(path, forced)
    }

    fn load_text(&mut self, path: &Path, forced: Option<Encoding>) -> Result<Body, String> {
        let (mut t, enc) = read_text(path, forced)?;
        // Minified JSON opens formatted and does not count as changed: a save writes it that way.
        if self.settings.format_json && json::is_json(&lossy(path)) && json::is_one_line(&t) {
            if let Ok(f) = json::format(&t, json::eol_of(&t)) {
                if f != t {
                    t = f;
                    self.say("Formatted the minified JSON. Save keeps the new layout.");
                }
            }
        }
        Ok(Body::Text(Box::new(self.doc(&t, enc))))
    }

    /// A file that starts with .LOG gets the time at its end each time it opens.
    fn stamp_log(&mut self) {
        let time = self.host.time_date();
        if let Some(d) = self.text_mut().filter(|d| !d.read_only) {
            let t = d.editor.text();
            if text::is_log_file(&t) {
                d.editor.select(t.len()..t.len());
                d.editor.insert(&format!("\n{time}\n").encode_utf16().collect::<Vec<_>>());
            }
        }
    }

    /// Reads the file of a tab again, as text when it was text.
    pub(crate) fn reload(&mut self, i: usize, enc: Option<Encoding>) {
        let Some(path) = self.tabs[i].path.clone() else { return };
        let new = if self.tabs[i].text().is_some() { read_text(&path, enc) } else { self.load(&path, None).map(|b| { self.tabs[i].body = b; (Vec::new(), Encoding::Utf8) }) };
        match new {
            Ok((t, enc)) => {
                self.tabs[i].stamp = stamp(&path);
                if let Body::Text(d) = &mut self.tabs[i].body {
                    let (at, scroll) = (d.editor.position(), d.editor.scroll_fraction());
                    d.editor.set_text(&t);
                    d.editor.goto_line(at.0.min(d.editor.line_count()));
                    d.editor.set_scroll_fraction(scroll);
                    d.encoding = enc;
                }
                self.configure_tabs();
            }
            Err(e) => self.error(e),
        }
    }

    pub(crate) fn check_external_change(&mut self) {
        let t = self.tab();
        let (Some(path), Some(old)) = (t.path.clone(), t.stamp) else { return };
        let Some(new) = stamp(&path).filter(|n| *n != old) else { return };
        let (id, i, modified) = (t.id, self.current, t.modified());
        // One question for one change.
        self.tabs[i].stamp = Some(new);
        if !modified {
            let enc = self.tab().text().map(|d| d.encoding);
            self.reload(i, enc);
            self.say("Another program changed the file. This is the new text; Undo does not go back past it.");
            return;
        }
        let text = format!("{}\n\nAnother program changed this file, and you have changes that are not saved. Load it again and lose them?", path.display());
        self.dialog(NAME, text, vec![("Keep mine", Act::Nothing), ("Load it again", Act::Reload(id))]);
    }

    pub(crate) fn poll_tail(&mut self) {
        for t in &mut self.tabs {
            let (Some(path), Body::Text(d)) = (&t.path, &mut t.body) else { continue };
            let new = stamp(path);
            if !d.follow || d.editor.modified() || new.is_none() || new == t.stamp {
                continue;
            }
            let Ok((text, _)) = read_text(path, Some(d.encoding)) else { continue };
            t.stamp = new;
            let old = d.editor.text();
            if text.starts_with(&old) {
                d.editor.append(&text[old.len()..]);
                d.editor.mark_saved();
            } else {
                d.editor.set_text(&text);
                d.editor.select(text.len()..text.len());
            }
        }
    }

    // ------------------------------------------------------------ save

    /// False when it was cancelled or failed.
    pub(crate) fn save(&mut self, i: usize) -> bool {
        match (&self.tabs[i].path, &self.tabs[i].body) {
            (Some(p), Body::Text(d)) if !d.read_only => self.write(i, &p.clone(), d.encoding, false),
            (None, Body::Text(d)) if !d.read_only => self.save_as(i),
            _ => false,
        }
    }

    pub(crate) fn save_as(&mut self, i: usize) -> bool {
        let Body::Text(d) = &self.tabs[i].body else { return false };
        let enc = d.encoding;
        let name = self.tabs[i].path.as_ref().map_or("Untitled.txt".into(), |_| self.tabs[i].title());
        let dir = self.tabs[i].path.as_ref().and_then(|p| p.parent()).or(self.folder.root()).map(Path::to_path_buf);
        match self.host.save_file(dir.as_deref(), &name) {
            Some(p) => self.write(i, &p, enc, false),
            None => false,
        }
    }

    pub(crate) fn write(&mut self, i: usize, path: &Path, enc: Encoding, lossy_ok: bool) -> bool {
        let id = self.tabs[i].id;
        let Body::Text(d) = &mut self.tabs[i].body else { return false };
        let Ok(bytes) = encoding::encode(&d.editor.text(), enc, lossy_ok) else {
            let text = "This text has characters that are lost in an ANSI file. To keep them, cancel and choose UTF-8 in the status bar.";
            self.dialog(NAME, text, vec![("Cancel", Act::Nothing), ("Save anyway", Act::WriteLossy(id, path.into(), enc))]);
            return false;
        };
        if let Err(e) = write_file(path, &bytes) {
            self.error(format!("{}\n{e}", path.display()));
            return false;
        }
        if d.editor.modified() {
            self.tabs[i].saved = Some(self.now);
        }
        let Body::Text(d) = &mut self.tabs[i].body else { return false };
        d.editor.mark_saved();
        d.encoding = enc;
        if d.show != Show::Text {
            // Pictures and links count from the new folder.
            d.preview = None;
        }
        let t = &mut self.tabs[i];
        t.path = Some(path.into());
        t.stamp = stamp(path);
        self.add_recent(path);
        self.save_state();
        self.save_at = Some(self.now + Duration::from_millis(200));
        self.configure_tabs();
        self.follow_tab();
        if path.starts_with(&self.config) {
            self.reload_config();
        }
        true
    }

    /// `settings.toml` or `keys.toml`, made when it is not there.
    pub(crate) fn open_own_file(&mut self, keys: bool) {
        let p = self.config.join(if keys { "keys.toml" } else { "settings.toml" });
        if !p.exists() {
            let mut text = String::from("# Your settings. Saving this file changes the app at once.\n");
            if keys {
                text = "# Your keys. Take away the # of a line and change its keys.\n# An empty value takes the keys away. Several keys: \"Ctrl+S F2\".\n".into();
                let mut section = "";
                for c in crate::commands::ALL {
                    let (s, name) = c.name().split_once('.').expect("section.name");
                    if s != section {
                        section = s;
                        text += &format!("\n[{s}]\n");
                    }
                    text += &format!("# {name} = \"{}\"\n", self.keys.text(*c));
                }
            }
            if let Err(e) = session::write_atomic(&p, text.as_bytes()) {
                return self.error(e.to_string());
            }
        }
        self.open_path(&p, None);
    }

    /// Open tabs follow a file or folder that was renamed.
    pub(crate) fn moved(&mut self, from: &Path, to: &Path) {
        let new = |p: &Path| p.strip_prefix(from).ok().map(|rest| if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
        for t in &mut self.tabs {
            if let Some(p) = t.path.as_deref().and_then(new) {
                t.path = Some(p);
            }
        }
        for p in self.state.recent.iter_mut().chain(&mut self.state.pins) {
            if let Some(n) = new(p) {
                *p = n;
            }
        }
        self.configure_tabs();
        self.save_state();
    }

    // ------------------------------------------------------------ close

    pub(crate) fn can_move(&self, i: usize) -> bool {
        self.tabs.len() > 1 && !matches!(self.tabs[i].body, Body::Settings)
    }

    /// Gives a tab its own window, with the text that is not saved. It stays here until that window has it.
    pub(crate) fn move_out(&mut self, id: u64, at: Option<(f32, f32)>) {
        if self.index(id).is_some_and(|i| self.can_move(i)) && !self.send_tab(id, |h, dir| h.move_out(dir, at)) {
            self.error("Couldn't move this tab to a new window. It is still here, with all its text.");
        }
    }

    /// Gives a tab to another window: the one it was dropped on, or the one used last. Without tabs this one closes.
    pub fn join_other(&mut self, id: u64, dropped: bool) {
        let Some(i) = self.index(id).filter(|&i| !matches!(self.tabs[i].body, Body::Settings)) else { return };
        let last = self.tabs.len() == 1;
        // Only then the other window can take the session: nothing is left in it.
        let session = last && self.session.is_some();
        self.select(i);
        if !self.send_tab(id, |h, dir| h.give(dir, dropped, session)) {
            return self.error("Couldn't move this tab to the other window. It is still here, with all its text.");
        }
        if last {
            self.host.window(WindowAct::Close);
        }
    }

    /// True once `to` gave it to another window. Then it is gone here.
    fn send_tab(&mut self, id: u64, to: impl FnOnce(&mut dyn Host, &Path) -> bool) -> bool {
        let Some(i) = self.index(id) else { return false };
        self.save_state();
        let dir = self.config.join("moving").join(format!("{}-{id}", std::process::id()));
        let kept = self.tabs[i].kept.take();
        let moved = std::fs::create_dir_all(&dir).is_ok() && self.write_tabs(&dir, Some(id)) && to(&mut *self.host, &dir);
        self.tabs[i].kept = kept;
        let _ = std::fs::remove_dir_all(&dir);
        if moved {
            self.drop_tab(i, false);
            // Or it would come back here too at the next start.
            self.save_session();
        }
        moved
    }

    /// The other side of `join_other`: one more tab in this window. False: the old one still has it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn add_tab(&mut self, dir: &Path) -> bool {
        self.tab_over = false;
        let Some(s) = session::load_manifest(dir) else { return false };
        let (mine, current, next) = (std::mem::take(&mut self.tabs), self.current, self.next_id);
        self.read_tabs(dir, &s);
        let new = std::mem::replace(&mut self.tabs, mine).pop();
        (self.current, self.next_id) = (current, next);
        let empty = !s.tabs.iter().any(|e| e.path.is_some() || e.has_buffer);
        if new.is_none() && !empty || std::fs::rename(dir.join("session.bin"), dir.join(TAKEN)).is_err() {
            return false;
        }
        self.close_menus();
        let Some(mut t) = new else {
            self.new_tab();
            return true;
        };
        if let Some(i) = t.path.as_ref().and_then(|p| self.tabs.iter().position(|o| o.path.as_ref() == Some(p))) {
            if !t.modified() {
                self.select(i);
                return true;
            }
            // The file is open here too. This text is not in it: it comes without a name.
            (t.path, t.stamp) = (None, None);
        }
        // Its text lies in the other window's folder.
        (t.id, t.kept) = (self.next_id, None);
        self.next_id += 1;
        if self.tabs.len() == 1 && self.tab().untouched() {
            self.tabs.clear();
        }
        self.tabs.push(t);
        self.current = self.tabs.len() - 1;
        self.configure_tabs();
        self.select(self.current);
        self.save_at = Some(self.now + Duration::from_millis(200));
        true
    }

    /// The window that had the session closed and left it empty: from now on this one keeps it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keep_session(&mut self, dir: PathBuf) {
        self.session = Some(dir);
        self.tabs.iter_mut().for_each(|t| t.kept = None);
        self.save_session();
    }

    /// The other side of `move_out`, in the new window. False: the old one still has the tab.
    pub fn take_tab(&mut self, dir: &Path) -> bool {
        let Some(s) = session::load_manifest(dir) else { return false };
        self.tabs.clear();
        self.read_tabs(dir, &s);
        if self.tabs.is_empty() {
            // An empty Untitled tab is not in the list; anything else that is missing could not be read.
            if s.tabs.iter().any(|e| e.path.is_some() || e.has_buffer) {
                return false;
            }
            self.new_tab();
        }
        self.follow_tab();
        std::fs::rename(dir.join("session.bin"), dir.join(TAKEN)).is_ok()
    }

    pub(crate) fn close_tab(&mut self, id: u64) {
        let Some(i) = self.index(id) else { return };
        if self.tabs.len() == 1 && !matches!(self.tab().body, Body::Settings) {
            return self.close_window();
        }
        if self.tabs[i].modified() && !self.discarded.contains(&id) {
            return self.ask_save(i, Act::CloseTab(id));
        }
        self.drop_tab(i, true);
    }

    fn drop_tab(&mut self, i: usize, keep: bool) {
        let t = self.tabs.remove(i);
        let id = t.id;
        if keep && !matches!(t.body, Body::Settings) && !t.unsupported() && !t.untouched() {
            let small = t.text().is_some_and(|d| d.editor.length() <= CLOSED_TEXT);
            if small || t.path.is_some() {
                self.closed.push(Closed { at: i, path: t.path.clone(), tab: small.then_some(t) });
                if self.closed.len() > CLOSED {
                    self.closed.remove(0);
                }
            }
        }
        if let Some(dir) = &self.session {
            session::remove_buffer(dir, id);
        }
        if self.tabs.is_empty() {
            self.new_tab();
        }
        let to = if self.current > i { self.current - 1 } else { self.current };
        self.select(to.min(self.tabs.len() - 1));
        self.save_at = Some(self.now + Duration::from_millis(200));
    }

    /// Brings back the tab that was closed last, with its text and Undo.
    pub(crate) fn reopen_tab(&mut self) {
        let Some(c) = self.closed.pop() else { return };
        let open = c.path.as_ref().and_then(|p| self.tabs.iter().position(|t| t.path.as_ref() == Some(p)));
        let Some(mut t) = c.tab else {
            return self.open_path(&c.path.expect("a tab without its text has a path"), None);
        };
        match open {
            Some(i) if !t.modified() => return self.select(i),
            // The file is open again. This one has text that is not in it: it comes back without a name.
            Some(_) => (t.path, t.stamp) = (None, None),
            None => {}
        }
        t.kept = None;
        self.discarded.remove(&t.id);
        if let Body::Text(d) = &mut t.body {
            d.editor.set_colors(self.theme.colors);
            d.editor.fonts_changed();
        }
        let old = (self.tabs.len() == 1 && self.tab().untouched()).then(|| self.tabs.remove(0));
        let i = if old.is_some() { 0 } else { c.at.min(self.tabs.len()) };
        self.tabs.insert(i, t);
        self.configure_tabs();
        self.select(i);
        self.save_at = Some(self.now + Duration::from_millis(200));
    }

    fn ask_save(&mut self, i: usize, then: Act) {
        self.select(i);
        let id = self.tabs[i].id;
        let name = short_name(&self.tabs[i].title());
        let folder = self.tabs[i].path.as_deref().and_then(Path::parent).map_or("A new text that has no file yet".into(), lossy);
        let then = Box::new(then);
        self.dialog_about(format!("Save changes to {name}?"), folder, "If you don't save, your changes are lost.", vec![("Save", Act::SaveThen(id, then.clone())), ("Don't save", Act::Discard(id, then)), ("Cancel", Act::Nothing)]);
    }

    /// With the session on, unsaved text stays for the next start and nothing is asked.
    pub fn close_window(&mut self) {
        if !self.keeps_session() {
            if let Some(i) = self.tabs.iter().position(|t| t.modified() && !self.discarded.contains(&t.id)) {
                return self.ask_save(i, Act::Run(crate::commands::Command::CloseWindow));
            }
        }
        if !self.save_session() {
            self.dialog(NAME, "Couldn't keep your unsaved text for the next start. Save it first.", vec![("OK", Act::Nothing)]);
            return;
        }
        self.host.window(WindowAct::Close);
    }

    // ------------------------------------------------------------ session

    /// Closing now loses text, unless the user is asked first.
    pub fn must_ask(&self) -> bool {
        !self.keeps_session() && self.tabs.iter().any(|t| t.modified() && !self.discarded.contains(&t.id))
    }

    fn keeps_session(&self) -> bool {
        self.settings.restore && self.session.is_some()
    }

    /// Writes the open tabs and the text that is in no file. False when that failed.
    pub fn save_session(&mut self) -> bool {
        self.save_state();
        let Some(dir) = self.session.clone().filter(|_| self.settings.restore) else { return true };
        self.write_tabs(&dir, None)
    }

    /// All tabs, or only this one.
    fn write_tabs(&mut self, dir: &Path, only: Option<u64>) -> bool {
        let mut ok = true;
        let mut tabs = Vec::new();
        let mut active = 0;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if matches!(t.body, Body::Settings) || only.is_some_and(|id| t.id != id) {
                continue;
            }
            if i == self.current {
                active = tabs.len();
            }
            let modified = t.modified();
            let mut e = TabEntry {
                buf_id: t.id,
                path: t.path.as_deref().map(lossy),
                has_buffer: false,
                modified,
                encoding: 4,
                sel_start: 0,
                sel_end: 0,
                first_visible_line: 0,
                zoom: t.zoom,
                preview_open: false,
                split_preview: false,
                disk_stamp: session::stamp_to_raw(t.stamp),
            };
            if let Body::Text(d) = &mut t.body {
                e.encoding = d.encoding.to_index() as u8;
                let s = d.editor.selection();
                (e.sel_start, e.sel_end) = (s.start as u32, s.end as u32);
                e.first_visible_line = (d.editor.scroll_fraction() * 1e6) as i32;
                e.preview_open = d.show != Show::Text;
                e.split_preview = d.show == Show::Split;
                if modified {
                    let rev = d.editor.revision();
                    if t.kept != Some(rev) {
                        let text = d.editor.text();
                        // A text of this size takes seconds to write each time.
                        let fits = text.len() <= session::MAX_BUFFER_CHARS;
                        if fits && session::save_buffer(dir, t.id, &text).is_ok() {
                            t.kept = Some(rev);
                        } else {
                            t.kept = None;
                            ok = false;
                        }
                    }
                    e.has_buffer = t.kept.is_some();
                } else if t.kept.take().is_some() {
                    session::remove_buffer(dir, t.id);
                }
            }
            tabs.push(e);
        }
        let s = Session { active_tab: active, next_buf_id: self.next_id, tabs };
        session::save_manifest(dir, &s).is_ok() && ok
    }

    pub(crate) fn restore_session(&mut self) {
        let Some(dir) = self.session.clone().filter(|_| self.settings.restore) else { return };
        let Some(s) = session::load_manifest(&dir) else { return };
        self.read_tabs(&dir, &s);
        let keep: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        session::cleanup_orphans(&dir, &keep);
    }

    fn read_tabs(&mut self, dir: &Path, s: &Session) {
        self.next_id = s.next_buf_id.max(1);
        let mut active = 0;
        for (i, e) in s.tabs.iter().enumerate() {
            let path = e.path.as_ref().map(PathBuf::from);
            let kept = e.has_buffer.then(|| session::load_buffer(dir, e.buf_id)).flatten();
            let enc = Encoding::from_index(e.encoding as u32).unwrap_or(Encoding::Utf8);
            let body = match (&kept, &path) {
                (Some(t), _) => {
                    let mut d = self.doc(t, enc);
                    d.editor.mark_unsaved();
                    Body::Text(Box::new(d))
                }
                // A file that is gone is left out; so is an empty Untitled tab.
                (None, Some(p)) => match self.load(p, None) {
                    Ok(Body::Text(_)) => match self.load_text(p, Some(enc)) {
                        Ok(b) => b,
                        Err(_) => continue,
                    },
                    Ok(b) => b,
                    Err(_) => continue,
                },
                (None, None) => continue,
            };
            let mut t = Tab { id: e.buf_id, stamp: path.as_deref().and_then(stamp), path, body, zoom: e.zoom.clamp(10, 500), editor_id: None, saved: None, kept: None };
            if let Body::Text(d) = &mut t.body {
                if kept.is_some() {
                    t.kept = Some(d.editor.revision());
                    // So a change while the app was closed is noticed.
                    t.stamp = session::stamp_from_raw(e.disk_stamp);
                }
                d.editor.select(e.sel_start as usize..e.sel_end as usize);
                // Negative: a line, from the classic app.
                let at = e.first_visible_line as f32;
                d.editor.set_scroll_fraction(if at < 0.0 { -at / d.editor.line_count() as f32 } else { at / 1e6 });
                d.show = match (e.preview_open, e.split_preview) {
                    (_, true) => Show::Split,
                    (true, _) => Show::Full,
                    _ => Show::Text,
                };
            }
            if i == s.active_tab {
                active = self.tabs.len();
            }
            self.tabs.push(t);
        }
        self.current = active.min(self.tabs.len().saturating_sub(1));
        if !std::mem::replace(&mut self.state.pages, true) {
            for i in 0..self.tabs.len() {
                self.show_page(i);
            }
            self.save_state();
        }
        self.message_clear();
        self.configure_tabs();
    }

    // ------------------------------------------------------------ in the tab

    /// A Markdown file that was just opened shows as the finished page. Not an empty one, which is there
    /// to be written, and not one that is being changed.
    fn show_page(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        if self.settings.markdown_preview && t.is_markdown() && !t.modified() {
            if let Body::Text(d) = &mut t.body {
                if d.show == Show::Text && d.editor.length() > 0 {
                    d.show = Show::Full;
                }
            }
        }
    }

    /// The tab shows the finished page and not its text.
    pub(crate) fn only_preview(&self) -> bool {
        self.tab().is_markdown() && self.tab().text().is_some_and(|d| d.show == Show::Full)
    }

    pub(crate) fn say_preview(&mut self) {
        let keys = self.keys.text(crate::commands::Command::Preview);
        let how = if keys.is_empty() { "Click Preview below".into() } else { format!("Press {keys}") };
        self.say(format!("This is the preview. {how} to edit the text."));
    }

    pub(crate) fn toggle_preview(&mut self, to: Show) {
        let i = self.current;
        if self.tab().is_markdown() {
            if let Some(d) = self.text_mut() {
                d.show = if d.show == to { Show::Text } else { to };
                self.focus_text = true;
            }
            return;
        }
        let Some(path) = self.tabs[i].path.clone() else { return };
        if self.tabs[i].modified() {
            return self.say("Save your changes first.");
        }
        let new = if self.tabs[i].text().is_some() { self.load(&path, None) } else { self.load_text(&path, None) };
        match new {
            Ok(b) => {
                self.tabs[i].body = b;
                self.focus_text = true;
                self.configure_tabs();
            }
            Err(e) => self.error(e),
        }
    }

    pub(crate) fn text_tab(&mut self, ui: &mut Ui, r: Rect) {
        const DELAY: Duration = Duration::from_millis(150);
        let now = self.now;
        let base = self.tab().path.as_deref().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
        let share = self.state.split;
        let query = (self.find.open && !self.find.query.text.is_empty()).then(|| self.find.query.clone());
        let markdown = self.tab().is_markdown();
        let t = &mut self.tabs[self.current];
        let Body::Text(d) = &mut t.body else { return };
        if !markdown {
            d.show = Show::Text;
        }
        let mut left = r;
        let mut right = None;
        if d.show == Show::Split {
            left = Rect { w: (r.w * share).floor(), ..r };
            right = Some(Rect::new(left.right() + 1.0, r.y, r.w - left.w - 1.0, r.h));
        } else if d.show == Show::Full {
            right = Some(r);
        }
        let mut changed = false;
        if d.show != Show::Full {
            const LABEL: &str = "Text editor";
            d.editor.highlight(query.as_ref());
            if std::mem::take(&mut self.focus_text) && ui.enabled {
                d.editor.focus(ui, LABEL);
                t.editor_id = ui.mem.focus;
            }
            changed = d.editor.frame(ui, left, LABEL);
        }
        let menu = d.show != Show::Full && ui.input.right && ui.mouse_in(left);
        let mut event = None;
        let mut typed = false;
        if let Some(p) = right {
            let rev = d.editor.revision();
            if d.preview.is_none() || rev != d.preview_rev {
                // Typing redraws the text at once and the preview in the next pause.
                let due = *d.preview_at.get_or_insert(now + DELAY);
                if d.preview.is_none() || now >= due {
                    let text = d.editor.text();
                    match &mut d.preview {
                        Some(m) => m.set_text(&text),
                        None => d.preview = Some(Markdown::new(&text, base)),
                    }
                    (d.preview_rev, d.preview_at) = (rev, None);
                } else {
                    ui.wake_in(due - now);
                }
            }
            let m = d.preview.as_mut().expect("preview");
            let at = d.editor.scroll_fraction();
            if d.show == Show::Split && at != d.scrolled {
                d.scrolled = at;
                m.set_scroll_fraction(at);
            }
            ui.begin("preview", suite_ui::accesskit::Role::Group, "Preview", p);
            if d.show == Show::Full && ui.enabled && std::mem::take(&mut self.focus_text) {
                // So the arrow keys scroll it at once.
                let id = ui.id("document");
                ui.set_focus(Some(id));
            }
            event = m.frame(ui, p);
            typed = d.show == Show::Full && ui.enabled && !ui.input.text.trim().is_empty();
            ui.end();
        }
        if d.show == Show::Split {
            let by = ui.splitter(Rect::new(left.right(), r.y, 1.0, r.h), "Width of the preview");
            if by != 0.0 {
                self.state.split = ((left.w + by) / r.w).clamp(0.2, 0.8);
                ui.out.again = true;
            }
        }
        if typed {
            ui.input.text.clear();
            self.say_preview();
            ui.out.again = true;
        }
        if changed {
            self.save_at = Some(now + Duration::from_secs(2));
        }
        // Ctrl and the wheel change the size of the text.
        if ui.input.mods.main() && ui.input.wheel.1 != 0.0 {
            let by = if ui.input.wheel.1 < 0.0 { 10 } else { -10 };
            ui.input.wheel = (0.0, 0.0);
            self.zoom(self.tab().zoom + by);
            ui.out.again = true;
        }
        self.view_event(event, ui);
        if menu {
            self.text_menu(ui);
        }
    }

    /// The right-click menu of the text.
    fn text_menu(&mut self, ui: &mut Ui) {
        use crate::commands::Command::*;
        let Some(d) = self.tab().text() else { return };
        let (none, fixed) = (d.editor.selection().is_empty(), d.read_only);
        let item = |c: crate::commands::Command, disabled, separate| (MenuItem { disabled, separate, ..MenuItem::new(c.label(), self.keys.text(c)) }, Act::Run(c));
        let mut items = self.corrections();
        let first = !items.is_empty();
        items.extend([
            item(Undo, fixed, first),
            item(Cut, none || fixed, true),
            item(Copy, none, false),
            item(Paste, fixed, false),
            item(Delete, none || fixed, false),
            item(SelectAll, false, true),
            item(Find, false, false),
        ]);
        self.menu("Text", ui.input.mouse, items);
        ui.out.again = true;
    }

    /// For the status bar: "12 words", or "3 of 12 words" while some are selected. Not for code.
    pub(crate) fn words(&mut self, ui: &mut Ui) -> Option<String> {
        const DELAY: Duration = Duration::from_millis(300);
        let now = self.now;
        if self.tab().is_code() {
            return None;
        }
        let d = self.text_mut()?;
        if d.editor.length() > WORDS_MAX {
            return None;
        }
        let rev = d.editor.revision();
        let w = &mut d.words;
        if w.rev != Some(rev) {
            // Typing goes first: the number follows in the next pause.
            let due = *w.due.get_or_insert(now + DELAY);
            if w.rev.is_none() || now >= due {
                *w = Words { rev: Some(rev), all: count_words(&d.editor.slice(0..d.editor.length())), ..Words::default() };
            } else {
                ui.wake_in(due - now);
            }
        }
        let sel = d.editor.selection();
        if w.sel.0 != sel {
            w.sel = (sel.clone(), count_words(&d.editor.slice(sel)));
        }
        Some(match (w.sel.1, w.all) {
            (0, 1) => "1 word".into(),
            (0, n) => format!("{n} words"),
            (s, n) => format!("{s} of {n} words"),
        })
    }

    pub(crate) fn gate(&mut self, ui: &mut Ui, r: Rect) {
        let Body::Gate(kind, len) = self.tab().body else { return };
        let Some(path) = self.tab().path.clone() else { return };
        let c = ui.theme.colors;
        let binary = kind != GateKind::Large;
        let name = self.tab().title();
        let (what, document) = filekind::describe(&name);
        let size = filekind::format_size(len);
        let (title, about, text) = match (binary, document) {
            (true, true) => ("Notepad can't show this file", format!("{what}, {size}"), "Open it in the app that is made for it."),
            (true, false) => ("Notepad can't show this file", format!("{what}, {size}"), "There is no readable text in it."),
            _ => ("This is a large file", size, "It can take a moment to open."),
        };
        #[derive(Clone, Copy)]
        enum Do {
            External,
            Reveal,
            Text,
            Hex,
        }
        // What helps most comes first; the raw contents are for the few who want them.
        let show = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" };
        let (main, quiet): (&[_], &[_]) = match (binary, document) {
            (true, true) => (&[("Open in another app", Do::External), (show, Do::Reveal)], &[("Show as text anyway", Do::Text), ("Show the bytes", Do::Hex)]),
            (true, false) => (&[(show, Do::Reveal)], &[("Show as text anyway", Do::Text), ("Show the bytes", Do::Hex)]),
            _ => (&[("Open file", Do::Text), (show, Do::Reveal)], &[]),
        };
        let mut b = r.center((r.w - 32.0).min(440.0), 268.0_f32.min(r.h));
        let line = |ui: &mut Ui, r: Rect, text: &str, style, color| {
            ui.text(r, text, style, color, 0.5);
            let id = ui.id(("line", text));
            ui.node(id, Role::Label, text, r, |n| n.set_value(text));
        };
        let icon = if what == "Program" { Icon::Program } else { Icon::File };
        let badge = b.take_top(56.0).center(56.0, 56.0);
        ui.fill(badge, 14.0, c.surface_2);
        ui.icon(badge, icon, 28.0, c.text_2);
        b.take_top(space::S16);
        line(ui, b.take_top(28.0), title, TITLE, c.text);
        line(ui, b.take_top(24.0), &name, BODY.weight(500), c.text);
        line(ui, b.take_top(20.0), &about, SMALL, c.text_3);
        b.take_top(space::S4);
        line(ui, b.take_top(24.0), text, BODY, c.text_2);
        b.take_top(space::S12);
        let mut picked = None;
        for (list, first) in [(main, Look::Primary), (quiet, Look::Quiet)] {
            let widths: Vec<f32> = list.iter().map(|l| ui.measure(l.0, BODY.weight(500), None).0 + space::S32).collect();
            let all = widths.iter().sum::<f32>() + space::S8 * widths.len().saturating_sub(1) as f32;
            let mut row = b.take_top(32.0).center(all, 32.0);
            b.take_top(space::S8);
            for (i, (label, act)) in list.iter().enumerate() {
                let look = if i == 0 || first == Look::Quiet { first } else { Look::Normal };
                if ui.button(row.take_left(widths[i]), label, look) {
                    picked = Some(*act);
                }
                row.take_left(space::S8);
            }
        }
        let i = self.current;
        let body = match picked {
            None => return,
            Some(Do::External) => return self.act(Act::External(lossy(&path)), ui),
            Some(Do::Reveal) => return self.act(Act::Reveal(path), ui),
            Some(Do::Text) => self.load_text(&path, None),
            Some(Do::Hex) => hex_dump(&path).map_err(|e| e.to_string()).map(|t| {
                let mut d = self.doc(&t.encode_utf16().collect::<Vec<_>>(), Encoding::Utf8);
                d.read_only = true;
                Body::Text(Box::new(d))
            }),
        };
        match body {
            Ok(b) => self.tabs[i].body = b,
            Err(e) => self.error(e),
        }
        self.focus_text = true;
        self.configure_tabs();
        ui.out.again = true;
    }

    pub(crate) fn format_json(&mut self) {
        let Some(d) = self.text_mut() else { return };
        let t = d.editor.text();
        let say = match json::format(&t, json::eol_of(&t)) {
            Ok(f) if f == t => "The JSON is already formatted.".into(),
            Ok(f) => {
                d.editor.replace_text(&f);
                return;
            }
            Err(json::Error::TooBig) => "The JSON is nested too deep to format.".into(),
            Err(json::Error::At(at)) => {
                d.editor.select(at..at);
                let (ln, col) = json::line_col(&t, at);
                format!("Not valid JSON at Ln {ln}, Col {col}.")
            }
        };
        self.say(say);
    }

    pub(crate) fn print(&mut self) {
        let title = self.tab().title();
        let Some(d) = self.tab().text() else { return };
        let text = String::from_utf16_lossy(&d.editor.text());
        let r = self.host.print(&title, &text, &self.settings.face.clone(), self.settings.size as f32, true);
        self.report(r.map(|_| ()));
    }
}

/// The first bytes of a file as numbers and letters.
fn hex_dump(p: &Path) -> std::io::Result<String> {
    use std::fmt::Write;
    use std::io::Read;
    let mut bytes = Vec::new();
    let f = std::fs::File::open(p)?;
    let total = f.metadata()?.len();
    f.take(HEX_MAX as u64).read_to_end(&mut bytes)?;
    let mut out = String::with_capacity(bytes.len() * 5);
    for (i, line) in bytes.chunks(16).enumerate() {
        let _ = write!(out, "{:08X} ", i * 16);
        for k in 0..16 {
            let gap = if k == 8 { " " } else { "" };
            let _ = match line.get(k) {
                Some(b) => write!(out, "{gap} {b:02X}"),
                None => write!(out, "{gap}   "),
            };
        }
        out.push_str("  |");
        out.extend(line.iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' }));
        out.push_str("|\n");
    }
    if total > bytes.len() as u64 {
        let _ = writeln!(out, "\n-- The first {} of {} --", filekind::format_size(bytes.len() as u64), filekind::format_size(total));
    }
    Ok(out)
}
