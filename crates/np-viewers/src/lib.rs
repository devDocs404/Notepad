//! Read-only views of documents, drawn with `suite-ui`, for every system.

mod archive;
mod bitmap;
mod docx;
mod grid;
mod image;
mod markdown;
mod mdtext;
mod pdf;
mod rich;
mod sys;
mod table;
#[cfg(test)]
mod tests;
mod util;

pub use archive::Archive;
pub use docx::Docx;
pub use image::Image;
pub use markdown::Markdown;
pub use pdf::Pdf;
pub use table::Table;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;
use suite_ui::{Rect, Ui, BODY};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Open this file in a tab (a link in a Markdown file, a file in a ZIP).
    Open(PathBuf),
    /// Open this address in the browser.
    Link(String),
    /// Something to tell the user.
    Message(String),
}

pub trait View {
    /// Draws into `r` and handles input there.
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event>;
    /// Parts of the status bar: name (for screen readers) and text, such as ("Page", "3 of 12").
    fn status(&self) -> Vec<(String, String)>;
}

/// Makes the view on the window's thread, from what a thread has read.
type Ready = Box<dyn FnOnce() -> Box<dyn View> + Send>;

/// Larger pictures and RTF files get the app's question for large files first.
const LARGE: u64 = 10 << 20;

/// The view for a file, by its name and first bytes. None: it is text for the editor.
pub fn open(path: &Path) -> Option<Result<Box<dyn View>, String>> {
    let load = loader(path)?;
    let (tx, rx) = channel();
    let p = path.to_path_buf();
    std::thread::spawn(move || tx.send(load(&p)));
    // Most files are ready before anyone could see the word "Loading".
    Some(match rx.recv_timeout(Duration::from_millis(150)) {
        Ok(r) => r.map(|make| make()),
        Err(RecvTimeoutError::Timeout) => Ok(Box::new(Loading { rx, view: None, error: None })),
        Err(RecvTimeoutError::Disconnected) => Err(BROKEN.into()),
    })
}

const BROKEN: &str = "The file is damaged.";

type Load = fn(&Path) -> Result<Ready, String>;

/// There is a view for files with this name's ending, unless the file is too large for it.
pub fn shows(path: &Path) -> bool {
    let ext = util::ext(path);
    matches!(ext.as_str(), "csv" | "tsv" | "xlsx" | "xls" | "xlsb" | "ods" | "xlsm" | "zip" | "docx" | "rtf" | "pdf") || sys::IMAGES.contains(&ext.as_str())
}

fn loader(path: &Path) -> Option<Load> {
    let small = || std::fs::metadata(path).is_ok_and(|m| m.len() < LARGE);
    Some(match util::ext(path).as_str() {
        "csv" | "tsv" => table::load_text,
        "xlsx" | "xls" | "xlsb" | "ods" | "xlsm" => table::load_sheets,
        "zip" => archive::load,
        "docx" => docx::load,
        "rtf" if small() => docx::load_rtf,
        "pdf" => pdf::load,
        e if sys::IMAGES.contains(&e) && small() => image::load,
        // No name to go by.
        "" => {
            use std::io::Read;
            let mut b = Vec::new();
            std::fs::File::open(path).ok()?.take(8).read_to_end(&mut b).ok()?;
            match &b[..] {
                [b'%', b'P', b'D', b'F', b'-', ..] => pdf::load,
                [0x89, b'P', b'N', b'G', ..] | [0xFF, 0xD8, 0xFF, ..] | [b'G', b'I', b'F', b'8', ..] if small() => image::load,
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// Stands in until a slow file has been read.
struct Loading {
    rx: Receiver<Result<Ready, String>>,
    view: Option<Box<dyn View>>,
    error: Option<String>,
}

impl View for Loading {
    fn frame(&mut self, ui: &mut Ui, r: Rect) -> Option<Event> {
        if self.view.is_none() && self.error.is_none() {
            match self.rx.try_recv() {
                Ok(Ok(make)) => self.view = Some(make()),
                Ok(Err(e)) => self.error = Some(e),
                Err(TryRecvError::Disconnected) => self.error = Some(BROKEN.into()),
                Err(TryRecvError::Empty) => ui.wake_in(Duration::from_millis(50)),
            }
        }
        if let Some(v) = &mut self.view {
            return v.frame(ui, r);
        }
        let c = ui.theme.colors;
        ui.fill(r, 0.0, c.editor_bg);
        util::note(ui, r, self.error.as_deref().unwrap_or("Loading…"), BODY);
        None
    }

    fn status(&self) -> Vec<(String, String)> {
        self.view.as_ref().map_or_else(Vec::new, |v| v.status())
    }
}
