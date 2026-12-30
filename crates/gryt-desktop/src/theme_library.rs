use gryt_core::lang::tr;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, relative, AnyElement, Context, Rgba};
use crate::ui::Release;
use gryt_core::theme::document::GrytTheme;
use gryt_core::theme::library as lib;
use gryt_core::theme::presets::by_collection;
use gryt_core::theme::saved::{preset_theme_id, SavedThemes, ACTIVE_KEY, THEMES_KEY};

use crate::theme::{self as t, rgb};
use crate::{icons, ui, Client};

static OPEN: Mutex<Option<Vec<String>>> = Mutex::new(None);
static DELETING: Mutex<Option<(String, String)>> = Mutex::new(None);

pub(crate) fn saved() -> SavedThemes {
    let get = crate::local_store::get_item;
    SavedThemes::load(get(THEMES_KEY).as_deref(), get(ACTIVE_KEY).as_deref())
}

pub(crate) fn store(s: &SavedThemes) {
    let (themes, active) = s.storage();
    crate::local_store::set_item(THEMES_KEY, themes);
    match active {
        Some(id) => crate::local_store::set_item(ACTIVE_KEY, id),
        None => crate::local_store::remove_item(ACTIVE_KEY),
    }
    crate::appearance::refresh();
}

pub fn use_theme(id: Option<&str>) {
    let mut s = saved();
    s.set_active(id);
    store(&s);
}

pub fn delete(id: &str) {
    let mut s = saved();
    s.delete(id);
    store(&s);
}

// Gryt's own hexes are the keys theme::rgb remaps, so read them outside the active theme.
fn colour(p: &gryt_core::theme::document::Palette, key: &str) -> Rgba {
    let own = t::scoped(&Default::default(), t::is_light(), || p.get(key).and_then(|v| crate::member_card::css_colour(v)));
    own.unwrap_or_else(|| rgb(t::MUTED))
}

const CHANNEL_WIDTHS: [f32; 6] = [0.66, 0.48, 0.74, 0.41, 0.58, 0.69];
const MEMBER_WIDTHS: [f32; 5] = [0.56, 0.42, 0.64, 0.37, 0.50];
const MEMBER_HUES: [&str; 5] = ["accent", "secondary", "success", "warning", "secondaryLight"];
const MESSAGES: [(&str, &[f32], bool); 3] = [("secondary", &[0.93, 0.58], false), ("warning", &[0.7], false), ("accent", &[0.86, 0.47], true)];

const HUES: [&str; 5] = ["accent", "secondary", "success", "warning", "secondaryLight"];
const RADII: [&str; 5] = ["sm", "md", "lg", "xl", "full"];

#[derive(Clone, Copy)]
struct Swatch {
    bg: Rgba,
    surface: Rgba,
    raised: Rgba,
    hover: Rgba,
    border: Rgba,
    muted: Rgba,
    text: Rgba,
    hues: [Rgba; 5],
    radii: [f32; 5],
}

impl Swatch {
    fn of(theme: &GrytTheme, light: bool) -> Self {
        let n = if light { &theme.light } else { &theme.dark };
        let hues = if light { theme.light_hue.as_ref().unwrap_or(&theme.hue) } else { &theme.hue };
        Swatch {
            bg: colour(n, "bg"),
            surface: colour(n, "surface"),
            raised: colour(n, "surfaceRaised"),
            hover: colour(n, "surfaceHover"),
            border: colour(n, "border"),
            muted: colour(n, "muted"),
            text: colour(n, "text"),
            hues: HUES.map(|k| colour(hues, k)),
            radii: RADII.map(|k| theme.radius.get(k).copied().unwrap_or(0.0) as f32),
        }
    }

    fn hue(&self, key: &str) -> Rgba {
        HUES.iter().position(|h| *h == key).map_or_else(|| rgb(t::MUTED), |i| self.hues[i])
    }

    fn radius(&self, key: &str) -> f32 {
        RADII.iter().position(|r| *r == key).map_or(0.0, |i| self.radii[i])
    }
}

