//! Everything the app can do, by name. Menus, shortcuts and the palette all
//! use this table, and `keys.toml` changes its keys.

use suite_theme::conf::{self, Value};
use suite_ui::{Key, Mods};

macro_rules! commands {
    ($($id:ident $name:literal $label:literal $keys:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Command { $($id),* }

        pub const ALL: &[Command] = &[$(Command::$id),*];

        impl Command {
            /// As in `keys.toml`: `[file]`, `save = "Ctrl+S"`.
            pub fn name(self) -> &'static str { match self { $(Command::$id => $name),* } }
            pub fn label(self) -> &'static str { match self { $(Command::$id => $label),* } }
            /// "Mod" is Command on a Mac and Ctrl elsewhere.
            fn default_keys(self) -> &'static str { match self { $(Command::$id => $keys),* } }
        }
    };
}

commands! {
    New "file.new" "New tab" "Mod+N Mod+T";
    NewWindow "file.new_window" "New window" "Mod+Shift+N";
    Open "file.open" "Open..." "Mod+O";
    OpenFolder "file.open_folder" "Open folder..." "";
    Recent "file.recent" "Open recent..." "Mod+R";
    Save "file.save" "Save" "Mod+S";
    SaveAs "file.save_as" "Save as..." "Mod+Shift+S";
    SaveAll "file.save_all" "Save all" "Mod+Alt+S";
    Print "file.print" "Print..." "Mod+P";
    CloseTab "file.close_tab" "Close tab" "Mod+W Mod+F4";
    CloseWindow "file.close_window" "Close window" "Mod+Shift+W";
    Undo "edit.undo" "Undo" "Mod+Z";
    Redo "edit.redo" "Redo" "Mod+Y Mod+Shift+Z";
    Cut "edit.cut" "Cut" "Mod+X";
    Copy "edit.copy" "Copy" "Mod+C";
    Paste "edit.paste" "Paste" "Mod+V";
    Delete "edit.delete" "Delete" "";
    SelectAll "edit.select_all" "Select all" "Mod+A";
    Find "edit.find" "Find..." "Mod+F";
    FindNext "edit.find_next" "Find next" "F3";
    FindPrevious "edit.find_previous" "Find previous" "Shift+F3";
    Replace "edit.replace" "Replace..." "Mod+H";
    Goto "edit.goto" "Go to line..." "Mod+G";
    TimeDate "edit.time_date" "Time and date" "F5";
    Duplicate "edit.duplicate_line" "Duplicate line" "Mod+D";
    FormatJson "edit.format_json" "Format JSON" "Shift+Alt+F";
    ZoomIn "view.zoom_in" "Zoom in" "Mod+= Mod++";
    ZoomOut "view.zoom_out" "Zoom out" "Mod+-";
    ZoomReset "view.zoom_reset" "Reset zoom" "Mod+0";
    Wrap "view.word_wrap" "Word wrap" "Alt+Z";
    LineNumbers "view.line_numbers" "Line numbers" "";
    Syntax "view.syntax_colors" "Syntax colors" "";
    StatusBar "view.status_bar" "Status bar" "";
    MenuBar "view.menu_bar" "Menu bar" "";
    FolderPane "view.folder_pane" "Folder pane" "Mod+B";
    FocusMode "view.focus_mode" "Focus mode" "F11";
    Reveal "view.reveal_file" "Show the file in the folder pane" "";
    Preview "view.preview" "Preview" "Mod+Shift+M";
    SplitPreview "view.split_preview" "Preview beside the text" "Mod+Alt+M";
    FollowTail "view.follow_tail" "Follow the end of the file" "";
    NextTab "view.next_tab" "Next tab" "Mod+Tab";
    PreviousTab "view.previous_tab" "Previous tab" "Mod+Shift+Tab";
    Palette "view.palette" "Commands and files..." "Mod+Shift+P";
    Menu "view.menu" "Menu" "F10";
    Settings "app.settings" "Settings" "Mod+,";
    DarkMode "app.toggle_dark" "Switch between light and dark" "";
    Theme "app.theme" "Choose a theme..." "";
    NewTheme "app.new_theme" "New theme file" "";
    ThemesFolder "app.themes_folder" "Open the themes folder" "";
    SettingsFile "app.settings_file" "Open settings.toml" "";
    KeysFile "app.keys_file" "Open keys.toml" "";
    Updates "app.check_updates" "Check for updates" "";
    About "app.about" "About Notepad" "";
}

impl Command {
    /// Acts on the text that has the focus: in a text field its keys belong to the field.
    pub fn is_edit(self) -> bool {
        use Command::*;
        matches!(self, Undo | Redo | Cut | Copy | Paste | Delete | SelectAll | TimeDate | Duplicate)
    }
}

/// Menus and their commands. None: a line.
pub const MENUS: &[(&str, &[Option<Command>])] = {
    use Command::*;
    &[
        ("File", &[Some(New), Some(NewWindow), None, Some(Open), Some(OpenFolder), Some(Recent), None, Some(Save), Some(SaveAs), Some(SaveAll), None, Some(Print), None, Some(CloseTab), Some(CloseWindow)]),
        (
            "Edit",
            &[
                Some(Undo), Some(Redo), None, Some(Cut), Some(Copy), Some(Paste), Some(Delete), Some(SelectAll), None, Some(Find), Some(FindNext), Some(FindPrevious), Some(Replace), Some(Goto), None, Some(TimeDate), Some(Duplicate),
                Some(FormatJson),
            ],
        ),
        (
            "View",
            &[
                Some(Palette), None, Some(ZoomIn), Some(ZoomOut), Some(ZoomReset), None, Some(Wrap), Some(LineNumbers), Some(Syntax), Some(StatusBar), Some(MenuBar), None, Some(FocusMode), Some(FolderPane), Some(Reveal), None, Some(Preview),
                Some(SplitPreview), Some(FollowTail),
            ],
        ),
        ("Settings", &[Some(Settings), Some(Theme), Some(DarkMode), Some(NewTheme), Some(ThemesFolder), None, Some(SettingsFile), Some(KeysFile), None, Some(Updates), Some(About)]),
    ]
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: Key,
    pub mods: Mods,
}

const MAC: bool = cfg!(target_os = "macos");

impl Shortcut {
    pub fn parse(s: &str) -> Option<Shortcut> {
        let mut mods = Mods::default();
        let mut rest = s.trim();
        while let Some((head, tail)) = rest.split_once('+').filter(|(h, t)| !h.is_empty() && !t.is_empty()) {
            match head.to_ascii_lowercase().as_str() {
                "mod" if MAC => mods.logo = true,
                "mod" | "ctrl" | "control" => mods.ctrl = true,
                "shift" => mods.shift = true,
                "alt" | "option" => mods.alt = true,
                "cmd" | "command" | "super" | "win" => mods.logo = true,
                _ => return None,
            }
            rest = tail;
        }
        let low = rest.to_lowercase();
        let named = NAMES.iter().find(|n| n.1.eq_ignore_ascii_case(rest)).map(|n| n.0);
        let f = || low.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)).map(Key::F);
        let one = || low.chars().next().filter(|_| low.chars().count() == 1).map(Key::Letter);
        Some(Shortcut { key: named.or_else(f).or_else(one)?, mods })
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for (on, name) in [(self.mods.ctrl, "Ctrl+"), (self.mods.alt, if MAC { "Option+" } else { "Alt+" }), (self.mods.shift, "Shift+"), (self.mods.logo, if MAC { "Cmd+" } else { "Win+" })] {
            if on {
                s += name;
            }
        }
        match self.key {
            Key::F(n) => s += &format!("F{n}"),
            Key::Letter(c) => s.extend(c.to_uppercase()),
            k => s += NAMES.iter().find(|n| n.0 == k).map_or("", |n| n.1),
        }
        s
    }
}

