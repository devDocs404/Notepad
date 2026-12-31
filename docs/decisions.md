# Decisions

One line each: decision | why. Newest at the bottom; add the date to new ones. If one is replaced, mark it "(replaced)".
The first lines were taken from the repo on 2026-12-27.

- (replaced) Plain Win32 and GDI, no Electron, WebView or XAML | instant start, single exe
- No telemetry; the only network call is the optional update check, which never downloads | privacy
- (replaced) Dark mode is the default | product choice
- (replaced) Settings live in Notepad's own registry key | the real Windows Notepad is never touched
- Markdown preview is read-only and loads no remote images | works offline
- Document viewers use Windows components or small pure-Rust crates | no heavy runtimes
- (replaced) No formatting toolbar, Copilot or spell check | intentionally left out
- 2026-12-27: Target Windows, macOS and Linux | replace the built-in Notepad on every desktop
- 2026-12-27: UI code must be modular, so themes and UI can later be shared and synced with the other suite apps | one look across the suite
- 2026-12-27: Own light UI layer (winit, softbuffer, cosmic-text, AccessKit) instead of GPUI; still no Electron or WebView. Win32 stays until it reaches parity | smallest download, one UI for three systems
- 2026-12-27: Follow the Windows light/dark setting, dark if unknown; updates keep the mode they had | fits every desktop
- 2026-12-27: Choices live in %APPDATA%\devDocs404\Notepad\settings.toml; window place, folders and recent files stay in the registry | the file is safe to edit, copy and sync
- 2026-12-27: Theme files are a small part of TOML with our own reader (crates/suite-theme) | no dependency, errors name the line
- 2026-12-27: Geist Mono is the font for new users; updates keep their font | one look across the suite
- 2026-12-27: This is an independent project: the original author is credited only in the README and in LICENSE (MIT requires that line) | the app has changed completely
- (replaced) 2026-12-27: The new app is built beside the current one as `notepad-next`, with its own settings folder | nobody loses a session, and the Win32 app stays releasable
- 2026-12-27: suite-theme is edited in design-system and copied to each app; one `suite/theme.toml` in the config folder colours all of them, with a switch in each app | one change recolours the suite
- 2026-12-27: The project lives in its own repository with a fresh history, starting at 0.16.0. The old fork is devDocs404/Notepad-old-fork; its history is also in the local branch old-history | it is no longer a fork of RENotepad
- 2026-12-27: The Linux app may be 9 MB; Windows and macOS stay at 5 MB | Linux has no built-in image decoding and needs X11, Wayland and D-Bus code
- 2026-12-30: The new app is the Windows Notepad from 0.18.0. It takes over tabs, settings and recent files once and only reads the classic app's data. The classic app stays in `src/` for one release, not shipped | Shelf users got the old look; a way back stays open
- 2026-12-30: One window: a second start hands its files to the open one, which comes to the front. Only `--new-window` makes another. Windows only so far | files opened from Explorer piled up as windows
- 2026-12-30: Files that can't be shown are fainter in the folder pane, or hidden by a setting, and not in the palette | they only got in the way
- 2026-12-30: The menu is one panel with pages instead of menus beside menus, with a line that explains each item. Rare commands are only in the palette and Settings | the old menus were confusing
- 2026-12-30: A tab becomes its own window: drag it out, or *Move tab to a new window*. The old window keeps it until the new one has its text | the user could not separate a tab
- 2026-12-31: A tab goes back into another window: drop it, or the window by its only tab, on that window's tabs, or right-click it. Windows only. An emptied window closes and leaves the session to the other one | the user could not merge them again
- 2026-12-31: Word wrap is on for text and off for code, each with its own setting; Windows 10 Notepad has it off | long lines ran off the side
- 2026-12-31: A right click in the text opens a menu, Ctrl+Shift+T brings back a closed tab, and a button says its name and keys when the mouse rests on it | people expect it
- 2026-12-31: The folder pane looks every 2 seconds, on another thread, for files that came or went; no watcher library | same on all systems, no dependency
- 2026-12-31: Settings have pages, and the accent is picked from the six suite colors or typed | one long list was hard to use
- 2026-12-31: Twelve small movements (tabs, buttons, menus, questions, panes, switches, saving, Find), 0.1 to 0.2 seconds, one pulse 0.35; only drawn, the mouse and screen readers meet everything at its final place; off when the system shows no animations | the user picked them all; it must still feel fast
- 2026-12-31: Markdown files open as the finished page, with a switch in Settings; empty files stay text, unchanged tabs of an older version become pages once, opening the file again shows the page, and a button at the top right switches | the user expected the preview
- 2026-12-31: Spell check with the checker of Windows, not in code; corrections on a click, a right click or Ctrl+. Windows first. Still no formatting toolbar or Copilot | the user asked for it; no dictionary to ship
- 2026-12-31: Word suggestions from the text, a built-in list of common English words, then the Windows dictionary; Tab takes one | the user asked for it; offline, and Windows alone does not find "because" for "beca"
- 2026-12-31: Corrections come in a speech bubble with a small face, suggestions as one slim row of three; a corrected word glows for a second | the user wanted it nicer and a little cute, and five rows covered the text