fn preview_size(width: f32) -> gpui::Size<gpui::Pixels> {
    gpui::size(px(width), px((620.0 * width / 1040.0).round()))
}

// The settings picture of the whole app in this theme, square at the bottom so it can sit atop a card.
pub(crate) fn card_preview(theme: &GrytTheme, width: f32) -> crate::lazy::Lazy {
    preview(theme, width, !crate::appearance::is_dark())
}

pub(crate) fn preview(theme: &GrytTheme, width: f32, light: bool) -> crate::lazy::Lazy {
    let swatch = Swatch::of(theme, light);
    crate::lazy::lazy(preview_size(width), move |_, _| draw(swatch, width, false))
}

fn draw(s: Swatch, width: f32, round_bottom: bool) -> AnyElement {
    let Swatch { bg, surface, raised, hover, border, muted, text, .. } = s;
    let hue = move |k: &str| s.hue(k);
    let k = width / 1040.0;
    let p = move |v: f32| px(v * k);
    let rad = move |key: &str| px(s.radius(key) * k);
    let line = move |size: f32| px((size * 0.72 * k).max(1.0));
    let bar = move |c: Rgba, opacity: f32, w: f32, size: f32| div().flex_none().w(relative(w)).h(line(size)).rounded(p(2.0)).bg(c).opacity(opacity);
    let disc = move |c: Rgba, d: f32| div().flex_none().size(p(d)).bg(c);
    let panel = || div().bg(surface).border_1().border_color(border).rounded(rad("lg")).overflow_hidden().flex().flex_col();
    let header = |w: f32| div().h(p(40.0)).flex_none().flex().items_center().px(p(10.0)).border_b_1().border_color(border).child(bar(text, 0.85, w, 15.0));
    let rule = || div().h(px(1.0)).flex_1().bg(border);
    let divider = || div().h(p(22.0)).flex_none().flex().items_center().gap(p(6.0)).px(p(6.0)).child(rule()).child(bar(muted, 0.55, 0.24, 12.0)).child(rule());
    let channel = |i: usize, active: bool| {
        div()
            .h(p(36.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(p(8.0))
            .px(p(12.0))
            .rounded(rad("full"))
            .when(active, |d| d.bg(hover))
            .child(disc(if active { hue("accent") } else { muted }, 16.0).rounded(rad("sm")).opacity(if active { 1.0 } else { 0.45 }))
            .child(bar(if active { hue("accent") } else { muted }, if active { 0.95 } else { 0.5 }, CHANNEL_WIDTHS[i % 6], 14.0))
    };
    let member = |i: usize, offline: bool, speaking: bool| {
        let face = disc(if offline { muted } else { hue(MEMBER_HUES[i % 5]) }, 32.0).rounded_full().when(offline, |d| d.opacity(0.4)).when(speaking, |d| {
            d.shadow(vec![gpui::BoxShadow { color: hue("success").into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: p(2.5), inset: false }])
        });
        div().h(p(44.0)).flex_none().flex().items_center().gap(p(8.0)).px(p(10.0)).rounded(rad("xl")).child(face).child(bar(text, if offline { 0.32 } else { 0.6 }, MEMBER_WIDTHS[i % 5], 14.0))
    };
    let body_width = (1040.0 - 32.0 - 48.0 - 56.0 - 240.0 - 240.0) - 28.0 - 51.0 - 12.0;
    let message = |(h, lines, mention): (&str, &[f32], bool)| {
        let rows = lines.iter().enumerate().map(move |(i, w)| {
            let row = div().h(p(16.0)).flex().items_center().gap(p(5.0));
            if mention && i == 0 {
                row.child(div().flex_none().w(p(body_width * 0.22)).h(p(13.0)).rounded(rad("sm")).bg(hue("accent")).opacity(0.3)).child(bar(muted, 0.6, w - 0.24, 14.0))
            } else {
                row.child(bar(muted, 0.6, *w, 14.0))
            }
        });
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(p(12.0))
            .child(disc(hue(h), 51.0).rounded_full())
            .child(div().flex_1().min_w(px(0.0)).flex().flex_col().gap(p(3.0)).child(bar(text, 0.78, 0.24, 14.0)).children(rows))
    };
    let rail = panel()
        .w(p(56.0))
        .flex_none()
        .items_center()
        .gap(p(14.0))
        .py(p(12.0))
        .children([hue("accent"), hue("secondary"), muted].into_iter().enumerate().map(|(i, c)| disc(c, 32.0).rounded(rad("md")).opacity(if i > 1 { 0.45 } else { 1.0 })))
        .child(div().flex_none().size(p(32.0)).rounded(rad("md")).border_1().border_dashed().border_color(border));
    let channels = panel().w(p(240.0)).flex_none().child(header(0.56)).child(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(p(2.0))
            .p(p(8.0))
            .overflow_hidden()
            .child(divider())
            .children((0..4).map(|i| channel(i, i == 2)))
            .child(divider())
            .children((4..6).map(|i| channel(i, false))),
    );
    let chat = panel()
        .flex_1()
        .min_w(px(0.0))
        .child(header(0.28))
        .child(div().flex_1().flex().flex_col().justify_end().gap(p(14.0)).p(p(14.0)).overflow_hidden().children(MESSAGES.into_iter().map(message)))
        .child(
            div()
                .flex_none()
                .mx(p(14.0))
                .mb(p(14.0))
                .h(p(48.0))
                .flex()
                .items_center()
                .gap(p(8.0))
                .px(p(14.0))
                .bg(raised)
                .border_1()
                .border_color(border)
                .rounded(rad("lg"))
                .child(bar(muted, 0.45, 0.44, 14.0))
                .child(div().flex_1())
                .child(disc(hue("accent"), 22.0).rounded_full()),
        );
    let members = panel().w(p(240.0)).flex_none().child(header(0.40)).child(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(p(2.0))
            .p(p(8.0))
            .overflow_hidden()
            .child(divider())
            .children((0..3).map(|i| member(i, false, i == 0)))
            .child(divider())
            .children((3..5).map(|i| member(i, true, false))),
    );
    div()
        .flex()
        .flex_none()
        .w(preview_size(width).width)
        .h(preview_size(width).height)
        .p(p(16.0))
        .gap(p(16.0))
        .bg(bg)
        .rounded_t(t::inner(t::radius_md()))
        .when(round_bottom, |d| d.rounded_b(t::inner(t::radius_md())))
        .overflow_hidden()
        .child(rail)
        .child(channels)
        .child(chat)
        .child(members)
        .into_any_element()
}

fn radius_glyph(lg: f64) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .text_color(rgb(t::MUTED))
        .child(div().size(px(20.0)).border_t_2().border_l_2().border_color(rgb(t::MUTED)).rounded_tl(px(lib::glyph_corner(lg) as f32)).opacity(0.8))
        .child(div().text_size(px(t::TEXT_XS)).child(gryt_core::js::number_to_string(lg)))
        .into_any_element()
}

enum Act {
    Generator,
    Copy,
    Delete,
}

// Presets never change, so their links are cached; a custom theme can change under the same id.
fn generator_link(id: &str, theme: &GrytTheme) -> String {
    if !id.starts_with("preset:") {
        return lib::generator_link(theme);
    }
    static LINKS: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);
    LINKS.lock().expect("theme links").get_or_insert_with(Default::default).entry(id.to_string()).or_insert_with(|| lib::generator_link(theme)).clone()
}

