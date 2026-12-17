use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::rgb;

use gryt_core::friend_button::{self as fb, Icon};
use gryt_core::friend_list::State;

use crate::{icons, theme as t, ui, Client, Shared};

fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Add | Icon::Confirm => icons::USER_PLUS_FILL,
        Icon::Clock => icons::CLOCK_FILL,
        Icon::Check => icons::CHECK_BOLD,
        Icon::Close => icons::X_BOLD,
    }
}

pub fn state_of(host: &str, server_user_id: &str) -> State {
    crate::friends::store().state_of(host, server_user_id)
}

#[allow(clippy::too_many_arguments)]
pub fn card_buttons(
    view: &Shared,
    host: &str,
    server_user_id: &str,
    ink: gpui::Rgba,
    muted: gpui::Rgba,
    raised: gpui::Rgba,
    border: gpui::Rgba,
    hover: gpui::Rgba,
    cx: &mut Context<Client>,
) -> Vec<AnyElement> {
    if host.is_empty() || server_user_id.is_empty() || server_user_id == view.me {
        return Vec::new();
    }
    let name = view.members.iter().find(|m| m.id == server_user_id).map(|m| m.name.clone()).unwrap_or_else(|| fb::NOBODY.to_string());
    fb::steps(state_of(host, server_user_id), &name)
        .into_iter()
        .enumerate()
        .map(|(i, step)| {
            let plain = i == 0;
            let args = (host.to_string(), server_user_id.to_string(), step.clone());
            div()
                .id(gpui::SharedString::from(format!("card-friend-{}", step.action)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(34.0))
                .rounded(px(t::radius_sm()))
                .border_1()
                .cursor_pointer()
                .when(plain, |d| d.bg(raised).border_color(border))
                .when(!plain, |d| d.border_color(gpui::transparent_black()))
                .hover(move |d| d.bg(hover))
                .child(icons::icon_rgba(glyph(step.icon), 17.0, if plain { ink } else { muted }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        let (host, id, step) = args.clone();
                        this.friend_step(&host, &id, &step);
                        cx.notify();
                    }),
                )
                .into_any_element()
        })
        .collect()
}

pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id, step) = view.friend_pending.clone()?;
    let ask = step.confirm.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.clear_friend_pending());
    let yes = (host.clone(), server_user_id.clone(), step.clone());

    Some(
        crate::ui::backdrop("friend-confirm-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(400.0))
                    .max_w_full()
                    .gap_3()
                    .p(px(20.0))
                    .rounded(px(t::radius_popup()))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(ask.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(t::MUTED))
                            .child(ask.description.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                ui::button("friend-confirm-no", ui::Tone::Neutral, ui::Size::Small)
                                    .flex_none()
                                    .child(ask.cancel_label.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.clear_friend_pending();
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(
                                ui::button("friend-confirm-yes", ui::Tone::Primary, ui::Size::Small)
                                    .flex_none()
                                    .child(ask.confirm_label.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            let (host, id, step) = yes.clone();
                                            this.run_friend_step(&host, &id, &step);
                                            this.clear_friend_pending();
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

pub fn request_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id) = view.friend_request_open.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_friend_request());
    let member = view.members.iter().find(|m| m.id == server_user_id);
    let server = crate::dm_feeds::store().name(&host);
    let answerable = fb::can_answer(Some(state_of(&host, &server_user_id)));
    let accept = (host.clone(), server_user_id.clone());
    let decline = (host.clone(), server_user_id.clone());

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(384.0))
        .max_w_full()
        .gap_3()
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(18.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(fb::request_title(member.map(|m| m.name.as_str()))),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(fb::request_server_line(&server)),
        );

    if let Some(m) = member {
        card = card.children(crate::member_card::draw_inline(view, m, cx));
    }

    card = if answerable {
        card.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    ui::button("friend-req-accept", ui::Tone::Primary, ui::Size::Medium)
                        .flex_1()
                        .child(crate::ui::lift(fb::ACCEPT))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let (host, id) = accept.clone();
                                this.answer_friend_request(&host, &id, "accept");
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("friend-req-decline", ui::Tone::Neutral, ui::Size::Medium)
                        .flex_1()
                        .child(crate::ui::lift(fb::DECLINE))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let (host, id) = decline.clone();
                                this.answer_friend_request(&host, &id, "decline");
                                cx.notify();
                            }),
                        ),
                ),
        )
    } else {
        card.child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(fb::ALREADY_ANSWERED),
        )
    };

    Some(
        crate::ui::backdrop("friend-request-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}

#[derive(Clone)]
struct Toasted {
    host: String,
    server_user_id: String,
    name: String,
    avatar: Option<String>,
    worn: Option<String>,
    server: String,
    icon: Option<String>,
    secure: bool,
    until: i64,
    ask: fb::Ask,
}

static TOASTED: std::sync::Mutex<Option<std::collections::HashMap<String, Toasted>>> = std::sync::Mutex::new(None);

fn toasted<R>(f: impl FnOnce(&mut std::collections::HashMap<String, Toasted>) -> R) -> R {
    f(TOASTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}

fn waiting(host: &str, server_user_id: &str) -> Option<bool> {
    crate::friends::store().waiting_on(host, server_user_id)
}

pub fn toast_request(st: &mut Shared, server_user_id: &str, nickname: &str, now: i64) {
    let host = st.host.clone();
    let id = format!("friend:{host}:{server_user_id}");
    let name = st.members.iter().find(|m| m.id == server_user_id).map(|m| m.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| nickname.to_string());
    let until = now + fb::TOAST_MS;
    let shown = Toasted {
        host: host.clone(),
        server_user_id: server_user_id.to_string(),
        name: name.clone(),
        avatar: st.avatar_url(server_user_id),
        worn: st.worn_of(server_user_id).map(str::to_string),
        server: crate::dm_feeds::store().name(&host),
        icon: st.server_icon.clone(),
        secure: st.secure,
        until,
        ask: fb::Ask::default(),
    };
    toasted(|all| all.insert(id.clone(), shown));
    let mut toast = crate::toasts::line(&id, format!("{name} {}", fb::WANTS), crate::toasts::Tone::Plain, now);
    toast.until = until;
    toast.action = Some((fb::ACCEPT.into(), crate::toasts::Action::OpenFriendRequest { host, server_user_id: server_user_id.to_string() }));
    crate::toasts::push(st, toast);
    crate::redraw_at(Some(until as f64));
}

pub fn settle_toasts(st: &mut Shared, now: i64) {
    let mut gone = Vec::new();
    toasted(|all| {
        all.retain(|id, shown| {
            let before = shown.ask.friend_since;
            if !shown.ask.step(waiting(&shown.host, &shown.server_user_id).unwrap_or(false), now) {
                gone.push(id.clone());
                shown.until = shown.until.min(now);
            } else if before.is_none() && let Some(since) = shown.ask.friend_since {
                crate::redraw_at(Some((since + fb::FRIEND_NOW_MS) as f64));
            }
            now < shown.until + 1_000
        })
    });
    for id in gone {
        crate::toasts::dismiss(st, &id);
    }
}

fn answer_toast(c: &mut Client, id: &str, action: &str) {
    let Some(shown) = toasted(|all| all.get(id).cloned()) else { return };
    let now = crate::now_ms();
    let bad = |c: &Client, key: &str, text: String| crate::toasts::push(&mut c.shared.lock().expect("ui state"), crate::toasts::line(key, text, crate::toasts::Tone::Bad, now));
    let Some(still) = waiting(&shown.host, &shown.server_user_id) else {
        return bad(c, "friend:offline", fb::offline(&shown.server, action));
    };
    if shown.ask.busy(still) {
        return bad(c, "friend:busy", fb::STILL_WAITING.into());
    }
    c.friend_action(&shown.host, action, &shown.server_user_id);
    if action == "decline" {
        return crate::toasts::dismiss(&mut c.shared.lock().expect("ui state"), id);
    }
    toasted(|all| all.get_mut(id).map(|shown| shown.ask.accept(now)));
    crate::redraw_at(Some((now + fb::SETTLE_MS) as f64));
}

pub fn toast_card(toast: &crate::toasts::Toast, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = toasted(|all| all.get(&toast.id).cloned())?;
    let still = waiting(&shown.host, &shown.server_user_id).unwrap_or(false);
    let friend_now = shown.ask.friend_since.is_some();
    let picture = shown.avatar.as_deref().and_then(|url| crate::images::cache().get(url));
    let icon = crate::server_icon_image(&shown.host, shown.secure, shown.icon.as_deref()).unwrap_or_else(|| crate::owls::for_server(&shown.server));
    let ellipsis = |d: gpui::Div| d.overflow_hidden().text_ellipsis().whitespace_nowrap();
    let (open_id, open) = (toast.id.clone(), toast.action.clone());
    let who = div()
        .id(gpui::SharedString::from(format!("friend-toast-open-{}", toast.id)))
        .flex()
        .w_full()
        .min_w(px(0.0))
        .items_center()
        .gap_3()
        .cursor_pointer()
        .child(ui::avatar_for(&shown.name, shown.worn.as_deref(), picture, 40.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap_3()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .child(ellipsis(div().min_w(px(0.0))).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(shown.name.clone()))
                        .child(div().flex_none().text_color(rgb(t::MUTED)).child(if friend_now { fb::FRIEND_NOW } else { fb::WANTS })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .text_color(rgb(t::MUTED))
                        .child(div().flex_none().size(px(14.0)).rounded(px(5.0)).overflow_hidden().child(gpui::img(icon).size_full()))
                        .child(shown.server.clone()),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if let Some((_, action)) = &open {
                    this.toast_action(&open_id, action);
                }
                cx.notify();
            }),
        );
    let button = |key: &str, tone: ui::Tone, label: &'static str, action: &'static str, cx: &mut Context<Client>| {
        let id = toast.id.clone();
        ui::button(gpui::SharedString::from(format!("friend-toast-{key}-{}", toast.id)), tone, ui::Size::Medium)
            .flex_1()
            .child(crate::ui::lift(label))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    answer_toast(this, &id, action);
                    cx.notify();
                }),
            )
    };
    let decline = button("decline", ui::Tone::Neutral, fb::DECLINE, "decline", cx);
    let accept = button("accept", ui::Tone::Primary, shown.ask.label(still), "accept", cx);
    Some(
        div()
            .flex()
            .max_w(px(350.0))
            .p(px(16.0))
            .rounded(px(t::radius_xl()))
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(t::NEUTRAL_6))
            .shadow_lg()
            .text_color(rgb(t::NEUTRAL_12))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .mx(px(10.0))
                    .my(px(4.0))
                    .gap(px(14.0))
                    .child(who)
                    .children(shown.ask.failed.then(|| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::DANGER)).child(fb::NO_ANSWER)))
                    .children((!friend_now).then(|| div().flex().gap_2().child(decline).child(accept))),
            )
            .into_any_element(),
    )
}
