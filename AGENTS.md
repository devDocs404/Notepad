# Notepad

Text editor and document viewer in Rust. Classic Notepad behaviour, own interface. The app is `crates/np-desktop`; `src/` is the classic Win32 app, not shipped since 0.18.

## Where things are
| Path | Holds |
|---|---|
| `src/main.rs`, `src/app/mod.rs` | Classic app: entry, main window, tabs, menus, commands (4,000+ lines) |
| `src/app/` | `files.rs`, `find.rs`, `folder.rs`, `paint.rs` |
| `src/chrome.rs`, `status.rs`, `gutter.rs` | Title bar, menu bar, status bar, line numbers |
| `src/content_dialog.rs`, `dialogs.rs`, `filedlg.rs` | Dialogs, Open/Save |
| `crates/np-core/` | Everything without windows, for all systems: `text`, `lines`, `encoding`, `json`, `undo`, `session`, `fuzzy` (Quick Open), `filekind` (binary check), `words` (words to spell-check and to suggest) |
| `crates/np-desktop/` | The app for Windows, macOS and Linux (built as `notepad-next`, shipped on Windows as `Notepad.exe`): `app` state and layout, `commands` commands, menus and keys, `files` tabs and saving, `folder`, `find`, `settings`, `settings_tab`, `spell` the checker's thread, `suggest` corrections and word suggestions, `window` the real window, `takeover` tabs and settings of the classic app and the preview, `tests` whole-app tests |
| `crates/np-editor/` | Its editor widget: `doc` text and undo, `editor` view and input, `editor/access` screen readers, `editor/search`, `editor/spelling` marks |
| `crates/np-viewers/` | Its viewers: Markdown, images, PDF, tables, Word, RTF, ZIP. `sys/` per system |
| `crates/np-core/src/buffer.rs` | Its text buffer for large files |
| `crates/suite-ui/` | Widgets for any app: `ui` input and focus, `widgets`, `motion` small movements, `canvas`, `text`, `harness` tests without a window. A copy: edit `design-system/rust/suite-ui`, like suite-theme |
| `crates/suite-platform/` | Dialogs, printing, one instance, updates, spell checker (Windows), for any app |
| `crates/np-core/src/sys/` | What differs per system: `windows.rs`, `portable.rs` |
| `crates/np-core/src/syntax.rs`, `highlight.rs` | Colours in the editor, in preview code blocks |
| `crates/np-core/src/markdown.rs`, `mdhtml.rs`, `frontmatter.rs`; `src/preview.rs` | Markdown preview |
| `src/text.rs` | Command line, time and date |
| `src/pdf_view.rs`, `image_view.rs`, `docx_view.rs`, `table_view.rs` | Document viewers |
| `src/gate.rs` | Binary and large file warning |
| `src/explorer.rs`, `quick_open.rs` | Folder pane, Ctrl+Shift+P |
| `src/session.rs`, `settings.rs` | Session restore, settings (settings.toml, and the registry for this PC's state) |
| `src/theme.rs`, `themes.rs` | The active theme as Win32 colours, theme files and their watcher |
| `crates/suite-theme/` | Themes for any app, and the shared theme file. A copy: edit `design-system/rust/suite-theme`, then run its `sync.mjs` |
| `src/assoc.rs`, `jumplist.rs`, `print.rs`, `update.rs` | Windows integration |
| `crates/np-core/src/invariants.rs`, `src/perf.rs` | Property tests, speed and allocation guards |
| `tests/ui/`, `tests/perf/` | PowerShell tests of the real exe (`tests/ui/README.md`) |
| `installer/`, `scripts/` | Packaging for Windows; macOS and Linux: `packaging/` |
| `vendor/suite-tokens/` | Fonts and colour tokens |
| `docs/PLAN-CROSS-PLATFORM-UI.md` | Plan and state: new UI, themes, macOS and Linux |

## Commands
- Build the classic app: `cargo build --release`
- Test: `cargo test --locked`
- Test the macOS/Linux side of np-core on Windows: `RUSTFLAGS="--cfg np_portable" CARGO_TARGET_DIR=target/portable cargo test -p np-core`
- The app: `cargo run --release -p np-desktop -- file.txt`; tests: `cargo test -p np-desktop -p np-editor -p np-viewers -p suite-ui -p suite-platform`; editor speed: `cargo test --release -p np-editor -- --ignored --nocapture`
- UI test of the classic app: `cargo build`, then `pwsh tests/ui/smoke.ps1` (other scripts are per feature)
- Package: `pwsh scripts/package.ps1`

## Rules
1. Use the table above before exploring. Skip `target/`, `dist/`, `.tools/`.
2. Files are large. Search for the function and read only that part.
3. For a small fix, change only what's needed.
4. Editor behaviour is specified in `docs/WIN10-NOTEPAD-SPEC.md`. Search the relevant section.
5. Add to the top of `CHANGELOG.md` only when releasing.
6. Before changing a design or dependency, search `docs/decisions.md`.
7. When the user decides something, add one line to `docs/decisions.md`.
8. When files are added or moved, update the table.
9. Never write a fixed colour: use `theme::palette()`. A test checks it.
