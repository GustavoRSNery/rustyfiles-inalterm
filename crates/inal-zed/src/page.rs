//! The Extensions page: a gallery of Zed's theme and icon theme extensions.
//!
//! Search, three tabs (Themes, Icon Themes, Installed) under a sliding pill, and cards that fade and rise in one after
//! another, lift under the pointer, and show a live preview once installed: a small terminal painted in the theme's
//! colours, or a file tree in the icon theme's icons. Resting on a theme chip previews it on the whole window; moving
//! away puts the applied theme back, a click keeps it.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use inal_ui::icons::{IconName, icon};
use inal_ui::look::Palette;
use inal_ui::motion::{Clock, Motion, ease, springs};
use inal_ui::{Theme, t};

use crate::extension::Installed;
use crate::icon_image::icon_img;
use crate::icon_theme::IconTheme;
use crate::registry::{CatalogEntry, short_count};
use crate::store::{self, BUILTIN_ID, CatalogStatus, Op, ThemeEntry, ZedStore};
use crate::theme::Swatch;

const CARD_W: f32 = 316.;
const PREVIEW_H: f32 = 104.;
const TAB_W: f32 = 128.;
/// Cards shown at first and added by "Show more".
const PAGE: usize = 48;
/// Seconds between two cards starting to appear, and the most cards that wait their turn.
const STAGGER: f64 = 0.032;
const STAGGER_MAX: usize = 14;
/// How long the pointer rests on a theme chip before the window previews it.
const PREVIEW_DELAY: Duration = Duration::from_millis(380);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Themes,
    IconThemes,
    Installed,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Themes, Tab::IconThemes, Tab::Installed];

    fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Themes => t!("Themes"),
            Tab::IconThemes => t!("Icon Themes"),
            Tab::Installed => t!("Installed"),
        }
    }
}

/// One card's fixed facts (what changes while it shows is read from the store at render).
#[derive(Clone, Debug)]
struct Card {
    id: SharedString,
    name: SharedString,
    author: SharedString,
    description: SharedString,
    version: SharedString,
    downloads: Option<u64>,
    themes: bool,
    icons: bool,
    builtin: bool,
}

impl Card {
    fn from_catalog(e: &CatalogEntry) -> Self {
        Card {
            id: e.id.clone().into(),
            name: e.name.clone().into(),
            author: e.author().to_string().into(),
            description: e.description.clone().into(),
            version: e.version.clone().into(),
            downloads: Some(e.download_count),
            themes: e.has_themes(),
            icons: e.has_icon_themes(),
            builtin: false,
        }
    }

    fn from_installed(i: &Installed, catalog: Option<&CatalogEntry>) -> Self {
        let m = &i.manifest;
        Card {
            id: m.id.clone().into(),
            name: m.name.clone().into(),
            author: m.authors.first().map(|a| a.split('<').next().unwrap_or(a).trim().to_string()).unwrap_or_default().into(),
            description: m.description.clone().unwrap_or_default().into(),
            version: m.version.clone().into(),
            downloads: catalog.map(|c| c.download_count),
            themes: !i.themes.is_empty(),
            icons: !i.icon_themes.is_empty(),
            builtin: false,
        }
    }

    fn builtin() -> Self {
        Card {
            id: BUILTIN_ID.into(),
            name: "Inal".into(),
            author: "inalterm".into(),
            description: t!("inalterm's own night and day themes. Always here, even offline.").into(),
            version: env!("CARGO_PKG_VERSION").into(),
            downloads: None,
            themes: true,
            icons: false,
            builtin: true,
        }
    }

    fn matches(&self, q: &str) -> bool {
        q.is_empty()
            || [&self.name, &self.id, &self.author, &self.description].iter().any(|s| s.to_lowercase().contains(q))
    }
}

fn build_cards(s: &ZedStore, tab: Tab, q: &str) -> Vec<Card> {
    let mut out = Vec::new();
    match tab {
        Tab::Themes => {
            out.push(Card::builtin());
            out.extend(s.catalog.iter().filter(|e| e.has_themes()).map(Card::from_catalog));
        }
        Tab::IconThemes => out.extend(s.catalog.iter().filter(|e| e.has_icon_themes()).map(Card::from_catalog)),
        Tab::Installed => {
            out.push(Card::builtin());
            out.extend(s.installed.iter().map(|i| Card::from_installed(i, s.catalog.iter().find(|c| c.id == i.id()))));
        }
    }
    out.retain(|c| c.matches(q));
    out
}

