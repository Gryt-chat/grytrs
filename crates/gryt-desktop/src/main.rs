//! The POC desktop client: a GPUI window on a real Gryt server, in Gryt's own
//! palette.
//!
//!   gryt-desktop 127.0.0.1:5099 --nickname Sivert --secret <b64>
//!   gryt-desktop chat.example.com --secure --invite <code>
//!
//! Channels, members, presence and message history are the server's. Voice is
//! not wired, so the speaking halos run off voice.rs's synthetic feeder at its
//! real 20Hz. There is no composer yet: this reads.

mod composer;
mod theme;
mod voice;

use std::ops::Range;
use std::sync::{Arc, Mutex};

use gpui::{
    div, prelude::*, px, rgb, rgba, size, uniform_list, App, Bounds, Context, MouseButton, Window,
    WindowBounds, WindowOptions,
};
use gpui_platform::application;
use gryt_core::identity::{b64url, Identity, SELF_ISSUER};
use gryt_core::protocol::Message;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport;
use theme as t;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

const AVATAR: f32 = 32.0;
const HALO_MAX: f32 = 14.0;
const ROW_H: f32 = 52.0;
const MESSAGE_H: f32 = 44.0;
const GROUPED_H: f32 = 22.0;
const PAGE: u32 = 50;

/// Reaction pills. Empty gives nothing rather than an empty row, so a message
/// nobody reacted to keeps its height.
fn reaction_row(reactions: &[gryt_core::protocol::Reaction]) -> Option<impl IntoElement> {
    if reactions.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .items_center()
            .gap_1()
            .children(reactions.iter().map(|r| {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .rounded(px(t::RADIUS_SM))
                    .bg(rgb(t::SURFACE_RAISED))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(t::TEXT))
                            .child(r.src.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(9.0))
                            .text_color(rgb(t::MUTED))
                            .child(r.amount.to_string()),
                    )
            })),
    )
}

/// Local wall-clock, which is what a chat line wants. The offset is the OS's,
/// so this is a dependency rather than arithmetic: a tz database is not ours.
fn clock(m: &Message) -> String {
    match m.created_at_ms() {
        Some(ms) => chrono::DateTime::from_timestamp_millis(ms)
            .map(|utc| {
                chrono::DateTime::<chrono::Local>::from(utc)
                    .format("%H:%M")
                    .to_string()
            })
            .unwrap_or_default(),
        None => String::new(),
    }
}

#[derive(Default, Clone)]
pub struct Shared {
    pub status: String,
    pub failed: bool,
    pub server: String,
    pub role: String,
    pub permissions: usize,
    pub members: Vec<Row>,
    pub channels: Vec<ChannelRow>,
    pub open: Option<String>,
    pub messages: Vec<Message>,
    /// A fetch with `before` prepends instead of replacing, and a short answer
    /// means there is nothing older to ask for.
    pub loading_older: bool,
    pub exhausted: bool,
    pub latency_ms: Option<i64>,
    /// Who is typing in the open channel, by id, with the name to show.
    pub typing: Vec<(String, String)>,
    /// Counted here, in memory, for this session only. The server has no
    /// read position: @gryt/core's useUnreadTracker is an in-memory Map too,
    /// and GRYT-2047 is the decision about making it server-side. So this is
    /// the same behaviour the TypeScript client has, including resetting on
    /// restart.
    pub unread: std::collections::HashMap<String, usize>,
    /// Needed by the SFU's client_join, which wants both and neither is in
    /// the grant.
    pub server_id: String,
    pub subject: String,
    /// The voice channel we are in, which is not the text channel on screen.
    pub in_voice: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    /// Bumped only when a live message is appended, never when history
    /// replaces the list. Scrolling to the bottom on a history load would
    /// fight somebody who just asked for older messages.
    pub appended: u64,
}

impl Shared {
    /// One name, two names, then a count. Past three the names stop being
    /// information and start being noise.
    pub fn typing_line(&self) -> Option<String> {
        match self.typing.len() {
            0 => None,
            1 => Some(format!("{} is typing…", self.typing[0].1)),
            2 => Some(format!("{} and {} are typing…", self.typing[0].1, self.typing[1].1)),
            n => Some(format!("{n} people are typing…")),
        }
    }
}

#[derive(Clone)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub role: String,
    pub presence: String,
    pub level: f32,
    pub target: f32,
}

