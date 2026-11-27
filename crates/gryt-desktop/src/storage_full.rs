//! `StorageFull.tsx`: above the composer once an upload is refused for space,
//! until the app restarts. The owner gets Upgrade; everybody gets Free up space.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::storage as sg;

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client, Shared};

/// Keyed by the server's HTTP base, as uploads are.
static FULL: Mutex<Option<HashMap<String, (u64, u64)>>> = Mutex::new(None);

pub fn record(base: &str, used_limit: (u64, u64)) {
    FULL.lock().expect("storage full").get_or_insert_with(HashMap::new).insert(base.to_string(), used_limit);
    crate::wake();
}

pub fn banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (used, limit) = *FULL.lock().expect("storage full").as_ref()?.get(&view.http_base())?;
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let host = view.host.clone();
    Some(
        div()
            .mx_3()
            .mb_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .rounded(px(t::radius_lg()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .px(px(14.0))
            .py_3()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(36.0))
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::DANGER_3))
                    .child(icons::icon(icons::ARCHIVE_FILL, 18.0, t::DANGER_11)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(sg::out_of_space(&server)))
                    .child(div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sg::full_line(used, limit))),
            )
            .when(view.role == "owner", |d| {
                let url = sg::upgrade_url(&host);
                d.child(ui::button("storage-full-upgrade", ui::Tone::Primary, ui::Size::Medium).child(sg::UPGRADE).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, _, cx| cx.open_url(&url)),
                ))
            })
            .child(
                ui::button("storage-full-free", ui::Tone::Neutral, ui::Size::Medium).bg(rgb(t::NEUTRAL_4)).child(sg::FREE_UP).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_server_settings("storage");
                        this.load_settings_tab("storage", cx);
                        cx.notify();
                    }),
                ),
            )
            .into_any_element(),
    )
}
