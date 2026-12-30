//! The folder pane: a tree that reads only the folders that are open.

use crate::app::{Act, App, Prompt};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};
use suite_ui::accesskit::Role;
use suite_ui::{space, Icon, ListEvent, ListRow, MenuItem, Rect, Ui, SMALL};

/// Files shown in one folder. More would make the pane slow, and nobody looks there.
const MAX: usize = 5000;

struct Entry {
    path: PathBuf,
    name: String,
    depth: u32,
    dir: bool,
    /// Notepad has no way to show it.
    unsupported: bool,
}

#[derive(Default)]
pub struct Folder {
    root: Option<PathBuf>,
    open: HashSet<PathBuf>,
    rows: Vec<Entry>,
    selected: Option<PathBuf>,
    /// Bring this file into view in the next frame.
    show: bool,
    /// Its menu is open.
    menu: Option<PathBuf>,
    /// The open folders and when they changed last, to notice new files.
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
    look_at: Option<Instant>,
    looking: Option<Receiver<bool>>,
    /// How long the last reading took: a slow folder is read less often.
    took: Duration,
    pub hide_unsupported: bool,
}

/// By its name: a program, a video and the like. The folder pane shows it fainter and the palette leaves it out.
pub fn unsupported(name: &str) -> bool {
    np_core::filekind::is_known_binary_ext(name) && !np_viewers::shows(Path::new(name))
}

fn hidden(e: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if e.metadata().is_ok_and(|m| m.file_attributes() & 6 != 0) {
            return true;
        }
    }
    e.file_name().to_string_lossy().starts_with('.')
}

fn changed_at(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).and_then(|m| m.modified()).ok()
}

impl Folder {
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    fn set_root(&mut self, root: PathBuf, all: bool) {
        if self.root.as_ref() != Some(&root) {
            self.open.clear();
            self.root = Some(root);
            self.refresh(all);
        }
    }

    pub fn refresh(&mut self, all: bool) {
        let start = Instant::now();
        self.rows.clear();
        self.stamps.clear();
        if let Some(root) = self.root.clone() {
            self.read(&root, 0, all);
        }
        self.took = start.elapsed();
    }

    /// Looks now and then whether files came or went, on another thread: a network folder can be slow.
    /// Returns when to call it again.
    fn watch(&mut self, now: Instant, all: bool) -> Instant {
        const EVERY: Duration = Duration::from_secs(2);
        const ANSWER: Duration = Duration::from_millis(150);
        if let Some(rx) = &self.looking {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => return now + ANSWER,
                r => {
                    self.looking = None;
                    if r == Ok(true) {
                        self.refresh(all);
                    }
                    self.look_at = None;
                }
            }
        }
        let at = *self.look_at.get_or_insert(now + EVERY.max(self.took * 50));
        if now < at {
            return at;
        }
        let (tx, rx) = channel();
        let stamps = self.stamps.clone();
        std::thread::spawn(move || tx.send(stamps.iter().any(|(d, t)| changed_at(d) != *t)));
        self.looking = Some(rx);
        now + ANSWER
    }

    fn read(&mut self, dir: &Path, depth: u32, all: bool) {
        self.stamps.push((dir.into(), changed_at(dir)));
        let mut found: Vec<Entry> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| all || !hidden(e))
            .take(MAX)
            .map(|e| {
                let (name, dir) = (e.file_name().to_string_lossy().into_owned(), e.path().is_dir());
                Entry { unsupported: !dir && unsupported(&name), name, dir, path: e.path(), depth }
            })
            .filter(|e| !(self.hide_unsupported && e.unsupported))
            .collect();
        found.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
        for e in found {
            let into = (e.dir && self.open.contains(&e.path)).then(|| e.path.clone());
            self.rows.push(e);
            if let Some(d) = into {
                self.read(&d, depth + 1, all);
            }
        }
    }

    fn reveal(&mut self, file: &Path, all: bool) {
        let Some(root) = self.root.clone().filter(|r| file.starts_with(r)) else { return };
        let mut new = false;
        for d in file.ancestors().skip(1).take_while(|d| *d != root) {
            new |= self.open.insert(d.into());
        }
        // A file that was just made is not in the list yet.
        if new || !self.rows.iter().any(|e| e.path == file) {
            self.refresh(all);
        }
        self.selected = Some(file.into());
        self.show = true;
    }

    fn toggle(&mut self, dir: &Path, all: bool) {
        if !self.open.remove(dir) {
            self.open.insert(dir.into());
        }
        self.refresh(all);
    }
}

impl App {
    /// Opens a chosen folder: it stays while other files open.
    pub(crate) fn set_folder(&mut self, dir: PathBuf) {
        self.state.folder = Some(dir.clone());
        self.state.pane = true;
        self.folder.set_root(dir, self.settings.show_hidden);
        self.save_state();
    }

