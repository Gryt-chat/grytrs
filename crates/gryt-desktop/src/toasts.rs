use gryt_core::lang::tr;
use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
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
    YourDevices,
    SoundSettings,
    VoiceSettings,
    RetryCamera,
    RetryVoice,
    WhatsNew { version: String },
    SilenceMicWarning,
    SendHistory { host: String, conversation_id: String, to: String, name: String },
    NotNow,
    NotMe { host: String, ask_id: String },
    ApproveDevice,
    Restart,
    UndoEmojiDelete,
    UndoReadme { channel_id: String, own: std::collections::BTreeMap<String, gryt_core::readme::Switches> },
}

pub const DEFAULT_MS: i64 = 4_000;

// Errors only: plain toasts can carry names and message text, and this log goes into bug reports.
#[track_caller]
pub fn push(st: &mut Shared, toast: Toast) {
    if toast.tone == Tone::Bad && !st.toasts.iter().any(|t| t.id == toast.id && t.text == toast.text) {
        eprintln!("toast    {}: {} (shown by {})", toast.id, toast.text, std::panic::Location::caller());
    }
    match st.toasts.iter().position(|t| t.id == toast.id) {
        Some(at) => st.toasts[at] = toast,
        None => st.toasts.push(toast),
    }
}

pub fn camera(e: impl Into<String>, now_ms: i64) -> Toast {
    let mut toast = line("camera", e, Tone::Bad, now_ms);
    toast.until = now_ms + 12_000;
    toast.icon = Some(crate::icons::CAMERA_SLASH_FILL);
    toast.action = Some((tr("Try again").into(), Action::RetryCamera));
    toast.second = Some((tr(gryt_core::mic_silence::OPEN_SETTINGS).into(), Action::SoundSettings));
    toast
}

pub const VOICE_DOWN: &str = "voice-engine";

