//! The four things a system does its own way: guessing UTF-16, the ANSI code
//! page, turning UTF-8 into UTF-16 fast, and searching.

#[cfg(all(windows, not(np_portable)))]
mod windows;
#[cfg(all(windows, not(np_portable)))]
pub use windows::*;

#[cfg(any(not(windows), np_portable))]
mod portable;
#[cfg(any(not(windows), np_portable))]
pub use portable::*;
