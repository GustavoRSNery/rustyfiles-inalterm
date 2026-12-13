//! inal-zed: Zed extensions in inalterm: themes and icon themes from Zed's extension registry (browse, search, install,
//! remove, apply) and the Extensions page. Installed extensions live in `inal_ui::paths::extensions_dir()`.
//!
//! FOUNDATION STUB: the public API is final; nothing is loaded yet and the page is a placeholder.

use std::path::Path;

use gpui_kit::*;
use inal_ui::{Settings, Theme};

/// Loads the applied theme and icon theme (the settings' `zed_theme`, `zed_icon_theme`) from disk and lays the theme
/// over the look (`inal_ui::Theme::set_override`). Call once at start, after `inal_ui::theme::init`.
pub fn init(cx: &mut App) {
    let name = Settings::get(cx).zed_theme.clone();
    if !name.is_empty() {
        log::info!("zed theme {name:?} is set; theme loading is not built yet");
    }
}

/// The icon for a file or folder from the applied icon theme (an asset path or a file path GPUI's `svg()`/`img()`
/// can load); `None` uses inalterm's own icons.
pub fn icon_for_path(path: &Path, is_dir: bool, expanded: bool, cx: &App) -> Option<SharedString> {
    let _ = (path, is_dir, expanded, cx);
    None
}

pub struct ExtensionsPage {
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl ExtensionsPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.observe_global::<Theme>(|_, cx| cx.notify())];
        Self { focus_handle: cx.focus_handle(), _subs: subs }
    }
}

impl Focusable for ExtensionsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ExtensionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Theme::get(cx).palette();
        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .p(px(24.))
            .text_color(p.text)
            .child(div().text_xl().child(inal_ui::t!("Extensions")))
            .child(div().text_sm().text_color(p.text_secondary).child("Zed themes and icon themes"))
    }
}
