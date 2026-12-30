use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::card_editor as ce;
use gryt_core::dm_theme::{self as dt, Background, DmTheme, Fill, Mode, Pattern};
use gryt_core::theme::oklch::contrast;

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client};

pub const TITLE: Msg = msg("Make a theme");
const PICTURES: Msg = msg("Pictures");
const COLOUR: Msg = msg("Colours");
const PATTERN: Msg = msg("Pattern");
const BUBBLES: Msg = msg("Your bubbles");
const BACKGROUND: Msg = msg("Background");
const CUSTOMISE: Msg = msg("Customise pattern");
const HARD_TO_READ: Msg = msg("Text is hard to read on this. Pick one to fix it.");
const NO_ROOM: Msg = msg("The pattern would make small text hard to read on this background.");
const DARKEN: Msg = msg("Darken the background");
const OWN_INK: Msg = msg("Use the theme\u{2019}s own");
const SURPRISE_FROM: [&str; 4] = ["#be185d", "#1d4ed8", "#15803d", "#6d28d9"];
const SURPRISE_TO: [&str; 4] = ["#9333ea", "#0369a1", "#0f766e", "#c2410c"];
const FALLBACK: &str = "#4338ca";

#[derive(Clone, Copy, PartialEq)]
enum Bg {
    Yours,
    Solid,
    Gradient,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pane {
    Pictures,
    Colours,
    Pattern,
}

#[derive(Clone)]
struct Custom {
    gradient: bool,
    a: String,
    b: String,
    bg: Bg,
    bg1: String,
    bg2: String,
    p: Pattern,
    applied: Option<DmTheme>,
    pane: Pane,
    light: bool,
    who: String,
    server: bool,
}

static CUSTOM: Mutex<Option<Custom>> = Mutex::new(None);

fn base(light: bool, token: u32) -> String {
    t::scoped(&crate::appearance::vars(light), light, || t::hex(token))
}

fn stops(f: &Fill) -> Vec<&str> {
    match f {
        Fill::Solid { color } => vec![color],
        Fill::Gradient { from, to } => vec![from, to],
        Fill::Screen { colors } => colors.iter().map(String::as_str).collect(),
    }
}

fn readable(f: &Fill) -> bool {
    let ink = dt::text(f);
    stops(f).into_iter().all(|c| contrast(c, ink) >= dt::MIN_CONTRAST)
}

// Steps a colour toward black (for white text) or white (for black text) until it reads 4.5:1.
fn shade(hex: &str, for_white: bool) -> String {
    let ch = |i: usize| f64::from(u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0)) / 255.0;
    let mut c = [ch(1), ch(3), ch(5)];
    let out = |c: &[f64; 3]| c.iter().fold("#".to_string(), |s, v| format!("{s}{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8));
    for _ in 0..60 {
        if contrast(&out(&c), if for_white { "#ffffff" } else { "#000000" }) >= dt::MIN_CONTRAST {
            break;
        }
        c = c.map(|v| if for_white { v * 0.97 } else { v + (1.0 - v) * 0.06 });
    }
    out(&c)
}

fn darker(hex: &str) -> String {
    let muted = base(false, t::MUTED);
    let mut x = hex.to_string();
    for _ in 0..30 {
        if dt::pattern_alpha(&x, "#ffffff", &muted, Mode::Dark, 0.40) >= 0.30 {
            break;
        }
        let ch = |i: usize| f64::from(u8::from_str_radix(x.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0));
        x = format!("#{:02x}{:02x}{:02x}", (ch(1) * 0.85) as u8, (ch(3) * 0.85) as u8, (ch(5) * 0.85) as u8);
    }
    x
}

fn sent(c: &Custom) -> Fill {
    if c.gradient { Fill::Gradient { from: c.a.clone(), to: c.b.clone() } } else { Fill::Solid { color: c.a.clone() } }
}

fn theme(c: &Custom) -> DmTheme {
    let background = match c.bg {
        Bg::Yours => Background::None,
        Bg::Solid => Background::Solid { color: c.bg1.clone() },
        Bg::Gradient => Background::Gradient { from: c.bg1.clone(), to: c.bg2.clone() },
    };
    let light = t::is_light();
    let received = match c.bg {
        Bg::Yours => base(light, t::NEUTRAL_4),
        Bg::Solid => dt::mix(&c.bg1, if light { "#000000" } else { "#ffffff" }, 0.1),
        Bg::Gradient => dt::mix(&c.bg2, if light { "#000000" } else { "#ffffff" }, 0.1),
    };
    let pattern = (c.p.id != "none").then(|| c.p.clone());
    DmTheme { id: "custom".into(), sent: sent(c), received, background, pattern, image: None, modes: None }
}

// An unreadable pick stays on screen in the editor but the DM keeps the last readable look.
fn apply(c: &mut Custom) {
    let now = theme(c);
    if readable(&now.sent) {
        c.applied = Some(now.clone());
    }
    if !c.server {
        crate::dm_theme_sheet::pick(Some(c.applied.clone().unwrap_or(DmTheme { sent: Fill::Solid { color: FALLBACK.into() }, ..now })));
    }
}

// A server's theme is everyone's, so it changes once and on a button. A chat follows along while you edit.
pub fn wear(c: &mut Client, theme: DmTheme) {
    let server = CUSTOM.lock().expect("custom theme").as_ref().filter(|c| c.server).map(|c| c.who.clone());
    match server {
        Some(name) => {
            let theme = gryt_core::server_theme::of_chat(&theme, &name);
            if !c.save_overview([("theme".to_string(), theme.into())].into_iter().collect()) {
                return;
            }
            let host = c.shared.lock().expect("ui state").host.clone();
            crate::server_theme_ui::choose_from_menu(&host, true);
        }
        None => crate::dm_theme_sheet::pick(Some(theme)),
    }
    close();
}

// Looking at pictures changes nothing in the chat until they're used.
fn edit(f: impl FnOnce(&mut Custom)) {
    if let Some(c) = CUSTOM.lock().expect("custom theme").as_mut() {
        f(c);
        if c.pane != Pane::Pictures {
            apply(c);
        }
    }
}

pub fn open(from: Option<&DmTheme>, who: String, pane: Pane, server: bool) {
    let light = t::is_light();
    let mode = if light { Mode::Light } else { Mode::Dark };
    let look = from.map(|d| dt::look(d, mode));
    let (gradient, a, b) = match look.as_ref().map(|l| &l.sent) {
        Some(Fill::Gradient { from, to }) => (true, from.clone(), to.clone()),
        Some(Fill::Solid { color }) => (false, color.clone(), color.clone()),
        Some(Fill::Screen { colors }) => (colors.len() > 1, colors[0].clone(), colors[colors.len() - 1].clone()),
        None => (false, base(light, t::ACCENT), base(light, t::ACCENT)),
    };
    let (bg, bg1, bg2) = match look.map(|l| l.background) {
        Some(Background::Solid { color }) => (Bg::Solid, color.clone(), color),
        Some(Background::Gradient { from, to }) => (Bg::Gradient, from, to),
        _ => (Bg::Yours, base(light, t::SURFACE), base(light, t::SURFACE)),
    };
    let p = from.and_then(|d| d.pattern.clone()).unwrap_or_else(|| Pattern { id: "none".into(), ..Default::default() });
    let mut c = Custom { gradient, a, b, bg, bg1, bg2, p, applied: None, pane, light, who, server };
    if pane != Pane::Pictures {
        apply(&mut c);
    }
    *CUSTOM.lock().expect("custom theme") = Some(c);
}

pub fn close() {
    *CUSTOM.lock().expect("custom theme") = None;
    crate::theme_pictures::clear();
    crate::colour_picker::close();
    crate::select::close();
}

fn picked(_: &mut Client, key: &'static str, value: String, cx: &mut Context<Client>) {
    edit(|c| match key {
        "dm-sent-a" => c.a = value,
        "dm-sent-b" => c.b = value,
        "dm-bg-1" => c.bg1 = value,
        "dm-bg-2" => c.bg2 = value,
        _ => c.p.ink = Some(value),
    });
    cx.notify();
}

fn well(key: &'static str, value: &str, warn: bool, cx: &mut Context<Client>) -> AnyElement {
    let shown = crate::colour_picker::live(key).unwrap_or_else(|| value.to_string());
    let value = value.to_string();
    div()
        .relative()
        .child(
            div()
                .id(key)
                .w(px(44.0))
                .h(px(32.0))
                .p(px(2.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(rgb(if warn { t::WARNING_9 } else { t::BORDER }))
                .cursor_pointer()
                .child(div().size_full().rounded(px(6.0)).bg(crate::dm_theme_sheet::colour(&shown)))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    crate::colour_picker::toggle(key, &value, picked);
                    window.refresh();
                }),
        )
        .children(crate::colour_picker::is_open(key).then(|| crate::colour_picker::popup(&shown, cx)).flatten())
        .into_any_element()
}

fn section(title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(px(10.0)).child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(title))
}

fn choice(id: &'static str, label: &'static str, on: bool, set: impl Fn(&mut Custom) + 'static, cx: &mut Context<Client>) -> crate::fade::Fade {
    ui::tab(id, label, on).on_release(cx.listener(move |_, _, _, cx| {
        edit(&set);
        cx.notify();
    }))
}

fn button(id: &'static str, label: &'static str) -> crate::fade::Fade {
    ui::button(id, ui::Tone::Neutral, ui::Size::Small).child(label)
}

fn colour_pane(c: &Custom, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let fill = sent(c);
    let ok = readable(&fill);
    let ink = dt::text(&fill);
    let keys: &[(&'static str, &String)] = if c.gradient { &[("dm-sent-a", &c.a), ("dm-sent-b", &c.b)] } else { &[("dm-sent-a", &c.a)] };
    let wells: Vec<AnyElement> = keys.iter().map(|(k, v)| well(k, v, !ok && contrast(v, ink) < dt::MIN_CONTRAST, cx)).collect();
    let mut bubbles = section(tr(BUBBLES))
        .child(div().flex().child(ui::tab_list().child(choice("dm-sent-solid", tr("Solid"), !c.gradient, |c| c.gradient = false, cx)).child(choice("dm-sent-gradient", tr("Gradient"), c.gradient, |c| c.gradient = true, cx))))
        .child(div().flex().gap(px(10.0)).children(wells));
    if !ok {
        let fix = |id: &'static str, for_white: bool, cx: &mut Context<Client>| {
            let (a, b) = (shade(&c.a, for_white), shade(&c.b, for_white));
            let paint = if c.gradient { Fill::Gradient { from: a.clone(), to: b.clone() } } else { Fill::Solid { color: a.clone() } };
            div()
                .id(id)
                .flex()
                .flex_1()
                .h(px(36.0))
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(crate::dm_theme_sheet::paint(&paint))
                .text_color(rgb(if for_white { 0xffffff } else { 0x000000 }))
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(tr("Aa"))
                .on_release(cx.listener(move |_, _, _, cx| {
                    let (a, b) = (a.clone(), b.clone());
                    edit(move |c| (c.a, c.b) = (a, b));
                    cx.notify();
                }))
        };
        bubbles = bubbles.child(
            div()
                .max_w(px(420.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .p_3()
                .rounded(px(14.0))
                .border_1()
                .border_color(rgb(t::WARNING_7))
                .bg(rgb(t::WARNING_3))
                .child(div().flex().gap_2().text_size(px(t::TEXT_SM)).child(icons::icon(icons::WARNING_FILL, 16.0, t::WARNING_9)).child(tr(HARD_TO_READ)))
                .child(div().flex().gap_2().child(fix("dm-fix-white", true, cx)).child(fix("dm-fix-black", false, cx))),
        );
    }
    let bg_keys: &[(&'static str, &String)] = match c.bg {
        Bg::Yours => &[],
        Bg::Solid => &[("dm-bg-1", &c.bg1)],
        Bg::Gradient => &[("dm-bg-1", &c.bg1), ("dm-bg-2", &c.bg2)],
    };
    let bg_wells: Vec<AnyElement> = bg_keys.iter().map(|(k, v)| well(k, v, false, cx)).collect();
    let background = section(tr(BACKGROUND))
        .child(
            div().flex().child(
                ui::tab_list()
                    .child(choice("dm-bg-yours", tr("Yours"), c.bg == Bg::Yours, |c| c.bg = Bg::Yours, cx))
                    .child(choice("dm-bg-solid", tr("Solid"), c.bg == Bg::Solid, |c| c.bg = Bg::Solid, cx))
                    .child(choice("dm-bg-gradient", tr("Gradient"), c.bg == Bg::Gradient, |c| c.bg = Bg::Gradient, cx)),
            ),
        )
        .children((!bg_wells.is_empty()).then(|| div().flex().gap(px(10.0)).children(bg_wells)));
    vec![bubbles.into_any_element(), background.into_any_element()]
}

fn stage_surface(c: &Custom, mode: Mode) -> String {
    let light = mode == Mode::Light;
    match dt::look(&theme(c), mode).background {
        Background::Solid { color } | Background::Gradient { to: color, .. } => color,
        Background::None => base(light, t::SURFACE),
    }
}

fn pattern_pane(c: &Custom, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mode = if c.light { Mode::Light } else { Mode::Dark };
    let allowed: Vec<&str> = dt::pattern_ids().collect();
    let all: Vec<_> = ce::patterns().into_iter().filter(|p| p.0 == "none" || allowed.contains(&p.0)).collect();
    let name = all.iter().find(|p| p.0 == c.p.id).map_or(tr("None"), |p| p.1);
    let auto = if t::is_light() { "#000000" } else { "#ffffff" };
    let surface = t::hex(t::SURFACE);
    let mut picker = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .pb(px(6.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(gpui::StyledText::new(format!("{}{name}", tr(ce::SELECTED))).with_highlights(vec![(tr(ce::SELECTED).len()..tr(ce::SELECTED).len() + name.len(), gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() })])),
        );
    for group in ce::PATTERN_GROUPS {
        let items: Vec<_> = all.iter().filter(|p| p.2 == group).collect();
        if items.is_empty() {
            continue;
        }
        let mut rows = Vec::new();
        for chunk in items.chunks(8) {
            let cells: Vec<AnyElement> = chunk
                .iter()
                .map(|(id, label, _, _)| {
                    let on = c.p.id == *id;
                    let swatch = Pattern { id: id.to_string(), scale: Some(80), ..Default::default() };
                    let img = crate::dm_pattern::image(&swatch, auto, 0.4, 1, (64.0, 40.0, 2.0));
                    let id = id.to_string();
                    div()
                        .id(gpui::SharedString::from(format!("dm-pattern-{id}")))
                        .flex_1()
                        .h(px(40.0))
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .bg(crate::dm_theme_sheet::colour(&surface))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .when(on, |d| d.border_2().border_color(rgb(t::TEXT)))
                        .cursor_pointer()
                        .tooltip(ui::tip(label.to_string()))
                        .children(img.map(|i| gpui::img(i).size_full().object_fit(gpui::ObjectFit::Cover)))
                        .on_release(cx.listener(move |_, _, _, cx| {
                            let id = id.clone();
                            edit(move |c| c.p.id = id);
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            let pad = 8 - cells.len();
            rows.push(div().flex().gap(px(6.0)).children(cells).children((0..pad).map(|_| div().flex_1())));
        }
        picker = picker.child(div().flex().flex_col().gap(px(6.0)).child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr(group))).children(rows));
    }
    let boxed = ui::with_bar("dm-patterns", div().id("dm-patterns").max_h(px(300.0)).overflow_y_scroll().rounded(px(12.0)).border_1().border_color(rgb(t::BORDER)).p(px(10.0)).child(picker));
    let mut out = vec![section(tr(PATTERN)).child(boxed).into_any_element()];
    if ce::is_tunable(&c.p.id) {
        let (_, alpha) = t::scoped(&crate::appearance::vars(c.light), c.light, || crate::dm_pattern::ink_and_alpha(&Pattern { opacity: Some(dt::OPACITY.1), ..c.p.clone() }, &stage_surface(c, mode), mode));
        let held = (alpha * 100.0).round() as i64;
        let opacity = c.p.opacity.unwrap_or(crate::dm_pattern::OPACITY);
        let fades = dt::PATTERN_FADES
            .into_iter()
            .map(|f| (ce::fade_label(f).to_string(), c.p.fade.as_deref().unwrap_or("none") == f, std::rc::Rc::new(move |_: &mut Client| edit(|c| c.p.fade = (f != "none").then(|| f.to_string()))) as crate::select::Pick))
            .collect();
        let label = |s: &'static str| div().w(px(80.0)).text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(s);
        let ink = c.p.ink.clone().unwrap_or_else(|| auto.into());
        let tuning = section(tr(CUSTOMISE))
            .child(crate::card_page::range("dm-p-scale", tr("Size"), (dt::SCALE.0 as u32, dt::SCALE.1 as u32, 1), c.p.scale.unwrap_or(100) as u32, "%", |_, v| edit(|c| c.p.scale = Some(i64::from(v))), cx))
            .child(crate::card_page::range("dm-p-rotate", tr("Rotation"), (dt::ROTATE.0 as u32, dt::ROTATE.1 as u32, 1), c.p.rotate.unwrap_or(0) as u32, "\u{b0}", |_, v| edit(|c| c.p.rotate = Some(i64::from(v))), cx))
            .child(crate::card_page::range("dm-p-stroke", tr("Line weight"), (dt::STROKE.0 as u32, dt::STROKE.1 as u32, 1), c.p.stroke.unwrap_or(100) as u32, "%", |_, v| edit(|c| c.p.stroke = Some(i64::from(v))), cx))
            .child(crate::card_page::range("dm-p-opacity", tr("Strength"), (dt::OPACITY.0 as u32, dt::OPACITY.1 as u32, 1), opacity.min(held).max(0) as u32, "%", |_, v| edit(|c| c.p.opacity = Some(i64::from(v))), cx))
            .children((opacity > held && held > 0).then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(trf!("Held at {held}% so small text stays readable.", held))))
            .children((held == 0).then(|| {
                div().flex().flex_wrap().items_center().gap(px(10.0)).child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(NO_ROOM))).child(button("dm-darken", tr(DARKEN)).on_release(cx.listener(|_, _, _, cx| {
                    edit(|c| match c.bg {
                        Bg::Yours => (c.bg, c.bg1) = (Bg::Solid, darker(&base(false, t::SURFACE))),
                        _ => (c.bg1, c.bg2) = (darker(&c.bg1), darker(&c.bg2)),
                    });
                    cx.notify();
                })))
            }))
            .child(div().flex().items_center().gap(px(10.0)).child(label(tr("Fade"))).child(div().min_w(px(200.0)).child(crate::select::select("dm-p-fade", ce::fade_label(c.p.fade.as_deref().unwrap_or("none")), fades, cx))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(label(tr("Colour")))
                    .child(well("dm-p-ink", &ink, false, cx))
                    .children(c.p.ink.is_some().then(|| button("dm-p-own", tr(OWN_INK)).on_release(cx.listener(|_, _, _, cx| {
                        edit(|c| c.p.ink = None);
                        cx.notify();
                    }))))
                    .child(button("dm-p-reset", tr(ce::RESET)).on_release(cx.listener(|_, _, _, cx| {
                        edit(|c| c.p = Pattern { id: c.p.id.clone(), icon: c.p.icon.clone(), emoji: c.p.emoji.clone(), ..Default::default() });
                        cx.notify();
                    }))),
            );
        out.push(tuning.into_any_element());
    }
    out
}

fn bubble(text: &'static str, bg: gpui::Background, ink: &str, mine: bool) -> gpui::Div {
    div()
        .max_w(gpui::relative(0.75))
        .when(mine, |d| d.self_end())
        .when(!mine, |d| d.self_start())
        .px_3()
        .py_2()
        .rounded(px(18.0))
        .bg(bg)
        .text_color(crate::dm_theme_sheet::colour(ink))
        .text_size(px(t::TEXT_SM))
        .child(text)
}

fn preview(c: &Custom, cx: &mut Context<Client>) -> AnyElement {
    let mode = if c.light { Mode::Light } else { Mode::Dark };
    let pictured = (c.pane == Pane::Pictures).then(|| crate::theme_pictures::preview(mode)).flatten();
    let worn = pictured.as_ref().map(|p| p.0.clone()).or_else(|| c.applied.clone()).unwrap_or_else(|| theme(c));
    let look = dt::look(&worn, mode);
    let who = if c.server { "general".to_string() } else { c.who.clone() };
    let face = who.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default();
    let stages = ui::tab_list()
        .child(ui::tab("dm-stage-light", tr("Light app"), c.light).on_release(cx.listener(|_, _, _, cx| {
            edit(|c| c.light = true);
            cx.notify();
        })))
        .child(ui::tab("dm-stage-dark", tr("Dark app"), !c.light).on_release(cx.listener(|_, _, _, cx| {
            edit(|c| c.light = false);
            cx.notify();
        })));
    let card = t::scoped(&crate::appearance::vars(c.light), c.light, || {
        let (bg, surface) = match &look.background {
            Background::Solid { color } => (color.clone(), color.clone()),
            Background::Gradient { from, to } => (from.clone(), to.clone()),
            Background::None => (t::hex(t::BG), t::hex(t::SURFACE)),
        };
        let pill = (worn.pattern.is_some() || pictured.is_some()).then(|| {
            let b = dt::backdrop(&surface, mode);
            gpui::Rgba { a: b.alpha as f32, ..crate::dm_theme_sheet::colour(&b.color) }
        });
        let pill_text = |s: &'static str, centre: bool| {
            div().when(centre, |d| d.self_center()).when(!centre, |d| d.self_start()).px(px(10.0)).py(px(2.0)).rounded_full().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).when_some(pill, |d, p| d.bg(p)).child(s)
        };
        let accent = dt::tokens(&worn, mode)[0].1.clone();
        let disc = |size: f32| div().flex().flex_none().items_center().justify_center().size(px(size)).rounded_full().bg(rgb(0xf9a8d4)).text_color(rgb(0x111318)).text_size(px(11.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(face.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p_3()
            .rounded(px(20.0))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(crate::dm_theme_sheet::colour(&bg))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .h(px(380.0))
                    .rounded(px(16.0))
                    .overflow_hidden()
                    .bg(crate::dm_theme_sheet::colour(&surface))
                    .children(worn.pattern.as_ref().map(|p| crate::dm_pattern::fill("dm-custom-preview", p, &surface, mode, 1)))
                    .children(pictured.as_ref().map(|(_, file, veil)| {
                        div()
                            .absolute()
                            .inset_0()
                            .child(gpui::img(file.clone()).absolute().inset_0().size_full().rounded(px(15.0)).object_fit(gpui::ObjectFit::Cover))
                            .child(div().absolute().inset_0().rounded(px(15.0)).bg(gpui::Hsla::from(crate::dm_theme_sheet::colour(&surface)).opacity(*veil)))
                    }))
                    .child(div().flex().flex_none().items_center().gap_2().h(px(44.0)).px_3().bg(crate::dm_theme_sheet::colour(&surface)).text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(disc(24.0)).child(who.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .justify_end()
                            .gap(px(6.0))
                            .px_3()
                            .py(px(10.0))
                            .child(bubble(tr("are we still on for tonight?"), crate::dm_theme_sheet::colour(&look.received).into(), dt::text(&Fill::Solid { color: look.received.clone() }), false))
                            .child(bubble(tr("yes! 8 at the usual place"), crate::dm_theme_sheet::paint(&look.sent), dt::text(&look.sent), true))
                            .child(pill_text(tr("Today"), true))
                            .children((!c.server).then(|| pill_text(tr("You changed the theme"), false)))
                            .child(bubble(tr("ooh, nice"), crate::dm_theme_sheet::colour(&look.received).into(), dt::text(&Fill::Solid { color: look.received.clone() }), false)),
                    )
                    .child(div().flex_none().px_3().pb_3().child(div().flex().items_center().h(px(36.0)).px(px(14.0)).rounded_full().border_1().border_color(rgb(t::BORDER)).bg(crate::dm_theme_sheet::colour(&bg)).text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(trf!("Message {who}", who)))),
            )
            .child(div().text_size(px(11.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr("IN THE LIST")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(40.0))
                    .px_2()
                    .rounded_full()
                    .bg(crate::dm_theme_sheet::colour(&accent))
                    .text_color(crate::dm_theme_sheet::colour(dt::text(&Fill::Solid { color: accent.clone() })))
                    .text_size(px(t::TEXT_SM))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(disc(26.0))
                    .child(who.clone()),
            )
    });
    div().flex().flex_col().gap_3().child(div().flex().child(stages)).child(card).into_any_element()
}

pub fn dialog(window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let c = CUSTOM.lock().expect("custom theme").clone()?;
    if !c.server && !crate::dm_theme_sheet::picking() {
        close();
        return None;
    }
    let done = c.applied.clone().filter(|_| c.server && c.pane != Pane::Pictures);
    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(TITLE)))
        .child(
            div()
                .flex()
                .gap_2()
                .children(done.map(|theme| {
                    ui::button("dm-custom-use", ui::Tone::Primary, ui::Size::Small).child(tr(crate::theme_pictures::USE)).on_release(cx.listener(move |this, _, _, cx| {
                        wear(this, theme.clone());
                        cx.notify();
                    }))
                }))
                .child(button("dm-custom-close", tr(ce::CLOSE)).on_release(cx.listener(|_, _, _, cx| {
                    close();
                    cx.notify();
                }))),
        );
    let pane_tab = |id: &'static str, glyph: &'static str, label: &'static str, pane: Pane, cx: &mut Context<Client>| {
        ui::tab_with_icon(id, glyph, label, c.pane == pane).on_release(cx.listener(move |_, _, _, cx| {
            edit(|c| c.pane = pane);
            crate::select::close();
            cx.notify();
        }))
    };
    let content = match c.pane {
        Pane::Pictures => crate::theme_pictures::pane(c.server, cx),
        Pane::Colours => colour_pane(&c, cx),
        Pane::Pattern => pattern_pane(&c, cx),
    };
    let editor = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_4()
                .pt_3()
                .child(
                    ui::tab_list()
                        .child(pane_tab("dm-pane-pictures", icons::IMAGE_FILL, tr(PICTURES), Pane::Pictures, cx))
                        .child(pane_tab("dm-pane-colour", icons::PALETTE_FILL, tr(COLOUR), Pane::Colours, cx))
                        .child(pane_tab("dm-pane-pattern", icons::SQUARES_FOUR_FILL, tr(PATTERN), Pane::Pattern, cx)),
                )
                .children((c.pane != Pane::Pictures).then(|| ui::button("dm-surprise", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::SHUFFLE_BOLD, 14.0, t::TEXT)).child(tr(ce::SURPRISE)).on_release(cx.listener(|_, _, _, cx| {
                    let n = crate::now_ms() as usize;
                    let ids: Vec<&str> = dt::pattern_ids().collect();
                    edit(|c| {
                        (c.gradient, c.a, c.b) = (true, SURPRISE_FROM[n % 4].into(), SURPRISE_TO[(n / 4) % 4].into());
                        c.p.id = ids[(n / 16) % ids.len()].into();
                        c.p.rotate = Some(((n / 7) % 4) as i64 * 15);
                    });
                    cx.notify();
                })))),
        )
        .child(ui::with_bar("dm-custom-pane", div().id("dm-custom-pane").flex().flex_col().flex_1().min_h(px(0.0)).gap_6().p_4().overflow_y_scroll().children(content)).flex_1());
    let figure = div().id("dm-custom-figure").overflow_y_scroll().flex_none().w(px(384.0)).p_4().rounded_br(px(t::radius_surface())).border_l_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE)).child(preview(&c, cx));
    Some(
        ui::scrim("dm-theme-custom")
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(1024.0))
                    .max_w_full()
                    .h(px(736.0_f32.min(window_h - 32.0)))
                    .overflow_hidden()
                    .rounded(px(t::radius_surface()))
                    .map(ui::sheet_dialog)
                    .text_color(rgb(t::TEXT))
                    .child(header)
                    .child(div().flex().flex_1().min_h(px(0.0)).child(editor).child(figure)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fix_reads_with_its_text() {
        for c in ["#7c3aed", "#facc15", "#808080", "#00ff00"] {
            assert!(contrast(&shade(c, true), "#ffffff") >= dt::MIN_CONTRAST, "{c}");
            assert!(contrast(&shade(c, false), "#000000") >= dt::MIN_CONTRAST, "{c}");
        }
    }
}
