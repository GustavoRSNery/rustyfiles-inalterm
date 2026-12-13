//! The main window's view: title bar, file tree sidebar, the pane group of terminals, status bar; the window's
//! material (HyperGlass, Mica, opaque) and the app's actions.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use inal_panes::{PaneGroup, PaneGroupEvent, SplitDirection};
use inal_term::{SpawnOptions, TerminalEvent, TerminalView};
use inal_tree::{FileTree, FileTreeEvent};
use inal_ui::icons::{icon, names};
use inal_ui::motion::{Clock, Motion, springs};
use inal_ui::widgets::{divider_v, icon_button};
use inal_ui::{Theme, t};

use crate::glass::{Glass, Poll};
use crate::items::{PageItem, TerminalItem};
use crate::keys::{self, hints};
use crate::state::{self, State};

const SIDEBAR_MIN: f32 = 160.;
const SIDEBAR_MAX: f32 = 560.;
const STATUS_HEIGHT: f32 = 26.;

pub struct Workspace {
    panes: Entity<PaneGroup>,
    tree: Entity<FileTree>,
    /// Every terminal made in this window, newest last (the pane group owns them; these are for the status bar and
    /// "insert path").
    terminals: Vec<WeakEntity<TerminalView>>,
    state: State,
    clock: Clock,
    sidebar: Motion,
    resizing_sidebar: bool,
    glass: Glass,
    /// The backdrop last put on the window: (HyperGlass wanted, material).
    applied: Option<(bool, WindowBackgroundAppearance)>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

pub fn logo() -> Arc<RenderImage> {
    static LOGO: std::sync::LazyLock<Arc<RenderImage>> = std::sync::LazyLock::new(|| {
        const SIZE: u32 = 64;
        let pixels = include_bytes!("../assets/inalterm-64.bgra").to_vec();
        let buf = image::RgbaImage::from_raw(SIZE, SIZE, pixels).expect("64 x 64 x 4 bytes");
        Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
    });
    LOGO.clone()
}

impl Workspace {
    pub fn new(cwd: Option<PathBuf>, state: State, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cwd
            .clone()
            .filter(|p| p.is_dir())
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        let terminal = Self::make_terminal(Some(root.clone()), window, cx);
        let panes = cx.new(|cx| PaneGroup::new(Box::new(TerminalItem(terminal.clone())), window, cx));
        let tree = cx.new(|cx| FileTree::new(root, window, cx));

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(&panes, window, |this, _, e: &PaneGroupEvent, window, cx| match e {
            PaneGroupEvent::Empty => {
                this.save_state(window);
                window.remove_window();
            }
            PaneGroupEvent::ActiveItemChanged => cx.notify(),
        }));
        subs.push(cx.subscribe_in(&tree, window, |this, _, e: &FileTreeEvent, window, cx| match e {
            FileTreeEvent::OpenFile(p) => cx.open_with_system(p),
            FileTreeEvent::OpenTerminalHere(p) => this.open_terminal(Some(p.clone()), window, cx),
            FileTreeEvent::InsertPath(p) => {
                if let Some(t) = this.active_terminal(window, cx) {
                    let text = quote_path(p);
                    t.update(cx, |t, cx| t.send_text(&text, cx));
                }
            }
        }));
        subs.push(cx.observe_global_in::<Theme>(window, |this, window, cx| {
            this.sync_backdrop(window, cx);
            cx.notify();
        }));
        subs.push(cx.observe_window_appearance(window, |_, window, cx| {
            Theme::set_system_dark(inal_ui::look::is_dark(window.appearance()), cx);
        }));

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if let Some(ws) = weak.upgrade() {
                ws.update(cx, |ws, _| ws.save_state(window));
            }
            true
        });

        let open = if state.sidebar_open { state.sidebar_width } else { 0. };
        let mut this = Self {
            panes,
            tree,
            terminals: vec![terminal.downgrade()],
            state,
            clock: Clock::new(),
            sidebar: Motion::at(springs::SMOOTH, open),
            resizing_sidebar: false,
            glass: Glass::default(),
            applied: None,
            focus_handle: cx.focus_handle(),
            _subs: subs,
        };
        this.sync_backdrop(window, cx);
        this
    }

    fn make_terminal(cwd: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Entity<TerminalView> {
        let opts = SpawnOptions { cwd, ..Default::default() };
        let terminal = cx.new(|cx| TerminalView::new(opts, window, cx));
        cx.subscribe_in(&terminal, window, |_, _, e: &TerminalEvent, _, cx| match e {
            TerminalEvent::TitleChanged | TerminalEvent::CwdChanged(_) | TerminalEvent::Exited(_) => cx.notify(),
            TerminalEvent::Bell => {}
            TerminalEvent::OpenPath(p) => cx.open_with_system(p),
        })
        .detach();
        terminal
    }

    /// The terminal that has the focus, else the newest one.
    fn active_terminal(&mut self, window: &Window, cx: &App) -> Option<Entity<TerminalView>> {
        self.terminals.retain(|t| t.upgrade().is_some());
        let alive: Vec<Entity<TerminalView>> = self.terminals.iter().filter_map(|t| t.upgrade()).collect();
        alive
            .iter()
            .find(|t| t.read(cx).focus_handle(cx).contains_focused(window, cx))
            .or(alive.last())
            .cloned()
    }

    fn open_terminal(&mut self, cwd: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = cwd.or_else(|| self.active_terminal(window, cx).and_then(|t| t.read(cx).cwd()));
        let t = Self::make_terminal(cwd, window, cx);
        self.terminals.push(t.downgrade());
        self.panes.update(cx, |p, cx| p.add_tab(Box::new(TerminalItem(t)), window, cx));
    }

    fn split(&mut self, dir: SplitDirection, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = self.active_terminal(window, cx).and_then(|t| t.read(cx).cwd());
        let t = Self::make_terminal(cwd, window, cx);
        self.terminals.push(t.downgrade());
        self.panes.update(cx, |p, cx| p.split(dir, Box::new(TerminalItem(t)), window, cx));
    }

    fn open_extensions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| inal_zed::ExtensionsPage::new(window, cx));
        let item = PageItem { view, title: t!("Extensions").into(), icon: names::EXTENSIONS.path() };
        self.panes.update(cx, |p, cx| p.add_tab(Box::new(item), window, cx));
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.sidebar_open = !self.state.sidebar_open;
        self.state.save();
        cx.notify();
    }

    fn zoom(&mut self, delta: Option<f32>, window: &Window, cx: &mut Context<Self>) {
        let Some(t) = self.active_terminal(window, cx) else { return };
        t.update(cx, |t, cx| {
            let size = delta.map(|d| t.font_size(cx) + d);
            t.set_font_size(size, cx);
        });
    }

    fn save_state(&mut self, window: &Window) {
        let (rect, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
        };
        self.state.window = Some(state::SavedWindow {
            rect: state::Rect {
                x: f32::from(rect.origin.x),
                y: f32::from(rect.origin.y),
                w: f32::from(rect.size.width),
                h: f32::from(rect.size.height),
            },
            maximized,
        });
        self.state.save();
    }

    /// Puts the theme's backdrop on the window: HyperGlass (Mica until it runs, and for good if it fails), a system
    /// material or opaque.
    fn sync_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = Theme::get(cx);
        let (look, dark) = (theme.look, theme.look.palette.dark);
        let want_glass = look.glass && Glass::AVAILABLE;
        let failed = self.glass.failure().is_some();
        let key = (want_glass, look.material);
        if self.applied != Some(key) {
            if self.applied.is_some_and(|(g, _)| g != want_glass) {
                // the user chose again: an earlier failure is old news
                self.glass.clear_failure();
            }
            self.applied = Some(key);
            if self.glass.is_on() {
                self.glass.stop();
                Theme::set_glass_shown(false, cx);
                // "Transparent" turns on an accent policy the Mica calls don't turn off: clear it first
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
            window.set_background_appearance(look.material);
            if want_glass && !failed {
                self.start_glass(dark, window, cx);
            }
        }
        self.glass.set_dark(dark);
    }

    fn start_glass(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        let hwnd = hwnd_of(window);
        if !self.glass.start(hwnd, dark) {
            log::warn!("HyperGlass did not start: {}", self.glass.failure().unwrap_or_default());
            return;
        }
        // The engine reports from its own thread: ask every 50 ms until it has drawn, then every 500 ms so a glass
        // lost later (a removed graphics device) is noticed quickly.
        let generation = self.glass.generation();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(shown) = this.update(cx, |ws, _| ws.glass.shown()) else { break };
                let ms = if shown { 500 } else { 50 };
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let Ok(go_on) = this.update_in(cx, |ws, window, cx| match ws.glass.poll(generation) {
                    Poll::Stop => false,
                    Poll::Starting => true,
                    Poll::Running { first } => {
                        if first {
                            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                            Theme::set_glass_shown(true, cx);
                        }
                        true
                    }
                    Poll::Failed => {
                        Theme::set_glass_shown(false, cx);
                        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
                        window.set_background_appearance(Theme::get(cx).look.material);
                        cx.notify();
                        false
                    }
                }) else {
                    break;
                };
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    fn render_title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *Theme::get(cx).palette();
        let title = self.active_terminal_title(window, cx);
        let sidebar_open = self.state.sidebar_open;
        TitleBar::new().bg(p.titlebar_bg).border_color(Hsla { a: 0.0, ..p.divider }).child(
            div()
                .flex()
                .flex_1()
                .h_full()
                .items_center()
                .justify_between()
                .pr(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(img(logo()).size(px(16.)).flex_none())
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(t!("inalterm")))
                        .child(
                            icon_button("toggle-sidebar", names::SIDEBAR)
                                .active(sidebar_open)
                                .tooltip(t!("Toggle file tree"))
                                .keys(hints::TOGGLE_SIDEBAR)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                        ),
                )
                .child(div().flex_1().min_w_0().text_center().truncate().text_xs().text_color(p.text_secondary).child(title))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            icon_button("new-tab", names::NEW_TERMINAL)
                                .tooltip(t!("New tab"))
                                .keys(hints::NEW_TAB)
                                .on_click(cx.listener(|this, _, window, cx| this.open_terminal(None, window, cx))),
                        )
                        .child(
                            icon_button("split-right", names::SPLIT_RIGHT)
                                .tooltip(t!("Split right"))
                                .keys(hints::SPLIT_RIGHT)
                                .on_click(cx.listener(|this, _, window, cx| this.split(SplitDirection::Right, window, cx))),
                        )
                        .child(
                            icon_button("split-down", names::SPLIT_DOWN)
                                .tooltip(t!("Split down"))
                                .keys(hints::SPLIT_DOWN)
                                .on_click(cx.listener(|this, _, window, cx| this.split(SplitDirection::Down, window, cx))),
                        )
                        .child(
                            icon_button("extensions", names::EXTENSIONS)
                                .tooltip(t!("Extensions"))
                                .keys(hints::EXTENSIONS)
                                .on_click(cx.listener(|this, _, window, cx| this.open_extensions(window, cx))),
                        ),
                ),
        )
        .into_any_element()
    }

    fn active_terminal_title(&self, window: &Window, cx: &App) -> SharedString {
        let alive: Vec<Entity<TerminalView>> = self.terminals.iter().filter_map(|t| t.upgrade()).collect();
        alive
            .iter()
            .find(|t| t.read(cx).focus_handle(cx).contains_focused(window, cx))
            .or(alive.last())
            .map(|t| t.read(cx).title())
            .unwrap_or_default()
    }

    fn render_status_bar(&self, window: &Window, cx: &App) -> AnyElement {
        let theme = Theme::get(cx);
        let p = *theme.palette();
        let alive: Vec<Entity<TerminalView>> = self.terminals.iter().filter_map(|t| t.upgrade()).collect();
        let active = alive.iter().find(|t| t.read(cx).focus_handle(cx).contains_focused(window, cx)).or(alive.last());
        let shell: SharedString = active
            .and_then(|t| t.read(cx).shell().map(|s| s.name.clone()))
            .unwrap_or_else(|| t!("Terminal").to_string())
            .into();
        let cwd: SharedString = active.and_then(|t| t.read(cx).cwd()).map(|p| p.display().to_string()).unwrap_or_default().into();
        let backdrop: SharedString = if self.glass.shown() {
            t!("HyperGlass").into()
        } else if let Some(why) = self.glass.failure() {
            format!("{} · {why}", t!("Mica")).into()
        } else {
            match theme.look.material {
                WindowBackgroundAppearance::MicaBackdrop | WindowBackgroundAppearance::MicaAltBackdrop => t!("Mica").into(),
                WindowBackgroundAppearance::Blurred => t!("Acrylic").into(),
                _ => t!("Solid").into(),
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(STATUS_HEIGHT))
            .px(px(12.))
            .gap(px(12.))
            .text_xs()
            .text_color(p.text_tertiary)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_color(p.text_secondary)
                            .child(icon(names::TERMINAL, px(12.), p.accent))
                            .child(shell),
                    )
                    .child(div().truncate().child(cwd)),
            )
            .child(div().flex().items_center().gap(px(10.)).child(backdrop).child(concat!("v", env!("CARGO_PKG_VERSION"))))
            .into_any_element()
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let p = *theme.palette();
        let animate = theme.animate();
        let ui_font = theme.fonts.ui_family.clone();
        // over HyperGlass the window's wash is thinner, so the glass reads as glass
        let window_bg = if self.glass.shown() { Hsla { a: p.window_bg.a * 0.5, ..p.window_bg } } else { p.window_bg };

        // the sidebar opens and closes on a spring; frames are asked for only while it moves
        self.clock.tick(Instant::now());
        let now = self.clock.now();
        let target = if self.state.sidebar_open { self.state.sidebar_width } else { 0. };
        if self.resizing_sidebar {
            self.sidebar.set_target(target, now, false);
        } else {
            self.sidebar.set_target(target, now, animate);
        }
        let sidebar_w = self.sidebar.value(now).max(0.);
        if self.sidebar.running(now) {
            window.request_animation_frame();
        }
        let sidebar_fade = (sidebar_w / self.state.sidebar_width.max(1.)).clamp(0., 1.);

        let title_bar = self.render_title_bar(window, cx);
        let status_bar = self.render_status_bar(window, cx);
        div()
            .id("workspace")
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(window_bg)
            .font_family(ui_font)
            .text_color(p.text)
            .on_action(cx.listener(|this, _: &keys::NewTab, window, cx| this.open_terminal(None, window, cx)))
            .on_action(cx.listener(|this, _: &keys::ClosePane, window, cx| {
                this.panes.update(cx, |p, cx| p.close_active(window, cx))
            }))
            .on_action(cx.listener(|this, _: &keys::SplitRight, window, cx| this.split(SplitDirection::Right, window, cx)))
            .on_action(cx.listener(|this, _: &keys::SplitDown, window, cx| this.split(SplitDirection::Down, window, cx)))
            .on_action(cx.listener(|this, _: &keys::SplitLeft, window, cx| this.split(SplitDirection::Left, window, cx)))
            .on_action(cx.listener(|this, _: &keys::SplitUp, window, cx| this.split(SplitDirection::Up, window, cx)))
            .on_action(cx.listener(|this, _: &keys::FocusLeft, window, cx| {
                this.panes.update(cx, |p, cx| p.focus_direction(SplitDirection::Left, window, cx))
            }))
            .on_action(cx.listener(|this, _: &keys::FocusRight, window, cx| {
                this.panes.update(cx, |p, cx| p.focus_direction(SplitDirection::Right, window, cx))
            }))
            .on_action(cx.listener(|this, _: &keys::FocusUp, window, cx| {
                this.panes.update(cx, |p, cx| p.focus_direction(SplitDirection::Up, window, cx))
            }))
            .on_action(cx.listener(|this, _: &keys::FocusDown, window, cx| {
                this.panes.update(cx, |p, cx| p.focus_direction(SplitDirection::Down, window, cx))
            }))
            .on_action(cx.listener(|this, _: &keys::ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &keys::OpenExtensions, window, cx| this.open_extensions(window, cx)))
            .on_action(cx.listener(|this, _: &keys::ZoomIn, window, cx| this.zoom(Some(1.), window, cx)))
            .on_action(cx.listener(|this, _: &keys::ZoomOut, window, cx| this.zoom(Some(-1.), window, cx)))
            .on_action(cx.listener(|this, _: &keys::ZoomReset, window, cx| this.zoom(None, window, cx)))
            .on_action(cx.listener(|this, _: &keys::NewWindow, _, cx| {
                let cwd = this.terminals.iter().rev().find_map(|t| t.upgrade()).and_then(|t| t.read(cx).cwd());
                crate::open_main_window(cwd, cx);
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.resizing_sidebar {
                    this.state.sidebar_width = f32::from(e.position.x).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_sidebar {
                        this.resizing_sidebar = false;
                        this.state.save();
                        cx.notify();
                    }
                }),
            )
            .child(title_bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(sidebar_w > 0.5, |d| {
                        d.child(
                            div()
                                .w(px(sidebar_w))
                                .h_full()
                                .flex_none()
                                .overflow_hidden()
                                .bg(p.sidebar_bg)
                                .opacity(sidebar_fade)
                                .child(div().w(px(self.state.sidebar_width)).h_full().child(self.tree.clone())),
                        )
                        .child(
                            div()
                                .id("sidebar-resize")
                                .w(px(5.))
                                .h_full()
                                .flex_none()
                                .flex()
                                .justify_center()
                                .cursor_col_resize()
                                .child(divider_v(cx))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.resizing_sidebar = true;
                                        cx.notify();
                                    }),
                                ),
                        )
                    })
                    .child(div().flex_1().min_w_0().h_full().child(self.panes.clone())),
            )
            .child(status_bar)
    }
}

/// A path as typed into a shell: quoted when it has spaces.
fn quote_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if s.contains(' ') { format!("\"{s}\" ") } else { format!("{s} ") }
}

/// The window's HWND (0 elsewhere or without one).
pub fn hwnd_of(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}
