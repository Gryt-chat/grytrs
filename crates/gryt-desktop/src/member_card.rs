use gryt_core::lang::tr;
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, Background, Context,
    FontWeight, MouseButton, Rgba,
};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::card_style::Fill;
use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};

use crate::{icons, theme as t, Client, Shared};

const FALLBACK_OWL: &str = "#7c5cff";

fn hex(s: &str) -> Option<Rgba> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok().map(rgb)).flatten()
}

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

#[derive(Debug)]
enum Paint {
    Solid(Rgba),
    Linear { angle: f32, from: Rgba, to: Rgba, stops: (f32, f32) },
    // GPUI gradients take two stops, so a top-to-bottom one with a middle stop (Dusk) is two quads.
    Split { from: Rgba, mid: Rgba, at: f32, to: Rgba },
}

fn css_paint(s: &str) -> Option<Paint> {
    let Some(inner) = s.trim().strip_prefix("linear-gradient(").and_then(|r| r.strip_suffix(')')) else {
        return css_colour(s).map(Paint::Solid);
    };
    let parts = split_top(inner);
    let (angle, stops) = match parts[0].strip_suffix("deg").and_then(|d| d.parse::<f32>().ok()) {
        Some(deg) => (deg, &parts[1..]),
        None => (180.0, &parts[..]),
    };
    if let ([first, middle, last], 180.0) = (stops, angle) {
        if let ((from, _), (mid, Some(at)), (to, _)) = (stop(first)?, stop(middle)?, stop(last)?) {
            return Some(Paint::Split { from, mid, at, to });
        }
    }
    let (from, at0) = stop(stops.first()?)?;
    let (to, at1) = stop(stops.last()?)?;
    Some(Paint::Linear { angle, from, to, stops: (at0.unwrap_or(0.0), at1.unwrap_or(1.0)) })
}

fn stop(s: &str) -> Option<(Rgba, Option<f32>)> {
    let s = s.trim();
    if let Some(colour) = css_colour(s) {
        return Some((colour, None));
    }
    let (colour, at) = s.rsplit_once(' ')?;
    let at = at.strip_suffix('%')?.parse::<f32>().ok()? / 100.0;
    Some((css_colour(colour)?, Some(at)))
}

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

pub(crate) fn fill_layer(css: &str, radii: gpui::Corners<gpui::Pixels>) -> Option<AnyElement> {
    css_paint(css).map(|paint| paint_layer(paint, radii))
}