const NAMES: &[(Key, &str)] = &[
    (Key::Left, "Left"),
    (Key::Right, "Right"),
    (Key::Up, "Up"),
    (Key::Down, "Down"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PageUp, "PageUp"),
    (Key::PageDown, "PageDown"),
    (Key::Backspace, "Backspace"),
    (Key::Delete, "Delete"),
    (Key::Insert, "Insert"),
    (Key::Enter, "Enter"),
    (Key::Tab, "Tab"),
    (Key::Escape, "Escape"),
    (Key::Letter(' '), "Space"),
];

pub struct Keymap {
    keys: Vec<(Command, Shortcut)>,
    /// For the user: bad lines and keys used twice.
    pub problems: Vec<String>,
}

impl Keymap {
    /// The default keys, changed by the text of `keys.toml`. An empty value takes a key away.
    pub fn parse(text: &str) -> Keymap {
        let (entries, bad) = conf::parse(text);
        let mut problems: Vec<String> = bad.iter().map(|p| p.to_string()).collect();
        let mut own: Vec<(Command, Vec<Shortcut>)> = Vec::new();
        for e in &entries {
            let name = format!("{}.{}", e.section, e.key);
            let Some(&cmd) = ALL.iter().find(|c| c.name() == name) else {
                problems.push(format!("line {}: there is no command {name}", e.line));
                continue;
            };
            let Value::Str(v) = &e.value else {
                problems.push(format!("line {}: expected keys in quotes", e.line));
                continue;
            };
            own.retain(|o| o.0 != cmd);
            own.push((cmd, v.split_whitespace().filter_map(|k| Shortcut::parse(k).or_else(|| { problems.push(format!("line {}: {k} is not a key", e.line)); None })).collect()));
        }
        let mut keys: Vec<(Command, Shortcut)> = own.iter().flat_map(|(c, ks)| ks.iter().map(|k| (*c, *k))).collect();
        for (i, k) in keys.iter().enumerate() {
            if let Some(o) = keys[..i].iter().find(|o| o.1 == k.1) {
                problems.push(format!("{} is set for both {} and {}", k.1.text(), o.0.name(), k.0.name()));
            }
        }
        // The user's keys come first: a default that uses the same key loses it.
        for &c in ALL.iter().filter(|c| !own.iter().any(|o| o.0 == **c)) {
            for k in c.default_keys().split_whitespace().filter_map(Shortcut::parse) {
                if !keys.iter().any(|o| o.1 == k) {
                    keys.push((c, k));
                }
            }
        }
        Keymap { keys, problems }
    }

