# Plan: modern, themeable Notepad for Windows, macOS and Linux

Written 2026-12-27 against 0.16.0. Engine decided: option A, own light layer (2026-12-27).

## 1. Where the app is today

Measured on one Windows 11 PC on 2026-12-27.

| What | Result |
|---|---|
| Release exe | 2.29 MB, of which 0.34 MB is the two Geist fonts |
| Start, empty and hidden, until input is accepted | 72 ms median of 15 (64 to 89) |
| Memory after start | 23.5 MB working set, 4.0 MB private |
| Unit tests | 246 pass, 4 ignored |
| Code | 25,043 lines, about a third has no window code (syntax, JSON, Markdown, undo, encoding, sessions) |

The 40 ms start in the README came from `journeys.ps1` on an older version, so it can't be compared with the 72 ms.

### What holds the UI back

| Problem | Evidence | Effect |
|---|---|---|
| The editor is the Windows `EDIT` control | `make_edit` in `src/app/mod.rs`; the text lives inside the control | Cannot run on macOS or Linux. Also blocks smooth scrolling, multiple cursors, ligatures and folding |
| Themes are compiled in | `DARK_PALETTE` and `LIGHT_PALETTE` in `src/theme.rs` are constants | No custom themes, and a theme cannot change without a new build |
| Colours skip the shared tokens | Fixed colours in `preview.rs`, `table_view.rs`, `content_dialog.rs`, `gate.rs` | In dark mode the Markdown preview is blue-black beside a warm grey window |
| The bundled font is not the default | `settings.rs` defaults to Consolas; preview and viewers name Segoe UI | We ship Geist Mono, and users only see it if they pick it |
| Does not follow the system theme | No `WM_SETTINGCHANGE` handling | Breaks rule 6 of the suite's `DESIGN.md` |
| No screen reader support for the custom parts | No `WM_GETOBJECT` or UI Automation code | Tabs, menu bar and status bar are not exposed |
| Settings live in the registry | `src/settings.rs` | Not portable, cannot be synced or shared as a file |
| One 4,360-line file | `src/app/mod.rs` | Layout, input, commands and state are tied together |
| Menu bar, title bar and status bar always show | Screenshots, both themes | Dated look, and no way to hide them |

## 2. Goals and limits

Each limit becomes a CI check where the number is stable, so a change that breaks it fails.

| Goal | Limit |
|---|---|
| Download size | One executable: 5 MB or less on Windows and macOS (stretch goal 4 MB), 9 MB or less on Linux |
| Start to first paint | 80 ms or less on Windows, and no slower than 0.16.0 under the same test |
| Key press to paint | Under 8 ms in a 5 MB file |
| Idle | No CPU use: no timers or animation when nothing changes |
| Private memory, empty window | 30 MB or less |
| Behaviour | `WIN10-NOTEPAD-SPEC.md` still holds: encodings, mixed line endings, `.LOG` |

"Smallest" and "most features" pull against each other. The rule: a feature that adds over 150 KB needs a line in `decisions.md`, or becomes optional.

## 3. UI engine (decided: A)

| Option | Size | For | Against |
|---|---|---|---|
| **A. Own small UI layer** on `winit` + `softbuffer` + `cosmic-text` + `AccessKit` (recommended) | Prototype: 2.16 MB with fonts and accessibility. Whole app: estimated 4 to 5 MB | Meets the size goal. Full control of look and themes. One UI for three systems | We build widgets, menus and the editor ourselves. Most work |
| **B. GPUI**, as in Shelf and Calculator | Shelf 13.4 MB, Calculator 16.5 MB | Widgets shared directly with those two apps. Smooth GPU drawing. Least UI work | About 6 times today's size. Needs a working GPU driver. Still before 1.0, so its API can break |
| **C. Native UI per system** (Win32, AppKit, GTK) | Likely the smallest | Most native feel | Three interfaces to write and keep equal. Works against one shared, synced UI |

**Recommendation: A**, because size and speed are the stated priorities. Pick B if sharing whole screens with Shelf and Calculator matters more than size.

The prototype opened a window, shaped 40 lines of Geist Mono and painted them in about 30 ms, counted from the start of `main`. That excludes process start, so it isn't directly comparable to the 72 ms. It has no editing, input methods or scrolling, and it only ran on Windows. Loading only the bundled fonts first matters: scanning all system fonts took about 75 ms.

## 4. Structure

