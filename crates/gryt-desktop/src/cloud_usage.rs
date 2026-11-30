//! `useCloudUsage` and `CloudUsageTab.tsx`: for a Gryt Cloud server the
//! signed-in account owns, its plan, storage and this month's transfer, at
//! the top of Hosting. A column at `gap-6`.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use gryt_core::cloud as cl;
use gryt_core::discord_import::format_file_size as size;

use crate::theme::rgb;
use crate::{theme as t, ui, Client, Shared};

fn label(text: &str) -> gpui::Div {
    div().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(text.to_uppercase())
}

/// `Chip tone="primary"`: the plan beside Invite a friend on the home page.
pub fn chip(u: &cl::Usage) -> AnyElement {
    div()
        .flex_none()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::ACCENT_6))
        .bg(rgb(t::ACCENT_3))
        .text_color(rgb(t::ACCENT_11))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_size(px(t::TEXT_XS))
        .child(cl::plan_chip(u))
        .into_any_element()
}

pub fn tab(u: &cl::Usage, cx: &mut Context<Client>) -> AnyElement {
    let pct = gryt_core::storage::percent(u.storage.used, Some(u.storage.limit));
    let url = cl::manage_url(u);
    div()
        .flex()
        .flex_col()
        .gap_6()
        .py_2()
        .child(
            div().flex().flex_col().gap_2().child(label(cl::PLAN)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_2()
                            .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(u.plan.name.clone()))
                            .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(cl::cycle_label(&u.cycle))),
                    )
                    .child(ui::button("cloud-manage", ui::Tone::Primary, ui::Size::Small).child(cl::MANAGE).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| cx.open_url(&url)),
                    )),
            ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(label(cl::STORAGE))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .justify_between()
                        .text_size(px(t::TEXT_SM))
                        .child(u.storage.used.map_or_else(|| cl::NOT_COUNTED.to_string(), |b| format!("{} used", size(b))))
                        .child(div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(size(u.storage.limit))),
                )
                .child(crate::server_home::meter(pct)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(label(cl::TRANSFER))
                .child(div().text_size(px(t::TEXT_SM)).child(u.transfer.sent.map_or_else(|| cl::NOT_COUNTED.to_string(), size)))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(cl::TRANSFER_NOTE)),
        )
        .into_any_element()
}

/// Hosting: the Cloud plan where there is one, then Storage for `manage_server`.
pub fn hosting(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let storage = !view.permissions_known || view.permissions.iter().any(|p| p == "manage_server");
    div()
        .flex()
        .flex_col()
        .gap_6()
        .children(view.cloud_usage.clone().map(|u| tab(&u, cx)))
        .when(storage, |d| d.child(crate::storage_tab::tab(view, cx)))
        .into_any_element()
}

fn fetch(host: &str) -> Option<cl::Usage> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    rt.block_on(async {
        let token = crate::account::fresh_access_token().await?;
        let r = gryt_core::http::send("GET", &cl::usage_url(host), 64 * 1024, Some(&token), None).await.ok()?;
        (200..300).contains(&r.status).then(|| cl::usage_from(&r.body)).flatten()
    })
}

/// `useCloudUsage(host, owner && banner)`: the amount and failed day the plan screens name.
pub fn ask_plan_usage(shared: &std::sync::Arc<std::sync::Mutex<Shared>>, host: &str) {
    if host.is_empty() || crate::account::stored().is_none() {
        return;
    }
    let (shared, host) = (shared.clone(), host.to_string());
    std::thread::spawn(move || {
        let usage = fetch(&host);
        let mut st = shared.lock().expect("ui state");
        if st.host == host {
            st.plan_usage = usage;
            crate::wake();
        }
    });
}

impl Client {
    /// `useCloudUsage` while settings are open: nothing unless signed in and Cloud knows this server.
    pub fn ask_cloud_usage(&self) {
        let host = {
            let mut st = self.shared.lock().expect("ui state");
            st.cloud_usage = None;
            st.host.clone()
        };
        if host.is_empty() || crate::account::stored().is_none() {
            return;
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let usage = fetch(&host);
            let mut st = shared.lock().expect("ui state");
            if st.host == host && st.server_settings_open {
                st.cloud_usage = usage;
                crate::wake();
            }
        });
    }
}
