//! `react-hot-toast` as `main.tsx` configures it: bottom right, on
//! `--gryt-neutral-2` behind a `--gryt-neutral-6` border, text at
//! `--gryt-neutral-12`.
//!
//! Its geometry is the library's own default, so it is written out here
//! rather than read off a stylesheet: `8px 10px` of padding at radius 8,
//! capped at 350px, stacked bottom-up with 8px between and a 16px gutter.
//!
//! A toast with a button in it is why this exists at all. `hideConversation`
//! puts Undo inside one, and a line of text with no way back would be a
//! different feature.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{theme as t, ui, Client, Shared};

/// One toast. `id` is `toast.dismiss(id)`'s handle, and re-pushing the same
/// id replaces the toast rather than stacking a second one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: String,
    pub text: String,
    /// The label on the one button, if it has one, and what the button means.
    pub action: Option<(String, Action)>,
    /// When it goes, in epoch milliseconds.
    pub until: i64,
    pub tone: Tone,
    /// `toast(...)` takes a string for a one-liner and a render function for
    /// a body with its own buttons. A stacked toast wraps its text and puts
    /// the button under it; a line ellipsises and keeps the button beside.
    pub stacked: bool,
    /// A neutral Close ahead of the action, which then takes the primary
    /// tone: `showLinkedDeviceToast`'s pair.
    pub close: bool,
    /// A second button beside the first, both neutral: the silent-mic toast's pair.
    pub second: Option<(String, Action)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

/// What a toast's button does. An enum rather than a closure so the toast
/// stays `Clone` and can live in the shared state a render reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `showConversation(host, serverUserId, conversationId)`.
    UnhideConversation { conversation_id: String },
    /// `setFriendRequestOpen`: the toast's own button, which opens their
    /// card rather than nothing.
    OpenFriendRequest { host: String, server_user_id: String },
    /// `setDmKeyWarningsOff(true)`: per device, like the key the warning is
    /// about, and Security settings turns it back on.
    SilenceKeyWarnings,
    /// `openUserSettings("security")`.
    YourDevices,
    /// `setSettingsTab("sound-video")`.
    SoundSettings,
    /// `whatsNew` at the version this app was just updated to.
    WhatsNew { version: String },
    /// `setMicSilentWarningDismissed(true)`, which the Audio page turns back on.
    SilenceMicWarning,
    /// `sendOurCopy`: this DM's history to the person who asked for it.
    SendHistory { host: String, conversation_id: String, to: String, name: String },
    /// A button that only closes its toast.
    NotNow,
}

/// Gone before the next thing you do. `react-hot-toast`'s own default for a
/// plain toast; `hidden::UNDO_MS` is the same number for the Undo one.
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

/// Dropped on the next frame rather than on a timer: the window redraws while
/// a toast is up, and when it does not nothing is on screen to be stale.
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
    }
}

const GUTTER: f32 = 16.0;
const MAX_W: f32 = 350.0;

/// The stack, bottom right, over every dialog and menu. Only the incoming
/// call card is drawn after it.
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
            // Buttons here act on mouse-down, so without this a press also lands on what's underneath.
            .children(view.game_prompts.iter().map(|(id, name)| div().occlude().child(game_prompt(id, name.as_deref(), cx))))
            .children(view.toasts.iter().map(|toast| div().occlude().child(one(toast, cx))))
            .into_any_element(),
    )
}

/// `toast.error(() => <div className="flex flex-col gap-2">…)`: the body
/// wraps and the buttons sit inside it, which is what the key warning needs
/// at 350px.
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
                .line_height(px(t::TEXT_SM * 1.5))
                .child(toast.text.clone()),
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

/// `GameDetectPrompt`: a toast that stays until it's answered. The icon is
/// the game's when this client has it, from the same mirror the card uses.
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
                        this.answer_game(&wrong_id);
                        let draft = gd::wrong_draft(&wrong_name, &wrong_id);
                        this.open_bug_report(gryt_core::bug_report::Kind::Feedback, &draft, window, cx);
                        cx.notify();
                    }),
                ))
                .child(button("hide", ui::Tone::Ghost, gd::NOT_THIS).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&hide_id);
                        cx.notify();
                    }),
                ))
                .child(button("show", ui::Tone::Primary, gd::SHOW).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&show_id);
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn one(toast: &Toast, cx: &mut Context<Client>) -> AnyElement {
    let colour = match toast.tone {
        Tone::Plain => t::TEXT,
        Tone::Good => t::SUCCESS_11,
        Tone::Bad => t::DANGER_11,
    };
    if toast.stacked {
        return stacked(toast, colour, cx);
    }
    let row = div()
        .flex()
        .items_center()
        // `.flex items-center gap-3` on the Undo toast's own span.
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
