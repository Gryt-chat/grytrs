use std::rc::Rc;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::ui::Release;
use crate::theme::{rgb};

use crate::composer::Composer;
use crate::{icons, theme as t, Client};

static OPEN: Mutex<Option<&'static str>> = Mutex::new(None);

pub type Pick = Rc<dyn Fn(&mut Client)>;

pub fn key(id: String) -> &'static str {
    thread_local!(static KEYS: std::cell::RefCell<std::collections::HashMap<String, &'static str>> = Default::default());
    KEYS.with(|k| *k.borrow_mut().entry(id.clone()).or_insert_with(|| Box::leak(id.into_boxed_str())))
}

pub fn open(id: &'static str) {
    *OPEN.lock().expect("select") = Some(id);
}

pub fn any_open() -> bool {
    OPEN.lock().expect("select").is_some()
}

pub fn close() {
    *OPEN.lock().expect("select") = None;
}

const GAP: f32 = 4.0;
const MARGIN: f32 = 8.0;

pub fn list_height(rows: usize) -> f32 {
    rows as f32 * 36.0 + 10.0
}

pub fn placement(top: f32, bottom: f32, viewport: f32, content: f32) -> (bool, f32) {
    let below = viewport - bottom - GAP - MARGIN;
    let above = top - GAP - MARGIN;
    let up = content > below && (content <= above || above > below);
    (up, if up { above } else { below }.max(0.0))
}

struct Ease {
    flip: f32,
    max: f32,
    at: i64,
}

thread_local! {
    static EASE: std::cell::RefCell<std::collections::HashMap<String, Ease>> = Default::default();
    static SCROLL: std::cell::RefCell<std::collections::HashMap<String, gpui::ScrollHandle>> = Default::default();
}

pub struct Dropdown {
    key: String,
    content: f32,
    cap: f32,
    list: Option<gpui::Div>,
}

// Goes in the trigger's relative box; opens down or up and caps its height from the trigger's bounds every frame.
pub fn dropdown(key: &str, rows: usize, cap: Option<f32>, list: gpui::Div) -> Dropdown {
    let cap = cap.unwrap_or(f32::INFINITY);
    Dropdown { key: key.to_string(), content: list_height(rows).min(cap), cap, list: Some(list) }
}

fn shell(key: &str, list: gpui::Div, width: gpui::Pixels, max: f32) -> AnyElement {
    let handle = SCROLL.with_borrow_mut(|m| m.entry(key.to_string()).or_default().clone());
    div()
        .relative()
        .w(width)
        .rounded(px(t::radius_md()))
        .map(crate::ui::glass)
        .shadow_lg()
        .occlude()
        .child(div().id(gpui::SharedString::from(format!("{key}-list"))).max_h(px((max - 2.0).max(0.0))).overflow_y_scroll().track_scroll(&handle).p_1().child(list))
        .children(crate::ui::scrollbar(self::key(format!("{key}-bar")), &handle))
        .into_any_element()
}

impl IntoElement for Dropdown {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Dropdown {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, ()) {
        let mut style = gpui::Style::default();
        style.position = gpui::Position::Absolute;
        style.inset = gpui::Edges::all(px(0.0).into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: gpui::Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) -> Option<AnyElement> {
        let (top, bottom, view) = (f32::from(bounds.top()), f32::from(bounds.bottom()), f32::from(window.viewport_size().height));
        let (up, room) = placement(top, bottom, view, self.content);
        let (want_flip, want_max) = (if up { 1.0 } else { 0.0 }, room.min(self.cap));
        let now = crate::now_ms();
        let (flip, max, settled) = EASE.with_borrow_mut(|m| {
            let e = m.entry(self.key.clone()).or_insert(Ease { flip: want_flip, max: want_max, at: 0 });
            let k = if gryt_core::spring::reduced() || now - e.at > 250 { 1.0 } else { 1.0 - (-((now - e.at) as f32) / 60.0).exp() };
            e.flip += (want_flip - e.flip) * k;
            e.max = if want_max < e.max { want_max } else { e.max + (want_max - e.max) * k };
            let settled = (want_flip - e.flip).abs() < 0.01 && (want_max - e.max).abs() < 0.5;
            if settled {
                (e.flip, e.max) = (want_flip, want_max);
            }
            e.at = now;
            (e.flip, e.max, settled)
        });
        if !settled {
            window.request_animation_frame();
        }
        let mut el = shell(&self.key, self.list.take()?, bounds.size.width, max);
        let size = el.layout_as_root(gpui::size(gpui::AvailableSpace::Definite(bounds.size.width), gpui::AvailableSpace::MinContent), window, cx);
        let (down, above) = (f32::from(bounds.size.height) + GAP, -GAP - f32::from(size.height));
        el.prepaint_at(gpui::point(bounds.origin.x, bounds.origin.y + px(down + (above - down) * flip)), window, cx);
        Some(el)
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), el: &mut Option<AnyElement>, window: &mut gpui::Window, cx: &mut gpui::App) {
        if let Some(el) = el {
            el.paint(window, cx);
        }
    }
}

pub fn select(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, cx: &mut Context<Client>) -> AnyElement {
    sized(id, current, options, None, false, cx)
}

