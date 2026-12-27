<div align="center">

<img src="docs/icon.png" width="96" alt="Notepad icon">

# Notepad

**A fast, native Win32 text editor for Windows 10 and 11 — classic Notepad behavior rebuilt in Rust with Windows 11 styling and native document previews.**
Light and dark themes you can edit. Single executable. No Copilot, no Bing, no sign-in, no telemetry.

[**Download**](https://github.com/devDocs404/Notepad/releases/latest) ·
[Features](#features) ·
[Architecture](#architecture) ·
[Installation](#download) ·
[Performance](#performance) ·
[Build from source](#build-from-source) ·
[Changelog](CHANGELOG.md)

![Notepad in dark mode](docs/screenshots/dark.png)

</div>

## Overview

| Capability | Windows 10 Notepad | Windows 11 Notepad | Notepad |
|---|:---:|:---:|:---:|
| Classic Notepad behavior (encodings, `.LOG`, line endings) | ✓ | Partial | ✓ |
| Tabs | | ✓ | ✓ |
| Dark mode | | ✓ | ✓ |
| Theme files, applied as you save | | | ✓ |
| Windows 11 native chrome | | ✓ | ✓ |
| Syntax highlighting | | | ✓ (config & code) |
| Markdown support | | Formatting toolbar | Read-only preview |
| Folder pane & Quick Open | | | ✓ (optional) |
| Copilot, Bing search, sign-in, telemetry | | ✓ | None |
| Footprint | Built-in | Store app | Single exe |

Notepad combines the predictable file handling and instant startup of classic Windows 10 Notepad with a native Windows 11 visual design and focused developer utilities.

## Features

- **Native Windows 11 UI:** Custom-drawn Win32/GDI title bar with tabs, flat File / Edit / View menu bar, settings gear, status bar, 16 px editor margins, auto-hiding scrollbars, and Windows 11-style dialogs.
- **Themes:** Follows Windows light or dark, or stays on one. *Settings › Theme › New theme from this one* makes a small text file; save it and every open window changes at once. Themes are `.toml` files in `%APPDATA%\devDocs404\Notepad\themes`, easy to copy to another PC.
- **Tabs & Session Restore:** Unsaved tabs display a modified indicator dot; opening an already-open file switches directly to its tab. With *Settings › Restore previous session* enabled (on by default), open tabs, untitled scratch buffers, unsaved edits, cursor positions, and scroll positions are saved automatically (including background crash-recovery snapshots) and restored on reopen without overwriting files on disk.
- **File operations:** New tab, New window, Open, Open folder, Quick Open (`Ctrl+Shift+P`), Recent files, Save, Save as (with encoding picker), Save all, Page setup, Print, Close tab, and Close window.
- **Editing:** Multi-step Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), Find, Find next/previous, Replace, Go to line, Time/Date (`F5`), Duplicate line (`Ctrl+D`), Format JSON (`Shift+Alt+F`), bracket pair highlighting (`()`, `[]`, `{}`), and indentation-aware `Tab` / `Shift+Tab`.
- **Automatic JSON formatting:** Minified `.json` files open pretty-printed with two-space indentation without marking the tab modified (toggleable under *Settings › Format minified JSON files on open*). `.jsonl` files remain line-delimited.
- **Syntax highlighting:** GitHub-inspired dark and light palettes for configuration, markup, and programming languages (toggleable under *View › Syntax colors*):
  - **Config & markup:** JSON (`.json`, `.jsonc`, `.json5`, `.jsonl`, `.ndjson`, `.geojson`, `.har`, `.webmanifest`, `.babelrc`, `.eslintrc`, `.jshintrc`, `.swcrc`), `.env` (`.env`, `.env.local`, `prod.env`…), INI (`.ini`, `.cfg`, `.conf`, `.inf`, `.editorconfig`, `.gitconfig`, `.npmrc`), TOML (`.toml`, `Cargo.lock`), Java `.properties`, YAML (`.yml`, `.yaml`), and XML / HTML (`.xml`, `.html`, `.htm`, `.csproj`, `.svg`, `.xaml`, `.config`, `.manifest`).
  - **Programming languages:** Python (`.py`, `.pyw`, `.pyi`), Rust (`.rs`), JavaScript & TypeScript (`.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`), C / C++ / C# / Java / Go (`.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.cs`, `.java`, `.go`), Shell & PowerShell (`.sh`, `.bash`, `.zsh`, `.ps1`, `.psm1`, `.psd1`), SQL (`.sql`), and CSS / SCSS (`.css`, `.scss`).

  Only visible lines are lexed and spans are cached per document revision (zero heap allocations on cache hits), keeping scrolling and repaints responsive on multi-megabyte files. Code blocks in Markdown preview use the same palette.
- **External changes & log tailing:** Open files detect external disk modifications on window activation and prompt to reload or keep local edits. *View › Follow tail* polls and streams appended log lines every 500 ms.
- **Status bar:** Displays cursor line/column, character count (with selection counts), zoom level, line-ending format, and text encoding.
- **Encodings & line endings:** Full support for ANSI, UTF-8, UTF-8 with BOM, and UTF-16 LE/BE using Windows 10 Notepad's detection rules. Windows (CRLF), Unix (LF), and classic Mac (CR) line endings are preserved verbatim, including mixed endings within a single file.
- **`.LOG` journaling:** Files beginning with `.LOG` automatically append a timestamp on open.
- **Command line:** `Notepad [/A|/W] [file]`, `Notepad /P file` (print to default printer), or `Notepad C:\path\to\folder` (open directly in the folder pane).

### Markdown preview

A *Preview* button (`Ctrl+Shift+M`) and a compact **Split** toggle (`Ctrl+Alt+M`, *View › Markdown split preview*) appear in the menu bar for `.md` files, rendering the current buffer—including unsaved edits—as read-only formatted output. In full preview, press *Edit* or `Esc` to return to the editor; in split view, the preview updates live as you type with proportional Editor → Preview scroll sync and a draggable 50/50 center divider (double-click to reset).

| Source | Preview |
|---|---|
| ![Markdown source](docs/screenshots/markdown-source.png) | ![Markdown preview](docs/screenshots/markdown-preview.png) |

- GitHub-style rendering in dark and light themes: headings, lists, task lists, blockquotes, tables, syntax-colored fenced code blocks, alerts (`> [!NOTE]`), footnotes, `:emoji:` shortcodes, and autolinks.
- YAML front matter renders as a structured table.
- Supports safe GitHub HTML elements including `<p align="center">`, `<img>`, collapsible `<details>`, `<kbd>`, `<sub>`, and `<sup>`.
- External links open in the default browser; relative `.md` links open in a new tab.
- Offline by design: local images render from disk, while remote image URLs display alt text without making network requests.

### Document & Media Preview

Notepad opens common documents, tables, images, and archives directly in native read-only viewers—with zero Electron, WebView2, or external PDF runtime bloat—while preserving instant raw-source toggling where applicable.

| Format | Mode | Raw Toggle | Native Engine |
|---|---|---|---|
| **Markdown** (`.md`) | Editable + Read-Only Preview | Preview ↔ Edit (`Ctrl+Shift+M`) | `pulldown-cmark` → RichEdit |
| **PDF** (`.pdf`) | Read-Only Preview | — | `Windows.Data.Pdf` + Direct2D COM (`IPdfRendererNative`) |
| **CSV / TSV** (`.csv`, `.tsv`) | Read-Only Table + Editable Raw | Table ↔ Raw text | Virtual `SysListView32` (`LVS_OWNERDATA`) |
| **RTF** (`.rtf`) | Read-Only Preview + Editable Raw | Preview ↔ Raw text | Native RichEdit (`EM_STREAMIN` / `SF_RTF`) |
| **Images** (`.png`, `.jpg`, `.bmp`, `.gif`, `.webp`, `.ico`, `.tif`) | Read-Only Viewer | View image ↔ View hex | Windows Imaging Component (WIC) |
| **SVG** (`.svg`, `.svgz`) | Read-Only Vector + Editable XML | View image ↔ View code | Direct2D (`ID2D1DeviceContext5::CreateSvgDocument`) |
| **Spreadsheets** (`.xlsx`, `.xls`, `.xlsb`, `.ods`) | Read-Only Multi-Sheet Table | — | Pure-Rust `calamine` → virtual `SysListView32` + sheet bar |
| **Word** (`.docx`) | Read-Only Formatted Preview | — | Pure-Rust `docx-lite` → RichEdit |
| **ZIP Archives** (`.zip`) | Read-Only Entry Listing | — | Pure-Rust `zip` → virtual `SysListView32` |

- **PDF viewer:** Smooth vertical page scrolling, crisp Direct2D vector zoom (>400% via viewport-clipped rendering), Fit width (`Ctrl+0` / `W`) and Fit page (`F` / `P`), password prompt for encrypted PDFs, and `Page X of Y` in the status bar.
- **Virtual table viewer:** Auto-detects delimiters (`,`, `;`, tab), right-aligns numeric columns, opens 100k+ row CSV/TSV files instantaneously, and includes a compact themed bottom sheet-switcher bar for multi-sheet spreadsheets.
- **Binary & large file gate:** Unrecognized binary files and multi-megabyte text files open with a non-blocking confirmation card offering read-only text or instant hex preview.

### Folder pane & Quick Open

An optional left-hand directory tree (`Ctrl+B` to toggle, `Ctrl+Shift+E` to focus, *File › Open folder*, or *View › Folder pane*) paired with a fuzzy file switcher (`Ctrl+Shift+P`).

![Folder pane alongside a Markdown file](docs/screenshots/folder-pane.png)

- **Custom 28 px sidebar header:** Shows the active root folder name with quick-action buttons for *New file*, *New folder*, *Collapse all*, and the folder menu.
- **Single-click navigation:** Single-click (or press `Enter`) to open files in a tab and expand or collapse folders; the active file is highlighted in bold and tracks tab switches.
- **Prompt-first creation:** *New file* and *New folder* prompt with live filename validation before touching disk, opening newly created files immediately.
- Automatically follows the folder of opened files unless a root directory was explicitly pinned via *File › Open folder*, command line, or *Set as root*.
- Lazy-loaded subdirectories with live filesystem watching (`ReadDirectoryChangesW`). Hidden items remain hidden unless enabled via *Show hidden items*.
- Context menu actions: Open in new window, Reveal in File Explorer, Copy path, New file, New folder, Rename (`F2`), and Delete to Recycle Bin (`Del`). Open tabs update automatically on rename and stay open as modified if deleted on disk.
- Supports drag-and-drop onto the editor, resizable splitter, and persistent pane state across sessions.

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N`, `Ctrl+T` | New tab |
| `Ctrl+Shift+N` | New window |
| `Ctrl+W`, `Ctrl+F4`, middle-click tab | Close tab |
| `Ctrl+Shift+W` | Close window |
| `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Ctrl+PgDn` / `Ctrl+PgUp` | Next / previous tab |
| `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+P` | Open, Save, Save as, Print |
| `Ctrl+Shift+P` | Quick Open file in active folder |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Find, Replace, Go to |
| `F3` / `Shift+F3` | Find next / previous |
| `F5` | Insert time and date |
| `Ctrl+D` | Duplicate line |
| `Shift+Alt+F` | Format JSON |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0`, `Ctrl+Wheel` | Zoom in / out / reset |
| `Ctrl+Shift+M` | Toggle Markdown preview |
| `Ctrl+Alt+M` | Toggle Markdown split preview |
| `Ctrl+Shift+E` | Toggle / focus folder pane |
| `F2`, `Del`, `F5` (folder pane) | Rename, Delete, Refresh |

| Light mode | Windows 11 dialogs |
|---|---|
| ![Light mode](docs/screenshots/light.png) | ![Save prompt](docs/screenshots/save-prompt.png) |

## Architecture

Notepad is a clean-room Rust implementation built directly on Win32 and GDI (`windows-sys`) with no Electron, WebView, or XAML runtime overhead.

Core behavior is specified in [docs/WIN10-NOTEPAD-SPEC.md](docs/WIN10-NOTEPAD-SPEC.md), derived from analyzing Windows 10 22H2 `notepad.exe` (10.0.19041.5856) with [Ghidra](https://ghidra-sre.org/) and [REA](https://github.com/morluto/rea). No Microsoft source or binary code is included.

Key compatibility details:
- **Encoding detection:** Checks BOMs first, applies `IsTextUnicode` with the classic <100-byte guard (preventing the "Bush hid the facts" false positive), validates strict UTF-8, and falls back to ANSI.
- **Exact line-ending fidelity:** Preserves CRLF, LF, and CR line endings—even when mixed—matching post-2018 Windows 10 Notepad.
- **Classic Notepad mechanics:** Reproduces `.LOG` timestamps, Find/Replace/Go To edge cases, word wrap, zoom scaling, and printing behavior.
- **Native UI layer:** Custom-rendered title bar tabs, menu bar, status bar, and dialogs on top of standard Win32 `EDIT` controls (and `Msftedit.dll` RichEdit for Markdown preview), compiling to a single standalone executable.

## Download

Download the latest binaries from [GitHub Releases](https://github.com/devDocs404/Notepad/releases/latest) (Windows 10 / 11, **x64** and **ARM64**):

- **Installer (recommended):** `Notepad-x.y.z-setup.exe` (x64) or `Notepad-x.y.z-arm64-setup.exe` (ARM64). Installs per-user without admin privileges (all-users mode also supported), registers file associations for *Open with* and *Default apps*, and adds Start menu and uninstall entries (without shadowing Windows' built-in `notepad.exe` in `App Paths`).
- **Portable:** `Notepad-x.y.z-portable.zip` (x64) or `Notepad-x.y.z-arm64-portable.zip` (ARM64). Extract anywhere and run `Notepad.exe`. Settings are in `%APPDATA%\devDocs404\Notepad\settings.toml`; window position, folders and recent files are in `HKCU\Software\devDocs404\Notepad`.

Every release includes `SHA256SUMS.txt` for verification. Until code signing is active, Windows SmartScreen may prompt on first launch (*More info › Run anyway*).

## Make it your default

Windows requires users to confirm default app changes manually. After installing:

- **All text file types:** Open *Settings › Apps › Default apps*, search for **Notepad** (distinguished by its warm ochre notebook icon), and assign extensions (`.txt`, `.log`, `.ini`, `.md`, `.json`, `.jsonl`, `.csv`, etc.). The final installer page includes a shortcut to open this screen.
- **Single file type:** Right-click a file › *Open with › Choose another app* › select **Notepad** › **Always**.

The installer also offers an optional **Edit with Notepad** context menu entry for all files (under *Show more options* on Windows 11).

## Jump list and recent files

- **Import Notepad pins:** Existing taskbar jump-list pins from Windows 11 (or Windows 10) Notepad can be imported during first install or anytime via *Settings › Import pinned files from Notepad*. Windows Notepad's own pins are only read, never modified; missing targets are skipped and reported.
- **Taskbar jump list:** Opened files appear under *Recent* (subject to Windows' *Show recently opened items* setting) and can be pinned permanently via *File › Pin to jump list*.
- **Recent files menu:** *File › Recent files* tracks the last 10 opened or saved files and seeds once on first run from Windows Notepad's existing recent list.

## Updates and privacy

Notepad collects no telemetry and never transmits user data or file contents. Its only network capability is an optional update check:
- **Request:** A single HTTPS `GET` to GitHub's public Releases API (`api.github.com`) carrying only the app name and version.
- **Behavior:** Runs in the background on startup and displays a passive status-bar notice only when a newer release is available. Nothing is ever downloaded or installed automatically.
- **Opt-out:** Disable anytime via *Settings › Check for updates at startup*.

## Performance

End-to-end timings measured with `tests/perf/journeys.ps1` on Windows 11 (release build, median of 5 runs, hidden window):

| Operation | 0.7.1 | 0.7.2 | Improvement |
|---|---:|---:|---:|
| Cold start (empty) to ready | 44.1 ms | 39.6 ms | 1.11× |
| Cold start with 5 MB text file | 107.4 ms | 71.9 ms | 1.49× |
| Markdown preview with 3 MB image | 76.9 ms | 29.4 ms | 2.6× |
| Markdown preview of 200 KB README | 174.0 ms | 176.6 ms | Same |
| Keystroke latency in 5 MB file | 1.72 ms | 1.78 ms | Same |
| Tab switch | 3.35 ms | 3.38 ms | Same |

Hot-path microbenchmarks (`cargo test --release perf_report -- --ignored --nocapture --test-threads=1`):

| Hot path | Time | Allocations |
|---|---:|---:|
| `syntax_py_500k_full` (lex 500 KB `.py` end-to-end) | 5.89 ms | 15 |
| `syntax_py_500k_viewport` (lex 50 visible lines in 500 KB `.py`) | 0.07 ms | 8 |
| `syntax_py_500k_cached` (cached viewport repaint hit) | 0.00 ms | 0 |
| `quick_open_filter_4000` (fuzzy-rank 4,000 folder paths) | 0.55 ms | 5 |
| `detect_5mb` / `decode_5mb` (UTF-8 detect + decode) | 0.30 ms / 5.33 ms | 0 / 1 |

Steady-state syntax repaints reuse scratch buffers and the viewport span cache with zero heap allocations, guarded by allocation ratchets in `src/perf.rs` and deterministic property/invariant tests in `crates/np-core/src/invariants.rs`.

## Known limits

- **Find and Replace** use classic Windows 10 modeless dialogs rather than an inline bar.
- **Font & Open/Save dialogs** rely on standard Windows common dialogs (the Open/Save dialog follows the system theme; the Font dialog is partially dark-themed).
- **Page Setup** uses fixed headers and footers (filename / `Page N`).
- **Character count** may differ by the count of mixed line breaks in files with heterogeneous line endings.
- **NUL bytes:** Because the Win32 `EDIT` control terminates strings at NUL, NUL bytes are converted to spaces on open and saved as spaces.
- **Accessibility:** Screen readers announce custom dialog titles, while custom-drawn dialog buttons are not exposed via UIA; full keyboard navigation (`Tab`, arrows, `Enter`, `Esc`, `Alt+letter`) works throughout.
- **Windows 10** omits the 1 px top window border.
- **Jump list pin import** relies on Explorer's undocumented AutomaticDestinationList format; if a Windows update alters the format, import fails safely without affecting the editor. Portable builds may not display jump list entries unless file types are registered.
- **Markdown preview:** Remote images show alt text, blockquotes omit side bars, code-block shading wraps text only, very wide tables can overflow horizontally, and Find operates on editor text rather than the preview.
- **Syntax colors:** Selected text, lines over 65,535 characters, tabbed lines over 4,096 characters, and characters above `U+0300` render in the plain text color. High contrast mode and printing remain plain.
- **Folder pane:** Lists up to 2,000 items per directory. Folder junctions/symlinks do not expand inline (use *Set as root*), and folders are excluded from jump lists.
- **Intentionally omitted:** Formatting toolbar, Copilot, and spell check.

## Build from source

Requires the Rust MSVC toolchain and Windows SDK (`rc.exe` for icon and version resources).

```sh
cargo build --release          # target\release\Notepad.exe
cargo test --locked            # unit, encoding, syntax, Markdown, and invariant tests
pwsh scripts/package.ps1       # dist\: installer, portable zip, SHA256SUMS.txt
```

`scripts/package.ps1` downloads a pinned, hash-verified portable copy of [Inno Setup](https://jrsoftware.org/isinfo.php) into `.tools\` on first run without modifying system installs. Pushing a `v*` tag triggers GitHub Actions to build and publish x64 and ARM64 installers, portable zips, and `SHA256SUMS.txt`.

### UI test suite

`tests/ui/` exercises the compiled executable via Win32 messages without stealing focus. See [tests/ui/README.md](tests/ui/README.md).

```sh
pwsh tests/ui/smoke.ps1      # find/replace/go to, dialogs, layout, tabs, settings
pwsh tests/ui/menus.ps1      # menu bar keyboard navigation
pwsh tests/ui/syntax.ps1     # syntax colors (pixel verification)
pwsh tests/ui/preview.ps1    # Markdown preview
pwsh tests/ui/folderpane.ps1 # folder pane (tree, watcher, rename, delete)
pwsh tests/ui/recent.ps1     # File > Recent files
pwsh tests/ui/scrollbars.ps1 # scrollbar fitting under resize
pwsh tests/ui/repaint.ps1    # minimal repaint & flicker-free verification
pwsh tests/ui/update.ps1     # update check (requires network)
pwsh tests/ui/pins.ps1       # Notepad jump-list pin import
pwsh tests/ui/installer.ps1  # installer registration & uninstall
```

### Project layout

- `src/main.rs`, `src/app/`: entry point, message loop, tabs, menus, painting, file I/O, find/replace, and folder pane integration.
- `src/chrome.rs`, `src/status.rs`, `src/content_dialog.rs`: Windows 11-style title bar, menu bar, status bar, and dialogs.
- `crates/np-core/`: everything that needs no window, for every system: text, encodings, undo, search, JSON, syntax colours, Markdown-to-RTF, sessions, fuzzy file matching, and the large-file text buffer for the coming editor.
- `crates/np-desktop/`: the new app for Windows, macOS and Linux, not released yet. It uses `crates/np-editor/` (editor), `crates/np-viewers/` (documents), `crates/suite-ui/` (widgets) and `crates/suite-platform/` (dialogs, printing). Try it with `cargo run --release -p np-desktop`. It keeps its own settings and does not touch those of the current app.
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

![About Notepad](docs/screenshots/about.png)

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The only network request Notepad makes is an optional check against GitHub's public Releases API (`api.github.com`) for newer versions, which sends no personal data and can be disabled under *Settings › Check for updates at startup*.

## Credits

- Thanks to Nikko Gonzales for [RE:Notepad](https://github.com/nikkoxgonzales/RENotepad) (MIT licensed), where this project started.
- [REA](https://github.com/morluto/rea) and [Ghidra](https://ghidra-sre.org/) for reverse-engineering analysis.
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) for Markdown parsing.
- [Inno Setup](https://jrsoftware.org/isinfo.php) for the Windows installer.
- Microsoft, for classic Windows Notepad. Notepad is an independent project, not affiliated with or endorsed by Microsoft. Windows and Notepad are trademarks of Microsoft Corporation.

## License

[MIT](LICENSE)