struct Row {
    id: String,
    name: String,
    note: String,
    source: Option<String>,
    swatch: Swatch,
    radius: f64,
    link: String,
    active: bool,
    acts: &'static [Act],
}

fn row(id: String, name: &str, note: &str, source: Option<&str>, theme: &GrytTheme, active: bool, acts: &'static [Act], cx: &mut Context<Client>) -> AnyElement {
    let r = Row {
        link: generator_link(&id, theme),
        id,
        name: name.to_string(),
        note: note.to_string(),
        source: source.map(String::from),
        swatch: Swatch::of(theme, !crate::appearance::is_dark()),
        radius: theme.radius.get("lg").copied().unwrap_or(0.0),
        active,
        acts,
    };
    let client = cx.entity().downgrade();
    let height = preview_size(preview_width()).height + px(20.0);
    crate::lazy::lazy_row(height, move |_, _| draw_row(r, client)).into_any_element()
}

fn preview_width() -> f32 {
    if crate::phone_size::on() { 112.0 } else { lib::PREVIEW_WIDTH as f32 }
}

fn draw_row(r: Row, client: gpui::WeakEntity<Client>) -> AnyElement {
    let Row { id, name, note, source, swatch, radius, link, active, acts } = r;
    let pick = id.clone();
    let ghost = |key: String, glyph: &'static str| ui::button(gpui::SharedString::from(key), ui::Tone::Ghost, ui::Size::XSmall).child(icons::icon(glyph, 14.0, t::TEXT));
    let buttons = acts.iter().map(|a| match a {
        Act::Generator => {
            let link = link.clone();
            ghost(format!("theme-gen-{id}"), icons::PENCIL_SIMPLE_BOLD).on_release(move |_, _, cx| cx.open_url(&link)).into_any_element()
        }
        Act::Copy => {
            let (link, client) = (link.clone(), client.clone());
            ghost(format!("theme-copy-{id}"), icons::LINK_SIMPLE_BOLD)
                .on_release(move |_, _, cx| {
                    let _ = client.update(cx, |this, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
                        let mut st = this.shared.lock().expect("ui state");
                        crate::toasts::push(&mut st, crate::toasts::line("theme", tr(lib::COPIED).to_string(), crate::toasts::Tone::Good, crate::now_ms()));
                    });
                })
                .into_any_element()
        }
        Act::Delete => {
            let (key, name, client) = (id.clone(), name.clone(), client.clone());
            ghost(format!("theme-del-{id}"), icons::TRASH_SIMPLE_BOLD)
                .on_release(move |_, _, cx| {
                    *DELETING.lock().expect("theme delete") = Some((key.clone(), name.clone()));
                    let _ = client.update(cx, |_, cx| cx.notify());
                })
                .into_any_element()
        }
    });
    div()
        .size_full()
        .flex()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(if active { t::ACCENT } else { t::BORDER }))
        .when(active, |d| d.bg(rgb(t::NEUTRAL_3)))
        .child(
            div()
                .id(gpui::SharedString::from(format!("theme-row-{id}")))
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap_3()
                .cursor_pointer()
                .child(div().flex_none().overflow_hidden().rounded(px(t::radius_md())).border_1().border_color(rgb(t::BORDER)).child({
                    let width = preview_width();
                    crate::lazy::lazy(preview_size(width), move |_, _| draw(swatch, width, true))
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(div().truncate().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::MUTED)).child(name.clone()))
                        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).text_ellipsis().line_clamp(2).child(note))
                        .children(source.map(|s| div().truncate().pt(px(2.0)).text_size(px(10.0)).text_color(rgb(t::MUTED)).child(s))),
                )
                .children((!crate::phone_size::on()).then(|| radius_glyph(radius)))
                .children(active.then(|| icons::icon(icons::CHECK_BOLD, 16.0, t::ACCENT_11)))
                .on_release(move |_, _, cx| {
                    use_theme(if pick == "preset:gryt" { None } else { Some(&pick) });
                    cx.refresh_windows();
                }),
        )
        .children(buttons)
        .when(!active, |d| d.hover(|s| s.bg(rgb(t::NEUTRAL_3))))
        .into_any_element()
}

