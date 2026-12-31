//! The text editor widget: `Editor::frame` runs and draws it in a `suite_ui::Ui`.
//! It opens no window and no file: the app around it does that.
//!
//! `doc` is the text with its selection and undo, `editor` is the widget, `find` is
//! the search in a text, `keys` says what a key does on each system.

pub mod doc;
mod editor;
mod find;
pub mod keys;

pub use editor::{Editor, Spelling};
pub use find::{Found, Query};
pub use keys::Cmd;
