use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{theme as t, ui, Client, Shared};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: String,
    pub text: String,
    pub action: Option<(String, Action)>,
    pub until: i64,
    pub tone: Tone,
    pub stacked: bool,
    pub close: bool,
    pub second: Option<(String, Action)>,
    pub place: Option<Place>,
    pub icon: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub server: String,
    pub channel: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    UnhideConversation { conversation_id: String },
    OpenFriendRequest { host: String, server_user_id: String },
    SilenceKeyWarnings,
    YourDevices,
    SoundSettings,
    WhatsNew { version: String },
    SilenceMicWarning,
    SendHistory { host: String, conversation_id: String, to: String, name: String },
    NotNow,
    NotMe { host: String, ask_id: String },
    ApproveDevice,
}

pub const DEFAULT_MS: i64 = 4_000;

pub fn push(st: &mut Shared, toast: Toast) {
    match st.toasts.iter().position(|t| t.id == toast.id) {
        Some(at) => st.toasts[at] = toast,
        None => st.toasts.push(toast),
    }
}

pub fn dismiss(st: &mut Shared, id: &str) {
    st.toasts.retain(|t| t.id != id);
}

pub fn expire(st: &mut Shared, now_ms: i64) {
    st.toasts.retain(|t| t.until > now_ms);
}

pub fn line(id: &str, text: impl Into<String>, tone: Tone, now_ms: i64) -> Toast {
    Toast {
        id: id.to_string(),
        text: text.into(),
        action: None,
        until: now_ms + DEFAULT_MS,
        tone,
        stacked: false,
        close: false,
        second: None,
        place: None,
        icon: None,
    }
}

pub fn with_icon(mut toast: Toast, icon: &'static str) -> Toast {
    toast.icon = Some(icon);
    toast
}

const GUTTER: f32 = 16.0;
const MAX_W: f32 = 350.0;

pub fn stack(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let update = crate::service_banner::update_toast(view, cx);
    if view.toasts.is_empty() && view.game_prompts.is_empty() && update.is_none() {
        return None;
    }
    Some(
        div()
            .absolute()
            .right(px(GUTTER))
            .bottom(px(GUTTER))
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .children(update)
            .children(view.game_prompts.iter().map(|(id, name)| div().occlude().child(game_prompt(id, name.as_deref(), cx))))
            .children(view.toasts.iter().map(|toast| div().occlude().child(one(toast, cx))))
            .into_any_element(),
    )
}

fn stacked(toast: &Toast, colour: u32, cx: &mut Context<Client>) -> AnyElement {
    let mut card = div()
        .flex()
        .flex_col()
        .gap_2()
        .w(px(MAX_W))
        .px(px(10.0))
        .py_2()
        .rounded(px(8.0))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .shadow_lg()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_3()
                .children(badge(toast.tone))
                .children(toast.icon.map(|path| crate::icons::icon(path, 18.0, colour)))
                .child(div().min_w(px(0.0)).flex_1().line_height(px(t::TEXT_SM * 1.5)).child(toast.text.clone())),
        );
    if let (Some((first, a1)), Some((second, a2))) = (toast.action.clone(), toast.second.clone()) {
        let button = |n: usize, label: String, action: Action, cx: &mut Context<Client>| {
            let id = toast.id.clone();
            ui::button(gpui::SharedString::from(format!("toast-{}-{n}", toast.id)), ui::Tone::Neutral, ui::Size::XSmall)
                .flex_none()
                .child(crate::ui::lift(label))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.toast_action(&id, &action);
                        cx.notify();
                    }),
                )
        };
        let row = div().flex().flex_wrap().gap_2().child(button(0, first, a1, cx)).child(button(1, second, a2, cx));
        return card.child(row).into_any_element();
    }
    if let Some((label, action)) = toast.action.clone() {
        let id = toast.id.clone();
        let close_id = toast.id.clone();
        card = card.child(
            div().flex().justify_end().gap_2().children(toast.close.then(|| {
                ui::button(gpui::SharedString::from(format!("toast-close-{}", toast.id)), ui::Tone::Neutral, ui::Size::XSmall)
                    .flex_none()
                    .child(gryt_core::pairing::LINKED_CLOSE)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            dismiss(&mut this.shared.lock().expect("ui state"), &close_id);
                            cx.notify();
                        }),
                    )
            })).child(
                ui::button(
                    gpui::SharedString::from(format!("toast-{}", toast.id)),
                    if toast.close { ui::Tone::Primary } else { ui::Tone::Ghost },
                    ui::Size::XSmall,
                )
                .flex_none()
                .child(crate::ui::lift(label))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.toast_action(&id, &action);
                        cx.notify();
                    }),
                ),
            ),
        );
    }
    card.into_any_element()
}

