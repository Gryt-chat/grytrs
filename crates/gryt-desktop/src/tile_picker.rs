use gryt_core::lang::{Msg, msg, tr};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::bento_layout as bento;

use gryt_core::voice_layout::{compute_grid_layout, GRID_GAP, PIP_HEIGHT, PIP_INSET, PIP_WIDTH};
use crate::voice_view::{TileLayout, TwoPerson};
use crate::{theme as t, Client};

const REFERENCE: (f32, f32) = (880.0, 495.0);
const SAMPLE_COUNT: usize = 9;
const SWATCH: (f32, f32) = (132.0, 74.0);
const ACCENT_A3: u32 = 0x968aff24;

static CHOICE: std::sync::Mutex<(TileLayout, TwoPerson)> = std::sync::Mutex::new((TileLayout::Bento, TwoPerson::Hero));

pub fn layout() -> TileLayout {
    CHOICE.lock().expect("tile layout").0
}

pub fn two() -> TwoPerson {
    CHOICE.lock().expect("tile layout").1
}

pub fn layout_from(key: &str) -> TileLayout {
    match key {
        "meet" => TileLayout::Meet,
        "large" => TileLayout::Large,
        _ => TileLayout::Bento,
    }
}

fn layout_key(l: TileLayout) -> &'static str {
    match l {
        TileLayout::Bento => "bento",
        TileLayout::Meet => "meet",
        TileLayout::Large => "large",
    }
}

pub fn show_layout(l: TileLayout) {
    CHOICE.lock().expect("tile layout").0 = l;
}

fn set_layout(l: TileLayout) {
    show_layout(l);
    crate::user_store_file::set("voiceTileLayout", layout_key(l).into());
}

fn set_two(two: TwoPerson) {
    CHOICE.lock().expect("tile layout").1 = two;
    crate::user_store_file::set("voiceTwoPersonLayout", if two == TwoPerson::Equal { "equal" } else { "hero" }.into());
}

pub fn load(store: &gryt_core::user_store::UserStore) {
    let two = if store.get("voiceTwoPersonLayout", "hero".into()).as_str() == Some("equal") { TwoPerson::Equal } else { TwoPerson::Hero };
    *CHOICE.lock().expect("tile layout") = (layout_from(store.get("voiceTileLayout", "bento".into()).as_str().unwrap_or("bento")), two);
}

const OPTIONS: &[(TileLayout, Msg, Msg)] = &[
    (TileLayout::Bento, msg("Fill the view"), msg("No empty space. Screens and cameras get the most room.")),
    (TileLayout::Meet, msg("Match Google Meet"), msg("More columns, and tiles may go tall and narrow.")),
    (TileLayout::Large, msg("Biggest tiles"), msg("Whichever arrangement makes the tiles largest.")),
];

fn frame() -> gpui::Div {
    div().w(px(SWATCH.0)).h(px(SWATCH.1)).flex_none().rounded(px(t::radius_sm())).bg(rgb(t::NEUTRAL_3))
}

fn grid_swatch(large: bool) -> gpui::Div {
    let layout = compute_grid_layout(REFERENCE.0, REFERENCE.1, SAMPLE_COUNT, large);
    let natural_w = layout.rows.iter().map(|r| r.count as f32 * r.width + (r.count as f32 - 1.0) * GRID_GAP).fold(0.0, f32::max);
    let natural_h = layout.rows.iter().map(|r| r.height).sum::<f32>() + (layout.rows.len() as f32 - 1.0) * GRID_GAP;
    let scale = ((SWATCH.0 - 12.0) / natural_w).min((SWATCH.1 - 12.0) / natural_h);
    let gap = (GRID_GAP * scale).max(1.0);
    frame().flex().flex_col().items_center().justify_center().gap(px(gap)).children(layout.rows.iter().map(|row| {
        div().flex().justify_center().gap(px(gap)).children((0..row.count).map(|_| {
            div().w(px((row.width * scale).max(2.0))).h(px((row.height * scale).max(2.0))).rounded(px(2.0)).bg(rgb(t::ACCENT_9))
        }))
    }))
}

fn bento_swatch() -> gpui::Div {
    let item = |id: &str, kind| bento::Item { id: id.into(), kind, ratio: None };
    let items = [
        item("s", bento::Kind::Share),
        item("c1", bento::Kind::Cam),
        item("c2", bento::Kind::Cam),
        item("a1", bento::Kind::Avatar),
        item("a2", bento::Kind::Avatar),
        item("a3", bento::Kind::Avatar),
    ];
    let scale = (SWATCH.0 - 12.0) as f64 / REFERENCE.0 as f64;
    let rects = bento::compute(&items, REFERENCE.0 as f64, (SWATCH.1 - 12.0) as f64 / scale, GRID_GAP as f64);
    frame().relative().children(rects.into_iter().map(|r| {
        div()
            .absolute()
            .left(px(6.0 + (r.x * scale) as f32))
            .top(px(6.0 + (r.y * scale) as f32))
            .w(px((r.width * scale) as f32))
            .h(px((r.height * scale) as f32))
            .rounded(px(2.0))
            .bg(rgb(if r.kind == bento::Kind::Avatar { t::ACCENT_6 } else { t::ACCENT_9 }))
    }))
}

const TWO_OPTIONS: &[(TwoPerson, Msg, Msg)] = &[
    (TwoPerson::Hero, msg("One large, one small"), msg("The other person fills the panel, you sit in the corner.")),
    (TwoPerson::Equal, msg("Same size"), msg("Stacked in the sidebar, side by side once there is room.")),
];

