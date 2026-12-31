<div align="center">

<img src="docs/icon.png" width="96" alt="Notepad icon">

# Notepad

**A small, fast text editor for Windows 10 and 11: classic Notepad behaviour with tabs, themes and document previews.**
Light and dark themes you can edit. Single executable. No Copilot, no Bing, no sign-in, no telemetry.

[**Download**](https://github.com/devDocs404/Notepad/releases/latest) ·
[Features](#features) ·
[Architecture](#architecture) ·
[Installation](#download) ·
[Performance](#performance) ·
[Build from source](#build-from-source) ·
[Changelog](CHANGELOG.md)

![Notepad with a Python file, dark theme](docs/screenshots/dark.png)

</div>

## Overview

| Capability | Windows 10 Notepad | Windows 11 Notepad | Notepad |
|---|:---:|:---:|:---:|
| Classic Notepad behavior (encodings, `.LOG`, line endings) | ✓ | Partial | ✓ |
| Tabs | | ✓ | ✓ |
| Dark mode | | ✓ | ✓ |
| Theme files, applied as you save | | | ✓ |
| Command palette, own shortcuts | | | ✓ |
| Syntax highlighting | | | ✓ (config & code) |
| Markdown support | | Formatting toolbar | Live preview beside the text |
| Folder pane & Quick Open | | | ✓ (optional) |
| Copilot, Bing search, sign-in, telemetry | | ✓ | None |
| Footprint | Built-in | Store app | Single exe |

Since 0.18 this is a new app with its own interface. The classic app (up to 0.17) stays in the repository; its tabs, settings and recent files move over by themselves.

## Features

- **One window:** Files open as tabs in the window that is already open, and it comes to the front. `Ctrl+Shift+N` makes a second window.
- **One thin bar:** Tabs, the menu button and search share the title bar. The menu is one panel, and its last line explains the item you point at. A classic menu bar is one switch away.
- **Command palette:** `Ctrl+Shift+P` finds every command and every file of the open folder.
- **Themes:** Follows the system, or stays light or dark. *New theme file* makes a small text file; save it and the window changes at once. Accent colour, fonts, row height and the sides of the panes are settings too. A `suite/theme.toml` file can colour Shelf, Calculator, Clip and Notepad together.
- **Your own shortcuts:** Change any key in the Settings tab or in `keys.toml`.
- **Tabs and session restore:** Open tabs, unsaved text, cursor and scroll positions come back at the next start, also after a crash or a restart of Windows. Files on disk are only written when you save.
- **Files:** Open, Open folder, Open recent, Save, Save as, Save all, Print. Choose the encoding and line endings in the status bar.
- **Editing:** Multi-step Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), a find and replace bar with match count, whole words and regular expressions, Go to line, Time/Date (`F5`), Duplicate line (`Ctrl+D`), Format JSON (`Shift+Alt+F`), bracket pair highlighting (`()`, `[]`, `{}`), and indentation-aware `Tab` / `Shift+Tab`.
- **Automatic JSON formatting:** Minified `.json` files open pretty-printed with two-space indentation without marking the tab modified (a switch in Settings). `.jsonl` files remain line-delimited.
- **Syntax highlighting:** GitHub-inspired dark and light palettes for configuration, markup, and programming languages (a switch under *View*):
  - **Config & markup:** JSON (`.json`, `.jsonc`, `.json5`, `.jsonl`, `.ndjson`, `.geojson`, `.har`, `.webmanifest`, `.babelrc`, `.eslintrc`, `.jshintrc`, `.swcrc`), `.env` (`.env`, `.env.local`, `prod.env`…), INI (`.ini`, `.cfg`, `.conf`, `.inf`, `.editorconfig`, `.gitconfig`, `.npmrc`), TOML (`.toml`, `Cargo.lock`), Java `.properties`, YAML (`.yml`, `.yaml`), and XML / HTML (`.xml`, `.html`, `.htm`, `.csproj`, `.svg`, `.xaml`, `.config`, `.manifest`).
  - **Programming languages:** Python (`.py`, `.pyw`, `.pyi`), Rust (`.rs`), JavaScript & TypeScript (`.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`), C / C++ / C# / Java / Go (`.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.cs`, `.java`, `.go`), Shell & PowerShell (`.sh`, `.bash`, `.zsh`, `.ps1`, `.psm1`, `.psd1`), SQL (`.sql`), and CSS / SCSS (`.css`, `.scss`).


- **External changes & log tailing:** Open files detect external disk modifications on window activation and prompt to reload or keep local edits. *Tools › Follow new lines* keeps showing new lines of a log.
- **Status bar:** Shows the word count (also of a selection), line and column, zoom, line ends and encoding. Rest the mouse on a part to see what it does.
- **Encodings & line endings:** Full support for ANSI, UTF-8, UTF-8 with BOM, and UTF-16 LE/BE using Windows 10 Notepad's detection rules. Windows (CRLF), Unix (LF), and classic Mac (CR) line endings are preserved verbatim, including mixed endings within a single file.
- **`.LOG` journaling:** Files beginning with `.LOG` automatically append a timestamp on open.
- **Command line:** `Notepad [/A|/W] [file]`, `Notepad /P file` (print), or `Notepad C:\path\to\folder` (open directly in the folder pane).

### Markdown preview

A `.md` file opens as a formatted page; Settings can turn that off. `Ctrl+Shift+M` switches between the page and the text, `Ctrl+Alt+M` shows them side by side. It follows as you type and scroll, unsaved changes included.

![Markdown text with its preview beside it](docs/screenshots/markdown-preview.png)

- GitHub-style rendering in dark and light themes: headings, lists, task lists, blockquotes, tables, syntax-colored fenced code blocks, alerts (`> [!NOTE]`), footnotes, `:emoji:` shortcodes, and autolinks.
- YAML front matter renders as a structured table.
- Supports safe GitHub HTML elements including `<p align="center">`, `<img>`, collapsible `<details>`, `<kbd>`, `<sub>`, and `<sup>`.
- External links open in the default browser; relative `.md` links open in a new tab.
- Offline by design: local images render from disk, while remote image URLs display alt text without making network requests.

### Spelling and word suggestions

- Misspelled words get a wavy line, checked offline by Windows. Click one for corrections, *Add to dictionary* and *Ignore*. Code is not checked.
- While you type, words from the text and common English words are offered: `Tab` takes one, `Esc` closes the list.
- Both have a switch in the *Tools* menu and in Settings.

### Document & Media Preview

Common documents open in built-in read-only viewers. No browser engine is inside.

| Format | What you see |
|---|---|
| PDF | Pages, zoom, password question |
| CSV, TSV | A table, or the text (*View › Preview*) |
| Excel and OpenDocument (`.xlsx`, `.xls`, `.xlsb`, `.ods`) | Tables with sheet tabs |
| Word (`.docx`), RTF | Formatted text |
| Images (`.png`, `.jpg`, `.bmp`, `.gif`, `.webp`, `.ico`, `.tif`, `.svg`) | The picture, with zoom |
| ZIP | The list of files in it |

Files that Notepad can't show, such as programs and videos, are fainter in the folder pane (or hidden, a choice in Settings). Opening one offers another app or its folder. Very large files ask first.

### Folder pane

`Ctrl+B` shows the folder of the open file, or one that you choose with *File › Open folder*. Make, rename and delete files there; deleted ones go to the recycle bin.

![Folder pane beside a file](docs/screenshots/folder-pane.png)

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N`, `Ctrl+T` | New tab |
| `Ctrl+Shift+N` | New window (or drag a tab out of the strip; drop it on another window's tabs to put it back) |
| `Ctrl+Shift+T` | Reopen the tab you closed last, with its text |
| `Ctrl+W`, `Ctrl+F4`, middle-click tab | Close tab |
| `Ctrl+Shift+W` | Close window |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+O`, `Ctrl+R` | Open, open recent |
| `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+Alt+S` | Save, Save as, Save all |
| `Ctrl+P` | Print |
| `Ctrl+Shift+P` | Commands and files |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Find, Replace, Go to line |
| `F3` / `Shift+F3` | Find next / previous |
| `F5` | Time and date |
| `Ctrl+D` | Duplicate line |
| `Ctrl+.` | Correct the word at the cursor |
| `Shift+Alt+F` | Format JSON |
| `Alt+Z` | Word wrap (text and code files each remember their own) |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0`, `Ctrl+Wheel` | Zoom in / out / reset |
| `Ctrl+Shift+M`, `Ctrl+Alt+M` | Markdown preview, preview beside the text |
| `Ctrl+B`, `F11` | Folder pane, focus mode |
| `F10` or `Alt`, `Ctrl+,` | Menu, Settings |

![Light theme](docs/screenshots/light.png)

## Architecture

Notepad is written in Rust. It draws its own interface through a small shared layer (`crates/suite-ui`), so the same code runs on Windows, macOS and Linux, without Electron or a WebView.

Core behavior is specified in [docs/WIN10-NOTEPAD-SPEC.md](docs/WIN10-NOTEPAD-SPEC.md), derived from analyzing Windows 10 22H2 `notepad.exe` (10.0.19041.5856) with [Ghidra](https://ghidra-sre.org/) and [REA](https://github.com/morluto/rea). No Microsoft source or binary code is included.

Key compatibility details:
- **Encoding detection:** Checks BOMs first, applies `IsTextUnicode` with the classic <100-byte guard (preventing the "Bush hid the facts" false positive), validates strict UTF-8, and falls back to ANSI.
- **Exact line-ending fidelity:** Preserves CRLF, LF, and CR line endings—even when mixed—matching post-2018 Windows 10 Notepad.
- **Classic Notepad mechanics:** Reproduces `.LOG` timestamps, line endings, encodings and command line switches.

## Download

Download the latest binaries from [GitHub Releases](https://github.com/devDocs404/Notepad/releases/latest) (Windows 10 / 11, **x64** and **ARM64**):

- **Installer (recommended):** `Notepad-x.y.z-setup.exe` (x64) or `Notepad-x.y.z-arm64-setup.exe` (ARM64). Installs per-user without admin privileges (all-users mode also supported), registers file associations for *Open with* and *Default apps*, and adds Start menu and uninstall entries (without shadowing Windows' built-in `notepad.exe` in `App Paths`).
- **Portable:** `Notepad-x.y.z-portable.zip` (x64) or `Notepad-x.y.z-arm64-portable.zip` (ARM64). Extract anywhere and run `Notepad.exe`. Settings are in `%APPDATA%\devDocs404\Notepad\settings.toml`; `state.toml` beside it has recent files and the window size.
- **macOS and Linux:** early previews, the `Notepad-next-…` files. Tested automatically, not yet by hand on a real desktop.

Every release includes `SHA256SUMS.txt` for verification. Until code signing is active, Windows SmartScreen may prompt on first launch (*More info › Run anyway*).

## Make it your default

Windows requires users to confirm default app changes manually. After installing:

- **All text file types:** Open *Settings › Apps › Default apps*, search for **Notepad** (distinguished by its warm ochre notebook icon), and assign extensions (`.txt`, `.log`, `.ini`, `.md`, `.json`, `.jsonl`, `.csv`, etc.). The final installer page includes a shortcut to open this screen.
- **Single file type:** Right-click a file › *Open with › Choose another app* › select **Notepad** › **Always**.

The installer also offers an optional **Edit with Notepad** context menu entry for all files (under *Show more options* on Windows 11).

## Jump list and recent files

- **Taskbar:** Opened files appear under *Recent* when you right-click the taskbar button (subject to Windows' *Show recently opened items* setting). Pin them there.
- **Open recent** (`Ctrl+R`) lists the last 30 files.

## Updates and privacy

Notepad collects no telemetry and never transmits user data or file contents. Its only network capability is an optional update check:
- **Request:** A single HTTPS `GET` to GitHub's public Releases API (`api.github.com`) carrying only the app name and version.
- **Behavior:** Runs in the background on startup and shows a notice in the status bar only when a newer release is available. Nothing is ever downloaded or installed automatically.
- **Opt-out:** Switch off *Look for updates at the start* in Settings.

## Performance

Measured on Windows 11 (0.18.0, middle of 5 runs):

| | |
|---|---:|
| Start to first picture, empty window | 43 ms |
| Start to first picture, 5 MB text file | 75 ms |
| Memory, empty window | 7 MB |
| Program size | 4.4 MB |

## Known limits

- The Windows 11 snap menu does not open from the maximise button. `Win+Z` and `Win`+arrow keys do the same.
- Tables in Word files are shown after the text.
- *Page setup*, *Pin to jump list* and the import of Windows Notepad's pinned files, which the classic app had, are gone. The page margins are fixed.
- NUL characters in a file show as spaces and are saved as spaces.
- The preview shows no pictures from the internet, only their description.
- Spell check works on Windows only so far.
- Left out on purpose: formatting toolbar and Copilot.

## Build from source

Requires the Rust MSVC toolchain and Windows SDK (`rc.exe` for icon and version resources).

```sh
cargo run --release -p np-desktop -- file.txt
cargo test --locked            # unit, encoding, syntax, Markdown, and invariant tests
pwsh scripts/package.ps1       # dist\: installer, portable zip, SHA256SUMS.txt
```

`scripts/package.ps1` downloads a pinned, hash-verified portable copy of [Inno Setup](https://jrsoftware.org/isinfo.php) into `.tools\` on first run without modifying system installs. Pushing a `v*` tag triggers GitHub Actions to build and publish x64 and ARM64 installers, portable zips, and `SHA256SUMS.txt`.

### UI test suite

The new app is tested as a whole without a window: `cargo test -p np-desktop`. `tests/ui/` drives the classic app; see [tests/ui/README.md](tests/ui/README.md).

### Project layout

- `crates/np-desktop/`: the app. It uses `crates/np-editor/` (editor), `crates/np-viewers/` (documents), `crates/suite-ui/` (widgets) and `crates/suite-platform/` (dialogs, printing).
- `src/`: the classic Windows app, shipped up to 0.17. `src/main.rs`, `src/app/`: entry point, message loop, tabs, menus, painting, file I/O, find/replace, and folder pane integration.
- `src/chrome.rs`, `src/status.rs`, `src/content_dialog.rs`: Windows 11-style title bar, menu bar, status bar, and dialogs.
- `crates/np-core/`: everything that needs no window, for every system: text, encodings, undo, search, JSON, syntax colours, Markdown-to-RTF, sessions, fuzzy file matching, and the large-file text buffer.
- `crates/suite-theme/`: theme model, theme files and contrast checks.
- `src/preview.rs`: read-only RichEdit Markdown preview.
- `src/explorer.rs`: directory tree, background listing, and `ReadDirectoryChangesW` file watcher.
- `src/quick_open.rs`: fuzzy file switcher (`Ctrl+Shift+P`).
- `src/perf.rs`: allocation ratchets and the speed report.
- `src/theme.rs`, `src/print.rs`, `src/filedlg.rs`, `src/settings.rs`, `src/jumplist.rs`, `src/update.rs`: Win32 integration modules.
- `assets/`: application icon (`Notepad.ico`)
- `installer/Notepad.iss`: Inno Setup installer definition.
- `scripts/package.ps1`, `scripts/gen-manifests.ps1`: x64/ARM64 release packaging and Scoop/Winget manifest generation.
- `docs/WIN10-NOTEPAD-SPEC.md`: behavioral specification.
- `re/`: REA reverse-engineering scripts.
- `tests/ui/`, `tests/perf/`: automated UI and performance suites.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The only network request Notepad makes is an optional check against GitHub's public Releases API (`api.github.com`) for newer versions, which sends no personal data and can be switched off in Settings.

## Credits

- Thanks to Nikko Gonzales for [RE:Notepad](https://github.com/nikkoxgonzales/RENotepad) (MIT licensed), where this project started.
- [REA](https://github.com/morluto/rea) and [Ghidra](https://ghidra-sre.org/) for reverse-engineering analysis.
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) for Markdown parsing.
- [Inno Setup](https://jrsoftware.org/isinfo.php) for the Windows installer.
- Microsoft, for classic Windows Notepad. Notepad is an independent project, not affiliated with or endorsed by Microsoft. Windows and Notepad are trademarks of Microsoft Corporation.

## License

[MIT](LICENSE)