struct Client {
    shared: Arc<Mutex<Shared>>,
    commands: UnboundedSender<Command>,
    engine: voice::Engine,
    /// Whether `engine` is the real binary or the feeder. Shown on screen,
    /// because a halo that looks like voice and is not misleads whoever
    /// watches the demo.
    real_voice: bool,
    /// Set once a report carries a route, which is the engine saying an
    /// address answered. Until then the real engine is running but silent.
    routed: bool,
    messages_scroll: gpui::UniformListScrollHandle,
    /// The `appended` value already scrolled for, so one new message scrolls
    /// once rather than on every frame after it.
    scrolled_at: u64,
    composer: gpui::Entity<composer::Composer>,
}

fn unit(db: f32) -> f32 {
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

impl Client {
    /// Levels are keyed by position, because the synthetic feeder numbers its
    /// senders 1..n while real member ids are opaque. Real voice replaces this.
    fn tick(&mut self) {
        let mut levels: Vec<f32> = Vec::new();
        while let Ok(voice::Line::Report(r)) = self.engine.rx.try_recv() {
            // Route >= 0 is the engine saying one of the offered addresses
            // answered, which is the only honest signal that this is audio.
            if r.route >= 0 && !self.routed {
                self.routed = true;
                // Said once, on stdout, because this is the moment the whole
                // chain is proven and a window cannot be read from a script.
                println!("routed   address {} answered, mic {:.1} dBFS", r.route, r.mic_db);
            }
            let n = r.levels.len() as u32;
            levels = (1..=n)
                .map(|i| r.levels.get(&i).copied().map(unit).unwrap_or(0.0))
                .collect();
        }
        let mut shared = self.shared.lock().expect("ui state");
        for (ix, row) in shared.members.iter_mut().enumerate() {
            if let Some(target) = levels.get(ix) {
                row.target = *target;
            }
            row.level += (row.target - row.level) * 0.35;
        }
    }

    fn voice_state(&self) -> VoiceState {
        match (self.real_voice, self.routed) {
            (true, true) => VoiceState::Flowing,
            (true, false) => VoiceState::Spawned,
            _ => VoiceState::Synthetic,
        }
    }

    fn open_channel(&self, id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.open = Some(id.to_string());
            st.messages.clear();
            st.typing.clear();
            st.loading_older = false;
            st.exhausted = false;
            st.unread.remove(id);
        }
        let _ = self.commands.send(Command::FetchHistory {
            conversation_id: id.to_string(),
            limit: PAGE,
        });
    }

    fn join_voice(&self, channel_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.status = "asking for a voice seat".into();
            st.in_voice = Some(channel_id.to_string());
        }
        let _ = self.commands.send(Command::JoinVoice(channel_id.to_string()));
        let _ = self.commands.send(Command::VoiceJoined(true));
    }

    fn leave_voice(&mut self) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.in_voice = None;
            st.status = "left voice".into();
        }
        self.routed = false;
        // The engine stops regardless of what the server does with it, so the
        // microphone closes even if the socket is already gone.
        self.engine.send("stop");
        let _ = self.commands.send(Command::VoiceJoined(false));
    }

    /// Mute is the engine's business as well as the server's: `sending 0` stops
    /// the packets, and telling only the server would leave the microphone on.
    fn set_muted(&mut self, muted: bool) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.muted = muted;
        }
        self.engine.sending(!muted);
        self.push_voice_state();
    }

    /// Deafen mutes the speakers by taking output gain to zero, and mutes the
    /// microphone too, which is what every client does and what people expect.
    fn set_deafened(&mut self, deafened: bool) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.deafened = deafened;
            if deafened {
                st.muted = true;
            }
        }
        self.engine.send(if deafened { "output 0" } else { "output 1" });
        let muted = self.shared.lock().expect("ui state").muted;
        self.engine.sending(!muted);
        self.push_voice_state();
    }

    fn push_voice_state(&self) {
        let (muted, deafened) = {
            let st = self.shared.lock().expect("ui state");
            (st.muted, st.deafened)
        };
        let _ = self
            .commands
            .send(Command::VoiceState { muted, deafened, afk: false });
    }

    fn load_older(&self) {
        let (open, oldest) = {
            let mut st = self.shared.lock().expect("ui state");
            if st.loading_older || st.exhausted {
                return;
            }
            let oldest = st.messages.first().map(|m| m.message_id.clone());
            st.loading_older = true;
            (st.open.clone(), oldest)
        };
        match (open, oldest) {
            (Some(conversation_id), Some(before)) => {
                let _ = self.commands.send(Command::FetchBefore {
                    conversation_id,
                    limit: PAGE,
                    before,
                });
            }
            _ => self.shared.lock().expect("ui state").loading_older = false,
        }
    }
}

