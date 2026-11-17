//! `Titlebar`: the 36px strip Gryt draws in place of the OS one, with the
//! window buttons Electron's `titleBarOverlay` puts on the right.

use crate::theme as t;
use gpui::{div, prelude::*, px, AnyElement, Window, WindowControlArea};
use crate::theme::{rgb, rgba};

pub const HEIGHT: f32 = 36.0;
const NEUTRAL_A3: u32 = 0xcdcfff12;
const NEUTRAL_A9: u32 = 0xdfe9ff67;
/// Electron's caption buttons: 46px wide, a red close on hover.
const BUTTON_W: f32 = 46.0;
const CLOSE_HOVER: u32 = 0xe81123;

/// Segoe Fluent Icons is Windows 11's; Windows 10 has the same glyphs in MDL2.
fn glyph_font() -> &'static str {
    "Segoe Fluent Icons"
}

fn button(id: &'static str, glyph: &'static str, area: WindowControlArea) -> gpui::Stateful<gpui::Div> {
    let close = matches!(area, WindowControlArea::Close);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .w(px(BUTTON_W))
        .h_full()
        .font_family(glyph_font())
        .text_size(px(10.0))
        .text_color(rgb(t::NEUTRAL_12))
        .map(|d| if close { d.hover(|h| h.bg(rgb(CLOSE_HOVER)).text_color(gpui::white())) } else { d.hover(|h| h.bg(rgba(NEUTRAL_A3))) })
        .window_control_area(area)
        .child(glyph)
}

pub fn bar(window: &Window) -> AnyElement {
    let bar = div()
        .id("titlebar")
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .h(px(HEIGHT))
        .bg(rgb(t::NEUTRAL_1))
        .border_b_1()
        .border_color(rgba(NEUTRAL_A3))
        .window_control_area(WindowControlArea::Drag)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .font_family(t::font_mono_semibold())
                .text_size(px(12.0))
                .text_color(rgba(NEUTRAL_A9))
                .child("gryt.chat"),
        );
    // macOS keeps its traffic lights on the left, and Electron adds no buttons there.
    if cfg!(target_os = "macos") {
        return bar.into_any_element();
    }
    bar.child(button("titlebar-min", "\u{e921}", WindowControlArea::Min))
        .child(button(
            "titlebar-max",
            if window.is_maximized() { "\u{e923}" } else { "\u{e922}" },
            WindowControlArea::Max,
        ))
        .child(button("titlebar-close", "\u{e8bb}", WindowControlArea::Close))
        .into_any_element()
}
