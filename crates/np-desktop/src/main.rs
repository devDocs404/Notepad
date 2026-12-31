//! Notepad for Windows, macOS and Linux.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod commands;
mod files;
mod find;
mod folder;
mod settings;
mod settings_tab;
mod spell;
mod suggest;
mod takeover;
mod themes;
mod window;

#[cfg(test)]
mod tests;

fn main() {
    window::run();
}