fn sidebar(view: &Shared, cx: &mut Context<Client>) -> impl IntoElement {
    let open = view.open.clone();
    let unread = view.unread.clone();
    let in_voice = view.in_voice.clone();
    // Built first: the channel list's closure takes cx by move.
    let bar = voice_bar(view, cx);
    div()
        .flex()
        .flex_col()
        .w(px(208.0))
        .h_full()
        .bg(rgb(t::SURFACE))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .py_3()
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(t::TEXT))
                        .child(if view.server.is_empty() {
                            "Gryt".to_string()
                        } else {
                            view.server.clone()
                        }),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(if view.failed { t::DANGER } else { t::MUTED }))
                        .child(match view.latency_ms {
                            Some(ms) if !view.failed => format!("{} · {ms} ms", view.status),
                            _ => view.status.clone(),
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p_2()
                .children(view.channels.iter().cloned().map(move |c| {
                    let selected = open.as_deref() == Some(c.id.as_str());
                    let id = c.id.clone();
                    let voice = c.kind == "voice";
                    let is_voice = voice;
                    let unread = unread.get(&c.id).copied().unwrap_or(0);
                    let connected = in_voice.as_deref() == Some(c.id.as_str());
                    div()
                        .id(gpui::SharedString::from(c.id.clone()))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(32.0))
                        .rounded(px(t::RADIUS_SM))
                        .bg(if selected {
                            rgba(0x968ff826)
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                // A voice channel asks the server for a seat
                                // instead of fetching messages.
                                if is_voice {
                                    this.join_voice(&id);
                                } else {
                                    this.open_channel(&id);
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(14.0))
                                .text_size(px(12.0))
                                .text_color(rgb(t::MUTED))
                                .child(if voice { "\u{266b}" } else { "#" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(rgb(if connected {
                                    t::SUCCESS
                                } else if selected {
                                    t::ACCENT_LIGHT
                                } else if unread > 0 {
                                    t::TEXT
                                } else {
                                    t::MUTED
                                }))
                                .child(c.name.clone()),
                        )
                        .children((unread > 0).then(|| {
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .min_w(px(16.0))
                                .h(px(16.0))
                                .px_1()
                                .rounded_full()
                                .bg(rgb(t::UNREAD))
                                .child(
                                    div()
                                        .text_size(px(9.0))
                                        .text_color(rgb(t::ON_UNREAD))
                                        .child(unread.to_string()),
                                )
                        }))
                })),
        )
        .children(bar)
}

/// Shown only while in a voice channel, under the channel list. Mute, deafen
/// and leave, with the state coming from Shared rather than from the buttons so
/// the server refusing to record unmuted is visible.
fn voice_bar(view: &Shared, cx: &mut Context<Client>) -> Option<gpui::AnyElement> {
    let channel = view.in_voice.clone()?;
    let name = view
        .channels
        .iter()
        .find(|c| c.id == channel)
        .map(|c| c.name.clone())
        .unwrap_or(channel);
    let (muted, deafened) = (view.muted, view.deafened);

    let pill = |label: &'static str, on: bool, id: &'static str| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px_2()
            .h(px(22.0))
            .rounded(px(t::RADIUS_SM))
            .bg(if on { rgba(0xf8717133) } else { rgba(0xffffff11) })
            .cursor_pointer()
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(rgb(if on { t::DANGER } else { t::TEXT }))
                    .child(label),
            )
    };

    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(rgb(t::SUCCESS)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(t::TEXT))
                            .child(name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(pill("Mute", muted, "mute").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this: &mut Client, _, _, cx: &mut Context<Client>| {
                            this.set_muted(!muted);
                            cx.notify();
                        }),
                    ))
                    .child(pill("Deafen", deafened, "deafen").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this: &mut Client, _, _, cx: &mut Context<Client>| {
                            this.set_deafened(!deafened);
                            cx.notify();
                        }),
                    ))
                    .child(pill("Leave", false, "leave").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this: &mut Client, _, _, cx: &mut Context<Client>| {
                            this.leave_voice();
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element(),
    )
}