fn collection(name: &str, note: &str, accents: Vec<Rgba>, count: usize, rows: Vec<AnyElement>, open: bool, cx: &mut Context<Client>) -> AnyElement {
    let key = name.to_string();
    let caret = gpui::svg()
        .path(icons::CARET_DOWN_REGULAR)
        .size(px(16.0))
        .flex_none()
        .text_color(rgb(t::TEXT))
        .when(open, |s| s.with_transformation(gpui::Transformation::rotate(gpui::radians(std::f32::consts::PI))));
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .id(gpui::SharedString::from(format!("theme-coll-{name}")))
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .px_3()
                .py(px(10.0))
                .rounded(px(t::radius_lg()))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(t::SURFACE_RAISED)))
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_center()
                        .gap_3()
                        .child(div().flex_none().child(name.to_string()))
                        .child(div().truncate().text_size(px(t::TEXT_XS)).font_family(t::font_body()).font_weight(gpui::FontWeight::NORMAL).text_color(rgb(t::MUTED)).child(note.to_string())),
                )
                .child(div().flex().flex_none().gap_1().children(accents.into_iter().take(4).map(|c| div().size(px(10.0)).rounded_full().border_1().border_color(rgb(t::BORDER)).bg(c))))
                .child(div().flex_none().text_size(px(t::TEXT_XS)).font_family(t::font_body()).font_weight(gpui::FontWeight::NORMAL).text_color(rgb(t::MUTED)).child(count.to_string()))
                .child(caret)
                .on_release(cx.listener(move |_, _, _, cx| {
                    let mut open = OPEN.lock().expect("theme collections");
                    let list = open.get_or_insert_with(Vec::new);
                    match list.iter().position(|c| *c == key) {
                        Some(i) => {
                            list.remove(i);
                        }
                        None => list.push(key.clone()),
                    }
                    cx.notify();
                })),
        )
        .when(open, |d| d.child(div().px_3().pt_1().pb_3().flex().flex_col().gap(px(6.0)).children(rows)))
        .into_any_element()
}