pub struct ExtensionsPage {
    focus_handle: FocusHandle,
    search: Entity<InputState>,
    query: String,
    tab: Tab,
    clock: Clock,
    /// The tab pill's position, in tabs.
    pill: Motion,
    /// When the cards started to appear, and the first card that takes part (the ones before show at once).
    appear_at: f64,
    appear_from: usize,
    shown: usize,
    lifts: HashMap<SharedString, Motion>,
    bars: HashMap<SharedString, Motion>,
    /// The theme chip the pointer rests on, and the timer that previews it.
    hover_chip: Option<SharedString>,
    preview_task: Option<Task<()>>,
    cards: Rc<Vec<Card>>,
    cards_key: Option<(u64, Tab, String)>,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl ExtensionsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search themes and icon themes")));
        let subs = vec![
            cx.observe_global::<Theme>(|_, cx| cx.notify()),
            cx.observe_global::<ZedStore>(|_, cx| cx.notify()),
            cx.subscribe_in(&search, window, |this, input, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let q = input.read(cx).value().trim().to_lowercase();
                    if q != this.query {
                        this.query = q;
                        this.shown = PAGE;
                        this.restart_appear(0);
                        cx.notify();
                    }
                }
            }),
            // closing the page mid-preview puts the applied theme back
            cx.on_release(|_, cx| store::preview_theme(None, cx)),
        ];
        store::ensure_catalog(cx);
        Self {
            focus_handle: cx.focus_handle(),
            search,
            query: String::new(),
            tab: Tab::Themes,
            clock: Clock::new(),
            pill: Motion::at(springs::LIVELY, 0.0),
            appear_at: 0.0,
            appear_from: 0,
            shown: PAGE,
            lifts: HashMap::new(),
            bars: HashMap::new(),
            hover_chip: None,
            preview_task: None,
            cards: Rc::new(Vec::new()),
            cards_key: None,
            scroll: ScrollHandle::new(),
            _subs: subs,
        }
    }

    fn restart_appear(&mut self, from: usize) {
        self.appear_at = self.clock.now();
        self.appear_from = from;
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == self.tab {
            return;
        }
        self.tab = tab;
        self.pill.set_target(tab.index() as f32, self.clock.now(), inal_ui::motion::animate(cx));
        self.shown = PAGE;
        self.restart_appear(0);
        self.scroll.set_offset(point(px(0.), px(0.)));
        if tab == Tab::Installed {
            // nothing to fetch for what is on disk
        } else {
            store::ensure_catalog(cx);
        }
        cx.notify();
    }

    fn refresh_cards(&mut self, cx: &App) {
        let s = cx.global::<ZedStore>();
        let key = (s.generation, self.tab, self.query.clone());
        if self.cards_key.as_ref() != Some(&key) {
            self.cards = Rc::new(build_cards(s, self.tab, &self.query));
            self.cards_key = Some(key);
        }
    }

    fn hover_chip(&mut self, name: SharedString, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hover_chip = Some(name.clone());
            self.preview_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREVIEW_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    if this.hover_chip.as_ref() == Some(&name) {
                        store::preview_theme(Some(&name), cx);
                    }
                });
            }));
        } else if self.hover_chip.as_ref() == Some(&name) {
            self.hover_chip = None;
            self.preview_task = None;
            store::preview_theme(None, cx);
        }
        cx.notify();
    }

    fn set_lift(&mut self, id: SharedString, hovered: bool, cx: &mut Context<Self>) {
        let now = self.clock.now();
        let animate = inal_ui::motion::animate(cx);
        self.lifts.entry(id).or_insert_with(|| Motion::at(springs::SNAPPY, 0.0)).set_target(
            if hovered { 1.0 } else { 0.0 },
            now,
            animate,
        );
        cx.notify();
    }
}

impl Focusable for ExtensionsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Everything a card needs from the store right now.
struct Live {
    installed: Option<Arc<Installed>>,
    op: Option<Op>,
    update: Option<SharedString>,
    themes: Vec<ThemeEntry>,
    icon_themes: Vec<Arc<IconTheme>>,
    applied_icons: SharedString,
}

fn live(s: &ZedStore, id: &str) -> Live {
    let installed = s.installed(id).cloned();
    Live {
        op: s.ops.get(id).cloned(),
        update: s.update_for(id).map(|c| c.version.clone().into()),
        themes: if id == BUILTIN_ID || installed.is_some() { s.themes_of(id) } else { Vec::new() },
        icon_themes: installed.as_ref().map(|i| i.icon_themes.clone()).unwrap_or_default(),
        applied_icons: s.applied_icons().to_string().into(),
        installed,
    }
}

/// A short name for a theme inside its family ("Catppuccin Mocha" in "Catppuccin" is "Mocha").
fn short_name<'a>(name: &'a str, family: &str) -> &'a str {
    name.strip_prefix(family).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(name)
}

/// A colour for a name, the same every time: the hue of a card's placeholder.
fn hue_of(id: &str) -> f32 {
    let h = id.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    (h % 360) as f32 / 360.0
}

fn shadow(color: Hsla, y: f32, blur: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}

/// A small text button in the house look. `primary` fills it with the accent.
fn button(id: impl Into<ElementId>, label: &str, glyph: Option<IconName>, primary: bool, p: &Palette) -> Stateful<Div> {
    let (bg, fg, hover) = if primary {
        (p.accent, p.accent_text, Hsla { l: (p.accent.l + if p.dark { 0.06 } else { -0.06 }).clamp(0., 1.), ..p.accent })
    } else {
        (p.tile_bg, p.text, p.tile_hover)
    };
    let pressed = p.pressed;
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(28.))
        .px(px(12.))
        .rounded(px(7.))
        .bg(bg)
        .when(!primary, |d| d.border_1().border_color(p.border))
        .text_color(fg)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(if primary { bg } else { pressed }).opacity(0.85))
        .when_some(glyph, |d, g| d.child(icon(g, px(14.), fg)))
        .child(label.to_string())
}