fn messages_pane(
    view: &Shared,
    composer: &gpui::Entity<composer::Composer>,
    scroll: &gpui::UniformListScrollHandle,
    cx: &mut Context<Client>,
) -> impl IntoElement {
    let title = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref())
        .map(|c| format!("# {}", c.name))
        .unwrap_or_else(|| "Pick a channel".to_string());
    let count = view.messages.len();
    let empty = count == 0;

    div()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .bg(rgb(t::BG))
        .child(
            div()
                .flex()
                .items_center()
                .px_4()
                .h(px(48.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(t::TEXT))
                        .child(title),
                ),
        )
        .child(if !view.exhausted && !empty {
            div()
                .id("older")
                .flex()
                .items_center()
                .justify_center()
                .h(px(28.0))
                .cursor_pointer()
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(t::ACCENT))
                        .child(if view.loading_older {
                            "Loading…"
                        } else {
                            "Load older messages"
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.load_older();
                        cx.notify();
                    }),
                )
                .into_any_element()
        } else {
            div().h(px(0.0)).into_any_element()
        })
        .child(if empty {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(t::MUTED))
                        .child("Nothing here yet"),
                )
                .into_any_element()
        } else {
            uniform_list(
                "messages",
                count,
                cx.processor(|this, range: Range<usize>, _w, _cx| {
                    let msgs = this.shared.lock().expect("ui state").messages.clone();
                    range
                        .filter_map(|ix| msgs.get(ix).cloned().map(|m| (ix, m)))
                        .map(|(ix, m)| {
                            let system = m.is_system;
                            // A run by one person collapses into one header.
                            let grouped = ix
                                .checked_sub(1)
                                .and_then(|p| msgs.get(p))
                                .is_some_and(|prev| m.groups_with(prev));
                            let row = div()
                                .id(ix)
                                .flex()
                                .flex_col()
                                .justify_center()
                                .px_4()
                                .h(px(if grouped { GROUPED_H } else { MESSAGE_H }));
                            if grouped {
                                return row.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(t::TEXT))
                                        .child(m.body().to_string()),
                                );
                            }
                            let reactions = m.reactions().to_vec();
                            let edited = m.was_edited();
                            row.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(rgb(if system {
                                                t::MUTED
                                            } else {
                                                t::ACCENT_LIGHT
                                            }))
                                            .child(if system {
                                                "system".to_string()
                                            } else {
                                                m.who().to_string()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.0))
                                            .text_color(rgb(t::MUTED))
                                            .child(clock(&m)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(rgb(if system { t::MUTED } else { t::TEXT }))
                                            .child(m.body().to_string()),
                                    )
                                    .children(edited.then(|| {
                                        div()
                                            .text_size(px(9.0))
                                            .text_color(rgb(t::MUTED))
                                            .child("edited")
                                    })),
                            )
                            .children(reaction_row(&reactions))
                        })
                        .collect()
                }),
            )
            .track_scroll(scroll)
            .flex_1()
            .into_any_element()
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(rgb(t::BORDER))
                .child(composer.clone())
                // Reserves its line always, so the composer does not jump when
                // somebody starts typing.
                .child(
                    div()
                        .h(px(13.0))
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED))
                        .child(view.typing_line().unwrap_or_default()),
                ),
        )
}

#[derive(Clone, Copy, PartialEq)]
enum VoiceState {
    /// No real engine: the feeder is driving the halos.
    Synthetic,
    /// The engine is running and the pipe is open, but no address has answered.
    Spawned,
    /// A route answered, so the levels on screen are somebody's microphone.
    Flowing,
}

