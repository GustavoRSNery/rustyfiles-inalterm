//! The app's views wrapped as pane items.

use gpui_kit::*;
use inal_panes::PaneItem;
use inal_term::TerminalView;
use inal_ui::icons::names;

pub struct TerminalItem(pub Entity<TerminalView>);

impl PaneItem for TerminalItem {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn title(&self, cx: &App) -> SharedString {
        self.0.read(cx).title()
    }

    fn icon(&self, _: &App) -> Option<SharedString> {
        Some(names::TERMINAL.path())
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus_handle(cx)
    }
}

/// A page (settings, extensions) shown in a tab.
pub struct PageItem<V: Render + Focusable> {
    pub view: Entity<V>,
    pub title: SharedString,
    pub icon: SharedString,
}

impl<V: Render + Focusable> PaneItem for PageItem<V> {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn title(&self, _: &App) -> SharedString {
        self.title.clone()
    }

    fn icon(&self, _: &App) -> Option<SharedString> {
        Some(self.icon.clone())
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
}
