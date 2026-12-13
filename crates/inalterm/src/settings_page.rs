//! The settings page, shown as a tab. Every control writes `inal_ui::Settings` at once (saved to
//! `%APPDATA%\inalterm\settings.toml` and applied live); nothing here keeps a copy of its own.
//!
//! Motion: sections rise in one after another when the page opens, segmented controls slide their pill, switches
//! slide their knob, all on springs (instant with animations off).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use inal_ui::icons::{IconName, icon};
use inal_ui::motion::{Clock, Motion, springs};
use inal_ui::{Settings, Theme, t};

use crate::shells;

/// A section of the page: its title, icon, and rows (label, hint, control).
type Section = (&'static str, IconName, Vec<(&'static str, Option<&'static str>, AnyElement)>);

pub enum SettingsEvent {
    OpenExtensions,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

type Setter = fn(&mut Settings, &str);

pub struct SettingsPage {
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    clock: Clock,
    opened: f64,
    motions: HashMap<&'static str, Motion>,
    fonts: Vec<SharedString>,
    slider: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: bool,
    _subs: Vec<Subscription>,
}

const WIDTH: f32 = 760.;
const LABEL_W: f32 = 230.;

impl SettingsPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_global::<Theme>(|_, cx| cx.notify()),
            cx.observe_global::<inal_zed::ZedStore>(|_, cx| cx.notify()),
            cx.observe_global::<shells::Shells>(|_, cx| cx.notify()),
        ];
        let mut clock = Clock::new();
        clock.tick(Instant::now());
        let opened = clock.now();
        Self {
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            clock,
            opened,
            motions: HashMap::new(),
            fonts: mono_fonts(cx),
            slider: Rc::new(Cell::new(None)),
            dragging: false,
            _subs: subs,
        }
    }

    /// A spring kept per control (a pill's place, a knob's place), moved to `target`.
    fn motion(&mut self, key: &'static str, target: f32, animate: bool) -> f32 {
        let now = self.clock.now();
        let m = self.motions.entry(key).or_insert_with(|| Motion::at(springs::LIVELY, target));
        m.set_target(target, now, animate);
        m.value(now)
    }

    fn any_running(&self) -> bool {
        let now = self.clock.now();
        self.motions.values().any(|m| m.running(now))
    }

    fn set_opacity_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(b) = self.slider.get() {
            let v = ((x - b.origin.x) / b.size.width).clamp(0., 1.);
            let v = (v * 100.).round() / 100.;
            Settings::update(cx, |s| s.terminal_opacity = v);
        }
    }

    fn segmented(&mut self, key: &'static str, options: &[(&'static str, &'static str)], current: &str, set: Setter, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx);
        let (p, animate) = (*theme.palette(), theme.animate());
        // each segment is as wide as its label; the pill glides to the chosen one and takes its width
        let widths: Vec<f32> = options.iter().map(|(_, l)| (l.chars().count() as f32 * 6.6 + 22.).max(44.)).collect();
        let idx = options.iter().position(|(v, _)| v.eq_ignore_ascii_case(current)).unwrap_or(0);
        let left: f32 = widths[..idx].iter().sum();
        let x = self.motion(key, left, animate);
        let w = self.motion(width_key(key), widths[idx], animate);
        let mut row = div()
            .relative()
            .flex()
            .flex_none()
            .h(px(30.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(p.tile_bg)
            .border_1()
            .border_color(p.divider)
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(2. + x))
                    .w(px(w))
                    .h(px(24.))
                    .rounded(px(6.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(Hsla { a: 0.5, ..p.accent })
                    .shadow(vec![BoxShadow { color: Hsla { a: 0.12, ..gpui_kit::black() }, offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false }]),
            );
        for (i, (value, label)) in options.iter().enumerate() {
            let value = *value;
            row = row.child(
                div()
                    .id(SharedString::from(format!("{key}-{i}")))
                    .relative()
                    .w(px(widths[i]))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .cursor_pointer()
                    .text_color(if i == idx { p.text } else { p.text_secondary })
                    .when(i == idx, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(*label)
                    .on_click(cx.listener(move |_, _, _, cx| Settings::update(cx, |s| set(s, value)))),
            );
        }
        row.into_any_element()
    }

    fn switch(&mut self, key: &'static str, on: bool, toggle: fn(&mut Settings), cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx);
        let (p, animate) = (*theme.palette(), theme.animate());
        let k = self.motion(key, if on { 1. } else { 0. }, animate);
        let t = k.clamp(0., 1.);
        let track = mix(p.tile_hover, p.accent, t);
        div()
            .id(key)
            .relative()
            .w(px(38.))
            .h(px(22.))
            .rounded_full()
            .bg(track)
            .border_1()
            .border_color(mix(p.border, p.accent, t))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(2. + 16. * k))
                    .size(px(16.))
                    .rounded_full()
                    .bg(mix(p.text_secondary, p.accent_text, t))
                    .shadow(vec![BoxShadow { color: Hsla { a: 0.25, ..gpui_kit::black() }, offset: point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false }]),
            )
            .on_click(cx.listener(move |_, _, _, cx| Settings::update(cx, toggle)))
            .into_any_element()
    }

    fn stepper(&self, id: &'static str, value: String, minus: fn(&mut Settings), plus: fn(&mut Settings), cx: &mut Context<Self>) -> AnyElement {
        let p = *Theme::get(cx).palette();
        let button = |id: SharedString, glyph: IconName, f: fn(&mut Settings), cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(26.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .active(|s| s.bg(p.pressed))
                .child(icon(glyph, px(13.), p.text_secondary))
                .on_click(cx.listener(move |_, _, _, cx| Settings::update(cx, f)))
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(p.tile_bg)
            .border_1()
            .border_color(p.divider)
            .child(button(format!("{id}-minus").into(), IconName::Minus, minus, cx))
            .child(div().w(px(58.)).text_center().text_sm().font_weight(FontWeight::MEDIUM).child(value))
            .child(button(format!("{id}-plus").into(), IconName::Plus, plus, cx))
            .into_any_element()
    }

    fn opacity_slider(&mut self, value: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx);
        let (p, animate) = (*theme.palette(), theme.animate());
        let fill = self.motion("opacity", value, animate && !self.dragging).clamp(0., 1.);
        let slot = self.slider.clone();
        let w = 220.;
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("opacity-track")
                    .relative()
                    .w(px(w))
                    .h(px(22.))
                    .cursor_pointer()
                    .child(canvas(move |b, _, _| slot.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
                    .child(div().absolute().left_0().right_0().top(px(9.)).h(px(4.)).rounded_full().bg(p.tile_hover))
                    .child(div().absolute().left_0().top(px(9.)).h(px(4.)).w(px(w * fill)).rounded_full().bg(p.accent))
                    .child(
                        div()
                            .absolute()
                            .top(px(3.))
                            .left(px(w * fill - 8.))
                            .size(px(16.))
                            .rounded_full()
                            .bg(p.card_bg)
                            .border_2()
                            .border_color(p.accent),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            this.dragging = true;
                            this.set_opacity_at(e.position.x, cx);
                        }),
                    ),
            )
            .child(div().w(px(40.)).text_sm().text_color(p.text_secondary).child(format!("{:.0}%", value * 100.)))
            .into_any_element()
    }

    fn chips(&self, items: Vec<Chip>, cx: &mut Context<Self>) -> AnyElement {
        let p = *Theme::get(cx).palette();
        let mut wrap = div().flex().flex_wrap().gap(px(6.)).max_w(px(WIDTH - LABEL_W - 40.));
        for (i, chip) in items.into_iter().enumerate() {
            let Chip { label, selected, swatch, font, run } = chip;
            wrap = wrap.child(
                div()
                    .id(("chip", i))
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(7.))
                    .border_1()
                    .text_xs()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(Hsla { a: 0.14, ..p.accent }).border_color(Hsla { a: 0.7, ..p.accent }).text_color(p.text))
                    .when(!selected, |d| d.bg(p.tile_bg).border_color(p.divider).text_color(p.text_secondary).hover(|s| s.bg(p.tile_hover).text_color(p.text)))
                    .when_some(swatch, |d, (bg, accent)| {
                        d.child(div().size(px(12.)).rounded(px(4.)).bg(bg).border_1().border_color(p.border).flex().items_center().justify_center().child(div().size(px(5.)).rounded_full().bg(accent)))
                    })
                    .when_some(font, |d, f| d.font_family(f).text_sm())
                    .child(label)
                    .when(selected, |d| d.child(icon(IconName::Check, px(12.), p.accent)))
                    .on_click(move |_, _, cx| run(cx)),
            );
        }
        wrap.into_any_element()
    }
}

