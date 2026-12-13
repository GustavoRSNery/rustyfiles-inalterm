# inalterm

A terminal for Windows, written in Rust with GPUI (gpui-kit 0.9). It is a rustyfiles add-on and looks like
rustyfiles: its own title bar, the same palette and accent, and rustyfiles' HyperGlass behind it.

## Features

- **Terminal engine**: alacritty_terminal on ConPTY. 16, 256 and true colour, box drawing drawn as shapes, CJK and
  emoji, mouse reports for TUI programs, bracketed paste, OSC 8 links, OSC 52 copy (never read).
- **Keys as programs want them**: the kitty keyboard protocol for programs that ask for it (Shift+Enter, Ctrl+Shift
  chords, releases), ConPTY's win32-input-mode otherwise (PSReadLine sees Shift+Enter as its own key), xterm's encoding
  outside ConPTY. Replies to queries (DA1, DECRQM, colours, kitty flags, XTVERSION) go straight back from the PTY
  thread. Text is drawn as shaped runs,
  never an element per cell; an idle window asks for no frames.
- **Agent CLIs**: a tab shows its program's OSC 7501 status (a spinner while working, an accent dot while it waits
  for you, a check that fades once seen); a bell or an OSC 9 / OSC 777 notification from a tab not in view marks it
  with a dot that pulses once, and the taskbar button flashes while inalterm is in the background. Ctrl+V with an image
  on the clipboard pastes the path of a PNG made from it (Alt+V goes to the program untouched); copied files paste as
  their paths.
- **Shells**: PowerShell 7, Windows PowerShell, cmd, Git Bash, Nushell and every WSL distribution, found on a
  background thread. Each shell reports its folder (OSC 7 / 9;9) so new tabs, splits and the file tree follow it.
  Like Windows Terminal, every shell starts with a fresh environment (the user's current variables from the registry,
  PATH included), not whatever launched inalterm, plus `TERM`, `COLORTERM`, `TERM_PROGRAM` and `TERM_PROGRAM_VERSION`.
- **Splits and tabs**: a split tree with animated open and close, draggable dividers (double-click evens them), tab
  drag and drop between panes and onto pane edges, maximize a pane.
- **File tree**: a VS Code-like sidebar that follows the active terminal's folder, watches the disk, and has rename,
  new file/folder, Recycle Bin, copy path and "open terminal here". Drag a file onto a terminal (or from File
  Explorer) to type its quoted path.
- **Command palette** (Ctrl+Shift+P): every action, fuzzy search with highlighted matches, and a theme picker that
  shows each theme on the whole window while you arrow through it.
- **Zed themes and icon themes**: browse, install, update and remove them from the Zed extension registry
  (Extensions page), apply them from the palette or Settings.
- **Settings page** (Ctrl+,): fonts, cursor, default shell, opacity over the glass, backdrop, animations, file tree,
  language. Everything applies live and is saved to `%APPDATA%\inalterm\settings.toml`.
- **What is kept**: window place, sidebar width, the split layout with each terminal's shell and folder.

## Keys

| Keys | Does |
|---|---|
| Ctrl+Shift+T | new tab (default shell); the arrow next to "+" picks another shell |
| Ctrl+Shift+N | new window |
| Ctrl+Shift+W | close tab (Ctrl+W too, except in a terminal, where the shell keeps it) |
| Alt+Shift+= / Alt+Shift+- | split right / down (Ctrl+Shift+D splits right too) |
| Alt+arrows | focus the pane in that direction |
| Ctrl+Tab / Ctrl+Shift+Tab | next / previous tab (Ctrl+PageDown / PageUp too) |
| Ctrl+Shift+PageDown / PageUp | move the tab right / left |
| Ctrl+Shift+Enter | maximize or restore the pane |
| Ctrl+B | file tree on or off; Ctrl+Shift+E focuses it |
| Ctrl+= / Ctrl+- / Ctrl+0 | font size of the terminal, bigger / smaller / reset |
| Ctrl+, | settings |
| Ctrl+Shift+P or F1 | command palette |
| Ctrl+Shift+X | extensions |
| Ctrl+Shift+F | find in the terminal (Ctrl+F outside full-screen programs) |
| Ctrl+Shift+C / Ctrl+V | copy / paste (Ctrl+C copies when there is a selection) |

Everything else goes to the shell.

## Look

The colours come from rustyfiles: inalterm reads its `settings.toml` (`theme`, `accent_color`, `backdrop`,
`theme_folder`) and the theme folder's `theme.toml`, read-only, and follows changes within about 2 s. rustyfiles
starts inalterm with `--cwd <folder> --theme <theme> --lang <language>`, so the first frame is already right. A Zed
theme, when one is applied, is laid over that look; "rustyfiles' look" takes it off again. The look settings in
inalterm ("Follow rustyfiles" by default) can override theme, backdrop and animations.

Every motion is a spring (sidebar, splits, tabs, palette, menus, switches) and settles instantly with animations off
(rustyfiles' setting, Windows' "Animation effects", or inalterm's own).

## HyperGlass

When rustyfiles' backdrop is HyperGlass, inalterm attaches the same live glass (the `rf-glass` crate) behind its window:
Mica first, then the glass once it has drawn. If it fails, the window falls back to Mica and the status bar says why.
"Terminal opacity" in Settings sets how much of the glass shows through the terminal.

## Build

```
cargo build --release -p inalterm
```

The exe is `target\release\inalterm.exe`, with Windows Terminal's ConPTY next to it (`conpty.dll` and
`OpenConsole.exe`, copied by the build from `crates/inalterm/vendor/conpty`, see `VENDORED.md` there): ship all three
together. Without the two files the terminal falls back to the slower inbox ConPTY. The workspace expects rustyfiles next to it (`..\rustyfiles`) for rf-glass.
`INALTERM_CONFIG_DIR` points inalterm at another settings folder, so a test never touches the real one.

Crates: `inal-ui` (look, motion, i18n, widgets), `inal-term` (engine and terminal view), `inal-panes` (split tree),
`inal-tree` (file tree), `inal-zed` (Zed extensions), `inalterm` (the app).

## License

MIT
