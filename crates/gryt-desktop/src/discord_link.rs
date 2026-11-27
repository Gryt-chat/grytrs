//! `DiscordLinkDialog.tsx` and `DiscordOffer.tsx`. A member enters the code
//! `/link` gave them on Discord, from the server menu while the bridge is live.
//! An empty channel offers the owner the bridge until "Not now".

use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use serde_json::{json, Value};

use gryt_core::discord_bridge as db;

use crate::composer::Composer;
use crate::theme::rgb;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

thread_local!(static CODE: RefCell<Option<Entity<Composer>>> = const { RefCell::new(None) });

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.discord_link_open {
        return None;
    }
    let field = CODE.with(|c| c.borrow().clone());
    let close = |id: &'static str, cx: &mut Context<Client>| {
        ui::icon_button(id, ui::Tone::Neutral, ui::Size::XSmall).child(icons::icon(icons::X_BOLD, 16.0, t::TEXT)).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").discord_link_open = false;
                cx.notify();
            }),
        )
    };
    let popup = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(448.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(db::LINK_TITLE_ME))
                .child(close("discord-link-close", cx)),
        )
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(db::LINK_BODY_ME))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(db::CODE))
                .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).children(field)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_2()
                .child(ui::button("discord-link-cancel", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").discord_link_open = false;
                        cx.notify();
                    }),
                ))
                .child(
                    ui::button("discord-link-go", ui::Tone::Primary, ui::Size::Small)
                        .when(view.discord_link_busy, |d| d.opacity(0.5))
                        .child(db::LINK)
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.submit_discord_link(cx);
                            cx.notify();
                        })),
                ),
        );
    Some(crate::confirm_dialog::backdrop("discord-link-dialog", div().occlude().child(popup)))
}

/// In an empty channel, for the owner, until "Not now".
pub fn offer(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = view.role == "owner" && view.discord_offer && crate::local_store::get_item(&db::offer_key(&view.host)).as_deref() != Some("1");
    if !shown {
        return None;
    }
    let host = view.host.clone();
    Some(
        ui::surface(false)
            .flex()
            .flex_col()
            .gap_3()
            .max_w(px(512.0))
            .p_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icons::icon(icons::DISCORD_LOGO, 24.0, 0x5865f2))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(div().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(db::OFFER_TITLE))
                            .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(db::OFFER_BODY)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        ui::button("discord-offer-go", ui::Tone::Primary, ui::Size::Small)
                            .child(icons::icon(icons::DISCORD_LOGO, 16.0, t::ON_ACCENT))
                            .child(db::OFFER_GO)
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.open_server_settings("discord");
                                this.load_settings_tab("discord", cx);
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(ui::button("discord-offer-later", ui::Tone::Ghost, ui::Size::Small).child(db::NOT_NOW).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            crate::local_store::set_item(&db::offer_key(&host), "1".into());
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element(),
    )
}

impl Client {
    pub fn open_discord_link(&mut self, cx: &mut Context<Client>) {
        let target = self.target.clone();
        let field = cx.new(move |cx| Composer::field(cx, target, db::CODE_PLACEHOLDER));
        CODE.with(|c| *c.borrow_mut() = Some(field));
        self.shared.lock().expect("ui state").discord_link_open = true;
    }

    pub fn submit_discord_link(&mut self, cx: &mut Context<Client>) {
        let Some(field) = CODE.with(|c| c.borrow().clone()) else { return };
        let code = field.read(cx).text().to_string();
        self.shared.lock().expect("ui state").discord_link_busy = true;
        crate::discord_bridge::fetch(self, "POST", "/link".into(), Some(json!({ "code": code })), cx, |c, status, body, _| {
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            let mut st = c.shared.lock().expect("ui state");
            st.discord_link_busy = false;
            let (text, tone) = if (200..300).contains(&status) {
                st.discord_link_open = false;
                (db::linked_toast(v["discordName"].as_str()), toasts::Tone::Good)
            } else {
                (v["message"].as_str().unwrap_or(db::CODE_REFUSED).to_string(), toasts::Tone::Bad)
            };
            toasts::push(&mut st, toasts::line("discord-link", text, tone, crate::now_ms()));
        });
    }

    /// `settings discordlink open|code <c>|go|close`.
    pub fn discord_link_debug(&mut self, args: &[&str], cx: &mut Context<Client>) {
        match args {
            ["open"] => self.open_discord_link(cx),
            ["code", c] => {
                if let Some(f) = CODE.with(|x| x.borrow().clone()) {
                    f.update(cx, |f, cx| f.set_text_quietly(c.to_string(), cx));
                }
            }
            ["go"] => self.submit_discord_link(cx),
            ["close"] => self.shared.lock().expect("ui state").discord_link_open = false,
            _ => println!("discordlink usage: open|code <c>|go|close"),
        }
    }
}
