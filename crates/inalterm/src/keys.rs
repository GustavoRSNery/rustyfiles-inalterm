//! The app's actions and their default keys. They live in the "Workspace" key context (the main window's root), so a
//! focused terminal still gets every key that is not bound here. Keys a shell needs (ctrl-b, ctrl-r, alt-b...) are left
//! alone: the app's own shortcuts use ctrl-shift.

use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(
    inalterm,
    [
        NewTab,
        NewWindow,
        ClosePane,
        SplitRight,
        SplitDown,
        SplitLeft,
        SplitUp,
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
        ToggleSidebar,
        OpenSettings,
        OpenExtensions,
        CommandPalette,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        Quit,
    ]
);

pub const CONTEXT: &str = "Workspace";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-t", NewTab, c),
        KeyBinding::new("ctrl-shift-n", NewWindow, c),
        KeyBinding::new("ctrl-shift-w", ClosePane, c),
        KeyBinding::new("ctrl-shift-d", SplitRight, c),
        KeyBinding::new("ctrl-shift-e", SplitDown, c),
        KeyBinding::new("alt-left", FocusLeft, c),
        KeyBinding::new("alt-right", FocusRight, c),
        KeyBinding::new("alt-up", FocusUp, c),
        KeyBinding::new("alt-down", FocusDown, c),
        KeyBinding::new("ctrl-shift-b", ToggleSidebar, c),
        KeyBinding::new("ctrl-,", OpenSettings, c),
        KeyBinding::new("ctrl-shift-x", OpenExtensions, c),
        KeyBinding::new("ctrl-shift-p", CommandPalette, c),
        KeyBinding::new("ctrl-=", ZoomIn, c),
        KeyBinding::new("ctrl--", ZoomOut, c),
        KeyBinding::new("ctrl-0", ZoomReset, c),
    ]);
}

/// The key text for a binding as shown in tooltips (gpui's spelling, `widgets::kbd_hint` draws it).
pub mod hints {
    pub const NEW_TAB: &str = "ctrl-shift-t";
    pub const SPLIT_RIGHT: &str = "ctrl-shift-d";
    pub const SPLIT_DOWN: &str = "ctrl-shift-e";
    pub const TOGGLE_SIDEBAR: &str = "ctrl-shift-b";
    #[allow(dead_code)] // the settings page lands next
    pub const SETTINGS: &str = "ctrl-,";
    pub const EXTENSIONS: &str = "ctrl-shift-x";
}