fn members_pane(view: &Shared, voice_state: VoiceState, cx: &mut Context<Client>) -> impl IntoElement {
    let count = view.members.len();
    div()
        .flex()
        .flex_col()
        .w(px(200.0))
        .h_full()
        .bg(rgb(t::SURFACE))
        .border_l_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .px_3()
                .h(px(48.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(t::MUTED))
                        .child(format!("{count} member{}", if count == 1 { "" } else { "s" })),
                )
                // Three states, not two. The engine being spawned is not the
                // same as audio flowing, and calling it live before a route
                // answers would mislead exactly like the synthetic halos did.
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(rgb(match voice_state {
                            VoiceState::Flowing => t::SUCCESS,
                            VoiceState::Spawned => t::SECONDARY,
                            VoiceState::Synthetic => t::WARNING,
                        }))
                        .child(match voice_state {
                            VoiceState::Flowing => "voice engine live",
                            VoiceState::Spawned => "voice engine idle, no route",
                            VoiceState::Synthetic => "halos simulated",
                        }),
                ),
        )
        .child(
            uniform_list(
                "members",
                count,
                cx.processor(|this, range: Range<usize>, _w, _cx| {
                    let rows = this.shared.lock().expect("ui state").members.clone();
                    range
                        .filter_map(|ix| rows.get(ix).cloned().map(|m| (ix, m)))
                        .map(|(ix, m)| {
                            let halo = AVATAR + HALO_MAX * m.level;
                            let loud = m.level > 0.25;
                            div()
                                .id(ix)
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .h(px(ROW_H))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px(AVATAR + HALO_MAX))
                                        .h(px(AVATAR + HALO_MAX))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .w(px(halo))
                                                .h(px(halo))
                                                .rounded_full()
                                                .bg(if loud {
                                                    rgba(0x968ff84d)
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .w(px(AVATAR))
                                                        .h(px(AVATAR))
                                                        .rounded_full()
                                                        .bg(rgb(t::SURFACE_RAISED))
                                                        .border_2()
                                                        .border_color(rgb(t::tile_colour(&m.id)))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .text_color(rgb(t::tile_colour(
                                                                    &m.id,
                                                                )))
                                                                .child(t::initial(&m.name)),
                                                        ),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(rgb(if loud {
                                                    t::ACCENT_LIGHT
                                                } else {
                                                    t::TEXT
                                                }))
                                                .child(m.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded_full()
                                                        .bg(rgb(t::presence_colour(&m.presence))),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(rgb(t::MUTED))
                                                        .child(format!(
                                                            "{} · {}",
                                                            t::presence_label(&m.presence),
                                                            m.role
                                                        )),
                                                ),
                                        ),
                                )
                        })
                        .collect()
                }),
            )
            .flex_1(),
        )
        .child(
            div()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(t::BORDER))
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED))
                .child(format!(
                    "{} · {} permissions",
                    if view.role.is_empty() { "no role" } else { &view.role },
                    view.permissions
                )),
        )
}

impl Render for Client {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        self.tick();

        // Cloned so the lock is not held while the element tree is built.
        let view = self.shared.lock().expect("ui state").clone();

        // A live message scrolls to the end once. Opening a channel or loading
        // older messages does not, because neither bumps `appended`.
        if view.appended > self.scrolled_at {
            self.scrolled_at = view.appended;
            if let Some(last) = view.messages.len().checked_sub(1) {
                self.messages_scroll
                    .scroll_to_item(last, gpui::ScrollStrategy::Bottom);
            }
        }

        div()
            .flex()
            .size_full()
            .bg(rgb(t::BG))
            .font_family(t::FONT_BODY)
            .text_color(rgb(t::TEXT))
            .child(sidebar(&view, cx))
            .child(messages_pane(
                &view,
                &self.composer.clone(),
                &self.messages_scroll.clone(),
                cx,
            ))
            .child(members_pane(&view, self.voice_state(), cx))
    }
}