// With something else to do under a line at the end of the list.
pub fn select_or(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, last: (String, &'static str, Pick), cx: &mut Context<Client>) -> AnyElement {
    sized(id, current, options, Some(last), false, cx)
}

pub fn select_small(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, cx: &mut Context<Client>) -> AnyElement {
    sized(id, current, options, None, true, cx)
}

fn sized(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, last: Option<(String, &'static str, Pick)>, small: bool, cx: &mut Context<Client>) -> AnyElement {
    let open = *OPEN.lock().expect("select") == Some(id);
    let trigger = div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .h(px(if small { 36.0 } else { 44.0 }))
        .map(|d| if small { d.px_3() } else { d.px_4() })
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .when(t::cupertino(), |d| d.h(px(28.0)).px(px(12.0)).rounded_full().border_0().bg(crate::ui::system_fill(false)).text_size(px(13.0)).line_height(px(16.0)))
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(current.into()))
        .child(icons::icon(icons::CARET_UP_DOWN, if t::cupertino() { 12.0 } else { 16.0 }, if t::cupertino() { t::TEXT } else { t::MUTED }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            let mut held = OPEN.lock().expect("select");
            *held = if *held == Some(id) { None } else { Some(id) };
            if held.is_some() {
                crate::ui::menu_pressed(e.position);
            }
            drop(held);
            cx.notify();
        }));
    let rows = options.len() + usize::from(last.is_some());
    let list = open.then(|| {
        div()
            .flex()
            .flex_col()
            .children(options.into_iter().enumerate().map(|(ix, (label, on, pick))| {
                div()
                    .id((id, ix))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .child(label)
                    .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_pick(cx.listener(move |this, _, _, cx| {
                        close();
                        pick(this);
                        cx.notify();
                    }))
            }))
            .children(last.map(|(label, icon, pick)| {
                div().mt_1().pt_1().border_t_1().border_color(rgb(t::BORDER)).child(
                    div()
                        .id((id, rows))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(px(t::radius_sm()))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .child(icons::icon(icon, 14.0, t::MUTED))
                        .child(label)
                        .on_pick(cx.listener(move |this, _, _, cx| {
                            close();
                            pick(this);
                            cx.notify();
                        })),
                )
            }))
    });
    div().relative().child(trigger).children(list.map(|l| gpui::deferred(dropdown(id, rows, None, l)).with_priority(2))).into_any_element()
}

pub fn combobox_small(
    id: &'static str,
    current: impl Into<String>,
    query: &Entity<Composer>,
    empty: &'static str,
    options: Vec<(String, bool, Pick)>,
    cx: &mut Context<Client>,
) -> AnyElement {
    if *OPEN.lock().expect("select") != Some(id) {
        let focus = query.clone();
        return div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(36.0))
            .px_3()
            .rounded(px(t::radius_field()))
            .bg(rgb(t::SURFACE_RAISED))
            .border_1()
            .border_color(rgb(t::BORDER))
            .cursor_text()
            .text_size(px(t::TEXT_SM))
            .line_height(px(20.0))
            .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(current.into()))
            .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, window, cx| {
                *OPEN.lock().expect("select") = Some(id);
                crate::ui::menu_pressed(e.position);
                focus.update(cx, |f, cx| f.clear(window, cx));
                window.focus(&focus.read(cx).focus_handle.clone(), cx);
                cx.notify();
            }))
            .into_any_element();
    }
    let typed = query.read(cx).text().trim().to_lowercase();
    let rows = options.len().max(1);
    let shown: Vec<_> = options.into_iter().filter(|(label, _, _)| typed.is_empty() || label.to_lowercase().contains(&typed)).collect();
    let list = div()
        .flex()
        .flex_col()
        .children((shown.is_empty()).then(|| div().px_3().py_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(empty)))
        .children(shown.into_iter().enumerate().map(|(ix, (label, on, pick))| {
            div()
                .id((id, ix))
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .rounded(px(t::radius_sm()))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .child(label)
                .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                .on_pick(cx.listener(move |this, _, _, cx| {
                    close();
                    pick(this);
                    cx.notify();
                }))
        }));
    div()
        .relative()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            close();
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .items_center()
                .h(px(36.0))
                .px_3()
                .rounded(px(t::radius_field()))
                .bg(rgb(t::SURFACE_RAISED))
                .border_1()
                .border_color(rgb(t::ACCENT_9))
                .text_size(px(t::TEXT_SM))
                .child(div().flex_1().min_w(px(0.0)).child(query.clone())),
        )
        .child(gpui::deferred(dropdown(id, rows, Some(240.0), list)).with_priority(2))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{list_height, placement};

    #[test]
    fn a_list_opens_below_when_it_fits_and_above_when_only_that_fits() {
        let list = list_height(9);
        assert_eq!(placement(100.0, 144.0, 900.0, list), (false, 744.0));
        assert_eq!(placement(700.0, 744.0, 900.0, list), (true, 688.0));
    }

    #[test]
    fn a_list_that_fits_neither_way_takes_the_roomier_side() {
        let list = list_height(30);
        assert_eq!(placement(500.0, 544.0, 900.0, list), (true, 488.0));
        assert_eq!(placement(100.0, 144.0, 900.0, list), (false, 744.0));
        assert_eq!(placement(-200.0, -156.0, 900.0, list), (false, 1044.0));
        assert_eq!(placement(950.0, 994.0, 900.0, list).1, 938.0);
    }
}