fn two_swatch(two: TwoPerson, large: bool) -> gpui::Div {
    let inner = (SWATCH.0 - 12.0, SWATCH.1 - 12.0);
    let tile = |w: f32, h: f32| div().w(px(w.max(2.0))).h(px(h.max(2.0))).rounded(px(2.0)).bg(rgb(t::ACCENT_9));
    if two == TwoPerson::Hero {
        let Some(hero) = compute_grid_layout(REFERENCE.0, REFERENCE.1, 1, large).rows.first().copied() else { return frame() };
        let scale = (inner.0 / hero.width).min(inner.1 / hero.height);
        return frame().flex().items_center().justify_center().child(
            tile(hero.width * scale, hero.height * scale).relative().child(
                div()
                    .absolute()
                    .right(px(PIP_INSET * scale))
                    .bottom(px(PIP_INSET * scale))
                    .w(px((PIP_WIDTH * scale).max(2.0)))
                    .h(px((PIP_HEIGHT * scale).max(2.0)))
                    .rounded(px(2.0))
                    .bg(rgb(t::ACCENT_11))
                    .border_1()
                    .border_color(rgb(t::NEUTRAL_3)),
            ),
        );
    }
    let Some(row) = compute_grid_layout(REFERENCE.0, REFERENCE.1, 2, large).rows.first().copied() else { return frame() };
    let natural_w = row.count as f32 * row.width + (row.count as f32 - 1.0) * GRID_GAP;
    let scale = (inner.0 / natural_w).min(inner.1 / row.height);
    frame().flex().items_center().justify_center().child(
        div().flex().gap(px((GRID_GAP * scale).max(1.0))).children((0..row.count).map(|_| tile(row.width * scale, row.height * scale))),
    )
}

fn choice(id: &'static str, selected: bool, swatch: gpui::Div, label: &'static str, hint: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .p_2()
        .max_w(px(160.0))
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(if selected { t::ACCENT_8 } else { t::NEUTRAL_6 }))
        .when(selected, |d| d.bg(rgba(ACCENT_A3)))
        .cursor_pointer()
        .child(swatch)
        .child(div().text_size(px(t::TEXT_XS)).when(selected, |d| d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)).child(label))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).text_center().child(hint))
}

fn two_picker(cx: &mut Context<Client>) -> AnyElement {
    let large = layout() == TileLayout::Large;
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(TWO_OPTIONS.iter().map(|(two, label, hint)| {
            let two = *two;
            choice(label.english(), self::two() == two, two_swatch(two, large), tr(*label), tr(*hint)).on_release(
                cx.listener(move |_, _, _, cx| {
                    set_two(two);
                    cx.notify();
                }),
            )
        }))
        .into_any_element()
}

fn picker(current: TileLayout, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(OPTIONS.iter().map(|(layout, label, hint)| {
            let layout = *layout;
            let swatch = if layout == TileLayout::Bento { bento_swatch() } else { grid_swatch(layout == TileLayout::Large) };
            choice(label.english(), current == layout, swatch, tr(*label), tr(*hint)).on_release(
                cx.listener(move |_, _, _, cx| {
                    set_layout(layout);
                    cx.notify();
                }),
            )
        }))
        .into_any_element()
}

pub fn page(c: &Client, group: impl Fn(&'static str, &'static str) -> gpui::Div, cx: &mut Context<Client>) -> AnyElement {
    let esports = c.esports_mode;
    let two = (layout() != TileLayout::Bento).then(|| {
        group(
            msg("Two people").english(),
            msg("With exactly two of you in a channel and nobody sharing a screen. One large and one small is what a video call usually does; same size is better when you are both doing something rather than talking to each other.").english(),
        )
        .child(two_picker(cx))
    });
    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(crate::user_settings::plain_heading(msg("Voice")))
        .child(crate::user_settings::toggle_with(
            "esports-mode",
            msg("eSports mode"),
            tr("Lowest possible latency. Disables all audio processing, enables push-to-talk, caps bitrate at 128kbps (studio quality), and optimizes Opus packetization (10ms frames)."),
            esports,
            esports.then_some(tr("Active \u{2014} noise suppression off, noise gate bypassed, PTT enabled, 128kbps cap, ptime=10ms")),
            |c, on| {
                c.esports_mode = on;
                c.apply_audio();
            },
            cx,
        ))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child({
            use gryt_core::voice_afk as afk;
            let (min, max) = afk::RANGE;
            crate::user_settings::group_with(msg("AFK timeout"), afk::title(c.afk_minutes), tr(afk::TEXT)).child(crate::display::slider("afk-timeout", c.afk_minutes, min, max, 1, |c, v| {
                c.afk_minutes = v;
                crate::user_store_file::set("afkTimeoutMinutes", serde_json::json!(v));
            }, cx))
        })
        .child(crate::user_settings::toggle_with(
            "away-deafen",
            msg("Deafen when away"),
            tr("In voice, you're deafened when your computer locks or sleeps, or after 30 minutes with no input and nothing said. It's undone when you're back."),
            c.away_deafen,
            None,
            |c, on| {
                c.away_deafen = on;
                crate::user_store_file::set("deafenWhenAway", serde_json::json!(on));
            },
            cx,
        ))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(crate::sound_settings::row("connect-sound", &crate::sounds::CONNECT_SOUND, tr("Connect sound"), tr("When you or someone else joins your voice channel"), cx))
                .child(crate::sound_settings::row("disconnect-sound", &crate::sounds::DISCONNECT_SOUND, tr("Disconnect sound"), tr("When you or someone else leaves your voice channel"), cx)),
        )
        .child(group(
            msg("Tile layout").english(),
            msg("How the voice view arranges tiles. Fill the view uses all the space and gives screens and cameras the most room. The other two are even grids measured against Google Meet.").english(),
        ).child(picker(layout(), cx)))
        .children(two)
        .into_any_element()
}
