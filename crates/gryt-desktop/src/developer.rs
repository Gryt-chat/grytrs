//! `DeveloperSettings`. Gryt draws it only in a dev build, which this port is.
//! The choices are `settingsStorage`'s dev fields, kept in memory here.

use crate::user_settings::{container, group};
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::developer_settings as ds;
use gryt_core::fake_participants as fake;
use gryt_core::fake_chat as fc;
use gryt_core::protocol::{Message, Reaction};
use gryt_core::session::{Command, Event};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Dev {
    pub count: usize,
    pub members: usize,
    pub muted: usize,
    pub deafened: bool,
    pub speak: bool,
    pub share: bool,
    pub chat_seconds: u32,
}

static DEV: Mutex<Dev> = Mutex::new(Dev { count: 0, members: 0, muted: 0, deafened: false, speak: true, share: false, chat_seconds: 6 });

pub fn get() -> Dev {
    *DEV.lock().expect("dev")
}

/// Changes one field and puts the fakes on the server on screen again.
fn change(c: &Client, f: impl FnOnce(&mut Dev)) {
    let d = {
        let mut d = DEV.lock().expect("dev");
        f(&mut d);
        *d
    };
    c.set_fakes(fake::options(d.count, d.members, d.muted, d.share, d.deafened, d.speak));
}

/// `fakeChatController`: module state rather than a setting, so fake
/// messages never turn up in a real conversation after a restart.
static CHAT_ON: AtomicBool = AtomicBool::new(false);
/// Bumped on every start and stop, so a stopped player's thread ends even
/// when it's started again before it wakes.
static CHAT_RUN: AtomicU64 = AtomicU64::new(0);

pub fn chat_running() -> bool {
    CHAT_ON.load(Ordering::Relaxed)
}

pub fn set_chat_running(c: &Client, on: bool) {
    if CHAT_ON.swap(on, Ordering::SeqCst) == on {
        return;
    }
    let run = CHAT_RUN.fetch_add(1, Ordering::SeqCst) + 1;
    if on {
        let (target, nickname) = (c.target.clone(), c.session.nickname.clone());
        std::thread::spawn(move || play(run, target, nickname));
    }
    crate::wake();
}

fn alive(run: u64) -> bool {
    CHAT_ON.load(Ordering::Relaxed) && CHAT_RUN.load(Ordering::Relaxed) == run
}

/// A sleep that ends early, and says false, once the player is stopped.
fn nap(run: u64, ms: u64) -> bool {
    let mut left = ms;
    while left > 0 {
        if !alive(run) {
            return false;
        }
        let step = left.min(100);
        std::thread::sleep(Duration::from_millis(step));
        left -= step;
    }
    alive(run)
}

/// `fakeChatSendersFrom`: the fakes in voice, then the ones in the server.
fn senders() -> Vec<(String, &'static str)> {
    let d = get();
    let o = fake::options(d.count, d.members, 0, false, false, false);
    let Some(o) = o else { return Vec::new() };
    (0..o.count)
        .map(|i| (fake::participant_id(i), fake::participant_name(i)))
        .chain((0..o.members).map(|i| (fake::member_id(i), fake::member_name(i))))
        .collect()
}

/// `useFakeChat`'s schedule: a script start to finish, then a lull. Each
/// beat goes through the server on screen's own handler as if it had come
/// over the socket.
fn play(run: u64, target: Arc<Mutex<crate::ActiveTarget>>, nickname: String) {
    while alive(run) {
        let cast_from = senders();
        let open = {
            let t = target.lock().expect("active target");
            let st = t.shared.lock().expect("ui state");
            st.open.clone()
        };
        if cast_from.is_empty() || open.is_none() {
            if !nap(run, 2000) {
                return;
            }
            continue;
        }
        let script = fc::SCRIPTS[fc::pick(fc::SCRIPTS.len())];
        let cast = fc::cast(cast_from.len());
        let mut sent: Vec<Message> = Vec::new();
        for (i, beat) in script.iter().enumerate() {
            if !alive(run) {
                return;
            }
            let said = play_beat(beat, &cast, &cast_from, &mut sent, &target, &nickname);
            let together = script.get(i + 1).is_some_and(|b| b.together);
            if !nap(run, fc::gap_for(said.as_deref(), together)) {
                return;
            }
        }
        if !nap(run, fc::lull(get().chat_seconds)) {
            return;
        }
    }
}