impl ExtensionsPage {
    fn render_header(&mut self, now: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *Theme::get(cx).palette();
        let s = cx.global::<ZedStore>();
        let status = s.status.clone();
        let fetched_at = s.fetched_at;
        let counts = [
            1 + s.catalog.iter().filter(|e| e.has_themes()).count(),
            s.catalog.iter().filter(|e| e.has_icon_themes()).count(),
            1 + s.installed.len(),
        ];
        let pill_x = self.pill.value(now) * TAB_W;

        let status_chip: AnyElement = match &status {
            CatalogStatus::Loading => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(p.text_secondary)
                .child(
                    icon(IconName::LoaderCircle, px(14.), p.accent)
                        .with_transformation(Transformation::rotate(radians((now * 5.0) as f32))),
                )
                .child(t!("Updating the library…"))
                .into_any_element(),
            CatalogStatus::Failed(_) => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(p.text_secondary)
                .child(icon(IconName::CloudOff, px(14.), p.danger))
                .child(t!("Offline"))
                .into_any_element(),
            _ => div()
                .text_color(p.text_tertiary)
                .when_some(fetched_at, |d, at| d.child(ago(at)))
                .into_any_element(),
        };

        let tabs = div()
            .relative()
            .flex()
            .h(px(34.))
            .p(px(3.))
            .rounded(px(10.))
            .bg(p.tile_bg)
            .border_1()
            .border_color(p.border)
            .child(
                // the pill slides under the labels
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3. + pill_x))
                    .w(px(TAB_W))
                    .h(px(26.))
                    .rounded(px(7.))
                    .bg(Hsla { a: if p.dark { 0.22 } else { 0.16 }, ..p.accent })
                    .border_1()
                    .border_color(Hsla { a: 0.45, ..p.accent })
                    .shadow(vec![shadow(Hsla { a: 0.25, ..p.accent }, 2., 10.)]),
            )
            .children(Tab::ALL.iter().enumerate().map(|(i, tab)| {
                let tab = *tab;
                let active = tab == self.tab;
                div()
                    .id(("ext-tab", i))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .w(px(TAB_W))
                    .h(px(26.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(if active { p.text } else { p.text_secondary })
                    .when(!active, |d| d.hover(move |s| s.text_color(p.text)))
                    .child(tab.label())
                    .child(
                        div()
                            .px(px(6.))
                            .rounded(px(8.))
                            .text_size(px(10.5))
                            .bg(if active { Hsla { a: 0.25, ..p.accent } } else { p.hover })
                            .text_color(if active { p.text } else { p.text_tertiary })
                            .child(counts[i].to_string()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tab(tab, cx)))
            }));

        let refresh = inal_ui::widgets::icon_button("ext-refresh", IconName::RefreshCw)
            .tooltip(t!("Refresh the library"))
            .disabled(status == CatalogStatus::Loading)
            .on_click(|_, _, cx| store::refresh_catalog(cx));

        let _ = window;
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .px(px(32.))
            .pt(px(28.))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(44.))
                            .rounded(px(12.))
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(hsla(0.68, 0.75, 0.62, 1.), 0.),
                                linear_color_stop(hsla(0.52, 0.85, 0.55, 1.), 1.),
                            ))
                            .shadow(vec![shadow(hsla(0.6, 0.8, 0.5, 0.35), 4., 16.)])
                            .child(icon(IconName::SwatchBook, px(22.), hsla(0., 0., 1., 0.95))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(p.text).child(t!("Extensions")))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.text_secondary)
                                    .child(t!("Themes and icon themes from Zed's extension library")),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Input::new(&self.search)
                            .small()
                            .w(px(280.))
                            .prefix(icon(IconName::Search, px(14.), p.text_tertiary))
                            .cleanable(true),
                    )
                    .child(refresh),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(tabs)
                    .child(div().flex_1())
                    .child(div().text_size(px(12.)).child(status_chip)),
            )
            .into_any_element()
    }

    fn render_banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let p = *Theme::get(cx).palette();
        let s = cx.global::<ZedStore>();
        let CatalogStatus::Failed(err) = &s.status else { return None };
        if s.catalog.is_empty() || self.tab == Tab::Installed {
            return None;
        }
        let when = s.fetched_at.map(ago).unwrap_or_default();
        Some(
            div()
                .mx(px(32.))
                .mb(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(Hsla { a: 0.10, ..p.danger })
                .border_1()
                .border_color(Hsla { a: 0.30, ..p.danger })
                .text_size(px(12.5))
                .text_color(p.text)
                .child(icon(IconName::CloudOff, px(16.), p.danger))
                .child(
                    div()
                        .flex_1()
                        .child(inal_ui::i18n::fill(t!("Can't reach Zed's library; showing the list saved {when}."), &[("when", &when)]))
                        .child(div().text_size(px(11.)).text_color(p.text_tertiary).truncate().child(err.clone())),
                )
                .child(button("ext-retry", t!("Retry"), Some(IconName::RotateCcw), false, &p).on_click(|_, _, cx| store::refresh_catalog(cx)))
                .into_any_element(),
        )
    }

    fn render_body(&mut self, now: f64, animate: bool, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let p = *Theme::get(cx).palette();
        let (status, catalog_empty) = {
            let s = cx.global::<ZedStore>();
            (s.status.clone(), s.catalog.is_empty())
        };
        let cards = self.cards.clone();
        let only_builtin = cards.iter().all(|c| c.builtin);
        let waiting = self.tab != Tab::Installed && catalog_empty;

        // the library isn't here yet: skeletons while it loads, a friendly state when it can't
        if waiting && matches!(status, CatalogStatus::Loading | CatalogStatus::Idle) {
            let pulse = if animate { 0.55 + 0.45 * (now * std::f64::consts::TAU / 1.4).sin().abs() as f32 } else { 0.8 };
            let builtin = cards.iter().position(|c| c.builtin).map(|i| self.render_card(&cards[i], i, now, animate, window, cx));
            let grid = div()
                .flex()
                .flex_wrap()
                .gap(px(16.))
                .children(builtin)
                .children((0..8).map(|i| skeleton(i, pulse, &p)));
            return (grid.into_any_element(), animate);
        }
        if waiting && let CatalogStatus::Failed(err) = &status {
            let builtin = cards.iter().position(|c| c.builtin).map(|i| self.render_card(&cards[i], i, now, animate, window, cx));
            let el = div()
                .flex()
                .flex_col()
                .gap(px(24.))
                .children(builtin.map(|b| div().flex().child(b)))
                .child(empty_state(
                    IconName::CloudOff,
                    t!("Zed's library is out of reach"),
                    &format!("{} {}", t!("Check the connection and try again. Installed themes keep working."), err),
                    Some(button("ext-retry-big", t!("Try again"), Some(IconName::RotateCcw), true, &p).on_click(|_, _, cx| store::refresh_catalog(cx)).into_any_element()),
                    &p,
                ));
            return (el.into_any_element(), false);
        }
        if cards.is_empty() || (only_builtin && !self.query.is_empty() && cards.is_empty()) {
            let msg = if self.query.is_empty() {
                t!("Nothing here yet").to_string()
            } else {
                inal_ui::i18n::fill(t!("No matches for “{query}”"), &[("query", &self.query)])
            };
            let hint = if self.tab == Tab::Installed {
                t!("Install a theme from the Themes tab and it shows up here.")
            } else {
                t!("Try another word, or look in the other tab.")
            };
            return (empty_state(IconName::Search, &msg, hint, None, &p), false);
        }

        let total = cards.len();
        let shown = self.shown.min(total);
        let mut moving = false;
        let mut grid = div().flex().flex_wrap().gap(px(16.));
        for (i, card) in cards.iter().take(shown).enumerate() {
            let el = self.render_card(card, i, now, animate, window, cx);
            moving |= self.card_moving(i, now, animate) || self.lifts.get(&card.id).is_some_and(|m| m.running(now));
            grid = grid.child(el);
        }
        let more = (shown < total).then(|| {
            div().flex().justify_center().pt(px(20.)).child(
                button("ext-more", &inal_ui::i18n::fill(t!("Show more ({n})"), &[("n", &(total - shown).to_string())]), Some(IconName::ChevronDown), false, &p)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.restart_appear(this.shown);
                        this.shown += PAGE;
                        cx.notify();
                    })),
            )
        });
        (div().flex().flex_col().child(grid).children(more).into_any_element(), moving)
    }

    /// How far card `i` has come in: 0 hidden, 1 in place.
    fn appear(&self, i: usize, now: f64, animate: bool) -> f32 {
        if !animate || i < self.appear_from {
            return 1.0;
        }
        let k = (i - self.appear_from).min(STAGGER_MAX) as f64;
        let t = now - self.appear_at - k * STAGGER;
        if t <= 0.0 {
            return 0.0;
        }
        let (x, _) = springs::LIVELY.eval(0.0, 0.0, 1.0, t);
        x as f32
    }

    fn card_moving(&self, i: usize, now: f64, animate: bool) -> bool {
        animate && i >= self.appear_from && now - self.appear_at < STAGGER_MAX as f64 * STAGGER + 1.2
    }

    fn render_card(&mut self, card: &Card, ix: usize, now: f64, animate: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *Theme::get(cx).palette();
        let mono = Theme::get(cx).fonts.mono_family.clone();
        let lv = live(cx.global::<ZedStore>(), &card.id);

        let appear = self.appear(ix, now, animate);
        let fade_t = if animate && ix >= self.appear_from {
            let k = (ix - self.appear_from).min(STAGGER_MAX) as f64;
            ease::ease_out_cubic(((now - self.appear_at - k * STAGGER) / 0.30).clamp(0.0, 1.0) as f32)
        } else {
            1.0
        };
        let lift = self.lifts.get(&card.id).map(|m| m.value(now)).unwrap_or(0.0);
        let rise = (1.0 - appear) * 18.0 - lift * 3.0;

        // which of its themes the preview paints: the chip under the pointer, the applied one, one of the window's
        // brightness, the first
        let preview_theme: Option<&ThemeEntry> = lv
            .themes
            .iter()
            .find(|t| self.hover_chip.as_ref() == Some(&t.name))
            .or_else(|| lv.themes.iter().find(|t| t.applied))
            .or_else(|| lv.themes.iter().find(|t| t.dark == p.dark))
            .or(lv.themes.first());
        let preview_icons: Option<&Arc<IconTheme>> = lv
            .icon_themes
            .iter()
            .find(|t| t.name == lv.applied_icons.as_ref())
            .or_else(|| lv.icon_themes.iter().find(|t| t.dark == p.dark))
            .or(lv.icon_themes.first());

        let preview: AnyElement = if let Some(t) = preview_theme {
            terminal_preview(&t.swatch, mono)
        } else if let Some(it) = preview_icons {
            icon_preview(it, &p)
        } else {
            placeholder(card, &p)
        };

        let accent_ring = Hsla { a: 0.18 + 0.32 * lift, ..p.accent };
        let any_applied = lv.themes.iter().any(|t| t.applied) || lv.icon_themes.iter().any(|t| t.name == lv.applied_icons.as_ref());
        let border = if any_applied { Hsla { a: 0.65, ..p.accent } } else if lift > 0.01 { accent_ring } else { p.border };
        let card_bg = Hsla { a: 1.0, ..p.card_bg };

        let id = card.id.clone();
        let mut el = div()
            .id(SharedString::from(format!("ext-card-{}", card.id)))
            .relative()
            .top(px(rise))
            .opacity(fade_t)
            .w(px(CARD_W))
            .flex()
            .flex_col()
            .rounded(px(14.))
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .shadow(vec![
                shadow(hsla(0., 0., 0., if p.dark { 0.30 } else { 0.08 } + 0.10 * lift), 2. + 8. * lift, 8. + 18. * lift),
            ])
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_lift(id.clone(), *hovered, cx)))
            .child(div().h(px(PREVIEW_H)).w_full().overflow_hidden().child(preview));

        // name, badges, author and downloads
        let badge = |text: &str, color: Hsla| {
            div()
                .flex_none()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(5.))
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .bg(Hsla { a: 0.16, ..color })
                .text_color(color)
                .child(text.to_string())
        };
        let mut title = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(card.name.clone()));
        if card.builtin {
            title = title.child(badge(t!("Built-in"), p.accent));
        } else if lv.installed.is_some() {
            title = title.child(badge(t!("Installed"), p.accent));
        }
        if card.themes && card.icons {
            title = title.child(badge(t!("Icons"), p.text_secondary));
        }
        let mut meta = div().flex().items_center().gap(px(10.)).text_size(px(11.5)).text_color(p.text_tertiary);
        if !card.author.is_empty() {
            meta = meta.child(div().min_w_0().truncate().child(card.author.clone()));
        }
        if let Some(n) = card.downloads {
            meta = meta.child(
                div().flex().flex_none().items_center().gap(px(3.)).child(icon(IconName::Download, px(11.), p.text_tertiary)).child(short_count(n)),
            );
        }
        if !card.version.is_empty() {
            meta = meta.child(div().flex_none().child(format!("v{}", card.version)));
        }

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(14.))
            .pt(px(12.))
            .pb(px(14.))
            .child(title)
            .child(meta)
            .child(
                div()
                    .h(px(34.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(p.text_secondary)
                    .line_clamp(2)
                    .child(if card.description.is_empty() { SharedString::from(t!("No description.")) } else { card.description.clone() }),
            );

        // the themes inside: chips to preview (rest on one) and apply (click)
        if !lv.themes.is_empty() {
            let family = lv.themes[0].family.clone();
            let mut chips = div().flex().flex_wrap().gap(px(6.)).pt(px(2.));
            const MAX_CHIPS: usize = 6;
            for th in lv.themes.iter().take(MAX_CHIPS) {
                chips = chips.child(self.theme_chip(th, &family, &p, cx));
            }
            if lv.themes.len() > MAX_CHIPS {
                chips = chips.child(
                    div().h(px(24.)).px(px(8.)).flex().items_center().text_size(px(11.)).text_color(p.text_tertiary).child(format!("+{}", lv.themes.len() - MAX_CHIPS)),
                );
            }
            body = body.child(chips);
        }
        if !lv.icon_themes.is_empty() {
            let mut chips = div().flex().flex_wrap().gap(px(6.)).pt(px(2.));
            for it in lv.icon_themes.iter().take(6) {
                let applied = it.name == lv.applied_icons.as_ref();
                let name: SharedString = it.name.clone().into();
                let n2 = name.clone();
                chips = chips.child(
                    chip_base(SharedString::from(format!("ic-{name}")), applied, &p)
                        .when_some(it.icon_for(std::path::Path::new("x"), true, false), |d, f| d.child(icon_img(f, px(13.))))
                        .child(short_name(&it.name, &it.family).to_string())
                        .when(applied, |d| d.child(icon(IconName::Check, px(12.), p.accent)))
                        .on_click(move |_, _, cx| {
                            store::apply_icon_theme(if applied { "" } else { &n2 }, cx);
                        }),
                );
            }
            body = body.child(chips);
        }

        // actions
        let mut actions = div().flex().items_center().gap(px(8.)).pt(px(4.));
        match &lv.op {
            Some(Op::Installing(prog)) => {
                let bar = self.bars.entry(card.id.clone()).or_insert_with(|| Motion::at(springs::SMOOTH, 0.0));
                bar.set_target(*prog, now, animate);
                let v = bar.value(now).clamp(0.0, 1.0);
                actions = actions.child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(28.))
                        .rounded(px(7.))
                        .overflow_hidden()
                        .bg(Hsla { a: 0.14, ..p.accent })
                        .child(div().absolute().top_0().left_0().h_full().w(relative(v)).bg(Hsla { a: 0.55, ..p.accent }))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .text_color(p.text)
                                .child(icon(IconName::LoaderCircle, px(13.), p.text).with_transformation(Transformation::rotate(radians((now * 5.0) as f32))))
                                .child(inal_ui::i18n::fill(t!("Installing… {pct}%"), &[("pct", &((v * 100.0).round() as u32).to_string())])),
                        ),
                );
            }
            Some(Op::Removing) => {
                actions = actions.child(div().text_size(px(12.)).text_color(p.text_secondary).child(t!("Removing…")));
            }
            other => {
                if let Some(Op::Failed(err)) = other {
                    actions = actions.child(
                        div()
                            .id(SharedString::from(format!("ext-err-{}", card.id)))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(11.5))
                            .text_color(p.danger)
                            .child(icon(IconName::CircleAlert, px(13.), p.danger))
                            .child(div().truncate().child(t!("Failed")))
                            .tooltip({
                                let err = err.clone();
                                move |w, cx| inal_ui::widgets::tooltip(err.clone(), None, w, cx)
                            }),
                    );
                } else {
                    actions = actions.child(div().flex_1());
                }
                if card.builtin {
                    if !lv.themes.iter().any(|t| t.applied) {
                        let pick = pick_for(&lv.themes, p.dark);
                        actions = actions.child(
                            button(SharedString::from(format!("ext-apply-{}", card.id)), t!("Apply"), Some(IconName::Paintbrush), true, &p)
                                .on_click(move |_, _, cx| store::apply_theme(&pick, cx)),
                        );
                    } else {
                        actions = actions.child(
                            button("ext-reset", t!("Use rustyfiles' look"), Some(IconName::RotateCcw), false, &p)
                                .on_click(|_, _, cx| store::apply_theme("", cx)),
                        );
                    }
                } else if lv.installed.is_some() {
                    let id = card.id.clone();
                    actions = actions.child(
                        button(SharedString::from(format!("ext-rm-{}", card.id)), t!("Remove"), Some(IconName::Trash), false, &p)
                            .on_click(move |_, _, cx| store::remove(&id, cx)),
                    );
                    if let Some(v) = &lv.update {
                        let id = card.id.clone();
                        actions = actions.child(
                            button(
                                SharedString::from(format!("ext-up-{}", card.id)),
                                &inal_ui::i18n::fill(t!("Update to {version}"), &[("version", v)]),
                                Some(IconName::CircleArrowUp),
                                true,
                                &p,
                            )
                            .on_click(move |_, _, cx| store::install(&id, cx)),
                        );
                    } else if !lv.themes.is_empty() && !lv.themes.iter().any(|t| t.applied) {
                        let pick = pick_for(&lv.themes, p.dark);
                        actions = actions.child(
                            button(SharedString::from(format!("ext-apply-{}", card.id)), t!("Apply"), Some(IconName::Paintbrush), true, &p)
                                .on_click(move |_, _, cx| store::apply_theme(&pick, cx)),
                        );
                    } else if !lv.icon_themes.is_empty() && !lv.icon_themes.iter().any(|t| t.name == lv.applied_icons.as_ref()) {
                        let pick = lv.icon_themes.iter().find(|t| t.dark == p.dark).or(lv.icon_themes.first()).map(|t| t.name.clone()).unwrap_or_default();
                        actions = actions.child(
                            button(SharedString::from(format!("ext-apply-{}", card.id)), t!("Apply"), Some(IconName::Paintbrush), true, &p)
                                .on_click(move |_, _, cx| store::apply_icon_theme(&pick, cx)),
                        );
                    }
                } else {
                    let id = card.id.clone();
                    let failed = matches!(other, Some(Op::Failed(_)));
                    actions = actions.child(
                        button(
                            SharedString::from(format!("ext-inst-{}", card.id)),
                            if failed { t!("Retry") } else { t!("Install") },
                            Some(IconName::Download),
                            true,
                            &p,
                        )
                        .on_click(move |_, _, cx| store::install(&id, cx)),
                    );
                }
            }
        }
        if !matches!(lv.op, Some(Op::Installing(_))) {
            self.bars.remove(&card.id);
        }
        body = body.child(actions);
        el = el.child(body);
        el.into_any_element()
    }

    fn theme_chip(&self, th: &ThemeEntry, family: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let name = th.name.clone();
        let sw = th.swatch;
        let applied = th.applied;
        let hovered = self.hover_chip.as_ref() == Some(&name);
        let (n_hover, n_click) = (name.clone(), name.clone());
        chip_base(SharedString::from(format!("chip-{name}")), applied || hovered, p)
            .child(
                // a dot split between the theme's background and its accent
                div()
                    .size(px(12.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .flex()
                    .border_1()
                    .border_color(Hsla { a: 0.35, ..p.text_tertiary })
                    .child(div().w(px(6.)).h_full().bg(sw.background))
                    .child(div().w(px(6.)).h_full().bg(sw.accent)),
            )
            .child(short_name(&name, family).to_string())
            .when(applied, |d| d.child(icon(IconName::Check, px(12.), p.accent)))
            .on_hover(cx.listener(move |this, h: &bool, _, cx| this.hover_chip(n_hover.clone(), *h, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.hover_chip = None;
                this.preview_task = None;
                store::apply_theme(&n_click, cx);
                cx.notify();
            }))
            .into_any_element()
    }
}

/// The theme to apply when a card's Apply is pressed: one of the window's brightness, else the first.
fn pick_for(themes: &[ThemeEntry], dark: bool) -> String {
    themes.iter().find(|t| t.dark == dark).or(themes.first()).map(|t| t.name.to_string()).unwrap_or_default()
}

fn chip_base(id: SharedString, on: bool, p: &Palette) -> Stateful<Div> {
    let hover = p.hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(24.))
        .px(px(8.))
        .rounded(px(12.))
        .text_size(px(11.5))
        .cursor_pointer()
        .border_1()
        .border_color(if on { Hsla { a: 0.7, ..p.accent } } else { p.border })
        .bg(if on { Hsla { a: 0.12, ..p.accent } } else { p.tile_bg })
        .text_color(p.text)
        .hover(move |s| s.bg(hover))
}