fn paint_layer(paint: Paint, radii: gpui::Corners<gpui::Pixels>) -> AnyElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let bg: Background = match paint {
                Paint::Solid(c) => c.into(),
                Paint::Linear { angle, from, to, stops } => css_gradient(angle, from, to, stops, w, h),
                Paint::Split { from, mid, at, to } => {
                    let top = gpui::Bounds::new(bounds.origin, gpui::size(bounds.size.width, px(h * at)));
                    let bottom = gpui::Bounds::new(gpui::point(bounds.origin.x, top.bottom()), gpui::size(bounds.size.width, px(h * (1.0 - at))));
                    let top_radii = gpui::Corners { bottom_left: px(0.0), bottom_right: px(0.0), ..radii };
                    let bottom_radii = gpui::Corners { top_left: px(0.0), top_right: px(0.0), ..radii };
                    for (b, r, bg) in [(top, top_radii, css_gradient(180.0, from, mid, (0.0, 1.0), w, h * at)), (bottom, bottom_radii, css_gradient(180.0, mid, to, (0.0, 1.0), w, h * (1.0 - at)))] {
                        window.paint_quad(gpui::quad(b, r, bg, gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::default()));
                    }
                    return;
                }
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

fn pattern_layer(url: &str, w: f32, h: f32, scale: f32, fade: Option<&str>, all_corners: bool) -> Option<AnyElement> {
    use std::sync::{Arc, Mutex};
    static HELD: Mutex<Vec<(String, Arc<gpui::Image>)>> = Mutex::new(Vec::new());
    let key = format!("{w}x{h}@{scale}:{fade:?}:{url}");
    let mut held = HELD.lock().ok()?;
    let image = match held.iter().find(|(k, _)| *k == key) {
        Some((_, image)) => image.clone(),
        None => {
            let svg = gryt_core::card_pattern::svg_from_url(url)?;
            let svg = gryt_core::card_pattern::banner_svg(&svg, w.into(), h.into(), scale.into(), fade);
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
            if held.len() >= 4 {
                crate::images::retire(held.remove(0).1);
            }
            held.push((key, image.clone()));
            image
        }
    };
    let r = px(t::radius_surface() - 1.0);
    let img = gpui::img(image).absolute().inset_0().size_full();
    Some(if all_corners { img.rounded(r) } else { img.rounded_t(r) }.into_any_element())
}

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
                            // refresh() is dropped mid-draw, which left the pattern off until something else redrew.
                            window.request_animation_frame();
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

#[derive(Clone)]
struct RowLook {
    fill: String,
    pattern: Option<String>,
    light: bool,
    text: Option<String>,
    muted: Option<String>,
}

fn row_look(row: &crate::Row) -> RowLook {
    type Key = (gryt_core::card_style::CardStyle, String, Option<String>, bool);
    static CACHE: std::sync::Mutex<Option<std::collections::HashMap<String, (Key, RowLook)>>> = std::sync::Mutex::new(None);
    let key = (row.profile.card_style.clone(), row.name.clone(), row.worn.clone(), t::is_light());
    let mut cache = CACHE.lock().unwrap();
    let cache = cache.get_or_insert_with(Default::default);
    if let Some((_, look)) = cache.get(&row.id).filter(|(k, _)| *k == key) {
        return look.clone();
    }
    // A whole-card look picks a fill its own text reads on. A banner-only one doesn't, and a row puts text on it.
    let mut whole = row.clone();
    whole.profile.card_style.colours_banner = false;
    let vars = vars_of(&whole, "").vars;
    let hex = |k: &str| vars.get(k).and_then(|v| css_colour(v)).map(|c| format!("#{:06x}", u32::from(c) >> 8));
    let look = RowLook {
        fill: vars.get("--fc-bg").cloned().unwrap_or_else(|| owl_of(row)),
        pattern: vars.get("--pat-img").cloned(),
        light: vars.get("colorScheme").is_some_and(|s| s == "light"),
        text: hex("--gryt-text"),
        muted: hex("--gryt-muted"),
    };
    cache.insert(row.id.clone(), (key, look.clone()));
    look
}

// Draws what sits on a row's card in the card's own colours, whatever the app's theme is.
pub(crate) fn on_card<R>(row: &crate::Row, shown: bool, build: impl FnOnce() -> R) -> R {
    if !shown {
        return build();
    }
    let look = row_look(row);
    let mut vars = crate::appearance::vars(look.light);
    for (name, colour) in [("neutral-12", look.text), ("neutral-11", look.muted)] {
        vars.extend(colour.map(|c| (format!("--gryt-{name}"), c)));
    }
    t::scoped(&vars, look.light, build)
}

// Gryt's `.gryt-member-item-card::before/::after`: `transition: opacity 0.15s ease`, from wherever it was.
const CARD_FADE_MS: f32 = 150.0;

thread_local! {
    static CARD_SHOWN: std::cell::RefCell<std::collections::HashMap<String, (bool, f32, i64)>> = std::cell::RefCell::new(std::collections::HashMap::new());
    static HOVERED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
    static ROLES_OPEN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn roles_open(id: &str) -> bool {
    ROLES_OPEN.with_borrow(|o| o.as_deref() == Some(id))
}

fn card_at((on, from, since): (bool, f32, i64), now: i64) -> f32 {
    let k = ((now - since) as f32 / CARD_FADE_MS).clamp(0.0, 1.0);
    let k = if gryt_core::spring::reduced() { 1.0 } else { t::cubic_bezier(0.25, 0.1, 0.25, 1.0, k) };
    from + (if on { 1.0 } else { 0.0 } - from) * k
}

pub fn row_hovered(id: &str, on: bool) {
    HOVERED.with_borrow_mut(|h| if on { h.insert(id.to_string()) } else { h.remove(id) });
}

fn card_opacity(key: &str, open: bool) -> f32 {
    let now = crate::now_ms();
    let on = open || HOVERED.with_borrow(|h| h.contains(key));
    CARD_SHOWN.with_borrow_mut(|m| {
        let was = m.get(key).copied().unwrap_or((on, if on { 1.0 } else { 0.0 }, 0));
        if was.0 != on {
            m.insert(key.to_string(), (on, card_at(was, now), now));
        }
        m.entry(key.to_string()).or_insert(was);
        let state = m[key];
        if now - state.2 < CARD_FADE_MS as i64 {
            crate::ANIMATE_UNTIL.fetch_max(now + 20, std::sync::atomic::Ordering::Relaxed);
        }
        card_at(state, now)
    })
}

pub fn row_layers(row: &crate::Row, key: &str, open: bool, radius: f32) -> Vec<AnyElement> {
    let RowLook { fill, pattern, light, .. } = row_look(row);
    let shown = card_opacity(key, open);
    // The mini card in a DM has another size than the list row this measures.
    let size = crate::probe::bounds(&format!("member-row:{}", row.id)).filter(|_| key == row.id && shown > 0.0).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    let pattern = pattern.zip(size).and_then(|(url, (w, h))| crate::poster::pattern_image(&url, w, h));
    let shade = |a: f32| Rgba { a, ..gpui::rgb(if light { 0xffffff } else { 0x0e0f14 }) };
    let radii = gpui::Corners::all(px(radius));
    [
        fill_layer(&fill, radii),
        pattern.map(|i| gpui::img(i).size_full().rounded(px(radius)).into_any_element()),
        Some(paint_layer(Paint::Linear { angle: 90.0, from: shade(0.62), to: shade(0.12), stops: (0.0, 0.75) }, radii)),
    ]
    .into_iter()
    .flatten()
    .map(|layer| {
        div().absolute().inset_0().opacity(shown).when(shown == 0.0, |d| d.invisible()).child(layer).into_any_element()
    })
    .collect()
}

fn voice_channel_name<'a>(channels: impl IntoIterator<Item = (&'a str, &'a str)>, presence: &str, voice: Option<&str>) -> Option<&'a str> {
    let id = voice.filter(|_| presence == "in_voice")?;
    channels.into_iter().find(|(c, _)| *c == id).map(|(_, name)| name)
}

fn presence(status: &str) -> (&'static str, Option<u32>) {
    match status {
        "in_voice" => (tr("In Voice"), Some(t::ACCENT)),
        "afk" => ("AFK", Some(t::WARNING)),
        "offline" => (tr("Offline"), None),
        _ => (tr("Online"), Some(t::SUCCESS)),
    }
}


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

pub fn pick(c: &mut Client, key: &str, cx: &mut Context<Client>) {
    let (card, host, local) = {
        let mut st = c.shared.lock().expect("ui state");
        st.card_menu = false;
        let local = (st.card.as_ref().and_then(|id| st.members.iter().find(|m| &m.id == id)).cloned(), st.me.clone(), st.blocked.clone());
        (st.card.clone(), st.card_host.clone(), local)
    };
    let other = host.and_then(|h| c.servers.iter().find(|s| s.host == h && !std::sync::Arc::ptr_eq(&s.shared, &c.shared)));
    let (row, me, blocked, commands, shared) = match other {
        Some(s) => {
            let o = s.shared.lock().expect("ui state");
            (card.as_ref().and_then(|id| o.members.iter().find(|m| &m.id == id)).cloned(), o.me.clone(), o.blocked.clone(), s.commands.clone(), s.shared.clone())
        }
        None => (local.0, local.1, local.2, c.commands.clone(), c.shared.clone()),
    };
    let Some(row) = row else { return };
    let (copy, done) = match key {
        "id" => (row.id.clone(), tr("Copied user ID")),
        "style" => (gryt_core::card_style::encode(&row.profile.card_style), tr("Card style copied. Paste it in Edit my card to use it.")),
        "block" if row.id != me => {
            let blocked = gryt_core::report_user::is_blocked(&blocked, &row.id);
            let id = row.id.clone();
            if !blocked {
                crate::hide_dm_with(&mut shared.lock().expect("ui state"), &id);
            }
            let _ = commands.send(if blocked { gryt_core::session::Command::Unblock(id) } else { gryt_core::session::Command::Block(id) });
            cx.notify();
            return;
        }
        _ => return,
    };
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy));
    crate::toasts::push(&mut c.shared.lock().expect("ui state"), crate::toasts::line("card-copy", done, crate::toasts::Tone::Good, crate::now_ms()));
    cx.notify();
}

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