pub fn library(cx: &mut Context<Client>) -> AnyElement {
    crate::theme_art::look_for_new();
    let s = saved();
    let active = s.active_id().map(String::from);
    // The chat themes with a picture. The ones that are only colours are in the lists below already.
    let painted: Vec<_> = gryt_core::dm_theme::sections().into_iter().filter(|s| s.presets.iter().all(|p| p.light.art.is_some())).collect();
    let worn = active.as_deref().and_then(gryt_core::dm_theme_art::app_theme).map(|a| a.chat.id.as_str());
    let first = painted.iter().find(|s| s.presets.iter().any(|p| Some(p.id.as_str()) == worn)).map_or_else(|| lib::open_collection(active.as_deref()), |s| s.title.to_string());
    let open = OPEN.lock().expect("theme collections").get_or_insert_with(|| vec![first]).clone();
    let mut groups = Vec::new();
    for s in painted {
        let is_open = open.iter().any(|c| c == s.title);
        let accents = s.presets.iter().take(4).filter_map(|p| gryt_core::dm_theme::tokens(&gryt_core::dm_theme::of_preset(p), crate::dm_theme_sheet::mode()).first().and_then(|(_, c)| crate::member_card::css_colour(c))).collect();
        let tiles = if is_open { vec![crate::dm_theme_sheet::app_tiles(&s.presets, active.as_deref())] } else { Vec::new() };
        groups.push(collection(s.title, s.note.unwrap_or_default(), accents, s.presets.len(), tiles, is_open, cx));
    }
    for (name, note, presets) in by_collection() {
        let (name, note) = (tr(name), tr(note));
        let accents = presets.iter().map(|p| colour(&p.theme.hue, "accent")).collect();
        let is_open = open.iter().any(|c| c == name);
        let rows = if is_open {
            presets
                .iter()
                .map(|p| {
                    let id = preset_theme_id(&p.id);
                    let on = if p.id == "gryt" { active.is_none() } else { active.as_deref() == Some(id.as_str()) };
                    row(id, &p.name, &p.note, p.source.as_deref(), &p.theme, on, &[Act::Generator], cx)
                })
                .collect()
        } else {
            Vec::new()
        };
        groups.push(collection(name, note, accents, presets.len(), rows, is_open, cx));
    }
    if !s.themes.is_empty() {
        let is_open = open.iter().any(|c| c == tr(lib::YOURS));
        let accents = s.themes.iter().map(|e| colour(&e.theme.hue, "accent")).collect();
        let rows = s
            .themes
            .iter()
            .filter(|_| is_open)
            .map(|e| row(e.id.clone(), &e.name, tr(lib::IMPORTED), None, &e.theme, active.as_deref() == Some(e.id.as_str()), &[Act::Generator, Act::Copy, Act::Delete], cx))
            .collect();
        groups.push(collection(tr(lib::YOURS), tr(lib::YOURS_NOTE), accents, s.themes.len(), rows, is_open, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().flex().flex_col().gap_1().p_1().rounded(px(t::radius_surface())).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE)).children(groups))
        .child(
            div().flex().flex_wrap().items_center().gap_3().pt_1().child(
                ui::button("theme-import", ui::Tone::Primary, ui::Size::Small).child(tr(lib::IMPORT)).on_release(cx.listener(|this, _, window, cx| {
                    crate::theme_import::open(this, window, cx);
                    cx.notify();
                })),
            ).child(
                div()
                    .id("theme-make-one")
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::ACCENT_11))
                    .underline()
                    .cursor_pointer()
                    .child(tr(lib::MAKE_ONE))
                    .on_release(|_, _, cx| cx.open_url(lib::GENERATOR)),
            ),
        )
        .into_any_element()
}