/// A small terminal painted in a theme's colours.
fn terminal_preview(sw: &Swatch, mono: SharedString) -> AnyElement {
    let [red, green, yellow, blue, magenta, cyan] = sw.ansi;
    let dot = |c: Hsla| div().size(px(7.)).rounded(px(4.)).bg(c);
    let span = |text: &'static str, c: Hsla| div().text_color(c).child(text);
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(sw.terminal_bg)
        .child(
            div()
                .h(px(22.))
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(10.))
                .bg(sw.background)
                .border_b_1()
                .border_color(sw.border)
                .child(dot(red))
                .child(dot(yellow))
                .child(dot(green))
                .child(div().ml(px(8.)).w(px(56.)).h(px(12.)).rounded(px(4.)).bg(sw.surface).border_1().border_color(Hsla { a: 0.5, ..sw.accent }))
                .child(div().w(px(36.)).h(px(12.)).rounded(px(4.)).bg(Hsla { a: 0.35, ..sw.surface })),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(3.))
                .px(px(12.))
                .py(px(8.))
                .font_family(mono)
                .text_size(px(10.5))
                .line_height(px(14.))
                .child(
                    div().flex().gap(px(6.)).child(span("❯", sw.accent)).child(span("~/inalterm", blue)).child(span("git status", sw.terminal_fg)),
                )
                .child(div().flex().gap(px(6.)).child(span("on", sw.muted)).child(span("main", magenta)).child(span("+2 ~1", yellow)).child(span("✓ ok", green)))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .pt(px(3.))
                        .children(sw.ansi.iter().map(|c| div().w(px(22.)).h(px(7.)).rounded(px(3.)).bg(*c)))
                        .child(div().w(px(6.)).h(px(12.)).ml(px(4.)).bg(cyan)),
                ),
        )
        .into_any_element()
}

