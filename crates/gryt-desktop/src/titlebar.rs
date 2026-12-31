use crate::theme as t;
use gpui::{canvas, div, point, prelude::*, px, svg, AnyElement, Bounds, CursorStyle, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ResizeEdge, Size, Tiling, Window, WindowControlArea};
use crate::theme::{rgb, rgba};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

const HEIGHT: f32 = 36.0;
const NEUTRAL_A3: u32 = 0xcdcfff12;
const BUTTON_W: f32 = 46.0;
const CLOSE_HOVER: u32 = 0xe81123;
const EDGE: f32 = 6.0;

const TILING_DESKTOPS: [&str; 11] = ["hyprland", "sway", "i3", "river", "niri", "bspwm", "awesome", "dwm", "xmonad", "qtile", "wayfire"];

static PRESSED: AtomicBool = AtomicBool::new(false);

pub fn height() -> f32 {
    if chrome() && !flush() { HEIGHT } else { 0.0 }
}

// Cupertino: no strip, the sidebar runs to the window's top edge as in Finder and Music.
pub fn flush() -> bool {
    t::cupertino()
}

// Off the Mac a flush window still needs its buttons: the content leaves this band free for them.
pub fn inset() -> f32 {
    if chrome() && flush() && !cfg!(target_os = "macos") { HEIGHT } else { 0.0 }
}

fn chrome() -> bool {
    static CHROME: LazyLock<bool> = LazyLock::new(|| !cfg!(target_os = "linux") || !tiling(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()));
    *CHROME
}

fn tiling(desktop: &str) -> bool {
    desktop.to_lowercase().split(':').any(|name| TILING_DESKTOPS.contains(&name.trim()))
}

// Windows 10 only has the older one, with the same signs.
fn glyph_font() -> &'static str {
    static NEW: LazyLock<bool> = LazyLock::new(|| std::path::Path::new(&std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("Fonts\\SegoeIcons.ttf").exists());
    if *NEW { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }
}

fn button(id: &'static str, glyph: &'static str, icon: &'static str, area: WindowControlArea) -> gpui::Stateful<gpui::Div> {
    let close = matches!(area, WindowControlArea::Close);
    div()
        .id(id)
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .w(px(BUTTON_W))
        .h_full()
        .text_color(rgb(t::NEUTRAL_12))
        .map(|d| if close { d.hover(|h| h.bg(rgb(CLOSE_HOVER)).text_color(gpui::white())) } else { d.hover(|h| h.bg(rgba(NEUTRAL_A3))) })
        .window_control_area(area)
        .map(|d| {
            if cfg!(windows) {
                d.font_family(glyph_font()).text_size(px(10.0)).child(glyph)
            } else {
                let icon = svg().path(icon).size(px(14.0)).flex_none().text_color(rgb(t::NEUTRAL_12));
                d.child(if close { icon.group_hover(id, |s| s.text_color(gpui::white())) } else { icon })
            }
        })
        .when(cfg!(target_os = "linux"), |d| {
            d.on_click(move |_, window, _| match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                // GPUI can't run the close hook from here; on Linux that hook always lets the window close.
                _ => window.remove_window(),
            })
        })
}

pub fn bar(window: &Window) -> AnyElement {
    if !chrome() || flush() {
        return div().into_any_element();
    }
    strip(window, false)
}

pub fn overlay(window: &Window) -> Option<AnyElement> {
    (inset() > 0.0).then(|| strip(window, true))
}

