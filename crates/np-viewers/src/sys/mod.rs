//! What comes from the system: `decode` for pictures, and `PdfFile` with its
//! `Painter`. One file for each system, all with the same functions.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "macos")))]
mod other;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(not(any(windows, target_os = "macos")))]
pub use other::*;
#[cfg(windows)]
pub use windows::*;

/// Why a PDF did not open.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub enum PdfError {
    /// It needs a password, or another one.
    Password,
    Other(String),
}