    pub fn command(&self, key: Key, mods: Mods) -> Option<Command> {
        self.keys.iter().find(|k| k.1 == Shortcut { key, mods }).map(|k| k.0)
    }

    /// The first key of a command, for menus. Empty without one.
    pub fn text(&self, c: Command) -> String {
        self.keys.iter().find(|k| k.0 == c).map_or(String::new(), |k| k.1.text())
    }

    /// `keys.toml` with this key for the command.
    pub fn set(file: &str, c: Command, key: Option<Shortcut>) -> String {
        let (section, name) = c.name().split_once('.').expect("section.name");
        conf::set(file, section, name, &Value::Str(key.map_or(String::new(), |k| k.text())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_are_all_good_and_used_once() {
        let m = Keymap::parse("");
        assert!(m.problems.is_empty());
        let wanted: usize = ALL.iter().map(|c| c.default_keys().split_whitespace().count()).sum();
        assert_eq!(m.keys.len(), wanted, "a default key does not parse or is used twice");
        for (_, k) in &m.keys {
            assert_eq!(Shortcut::parse(&k.text()), Some(*k));
        }
    }

    #[test]
    fn the_users_keys_win_and_problems_are_named() {
        let m = Keymap::parse("[file]\nsave = \"Mod+F\"\nopen = \"\"\nfoo = \"X\"\n[view]\nmenu = \"Mod+F Blah+Q\"\n");
        let main = Mods { ctrl: !MAC, logo: MAC, ..Mods::default() };
        assert_eq!(m.command(Key::Letter('f'), main), Some(Command::Save));
        assert_eq!(m.command(Key::Letter('s'), main), None);
        assert_eq!((m.text(Command::Open), m.text(Command::Find)), (String::new(), String::new()));
        assert_eq!(m.problems.len(), 3, "{:?}", m.problems);
        let file = Keymap::set("", Command::Save, Shortcut::parse("F2"));
        assert_eq!(Keymap::parse(&file).command(Key::F(2), Mods::default()), Some(Command::Save));
    }
}