fn more_menu(row: &crate::Row, mine: bool, view: &Shared, focus: &gpui::FocusHandle, text: Rgba, danger: Rgba, bg: Rgba, border: Rgba, hover: Rgba, cx: &mut Context<Client>) -> AnyElement {
    let blocked = gryt_core::report_user::is_blocked(&view.blocked, &row.id);
    let keys: Vec<&'static str> = if mine { vec!["id", "style"] } else { vec!["id", "block", "style"] };
    let marked = view.card_menu_keyed.then(|| keys.get(view.card_menu_at).copied()).flatten();
    let item = |key: &'static str, label: &'static str, colour: Rgba| {
        div()
            .id(key)
            .px(px(8.0))
            .py(px(7.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .text_color(colour)
            .when(marked == Some(key), |d| d.bg(hover))
            .hover(move |d| d.bg(hover))
            .on_pick(cx.listener(move |c, _, _, cx| {
                cx.stop_propagation();
                pick(c, key, cx);
            }))
            .child(crate::ui::lift(label))
    };
    let copy_id = item("id", tr("Copy ID"), text);
    let block = (!mine).then(|| if blocked { item("block", tr("Unblock"), text) } else { item("block", tr("Block"), danger) });
    let style = item("style", tr("Copy card style"), text);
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
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(copy_id)
        .children(block)
        .child(div().my(px(4.0)).border_t_1().border_color(border))
        .child(style)
        .into_any_element()
}

fn moderation(view: &Shared, row: &crate::Row, text: Rgba, muted: Rgba, raised: Rgba, border: Rgba, hover: Rgba, danger: Rgba, menu_bg: Rgba, edge: Rgba, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::server_confirm::Item;
    let m = crate::user_menu::moderation_of(view, &row.id, &row.role, false);
    if m.disconnect.is_none() && m.voice.is_empty() && m.removal.is_empty() && m.giveable.is_empty() {
        return None;
    }
    let mut button = |item: Item| {
        let (key, glyph, plain, ink) = match item {
            Item::Mute { muted } => ("card-mod-mute", icons::MICROPHONE_SLASH_FILL, true, if muted { danger } else { text }),
            Item::Deafen { deafened } => ("card-mod-deafen", icons::SPEAKER_SLASH_FILL, true, if deafened { danger } else { text }),
            Item::Disconnect => ("card-mod-disconnect", icons::PHONE_DISCONNECT_FILL, true, text),
            Item::Kick => ("card-mod-kick", icons::SIGN_OUT_FILL, false, danger),
            Item::Ban => ("card-mod-ban", icons::PROHIBIT_FILL, false, danger),
        };
        let (id, name) = (row.id.clone(), row.name.clone());
        icon_button(key, glyph, plain, ink, danger, raised, border, if plain { hover } else { Rgba { a: 0.12, ..danger } })
            .size(px(30.0))
            .aria_label(item.label())
            .tooltip(crate::ui::tip(item.label()))
            .on_release(cx.listener(move |this, _, window, cx| {
                crate::user_menu::run(this, item, id.clone(), name.clone(), window, cx);
                cx.notify();
            }))
    };
    let voice: Vec<_> = if m.in_voice { m.voice.iter().map(|&i| button(i)).collect() } else { Vec::new() };
    let disconnect = m.disconnect.map(&mut button);
    let removal: Vec<_> = m.removal.iter().map(|&i| button(i)).collect();
    let open = roles_open(&row.id);
    let roles = (!m.giveable.is_empty()).then(|| {
        let who = row.id.clone();
        let items = m.giveable.iter().enumerate().map(|(ix, r)| {
            let (holds, id, role) = (m.theirs.contains(&r.id), row.id.clone(), r.id.clone());
            div()
                .id(("card-mod-role", ix))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(7.0))
                .rounded(px((t::radius_md() - 6.0).max(0.0)))
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .on_pick(cx.listener(move |this, _, _, cx| {
                    ROLES_OPEN.set(None);
                    this.member_role(!holds, &id, &role);
                    cx.notify();
                }))
                .child(div().w(px(14.0)).flex_none().children(holds.then(|| icons::icon_rgba(icons::CHECK_BOLD, 14.0, text))))
                .child(crate::ui::lift(r.name.clone()))
        });
        let menu = div()
            .absolute()
            .left_0()
            .top(px(34.0))
            .w(px(190.0))
            .p(px(6.0))
            .bg(menu_bg)
            .border_1()
            .border_color(border)
            .rounded(px(t::radius_md()))
            .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.6), offset: gpui::point(px(0.0), px(8.0)), blur_radius: px(24.0), spread_radius: px(-8.0), inset: false }])
            .text_size(px(13.5))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                ROLES_OPEN.set(None);
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items);
        div()
            .relative()
            .child(
                div()
                    .id("card-mod-roles")
                    .role(gpui::Role::Button)
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(t::radius_sm()))
                    .border_1()
                    .border_color(border)
                    .bg(raised)
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .text_size(px(12.5))
                    .font_family(t::font_body_bold())
                    .font_weight(FontWeight::BOLD)
                    .aria_label(tr("Give or take roles"))
                    .when(!open, |d| d.tooltip(crate::ui::tip(tr("Give or take roles"))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                        if !open {
                            crate::ui::menu_pressed(e.position);
                        }
                        ROLES_OPEN.set((!open).then(|| who.clone()));
                        cx.notify();
                    }))
                    .child(icons::icon_rgba(icons::SHIELD_CHECK_FILL, 17.0, text))
                    .child(crate::ui::lift(tr("Roles")))
                    .child(icons::icon_rgba(icons::CARET_DOWN_BOLD, 10.0, text)),
            )
            .when(open, |d| d.child(gpui::deferred(menu).with_priority(1)))
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(t::radius_md()))
            .border_1()
            .border_dashed()
            .border_color(edge)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .font_family(t::font_body_bold())
                    .font_weight(FontWeight::BOLD)
                    .text_color(muted)
                    .child(crate::ui::lift(tr("Moderation")))
                    .children(m.over.then(|| crate::ui::lift(tr("You outrank them")))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(2.0))
                    .children(roles)
                    .children(voice)
                    .children(disconnect)
                    .child(div().flex_1())
                    .children(removal),
            )
            .into_any_element(),
    )
}

