use crate::user_settings::{container, group};
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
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

fn change(c: &Client, f: impl FnOnce(&mut Dev)) {
    let d = {
        let mut d = DEV.lock().expect("dev");
        f(&mut d);
        *d
    };
    c.set_fakes(fake::options(d.count, d.members, d.muted, d.share, d.deafened, d.speak));
}

static ACTIVE: Mutex<Option<fake::Options>> = Mutex::new(None);
static SHARE_RUN: AtomicU64 = AtomicU64::new(0);
pub const FAKE_SENDER: u32 = 0x00ff_fffe;
#[cfg(windows)]
const SHARE_TRACK: u8 = 1;

pub fn set_active(options: Option<fake::Options>) {
    let sharing = |o: &Option<fake::Options>| o.as_ref().is_some_and(|o| o.share && o.count > 0);
    let was = std::mem::replace(&mut *ACTIVE.lock().expect("fakes"), options.clone());
    if sharing(&options) != sharing(&was) {
        let run = SHARE_RUN.fetch_add(1, Ordering::SeqCst) + 1;
        #[cfg(windows)]
        if sharing(&options) {
            std::thread::spawn(move || feed_share(run));
        }
        let _ = run;
    }
}

pub fn active() -> Option<fake::Options> {
    ACTIVE.lock().expect("fakes").clone()
}

pub fn add_to_roster(st: &mut crate::Shared) {
    let Some(o) = active() else { return };
    let Some(channel) = st.in_voice.clone() else { return };
    for (id, client) in fake::roster_entries(&o, &channel) {
        st.clients.extend(serde_json::from_value(client.clone()).ok());
        st.roster.push((id, client));
    }
}

pub fn fake_sender(user: &str) -> Option<u32> {
    (user == fake::participant_id(0) && ACTIVE.lock().expect("fakes").as_ref().is_some_and(|o| o.share && o.count > 0)).then_some(FAKE_SENDER)
}

// A tile with no frames sits on "starting their screen share", so the fake has to move, as Gryt's canvas does.
#[cfg(windows)]
fn feed_share(run: u64) {
    let id = crate::video_receive::underlay_of(FAKE_SENDER, SHARE_TRACK);
    let Ok(mut presenter) = crate::video_presenter::Presenter::new(id) else { return };
    let (w, h) = (1280usize, 720usize);
    let mut data = vec![0u8; w * h * 3 / 2];
    let mut n = 0u32;
    while SHARE_RUN.load(Ordering::SeqCst) == run {
        if crate::share_ui::is_watched(&fake::participant_id(0), SHARE_TRACK) {
            let (luma, chroma) = data.split_at_mut(w * h);
            crate::camera_synth::draw(w, h, n, false, luma, w, chroma, w);
            let frame = crate::h264::Nv12 { width: w as u32, height: h as u32, data: std::mem::take(&mut data) };
            let _ = presenter.present(&frame);
            data = frame.data;
            n = n.wrapping_add(1);
            FAKE_FRAMES.store(n, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(33));
    }
}

static FAKE_FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn fake_share_frames() -> u32 {
    FAKE_FRAMES.load(Ordering::Relaxed)
}

static CHAT_ON: AtomicBool = AtomicBool::new(false);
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

fn senders() -> Vec<(String, &'static str)> {
    let d = get();
    let o = fake::options(d.count, d.members, 0, false, false, false);
    let Some(o) = o else { return Vec::new() };
    (0..o.count)
        .map(|i| (fake::participant_id(i), fake::participant_name(i)))
        .chain((0..o.members).map(|i| (fake::member_id(i), fake::member_name(i))))
        .collect()
}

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
        target_message.reactions = Some(reactions);
        deliver(Event::Edited(target_message.clone()));
        return None;
    }

    let text = beat.say?(&ctx);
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
                        .on_release(cx.listener(move |this, _, _, cx| {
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
                .child(div().flex().flex_wrap().child(div().font_family(t::font_mono()).child("?fakedms")).child(div().max_w_full().child(ds::QUERY_DMS_TAIL))),
        )
        .into_any_element()
}