```
crates/
  np-core        Text buffer, undo, search, encodings, syntax, JSON, Markdown blocks, sessions.
  suite-theme    Theme model, file format, validation, live reload. Knows no app.
  np-editor      The text editor widget. Draws into a pixel buffer; opens no window or file.
  suite-ui       Widgets, layout, input, focus, accessibility tree. Knows no Notepad.
  suite-platform Window, clipboard, dialogs, system theme, menus. One file per OS.
  notepad        The app: commands, screens, viewers.
```

Rules that keep it modular:

1. Dependencies go one way: `notepad` → `suite-ui` → `suite-theme`. CI fails if a `suite-*` crate mentions Notepad.
2. No colour, size, radius or font outside `suite-theme`. A test searches the source for them.
3. `suite-ui` draws through a small `Canvas` trait (fill, rounded rectangle, text, icon, clip). The drawing library can change without touching a widget.
4. Every action is a named command such as `file.save`. Menus, shortcuts, the command palette and toolbar buttons all call the same list.
5. Widgets get state and return events. They never open files or read settings.

### Sharing with the other apps

The `design-system` folder already generates tokens and copies them to every app, and its check passes for all the apps present. Extend that:

- `tokens.json` stays the source for built-in themes. `build.mjs` also writes them as theme files.
- `suite-theme` is vendored through `sync.mjs` like `suite-tokens` is now.
- A shared theme file lives in the user's config folder. Each app watches it, so changing the theme once updates every open app. Each app can opt out.
- Shelf and Calculator (GPUI) can share **themes** this way, but not `suite-ui` widgets. Clip can use both. Forma and pandora get the same themes as CSS.
- Sync between computers comes from the files being plain text: any synced folder works, with no account or server.

`suite-ui` starts in this repo and moves to `design-system` when a second app uses it.

## 5. The new look

Follows the suite's `DESIGN.md`: quiet chrome, hairlines, one accent, the ink tab.

| Area | Today | New |
|---|---|---|
| Top | Title bar plus menu bar, 74 px | One 40 px row: tabs, command button, window buttons. The menu bar is optional on Windows and Linux; macOS uses the system menu bar |
| Finding commands | Menus only | `Ctrl+Shift+P`, today's Quick Open, finds commands as well as files and shows their shortcuts. `Ctrl+P` stays Print |
| Find and replace | Separate classic dialog | Inline bar in the editor: live match count, case, whole word, regex |
| Settings | Gear menu | Settings tab with search and live preview |
| Status bar | Fixed fields with wide gaps | Clickable parts (encoding, line endings, language, zoom). Each can be hidden |
| Folder pane | System tree with yellow folders | Own list: 28 px rows, line icons in text colours, ink tab on the open file |
| Markdown, tables, dialogs | Own colours | Same theme as the window |
| Motion | None | 120 ms fades on hover and panels. Off when the system asks for reduced motion |

A **Classic** layout keeps today's menu bar and shortcuts, for people who want plain Notepad.

## 6. Customisation

| Layer | What users can change |
|---|---|
| Theme | Colours, syntax colours, corner radius. Light and dark pair, follows the system by default |
| Accent | One colour. Readable shades are derived from it |
| Fonts | Interface and editor font, size, line height, ligatures |
| Density | Compact, normal, roomy |
| Layout | Tabs top or hidden, folder pane left or right, menu bar, status parts, line numbers, focus mode |
| Shortcuts | Any command, with a warning on conflicts |

Everything lives in `settings.toml`, `keys.toml` and `themes/*.toml`. A theme only lists what it changes:

```toml
name = "Harbour"
base = "suite-dark"

[colors]
accent = "#4FA3A5"
bg = "#10161A"

[syntax]
keyword = "#E58F65"

[shape]
radius = 8
```

A broken file never stops the app: bad values fall back to the base theme, and a message names the line. Low contrast text gives a warning, using the same 4.5:1 rule as `build.mjs`. Existing registry settings are imported once and left in place.

No plugin system for now. It would cost size and start time, and themes, layouts and shortcuts cover most needs.

## 7. Phases

Every phase ends with a working app. The current Windows app stays releasable until phase 4 replaces it.

### Phase 1: Themes in the current app (built 2026-12-27, not released)
Useful whichever engine is chosen.
- Add `suite-theme`: runtime themes, theme files, live reload, follow the system.
- Move the fixed colours in preview, tables, dialogs and the file warning onto it.
- Make Geist Mono the default for new users. Keep existing users' font.
- Move settings from the registry to a file, with the one-time import.
- **Done when:** editing a theme file recolours the open window, no fixed colours remain outside the theme, and all tests pass.