pub fn card(view: &Shared, scale: f32, focus: &gpui::FocusHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.card.clone()?;
    let row = view.members.iter().find(|m| m.id == id)?.clone();
    draw(view, &row, scale, Some(focus), cx)
}

pub fn draw(view: &Shared, row: &crate::Row, scale: f32, focus: Option<&gpui::FocusHandle>, cx: &mut Context<Client>) -> Option<AnyElement> {
    render(view, row, scale, focus, false, cx)
}

pub fn draw_inline(view: &Shared, row: &crate::Row, cx: &mut Context<Client>) -> Option<AnyElement> {
    render(view, row, 1.0, None, true, cx)
}

fn render(view: &Shared, row: &crate::Row, scale: f32, focus: Option<&gpui::FocusHandle>, inline: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let row = row.clone();
    let preview = focus.is_none();
    let mine = row.id == view.me && !preview;
    let style = &row.profile.card_style;
    let owl = owl_of(&row);
    let vars = vars_of(&row, &view.http_base());
    let var = |k: &str| vars.vars.get(k).map(String::as_str);
    let whole = vars.attrs.contains_key("data-fc");
    let colour_of = |k: &str, or: u32| var(k).and_then(css_colour).unwrap_or_else(|| rgb(or));

    let (text, muted) = if whole { (colour_of("--gryt-text", t::TEXT), colour_of("--gryt-muted", t::MUTED)) } else { (rgb(t::TEXT), rgb(t::MUTED)) };
    let (raised, border, hover) = if whole {
        (colour_of("--gryt-surface-raised", t::SURFACE_RAISED), colour_of("--gryt-border", t::BORDER), colour_of("--gryt-surface-hover", t::SURFACE_HOVER))
    } else {
        (rgb(t::SURFACE_RAISED), rgb(t::BORDER), rgb(t::SURFACE_HOVER))
    };
    let surface = if whole { colour_of("--fc-mid", t::SURFACE) } else { rgb(t::SURFACE) };
    let m_accent = colour_of("--m-accent", t::ACCENT_9);
    let blend = |a: Rgba, b: Rgba, share: f32| Rgba { r: a.r * share + b.r * (1.0 - share), g: a.g * share + b.g * (1.0 - share), b: a.b * share + b.b * (1.0 - share), a: a.a * share + b.a * (1.0 - share) };
    let band_line = blend(m_accent, rgb(t::BORDER), 0.32);
    let band = if vars.attrs.contains_key("data-cc") {
        crate::BandInk { verb: rgb(t::MUTED), muted: rgb(t::MUTED), line: Some(band_line), pip_on: rgb(t::TEXT), pip_off: rgb(t::BORDER), slot: (rgb(t::SURFACE_HOVER), rgb(t::SURFACE_RAISED)), slot_ink: Rgba { a: 0.7, ..rgb(t::MUTED) } }
    } else {
        crate::BandInk { verb: blend(m_accent, text, 0.75), muted, line: (!whole).then_some(band_line), pip_on: m_accent, pip_off: border, slot: (hover, raised), slot_ink: Rgba { a: 0.7, ..muted } }
    };
    let playing = row.presence != "offline" && row.game.is_some();
    let status_band = row.profile.status_line.clone().filter(|_| !playing).map(|line| {
        let verb = if vars.attrs.contains_key("data-cc") { Rgba { a: text.a * 0.74, ..text } } else { band.verb };
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pt(px(14.0))
            .px_4()
            .pb(px(4.0))
            .border_b_1()
            .border_color(gpui::transparent_black())
            .child(div().text_size(px(12.0)).font_family(t::font_body_bold()).font_weight(FontWeight::BOLD).text_color(verb).child(crate::ui::lift(tr("Status"))))
            .child(
                div()
                    .text_size(px(17.0))
                    .line_height(gpui::relative(1.3))
                    .letter_spacing(px(-0.17))
                    .font_family(t::font_body_bold())
                    .font_weight(FontWeight::BOLD)
                    .child(crate::ui::lift(line)),
            )
    });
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
    let chips: Vec<(String, bool)> = if preview {
        Vec::new()
    } else {
        gryt_core::member_chips::role_pills(Some(&row.roles), &row.role, &view.roles).into_iter().map(|(_, name)| (name, false)).chain((row.tier == "local").then(|| (tr("No account").to_string(), true))).collect()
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
                .when(!preview, |d| d.on_release(cx.listener(move |this, _, _, cx| {
                    if let Some(file) = avatar_file.clone() {
                        this.open_lightbox(vec![file], 0);
                        cx.notify();
                    }
                })))
                .child(match (crate::owls::designed_for(&row.name, row.worn.as_deref()).or(picture.clone()), moving_face(view, &row, picture)) {
                    (_, Some(face)) => div()
                        .size_full()
                        .rounded(px(t::radius_full()))
                        .border_2()
                        .border_color(surface)
                        .child(face)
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
        // The banner is gone before the status line, so the text reads on any banner colour.
        .when(over_fade, |d| d.bg(linear_gradient(180.0, linear_color_stop(Rgba { a: 0.0, ..surface }, 0.0), linear_color_stop(surface, 0.65))))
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
                        .children(row.tag.as_deref().map(|tag| crate::chat::name_tag(tag, 21.0)))
                        .children((row.tier == "bot").then(|| crate::chat::bot_tag("card-bot-tag", text, true))),
                )
                .child(
                    div()
                        .flex()
                        .text_size(px(12.5))
                        .child(div().text_color(if whole { text } else { dot.map(rgb).unwrap_or(muted) }).child(crate::ui::lift(label)))
                        .children(voice_channel_name(view.channels.iter().map(|c| (c.id.as_str(), c.name.as_str())), &row.presence, row.voice.as_deref()).map(|name| {
                            div().text_color(muted).child(crate::ui::lift(format!(" \u{b7} {name}")))
                        })),
                ),
        );

    let banner_h = if short { 96.0 } else { 164.0 };
    let cover_card = vars.attrs.get("data-cover").map(String::as_str) == Some("card");
    let fade = whole.then(|| vars.attrs.get("data-fade").map(String::as_str).unwrap_or("bottom"));
    let front = vars.attrs.get("data-player").map(String::as_str) == Some("front");
    let pattern = if cover_card || (banner_picture.is_some() || row.banner.as_ref().is_some_and(|(_, v)| *v)) && !front { None } else { var("--pat-img").and_then(|url| pattern_layer(url, 318.0, banner_h, scale, fade, false)) };
    let picture_layer = banner_picture.map(|(id, p)| {
        let drawn = crate::banner::drawn(&id, &p, (318.0 * scale).round() as u32, (banner_h * scale).round() as u32, fade);
        gpui::img(gpui::ImageSource::Render(drawn)).absolute().inset_0().size_full().rounded_t(px(t::radius_surface() - 1.0))
    });
    let cover = if whole && cover_card { var("--pat-img").map(|url| cover_layer(url, scale)) } else { None };
    let video_banner = row
        .banner
        .as_ref()
        .filter(|(_, video)| *video)
        .and_then(|(id, _)| if crate::images::local_allowed(id) { Some(id.clone()) } else { view.file_url(id, false) })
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
            .child(div().line_height(px(16.2)).text_color(muted).child(crate::ui::lift(tr("Fingerprint"))))
            .child(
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
                    .child(crate::ui::lift(crate::grouped(&value).replace(' ', " \u{2004}"))),
            )
            .child(div().line_height(px(16.2)).text_color(muted).child(crate::ui::lift(tr("Names are not unique. Check the fingerprint if it matters."))))
    });

    let host = view.host.clone();
    let can_message = !mine && view.can("send_direct_messages");
    let can_report = !mine && view.can("report_messages");
    let report_host = view.card_host.clone();
    let (dm_host, dm_id) = (host.clone(), row.id.clone());
    let mention_name = row.name.clone();
    let report_target = gryt_core::report_user::Target { server_user_id: row.id.clone(), nickname: row.name.clone() };
    let friend_buttons = if mine || preview || row.tier == "bot" { Vec::new() } else { crate::friend_button::card_buttons(view, &host, &row.id, text, muted, raised, border, hover, cx) };

    let acts = if preview {
        let still = |id: &'static str, glyph: &'static str, plain: bool, ink: Rgba| icon_button(id, glyph, plain, ink, muted, raised, border, hover).cursor_default();
        let danger = if whole { colour_of("--gryt-danger", t::DANGER) } else { rgb(t::ink(t::DANGER)) };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(still("preview-message", icons::CHAT_TEARDROP_TEXT_FILL, true, text).aria_label(tr("Message")))
            .child(still("preview-friend", icons::USER_PLUS_FILL, true, text))
            .child(still("preview-mention", icons::AT_BOLD, false, text).aria_label(tr("Mention")))
            .children(row.worn.is_some().then(|| still("preview-copy", icons::COPY_FILL, false, text).aria_label(tr("Copy avatar"))))
            .child(div().flex_1())
            .child(icon_button("preview-report", icons::FLAG_FILL, false, danger, danger, raised, border, hover).aria_label(tr("Report")).cursor_default())
            .child(still("preview-more", icons::DOTS_THREE_BOLD, false, text).aria_label(tr("More")))
    } else {
        div()
        .flex()
        .items_center()
        .gap_1()
        .when(can_message, |d| {
            d.child(icon_button("card-message", icons::CHAT_TEARDROP_TEXT_FILL, true, text, muted, raised, border, hover).aria_label(tr("Message")).on_release(
                cx.listener(move |this, _, _, cx| {
                    this.start_direct_message(&dm_host, &dm_id);
                    this.shared.lock().expect("ui state").card = None;
                    cx.notify();
                }),
            ))
        })
        .children(friend_buttons)
        .when(!mine && view.card_host.is_none(), |d| {
            d.child(icon_button("card-mention", icons::AT_BOLD, false, text, muted, raised, border, hover).aria_label(tr("Mention")).on_release(
                cx.listener(move |this, _, window, cx| {
                    this.mention(&mention_name, window, cx);
                    this.shared.lock().expect("ui state").card = None;
                    cx.notify();
                }),
            ))
        })
        .when(mine, |d| {
            d.child(icon_button("card-edit", icons::PENCIL_SIMPLE_FILL, false, text, muted, raised, border, hover).aria_label(tr("Edit my card")).on_release(
                cx.listener(|this, _, window, cx| {
                    this.shared.lock().expect("ui state").card = None;
                    crate::card_page::open(this, window, cx);
                    cx.notify();
                }),
            ))
        })
        .child(div().flex_1())
        .when(can_report, |d| {
            d.child(icon_button("card-report", icons::FLAG_FILL, false, text, muted, raised, border, hover).aria_label(tr("Report")).on_release(
                cx.listener(move |this, _, window, cx| {
                    this.open_report_user_on(report_host.clone(), report_target.clone(), window, cx);
                    cx.notify();
                }),
            ))
        })
        .child(
            div()
                .relative()
                .child(icon_button("card-more", icons::DOTS_THREE_BOLD, false, text, muted, raised, border, hover).aria_label(tr("More")).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                        crate::ui::menu_pressed(e.position);
                        cx.stop_propagation();
                        toggle_menu(this, window, cx);
                    }),
                ))
                .when(view.card_menu, |d| {
                    let danger = if whole { colour_of("--gryt-danger", t::DANGER) } else { rgb(t::ink(t::DANGER)) };
                    let menu_bg = if whole { colour_of("--fc-mid", t::SURFACE_RAISED) } else { rgb(t::SURFACE_RAISED) };
                    match focus {
                        Some(focus) => d.child(gpui::deferred(more_menu(&row, mine, view, focus, text, danger, menu_bg, border, hover, cx)).with_priority(1)),
                        None => d,
                    }
                }),
        )
    };

    let mod_block = (!mine && !preview && !inline && view.card_host.is_none()).then(|| {
        let danger = if whole { colour_of("--gryt-danger", t::DANGER) } else { rgb(t::ink(t::DANGER)) };
        let menu_bg = if whole { colour_of("--fc-mid", t::SURFACE_RAISED) } else { rgb(t::SURFACE_RAISED) };
        let edge = if whole { Rgba { a: 0.35 * text.a, ..text } } else { blend(danger, border, 0.35) };
        moderation(view, &row, text, muted, raised, border, hover, danger, menu_bg, edge, cx)
    }).flatten();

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
            d.cursor_pointer().hover(move |d| d.text_color(text)).on_release(cx.listener(|this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                st.card_who = !st.card_who;
                drop(st);
                cx.notify();
            }))
        })
        .child(crate::ui::lift(tr("Who they are")))
        .child(
            gpui::svg()
                .path(icons::CARET_DOWN_BOLD)
                .size(px(10.0))
                .flex_none()
                .text_color(muted)
                .when(who_open, |s| s.with_transformation(gpui::Transformation::rotate(gpui::radians(std::f32::consts::PI)))),
        );
    let facts: Vec<(&str, String)> = [
        gryt_core::member_facts::Tier::parse(&row.tier).map(|tier| (tr("Account"), tier.label().to_string())),
        row.joined_ms.map(|ms| (tr("Joined"), crate::short_month_date(ms))),
        gryt_core::member_facts::describe_renames(row.renames.0, row.renames.1.as_deref(), crate::now_ms(), &crate::short_month_date).map(|r| (tr("Name"), r)),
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
        .children(row.profile.pronouns.clone().map(|p| div().text_size(px(13.0)).line_height(px(19.6)).text_color(muted).child(crate::ui::lift(p))))
        .children(row.profile.bio.clone().map(|b| div().text_size(px(13.5)).child(crate::ui::lift(b))))
        .when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.0)).children(chips.into_iter().map(|(name, amber)| {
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
        .children((!inline).then_some(acts))
        .children(mod_block)
        .child(who);

    Some(
        div()
            .id(if preview { "member-card-preview" } else { "member-card" })
            .flex()
            .flex_col()
            .w(px(320.0))
            .when(!view.card_menu && !roles_open(&row.id), |d| d.overflow_hidden())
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
            .children(playing.then(|| row.game.as_ref().map(|g| crate::game_band(g, &band, (&view.host, view.secure)))).flatten())
            .children(status_band)
            .child(body)
            .into_any_element(),
    )
}

pub(crate) fn playing_avatar(view: &Shared, row: &crate::Row) -> Option<String> {
    (row.avatar_video && row.worn.is_none()).then(|| view.file_url(row.avatar.as_deref()?, false)).flatten()
}

thread_local!(static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

// A moving face in the member list keeps its cached pane drawing.
pub(crate) fn list_moves() {
    MOVING.set(true);
}

pub(crate) fn took_moving() -> bool {
    MOVING.take()
}

// A face that moves, for a video, GIF or WebP avatar. None for a still one, which its thumbnail already shows.
pub(crate) fn moving_face(view: &Shared, row: &crate::Row, still: Option<std::sync::Arc<gpui::Image>>) -> Option<AnyElement> {
    face(view, row, still, None)
}

fn face(view: &Shared, row: &crate::Row, still: Option<std::sync::Arc<gpui::Image>>, clock: Option<(i64, bool)>) -> Option<AnyElement> {
    if row.worn.is_some() || gryt_core::spring::reduced() {
        return None;
    }
    if let Some(url) = playing_avatar(view, row) {
        let playing = clock.is_none_or(|(_, running)| running);
        return Some(crate::media_player::looping_held(&url, still, playing, |i| i.rounded(px(t::radius_full()))));
    }
    // Thumbnails are always still, so whether a picture moves is only known from the whole file.
    let whole = crate::images::cache().get(&view.file_url(row.avatar.as_deref()?, false)?).filter(|i| crate::emoji_motion::moves(&i.bytes))?;
    Some(
        gpui::canvas(|_, _, _| {}, move |at, _, window, cx| {
            let Some(picture) = whole.get_render_image(window, cx).or_else(|| still?.get_render_image(window, cx)) else { return };
            let frame = match clock {
                Some((t, running)) => crate::emoji_motion::frame_at(&picture, t, running),
                None => crate::emoji_motion::frame(&picture, window),
            };
            let _ = window.paint_image(at, at, gpui::Corners::all(at.size.width / 2.0), picture, frame, false);
        })
        .size_full()
        .into_any_element(),
    )
}

thread_local!(static TALK: std::cell::RefCell<std::collections::HashMap<String, gryt_core::speaking::Talk>> = std::cell::RefCell::new(std::collections::HashMap::new()));

pub(crate) fn speaking(id: &str, level: f32) -> bool {
    TALK.with_borrow_mut(|all| {
        let talk = all.entry(id.to_string()).or_default();
        let on = talk.step(level, crate::now_ms());
        if let Some(end) = talk.ends_at() {
            crate::ANIMATE_UNTIL.fetch_max(end + 16, std::sync::atomic::Ordering::Relaxed);
        }
        on
    })
}

thread_local!(static SPOKE: std::cell::RefCell<std::collections::HashMap<String, i64>> = std::cell::RefCell::new(std::collections::HashMap::new()));

const SPOKE_HOLD_MS: i64 = 1500;
// Past this much quiet the paused face gives way to the still, so a silent member doesn't hold a decoder open.
const QUIET_FACE_MS: i64 = 60_000;

thread_local!(static CLOCKS: std::cell::RefCell<std::collections::HashMap<String, (i64, Option<i64>)>> = std::cell::RefCell::new(std::collections::HashMap::new()));

// Each face's own time: it stops while they're quiet, so the next word carries on from the same frame.
fn face_clock(id: &str, running: bool, now: i64) -> i64 {
    CLOCKS.with_borrow_mut(|all| {
        let (shift, paused) = all.entry(id.to_string()).or_insert((now, None));
        match (running, *paused) {
            (true, Some(at)) => (*shift, *paused) = (*shift + now - at, None),
            (false, None) => *paused = Some(now),
            _ => {}
        }
        paused.unwrap_or(now) - *shift
    })
}

pub(crate) fn talking_face(view: &Shared, row: &crate::Row, still: Option<std::sync::Arc<gpui::Image>>, speaking: bool) -> Option<AnyElement> {
    let now = crate::now_ms();
    let since = SPOKE.with_borrow_mut(|spoke| {
        if speaking {
            spoke.insert(row.id.clone(), now);
        }
        spoke.get(&row.id).copied()
    })?;
    if now - since >= QUIET_FACE_MS {
        return None;
    }
    let running = now - since < SPOKE_HOLD_MS;
    if running {
        crate::ANIMATE_UNTIL.fetch_max(since + SPOKE_HOLD_MS, std::sync::atomic::Ordering::Relaxed);
    }
    face(view, row, still, Some((face_clock(&row.id, running, now), running)))
}

pub(crate) fn hovered(id: &str) -> bool {
    HOVERED.with_borrow(|h| h.contains(id))
}

pub(crate) fn card_video_faded(url: &str, aspect: f32, fade: &str, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    crate::media_player::looping_faded(url, aspect, fade, shape)
}

pub(crate) fn card_video(url: &str, still: Option<std::sync::Arc<gpui::Image>>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    crate::media_player::looping(url, still, shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_names_the_voice_channel() {
        let channels = [("c1", "General"), ("v1", "Lounge")];
        assert_eq!(voice_channel_name(channels, "in_voice", Some("v1")), Some("Lounge"));
        assert_eq!(voice_channel_name(channels, "in_voice", Some("gone")), None);
        assert_eq!(voice_channel_name(channels, "online", Some("v1")), None);
        assert_eq!(voice_channel_name(channels, "in_voice", None), None);
    }

    #[test]
    fn dusk_keeps_its_middle_stop() {
        let d = gryt_core::card_pattern::Draw { ink: "#fff".into(), alpha: 0.1, scale: 1.0, rotate: 0.0, fade: "none", seed: 1, stroke: None, tile: None, mark: None };
        let base = gryt_core::card_pattern::pattern_layers("dusk", &d, "#7c5cff", "#ffffff", "#101018").base.expect("dusk is a base");
        let Some(Paint::Split { at, mid, from, to }) = css_paint(&base) else { panic!("{base}") };
        assert!((at - 0.72).abs() < 1e-6);
        assert!(mid != from && mid != to);
    }
}
