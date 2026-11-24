//! `MemberIdentityCard` on `@gryt/ui`'s `MemberCardView` and `memberCard.css`:
//! the banner in their card's colours, the picture over it, the chips, the
//! fingerprint, the row of actions and the "Who they are" drawer.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, Background, Context,
    FontWeight, MouseButton, Rgba,
};
use crate::theme::{rgb};
use gryt_core::card_style::Fill;
use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};

use crate::{icons, theme as t, Client, Shared};

const FALLBACK_OWL: &str = "#7c5cff";

fn hex(s: &str) -> Option<Rgba> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok().map(rgb)).flatten()
}

/// Commas outside parentheses.
fn split_top(s: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0usize, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// The colours `cardVars` writes: hex, `oklch(L% C H)`, and `color-mix` of
/// those. A mix of two colours is done in sRGB, which is close for a tint.
pub fn css_colour(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("oklch(").and_then(|r| r.strip_suffix(')')) {
        let v: Vec<f64> = inner.split_whitespace().map(|p| p.trim_end_matches('%').parse().ok()).collect::<Option<_>>()?;
        let l = if inner.split_whitespace().next()?.ends_with('%') { v[0] / 100.0 } else { v[0] };
        return hex(&gryt_core::card_colour::hex_of(&gryt_core::card_colour::ok_to_rgb(l, *v.get(1)?, *v.get(2)?)));
    }
    if let Some(inner) = s.strip_prefix("color-mix(").and_then(|r| r.strip_suffix(')')) {
        let parts = split_top(inner);
        let (a, b) = (parts.get(1)?, parts.get(2)?);
        let (a_col, share) = match a.rsplit_once(' ') {
            Some((col, pct)) if pct.ends_with('%') => (col, pct.trim_end_matches('%').parse::<f32>().ok()? / 100.0),
            _ => (*a, 0.5),
        };
        let top = css_colour(a_col)?;
        if *b == "transparent" {
            return Some(Rgba { a: top.a * share, ..top });
        }
        let under = css_colour(b)?;
        let lerp = |x: f32, y: f32| x * share + y * (1.0 - share);
        return Some(Rgba { r: lerp(top.r, under.r), g: lerp(top.g, under.g), b: lerp(top.b, under.b), a: lerp(top.a, under.a) });
    }
    hex(s)
}

enum Paint {
    Solid(Rgba),
    Linear { angle: f32, from: Rgba, to: Rgba, stops: (f32, f32) },
}

/// `linear-gradient([Ndeg,] a, b)`, or a plain colour.
fn css_paint(s: &str) -> Option<Paint> {
    let Some(inner) = s.trim().strip_prefix("linear-gradient(").and_then(|r| r.strip_suffix(')')) else {
        return css_colour(s).map(Paint::Solid);
    };
    let parts = split_top(inner);
    let (angle, stops) = match parts[0].strip_suffix("deg").and_then(|d| d.parse::<f32>().ok()) {
        Some(deg) => (deg, &parts[1..]),
        None => (180.0, &parts[..]),
    };
    let (from, at0) = stop(stops.first()?)?;
    let (to, at1) = stop(stops.last()?)?;
    Some(Paint::Linear { angle, from, to, stops: (at0.unwrap_or(0.0), at1.unwrap_or(1.0)) })
}

/// A gradient stop: its colour, and where it sits when a percentage follows it. A middle stop
/// is left out, so a three-stop gradient is drawn from its ends.
fn stop(s: &str) -> Option<(Rgba, Option<f32>)> {
    let s = s.trim();
    if let Some(colour) = css_colour(s) {
        return Some((colour, None));
    }
    let (colour, at) = s.rsplit_once(' ')?;
    let at = at.strip_suffix('%')?.parse::<f32>().ok()? / 100.0;
    Some((css_colour(colour)?, Some(at)))
}

/// A CSS gradient as GPUI's shader needs it for a `w` by `h` box. The shader
/// squashes the direction to the box's shape and spans the short side, where
/// CSS keeps the angle and spans `|w sin| + |h cos|`.
fn css_gradient(angle: f32, from: Rgba, to: Rgba, stops: (f32, f32), w: f32, h: f32) -> Background {
    let a = angle.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let (gx, gy) = if w > h { (dx, dy * w / h) } else { (dx * h / w, dy) };
    let input = gy.atan2(gx).to_degrees() + 90.0;
    let span = if dx.abs() > dy.abs() { w } else { h };
    let length = (w * dx).abs() + (h * dy).abs();
    let at = |s: f32| (s * length - length / 2.0 + span / 2.0) / span;
    let (p0, p1) = (at(stops.0), at(stops.1));
    linear_gradient(input.rem_euclid(360.0), linear_color_stop(from, p0), linear_color_stop(to, p1))
}

/// A box's `background` from a card variable, painted under its children.
pub(crate) fn fill_layer(css: &str, radii: gpui::Corners<gpui::Pixels>) -> Option<AnyElement> {
    css_paint(css).map(|paint| paint_layer(paint, radii))
}

fn paint_layer(paint: Paint, radii: gpui::Corners<gpui::Pixels>) -> AnyElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let bg: Background = match paint {
                Paint::Solid(c) => c.into(),
                Paint::Linear { angle, from, to, stops } => css_gradient(angle, from, to, stops, f32::from(bounds.size.width), f32::from(bounds.size.height)),
            };
            window.paint_quad(gpui::quad(bounds, radii, bg, gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::default()));
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub(crate) fn owl_of(row: &crate::Row) -> String {
    gryt_core::owl::avatar_seed(&row.name).map(|s| gryt_core::owl::colour(&s)).unwrap_or_else(|| FALLBACK_OWL.into())
}

fn vars_of(row: &crate::Row, base: &str) -> gryt_core::card_vars::CardVars {
    let (tile, mark) = gryt_core::card_marks::pattern_assets_with(&row.profile.card_style, &row.name, row.worn.as_deref(), &|id| crate::custom_emoji::data_url(base, id));
    let appearance = if t::is_light() { Appearance::Light } else { Appearance::Dark };
    card_vars(&row.profile.card_style, &owl_of(row), &VarsOptions { appearance, seed: gryt_core::card_pattern::seed_from_id(&row.id), tile, mark: mark.as_ref() })
}

/// `--pat-img` over the banner, as one picture the banner's size. GPUI draws an SVG at one
/// device pixel per unit, so it's sized at the window's scale and shrunk back to fit.
fn pattern_layer(url: &str, w: f32, h: f32, scale: f32, fade: Option<&str>, all_corners: bool) -> Option<AnyElement> {
    use std::sync::{Arc, Mutex, OnceLock};
    static LAST: OnceLock<Mutex<Option<(String, Arc<gpui::Image>)>>> = OnceLock::new();
    let key = format!("{w}x{h}@{scale}:{fade:?}:{url}");
    let mut last = LAST.get_or_init(Default::default).lock().ok()?;
    let image = match last.as_ref().filter(|(k, _)| *k == key) {
        Some((_, image)) => image.clone(),
        None => {
            let svg = gryt_core::card_pattern::svg_from_url(url)?;
            let svg = gryt_core::card_pattern::banner_svg(&svg, w.into(), h.into(), scale.into(), fade);
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
            *last = Some((key, image.clone()));
            image
        }
    };
    let r = px(t::radius_surface() - 1.0);
    let img = gpui::img(image).absolute().inset_0().size_full();
    Some(if all_corners { img.rounded(r) } else { img.rounded_t(r) }.into_any_element())
}

/// `.gmc[data-fc][data-cover="card"]`: the pattern over the whole card, unfaded. The card's
/// height follows what's on it, so the layer measures itself and asks for a frame when that moves.
fn cover_layer(url: &str, scale: f32) -> AnyElement {
    static SIZE: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);
    let size = SIZE.lock().ok().and_then(|s| *s);
    div()
        .absolute()
        .inset_0()
        .children(size.and_then(|(w, h)| pattern_layer(url, w, h, scale, None, true)))
        .child(
            gpui::canvas(
                |bounds, window, _| {
                    let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    if let Ok(mut held) = SIZE.lock() {
                        if *held != Some(now) {
                            *held = Some(now);
                            window.refresh();
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

/// `.member-row-card`'s two layers (GRYT-1726): the card's banner colours, and a
/// shade darker where the name is. Hidden until the row is pointed at or its card is open.
/// The row's card colour, kept per member: working it out is most of a member list's frame.
fn row_fill(row: &crate::Row) -> String {
    type Key = (gryt_core::card_style::CardStyle, String, Option<String>, bool);
    static CACHE: std::sync::Mutex<Option<std::collections::HashMap<String, (Key, String)>>> = std::sync::Mutex::new(None);
    let key = (row.profile.card_style.clone(), row.name.clone(), row.worn.clone(), t::is_light());
    let mut cache = CACHE.lock().unwrap();
    let cache = cache.get_or_insert_with(Default::default);
    if let Some((_, fill)) = cache.get(&row.id).filter(|(k, _)| *k == key) {
        return fill.clone();
    }
    let vars = vars_of(row, "");
    let name = if vars.attrs.contains_key("data-fc") { "--fc-bg" } else { "--base" };
    let fill = vars.vars.get(name).cloned().unwrap_or_else(|| owl_of(row));
    cache.insert(row.id.clone(), (key, fill.clone()));
    fill
}

/// `radius` is the box's own: GPUI clips to the rectangle, so a smaller one shows past its corners.
pub fn row_layers(row: &crate::Row, group: gpui::SharedString, open: bool, radius: f32) -> Vec<AnyElement> {
    let fill = row_fill(row);
    let shade = |a: f32| Rgba { r: 14.0 / 255.0, g: 15.0 / 255.0, b: 20.0 / 255.0, a };
    let radii = gpui::Corners::all(px(radius));
    [
        fill_layer(&fill, radii),
        Some(paint_layer(Paint::Linear { angle: 90.0, from: shade(0.62), to: shade(0.12), stops: (0.0, 0.75) }, radii)),
    ]
    .into_iter()
    .flatten()
    .map(|layer| {
        let group = group.clone();
        div().absolute().inset_0().when(!open, |d| d.invisible().group_hover(group, |s| s.visible())).child(layer).into_any_element()
    })
    .collect()
}

/// `STATUS` in `MemberCardView`: offline has no colour, and no dot.
fn presence(status: &str) -> (&'static str, Option<u32>) {
    match status {
        "in_voice" => ("In Voice", Some(t::ACCENT)),
        "afk" => ("AFK", Some(t::WARNING)),
        "offline" => ("Offline", None),
        _ => ("Online", Some(t::SUCCESS)),
    }
}


/// `.gmc-ib`: 34px at radius-sm. Plain has the raised fill and a border;
/// quiet and danger are bare and muted until hovered.
fn icon_button(id: impl Into<gpui::ElementId>, glyph: &'static str, plain: bool, ink: Rgba, muted: Rgba, raised: Rgba, border: Rgba, hover: Rgba) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .rounded(px(t::radius_sm()))
        .border_1()
        .cursor_pointer()
        .when(plain, |d| d.bg(raised).border_color(border))
        .when(!plain, |d| d.border_color(gpui::transparent_black()))
        .hover(move |d| d.bg(hover))
        .child(crate::icons::icon_rgba(glyph, 17.0, if plain { ink } else { muted }))
}

/// One of `moreItems`, on the open card. The menu's own items and the debug socket's
/// `card id|block|style` both come through here.
pub fn pick(c: &mut Client, key: &str, cx: &mut Context<Client>) {
    let mut st = c.shared.lock().expect("ui state");
    st.card_menu = false;
    let Some(row) = st.card.as_ref().and_then(|id| st.members.iter().find(|m| &m.id == id)).cloned() else { return };
    let (copy, done) = match key {
        "id" => (row.id.clone(), "Copied user ID"),
        "style" => (gryt_core::card_style::encode(&row.profile.card_style), "Card style copied. Paste it in Edit my card to use it."),
        "block" if row.id != st.me => {
            let blocked = gryt_core::report_user::is_blocked(&st.blocked, &row.id);
            drop(st);
            c.block(&row.id, !blocked);
            cx.notify();
            return;
        }
        _ => return,
    };
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy));
    crate::toasts::push(&mut st, crate::toasts::line("card-copy", done, crate::toasts::Tone::Good, crate::now_ms()));
    drop(st);
    cx.notify();
}

/// Opens or shuts the ••• menu. Open, it has the keyboard, on its first item, unmarked until a key
/// moves it: Chrome's `:focus-visible` stays off after a click.
pub fn toggle_menu(c: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    let mut st = c.shared.lock().expect("ui state");
    st.card_menu = !st.card_menu;
    st.card_menu_at = 0;
    st.card_menu_keyed = false;
    let open = st.card_menu;
    drop(st);
    if open {
        window.focus(&c.card_menu_focus, cx);
    }
    cx.notify();
}

/// `CardMenu` with `moreItems`: `.gmc-pop` 4px under the button and 190px wide, in the card's colours.
/// Escape shuts it, the arrows move round its items, and Enter picks one.
fn more_menu(row: &crate::Row, mine: bool, view: &Shared, focus: &gpui::FocusHandle, text: Rgba, danger: Rgba, bg: Rgba, border: Rgba, hover: Rgba, cx: &mut Context<Client>) -> AnyElement {
    let blocked = gryt_core::report_user::is_blocked(&view.blocked, &row.id);
    let keys: Vec<&'static str> = if mine { vec!["id", "style"] } else { vec!["id", "block", "style"] };
    let marked = view.card_menu_keyed.then(|| keys.get(view.card_menu_at).copied()).flatten();
    let mut item = |key: &'static str, label: &'static str, colour: Rgba| {
        div()
            .id(key)
            .px(px(8.0))
            .py(px(7.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .text_color(colour)
            .when(marked == Some(key), |d| d.bg(hover))
            .hover(move |d| d.bg(hover))
            .on_mouse_down(MouseButton::Left, cx.listener(move |c, _, _, cx| {
                cx.stop_propagation();
                pick(c, key, cx);
            }))
            .child(crate::ui::lift(label))
    };
    let copy_id = item("id", "Copy ID", text);
    let block = (!mine).then(|| if blocked { item("block", "Unblock", text) } else { item("block", "Block", danger) });
    let style = item("style", "Copy card style", text);
    div()
        .absolute()
        .right_0()
        .top(px(38.0))
        .w(px(190.0))
        .p(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .rounded(px(12.0))
        .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.6), offset: gpui::point(px(0.0), px(8.0)), blur_radius: px(24.0), spread_radius: px(-8.0), inset: false }])
        .text_size(px(13.5))
        .track_focus(focus)
        .on_key_down(cx.listener(move |c, e: &gpui::KeyDownEvent, _, cx| {
            let mut st = c.shared.lock().expect("ui state");
            let n = keys.len();
            match e.keystroke.key.as_str() {
                "escape" => st.card_menu = false,
                "down" | "up" => {
                    st.card_menu_at = if e.keystroke.key == "down" { (st.card_menu_at + 1) % n } else { (st.card_menu_at + n - 1) % n };
                    st.card_menu_keyed = true;
                }
                "enter" | "space" => {
                    let key = keys[st.card_menu_at.min(n - 1)];
                    drop(st);
                    cx.stop_propagation();
                    pick(c, key, cx);
                    return;
                }
                _ => return,
            }
            drop(st);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_mouse_down_out(cx.listener(|c, _, _, cx| {
            c.shared.lock().expect("ui state").card_menu = false;
            cx.notify();
        }))
        .child(copy_id)
        .children(block)
        .child(div().my(px(4.0)).border_t_1().border_color(border))
        .child(style)
        .into_any_element()
}

pub fn card(view: &Shared, scale: f32, focus: &gpui::FocusHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.card.clone()?;
    let row = view.members.iter().find(|m| m.id == id)?.clone();
    draw(view, &row, scale, Some(focus), cx)
}

/// The card for `row`. With no `focus` it's a preview: the buttons other people get, drawn and
/// not pressable, as Edit my card shows yours.
pub fn draw(view: &Shared, row: &crate::Row, scale: f32, focus: Option<&gpui::FocusHandle>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let row = row.clone();
    let preview = focus.is_none();
    let mine = row.id == view.me && !preview;
    let style = &row.profile.card_style;
    let owl = owl_of(&row);
    let vars = vars_of(&row, &view.http_base());
    let var = |k: &str| vars.vars.get(k).map(String::as_str);
    let whole = vars.attrs.contains_key("data-fc");
    let colour_of = |k: &str, or: u32| var(k).and_then(css_colour).unwrap_or_else(|| rgb(or));

    // On a card coloured whole, the app's tokens are the card's own.
    let (text, muted) = if whole { (colour_of("--gryt-text", t::TEXT), colour_of("--gryt-muted", t::MUTED)) } else { (rgb(t::TEXT), rgb(t::MUTED)) };
    let (raised, border, hover) = if whole {
        (colour_of("--gryt-surface-raised", t::SURFACE_RAISED), colour_of("--gryt-border", t::BORDER), colour_of("--gryt-surface-hover", t::SURFACE_HOVER))
    } else {
        (rgb(t::SURFACE_RAISED), rgb(t::BORDER), rgb(t::SURFACE_HOVER))
    };
    let surface = if whole { colour_of("--fc-mid", t::SURFACE) } else { rgb(t::SURFACE) };
    // `.gmc-band.gmc-game-activity` in member-card.css: no fill of its own, the verb in the member's accent, and the card's own ink when it is coloured.
    let m_accent = colour_of("--m-accent", t::ACCENT_9);
    let blend = |a: Rgba, b: Rgba, share: f32| Rgba { r: a.r * share + b.r * (1.0 - share), g: a.g * share + b.g * (1.0 - share), b: a.b * share + b.b * (1.0 - share), a: a.a * share + b.a * (1.0 - share) };
    let band_line = blend(m_accent, rgb(t::BORDER), 0.32);
    let band = if vars.attrs.contains_key("data-cc") {
        crate::BandInk { verb: rgb(t::MUTED), muted: rgb(t::MUTED), line: Some(band_line), pip_on: rgb(t::TEXT), pip_off: rgb(t::BORDER), slot: (rgb(t::SURFACE_HOVER), rgb(t::SURFACE_RAISED)), slot_ink: Rgba { a: 0.7, ..rgb(t::MUTED) } }
    } else {
        crate::BandInk { verb: blend(m_accent, text, 0.75), muted, line: (!whole).then_some(band_line), pip_on: m_accent, pip_off: border, slot: (hover, raised), slot_ink: Rgba { a: 0.7, ..muted } }
    };
    let r = px(t::radius_surface() - 1.0);
    let card_fill = if whole { var("--fc-bg").and_then(|c| fill_layer(c, gpui::Corners::all(r))) } else { None };
    let banner_picture = row.banner.as_ref().filter(|(_, video)| !video).and_then(|(id, _)| {
        crate::banner::picture(id, || view.file_url(id, false).map(|u| (u, view.token.clone()))).map(|p| (id.clone(), p))
    });
    let banner_fill = if whole || banner_picture.is_some() { None } else { fill_layer(var("--base").unwrap_or(&owl), gpui::Corners { top_left: r, top_right: r, ..Default::default() }) };
    let short = style.banner_short || row.banner.is_none() && (style.pattern == "none" || style.fill == Fill::Owl && style.pattern.is_empty());
    let fade_none = vars.attrs.get("data-fade").map(String::as_str) == Some("none");
    let over_fade = !whole && !fade_none;

    let (label, dot) = presence(&row.presence);
    let picture = view.avatar_url(&row.id).and_then(|url| crate::images::cache().get(&url));
    let avatar_file = row.avatar.clone();
    // A preview has no member list behind it, so no chips or fingerprint. Amber marks "no account"
    // and nothing else, so the tier only shows when it's that.
    let chips: Vec<(String, bool)> = if preview {
        Vec::new()
    } else {
        gryt_core::member_chips::role_pills(Some(&row.roles), &row.role, &view.roles).into_iter().map(|(_, name)| (name, false)).chain((row.tier == "local").then(|| ("No account".to_string(), true))).collect()
    };
    let local = row.tier == "local";

    let avatar = div()
        .relative()
        .flex_none()
        .child(
            div()
                .id("card-avatar")
                .size(px(64.0))
                .p(px(3.0))
                .rounded(px(t::radius_full()))
                .when(avatar_file.is_some() && !preview, |d| d.cursor_pointer())
                .when(!preview, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    if let Some(file) = avatar_file.clone() {
                        this.open_lightbox(vec![file], 0);
                        cx.notify();
                    }
                })))
                .child(match (crate::owls::designed_for(&row.name, row.worn.as_deref()).or(picture), playing_avatar(view, &row)) {
                    // `CardVideo`: the avatar plays, its still showing until it starts.
                    (still, Some(url)) => div()
                        .size_full()
                        .rounded(px(t::radius_full()))
                        .border_2()
                        .border_color(surface)
                        .child(crate::member_card::card_video(&url, still, |i| i.rounded(px(t::radius_full()))))
                        .into_any_element(),
                    (Some(image), None) => gpui::img(image).size_full().rounded(px(t::radius_full())).border_2().border_color(surface).into_any_element(),
                    (None, None) => div()
                        .flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .rounded(px(t::radius_full()))
                        .bg(raised)
                        .border_2()
                        .border_color(surface)
                        .text_size(px(18.0))
                        .child(crate::ui::owl_fill(&row.name))
                        .into_any_element(),
                }),
        )
        .children(dot.map(|c| {
            div().absolute().right(px(2.0)).bottom(px(2.0)).size(px(16.0)).rounded(px(t::radius_full())).bg(rgb(c)).border(px(3.0)).border_color(surface)
        }));

    let over = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .flex()
        .items_end()
        .gap_3()
        .pt(px(if short { 12.0 } else { 36.0 }))
        .px(px(14.0))
        .pb(px(12.0))
        .when(over_fade, |d| d.bg(linear_gradient(180.0, linear_color_stop(Rgba { a: 0.0, ..surface }, 0.0), linear_color_stop(surface, 1.0))))
        .child(avatar)
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .line_height(gpui::relative(1.4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(21.0))
                        .line_height(px(23.1))
                        .font_family(t::font_body_extrabold())
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(text)
                        .child(crate::ui::lift(row.name.clone()))
                        .children(row.tag.as_deref().map(|tag| crate::chat::name_tag(tag, 21.0))),
                )
                // `.gmc[data-fc] .gmc-st { color: var(--gryt-text) !important }`: a card coloured whole writes it in its own ink.
                .child(div().text_size(px(12.5)).text_color(if whole { text } else { dot.map(rgb).unwrap_or(muted) }).child(crate::ui::lift(label))),
        );

    let banner_h = if short { 96.0 } else { 164.0 };
    // Inside the card's 1px border. A card coloured whole fades it out, unless it covers the whole card.
    let cover_card = vars.attrs.get("data-cover").map(String::as_str) == Some("card");
    let fade = whole.then(|| vars.attrs.get("data-fade").map(String::as_str).unwrap_or("bottom"));
    // A picture or video covers the pattern, unless the pattern sits in front of it.
    let front = vars.attrs.get("data-player").map(String::as_str) == Some("front");
    let pattern = if cover_card || (banner_picture.is_some() || row.banner.as_ref().is_some_and(|(_, v)| *v)) && !front { None } else { var("--pat-img").and_then(|url| pattern_layer(url, 318.0, banner_h, scale, fade, false)) };
    let picture_layer = banner_picture.map(|(id, p)| {
        let drawn = crate::banner::drawn(&id, &p, (318.0 * scale).round() as u32, (banner_h * scale).round() as u32, fade);
        gpui::img(gpui::ImageSource::Render(drawn)).absolute().inset_0().size_full().rounded_t(px(t::radius_surface() - 1.0))
    });
    let cover = if whole && cover_card { var("--pat-img").map(|url| cover_layer(url, scale)) } else { None };
    // A video banner plays across the top, as `bannerType="video"` does.
    let video_banner = row
        .banner
        .as_ref()
        .filter(|(_, video)| *video)
        // A picked banner not sent yet plays from its file.
        .and_then(|(id, _)| if id.starts_with('/') { Some(id.clone()) } else { view.file_url(id, false) })
        .map(|url| {
            let shape = |i: gpui::Img| i.rounded_t(px(t::radius_surface() - 1.0));
            let video = match fade {
                Some(fade) => card_video_faded(&url, 318.0 / banner_h, fade, shape),
                None => card_video(&url, None, shape),
            };
            div().absolute().inset_0().size_full().child(video)
        });
    let banner = div()
        .relative()
        .h(px(banner_h))
        .rounded_t(px(t::radius_surface() - 1.0))
        .overflow_hidden()
        .children(banner_fill)
        .children(picture_layer)
        .children(video_banner)
        .children(pattern)
        .child(over);

    let fingerprint = row.fingerprint.clone().filter(|_| local).map(|value| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .text_size(px(12.0))
            .child(div().line_height(px(16.2)).text_color(muted).child(crate::ui::lift("Fingerprint")))
            .child(
                // `.gmc-code`: grouped in fours with .35em between, so it can be read aloud.
                div()
                    .rounded(px(t::radius_sm()))
                    .border_1()
                    .border_color(border)
                    .bg(raised)
                    .px_2()
                    .py(px(6.0))
                    .font_family(t::font_mono())
                    .line_height(px(16.8))
                    .text_color(text)
                    // A space and a three-per-em space come to the space plus `word-spacing: .35em`.
                    .child(crate::ui::lift(crate::grouped(&value).replace(' ', " \u{2004}"))),
            )
            .child(div().line_height(px(16.2)).text_color(muted).child(crate::ui::lift("Names are not unique. Check the fingerprint if it matters.")))
    });

    let host = view.host.clone();
    let can_message = !mine && view.can("send_direct_messages");
    let can_report = !mine && view.can("report_messages");
    let (dm_host, dm_id) = (host.clone(), row.id.clone());
    let mention_name = row.name.clone();
    let report_target = gryt_core::report_user::Target { server_user_id: row.id.clone(), nickname: row.name.clone() };
    let friend_buttons = if mine || preview { Vec::new() } else { crate::friend_button::card_buttons(view, &host, &row.id, text, muted, raised, border, hover, cx) };

    let acts = if preview {
        let still = |id: &'static str, glyph: &'static str, plain: bool, ink: Rgba| icon_button(id, glyph, plain, ink, muted, raised, border, hover).cursor_default();
        let danger = if whole { colour_of("--gryt-danger", t::DANGER) } else { rgb(t::DANGER) };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(still("preview-message", icons::CHAT_TEARDROP_TEXT_FILL, true, text).aria_label("Message"))
            .child(still("preview-friend", icons::USER_PLUS_FILL, true, text))
            .child(still("preview-mention", icons::AT_BOLD, false, text).aria_label("Mention"))
            .children(row.worn.is_some().then(|| still("preview-copy", icons::COPY_FILL, false, text).aria_label("Copy avatar")))
            .child(div().flex_1())
            .child(icon_button("preview-report", icons::FLAG_FILL, false, danger, danger, raised, border, hover).aria_label("Report").cursor_default())
            .child(still("preview-more", icons::DOTS_THREE_BOLD, false, text).aria_label("More"))
    } else {
        div()
        .flex()
        .items_center()
        .gap_1()
        .when(can_message, |d| {
            d.child(icon_button("card-message", icons::CHAT_TEARDROP_TEXT_FILL, true, text, muted, raised, border, hover).aria_label("Message").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.message_person(&dm_host, &dm_id);
                    this.shared.lock().expect("ui state").card = None;
                    cx.notify();
                }),
            ))
        })
        .children(friend_buttons)
        .when(!mine, |d| {
            d.child(icon_button("card-mention", icons::AT_BOLD, false, text, muted, raised, border, hover).aria_label("Mention").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.mention(&mention_name, window, cx);
                    this.shared.lock().expect("ui state").card = None;
                    cx.notify();
                }),
            ))
        })
        // `onEdit` on your own card: quiet, first in the row, opens Edit my card.
        .when(mine, |d| {
            d.child(icon_button("card-edit", icons::PENCIL_SIMPLE_FILL, false, text, muted, raised, border, hover).aria_label("Edit my card").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.shared.lock().expect("ui state").card = None;
                    crate::card_page::open(this, window, cx);
                    cx.notify();
                }),
            ))
        })
        .child(div().flex_1())
        .when(can_report, |d| {
            d.child(icon_button("card-report", icons::FLAG_FILL, false, text, muted, raised, border, hover).aria_label("Report").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.open_report_user(report_target.clone(), window, cx);
                    cx.notify();
                }),
            ))
        })
        .child(
            div()
                .relative()
                .child(icon_button("card-more", icons::DOTS_THREE_BOLD, false, text, muted, raised, border, hover).aria_label("More").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        toggle_menu(this, window, cx);
                    }),
                ))
                .when(view.card_menu, |d| {
                    let danger = if whole { colour_of("--gryt-danger", t::DANGER) } else { rgb(t::DANGER) };
                    let menu_bg = if whole { colour_of("--fc-mid", t::SURFACE_RAISED) } else { rgb(t::SURFACE_RAISED) };
                    match focus {
                        Some(focus) => d.child(gpui::deferred(more_menu(&row, mine, view, focus, text, danger, menu_bg, border, hover, cx)).with_priority(1)),
                        None => d,
                    }
                }),
        )
    };

    let who_open = view.card_who && !preview;
    let summary = div()
        .id("card-who")
        .flex()
        .items_center()
        .gap(px(6.0))
        .pt(px(10.0))
        .border_t_1()
        .border_color(border)
        .text_size(px(12.0))
        .line_height(px(16.8))
        .font_family(t::font_body_bold())
        .font_weight(FontWeight::BOLD)
        .text_color(muted)
        .when(!preview, |d| {
            d.cursor_pointer().hover(move |d| d.text_color(text)).on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                st.card_who = !st.card_who;
                drop(st);
                cx.notify();
            }))
        })
        .child(crate::ui::lift("Who they are"))
        .child(
            gpui::svg()
                .path(icons::CARET_DOWN_BOLD)
                .size(px(10.0))
                .flex_none()
                .text_color(muted)
                .when(who_open, |s| s.with_transformation(gpui::Transformation::rotate(gpui::radians(std::f32::consts::PI)))),
        );
    // `.gmc-who dl`: a label on the left in muted 12px, its answer on the right in 13px.
    let facts: Vec<(&str, String)> = [
        gryt_core::member_facts::Tier::parse(&row.tier).map(|tier| ("Account", tier.label().to_string())),
        row.joined_ms.map(|ms| ("Joined", crate::short_month_date(ms))),
        gryt_core::member_facts::describe_renames(row.renames.0, row.renames.1.as_deref(), crate::now_ms(), &crate::short_month_date).map(|r| ("Name", r)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let who = div().flex().flex_col().child(summary).when(who_open && !facts.is_empty(), |d| {
        d.child(
            div().mt(px(10.0)).flex().flex_col().gap(px(6.0)).children(facts.into_iter().map(|(label, answer)| {
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(14.0))
                    .child(div().flex_none().text_size(px(12.0)).text_color(muted).child(crate::ui::lift(label)))
                    .child(div().flex_1().min_w_0().text_size(px(13.0)).text_color(text).text_right().child(crate::ui::lift(answer)))
            })),
        )
    });

    let body = div()
        .flex()
        .flex_col()
        .gap_3()
        .pt_3()
        .px_4()
        .pb_4()
        .when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.0)).children(chips.into_iter().map(|(name, amber)| {
            // `.gmc-chip.amber`: warning at 18% on the surface, its border at 45%.
            let (fill, edge) = if amber { (t::mix(t::WARNING, t::SURFACE, 0.18), t::mix(t::WARNING, t::SURFACE, 0.45)) } else { (t::mix(t::ACCENT, t::SURFACE, 0.2), t::mix(t::ACCENT, t::SURFACE, 0.4)) };
            div()
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(t::radius_full()))
                    .border_1()
                    .text_size(px(12.0))
                    .line_height(px(16.8))
                    .font_family(t::font_body_bold())
                    .font_weight(FontWeight::BOLD)
                    .text_color(text)
                    .when(whole, |d| d.bg(Rgba { a: 0.1, ..text }).border_color(Rgba { a: 0.24, ..text }))
                    .when(!whole, |d| d.bg(rgb(fill)).border_color(rgb(edge)))
                    .child(crate::ui::lift(name))
        }))))
        .children(fingerprint)
        .child(acts)
        .child(who);

    Some(
        div()
            .id(if preview { "member-card-preview" } else { "member-card" })
            .flex()
            .flex_col()
            .w(px(320.0))
            // `.gmc.menu-open { overflow: visible }`, so the menu can hang out of the card.
            .when(!view.card_menu, |d| d.overflow_hidden())
            .relative()
            .rounded(px(t::radius_surface()))
            .when(!whole, |d| d.bg(rgb(t::SURFACE)))
            .children(card_fill)
            .children(cover)
            .border_1()
            .border_color(if whole { gpui::transparent_black().into() } else { border })
            .text_size(px(14.0))
            .line_height(gpui::relative(1.4))
            .text_color(text)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(banner)
            .children((row.presence != "offline").then(|| row.game.as_ref().map(|g| crate::game_band(g, &band))).flatten())
            .child(body)
            .into_any_element(),
    )
}

/// Where a member's video avatar plays from, when it's a video and no designed owl wins over it.
pub(crate) fn playing_avatar(view: &Shared, row: &crate::Row) -> Option<String> {
    (row.avatar_video && row.worn.is_none()).then(|| view.file_url(row.avatar.as_deref()?, false)).flatten()
}

/// `card_video` for a banner on a card coloured whole, faded the way its picture banner is.
pub(crate) fn card_video_faded(url: &str, aspect: f32, fade: &str, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    #[cfg(target_os = "macos")]
    return crate::media_player::looping_faded(url, aspect, fade, shape);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (url, aspect, fade, shape);
        div().size_full().into_any_element()
    }
}

/// The macOS player, muted and looping and shaped by `shape`; elsewhere the still.
pub(crate) fn card_video(url: &str, still: Option<std::sync::Arc<gpui::Image>>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    #[cfg(target_os = "macos")]
    return crate::media_player::looping(url, still, shape);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        still.map_or_else(|| div().size_full().into_any_element(), |i| shape(gpui::img(i)).size_full().into_any_element())
    }
}