### Phase 2: Core split and editor proof (started 2026-12-27)
The riskiest part, so it comes early.
- Built: window-free code is in `np-core` with its tests, and CI runs them on all three systems (first run pending).
- Built: `np-core/src/buffer.rs`, a text buffer that handles large files and keeps mixed line endings exactly.
- Built: `np-editor`, the editor widget: typing, selection, wrapping, scrolling, clipboard, input methods. Try it with `cargo run --release -p np-editor --example editor`. A test window on Windows: 2.0 MB, first paint 16 ms after start, 4.7 MB private memory, no CPU when idle, a key in a 5 MB file under 8 ms at full HD.
- A line longer than 4,096 characters is shown as rows of about that length, also without wrapping: laying out a whole 5 MB line at once is too slow.
- Built: screen reader text (AccessKit). On Windows, UI Automation reads the text, the line and word at the caret, and every control.
- Go or no-go so far, new app on Windows: 4.4 MB, first paint 33 to 41 ms, 7.3 MB private memory, no CPU when idle, a key in a 5 MB file 2.7 ms (worst 3.8 ms). Not tried yet: Japanese or Chinese input, Narrator by ear, and everything on real macOS and Linux (both only compile).
- **Go or no-go check:** on all three systems, meet the limits in section 2, type Japanese and Chinese through the system input method, and have Narrator, VoiceOver and Orca read the text. If it fails, use GPUI for the shell; `np-core` and `suite-theme` carry over.

### Phase 3: Shell and daily use (built 2026-12-27, not released)
- Built: `suite-ui` widgets and `np-desktop`, the new app (`notepad-next`): tabs, menus, palette, find bar, status bar, folder pane, dialogs, settings tab, files, encodings, session restore, external changes, Markdown preview.
- Built: theme files, accent, fonts, line height, ligatures, density, tabs hidden, folder pane left or right, focus mode (F11), `keys.toml`.
- Left out: fades (they cost frames and nobody asked for them).
- The whole-app tests in `crates/np-desktop/src/tests.rs` need no window and run on all three systems in CI (first run pending).

### Phase 4: Full parity and release (built, release pending)
| Feature | Windows | macOS | Linux |
|---|---|---|---|
| PDF | Windows' own | CoreGraphics | Opens in the default app |
| Images | WIC | System decoders | `image` crate, common formats |
| CSV, spreadsheets, Word, RTF, ZIP | Shared Rust code | Shared | Shared |
| Printing | Print dialog | A PDF | A PDF |
| Packaging | `scripts/package.ps1` | `.dmg`, signed if a certificate is set | AppImage and `.deb` |

Before it can replace the current app:
- Run CI, then try the builds on a real Mac and a real Linux desktop. Decide on the paid Apple account.
- Print on a printer from Windows (the spooler is off on the PC it was built on).
- Known gaps: no macOS system menu bar, no snap layout menu on the maximise button, tables of a Word file come after its text, SVG only on Windows, no jump list.
- Done for Windows in 0.18.0 (2026-12-30): the new interface is the app, the user chose to switch with the gaps above. The old one is removed one release later.

### Phase 5: Share it (built 2026-12-27, not released)
- `suite-theme` and `suite-ui` live in `design-system/rust`; `sync.mjs` copies them to the apps.
- Shelf, Calculator, Clip and Notepad follow one file, `<config>/suite/theme.toml`. Each has a switch for it, on by default. Without the file nothing changes.

## 8. Risks

| Risk | Handling |
|---|---|
| Input methods and screen readers are hard in a custom editor | Part of the phase 2 check, before the shell is built |
| Text looks softer than ClearType on low-resolution screens | Compare side by side in phase 2. Windows can use DirectWrite behind `Canvas` |
| CPU drawing too slow at 4K | Redraw only what changed. Measure at 4K in phase 2 |
| Linux differences (Wayland, X11, window frames) | Test GNOME and KDE. Use system file dialogs |
| macOS signing needs a paid Apple developer account | Decide before phase 4. Unsigned builds show a warning |
| Size creeps up | Size check in CI from phase 1 |

## 9. Decisions this would replace

- "Plain Win32 and GDI" becomes "own light UI layer, no Electron or WebView".
- "Settings live in Notepad's own registry key" becomes "settings live in text files".
- "Dark mode is the default" becomes "follows the system, dark if unknown".

These stay: no telemetry, no WebView, offline Markdown, no Copilot.
