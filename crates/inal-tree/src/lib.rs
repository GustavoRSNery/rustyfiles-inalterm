//! inal-tree: the VS Code-like file tree in the sidebar.
//!
//! FOUNDATION STUB: the public API is final; the body lists the root folder's entries (read off the UI thread),
//! without expanding, icons themes or a context menu. The real tree (lazy expansion, virtual list, file watching,
//! keyboard navigation, drag a path into the terminal, icon themes through inal-zed) lands here next.

use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use inal_ui::Theme;
use inal_ui::icons::{icon, names};

#[derive(Clone, Debug, PartialEq)]
pub enum FileTreeEvent {
    /// Open the file (with the system's program, or in the app).
    OpenFile(PathBuf),
    /// Type the path into the active terminal.
    InsertPath(PathBuf),
    /// Start a terminal in this folder.
    OpenTerminalHere(PathBuf),
}

#[derive(Clone, Debug)]
struct Entry {
    path: PathBuf,
    name: SharedString,
    is_dir: bool,
}

pub struct FileTree {
    root: PathBuf,
    entries: Vec<Entry>,
    focus_handle: FocusHandle,
    selected: Option<PathBuf>,
    _load: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<FileTreeEvent> for FileTree {}

impl Focusable for FileTree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn read_dir(root: &Path) -> Vec<Entry> {
    let mut v: Vec<Entry> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let path = e.path();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            let name = e.file_name().to_string_lossy().to_string().into();
            Entry { path, name, is_dir }
        })
        .collect();
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

impl FileTree {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.observe_global::<Theme>(|_, cx| cx.notify())];
        let mut this =
            Self { root: PathBuf::new(), entries: Vec::new(), focus_handle: cx.focus_handle(), selected: None, _load: None, _subs: subs };
        this.load(root, cx);
        this
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Shows another folder.
    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if root != self.root {
            self.load(root, cx);
        }
    }

    /// Selects `path` and scrolls it into view, expanding its parents.
    pub fn reveal(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.selected = Some(path);
        cx.notify();
    }

    fn load(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.root = root.clone();
        self.entries.clear();
        let read = cx.background_spawn(async move { read_dir(&root) });
        self._load = Some(cx.spawn(async move |this, cx| {
            let entries = read.await;
            let _ = this.update(cx, |this, cx| {
                this.entries = entries;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for FileTree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Theme::get(cx).palette();
        let root_name: SharedString = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| self.root.display().to_string())
            .into();
        let mut list = div().id("file-tree-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().px(px(6.));
        for (i, e) in self.entries.iter().enumerate() {
            let path = e.path.clone();
            let is_dir = e.is_dir;
            let selected = self.selected.as_ref() == Some(&e.path);
            list = list.child(
                div()
                    .id(("entry", i))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .text_sm()
                    .text_color(p.text)
                    .when(selected, |d| d.bg(p.selection))
                    .hover(move |s| s.bg(p.hover))
                    .cursor_pointer()
                    .child(icon(if is_dir { names::FOLDER } else { names::FILE }, px(14.), p.text_secondary))
                    .child(div().truncate().child(e.name.clone()))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        this.selected = Some(path.clone());
                        if ev.click_count() >= 2 {
                            cx.emit(if is_dir {
                                FileTreeEvent::OpenTerminalHere(path.clone())
                            } else {
                                FileTreeEvent::OpenFile(path.clone())
                            });
                        }
                        cx.notify();
                    })),
            );
        }
        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(32.))
                    .px(px(14.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_secondary)
                    .child(root_name.to_uppercase()),
            )
            .child(list)
    }
}
