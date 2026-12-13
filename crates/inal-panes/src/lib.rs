//! inal-panes: a tree of split panes, each with tabs, generic over its items.
//!
//! FOUNDATION STUB: the public API is final; the body keeps a flat row (or column) of panes with tabs and no
//! resizing or animation. The split tree, drag resizing, focus navigation and animated open/close land here next.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use inal_ui::Theme;

/// Something a pane shows in a tab (a terminal, the settings page). The app wraps its views into this.
pub trait PaneItem: 'static {
    fn view(&self) -> AnyView;
    fn title(&self, cx: &App) -> SharedString;
    /// An icon path from the asset source (`IconName::path()`), `None` for no icon.
    fn icon(&self, cx: &App) -> Option<SharedString>;
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    /// Whether closing it needs no question (a terminal with a running program may say no).
    fn can_close(&self, _cx: &App) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitDirection {
    Left,
    Right,
    Up,
    Down,
}

impl SplitDirection {
    pub fn is_horizontal(self) -> bool {
        matches!(self, SplitDirection::Left | SplitDirection::Right)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneGroupEvent {
    /// Another item (or pane) became the active one.
    ActiveItemChanged,
    /// The last item was closed.
    Empty,
}

struct Pane {
    items: Vec<Box<dyn PaneItem>>,
    active: usize,
}

pub struct PaneGroup {
    panes: Vec<Pane>,
    active_pane: usize,
    horizontal: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PaneGroupEvent> for PaneGroup {}

impl PaneGroup {
    pub fn new(first: Box<dyn PaneItem>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        first.focus_handle(cx).focus(window, cx);
        let subs = vec![cx.observe_global::<Theme>(|_, cx| cx.notify())];
        Self { panes: vec![Pane { items: vec![first], active: 0 }], active_pane: 0, horizontal: true, _subs: subs }
    }

    /// Splits the active pane, putting `item` in a new pane on the `dir` side, and focuses it.
    pub fn split(&mut self, dir: SplitDirection, item: Box<dyn PaneItem>, window: &mut Window, cx: &mut Context<Self>) {
        if self.panes.len() == 1 {
            self.horizontal = dir.is_horizontal();
        }
        let at = match dir {
            SplitDirection::Left | SplitDirection::Up => self.active_pane,
            SplitDirection::Right | SplitDirection::Down => self.active_pane + 1,
        };
        item.focus_handle(cx).focus(window, cx);
        self.panes.insert(at, Pane { items: vec![item], active: 0 });
        self.active_pane = at;
        cx.emit(PaneGroupEvent::ActiveItemChanged);
        cx.notify();
    }

    /// Adds `item` as a new tab of the active pane and focuses it.
    pub fn add_tab(&mut self, item: Box<dyn PaneItem>, window: &mut Window, cx: &mut Context<Self>) {
        item.focus_handle(cx).focus(window, cx);
        let pane = &mut self.panes[self.active_pane];
        pane.items.push(item);
        pane.active = pane.items.len() - 1;
        cx.emit(PaneGroupEvent::ActiveItemChanged);
        cx.notify();
    }

    /// Closes the active tab; an empty pane goes away. Emits `Empty` after the last one.
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get_mut(self.active_pane) else { return };
        if pane.items.is_empty() {
            return;
        }
        pane.items.remove(pane.active);
        pane.active = pane.active.min(pane.items.len().saturating_sub(1));
        if pane.items.is_empty() {
            self.panes.remove(self.active_pane);
            self.active_pane = self.active_pane.min(self.panes.len().saturating_sub(1));
        }
        if self.panes.is_empty() {
            cx.emit(PaneGroupEvent::Empty);
        } else {
            if let Some(item) = self.active_item() {
                item.focus_handle(cx).focus(window, cx);
            }
            cx.emit(PaneGroupEvent::ActiveItemChanged);
        }
        cx.notify();
    }

    /// Moves the focus to the neighbouring pane in `dir`.
    pub fn focus_direction(&mut self, dir: SplitDirection, window: &mut Window, cx: &mut Context<Self>) {
        if dir.is_horizontal() != self.horizontal {
            return;
        }
        let next = match dir {
            SplitDirection::Left | SplitDirection::Up => self.active_pane.checked_sub(1),
            SplitDirection::Right | SplitDirection::Down => {
                (self.active_pane + 1 < self.panes.len()).then_some(self.active_pane + 1)
            }
        };
        if let Some(n) = next {
            self.active_pane = n;
            if let Some(item) = self.active_item() {
                item.focus_handle(cx).focus(window, cx);
            }
            cx.emit(PaneGroupEvent::ActiveItemChanged);
            cx.notify();
        }
    }

    pub fn active_item(&self) -> Option<&dyn PaneItem> {
        let pane = self.panes.get(self.active_pane)?;
        pane.items.get(pane.active).map(|b| b.as_ref())
    }

    /// Every item, pane by pane.
    pub fn items(&self) -> impl Iterator<Item = &dyn PaneItem> {
        self.panes.iter().flat_map(|p| p.items.iter().map(|b| b.as_ref()))
    }
}

impl Render for PaneGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Theme::get(cx).palette();
        let many = self.panes.len() > 1;
        let mut root = div().size_full().flex();
        root = if self.horizontal { root.flex_row() } else { root.flex_col() };
        for (i, pane) in self.panes.iter().enumerate() {
            let Some(item) = pane.items.get(pane.active) else { continue };
            let focused = i == self.active_pane;
            let mut tabs = div().flex().flex_none().h(px(30.)).items_center().gap(px(2.)).px(px(6.));
            for (j, it) in pane.items.iter().enumerate() {
                let active = j == pane.active;
                tabs = tabs.child(
                    div()
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .text_xs()
                        .when(active, |d| d.bg(p.tab_active).text_color(p.text))
                        .when(!active, |d| d.text_color(p.text_secondary))
                        .child(it.title(cx)),
                );
            }
            root = root.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(many, |d| d.border_1().border_color(if focused { p.selection_border } else { p.divider }))
                    .child(tabs)
                    .child(div().flex_1().min_h_0().child(item.view())),
            );
        }
        root
    }
}
