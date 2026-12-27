//! Keys to commands, the way each system does it.

pub use suite_ui::{Key, Mods};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    RowStart,
    RowEnd,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Move { to: Move, extend: bool },
    /// Scroll by rows; the caret stays.
    Scroll(i32),
    SelectAll,
    Delete { back: bool, word: bool },
    DeleteToRowStart,
    Enter,
    Tab { outdent: bool },
    Cut,
    Copy,
    Paste,
    DuplicateLines,
    Undo,
    Redo,
}

/// The command for a key, or None: then its text is typed.
pub fn command(key: Key, m: Mods, mac: bool) -> Option<Cmd> {
    // Ctrl+Alt is AltGr on many keyboards, and types a character.
    if !mac && m.ctrl && m.alt || !mac && m.logo {
        return None;
    }
    let main = if mac { m.logo } else { m.ctrl };
    let word = if mac { m.alt } else { m.ctrl };
    let go = |to| Some(Cmd::Move { to, extend: m.shift });
    match key {
        Key::Left if mac && main => go(Move::RowStart),
        Key::Right if mac && main => go(Move::RowEnd),
        Key::Up if mac && main => go(Move::Start),
        Key::Down if mac && main => go(Move::End),
        Key::Left => go(if word { Move::WordLeft } else { Move::Left }),
        Key::Right => go(if word { Move::WordRight } else { Move::Right }),
        Key::Up if main => Some(Cmd::Scroll(-1)),
        Key::Down if main => Some(Cmd::Scroll(1)),
        Key::Up => go(Move::Up),
        Key::Down => go(Move::Down),
        Key::PageUp => go(Move::PageUp),
        Key::PageDown => go(Move::PageDown),
        Key::Home => go(if main || mac { Move::Start } else { Move::RowStart }),
        Key::End => go(if main || mac { Move::End } else { Move::RowEnd }),
        Key::Backspace if mac && main => Some(Cmd::DeleteToRowStart),
        Key::Backspace if m.alt && !mac => Some(Cmd::Undo),
        Key::Backspace => Some(Cmd::Delete { back: true, word }),
        Key::Delete if m.shift && !mac => Some(Cmd::Cut),
        Key::Delete => Some(Cmd::Delete { back: false, word }),
        Key::Insert if m.shift => Some(Cmd::Paste),
        Key::Insert if m.ctrl => Some(Cmd::Copy),
        Key::Enter if !m.ctrl && !m.alt && !m.logo => Some(Cmd::Enter),
        Key::Tab if !m.ctrl && !m.alt && !m.logo => Some(Cmd::Tab { outdent: m.shift }),
        Key::Letter(c) if main => match (c, m.shift) {
            ('a', false) => Some(Cmd::SelectAll),
            ('x', false) => Some(Cmd::Cut),
            ('c', false) => Some(Cmd::Copy),
            ('v', _) => Some(Cmd::Paste),
            ('d', false) => Some(Cmd::DuplicateLines),
            ('z', false) => Some(Cmd::Undo),
            ('z', true) => Some(Cmd::Redo),
            ('y', false) if !mac => Some(Cmd::Redo),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_own_keys() {
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        let logo = Mods { logo: true, ..Mods::default() };
        let alt = Mods { alt: true, ..Mods::default() };
        let go = |to| Some(Cmd::Move { to, extend: false });
        assert_eq!(command(Key::Left, ctrl, false), go(Move::WordLeft));
        assert_eq!(command(Key::Left, alt, true), go(Move::WordLeft));
        assert_eq!(command(Key::Left, logo, true), go(Move::RowStart));
        assert_eq!(command(Key::Letter('c'), ctrl, false), Some(Cmd::Copy));
        assert_eq!(command(Key::Letter('c'), logo, true), Some(Cmd::Copy));
        assert_eq!(command(Key::Letter('c'), ctrl, true), None);
        assert_eq!(command(Key::Letter('a'), Mods { alt: true, ..ctrl }, false), None, "AltGr types");
    }
}