/// A small file tree in an icon theme's icons.
fn icon_preview(it: &IconTheme, p: &Palette) -> AnyElement {
    use std::path::Path;
    let row = |path: &str, dir: bool, open: bool, depth: f32| {
        let f = it.icon_for(Path::new(path), dir, open);
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(depth * 14.))
            .h(px(18.))
            .text_size(px(11.))
            .text_color(p.text_secondary)
            .when_some(f, |d, f| d.child(icon_img(f, px(14.))))
            .child(path.to_string())
    };
    let extra = ["index.ts", "package.json", "style.css", "logo.png", "Dockerfile", ".gitignore", "main.py", "go.mod"];
    div()
        .size_full()
        .flex()
        .gap(px(12.))
        .px(px(14.))
        .py(px(10.))
        .bg(Hsla { a: if p.dark { 0.04 } else { 0.03 }, ..p.text })
        .child(
            div()
                .flex()
                .flex_col()
                .child(row("src", true, true, 0.))
                .child(row("main.rs", false, false, 1.))
                .child(row("Cargo.toml", false, false, 1.))
                .child(row("docs", true, false, 0.))
                .child(row("README.md", false, false, 0.)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_wrap()
                .content_center()
                .gap(px(8.))
                .children(extra.iter().filter_map(|n| it.icon_for(Path::new(n), false, false)).map(|f| icon_img(f, px(20.)))),
        )
        .into_any_element()
}

