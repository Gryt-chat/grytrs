//! `TileLayoutPicker`, on the part of `VoiceSettings` this port can back.
//! Each swatch is drawn by the layout code the voice view runs, so the
//! picture can't drift from what the panel does.

use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, MouseButton};
use gryt_core::bento_layout as bento;

use crate::voice_layout::{compute_grid_layout, GRID_GAP};
use crate::voice_view::TileLayout;
use crate::{theme as t, Client, Shared};

/// The size the arrangement is worked out at, before it's scaled down.
const REFERENCE: (f32, f32) = (880.0, 495.0);
/// Nine, where the two grid rules visibly disagree.
const SAMPLE_COUNT: usize = 9;
const SWATCH: (f32, f32) = (132.0, 74.0);
const ACCENT_A3: u32 = 0x968aff24;

const OPTIONS: &[(TileLayout, &str, &str)] = &[
    (TileLayout::Bento, "Fill the view", "No empty space. Screens and cameras get the most room."),
    (TileLayout::Meet, "Match Google Meet", "More columns, and tiles may go tall and narrow."),
    (TileLayout::Large, "Biggest tiles", "Whichever arrangement makes the tiles largest."),
];

fn frame() -> gpui::Div {
    div().w(px(SWATCH.0)).h(px(SWATCH.1)).flex_none().rounded(px(t::RADIUS_SM)).bg(rgb(t::NEUTRAL_3))
}

fn grid_swatch(large: bool) -> gpui::Div {
    let layout = compute_grid_layout(REFERENCE.0, REFERENCE.1, SAMPLE_COUNT, large);
    // Fitted, gaps included: the Meet rule's second row is wider than the
    // swatch once it's gapped, so width alone overflows.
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

/// A share, two cameras and three people, which is where bento differs.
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

fn picker(current: TileLayout, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(OPTIONS.iter().map(|(layout, label, hint)| {
            let (layout, selected) = (*layout, current == *layout);
            div()
                .id(*label)
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_2()
                .max_w(px(160.0))
                .rounded(px(t::RADIUS_MD))
                .border_1()
                .border_color(rgb(if selected { t::ACCENT_8 } else { t::NEUTRAL_6 }))
                .when(selected, |d| d.bg(rgba(ACCENT_A3)))
                .cursor_pointer()
                .child(if layout == TileLayout::Bento { bento_swatch() } else { grid_swatch(layout == TileLayout::Large) })
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .when(selected, |d| d.font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD))
                        .child(*label),
                )
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).text_center().child(*hint))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").tile_layout = layout;
                        cx.notify();
                    }),
                )
        }))
        .into_any_element()
}

/// `VoiceSettings`, the tile layout. eSports mode, the AFK timeout and the
/// connect sounds need the engine knobs, idle tracking and sound playback the
/// port doesn't have yet.
pub fn page(view: &Shared, group: impl Fn(&'static str, &'static str) -> gpui::Div, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(div().child("Voice"))
        .child(group(
            "Tile layout",
            "How the voice view arranges tiles. Fill the view uses all the space and gives screens and cameras the most room. The other two are even grids measured against Google Meet.",
        ).child(picker(view.tile_layout, cx)))
        .into_any_element()
}