/// The key of a segmented control's pill width (a second spring next to its place).
fn width_key(key: &'static str) -> &'static str {
    match key {
        "theme" => "theme-w",
        "backdrop" => "backdrop-w",
        "animations" => "animations-w",
        "cursor" => "cursor-w",
        "scrollback" => "scrollback-w",
        "language" => "language-w",
        _ => "other-w",
    }
}

struct Chip {
    label: SharedString,
    selected: bool,
    swatch: Option<(Hsla, Hsla)>,
    font: Option<SharedString>,
    run: Rc<dyn Fn(&mut App)>,
}

fn chip(label: impl Into<SharedString>, selected: bool, run: impl Fn(&mut App) + 'static) -> Chip {
    Chip { label: label.into(), selected, swatch: None, font: None, run: Rc::new(run) }
}

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }.into()
}

/// The monospace families installed here, best known first (each chip is drawn in its own font).
fn mono_fonts(cx: &App) -> Vec<SharedString> {
    const KNOWN: &[&str] = &[
        "Cascadia Mono", "Cascadia Code", "Consolas", "JetBrains Mono", "Fira Code", "Fira Mono", "Iosevka", "Hack",
        "Source Code Pro", "IBM Plex Mono", "Ubuntu Mono", "Roboto Mono", "Inconsolata", "Victor Mono", "Monaspace Neon",
        "Geist Mono", "Lucida Console", "Courier New",
    ];
    let all = cx.text_system().all_font_names();
    let mut out: Vec<SharedString> = KNOWN.iter().filter(|k| all.iter().any(|a| a == *k)).map(|k| SharedString::from(*k)).collect();
    for name in &all {
        let l = name.to_lowercase();
        let mono = l.contains(" mono") || l.ends_with(" code") || l.contains("nerd font mono") || l.contains("nf mono");
        if mono && !out.iter().any(|o| o.as_ref() == name) && out.len() < 24 {
            out.push(name.clone().into());
        }
    }
    let current = Settings::get(cx).font_family.clone();
    if !out.iter().any(|o| o.as_ref() == current) {
        out.insert(0, current.into());
    }
    out
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.clock.tick(Instant::now());
        let now = self.clock.now();
        let theme = Theme::get(cx);
        let p = *theme.palette();
        let animate = theme.animate();
        let s = Settings::get(cx).clone();

        // ---- appearance ----
        let applied = inal_zed::applied_theme(cx);
        let mut theme_chips = vec![chip(t!("rustyfiles' look"), applied.is_empty(), |cx| inal_zed::apply_theme("", cx))];
        for e in inal_zed::installed_themes(cx) {
            let name = e.name.to_string();
            let mut c = chip(e.name.clone(), e.applied, move |cx| inal_zed::apply_theme(&name, cx));
            c.swatch = Some((e.swatch.background, e.swatch.accent));
            theme_chips.push(c);
        }
        let theme_chips = self.chips(theme_chips, cx);
        let mut icon_chips = vec![chip(t!("Built-in"), s.zed_icon_theme.is_empty(), |cx| inal_zed::apply_icon_theme("", cx))];
        for e in inal_zed::installed_icon_themes(cx) {
            let name = e.name.to_string();
            icon_chips.push(chip(e.name.clone(), e.applied, move |cx| inal_zed::apply_icon_theme(&name, cx)));
        }
        let icon_chips = self.chips(icon_chips, cx);
        let mode = self.segmented(
            "theme",
            &[("inherit", t!("Follow rustyfiles")), ("system", t!("System")), ("light", t!("Light")), ("dark", t!("Dark")), ("black", t!("Black"))],
            &s.theme,
            |s, v| s.theme = v.into(),
            cx,
        );
        let backdrop = self.segmented(
            "backdrop",
            &[("inherit", t!("Follow rustyfiles")), ("glass", t!("HyperGlass")), ("mica", t!("Mica")), ("acrylic", t!("Acrylic")), ("solid", t!("Solid"))],
            &s.backdrop,
            |s, v| s.backdrop = v.into(),
            cx,
        );
        let opacity = self.opacity_slider(s.terminal_opacity, cx);
        let animations = self.segmented(
            "animations",
            &[("inherit", t!("Follow rustyfiles")), ("on", t!("On")), ("system", t!("Follow Windows")), ("off", t!("Off"))],
            &s.animations,
            |s, v| s.animations = v.into(),
            cx,
        );

        // ---- terminal ----
        let mut font_chips = Vec::new();
        for f in self.fonts.clone() {
            let name = f.to_string();
            let mut c = chip(f.clone(), s.font_family.eq_ignore_ascii_case(&f), move |cx| {
                let name = name.clone();
                Settings::update(cx, |s| s.font_family = name)
            });
            c.font = Some(f);
            font_chips.push(c);
        }
        let font_chips = self.chips(font_chips, cx);
        let font_size = self.stepper("font-size", format!("{}", s.font_size), |s| s.font_size = (s.font_size - 1.).round(), |s| s.font_size = (s.font_size + 1.).round(), cx);
        let line_height = self.stepper(
            "line-height",
            format!("{:.2}", s.line_height),
            |s| s.line_height = ((s.line_height - 0.05) * 100.).round() / 100.,
            |s| s.line_height = ((s.line_height + 0.05) * 100.).round() / 100.,
            cx,
        );
        let cursor = self.segmented(
            "cursor",
            &[("bar", t!("Bar")), ("block", t!("Block")), ("underline", t!("Underline"))],
            &s.cursor_style,
            |s, v| s.cursor_style = v.into(),
            cx,
        );
        let blink = self.switch("blink", s.cursor_blink, |s| s.cursor_blink = !s.cursor_blink, cx);
        let copy_on_select = self.switch("copy-on-select", s.copy_on_select, |s| s.copy_on_select = !s.copy_on_select, cx);
        let mut shell_chips = vec![chip(t!("Automatic"), s.default_shell.is_empty(), |cx| Settings::update(cx, |s| s.default_shell.clear()))];
        for sh in shells::list(cx).to_vec() {
            let id = sh.id.clone();
            shell_chips.push(chip(sh.name.clone(), s.default_shell == sh.id, move |cx| {
                let id = id.clone();
                Settings::update(cx, |s| s.default_shell = id)
            }));
        }
        let shell_chips = self.chips(shell_chips, cx);
        let scrollback = self.segmented(
            "scrollback",
            &[("1000", "1 000"), ("5000", "5 000"), ("10000", "10 000"), ("50000", "50 000"), ("100000", "100 000")],
            &s.scrollback.to_string(),
            |s, v| s.scrollback = v.parse().unwrap_or(10_000),
            cx,
        );

        // ---- file tree, language ----
        let follow = self.switch("follow", s.follow_cwd, |s| s.follow_cwd = !s.follow_cwd, cx);
        let tree_at_start = self.switch("tree-at-start", s.show_file_tree, |s| s.show_file_tree = !s.show_file_tree, cx);
        let hidden = self.switch("hidden", s.show_hidden, |s| s.show_hidden = !s.show_hidden, cx);
        let language = self.segmented(
            "language",
            &[("inherit", t!("Automatic")), ("en", "English"), ("tr", "Türkçe")],
            &s.language,
            |s, v| {
                s.language = v.into();
                // "inherit" falls back to rustyfiles' --lang, then Windows'
                inal_ui::i18n::init(Some(v), crate::LANG_ARG.get().and_then(|a| a.as_deref()));
            },
            cx,
        );

        let sections: Vec<Section> = vec![
            (
                t!("Appearance"),
                IconName::Palette,
                vec![
                    (t!("Theme"), Some(t!("Zed themes; more in Extensions")), theme_chips),
                    (t!("Colour mode"), Some(t!("Used while no Zed theme is applied")), mode),
                    (t!("Backdrop"), Some(t!("HyperGlass is rustyfiles' live glass")), backdrop),
                    (t!("Terminal opacity"), Some(t!("How much the terminal covers the backdrop")), opacity),
                    (t!("Icon theme"), Some(t!("File tree icons")), icon_chips),
                    (t!("Animations"), None, animations),
                ],
            ),
            (
                t!("Terminal"),
                IconName::SquareTerminal,
                vec![
                    (t!("Font"), None, font_chips),
                    (t!("Font size"), Some(t!("Ctrl+= and Ctrl+- change one terminal")), font_size),
                    (t!("Line height"), None, line_height),
                    (t!("Cursor"), None, cursor),
                    (t!("Blinking cursor"), None, blink),
                    (t!("Copy on select"), None, copy_on_select),
                    (t!("Default shell"), Some(t!("What a new tab starts")), shell_chips),
                    (t!("Scrollback"), Some(t!("Lines each terminal keeps")), scrollback),
                ],
            ),
            (
                t!("File tree"),
                IconName::FolderTree,
                vec![
                    (t!("Open at start"), Some(t!("Otherwise the logo or Ctrl+B opens it")), tree_at_start),
                    (t!("Follow the terminal's folder"), None, follow),
                    (t!("Show hidden files"), Some(t!("Dimmed when shown")), hidden),
                ],
            ),
            (t!("Language"), IconName::Languages, vec![(t!("Language"), None, language)]),
        ];

        // sections rise in one after another
        let since = (now - self.opened).max(0.);
        let mut settled = true;
        let mut body = div().w_full().max_w(px(WIDTH)).mx_auto().px(px(28.)).pt(px(26.)).pb(px(48.)).flex().flex_col().gap(px(22.));
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .size(px(42.))
                        .rounded(px(11.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(linear_gradient(135., linear_color_stop(p.accent, 0.), linear_color_stop(Hsla { l: (p.accent.l * 0.7), ..p.accent }, 1.)))
                        .child(icon(IconName::Settings, px(20.), p.accent_text)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(t!("Settings")))
                        .child(
                            div()
                                .id("settings-file")
                                .text_xs()
                                .text_color(p.text_tertiary)
                                .cursor_pointer()
                                .hover(|s| s.text_color(p.accent))
                                .child(inal_ui::paths::settings_file().display().to_string())
                                .on_click(|_, _, cx| cx.open_with_system(&inal_ui::paths::settings_file())),
                        ),
                ),
        );
        for (i, (title, glyph, rows)) in sections.into_iter().enumerate() {
            let (v, vel) = if animate { springs::LIVELY.eval(0., 0., 1., (since - i as f64 * 0.05).max(0.)) } else { (1., 0.) };
            if animate && ((1. - v).abs() > 0.002 || vel.abs() > 0.01) {
                settled = false;
            }
            let v = v as f32;
            let mut card = div().flex().flex_col().rounded(px(12.)).bg(p.card_bg).border_1().border_color(p.divider);
            let n = rows.len();
            for (j, (label, hint, control)) in rows.into_iter().enumerate() {
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .px(px(16.))
                        .py(px(12.))
                        .when(j + 1 < n, |d| d.border_b_1().border_color(p.divider))
                        .child(
                            div()
                                .w(px(LABEL_W))
                                .flex_none()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_sm().child(label))
                                .when_some(hint, |d, h| d.child(div().text_xs().text_color(p.text_tertiary).child(h))),
                        )
                        .child(div().flex_1().min_w_0().flex().justify_end().child(control)),
                );
            }
            body = body.child(
                div()
                    .relative()
                    .top(px((1. - v) * 18.))
                    .opacity(v.clamp(0., 1.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(4.))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_secondary)
                            .child(icon(glyph, px(13.), p.accent))
                            .child(title.to_uppercase()),
                    )
                    .child(card),
            );
        }
        body = body.child(
            div()
                .id("browse-themes")
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .h(px(36.))
                .rounded(px(9.))
                .border_1()
                .border_color(p.divider)
                .text_sm()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .child(icon(IconName::Puzzle, px(14.), p.accent))
                .child(t!("Browse themes and icon themes"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::OpenExtensions))),
        );

        if !settled || self.any_running() {
            window.request_animation_frame();
        }

        div()
            .id("settings-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(p.content_bg)
            .text_color(p.text)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.dragging && e.pressed_button == Some(MouseButton::Left) {
                    this.set_opacity_at(e.position.x, cx);
                } else if this.dragging {
                    this.dragging = false;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = false))
            .child(body)
    }
}