/// What a card shows before its extension is installed: a gradient in the card's own hue and its initial.
fn placeholder(card: &Card, p: &Palette) -> AnyElement {
    let h = hue_of(&card.id);
    let (a1, a2) = if p.dark { (0.55, 0.22) } else { (0.35, 0.12) };
    let initial: String = card.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    let glyph = if card.icons && !card.themes { IconName::FolderTree } else { IconName::Palette };
    div()
        .size_full()
        .relative()
        .bg(linear_gradient(
            135.,
            linear_color_stop(hsla(h, 0.70, 0.55, a1), 0.),
            linear_color_stop(hsla((h + 0.14) % 1.0, 0.65, 0.50, a2), 1.),
        ))
        .child(
            div()
                .absolute()
                .top(px(14.))
                .left(px(16.))
                .text_size(px(38.))
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(h, 0.5, if p.dark { 0.92 } else { 0.25 }, 0.85))
                .child(initial),
        )
        .child(
            div()
                .absolute()
                .bottom(px(10.))
                .right(px(12.))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(11.))
                .text_color(Hsla { a: 0.85, ..p.text_secondary })
                .child(icon(glyph, px(12.), p.text_secondary))
                .child(t!("Install to preview")),
        )
        .into_any_element()
}

fn skeleton(i: usize, pulse: f32, p: &Palette) -> AnyElement {
    let bar = |w: f32, h: f32| div().w(px(w)).h(px(h)).rounded(px(4.)).bg(Hsla { a: (if p.dark { 0.08 } else { 0.07 }) * pulse, ..p.text });
    div()
        .id(("ext-skeleton", i))
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .rounded(px(14.))
        .border_1()
        .border_color(p.border)
        .bg(Hsla { a: 1.0, ..p.card_bg })
        .overflow_hidden()
        .child(div().h(px(PREVIEW_H)).w_full().bg(Hsla { a: (if p.dark { 0.06 } else { 0.05 }) * pulse, ..p.text }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(14.))
                .child(bar(150., 14.))
                .child(bar(100., 10.))
                .child(bar(260., 10.))
                .child(bar(200., 10.))
                .child(div().flex().justify_end().pt(px(6.)).child(bar(84., 28.))),
        )
        .into_any_element()
}