fn game_prompt(id: &str, name: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::game_detect as gd;
    let game = gd::name(name).to_string();
    let icon = gryt_core::activity::game_icon_url(Some(id)).and_then(|url| crate::images::cache().get(&url));
    let button = |key: &str, tone: ui::Tone, label: &'static str| {
        ui::button(gpui::SharedString::from(format!("game-{key}-{id}")), tone, ui::Size::XSmall).flex_none().child(label)
    };
    let (show_id, hide_id, wrong_id, wrong_name) = (id.to_string(), id.to_string(), id.to_string(), game.clone());
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w(px(MAX_W))
        .px(px(10.0))
        .py_2()
        .rounded(px(8.0))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .shadow_lg()
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .children(icon.map(|image| gpui::img(image).flex_none().size(px(20.0)).rounded(px(4.0))))
                .child(gd::title(&game)),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.5))
                .text_color(rgb(t::MUTED))
                .child(gd::BODY),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("wrong", ui::Tone::Ghost, gd::WRONG).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.answer_game(&wrong_id, "hide");
                        let draft = gd::wrong_draft(&wrong_name, &wrong_id);
                        this.open_bug_report(gryt_core::bug_report::Kind::Feedback, &draft, window, cx);
                        cx.notify();
                    }),
                ))
                .child(button("hide", ui::Tone::Ghost, gd::NOT_THIS).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&hide_id, "hide");
                        cx.notify();
                    }),
                ))
                .child(button("show", ui::Tone::Primary, gd::SHOW).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&show_id, "show");
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn one(toast: &Toast, cx: &mut Context<Client>) -> AnyElement {
    let colour = t::TEXT;
    if toast.stacked {
        return stacked(toast, colour, cx);
    }
    if let Some(place) = &toast.place {
        return server_error(place, &toast.text);
    }
    let row = div()
        .flex()
        .items_center()
        .gap_3()
        .max_w(px(MAX_W))
        .px(px(10.0))
        .py_2()
        .rounded(px(8.0))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .shadow_lg()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .children(badge(toast.tone))
        .children(toast.icon.map(|path| crate::icons::icon(path, 18.0, colour)))
        .child(
            div()
                .min_w(px(0.0))
                .flex_1()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(toast.text.clone()),
        );
    match toast.action.clone() {
        None => row.into_any_element(),
        Some((label, action)) => {
            let id = toast.id.clone();
            row.child(
                ui::button(
                    gpui::SharedString::from(format!("toast-{}", toast.id)),
                    ui::Tone::Ghost,
                    ui::Size::XSmall,
                )
                .flex_none()
                .child(crate::ui::lift(label))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.toast_action(&id, &action);
                        cx.notify();
                    }),
                ),
            )
            .into_any_element()
        }
    }
}

const HOT_TOAST_ERROR: u32 = 0xff4b4b;
const HOT_TOAST_SUCCESS: u32 = 0x61d345;

// react-hot-toast's own icons, which Gryt keeps for toast.success and toast.error.
fn badge(tone: Tone) -> Option<gpui::Div> {
    let (fill, glyph) = match tone {
        Tone::Plain => return None,
        Tone::Good => (HOT_TOAST_SUCCESS, crate::icons::CHECK_BOLD),
        Tone::Bad => (HOT_TOAST_ERROR, crate::icons::X_BOLD),
    };
    Some(div().flex_none().size(px(20.0)).rounded_full().bg(rgb(fill)).flex().items_center().justify_center().child(crate::icons::icon(glyph, 14.0, 0xffffff)))
}
const SERVER_TOAST_TEXT: f32 = 13.0;

fn server_error(place: &Place, message: &str) -> AnyElement {
    let error_icon = badge(Tone::Bad);
    let server_icon = div()
        .flex_none()
        .size(px(32.0))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .child(gpui::img(crate::owls::for_server(&place.server)).size_full());
    let ellipsis = |d: gpui::Div| d.overflow_hidden().text_ellipsis().whitespace_nowrap();
    let where_ = div()
        .flex()
        .items_baseline()
        .gap(px(6.0))
        .min_w(px(0.0))
        .line_height(px(SERVER_TOAST_TEXT * 1.35))
        .child(
            ellipsis(div().min_w(px(0.0)))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t::NEUTRAL_12))
                .child(place.server.clone()),
        )
        .children(place.channel.clone().map(|channel| {
            div()
                .flex_none()
                .max_w(gpui::relative(0.45))
                .flex()
                .text_color(rgb(t::NEUTRAL_11))
                .child(div().flex_none().text_color(rgb(t::NEUTRAL_9)).child("#"))
                .child(ellipsis(div().min_w(px(0.0))).child(channel))
        }));
    let body = div()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(where_)
        .child(
            div()
                .mt(px(3.0))
                .line_height(px(SERVER_TOAST_TEXT * 1.45))
                .text_color(rgb(t::NEUTRAL_11))
                .child(message.to_string()),
        );
    div()
        .flex()
        .items_center()
        .max_w(px(MAX_W))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .shadow_lg()
        .text_size(px(SERVER_TOAST_TEXT))
        .text_color(rgb(t::NEUTRAL_12))
        .children(error_icon)
        .child(
            div()
                .mx(px(10.0))
                .my(px(4.0))
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_start()
                .gap(px(12.0))
                .max_w(px(320.0))
                .child(server_icon)
                .child(body),
        )
        .into_any_element()
}
