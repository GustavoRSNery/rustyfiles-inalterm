#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! inalterm: a terminal built with GPUI, an add-on of rustyfiles.

mod app;
mod args;
mod glass;
mod items;
mod keys;
mod state;

use std::path::PathBuf;

use futures::StreamExt as _;
use gpui_kit::component::TitleBar;
use gpui_kit::*;
use inal_ui::look::{self, ThemePref};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args = args::parse(std::env::args().skip(1));
    let theme_arg = args.theme.as_deref().map(ThemePref::from_setting);
    // rustyfiles' and inalterm's settings, the theme folder and the accent: small files read once before the window
    // opens, so its first frame is already in the right colours; a thread keeps them live after that.
    let first = look::watch::read_now(theme_arg);
    inal_ui::i18n::init(Some(&first.settings.language), args.lang.as_deref());
    let cwd = args.cwd.clone();

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        inal_ui::theme::init(&first, look::is_dark(cx.window_appearance()), cx);
        inal_zed::init(cx);
        keys::bind_keys(cx);
        cx.on_action(|_: &keys::Quit, cx| cx.quit());

        let mut updates = look::watch::watch(theme_arg, first.clone());
        cx.spawn(async move |cx| {
            while let Some(update) = updates.next().await {
                cx.update(|cx| inal_ui::theme::apply_update(update, cx));
            }
        })
        .detach();

        // several windows may be open; the app ends with the last one
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        open_main_window(cwd.clone(), cx);
        cx.activate(true);
    });
}

/// Opens a main window: where the last one was (if that place is still on a screen), else centred.
pub fn open_main_window(cwd: Option<PathBuf>, cx: &mut App) {
    let saved = state::State::load();
    let screens: Vec<state::Rect> = cx
        .displays()
        .iter()
        .map(|d| {
            let b = d.bounds();
            state::Rect {
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                w: f32::from(b.size.width),
                h: f32::from(b.size.height),
            }
        })
        .collect();
    // a second window opens a little lower and to the right of the saved place
    let offset = if cx.windows().is_empty() { 0. } else { 28. * cx.windows().len() as f32 };
    let place = saved.window.and_then(|w| state::fit(&w, &screens).map(|r| (r, w.maximized)));
    let window_bounds = match place {
        Some((r, maximized)) => {
            let b = Bounds::new(point(px(r.x + offset), px(r.y + offset)), size(px(r.w), px(r.h)));
            if maximized && offset == 0. { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
        }
        None => WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(state::DEFAULT_WIDTH), px(state::DEFAULT_HEIGHT)),
            cx,
        )),
    };
    // gpui-kit's title bar draws the caption itself (in the palette's colours) and moves the window
    let base = TitleBar::window_options();
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        window_min_size: Some(size(px(state::MIN_WIDTH), px(state::MIN_HEIGHT))),
        titlebar: base.titlebar.map(|t| TitlebarOptions { title: Some("inalterm".into()), ..t }),
        window_background: inal_ui::Theme::get(cx).look.material,
        ..base
    };
    let result = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| app::Workspace::new(cwd, saved, window, cx)));
    if let Err(e) = result {
        log::error!("could not open a window: {e}");
    }
}