fn empty_state(glyph: IconName, title: &str, text: &str, action: Option<AnyElement>, p: &Palette) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .py(px(56.))
        .child(
            div()
                .size(px(64.))
                .rounded(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .bg(Hsla { a: 0.12, ..p.accent })
                .child(icon(glyph, px(28.), p.accent)),
        )
        .child(div().pt(px(6.)).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.to_string()))
        .child(div().max_w(px(440.)).text_center().text_size(px(12.5)).text_color(p.text_secondary).child(text.to_string()))
        .children(action.map(|a| div().pt(px(8.)).child(a)))
        .into_any_element()
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
fn ago(at: u64) -> String {
    let s = crate::registry::now_secs().saturating_sub(at);
    let n = |v: u64| v.to_string();
    match s {
        0..60 => t!("just now").to_string(),
        60..3600 => inal_ui::i18n::fill(t!("{n} min ago"), &[("n", &n(s / 60))]),
        3600..86400 => inal_ui::i18n::fill(t!("{n} h ago"), &[("n", &n(s / 3600))]),
        _ => inal_ui::i18n::fill(t!("{n} days ago"), &[("n", &n(s / 86400))]),
    }
}

impl Render for ExtensionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.clock.tick(Instant::now());
        let now = self.clock.now();
        let animate = inal_ui::motion::animate(cx);
        self.refresh_cards(cx);

        let header = self.render_header(now, window, cx);
        let banner = self.render_banner(cx);
        let (body, body_moving) = self.render_body(now, animate, window, cx);

        let loading = cx.global::<ZedStore>().status == CatalogStatus::Loading;
        let installing = cx.global::<ZedStore>().ops.values().any(|o| matches!(o, Op::Installing(_)));
        if animate && (body_moving || self.pill.running(now) || loading || installing || self.bars.values().any(|b| b.running(now))) {
            window.request_animation_frame();
        }
        self.lifts.retain(|_, m| m.running(now) || m.target() > 0.0);

        let p = *Theme::get(cx).palette();
        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .text_color(p.text)
            .child(header)
            .children(banner)
            .child(
                div()
                    .id("ext-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(32.))
                    .pt(px(4.))
                    .pb(px(40.))
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Card, hue_of, short_name};

    #[test]
    fn short_names() {
        assert_eq!(short_name("Catppuccin Mocha", "Catppuccin"), "Mocha");
        assert_eq!(short_name("Catppuccin", "Catppuccin"), "Catppuccin");
        assert_eq!(short_name("One Dark", "Atom"), "One Dark");
    }

    #[test]
    fn hues_are_stable_and_in_range() {
        assert_eq!(hue_of("catppuccin"), hue_of("catppuccin"));
        assert!((0.0..1.0).contains(&hue_of("x")));
    }

    #[test]
    fn search_matches_any_field_lowercase() {
        let mut c = Card::builtin();
        c.author = "Someone".into();
        assert!(c.matches(""));
        assert!(c.matches("inal"));
        assert!(c.matches("someone"));
        assert!(!c.matches("zzz"));
    }
}
