//! `@gryt/ui`'s `Select` for the pages that only need a value and a list: the trigger with its
//! caret, and the list drawn over whatever follows. One open at a time, by id.

use std::rc::Rc;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};

use crate::composer::Composer;
use crate::{icons, theme as t, Client};

static OPEN: Mutex<Option<&'static str>> = Mutex::new(None);

pub type Pick = Rc<dyn Fn(&mut Client)>;

pub fn open(id: &'static str) {
    *OPEN.lock().expect("select") = Some(id);
}

pub fn close() {
    *OPEN.lock().expect("select") = None;
}

/// `current` is the picked option's label. Each option is its label, whether it's the picked
/// one, and what picking it does.
pub fn select(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, cx: &mut Context<Client>) -> AnyElement {
    sized(id, current, options, false, cx)
}

/// `size="small"`: 36px tall with 12px sides.
pub fn select_small(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, cx: &mut Context<Client>) -> AnyElement {
    sized(id, current, options, true, cx)
}

fn sized(id: &'static str, current: impl Into<String>, options: Vec<(String, bool, Pick)>, small: bool, cx: &mut Context<Client>) -> AnyElement {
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
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(current.into()))
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            let mut held = OPEN.lock().expect("select");
            *held = if *held == Some(id) { None } else { Some(id) };
            drop(held);
            cx.notify();
        }));
    let list = open.then(|| {
        div()
            .absolute()
            .top(px(if small { 40.0 } else { 48.0 }))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            // A pick mustn't also reach what the list is drawn over.
            .occlude()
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
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        close();
                        pick(this);
                        cx.notify();
                    }))
            }))
    });
    div().relative().child(trigger).children(list.map(|l| gpui::deferred(l).with_priority(2))).into_any_element()
}

/// `Combobox`, small: the trigger turns into a field you type in, and the list shows what matches.
/// `query` is one field shared by every combobox, since only one is open at a time.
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
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, window, cx| {
                *OPEN.lock().expect("select") = Some(id);
                focus.update(cx, |f, cx| f.clear(window, cx));
                window.focus(&focus.read(cx).focus_handle.clone(), cx);
                cx.notify();
            }))
            .into_any_element();
    }
    let typed = query.read(cx).text().trim().to_lowercase();
    let shown: Vec<_> = options.into_iter().filter(|(label, _, _)| typed.is_empty() || label.to_lowercase().contains(&typed)).collect();
    let list = div()
        .id(gpui::SharedString::from(format!("{id}-list")))
        .absolute()
        .top(px(40.0))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .p_1()
        .max_h(px(240.0))
        .overflow_y_scroll()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .shadow_lg()
        .occlude()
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
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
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
        .child(gpui::deferred(list).with_priority(2))
        .into_any_element()
}
