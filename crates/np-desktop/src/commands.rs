//! Everything the app can do, by name. Menus, shortcuts and the palette all
//! use this table, and `keys.toml` changes its keys.

use suite_theme::conf::{self, Value};
use suite_ui::{Icon, Key, Mods};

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
    MoveTab "file.move_tab" "Move tab to a new window" "";
    ReopenTab "file.reopen_tab" "Reopen closed tab" "Mod+Shift+T";
    Open "file.open" "Open file..." "Mod+O";
    OpenFolder "file.open_folder" "Open folder..." "";
    Recent "file.recent" "Recent files..." "Mod+R";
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
    TimeDate "edit.time_date" "Insert time and date" "F5";
    Duplicate "edit.duplicate_line" "Duplicate line" "Mod+D";
    CorrectWord "edit.correct_word" "Correct the word" "Mod+.";
    FormatJson "edit.format_json" "Format JSON" "Shift+Alt+F";
    ZoomIn "view.zoom_in" "Zoom in" "Mod+= Mod++";
    ZoomOut "view.zoom_out" "Zoom out" "Mod+-";
    ZoomReset "view.zoom_reset" "Normal size" "Mod+0";
    Wrap "view.word_wrap" "Word wrap" "Alt+Z";
    LineNumbers "view.line_numbers" "Line numbers" "";
    Syntax "view.syntax_colors" "Color the code" "";
    StatusBar "view.status_bar" "Status bar" "";
    MenuBar "view.menu_bar" "Menu bar" "";
    FolderPane "view.folder_pane" "Folder pane" "Mod+B";
    FocusMode "view.focus_mode" "Focus mode" "F11";
    Reveal "view.reveal_file" "Show the file in the folder pane" "";
    Preview "view.preview" "Preview" "Mod+Shift+M";
    SplitPreview "view.split_preview" "Preview side by side" "Mod+Alt+M";
    Spelling "view.check_spelling" "Check spelling" "";
    SuggestWords "view.suggest_words" "Suggest words" "";
    FollowTail "view.follow_tail" "Follow new lines" "";
    NextTab "view.next_tab" "Next tab" "Mod+Tab";
    PreviousTab "view.previous_tab" "Previous tab" "Mod+Shift+Tab";
    Palette "view.palette" "Find a command or file..." "Mod+Shift+P";
    Menu "view.menu" "Menu" "F10";
    Settings "app.settings" "All settings" "Mod+,";
    DarkMode "app.toggle_dark" "Switch between light and dark" "";
    Theme "app.theme" "Choose a theme..." "";
    NewTheme "app.new_theme" "Make your own theme" "";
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

impl Command {
    /// What it does, for the line below the menus. Every command in `MENUS` has one.
    pub fn hint(self) -> &'static str {
        use Command::*;
        match self {
            New => "Starts an empty text in a new tab.",
            NewWindow => "Opens a second Notepad window.",
            MoveTab => "Gives this tab its own window. You can also drag the tab out.",
            ReopenTab => "Brings back the tab you closed last, with its text.",
            Open => "Picks one or more files. Each opens in its own tab.",
            OpenFolder => "Shows all files of a folder at the side.",
            Recent => "Lists the files you opened last.",
            Save => "Writes your changes to the file.",
            SaveAs => "Saves under another name or in another place.",
            SaveAll => "Saves every tab that has changes.",
            Print => "Prints this text.",
            CloseTab => "Closes this file. The others stay open.",
            CloseWindow => "Closes Notepad.",
            Undo => "Takes back your last change.",
            Redo => "Brings back what you undid.",
            Cut => "Moves the selected text to the clipboard.",
            Copy => "Copies the selected text to the clipboard.",
            Paste => "Puts in the text from the clipboard.",
            Delete => "Removes the selected text.",
            SelectAll => "Selects the whole text.",
            Find => "Searches in this text.",
            Replace => "Searches in this text and replaces what it finds.",
            Goto => "Jumps to a line by its number.",
            TimeDate => "Types the current time and date where the cursor is.",
            Duplicate => "Copies the current line below itself.",
            CorrectWord => "Shows corrections for the marked word at the cursor.",
            Spelling => "Marks misspelled words. Click one for corrections.",
            SuggestWords => "Offers words while you type. Tab takes one, Escape closes them.",
            FormatJson => "Lays out JSON data so that it is easy to read.",
            ZoomIn => "Makes the text larger. Ctrl and the mouse wheel do it too.",
            ZoomOut => "Makes the text smaller.",
            ZoomReset => "Sets the text back to 100%.",
            Wrap => "Breaks long lines at the window's edge. The file stays the same.",
            LineNumbers => "Shows a number beside each line.",
            Syntax => "Colors keywords, strings and comments in code files.",
            FolderPane => "Shows the files of the folder at the side.",
            FocusMode => "Hides everything but the text. F11 brings it back.",
            Preview => "Shows the finished page or table instead of the plain text.",
            SplitPreview => "Shows the plain text and the finished page together.",
            FollowTail => "Keeps showing what other programs add to this file. Good for logs.",
            Palette => "Type a few letters to find any command, or a file in the folder.",
            Settings => "Fonts, colors, layout, files and keyboard shortcuts.",
            Theme => "Picks the colors of the app.",
            DarkMode => "Changes between light and dark colors.",
            NewTheme => "Makes a color file that you can edit. The app follows as you save.",
            Updates => "Asks GitHub whether there is a newer version.",
            About => "Shows the version.",
            _ => "",
        }
    }
}

/// Menus and their commands. None: a line. Only what people look for: the palette has the rest.
pub const MENUS: &[(&str, Icon, &[Option<Command>])] = {
    use Command::*;
    &[
        ("File", Icon::File, &[Some(New), Some(NewWindow), Some(MoveTab), Some(ReopenTab), None, Some(Open), Some(OpenFolder), Some(Recent), None, Some(Save), Some(SaveAs), Some(SaveAll), None, Some(Print), None, Some(CloseTab), Some(CloseWindow)]),
        ("Edit", Icon::Pencil, &[Some(Undo), Some(Redo), None, Some(Cut), Some(Copy), Some(Paste), Some(Delete), Some(SelectAll), None, Some(Find), Some(Replace), Some(Goto)]),
        ("View", Icon::Eye, &[Some(FolderPane), Some(Preview), Some(SplitPreview), Some(FocusMode), None, Some(Wrap), Some(LineNumbers), Some(Syntax), None, Some(ZoomIn), Some(ZoomOut), Some(ZoomReset)]),
        ("Tools", Icon::Tools, &[Some(Palette), None, Some(Spelling), Some(CorrectWord), Some(SuggestWords), None, Some(TimeDate), Some(Duplicate), Some(FormatJson), None, Some(FollowTail)]),
        ("Settings", Icon::Settings, &[Some(Settings), None, Some(Theme), Some(DarkMode), Some(NewTheme), None, Some(Updates), Some(About)]),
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
    fn every_menu_item_is_explained_in_one_line() {
        for c in MENUS.iter().flat_map(|m| m.2).flatten() {
            assert!((10..=72).contains(&c.hint().len()), "{}: {}", c.name(), c.hint());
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
