//! Notepad without windows. Nothing here opens a window or knows how the app
//! looks, so the same code serves Windows, macOS and Linux.
//! What differs between systems is in `sys`, and only there.

pub mod buffer;
pub mod encoding;
pub mod filekind;
pub mod frontmatter;
pub mod fuzzy;
pub mod highlight;
pub mod json;
pub mod lines;
pub mod markdown;
pub mod mdhtml;
pub mod session;
pub mod syntax;
mod sys;
pub mod text;
pub mod undo;
pub mod words;

#[cfg(test)]
mod invariants;