struct Args {
    host: String,
    secure: bool,
    nickname: String,
    secret: Option<String>,
    invite: Option<String>,
    activate: bool,
    /// Path to the real gryt-voice binary. Without it the halos run off the
    /// synthetic feeder, and the member pane says so.
    voice_exe: Option<String>,
    /// Join this voice channel as soon as the server says we are in, so the
    /// whole chain can be driven without a click.
    join_voice: Option<String>,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let host = it.next().ok_or(
        "usage: gryt-desktop <host[:port]> [--secure] [--nickname N] [--secret B64] [--invite CODE]",
    )?;
    let mut out =
        Args { host, secure: false, nickname: "Rust client".into(), secret: None, invite: None, activate: false, voice_exe: None, join_voice: None };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--focus" => out.activate = true,
            "--voice" => out.voice_exe = Some(it.next().ok_or("--voice wants a path")?),
            "--join-voice" => out.join_voice = Some(it.next().ok_or("--join-voice wants a channel id")?),
            "--nickname" => out.nickname = it.next().ok_or("--nickname wants a value")?,
            "--secret" => out.secret = Some(it.next().ok_or("--secret wants a value")?),
            "--invite" => out.invite = Some(it.next().ok_or("--invite wants a value")?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(out)
}

/// Turns a voice grant into a running session: connect to the SFU, join the
/// room, hand the engine its start line, then hold the signalling socket open
/// because the SFU sweeps a session whose signalling has gone.
fn spawn_voice_joiner(
    mut grants: tokio::sync::mpsc::UnboundedReceiver<gryt_core::protocol::VoiceGrant>,
    engine: std::sync::mpsc::Sender<String>,
    shared: Arc<Mutex<Shared>>,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            while let Some(grant) = grants.recv().await {
                match gryt_core::sfu::join(&grant).await {
                    Ok((udp, link)) => {
                        let line = udp.start_line(gryt_core::sfu::PERIOD_FRAMES);
                        println!(
                            "engine   session {} to {}",
                            udp.session,
                            udp.addrs.join(", ")
                        );
                        shared.lock().expect("ui state").status =
                            format!("voice on {}", udp.addrs.join(", "));
                        let _ = engine.send(line);
                        let _ = engine.send("sending 1".into());
                        // Holds the socket until it closes, then loops for the
                        // next grant rather than ending the thread.
                        link.keep_alive().await;
                        shared.lock().expect("ui state").status = "voice signalling closed".into();
                    }
                    Err(e) => {
                        let mut st = shared.lock().expect("ui state");
                        st.status = e.to_string();
                    }
                }
            }
        });
    });
}