/// `playBeat`. Returns what was said, so the next gap can be sized from it.
fn play_beat(
    beat: &fc::Beat,
    cast: &[usize],
    senders: &[(String, &'static str)],
    sent: &mut Vec<Message>,
    target: &Arc<Mutex<crate::ActiveTarget>>,
    nickname: &str,
) -> Option<String> {
    let (tx, open, base) = {
        let t = target.lock().expect("active target");
        let st = t.shared.lock().expect("ui state");
        (t.commands.clone(), st.open.clone()?, st.http_base())
    };
    let names: Vec<String> = crate::custom_emoji::cache().get(&base).into_iter().map(|e| e.name).collect();
    let ctx = fc::Ctx {
        self_nickname: nickname,
        emoji: names.first().map(String::as_str),
        other_emoji: names.get(1).or(names.first()).map(String::as_str),
    };
    let (sender_id, sender_name) = &senders[cast[beat.who % cast.len()]];
    let deliver = |e: Event| {
        let _ = tx.send(Command::Deliver(Box::new(e)));
    };

    if let Some(back) = beat.react_to {
        let at = sent.len().checked_sub(1 + back)?;
        let src = match beat.react_with {
            Some(f) => f(&ctx),
            None => fc::custom_or((!names.is_empty()).then(|| names[fc::pick(names.len())].as_str()), "\u{1f44d}"),
        };
        let target_message = &mut sent[at];
        let mut reactions = target_message.reactions.clone().unwrap_or_default();
        match reactions.iter_mut().find(|r| r.src == src) {
            Some(r) => {
                r.amount += 1;
                r.users.push(sender_id.clone());
            }
            None => reactions.push(Reaction { src, amount: 1, users: vec![sender_id.clone()] }),
        }
        // In place as well as sent, so a later beat adds to what's there.
        target_message.reactions = Some(reactions);
        deliver(Event::Edited(target_message.clone()));
        return None;
    }

    let text = beat.say?(&ctx);
    // Answering the line before, when there is one and it was somebody else.
    let reply_to = sent
        .last()
        .filter(|prev| prev.sender_id.as_deref() != Some(sender_id.as_str()) && fc::random() < 0.2)
        .map(|prev| prev.message_id.clone());
    let message: Message = serde_json::from_value(serde_json::json!({
        "conversation_id": open,
        "message_id": format!("fake-msg-{}-{}", crate::now_ms(), fc::pick(1000)),
        "sender_server_id": sender_id,
        "sender_nickname": sender_name,
        "text": text,
        "created_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "reply_to_message_id": reply_to,
    }))
    .ok()?;
    sent.push(message.clone());
    deliver(Event::Message(message));
    Some(text)
}

/// The debug verb's way in: `dev <field> <value>`, through the same change.
pub fn set_field(c: &Client, field: &str, value: &str) {
    let n = value.parse::<usize>().unwrap_or(0);
    let on = matches!(value, "on" | "1" | "true");
    if field == "chat" {
        return set_chat_running(c, on);
    }
    change(c, |d| match field {
        "voice" => d.count = n.min(fake::MAX_PARTICIPANTS),
        "members" => d.members = n.min(fake::MAX_MEMBERS),
        "muted" => d.muted = n,
        "deafened" => d.deafened = on,
        "speak" => d.speak = on,
        "share" => d.share = on,
        "every" => d.chat_seconds = (n as u32).clamp(1, 30),
        other => println!("dev      unknown field {other}"),
    });
}

fn divider() -> gpui::Div {
    div().w_full().h(px(1.0)).bg(rgb(t::BORDER))
}

fn muted(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_color(rgb(t::MUTED)).child(text.into())
}

/// `SliderSetting`: the group, then `@gryt/ui`'s `Slider`.
fn slider_setting(
    id: &'static str,
    title: &'static str,
    description: String,
    value: u32,
    (min, max): (u32, u32),
    set: impl Fn(&mut Dev, u32) + Clone + 'static,
    cx: &mut Context<Client>,
) -> gpui::Div {
    group(title, description).child(crate::display::slider(id, value, min, max, 1, move |c, v| change(c, |d| set(d, v)), cx))
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let d = get();
    let running = chat_running();
    let toggle = |id: &'static str, title: &'static str, text: &'static str, on: bool, set: fn(&mut Dev, bool), cx: &mut Context<Client>| {
        crate::user_settings::toggle(id, title, text, on, move |c, v| change(c, |d| set(d, v)), cx)
    };
    let fakes = group(ds::FAKE_GROUP, ds::FAKE_TEXT)
        .child(slider_setting("dev-in-voice", ds::IN_VOICE, ds::in_voice_text(d.count), d.count as u32, (0, fake::MAX_PARTICIPANTS as u32), |d, v| d.count = v as usize, cx))
        .child(slider_setting("dev-in-server", ds::IN_SERVER, ds::in_server_text(d.members), d.members as u32, (0, fake::MAX_MEMBERS as u32), |d, v| d.members = v as usize, cx))
        .child(slider_setting("dev-muted", ds::MUTED, ds::MUTED_TEXT.into(), d.muted.min(d.count) as u32, (0, d.count.max(1) as u32), |d, v| d.muted = v as usize, cx))
        .child(toggle("dev-deafened", ds::DEAFENED, ds::DEAFENED_TEXT, d.deafened, |d, v| d.deafened = v, cx))
        .child(toggle("dev-speak", ds::SPEAK, ds::SPEAK_TEXT, d.speak, |d, v| d.speak = v, cx))
        .child(toggle("dev-share", ds::SHARE, ds::SHARE_TEXT, d.share, |d, v| d.share = v, cx));
    let chat = group(ds::CHAT_GROUP, ds::CHAT_TEXT)
        .child(group(ds::CHAT_EVERY, ds::every_text(d.chat_seconds)).child(crate::display::slider(
            "dev-chat-every",
            d.chat_seconds,
            1,
            30,
            1,
            |_, v| DEV.lock().expect("dev").chat_seconds = v,
            cx,
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    ui::button("dev-chat-start", ui::Tone::Primary, ui::Size::Small)
                        .child(icons::icon(if running { icons::STOP_FILL } else { icons::PLAY_FILL }, 16.0, t::ON_ACCENT))
                        .child(if running { "Stop" } else { "Start" })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            set_chat_running(this, !running);
                            cx.notify();
                        })),
                )
                .child(muted(if running { ds::RUNNING } else { ds::STOPPED })),
        );
    container()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).child(ds::TITLE))
                // `Chip tone="warning"`.
                .child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(t::WARNING_6))
                        .bg(rgb(t::WARNING_3))
                        .text_size(px(t::TEXT_XS))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::WARNING_11))
                        .child(ds::CHIP),
                ),
        )
        .child(muted(ds::INTRO))
        .child(divider())
        .child(fakes)
        .child(divider())
        .child(chat)
        .child(divider())
        .child(
            muted(ds::QUERY_LEAD)
                .child(div().font_family(t::font_mono()).child(ds::QUERY_FAKE))
                .child(div().flex().flex_wrap().child(div().font_family(t::font_mono()).child("?fakedms")).child(ds::QUERY_DMS_TAIL)),
        )
        .into_any_element()
}