pub fn verb(verb: &str) {
    match verb.split_once(' ') {
        Some(("open", name)) => {
            let mut open = OPEN.lock().expect("theme collections");
            let list = open.get_or_insert_with(Vec::new);
            match list.iter().position(|c| c == name) {
                Some(i) => {
                    list.remove(i);
                }
                None => list.push(name.to_string()),
            }
        }
        Some(("delete", n)) => {
            if let Some(e) = n.parse::<usize>().ok().and_then(|n| saved().themes.get(n).cloned()) {
                *DELETING.lock().expect("theme delete") = Some((e.id, e.name));
            }
        }
        _ if verb == "delete-yes" => {
            if let Some((id, _)) = DELETING.lock().expect("theme delete").take() {
                delete(&id);
            }
        }
        _ => {}
    }
}

pub fn delete_dialog(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (id, name) = DELETING.lock().expect("theme delete").clone()?;
    let on_confirm = cx.listener(move |_, _, _, cx| {
        delete(&id);
        *DELETING.lock().expect("theme delete") = None;
        cx.refresh_windows();
    });
    let on_cancel = cx.listener(|_, _, _, cx| {
        *DELETING.lock().expect("theme delete") = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("theme-delete", lib::delete_title(&name), tr(lib::DELETE), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(tr(lib::DELETE_TEXT)).into_any_element());
    c.cancel_label = tr(lib::KEEP).into();
    c.width = 420.0;
    Some(crate::confirm_dialog::confirm(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::theme::create::{create_gryt_theme, Appearance};
    use gryt_core::theme::document::theme_to_options;
    use gryt_core::theme::presets::preset;

    #[test]
    fn a_preview_keeps_its_own_colours_under_another_theme() {
        let mut active = preset("gryt").expect("gryt").theme.clone();
        active.hue.insert("accent".into(), "#ffd400".into());
        active.dark.insert("bg".into(), "#000000".into());
        let vars = create_gryt_theme(&theme_to_options(&active, Appearance::Dark));
        for id in ["gryt", "gryt-rounded"] {
            let own = &preset(id).expect("preset").theme;
            let (accent, bg) = t::scoped(&vars, false, || (colour(&own.hue, "accent"), colour(&own.dark, "bg")));
            assert_eq!(accent, gpui::rgb(0x968ff8), "{id}");
            assert_eq!(bg, gpui::rgb(0x111318), "{id}");
        }
        assert_ne!(t::scoped(&vars, false, || rgb(t::ACCENT)), gpui::rgb(0x968ff8));
    }
}