pub fn voice_down(now_ms: i64, retried: bool) -> Toast {
    let mut toast = line(VOICE_DOWN, tr(gryt_core::voice_lifecycle::ENGINE_DOWN), Tone::Bad, now_ms);
    toast.until = now_ms + 12_000;
    toast.action = Some(if retried {
        (tr(gryt_core::user_settings::RESTART_NOW).into(), Action::Restart)
    } else {
        (tr("Try again").into(), Action::RetryVoice)
    });
    toast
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

// react-hot-toast 2.6.0, which Gryt uses: 8px between toasts, and these times and curves.
const GAP: f32 = 8.0;
const ENTER_MS: f32 = 350.0;
const EXIT_MS: f32 = 400.0;
const REFLOW_MS: f32 = 230.0;
const GUESSED_HEIGHT: f32 = 56.0;

#[derive(Clone)]
enum Item {
    Update(gryt_core::update_toast::Shown),
    Game(String, Option<String>),
    Toast(Toast),
}

thread_local! {
    static SHOWN: RefCell<crate::presence::Presence<(Item, f32)>> = RefCell::new(Default::default());
}

fn enter_ease(p: f32) -> f32 {
    t::cubic_bezier(0.21, 1.02, 0.73, 1.0, p)
}

fn exit_ease(p: f32) -> f32 {
    t::cubic_bezier(0.06, 0.71, 0.55, 1.0, p)
}

fn height(key: &str) -> Option<f32> {
    crate::probe::bounds(key).map(|b| f32::from(b.size.height))
}

fn draw(item: &Item, cx: &mut Context<Client>) -> AnyElement {
    match item {
        Item::Update(shown) => crate::service_banner::update_card(shown, cx),
        Item::Game(id, name) => game_prompt(id, name.as_deref(), cx),
        Item::Toast(toast) => one(toast, cx),
    }
}

pub fn stack(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let now = crate::now_ms();
    let still = gryt_core::spring::reduced();
    let mut items: Vec<(String, Item)> = view.toasts.iter().rev().map(|t| (format!("toast:{}", t.id), Item::Toast(t.clone()))).collect();
    items.extend(view.game_prompts.iter().rev().map(|(id, name)| (format!("toast:game:{id}"), Item::Game(id.clone(), name.clone()))));
    if let Some(shown) = view.update_toast.as_ref().filter(|s| !s.dismissed) {
        items.push(("toast:update".into(), Item::Update(shown.clone())));
    }
    let mut bottom = 0.0;
    let live: Vec<(String, (Item, f32))> = items
        .into_iter()
        .map(|(key, item)| {
            let at = crate::call_motion::glide(&key, bottom, REFLOW_MS, now, enter_ease);
            bottom += height(&key).map_or(0.0, |h| h + GAP);
            (key, (item, at))
        })
        .collect();
    let lift = |key: &str, k: f32| if still { 0.0 } else { k * height(key).unwrap_or(GUESSED_HEIGHT) };

    let mut cards = Vec::new();
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        let since = shown.step(&live, now, EXIT_MS);
        for ((key, (item, at)), since) in live.iter().zip(since) {
            let p = crate::call_motion::tween(since, ENTER_MS, now, enter_ease);
            cards.push(
                div()
                    .absolute()
                    .right_0()
                    .bottom(px(at - lift(key, (1.0 - p) * 2.0)))
                    .opacity(if still { p } else { 0.5 + 0.5 * p })
                    .occlude()
                    .child(draw(item, cx))
                    .child(crate::probe::probe(key.clone()))
                    .into_any_element(),
            );
        }
        for gone in shown.leaving() {
            let p = crate::call_motion::tween(gone.since, EXIT_MS, now, exit_ease);
            let (item, at) = &gone.item;
            cards.push(div().absolute().right_0().bottom(px(at - lift(&gone.key, p * 1.5))).opacity(1.0 - p).child(draw(item, cx)).child(crate::probe::probe(format!("leaving:{}", gone.key))).into_any_element());
        }
    });
    if cards.is_empty() {
        return None;
    }
    // Clear of the tab bar and the message box.
    let floor = if view.tiny() { crate::phone_size::TAB_SPACE - 8.0 } else { GUTTER };
    Some(div().absolute().right(px(GUTTER)).bottom(px(floor)).w(px(MAX_W)).h(px(0.0)).children(cards).into_any_element())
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
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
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
                .on_release(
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
                    .child(tr(gryt_core::pairing::LINKED_CLOSE))
                    .on_release(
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
                .on_release(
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
    let icon = gryt_core::activity::game_icon_url(Some(id), None).and_then(|url| crate::images::cache().get(&url));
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
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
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
                .child(tr(gd::BODY)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("wrong", ui::Tone::Ghost, tr(gd::WRONG)).on_release(
                    cx.listener(move |this, _, window, cx| {
                        this.answer_game(&wrong_id, "hide");
                        let draft = gd::wrong_draft(&wrong_name, &wrong_id);
                        this.open_bug_report(gryt_core::bug_report::Kind::Feedback, &draft, window, cx);
                        cx.notify();
                    }),
                ))
                .child(button("hide", ui::Tone::Ghost, tr(gd::NOT_THIS)).on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&hide_id, "hide");
                        cx.notify();
                    }),
                ))
                .child(button("show", ui::Tone::Primary, tr(gd::SHOW)).on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.answer_game(&show_id, "show");
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn one(toast: &Toast, cx: &mut Context<Client>) -> AnyElement {
    if let Some(card) = crate::friend_button::toast_card(toast, cx) {
        return card;
    }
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
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
        .shadow_lg()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .children(badge(toast.tone))
        .children(toast.icon.map(|path| crate::icons::icon(path, 18.0, colour)))
        .child(
            div()
                .min_w(px(0.0))
                .flex_1()
                .line_height(px(t::TEXT_SM * 1.5))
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
                .on_release(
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

fn badge(tone: Tone) -> Option<gpui::Div> {
    let (fill, glyph) = match tone {
        Tone::Plain => return None,
        Tone::Good => (t::SUCCESS_9, crate::icons::CHECK_BOLD),
        Tone::Bad => (t::DANGER_9, crate::icons::X_BOLD),
    };
    Some(div().flex_none().size(px(20.0)).rounded_full().bg(rgb(fill)).flex().items_center().justify_center().child(crate::icons::icon(glyph, 14.0, 0x0c0a20)))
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
        .child(gpui::img(crate::owls::for_server(&place.server)).size_full().rounded(t::inner(t::radius_md())));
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
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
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