fn strip(window: &Window, over: bool) -> AnyElement {
    let bar = div()
        .id("titlebar")
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .h(px(HEIGHT))
        .when(over, |d| d.absolute().top_0().left_0().right_0())
        .when(!over, |d| d.bg(rgb(t::NEUTRAL_1)).border_b_1().border_color(rgba(NEUTRAL_A3)))
        .window_control_area(WindowControlArea::Drag)
        .when(cfg!(target_os = "linux"), |d| {
            d.on_mouse_down(MouseButton::Left, |_, _, _| PRESSED.store(true, Ordering::Relaxed))
                .on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.store(false, Ordering::Relaxed))
                .on_mouse_move(|_, window, _| {
                    if PRESSED.swap(false, Ordering::Relaxed) {
                        window.start_window_move();
                    }
                })
                .on_click(|e, window, _| {
                    if e.click_count() == 2 {
                        window.zoom_window();
                    }
                })
        })
        .when(!over, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .flex()
                    .map(|d| if gryt_core::narrow_layout::is_tiny_window(f32::from(window.viewport_size().width) as i64, true) { d.pl(px(if cfg!(target_os = "macos") { 80.0 } else { 16.0 })) } else { d.justify_center() })
                    .font_family(t::font_mono_semibold())
                    .text_size(px(12.0))
                    .text_color(rgb(t::MUTED))
                    .child(test_label().unwrap_or("gryt.chat")),
            )
        });
    // macOS keeps its traffic lights on the left, and Electron adds no buttons there.
    if cfg!(target_os = "macos") {
        return bar.into_any_element();
    }
    let max = window.is_maximized();
    bar.child(button("titlebar-min", "\u{e921}", crate::icons::MINUS_REGULAR, WindowControlArea::Min))
        .child(button(
            "titlebar-max",
            if max { "\u{e923}" } else { "\u{e922}" },
            if max { crate::icons::COPY_SIMPLE_REGULAR } else { crate::icons::SQUARE_REGULAR },
            WindowControlArea::Max,
        ))
        .child(button("titlebar-close", "\u{e8bb}", crate::icons::X_REGULAR, WindowControlArea::Close))
        .into_any_element()
}

pub fn resize_edges(window: &Window) -> Option<AnyElement> {
    let gpui::Decorations::Client { tiling } = window.window_decorations() else { return None };
    let element = canvas(
        |_, window, _| window.insert_hitbox(Bounds::new(point(px(0.0), px(0.0)), window.viewport_size()), HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let now = edge(window.mouse_position(), window.viewport_size(), tiling);
            if let Some(e) = now {
                window.set_cursor_style(cursor(e), &hitbox);
            }
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    if let Some(at) = edge(e.position, window.viewport_size(), tiling) {
                        window.start_window_resize(at);
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && edge(e.position, window.viewport_size(), tiling) != now {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_full();
    Some(element.into_any_element())
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn edge(at: Point<Pixels>, size: Size<Pixels>, tiling: Tiling) -> Option<ResizeEdge> {
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let within = |reach: f32| (!tiling.top && y < reach, !tiling.bottom && y > h - reach, !tiling.left && x < reach, !tiling.right && x > w - reach);
    let (top, bottom, left, right) = within(EDGE);
    if !(top || bottom || left || right) {
        return None;
    }
    Some(match within(EDGE * 2.0) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        _ if top => ResizeEdge::Top,
        _ if bottom => ResizeEdge::Bottom,
        _ if left => ResizeEdge::Left,
        _ => ResizeEdge::Right,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn at(x: f32, y: f32, tiling: Tiling) -> Option<ResizeEdge> {
        edge(point(px(x), px(y)), size(px(800.0), px(600.0)), tiling)
    }

    #[test]
    fn edges_and_corners_resize_and_the_middle_does_not() {
        let free = Tiling::default();
        assert_eq!(at(400.0, 300.0, free), None);
        assert_eq!(at(400.0, 2.0, free), Some(ResizeEdge::Top));
        assert_eq!(at(797.0, 300.0, free), Some(ResizeEdge::Right));
        assert_eq!(at(2.0, 8.0, free), Some(ResizeEdge::TopLeft));
        assert_eq!(at(790.0, 598.0, free), Some(ResizeEdge::BottomRight));
    }

    #[test]
    fn tiling_desktops_are_read_as_gryt_reads_them() {
        assert!(tiling("Hyprland"));
        assert!(tiling("sway:wlroots"));
        assert!(!tiling("KDE"));
        assert!(!tiling("ubuntu:GNOME"));
        assert!(!tiling(""));
    }

    #[test]
    fn a_tiled_side_never_resizes() {
        let tiled = Tiling { top: true, left: true, right: false, bottom: false };
        assert_eq!(at(400.0, 2.0, tiled), None);
        assert_eq!(at(2.0, 300.0, tiled), None);
        assert_eq!(at(2.0, 2.0, tiled), None);
        assert_eq!(at(797.0, 2.0, tiled), Some(ResizeEdge::Right));
    }
}

pub fn test_label() -> Option<&'static str> {
    static LABEL: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    LABEL
        .get_or_init(|| cfg!(debug_assertions).then(|| std::env::var("GRYT_WINDOW_TITLE").ok()).flatten().filter(|s| !s.trim().is_empty()))
        .as_deref()
}
