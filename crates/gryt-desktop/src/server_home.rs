use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;

use gryt_core::server_home as sh;
use gryt_core::storage as sg;
use gryt_core::session::Command;

use crate::theme::rgb;
use crate::{theme as t, ui, Client, Shared};

fn label(text: &str) -> gpui::Div {
    div()
        .text_size(px(11.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .letter_spacing(px(11.0 * 0.08))
        .line_height(gpui::relative(20.0 / 14.0))
        .text_color(rgb(t::MUTED))
        .child(text.to_uppercase())
}

fn card() -> gpui::Div {
    div().flex().flex_col().rounded(px(t::radius_surface())).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE))
}

fn stat(name: &str, value: String) -> AnyElement {
    card()
        .flex_1()
        .min_w(px(144.0))
        .gap_1()
        .px_4()
        .py_3()
        .child(label(name))
        .child(div().text_size(px(24.0)).line_height(px(32.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(value))
        .into_any_element()
}

pub fn meter(pct: f32) -> gpui::Div {
    let fill = match sg::tone(pct) {
        sg::Tone::Primary => t::ACCENT,
        sg::Tone::Warning => t::WARNING,
        sg::Tone::Danger => t::DANGER,
    };
    bar(pct, fill)
}

pub fn bar(pct: f32, fill: u32) -> gpui::Div {
    div()
        .w_full()
        .h(px(6.0))
        .rounded(px(t::radius_full()))
        .bg(rgb(t::SURFACE_RAISED))
        .child(div().h_full().w(gpui::relative(pct / 100.0)).rounded(px(t::radius_full())).bg(rgb(fill)))
}

fn usage(name: &str, used: Option<u64>, limit: Option<u64>) -> AnyElement {
    let size = gryt_core::discord_import::format_file_size;
    card()
        .flex_1()
        .min_w(px(224.0))
        .gap_2()
        .p_4()
        .child(label(name))
        .children(limit.map(|_| meter(sg::percent(used, limit))))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .child(
                    div()
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(used.map(size).unwrap_or_else(|| tr(sh::NOT_COUNTED).into())),
                )
                .children(limit.map(|l| div().text_color(rgb(t::MUTED)).child(format!("of {}", size(l))))),
        )
        .into_any_element()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let name = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let picture = crate::server_icon_image(&view.host, view.secure, view.server_icon.as_deref()).unwrap_or_else(|| crate::owls::for_server(&name));
    let video = crate::server_icon_video(&view.host, view.secure, view.server_icon.as_deref());
    let open_link = view.overview.join == gryt_core::server_overview::JoinPolicy::Open;
    let online = view.members.iter().filter(|m| m.presence != "offline").count();

    let can_edit = view.permissions.iter().any(|p| p == gryt_core::server_overview::NEEDS);
    let icon = div()
        .id("home-icon")
        .relative()
        .size(px(64.0))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .child(crate::server_face(picture, video.as_deref(), true, |i| i.rounded_full()))
        .when(can_edit, |d| {
            d.group("home-icon")
                .role(gpui::Role::Button)
                .aria_label(tr("Change server icon"))
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(gpui::black().opacity(0.5))
                        .invisible()
                        .group_hover("home-icon", |s| s.visible())
                        .child(crate::icons::icon(crate::icons::CAMERA_FILL, 24.0, 0xffffff)),
                )
                .on_release(cx.listener(|this, _, _, cx| {
                    this.set_server_settings_tab("settings", "profile", cx);
                    cx.notify();
                }))
        });

    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_4()
        .child(icon)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(div().truncate().text_size(px(24.0)).line_height(px(32.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name))
                .child(div().truncate().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_mono()).text_color(rgb(t::MUTED)).child(view.host.clone())),
        )
        .children(view.cloud_usage.as_ref().map(crate::cloud_usage::chip))
        .child(ui::button("home-invite", ui::Tone::Primary, ui::Size::Large).child(tr(sh::INVITE)).on_release(
            cx.listener(move |this, _, _, cx| {
                if open_link {
                    this.copy_open_link(cx);
                } else {
                    this.set_server_settings_tab("invites", "", cx);
                }
                cx.notify();
            }),
        ));

    let stats = div()
        .flex()
        .flex_wrap()
        .gap_3()
        .child(stat(tr(sh::MEMBERS), view.members.len().to_string()))
        .children(view.overview.message_count.map(|n| stat(tr(sh::MESSAGES), sh::count(n))))
        .child(stat(tr(sh::ONLINE), online.to_string()));

    let needs = sh::needs(view.join_requests.len(), view.reports.len() + view.user_reports.len());
    let list: AnyElement = if needs.is_empty() {
        div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(tr(sh::NOTHING)).into_any_element()
    } else {
        card()
            .overflow_hidden()
            .children(needs.into_iter().enumerate().map(|(i, n)| {
                let tab = n.tab;
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(t::BORDER)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(n.title))
                            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(n.line)),
                    )
                    .child(ui::button(gpui::SharedString::from(format!("home-need-{tab}")), ui::Tone::Neutral, ui::Size::Small).child(n.action).on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.set_server_settings_tab(tab, "", cx);
                            cx.notify();
                        }),
                    ))
            }))
            .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap_5()
        .py_2()
        .child(header)
        .child(stats)
        .children(match &view.cloud_usage {
            Some(u) => Some(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(usage(tr(sh::STORAGE), u.storage.used, Some(u.storage.limit)))
                    .child(usage(tr(gryt_core::cloud::TRANSFER), u.transfer.sent, None)),
            ),
            None => view.storage.as_ref().map(|s| div().flex().flex_wrap().gap_3().child(usage(tr(sh::STORAGE), Some(s.used), s.limit))),
        })
        .child(div().flex().flex_col().gap_2().child(label(tr(sh::NEEDS_YOU))).child(list))
        .into_any_element()
}

impl Client {
    pub fn ask_home(&self) {
        let (requests, reports, storage) = {
            let st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                return;
            }
            let has = |p: &str| st.permissions.iter().any(|h| h == p);
            (has("manage_join_requests"), has("view_reports"), has("manage_server") && st.cloud_usage.is_none())
        };
        let _ = self.commands.send(Command::GetServerSettings);
        if requests {
            let _ = self.commands.send(Command::ListJoinRequests);
        }
        if reports {
            self.fetch_reports();
        }
        if storage {
            let _ = self.commands.send(Command::StorageOverview);
        }
    }
}