/// The session runs on its own thread with its own current-thread runtime and
/// talks to the window through the mutex, so GPUI's loop stays synchronous.
fn spawn_session(
    args: &Args,
    shared: Arc<Mutex<Shared>>,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    voice_grants: Option<UnboundedSender<gryt_core::protocol::VoiceGrant>>,
    auto_voice: Option<String>,
    auto_tx: UnboundedSender<Command>,
) {
    let identity = match &args.secret {
        Some(s) => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(s)
                .expect("--secret is base64url");
            Identity::from_secret(&bytes, SELF_ISSUER).expect("--secret is a P-256 scalar")
        }
        None => Identity::generate(),
    };
    println!("subject  {}", identity.subject());
    if args.secret.is_none() {
        println!("secret   {}", b64url(&identity.secret_bytes()));
    }

    let (host, secure, nickname, invite) = (
        args.host.clone(),
        args.secure,
        args.nickname.clone(),
        args.invite.clone(),
    );
    shared.lock().expect("ui state").status = format!("connecting to {host}");

    let secret = identity.secret_bytes();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            // Tokens belong to one connection, so a reconnect is a fresh
            // session on the same key. Backoff caps at 30s: a server that is
            // down stays down, and hammering it does not help.
            let mut backoff = 1u64;
            loop {
            let identity = Identity::from_secret(&secret, SELF_ISSUER).expect("our own key");
            let mut session = Session::new(identity, &nickname);
            if let Some(code) = invite.clone() {
                session = session.with_invite(code);
            }
            {
                let mut st = shared.lock().expect("ui state");
                st.failed = false;
                st.latency_ms = None;
            }
            let shared = shared.clone();
            let voice_grants = voice_grants.clone();
            let auto_voice = auto_voice.clone();
            let auto_tx = auto_tx.clone();
            let result =
                transport::run(&host, secure, &mut session, &mut commands, |s, event| {
                    let mut st = shared.lock().expect("ui state");
                    match event {
                        Event::Ready => {
                            if let Some(info) = s.info() {
                                st.server = info.name.clone();
                                st.server_id = info.server_id.clone();
                                st.role = info.role.clone();
                                st.permissions = info.permissions.len();
                            }
                            st.subject = s.subject().to_string();
                            if let Some(ch) = &auto_voice {
                                let _ = auto_tx.send(Command::JoinVoice(ch.clone()));
                                let _ = auto_tx.send(Command::VoiceJoined(true));
                            }
                            st.status = "joined".into();
                        }
                        Event::Channels(cs) => {
                            st.channels = cs
                                .into_iter()
                                .map(|c| ChannelRow { id: c.id, name: c.name, kind: c.kind })
                                .collect();
                        }
                        Event::Members(ms) => {
                            st.members = ms
                                .into_iter()
                                .map(|m| Row {
                                    id: m.server_user_id,
                                    name: m.nickname,
                                    role: m.role,
                                    presence: m.status,
                                    level: 0.0,
                                    target: 0.0,
                                })
                                .collect();
                        }
                        Event::History(ms) => {
                            if st.loading_older {
                                st.exhausted = ms.len() < PAGE as usize;
                                st.loading_older = false;
                                let mut older = ms;
                                older.extend(st.messages.drain(..));
                                st.messages = older;
                            } else {
                                st.exhausted = ms.len() < PAGE as usize;
                                st.messages = ms;
                            }
                        }
                        Event::Message(m) => {
                            if st.open.as_deref() == Some(m.conversation_id.as_str()) {
                                st.messages.push(m);
                                st.appended += 1;
                            } else {
                                *st.unread.entry(m.conversation_id).or_insert(0) += 1;
                            }
                        }
                        Event::Refused(why) => {
                            st.status = format!("refused: {why}");
                            st.failed = true;
                        }
                        Event::Edited(m) => {
                            if let Some(slot) = st
                                .messages
                                .iter_mut()
                                .find(|old| old.message_id == m.message_id)
                            {
                                *slot = m;
                            }
                        }
                        Event::Deleted(d) => {
                            st.messages.retain(|m| m.message_id != d.message_id);
                        }
                        Event::VoiceLeft(why) => {
                            st.in_voice = None;
                            st.status = format!("out of voice: {why}");
                        }
                        Event::VoiceGranted(g) => {
                            st.status = format!("voice seat in {}", g.room_id);
                            if let Some(tx) = voice_grants.as_ref() {
                                let _ = tx.send(g);
                            }
                        }
                        Event::Typing(who, typing) => {
                            // Only for the channel on screen; the server tells
                            // us about every one.
                            if st.open.as_deref() == Some(who.conversation_id.as_str()) {
                                st.typing.retain(|(id, _)| id != &who.server_user_id);
                                if typing {
                                    st.typing.push((who.server_user_id, who.nickname));
                                }
                            }
                        }
                        Event::Latency(ms) => st.latency_ms = Some(ms),
                        Event::Stale => {
                            st.status = "the server does not recognise this session".into();
                            st.failed = true;
                        }
                        Event::Undecodable(what) => st.status = format!("unread: {what}"),
                    }
                    true
                })
                .await;
            match result {
                // on_event returned false, which only this client decides.
                Ok(()) => return,
                Err(e) => {
                    {
                        let mut st = shared.lock().expect("ui state");
                        st.status = format!("{e} — retrying in {backoff}s");
                        st.failed = true;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
                    backoff = (backoff * 2).min(30);
                }
            }
            }
        });
    });
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let shared = Arc::new(Mutex::new(Shared {
        status: "starting".into(),
        ..Default::default()
    }));
    let (tx, rx) = unbounded_channel();
    let activate = args.activate;

    // The real engine if a path was given and it starts, the feeder otherwise.
    // Falling back silently would be worse than saying which one is running.
    let (engine, real_voice) = match &args.voice_exe {
        Some(path) => match voice::Engine::spawn(path) {
            Ok(engine) => {
                println!("voice    {path}");
                (engine, true)
            }
            Err(e) => {
                eprintln!("voice    {path} would not start: {e} — falling back to synthetic");
                (voice::Engine::synthetic(12), false)
            }
        },
        None => (voice::Engine::synthetic(12), false),
    };

    // Voice grants go to their own task, which joins the SFU and hands the
    // engine its start line. Only wired when there is a real engine to start.
    let (grant_tx, grant_rx) = unbounded_channel();
    let voice_grants = real_voice.then(|| grant_tx.clone());
    spawn_session(&args, shared.clone(), rx, voice_grants, args.join_voice.clone(), tx.clone());
    if real_voice {
        spawn_voice_joiner(grant_rx, engine.commands(), shared.clone());
    }

    application().run(move |cx: &mut App| {
        composer::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1020.0), px(680.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                let composer = cx.new(|cx| {
                    composer::Composer::new(cx, shared.clone(), tx.clone())
                });
                let handle = composer.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
                cx.new(|_cx| Client {
                    shared: shared.clone(),
                    commands: tx.clone(),
                    engine,
                    real_voice,
                    routed: false,
                    messages_scroll: gpui::UniformListScrollHandle::new(),
                    scrolled_at: 0,
                    composer,
                })
            },
        )
        .unwrap();
        // Only steal focus when asked. A window that activates itself while
        // somebody is in a game is worse than one they have to click.
        if activate {
            cx.activate(true);
        }
    });
}
