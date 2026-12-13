//! inal-term: the terminal engine and its GPUI view.
//!
//! - [`engine`](crate::engine): alacritty_terminal's grid and parser, fed from the PTY on a background thread (ConPTY,
//!   created by `conpty` on Windows, with the environment `env` builds); events reach the view through one channel and
//!   a burst of output repaints once.
//! - `TerminalView`: keys (xterm encoding, IME through an input handler), mouse (selection, reports for TUI programs),
//!   smooth scrolling, a gliding and softly blinking cursor, find, links under ctrl.
//! - `TerminalElement`: draws the grid as merged background rectangles and shaped text runs (no element per cell),
//!   box drawing as rectangles on the pixel grid. An idle terminal asks for no frames.
//!
//! Working-folder tracking: the shell reports its folder with OSC 7 or OSC 9;9 (read off the PTY output before the
//! parser, see `osc`). inalterm sets that up where it can be done cleanly (see `shells::launch_command`): a prompt
//! wrapper for PowerShell, `PROMPT` for cmd, `PROMPT_COMMAND` for Git Bash.

mod boxdraw;
mod clip;
mod colors;
#[cfg(windows)]
mod conpty;
mod element;
mod engine;
mod env;
mod keys;
mod layout;
mod links;
mod mouse;
mod osc;
mod shells;
mod status;
mod view;
#[cfg(test)]
mod vt_tests;

use std::path::PathBuf;

pub use shells::{ShellProfile, detect_shells, pick_shell};
pub use view::TerminalView;

/// Terminal actions, for the command palette and key bindings ("Terminal" key context). The usual keys (ctrl-shift-c,
/// ctrl-v, ctrl-shift-f, shift-pageup...) work without binding these.
pub mod actions {
    gpui_kit::actions!(
        terminal,
        [
            /// Copies the selection.
            Copy,
            /// Pastes the clipboard.
            Paste,
            /// Clears the scrollback and the screen.
            Clear,
            /// Opens find (or goes to the next match).
            Find,
            SelectAll,
            ScrollToTop,
            ScrollToBottom,
            /// Starts the shell again.
            Restart,
        ]
    );
}

/// The key context the terminal's actions live in.
pub const KEY_CONTEXT: &str = "Terminal";

/// How a terminal starts.
#[derive(Clone, Debug, Default)]
pub struct SpawnOptions {
    /// `None`: the shell the settings name, else the best one found.
    pub shell: Option<ShellProfile>,
    /// `None`: the user's home folder.
    pub cwd: Option<PathBuf>,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TerminalEvent {
    /// `title()` changed (the shell set it, or the program running in it).
    TitleChanged,
    /// The shell reported a new working folder (OSC 7 / OSC 9;9).
    CwdChanged(PathBuf),
    /// The shell ended, with its exit code when known.
    Exited(Option<i32>),
    Bell,
    /// The user ctrl-clicked a path in the output.
    OpenPath(PathBuf),
}
