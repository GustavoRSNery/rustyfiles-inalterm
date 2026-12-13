//! inal-term: the terminal engine and its GPUI view.
//!
//! FOUNDATION STUB: the public API is final, the body is a placeholder that draws the terminal's surface and a line
//! saying which shell it would run. The engine (alacritty_terminal with ConPTY through `alacritty_terminal::tty`, text
//! batched into runs, no per-cell elements, frames only when the grid changed) lands here next.

mod shells;

use std::path::PathBuf;

use gpui_kit::*;
use inal_ui::Theme;

pub use shells::{ShellProfile, detect_shells, pick_shell};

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

pub struct TerminalView {
    focus_handle: FocusHandle,
    shell: Option<ShellProfile>,
    title: SharedString,
    cwd: Option<PathBuf>,
    font_size: Option<f32>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    pub fn new(opts: SpawnOptions, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell = opts.shell.or_else(|| pick_shell(&inal_ui::Settings::get(cx).default_shell));
        let title: SharedString = shell.as_ref().map(|s| s.name.clone()).unwrap_or_else(|| "Terminal".into()).into();
        let cwd = opts.cwd.or_else(home_dir);
        let subs = vec![cx.observe_global::<Theme>(|_, cx| cx.notify())];
        Self { focus_handle: cx.focus_handle(), shell, title, cwd, font_size: None, _subs: subs }
    }

    /// What the tab shows: the title the shell set, else the shell's name.
    pub fn title(&self) -> SharedString {
        self.title.clone()
    }

    /// The shell's working folder as last reported (the start folder until it reports one).
    pub fn cwd(&self) -> Option<PathBuf> {
        self.cwd.clone()
    }

    /// The shell this terminal runs.
    pub fn shell(&self) -> Option<&ShellProfile> {
        self.shell.as_ref()
    }

    /// Pastes text as the user would (bracketed paste when the program asked for it).
    pub fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        let _ = text;
        cx.notify();
    }

    /// Writes text to the shell as if typed (no bracketing): `send_text("cd C:\\x\r")`.
    pub fn send_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let _ = text;
        cx.notify();
    }

    /// Clears the screen and the scrollback.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// This terminal's font size; `None` goes back to the settings' size.
    pub fn set_font_size(&mut self, size: Option<f32>, cx: &mut Context<Self>) {
        self.font_size = size.map(|s| s.clamp(6.0, 72.0));
        cx.notify();
    }

    pub fn font_size(&self, cx: &App) -> f32 {
        self.font_size.unwrap_or(Theme::get(cx).fonts.mono_size)
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let colors = theme.terminal;
        let font = theme.fonts.mono(FontWeight::NORMAL, FontStyle::Normal);
        let size = self.font_size(cx);
        let program = self.shell.as_ref().map(|s| s.program.display().to_string()).unwrap_or_default();
        let cwd = self.cwd.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        div()
            .id("terminal")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(theme.terminal_background())
            .p(px(10.))
            .font(font)
            .text_size(px(size))
            .line_height(relative(theme.fonts.line_height))
            .text_color(colors.foreground)
            .child(div().child(SharedString::from(format!("{cwd}>"))))
            .child(div().text_color(colors.dim_foreground).child(SharedString::from(format!("# {program}"))))
            .child(div().w(px(size * 0.55)).h(px(size * 1.2)).bg(colors.cursor))
    }
}