    /// The pane shows the folder of the open file, unless the user chose another one.
    pub(crate) fn follow_tab(&mut self) {
        let all = self.settings.show_hidden;
        let file = self.tabs.get(self.current).and_then(|t| t.path.clone());
        let chosen = self.state.folder.clone().filter(|d| d.is_dir());
        let inside = file.as_ref().zip(self.folder.root.as_ref()).is_some_and(|(f, r)| f.starts_with(r));
        if let Some(root) = chosen.or_else(|| file.as_deref().and_then(Path::parent).filter(|_| !inside).map(Path::to_path_buf)) {
            // The settings folder is not where the user works.
            if self.folder.root.is_none() || !root.starts_with(&self.config) {
                self.folder.set_root(root, all);
            }
        }
        if let Some(f) = file {
            self.folder.reveal(&f, all);
        }
    }

    pub(crate) fn folder_pane(&mut self, ui: &mut Ui, r: Rect) {
        let c = ui.theme.colors;
        let Some(root) = self.folder.root.clone() else { return };
        let next = self.folder.watch(self.now, self.settings.show_hidden);
        ui.wake_in(next.saturating_duration_since(self.now));
        if !self.asking() {
            self.folder.menu = None;
        }
        ui.fill(r, 0.0, c.bg);
        ui.begin("folder", Role::Navigation, "Folder pane", r);
        let mut list = r;
        let mut head = list.take_top(32.0);
        head.take_left(space::S12);
        let more = head.take_right(32.0).center(26.0, 26.0);
        let name = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        ui.label(head, &name, SMALL.weight(600), c.text_2);
        let at = (more.x, more.bottom() + 2.0);
        let mut target = None;
        if ui.icon_button(more, Icon::More, "Folder menu", false) {
            target = Some((root.clone(), true, at));
        }
        let list_id = ui.id(("list", "Files"));
        if ui.mem.focus != Some(list_id) {
            // The arrow keys can go elsewhere; without them it is always the open file.
            self.folder.selected = self.tab().path.clone();
        }
        let f = &self.folder;
        let selected = f.selected.as_ref().and_then(|s| f.rows.iter().position(|e| e.path == *s));
        if std::mem::take(&mut self.folder.show) {
            if let Some(i) = selected {
                let h = ui.mem.row_height();
                ui.scroll_to(list_id, i as f32 * h, h, list.h);
            }
        }
        let f = &self.folder;
        let event = ui.list(list, "Files", f.rows.len(), selected, false, |i| {
            let e = &f.rows[i];
            let open = f.open.contains(&e.path);
            ListRow { icon: Some(if !e.dir { Icon::File } else if open { Icon::FolderOpen } else { Icon::Folder }), label: e.name.clone(), depth: e.depth, open: e.dir.then_some(open), dim: e.unsupported, marked: f.menu.as_ref() == Some(&e.path), ..ListRow::default() }
        });
        let all = self.settings.show_hidden;
        match event {
            Some(ListEvent::Select(i) | ListEvent::Open(i)) => {
                let (path, dir) = (self.folder.rows[i].path.clone(), self.folder.rows[i].dir);
                // Arrow keys only move; a click or Enter opens.
                let by_mouse = ui.input.released || ui.input.pressed || ui.input.action.is_some();
                let enter = matches!(event, Some(ListEvent::Open(_))) && !by_mouse;
                let click = matches!(event, Some(ListEvent::Select(_))) && by_mouse;
                if !(dir && by_mouse) {
                    self.folder.selected = Some(path.clone());
                }
                if dir && (click || enter) {
                    self.folder.toggle(&path, all);
                } else if !dir && (click || enter) {
                    self.open_path(&path, None);
                }
            }
            Some(ListEvent::Menu(i)) => {
                let e = &self.folder.rows[i];
                target = Some((e.path.clone(), e.dir, ui.input.mouse));
                self.folder.menu = Some(e.path.clone());
            }
            None => {}
        }
        ui.end();
        if let Some((path, dir, at)) = target {
            let parent = if dir { path.clone() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
            let is_root = path == root;
            let item = |l: &str| MenuItem::new(l, "");
            let mut items = vec![(item("New file..."), Act::Ask(Prompt::NewFile(parent.clone()))), (item("New folder..."), Act::Ask(Prompt::NewFolder(parent)))];
            items.push((MenuItem { separate: true, ..item("Show in the file manager") }, Act::Reveal(path.clone())));
            items.push((item("Copy path"), Act::Copy(path.to_string_lossy().into_owned())));
            if is_root {
                items.push((MenuItem { separate: true, ..item("Open another folder...") }, Act::Run(crate::commands::Command::OpenFolder)));
                items.push((item("Close the pane"), Act::Run(crate::commands::Command::FolderPane)));
            } else {
                items.push((MenuItem { separate: true, ..item("Rename...") }, Act::Ask(Prompt::Rename(path.clone()))));
                items.push((item(if cfg!(windows) { "Move to the Recycle Bin" } else { "Move to the trash" }), Act::Trash(path)));
            }
            self.menu("Files", at, items);
        }
    }
}
