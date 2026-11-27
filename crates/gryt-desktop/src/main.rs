//! The POC desktop client: a GPUI window on a real Gryt server, in Gryt's own
//! palette.
//!
//!   gryt-desktop 127.0.0.1:5099 --nickname Sivert --secret <b64>
//!   gryt-desktop chat.example.com --secure --invite <code>
//!
//! Channels, members, presence and message history are the server's. Voice is
//! not wired, so the speaking halos run off voice.rs's synthetic feeder at its
//! real 20Hz. There is no composer yet: this reads.

// `debug.rs` builds the whole shared state as one `json!` literal, and the
// default 128 steps ran out as the state grew.
#![recursion_limit = "512"]

mod call_bubbles;
mod call_motion;
mod fade;
mod reduced_motion;
mod panel_motion;
mod reveal;
#[allow(dead_code)]
mod addon_host;
mod addons;
mod guest_claim;
mod mls_desktop;
mod sealed_files;
mod embedded_server;
mod create_server;
mod my_servers;
mod google_fonts;
mod lightbox;
mod linked_devices;
mod history_asks;
mod compare_codes;
mod seed_store;
#[cfg_attr(target_os = "macos", path = "h264_mac.rs")]
#[cfg(any(windows, target_os = "macos"))]
mod h264;
mod frame_timing;
#[cfg_attr(target_os = "macos", path = "video_presenter_mac.rs")]
#[cfg_attr(not(any(windows, target_os = "macos")), path = "video_presenter_off.rs")]
mod video_presenter;
mod video_receive;
#[cfg_attr(target_os = "macos", path = "video_send_mac.rs")]
#[cfg_attr(not(any(windows, target_os = "macos")), path = "video_send_off.rs")]
mod video_send;
#[cfg(windows)]
mod amf;
#[cfg(windows)]
mod screen_capture;
#[cfg(any(windows, target_os = "macos"))]
#[cfg_attr(target_os = "macos", path = "capture_sources_mac.rs")]
mod capture_sources;
#[cfg_attr(not(any(windows, target_os = "macos")), path = "share_ui_off.rs")]
mod share_ui;
mod banner;
mod search_panel;
mod connected_user;
mod side_fold;
mod sounds;
mod sound_settings;
#[cfg(target_os = "macos")]
mod app_menu;
mod press_scale;
mod os_notify;
mod channel_motion;
#[cfg(target_os = "macos")]
mod locale_mac;
mod card_presets;
mod appearance;
mod owl_designer;
mod links;
mod login_item;
mod eyedropper;
mod tray;
mod global_hotkeys;
mod global_store;
mod watched_programs;
mod ptt_modal;

/// Whether the engine should be sending, for the joiner thread, which starts each call.
static SEND_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static CLOSE_HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FONTS_KNOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
mod theme_library;
mod theme_import;
mod theme_editor;
mod addons_page;
mod call_devices;
mod card_page;
mod tile_picker;
mod server_menu;
mod plus_menu;
mod attach_upload;
#[cfg(target_os = "macos")]
mod avplayer;
#[cfg(target_os = "macos")]
mod media_player;
mod account_menu;
mod local_store;
mod prefs;
mod user_store_file;
mod debug_overlay;
mod avatar_change;
mod avatar_store;
mod pins_store;
mod rail_menu;
mod list_menu;
mod smiley_prefs;
mod developer;
mod profile;
mod display;
mod message_style;
mod notify_prefs;
mod user_menu;
mod confirm_dialog;
mod crash;
mod titlebar;
mod call_capsule;
mod call_popout;
mod video_popout;
#[cfg(target_os = "macos")]
mod camera_ui;
#[cfg(target_os = "macos")]
mod camera_settings;
mod recovery_key;
#[cfg(target_os = "macos")]
mod updater;
#[cfg(target_os = "macos")]
mod updates_page;
mod account;
mod account_key;
#[cfg(target_os = "macos")]
#[path = "face_mac.rs"]
mod face;
#[cfg(target_os = "macos")]
#[path = "camera_mac.rs"]
mod camera;
mod bots;
mod bug_report;
mod chat;
mod chat_motion;
mod composer;
mod icons;
mod invites;
mod incoming_call;
mod ui;
mod voice_grip;
mod voice_layout;
mod voice_view;
mod webhooks;
mod user_replace;
mod templates;
mod create_channel;
mod custom_emoji;
mod emoji_list;
mod emoji_upload;
mod emote_import;
mod embeds;
mod debug;
mod dm_feeds;
mod cloud_away;
mod cloud_usage;
mod discord_bridge;
mod discord_link;
mod discord_setup;
mod discord_import;
mod discord_job;
mod discord_members;
mod hidden_dms;
mod dm_info;
mod dm_list;
mod drag_list;
mod dm_space;
mod filtered_contacts;
mod device_switch;
mod doctor;
mod emoji;
mod format_bar;
mod forum;
mod friend_button;
mod dm_privacy;
mod friends;
mod group_dialog;
mod group_face;
mod forum_tags;
mod identity_prompts;
mod pairing;
mod picture_crop;
mod pairing_run;
mod linking;
mod first_run;
mod audio_settings;
mod member_card;
mod probe;
mod tour;
mod terms;
mod whats_new;
mod service_banner;
mod add_server;
mod invite_accept;
mod discovery;
mod user_settings;
mod hotkeys;
mod images;
mod notices;
mod states;
mod poll_dialog;
mod previews;
mod scope_picker;
mod server_notice;
mod plan_mode;
mod server_home;
mod storage_files;
mod storage_full;
mod storage_tab;
mod server_overview;
mod server_plugins;
mod role_editor;
mod report_user;
mod away;
mod call_stats;
mod last_channels;
mod last_view;
mod rail_order;
mod reactions;
mod reports;
mod screen_share_settings;
mod latency_panel;
mod select;
mod server_confirm;
mod sidebar_drag;
mod role_grid;
mod server_roles;
mod server_settings;
mod sidebar_edit;
mod sidebar_menu;
mod skeletons;
mod markdown;
mod messages_home;
mod moderation;
mod mobile_sheet;
mod new_message;
mod mention_bar;
mod owls;
mod panels;
mod theme;
mod thread_panel;
mod toasts;
mod audio_devices;
mod voice;

use std::sync::{Arc, Mutex};

use gpui::{
    div, prelude::*, px, size, App, Bounds, Context, ListAlignment,
    ListState, MouseButton, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use crate::theme::{rgb, rgba};
use gpui_platform::application;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::protocol::Message;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport;
use theme as t;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

/// Bumped by whatever changes the window from off the UI thread: a session
/// event, a debug request, an engine report, a text edit. The frame loop
/// redraws when it moves.
pub static WAKE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static SHOWN_HOST: Mutex<String> = Mutex::new(String::new());

/// The server on screen, which a message there doesn't sound for while the window has focus.
pub(crate) fn shown_host() -> String {
    SHOWN_HOST.lock().expect("shown host").clone()
}

/// The server an update's restart comes back to, picked up on the first frame.
#[cfg(target_os = "macos")]
static RESUME_HOST: Mutex<Option<String>> = Mutex::new(None);

pub fn wake() {
    WAKE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Every frame drawn, for the debug socket to measure the frame rate by.
pub static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// `animate <ms>` on the debug socket: keeps the window animating until then.
pub static ANIMATE_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// `JUMP_MARK_MS`: how long a jumped-to message keeps its outline.
const JUMP_MARK_MS: i64 = 5_000;
/// `useJumpToMessage`: 1,000 messages at 50 a page, paced under chat:fetch's 15 in 10 s.
const JUMP_MAX_PAGES: u32 = 20;
const JUMP_PAGE_GAP_MS: i64 = 750;
const JUMP_TOAST: &str = "jump-to-message";
/// `OPEN_TIMEOUT_MS`: an older server may not answer `around` at all.
const JUMP_OPEN_TIMEOUT_MS: i64 = 8_000;
const JUMP_NOT_FOUND: &str = "Couldn\u{2019}t find that message in this conversation\u{2019}s history.";

/// Epoch milliseconds. A signed file URL carries its own expiry, so this is
/// what decides which five-minute step it is signed for.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

gpui::actions!(
    gryt,
    [
        ChannelUp,
        ChannelDown,
        ServerNext,
        ServerPrev,
        ToggleMute,
        ToggleDeafen,
        Disconnect,
        FocusSearch,
        GripWider,
        GripNarrower,
    ]
);

/// Registered once at startup, alongside the composer's own. Alt rather than
/// ctrl: ctrl-up is the composer's business, and alt is free in a text field.
pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    app_menu::bind_keys(cx);
    cx.bind_keys([
        gpui::KeyBinding::new("alt-up", ChannelUp, None),
        gpui::KeyBinding::new("alt-down", ChannelDown, None),
        gpui::KeyBinding::new("ctrl-tab", ServerNext, None),
        gpui::KeyBinding::new("ctrl-shift-tab", ServerPrev, None),
        // `onKeyDown` on the grip there, which is focusable. Nothing in this
        // window takes keyboard focus yet, so these are window-wide with alt
        // on them, out of the way of the composer.
        gpui::KeyBinding::new("alt-right", GripWider, None),
        gpui::KeyBinding::new("alt-left", GripNarrower, None),
        gpui::KeyBinding::new("ctrl-f", FocusSearch, None),
    ]);
}

/// `SIDEBAR_WIDTH_PX` in `useServerViewLayout.ts`. The members column uses
/// the same number.
const SIDEBAR_WIDTH: f32 = 200.0;

const ROW_H: f32 = 52.0;
const PAGE: u32 = 50;

/// Local wall-clock, which is what a chat line wants. The offset is the OS's,
/// so this is a dependency rather than arithmetic: a tz database is not ours.
fn clock(m: &Message) -> String {
    m.created_at_ms().map(|ms| message_time(ms, now_ms())).unwrap_or_default()
}

fn local(ms: i64) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::from_timestamp_millis(ms).map(chrono::DateTime::<chrono::Local>::from)
}

/// `toLocaleTimeString(undefined, …)` and its date siblings: the user's language on macOS, as Chrome
/// resolves it there; en-US elsewhere, which is what the Windows Gryt this is compared with renders.
fn locale_date(ms: i64, d: &chrono::DateTime<chrono::Local>, skeleton: &'static str, en_us: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        let _ = (d, en_us);
        locale_mac::format(ms, skeleton)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ms, skeleton);
        d.format(en_us).to_string()
    }
}

/// `toLocaleTimeString` with a two-digit hour and minute, for a compact chat row.
/// A date or time in the user's language, by ICU skeleton, with the en-US shape off macOS.
pub fn locale_skeleton(ms: i64, skeleton: &'static str, en_us: &str) -> String {
    local(ms).map(|d| locale_date(ms, &d, skeleton, en_us)).unwrap_or_default()
}

pub fn compact_clock(ms: i64) -> String {
    local(ms).map(|d| locale_date(ms, &d, "jjmm", "%I:%M %p")).unwrap_or_default()
}

/// `formatMessageTime`: the time today, "Yesterday at" the time, "N days ago" under a week,
/// then the date.
pub fn message_time(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    let time = locale_date(ms, &d, "jmm", "%-I:%M %p");
    if d.date_naive() == n.date_naive() {
        return time;
    }
    if n.date_naive().pred_opt() == Some(d.date_naive()) {
        return format!("Yesterday at {time}");
    }
    let days = (now - ms).div_euclid(86_400_000);
    if days < 7 {
        return format!("{days} day{} ago", if days != 1 { "s" } else { "" });
    }
    locale_date(ms, &d, "yMMMd", "%b %-d, %Y")
}

/// `muteLiftsAt`, in en-US: the time alone today, the date in front otherwise.
pub fn mute_lifts_at(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    let time = d.format("%-I:%M %p").to_string();
    if d.date_naive() == n.date_naive() {
        time
    } else {
        format!("{}, {time}", d.format("%b %-d"))
    }
}

/// A redraw once a mute lifts, as Gryt's `scheduleLift` timer does.
fn redraw_at(at: Option<f64>) {
    let Some(at) = at else { return };
    let wait = (at - now_ms() as f64).max(0.0) as u64;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        wake();
    });
}

/// `formatDateSeparator`: "Today", "Yesterday", or the whole date.
/// `toLocaleDateString(undefined, { year, month: "short", day })`.
pub fn short_month_date(ms: i64) -> String {
    local(ms).map(|d| locale_date(ms, &d, "yMMMd", "%b %-d, %Y")).unwrap_or_default()
}

pub fn day_label(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    if d.date_naive() == n.date_naive() {
        "Today".into()
    } else if n.date_naive().pred_opt() == Some(d.date_naive()) {
        "Yesterday".into()
    } else {
        locale_date(ms, &d, "yMMMMEEEEd", "%A, %B %-d, %Y")
    }
}

/// The local calendar day, which is what starts a new `DateSeparator`.
pub fn local_day(ms: i64) -> Option<chrono::NaiveDate> {
    local(ms).map(|d| d.date_naive())
}

/// `defaultTimestamp`: a date and a time, which is what a webhook card's
/// footer shows rather than the bare clock a chat line does.
pub fn clock_at(ms: i64) -> String {
    at(ms, "%-d %b %Y, %H:%M")
}

/// The same formatter `clock_at` uses, for a caller that wants its own shape.
pub fn at_format(ms: i64, format: &str) -> String {
    at(ms, format)
}

fn at(ms: i64, format: &str) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|utc| {
            chrono::DateTime::<chrono::Local>::from(utc)
                .format(format)
                .to_string()
        })
        .unwrap_or_default()
}

/// What a finished `/api/webhooks` call does to the list.
#[derive(Clone)]
pub enum Hook {
    Listed,
    Created,
    Saved(String),
    Deleted(String),
}

/// Gryt's `gryt.signedOutServers`. In memory until the port stores anything, so
/// it outlasts a reconnect but not a restart.
static SIGNED_OUT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn signed_out_store(change: impl FnOnce(Option<&str>) -> Option<String>) {
    let mut stored = SIGNED_OUT.lock().expect("signed-out record");
    if let Some(next) = change(stored.as_deref()) {
        *stored = Some(next);
    }
}

/// `useChat`'s open effect. The list on screen goes back to the cache, the next channel's
/// comes out of it, and `shouldFetchHistory` says whether to ask the server. True to fetch.
fn switch_open(st: &mut Shared, next: Option<String>) -> bool {
    if let Some(old) = st.open.take() {
        let shown = std::mem::take(&mut st.messages);
        let list = st.present.take().map_or(shown, |(run, _)| run);
        st.cache.insert(old, list);
    }
    st.loading_newer = false;
    st.opening_at = None;
    let cached = next.as_ref().and_then(|id| st.cache.remove(id));
    let has_cache = cached.is_some();
    st.messages = cached.unwrap_or_default();
    st.open = next.clone();
    let Some(id) = next else { return false };
    last_channels::set(&st.host, &id);
    let now = now_ms() as f64;
    let fetch = gryt_core::message_cache::should_fetch_history(&id, true, has_cache, st.cache_meta.get(&id), now);
    if fetch {
        st.cache_meta.entry(id).or_default().last_fetched_at_ms = Some(now);
    }
    fetch
}

/// `useHistoryWindow`'s `chat:history`: an `around` page opens a window at the message, and
/// `after` pages walk it down until it meets the present and joins the channel's run.
fn window_page(st: &mut Shared, page: &[Message], of: &gryt_core::protocol::PageOf) {
    let merge = |a: &[Message], b: &[Message], gone: &std::collections::HashSet<String>| gryt_core::message_merge::merge_messages(a, b, gone, &|_| false);
    if let Some(around) = &of.around {
        if st.opening_at.as_ref().is_none_or(|(id, _)| id != around) {
            return;
        }
        st.opening_at = None;
        if !of.anchor_found {
            st.pending_jump = None;
            toasts::push(st, toasts::line(JUMP_TOAST, "That message isn\u{2019}t there any more.", toasts::Tone::Bad, now_ms()));
            return;
        }
        let (run, exhausted) = st.present.take().unwrap_or_else(|| (std::mem::take(&mut st.messages), st.exhausted));
        if of.has_newer {
            st.present = Some((run, exhausted));
            st.messages = merge(&[], page, &st.deleted_ids);
            st.exhausted = !of.has_more.unwrap_or(true);
        } else {
            st.messages = merge(&run, page, &st.deleted_ids);
            st.exhausted = exhausted;
        }
        st.loading_older = false;
        st.loading_newer = false;
        return;
    }
    if st.present.is_none() {
        return;
    }
    st.loading_newer = false;
    st.messages = merge(&st.messages, page, &st.deleted_ids);
    if !of.has_newer {
        let (run, _) = st.present.take().expect("window open");
        st.messages = merge(&run, &st.messages, &st.deleted_ids);
    }
}

/// `returnToPresent`: an open window gives way to the channel's own run. Sending does it too.
pub(crate) fn leave_window(st: &mut Shared) {
    if let Some((run, exhausted)) = st.present.take() {
        st.messages = run;
        st.exhausted = exhausted;
        st.loading_older = false;
        st.loading_newer = false;
        st.revision += 1;
        st.to_present = true;
    }
}

/// Every list a message can be in: the open channel's and each cached one.
fn message_lists(st: &mut Shared) -> impl Iterator<Item = &mut Vec<Message>> {
    std::iter::once(&mut st.messages).chain(st.present.as_mut().map(|p| &mut p.0)).chain(st.cache.values_mut())
}

/// `server_voice_disconnect` raised on this server, for `tick_hang_ups` to finish.
fn hang_up(st: &mut Shared, reason: &str) {
    st.voice_state = gryt_core::voice_lifecycle::Connection::Disconnected;
    // Kicks come with `voice:channel:joined` false behind them, often in one frame.
    let had_call = st.in_voice.take().is_some() || st.hung_up == Some(true);
    st.hung_up = Some(had_call);
    st.status = format!("out of voice: {reason}");
}

/// A REST answer is the thing itself, so the list is patched in place
/// rather than asked for again. A failed call toasts and changes nothing.
fn apply_webhook_answer(st: &mut Shared, then: Hook, answer: Option<serde_json::Value>) {
    use gryt_core::webhooks as wh;
    let failed = |st: &mut Shared, text: &str| {
        toasts::push(st, toasts::line("webhooks", text, toasts::Tone::Bad, now_ms()));
    };
    match (then, answer) {
        (Hook::Listed, Some(body)) => {
            st.webhooks = serde_json::from_value::<wh::List>(body).unwrap_or_default().items;
            st.webhooks_loading = false;
        }
        (Hook::Listed, None) => {
            st.webhooks_loading = false;
            failed(st, wh::LOAD_FAILED);
        }
        (Hook::Created, Some(body)) => match serde_json::from_value::<wh::Webhook>(body) {
            Ok(created) => {
                // On the front: `[created, ...prev]`.
                st.webhooks.insert(0, created);
                toasts::push(st, toasts::line("webhooks", wh::CREATED, toasts::Tone::Good, now_ms()));
            }
            Err(_) => failed(st, wh::CREATE_FAILED),
        },
        (Hook::Created, None) => failed(st, wh::CREATE_FAILED),
        (Hook::Saved(id), Some(body)) => {
            if let Some(slot) = st.webhooks.iter_mut().find(|w| w.webhook_id == id) {
                let old = serde_json::to_value(&*slot).unwrap_or_default();
                if let Ok(merged) = serde_json::from_value(wh::merge(&old, &body)) {
                    *slot = merged;
                }
            }
        }
        (Hook::Saved(_), None) => failed(st, wh::SAVE_FAILED),
        (Hook::Deleted(id), Some(_)) => {
            st.webhooks.retain(|w| w.webhook_id != id);
            st.webhook_names.remove(&id);
            toasts::push(st, toasts::line("webhooks", wh::DELETED, toasts::Tone::Good, now_ms()));
        }
        (Hook::Deleted(_), None) => failed(st, wh::DELETE_FAILED),
    }
}

#[derive(Default, Clone)]
pub struct Shared {
    /// The MLS task for this server, which a DM send goes to. None without a seed.
    pub mls: Option<tokio::sync::mpsc::UnboundedSender<mls_desktop::Job>>,
    /// Each DM's lines from this device's archive, drawn like a channel's.
    pub dm_messages: std::collections::HashMap<String, Vec<Message>>,
    /// What MLS reported about each DM: messages that didn't open, or a group this device lost.
    pub dm_problems: std::collections::HashMap<String, gryt_core::mls_notice::Problems>,
    /// The server took this device out of MLS altogether.
    pub dm_device_removed: bool,
    /// The search panel in the DM view's side column, over this device's own copy.
    pub dm_search: bool,
    /// The member keys' last evaluation on this server, from the MLS task.
    pub key_states: std::collections::BTreeMap<String, gryt_core::member_keys::MemberKeyState>,
    /// This device's half of a comparison code here: its thumbprint and DM key.
    pub own_compare: Option<(String, String)>,
    pub compare: Option<compare_codes::Compare>,
    /// This server's DM archive is on disk and won't open, so it's left alone and DMs wait.
    pub dm_archive_failed: bool,
    pub clear_history_confirm: bool,
    /// Settings, Your devices: this server's MLS devices once asked for. `Err` is a failed load.
    pub own_devices: Option<Result<Vec<gryt_core::mls_driver::OwnDevice>, String>>,
    /// The device whose removal is being confirmed: its id and name.
    pub own_device_remove: Option<(String, Option<String>)>,
    /// The left list's pin and hover fold, channels and conversations alike.
    pub left_fold: side_fold::Fold,
    pub right_fold: side_fold::Fold,
    /// `memberListMode` came out `avatars`: the member list is a 40px strip of faces.
    pub member_faces: bool,
    /// The channel header's ⋯ menu.
    pub more_menu: bool,
    /// Where the connect loop is, for the rail's ring and dimming.
    pub link: gryt_core::server_ring::Link,
    /// Holds a drop back for 3 seconds before any of it shows.
    pub grace: gryt_core::reconnect_grace::ReconnectWatch,
    pub status: String,
    pub failed: bool,
    /// The refusal's own code and message, which is what decides between
    /// "you can't join this server" and "failed to load server".
    pub failure: Option<String>,
    pub failure_message: Option<String>,
    /// Every address this server advertises for voice, which is what the
    /// doctor checks one at a time.
    pub sfu_hosts: Vec<String>,
    pub doctor_open: bool,
    /// What "Try now" rings. The connect loop waits on this as well as on
    /// its backoff, so the button cuts the wait short rather than sitting
    /// there doing nothing.
    pub retry_now: Option<std::sync::Arc<tokio::sync::Notify>>,
    pub server: String,
    pub role: String,
    /// What this role may do here, as the server spells it. Needed by name
    /// rather than counted, because `manage_messages` decides whether pin and
    /// delete show on somebody else's message.
    pub permissions: Vec<String>,
    /// What this server is running, and whether we own it. Together they
    /// decide whether a security notice is ours to see.
    pub version: Option<String>,
    pub is_owner: bool,
    /// Notices dismissed on this server, by id. In memory only, where the
    /// web client keeps them in localStorage: this POC stores nothing.
    pub dismissed_notices: Vec<String>,
    /// Our own id on this server, read out of the access token. A message is
    /// ours when its sender matches.
    pub me: String,
    /// What the composer is answering, if anything.
    pub replying_to: Option<Message>,
    /// The message the composer is rewriting, by id.
    pub editing: Option<String>,
    pub pins: Vec<Message>,
    /// `.gryt-jump-mark`: the message a jump landed on, and when the outline goes.
    pub jump_mark: Option<(String, i64)>,
    /// A jump into a channel whose history hasn't arrived yet, as `pendingJump` waits for it.
    pub pending_jump: Option<String>,
    pub panel: Panel,
    pub search: search_panel::State,
    /// The one message showing an emoji picker.
    pub picking_for: Option<String>,
    /// A message whose hover state is held open from the debug socket, so a
    /// hover can be captured without taking over the mouse.
    pub hovering: Option<String>,
    /// Which category the emoji picker is showing.
    pub picker_group: usize,
    /// Messages somebody has expanded past the twenty-line fold.
    pub unfolded: std::collections::HashSet<String>,
    /// `BlurredWord`'s reveal, per message: which of its flagged words have
    /// been clicked open, by their order in the text.
    pub revealed: std::collections::HashMap<String, Vec<usize>>,
    /// The pictures the lightbox is showing and which one is in front: the
    /// file ids of the message that was clicked, in its own order.
    ///
    /// This is `lightboxStore` and `GlobalLightbox` in one: it lives beside
    /// the rest of the window state rather than under whatever opened it, and
    /// the element is the last child of the shell, so a hover card closing
    /// under it takes nothing with it.
    pub lightbox: Vec<String>,
    pub lightbox_at: usize,
    /// An open right-click menu: where the pointer was, the message it is
    /// about, and the picture under it if there was one.
    pub menu: Option<ContextMenu>,
    /// `wrapWithContextMenu`: the right-click menu on a sidebar row. Its own
    /// field rather than `menu`'s, because the two draw different items and a
    /// right-click in the sidebar must not reopen a message's menu.
    pub row_menu: Option<sidebar_menu::Open>,
    /// `ServerHeader`'s menu, under the server name.
    pub server_menu: bool,
    /// The composer's + menu.
    pub plus_menu: bool,
    /// The settings-and-account menu behind your avatar.
    pub account_menu: bool,
    /// The right-click menu on a server in the rail.
    pub rail_menu: Option<rail_menu::Open>,
    /// The channel list's own right-click, at the pointer.
    pub list_menu: Option<gpui::Point<gpui::Pixels>>,
    /// `UserContextMenu`, from a member row.
    pub user_menu: Option<user_menu::Open>,
    /// `userVolumes`: how loud each person is, 0 to 200, by member id.
    pub user_volumes: std::collections::HashMap<String, u32>,
    /// `useVersionStatus`, asked for each time Server settings opens.
    pub version_status: Option<gryt_core::protocol::VersionStatus>,
    /// `customOrder`: where a drag put each tile. Ids a drag has never
    /// touched are not in here; `voice_order::ordered` merges the two.
    pub tile_order: Vec<String>,
    /// The tile under the pointer right now, so the one left behind can be
    /// dimmed. Cleared in `render` off `has_active_drag`.
    pub dragging: Option<String>,
    /// `shared` itself, so a drag constructor that only gets `&mut App` can
    /// still write to it. Weak, because this lives inside what it points at
    /// and a strong one would be a cycle that never drops.
    pub drag_handle: std::sync::Weak<Mutex<Shared>>,
    /// `useCallBubbles`: what each person in the call just said, and who
    /// is typing in it.
    pub call_bubbles: gryt_core::call_bubbles::State,
    /// The bubble the pointer is on, which is what shows its action row.
    pub bubble_hover: Option<String>,
    /// Whether the capsule's card is open. A `PreviewCard` on hover there;
    /// a press here, because a hover card over the rail needs somewhere to
    /// go when the pointer leaves and GPUI has no portal.
    pub capsule_card: bool,
    /// `DeviceSwitchModal`: the server dropped this device from voice
    /// because the same account joined somewhere else.
    pub device_switch: Option<device_switch::Switch>,
    /// `IncomingCallCard`: the ring on screen, if there is one.
    pub ringing: Option<incoming_call::Ringing>,
    /// When this call came up, for the capsule's clock.
    pub call_since: Option<i64>,
    /// `voiceTileLayout`, which is `"bento"` out of the box.
    pub tile_layout: voice_view::TileLayout,
    pub two_person: voice_view::TwoPerson,
    /// The Messages column's search box.
    pub dm_query: String,
    /// Which of its two tabs is on.
    pub dm_friends_tab: bool,
    /// Whether the Hidden group is open. One answer for the device rather
    /// than one per server: it is a row in a list that spans every server.
    pub dm_hidden_expanded: bool,
    /// Which direct conversation is open, if any.
    pub dm_open: Option<String>,
    /// `dmPins`: conversations pinned to the top of this device's list.
    pub dm_pins: gryt_core::dm_rows::Pins,
    /// `pins={dmPins}`: a second `usePins`, for the open conversation's
    /// pinned messages. Not `pins`, which is the open channel's — the two
    /// panels are drawn at once and one list would clobber the other.
    pub dm_message_pins: Vec<Message>,
    /// `reencryptProgress`: how far the archive rewrite has got, or `None`
    /// while nothing is being rewritten.
    pub dm_reencrypt: Option<(usize, usize)>,
    /// `installContactGuard`: the second check on the contact settings
    /// (GRYT-1470), since a server can ignore the ones it was told. One per
    /// server, because the knowledge it judges on is per server.
    pub contact: gryt_core::contact_filter::Guard,
    /// `contactPrefs`, as this device holds them. The real client keeps them
    /// in localStorage and writes them to each server on connect; this POC
    /// stores nothing, so they start at the defaults.
    pub contact_prefs: gryt_core::contact_prefs::Stored,
    /// `useFilteredContacts`: what the guard held back, newest first. Device
    /// wide there, but every row names its host either way.
    pub filtered: Vec<gryt_core::contact_filter::Item>,
    /// Whether the Filtered strip is open. Closed until opened, and there is
    /// no strip at all while nothing has been held back.
    pub filtered_expanded: bool,
    /// `pendingFiltered`: a conversation admitted from the strip that the
    /// directory has not heard of yet, opened once the re-asked list lands.
    pub pending_filtered: Option<(String, String)>,
    /// `newMessageDialog.ts`: whether the + next to Messages is up. A store
    /// there rather than state, because a group made on another server moves
    /// the view underneath and the step after it has to survive.
    pub new_message_open: bool,
    /// `useReachable`: who the server says would take a direct message, while the dialog is open.
    pub reachable: Option<std::collections::BTreeSet<String>>,
    pub new_message_mode: gryt_core::new_message::Mode,
    pub new_message_query: String,
    /// Who is picked for a group, and the server it goes on — fixed by the
    /// first person picked.
    pub new_message_picked: Vec<String>,
    pub new_message_group_host: Option<String>,
    /// The host and person a `dm:open` is out for. A `dm:group:create` puts
    /// its host here with an empty id.
    pub new_message_waiting: Option<(String, String)>,
    /// What a create is waiting to recognise: the people picked and every
    /// conversation that server had already sent.
    pub new_message_before: Option<(Vec<String>, std::collections::BTreeSet<String>)>,
    /// When the wait gives up, in epoch milliseconds.
    pub new_message_deadline: Option<i64>,
    pub new_message_problem: Option<String>,
    /// `server:clients`: which voice channel each connection is in. The
    /// member list says somebody is in voice; only this says where.
    pub clients: Vec<gryt_core::protocol::PublicClient>,
    /// `server:clients` with voice presence held over a socket change, as the voice view draws it.
    pub roster: gryt_core::held_presence::Roster,
    /// `useVideoFraming`'s `framingByClient`, by server user id: where each camera's face sits.
    pub framing: std::collections::HashMap<String, (f64, f64)>,
    pub held_voice: gryt_core::held_presence::HeldPresence,
    /// A friend step waiting on its confirm dialog. Only outgoing's cancel
    /// has one today.
    pub friend_pending: Option<(String, String, gryt_core::friend_button::Step)>,
    /// `useOpenFriendRequest`: whose request the dialog is showing, opened
    /// from the toast rather than from a row.
    pub friend_request_open: Option<(String, String)>,
    /// `GroupDialog`: which group's settings are open.
    pub group_open: Option<String>,
    /// `server_settings_open`: whether the modal is up, and which tab it is
    /// showing. The tab is a request rather than an instruction.
    pub server_settings_open: bool,
    pub server_settings_tab: String,
    /// Which of the tab's pages, empty for its first.
    pub server_settings_page: String,
    /// `useServerPermissions().known`: whether this server sent a list at
    /// all. A server that predates permissions sends none, and that is not
    /// the same as an empty one.
    pub permissions_known: bool,
    /// `permission_catalogue`: empty from a server older than it.
    pub catalogue: Vec<String>,
    /// `server_info.avatar_max_bytes`, the biggest avatar file this server takes.
    pub avatar_max_bytes: Option<f64>,
    /// `server_info.upload_max_bytes`: `maxFileSize`, checked as a file is staged.
    pub upload_max_bytes: Option<f64>,
    /// `profile:error`'s message, shown under the card preview until the next Save.
    pub card_refusal: Option<String>,
    /// `server_info.video_profiles`: takes a video avatar.
    pub takes_video: bool,
    /// `server_info.discord_bridge`: the member list asks who's still on Discord.
    pub discord_bridge: bool,
    /// `discord_offer` and `discord_live` from `server_info`.
    pub discord_offer: bool,
    pub discord_live: bool,
    /// `DiscordLinkDialog`, and while its code is out.
    pub discord_link_open: bool,
    pub discord_link_busy: bool,
    /// `server_info.plan_mode` and its dates, and whether the owner opened "Your card was declined".
    pub plan_mode: Option<String>,
    pub plan_dates: gryt_core::plan_mode::Dates,
    pub plan_why: bool,
    /// `CloudWelcome`'s Copy invite turned to Copied.
    pub cloud_welcome_copied: bool,
    /// `ServerOverviewTab`'s form. The real one loads it from the server's
    /// `server:settings` reply; this port fills what the connection already
    /// knows and takes the rest from the debug socket.
    pub overview: Overview,
    /// `server:roles`: every member's roles, which is a different answer
    /// from the one role the member list carries.
    pub member_roles: std::collections::HashMap<String, Vec<String>>,
    /// `server:members:invites`, by server user id. None until the server answers.
    pub member_invites: Option<std::collections::HashMap<String, gryt_core::gallery::MemberInvite>>,
    /// `ServerRolesTab`'s search.
    pub roles_query: String,
    /// `ServerRoleEditorTab`: which role the right-hand panel is showing.
    pub role_editing: Option<String>,
    /// The role being made while `role_editing` is `NEW_ROLE`, held here until it has a name.
    pub role_new: Option<gryt_core::invites::Definition>,
    /// `ServerBansTab`. `loaded` is its own flag rather than an empty
    /// list, because "nobody is banned" and "the list has not come yet"
    /// are different lines.
    pub bans: Vec<gryt_core::protocol::Ban>,
    pub bans_loaded: bool,
    /// `ServerAuditTab`, which keeps no such flag: an empty list there
    /// reads as no entries while the first answer is still coming.
    pub audit: Vec<gryt_core::protocol::AuditEntry>,
    /// `ServerBotsTab`. None until the list arrives, which is its own
    /// loading line rather than an empty list.
    pub bots: Option<Vec<gryt_core::protocol::BotEntry>>,
    pub bot_policy: gryt_core::bots::Policy,
    /// What is still ticked, per registration. Seeded once from what the
    /// bot asked for, so a refresh does not put back what was unticked.
    pub bot_ticked:
        std::collections::HashMap<String, std::collections::BTreeSet<String>>,
    /// An emit is out and the buttons are dead until the list comes back.
    pub bots_busy: bool,
    /// The claim token, held on screen until it is dismissed. The server
    /// sends it once and never puts it in the list.
    pub bot_token: Option<(String, String)>,
    /// What the register form has typed in it.
    pub bot_name: String,
    /// `ReportsPanel`: the two queues, whether an answer is being waited
    /// for, why the queue isn't here when it isn't, and which confirmation
    /// is open.
    pub reports: Vec<gryt_core::reports::MessageReport>,
    pub user_reports: Vec<gryt_core::reports::UserReport>,
    pub reports_loading: bool,
    pub reports_error: Option<String>,
    pub report_confirm: Option<(String, gryt_core::reports::MessageAction)>,
    /// The Server identities page's Unblock or Forget, waiting on a yes.
    pub identity_confirm: Option<user_settings::IdentityConfirm>,
    /// `useBlocks`: who this account has blocked on this server.
    pub blocked: Vec<gryt_core::report_user::BlockedPerson>,
    /// `ReportUserDialog`, open, and the reports still waiting on an answer.
    pub report_user: Option<gryt_core::report_user::Draft>,
    pub report_waiting: gryt_core::report_user::Waiting,
    /// `ReportDialog`, and where it posts when a debug verb has said.
    pub bug_report: Option<bug_report::Form>,
    /// `useServerNotice`, every server's. Dismissals last until the app closes.
    pub server_notices: gryt_core::server_notice::Store,
    /// What `server:details` says this server runs, and whether the list is open.
    pub plugins: Vec<gryt_core::server_plugins::Announced>,
    pub plugins_open: bool,
    /// The Discord import: the dialog, the job the card shows, and the receipt.
    pub discord_dialog: Option<discord_import::Dialog>,
    pub discord_job: Option<gryt_core::discord_import::State>,
    /// The DM `discord_job` belongs to. Another DM shows its own.
    pub discord_owner: Option<String>,
    /// DMs where "Not now" was pressed on the offer to add your side, this run.
    pub discord_asked_dismissed: std::collections::HashSet<String>,
    pub discord_receipt: bool,
    /// The identity prompts: the guest-claim question, key resets and who has
    /// been answered, and the 24-words dialog (inner `Some` once the words show).
    pub claim_ask: Option<(String, Option<i64>)>,
    /// A claim answer closed this connection on purpose: join again rather than end.
    pub rejoin: bool,
    /// The voice engine's state, for the debug socket's `state`. The member
    /// list used to print it, which Gryt's doesn't.
    pub engine: &'static str,
    /// `useGameDetection`'s pending games, by app id and name. Nothing fills it
    /// but the debug verb: the port has no process scan.
    pub game_prompts: Vec<(String, Option<String>)>,
    pub pairing: pairing::State,
    pub linking: linking::State,
    pub first_run: first_run::State,
    pub tour: Option<tour::State>,
    /// A send waiting on `TermsPrompt`.
    pub terms_queued: Option<Command>,
    pub whats_new: Option<whats_new::Shown>,
    pub service_banner: Option<gryt_core::service_status::Banner>,
    /// Keyed on the text, so dismissing one notice doesn't hide the next.
    pub service_dismissed: Option<String>,
    pub update_toast: Option<gryt_core::update_toast::Shown>,
    pub invite: Option<invite_accept::Invite>,
    /// `showRemoveServer`: the host, and whether it's a leave or a remove.
    pub leave_server: Option<(String, bool)>,
    /// The voice panel fills the screen, as `requestFullscreen` on it does in Gryt.
    pub voice_fullscreen: bool,
    /// The rail's Merge, waiting on a yes: the entry kept, and the others.
    pub merge_confirm: Option<(String, Vec<String>)>,
    /// `approvalRequestedAt`: asked to join, and a moderator hasn't let us in.
    pub awaiting_approval: bool,
    pub add_server: Option<add_server::AddServer>,
    /// `showDiscovery`, with when it opened, which the empty state counts from.
    pub discovery_opened: Option<i64>,
    /// `showSettings` and `settingsTab`: open on this tab, or closed.
    pub user_settings: Option<String>,
    /// The search hit last picked, which the results list marks.
    pub user_settings_picked: Option<&'static str>,
    /// The query that hit was picked from. Picking hides the results in a
    /// narrow window until the field changes.
    pub user_settings_picked_query: Option<String>,
    pub user_settings_picker_open: bool,
    pub save_words: Option<Option<String>>,
    /// `PluginPanels`, filled by addons and by the debug verb.
    pub panels: gryt_core::server_plugins::Panels,
    pub reports_url: Option<String>,
    pub user_report_confirm: Option<(String, gryt_core::reports::UserAction)>,
    /// A disconnect, kick or ban from the member menu, waiting on its dialog.
    pub server_confirm: Option<server_confirm::Pending>,
    /// The Roles tab's actions menu, by member id.
    pub roles_menu: Option<String>,
    /// A dragged channel going into another folder: waiting on its scope, or on the answer.
    pub folder_move: Option<sidebar_drag::FolderMove>,
    /// The scope's verdict on it, set where the reply lands and acted on by the next frame.
    pub folder_move_action: Option<&'static str>,
    /// `RolePermissionGrid`: the role definitions it draws and saves from,
    /// the permissions the server knows, a draft per role, and how many
    /// saves are still out. Drafts aren't reset while any are.
    pub role_defs: Vec<gryt_core::invites::Definition>,
    pub role_catalogue: Vec<String>,
    pub role_drafts: std::collections::HashMap<String, Vec<String>>,
    pub role_saves: u32,
    pub grid_query: String,
    pub grid_compare: bool,
    pub grid_pair: Option<(String, String)>,
    /// "When somebody joins", and the tiers that decide whether the guest
    /// side means anything.
    pub role_defaults: gryt_core::role_settings::Defaults,
    pub identity_tiers: Option<Vec<String>>,
    /// What the two auto-grant fields hold for a role, before they commit.
    pub role_auto: std::collections::HashMap<String, (String, String)>,
    /// `ServerPermissionTemplatesTab`: the list, what the server lets a
    /// template set, the roles for the matrix's columns, and the template
    /// being edited. The draft is replaced, not merged, by a fresh list.
    pub tpl_list: Vec<gryt_core::templates::Template>,
    pub tpl_permissions: Vec<String>,
    pub tpl_roles: Vec<scope_picker::Role>,
    pub tpl_selected: Option<String>,
    pub tpl_name: String,
    pub tpl_rules: Vec<gryt_core::scope::Rule>,
    pub tpl_saving: bool,
    /// `ServerUserReplaceTab`: the two fields, which dropdown is open, the
    /// confirmation, and when the replace went out.
    pub replace_target: String,
    pub replace_new: String,
    pub replace_open: Option<u8>,
    pub replace_confirm: bool,
    pub replace_since: Option<i64>,
    /// The member a Replace with another account dialog is for, by name.
    pub replace_dialog: Option<String>,
    /// `ServerInvitesTab`: the list, what the form holds, and the roles an
    /// invite may hand out as id and name.
    pub invites: Vec<gryt_core::invites::Invite>,
    pub invite_draft: gryt_core::invites::Draft,
    pub invite_roles: Vec<(String, String)>,
    /// `ServerWebhooksTab`, over HTTP rather than the socket. Newest
    /// first, because a create goes on the front.
    pub webhooks: Vec<gryt_core::webhooks::Webhook>,
    pub webhooks_loading: bool,
    /// What each card's name field holds, by webhook id. Separate from
    /// the saved name, because a blank field never saves.
    pub webhook_names: std::collections::HashMap<String, String>,
    /// `ServerJoinRequestsTab`, and the one row being decided.
    pub join_requests: Vec<gryt_core::protocol::JoinRequest>,
    pub join_requests_loaded: bool,
    /// `storage:overview`, for the home page and Storage.
    pub storage: Option<gryt_core::storage::Overview>,
    pub storage_ui: storage_tab::Ui,
    /// `useCloudUsage`: this server's Gryt Cloud plan, while settings are open.
    pub cloud_usage: Option<gryt_core::cloud::Usage>,
    pub discord: discord_bridge::State,
    pub deciding: Option<String>,
    /// What is typed in its name field, and who has been added this session.
    pub group_name: String,
    pub group_picked: Vec<String>,
    /// `SealDecision` for the open conversation. `packages/crypto` is out of
    /// this port's scope, so nothing computes one and the default is the
    /// honest answer: unknown, which reads as unencrypted.
    pub dm_seal: gryt_core::dm_privacy::Decision,
    pub dm_blocked: Vec<gryt_core::dm_privacy::Blocked>,
    /// Who sent the newest message without encrypting it while we can.
    pub dm_peer_in_clear: Option<String>,
    /// `gryt_dm_key_warnings_off`: "I don't care", for people whose direct
    /// messages do not need to be private from the server. Per device there,
    /// in memory here, where this POC stores nothing.
    pub dm_key_warnings_off: bool,
    /// `useVoiceLifecycle`: where the call was and whether it ever came up,
    /// kept because the engine forgets before the message is written.
    pub voice_life: gryt_core::voice_lifecycle::Lifecycle,
    /// What the engine says the call is doing.
    pub voice_state: gryt_core::voice_lifecycle::Connection,
    /// Why it ended, if it ended badly.
    pub voice_error: Option<String>,
    /// What `narrow_layout` is asked about, so the narrow steps are
    /// reachable in a window this wide. `None` is the window's own width.
    pub pretend_width: Option<i64>,
    /// The window's own width, written each frame.
    pub real_width: Option<i64>,
    /// And its height, for a popover choosing between above and below.
    pub real_height: f32,
    /// An admin's mute and deafen, which outrank your own.
    pub server_muted: bool,
    pub server_deafened: bool,
    /// `textMute`: the same mute, for the composer. Lapses on its own clock.
    pub text_mutes: gryt_core::text_mute::TextMutes,
    /// `recentRateLimitMessages`, which Gryt keeps for the whole app.
    pub recent_toasts: gryt_core::chat_error::RecentToasts,
    /// When `rateLimitCountdown` reaches 0, while one runs.
    pub rate_limited_until: Option<i64>,
    /// `VoiceSheetButton`: whether the call is open in a sheet over the
    /// layout rather than beside the chat.
    pub voice_sheet: bool,
    /// The stop a grip drag would land on, drawn as the lit rule. `None`
    /// when no drag is going, which is also what hides the marks.
    pub grip_target: Option<gryt_core::voice_grip::Stop>,
    /// `voiceGrip`: where the call panel's grip has put it.
    pub voice_stop: gryt_core::voice_grip::Stop,
    /// How long this window has been the only one in the call, in whole
    /// seconds, or `None` when it is not alone. `useAloneInCall`'s interval.
    pub alone_since: Option<i64>,
    /// What the warning bar shows, or `None` while there is nothing to say.
    pub alone_countdown: Option<i64>,
    /// What the SFU said its own timeout is. Zero means it does not end calls
    /// at all, and nothing said falls back to `ALONE_SECONDS`.
    pub alone_seconds: Option<i64>,
    /// `react-hot-toast`'s stack, bottom right.
    pub toasts: Vec<toasts::Toast>,
    /// `hiddenConversations`: what this device holds back from the Messages
    /// list, saved by `hidden_dms`.
    pub hidden: gryt_core::hidden::HiddenAt,
    /// `MessageEmbeds`: the URLs the reader has said yes to this run, the
    /// ones they have hidden, and the one the dismiss button is asking about.
    /// Both sets are keyed by URL rather than by message and URL, which is
    /// what `dismissEmbed` does — one edit clears a message's there, and
    /// nothing here edits yet.
    pub loaded_embeds: std::collections::HashSet<String>,
    pub dismissed_embeds: std::collections::HashSet<String>,
    pub dismissing_embed: Option<String>,
    /// `NewFolderDialog`, which names a folder before it exists.
    pub folder_open: bool,
    /// `SidebarEditDialog`: the row being edited and everything about it that
    /// is not a text field.
    pub edit_item: Option<gryt_core::sidebar::Item>,
    pub edit_kind: gryt_core::channel_kind::Kind,
    pub edit_level: gryt_core::channel_kind::Level,
    pub edit_menu: Option<sidebar_edit::Menu>,
    pub edit_ptt: bool,
    pub edit_rnnoise: bool,
    pub edit_esports: bool,
    pub edit_text_in_voice: bool,
    pub edit_bitrate: Option<i64>,
    /// `ForumTagsField`'s palette, one per dialog. Only drawn for a forum.
    pub edit_tags: Vec<gryt_core::forum_tags::Tag>,
    /// `ScopePicker`: who may use whatever is being edited, and whether its
    /// dropdown is open.
    pub scope: scope_picker::State,
    pub scope_menu: bool,
    /// `ThreadPanel`: one thread at a time, the way one picker is open at a
    /// time.
    pub thread: Option<thread_panel::Open>,
    /// `ForumView`: the topic index for whichever forum channel is open.
    pub forum: forum::State,
    /// `server_info.roles`, which is where the matrix gets its columns.
    pub roles: Vec<gryt_core::protocol::Role>,
    /// `CreateChannelDialog`: whether it is up, and everything it holds that
    /// is not a text field. The level is None until picked by hand, so
    /// changing the kind can keep moving it.
    pub create_open: bool,
    pub create_kind: gryt_core::channel_kind::Kind,
    pub create_level: Option<gryt_core::channel_kind::Level>,
    pub create_folder: Option<String>,
    /// `ChannelPlacement.afterItemId`: the row Create channel below was asked
    /// from. Only honoured while that row is in `create_folder`.
    pub create_after: Option<String>,
    pub create_menu: Option<create_channel::Menu>,
    pub create_tags: Vec<gryt_core::forum_tags::Tag>,
    /// `sidebar_items`, flat as the server stores them, and the folders this
    /// window has shut. The collapsed set is a view preference there too,
    /// kept per server in local storage; here it goes with the window.
    pub sidebar: Vec<gryt_core::sidebar::Item>,
    pub collapsed: Vec<String>,
    /// `useEmoteImport`: what the last fetch listed, what it was called, and
    /// whether a fetch or an import is going.
    pub import_emotes: Vec<emote_import::Row>,
    pub import_title: Option<String>,
    pub import_problem: Option<String>,
    pub import_fetching: bool,
    pub importing: bool,
    /// `server:emojiQueue:state`, filtered to what is still moving. The
    /// server sends up to 150 jobs including the finished ones; the card
    /// only ever shows `queued` and `processing`.
    pub emoji_jobs: Vec<gryt_core::protocol::EmojiJob>,
    /// `useEmojiUpload`: the files picked but not sent, whether one is going
    /// out, and what the last selection left behind.
    pub pending_emojis: Vec<emoji_upload::Pending>,
    pub uploading: bool,
    pub emoji_skipped: Option<String>,
    /// `EmojiList`: the emoji being renamed, what the box last refused, and
    /// what the trash button asked about.
    pub emoji_editing: Option<String>,
    pub emoji_error: Option<String>,
    pub emoji_confirm: Option<emoji_list::Confirm>,
    /// Whether `PollDialog` is up, and what it is holding apart from the
    /// fields themselves.
    pub poll_open: bool,
    pub poll: poll_dialog::Draft,
    /// The member whose card is open in the members pane.
    pub card: Option<String>,
    /// Its "Who they are" drawer, which shuts with the card.
    pub card_who: bool,
    /// Its ••• menu, the item the keyboard is on, and whether a key has moved it yet.
    pub card_menu: bool,
    pub card_menu_at: usize,
    pub card_menu_keyed: bool,
    /// The first message that arrived in a channel while it was closed, per
    /// channel. Read off when the channel is opened, to place the divider.
    pub first_unread: std::collections::HashMap<String, String>,
    /// Where the "new messages" line goes in the open channel.
    pub divider: Option<String>,
    /// Where this server is and whether it is TLS, so a file URL can be built
    /// without asking the session, which lives on the socket thread.
    pub host: String,
    pub secure: bool,
    /// What reads uploads here: a signing key, a token, or nothing yet.
    pub file_access: gryt_core::files::Access,
    /// The access token as it came, for the routes that want it in a header
    /// rather than in a signed query: `GET /api/link-preview` is the one.
    pub token: String,
    /// Bumped whenever the message list changes in any way, so the list
    /// element knows to re-measure rows an edit made taller or shorter.
    pub revision: u64,
    pub members: Vec<Row>,
    /// The engine's round trip to each member through the SFU, by member id, for the tiles' badges.
    pub peer_rtt: std::collections::HashMap<String, f32>,
    /// The SFU's `audio_senders`: the engine's sender ids to user ids. Bumped `senders_seen` on each.
    pub voice_senders: std::collections::HashMap<u64, String>,
    /// The engine's devices from its last `devices`, and the call bar menu showing them.
    pub mic_devices: Vec<String>,
    pub speaker_devices: Vec<String>,
    pub fresh_mics: Vec<String>,
    pub device_menu: Option<call_devices::Menu>,
    pub device_select_open: bool,
    /// The chosen devices by name, empty for the default.
    pub mic_name: String,
    pub speaker_name: String,
    /// The engine's mic level in dBFS, for the menu's bar.
    pub mic_db: f32,
    /// The mic before the effects and the mute, the gate's level, and the meter's drawn level.
    pub mic_raw_db: f32,
    pub gate_level: Option<f32>,
    pub meter_shown: f32,
    pub senders_seen: u64,
    pub channels: Vec<ChannelRow>,
    pub open: Option<String>,
    pub messages: Vec<Message>,
    /// `messageCache` for every channel but the open one, whose list is `messages`.
    pub cache: std::collections::HashMap<String, Vec<Message>>,
    pub cache_meta: std::collections::HashMap<String, gryt_core::message_cache::Meta>,
    /// `useThreads`' summaries for this server, by root message.
    pub thread_summaries: gryt_core::thread_summaries::Summaries,
    /// Every message deleted this run, so a late page can't bring one back.
    pub deleted_ids: std::collections::HashSet<String>,
    /// A fetch with `before` prepends instead of replacing, and a short answer
    /// means there is nothing older to ask for.
    pub loading_older: bool,
    pub exhausted: bool,
    /// `useHistoryWindow`: while history is open at an old message, `messages` is that window
    /// and this is the channel's own run to the present, with its `exhausted`.
    pub present: Option<(Vec<Message>, bool)>,
    pub loading_newer: bool,
    /// Set as a window closes, so the next frame scrolls to the end it went back to.
    pub to_present: bool,
    /// An `around` fetch on its way: the message, and when to stop waiting for an older server.
    pub opening_at: Option<(String, i64)>,
    pub latency_ms: Option<i64>,
    /// The server's clock minus ours, for reading the time a sender stamped into its picture.
    pub server_clock_us: Option<i64>,
    /// Who is typing in the open channel, by id, with the name to show.
    pub typing: Vec<(String, String)>,
    /// Counted here, in memory, for this session only. The server has no
    /// read position: @gryt/core's useUnreadTracker is an in-memory Map too,
    /// and GRYT-2047 is the decision about making it server-side. So this is
    /// the same behaviour the TypeScript client has, including resetting on
    /// restart.
    pub unread: std::collections::HashMap<String, usize>,
    /// `useMentionTracker`'s counts for this server.
    pub mentions: gryt_core::unread::Counts,
    /// Every server in the rail, host and name, for pages that list them.
    pub rail_servers: Vec<(String, String)>,
    /// Needed by the SFU's client_join, which wants both and neither is in
    /// the grant.
    pub server_id: String,
    pub subject: String,
    /// The voice channel we are in, which is not the text channel on screen.
    pub in_voice: Option<String>,
    /// `server_voice_disconnect`, for the frame tick to act on: true when this server had the call.
    pub hung_up: Option<bool>,
    /// `server_force_remove`: a kick or ban takes the server out of the rail on the next frame.
    pub force_remove: bool,
    /// Removed from the rail, so the session stops instead of reconnecting.
    pub closing: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Bumped only when a live message is appended, never when history
    /// replaces the list. Scrolling to the bottom on a history load would
    /// fight somebody who just asked for older messages.
    pub appended: u64,
}

impl Shared {
    /// The engine's sender id for a member: the SFU's word, or their slot in the member list when
    /// it has said nothing, which is how the synthetic feeder numbers them.
    pub fn sender_of(&self, member_id: &str) -> Option<u32> {
        if self.voice_senders.is_empty() {
            return self.members.iter().position(|m| m.id == member_id).map(|ix| ix as u32 + 1);
        }
        self.voice_senders.iter().find(|(_, u)| u.as_str() == member_id).and_then(|(id, _)| u32::try_from(*id).ok())
    }

    /// `useServerPermissions().can`.
    pub fn can(&self, permission: &str) -> bool {
        let held = self.permissions_known.then_some(self.permissions.as_slice());
        gryt_core::permissions::can(held, &self.catalogue, permission)
    }

    /// `mayHere` in `ChatView`: the open channel's answer, or the server-wide
    /// one where the server sent none.
    pub fn may_here(&self, permission: &str) -> bool {
        let channel = self.channels.iter().find(|c| Some(c.id.as_str()) == self.open.as_deref());
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| self.can(p), permission)
    }

    /// `canIn(currentChannelConnected, …)`: the same question about the channel the call is in.
    pub fn may_in_call(&self, permission: &str) -> bool {
        let channel = self.channels.iter().find(|c| Some(c.id.as_str()) == self.in_voice.as_deref());
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| self.can(p), permission)
    }
}

impl Shared {
    /// The width every `narrow_layout` question is asked about. The real
    /// client measures the window; this takes the override first so a wide
    /// window can still be driven through the narrow steps.
    pub fn window_width(&self) -> i64 {
        self.pretend_width.or(self.real_width).unwrap_or(1600)
    }

    /// The URL for a file on this server, or None before the server said what
    /// reads uploads. `thumb` asks for the small copy, which is what an avatar
    /// wants.
    pub fn file_url(&self, file_id: &str, thumb: bool) -> Option<String> {
        sealed_files::url(file_id).or_else(|| self.server_file_url(file_id, thumb))
    }

    /// Where the server keeps it, which for a DM's file is ciphertext.
    pub fn server_file_url(&self, file_id: &str, thumb: bool) -> Option<String> {
        if self.file_access.is_none() || self.host.is_empty() || file_id.is_empty() {
            return None;
        }
        Some(
            self.file_access
                .url(&self.host, self.secure, file_id, thumb, now_ms()),
        )
    }

    /// `getServerHttpBase`: this server over http, which the routes that
    /// are not signed uploads are reached through.
    pub fn http_base(&self) -> String {
        if self.host.is_empty() {
            return String::new();
        }
        format!("{}://{}", if self.secure { "https" } else { "http" }, self.host)
    }

    /// A link card's picture, which the server keeps its own copy of.
    pub fn preview_image_url(&self, id: &str) -> Option<String> {
        if self.file_access.is_none() || self.host.is_empty() || id.is_empty() {
            return None;
        }
        Some(
            self.file_access
                .preview_image_url(&self.host, self.secure, id, now_ms()),
        )
    }

    /// The avatar for a member, if they have one and the server will serve it.
    /// `avatarWorn` off the member list, read the way `avatar_url` reads the picture.
    pub fn worn_of(&self, id: &str) -> Option<&str> {
        self.members.iter().find(|m| m.id == id)?.worn.as_deref()
    }

    pub fn avatar_url(&self, id: &str) -> Option<String> {
        let row = self.members.iter().find(|m| m.id == id)?;
        self.file_url(row.avatar.as_deref()?, true)
    }

    /// One name, two names, then a count. Past three the names stop being
    /// information and start being noise.
    /// `buildLabel`: a name somebody else here also uses gets its `#2`.
    pub fn typing_line(&self) -> Option<String> {
        let name = |(id, nickname): &(String, String)| match self.members.iter().find(|m| &m.id == id).and_then(|m| m.tag.as_deref()) {
            Some(tag) => format!("{nickname} {tag}"),
            None => nickname.clone(),
        };
        match self.typing.len() {
            0 => None,
            1 => Some(format!("{} is typing...", name(&self.typing[0]))),
            2 => Some(format!("{} and {} are typing...", name(&self.typing[0]), name(&self.typing[1]))),
            _ => Some("Several people are typing...".to_string()),
        }
    }
}

#[derive(Clone)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub description: String,
    /// What `SidebarEditDialog` opens on. Absent on an older server, which
    /// reads as off rather than as unknown.
    pub layout: Option<String>,
    pub automated: bool,
    pub level: Option<String>,
    pub require_ptt: bool,
    pub disable_rnnoise: bool,
    pub esports: bool,
    pub text_in_voice: bool,
    pub max_bitrate: Option<i64>,
    pub forum_tags: Vec<gryt_core::forum_tags::Tag>,
    pub answers: gryt_core::permissions::ChannelAnswers,
}

/// Which right-hand panel is up.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Pins,
    /// The Messages space's list. `DmSpaceSidebar` is the column it
    /// belongs in; this is the list on its own until that row lands.
    Messages,
    Search,
    Settings,
    Emoji,
}

/// `MessageContextMenu`'s state. The real one is Base UI's `ContextMenu.Root`
/// around each row; here one menu is open at a time and it knows what it is
/// about.
#[derive(Clone)]
pub struct ContextMenu {
    pub at: gpui::Point<gpui::Pixels>,
    pub message: String,
    /// The picture that was right-clicked. Without one the menu has no media
    /// half, which is what `media &&` does there.
    pub file: Option<String>,
}

/// What `ServerOverviewTab` edits. `media` and `external_emojis` are
/// `Option` because an older server sends neither, and the sections they
/// belong to are absent rather than empty when it does not.
#[derive(Clone, Default)]
pub struct Overview {
    pub display_name: String,
    pub description: String,
    pub avatar_max_mb: String,
    pub upload_max_mb: String,
    pub emoji_max_mb: String,
    pub profanity: gryt_core::server_overview::Profanity,
    pub censor: gryt_core::server_overview::CensorStyle,
    pub sensitivity: gryt_core::server_overview::Sensitivity,
    pub join: gryt_core::server_overview::JoinPolicy,
    pub system_channel: Option<String>,
    pub spam_filter: bool,
    pub lan_open: bool,
    pub discoverable: bool,
    pub video_profiles: bool,
    /// `(checked, video)`: what this host can do with uploads.
    pub media: Option<(bool, bool)>,
    pub external_emojis: Option<bool>,
    pub uploading_icon: bool,
    pub clearing_icon: bool,
    pub has_icon: bool,
    pub confirm_clear_icon: bool,
    pub saving: bool,
    pub saves: gryt_core::server_overview::Saves,
    /// Counts the answers that set the text fields, which refill when it moves.
    pub filled: u64,
    pub message_count: Option<u64>,
}

#[derive(Clone)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// `#1`, `#2`… when somebody else here uses this name too. Worked out
    /// over the whole list, so it is on the row rather than looked up.
    pub tag: Option<String>,
    pub role: String,
    /// Every role held, or `role` alone from a server older than several roles each.
    pub roles: Vec<String>,
    pub presence: String,
    pub level: f32,
    pub target: f32,
    pub avatar: Option<String>,
    /// `avatarWorn`: the owl they designed, which wins over the picture.
    pub worn: Option<String>,
    /// `bannerFileId`, and whether it plays rather than shows.
    pub banner: Option<(String, bool)>,
    /// `avatarVideo`: the card plays the avatar rather than showing its still.
    pub avatar_video: bool,
    /// The line under their name, and the Rich Presence behind it.
    pub activity: Option<String>,
    pub game: Option<gryt_core::activity::RichActivity>,
    /// `identityTier`: an account, a key on one device, or a program.
    /// Empty where the server does not say, which draws no chip.
    pub tier: String,
    /// When they joined, for "Joined ..." under a name.
    pub joined_ms: Option<i64>,
    /// `nicknameChangeCount` and `nicknameChangedAt`, for the card's "Who they are".
    pub renames: (Option<i64>, Option<String>),
    pub fingerprint: Option<String>,
    /// Their card, or the one generated from their name when they have none.
    pub profile: gryt_core::card_style::CardProfile,
}

/// One connected server. Each has its own session, its own state, and its own
/// command channel; switching between them changes which one the panes read.
pub struct Server {
    pub host: String,
    pub shared: Arc<Mutex<Shared>>,
    pub commands: UnboundedSender<Command>,
}

/// Which server the composer and the panes are talking to. Shared with the
/// composer so switching servers re-points it without rebuilding it, since a
/// rebuilt composer would lose whatever was half typed.
pub struct ActiveTarget {
    pub shared: Arc<Mutex<Shared>>,
    pub commands: UnboundedSender<Command>,
}

/// What every session is started with, kept so a server can be added while
/// the window is up rather than only from the command line.
struct SessionArgs {
    secure: bool,
    nickname: String,
    secret: Option<String>,
    voice_grants: Option<UnboundedSender<gryt_core::protocol::VoiceGrant>>,
}

struct Client {
    session: SessionArgs,
    servers: Vec<Server>,
    active: usize,
    pub(crate) target: Arc<Mutex<ActiveTarget>>,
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
    /// Variable row heights, so this is `list` rather than `uniform_list`.
    messages: ListState,
    /// The doctor's results, written by its own thread and read each frame.
    doctor: doctor::Results,
    /// `UnreadScroller` measures where its rows sit. This is what it measures
    /// against: the channel list's own scroller.
    channels: gpui::ScrollHandle,
    thread_scroll: gpui::ScrollHandle,
    emoji_scroll: gpui::ScrollHandle,
    settings_rail_scroll: gpui::ScrollHandle,
    settings_page_scroll: gpui::ScrollHandle,
    /// The server settings page, so the debug socket can scroll it.
    settings_scroll: gpui::ScrollHandle,
    members_scroll: gpui::ScrollHandle,
    search_scroll: gpui::ScrollHandle,
    search_near_end: std::rc::Rc<std::cell::Cell<bool>>,
    /// What `messages` has been told about, so the splice each frame is the
    /// smallest one that is true: the channel, the row count, the id at each
    /// end and the revision.
    listed: (Option<String>, usize, String, String, u64),
    /// A row a jump scrolled to, centred again each frame until the rows above it are measured.
    centre_on: Option<(usize, u8)>,
    /// `useJumpToMessage`'s search: the message, its conversation, pages loaded, and when the last went.
    jump_search: Option<(String, Option<String>, u32, i64)>,
    /// The message a jump already asked the server to open history at, so a failed try pages instead.
    window_tried: Option<String>,
    /// The `appended` value already scrolled for, so one new message scrolls
    /// once rather than on every frame after it.
    scrolled_at: u64,
    /// Holds focus in fullscreen, where the composer isn't drawn, so Esc arrives.
    fullscreen_focus: gpui::FocusHandle,
    pub card_menu_focus: gpui::FocusHandle,
    composer: gpui::Entity<composer::Composer>,
    thread_composer: gpui::Entity<composer::Composer>,
    /// Edit my card: the draft and the dialog, and its five fields.
    pub(crate) card_edit: card_page::Edit,
    card_pronouns: gpui::Entity<composer::Composer>,
    card_bio: gpui::Entity<composer::Composer>,
    card_status: gpui::Entity<composer::Composer>,
    card_c1: gpui::Entity<composer::Composer>,
    card_c2: gpui::Entity<composer::Composer>,
    card_ink: gpui::Entity<composer::Composer>,
    card_icon_search: gpui::Entity<composer::Composer>,
    theme_import_input: gpui::Entity<composer::Composer>,
    /// The Security page's recovery key field.
    recovery_input: gpui::Entity<composer::Composer>,
    /// Advanced's own auth server and identity service, on the Account page.
    auth_issuer_input: gpui::Entity<composer::Composer>,
    auth_identity_input: gpui::Entity<composer::Composer>,
    theme_import_name: gpui::Entity<composer::Composer>,
    /// The theme editor's name and colour boxes, in `theme_editor::FIELDS` order.
    theme_fields: Vec<gpui::Entity<composer::Composer>>,
    /// The pattern ink the field was last filled with, so leaving it alone sets nothing.
    card_ink_shown: std::sync::Mutex<Option<String>>,
    /// The emoji picker's own search box. One field for whichever message's
    /// picker is open, the way the web client has one picker component.
    emoji_search: gpui::Entity<composer::Composer>,
    /// `EmojiList`'s rename box. One for whichever row is being renamed,
    /// since only one ever is.
    emoji_name: gpui::Entity<composer::Composer>,
    /// A name field per pending upload row, made up front for the same reason
    /// the poll's option fields are.
    emoji_names: Vec<gpui::Entity<composer::Composer>>,
    /// `ForumView`'s New topic dialog.
    topic_title: gpui::Entity<composer::Composer>,
    topic_body: gpui::Entity<composer::Composer>,
    /// `CreateChannelDialog`'s two fields.
    create_name: gpui::Entity<composer::Composer>,
    report_reason: gpui::Entity<composer::Composer>,
    kick_reason: gpui::Entity<composer::Composer>,
    ban_reason: gpui::Entity<composer::Composer>,
    ban_phrase: gpui::Entity<composer::Composer>,
    pairing_words: gpui::Entity<composer::Composer>,
    approve_code: gpui::Entity<composer::Composer>,
    invite_code: gpui::Entity<composer::Composer>,
    search_box: gpui::Entity<composer::Composer>,
    settings_search: gpui::Entity<composer::Composer>,
    invite_note: gpui::Entity<composer::Composer>,
    add_address: gpui::Entity<composer::Composer>,
    add_note: gpui::Entity<composer::Composer>,
    host_name: gpui::Entity<composer::Composer>,
    host_port: gpui::Entity<composer::Composer>,
    profile_name: gpui::Entity<composer::Composer>,
    profile_activity: gpui::Entity<composer::Composer>,
    watch_label: gpui::Entity<composer::Composer>,
    /// Saving on blur, which `onBlur={handleSave}` does there.
    _profile_blur: Vec<gpui::Subscription>,
    pub overview_fields: server_overview::Fields,
    _overview_blur: Vec<gpui::Subscription>,
    bug_message: gpui::Entity<composer::Composer>,
    discord_query: gpui::Entity<composer::Composer>,
    create_desc: gpui::Entity<composer::Composer>,
    /// The two tag drafts: one field per dialog, since both can be open in
    /// turn and the text should not follow.
    create_tag: gpui::Entity<composer::Composer>,
    edit_tag: gpui::Entity<composer::Composer>,
    /// `NewFolderDialog`'s one, and `SidebarEditDialog`'s four.
    folder_name: gpui::Entity<composer::Composer>,
    edit_name: gpui::Entity<composer::Composer>,
    edit_desc: gpui::Entity<composer::Composer>,
    edit_label: gpui::Entity<composer::Composer>,
    edit_height: gpui::Entity<composer::Composer>,
    /// `EmoteImport`: the link, the filter, and a name field per listed row.
    import_url: gpui::Entity<composer::Composer>,
    import_filter: gpui::Entity<composer::Composer>,
    import_names: Vec<gpui::Entity<composer::Composer>>,
    /// `PollDialog`'s fields. Ten option fields exist from the start and the
    /// dialog draws as many as it needs, because a GPUI entity is made once
    /// and lives with the window rather than appearing with a row.
    poll_question: gpui::Entity<composer::Composer>,
    poll_options: Vec<gpui::Entity<composer::Composer>>,
    /// The engine's nine effect values, in the order its `effects` line takes:
    /// volume, gate threshold, gate release, gate smoothing, auto gain, auto
    /// gain target, compressor, compressor amount, limiter.
    effects: [f64; 9],
    audio: gryt_core::voice_effects::Audio,
    /// `rnnoiseEnabled`. The native engine has no noise reduction, so this is the setting only.
    rnnoise: bool,
    esports_mode: bool,
    push_to_talk: bool,
    /// The push to talk key is down.
    ptt_held: bool,
    audio_select_open: bool,
    /// Which of the Audio page's device selects is open.
    audio_device_open: Option<call_devices::Menu>,
    /// Whether the open Audio page has asked the engine for its devices yet.
    audio_devices_asked: bool,
    /// Test microphone, and the `monitor` mode the engine was last told.
    pub(crate) test_mic: bool,
    monitor_sent: u8,
    output_gain: f32,
    bitrate: i32,
    /// Per-sender volume by engine slot id. Anybody not in here plays at 1.
    gains: std::collections::HashMap<u32, f32>,
    /// The `senders_seen` the gains were last sent for.
    senders_applied: u64,
    /// The `devices` answer being read, capture then playback, and the mics the menu last saw.
    listing: (Vec<String>, Vec<String>),
    mics_seen: Option<Vec<String>>,
    /// When the pending folder move asked for its channel's scope.
    folder_move_asked: i64,
    /// The voice AFK watch, while in a call, and its timeout from `afkTimeoutMinutes`.
    voice_afk: Option<gryt_core::voice_afk::VoiceAfk>,
    pub(crate) afk_minutes: u32,
    /// `useSustainedRawSilence` while in a call, and whether this visit has warned already.
    silence: Option<gryt_core::mic_silence::SilenceWatch>,
    warned_silent: bool,
    /// Drained once a frame, so everything the debug socket asks for happens
    /// on the UI thread like a click would.
    debug: tokio::sync::mpsc::UnboundedReceiver<debug::Request>,
    /// The same channel from the other end, so a click in the message list can
    /// ask for something that needs `&mut Client` — switching channel, or
    /// uncovering a flagged word — on the next frame.
    actions: tokio::sync::mpsc::UnboundedSender<debug::Request>,
    /// Messages that arrived while the list was not at the end. What the
    /// "N new" on `ChatView`'s pill counts.
    new_below: u64,
}

/// `volumeToLevel`, which this client had its own version of: a -60 floor
/// and a 0 ceiling, where Gryt's are -55 and -12. See
/// `findings/speaking-halo.md`.
fn voice_grip_room() -> i64 {
    voice_view::ROOM
}

fn unit(db: f32) -> f32 {
    gryt_core::speaking::volume_to_level(db)
}

impl Client {
    /// Everything the debug socket asked for since the last frame.
    fn drain_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut queued = Vec::new();
        while let Ok(request) = self.debug.try_recv() {
            queued.push(request);
        }
        for request in queued {
            use debug::Request as R;
            match request {
                R::Open(id) => self.open_channel(&id),
                R::Send(text) => {
                    // As the composer does: an open DM goes to MLS.
                    {
                        let mut st = self.shared.lock().expect("ui state");
                        if let (Panel::Messages, Some(conversation_id), Some(mls)) = (st.panel, st.dm_open.clone(), st.mls.clone()) {
                            let reply_to = st.replying_to.take().map(|m| m.message_id);
                            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content: mls_desktop::message(text, reply_to), attachment_ids: Vec::new() });
                            continue;
                        }
                    }
                    let open = self.shared.lock().expect("ui state").open.clone();
                    let (editing, reply_to, thread_id) = {
                        let mut st = self.shared.lock().expect("ui state");
                        (
                            st.editing.take(),
                            st.replying_to.take().map(|m| m.message_id),
                            // The panel's composer is the channel's, so a
                            // send while it is open belongs to the thread.
                            st.thread.as_ref().map(|o| o.thread.thread_id.clone()),
                        )
                    };
                    if let Some(conversation_id) = open {
                        self.note_wrote(&conversation_id);
                        if editing.is_none() && thread_id.is_none() {
                            leave_window(&mut self.shared.lock().expect("ui state"));
                        }
                        let _ = self.commands.send(match editing {
                            Some(message_id) => Command::Edit { conversation_id, message_id, text },
                            None => Command::Send {
                                thread_id,
                                conversation_id,
                                text,
                                reply_to,
                                attachments: Vec::new(),
                            },
                        });
                    }
                }
                R::Panel(name) => {
                    let panel = match name.as_str() {
                        "pins" => Panel::Pins,
                        "messages" => Panel::Messages,
                        "search" => Panel::Search,
                        "settings" => Panel::Settings,
                        "emoji" => Panel::Emoji,
                        _ => Panel::None,
                    };
                    self.shared.lock().expect("ui state").panel = Panel::None;
                    if panel != Panel::None {
                        self.open_panel(panel);
                    }
                }
                R::Switch(ix) => self.switch_to(ix),
                R::React { message_id, src } => self.react(&message_id, &src),
                R::Edit { message_id, text } => {
                    if let Some((conversation_id, mls)) = self.dm_shown() {
                        let content = gryt_core::dm_archive::Content::Edit { id: message_id, text };
                        let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new() });
                    } else if let Some(conversation_id) =
                        self.shared.lock().expect("ui state").open.clone()
                    {
                        let _ = self.commands.send(Command::Edit {
                            conversation_id,
                            message_id,
                            text,
                        });
                    }
                }
                R::Delete(id) => self.delete(&id),
                R::Pin { message_id, on } => self.pin(&message_id, on),
                R::Reply(id) => self.reply_to(&id),
                R::Search(query) => {
                    let (panel, in_dm) = { let st = self.shared.lock().expect("ui state"); (st.panel, st.dm_search) };
                    if panel == Panel::Messages {
                        if !in_dm {
                            search_panel::toggle_dm(self);
                        }
                    } else if panel != Panel::Search {
                        self.open_panel(Panel::Search);
                    }
                    self.search_box.update(cx, |b, cx| b.set_text_quietly(query, cx));
                }
                R::Card(id) => match id.as_str() {
                    "who" => {
                        let mut st = self.shared.lock().expect("ui state");
                        st.card_who = !st.card_who;
                    }
                    "more" => member_card::toggle_menu(self, window, cx),
                    "id" | "block" | "style" => member_card::pick(self, &id, cx),
                    _ => self.toggle_card(&id),
                },
                R::Attach { ids, text } => {
                    if let Some(conversation_id) =
                        self.shared.lock().expect("ui state").open.clone()
                    {
                        self.note_wrote(&conversation_id);
                        let _ = self.commands.send(Command::Send {
                                thread_id: None,
                            conversation_id,
                            text,
                            reply_to: None,
                            attachments: ids,
                        });
                    }
                }
                R::RailOrder(from, to) => self.reorder_servers(&from, &to),
                R::Retry => self.reconnect(),
                R::Panic => panic!("the debug socket asked for a crash"),
                R::Fullscreen(on) => self.set_voice_fullscreen(on, window, cx),
                R::Jump(id) => self.jump_to_message(&id),
                R::Avatar(arg) => {
                    let tab = profile::current_tab();
                    match arg.as_str() {
                        "remove" => avatar_change::remove(self, &tab),
                        path => avatar_change::upload(self, &tab, path.into()),
                    }
                }
                R::Composer(key) => {
                    if let Some(id) = key.strip_prefix("edit ") {
                        self.start_edit(id, window, cx);
                    }
                    let composer = self.composer.clone();
                    composer.update(cx, |c, cx| {
                        c.press(&key, window, cx);
                        println!("composer {}", c.dump());
                    });
                }
                R::Merge(arg) => match arg.as_str() {
                    "yes" => {
                        let keep = self.shared.lock().expect("ui state").merge_confirm.take().map(|(k, _)| k);
                        if let Some(keep) = keep {
                            self.merge_duplicates(&keep);
                        }
                    }
                    "no" => self.shared.lock().expect("ui state").merge_confirm = None,
                    host => {
                        let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
                        let dups = pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).duplicates_of(&hosts, host);
                        println!("merge    {host}: duplicates {dups:?}");
                        if !dups.is_empty() {
                            self.shared.lock().expect("ui state").merge_confirm = Some((host.to_string(), dups));
                        }
                    }
                },
                R::Identities(arg) => {
                    use user_settings::IdentityConfirm;
                    let pins = pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let mut st = self.shared.lock().expect("ui state");
                    let at = |i: &str| i.parse::<usize>().ok();
                    match arg.split_whitespace().collect::<Vec<_>>()[..] {
                        ["unblock", i] => st.identity_confirm = at(i).and_then(|i| pins.blocked_by_date().get(i).map(|e| IdentityConfirm::Unblock((*e).clone()))),
                        ["forget", i] => {
                            st.identity_confirm = at(i).and_then(|i| pins.pins_by_last_seen().get(i).map(|p| IdentityConfirm::Forget { key_id: p.key_id.clone(), host: p.last_host.clone() }))
                        }
                        ["yes"] => user_settings::resolve_identity_confirm(&mut st),
                        ["no"] => st.identity_confirm = None,
                        _ => println!("identities usage: unblock N | forget N | yes | no"),
                    }
                }
                R::Lightbox(id) => {
                    if id.is_empty() {
                        self.close_lightbox();
                    } else if id.starts_with('/') {
                        // A staged file's path, as a click on its tile opens it.
                        self.open_lightbox(vec![id], 0);
                    } else {
                        // As a click on it would: the gallery of the message that holds it.
                        let gallery = {
                            let st = self.shared.lock().expect("ui state");
                            let files = st.messages.iter().map(|m| m.files()).find(|f| f.iter().any(|a| a.file_id == id)).unwrap_or(&[]);
                            chat::message_gallery(files, !st.host.is_empty())
                        };
                        let (gallery, at) = chat::gallery_at(&gallery, &id);
                        self.open_lightbox(gallery, at);
                    }
                }
                R::Reveal { message, at } => {
                    let mut st = self.shared.lock().expect("ui state");
                    let open = st.revealed.entry(message).or_default();
                    match open.iter().position(|n| *n == at) {
                        Some(i) => {
                            open.remove(i);
                        }
                        None => open.push(at),
                    }
                }
                R::Vote { message, choices } => {
                    if let Some(conversation_id) =
                        self.shared.lock().expect("ui state").open.clone()
                    {
                        self.vote(&conversation_id, &message, choices);
                    }
                }
                R::OpenPoll => self.open_poll(window, cx),
                R::Emoji(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    match verb {
                        "list" => self.open_panel(Panel::Emoji),
                        "rename" => {
                            if let Some((from, to)) = rest.split_once(' ') {
                                self.start_renaming(from, window, cx);
                                self.emoji_name
                                    .update(cx, |f, cx| f.set_text(to.to_string(), window, cx));
                                self.rename_emoji(from, to, cx);
                            }
                        }
                        "drop" => {
                            self.shared.lock().expect("ui state").emoji_confirm =
                                Some(emoji_list::Confirm::One(rest.to_string()))
                        }
                        "all" => {
                            self.shared.lock().expect("ui state").emoji_confirm =
                                Some(emoji_list::Confirm::All)
                        }
                        "yes" => self.run_emoji_confirm(cx),
                        "no" => self.shared.lock().expect("ui state").emoji_confirm = None,
                        "edit" => self.start_renaming(rest, window, cx),
                        // The picker is a platform dialog, so this is how the
                        // rest of the upload box gets exercised.
                        "pick" => {
                            let paths = rest
                                .split(',')
                                .filter(|p| !p.is_empty())
                                .map(std::path::PathBuf::from)
                                .collect();
                            self.take_emoji_files(paths, cx);
                        }
                        "send" => {
                            let at: usize = rest.trim().parse().unwrap_or(0);
                            let id = {
                                let st = self.shared.lock().expect("ui state");
                                st.pending_emojis.get(at).map(|p| p.id)
                            };
                            if let Some(id) = id {
                                self.upload_emoji(id, false, cx);
                            }
                        }
                        "sendall" => self.upload_all_emoji(cx),
                        "clear" => self.clear_pending(window, cx),
                        // What the field's own Enter and Escape post.
                        "save" => {
                            if let Some((from, to)) = rest.split_once(' ') {
                                self.rename_emoji(from, to, cx);
                            }
                        }
                        "cancel" => self.clear_renaming(cx),
                        "key" => {
                            let field = self.emoji_name.clone();
                            field.update(cx, |f, cx| {
                                f.set_text(rest.to_string(), window, cx);
                                f.submit_now(window, cx);
                            });
                        }
                        "escape" => {
                            let field = self.emoji_name.clone();
                            field.update(cx, |f, cx| f.cancel_now(window, cx));
                        }
                        _ => {}
                    }
                }
                R::Fold(id) => self.toggle_folder(&id),
                R::Fake(rest) => {
                    let mut parts = rest.split_whitespace();
                    let count: usize =
                        parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    let muted: usize =
                        parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    self.set_fake_participants(count, muted);
                }
                R::Grip => self.cycle_voice_stop(voice_view::ROOM),
                R::GripAt(what) => match what.split_once(' ') {
                    Some(("drag", x)) => {
                        if let Ok(at) = x.trim().parse::<f32>() {
                            self.grip_dragged(at + voice_view::MIDDLE_LEFT + 8.0);
                        }
                    }
                    _ => match what.trim() {
                        "wider" => self.grip_step(1),
                        "narrower" => self.grip_step(-1),
                        "release" => self.grip_released(),
                        other => println!("grip     unknown: {other}"),
                    },
                },
                R::Reorder { active, over } => self.reorder_tiles(&active, &over),
                R::Capsule => self.toggle_capsule_card(),
                R::Moderation(rest) => self.fake_moderation(rest.trim()),
                R::DeviceMenu(rest) => match rest.trim().split_once(' ') {
                    Some(("mic", name)) => self.choose_mic(name.into()),
                    Some(("speaker", name)) => self.choose_speaker(Some(name.to_string()).filter(|n| !n.is_empty())),
                    _ => match rest.trim() {
                        "mic" => self.toggle_device_menu(call_devices::Menu::Mic),
                        "speaker" => self.toggle_device_menu(call_devices::Menu::Speaker),
                        "select" => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.device_select_open = !st.device_select_open;
                        }
                        _ => println!("devicemenu usage: mic|speaker|select | mic <name> | speaker [name]"),
                    },
                },
                R::ServerConfirm(rest) => {
                    use server_confirm::Pending;
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    let name_of = |id: &str| self.shared.lock().expect("ui state").members.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| id.to_string());
                    match verb {
                        "disconnect" => self.open_server_confirm(Pending::Disconnect { id: arg.into(), name: name_of(arg) }, window, cx),
                        "kick" => self.open_server_confirm(Pending::Kick { id: arg.into(), name: name_of(arg), roles: false }, window, cx),
                        "ban" => self.open_server_confirm(
                            Pending::Ban { id: arg.into(), name: name_of(arg), duration: gryt_core::server_confirm::DEFAULT_DURATION, delete_content: true, choosing: false, roles: false },
                            window,
                            cx,
                        ),
                        "reason" | "phrase" => {
                            let field = match (verb, self.shared.lock().expect("ui state").server_confirm.as_ref()) {
                                ("phrase", _) => self.ban_phrase.clone(),
                                (_, Some(Pending::Ban { .. })) => self.ban_reason.clone(),
                                _ => self.kick_reason.clone(),
                            };
                            field.update(cx, |f, cx| f.append(arg, window, cx));
                        }
                        "duration" => {
                            let ix: usize = arg.parse().unwrap_or(0);
                            self.edit_ban(|d, choosing, _| {
                                *d = ix.min(gryt_core::member_facts::BAN_DURATIONS.len() - 1);
                                *choosing = false;
                            });
                        }
                        "rolesmenu" => self.shared.lock().expect("ui state").roles_menu = Some(arg.into()).filter(|a: &String| !a.is_empty()),
                        "move" => {
                            let (id, dir) = arg.split_once(' ').unwrap_or((arg, "down"));
                            self.move_sidebar_item(id, dir == "up");
                        }
                        "drop" => {
                            let parts: Vec<&str> = arg.split_whitespace().collect();
                            if let [moved, target, dx] = parts[..] {
                                self.drop_sidebar_item(moved, target, dx.parse().unwrap_or(0.0));
                            }
                        }
                        // askmove <channel id> <folder item id>: the question as if that channel had its own permissions
                        "askmove" => {
                            let (channel_id, folder_id) = arg.split_once(' ').unwrap_or((arg, ""));
                            self.shared.lock().expect("ui state").folder_move = Some(sidebar_drag::FolderMove {
                                order: Vec::new(),
                                item_id: String::new(),
                                channel_id: channel_id.into(),
                                folder_id: folder_id.into(),
                                from: None,
                                asking: true,
                            });
                        }
                        "foldermove" => self.answer_folder_move(match arg {
                            "follow" => Some(true),
                            "keep" => Some(false),
                            _ => None,
                        }),
                        "deleteitem" => {
                            let channel = {
                                let st = self.shared.lock().expect("ui state");
                                st.sidebar.iter().find(|i| i.id == arg).and_then(|i| i.channel_id.clone()).map(|c| {
                                    let name = st.channels.iter().find(|ch| ch.id == c).map(|ch| ch.name.clone()).unwrap_or_default();
                                    (c, name)
                                })
                            };
                            self.open_server_confirm(Pending::DeleteItem { item_id: arg.into(), channel }, window, cx);
                        }
                        "choosing" => self.edit_ban(|_, choosing, _| *choosing = !*choosing),
                        "delete" => self.edit_ban(|_, _, delete| *delete = !*delete),
                        "yes" => self.confirm_server_action(cx),
                        "no" => self.shared.lock().expect("ui state").server_confirm = None,
                        _ => println!("serverconfirm usage: disconnect|kick|ban <id> | reason|phrase <text> | duration <i> | choosing | delete | yes | no"),
                    }
                }
                R::Bots(rest) if rest.trim() == "copy" => self.copy_bot_token(cx),
                R::Bots(rest) => self.fake_bots(rest.trim()),
                R::Reports(rest) => self.fake_reports(rest.trim()),
                R::InviteAccept(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    if words.first() == Some(&"off") || words.is_empty() {
                        self.shared.lock().expect("ui state").invite = None;
                    } else if words.first() == Some(&"join") {
                        invite_accept::press_join(self, cx);
                    } else {
                        let code = words.get(1).filter(|w| **w != "-").copied().unwrap_or_default();
                        self.offer_invite(words[0], code, words.contains(&"guest"), words.contains(&"refused"), words.contains(&"asked"), window, cx);
                    }
                }
                R::Discovery => self.toggle_discovery(),
                R::DiscoveryJoin(name) => discovery::press_join_named(self, &name),
                R::Profile(rest) => match rest.trim() {
                    "save name" => profile::save_name(self, cx),
                    "save activity" => profile::save_activity(self, cx),
                    "copy" => avatar_change::copy_everywhere(self, &profile::current_tab()),
                    "card" => card_page::open(self, window, cx),
                    "card about" => self.card_edit.pane = card_page::Pane::About,
                    "card pattern" => self.card_edit.pane = card_page::Pane::Pattern,
                    "card close" => self.card_edit.open = false,
                    "card save" => card_page::save(self, cx),
                    "card game" => self.card_edit.no_game = !self.card_edit.no_game,
                    "card light" => self.card_edit.stage = Some(true),
                    "card dark" => self.card_edit.stage = Some(false),
                    "mode system" | "mode light" | "mode dark" => appearance::set_mode(&rest.trim()[5..]),
                    "theme gryt" => theme_library::use_theme(None),
                    "import open" => theme_import::open(self, window, cx),
                    "import read" => theme_import::read(self, window, cx),
                    "import light" => theme_import::flip(),
                    "import save" => theme_import::save(self, cx),
                    "import close" => theme_import::close(),
                    other if other.starts_with("library ") => theme_library::verb(&other[8..]),
                    other if other.starts_with("editor ") => theme_editor::verb(self, &other[7..].to_string(), window, cx),
                    other if other.starts_with("name ") => {
                        let text = other[5..].to_string();
                        self.profile_name.update(cx, |f, cx| f.set_text(text, window, cx));
                    }
                    other if other.starts_with("import text ") => {
                        let text = other[12..].to_string();
                        self.theme_import_input.update(cx, |f, cx| f.set_text(text, window, cx));
                    }
                    other if other.starts_with("theme ") => theme_library::use_theme(Some(&other[6..])),
                    "presets" => {
                        for (i, p) in card_presets::list().iter().enumerate() {
                            println!("preset   {i} {} banner {:?}", gryt_core::card_style::for_wire(&p.style).map(|v| v.to_string()).unwrap_or_default(), p.banner);
                        }
                    }
                    "activity" => self.profile_activity.update(cx, |f, cx| f.set_text(String::new(), window, cx)),
                    other => match other.split_once(' ') {
                        Some(("tab", to)) => profile::set_tab(self, to.trim()),
                        Some(("card-colour", hex)) => card_page::use_colour(self, hex.trim(), window, cx),
                        Some(("banner", path)) => {
                            if path.trim() == "remove" {
                                self.card_edit.banner = Some(None);
                            } else {
                                card_page::pick_banner(self, path.trim().into());
                            }
                        }
                        Some(("avatar-crop", path)) => picture_crop::open_avatar(self, profile::current_tab(), path.trim().into()),
                        Some(("owl", verb)) => owl_designer::verb(self, verb.trim(), cx),
                        Some(("watch", verb)) => watched_programs::verb(self, verb.trim(), window, cx),
                        Some(("pattern", id)) => {
                            self.card_edit.draft = card_page::draft_now(self, cx);
                            self.card_edit.draft.card_style.pattern = id.trim().to_string();
                            self.card_edit.pane = card_page::Pane::Pattern;
                        }
                        Some(("icon", verb)) => match verb.trim() {
                            "open" => self.card_edit.icon_open = !self.card_edit.icon_open,
                            name => {
                                self.card_edit.draft = card_page::draft_now(self, cx);
                                self.card_edit.draft.card_style.p_icon = Some(name.to_string());
                            }
                        },
                        Some(("emoji", verb)) => match verb.trim() {
                            "open" => self.toggle_picker(chat::CARD_EMOJI, window, cx),
                            e => {
                                self.card_edit.draft = card_page::draft_now(self, cx);
                                self.card_edit.draft.card_style.p_emoji = Some(if e.starts_with("server:") { e.to_string() } else { format!("unicode:{e}") });
                            }
                        },
                        Some(("icon-search", q)) => {
                            let q = q.trim().to_string();
                            self.card_icon_search.update(cx, |f, cx| f.set_text(q, window, cx));
                        }
                        Some(("preset", n)) => {
                            let list = card_presets::list();
                            if let Some(p) = n.trim().parse::<usize>().ok().and_then(|n| list.get(n)) {
                                card_page::pick_preset(self, &p.id.clone(), window, cx);
                            }
                        }
                        Some(("forget-preset", n)) => {
                            if let Some(p) = n.trim().parse::<usize>().ok().and_then(|n| card_presets::list().get(n).cloned()) {
                                card_presets::forget(&p.id);
                            }
                        }
                        Some(("card-banner", n)) => card_page::use_banner_swatch(self, n.trim().parse().unwrap_or(0), window, cx),
                        Some(("pronouns", text)) => {
                            let text = if text.trim() == "-" { String::new() } else { text.trim().to_string() };
                            self.card_pronouns.update(cx, |f, cx| f.set_text(text, window, cx));
                        }
                        Some(("name", text)) => self.profile_name.update(cx, |f, cx| f.set_text(text.to_string(), window, cx)),
                        Some(("activity", text)) => self.profile_activity.update(cx, |f, cx| f.set_text(text.to_string(), window, cx)),
                        _ => println!("profile  usage: tab <host|all> | name <text> | activity <text> | save name|activity"),
                    },
                },
                R::Dev(rest) => {
                    if let Some((field, value)) = rest.split_once(' ') {
                        developer::set_field(self, field, value.trim());
                    }
                }
                R::Effect(rest) => {
                    let mut it = rest.split_whitespace();
                    if let (Some(Ok(ix)), Some(Ok(v))) = (it.next().map(str::parse::<usize>), it.next().map(str::parse::<f64>)) {
                        self.set_effect(ix, v);
                    }
                }
                R::MessageStyle(rest) => {
                    for word in rest.split_whitespace() {
                        if let Some(s) = gryt_core::message_style::parse_style(word) {
                            message_style::set_style(s);
                        }
                        if let Some(s) = gryt_core::message_style::parse_side(word) {
                            message_style::set_side(s);
                        }
                    }
                }
                R::AddServerDialog(rest) => {
                    if rest.trim() == "off" {
                        add_server::close(self);
                    } else if rest.trim() == "join" {
                        add_server::press_join(self, cx);
                    } else if let Some(step) = rest.trim().strip_prefix("step ") {
                        let to = match step.trim() {
                            "create" => add_server::Step::Create,
                            "host" => add_server::Step::Host,
                            "join" => add_server::Step::Join,
                            _ => add_server::Step::Choose,
                        };
                        create_server::go(self, to, cx);
                    } else if let Some(name) = rest.trim().strip_prefix("name ") {
                        self.host_name.update(cx, |f, cx| f.set_text(name.to_string(), window, cx));
                    } else if let Some(port) = rest.trim().strip_prefix("port ") {
                        self.host_port.update(cx, |f, cx| f.set_text(port.to_string(), window, cx));
                        add_server::sync(self, cx);
                    } else if rest.trim() == "lan" {
                        if let Some(s) = self.shared.lock().expect("ui state").add_server.as_mut() {
                            s.draft.lan = !s.draft.lan;
                        }
                    } else if rest.trim() == "create" {
                        create_server::press_create(self, cx);
                    } else if let Some(path) = rest.trim().strip_prefix("picture ") {
                        picture_crop::open(self, std::path::Path::new(path));
                    } else if let Some(verb) = rest.trim().strip_prefix("crop ") {
                        picture_crop::verb(self, verb);
                    } else {
                        add_server::open(self, window, cx);
                        let address = rest.split_whitespace().find(|w| *w != "refused").unwrap_or_default().to_string();
                        self.add_address.update(cx, |f, cx| f.set_text(address, window, cx));
                        add_server::sync(self, cx);
                        if rest.split_whitespace().any(|w| w == "refused") {
                            add_server::require_code(&self.shared);
                        }
                    }
                }
                R::AddServer(rest) => {
                    let mut words = rest.split_whitespace();
                    if let Some(host) = words.next() {
                        let invite = words.next().map(str::to_string);
                        self.add_server(host, invite);
                    }
                }
                R::SharePicker(line) => share_ui::debug(self, &line),
                #[cfg(target_os = "macos")]
                R::Camera(on) => self.set_camera(on),
                #[cfg(not(target_os = "macos"))]
                R::Camera(_) => {}
                R::Animate(ms) => {
                    let ms: i64 = ms.trim().parse().unwrap_or(1000);
                    ANIMATE_UNTIL.store(now_ms() + ms, std::sync::atomic::Ordering::Relaxed);
                }
                R::Volume(rest) => {
                    if let [id, n] = rest.split_whitespace().collect::<Vec<_>>()[..] {
                        self.set_user_volume(id, n.parse().unwrap_or(100));
                    }
                }
                R::Display(rest) => {
                    if let [font, emoji] = rest.split_whitespace().collect::<Vec<_>>()[..] {
                        display::set_chat_font(font.parse().unwrap_or(16));
                        display::set_emoji_size(emoji.parse().unwrap_or(64));
                        self.shared.lock().expect("ui state").revision += 1;
                    }
                }
                R::Notify(rest) => {
                    use gryt_core::notification_prefs::{Level, Scope};
                    let host = self.shared.lock().expect("ui state").host.clone();
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let mut p = notify_prefs::prefs();
                    match words.as_slice() {
                        ["global", l] => p.global = Level::parse(l).unwrap_or_default(),
                        ["server", l] => p.set_level(&host, &Scope::Server, Level::parse(l)),
                        ["channel", id, l] => p.set_level(&host, &Scope::Channel(id.to_string()), Level::parse(l)),
                        ["folder", id, l] => p.set_level(&host, &Scope::Folder(id.to_string()), Level::parse(l)),
                        _ => println!("notify   usage: global <l> | server <l> | channel|folder <id> <l>"),
                    }
                    drop(p);
                    notify_prefs::save();
                }
                R::Mentions(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    if let [id, n] = rest.split_whitespace().collect::<Vec<_>>()[..] {
                        let mut counts = st.mentions.clone();
                        counts.insert(id.to_string(), n.parse().unwrap_or(0));
                        gryt_core::unread::set_mentions(&mut st.mentions, &counts);
                    }
                }
                R::UserMenu(id) => {
                    let mut st = self.shared.lock().expect("ui state");
                    let found = st.members.iter().find(|m| m.id == id).map(|m| (m.name.clone(), m.role.clone()));
                    st.user_menu = found.map(|(nickname, role)| user_menu::Open {
                        at: gpui::point(px(1180.0), px(160.0)),
                        server_user_id: id.clone(),
                        nickname,
                        role,
                        popout: None,
                    });
                }
                R::Hotkey(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let index = |name: &str| {
                        if name == "ptt" {
                            return Some(hotkeys::PTT);
                        }
                        gryt_core::hotkeys::ACTIONS.iter().position(|(a, _, _)| *a == name)
                    };
                    match words.as_slice() {
                        ["listen", a] => hotkeys::listen(index(a)),
                        ["set", a, combo] => {
                            if let Some(i) = index(a) {
                                hotkeys::set(i, combo.to_string(), cx);
                            }
                        }
                        ["clear", a] => {
                            if let Some(i) = index(a) {
                                hotkeys::set(i, String::new(), cx);
                            }
                        }
                        ["mode", "ptt"] => self.push_to_talk = true,
                        ["mode", "voice"] => self.push_to_talk = false,
                        ["modal", "confirm"] => ptt_modal::confirm(cx),
                        ["modal", "cancel"] => ptt_modal::cancel(self),
                        ["modal", combo] => ptt_modal::capture(combo.to_string()),
                        ["ptt"] => println!(
                            "hotkey   ptt mode {} held {} key {:?} sending {} modal {}",
                            self.push_to_talk_now(),
                            self.ptt_held,
                            hotkeys::binding(hotkeys::PTT),
                            SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed),
                            ptt_modal::open()
                        ),
                        _ => println!("hotkey   usage: hotkey listen|clear <action> | hotkey set <action> <combo>"),
                    }
                }
                R::Press(keys) => match gpui::Keystroke::parse(Box::leak(keys.into_boxed_str())) {
                    // After this update, or an action the key fires would
                    // update the client while it's already being updated.
                    Ok(k) => window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(k, cx);
                    }),
                    Err(e) => println!("press    {e:?}"),
                },
                R::UserSettings(rest) => {
                    if let Some(y) = rest.trim().strip_prefix("scroll ").and_then(|y| y.trim().parse::<f32>().ok()) {
                        self.settings_page_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(-y)));
                        return;
                    }
                    let mut st = self.shared.lock().expect("ui state");
                    let (tab, open) = match rest.trim().strip_suffix(" open") {
                        Some(tab) => (tab.trim(), true),
                        None => (rest.trim(), false),
                    };
                    st.user_settings_picker_open = open;
                    st.user_settings = match tab {
                        "off" => None,
                        "" => Some(String::new()),
                        tab => Some(tab.to_string()),
                    };
                }
                R::LeaveServer(rest) => {
                    let host = self.shared.lock().expect("ui state").host.clone();
                    self.shared.lock().expect("ui state").leave_server = match rest.trim() {
                        "leave" => Some((host, true)),
                        "remove" => Some((host, false)),
                        _ => None,
                    };
                }
                R::Banner(rest) => {
                    use gryt_core::service_status::{Announcement, Banner, Kind};
                    let mut st = self.shared.lock().expect("ui state");
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    st.service_banner = match words.as_slice() {
                        ["unreachable"] => Some(Banner::Unreachable),
                        ["offline"] => Some(Banner::Offline),
                        [kind, message @ ..] if !message.is_empty() => Some(Banner::Announced(Announcement {
                            message: message.join(" "),
                            kind: match *kind {
                                "outage" => Kind::Outage,
                                "warning" => Kind::Warning,
                                "information" => Kind::Information,
                                _ => Kind::None,
                            },
                            timestamp: String::new(),
                        })),
                        _ => None,
                    };
                }
                R::Update(rest) => {
                    use gryt_core::update_toast::Status;
                    let mut st = self.shared.lock().expect("ui state");
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let status = match words.as_slice() {
                        #[cfg(target_os = "macos")]
                        ["check"] => return updater::check_now(),
                        #[cfg(target_os = "macos")]
                        ["restart"] => return updater::restart_now(),
                        #[cfg(target_os = "macos")]
                        ["auto", on] => return updater::set_auto_update(*on == "on"),
                        #[cfg(target_os = "macos")]
                        ["beta", on] => return updates_page::ask_beta(*on == "on"),
                        #[cfg(target_os = "macos")]
                        ["confirm"] => return updates_page::confirm_beta(),
                        ["announce", v, how @ ..] => Some(Status::Announced {
                            version: Some(v.to_string()),
                            reannounce: false,
                            store_managed: how.first() == Some(&"store"),
                            auto_download: how.first() != Some(&"waiting") && how.first() != Some(&"store"),
                            install_when_ready: false,
                        }),
                        ["download", pct] => Some(Status::Downloading { version: None, percent: pct.parse().ok() }),
                        ["ready"] => Some(Status::Downloaded { version: None }),
                        ["installing"] => Some(Status::Installing { version: None }),
                        ["failed"] => Some(Status::Error { message: Some("net::ERR_FAILED".into()) }),
                        ["uptodate"] => Some(Status::UpToDate),
                        _ => {
                            st.update_toast = None;
                            None
                        }
                    };
                    if let Some(status) = status {
                        service_banner::feed(&mut st, status, now_ms());
                    }
                }
                R::WhatsNew(rest) if rest.trim() == "server" => {
                    notices::load();
                    self.open_server_notes();
                }
                R::WhatsNew(rest) => {
                    notices::load();
                    let mut st = self.shared.lock().expect("ui state");
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let result = match words.as_slice() {
                        ["off"] => {
                            st.whats_new = None;
                            Ok(())
                        }
                        ["ahead", running] => whats_new::open_ahead(&mut st, running, None, false),
                        [running, seen] => whats_new::open(&mut st, Some(running), Some(seen)),
                        [running] => whats_new::open(&mut st, Some(running), None),
                        _ => whats_new::open(&mut st, None, None),
                    };
                    if let Err(why) = result {
                        println!("whatsnew {why}");
                    }
                }
                R::Terms(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.trim() {
                        "off" => st.terms_queued = None,
                        _ => {
                            let conversation_id = st.open.clone().unwrap_or_default();
                            st.terms_queued = Some(Command::Send {
                                thread_id: None,
                                conversation_id,
                                text: "hello".into(),
                                reply_to: None,
                                attachments: Vec::new(),
                            });
                        }
                    }
                }
                R::Tour(rest) => {
                    let size = window.viewport_size();
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.trim() {
                        "off" => st.tour = None,
                        arg => {
                            tour::start(&mut st, (f32::from(size.width), f32::from(size.height)));
                            if let (Ok(n), Some(t)) = (arg.parse::<usize>(), st.tour.as_mut()) {
                                t.index = n.clamp(1, gryt_core::tour::STEPS.len()) - 1;
                            }
                        }
                    }
                }
                R::FirstRun(rest) => {
                    use gryt_core::first_run::Reach;
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "splash" => {
                            let since = if arg == "slow" { now - gryt_core::first_run::SLOW_AFTER_MS } else { now };
                            let reach = match arg {
                                "down" => Some(Reach::Unreachable),
                                "offline" => Some(Reach::Offline),
                                _ => None,
                            };
                            st.first_run.splash = Some((since, reach));
                        }
                        "welcome" => st.first_run.welcome = true,
                        "off" => st.first_run = first_run::State::default(),
                        _ => println!("firstrun usage: firstrun splash [slow|down|offline] | welcome | off"),
                    }
                }
                R::Link(rest) => {
                    use linking::{Approver, Device, NewDevice};
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (side, rest) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    // The real approver: `link approve run <code>`, then `link approve yes|deny|mismatch`.
                    if side == "new" && matches!(verb, "run" | "mismatch") {
                        drop(st);
                        if verb == "run" { pairing_run::start_link(self) } else { pairing_run::stop_link("mismatch") }
                        continue;
                    }
                    if side == "approve" && matches!(verb, "run" | "yes" | "deny" | "mismatch") {
                        drop(st);
                        match verb {
                            "run" => pairing_run::start(self, gryt_core::pairing_approver::Claim::Code(arg.into())),
                            "yes" => pairing_run::approve(self),
                            "deny" => pairing_run::stop("cancelled"),
                            _ => pairing_run::stop("mismatch"),
                        }
                        continue;
                    }
                    let history = |complete: bool| gryt_core::pairing::HistoryProgress {
                        messages: 340,
                        total: Some(1200),
                        complete,
                        oldest: Some(now - 400 * 86_400_000),
                        truncated: false,
                        missing: 0,
                        refused: 0,
                    };
                    let server = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
                    let l = &mut st.linking;
                    match (side, verb) {
                        ("new", "warn") => l.link = Some(NewDevice::Warn),
                        ("new", "opening") => l.link = Some(NewDevice::Opening),
                        ("new", "showing") => {
                            l.link = Some(NewDevice::Showing {
                                qr: "eyJ2IjoxLCJyIjoid3NzOi8vcmVsYXkuZ3J5dC5jaGF0In0.k3Jd9_Qx".into(),
                                code: "7KQM-X4TD".into(),
                                renewed: arg == "renewed",
                            })
                        }
                        ("new", "comparing") => l.link = Some(NewDevice::Comparing { emoji: linking::sample_emoji(), deadline: now + 60_000 }),
                        ("new", "signing") => l.link = Some(NewDevice::SigningIn("sivert".into())),
                        ("new", "joining") => l.link = Some(NewDevice::Joining(arg.parse().unwrap_or(1))),
                        ("new", "linked" | "done") => {
                            let done = verb == "done";
                            l.replaces = if arg == "replaces" { 1 } else { 0 };
                            l.history = Some(history(done));
                            l.link = Some(NewDevice::Linked { from: "Pixel 8".into(), done });
                        }
                        ("new", "ended") => l.link = Some(NewDevice::Ended(if arg.is_empty() { "mismatch".into() } else { arg.into() })),
                        ("approve", "code") => l.approve = Some(Approver::Code { wrong: arg == "wrong" }),
                        ("approve", "claiming") => l.approve = Some(Approver::Claiming),
                        ("approve", "waiting") => l.approve = Some(Approver::Waiting),
                        ("approve", "confirm") => {
                            l.approve = Some(Approver::Confirming {
                                device: Device { name: "Pixel 8".into(), app: Some("Gryt".into()), platform: Some("Android".into()) },
                                emoji: linking::sample_emoji(),
                                deadline: now + 60_000,
                                location: Some("Oslo, Norway".into()),
                                yours: Some("Oslo, Norway".into()),
                                full: if arg == "full" { vec![server.clone()] } else { Vec::new() },
                            })
                        }
                        ("approve", "signing") => l.approve = Some(Approver::SigningIn("Pixel 8".into())),
                        ("approve", "browser") => l.approve = Some(Approver::Browser("Pixel 8".into())),
                        ("approve", "ready") => l.approve = Some(Approver::WaitingReady("Pixel 8".into())),
                        ("approve", "adding") => l.approve = Some(Approver::Adding { name: "Pixel 8".into(), done: 3, total: 8 }),
                        ("approve", "sending") => {
                            l.history = Some(history(false));
                            l.approve = Some(Approver::Sending);
                        }
                        ("approve", "done") => {
                            l.history = Some(history(true));
                            l.approve = Some(Approver::Done { name: "Pixel 8".into(), failed: arg.parse().unwrap_or(0) });
                        }
                        ("approve", "ended") => l.approve = Some(Approver::Ended(if arg.is_empty() { "unknown_code".into() } else { arg.into() })),
                        ("approve", "failure") => l.approve = Some(Approver::Failure("Couldn't reach the linking service.".into())),
                        (_, "off") | ("off", _) => *l = linking::State::default(),
                        _ => println!("link     usage: link new warn|opening|showing [renewed]|comparing|signing|joining [n]|linked|done [replaces]|ended [reason] | link approve code [wrong]|claiming|waiting|confirm [full]|signing|browser|ready|adding|sending|done [failed]|ended [reason]|failure | link off"),
                    }
                }
                R::Pairing(rest) => {
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "signin" => st.pairing.sign_in = Some((arg == "reset").then_some(now + 30 * 86_400_000)),
                        "warning" => st.pairing.warning = Some(now + 30 * 86_400_000),
                        "words" => st.pairing.words = arg != "off",
                        "linked" => {
                            let servers = arg.parse().unwrap_or(1);
                            pairing::linked_toast(&mut st, "dev-1", Some("Pixel 8"), servers, now);
                        }
                        "off" => st.pairing = pairing::State::default(),
                        _ => println!("pairing  usage: pairing signin [reset]|warning|words [off]|linked [servers]|off"),
                    }
                }
                R::Game(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.trim().split_once(' ') {
                        _ if rest.trim() == "off" => st.game_prompts.clear(),
                        Some((id, name)) => st.game_prompts.push((id.to_string(), Some(name.to_string()))),
                        None if !rest.trim().is_empty() => st.game_prompts.push((rest.trim().to_string(), None)),
                        None => println!("game     usage: game <app id> [name] | game off"),
                    }
                }
                R::Identity(rest) => {
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "claim" => {
                            let name = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
                            st.claim_ask = Some((name, (arg != "never").then_some(now - 3 * 86_400_000)));
                        }
                        "words" => {
                            st.save_words = Some(match arg {
                                "shown" => Some("abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual".into()),
                                _ => None,
                            })
                        }
                        "off" => {
                            st.claim_ask = None;
                            st.save_words = None;
                        }
                        _ => println!("identity usage: claim [never]|words [shown]|off"),
                    }
                }
                #[cfg(target_os = "macos")]
                R::Media(rest) => {
                    thread_local!(static PLAYER: std::cell::RefCell<Option<avplayer::Player>> = Default::default());
                    let (verb, arg) = rest.split_once(' ').unwrap_or((rest.as_str(), ""));
                    PLAYER.with_borrow_mut(|p| match (verb, p.as_ref()) {
                        ("open", _) => *p = avplayer::Player::open(arg, true),
                        ("play", Some(p)) => p.play(),
                        ("pause", Some(p)) => p.pause(),
                        ("seek", Some(p)) => p.seek(arg.parse().unwrap_or(0.0)),
                        ("volume", Some(p)) => p.set_volume(arg.parse::<f32>().unwrap_or(100.0) / 100.0, false),
                        ("state", Some(p)) => {
                            let frame = p.frame().map(|f| (objc2_core_video::CVPixelBufferGetWidth(&f), objc2_core_video::CVPixelBufferGetPixelFormatType(&f)));
                            println!("media    {:?} {:.2}/{:.2}s buffered {:.2} size {:?} playing {} frame {:?}", p.status(), p.time(), p.duration(), p.buffered_end(), p.size(), p.playing(), frame);
                        }
                        _ => println!("media usage: open <path>|play|pause|seek <s>|volume <0-100>|state"),
                    });
                }
                #[cfg(not(target_os = "macos"))]
                R::Media(_) => println!("media: macOS only so far"),
                R::Discord(rest) => {
                    use gryt_core::discord_import::{Count, Dm, LeftOut, Reason, State};
                    let now = now_ms();
                    const DAY: i64 = 86_400_000;
                    let mut st = self.shared.lock().expect("ui state");
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    let left = || {
                        vec![
                            LeftOut { name: "holiday-2023.mov".into(), url: "a".into(), size: Some(312 * 1024 * 1024), reason: Reason::TooLarge },
                            LeftOut { name: "setlist.pdf".into(), url: "b".into(), size: Some(84_000), reason: Reason::NotDownloaded },
                        ]
                    };
                    match verb {
                        "open" => {
                            drop(st);
                            self.open_discord_dialog();
                        }
                        "error" => {
                            if let Some(d) = st.discord_dialog.as_mut() {
                                d.error = Some(arg.to_string());
                            }
                        }
                        "dms" => {
                            let dm = |id: &str, name: &str, m, f, y0: i64| Dm {
                                channel_id: id.into(),
                                name: name.into(),
                                messages: m,
                                files: f,
                                first_at: (y0 - 1970) * 365 * DAY,
                                last_at: now - 3 * DAY,
                            };
                            let d = st.discord_dialog.get_or_insert_with(Default::default);
                            d.dms = vec![dm("1", "kari.nordmann", 2093, 41, 2019), dm("2", "jonas_b", 388, 7, 2021), dm("3", "carlo", 54, 0, 2024)];
                            d.picked = Some("1".into());
                            d.step = 2;
                            d.links_until = Some(if arg == "expired" { now - DAY } else { now + 3 * DAY });
                        }
                        "close" => st.discord_dialog = None,
                        "package" => {
                            drop(st);
                            let (shared, path) = (self.shared.clone(), std::path::PathBuf::from(arg));
                            std::thread::spawn(move || discord_job::read_package(&shared, &path));
                        }
                        "pick" => {
                            if let Some(d) = st.discord_dialog.as_mut() {
                                d.picked = d.dms.iter().find(|x| x.channel_id == arg || x.name == arg).map(|x| x.channel_id.clone());
                            }
                        }
                        "start" => {
                            drop(st);
                            discord_job::start(self.shared.clone());
                        }
                        "next" => {
                            drop(st);
                            self.discord_next();
                        }
                        "receipt" => st.discord_receipt = arg != "off",
                        "job" => {
                            st.discord_owner = st.dm_open.clone();
                            st.discord_job = match arg {
                                "running" | "paused" => Some(State::Running {
                                    paused: arg == "paused",
                                    messages: Count { done: 1840, total: 2093 },
                                    downloaded: Count { done: 30, total: 41 },
                                    sent: Count { done: 22, total: 41 },
                                    bytes_per_second: 1_350_000.0,
                                    finishes_at: Some(now + 12 * 60_000),
                                    limited: true,
                                    links_until: Some(now + 3 * DAY),
                                    peer_added: false,
                                }),
                                "asked" => Some(State::Asked { by: "Kari".into() }),
                                "missing" => Some(State::Missing { files: 41, imported: 39, links_until: None, left_out: left() }),
                                "stopped" => Some(State::Stopped { name: "kari.nordmann".into(), done: 1203, total: 2093 }),
                                "done" => Some(State::Done {
                                    mine: 2093,
                                    theirs: None,
                                    files: 40,
                                    too_large: 1,
                                    first_at: 49 * 365 * DAY,
                                    last_at: now - 3 * DAY,
                                    left_out: left(),
                                }),
                                _ => None,
                            }
                        }
                        _ => println!("discord  usage: open|error <text>|dms [expired]|next|close|receipt [off]|job running|paused|asked|missing|stopped|done|off"),
                    }
                }
                R::Plugins(rest) => {
                    use gryt_core::server_plugins as sp;
                    let mut st = self.shared.lock().expect("ui state");
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "open" => st.plugins_open = true,
                        "close" => st.plugins_open = false,
                        "set" => match serde_json::from_str::<serde_json::Value>(arg) {
                            Ok(v) => st.plugins = sp::announced(&v),
                            Err(e) => println!("plugins  bad json: {e}"),
                        },
                        "panel" => {
                            let (id, json) = arg.split_once(' ').unwrap_or((arg, ""));
                            match serde_json::from_str::<serde_json::Value>(json).map_err(|e| e.to_string()).and_then(|v| sp::read_panel(&v).map_err(str::to_string)) {
                                Ok(p) => st.panels.show(id, &format!("{id} (fake)"), p),
                                Err(e) => println!("plugins  not a panel: {e}"),
                            }
                        }
                        "nopanels" => st.panels.forget(),
                        _ => println!("plugins  usage: open|close|set <json>|panel <id> <json>|nopanels"),
                    }
                }
                R::Notice(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    let host = st.host.clone();
                    match rest.trim() {
                        "off" => st.server_notices.clear(&host),
                        json => match serde_json::from_str::<serde_json::Value>(json) {
                            Ok(v) => println!("notice   kept: {}", st.server_notices.set(&host, &v)),
                            Err(e) => println!("notice   usage: notice <json>|off ({e})"),
                        },
                    }
                }
                R::BugReport(rest) => {
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "open" => {
                            let (kind, draft) = arg.split_once(' ').unwrap_or((arg, ""));
                            if let Some(kind) = gryt_core::bug_report::Kind::parse(kind) {
                                self.open_bug_report(kind, draft, window, cx);
                            }
                        }
                        "fill" => {
                            let field = self.bug_message.clone();
                            let text = arg.to_string();
                            field.update(cx, |f, cx| f.set_text(text, window, cx));
                        }
                        "logs" => self.toggle_bug_logs(),
                        "attached" => self.toggle_bug_details(false),
                        "json" => self.toggle_bug_details(true),
                        "send" => self.send_bug_report(cx),
                        "url" => {
                            self.shared.lock().expect("ui state").reports_url =
                                (!arg.is_empty()).then(|| arg.to_string());
                        }
                        "close" => self.close_bug_report(window, cx),
                        _ => println!("bugreport usage: open bug|feedback [draft]|fill <text>|logs|attached|json|send|url [base]|close"),
                    }
                }
                R::ReportUser(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    match words.as_slice() {
                        ["open", id, nick @ ..] => self.open_report_user(
                            gryt_core::report_user::Target {
                                server_user_id: id.to_string(),
                                nickname: nick.join(" "),
                            },
                            window,
                            cx,
                        ),
                        ["block", id] => {
                            self.shared.lock().expect("ui state").blocked.push(
                                gryt_core::report_user::BlockedPerson {
                                    gryt_user_id: format!("fake:{id}"),
                                    server_user_id: Some(id.to_string()),
                                    nickname: None,
                                    created_at: String::new(),
                                },
                            );
                        }
                        ["unblock"] => self.shared.lock().expect("ui state").blocked.clear(),
                        ["tick"] => self.toggle_report_user_block(),
                        ["fill", ..] => {
                            let text = rest.trim_start().strip_prefix("fill").unwrap_or("").trim().to_string();
                            let field = self.report_reason.clone();
                            field.update(cx, |f, cx| f.set_text(text, window, cx));
                        }
                        ["submit"] => self.submit_report_user(window, cx),
                        ["close"] => self.close_report_user(window, cx),
                        _ => println!("reportuser usage: open <id> <nick>|block <id>|unblock|tick|fill <text>|submit|close"),
                    }
                }
                R::Grid(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    match words[..] {
                        ["fake"] => self.fake_grid(),
                        // What the server says about guests: none, account, both.
                        ["tiers", which] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.identity_tiers = match which {
                                "account" => Some(vec!["account".into()]),
                                "both" => Some(vec!["account".into(), "local".into()]),
                                _ => None,
                            };
                        }
                        ["compare", on] => self.set_grid_compare(on == "on"),
                        ["pair", l, r] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.grid_pair = Some((l.to_string(), r.to_string()));
                        }
                        // The draft only: nothing is sent.
                        ["tick", role, permission] => {
                            let mut st = self.shared.lock().expect("ui state");
                            let current = st.role_drafts.get(role).cloned().unwrap_or_default();
                            let on = !current.iter().any(|p| p == permission);
                            st.role_drafts.insert(
                                role.to_string(),
                                gryt_core::role_grid::with_permission(&current, permission, on),
                            );
                        }
                        ["query", ref text @ ..] => {
                            self.shared.lock().expect("ui state").grid_query = text.join(" ");
                        }
                        _ => println!("grid usage: fake|query|compare|pair|tick"),
                    }
                }
                R::Templates(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    match words[..] {
                        ["load"] => self.refresh_templates(),
                        ["select", id] => self.select_template(id),
                        ["new"] => self.new_template(),
                        ["cancel"] => self.cancel_template(),
                        ["cell", role, permission] => self.click_template_cell(role, permission),
                        ["saving"] => self.shared.lock().expect("ui state").tpl_saving = true,
                        ["name", ref text @ ..] => {
                            self.shared.lock().expect("ui state").tpl_name = text.join(" ");
                        }
                        ["fake"] => self.fake_templates(),
                        _ => println!("tpl usage: fake|load|select|new|cancel|name|cell|saving"),
                    }
                }
                R::Replace(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let field = |w: &str| if w == "1" { 1u8 } else { 0u8 };
                    match words[..] {
                        ["focus", w] => self.focus_replace_field(field(w)),
                        ["pick", w, id] => self.pick_replace_member(field(w), id),
                        ["type", w, ref text @ ..] => {
                            let mut st = self.shared.lock().expect("ui state");
                            let v = text.join(" ");
                            if field(w) == 0 { st.replace_target = v } else { st.replace_new = v }
                        }
                        ["confirm", on] => self.set_replace_confirm(on == "on"),
                        ["go"] => self.replace_user(),
                        ["busy"] => self.shared.lock().expect("ui state").replace_since = Some(now_ms()),
                        ["close"] => self.shared.lock().expect("ui state").replace_open = None,
                        ["open", id] => {
                            let name = self.shared.lock().expect("ui state").members.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_default();
                            self.open_replace_dialog(id, &name);
                        }
                        _ => println!("replace usage: focus|pick|type|confirm|go|busy|close|open <member id>"),
                    }
                }
                R::Invite(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    let tail = |ws: &[&str]| ws.join(" ");
                    match words[..] {
                        ["create"] => self.create_invite(),
                        ["infinite"] => self.toggle_infinite_uses(),
                        ["revoke", code] => self.revoke_invite(code),
                        ["copy", code] => self.copy_invite(code, cx),
                        ["open", on] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.overview.join = if on == "on" {
                                gryt_core::server_overview::JoinPolicy::Open
                            } else {
                                gryt_core::server_overview::JoinPolicy::Invite
                            };
                        }
                        [field, ref value @ ..] => {
                            let mut st = self.shared.lock().expect("ui state");
                            let d = &mut st.invite_draft;
                            let v = tail(value);
                            match field {
                                "max" => d.max_uses = v,
                                "hours" => d.expires_in_hours = v,
                                "code" => d.custom_code = gryt_core::invites::filter_code_input(&v),
                                "note" => d.note = v,
                                "role" => d.grants_role = v,
                                other => println!("invite unknown: {other}"),
                            }
                        }
                        _ => println!("invite usage: max|hours|code|note|role <v>|infinite|create|revoke|copy|open"),
                    }
                }
                R::Hook(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    match words[..] {
                        ["create"] => self.create_webhook(cx),
                        ["load"] => self.refresh_webhooks(cx),
                        ["delete", id] => self.delete_webhook(id, cx),
                        ["copy", id] => self.copy_webhook_url(id, cx),
                        ["blur", id] => self.commit_webhook_name(id, cx),
                        ["channel", id, channel] => self.set_webhook_channel(id, channel, cx),
                        ["name", id, ref text @ ..] => self.type_webhook_name(id, &text.join(" ")),
                        ["fake"] => {
                            let first_text = {
                                let st = self.shared.lock().expect("ui state");
                                st.channels
                                    .iter()
                                    .filter(|c| gryt_core::webhooks::is_text(&c.kind))
                                    .map(|c| c.id.clone())
                                    .collect::<Vec<_>>()
                            };
                            let at = |i: usize| first_text.get(i).cloned().unwrap_or_default();
                            let mut st = self.shared.lock().expect("ui state");
                            st.webhooks = vec![
                                gryt_core::webhooks::Webhook {
                                    webhook_id: "wh_3c9e1f".into(),
                                    token: "Zk8pQ2mVt7RxLc4NbH0sYwJd".into(),
                                    channel_id: at(1),
                                    display_name: "CI".into(),
                                    avatar_file_id: None,
                                    url: None,
                                },
                                gryt_core::webhooks::Webhook {
                                    webhook_id: "wh_a07b44".into(),
                                    token: "Fq3sLm9XpTe2WcRv6NdKyBu1".into(),
                                    channel_id: at(0),
                                    display_name: "Releases".into(),
                                    avatar_file_id: None,
                                    url: None,
                                },
                            ];
                            st.webhooks_loading = false;
                        }
                        _ => println!("hook usage: create|load|delete|copy|blur|name|channel|fake"),
                    }
                }
                R::Role(rest) if matches!(rest.split_whitespace().next(), Some("give" | "take")) => {
                    match rest.split_whitespace().collect::<Vec<_>>()[..] {
                        [verb, member, role] => self.member_role(verb == "give", member, role),
                        _ => println!("role usage: give|take <server user id> <role id>"),
                    }
                }
                R::Role(rest) if matches!(rest.split_whitespace().next(), Some("new" | "name" | "discard")) => {
                    match rest.trim().split_once(' ').unwrap_or((rest.trim(), "")) {
                        ("new", _) => self.new_role(cx),
                        ("discard", _) => self.discard_new_role(),
                        (_, name) => {
                            let f = self.overview_fields.role_name.clone();
                            f.update(cx, |f, cx| f.set_text_quietly(name.to_string(), cx));
                            self.commit_new_role(cx);
                        }
                    }
                }
                R::Role(rest) => {
                    let which = rest.trim();
                    let mut st = self.shared.lock().expect("ui state");
                    st.role_editing =
                        (which != "none" && !which.is_empty()).then(|| which.to_string());
                }
                R::Overview(rest) if rest.trim().starts_with("clearicon") => match rest.trim() {
                    "clearicon yes" => self.clear_icon(),
                    _ => self.shared.lock().expect("ui state").overview.confirm_clear_icon = true,
                },
                R::Overview(rest) => {
                    use gryt_core::server_overview as so;
                    let mut st = self.shared.lock().expect("ui state");
                    let o = &mut st.overview;
                    match rest.split_whitespace().collect::<Vec<_>>()[..] {
                        ["media", checked, video] => {
                            o.media = Some((checked != "off", video != "off"));
                        }
                        ["media", "absent"] => o.media = None,
                        ["emoji", "absent"] => o.external_emojis = None,
                        ["emoji", on] => o.external_emojis = Some(on != "off"),
                        ["join", which] => o.join = so::JoinPolicy::parse(which),
                        ["profanity", mode] => o.profanity = so::Profanity::parse(mode),
                        ["censor", style] => o.censor = so::CensorStyle::parse(style),
                        ["sensitivity", level] => {
                            o.sensitivity = so::Sensitivity::parse(level)
                        }
                        ["limits", a, u, e] => {
                            o.avatar_max_mb = a.to_string();
                            o.upload_max_mb = u.to_string();
                            o.emoji_max_mb = e.to_string();
                        }
                        ["saving"] => o.saving = !o.saving,
                        // The handlers the switches, pickers and fields call.
                        ["toggle", id] => {
                            drop(st);
                            self.toggle_overview(id);
                        }
                        ["pick", which, value] => {
                            drop(st);
                            self.pick_overview(which, value);
                        }
                        ["field", which, ref text @ ..] => {
                            drop(st);
                            let text = text.join(" ");
                            if let Some(f) = self.overview_fields.get(which).cloned() {
                                f.update(cx, |f, cx| f.set_text_quietly(text, cx));
                                self.save_overview_field(which, cx);
                            }
                        }
                        _ => println!("overview usage: media|emoji|join|profanity|censor|sensitivity|limits|saving|toggle <id>|pick <which> <value>|field <which> <text>"),
                    }
                }
                R::Settings(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["close"] => self.close_server_settings(),
                    // How far down the page is scrolled, in pixels.
                    ["scroll", y] => {
                        let y: f32 = y.parse().unwrap_or(0.0);
                        self.settings_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(-y)));
                    }
                    // The permission list this connection holds, so every
                    // rail state can be drawn on one dev server.
                    ["perms", ref names @ ..] => {
                        let mut st = self.shared.lock().expect("ui state");
                        st.permissions =
                            names.iter().map(|n| (*n).to_string()).collect();
                        st.permissions_known = true;
                    }
                    ["discord", ref rest @ ..] => self.discord_debug(rest, cx),
                    ["discordlink", ref rest @ ..] => self.discord_link_debug(rest, cx),
                    ["planwhy"] => self.shared.lock().expect("ui state").plan_why = true,
                    ["plan", mode] => self.shared.lock().expect("ui state").plan_mode = Some(mode.to_string()),
                    // The answer Gryt Cloud would give, since this machine can't ask it.
                    ["cloud", ref json @ ..] => {
                        self.shared.lock().expect("ui state").cloud_usage = gryt_core::cloud::usage_from(json.join(" ").as_bytes());
                    }
                    ["storage", "files", ref rest @ ..] => self.files_debug(rest, cx),
                    ["storage", ref rest @ ..] => self.storage_debug(rest),
                    ["unknown"] => {
                        let mut st = self.shared.lock().expect("ui state");
                        st.permissions.clear();
                        st.permissions_known = false;
                    }
                    [tab] => {
                        self.open_server_settings(tab);
                        let (tab, page) = {
                            let st = self.shared.lock().expect("ui state");
                            (st.server_settings_tab.clone(), st.server_settings_page.clone())
                        };
                        self.set_server_settings_tab(&tab, &page, cx);
                    }
                    [] => self.open_server_settings("overview"),
                    _ => println!("settings usage: [tab]|close|perms <names>|unknown|storage free|age <days>|size <bytes>|where <id|all>|yes|no"),
                },
                R::Group(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["open", id] => self.open_group_dialog(id),
                    ["close"] => self.close_group_dialog(),
                    ["add", id] => {
                        let open = self.shared.lock().expect("ui state").group_open.clone();
                        if let Some(conversation) = open {
                            self.add_to_group(&conversation, id);
                        }
                    }
                    ["leave"] => {
                        let open = self.shared.lock().expect("ui state").group_open.clone();
                        if let Some(conversation) = open {
                            self.leave_group(&conversation);
                        }
                    }
                    ["name", ..] => self.set_group_name(
                        rest.trim_start().trim_start_matches("name").trim(),
                    ),
                    _ => println!("group    usage: open <id>|name <text>|add <id>|leave|close"),
                },
                R::Seal(rest) => {
                    use gryt_core::dm_privacy::{Blocked, Decision, Fix};
                    let parts: Vec<&str> = rest.split_whitespace().collect();
                    match parts[..] {
                        ["warn", fix, ref names @ ..] => {
                            let names: Vec<String> =
                                names.iter().map(|n| (*n).to_string()).collect();
                            self.show_key_warning(
                                &names,
                                if fix == "set-up" { Fix::SetUp } else { Fix::None },
                            );
                        }
                        ["blocked", ref kinds @ ..] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.dm_blocked = kinds
                                .iter()
                                .filter_map(|k| match *k {
                                    "changed" => Some(Blocked::Changed),
                                    "unusable" => Some(Blocked::Unusable),
                                    "no-key" => Some(Blocked::NoKey),
                                    _ => None,
                                })
                                .collect();
                        }
                        [which, ref rest @ ..] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.dm_seal = match which {
                                "on" => Decision::Seal,
                                "off" => Decision::Plaintext,
                                _ => Decision::Unknown,
                            };
                            st.dm_peer_in_clear =
                                rest.first().map(|p| (*p).to_string());
                        }
                        _ => println!("seal     usage: on|off|unknown [peer]|blocked ...|warn ..."),
                    }
                }
                R::FriendStep(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["close"] => self.clear_friend_pending(),
                    ["request", id] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.open_friend_request(&host, id);
                    }
                    ["requestclose"] => self.close_friend_request(),
                    ["step", id] | [id] => self.take_friend_step(id, 0),
                    [n, id] => {
                        self.take_friend_step(id, n.parse().unwrap_or(0))
                    }
                    _ => println!("fb       usage: step <id>|<n> <id>|request <id>|close"),
                },
                R::NewMessage(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["open"] => self.open_new_message(),
                    ["close"] => self.close_new_message(),
                    ["create"] => self.create_group(),
                    ["mode", which] => self.set_new_message_mode(which == "group"),
                    ["find", ..] => {
                        self.set_new_message_query(rest.trim_start().trim_start_matches("find").trim())
                    }
                    ["pick", id] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.toggle_new_message_pick(&host, id);
                    }
                    ["go", id] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.start_direct_message(&host, id);
                    }
                    _ => println!("newmsg   usage: open|close|create|mode|find|pick|go"),
                },
                R::Friend(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["list"] => {
                        let _ = self.commands.send(Command::ListFriends);
                    }
                    // A friend list the dev server cannot produce: there is
                    // no second account here to be friends with.
                    ["fake"] => self.fake_friends(),
                    [action, id] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.friend_action(&host, action, id);
                    }
                    _ => println!("friend   usage: friend list|fake|<action> <id>"),
                },
                R::Contact(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["filtered"] => self.toggle_filtered(),
                    ["clear"] => self.clear_filtered(),
                    // A stranger's message, pushed through the same path a
                    // real `chat:new` takes. The server here has no second
                    // account to send one from.
                    ["try", who] => self.try_contact(who, 1),
                    ["try", who, n] => {
                        self.try_contact(who, n.parse().unwrap_or(1))
                    }
                    [kind, rule] => {
                        let Some(rule) = gryt_core::contact_prefs::Rule::parse(rule) else {
                            println!("contact  unknown rule: {rule}");
                            return;
                        };
                        match kind {
                            "messages" => self.set_contact_global(gryt_core::contact_prefs::Kind::Messages, rule),
                            "calls" => self.set_contact_global(gryt_core::contact_prefs::Kind::Calls, rule),
                            other => println!("contact  unknown: {other}"),
                        }
                    }
                    _ => println!("contact  usage: contact messages|calls <rule>"),
                },
                R::Reencrypt(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.dm_reencrypt = match rest.split_whitespace().collect::<Vec<_>>()[..] {
                        [done, total] => done.parse().ok().zip(total.parse().ok()),
                        _ => None,
                    };
                }
                R::FakeDms(rest) => self.set_fake_dms(rest.trim() != "off"),
                R::Dm(rest) => match rest.split_once(' ') {
                    // `select` is the row being the open one; `open` asks
                    // the server for a conversation with somebody.
                    Some(("select", id)) => self.open_dm(id.trim()),
                    Some(("find", q)) => self.set_dm_query(q.trim()),
                    Some(("hide", id)) => self.hide_dm(id.trim()),
                    Some(("tab", which)) => self.set_dm_tab(which.trim() == "friends"),
                    Some(("pin", id)) => {
                        let mut st = self.shared.lock().expect("ui state");
                        let (host, me) = (st.host.clone(), st.me.clone());
                        let pin = gryt_core::dm_rows::Pin {
                            host,
                            server_user_id: me,
                            conversation_id: id.trim().to_string(),
                        };
                        let on = st.dm_pins.is_pinned(&pin);
                        st.dm_pins.set(&pin, !on);
                    }
                    Some(("open", who)) => {
                        self.note_opening(who.trim());
                        let _ = self.commands.send(Command::OpenDirectMessage {
                            target_server_user_id: who.trim().to_string(),
                        });
                    }
                    _ => match rest.trim() {
                        "hidden" => self.toggle_dm_hidden(),
                        _ => {
                            let _ = self.commands.send(Command::ListDirectMessages);
                        }
                    },
                },
                R::VoiceState(which) => {
                    use gryt_core::voice_lifecycle::Connection;
                    let mut st = self.shared.lock().expect("ui state");
                    st.voice_state = match which.trim() {
                        "connecting" => Connection::Connecting,
                        "connected" => Connection::Connected,
                        "reconnecting" => Connection::Reconnecting,
                        "failed" => Connection::Failed,
                        "access" => Connection::RequestingAccess,
                        _ => Connection::Disconnected,
                    };
                }
                // Only the error. The state is its own signal on the
                // engine too, and setting both here would hide the rule
                // that nothing is said until it stops retrying.
                R::VoiceFail(why) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.voice_error = Some(if why.is_empty() {
                        "reconnect-failed".to_string()
                    } else {
                        why
                    });
                }
                R::Width(what) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.pretend_width = what.trim().parse().ok();
                }
                R::ServerMute(which) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.server_muted = which.trim() == "mic";
                    st.server_deafened = which.trim() == "headset";
                }
                R::Sheet(rest) => {
                    if rest.trim() == "off" {
                        self.close_voice_sheet();
                    } else {
                        self.open_voice_sheet();
                    }
                }
                R::Switched(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.device_switch = (rest.trim() != "off").then(|| {
                        device_switch::Switch {
                            message: "Disconnected: you connected from another device."
                                .into(),
                            new_device: (!rest.trim().is_empty())
                                .then(|| rest.trim().to_string()),
                        }
                    });
                }
                R::Bubble(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    let call = st.in_voice.clone().unwrap_or_default();
                    let (verb, arg) = rest.split_once(' ').unwrap_or((rest.trim(), ""));
                    match verb {
                        "clear" => st.call_bubbles = Default::default(),
                        "typing" => {
                            st.call_bubbles.set_typing(arg.trim(), true, now_ms())
                        }
                        who => {
                            let id = format!("dbg-{}", st.call_bubbles.total);
                            let said = gryt_core::call_bubbles::Said {
                                message_id: &id,
                                conversation_id: &call,
                                sender_id: who,
                                nickname: Some("Them"),
                                text: arg.trim(),
                                raw: arg.trim(),
                                ..Default::default()
                            };
                            if !st.call_bubbles.said(&said, &call, now_ms()) {
                                println!("bubble   turned away: {arg}");
                            }
                        }
                    }
                }
                R::Ring(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    if rest.trim() == "off" || rest.trim().is_empty() {
                        st.ringing = None;
                    } else {
                        let (name, title) = match rest.split_once(' ') {
                            Some((n, t)) => (n.trim(), t.trim()),
                            None => (rest.trim(), rest.trim()),
                        };
                        let from = st
                            .members
                            .iter()
                            .find(|m| m.name == name)
                            .map(|m| m.id.clone())
                            .unwrap_or_else(|| format!("ring-{name}"));
                        st.ringing = Some(incoming_call::Ringing {
                            conversation_id: st.open.clone().unwrap_or_default(),
                            from_id: from,
                            from_nickname: name.to_string(),
                            title: title.to_string(),
                        });
                    }
                }
                R::Tiles(which) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.tile_layout = match which.trim() {
                        "meet" => voice_view::TileLayout::Meet,
                        "large" => voice_view::TileLayout::Large,
                        _ => voice_view::TileLayout::Bento,
                    };
                }
                R::Alone(rest) => {
                    let secs: Option<i64> = rest.trim().parse().ok();
                    let mut st = self.shared.lock().expect("ui state");
                    st.alone_seconds = secs;
                    st.alone_since = None;
                    st.alone_countdown = None;
                }
                R::MarkRead(what) => {
                    let scope = if what.trim() == "server" {
                        Some(gryt_core::mark_read::Scope::Server)
                    } else {
                        let st = self.shared.lock().expect("ui state");
                        let rows = gryt_core::sidebar::flatten(&st.sidebar, &[], false);
                        rows.iter()
                            .find(|r| {
                                r.item.id == what
                                    || r.item.channel_id.as_deref() == Some(what.as_str())
                            })
                            .map(|r| sidebar_menu::Open {
                                at: gpui::point(px(0.0), px(0.0)),
                                item_id: r.item.id.clone(),
                                channel_id: r.item.channel_id.clone(),
                                folder: r.item.kind == gryt_core::sidebar::Kind::Folder,
                                name: String::new(),
                            })
                            .map(|open| sidebar_menu::scope_for(&st, &open))
                    };
                    match scope {
                        Some(scope) => {
                            self.mark_read(&scope);
                            self.close_row_menu();
                        }
                        None => println!("markread no sidebar item {what}"),
                    }
                }
                R::ListMenu(rest) => {
                    let words: Vec<&str> = rest.split_whitespace().collect();
                    if words.first() == Some(&"off") {
                        self.close_list_menu();
                    } else {
                        let at = words
                            .iter()
                            .find_map(|w| w.strip_prefix('@')?.split_once(','))
                            .and_then(|(x, y)| Some(gpui::point(px(x.parse().ok()?), px(y.parse().ok()?))))
                            .unwrap_or(gpui::point(px(120.0), px(400.0)));
                        self.open_list_menu(at);
                        sidebar_menu::open_slot(match words.last() {
                            Some(&"notify") => sidebar_menu::NOTIFY,
                            Some(&"messages") => sidebar_menu::MESSAGES,
                            Some(&"calls") => sidebar_menu::CALLS,
                            _ => 0,
                        });
                    }
                }
                R::Suppress(on) => {
                    let host = self.shared.lock().expect("ui state").host.clone();
                    self.set_suppress_everyone(&host, on);
                }
                R::HideMuted(on) => {
                    let host = self.shared.lock().expect("ui state").host.clone();
                    notify_prefs::set_hide_muted(&host, on);
                }
                R::RailMenu(rest) => {
                    let mut words = rest.split_whitespace();
                    match words.next() {
                        Some("off") => self.close_rail_menu(),
                        Some(ix) => {
                            let at = words
                                .next()
                                .and_then(|xy| xy.strip_prefix('@')?.split_once(','))
                                .and_then(|(x, y)| Some(gpui::point(px(x.parse().ok()?), px(y.parse().ok()?))))
                                .unwrap_or(gpui::point(px(36.0), px(120.0)));
                            self.open_rail_menu(ix.parse().unwrap_or(0), at);
                        }
                        None => println!("railmenu  <ix> [@x,y] | off"),
                    }
                }
                R::AccountMenu(rest) => {
                    let open = rest.trim() != "off";
                    self.close_row_menu();
                    self.close_server_menu();
                    self.shared.lock().expect("ui state").account_menu = open;
                }
                R::PlusMenu(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.split_once(' ') {
                        Some(("stage", paths)) => {
                            drop(st);
                            let paths = paths.split(',').map(std::path::PathBuf::from).collect();
                            self.composer.update(cx, |c, cx| c.stage(paths, cx));
                        }
                        _ => st.plus_menu = match rest.trim() { "off" => false, "on" => true, _ => !st.plus_menu },
                    }
                }
                R::ServerMenu(rest) => match rest.trim() {
                    "off" => self.close_server_menu(),
                    which => {
                        self.close_row_menu();
                        if which == "notify" {
                            sidebar_menu::open_sub();
                        }
                        self.shared.lock().expect("ui state").server_menu = true;
                    }
                },
                R::RowMenu(id) => {
                    // `rowmenu <id> notify` opens the Notifications submenu
                    // too, which a pointer does by hovering. `@x,y` stands in for the pointer.
                    let (id, at) = match id.rsplit_once(" @").and_then(|(bare, xy)| {
                        let (x, y) = xy.split_once(',')?;
                        Some((bare.to_string(), gpui::point(px(x.parse().ok()?), px(y.parse().ok()?))))
                    }) {
                        Some(found) => found,
                        None => (id, gpui::point(px(120.0), px(220.0))),
                    };
                    let id = match id.strip_suffix(" notify") {
                        Some(bare) => {
                            sidebar_menu::open_sub();
                            bare.to_string()
                        }
                        None => id,
                    };
                    let open = {
                        let st = self.shared.lock().expect("ui state");
                        let rows = gryt_core::sidebar::flatten(&st.sidebar, &[], false);
                        // By item id, or by the channel it points at: a
                        // script knows the channel, and the item id only
                        // exists once the server sends a sidebar.
                        rows.iter()
                            .find(|r| {
                                r.item.id == id
                                    || r.item.channel_id.as_deref() == Some(id.as_str())
                            })
                            .map(|r| {
                                let channel_id = r.item.channel_id.clone();
                                let name = match (&channel_id, &r.item.label) {
                                    (Some(c), _) => st
                                        .channels
                                        .iter()
                                        .find(|ch| &ch.id == c)
                                        .map(|ch| ch.name.clone())
                                        .unwrap_or_else(|| c.clone()),
                                    (None, Some(l)) => l.clone(),
                                    (None, None) => r.item.id.clone(),
                                };
                                sidebar_menu::Open {
                                    at,
                                    item_id: r.item.id.clone(),
                                    channel_id,
                                    folder: r.item.kind
                                        == gryt_core::sidebar::Kind::Folder,
                                    name,
                                }
                            })
                    };
                    match open {
                        Some(open) => self.open_row_menu(open),
                        None => println!("rowmenu  no sidebar item {id}"),
                    }
                }
                R::Hide(rest) => {
                    let (id, name) = match rest.split_once(' ') {
                        Some((id, name)) => (id.trim(), name.trim()),
                        None => (rest.trim(), rest.trim()),
                    };
                    self.hide_conversation(id, name);
                }
                R::Thread(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    match verb {
                        "open" => self.open_thread(rest.trim(), None),
                        "status" => self.set_thread_status(rest.trim()),
                        "tag" => self.toggle_thread_tag(rest.trim()),
                        "expand" => self.toggle_thread_expanded(),
                        "close" => self.close_thread(),
                        "retry" => self.reload_thread(),
                        // type <text>: into the thread's own box, focused, so `press enter` sends it
                        "type" => {
                            let field = self.thread_composer.clone();
                            field.update(cx, |f, cx| f.append(rest, window, cx));
                            window.focus(&field.read(cx).focus_handle.clone(), cx);
                        }
                        "send" => self.thread_composer.update(cx, |f, cx| f.submit_now(window, cx)),
                        "new" => self.open_new_topic(window, cx),
                        "title" => {
                            let field = self.topic_title.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "body" => {
                            let field = self.topic_body.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "post" => self.post_topic(cx),
                        "filter" => {
                            use gryt_core::forum::Filter;
                            self.set_forum_filter(match rest.trim() {
                                "unanswered" => Filter::Unanswered,
                                "solved" => Filter::Solved,
                                "closed" => Filter::Closed,
                                "mine" => Filter::Mine,
                                _ => Filter::All,
                            });
                        }
                        "topic" => self.open_topic(rest.trim()),
                        "topictag" => self.toggle_new_topic_tag(rest.trim()),
                        _ => {}
                    }
                }
                R::Tag(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    let (which, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    let owner = if which.trim() == "edit" {
                        forum_tags::Owner::Edit
                    } else {
                        forum_tags::Owner::Create
                    };
                    match verb {
                        "add" => self.add_forum_tag(owner, window, cx),
                        "pop" => self.pop_forum_tag(owner),
                        "type" => {
                            let field = match owner {
                                forum_tags::Owner::Create => self.create_tag.clone(),
                                forum_tags::Owner::Edit => self.edit_tag.clone(),
                            };
                            field.update(cx, |f, cx| f.set_text(text.to_string(), window, cx));
                        }
                        _ => {}
                    }
                }
                R::Sidebar(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    match verb {
                        "folder" => self.open_new_folder(window, cx),
                        "scroll" => {
                            let y: f32 = rest.trim().parse().unwrap_or(0.0);
                            self.channels.set_offset(gpui::point(px(0.0), px(-y)));
                        }
                        "foldername" => {
                            let field = self.folder_name.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "foldergo" => self.create_folder(window, cx),
                        "edit" => self.open_sidebar_edit(rest.trim(), window, cx),
                        "switch" => self.toggle_edit_switch(rest.trim()),
                        "level" => self.pick_edit_option(
                            sidebar_edit::Menu::Level,
                            Some(rest.trim().to_string()),
                        ),
                        "bitrate" => self.pick_edit_option(
                            sidebar_edit::Menu::Bitrate,
                            (rest.trim() != "default").then(|| rest.trim().to_string()),
                        ),
                        "menu" => {
                            let which = match rest.trim() {
                                "level" => Some(sidebar_edit::Menu::Level),
                                "bitrate" => Some(sidebar_edit::Menu::Bitrate),
                                _ => None,
                            };
                            self.shared.lock().expect("ui state").edit_menu = which;
                        }
                        "name" => {
                            let field = self.edit_name.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "label" => {
                            let field = self.edit_label.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "height" => {
                            let field = self.edit_height.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "scope" => self.pick_scope(Some(rest.trim().to_string())),
                        "cell" => {
                            if let Some((role, permission)) = rest.trim().split_once(' ') {
                                self.click_scope_cell(role, permission);
                            }
                        }
                        "scopemenu" => {
                            self.shared.lock().expect("ui state").scope_menu =
                                rest.trim() != "off"
                        }
                        "save" => self.save_edit(cx),
                        "close" => self.close_sidebar_dialogs(window, cx),
                        _ => {}
                    }
                }
                R::Create(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    match verb {
                        "name" => {
                            let field = self.create_name.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "desc" => {
                            let field = self.create_desc.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        "menu" => {
                            let which = match rest.trim() {
                                "folder" => Some(create_channel::Menu::Folder),
                                "level" => Some(create_channel::Menu::Level),
                                _ => None,
                            };
                            self.shared.lock().expect("ui state").create_menu = which;
                        }
                        "folder" => self.pick_create_option(
                            create_channel::Menu::Folder,
                            (!rest.trim().is_empty()).then(|| rest.trim().to_string()),
                        ),
                        "level" => self.pick_create_option(
                            create_channel::Menu::Level,
                            Some(rest.trim().to_string()),
                        ),
                        "go" => self.create_channel(window, cx),
                        "cancel" => self.close_create_channel(window, cx),
                        _ => {}
                    }
                }
                R::NewChannel(line) => {
                    use gryt_core::channel_kind::Kind;
                    let (kind, folder) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    let kind = match kind {
                        "voice" => Kind::Voice,
                        "forum" => Kind::Forum,
                        "automated" => Kind::Automated,
                        _ => Kind::Chat,
                    };
                    let folder = (!folder.trim().is_empty()).then(|| folder.trim().to_string());
                    self.open_create_channel(kind, folder, window, cx);
                }
                R::Emote(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    match verb {
                        "fetch" => {
                            let field = self.import_url.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                            self.fetch_emotes(window, cx);
                        }
                        "pick" => {
                            let at = rest.trim().parse().unwrap_or(0);
                            self.toggle_emote(at, window, cx);
                        }
                        "all" => self.toggle_all_emotes(true, window, cx),
                        "none" => self.toggle_all_emotes(false, window, cx),
                        "import" => self.import_emotes(cx),
                        "clear" => self.clear_import(window, cx),
                        "filter" => {
                            let field = self.import_filter.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
                        }
                        _ => {}
                    }
                }
                R::Embed(line) => {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    let mut st = self.shared.lock().expect("ui state");
                    match verb {
                        "load" => {
                            st.loaded_embeds.insert(rest.to_string());
                        }
                        "trust" => embeds::trust(rest),
                        "drop" => st.dismissing_embed = Some(rest.to_string()),
                        "auto" => prefs::set(&prefs::AUTO_LOAD_EMBEDS, rest != "off"),
                        _ => {}
                    }
                }
                R::Doctor => self.run_doctor(),
                R::PollPost => self.post_poll(window, cx),
                R::Format(name) => {
                    use crate::format_bar::Format;
                    let format = match name.as_str() {
                        "bold" => Some(Format::Bold),
                        "italic" => Some(Format::Italic),
                        "strike" => Some(Format::Strike),
                        "code" => Some(Format::Code),
                        "link" => Some(Format::Link),
                        "h1" => Some(Format::H1),
                        "h2" => Some(Format::H2),
                        "h3" => Some(Format::H3),
                        "list" => Some(Format::List),
                        "olist" => Some(Format::Olist),
                        "quote" => Some(Format::Quote),
                        _ => None,
                    };
                    if let Some(format) = format {
                        let composer = self.composer.clone();
                        composer.update(cx, |c, cx| c.format(format, window, cx));
                    }
                }
                R::Select { from, to } => {
                    let composer = self.composer.clone();
                    composer.update(cx, |c, cx| c.select(from, to, cx));
                    window.focus(&composer.read(cx).focus_handle.clone(), cx);
                }
                R::Playing(json) => {
                    if let Ok(card) = serde_json::from_str::<serde_json::Value>(&json) {
                        let _ = self.commands.send(Command::Playing(card));
                    }
                }
                R::PollFill { question, options } => {
                    let field = self.poll_question.clone();
                    field.update(cx, |f, cx| f.set_text(question, window, cx));
                    for (field, text) in self.poll_options.iter().zip(options) {
                        field.update(cx, |f, cx| f.set_text(text, window, cx));
                    }
                }
                R::Poll { question, options } => {
                    if let Some(conversation_id) =
                        self.shared.lock().expect("ui state").open.clone()
                    {
                        let _ = self.commands.send(Command::Poll {
                            conversation_id,
                            question,
                            options,
                            multi: false,
                            anonymous: false,
                            ends_in_seconds: None,
                            allowed_roles: None,
                        });
                    }
                }
                R::Menu { message, file } => {
                    // Near the middle, so the menu is on screen wherever the
                    // row happens to be.
                    self.open_menu(gpui::point(px(420.0), px(300.0)), &message, file);
                }
                R::Type(text) => {
                    // Whichever field has the caret, so this drives the
                    // picker's search box while it is open.
                    let (picking, settings, words) = {
                        let st = self.shared.lock().expect("ui state");
                        (st.picking_for.is_some(), st.user_settings.is_some(), st.pairing.words)
                    };
                    let focused = [self.recovery_input.clone(), self.theme_import_input.clone(), self.auth_issuer_input.clone(), self.auth_identity_input.clone()].into_iter().find(|f| f.read(cx).focus_handle.is_focused(window));
                    let field = if let Some(f) = focused {
                        f
                    } else if words {
                        self.pairing_words.clone()
                    } else if picking {
                        self.emoji_search.clone()
                    } else if settings {
                        self.settings_search.clone()
                    } else {
                        self.composer.clone()
                    };
                    field.update(cx, |c, cx| c.set_text(text, window, cx));
                    window.focus(&field.read(cx).focus_handle.clone(), cx);
                }
                R::Suggest(by) => {
                    let composer = self.composer.clone();
                    composer.update(cx, |c, cx| match by {
                        0 => {
                            let at = c.highlighted();
                            c.pick_suggestion(at, window, cx);
                        }
                        n => c.step_suggestion_by(n, cx),
                    });
                }
                R::Picker(id) => self.toggle_picker(&id, window, cx),
                R::Hover(id) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.hovering = (!id.is_empty()).then_some(id);
                }
                R::MlsDiagnose(path) => {
                    let st = self.shared.lock().expect("ui state");
                    if let (Some(conversation_id), Some(mls)) = (st.dm_open.clone(), st.mls.clone()) {
                        let _ = mls.send(mls_desktop::Job::Diagnose { conversation_id, path });
                    }
                }
                R::MlsProblem(what) => {
                    let mut st = self.shared.lock().expect("ui state");
                    let Some(id) = st.dm_open.clone() else { continue };
                    let p = st.dm_problems.entry(id).or_default();
                    match what.split_once(' ').unwrap_or((what.as_str(), "")) {
                        ("undecryptable", n) => p.undecryptable = n.parse().unwrap_or(1),
                        ("lost", reason) => p.lost = Some(gryt_core::mls_notice::Lost::from_reason(reason)),
                        ("removed", _) => st.dm_device_removed = true,
                        _ => {
                            *p = Default::default();
                            st.dm_device_removed = false;
                        }
                    }
                }
                R::Pointer(at) => {
                    let n: Vec<f32> = at.split_whitespace().filter_map(|v| v.parse::<f32>().ok()).collect();
                    // `x y` moves the pointer; `x y delta` pinches there.
                    let held = ["press", "hold", "release"].iter().position(|w| at.starts_with(w));
                    let input = if let (Some(step), &[x, y]) = (held, &n[..]) {
                        // `press x y`, `hold x y`, `release x y`: a drag one step at a time, to look at partway.
                        let (position, button) = (gpui::point(px(x), px(y)), gpui::MouseButton::Left);
                        Some(match step {
                            0 => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }),
                            1 => gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: Some(button), modifiers: Default::default() }),
                            _ => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: 1, ..Default::default() }),
                        })
                    } else { match n[..] {
                        // `x y scroll dy`: the wheel there, dy pixels down.
                        [x, y, dy] if at.contains("scroll") => Some(gpui::PlatformInput::Scroll(gpui::ScrollEvent { position: gpui::point(px(x), px(y)), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-dy))), ..Default::default() })),
                        [x, y, delta] => Some(gpui::PlatformInput::Pinch(gpui::PinchEvent { position: gpui::point(px(x), px(y)), delta, ..Default::default() })),
                        [x, y] => Some(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: gpui::point(px(x), px(y)), pressed_button: None, modifiers: Default::default() })),
                        _ => None,
                    } };
                    if let Some(input) = input {
                        // After this update, since the event lands back in this view.
                        window.defer(cx, move |window, cx| {
                            window.dispatch_event(input, cx);
                        });
                    }
                    // `drag x1 y1 x2 y2 ms`: pressed at one point, moved to the other over `ms`, let go.
                    if let (&[x1, y1, x2, y2, ms], true) = (&n[..], at.starts_with("drag")) {
                        let handle = window.window_handle();
                        let button = gpui::MouseButton::Left;
                        cx.spawn(async move |_, cx| {
                            let at = |t: f32| gpui::point(px(x1 + (x2 - x1) * t), px(y1 + (y2 - y1) * t));
                            let send = |input: gpui::PlatformInput, cx: &mut gpui::AsyncApp| {
                                let _ = handle.update(cx, |_, window, cx| {
                                    window.dispatch_event(input, cx);
                                });
                            };
                            send(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position: at(0.0), click_count: 1, ..Default::default() }), cx);
                            let steps = (ms / 16.0).max(1.0) as u32;
                            for i in 1..=steps {
                                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                                let position = at(i as f32 / steps as f32);
                                send(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: Some(button), modifiers: Default::default() }), cx);
                            }
                            send(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position: at(1.0), click_count: 1, ..Default::default() }), cx);
                        })
                        .detach();
                    }
                    // `x y click`: a left click there, down then up.
                    if let ([x, y], true) = (&n[..], at.trim_end().ends_with("click")) {
                        let position = gpui::point(px(*x), px(*y));
                        let button = gpui::MouseButton::Left;
                        window.defer(cx, move |window, cx| {
                            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
                        });
                    }
                }
                R::Older => self.load_older(),
                R::Newer => self.load_newer(),
                R::Present => self.jump_to_present(),
                R::JoinVoice(id) => self.join_voice(&id),
                R::LeaveVoice => self.hang_up(),
                R::Mute(on) => self.set_muted(on),
                R::Deafen(on) => self.set_deafened(on),
                R::Step(by) => self.step_channel(by),
                R::StepServer(by) => self.step_server(by),
                R::Sound(which) => match which.as_str() {
                    "message" => sounds::message_arrived(),
                    "ring" => sounds::test_ring(),
                    _ => {}
                },
                R::MoreMenu => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.more_menu = !st.more_menu;
                }
                R::LeftList(what) => {
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (side, what) = match what.strip_prefix("right ") {
                        Some(rest) => (side_fold::Side::Right, rest),
                        None => (side_fold::Side::Left, what.as_str()),
                    };
                    let fold = side_fold::of(&mut st, side);
                    match what {
                        "pin" => fold.toggle_pin(now),
                        "enter" => fold.enter(now),
                        "leave" => fold.leave(now),
                        _ => {}
                    }
                }
                R::Quit => {
                    tray::stop();
                    cx.quit();
                }
                R::Shot(path) => shot(path, window, cx),
                R::Tree(path) => tree(path, window, cx),
                R::A11y(path) => a11y_tree(path, window, cx),
            }
        }
        let _ = window;
    }

    fn tick(&mut self) {
        // Gryt has one toaster for every server, so a background server's
        // toasts move to the one on screen.
        for server in self.servers.iter().filter(|s| !Arc::ptr_eq(&s.shared, &self.shared)) {
            let moved = std::mem::take(&mut server.shared.lock().expect("ui state").toasts);
            if !moved.is_empty() {
                let mut st = self.shared.lock().expect("ui state");
                for toast in moved {
                    toasts::push(&mut st, toast);
                }
            }
        }
        // Dropped on a frame rather than on a timer. The window redraws while
        // a toast is up, so the only frames this misses are ones where there
        // is nothing on screen to be stale.
        {
            let mut st = self.shared.lock().expect("ui state");
            if !st.toasts.is_empty() {
                toasts::expire(&mut st, now_ms());
            }
            tour::tick(&mut st);
            // The dialog's `setTimeout(ANSWER_MS)`. On a frame rather than a
            // timer, like the toasts: the window redraws while the dialog is
            // up, and a dead server has nothing else to wake this.
            if st.new_message_deadline.is_some() {
                settle_new_message(&mut st);
            }
            if !st.report_waiting.is_empty() {
                for _ in st.report_waiting.expired(now_ms()) {
                    let line = toasts::line(
                        "report-user",
                        gryt_core::report_user::TOO_OLD,
                        toasts::Tone::Bad,
                        now_ms(),
                    );
                    toasts::push(&mut st, line);
                }
            }
        }
        {
            // `useCallClock(live, key)`: the clock starts when audio is
            // actually flowing, not when the seat was taken. A route
            // answering is what "live" means here.
            let live = self.real_voice && self.routed;
            let engine = match self.voice_state() {
                VoiceState::Flowing => "voice engine live",
                VoiceState::Spawned => "engine idle, no route",
                VoiceState::Synthetic => "halos simulated",
            };
            self.shared.lock().expect("ui state").engine = engine;
            let mut st = self.shared.lock().expect("ui state");
            // `peerConnectedSettles`: a route answering settles a call that
            // is on its way in, and nothing reports it twice.
            if live
                && gryt_core::voice_lifecycle::peer_connected_settles(st.voice_state)
            {
                st.voice_state = gryt_core::voice_lifecycle::Connection::Connected;
                sounds::voice(sounds::Voice::Connect);
            }
            match (st.in_voice.is_some() && live, st.call_since) {
                (true, None) => st.call_since = Some(now_ms()),
                (false, Some(_)) => st.call_since = None,
                _ => {}
            }
        }
        self.tick_alone();
        self.tick_peer_sounds();
        self.tick_hang_ups();
        self.tick_removals();
        self.tick_voice_life();
        {
            // `useCallBubbles`' timers, off the frame clock rather than one
            // `setTimeout` per bubble.
            let mut st = self.shared.lock().expect("ui state");
            if !st.call_bubbles.bubbles.is_empty() || !st.call_bubbles.typing.is_empty() {
                st.call_bubbles.expire(now_ms());
            }
        }
        // The voice AFK watch runs only while in a call, and joining counts as activity.
        let in_call = self.shared.lock().expect("ui state").in_voice.is_some();
        match (in_call, self.voice_afk.is_some()) {
            (true, false) => {
                self.voice_afk = Some(gryt_core::voice_afk::VoiceAfk::joined(now_ms()));
                self.silence = Some(gryt_core::mic_silence::SilenceWatch::default());
            }
            (false, true) => {
                self.voice_afk = None;
                self.silence = None;
                self.warned_silent = false;
                toasts::dismiss(&mut self.shared.lock().expect("ui state"), gryt_core::mic_silence::TOAST_ID);
            }
            _ => {}
        }
        let minutes = self.afk_minutes;
        if self.voice_afk.as_mut().and_then(|w| w.check(now_ms(), minutes)).is_some() {
            self.push_voice_state();
        }
        // `fetchChannelScopes` gives up after 4 seconds, and then a move goes as it is.
        let verdict = {
            let mut st = self.shared.lock().expect("ui state");
            let waiting = st.folder_move.as_ref().is_some_and(|m| !m.asking);
            let action = st.folder_move_action.take().or_else(|| (waiting && now_ms() - self.folder_move_asked > 4000).then_some("none"));
            match action {
                Some("ask") => {
                    if let Some(m) = st.folder_move.as_mut() {
                        m.asking = true;
                    }
                    None
                }
                Some(a) if waiting => Some(a == "follow"),
                _ => None,
            }
        };
        if let Some(follow) = verdict {
            self.answer_folder_move(Some(follow));
        }
        // The Audio page reads the devices once each time it opens, as `getDevices` on mount.
        let on_audio = {
            let mut st = self.shared.lock().expect("ui state");
            let open = st.user_settings.as_deref().map(gryt_core::user_settings::resolve) == Some(("sound-video", Some("audio")));
            if open && !self.audio_devices_asked {
                (st.mic_name, st.speaker_name) = user_store_file::devices();
            }
            open
        };
        if on_audio && !self.audio_devices_asked {
            self.ask_devices();
        }
        if audio_devices::default_changed() {
            self.ask_devices();
            let (mic, speaker) = user_store_file::devices();
            if mic.is_empty() || speaker.is_empty() {
                self.restart_engine();
            }
        }
        // The page opens the mic with no call, as `useMicrophone(true)` does, and a call takes over.
        let in_call = self.shared.lock().expect("ui state").in_voice.is_some();
        let monitor = match (on_audio && !in_call, self.test_mic) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        if monitor != self.monitor_sent {
            self.monitor_sent = monitor;
            self.engine.send(&format!("monitor {monitor}"));
            if monitor == 0 {
                let mut st = self.shared.lock().expect("ui state");
                st.gate_level = None;
                st.meter_shown = 0.0;
            }
        }
        self.audio_devices_asked = on_audio;
        let mut levels: Option<std::collections::HashMap<u32, f32>> = None;
        let mut rtt: Option<std::collections::HashMap<u32, f32>> = None;
        let mut helper_exited = false;
        while let Ok(line) = self.engine.rx.try_recv() {
            let r = match line {
                voice::Line::Report(r) => r,
                // `started 0` is the engine turning the start line down, and nothing else says so.
                voice::Line::Started(ok) => {
                    println!("engine   started {}", u8::from(ok));
                    continue;
                }
                voice::Line::Device { capture, name } => {
                    if capture { self.listing.0.push(name) } else { self.listing.1.push(name) }
                    continue;
                }
                voice::Line::DevicesDone => {
                    let listed = std::mem::take(&mut self.listing);
                    let (mics, speakers) = audio_devices::list().unwrap_or(listed);
                    self.set_devices(mics, speakers);
                    continue;
                }
                voice::Line::Exited => {
                    helper_exited = true;
                    continue;
                }
            };
            {
                let mut st = self.shared.lock().expect("ui state");
                st.mic_db = r.mic_db;
                st.mic_raw_db = r.raw_db.unwrap_or(r.mic_db);
                st.gate_level = r.gate_level;
                if let Some(g) = r.gate_level {
                    st.meter_shown = gryt_core::audio_levels::smooth(st.meter_shown, g);
                }
            }
            if r.mic_speaking {
                self.voice_activity();
            }
            if let (Some(watch), Some(raw)) = (self.silence.as_mut(), r.raw_db) {
                use gryt_core::mic_silence as ms;
                match watch.tick(now_ms(), ms::has_signal(raw)) {
                    Some(true) if !self.warned_silent && !crate::prefs::MIC_SILENT_DISMISSED.load(std::sync::atomic::Ordering::Relaxed) => {
                        // Once per visit: a headset that gates its own noise floor sends silence between sentences.
                        self.warned_silent = true;
                        let mut st = self.shared.lock().expect("ui state");
                        let mut toast = toasts::line(ms::TOAST_ID, ms::TOAST_TEXT, toasts::Tone::Plain, now_ms());
                        toast.until = now_ms() + ms::TOAST_MS;
                        toast.stacked = true;
                        toast.action = Some((ms::OPEN_SETTINGS.into(), toasts::Action::SoundSettings));
                        toast.second = Some((ms::DONT_SHOW_AGAIN.into(), toasts::Action::SilenceMicWarning));
                        toasts::push(&mut st, toast);
                    }
                    Some(false) => toasts::dismiss(&mut self.shared.lock().expect("ui state"), ms::TOAST_ID),
                    _ => {}
                }
            }
            // Route >= 0 is the engine saying one of the offered addresses
            // answered, which is the only honest signal that this is audio.
            if r.route >= 0 && self.real_voice && !self.routed {
                self.routed = true;
                // Said once, on stdout, because this is the moment the whole
                // chain is proven and a window cannot be read from a script.
                println!("routed   address {} answered, mic {:.1} dBFS", r.route, r.mic_db);
            }
            call_stats::note_rtt(&r.rtt);
            call_stats::note_worst(&r.rtt, &r.buffered);
            rtt = Some(r.rtt.clone());
            levels = Some(r.levels.clone());
        }
        if helper_exited {
            eprintln!("engine   helper exited");
            self.restart_engine();
        }
        let mut shared = self.shared.lock().expect("ui state");
        let senders: Vec<Option<u32>> = shared.members.iter().map(|m| shared.sender_of(&m.id)).collect();
        if let Some(rtt) = rtt {
            let by_member = shared.members.iter().zip(&senders).filter_map(|(m, id)| Some((m.id.clone(), *rtt.get(&(*id)?)?))).collect();
            shared.peer_rtt = by_member;
        }
        if shared.senders_seen != self.senders_applied {
            self.senders_applied = shared.senders_seen;
            // `applyUserGains` again, since the ids it keys by have moved.
            self.gains = shared.user_volumes.iter().filter_map(|(m, v)| Some((shared.sender_of(m)?, (*v).min(200) as f32 / 100.0))).collect();
            let line = self.gains_line();
            self.engine.send(&format!("gains {line}"));
        }
        for (row, id) in shared.members.iter_mut().zip(senders) {
            if let Some(levels) = &levels {
                row.target = id.and_then(|id| levels.get(&id).copied()).map(unit).unwrap_or(0.0);
            }
            // `SpeakingHalo`'s own step: 0.45 up, 0.1 down. A flat 0.35
            // both ways made a syllable slower to show and the gap between
            // two quicker to close.
            row.level = gryt_core::speaking::smooth(row.level, row.target);
        }
    }

    /// Points this client, and the composer with it, at another server.
    /// `addServer` then `switchToServer`: a session for the host, joining
    /// with the invite when there is one, and the window on it. A host
    /// already in the rail is switched to rather than added twice.
    pub fn add_server(&mut self, host: &str, invite: Option<String>) {
        let ix = self.add_server_quietly(host, invite);
        self.switch_to(ix);
    }

    /// `addServer(…, false)`: in the rail, and the window stays where it is.
    pub fn add_server_quietly(&mut self, host: &str, invite: Option<String>) -> usize {
        let host = gryt_core::invites::normalize_host(host);
        if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
            return ix;
        }
        // The global contact answer is one for every server, so a new one starts with it.
        let contact_prefs = gryt_core::contact_prefs::Stored {
            global: self.shared.lock().expect("ui state").contact_prefs.global,
            servers: Default::default(),
        };
        let dm_key_warnings_off = local_store::get_item(gryt_core::user_settings::KEY_WARNINGS_OFF_KEY).as_deref() == Some("1");
        let shared = Arc::new(Mutex::new(Shared { status: "starting".into(), contact_prefs, dm_key_warnings_off, ..Default::default() }));
        let (tx, rx) = unbounded_channel();
        spawn_session(
            host.clone(),
            self.session.secure,
            self.session.nickname.clone(),
            invite,
            self.session.secret.clone(),
            shared.clone(),
            rx,
            self.session.voice_grants.clone(),
            None,
            tx.clone(),
        );
        user_store_file::save_server(&host, "");
        self.servers.push(Server { host, shared, commands: tx });
        push_contact_prefs(self.servers.last().expect("just pushed"));
        let _ = self.servers.last().expect("just pushed").commands.send(Command::SetBackground(away::current()));
        // The first one has nothing to stay put on: the window was on the no-servers placeholder.
        if self.servers.len() == 1 {
            self.switch_to(0);
        }
        self.servers.len() - 1
    }

    /// The `--secret` every added server joins with, or none for a guest on the stored seed.
    pub fn join_key(&self) -> Option<String> {
        self.session.secret.clone()
    }

    /// A notification's click: its server, then its channel, as Gryt's `notification-click` does.
    fn open_from_notification(&mut self, host: &str, channel: &str) {
        let Some(ix) = self.servers.iter().position(|s| s.host == host) else { return };
        self.switch_to(ix);
        self.shared.lock().expect("ui state").panel = Panel::None;
        self.open_channel(channel);
    }

    /// `switchToServer`: picking a server leaves direct messages, the one you were on included.
    fn leave_dms(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if st.panel == Panel::Messages {
            st.panel = Panel::None;
        }
    }

    fn switch_to(&mut self, ix: usize) {
        let Some(server) = self.servers.get(ix) else {
            return;
        };
        self.active = ix;
        self.shared = server.shared.clone();
        self.commands = server.commands.clone();
        let mut target = self.target.lock().expect("active target");
        target.shared = server.shared.clone();
        target.commands = server.commands.clone();
    }

    /// The server the call is on, which stays put while you look at another one. The active one without a call.
    fn call_server(&self) -> (Arc<Mutex<Shared>>, UnboundedSender<Command>) {
        self.servers
            .iter()
            .find(|s| s.shared.lock().expect("ui state").in_voice.is_some())
            .map_or_else(|| (self.shared.clone(), self.commands.clone()), |s| (s.shared.clone(), s.commands.clone()))
    }

    /// `useJumpToMessage`: a loaded message is scrolled to and marked for five seconds. One that
    /// isn't is looked for in older pages, up to 20, paced under the server's chat:fetch limit.
    pub fn jump_to_message(&mut self, message_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let dm = match (st.panel, st.dm_open.as_ref(), st.mls.is_some()) {
            (Panel::Messages, Some(id), true) => st.dm_messages.get(id),
            _ => None,
        };
        let in_dm = dm.is_some();
        let Some(ix) = dm.unwrap_or(&st.messages).iter().position(|m| m.message_id == message_id) else {
            // A DM's archive is all here, so there's nothing older to load.
            if in_dm || (st.exhausted && st.present.is_none()) {
                st.pending_jump = None;
                self.jump_search = None;
                toasts::push(&mut st, toasts::line(JUMP_TOAST, JUMP_NOT_FOUND, toasts::Tone::Bad, now_ms()));
                return;
            }
            st.pending_jump = Some(message_id.to_string());
            // `openAt` first: one fetch for the page around it. Paging back is for a server without `around`.
            if self.window_tried.as_deref() != Some(message_id) {
                self.window_tried = Some(message_id.to_string());
                if let Some(conversation_id) = st.open.clone() {
                    st.opening_at = Some((message_id.to_string(), now_ms() + JUMP_OPEN_TIMEOUT_MS));
                    let _ = self.commands.send(Command::FetchAround { conversation_id, limit: PAGE, around: message_id.to_string() });
                    return;
                }
            }
            if self.jump_search.as_ref().is_none_or(|(id, ..)| id != message_id) {
                self.jump_search = Some((message_id.to_string(), st.open.clone(), 0, 0));
                toasts::push(&mut st, toasts::line(JUMP_TOAST, "Looking further back\u{2026}", toasts::Tone::Plain, now_ms()));
            }
            return;
        };
        if self.jump_search.take().is_some() {
            toasts::dismiss(&mut st, JUMP_TOAST);
        }
        self.window_tried = None;
        st.pending_jump = None;
        st.jump_mark = Some((message_id.to_string(), now_ms() + JUMP_MARK_MS));
        drop(st);
        self.messages.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.0) });
        self.centre_on = Some((ix, 10));
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(JUMP_MARK_MS as u64 + 20));
            wake();
        });
    }

    /// `scrollIntoView({ block: "center" })` once the row has bounds, and a waiting jump once its history is in.
    fn settle_jump(&mut self, view: &Shared) {
        self.advance_jump(view);
        let Some((ix, tries)) = self.centre_on else { return };
        let off = self.messages.bounds_for_item(ix).map(|row| row.center().y - self.messages.viewport_bounds().center().y);
        if let Some(off) = off {
            self.messages.scroll_by(off);
        }
        self.centre_on = (tries > 0 && off.is_none_or(|o| o.abs() > px(1.0))).then(|| (ix, tries - 1));
        if self.centre_on.is_some() {
            ANIMATE_UNTIL.fetch_max(now_ms() + 100, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// A waiting jump: shown once its message is in, waiting on an `around` answer until that times
    /// out, then paging back. Called from the frame timer too, since a covered window doesn't render.
    fn advance_jump(&mut self, view: &Shared) {
        let Some(id) = view.pending_jump.clone() else {
            self.window_tried = None;
            return;
        };
        if view.messages.iter().any(|m| m.message_id == id) {
            self.jump_to_message(&id);
        } else if let Some((_, until)) = view.opening_at {
            if now_ms() > until {
                self.shared.lock().expect("ui state").opening_at = None;
            }
        } else if self.jump_search.is_none() {
            self.jump_to_message(&id);
        } else {
            self.search_older(view);
        }
    }

    /// One more older page while a jump is looking, until it shows, the history ends or 20 pages
    /// have gone. A search belongs to the conversation it started in.
    fn search_older(&mut self, view: &Shared) {
        let Some((_, conversation, pages, last_at)) = self.jump_search.clone() else { return };
        let give_up = |c: &mut Client, text: Option<&str>| {
            c.jump_search = None;
            c.window_tried = None;
            let mut st = c.shared.lock().expect("ui state");
            st.pending_jump = None;
            match text {
                Some(t) => toasts::push(&mut st, toasts::line(JUMP_TOAST, t, toasts::Tone::Bad, now_ms())),
                None => toasts::dismiss(&mut st, JUMP_TOAST),
            }
        };
        if view.open != conversation {
            return give_up(self, None);
        }
        if view.loading_older {
            return;
        }
        if view.exhausted || pages >= JUMP_MAX_PAGES {
            return give_up(self, Some(JUMP_NOT_FOUND));
        }
        // Rendering stops when nothing changes, so this keeps a frame coming until the next page.
        ANIMATE_UNTIL.fetch_max(now_ms() + JUMP_PAGE_GAP_MS + 50, std::sync::atomic::Ordering::Relaxed);
        if now_ms() < last_at + JUMP_PAGE_GAP_MS {
            return;
        }
        self.jump_search = Some((view.pending_jump.clone().unwrap_or_default(), conversation, pages + 1, now_ms()));
        self.load_older();
    }

    /// Tells the list element what changed, with the smallest splice that is
    /// true. A reset loses the scroll position, so that is only for a
    /// different channel.
    fn sync_list(&mut self, view: &Shared) {
        let len = view.messages.len();
        let first = view.messages.first().map(|m| m.message_id.clone()).unwrap_or_default();
        let last = view.messages.last().map(|m| m.message_id.clone()).unwrap_or_default();
        let now = (view.open.clone(), len, first.clone(), last.clone(), view.revision);
        if now == self.listed {
            return;
        }
        let (was_open, was_len, was_first, was_last, _) = self.listed.clone();
        if was_open != view.open {
            self.messages.reset(len);
        } else if len > was_len && first == was_first {
            self.messages.splice(was_len..was_len, len - was_len);
        } else if len > was_len && last == was_last {
            self.messages.splice(0..0, len - was_len);
        } else {
            self.messages.splice(0..was_len, len);
        }
        self.listed = now;
    }

    /// Moves `by` channels down the text channels. Voice channels are skipped:
    /// arrowing into one would join it, which is not what an arrow key means.
    fn step_channel(&self, by: i32) {
        let (ids, at) = {
            let st = self.shared.lock().expect("ui state");
            let ids: Vec<String> = st
                .channels
                .iter()
                .filter(|c| c.kind != "voice")
                .map(|c| c.id.clone())
                .collect();
            let at = st
                .open
                .as_deref()
                .and_then(|open| ids.iter().position(|id| id == open));
            (ids, at)
        };
        if ids.is_empty() {
            return;
        }
        let next = match at {
            Some(at) => (at as i32 + by).rem_euclid(ids.len() as i32) as usize,
            None => 0,
        };
        self.open_channel(&ids[next]);
    }

    /// `setShowDiscovery(!showDiscovery)`. Opening starts the browse if it
    /// isn't running, and asks the network again.
    /// `reorderServers`: `from` takes `to`'s place, as `arrayMove` does, and the
    /// server on screen stays on screen. The new order is saved.
    pub fn reorder_servers(&mut self, from: &str, to: &str) {
        let (Some(a), Some(b)) = (self.servers.iter().position(|s| s.host == from), self.servers.iter().position(|s| s.host == to)) else {
            return;
        };
        if a == b {
            return;
        }
        let showing = self.servers[self.active].host.clone();
        let moved = self.servers.remove(a);
        self.servers.insert(b, moved);
        self.active = self.servers.iter().position(|s| s.host == showing).unwrap_or(0);
        rail_order::write(&self.servers.iter().map(|s| s.host.clone()).collect::<Vec<_>>());
    }

    /// `orderServerHosts` at launch: the saved order first, anything new after it in join order.
    fn apply_server_order(&mut self) {
        let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
        let order = gryt_core::server_order::order_server_hosts(&hosts, &rail_order::read());
        let mut left = std::mem::take(&mut self.servers);
        for host in order {
            if let Some(i) = left.iter().position(|s| s.host == host) {
                self.servers.push(left.remove(i));
            }
        }
        self.servers.extend(left);
        // The top of the rail opens, unless the last view says otherwise.
        self.switch_to(0);
    }

    /// `useServerSettings`' first focus and `useRememberView`'s restore, once at launch.
    /// A server since removed falls through to the top of the rail.
    fn restore_last_view(&mut self) {
        use gryt_core::last_view::LastView;
        let Some(view) = last_view::read() else { return };
        let host = gryt_core::last_view::last_view_host(Some(&view)).map(str::to_string);
        if let Some(ix) = host.and_then(|h| self.servers.iter().position(|s| s.host == h)) {
            self.switch_to(ix);
        }
        match view {
            LastView::Discovery => self.toggle_discovery(),
            LastView::Dm { conversation_id, .. } => {
                let mut st = self.shared.lock().expect("ui state");
                st.panel = Panel::Messages;
                st.dm_open = conversation_id;
            }
            LastView::Server { .. } => {}
        }
    }

    /// What `useRememberView` writes after every move. An open DM with no messages
    /// is saved as none, since closing the window is leaving it.
    fn current_view(&self) -> gryt_core::last_view::LastView {
        use gryt_core::last_view::LastView;
        let st = self.shared.lock().expect("ui state");
        if st.discovery_opened.is_some() {
            return LastView::Discovery;
        }
        if st.panel == Panel::Messages {
            let written = st.dm_open.clone().filter(|id| {
                dm_feeds::store().for_host(&st.host).iter().any(|c| &c.conversation_id == id && c.last_message_at.is_some())
            });
            return LastView::Dm { host: st.host.clone(), conversation_id: written };
        }
        LastView::Server { host: st.host.clone() }
    }

    pub fn toggle_discovery(&mut self) {
        let mut st = self.shared.lock().expect("ui state");
        st.discovery_opened = match st.discovery_opened {
            Some(_) => None,
            None => {
                discovery::start();
                discovery::rescan();
                discovery::new_visit();
                Some(now_ms())
            }
        };
    }

    /// `openUserSettings(tab)`.
    /// Opens or closes a call bar device menu. Opening asks the engine for its devices again, so
    /// a headset plugged in mid-call is there.
    /// `setCameraEnabled`: from the preview, the same capture starts going out; otherwise it starts.
    #[cfg(target_os = "macos")]
    pub fn set_camera(&mut self, on: bool) {
        let commands = self.call_server().1;
        self.shared.lock().expect("ui state").device_menu = None;
        if !on {
            camera::stop();
            let _ = commands.send(Command::CameraState(false));
            face::stop(&commands);
            return;
        }
        if camera::previewing() {
            camera::go_live();
        } else if let Err(e) = camera::start(&camera_ui::camera_id(), &camera_ui::camera_quality(), camera_ui::camera_fps(), 0, true) {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("camera", e, toasts::Tone::Bad, now_ms()));
            return;
        }
        let _ = commands.send(Command::CameraState(true));
        face::follow(commands);
    }

    /// `setCameraID`. A camera that's running moves onto it.
    pub fn choose_camera(&mut self, id: String) {
        user_store_file::set("cameraID", serde_json::json!(id));
        #[cfg(target_os = "macos")]
        {
            let live = camera::running();
            if live || camera::previewing() {
                let _ = camera::start(&id, &camera_ui::camera_quality(), camera_ui::camera_fps(), 0, live);
                if live {
                    face::follow(self.call_server().1);
                }
            }
        }
    }

    pub fn toggle_device_menu(&mut self, menu: call_devices::Menu) {
        let mut st = self.shared.lock().expect("ui state");
        st.device_select_open = false;
        st.device_menu = if st.device_menu == Some(menu) { None } else { Some(menu) };
        let opened = st.device_menu.is_some();
        if opened {
            (st.mic_name, st.speaker_name) = user_store_file::devices();
        }
        drop(st);
        if opened {
            self.ask_devices();
        }
    }

    /// The system's devices read directly where the OS allows, else the helper's own list.
    pub fn ask_devices(&mut self) {
        match audio_devices::list() {
            Some((mics, speakers)) => self.set_devices(mics, speakers),
            None => self.engine.send("devices"),
        }
    }

    fn set_devices(&mut self, mics: Vec<String>, speakers: Vec<String>) {
        let mut st = self.shared.lock().expect("ui state");
        // `MicMenu` marks what's new since its last open, so only an open menu compares.
        if st.device_menu == Some(call_devices::Menu::Mic) {
            st.fresh_mics = gryt_core::call_devices::fresh(self.mics_seen.as_deref(), &mics);
            self.mics_seen = Some(mics.clone());
        }
        st.mic_devices = mics;
        st.speaker_devices = speakers;
    }

    /// A fresh helper on the current devices. A call in progress gets its `start` line again.
    fn restart_engine(&mut self) {
        let Some(exe) = voice::exe().filter(|_| self.real_voice) else { return };
        let started = voice::restart_allowed().then(|| voice::Engine::spawn(&exe).ok()).flatten();
        let in_call = self.call_server().0.lock().expect("ui state").in_voice.is_some();
        let Some(engine) = started else {
            self.routed = false;
            if in_call {
                self.leave_voice_after_engine_loss();
            }
            return;
        };
        configure_engine(&engine);
        self.engine = engine;
        self.routed = false;
        self.monitor_sent = 0;
        if let (true, Some(start)) = (in_call, voice::last_start()) {
            self.engine.send(&start);
            self.engine.sending(SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed));
            self.call_server().0.lock().expect("ui state").voice_state = gryt_core::voice_lifecycle::Connection::Reconnecting;
        }
    }

    /// The helper is gone and cannot come back, so the call is over rather than shown as up.
    fn leave_voice_after_engine_loss(&mut self) {
        let (call, commands) = self.call_server();
        {
            let mut st = call.lock().expect("ui state");
            st.in_voice = None;
            st.voice_state = gryt_core::voice_lifecycle::Connection::Disconnected;
            st.status = "voice engine stopped".into();
        }
        close_sfu();
        let _ = commands.send(Command::VoiceJoined(false));
    }

    /// `setMicID`, by the device's name. The engine moves a running call onto it.
    pub fn choose_mic(&mut self, name: String) {
        self.engine.send(&format!("mic {name}"));
        user_store_file::set("micID", serde_json::json!(name));
        self.shared.lock().expect("ui state").mic_name = name;
    }

    /// `setOutputDeviceID`, with None for Default.
    pub fn choose_speaker(&mut self, name: Option<String>) {
        let name = name.unwrap_or_default();
        self.engine.send(&format!("speaker {name}"));
        user_store_file::set("outputDeviceID", serde_json::json!(if name.is_empty() { "default" } else { name.as_str() }));
        self.shared.lock().expect("ui state").speaker_name = name;
    }

    /// The invite dialog for a host and code, from a `gryt://invite` link or the debug socket.
    /// `guest` shows it as if this machine weren't on that server yet.
    #[allow(clippy::too_many_arguments)]
    pub fn offer_invite(&mut self, host: &str, code: &str, guest: bool, refused: bool, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let host = gryt_core::invites::normalize_host(host);
        let code = gryt_core::invites::normalize_code(code);
        let already_member = self.servers.iter().any(|s| s.host == host) && !guest;
        self.invite_code.update(cx, |f, cx| f.clear(window, cx));
        self.invite_note.update(cx, |f, cx| f.clear(window, cx));
        self.shared.lock().expect("ui state").invite = Some(invite_accept::Invite {
            host: host.clone(),
            code,
            lookup: gryt_core::invite_dialog::Lookup::Loading,
            already_member,
            invite_required: refused,
            account_required: false,
            awaiting: asked,
            joining: false,
            join_error: String::new(),
        });
        invite_accept::look_up(host, self.shared.clone());
    }

    /// The tray's side of a frame: the window remembered and the close hooked once.
    fn sync_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tray::remember_window();
        if !CLOSE_HOOKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            window.on_window_should_close(cx, |_, cx| {
                if tray::keep_on_close() && tray::hide_window() {
                    return false;
                }
                tray::stop();
                // GPUI on macOS keeps running with no window, and nothing brings one back.
                if cfg!(target_os = "macos") {
                    cx.defer(|cx| cx.quit());
                }
                true
            });
        }
    }

    /// The voice state shown and whatever the menu asked for done, from the frame timer, since a
    /// hidden window doesn't render.
    fn tick_tray(&mut self, cx: &mut Context<Self>) {
        let (state, muted, deafened) = {
            // The rail's names live on the server on screen; the call may be on another.
            let rail = self.shared.lock().expect("ui state").rail_servers.clone();
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            let name = rail.iter().find(|(h, _)| *h == st.host).map(|(_, n)| n.clone());
            let state = gryt_core::tray::VoiceState { in_voice: st.in_voice.is_some(), muted: st.muted, deafened: st.deafened, server_name: name };
            (state, st.muted, st.deafened)
        };
        tray::show(state);
        for command in tray::take() {
            match command {
                gryt_core::tray::Command::ToggleMute => self.set_muted(!muted),
                gryt_core::tray::Command::ToggleDeafen => self.set_deafened(!deafened),
                gryt_core::tray::Command::Quit => {
                    tray::stop();
                    cx.quit();
                }
                gryt_core::tray::Command::ToggleWindow => tray::toggle_window(),
            }
        }
    }

    /// What the background hook caught: an action pressed, or a mouse button for the action
    /// that's listening for its combo.
    fn sync_hotkeys(&mut self, cx: &mut Context<Self>) {
        if hotkeys::set_ptt_mode(self.push_to_talk_now()) {
            // Entering push to talk starts closed, and leaving it can't strand a held key.
            self.ptt_held = false;
            user_store_file::set(gryt_core::push_to_talk::INPUT_MODE_KEY, serde_json::json!(gryt_core::push_to_talk::input_mode(self.push_to_talk)));
            self.apply_sending();
        }
        match (global_hotkeys::take_caught(), hotkeys::listening()) {
            (Some(combo), Some(i)) => {
                hotkeys::listen(None);
                hotkeys::set(i, combo, cx);
            }
            (Some(combo), None) if ptt_modal::open() => ptt_modal::capture(combo),
            _ => {}
        }
        for action in global_hotkeys::take_released() {
            if action == hotkeys::PTT && self.ptt_held {
                self.ptt_held = false;
                self.apply_sending();
                cx.notify();
            }
        }
        for action in global_hotkeys::take() {
            if action == hotkeys::PTT {
                if !self.ptt_held {
                    self.ptt_held = true;
                    self.apply_sending();
                    cx.notify();
                }
                continue;
            }
            println!("hotkeys  {}", gryt_core::hotkeys::ACTIONS.get(action).map_or("?", |a| a.0));
            let (muted, deafened) = {
                let st = self.shared.lock().expect("ui state");
                (st.muted, st.deafened)
            };
            match action {
                0 => self.set_muted(!muted),
                1 => self.set_deafened(!deafened),
                _ => self.hang_up(),
            }
            cx.notify();
        }
    }

    pub fn open_user_settings(&self, tab: &str) {
        self.shared.lock().expect("ui state").user_settings = Some(tab.to_string());
    }

    fn clear_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_search.update(cx, |f, cx| f.clear(window, cx));
    }

    /// Switches to the server at `host`, if it's one of this client's.
    pub fn go_to_host(&mut self, host: &str) {
        if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
            self.switch_to(ix);
        }
    }

    fn step_server(&mut self, by: i32) {
        if self.servers.len() < 2 {
            return;
        }
        let next = (self.active as i32 + by).rem_euclid(self.servers.len() as i32) as usize;
        self.switch_to(next);
    }

    /// Opens a member's card, or closes it if it is already that member's.
    pub fn toggle_card(&self, member_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.card = match st.card.as_deref() {
            Some(open) if open == member_id => None,
            _ => Some(member_id.to_string()),
        };
        st.card_who = false;
        st.card_menu = false;
    }

    /// Puts `@name ` in the composer. That is also what goes on the wire: the
    /// server turns the text into a mention when it stores the message.
    fn mention(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let composer = self.composer.clone();
        let text = format!("@{name} ");
        composer.update(cx, |c, cx| c.append(&text, window, cx));
        window.focus(&composer.read(cx).focus_handle.clone(), cx);
    }

    /// One step louder for one person, to 2x, then back to 1. The engine takes
    /// the whole table on every change, so this sends all of it.
    /// `updateUserVolume`, and `resetUserVolume` at 100: one person's gain
    /// on the engine, by the same slot `bump_gain` uses.
    pub fn set_user_volume(&mut self, member_id: &str, percent: u32) {
        let slot = {
            let mut st = self.shared.lock().expect("ui state");
            if percent == 100 {
                st.user_volumes.remove(member_id);
            } else {
                st.user_volumes.insert(member_id.to_string(), percent.min(200));
            }
            st.sender_of(member_id)
        };
        let Some(id) = slot else { return };
        self.gains.insert(id, percent.min(200) as f32 / 100.0);
        let line = self.gains_line();
        self.engine.send(&format!("gains {line}"));
    }

    /// `gains`: every voice's own volume, and the sound of each share whose slider was moved.
    fn gains_line(&self) -> String {
        self.gains.iter().map(|(id, g)| (*id, *g)).chain(voice_view::share_gains()).map(|(id, g)| format!("{id}={g}")).collect::<Vec<_>>().join(" ")
    }

    /// `ShareTileBar`'s slider: the volume of a share's sound, by its id on the engine.
    pub fn set_share_volume(&mut self, audio: u32, percent: u32) {
        voice_view::set_share_volume(audio, percent);
        let line = self.gains_line();
        self.engine.send(&format!("gains {line}"));
    }

    fn bump_gain(&mut self, member_id: &str) {
        let Some(id) = self.shared.lock().expect("ui state").sender_of(member_id) else {
            return;
        };
        let next = match self.gains.get(&id).copied().unwrap_or(1.0) {
            g if g >= 2.0 => 1.0,
            g => (g + 0.5).min(2.0),
        };
        self.gains.insert(id, next);
        let line = self.gains_line();
        self.engine.send(&format!("gains {line}"));
        self.shared.lock().expect("ui state").status =
            format!("{member_id} at {:.0}%", next * 100.0);
    }

    /// What the pill does: back to the end, and the count goes with it.
    fn jump_to_present(&mut self) {
        leave_window(&mut self.shared.lock().expect("ui state"));
        self.messages.scroll_to_end();
        self.new_below = 0;
    }

    /// `loadNewer`: the page below a window. The scroll position is pinned first, or the list
    /// would follow the new rows to its end and ask for the next page straight away.
    fn load_newer(&self) {
        let (open, newest) = {
            let mut st = self.shared.lock().expect("ui state");
            if st.loading_newer || st.present.is_none() {
                return;
            }
            st.loading_newer = true;
            (st.open.clone(), st.messages.last().and_then(|m| m.fetch_cursor()))
        };
        match (open, newest) {
            (Some(conversation_id), Some(after)) => {
                self.messages.scroll_to(self.messages.logical_scroll_top());
                let _ = self.commands.send(Command::FetchAfter { conversation_id, limit: PAGE, after });
            }
            _ => self.shared.lock().expect("ui state").loading_newer = false,
        }
    }

    /// `CollapsibleText`'s toggle, by row rather than by id: the row is what
    /// the click knows about.
    fn toggle_fold(&self, ix: usize) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(id) = st.messages.get(ix).map(|m| m.message_id.clone()) else {
            return;
        };
        if !st.unfolded.remove(&id) {
            st.unfolded.insert(id);
        }
        st.revision += 1;
    }

    /// `ImageLightbox`: opens on one picture, with the rest of the message's
    /// pictures either side of it.
    fn open_lightbox(&self, files: Vec<String>, at: usize) {
        let mut st = self.shared.lock().expect("ui state");
        st.lightbox = files;
        st.lightbox_at = at;
    }

    fn close_lightbox(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.lightbox.clear();
        st.lightbox_at = 0;
    }


    fn open_menu(&self, at: gpui::Point<gpui::Pixels>, message: &str, file: Option<String>) {
        let mut st = self.shared.lock().expect("ui state");
        st.menu = Some(ContextMenu { at, message: message.to_string(), file });
    }

    fn open_row_menu(&self, open: sidebar_menu::Open) {
        let mut st = self.shared.lock().expect("ui state");
        st.menu = None;
        st.user_menu = None;
        st.server_menu = false;
        st.row_menu = Some(open);
    }

    /// `fakeParticipantOptionsFromSettings`, as the Developer panel builds
    /// it. The rows go in the member list in voice, which is where the grid
    /// reads them from, and nothing is sent to the server.
    pub fn set_fake_participants(&self, count: usize, muted: usize) {
        self.set_fakes(gryt_core::fake_participants::options(count, 0, muted, false, false, true));
    }

    /// All of the Developer panel's fakes: the ones in voice, then the ones
    /// in the server around them.
    pub fn set_fakes(&self, options: Option<gryt_core::fake_participants::Options>) {
        use gryt_core::fake_participants as fake;
        let mut st = self.shared.lock().expect("ui state");
        st.members.retain(|m| !fake::is_participant_id(&m.id));
        let Some(o) = options else {
            return;
        };
        let row = |id: String, name: &str, presence: &str, level: f32| Row {
            id,
            name: name.to_string(),
            tag: None,
            role: "member".into(),
            presence: presence.into(),
            level,
            // The target too, or `tick`'s smoothing pulls it straight back
            // to silence on the next frame.
            target: level,
            avatar: None,
            worn: None,
            banner: None,
            avatar_video: false,
            activity: None,
            game: None,
            tier: String::new(),
            roles: Vec::new(),
            joined_ms: None,
            renames: (None, None),
            fingerprint: None,
            profile: gryt_core::card_generated::card_profile_for(&serde_json::Value::Null, name),
        };
        for ix in 0..o.count {
            // Muted, deafened (the last one) and "They talk" off stay silent.
            // The rest are stepped by index rather than driven, so a shot is
            // stable and one of them shows the halo at full.
            let silent = ix < o.muted || (o.deafened && ix + 1 == o.count) || !o.speak;
            let level = if silent { 0.0 } else { (ix % 4) as f32 / 3.0 };
            st.members.push(row(fake::participant_id(ix), fake::participant_name(ix), "in_voice", level));
        }
        for ix in 0..o.members {
            st.members.push(row(fake::member_id(ix), fake::member_name(ix), fake::member_status(ix), 0.0));
        }
    }

    /// `handleDragEnd`. The drop writes a custom order rather than moving
    /// anybody: who is in the call is the server's business.
    pub fn reorder_tiles(&self, active: &str, over: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.dragging = None;
        let present: Vec<String> = st
            .members
            .iter()
            .filter(|m| m.presence == "in_voice")
            .map(|m| m.id.clone())
            .collect();
        let order = gryt_core::voice_order::ordered(&st.tile_order, &present);
        if let Some(next) = gryt_core::voice_order::drag_end(&order, active, Some(over)) {
            st.tile_order = next;
        }
    }

    /// `onPointerEnter` / `onPointerLeave`. The leave only clears when it
    /// is still this bubble's turn: two of them can report in either order
    /// and the second must not undo the first.
    pub fn hover_bubble(&self, on: Option<&str>, leaving: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match on {
            Some(id) => st.bubble_hover = Some(id.to_string()),
            None if st.bubble_hover.as_deref() == Some(leaving) => st.bubble_hover = None,
            None => {}
        }
    }

    /// `onAction`. Reply and Open both put the chat where that message is;
    /// React opens the picker on it, the way the hover bar's smiley does.
    pub fn bubble_action(
        &mut self,
        kind: &str,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            "reply" => self.reply_to(message_id),
            "react" => self.toggle_picker(message_id, window, cx),
            // `open`: the real one closes the call view and scrolls the chat
            // to that message. The chat is always beside the call here, so
            // this only brings the call panel down to let it through.
            _ => self.set_voice_stop(gryt_core::voice_grip::Stop::Hidden),
        }
    }

    pub fn toggle_capsule_card(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.capsule_card = !st.capsule_card;
    }

    /// `backToCall`: the channel the call is in, brought back on screen.
    pub fn back_to_call(&self) {
        let channel = {
            let mut st = self.shared.lock().expect("ui state");
            st.capsule_card = false;
            st.voice_stop = gryt_core::voice_grip::Stop::At(gryt_core::voice_grip::PRESET_1);
            st.in_voice.clone()
        };
        if let Some(id) = channel {
            self.open_channel(&id);
        }
    }

    pub fn close_device_switch(&self) {
        self.shared.lock().expect("ui state").device_switch = None;
    }

    pub fn answer_call(&mut self) {
        let conversation = {
            let mut st = self.shared.lock().expect("ui state");
            st.ringing.take().map(|r| r.conversation_id)
        };
        if let Some(id) = conversation {
            self.join_voice(&id);
        }
    }

    pub fn decline_call(&self) {
        self.shared.lock().expect("ui state").ringing = None;
    }

    /// `onPointerMove`: the width follows the pointer and the lit mark is
    /// where a release would land.
    pub fn grip_dragged(&self, x: f32) {
        use gryt_core::voice_grip as grip;
        let room = voice_grip_room();
        // `xIn`: the pointer's x inside the middle area, less the 8px that
        // puts the grip in the middle of the gap.
        let at = (x - voice_view::MIDDLE_LEFT - 8.0).round() as i64;
        let mut st = self.shared.lock().expect("ui state");
        st.voice_stop = grip::Stop::At(grip::drag_width(at, room));
        st.grip_target = Some(grip::dragged_stop(at, room));
    }

    /// `onPointerUp`: land on the nearest stop. Nothing to do when the drag
    /// never passed the threshold, since the width never moved.
    pub fn grip_released(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(target) = st.grip_target.take() {
            st.voice_stop = target;
        }
    }

    /// A press with no drag behind it: the same as Enter on the real grip.
    pub fn grip_press(&self) {
        self.cycle_voice_stop(voice_grip_room());
    }

    /// The arrow keys, one mark at a time.
    pub fn grip_step(&self, by: i64) {
        use gryt_core::voice_grip as grip;
        let room = voice_grip_room();
        let mut st = self.shared.lock().expect("ui state");
        let marks = grip::stop_marks(room);
        if let Some(next) = grip::step(&marks, st.voice_stop, by, room) {
            st.voice_stop = next;
        }
    }

    /// `handleMute`: an admin's mute refuses rather than toggling, and says
    /// so. The real bar puts that in a toast with the mic glyph on it.
    /// `useVoiceLifecycle`'s effects, run off the frame clock.
    ///
    /// The connect sound on the change into Connected, where the engine used
    /// to play it partway through the flow. The message when the engine has
    /// stopped trying, not while it still has retries. And the call ending
    /// when the server it is on is gone from the list.
    fn tick_voice_life(&mut self) {
        use gryt_core::voice_lifecycle as life;
        let (message, end_call) = {
            let mut st = self.shared.lock().expect("ui state");
            let state = st.voice_state;
            let in_voice = st.in_voice.clone();
            let host = st.host.clone();
            st.voice_life.remember(Some(&host), in_voice.as_deref());
            if st.voice_life.saw(state) {
                // `playConnect`. No sound engine here; the status line is
                // what this client has to say it with.
                st.status = "voice connected".into();
            }
            let channel = in_voice
                .clone()
                .unwrap_or_else(|| st.voice_life.last_channel.clone());
            let ever = st.voice_life.ever_connected();
            // Peeked rather than taken: the engine sets the error while it
            // is still retrying, and the effect there re-runs when the state
            // reaches DISCONNECTED with that same error still in hand. Taking
            // it on the first tick threw away the reason.
            let message = life::failure_message(
                st.voice_error.as_deref(),
                state,
                &channel,
                ever,
            );
            if message.is_some() {
                st.voice_error = None;
            }
            (message, false)
        };
        if let Some(message) = message {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(
                &mut st,
                toasts::Toast {
                    id: "voice-connection".into(),
                    text: message,
                    action: None,
                    // `duration: 8000`, twice a plain toast's.
                    until: now_ms() + 8_000,
                    tone: toasts::Tone::Bad,
                    stacked: false,
                    close: false,
                    second: None,
                },
            );
        }
        if end_call {
            self.leave_voice();
        }
    }

    /// `server_voice_disconnect` in `useVoiceLifecycle`, then `useServerState`'s
    /// `voice_disconnect_text_switch`. Every server is read, since the call needn't be on screen.
    fn tick_hang_ups(&mut self) {
        use gryt_core::channel_selection::{first_text_channel, Selectable};
        for ix in 0..self.servers.len() {
            let Some(had_call) = self.servers[ix].shared.lock().expect("ui state").hung_up.take() else {
                continue;
            };
            let host = self.servers[ix].host.clone();
            let call_host = if had_call {
                Some(host.clone())
            } else {
                self.servers
                    .iter()
                    .find(|s| s.shared.lock().expect("ui state").in_voice.is_some())
                    .map(|s| s.host.clone())
            };
            if !gryt_core::voice_lifecycle::server_disconnect_is_ours(Some(&host), call_host.as_deref()) {
                continue;
            }
            if had_call {
                println!("engine   stop, {host} ended the call");
                self.routed = false;
                self.engine.send("stop");
                close_sfu();
                let _ = self.servers[ix].commands.send(Command::VoiceJoined(false));
            }
            if ix != self.active {
                continue;
            }
            let (next, open) = {
                let st = self.shared.lock().expect("ui state");
                let list: Vec<Selectable> = st.channels.iter().map(|c| Selectable { id: &c.id, kind: &c.kind }).collect();
                (first_text_channel(&list).map(String::from), st.open.clone())
            };
            match next {
                Some(id) if open.as_deref() != Some(id.as_str()) => self.open_channel(&id),
                Some(_) => {}
                None => {
                    let mut st = self.shared.lock().expect("ui state");
                    if st.open.is_some() {
                        switch_open(&mut st, None);
                        st.typing.clear();
                        st.revision += 1;
                    }
                }
            }
        }
    }

    fn tick_removals(&mut self) {
        let gone: Vec<String> = self
            .servers
            .iter()
            .filter(|s| std::mem::take(&mut s.shared.lock().expect("ui state").force_remove))
            .map(|s| s.host.clone())
            .collect();
        if !gone.is_empty() {
            self.remove_servers(&gone);
        }
    }

    /// `mergeDuplicates`: drop the other entries for the server at `keep`. It keeps the
    /// group's earliest place in the rail, a last channel if it had none, and the view.
    pub fn merge_duplicates(&mut self, keep: &str) {
        let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
        let dropped = pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).duplicates_of(&hosts, keep);
        if dropped.is_empty() || !hosts.iter().any(|h| h == keep) {
            return;
        }
        if last_channels::get(keep).is_none()
            && let Some(channel) = dropped.iter().find_map(|h| last_channels::get(h))
        {
            last_channels::set(keep, &channel);
        }
        let viewing_dropped = self.servers.get(self.active).is_some_and(|s| dropped.contains(&s.host));
        let order = gryt_core::server_order::merged_order(&hosts, keep, &dropped);
        self.remove_servers(&dropped);
        let mut left = std::mem::take(&mut self.servers);
        for host in &order {
            if let Some(i) = left.iter().position(|s| &s.host == host) {
                self.servers.push(left.remove(i));
            }
        }
        self.servers.extend(left);
        rail_order::write(&self.servers.iter().map(|s| s.host.clone()).collect::<Vec<_>>());
        let showing = if viewing_dropped { Some(keep.to_string()) } else { self.servers.get(self.active).map(|s| s.host.clone()) };
        if let Some(ix) = showing.and_then(|h| self.servers.iter().position(|s| s.host == h)) {
            self.switch_to(ix);
        }
    }

    /// `removeServers` in `useServerManagement`, where `server_force_remove` lands.
    fn remove_servers(&mut self, hosts: &[String]) {
        let viewing = self.servers.get(self.active).map(|s| s.host.clone());
        let mut call_gone = None;
        // Gryt's toasts are app-wide, so the kick's own toast outlives the server.
        let mut carried = Vec::new();
        for host in hosts {
            let Some(ix) = self.servers.iter().position(|s| &s.host == host) else { continue };
            let server = self.servers.remove(ix);
            user_store_file::forget_server(host);
            {
                let mut st = server.shared.lock().expect("ui state");
                st.closing = true;
                carried.append(&mut st.toasts);
                if st.in_voice.is_some() {
                    call_gone = Some((st.voice_state, host.clone()));
                }
                // Wakes a session that gave up, so it sees `closing` and ends.
                if let Some(nudge) = st.retry_now.clone() {
                    nudge.notify_one();
                }
            }
            let _ = server.commands.send(Command::Close);
            // `removeServers`: a server rebuilt at this address is a first join again.
            {
                let pins = pins_store::shared();
                let mut pins = pins.lock().unwrap_or_else(|e| e.into_inner());
                pins.forget_host(host);
                pins_store::save(&pins);
            }
            dm_feeds::store().forget_host(host);
            friends::store().forget_host(host);
            signed_out_store(|stored| gryt_core::signed_out::clear_signed_out(stored, host));
        }
        if self.servers.is_empty() {
            // Gryt's screen for no server at all isn't ported; an empty state stands in.
            let dm_key_warnings_off = local_store::get_item(gryt_core::user_settings::KEY_WARNINGS_OFF_KEY).as_deref() == Some("1");
            let shared = Arc::new(Mutex::new(Shared { status: "no servers".into(), dm_key_warnings_off, ..Default::default() }));
            let (tx, _) = unbounded_channel();
            self.active = 0;
            self.shared = shared.clone();
            self.commands = tx.clone();
            let mut target = self.target.lock().expect("active target");
            target.shared = shared;
            target.commands = tx;
        } else {
            let next = viewing.and_then(|v| self.servers.iter().position(|s| s.host == v)).unwrap_or(0);
            self.switch_to(next);
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            for toast in carried {
                toasts::push(&mut st, toast);
            }
        }
        if let Some((state, host)) = call_gone {
            let viewing = self.servers.get(self.active).map(|s| s.host.clone());
            if gryt_core::voice_lifecycle::should_end_on_server_gone(state, Some(&host), viewing.as_deref(), false) {
                self.routed = false;
                self.engine.send("stop");
                close_sfu();
            }
        }
    }

    pub fn press_mic(&mut self) {
        use gryt_core::call_controls::{blocked_reason, Which};
        let (blocked, muted) = {
            let st = self.shared.lock().expect("ui state");
            (st.server_muted, st.muted)
        };
        if blocked {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(
                &mut st,
                toasts::line(
                    "server-muted",
                    blocked_reason(Which::Mic),
                    toasts::Tone::Plain,
                    now_ms(),
                ),
            );
            return;
        }
        self.set_muted(!muted);
    }

    pub fn press_headset(&mut self) {
        use gryt_core::call_controls::{blocked_reason, Which};
        let (blocked, deafened) = {
            let st = self.shared.lock().expect("ui state");
            (st.server_deafened, st.deafened)
        };
        if blocked {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(
                &mut st,
                toasts::line(
                    "server-deafened",
                    blocked_reason(Which::Headset),
                    toasts::Tone::Plain,
                    now_ms(),
                ),
            );
            return;
        }
        self.set_deafened(!deafened);
    }

    pub fn set_dm_tab(&self, friends: bool) {
        self.shared.lock().expect("ui state").dm_friends_tab = friends;
    }

    pub fn set_dm_query(&self, query: &str) {
        self.shared.lock().expect("ui state").dm_query = query.to_string();
    }

    pub fn toggle_dm_hidden(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.dm_hidden_expanded = !st.dm_hidden_expanded;
    }

    /// A control whose own row has not landed. Said rather than drawn dead.
    pub fn say_not_ported(&self, what: &str) {
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(
            &mut st,
            toasts::line(
                "not-ported",
                format!("{what} is its own row, not ported yet."),
                toasts::Tone::Plain,
                now_ms(),
            ),
        );
    }

    /// `hideConversationWithUndo` from the row's menu.
    pub fn hide_dm(&self, conversation_id: &str) {
        let title = dm_feeds::store()
            .all()
            .iter()
            .find(|e| e.conversation.conversation_id == conversation_id)
            .map(|e| gryt_core::dm::conversation_title(&e.conversation))
            .unwrap_or_else(|| conversation_id.to_string());
        self.hide_conversation(conversation_id, &title);
    }

    /// `outbound` in `contactFilter.ts`. Writing to somebody counts as
    /// knowing them, and a conversation this device asked to open comes back
    /// admitted. Knowledge is a convenience, so this never fails a send.
    fn note_wrote(&self, conversation_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.contact.wrote(conversation_id);
    }

    fn note_opening(&self, target_server_user_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.contact.expect_open(target_server_user_id);
    }

    /// `chat:new` from somebody this device has never heard of, through the
    /// guard rather than around it.
    fn try_contact(&self, who: &str, times: usize) {
        let mut st = self.shared.lock().expect("ui state");
        let me = st.me.clone();
        let id = gryt_core::contact_filter::direct_conversation_id(&me, who);
        st.contact.remember(
            &id,
            gryt_core::contact_filter::ViewKind::Dm,
            vec![who.to_string()],
            None,
        );
        for n in 0..times.max(1) {
            // Decoded the way the socket decodes one, so the fields the guard
            // reads are the ones the wire carries.
            let m: gryt_core::protocol::Message = serde_json::from_value(serde_json::json!({
                "conversation_id": id,
                "message_id": format!("m-{}-{n}", now_ms()),
                "sender_server_id": who,
                "sender_nickname": who,
                "text": "hello",
            }))
            .expect("a message");
            if guard_lets_in(&mut st, &Event::Message(m)) {
                println!("contact  let in");
            }
        }
    }

    /// `?friend fake`: a list in the shape `friend:list` carries, so the
    /// panel has all three kinds on a box with one account.
    fn fake_friends(&self) {
        use gryt_core::fake_participants::dms;
        let host = self.shared.lock().expect("ui state").host.clone();
        let people = dms::people();
        let person = |ix: usize| gryt_core::friend_list::Person {
            server_user_id: people[ix].0.clone(),
            nickname: Some(people[ix].1.to_string()),
            at: "2026-10-02T19:20:00Z".into(),
        };
        // Carlo and Al were asked for here, so they land as friends. Mira is
        // the server listing one this device never agreed to, and Ole is
        // asking.
        for ix in [0, 1] {
            friends::store().note_outbound(
                &host,
                "friend:request",
                &person(ix).server_user_id,
                now_ms(),
            );
        }
        let list = gryt_core::friend_list::List {
            friends: vec![person(0), person(1), person(2)],
            incoming: vec![person(3)],
            outgoing: vec![person(4)],
        };
        friends::store().reconcile(&host, list, now_ms());
        let mut st = self.shared.lock().expect("ui state");
        st.contact.friends.ids = friends::store().ids_on(&host).into_iter().collect();
        // `server:clients` is the one place that says which voice channel
        // somebody is in, and a fake has no connection to say it. Carlo
        // sits in the first voice channel so the tile has something to be.
        let voice = st
            .channels
            .iter()
            .find(|c| c.kind == "voice")
            .map(|c| c.id.clone());
        if let Some(channel) = voice {
            st.clients = vec![gryt_core::protocol::PublicClient {
                server_user_id: person(1).server_user_id,
                voice_channel_id: channel,
                has_joined_channel: true,
                ..Default::default()
            }];
        }
    }

    /// `friendAction`: the book is told before the send goes out, so a
    /// removal here holds even if the server never answers.
    pub fn friend_action(&self, host: &str, action: &str, server_user_id: &str) {
        let event = format!("friend:{action}");
        friends::store().note_outbound(host, &event, server_user_id, now_ms());
        let _ = self.commands.send(Command::Friend {
            action: action.to_string(),
            server_user_id: server_user_id.to_string(),
        });
    }

    /// `confirmServerFriend`: you said yes here to one the server already
    /// listed, from another device or before this one. No send: the server
    /// already thinks you are friends.
    pub fn confirm_server_friend(&self, host: &str, server_user_id: &str) {
        let Some(person) = friends::store().person(host, server_user_id) else {
            return;
        };
        friends::store().confirm(host, &person, now_ms());
        let mut st = self.shared.lock().expect("ui state");
        if st.host == host {
            st.contact.friends.ids = friends::store().ids_on(host).into_iter().collect();
        }
    }

    /// `useMessagePerson`: ask that server for a conversation with them.
    pub fn message_person(&self, host: &str, server_user_id: &str) {
        let _ = host;
        self.note_opening(server_user_id);
        let _ = self.commands.send(Command::OpenDirectMessage {
            target_server_user_id: server_user_id.to_string(),
        });
    }

    /// `setNewMessageOpen(true)`, with the reset the dialog's own effect
    /// does on open.
    pub fn open_new_message(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_open = true;
        st.reachable = None;
        let ids: Vec<String> = st.members.iter().map(|m| m.id.clone()).take(500).collect();
        if !ids.is_empty() {
            let _ = self.commands.send(Command::ContactReachable(ids));
        }
        st.new_message_mode = gryt_core::new_message::Mode::Message;
        st.new_message_query.clear();
        st.new_message_picked.clear();
        st.new_message_group_host = None;
        st.new_message_waiting = None;
        st.new_message_before = None;
        st.new_message_deadline = None;
        st.new_message_problem = None;
    }

    /// Cancelling while a server is still answering drops the answer, or the
    /// conversation would open by itself after the dialog had gone.
    pub fn close_new_message(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_open = false;
        st.reachable = None;
        st.new_message_waiting = None;
        st.new_message_before = None;
        st.new_message_deadline = None;
    }

    /// `switchTo`: the mode changing clears what was picked, since a group
    /// and a message do not pick the same way.
    pub fn set_new_message_mode(&self, group: bool) {
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_mode = if group {
            gryt_core::new_message::Mode::Group
        } else {
            gryt_core::new_message::Mode::Message
        };
        st.new_message_picked.clear();
        st.new_message_group_host = None;
        st.new_message_problem = None;
    }

    pub fn set_new_message_query(&self, query: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_query = query.to_string();
    }

    pub fn toggle_new_message_pick(&self, host: &str, server_user_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let (picked, group_host) =
            gryt_core::new_message::toggle(&st.new_message_picked, host, server_user_id);
        st.new_message_picked = picked;
        st.new_message_group_host = group_host;
    }

    /// A row in the Message tab. An existing one-to-one opens straight away;
    /// anything else asks the server and waits for the conversation to turn
    /// up in the directory, since neither `dm:open` nor `dm:group:create`
    /// answers the asker with anything else.
    pub fn start_direct_message(&self, host: &str, server_user_id: &str) {
        let existing = gryt_core::new_message::direct_with(
            &dm_feeds::store().all(),
            host,
            server_user_id,
        )
        .map(|c| c.conversation_id.clone());
        if let Some(id) = existing {
            self.open_dm(&id);
            self.close_new_message();
            return;
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            st.new_message_problem = None;
            st.new_message_waiting =
                Some((host.to_string(), server_user_id.to_string()));
            st.new_message_deadline =
                Some(now_ms() + gryt_core::new_message::ANSWER_MS);
        }
        self.note_opening(server_user_id);
        let _ = self.commands.send(Command::OpenDirectMessage {
            target_server_user_id: server_user_id.to_string(),
        });
    }

    pub fn create_group(&self) {
        let (host, picked) = {
            let st = self.shared.lock().expect("ui state");
            match st.new_message_group_host.clone() {
                Some(host) if st.new_message_picked.len() >= 2 => {
                    (host, st.new_message_picked.clone())
                }
                _ => return,
            }
        };
        let before = new_message::conversations_on(&host);
        {
            let mut st = self.shared.lock().expect("ui state");
            st.new_message_problem = None;
            st.new_message_waiting = Some((host.clone(), String::new()));
            st.new_message_before = Some((picked.clone(), before));
            st.new_message_deadline =
                Some(now_ms() + gryt_core::new_message::ANSWER_MS);
        }
        let _ = self.commands.send(Command::CreateGroup { member_ids: picked });
    }

    /// `activate`: a step that asks first goes to the dialog, the rest fire.
    pub fn friend_step(
        &self,
        host: &str,
        server_user_id: &str,
        step: &gryt_core::friend_button::Step,
    ) {
        if step.asks_first() {
            let mut st = self.shared.lock().expect("ui state");
            st.friend_pending =
                Some((host.to_string(), server_user_id.to_string(), step.clone()));
            return;
        }
        self.run_friend_step(host, server_user_id, step);
    }

    /// `run`: confirm is this device's own, the rest go to the server.
    pub fn run_friend_step(
        &self,
        host: &str,
        server_user_id: &str,
        step: &gryt_core::friend_button::Step,
    ) {
        if step.action == "confirm" {
            self.confirm_server_friend(host, server_user_id);
        } else {
            self.friend_action(host, step.action, server_user_id);
        }
    }

    /// The nth step a person's state offers, taken as a click would take it.
    fn take_friend_step(&self, server_user_id: &str, nth: usize) {
        let (host, name) = {
            let st = self.shared.lock().expect("ui state");
            let name = st
                .members
                .iter()
                .find(|m| m.id == server_user_id)
                .map(|m| m.name.clone())
                .unwrap_or_default();
            (st.host.clone(), name)
        };
        let state = friends::store().state_of(&host, server_user_id);
        let steps = gryt_core::friend_button::steps(state, &name);
        match steps.get(nth) {
            Some(step) => self.friend_step(&host, server_user_id, step),
            None => println!("fb       {state:?} offers no step {nth}"),
        }
    }

    pub fn clear_friend_pending(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.friend_pending = None;
    }

    pub fn open_friend_request(&self, host: &str, server_user_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.friend_request_open =
            Some((host.to_string(), server_user_id.to_string()));
    }

    pub fn close_friend_request(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.friend_request_open = None;
    }

    /// The dialog's own answer, which closes it either way.
    pub fn answer_friend_request(&self, host: &str, server_user_id: &str, action: &str) {
        self.friend_action(host, action, server_user_id);
        self.close_friend_request();
    }

    /// `setGroupDialog`. Resets every time it opens rather than on mount:
    /// the dialog outlives one use of it, so a previous group's fields would
    /// still be there next time.
    pub fn open_group_dialog(&self, conversation_id: &str) {
        let name = crate::dm_feeds::store()
            .all()
            .into_iter()
            .find(|e| e.conversation.conversation_id == conversation_id)
            .and_then(|e| e.conversation.name.clone())
            .unwrap_or_default();
        let mut st = self.shared.lock().expect("ui state");
        st.group_open = Some(conversation_id.to_string());
        st.group_name = name;
        st.group_picked.clear();
    }

    pub fn close_group_dialog(&self) {
        let (id, typed) = {
            let st = self.shared.lock().expect("ui state");
            (st.group_open.clone(), st.group_name.clone())
        };
        // `commitName` runs on blur and on the way out, so closing never
        // loses a name.
        if let Some(id) = id {
            self.commit_group_name(&id, &typed);
        }
        let mut st = self.shared.lock().expect("ui state");
        st.group_open = None;
    }

    pub fn set_group_name(&self, name: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.group_name = name.chars().take(gryt_core::group_dialog::MAX_NAME).collect();
    }

    /// Only sent where it differs, and an emptied name unnames the group
    /// rather than doing nothing.
    fn commit_group_name(&self, conversation_id: &str, typed: &str) {
        let existing = crate::dm_feeds::store()
            .all()
            .into_iter()
            .find(|e| e.conversation.conversation_id == conversation_id)
            .and_then(|e| e.conversation.name.clone());
        let Some(name) = gryt_core::group_dialog::name_change(existing.as_deref(), typed)
        else {
            return;
        };
        let _ = self.commands.send(Command::UpdateGroup {
            conversation_id: conversation_id.to_string(),
            name,
            icon_file_id: None,
        });
    }

    /// Adding is one way once picked: there is no Save to cancel out of, so
    /// this goes straight to the server (GRYT-1350).
    pub fn add_to_group(&self, conversation_id: &str, server_user_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.group_picked.push(server_user_id.to_string());
        }
        let _ = self.commands.send(Command::AddToGroup {
            conversation_id: conversation_id.to_string(),
            target_server_user_id: server_user_id.to_string(),
        });
    }

    pub fn leave_group(&self, conversation_id: &str) {
        let _ = self.commands.send(Command::LeaveGroup {
            conversation_id: conversation_id.to_string(),
        });
        let mut st = self.shared.lock().expect("ui state");
        st.group_open = None;
        if st.dm_open.as_deref() == Some(conversation_id) {
            st.dm_open = None;
        }
    }

    /// `showDmKeyWarning`: every server with the mismatch in one toast
    /// rather than one each. Never expires, which is what `Infinity` is
    /// there, and silent where the device has said it does not care.
    pub fn show_key_warning(
        &self,
        server_names: &[String],
        fix: gryt_core::dm_privacy::Fix,
    ) {
        let mut st = self.shared.lock().expect("ui state");
        if st.dm_key_warnings_off {
            return;
        }
        let text = gryt_core::dm_privacy::warning_body(fix, server_names);
        toasts::push(
            &mut st,
            toasts::Toast {
                id: "dm-key".into(),
                text,
                // Two buttons there: Dismiss, which closing already is, and
                // this one, which is the only one that changes anything.
                action: Some((
                    gryt_core::dm_privacy::NEVER_AGAIN.to_string(),
                    toasts::Action::SilenceKeyWarnings,
                )),
                until: i64::MAX,
                tone: toasts::Tone::Bad,
                // 350px of warning needs the room.
                stacked: true,
                close: false,
                second: None,
            },
        );
    }

    /// The `server_settings_open` event, which carries the tab to land on.
    pub fn open_server_settings(&self, tab: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.server_settings_open = true;
        let (tab, page) = gryt_core::server_settings::moved(tab);
        (st.server_settings_tab, st.server_settings_page) = (tab.into(), page.into());
        if matches!(tab, "overview" | "settings") {
            let _ = self.commands.send(Command::GetServerSettings);
        }
        // The server refuses this without the permission, so asking without it
        // would be an error toast on every open.
        if st.permissions.iter().any(|p| p == "view_server_status") {
            let _ = self.commands.send(Command::CheckVersion);
        }
        let home = tab == "overview";
        drop(st);
        self.ask_cloud_usage();
        if home {
            self.ask_home();
        }
    }

    /// The server version chip: `ServerReleaseNotes`.
    pub fn open_server_notes(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(server) = st.version_status.as_ref().map(|v| v.server.clone()) else { return };
        let Some(running) = server.current.clone() else { return };
        if let Err(why) = whats_new::open_ahead(&mut st, &running, Some(&server.latest), server.channel == "beta") {
            println!("notes    {why}");
        }
    }

    pub fn close_server_settings(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.server_settings_open = false;
        st.server_settings_tab = "overview".into();
        st.server_settings_page.clear();
        st.storage_ui.view.files = None;
        st.replace_dialog = None;
        st.cloud_usage = None;
    }

    /// A rail press: the tab and page, then whatever that page asks for on mount.
    pub fn set_server_settings_tab(&mut self, tab: &str, page: &str, cx: &mut Context<Self>) {
        let shown = {
            let mut st = self.shared.lock().expect("ui state");
            (st.server_settings_tab, st.server_settings_page) = (tab.to_string(), page.to_string());
            server_settings::shown(&st)
        };
        if let Some(shown) = shown {
            self.load_settings_tab(shown, cx);
        }
    }

    /// Each of these tabs asks for its list on mount there, so opening one
    /// here does the same. The webhooks tab has no Refresh button at all.
    pub fn load_settings_tab(&mut self, tab: &str, cx: &mut Context<Self>) {
        let send = |this: &Self, command: Command| {
            let ok = {
                let st = this.shared.lock().expect("ui state");
                !st.failed && !st.token.is_empty()
            };
            if ok {
                let _ = this.commands.send(command);
            }
        };
        match tab {
            "bans" => send(self, Command::ListBans),
            "audit" => send(self, Command::ListAudit),
            "requests" => send(self, Command::ListJoinRequests),
            "bots" => send(self, Command::ListBots),
            "role-editor" => send(self, Command::ListRoleDefinitions),
            // `ServerRolesTab` asks on mount. It needs manage_roles, so not on join.
            "roles" => {
                send(self, Command::ListMemberRoles);
                self.ask_member_invites();
            }
            "reports" => self.fetch_reports(),
            "permission-templates" => {
                send(self, Command::ListTemplates);
                send(self, Command::ListRoleDefinitions);
            }
            "invites" => {
                send(self, Command::ListRoleDefinitions);
                send(self, Command::ListInvites);
            }
            "webhooks" => self.refresh_webhooks(cx),
            "home" => self.ask_home(),
            "storage" => self.ask_storage(cx),
            "discord" => self.open_discord(cx),
            s if s.starts_with("settings-") => self.ask_overview(cx),
            _ => {}
        }
    }

    /// `refresh`: the roles list and the member list, together.
    pub fn refresh_roles(&self) {
        let _ = self.commands.send(Command::ListMemberRoles);
        self.ask_member_invites();
    }

    /// `has("manage_invites")`, not the optimistic `can`: a refused request is worse than not asking.
    fn ask_member_invites(&self) {
        let has = {
            let st = self.shared.lock().expect("ui state");
            st.permissions_known && st.permissions.iter().any(|p| p == "manage_invites")
        };
        if has {
            let _ = self.commands.send(Command::ListMemberInvites);
        }
    }

    /// The Refresh button on all three moderation tabs. The guard is
    /// theirs: it toasts rather than emitting into a dead socket.
    pub fn refresh_moderation(&self, which: &str) {
        let refused = {
            let mut st = self.shared.lock().expect("ui state");
            let token = st.token.clone();
            match gryt_core::moderation::refusal(!st.failed, Some(token.as_str())) {
                None => None,
                Some(refused) => {
                    toasts::push(
                        &mut st,
                        toasts::line(
                            "moderation-refused",
                            refused.text(),
                            toasts::Tone::Bad,
                            now_ms(),
                        ),
                    );
                    Some(refused)
                }
            }
        };
        if refused.is_some() {
            return;
        }
        let _ = self.commands.send(match which {
            "bans" => Command::ListBans,
            "audit" => Command::ListAudit,
            _ => Command::ListJoinRequests,
        });
    }

    /// Approving somebody does not pull them in. The server records the
    /// decision and they get in the next time they try.
    pub fn decide_join_request(&self, gryt_user_id: &str, approved: bool) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                toasts::push(
                    &mut st,
                    toasts::line(
                        "moderation-refused",
                        gryt_core::moderation::NOT_CONNECTED,
                        toasts::Tone::Bad,
                        now_ms(),
                    ),
                );
                return;
            }
            st.deciding = Some(gryt_user_id.to_string());
        }
        let _ = self.commands.send(Command::DecideJoinRequest {
            gryt_user_id: gryt_user_id.to_string(),
            decision: if approved {
                gryt_core::moderation::Decision::Approved
            } else {
                gryt_core::moderation::Decision::Denied
            },
        });
    }

    /// Every bot emit goes through the same guard and sets `busy`, which
    /// the list coming back clears.
    fn bot_emit(&self, command: Command) {
        {
            let mut st = self.shared.lock().expect("ui state");
            let token = st.token.clone();
            if let Some(refused) =
                gryt_core::moderation::refusal(!st.failed, Some(token.as_str()))
            {
                toasts::push(
                    &mut st,
                    toasts::line(
                        "bots-refused",
                        refused.text(),
                        toasts::Tone::Bad,
                        now_ms(),
                    ),
                );
                return;
            }
            st.bots_busy = true;
        }
        let _ = self.commands.send(command);
    }

    pub fn set_bot_policy(&self, on: bool) {
        self.bot_emit(Command::BotPolicy(if on {
            gryt_core::bots::Policy::Request
        } else {
            gryt_core::bots::Policy::Disabled
        }));
    }

    /// A tick on one bot's row. Held per registration rather than per
    /// bot id, because a bot that never claimed its token has no bot id.
    pub fn toggle_bot_permission(&self, registration_id: &str, permission: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let held = st.bot_ticked.entry(registration_id.to_string()).or_default();
        if !held.remove(permission) {
            held.insert(permission.to_string());
        }
    }

    /// Approve or decline. A bot asking for more keeps what it holds:
    /// sending only the new half would take permissions away as the
    /// price of answering.
    pub fn decide_bot(&self, registration_id: &str, approved: bool) {
        let command = {
            let st = self.shared.lock().expect("ui state");
            let Some(bot) = st
                .bots
                .as_ref()
                .and_then(|list| list.iter().find(|b| b.registration_id == registration_id))
            else {
                return;
            };
            let empty = std::collections::BTreeSet::new();
            let chosen = st.bot_ticked.get(registration_id).unwrap_or(&empty);
            let status = gryt_core::bots::Status::parse(&bot.status);
            let wants_more = status == gryt_core::bots::Status::Approved && !bot.more.is_empty();
            Command::DecideBot {
                bot_id: bot.bot_id.clone(),
                approved,
                permissions: if wants_more {
                    gryt_core::bots::approve_more(&bot.granted, &bot.more, chosen)
                } else {
                    gryt_core::bots::approve_pending(chosen)
                },
                rank: wants_more.then_some(bot.rank),
            }
        };
        self.bot_emit(command);
    }

    pub fn revoke_bot(&self, registration_id: &str) {
        self.bot_emit(Command::RevokeBot(registration_id.to_string()));
    }

    pub fn set_bot_name(&self, name: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.bot_name = name.chars().take(gryt_core::bots::MAX_NICKNAME).collect();
    }

    pub fn register_bot(&self) {
        let name = {
            let mut st = self.shared.lock().expect("ui state");
            let name = st.bot_name.trim().to_string();
            if name.is_empty() || st.bots_busy {
                return;
            }
            st.bot_name.clear();
            name
        };
        self.bot_emit(Command::RegisterBot(name));
    }

    /// One call to `/api/webhooks`, off the UI thread, and what to do with
    /// the answer once it lands. A refusal toasts and leaves the list.
    fn webhook_request(
        &mut self,
        method: &'static str,
        path: String,
        body: Option<String>,
        then: Hook,
        cx: &mut Context<Self>,
    ) {
        let (base, token) = {
            let st = self.shared.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        if base.is_empty() {
            return;
        }
        let url = format!("{base}/api/webhooks{path}");
        let shared = self.shared.clone();
        let (done, wait) = tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("webhooks no runtime: {e}");
                    return;
                }
            };
            let bearer = (!token.is_empty()).then_some(token.as_str());
            let sent = body.as_deref().map(|b| gryt_core::http::Body::json(b.as_bytes()));
            let got = rt.block_on(gryt_core::http::send(
                method,
                &url,
                256 * 1024,
                bearer,
                sent.as_ref(),
            ));
            let answer = match got {
                Ok(r) if (200..300).contains(&r.status) => {
                    Some(serde_json::from_slice::<serde_json::Value>(&r.body).unwrap_or_default())
                }
                Ok(r) => {
                    eprintln!("webhooks {method} {url} answered {}", r.status);
                    None
                }
                Err(e) => {
                    eprintln!("webhooks {method} {url}: {e}");
                    None
                }
            };
            let mut st = shared.lock().expect("ui state");
            apply_webhook_answer(&mut st, then, answer);
            let _ = done.send(());
        });
        cx.spawn(async move |this, cx| {
            let _ = wait.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_webhooks(&mut self, cx: &mut Context<Self>) {
        self.shared.lock().expect("ui state").webhooks_loading = true;
        self.webhook_request("GET", String::new(), None, Hook::Listed, cx);
    }

    /// No picker on create. It goes into the first text channel under a
    /// placeholder name, and is renamed after.
    pub fn create_webhook(&mut self, cx: &mut Context<Self>) {
        let target = {
            let st = self.shared.lock().expect("ui state");
            let ids: Vec<&str> = st
                .channels
                .iter()
                .filter(|c| gryt_core::webhooks::is_text(&c.kind))
                .map(|c| c.id.as_str())
                .collect();
            gryt_core::webhooks::create_target(&ids).map(str::to_string)
        };
        let Some(channel_id) = target else {
            return;
        };
        self.webhook_request(
            "POST",
            String::new(),
            Some(gryt_core::webhooks::create_body(&channel_id)),
            Hook::Created,
            cx,
        );
    }

    /// No confirmation there: the bin deletes on the first click.
    pub fn delete_webhook(&mut self, id: &str, cx: &mut Context<Self>) {
        self.webhook_request("DELETE", format!("/{id}"), None, Hook::Deleted(id.to_string()), cx);
    }

    pub fn type_webhook_name(&self, id: &str, text: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.webhook_names.insert(id.to_string(), text.to_string());
    }

    /// `handleNameBlur`. A blank field or the same name sends nothing.
    pub fn commit_webhook_name(&mut self, id: &str, cx: &mut Context<Self>) {
        let send = {
            let st = self.shared.lock().expect("ui state");
            let current = st
                .webhooks
                .iter()
                .find(|w| w.webhook_id == id)
                .map(|w| w.display_name.clone())
                .unwrap_or_default();
            st.webhook_names
                .get(id)
                .and_then(|typed| gryt_core::webhooks::name_to_save(typed, &current))
        };
        if let Some(name) = send {
            self.webhook_request(
                "PATCH",
                format!("/{id}"),
                Some(serde_json::json!({ "display_name": name }).to_string()),
                Hook::Saved(id.to_string()),
                cx,
            );
        }
    }

    /// The channel picker saves on change, with no wait.
    pub fn set_webhook_channel(&mut self, id: &str, channel_id: &str, cx: &mut Context<Self>) {
        self.webhook_request(
            "PATCH",
            format!("/{id}"),
            Some(serde_json::json!({ "channel_id": channel_id }).to_string()),
            Hook::Saved(id.to_string()),
            cx,
        );
    }

    /// The URL is the secret: whoever has it can post as this webhook.
    pub fn copy_webhook_url(&self, id: &str, cx: &mut Context<Self>) {
        let url = {
            let st = self.shared.lock().expect("ui state");
            st.webhooks
                .iter()
                .find(|w| w.webhook_id == id)
                .map(|w| gryt_core::webhooks::url(w, &st.http_base()))
        };
        let Some(url) = url else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(
            &mut st,
            toasts::line("webhook-copied", gryt_core::webhooks::COPIED, toasts::Tone::Good, now_ms()),
        );
    }

    /// The claim token, which the server never sends again.
    pub fn copy_bot_token(&self, cx: &mut Context<Self>) {
        let token = self.shared.lock().expect("ui state").bot_token.clone();
        let Some((_, token)) = token else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(token));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(
            &mut st,
            toasts::line("bot-copied", gryt_core::bots::COPIED, toasts::Tone::Good, now_ms()),
        );
    }

    /// `reports …`: the queue filled from the debug socket. Nothing is sent.
    fn fake_reports(&self, rest: &str) {
        use gryt_core::reports::{MessageAction, MessageReport, Reason, UserAction, UserReport};
        let words: Vec<&str> = rest.split_whitespace().collect();
        let mut st = self.shared.lock().expect("ui state");
        match words[..] {
            ["fake"] => {
                st.user_reports = vec![UserReport {
                    reported_server_user_id: "u-troll".into(),
                    reported_nickname: Some("nightowl".into()),
                    report_count: 2,
                    reporters: vec!["u-kari".into(), "u-gone-member".into()],
                    reasons: vec![
                        Reason {
                            reporter_server_user_id: "u-kari".into(),
                            reporter_nickname: Some("Kari".into()),
                            reason: "Keeps joining voice just to blast music, then leaves.".into(),
                            created_at: "2026-11-09T09:00:00Z".into(),
                        },
                        Reason {
                            reporter_server_user_id: "u-gone-member".into(),
                            reporter_nickname: Some("Jonas (left)".into()),
                            reason: "DMed me after I muted them. Didn't stop when I asked.".into(),
                            created_at: "2026-11-09T10:00:00Z".into(),
                        },
                    ],
                    ..Default::default()
                }];
                st.reports = vec![
                    MessageReport {
                        message_id: "m-spam".into(),
                        conversation_id: "general".into(),
                        message_text: Some("FREE NITRO at gryt-giveaway.example, first 50 only".into()),
                        sender_server_user_id: "u-spam".into(),
                        sender_nickname: Some("linkbot".into()),
                        report_count: 3,
                        reporters: vec!["u-kari".into(), "u-gone-forever".into()],
                        ..Default::default()
                    },
                    MessageReport {
                        message_id: "m-dm".into(),
                        conversation_id: "dm-1".into(),
                        message_text: Some("you'll regret muting me".into()),
                        sender_server_user_id: "u-troll".into(),
                        sender_nickname: Some("nightowl".into()),
                        report_count: 1,
                        reporters: vec!["u-kari".into()],
                        unverified: true,
                        ..Default::default()
                    },
                    MessageReport {
                        message_id: "m-empty".into(),
                        conversation_id: "general".into(),
                        sender_server_user_id: "u-quiet".into(),
                        report_count: 1,
                        reporters: vec!["u-kari".into()],
                        ..Default::default()
                    },
                ];
                st.reports_loading = false;
                st.reports_error = None;
            }
            ["loading"] => {
                st.reports_loading = true;
                st.reports_error = None;
            }
            ["error", ref text @ ..] => {
                st.reports_loading = false;
                st.reports_error = Some(text.join(" "));
            }
            ["confirm", "ban", id] => st.report_confirm = Some((id.into(), MessageAction::DeleteAllAndBan)),
            ["confirm", "delete", id] => st.report_confirm = Some((id.into(), MessageAction::Delete)),
            ["confirm", "kick", id] => st.user_report_confirm = Some((id.into(), UserAction::Kick)),
            ["confirm", "userban", id] => st.user_report_confirm = Some((id.into(), UserAction::Ban)),
            ["close"] => {
                st.report_confirm = None;
                st.user_report_confirm = None;
            }
            _ => println!("reports usage: fake|loading|error|confirm|close"),
        }
    }

    /// `grid fake`: role definitions as a server would send them, for the
    /// grid without `manage_roles` on the dev server.
    fn fake_grid(&self) {
        use gryt_core::invites::Definition;
        let all: Vec<String> = gryt_core::permission_labels::LABELS.iter().map(|(id, _, _)| id.to_string()).collect();
        let take = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let guest = take(&["read_messages", "add_reactions", "join_voice", "view_members"]);
        let mut member = guest.clone();
        member.extend(take(&["send_messages", "attach_files", "speak", "share_video", "share_screen", "change_nickname", "change_avatar", "create_invite", "send_direct_messages"]));
        let mut trusted = member.clone();
        trusted.extend(take(&["mention_everyone", "upload_avatar_image"]));
        let mut moderator = trusted.clone();
        moderator.extend(take(&["manage_messages", "kick_members", "ban_members", "mute_members", "view_bans", "view_reports"]));
        let def = |id: &str, name: &str, rank: i64, color: Option<&str>, perms: Vec<String>| Definition {
            id: id.into(),
            name: name.into(),
            rank,
            permissions: perms,
            color: color.map(String::from),
            ..Definition::default()
        };
        let defs = vec![
            def("owner", "Owner", 100, Some("#d67523"), all.clone()),
            def("mod", "Moderator", 60, Some("#648eed"), moderator),
            def("trusted", "Trusted", 45, Some("#4ea954"), trusted),
            def("member", "Member", 40, None, member),
            def("guest", "Guest", 10, None, guest),
        ];
        let mut st = self.shared.lock().expect("ui state");
        st.role_catalogue = all;
        st.role_drafts = defs.iter().map(|d| (d.id.clone(), d.permissions.clone())).collect();
        let roles: Vec<gryt_core::role_grid::GridRole> = defs
            .iter()
            .map(|d| gryt_core::role_grid::GridRole { id: d.id.clone(), name: d.name.clone(), color: d.color.clone(), rank: d.rank, permissions: d.permissions.clone() })
            .collect();
        st.grid_pair = gryt_core::role_grid::default_pair(&roles, &[gryt_core::role_order::OWNER_ROLE]);
        let mut defs = defs;
        for d in defs.iter_mut() {
            match d.id.as_str() {
                "trusted" => {
                    d.mentionable = Some(true);
                    d.grantable_by_invite = true;
                    d.auto_grant_after_days = Some(7);
                    d.auto_grant_after_messages = Some(50);
                }
                "mod" | "member" => d.mentionable = Some(false),
                _ => {}
            }
        }
        st.role_auto = defs
            .iter()
            .map(|d| {
                (
                    d.id.clone(),
                    (
                        gryt_core::role_settings::count_text(d.auto_grant_after_days),
                        gryt_core::role_settings::count_text(d.auto_grant_after_messages),
                    ),
                )
            })
            .collect();
        st.role_defaults = gryt_core::role_settings::Defaults {
            account: "member".into(),
            local: "guest".into(),
        };
        st.identity_tiers = None;
        // The list beside the panel comes from the handshake, which has no
        // Trusted. Add one, not built in, so its panel can be opened.
        if !st.roles.iter().any(|r| r.id == "trusted") {
            let mut trusted = st.roles.iter().find(|r| r.id == "member").cloned();
            if let Some(r) = trusted.as_mut() {
                r.id = "trusted".into();
                r.name = "Trusted".into();
                r.rank = 45;
                r.is_system = false;
                r.color = Some("#4ea954".into());
                r.auto_grant_after_days = Some(7);
                r.auto_grant_after_messages = Some(50);
            }
            st.roles.extend(trusted);
        }
        st.role_defs = defs;
    }

    /// `tpl fake`: the templates tab without `manage_roles` on the server.
    fn fake_templates(&self) {
        use gryt_core::scope::{Effect, Rule};
        use gryt_core::templates::Template;
        let deny = |role: &str, p: &str| Rule {
            role_id: role.into(),
            permission: p.into(),
            effect: Effect::Deny,
        };
        let mut st = self.shared.lock().expect("ui state");
        st.tpl_permissions = [
            "read_messages",
            "send_messages",
            "attach_files",
            "add_reactions",
            "manage_messages",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let base = vec!["read_messages".to_string(), "send_messages".to_string(), "add_reactions".to_string()];
        st.tpl_roles = vec![
            scope_picker::Role { id: "guest".into(), name: "Guest".into(), rank: 10, permissions: vec!["read_messages".into()] },
            scope_picker::Role { id: "member".into(), name: "Member".into(), rank: 40, permissions: base.clone() },
            scope_picker::Role { id: "mod".into(), name: "Moderator".into(), rank: 60, permissions: { let mut p = base.clone(); p.push("manage_messages".into()); p } },
        ];
        st.tpl_list = vec![
            Template {
                id: "t-staff".into(),
                name: Some("Staff only".into()),
                is_system: false,
                channel_count: 3,
                rules: vec![deny("guest", "read_messages"), deny("member", "read_messages")],
            },
            Template {
                id: "t-announce".into(),
                name: Some("Read only".into()),
                is_system: true,
                channel_count: 1,
                rules: vec![deny("guest", "send_messages"), deny("member", "send_messages")],
            },
            Template {
                id: "t-new".into(),
                name: Some("Event planning".into()),
                is_system: false,
                channel_count: 0,
                rules: vec![],
            },
        ];
        st.tpl_saving = false;
    }

    /// `fetchReports`. With no socket or no token there is nothing to wait
    /// for, so it says why at once rather than showing a spinner.
    /// `onReport` on a member card. The reason is cleared on open rather than
    /// on close, so one half typed survives a stray click outside.
    pub fn open_report_user(
        &self,
        target: gryt_core::report_user::Target,
        window: &mut Window,
        cx: &mut App,
    ) {
        {
            let mut st = self.shared.lock().expect("ui state");
            let already = gryt_core::report_user::is_blocked(&st.blocked, &target.server_user_id);
            st.report_user = Some(gryt_core::report_user::Draft::open(target, already));
        }
        self.report_reason.update(cx, |f, cx| f.clear(window, cx));
        let handle = self.report_reason.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// Opens a member's disconnect, kick or ban dialog with its fields cleared, as
    /// `ServerConfirmDialogs` clears them on open so a reason never carries to the next person.
    pub fn open_server_confirm(&self, pending: server_confirm::Pending, window: &mut Window, cx: &mut App) {
        for f in [&self.kick_reason, &self.ban_reason, &self.ban_phrase] {
            f.update(cx, |f, cx| f.clear(window, cx));
        }
        let focus = match pending {
            server_confirm::Pending::Kick { .. } => Some(self.kick_reason.read(cx).focus_handle.clone()),
            server_confirm::Pending::Ban { .. } => Some(self.ban_reason.read(cx).focus_handle.clone()),
            server_confirm::Pending::Disconnect { .. } | server_confirm::Pending::DeleteItem { .. } => None,
        };
        self.shared.lock().expect("ui state").server_confirm = Some(pending);
        if let Some(handle) = focus {
            window.focus(&handle, cx);
        }
    }

    /// `moveItem`: a swap in the server's order, or, while rows are hidden, a step past them with
    /// the hidden ones put back where they were. None when there's nothing that way.
    pub fn sidebar_move(view: &Shared, item_id: &str, up: bool) -> Option<Vec<serde_json::Value>> {
        use gryt_core::sidebar as sb;
        let items = &view.sidebar;
        if let Some((gone, _)) = notify_prefs::hidden_rows(view, items) {
            let gone: Vec<String> = gone.into_iter().collect();
            let shown: Vec<sb::Item> = items.iter().filter(|i| !gone.contains(&i.id)).cloned().collect();
            let order = sb::move_among_drawn(&sb::flatten(&shown, &view.collapsed, false), item_id, up)?;
            let before: Vec<sb::Item> = sb::flatten(items, &view.collapsed, false).into_iter().map(|r| r.item).collect();
            let full = sb::restore_hidden_rows(&order, &before, &gone, item_id);
            let payload = sb::reorder_payload(&full, items, item_id, sb::folder_of(items, item_id).as_deref());
            return Some(payload.into_iter().map(|e| serde_json::json!({ "itemId": e.item_id, "parentItemId": e.parent_item_id })).collect());
        }
        let mut ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let at = ids.iter().position(|i| i == item_id)?;
        let to = if up { at.checked_sub(1)? } else { at + 1 };
        if to >= ids.len() {
            return None;
        }
        ids.swap(at, to);
        Some(ids.into_iter().map(serde_json::Value::from).collect())
    }

    pub fn move_sidebar_item(&self, item_id: &str, up: bool) {
        let order = Self::sidebar_move(&self.shared.lock().expect("ui state"), item_id, up);
        if let Some(order) = order {
            let _ = self.commands.send(Command::SidebarReorder(order));
        }
    }

    /// `handleDragEnd` then `moveSidebarItem`: into a different folder, a channel's scope decides
    /// whether it follows the folder, keeps its own, or asks.
    pub fn drop_sidebar_item(&mut self, moved: &str, target: &str, dx: f32) {
        let mut st = self.shared.lock().expect("ui state");
        let Some((order, parent)) = sidebar_drag::plan(&st, moved, target, dx) else { return };
        let item = st.sidebar.iter().find(|i| i.id == moved).cloned();
        let from = gryt_core::sidebar::folder_of(&st.sidebar, moved);
        let into_folder = item.as_ref().is_some_and(|i| i.kind == gryt_core::sidebar::Kind::Channel) && parent.is_some() && parent != from;
        let (Some(item), Some(folder_id), true) = (item, parent, into_folder) else {
            drop(st);
            let _ = self.commands.send(Command::SidebarReorder(order));
            return;
        };
        let channel_id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
        st.folder_move = Some(sidebar_drag::FolderMove { order, item_id: item.id, channel_id: channel_id.clone(), folder_id, from, asking: false });
        st.folder_move_action = None;
        self.folder_move_asked = now_ms();
        drop(st);
        let _ = self.commands.send(Command::GetScope { channel_id: Some(channel_id), folder_id: None });
    }

    /// `answerFolderMove`. Follow sends the move, then the follow, on the same socket.
    pub fn answer_folder_move(&self, follow: Option<bool>) {
        let Some(mv) = self.shared.lock().expect("ui state").folder_move.take() else { return };
        let Some(follow) = follow else { return };
        let _ = self.commands.send(Command::SidebarReorder(mv.order));
        if follow {
            let _ = self.commands.send(Command::FollowFolder { channel_id: mv.channel_id });
        }
    }

    /// The ban dialog's duration, whether its list is open, and delete-content.
    pub fn edit_ban(&self, f: impl FnOnce(&mut usize, &mut bool, &mut bool)) {
        if let Some(server_confirm::Pending::Ban { duration, choosing, delete_content, .. }) = self.shared.lock().expect("ui state").server_confirm.as_mut() {
            f(duration, choosing, delete_content);
        }
    }

    pub fn confirm_server_action(&self, cx: &App) {
        use server_confirm::Pending;
        let Some(pending) = self.shared.lock().expect("ui state").server_confirm.take() else { return };
        let command = match pending {
            Pending::DeleteItem { item_id, channel } => {
                let _ = self.commands.send(Command::SidebarItemDelete { item_id });
                let Some((channel_id, _)) = channel else { return };
                Command::ChannelDelete { channel_id }
            }
            Pending::Disconnect { id, .. } => Command::DisconnectFromVoice { target_server_user_id: id },
            Pending::Kick { id, .. } => Command::Kick { target_server_user_id: id, reason: gryt_core::server_confirm::reason(&self.kick_reason.read(cx).text()) },
            Pending::Ban { id, name, duration, delete_content, .. } => {
                if !gryt_core::confirm_phrase::phrase_matches(&self.ban_phrase.read(cx).text(), Some(&name)) {
                    return;
                }
                Command::Ban {
                    target_server_user_id: id,
                    reason: gryt_core::server_confirm::reason(&self.ban_reason.read(cx).text()),
                    expires_in_minutes: gryt_core::member_facts::BAN_DURATIONS[duration].2,
                    delete_content,
                    revoke_invite: false,
                }
            }
        };
        let _ = self.commands.send(command);
    }

    pub fn close_report_user(&self, window: &mut Window, cx: &mut App) {
        self.shared.lock().expect("ui state").report_user = None;
        let handle = self.composer.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// The server isn't told.
    pub fn dismiss_server_notice(&self, kind: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let host = st.host.clone();
        st.server_notices.dismiss(&host, kind);
    }

    /// Opens on the first step, as the dialog's own effect resets it.
    pub fn open_discord_dialog(&self) {
        self.shared.lock().expect("ui state").discord_dialog =
            Some(discord_import::Dialog { step: 1, ..Default::default() });
    }

    pub fn close_discord_dialog(&self) {
        self.shared.lock().expect("ui state").discord_dialog = None;
    }

    pub fn discord_step(&self, step: u8) {
        if let Some(d) = self.shared.lock().expect("ui state").discord_dialog.as_mut() {
            d.step = step;
        }
    }

    pub fn pick_discord_dm(&self, channel_id: &str) {
        if let Some(d) = self.shared.lock().expect("ui state").discord_dialog.as_mut() {
            d.picked = Some(channel_id.to_string());
        }
    }

    /// `next()`: the picked DM, read into a plan. Without a package, as after the debug
    /// verb, the picked row alone.
    pub fn discord_next(&self) {
        if discord_job::has_package() {
            return discord_job::plan(self.shared.clone());
        }
        if let Some(d) = self.shared.lock().expect("ui state").discord_dialog.as_mut() {
            let Some(dm) = d.dms.iter().find(|x| Some(&x.channel_id) == d.picked.as_ref()).cloned() else { return };
            d.plan = Some(gryt_core::discord_import::Plan { dm, links_until: d.links_until });
            d.step = 3;
        }
    }

    /// "Dismiss", or "Not now" on the offer to add your side.
    pub fn dismiss_discord(&self) {
        let asked = {
            let st = self.shared.lock().expect("ui state");
            matches!(discord_job::shown(&st), Some(gryt_core::discord_import::State::Asked { .. })).then(|| st.dm_open.clone()).flatten()
        };
        match asked {
            Some(open) => drop(self.shared.lock().expect("ui state").discord_asked_dismissed.insert(open)),
            None => discord_job::dismiss(&self.shared),
        }
    }

    pub fn pause_discord(&self) {
        discord_job::pause(&self.shared);
    }

    /// Either answer takes the prompt away. Gryt stores it in settings; the
    /// port has nowhere to yet, so a show doesn't reach the card.
    pub fn answer_game(&self, app_id: &str) {
        self.shared.lock().expect("ui state").game_prompts.retain(|(id, _)| id != app_id);
    }

    pub fn toggle_report_user_block(&self) {
        if let Some(d) = self.shared.lock().expect("ui state").report_user.as_mut() {
            d.also_block = !d.also_block;
        }
    }

    /// Report. The block doesn't wait on the report: it's the reporter's own
    /// act, and a server too old for `user:report` still takes it.
    pub fn submit_report_user(&self, window: &mut Window, cx: &mut App) {
        let reason = self.report_reason.read(cx).text().to_string();
        let submit = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(draft) = st.report_user.clone() else { return };
            let already = gryt_core::report_user::is_blocked(&st.blocked, &draft.target.server_user_id);
            let Some(submit) = gryt_core::report_user::submit(&draft, &reason, already) else { return };
            if st.token.is_empty() {
                return;
            }
            st.report_waiting.start(&submit.server_user_id, now_ms());
            if submit.also_block {
                hide_dm_with(&mut st, &submit.server_user_id);
            }
            submit
        };
        let _ = self.commands.send(Command::ReportUser {
            server_user_id: submit.server_user_id.clone(),
            reason: submit.reason,
        });
        if submit.also_block {
            let _ = self.commands.send(Command::Block(submit.server_user_id));
        }
        self.close_report_user(window, cx);
    }

    /// `useReportForm().open`. The form starts from `draft`, which is empty
    /// unless the caller knows what the report is about.
    pub fn open_bug_report(
        &self,
        kind: gryt_core::bug_report::Kind,
        draft: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let size = window.viewport_size();
        let screen = gryt_core::bug_report::Screen {
            width: f32::from(size.width).round() as u32,
            height: f32::from(size.height).round() as u32,
            scale: (window.scale_factor() as f64 * 100.0).round() / 100.0,
        };
        self.shared.lock().expect("ui state").bug_report =
            Some(bug_report::Form::new(kind, Some(screen)));
        let placeholder = gryt_core::bug_report::copy(kind).placeholder;
        let draft = draft.to_string();
        self.bug_message.update(cx, |f, cx| {
            f.set_placeholder(placeholder);
            f.set_text(draft, window, cx);
        });
        let handle = self.bug_message.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn close_bug_report(&self, window: &mut Window, cx: &mut App) {
        self.shared.lock().expect("ui state").bug_report = None;
        let handle = self.composer.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn toggle_bug_details(&self, json: bool) {
        if let Some(f) = self.shared.lock().expect("ui state").bug_report.as_mut() {
            if json {
                f.show_json = !f.show_json;
            } else {
                f.show_attached = !f.show_attached;
            }
        }
    }

    /// The port keeps no log of its own, so ticking it attaches nothing yet.
    pub fn toggle_bug_logs(&self) {
        if let Some(f) = self.shared.lock().expect("ui state").bug_report.as_mut() {
            // `[...recentLogs(), ...callTimeline()]`: the port keeps no console tail, so it's the call's lines.
            f.logs = if f.logs.is_some() { None } else { Some(call_stats::lines()) };
        }
    }

    /// `send()`. The report is built once and those bytes are what's posted.
    /// A failure leaves the message in the box.
    pub fn send_bug_report(&self, cx: &mut Context<Self>) {
        use gryt_core::bug_report as br;
        let message = self.bug_message.read(cx).text().to_string();
        let (body, url) = {
            let mut st = self.shared.lock().expect("ui state");
            let view = st.clone();
            let Some(form) = st.bug_report.as_mut() else { return };
            if form.sending || message.trim().is_empty() {
                return;
            }
            let report = br::build(form.kind, &message, None, &bug_report::diagnostics(&view, form));
            form.sending = true;
            form.error = None;
            let base = st
                .reports_url
                .clone()
                .or_else(|| std::env::var("GRYT_REPORTS_URL").ok())
                .unwrap_or_else(|| br::DEFAULT_URL.to_string());
            (br::body(&report), br::endpoint(&base))
        };
        let shared = self.shared.clone();
        let (done, wait) = tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt.block_on(async {
                    let sent = gryt_core::http::Body::json(body.as_bytes());
                    tokio::time::timeout(
                        std::time::Duration::from_millis(br::TIMEOUT_MS),
                        gryt_core::http::post_with_headers(&url, 64 * 1024, &sent, &[("X-Gryt-App", br::APP)]),
                    )
                    .await
                }),
                Err(e) => {
                    eprintln!("reports  no runtime: {e}");
                    return;
                }
            };
            let error = match outcome {
                Ok(Ok(r)) => br::explain(r.status, r.retry_after.as_deref(), now_ms()),
                Ok(Err(e)) => {
                    eprintln!("reports  POST {url}: {e}");
                    Some(br::NETWORK_FAILED.to_string())
                }
                Err(_) => Some(br::NETWORK_FAILED.to_string()),
            };
            let mut st = shared.lock().expect("ui state");
            if let Some(form) = st.bug_report.as_mut() {
                form.sending = false;
                match error {
                    None => form.sent = true,
                    Some(e) => form.error = Some((e, message)),
                }
            }
            let _ = done.send(());
        });
        cx.spawn(async move |this, cx| {
            let _ = wait.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub fn fetch_reports(&self) {
        use gryt_core::reports as rp;
        let ask = {
            let mut st = self.shared.lock().expect("ui state");
            st.reports_error = None;
            if st.failed {
                st.reports_loading = false;
                st.reports_error = Some(rp::NOT_CONNECTED.to_string());
                false
            } else if st.token.is_empty() {
                st.reports_loading = false;
                st.reports_error = Some(rp::JOIN_AGAIN.to_string());
                false
            } else {
                st.reports_loading = true;
                true
            }
        };
        if ask {
            let _ = self.commands.send(Command::ListReports);
        }
    }

    /// A message card's buttons. Dismiss goes straight away; the other two
    /// open a confirmation first.
    pub fn report_action(&self, message_id: &str, action: gryt_core::reports::MessageAction) {
        use gryt_core::reports::MessageAction;
        if action == MessageAction::Approve {
            self.resolve_report(message_id, action);
        } else {
            self.shared.lock().expect("ui state").report_confirm = Some((message_id.to_string(), action));
        }
    }

    pub fn resolve_report(&self, message_id: &str, action: gryt_core::reports::MessageAction) {
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            st.report_confirm = None;
            if st.token.is_empty() {
                return;
            }
            let Some(report) = st.reports.iter().find(|r| r.message_id == message_id) else { return };
            gryt_core::reports::resolve_payload(report, action)
        };
        let _ = self.commands.send(Command::ResolveReport(payload));
    }

    /// A person card's buttons. Dismiss goes straight away; kick and ban
    /// confirm first.
    pub fn user_report_action(&self, reported: &str, action: gryt_core::reports::UserAction) {
        use gryt_core::reports::UserAction;
        if action == UserAction::Dismiss {
            self.resolve_user_report(reported, action);
        } else {
            self.shared.lock().expect("ui state").user_report_confirm = Some((reported.to_string(), action));
        }
    }

    pub fn resolve_user_report(&self, reported: &str, action: gryt_core::reports::UserAction) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.user_report_confirm = None;
            if st.token.is_empty() {
                return;
            }
        }
        let payload = gryt_core::reports::resolve_user_payload(reported, action);
        let _ = self.commands.send(Command::ResolveUserReport(payload));
    }

    pub fn close_report_confirms(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.report_confirm = None;
        st.user_report_confirm = None;
    }

    /// One tick in the grid. It saves the whole role at once, from the
    /// definition, so nothing else about the role is reset by it.
    pub fn toggle_grid_cell(&self, role_id: &str, permission: &str) {
        use gryt_core::role_grid as rg;
        if gryt_core::role_order::read_only(role_id) {
            return;
        }
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            let token = st.token.clone();
            if let Some(refused) = gryt_core::moderation::refusal(!st.failed, Some(token.as_str())) {
                toasts::push(&mut st, toasts::line("grid", refused.text(), toasts::Tone::Bad, now_ms()));
                return;
            }
            let Some(def) = st.role_defs.iter().find(|d| d.id == role_id).cloned() else {
                return;
            };
            let current = st
                .role_drafts
                .get(role_id)
                .cloned()
                .unwrap_or_else(|| def.permissions.clone());
            let on = !current.iter().any(|p| p == permission);
            let next = rg::with_permission(&current, permission, on);
            st.role_saves += 1;
            st.role_drafts.insert(role_id.to_string(), next.clone());
            rg::save_payload(&def, &next)
        };
        let _ = self.commands.send(Command::SaveRole(payload));
    }

    pub fn set_grid_compare(&self, on: bool) {
        self.shared.lock().expect("ui state").grid_compare = on;
    }

    /// Picking either side of the comparison turns it on.
    pub fn set_grid_side(&self, left: bool, role_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let (mut l, mut r) = st.grid_pair.clone().unwrap_or_default();
        if left { l = role_id.to_string() } else { r = role_id.to_string() }
        st.grid_pair = Some((l, r));
        st.grid_compare = true;
    }

    /// One change to a role's settings, saved whole. Editing an existing
    /// role commits as you go, the way the panel does there.
    fn save_role_def(&self, change: impl FnOnce(&mut gryt_core::invites::Definition)) {
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            let token = st.token.clone();
            if let Some(refused) = gryt_core::moderation::refusal(!st.failed, Some(token.as_str())) {
                toasts::push(&mut st, toasts::line("roles", refused.text(), toasts::Tone::Bad, now_ms()));
                return;
            }
            let Some(id) = st.role_editing.clone() else { return };
            let drafts = st.role_drafts.get(&id).cloned();
            let Some(def) = st.role_defs.iter_mut().find(|d| d.id == id) else { return };
            change(def);
            let permissions = drafts.unwrap_or_else(|| def.permissions.clone());
            let payload = gryt_core::role_grid::save_payload(def, &permissions);
            st.role_saves += 1;
            payload
        };
        let _ = self.commands.send(Command::SaveRole(payload));
    }

    pub fn toggle_role_mention(&self) {
        self.save_role_def(|d| d.mentionable = d.mentionable.map(|m| !m));
    }

    pub fn toggle_role_invite(&self) {
        self.save_role_def(|d| d.grantable_by_invite = !d.grantable_by_invite);
    }

    /// `onBlur`: both fields go together, blank as none.
    pub fn commit_role_auto(&self) {
        let typed = {
            let st = self.shared.lock().expect("ui state");
            st.role_editing.as_ref().and_then(|id| st.role_auto.get(id).cloned())
        };
        let Some((days, messages)) = typed else { return };
        self.save_role_def(move |d| {
            d.auto_grant_after_days = gryt_core::role_settings::parse_count(&days);
            d.auto_grant_after_messages = gryt_core::role_settings::parse_count(&messages);
        });
    }

    pub fn set_role_default(&self, account: bool, role_id: &str) {
        let ok = {
            let mut st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                false
            } else {
                if account {
                    st.role_defaults.account = role_id.to_string();
                } else {
                    st.role_defaults.local = role_id.to_string();
                }
                true
            }
        };
        if ok {
            let payload = gryt_core::role_settings::defaults_payload(account, role_id);
            let _ = self.commands.send(Command::SetRoleDefault(payload));
        }
    }

    /// The list and the role definitions together: the matrix needs both,
    /// and both need `manage_roles`.
    pub fn refresh_templates(&self) {
        let ok = {
            let st = self.shared.lock().expect("ui state");
            !st.failed && !st.token.is_empty()
        };
        if ok {
            let _ = self.commands.send(Command::ListTemplates);
            let _ = self.commands.send(Command::ListRoleDefinitions);
        }
    }

    /// `setTimeout(refresh, 400)` after a save or a delete.
    fn refresh_templates_later(&self) {
        let tx = self.commands.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(
                gryt_core::templates::REFRESH_AFTER_MS,
            ));
            let _ = tx.send(Command::ListTemplates);
            let _ = tx.send(Command::ListRoleDefinitions);
        });
    }

    pub fn select_template(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(t) = st.tpl_list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        st.tpl_selected = Some(t.id);
        st.tpl_name = t.name.unwrap_or_default();
        st.tpl_rules = t.rules;
    }

    pub fn new_template(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.tpl_selected = Some(gryt_core::templates::NEW_TEMPLATE.to_string());
        st.tpl_name.clear();
        st.tpl_rules.clear();
    }

    pub fn cancel_template(&self) {
        self.shared.lock().expect("ui state").tpl_selected = None;
    }

    pub fn click_template_cell(&mut self, role_id: &str, permission: &str) {
        use gryt_core::scope;
        let mut st = self.shared.lock().expect("ui state");
        let next = scope::next_cell(scope::cell_state(&st.tpl_rules, role_id, permission));
        st.tpl_rules = scope::with_cell(&st.tpl_rules, role_id, permission, next);
    }

    pub fn save_template(&self) {
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(selected) = st.tpl_selected.clone() else {
                return;
            };
            let token = st.token.clone();
            if let Some(refused) =
                gryt_core::templates::save_refusal(!st.failed, &token, &st.tpl_name)
            {
                toasts::push(&mut st, toasts::line("templates", refused, toasts::Tone::Bad, now_ms()));
                return;
            }
            st.tpl_saving = true;
            gryt_core::templates::save_payload(&selected, &st.tpl_name, &st.tpl_rules)
        };
        let _ = self.commands.send(Command::SaveTemplate(payload));
        self.refresh_templates_later();
    }

    /// No confirmation there. Every channel and folder on it goes back to
    /// Everyone, which can open channels the template was keeping closed.
    pub fn delete_template(&self, id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                return;
            }
            if st.tpl_selected.as_deref() == Some(id) {
                st.tpl_selected = None;
            }
        }
        let _ = self.commands.send(Command::DeleteTemplate(id.to_string()));
        self.refresh_templates_later();
    }

    /// Opening a field's dropdown. A field holding a picked member empties
    /// when it is focused, so the list shows everyone again.
    pub fn focus_replace_field(&self, which: u8) {
        let mut st = self.shared.lock().expect("ui state");
        let target_picked = st.members.iter().any(|m| m.id == st.replace_target);
        let new_picked = st.members.iter().any(|m| m.id == st.replace_new);
        if which == 0 && target_picked {
            st.replace_target.clear();
        }
        if which == 1 && new_picked {
            st.replace_new.clear();
        }
        st.replace_open = Some(which);
    }

    /// A dropdown row. Both fields take the member's server user id, the
    /// "New Gryt User ID" field included.
    pub fn pick_replace_member(&self, which: u8, server_user_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        if which == 0 {
            st.replace_target = server_user_id.to_string();
        } else {
            st.replace_new = server_user_id.to_string();
        }
        st.replace_open = None;
    }

    pub fn set_replace_confirm(&self, open: bool) {
        self.shared.lock().expect("ui state").replace_confirm = open;
    }

    /// `handleReplace`, from the confirmation's button.
    pub fn replace_user(&self) {
        let command = {
            let mut st = self.shared.lock().expect("ui state");
            st.replace_confirm = false;
            let token = st.token.clone();
            if let Some(refused) = gryt_core::user_replace::refusal(
                !st.failed,
                &token,
                &st.replace_target,
                &st.replace_new,
            ) {
                toasts::push(&mut st, toasts::line("replace", refused, toasts::Tone::Bad, now_ms()));
                return;
            }
            st.replace_since = Some(now_ms());
            Command::ReplaceUser {
                target: st.replace_target.clone(),
                new_gryt_user_id: st.replace_new.trim().to_string(),
            }
        };
        let _ = self.commands.send(command);
    }

    /// The guard every invite emit runs, toasting rather than sending into
    /// a dead socket. True when it may go.
    fn invite_guard(&self) -> bool {
        let mut st = self.shared.lock().expect("ui state");
        let token = st.token.clone();
        match gryt_core::moderation::refusal(!st.failed, Some(token.as_str())) {
            None => true,
            Some(refused) => {
                toasts::push(
                    &mut st,
                    toasts::line("invites", refused.text(), toasts::Tone::Bad, now_ms()),
                );
                false
            }
        }
    }

    pub fn refresh_invites(&self) {
        if self.invite_guard() {
            let _ = self.commands.send(Command::ListInvites);
        }
    }

    pub fn create_invite(&self) {
        if !self.invite_guard() {
            return;
        }
        let payload = {
            let st = self.shared.lock().expect("ui state");
            gryt_core::invites::create_payload(&st.invite_draft)
        };
        let _ = self.commands.send(Command::CreateInvite(payload));
    }

    pub fn revoke_invite(&self, code: &str) {
        if self.invite_guard() {
            let _ = self.commands.send(Command::RevokeInvite(code.to_string()));
        }
    }

    pub fn toggle_infinite_uses(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.invite_draft.infinite = !st.invite_draft.infinite;
    }

    /// GRYT-135. Connected over 127.0.0.1 with nothing better known, a link
    /// would point whoever opens it at their own machine, so it refuses.
    /// This POC runs no server of its own, so there is no advertisement.
    pub fn copy_invite(&self, code: &str, cx: &mut Context<Self>) {
        use gryt_core::invites as inv;
        let host = self.shared.lock().expect("ui state").host.clone();
        match inv::copy(&host, None, code) {
            inv::Copy::Link { url, toast } => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
                let mut st = self.shared.lock().expect("ui state");
                toasts::push(&mut st, toasts::line("invite-copy", toast, toasts::Tone::Good, now_ms()));
            }
            inv::Copy::Refused => {
                let now = now_ms();
                let mut st = self.shared.lock().expect("ui state");
                let mut wrong = toasts::line("invite-unreachable", inv::UNREACHABLE, toasts::Tone::Bad, now);
                wrong.until = now + inv::UNREACHABLE_MS;
                let mut fix = toasts::line("invite-unreachable-fix", inv::UNREACHABLE_FIX, toasts::Tone::Plain, now);
                fix.until = now + inv::UNREACHABLE_FIX_MS;
                fix.stacked = true;
                toasts::push(&mut st, wrong);
                toasts::push(&mut st, fix);
            }
        }
    }

    /// The code-less link on an open server.
    pub fn copy_open_link(&self, cx: &mut Context<Self>) {
        use gryt_core::invites as inv;
        let host = self.shared.lock().expect("ui state").host.clone();
        if let inv::OpenLink::Ok(url) = inv::open_server_link(&host, None) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("invite-copy", inv::COPIED, toasts::Tone::Good, now_ms()));
        }
    }

    /// The emoji tab's text fields, for whichever place mounts it.
    pub fn emoji_fields(&self) -> emoji_upload::Fields<'_> {
        emoji_upload::Fields {
            names: &self.emoji_names,
            import_url: &self.import_url,
            import_filter: &self.import_filter,
            import_names: &self.import_names,
            rename: &self.emoji_name,
        }
    }

    pub fn dismiss_bot_token(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.bot_token = None;
    }

    /// `onUnban`. Answered by `server:unban:success`, which asks for the list again.
    pub fn unban(&self, gryt_user_id: &str) {
        let _ = self.commands.send(Command::Unban { gryt_user_id: gryt_user_id.to_string() });
    }

    /// `bots ...`: the bots tab filled from the debug socket, so a shot can
    /// be taken without deploying one.
    fn fake_bots(&self, rest: &str) {
        use gryt_core::bots::Policy;
        use gryt_core::protocol::BotEntry;
        use serde_json::json;

        let mut words = rest.split_whitespace();
        let verb = words.next().unwrap_or_default();
        let arg = words.next().unwrap_or_default();
        let mut st = self.shared.lock().expect("ui state");
        match verb {
            "fill" => {
                let bots = vec![
                    BotEntry {
                        registration_id: "r-welcome".into(),
                        bot_id: Some("bot_4f2a91c7e8d3".into()),
                        nickname: "Welcomebot".into(),
                        description: Some("Greets people when they first turn up.".into()),
                        requested: vec![
                            "send_messages".into(),
                            "read_messages".into(),
                            "mention_everyone".into(),
                        ],
                        granted: Vec::new(),
                        rank: 10,
                        status: "pending".into(),
                        awaiting_claim: false,
                        created_at: Some(json!("2026-11-09T07:30:00Z")),
                        decided_at: None,
                        more: Vec::new(),
                    },
                    BotEntry {
                        registration_id: "r-automod".into(),
                        bot_id: Some("bot_91ce4470aa18".into()),
                        nickname: "Automod".into(),
                        description: None,
                        requested: vec!["read_messages".into(), "manage_messages".into()],
                        granted: vec!["read_messages".into(), "manage_messages".into()],
                        rank: 60,
                        status: "approved".into(),
                        awaiting_claim: false,
                        created_at: Some(json!("2026-10-02T11:00:00Z")),
                        decided_at: Some(json!("2026-10-02T11:04:00Z")),
                        // Asked for since it was let in (GRYT-2006).
                        more: vec!["ban_members".into(), "kick_members".into()],
                    },
                    BotEntry {
                        registration_id: "r-quiet".into(),
                        bot_id: None,
                        nickname: "Deploybot".into(),
                        description: None,
                        requested: Vec::new(),
                        granted: Vec::new(),
                        rank: 0,
                        status: "approved".into(),
                        awaiting_claim: true,
                        created_at: Some(json!("2026-11-08T16:20:00Z")),
                        decided_at: Some(json!("2026-11-08T16:20:00Z")),
                        more: Vec::new(),
                    },
                    BotEntry {
                        registration_id: "r-scraper".into(),
                        bot_id: Some("bot_cc01de99f742".into()),
                        nickname: "Scraper".into(),
                        description: None,
                        requested: vec!["read_messages".into()],
                        granted: Vec::new(),
                        rank: 0,
                        status: "denied".into(),
                        awaiting_claim: false,
                        created_at: Some(json!("2026-09-14T09:12:00Z")),
                        decided_at: Some(json!("2026-09-14T09:13:00Z")),
                        more: Vec::new(),
                    },
                ];
                for bot in &bots {
                    if let Some(seeded) = gryt_core::bots::seed(
                        st.bot_ticked.get(&bot.registration_id),
                        gryt_core::bots::Status::parse(&bot.status),
                        &bot.requested,
                        &bot.more,
                    ) {
                        st.bot_ticked.insert(bot.registration_id.clone(), seeded);
                    }
                }
                // `bots settled` drops the two waiting ones, so the
                // answered list fits in one window.
                st.bots = Some(if arg == "settled" {
                    bots.into_iter()
                        .filter(|b| b.status != "pending" && b.more.is_empty())
                        .collect()
                } else {
                    bots
                });
                st.bot_policy = Policy::Request;
                st.bots_busy = false;
            }
            "empty" => {
                st.bots = Some(Vec::new());
                st.bot_ticked.clear();
                st.bots_busy = false;
            }
            "token" => {
                st.bot_token = Some((
                    "Deploybot".into(),
                    "gbt_7Qa2x9LmR4tVbNc1ZpHyEjWfKdSgUo53".into(),
                ));
            }
            "busy" => st.bots_busy = arg != "off",
            "policy" => {
                st.bot_policy = if arg == "off" { Policy::Disabled } else { Policy::Request }
            }
            "name" => st.bot_name = rest.trim_start_matches("name").trim().to_string(),
            other => println!("bots unknown: {other}"),
        }
    }

    /// `mod …`: the three moderation tabs filled from the debug socket, so
    /// a shot can be taken without banning anybody on the dev server.
    fn fake_moderation(&self, rest: &str) {
        use gryt_core::protocol::{AuditEntry, Ban, JoinRequest};
        use serde_json::json;

        let mut st = self.shared.lock().expect("ui state");
        let mut words = rest.split_whitespace();
        match words.next().unwrap_or_default() {
            "bans" => {
                st.bans = vec![
                    Ban {
                        gryt_user_id: "u-spam".into(),
                        banned_by_server_user_id: "u-sivert".into(),
                        reason: Some("Posting invite links in every channel.".into()),
                        created_at: Some(json!("2026-11-02T18:12:00Z")),
                        expires_at: None,
                        nickname: Some("linkbot".into()),
                        banned_by_nickname: Some("Sivert".into()),
                    },
                    Ban {
                        gryt_user_id: "u-shout".into(),
                        banned_by_server_user_id: "plugin:automod".into(),
                        reason: Some("Flood: 40 messages in 12 seconds.".into()),
                        created_at: Some(json!("2026-11-08T21:40:00Z")),
                        expires_at: Some(json!("2026-11-15T21:40:00Z")),
                        nickname: Some("allcaps".into()),
                        banned_by_nickname: None,
                    },
                    Ban {
                        gryt_user_id: "u-7f3a9c21".into(),
                        banned_by_server_user_id: String::new(),
                        reason: None,
                        created_at: Some(json!("2026-10-19T09:03:00Z")),
                        expires_at: None,
                        nickname: None,
                        banned_by_nickname: None,
                    },
                ];
                st.bans_loaded = true;
            }
            "audit" => {
                st.audit = vec![
                    AuditEntry {
                        created_at: Some(json!("2026-11-09T08:55:00Z")),
                        event_id: "e-1".into(),
                        actor_server_user_id: Some("u-sivert".into()),
                        action: "role.update".into(),
                        target: Some("moderator".into()),
                        meta: Some(json!({ "added": ["manage_messages"], "rank": 60 })),
                    },
                    AuditEntry {
                        created_at: Some(json!("2026-11-09T08:41:00Z")),
                        event_id: "e-2".into(),
                        actor_server_user_id: Some("plugin:automod".into()),
                        action: "member.ban".into(),
                        target: Some("allcaps".into()),
                        meta: Some(json!("Flood: 40 messages in 12 seconds.")),
                    },
                    AuditEntry {
                        created_at: Some(json!("2026-11-09T06:00:00Z")),
                        event_id: "e-3".into(),
                        actor_server_user_id: None,
                        action: "server.backup".into(),
                        target: None,
                        meta: None,
                    },
                ];
            }
            "requests" => {
                st.join_requests = vec![
                    JoinRequest {
                        gryt_user_id: "u-ask1".into(),
                        nickname: "Kari".into(),
                        note: Some("Henrik sent me, we play on Thursdays.".into()),
                        created_at: Some(json!("2026-11-09T07:12:00Z")),
                    },
                    JoinRequest {
                        gryt_user_id: "u-ask2".into(),
                        nickname: "nobodyinparticular".into(),
                        note: None,
                        created_at: Some(json!("2026-11-08T23:58:00Z")),
                    },
                ];
                st.join_requests_loaded = true;
                st.deciding = None;
            }
            "empty" => match words.next().unwrap_or_default() {
                "bans" => {
                    st.bans.clear();
                    st.bans_loaded = true;
                }
                _ => {
                    st.join_requests.clear();
                    st.join_requests_loaded = true;
                }
            },
            "deciding" => {
                let which = words.next().unwrap_or_default();
                st.deciding = (which != "none" && !which.is_empty()).then(|| which.to_string());
            }
            "unban" => self.unban(words.next().unwrap_or_default()),
            other => println!("mod unknown: {other}"),
        }
    }

    pub fn set_roles_query(&self, query: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.roles_query = query.to_string();
    }

    pub fn edit_role(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.role_editing = Some(id.to_string());
    }

    pub fn toggle_filtered(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.filtered_expanded = !st.filtered_expanded;
    }

    pub fn clear_filtered(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.filtered.clear();
        st.filtered_expanded = false;
    }

    /// `openFiltered`: admit it, take its row away, then open it.
    ///
    /// It may not be in the directory at all, since its arrival was the thing
    /// that got dropped. That server is asked for its list again, and the row
    /// opens when it lands.
    pub fn admit_filtered(&self, host: &str, conversation_id: &str) {
        let known = {
            let mut st = self.shared.lock().expect("ui state");
            if st.host == host {
                st.contact.knowledge.known.insert(conversation_id.to_string());
            }
            st.filtered =
                gryt_core::contact_filter::dismiss(&st.filtered, host, conversation_id);
            dm_feeds::store()
                .all()
                .iter()
                .any(|e| e.host == host && e.conversation.conversation_id == conversation_id)
        };
        if known {
            self.open_dm(conversation_id);
            return;
        }
        self.pending_filtered(host, conversation_id);
        let _ = self.commands.send(Command::ListDirectMessages);
    }

    fn pending_filtered(&self, host: &str, conversation_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.pending_filtered = Some((host.to_string(), conversation_id.to_string()));
    }

    pub fn open_dm(&self, conversation_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.dm_open = Some(conversation_id.to_string());
            st.dm_message_pins.clear();
            st.unread.remove(conversation_id);
            if let Some(mls) = st.mls.clone() {
                let _ = mls.send(mls_desktop::Job::Opened { conversation_id: conversation_id.to_string() });
            }
        }
        // `Pinned`'s own effect, once per conversation. The hook keeps the
        // list current after that, which `chat:pinned` does here.
        let _ = self.commands.send(Command::FetchPins {
            conversation_id: conversation_id.to_string(),
        });
    }

    /// `?fakedms`: the boards' conversations beside the real ones
    /// (GRYT-1741). A fresh server refuses every `dm:open`, so this is how
    /// the list has rows at all on a dev box.
    pub fn set_fake_dms(&self, on: bool) {
        use gryt_core::fake_participants::dms;
        let mut st = self.shared.lock().expect("ui state");
        let host = st.host.clone();
        st.members.retain(|m| !dms::people().iter().any(|(id, _, _)| *id == m.id));
        if !on {
            dm_feeds::store().forget_host(&host);
            dm_feeds::store().clear_previews(&host);
            return;
        }
        // The panel reads the other side off the member list, the way
        // `memberListMap[activeDm.other.server_user_id]` does there. A DM on
        // this server means they are a member of it.
        for (id, name, status) in dms::people() {
            st.members.push(Row {
                id,
                name: name.to_string(),
                tag: None,
                role: "member".into(),
                presence: status.into(),
                level: 0.0,
                target: 0.0,
                avatar: None,
                worn: None,
                banner: None,
                avatar_video: false,
                activity: (name == "Carlo").then(|| "Factorio".to_string()),
                game: None,
                // The fakes say nothing, which draws no chip.
                tier: String::new(),
                roles: Vec::new(),
                joined_ms: None,
                renames: (None, None),
                fingerprint: None,
                profile: gryt_core::card_generated::card_profile_for(&serde_json::Value::Null, name),
            });
        }
        let conversations = dms::conversations(now_ms());
        for c in &conversations {
            if let Some(line) = dms::preview(&c.conversation_id) {
                dm_feeds::store().set_preview(
                    gryt_core::dm_rows::preview_key(&host, &c.conversation_id),
                    line.to_string(),
                );
            }
        }
        dm_feeds::store().set_host(&host, conversations);
    }

    pub fn open_voice_sheet(&self) {
        self.shared.lock().expect("ui state").voice_sheet = true;
    }

    pub fn close_voice_sheet(&self) {
        self.shared.lock().expect("ui state").voice_sheet = false;
    }

    pub fn set_voice_stop(&self, stop: gryt_core::voice_grip::Stop) {
        self.shared.lock().expect("ui state").voice_stop = stop;
    }

    /// The grip's click, which is the only way to this in the port so far:
    /// hidden, preset 1, preset 2, full, hidden.
    pub fn cycle_voice_stop(&self, room: i64) {
        let mut st = self.shared.lock().expect("ui state");
        st.voice_stop = gryt_core::voice_grip::next_stop(st.voice_stop, room);
    }

    /// `stay`. Back to zero, not to the start of the warning window: the SFU
    /// restarts its whole clock on `still_here`, so a countdown that
    /// reappeared would count to nothing.
    pub fn stay_in_call(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if st.alone_since.is_some() {
            st.alone_since = Some(now_ms());
            st.alone_countdown = None;
        }
    }

    /// `useAloneInCall`'s effect and interval in one, run off the frame
    /// clock. Hanging up is done here rather than inside the count, so the
    /// frame that drew "0s" has already gone out.
    /// `usePeerVoiceSounds`: a sound when someone joins or leaves the call you're connected to.
    fn tick_peer_sounds(&self) {
        use gryt_core::voice_call::{peer_change, peers_in_channel, PeerChange};
        type Seen = (usize, String, std::collections::BTreeSet<String>);
        static LAST: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
        let now: Option<Seen> = {
            let st = self.shared.lock().expect("ui state");
            (st.voice_state == gryt_core::voice_lifecycle::Connection::Connected).then_some(()).and(st.in_voice.clone()).map(|ch| {
                let peers = peers_in_channel(&st.roster, &ch, &st.me);
                (std::sync::Arc::as_ptr(&self.shared) as usize, ch, peers)
            })
        };
        let before = std::mem::replace(&mut *LAST.lock().expect("peer sounds"), now.clone());
        // The people already there when you join are the baseline, not arrivals.
        let (Some((server, ch, peers)), Some((was_server, was_ch, was))) = (now, before) else { return };
        if (server, ch) != (was_server, was_ch) {
            return;
        }
        let change = peer_change(&was, &peers);
        if change.is_some() {
            println!("sound    {change:?}: {} in the call besides you", peers.len());
        }
        match change {
            Some(PeerChange::Join) => sounds::voice(sounds::Voice::PeerJoin),
            Some(PeerChange::Leave) => sounds::voice(sounds::Voice::PeerLeave),
            None => {}
        }
    }

    fn tick_alone(&mut self) {
        use gryt_core::voice_call::{call_countdown, ALONE_SECONDS};
        let (ended, alone_now) = {
            let mut st = self.shared.lock().expect("ui state");
            // A call, not a voice channel. A channel is never ended for being
            // quiet, which is why this counts people rather than seats.
            // The call's tiles, as Gryt counts them: presence reads "afk" for someone idle in the call.
            let alone = st.in_voice.as_deref().is_some_and(|ch| {
                crate::voice_view::in_channel(&st.roster, ch, Some(ch), &st.me).iter().all(|id| *id == st.me)
            });
            if !alone {
                st.alone_since = None;
                st.alone_countdown = None;
                (false, false)
            } else {
                let since = *st.alone_since.get_or_insert_with(now_ms);
                let limit = st.alone_seconds.unwrap_or(ALONE_SECONDS);
                let count = call_countdown((now_ms() - since) / 1000, limit);
                st.alone_countdown = count.seconds_left;
                (count.ended, true)
            }
        };
        if ended && alone_now {
            self.leave_voice();
        }
    }

    /// On every server: an item can switch servers before the menu shuts.
    pub fn close_rail_menu(&self) {
        sidebar_menu::close_sub();
        for s in &self.servers {
            s.shared.lock().expect("ui state").rail_menu = None;
        }
    }

    pub fn open_rail_menu(&self, ix: usize, at: gpui::Point<gpui::Pixels>) {
        let Some(server) = self.servers.get(ix) else { return };
        let name = {
            let st = server.shared.lock().expect("ui state");
            if st.server.is_empty() { server.host.clone() } else { st.server.clone() }
        };
        self.close_row_menu();
        self.close_server_menu();
        self.close_account_menu();
        self.shared.lock().expect("ui state").rail_menu = Some(rail_menu::Open { host: server.host.clone(), name, at });
    }

    /// `setGlobalContactRule`, on every server's copy, then each server hears its own answer.
    pub fn set_contact_global(&self, kind: gryt_core::contact_prefs::Kind, rule: gryt_core::contact_prefs::Rule) {
        use gryt_core::contact_prefs::Kind;
        for server in &self.servers {
            {
                let mut st = server.shared.lock().expect("ui state");
                match kind {
                    Kind::Messages => st.contact_prefs.global.messages = rule,
                    Kind::Calls => st.contact_prefs.global.calls = rule,
                }
            }
            push_contact_prefs(server);
        }
    }

    /// `setServerContactRule`: `None` is Default.
    pub fn set_contact_override(&self, host: &str, kind: gryt_core::contact_prefs::Kind, rule: Option<gryt_core::contact_prefs::Rule>) {
        if let Some(server) = self.servers.iter().find(|s| s.host == host) {
            gryt_core::contact_prefs::set_server_rule(&mut server.shared.lock().expect("ui state").contact_prefs, host, kind, rule);
            push_contact_prefs(server);
        }
    }

    pub fn close_list_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").list_menu = None;
    }

    pub fn open_list_menu(&self, at: gpui::Point<gpui::Pixels>) {
        self.close_row_menu();
        self.close_server_menu();
        self.close_account_menu();
        self.close_rail_menu();
        self.shared.lock().expect("ui state").list_menu = Some(at);
    }

    /// `insertFromPalette` for a separator or a spacer, after the last item as stored.
    pub fn add_from_palette(&self, kind: &str) {
        let items = self.shared.lock().expect("ui state").sidebar.clone();
        let position = gryt_core::sidebar::palette_position(&items, items.len());
        let (prefix, spacer_height) = if kind == "spacer" { ("sb_sp_", Some(16)) } else { ("sb_sep_", None) };
        let _ = self.commands.send(Command::SaveSidebarItem {
            item_id: format!("{prefix}{}", create_channel::short_id()),
            kind: kind.into(),
            position,
            label: None,
            spacer_height,
        });
    }

    /// `setSuppressEveryone`, then `mentions:list` again so the badges take the new answer.
    pub fn set_suppress_everyone(&self, host: &str, on: bool) {
        notify_prefs::set_suppress_everyone(host, on);
        if let Some(server) = self.servers.iter().find(|s| s.host == host) {
            let _ = server.commands.send(Command::ListMentions);
        }
    }

    pub fn close_account_menu(&self) {
        self.shared.lock().expect("ui state").account_menu = false;
    }

    pub fn close_server_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").server_menu = false;
    }

    /// `copyHost` in `ServerHeader`.
    pub fn copy_server_address(&self, host: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(host.to_string()));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("server-address", "Server address copied", toasts::Tone::Good, now_ms()));
    }

    pub fn close_row_menu(&self) {
        sidebar_menu::close_sub();
        let mut st = self.shared.lock().expect("ui state");
        st.row_menu = None;
        st.user_menu = None;
    }

    /// `handleCopyId`.
    pub fn copy_user_id(&self, server_user_id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(server_user_id.to_string()));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("copy-id", gryt_core::user_menu::COPIED, toasts::Tone::Good, now_ms()));
    }

    /// `useBlocks`' block and unblock. The list comes back on `user:blocked`.
    pub fn block(&self, server_user_id: &str, on: bool) {
        let id = server_user_id.to_string();
        let _ = self.commands.send(if on { Command::Block(id) } else { Command::Unblock(id) });
    }

    /// `MarkAsReadItem`'s `onClick`. The local clears first, then the emits,
    /// in the order `mark_read::work_for` lays them out.
    pub fn mark_read(&self, scope: &gryt_core::mark_read::Scope) {
        use gryt_core::mark_read::Clear;
        let work = {
            let st = self.shared.lock().expect("ui state");
            let unread: Vec<String> = st.unread.keys().cloned().collect();
            gryt_core::mark_read::work_for(scope, &unread)
        };
        {
            let mut st = self.shared.lock().expect("ui state");
            for clear in &work.clears {
                match clear {
                    Clear::Server => {
                        st.mentions.clear();
                        st.unread.clear();
                        st.first_unread.clear();
                    }
                    Clear::Conversation { id } => {
                        st.mentions.remove(id);
                        st.unread.remove(id);
                        st.first_unread.remove(id);
                    }
                }
            }
        }
        for emit in work.emits {
            let _ = self.commands.send(Command::MarkRead(emit));
        }
    }

    /// Carries the server, so it links from any server the reader is also in.
    pub fn copy_channel_mention(&self, channel_id: &str, host: &str, cx: &mut Context<Self>) {
        let href = gryt_core::mentions::channel_href(channel_id, Some(host));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(
            "[#channel]({href})"
        )));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(
            &mut st,
            toasts::line(
                "channel-mention",
                "Channel mention copied. Paste it into any message.",
                toasts::Tone::Good,
                now_ms(),
            ),
        );
    }

    /// Opened, so the channel is in sight when it lands.
    pub fn create_channel_in_folder(
        &mut self,
        folder_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let collapsed = {
            let st = self.shared.lock().expect("ui state");
            st.collapsed.iter().any(|c| c == folder_id)
        };
        if collapsed {
            self.toggle_folder(folder_id);
        }
        self.open_create_channel(
            gryt_core::channel_kind::Kind::Chat,
            Some(folder_id.to_string()),
            window,
            cx,
        );
    }

    pub fn create_channel_below(
        &mut self,
        after_item_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = {
            let st = self.shared.lock().expect("ui state");
            gryt_core::sidebar::folder_of(&st.sidebar, after_item_id)
        };
        self.open_create_channel(gryt_core::channel_kind::Kind::Chat, folder, window, cx);
        self.shared.lock().expect("ui state").create_after =
            Some(after_item_id.to_string());
    }

    /// `hideConversationWithUndo`. Hiding, with the way back attached: an Undo
    /// toast, and the Hidden group holds it.
    pub fn hide_conversation(&self, conversation_id: &str, title: &str) {
        let mut st = self.shared.lock().expect("ui state");
        gryt_core::hidden::hide(&mut st.hidden, conversation_id, now_ms());
        hidden_dms::save(&st.host, &st.me, &st.hidden);
        /* Otherwise a badge counted for a row nobody can see, and the
           server's own dot kept pointing at a conversation that is not in
           the list. */
        st.unread.remove(conversation_id);
        st.first_unread.remove(conversation_id);
        let until = now_ms() + gryt_core::hidden::UNDO_MS as i64;
        toasts::push(
            &mut st,
            toasts::Toast {
                id: format!("hidden:{conversation_id}"),
                text: gryt_core::hidden::hid_line(title),
                action: Some((
                    "Undo".into(),
                    toasts::Action::UnhideConversation {
                        conversation_id: conversation_id.to_string(),
                    },
                )),
                until,
                tone: toasts::Tone::Plain,
                stacked: false,
                close: false,
                second: None,
            },
        );
    }

    pub fn toast_action(&self, id: &str, action: &toasts::Action) {
        let mut st = self.shared.lock().expect("ui state");
        match action {
            toasts::Action::UnhideConversation { conversation_id } => {
                gryt_core::hidden::show(&mut st.hidden, conversation_id);
                hidden_dms::save(&st.host, &st.me, &st.hidden);
            }
            toasts::Action::OpenFriendRequest { host, server_user_id } => {
                st.friend_request_open =
                    Some((host.clone(), server_user_id.clone()));
            }
            toasts::Action::SilenceKeyWarnings => {
                st.dm_key_warnings_off = true;
                local_store::set_item(gryt_core::user_settings::KEY_WARNINGS_OFF_KEY, "1".into());
            }
            toasts::Action::SendHistory { host, conversation_id, to, name } => {
                let to_server = |s: &Server| s.host == *host;
                let mls = if st.host == *host { st.mls.clone() } else { self.servers.iter().find(|s| to_server(s)).and_then(|s| s.shared.lock().expect("ui state").mls.clone()) };
                if let Some(mls) = mls {
                    let _ = mls.send(mls_desktop::Job::ShareHistory { conversation_id: conversation_id.clone(), to: to.clone(), name: name.clone() });
                }
            }
            toasts::Action::NotNow => {}
            toasts::Action::YourDevices => {
                st.user_settings = Some("devices".into());
            }
            toasts::Action::WhatsNew { version } => {
                #[cfg(target_os = "macos")]
                if let Err(e) = whats_new::open(&mut st, Some(version), None) {
                    eprintln!("whatsnew {e}");
                }
                #[cfg(not(target_os = "macos"))]
                let _ = version;
            }
            toasts::Action::SoundSettings => {
                st.user_settings = Some("sound-video".into());
            }
            toasts::Action::SilenceMicWarning => {
                crate::prefs::set(&crate::prefs::MIC_SILENT_DISMISSED, true);
            }
        }
        toasts::dismiss(&mut st, id);
    }

    /// `termsGate.agree`: stored, then the waiting send goes and the box empties.
    fn agree_to_terms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        terms::agree();
        let queued = self.shared.lock().expect("ui state").terms_queued.take();
        let files = !self.composer.read(cx).staged.is_empty();
        match queued {
            // The channel box's own send with files waiting: send it again from the box, uploads and all.
            Some(Command::Send { thread_id: None, .. }) if files => self.composer.update(cx, |c, cx| c.submit_now(window, cx)),
            Some(command) => {
                let _ = self.commands.send(command);
                self.composer.update(cx, |c, cx| c.clear(window, cx));
            }
            None => {}
        }
    }

    fn close_menu(&self) {
        self.shared.lock().expect("ui state").menu = None;
    }

    /// + → Poll. The fields are emptied on open, the way the dialog's own
    /// effect resets its state.
    fn open_poll(&self, window: &mut Window, cx: &mut App) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.poll_open = true;
            st.poll = poll_dialog::Draft::default();
        }
        self.poll_question.update(cx, |f, cx| f.clear(window, cx));
        for field in &self.poll_options {
            field.update(cx, |f, cx| f.clear(window, cx));
        }
        let handle = self.poll_question.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// `fileInputRef.current?.click()`: the platform picker, any number of files, staged in the composer.
    fn choose_attachments(&self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        let composer = self.composer.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = composer.update(cx, |c, cx| c.stage(paths, cx));
        })
        .detach();
    }

    fn close_poll(&self, window: &mut Window, cx: &mut App) {
        self.shared.lock().expect("ui state").poll_open = false;
        let handle = self.composer.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// `removeOption`: the row goes and the ones under it move up, so the
    /// fields keep the order somebody typed them in.
    fn remove_poll_option(&self, at: usize, window: &mut Window, cx: &mut App) {
        let mut texts: Vec<String> = self
            .poll_options
            .iter()
            .map(|f| f.read(cx).text().to_string())
            .collect();
        if at >= texts.len() {
            return;
        }
        texts.remove(at);
        texts.push(String::new());
        for (field, text) in self.poll_options.iter().zip(texts) {
            field.update(cx, |f, cx| f.set_text(text, window, cx));
        }
    }

    fn post_poll(&self, window: &mut Window, cx: &mut App) {
        let question = self.poll_question.read(cx).text().trim().to_string();
        let options: Vec<String> = self
            .poll_options
            .iter()
            .map(|f| f.read(cx).text().trim().to_string())
            .filter(|o| !o.is_empty())
            .collect();
        let (conversation_id, draft) = {
            let st = self.shared.lock().expect("ui state");
            (st.open.clone(), st.poll.clone())
        };
        let Some(conversation_id) = conversation_id else { return };
        let _ = self.commands.send(Command::Poll {
            conversation_id,
            question,
            options,
            multi: draft.multi,
            anonymous: draft.anonymous,
            ends_in_seconds: draft.ends_in_seconds,
            allowed_roles: draft.limit_roles.then_some(draft.roles),
        });
        self.close_poll(window, cx);
    }

    /// `poll:vote`. An empty `choices` takes the vote back.
    fn vote(&self, conversation_id: &str, message_id: &str, choices: Vec<usize>) {
        let _ = self.commands.send(Command::Vote {
            conversation_id: conversation_id.to_string(),
            message_id: message_id.to_string(),
            choices,
        });
    }

    /// `handleFetch`: work out which site the link belongs to, ask our own
    /// server for the listing, and turn it into rows.
    pub fn fetch_emotes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let link = self.import_url.read(cx).text().trim().to_string();
        let (base, token) = {
            let st = self.shared.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        let Some(listing) = gryt_core::emote_import::listing_for(&link) else {
            let mut st = self.shared.lock().expect("ui state");
            st.import_problem = Some(gryt_core::emote_import::UNRECOGNISED.to_string());
            cx.notify();
            return;
        };
        {
            let mut st = self.shared.lock().expect("ui state");
            st.import_fetching = true;
            st.import_problem = None;
        }

        let url = format!("{base}{}", listing.path);
        let source = listing.source;
        let fixed = listing.title;
        let (done, wait) = tokio::sync::oneshot::channel::<Option<(Option<String>, Vec<gryt_core::emote_import::Emote>, Option<String>)>>();
        std::thread::spawn(move || {
            let _ = done.send(emote_import::fetch_listing(&url, &token, &base, source, fixed));
        });
        cx.spawn(async move |this, cx| {
            let Ok(got) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.take_listing(got, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What the fetch came back with, as rows. The dedupe is
    /// `preferredOfDuplicates`: where one shortcode is claimed twice, only
    /// the animated one starts picked, and both rows stay.
    fn take_listing(
        &mut self,
        got: Option<(Option<String>, Vec<gryt_core::emote_import::Emote>, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        use gryt_core::emote_import as core;
        let names = {
            let mut st = self.shared.lock().expect("ui state");
            st.import_fetching = false;
            let Some((title, emotes, problem)) = got else {
                st.import_problem = Some("Could not read that listing.".into());
                return;
            };
            if let Some(problem) = problem {
                st.import_problem = Some(problem);
            }
            if emotes.is_empty() {
                st.import_problem = Some("No emotes found on that link.".into());
                return;
            }
            let cut = emotes.len() > emote_import::ROWS;
            let emotes: Vec<_> = emotes.into_iter().take(emote_import::ROWS).collect();
            if cut {
                st.import_problem = Some(format!(
                    "Showing the first {} of that listing.",
                    emote_import::ROWS
                ));
            }

            let mut winners: Vec<(String, usize)> = Vec::new();
            for (at, e) in emotes.iter().enumerate() {
                let name = core::sanitize_name(&e.code);
                match winners.iter().position(|(n, _)| *n == name) {
                    Some(seen) => {
                        let held = &emotes[winners[seen].1];
                        if std::ptr::eq(core::prefer_animated(Some(held), e), e) {
                            winners[seen].1 = at;
                        }
                    }
                    None => winners.push((name, at)),
                }
            }

            st.import_emotes = emotes
                .iter()
                .enumerate()
                .map(|(at, e)| emote_import::Row {
                    name: core::sanitize_name(&e.code),
                    emote: e.clone(),
                    selected: winners.iter().any(|(_, w)| *w == at),
                    check: Default::default(),
                    status: emote_import::Status::Idle,
                    progress: 0,
                    last_error: None,
                })
                .collect();
            st.import_title = title;

            let existing: Vec<String> = custom_emoji::cache()
                .get(&st.http_base())
                .into_iter()
                .map(|c| c.name)
                .collect();
            emote_import::settle(&mut st.import_emotes, &existing);
            st.import_emotes.iter().map(|r| r.name.clone()).collect::<Vec<_>>()
        };
        self.sync_import_fields(&names, cx);
        // Emptied once the fetch produced something, so the box is ready for
        // the next link.
        self.import_url.update(cx, |f, cx| f.set_text_quietly("", cx));
    }

    fn sync_import_fields(&mut self, names: &[String], cx: &mut Context<Self>) {
        let fields = self.import_names.clone();
        for (field, name) in fields.iter().zip(names) {
            let name = name.clone();
            field.update(cx, |f, cx| f.set_text_quietly(name, cx));
        }
    }

    /// The fields are positional and the filter changes which rows are drawn,
    /// so the names are read back against the rows that were on screen.
    fn read_import_fields(&mut self, cx: &mut Context<Self>) {
        let texts: Vec<String> = self
            .import_names
            .iter()
            .map(|f| f.read(cx).text().to_string())
            .collect();
        let filter = self.import_filter.read(cx).text().trim().to_string();
        let mut st = self.shared.lock().expect("ui state");
        let shown: Vec<usize> = emote_import::matching(&st.import_emotes, &filter)
            .into_iter()
            .map(|(at, _)| at)
            .collect();
        for (slot, at) in shown.into_iter().enumerate() {
            let Some(text) = texts.get(slot) else { break };
            if let Some(row) = st.import_emotes.get_mut(at) {
                row.name = text
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
            }
        }
        let existing: Vec<String> = custom_emoji::cache()
            .get(&st.http_base())
            .into_iter()
            .map(|c| c.name)
            .collect();
        emote_import::settle(&mut st.import_emotes, &existing);
    }

    pub fn toggle_emote(&mut self, at: usize, _window: &mut Window, cx: &mut Context<Self>) {
        self.read_import_fields(cx);
        {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(row) = st.import_emotes.get_mut(at) {
                row.selected = !row.selected;
            }
            let existing: Vec<String> = custom_emoji::cache()
                .get(&st.http_base())
                .into_iter()
                .map(|c| c.name)
                .collect();
            emote_import::settle(&mut st.import_emotes, &existing);
        }
        cx.notify();
    }

    pub fn toggle_all_emotes(&mut self, on: bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.read_import_fields(cx);
        {
            let mut st = self.shared.lock().expect("ui state");
            for row in st.import_emotes.iter_mut() {
                row.selected = on;
            }
            let existing: Vec<String> = custom_emoji::cache()
                .get(&st.http_base())
                .into_iter()
                .map(|c| c.name)
                .collect();
            emote_import::settle(&mut st.import_emotes, &existing);
        }
        cx.notify();
    }

    pub fn clear_import(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.import_emotes.clear();
            st.import_title = None;
            st.import_problem = None;
        }
        self.import_filter.update(cx, |f, cx| f.set_text_quietly("", cx));
        cx.notify();
    }

    /// `handleImport`: each picked row is downloaded through our server and
    /// then staged, one after another.
    pub fn import_emotes(&mut self, cx: &mut Context<Self>) {
        self.read_import_fields(cx);
        let next = {
            let st = self.shared.lock().expect("ui state");
            st.import_emotes
                .iter()
                .position(|r| r.selected && r.check.error.is_none() && r.status != emote_import::Status::Uploading)
        };
        if let Some(at) = next {
            self.import_one(at, cx);
        }
    }

    fn import_one(&mut self, at: usize, cx: &mut Context<Self>) {
        let (file_url, name, image_type, base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(row) = st.import_emotes.get_mut(at) else {
                return;
            };
            row.status = emote_import::Status::Downloading;
            row.progress = 0;
            row.last_error = None;
            let out = (
                row.emote.file_url.clone(),
                row.name.clone(),
                row.emote.image_type.clone(),
                st.http_base(),
                st.token.clone(),
            );
            st.importing = true;
            out
        };

        let shared = self.shared.clone();
        let (done, wait) = tokio::sync::oneshot::channel::<bool>();
        std::thread::spawn(move || {
            let ok = emote_import::take_one(
                &shared, at, &file_url, &name, &image_type, &base, &token,
            );
            let mut st = shared.lock().expect("ui state");
            if let Some(row) = st.import_emotes.get_mut(at) {
                row.status = if ok {
                    emote_import::Status::Idle
                } else {
                    emote_import::Status::Error
                };
                row.selected = !ok;
                row.progress = 0;
            }
            st.importing = false;
            drop(st);
            if ok {
                custom_emoji::cache().refresh(&base);
            }
            let _ = done.send(ok);
        });
        cx.spawn(async move |this, cx| {
            let Ok(_) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                // Keep going down the list, which is what the worker pool
                // there does six at a time.
                let next = {
                    let st = this.shared.lock().expect("ui state");
                    st.import_emotes.iter().position(|r| {
                        r.selected
                            && r.check.error.is_none()
                            && r.status == emote_import::Status::Idle
                    })
                };
                if let Some(next) = next {
                    this.import_one(next, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// "Choose files". `prompt_for_paths` is the platform picker, and what
    /// comes back is paths rather than file handles, so the bytes are read
    /// when one goes out rather than now.
    pub fn choose_emoji_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.take_emoji_files(paths, cx));
        })
        .detach();
    }

    /// `handleFileSelect`: sort what was picked, say what was dropped, and
    /// add the rest.
    pub fn take_emoji_files(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let sized: Vec<(String, u64)> = paths
            .iter()
            .map(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                (name, size)
            })
            .collect();
        let max = gryt_core::emoji_files::DEFAULT_MAX_EMOJI_BYTES;
        let (taken, skipped) = gryt_core::emoji_files::sort_selection(&sized, max);
        let mut st = self.shared.lock().expect("ui state");
        st.emoji_skipped = skipped.line();
        let existing: Vec<String> = custom_emoji::cache()
            .get(&st.http_base())
            .into_iter()
            .map(|c| c.name)
            .collect();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if !taken.contains(&name) || st.pending_emojis.len() >= emoji_upload::ROWS {
                continue;
            }
            if let Some(item) = emoji_upload::Pending::new(path) {
                st.pending_emojis.push(item);
            }
        }
        emoji_upload::settle(&mut st.pending_emojis, &existing);
        let names: Vec<String> = st.pending_emojis.iter().map(|p| p.name.clone()).collect();
        drop(st);
        self.sync_emoji_fields(&names, cx);
        cx.notify();
    }

    /// The fields follow the list, since a row and its field are not made
    /// together here the way they are in React.
    fn sync_emoji_fields(&mut self, names: &[String], cx: &mut Context<Self>) {
        let fields = self.emoji_names.clone();
        for (field, name) in fields.iter().zip(names) {
            let name = name.clone();
            field.update(cx, |f, cx| f.set_text_quietly(name, cx));
        }
    }

    /// `updatePendingName` runs on every keystroke there. Here the field owns
    /// the text and this reads it back before anything that uses the names.
    fn read_emoji_fields(&mut self, cx: &mut Context<Self>) {
        let texts: Vec<String> = self
            .emoji_names
            .iter()
            .map(|f| f.read(cx).text().to_string())
            .collect();
        let mut st = self.shared.lock().expect("ui state");
        let existing: Vec<String> = custom_emoji::cache()
            .get(&st.http_base())
            .into_iter()
            .map(|c| c.name)
            .collect();
        for (item, text) in st.pending_emojis.iter_mut().zip(&texts) {
            // `replace(/[^A-Za-z0-9_]/g, "")` as it is typed.
            item.name = text
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
        }
        emoji_upload::settle(&mut st.pending_emojis, &existing);
    }

    pub fn remove_pending(&mut self, id: u64, _window: &mut Window, cx: &mut Context<Self>) {
        self.read_emoji_fields(cx);
        self.drop_pending(id, cx);
        cx.notify();
    }

    /// Take one row out and put the rest back in step, which both the trash
    /// button and a landed upload want.
    fn drop_pending(&mut self, id: u64, cx: &mut Context<Self>) {
        let names = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(at) = st.pending_emojis.iter().position(|p| p.id == id) else {
                return;
            };
            st.pending_emojis.remove(at);
            let existing: Vec<String> = custom_emoji::cache()
                .get(&st.http_base())
                .into_iter()
                .map(|c| c.name)
                .collect();
            emoji_upload::settle(&mut st.pending_emojis, &existing);
            st.pending_emojis.iter().map(|p| p.name.clone()).collect::<Vec<_>>()
        };
        self.sync_emoji_fields(&names, cx);
    }

    pub fn clear_pending(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.pending_emojis.clear();
            st.emoji_skipped = None;
        }
        self.sync_emoji_fields(&[], cx);
        cx.notify();
    }

    /// `handleUploadAll`. There it runs six at once; here it is one after
    /// another, which the batch flag on `upload_emoji` carries. The server
    /// rate-limits writes either way, and this is the half that waits it out
    /// without six threads racing over the same list.
    pub fn upload_all_emoji(&mut self, cx: &mut Context<Self>) {
        self.read_emoji_fields(cx);
        let next = {
            let st = self.shared.lock().expect("ui state");
            emoji_upload::next_to_send(&st.pending_emojis)
        };
        if let Some(id) = next {
            self.upload_emoji(id, true, cx);
        }
    }

    /// `uploadOne` through `stageEmojiViaXhr`: a multipart POST to
    /// `/api/emojis/stage`, which answers with a job rather than an emoji.
    /// A row that lands leaves the list, which is what it does there.
    pub fn upload_emoji(&mut self, id: u64, batch: bool, cx: &mut Context<Self>) {
        self.read_emoji_fields(cx);
        let (path, filename, name, base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(item) = st.pending_emojis.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if item.check.error.is_some() {
                return;
            }
            item.status = emoji_upload::Status::Uploading;
            item.progress = 0;
            let out = (
                item.path.clone(),
                item.filename.clone(),
                item.name.clone(),
                st.http_base(),
                st.token.clone(),
            );
            st.uploading = true;
            out
        };

        let shared = self.shared.clone();
        let (done, wait) = tokio::sync::oneshot::channel::<bool>();
        std::thread::spawn(move || {
            let ok = emoji_upload::stage_one(&shared, id, &path, &filename, &name, &base, &token);
            let mut st = shared.lock().expect("ui state");
            if let Some(item) = st.pending_emojis.iter_mut().find(|p| p.id == id) {
                item.status = if ok {
                    emoji_upload::Status::Done
                } else {
                    emoji_upload::Status::Error
                };
                item.progress = if ok { 100 } else { 0 };
            }
            st.uploading = false;
            drop(st);
            if ok {
                custom_emoji::cache().refresh(&base);
            }
            let _ = done.send(ok);
        });
        cx.spawn(async move |this, cx| {
            let Ok(ok) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                if ok {
                    this.drop_pending(id, cx);
                }
                if batch {
                    let next = {
                        let st = this.shared.lock().expect("ui state");
                        emoji_upload::next_to_send(&st.pending_emojis)
                    };
                    if let Some(next) = next {
                        this.upload_emoji(next, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// `startEditing`: the box opens holding the name it is about.
    pub fn start_renaming(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.emoji_editing = Some(name.to_string());
            st.emoji_error = None;
        }
        // Enter saves and Escape cancels, which is what the box binds there.
        let about = name.to_string();
        let save = {
            let post = self.actions.clone();
            let about = about.clone();
            std::rc::Rc::new(move |to: &str| {
                let _ = post.send(debug::Request::Emoji(format!("save {about} {to}")));
            })
        };
        let drop = {
            let post = self.actions.clone();
            std::rc::Rc::new(move |_: &str| {
                let _ = post.send(debug::Request::Emoji("cancel".into()));
            })
        };
        self.emoji_name.update(cx, |f, cx| {
            f.keys = Some((save, drop));
            f.set_text(about.clone(), window, cx);
        });
        let handle = self.emoji_name.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    /// `cancelEditing`.
    pub fn stop_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_renaming(cx);
        self.emoji_name.update(cx, |f, cx| f.clear(window, cx));
    }

    /// The same, without touching the field. Escape comes from inside the
    /// field, which is leased while its handler runs, so the next
    /// `start_renaming` is what resets the text.
    pub fn clear_renaming(&mut self, cx: &mut Context<Self>) {
        let mut st = self.shared.lock().expect("ui state");
        st.emoji_editing = None;
        st.emoji_error = None;
        drop(st);
        cx.notify();
    }

    /// `handleRename`. The checks are `emoji_list::check`; this is the request
    /// and what it does to the list afterwards.
    pub fn rename_emoji(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let (base, token) = {
            let st = self.shared.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        let taken: Vec<String> = custom_emoji::cache()
            .get(&base)
            .into_iter()
            .map(|c| c.name)
            .collect();
        match emoji_list::check(from, to, &taken) {
            emoji_list::Rename::Unchanged => {
                self.clear_renaming(cx);
                return;
            }
            emoji_list::Rename::Refused(why) => {
                self.shared.lock().expect("ui state").emoji_error = Some(why);
                return;
            }
            emoji_list::Rename::Send(to) => {
                let url = format!("{base}/api/emojis/{}", custom_emoji::escape(from));
                let body = serde_json::json!({ "name": to }).to_string();
                self.emoji_request("PATCH", url, token, Some(body), base, cx);
            }
        }
        self.clear_renaming(cx);
    }

    /// The answer to the confirmation that is up: one delete, or all of them.
    pub fn run_emoji_confirm(&mut self, cx: &mut Context<Self>) {
        let (about, base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            let about = st.emoji_confirm.take();
            (about, st.http_base(), st.token.clone())
        };
        let url = match about {
            Some(emoji_list::Confirm::One(name)) => {
                format!("{base}/api/emojis/{}", custom_emoji::escape(&name))
            }
            Some(emoji_list::Confirm::All) => format!("{base}/api/emojis/all"),
            None => return,
        };
        self.emoji_request("DELETE", url, token, None, base, cx);
    }

    /// One write to the emoji routes, off the UI thread, and a refresh of the
    /// list when it lands. A refused one leaves the list alone, the way
    /// `refresh()` only runs after an ok there.
    fn emoji_request(
        &mut self,
        method: &'static str,
        url: String,
        token: String,
        body: Option<String>,
        base: String,
        cx: &mut Context<Self>,
    ) {
        // The write runs on a thread of its own, and the frame that shows the
        // result waits on it: a cache refresh with nothing to repaint it
        // leaves a deleted row on screen until something else happens.
        let (done, wait) = tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("emoji    no runtime: {e}");
                    return;
                }
            };
            let bearer = (!token.is_empty()).then_some(token.as_str());
            let sent = body.as_deref().map(|b| gryt_core::http::Body::json(b.as_bytes()));
            match rt.block_on(gryt_core::http::send(method, &url, 64 * 1024, bearer, sent.as_ref())) {
                Ok(r) if (200..300).contains(&r.status) => custom_emoji::cache().refresh(&base),
                Ok(r) => eprintln!(
                    "emoji    {method} {url} answered {} {}",
                    r.status,
                    String::from_utf8_lossy(&r.body)
                ),
                Err(e) => eprintln!("emoji    {method} {url}: {e}"),
            }
            let _ = done.send(());
        });
        cx.spawn(async move |this, cx| {
            let _ = wait.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// `NewFolderDialog` opens empty.
    pub fn open_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.lock().expect("ui state").folder_open = true;
        self.folder_name.update(cx, |f, cx| f.clear(window, cx));
        let handle = self.folder_name.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn close_sidebar_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // `handleClose` flushes a save still waiting before it closes. There
        // is no debounce here, so the fields are written on the way out.
        if self.shared.lock().expect("ui state").edit_item.is_some() {
            self.save_edit(cx);
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            st.folder_open = false;
            st.edit_item = None;
            st.edit_menu = None;
        }
        self.folder_name.update(cx, |f, cx| f.clear(window, cx));
    }

    /// A folder is named on creation rather than left blank, because one with
    /// no name draws as "Folder" and is a row nobody can tell apart.
    pub fn create_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.folder_name.read(cx).text().trim().to_string();
        if typed.is_empty() {
            return;
        }
        let items = self.shared.lock().expect("ui state").sidebar.clone();
        let spot = gryt_core::sidebar::place_new_channel(
            &items,
            &gryt_core::sidebar::Placement::default(),
        );
        let _ = self.commands.send(Command::SaveSidebarItem {
            item_id: format!("sb_fold_{}", create_channel::short_id()),
            kind: "folder".into(),
            position: spot.position,
            label: Some(typed),
            spacer_height: None,
        });
        self.close_sidebar_dialogs(window, cx);
    }

    /// `SidebarEditDialog` opens on the row's own values.
    pub fn open_sidebar_edit(&mut self, item_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        use gryt_core::channel_kind as kinds;
        let (item, channel) = {
            let st = self.shared.lock().expect("ui state");
            let Some(item) = st.sidebar.iter().find(|i| i.id == item_id).cloned() else {
                return;
            };
            let id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
            let channel = st.channels.iter().find(|c| c.id == id).cloned();
            (item, channel)
        };
        let kind = kinds::from_fields(
            channel.as_ref().map(|c| c.kind.as_str()),
            channel.as_ref().and_then(|c| c.layout.as_deref()),
            channel.as_ref().is_some_and(|c| c.automated),
        );
        {
            let mut st = self.shared.lock().expect("ui state");
            st.edit_kind = kind;
            st.edit_level = match channel.as_ref().and_then(|c| c.level.as_deref()) {
                Some("mentions") => kinds::Level::Mentions,
                Some("none") => kinds::Level::None,
                Some("all") => kinds::Level::All,
                _ => kinds::default_level(kind),
            };
            st.edit_ptt = channel.as_ref().is_some_and(|c| c.require_ptt);
            st.edit_rnnoise = channel.as_ref().is_some_and(|c| c.disable_rnnoise);
            st.edit_esports = channel.as_ref().is_some_and(|c| c.esports);
            st.edit_text_in_voice = channel.as_ref().is_some_and(|c| c.text_in_voice);
            st.edit_bitrate = channel.as_ref().and_then(|c| c.max_bitrate);
            st.edit_tags = channel.as_ref().map(|c| c.forum_tags.clone()).unwrap_or_default();
            st.edit_menu = None;
            st.edit_item = Some(item.clone());
        }
        // `server:channels:scope:get` on open, the way the dialog's own
        // effect does. The reply fills the picker.
        {
            let mut st = self.shared.lock().expect("ui state");
            st.scope = scope_picker::State { loading: true, ..Default::default() };
            st.scope.roles = st
                .roles
                .iter()
                .map(|r| scope_picker::Role {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    rank: r.rank,
                    permissions: r.permissions.clone(),
                })
                .collect();
            st.scope_menu = false;
        }
        match item.kind {
            gryt_core::sidebar::Kind::Channel => {
                let _ = self.commands.send(Command::GetScope {
                    channel_id: Some(
                        item.channel_id.clone().unwrap_or_else(|| item.id.clone()),
                    ),
                    folder_id: None,
                });
            }
            gryt_core::sidebar::Kind::Folder => {
                let _ = self.commands.send(Command::GetScope {
                    channel_id: None,
                    folder_id: Some(item.id.clone()),
                });
            }
            _ => {}
        }

        let name = channel.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        let desc = channel.as_ref().map(|c| c.description.clone()).unwrap_or_default();
        let label = item.label.clone().unwrap_or_default();
        let height = item.spacer_height.map(|h| h.to_string()).unwrap_or_default();
        self.edit_name.update(cx, |f, cx| f.set_text(name, window, cx));
        self.edit_desc.update(cx, |f, cx| f.set_text(desc, window, cx));
        self.edit_label.update(cx, |f, cx| f.set_text(label, window, cx));
        self.edit_height.update(cx, |f, cx| f.set_text(height, window, cx));
        self.edit_tag.update(cx, |f, cx| f.clear(window, cx));
        self.bind_tag_fields(cx);
    }

    /// Changing the kind keeps the voice block in step, which is what
    /// `setSheetChannelIsVoice` does there.
    pub fn set_edit_kind(&mut self, kind: gryt_core::channel_kind::Kind) {
        self.shared.lock().expect("ui state").edit_kind = kind;
    }

    /// `pickChannelScope`: Follow folder is its own event, and picking it
    /// while already following does nothing.
    pub fn pick_scope(&mut self, value: Option<String>) {
        use gryt_core::scope;
        let Some(value) = value else { return };
        let (channel_id, folder_id, following) = {
            let mut st = self.shared.lock().expect("ui state");
            st.scope_menu = false;
            let Some(item) = st.edit_item.clone() else { return };
            let following = st.scope.folder.is_some() && st.scope.follows_folder;
            match item.kind {
                gryt_core::sidebar::Kind::Folder => (None, Some(item.id), following),
                gryt_core::sidebar::Kind::Channel => (
                    Some(item.channel_id.unwrap_or(item.id)),
                    None,
                    following,
                ),
                _ => return,
            }
        };
        if value == scope::FOLLOW_FOLDER_VALUE {
            if following {
                return;
            }
            let Some(channel_id) = channel_id else { return };
            let _ = self.commands.send(Command::FollowFolder { channel_id });
            self.shared.lock().expect("ui state").scope.follows_folder = true;
            return;
        }
        let rules = {
            let mut st = self.shared.lock().expect("ui state");
            st.scope.choice = value.clone();
            // Anything picked for a channel is its own now, as the server
            // records it.
            if channel_id.is_some() {
                st.scope.follows_folder = false;
            }
            st.scope.rules.clone()
        };
        let payload = scope::set_payload(&scope::choice_from_value(&value), &rules);
        let _ = self.commands.send(Command::SetScope {
            channel_id,
            folder_id,
            payload,
        });
    }

    /// One cell: inherit, deny, allow, inherit, and the whole set goes back
    /// each time, which is what `onRules` does there.
    pub fn click_scope_cell(&mut self, role_id: &str, permission: &str) {
        use gryt_core::scope;
        let (rules, channel_id, folder_id) = {
            let mut st = self.shared.lock().expect("ui state");
            let next = scope::next_cell(scope::cell_state(&st.scope.rules, role_id, permission));
            st.scope.rules = scope::with_cell(&st.scope.rules, role_id, permission, next);
            let Some(item) = st.edit_item.clone() else { return };
            let ids = match item.kind {
                gryt_core::sidebar::Kind::Folder => (None, Some(item.id)),
                gryt_core::sidebar::Kind::Channel => {
                    (Some(item.channel_id.unwrap_or(item.id)), None)
                }
                _ => return,
            };
            (st.scope.rules.clone(), ids.0, ids.1)
        };
        let payload = scope::set_payload(&scope::Choice::Custom, &rules);
        let _ = self.commands.send(Command::SetScope {
            channel_id,
            folder_id,
            payload,
        });
    }

    pub fn open_edit_menu(&mut self, which: sidebar_edit::Menu, open: bool) {
        self.shared.lock().expect("ui state").edit_menu = open.then_some(which);
    }

    pub fn pick_edit_option(&mut self, which: sidebar_edit::Menu, value: Option<String>) {
        use gryt_core::channel_kind::Level;
        let mut st = self.shared.lock().expect("ui state");
        match which {
            sidebar_edit::Menu::Level => {
                st.edit_level = match value.as_deref() {
                    Some("mentions") => Level::Mentions,
                    Some("none") => Level::None,
                    _ => Level::All,
                }
            }
            sidebar_edit::Menu::Bitrate => {
                st.edit_bitrate = value.and_then(|v| v.parse().ok())
            }
        }
        st.edit_menu = None;
    }

    /// eSports mode turns Push to Talk on and noise reduction off with it,
    /// which is what its own handler does there.
    pub fn toggle_edit_switch(&mut self, which: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match which {
            "esports" => {
                st.edit_esports = !st.edit_esports;
                if st.edit_esports {
                    st.edit_ptt = true;
                    st.edit_rnnoise = true;
                }
            }
            "ptt" => st.edit_ptt = !st.edit_ptt,
            "rnnoise" => st.edit_rnnoise = !st.edit_rnnoise,
            "textinvoice" => st.edit_text_in_voice = !st.edit_text_in_voice,
            _ => {}
        }
    }

    /// `saveSelectedSidebarItem`: one write per kind, and for a channel every
    /// field every time, because the server writes whatever comes and leaving
    /// one out cleared it.
    pub fn save_edit(&mut self, cx: &mut Context<Self>) {
        use gryt_core::channel_kind as kinds;
        use gryt_core::sidebar::Kind;
        let typed_name = self.edit_name.read(cx).text().trim().to_string();
        let typed_desc = self.edit_desc.read(cx).text().trim().to_string();
        let typed_label = self.edit_label.read(cx).text().trim().to_string();
        let typed_height = self.edit_height.read(cx).text().to_string();
        let st = self.shared.lock().expect("ui state");
        let Some(item) = st.edit_item.clone() else { return };
        match item.kind {
            Kind::Channel => {
                let id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
                let existing = st.channels.iter().find(|c| c.id == id);
                let name = if typed_name.is_empty() {
                    existing.map(|c| c.name.clone()).filter(|n| !n.is_empty())
                        .unwrap_or_else(|| "Channel".into())
                } else {
                    typed_name
                };
                let fields = kinds::to_fields(st.edit_kind);
                let command = Command::SaveChannel {
                    channel_id: id,
                    name,
                    kind: fields.kind.to_string(),
                    description: (!typed_desc.is_empty()).then_some(typed_desc),
                    require_ptt: st.edit_ptt,
                    disable_rnnoise: st.edit_rnnoise,
                    max_bitrate: st.edit_bitrate,
                    esports: st.edit_esports,
                    text_in_voice: st.edit_text_in_voice,
                    layout: fields.layout.to_string(),
                    automated: fields.automated,
                    level: st.edit_level.wire().to_string(),
                    tags: if st.edit_kind == kinds::Kind::Forum {
                        st.edit_tags.clone()
                    } else {
                        Vec::new()
                    },
                };
                drop(st);
                let _ = self.commands.send(command);
            }
            Kind::Spacer => {
                let command = Command::SaveSidebarItem {
                    item_id: item.id.clone(),
                    kind: "spacer".into(),
                    position: item.position.unwrap_or(0),
                    label: None,
                    spacer_height: Some(sidebar_edit::spacer_height(&typed_height)),
                };
                drop(st);
                let _ = self.commands.send(command);
            }
            Kind::Separator | Kind::Folder => {
                let untitled = if item.kind == Kind::Folder {
                    Some(item.label.clone().unwrap_or_else(|| "New folder".into()))
                } else {
                    None
                };
                let command = Command::SaveSidebarItem {
                    item_id: item.id.clone(),
                    kind: if item.kind == Kind::Folder { "folder" } else { "separator" }.into(),
                    position: item.position.unwrap_or(0),
                    label: if typed_label.is_empty() { untitled } else { Some(typed_label) },
                    spacer_height: None,
                };
                drop(st);
                let _ = self.commands.send(command);
            }
        }
    }

    /// The dialog opens on the kind it was opened for and nothing else kept
    /// from last time, which is what its own effect does on `open`.
    pub fn open_create_channel(
        &mut self,
        kind: gryt_core::channel_kind::Kind,
        folder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.create_open = true;
            st.create_kind = kind;
            st.create_level = None;
            st.create_folder = folder;
            st.create_after = None;
            st.create_menu = None;
        }
        self.create_name.update(cx, |f, cx| f.clear(window, cx));
        self.create_desc.update(cx, |f, cx| f.clear(window, cx));
        self.create_tag.update(cx, |f, cx| f.clear(window, cx));
        self.shared.lock().expect("ui state").create_tags.clear();
        self.bind_tag_fields(cx);
        let handle = self.create_name.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn close_create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.create_open = false;
            st.create_after = None;
            st.create_menu = None;
        }
        self.create_name.update(cx, |f, cx| f.clear(window, cx));
        self.create_desc.update(cx, |f, cx| f.clear(window, cx));
    }

    /// One row of a `Select`, which is a folder id or a level on the wire.
    pub fn pick_create_option(&mut self, which: create_channel::Menu, value: Option<String>) {
        use gryt_core::channel_kind::Level;
        let mut st = self.shared.lock().expect("ui state");
        match which {
            create_channel::Menu::Folder => st.create_folder = value,
            create_channel::Menu::Level => {
                st.create_level = match value.as_deref() {
                    Some("all") => Some(Level::All),
                    Some("mentions") => Some(Level::Mentions),
                    Some("none") => Some(Level::None),
                    _ => None,
                }
            }
        }
        st.create_menu = None;
    }

    /// `createChannel`: `placeNewChannel` for the spot, then the two upserts.
    /// The channel carries `parentItemId` as well as the row, so one made in
    /// a folder is never drawn outside it first.
    pub fn create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gryt_core::channel_kind as kinds;
        let name = self.create_name.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        let description = self.create_desc.read(cx).text().trim().to_string();
        let (kind, level, folder, after, items, tags) = {
            let st = self.shared.lock().expect("ui state");
            (
                st.create_kind,
                st.create_level.unwrap_or_else(|| kinds::default_level(st.create_kind)),
                st.create_folder.clone(),
                st.create_after.clone(),
                st.sidebar.clone(),
                st.create_tags.clone(),
            )
        };
        let fields = kinds::to_fields(kind);
        let spot = gryt_core::sidebar::place_new_channel(
            &items,
            &gryt_core::sidebar::Placement {
                folder_id: folder,
                after_item_id: after,
            },
        );
        let channel_id = format!("chan_{}", create_channel::short_id());
        let _ = self.commands.send(Command::UpsertChannel {
            channel_id: channel_id.clone(),
            name,
            kind: fields.kind.to_string(),
            layout: fields.layout.to_string(),
            automated: fields.automated,
            description: (!description.is_empty()).then_some(description),
            level: level.wire().to_string(),
            parent_item_id: spot.parent_item_id.clone(),
            // Only a forum keeps them; the picker clears them otherwise.
            tags: if kind == kinds::Kind::Forum { tags } else { Vec::new() },
        });
        let _ = self.commands.send(Command::UpsertSidebarItem {
            item_id: format!("sb_{}", create_channel::short_id()),
            kind: "channel".into(),
            channel_id: Some(channel_id),
            position: spot.position,
            parent_item_id: spot.parent_item_id,
        });
        self.close_create_channel(window, cx);
    }

    /// Both tag fields bind Enter to add. Escape clears the draft, which is
    /// what a `Role::Field` does with no handler of its own.
    fn bind_tag_fields(&mut self, cx: &mut Context<Self>) {
        for (owner, field) in [
            ("create", self.create_tag.clone()),
            ("edit", self.edit_tag.clone()),
        ] {
            let post = self.actions.clone();
            field.update(cx, |f, _| {
                let post = post.clone();
                f.keys = Some((
                    std::rc::Rc::new(move |_| {
                        let _ = post.send(debug::Request::Tag(format!("add {owner}")));
                    }),
                    std::rc::Rc::new(|_| {}),
                ));
            });
        }
    }

    /// Enter in the tag field. A duplicate, a full palette and an empty
    /// draft all clear it and change nothing, which is what the field does
    /// there rather than saying no.
    pub fn add_forum_tag(
        &mut self,
        owner: forum_tags::Owner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gryt_core::forum_tags::{add, Added};
        let field = match owner {
            forum_tags::Owner::Create => self.create_tag.clone(),
            forum_tags::Owner::Edit => self.edit_tag.clone(),
        };
        let typed = field.read(cx).text().to_string();
        {
            let mut st = self.shared.lock().expect("ui state");
            let tags = match owner {
                forum_tags::Owner::Create => &mut st.create_tags,
                forum_tags::Owner::Edit => &mut st.edit_tags,
            };
            if let Added::Tag(tag) = add(tags, &typed) {
                tags.push(tag);
            }
        }
        field.update(cx, |f, cx| f.clear(window, cx));
    }

    /// Backspace in an empty field takes the last one off.
    pub fn pop_forum_tag(&mut self, owner: forum_tags::Owner) {
        let mut st = self.shared.lock().expect("ui state");
        let tags = match owner {
            forum_tags::Owner::Create => &mut st.create_tags,
            forum_tags::Owner::Edit => &mut st.edit_tags,
        };
        tags.pop();
    }

    pub fn drop_forum_tag(&mut self, owner: forum_tags::Owner, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let tags = match owner {
            forum_tags::Owner::Create => &mut st.create_tags,
            forum_tags::Owner::Edit => &mut st.edit_tags,
        };
        tags.retain(|t| t.id != id);
    }

    /// `useForum`'s fetch, sent when a forum channel opens.
    pub fn load_topics(&self, conversation_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.forum = forum::State { loading: true, ..Default::default() };
        }
        let _ = self.commands.send(Command::FetchTopics {
            conversation_id: conversation_id.to_string(),
        });
    }

    pub fn set_forum_filter(&self, which: gryt_core::forum::Filter) {
        self.shared.lock().expect("ui state").forum.filter = which;
    }

    pub fn toggle_forum_tag(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match st.forum.picked.iter().position(|t| t == id) {
            Some(at) => {
                st.forum.picked.remove(at);
            }
            None => st.forum.picked.push(id.to_string()),
        }
    }

    pub fn toggle_new_topic_tag(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match st.forum.new_tags.iter().position(|t| t == id) {
            Some(at) => {
                st.forum.new_tags.remove(at);
            }
            None => st.forum.new_tags.push(id.to_string()),
        }
    }

    pub fn open_new_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.forum.composing = true;
            st.forum.error = None;
            st.forum.new_tags.clear();
        }
        self.topic_title.update(cx, |f, cx| f.clear(window, cx));
        self.topic_body.update(cx, |f, cx| f.clear(window, cx));
        let handle = self.topic_title.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn close_new_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.forum.composing = false;
            st.forum.error = None;
        }
        self.topic_title.update(cx, |f, cx| f.clear(window, cx));
        self.topic_body.update(cx, |f, cx| f.clear(window, cx));
    }

    /// Nothing is cleared or closed here. The composer closes when the server
    /// accepts the topic, so a refusal keeps what was typed.
    pub fn post_topic(&mut self, cx: &mut Context<Self>) {
        let title = self.topic_title.read(cx).text().trim().to_string();
        let text = self.topic_body.read(cx).text().trim().to_string();
        let (conversation_id, tag_ids) = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(id) = st.open.clone() else { return };
            st.forum.creating = true;
            st.forum.error = None;
            (id, st.forum.new_tags.clone())
        };
        let _ = self.commands.send(Command::CreateTopic {
            conversation_id,
            title,
            text,
            tag_ids,
        });
    }

    /// A row opens its thread in the panel. The summary is already here, so
    /// the panel draws its header before `thread:history` lands.
    pub fn open_topic(&mut self, thread_id: &str) {
        let about = {
            let st = self.shared.lock().expect("ui state");
            st.forum
                .topics
                .iter()
                .find(|t| t.thread_id == thread_id)
                .cloned()
        };
        let Some(topic) = about else { return };
        {
            let mut st = self.shared.lock().expect("ui state");
            st.thread = Some(thread_panel::Open {
                thread: gryt_core::protocol::Thread {
                    thread_id: topic.thread_id.clone(),
                    conversation_id: topic.conversation_id.clone(),
                    root_message_id: topic.root_message_id.clone(),
                    title: topic.title.clone(),
                    created_by: Some(topic.author().to_string()),
                    status: topic.status.clone(),
                    reply_count: topic.reply_count,
                    locked: false,
                    tags: topic.tags.clone(),
                    answer_message_id: None,
                    created_at: topic.created_at.clone(),
                    last_message_at: topic.last_message_at.clone(),
                },
                loading: true,
                ..Default::default()
            });
        }
        let _ = self.commands.send(Command::FetchThread {
            conversation_id: topic.conversation_id,
            thread_id: topic.thread_id,
            limit: 50,
            before: None,
        });
    }

    /// Open a thread on a message, or the one it already has. `thread:create`
    /// is idempotent there, so this sends it either way and the reply names
    /// the thread.
    pub fn open_thread(&mut self, message_id: &str, title: Option<String>) {
        let conversation_id = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(id) = st.open.clone() else { return };
            st.thread = Some(thread_panel::Open {
                loading: true,
                ..Default::default()
            });
            id
        };
        let _ = self.commands.send(Command::CreateThread {
            conversation_id,
            root_message_id: message_id.to_string(),
            title,
        });
    }

    /// Once the summary is in, its replies.
    pub fn load_thread(&mut self, thread_id: &str, conversation_id: &str, before: Option<String>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(open) = st.thread.as_mut() {
                if before.is_some() {
                    open.loading_older = true;
                } else {
                    open.loading = true;
                }
            }
        }
        let _ = self.commands.send(Command::FetchThread {
            conversation_id: conversation_id.to_string(),
            thread_id: thread_id.to_string(),
            limit: 50,
            before,
        });
    }

    pub fn reload_thread(&mut self) {
        let about = {
            let st = self.shared.lock().expect("ui state");
            st.thread
                .as_ref()
                .map(|o| (o.thread.thread_id.clone(), o.thread.conversation_id.clone()))
        };
        if let Some((thread_id, conversation_id)) = about {
            self.load_thread(&thread_id, &conversation_id, None);
        }
    }

    pub fn close_thread(&self) {
        self.shared.lock().expect("ui state").thread = None;
    }

    pub fn toggle_thread_expanded(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(open) = st.thread.as_mut() {
            open.expanded = !open.expanded;
        }
    }

    pub fn set_thread_status(&self, status: &str) {
        let about = {
            let st = self.shared.lock().expect("ui state");
            st.thread
                .as_ref()
                .map(|o| (o.thread.thread_id.clone(), o.thread.conversation_id.clone()))
        };
        let Some((thread_id, conversation_id)) = about else { return };
        let _ = self.commands.send(Command::SetThreadStatus {
            conversation_id,
            thread_id,
            status: status.to_string(),
            answer_message_id: None,
        });
    }

    /// The whole set goes back each time, which is what `onSetTags` sends.
    pub fn toggle_thread_tag(&self, id: &str) {
        let about = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(open) = st.thread.as_mut() else { return };
            match open.thread.tags.iter().position(|t| t == id) {
                Some(at) => {
                    open.thread.tags.remove(at);
                }
                None => open.thread.tags.push(id.to_string()),
            }
            (
                open.thread.thread_id.clone(),
                open.thread.conversation_id.clone(),
                open.thread.tags.clone(),
            )
        };
        let _ = self.commands.send(Command::SetThreadTags {
            conversation_id: about.1,
            thread_id: about.0,
            tag_ids: about.2,
        });
    }

    /// `toggleCollapsed`. A view preference there, kept per server in local
    /// storage; here it goes with the window.
    pub fn toggle_folder(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match st.collapsed.iter().position(|c| c == id) {
            Some(at) => {
                st.collapsed.remove(at);
            }
            None => st.collapsed.push(id.to_string()),
        }
    }

    /// "Check the connection": opens the doctor and runs it at once, which
    /// is what the real dialog's own effect does.
    pub fn run_doctor(&self) {
        let (host, connected, sfu_hosts) = {
            let mut st = self.shared.lock().expect("ui state");
            st.doctor_open = true;
            (st.host.clone(), !st.failed, st.sfu_hosts.clone())
        };
        doctor::run(self.doctor.clone(), host, connected, sfu_hosts);
    }

    /// `onResumeHere`. Cleared first, or the next challenge is refused again.
    fn resume_here(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let host = st.host.clone();
        signed_out_store(|stored| gryt_core::signed_out::clear_signed_out(stored, &host));
        st.failed = false;
        st.failure = None;
        st.failure_message = None;
        if st.link == gryt_core::server_ring::Link::Up {
            let _ = self.commands.send(Command::ResumeHere);
        } else if let Some(nudge) = st.retry_now.clone() {
            st.status = "trying again".into();
            nudge.notify_one();
        }
    }

    /// `onTryNow`, and the Retry on a failure card. The connect loop is
    /// already waiting on its backoff; this rings the bell beside it.
    fn reconnect(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(nudge) = st.retry_now.clone() {
            st.status = "trying again".into();
            nudge.notify_one();
        }
    }

    /// `push:presence` to every server when `watchAway` flips. Each session sends it again on its next join.
    /// `toggleFullscreen`: the window and the panel together.
    pub fn set_voice_fullscreen(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.shared.lock().expect("ui state").voice_fullscreen, on);
        if was != on {
            window.toggle_fullscreen();
            voice_view::touched(on);
            if on {
                window.focus(&self.fullscreen_focus, cx);
            }
        }
    }

    fn away_flip(&self, flip: Option<bool>) {
        let Some(away) = flip else { return };
        for server in &self.servers {
            let _ = server.commands.send(Command::SetBackground(away));
        }
    }

    /// The open DM and its server's MLS task, when the chat pane is showing one.
    fn dm_shown(&self) -> Option<(String, tokio::sync::mpsc::UnboundedSender<mls_desktop::Job>)> {
        let st = self.shared.lock().expect("ui state");
        match (st.panel, st.dm_open.clone(), st.mls.clone()) {
            (Panel::Messages, Some(id), Some(mls)) => Some((id, mls)),
            _ => None,
        }
    }

    fn react(&self, message_id: &str, src: &str) {
        let (open, host, mine) = {
            let st = self.shared.lock().expect("ui state");
            let mine = shown_message(&st, message_id).and_then(|m| m.reactions).is_some_and(|r| r.iter().any(|r| r.src == src && r.users.contains(&st.me)));
            (st.open.clone(), st.host.clone(), mine)
        };
        // `recordReaction`, which the hover bar and the picker read back.
        crate::reactions::record(&host, src);
        if let Some((conversation_id, mls)) = self.dm_shown() {
            let content = gryt_core::dm_archive::Content::Reaction { id: message_id.into(), emoji: src.into(), add: !mine };
            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new() });
            return;
        }
        let Some(conversation_id) = open else { return };
        let _ = self.commands.send(Command::React {
            conversation_id,
            message_id: message_id.to_string(),
            src: src.to_string(),
        });
    }

    fn reply_to(&self, message_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.replying_to = shown_message(&st, message_id);
        st.editing = None;
        st.picking_for = None;
    }

    /// Editing loads the text into the composer rather than opening a second
    /// field in the row: one input element, and the banner above it says which
    /// message is being rewritten.
    fn start_edit(&self, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(m) = shown_message(&st, message_id) else {
                return;
            };
            st.editing = Some(message_id.to_string());
            st.replying_to = None;
            st.picking_for = None;
            let names: Vec<(String, String)> = st.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
            (m.body().to_string(), names)
        };
        let (text, names) = text;
        let composer = self.composer.clone();
        let name = move |id: &str| names.iter().find(|(c, _)| c == id).map(|(_, n)| n.clone());
        composer.update(cx, |c, cx| c.set_text_with_mentions(&text, &name, window, cx));
        window.focus(&composer.read(cx).focus_handle.clone(), cx);
    }

    fn cancel_composing(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.editing = None;
        st.replying_to = None;
        st.picking_for = None;
    }

    fn delete(&self, message_id: &str) {
        if let Some((conversation_id, mls)) = self.dm_shown() {
            let content = gryt_core::dm_archive::Content::Delete { id: message_id.into() };
            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new() });
            return;
        }
        let Some(conversation_id) = self.shared.lock().expect("ui state").open.clone() else {
            return;
        };
        let _ = self.commands.send(Command::Delete {
            conversation_id,
            message_id: message_id.to_string(),
        });
    }

    fn report_message(&self, message_id: &str) {
        let Some(conversation_id) = self.shared.lock().expect("ui state").open.clone() else {
            return;
        };
        let _ = self.commands.send(Command::ReportMessage { conversation_id, message_id: message_id.to_string() });
    }

    fn pin(&self, message_id: &str, pinned: bool) {
        let Some(conversation_id) = self.shared.lock().expect("ui state").open.clone() else {
            return;
        };
        let _ = self.commands.send(Command::Pin {
            conversation_id,
            message_id: message_id.to_string(),
            pinned,
        });
    }

    /// Opens the picker on one message, or closes it. An empty id closes it,
    /// which is what picking an emoji does.
    /// `autoFocusSearch` is on by default in `EmojiPickerContent`, so the
    /// search box takes the caret as the picker opens and gives it back to
    /// the composer when it closes.
    fn toggle_picker(&self, message_id: &str, window: &mut Window, cx: &mut App) {
        let open = {
            let mut st = self.shared.lock().expect("ui state");
            st.picking_for = match st.picking_for.as_deref() {
                Some(open) if open == message_id => None,
                _ if message_id.is_empty() => None,
                _ => Some(message_id.to_string()),
            };
            st.picking_for.is_some()
        };
        self.emoji_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        let field = self.emoji_search.clone();
        field.update(cx, |f, cx| f.clear(window, cx));
        let handle = if open {
            field.read(cx).focus_handle.clone()
        } else {
            self.composer.read(cx).focus_handle.clone()
        };
        window.focus(&handle, cx);
    }

    pub fn open_panel(&self, panel: Panel) {
        let mut st = self.shared.lock().expect("ui state");
        st.panel = if st.panel == panel { Panel::None } else { panel };
        if st.panel == Panel::Search {
            search_panel::start(&mut st);
        }
        if st.panel == Panel::Pins {
            if let Some(conversation_id) = st.open.clone() {
                let _ = self.commands.send(Command::FetchPins { conversation_id });
            }
        }
        // `server:emojiQueue:get` on mount, which is what the tab's effect
        // does. Anything already converting shows without waiting for the
        // next broadcast.
        if st.panel == Panel::Emoji {
            let _ = self.commands.send(Command::EmojiQueue);
        }
    }

    /// One setting by its slot in `gv_effect_settings`. The slots `transportEffects` works out itself are ignored.
    fn set_effect(&mut self, ix: usize, value: f64) {
        match ix {
            0 => self.audio.volume = value,
            1 => self.audio.noise_gate = value,
            2 => self.audio.noise_gate_release_ms = value,
            4 => self.audio.auto_gain = value != 0.0,
            5 => self.audio.auto_gain_target_db = value,
            6 => self.audio.compressor = value != 0.0,
            7 => self.audio.compressor_amount = value,
            _ => return,
        }
        self.apply_audio();
    }

    /// `transportEffects` over the settings, sent to the helper as its effects line.
    fn apply_audio(&mut self) {
        self.effects = gryt_core::voice_effects::effect_values(&gryt_core::voice_effects::transport_effects(&self.audio, self.esports_mode));
        self.engine.send(&effects_line(&self.effects));
        user_store_file::save_audio(&self.audio);
        user_store_file::set("rnnoiseEnabled", serde_json::json!(self.rnnoise));
        user_store_file::set("eSportsModeEnabled", serde_json::json!(self.esports_mode));
    }

    fn set_output(&mut self, gain: f32) {
        self.output_gain = gain;
        self.engine.send(&format!("output {gain}"));
        user_store_file::set("outputVolume", serde_json::json!((gain * 100.0).round()));
    }

    pub(crate) fn set_bitrate(&mut self, bitrate: i32) {
        self.bitrate = bitrate;
        self.engine.send(&format!("bitrate {bitrate}"));
    }

    fn voice_state(&self) -> VoiceState {
        match (self.real_voice, self.routed) {
            (true, true) => VoiceState::Flowing,
            (true, false) => VoiceState::Spawned,
            _ => VoiceState::Synthetic,
        }
    }

    /// `goToNext`: the first channel with something waiting on that side, or
    /// the nearest one. The real one scrolls it into view; this opens it,
    /// because a sidebar of three rows has nowhere to scroll to.
    fn jump_to_unread(&self, above: bool) {
        let target = {
            let st = self.shared.lock().expect("ui state");
            let mut waiting: Vec<String> = st
                .channels
                .iter()
                .filter(|c| st.unread.get(&c.id).copied().unwrap_or(0) > 0)
                .map(|c| c.id.clone())
                .collect();
            if above {
                waiting.reverse();
            }
            waiting.into_iter().next()
        };
        if let Some(id) = target {
            self.open_channel(&id);
        }
    }

    fn open_channel(&self, id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.thread.as_ref().is_some_and(|t| t.expanded && t.thread.conversation_id == id) {
                st.thread = None;
            }
        }
        // A forum channel lists topics rather than a stream, so the index is
        // asked for as it opens.
        let forum = {
            let st = self.shared.lock().expect("ui state");
            st.channels
                .iter()
                .find(|c| c.id == id)
                .is_some_and(|c| c.layout.as_deref() == Some("forum"))
        };
        if forum {
            self.load_topics(id);
        }
        let fetch = {
            let mut st = self.shared.lock().expect("ui state");
            let fetch = switch_open(&mut st, Some(id.to_string()));
            st.pending_jump = None;
            st.typing.clear();
            st.loading_older = false;
            st.exhausted = false;
            st.unread.remove(id);
            st.first_unread.remove(id);
            if st.mentions.contains_key(id) {
                gryt_core::unread::clear_mentions(&mut st.mentions, id, 0);
                let _ = self.commands.send(Command::MarkRead(gryt_core::mark_read::Emit::MentionsSeen {
                    conversation_id: Some(id.to_string()),
                    include_threads: false,
                }));
            }
            st.pins.clear();
            st.replying_to = None;
            st.editing = None;
            st.picking_for = None;
            st.revision += 1;
            fetch
        };
        // `serverView`'s own effect on the open channel. No message id:
        // the server reads up to its newest. Without this the badge cleared
        // here and came back on the next connection.
        let _ = self.commands.send(Command::MarkRead(
            gryt_core::mark_read::Emit::ReadSet { conversation_id: id.to_string() },
        ));
        if fetch {
            let _ = self.commands.send(Command::FetchHistory {
                conversation_id: id.to_string(),
                limit: PAGE,
            });
        }
        let _ = self.commands.send(Command::FetchPins {
            conversation_id: id.to_string(),
        });
    }

    pub fn join_voice(&mut self, channel_id: &str) {
        // One call at a time: joining on another server ends the one you're in there.
        if !Arc::ptr_eq(&self.call_server().0, &self.shared) {
            self.leave_voice();
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            st.status = "asking for a voice seat".into();
            st.in_voice = Some(channel_id.to_string());
        }
        // `voice:channel:joined` waits for the grant, since it's what puts the socket in the
        // call's room, and the server only knows the room once the request has finished.
        let _ = self.commands.send(Command::JoinVoice(channel_id.to_string()));
    }

    /// `handleDisconnect`: leaving because you asked to, which is what plays the disconnect sound.
    pub(crate) fn hang_up(&mut self) {
        if self.call_server().0.lock().expect("ui state").in_voice.is_some() {
            sounds::voice(sounds::Voice::Disconnect);
        }
        self.leave_voice();
    }

    fn leave_voice(&mut self) {
        share_ui::stop(self);
        #[cfg(target_os = "macos")]
        {
            if camera::running() {
                let _ = self.call_server().1.send(Command::CameraState(false));
            }
            camera::stop();
        }
        let (call, commands) = self.call_server();
        {
            let mut st = call.lock().expect("ui state");
            st.in_voice = None;
            st.status = "left voice".into();
        }
        self.routed = false;
        // The engine stops regardless of what the server does with it, so the
        // microphone closes even if the socket is already gone.
        self.engine.send("stop");
        close_sfu();
        let _ = commands.send(Command::VoiceJoined(false));
    }

    /// Mute is the engine's business as well as the server's: `sending 0` stops
    /// the packets, and telling only the server would leave the microphone on.
    fn set_muted(&mut self, muted: bool) {
        self.call_server().0.lock().expect("ui state").muted = muted;
        self.apply_sending();
        self.push_voice_state();
    }

    /// `usePushToTalkGate` for the engine, which has no graph: its mute is the gate.
    fn apply_sending(&self) {
        let muted = self.call_server().0.lock().expect("ui state").muted;
        let open = gryt_core::push_to_talk::sending(muted, self.push_to_talk_now(), self.ptt_held);
        SEND_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
        self.engine.sending(open);
    }

    /// Deafen mutes the speakers by taking output gain to zero, and mutes the
    /// microphone too, which is what every client does and what people expect.
    fn set_deafened(&mut self, deafened: bool) {
        {
            let call = self.call_server().0;
            let mut st = call.lock().expect("ui state");
            st.deafened = deafened;
            if deafened {
                st.muted = true;
            }
        }
        self.engine.send(if deafened { "output 0" } else { "output 1" });
        self.apply_sending();
        self.push_voice_state();
    }

    fn push_voice_state(&self) {
        let (call, commands) = self.call_server();
        let (muted, deafened) = {
            let st = call.lock().expect("ui state");
            (st.muted, st.deafened)
        };
        let afk = self.voice_afk.is_some_and(|w| w.afk());
        let _ = commands.send(Command::VoiceState { muted, deafened, afk });
    }

    /// `markActivity` for the voice AFK watch: input in the window, or the engine hearing you.
    fn voice_activity(&mut self) {
        let flipped = self.voice_afk.as_mut().and_then(|w| w.activity(now_ms()));
        if flipped.is_some() {
            self.push_voice_state();
        }
    }

    fn load_older(&self) {
        let (open, oldest) = {
            let mut st = self.shared.lock().expect("ui state");
            if st.loading_older || st.exhausted {
                return;
            }
            let oldest = st.messages.first().and_then(|m| m.fetch_cursor());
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

/// `ServerSidebar` + `ServerHeader` + `ChannelList`, at their own sizes:
/// `SIDEBAR_WIDTH_PX` is 200, the column is `flex flex-col h-full w-full
/// items-center gap-4`, the header is a `Surface`, and the scroller inside is
/// `padding: 2px 6px` so a row growing on hover is not clipped.
/// `UnreadScroller.tsx`: a pill on each side where a channel with something
/// waiting is out of view. Measured the way `rowsOn` measures: a row is off
/// the top when its middle is above the scroller's top edge, and off the
/// bottom when its middle is below the bottom edge.
///
/// `data-activity` on a row is its mention count, set when the channel has
/// unread or mentions. Nothing counts mentions per channel on this client
/// yet, so every row is zero and the pill reads "New activity" in
/// `--gryt-unread` — which is the real one's own case for an unread channel
/// with no mention in it.
///
/// The fade over each end is a `mask-image` there. GPUI paints no mask, so
/// the pill is all of it here.
fn waiting(
    scroll: &gpui::ScrollHandle,
    view: &Shared,
    drawn: &[(usize, String)],
    above: bool,
) -> Option<usize> {
    let viewport = scroll.bounds();
    let mut found: Option<usize> = None;
    for (ix, id) in drawn.iter() {
        let mentions = view.mentions.get(id.as_str()).copied().unwrap_or(0);
        if view.unread.get(id.as_str()).copied().unwrap_or(0) == 0 && mentions == 0 {
            continue;
        }
        let Some(row) = scroll.bounds_for_item(*ix) else { continue };
        if row.size.height <= px(0.0) {
            continue;
        }
        let middle = row.origin.y + row.size.height / 2.0;
        let off = if above {
            middle < viewport.origin.y
        } else {
            middle > viewport.bottom()
        };
        if !off {
            continue;
        }
        *found.get_or_insert(0) += mentions;
    }
    found
}

/// `Pill`: `--gryt-neutral-3` behind a `--gryt-neutral-6` border at the pill
/// radius, `px-3.5 py-1.5`, 12px, with a 12px arrow on the side it points to.
fn unread_pill(above: bool, mentions: usize, cx: &mut Context<Client>) -> gpui::AnyElement {
    let label = if mentions > 0 {
        format!("{mentions} {}", if mentions == 1 { "mention" } else { "mentions" })
    } else {
        "New activity".to_string()
    };
    let colour = if mentions > 0 { t::ACCENT_11 } else { t::UNREAD };
    let arrow = icons::icon(
        if above { icons::ARROW_UP_BOLD } else { icons::ARROW_DOWN_BOLD },
        12.0,
        t::NEUTRAL_12,
    );
    let body = div()
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(colour))
        .child(label);
    let pill = div()
        .id(if above { "unread-above" } else { "unread-below" })
        .absolute()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(14.0))
        .py(px(6.0))
        .rounded(px(t::radius_control()))
        .bg(rgb(t::NEUTRAL_3))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::NEUTRAL_12))
        .shadow_lg()
        .cursor_pointer();
    let pill = if above { pill.top(px(8.0)) } else { pill.bottom(px(8.0)) };
    let pill = if above {
        pill.child(arrow).child(body)
    } else {
        pill.child(body).child(arrow)
    };
    pill.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            this.jump_to_unread(above);
            cx.notify();
        }),
    )
    .into_any_element()
}

/// `ChannelList`'s voice row indicators, in its order: eSports mode, push to
/// talk required, noise suppression off as a "RAW" tag, and a bitrate cap.
fn channel_badges(c: &ChannelRow) -> Option<gpui::AnyElement> {
    let voice = c.kind == "voice";
    if !voice || !(c.esports || c.require_ptt || c.disable_rnnoise || c.max_bitrate.is_some()) {
        return None;
    }
    let glyph = |path: &'static str| div().flex().items_center().child(icons::icon(path, 14.0, t::NEUTRAL_9));
    Some(
        div()
            .flex()
            .flex_none()
            .gap_1()
            .items_center()
            .ml_auto()
            .when(c.esports, |d| d.child(glyph(icons::GAME_CONTROLLER_FILL)))
            .when(c.require_ptt, |d| d.child(glyph(icons::KEYBOARD_FILL)))
            .when(c.disable_rnnoise, |d| {
                d.child(
                    div()
                        .text_size(px(9.0))
                        .line_height(px(9.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::NEUTRAL_9))
                        .px(px(3.0))
                        .py(px(1.0))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_7))
                        .rounded(px(t::radius_sm()))
                        .child("RAW"),
                )
            })
            .when(c.max_bitrate.is_some(), |d| d.child(glyph(icons::GAUGE_FILL)))
            .into_any_element(),
    )
}

/// One drawn sidebar row. `INDENT_PX` is 14 there, which is the caret's own
/// width, and depth is never more than 1.
#[allow(clippy::too_many_arguments)]
fn sidebar_row(
    n: usize,
    row: &gryt_core::sidebar::Row,
    channels: &[ChannelRow],
    open: &Option<String>,
    unread: &std::collections::HashMap<String, usize>,
    mentions: &gryt_core::unread::Counts,
    muted: &[String],
    in_voice: &Option<String>,
    collapsed: &[String],
    rollup: &[(String, gryt_core::sidebar::Rollup)],
    cx: &mut Context<Client>,
) -> gpui::AnyElement {
    use gryt_core::sidebar::Kind;
    const INDENT_PX: f32 = 14.0;
    let inset = f32::from(row.depth) * INDENT_PX;

    match row.item.kind {
        // `renderSpacer`: its own height, clamped 0 to 500, and 16 when it
        // does not say.
        Kind::Spacer => {
            let h = row.item.spacer_height.unwrap_or(16).clamp(0, 500) as f32;
            // flex_none: the scroller is the flex column, so an overflowing list shrinks an empty div to 0.
            div().w_full().h(px(h)).flex_none().into_any_element()
        }
        // `renderSeparator` through `LabelledDivider`: a rule, the label in
        // the middle at `text-xs` on `--gryt-muted`, a rule. With no label it
        // is one rule across rather than two halves meeting at a gap.
        Kind::Separator => {
            let rule = || div().flex_1().h(px(1.0)).bg(rgb(t::BORDER)).opacity(0.7);
            let label = row.item.label.clone().unwrap_or_default();
            if label.is_empty() {
                return div().w_full().child(rule()).into_any_element();
            }
            div()
                .flex()
                .w_full()
                .items_center()
                .gap_3()
                .child(rule())
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .text_color(rgb(t::MUTED))
                        .child(ui::lift(emoji::shortcodes(&label).into_owned())),
                )
                .child(rule())
                .into_any_element()
        }
        // `renderFolder`: a header rather than a destination, so it never
        // steals the selection. No folder icon — a row that opens and shuts
        // is already a folder, and the glyph cost 12px of indent on every
        // label. The label sits at the row's own 8px padding, 8px left of
        // where the channel icons start, which reads as a heading over the
        // rows rather than as another row. The rule runs from the label out
        // to the caret and gives the eye a line down to the children.
        Kind::Folder => {
            let id = row.item.id.clone();
            let label = row.item.label.clone().unwrap_or_default();
            let label = if label.is_empty() { "Folder".to_string() } else { label };
            // Read in rather than looked up: an entity cannot be read
            // while it is being updated, and render is inside one.
            let collapsed = collapsed.iter().any(|c| *c == id);
            // `folderRollup`, only while shut: open, every child draws its own state.
            let inside = rollup.iter().find(|(f, _)| *f == id).map(|(_, r)| r.clone()).unwrap_or_default();
            let holds_selected = collapsed && inside.holds_selected;
            let (waiting, named) = if collapsed { (inside.unread, inside.mentions) } else { (0, 0) };
            let indicator = gryt_core::unread::indicator(waiting, named);
            let (menu_item_id, menu_label) = (row.item.id.clone(), label.clone());
            // `folderTone`: accent holding the open channel, the text colour with something
            // waiting, and otherwise muted until the pointer is over it.
            let tone = if holds_selected { t::ACCENT } else if indicator.is_some() { t::TEXT } else { t::MUTED };
            fade::fill(div().id(("folder", n as u64)), rgba(0), rgba(0))
                .text(rgb(tone), rgb(if tone == t::MUTED { t::TEXT } else { tone }))
                .flex()
                .w_full()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(
                    div()
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(ui::lift(emoji::shortcodes(&label).into_owned())),
                )
                .child(
                    div()
                        .h(px(1.0))
                        .min_w(px(8.0))
                        .flex_1()
                        .bg(if holds_selected { crate::theme::rgba((t::ACCENT << 8) | 0x73) } else { rgb(t::BORDER).into() }),
                )
                .children((collapsed && inside.children > 0).then(|| div().flex_none().opacity(0.7).child(inside.children.to_string())))
                .children(indicator.map(|(count, named)| div().flex_none().child(ui::badge(count, named))))
                .child(icons::icon(
                    if collapsed {
                        icons::CARET_RIGHT_FILL
                    } else {
                        icons::CARET_DOWN_FILL
                    },
                    10.0,
                    if holds_selected { t::ACCENT } else { t::MUTED },
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_folder(&id);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        this.open_row_menu(sidebar_menu::Open {
                            at: e.position,
                            item_id: menu_item_id.clone(),
                            channel_id: None,
                            folder: true,
                            name: menu_label.clone(),
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .into_any_element()
        }
        Kind::Channel => {
            let channel_id = row
                .item
                .channel_id
                .clone()
                .unwrap_or_else(|| row.item.id.clone());
            let Some(c) = channels.iter().find(|c| c.id == channel_id).cloned() else {
                // A sidebar row for a channel this member cannot see.
                return div().into_any_element();
            };
            let selected = open.as_deref() == Some(c.id.as_str());
            let id = c.id.clone();
            let voice = c.kind == "voice";
            // Unread only off the open channel; a mention shows even there,
            // since reading clears it rather than having it open.
            let silent = muted.contains(&c.id);
            let waiting = if selected || silent { 0 } else { unread.get(&c.id).copied().unwrap_or(0) };
            let named = if silent { 0 } else { mentions.get(&c.id).copied().unwrap_or(0) };
            let indicator = gryt_core::unread::indicator(waiting, named);
            let connected = in_voice.as_deref() == Some(c.id.as_str());
            // `rowLabel`: a channel row is named by its channel.
            let (menu_item_id, menu_channel, menu_name) =
                (row.item.id.clone(), c.id.clone(), c.name.clone());
            let drawn = ui::button(
                gpui::SharedString::from(c.id.clone()),
                if selected { ui::Tone::Primary } else { ui::Tone::Ghost },
                ui::Size::Small,
            )
            .w_full()
            .justify_start()
            .overflow_hidden()
            .when(connected && !selected, |d| {
                d.bg(rgba(0x968ff81f)).text_color(rgb(t::ACCENT_11))
            })
            // `ChannelGlyph`: the speaker for voice, the teardrop for text,
            // both at 16.
            .child(
                div().flex().flex_none().items_center().child(icons::icon(
                    if voice {
                        icons::SPEAKER_HIGH_FILL
                    } else {
                        icons::CHAT_TEARDROP_TEXT_FILL
                    },
                    16.0,
                    if selected { t::ON_ACCENT } else { t::MUTED },
                )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .when(indicator.is_some() && !selected, |d| d.text_color(rgb(t::TEXT)))
                    .child(ui::lift(emoji::shortcodes(&c.name).into_owned())),
            )
            .children(channel_badges(&c))
            // `.gryt-channel-unread`, there on every row: empty, it still takes a gap.
            .child(div().flex_none().children(indicator.map(|(count, named)| ui::badge(count, named))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if voice {
                        this.join_voice(&id);
                    } else {
                        this.open_channel(&id);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.open_row_menu(sidebar_menu::Open {
                        at: e.position,
                        item_id: menu_item_id.clone(),
                        channel_id: Some(menu_channel.clone()),
                        folder: false,
                        name: menu_name.clone(),
                    });
                    // Or the list's own right-click opens over it.
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element();
            // Padding, not a margin: the list centres its rows, so a full-width row pushed right by a margin
            // overflows and gets centred back by half.
            if inset > 0.0 { div().w_full().pl(px(inset)).child(drawn).into_any_element() } else { drawn }
        }
    }
}

fn sidebar(
    view: &Shared,
    scroll: gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> impl IntoElement {
    // `flattenSidebar`. A server that sends no sidebar items has the channel
    // list for a sidebar, which is every row at depth 0.
    let from_channels = view.sidebar.is_empty();
    let items: Vec<gryt_core::sidebar::Item> = if from_channels {
        view.channels
            .iter()
            .map(|c| gryt_core::sidebar::Item {
                id: c.id.clone(),
                kind: gryt_core::sidebar::Kind::Channel,
                position: None,
                channel_id: Some(c.id.clone()),
                spacer_height: None,
                label: None,
                parent_item_id: None,
            })
            .collect()
    } else {
        view.sidebar.clone()
    };
    let hiding = notify_prefs::hidden_rows(view, &items);
    let items: Vec<gryt_core::sidebar::Item> = match &hiding {
        Some((gone, _)) => items.into_iter().filter(|i| !gone.contains(&i.id)).collect(),
        None => items,
    };
    let rollup = gryt_core::sidebar::folder_rollup(
        &items,
        view.open.as_deref(),
        &|c| view.unread.get(c).copied().unwrap_or(0),
        &|c| view.mentions.get(c).copied().unwrap_or(0),
        &|c| notify_prefs::muted(view, c),
    );
    let rows: Vec<gryt_core::sidebar::Row> = if from_channels {
        items.into_iter().map(|item| gryt_core::sidebar::Row { item, depth: 0 }).collect()
    } else {
        gryt_core::sidebar::flatten(&items, &view.collapsed, false)
    };
    let hidden_line = hiding.map(|(_, n)| n).filter(|n| *n > 0).map(|n| hidden_muted_line(n, view.host.clone(), cx));
    // Which drawn row is which channel, for the pills: a separator and a
    // spacer are rows too, so the index is no longer the channel's.
    let drawn: Vec<(usize, String)> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.item.kind == gryt_core::sidebar::Kind::Channel)
        .map(|(ix, r)| {
            (ix, r.item.channel_id.clone().unwrap_or_else(|| r.item.id.clone()))
        })
        .collect();

    // Before the list, because the row closure takes `cx` with it.
    let pill_above = waiting(&scroll, view, &drawn, true).map(|n| unread_pill(true, n, cx));
    let pill_below = waiting(&scroll, view, &drawn, false).map(|n| unread_pill(false, n, cx));
    // `threadHere`: an open thread's channel gets its row under it, and an expanded one takes the selection.
    let thread_here = view.thread.as_ref().map(|t| (t.thread.conversation_id.clone(), t.thread.title.clone().filter(|s| !s.is_empty()), t.expanded));
    let open = view.open.clone().filter(|o| !thread_here.as_ref().is_some_and(|(c, _, expanded)| *expanded && c == o));
    let unread = view.unread.clone();
    let mentions = view.mentions.clone();
    let muted: Vec<String> = view.channels.iter().filter(|c| notify_prefs::muted(view, &c.id)).map(|c| c.id.clone()).collect();
    let in_voice = view.in_voice.clone();
    let channels = view.channels.clone();
    let collapsed = view.collapsed.clone();
    let may_drag = view.permissions.iter().any(|p| p == "manage_channels");
    let name = if view.server.is_empty() {
        "Gryt".to_string()
    } else {
        view.server.clone()
    };
    // `statusLine`: the short form of `connectionLine`, only while the server
    // can't be reached. The port's own status is the debug socket's.
    let status = view.failed.then(|| "Can\u{2019}t reach it".to_string());
    // `ChannelList`'s motion: rows in, out and moving, see `channel_motion`.
    let entries: Vec<(String, gryt_core::sidebar::Row, Option<ChannelRow>)> = rows
        .iter()
        .map(|r| (r.item.id.clone(), r.clone(), r.item.channel_id.as_deref().and_then(|c| channels.iter().find(|ch| ch.id == c)).cloned()))
        .collect();
    let motion = channel_motion::plan(&entries);
    let mut drawn_rows: Vec<gpui::AnyElement> = Vec::new();
    for (n, row) in rows.into_iter().enumerate() {
        let drawn = sidebar_row(n, &row, &channels, &open, &unread, &mentions, &muted, &in_voice, &collapsed, &rollup, cx);
        let voice_channel = row.item.channel_id.as_deref().and_then(|c| channels.iter().find(|ch| ch.id == c && ch.kind == "voice"));
        let drawn = match voice_channel {
            Some(ch) => connected_user::card(view, &ch.id, drawn, cx),
            None => drawn,
        };
        let drawn = match &thread_here {
            Some((conversation, title, expanded)) if row.item.channel_id.as_deref() == Some(conversation.as_str()) => div()
                .flex()
                .flex_col()
                .w_full()
                .child(drawn)
                .child(
                    ui::button("thread-row", if *expanded { ui::Tone::Primary } else { ui::Tone::Ghost }, ui::Size::Small)
                        .w_full()
                        .justify_start()
                        .overflow_hidden()
                        .pl(px(28.0))
                        .child(icons::icon(icons::CHATS_TEARDROP_FILL, 14.0, if *expanded { t::ON_ACCENT } else { t::TEXT }))
                        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(ui::lift(title.clone().map_or_else(|| "Thread".to_string(), |t| emoji::shortcodes(&t).into_owned()))))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            let mut st = this.shared.lock().expect("ui state");
                            if let Some(open) = st.thread.as_mut() {
                                open.expanded = true;
                            }
                            drop(st);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            _ => drawn,
        };
        let drawn = if !(may_drag && !from_channels) {
            drawn
        } else {
            let label = row.item.channel_id.as_deref().and_then(|c| channels.iter().find(|ch| ch.id == c)).map(|ch| ch.name.clone()).or_else(|| row.item.label.clone()).unwrap_or_default();
            sidebar_drag::wrap(drawn, &row.item, label, n, cx)
        };
        let (opacity, dy) = motion.rows.get(n).copied().unwrap_or((1.0, 0.0));
        drawn_rows.push(div().relative().w_full().top(px(dy)).opacity(opacity).child(drawn).into_any_element());
    }
    let shown = drawn_rows.len();
    let ghosts: Vec<gpui::AnyElement> = motion
        .ghosts
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let own: Vec<ChannelRow> = g.channel.iter().cloned().collect();
            div()
                .absolute()
                .left(g.at.origin.x)
                .top(g.at.origin.y + px(g.dy))
                .w(g.at.size.width)
                .h(g.at.size.height)
                .opacity(g.opacity)
                .child(sidebar_row(100_000 + i, &g.row, &own, &open, &unread, &mentions, &muted, &in_voice, &collapsed, &rollup, cx))
                .into_any_element()
        })
        .collect();
    let listed = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .gap_3()
        .items_center()
        .children(drawn_rows)
        .children(ghosts)
        .on_children_prepainted(move |bounds, window, _| channel_motion::measured(&bounds[..shown.min(bounds.len())], window));
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .items_center()
        .gap_4()
        .child(
            ui::surface(false)
                // `ServerHeader`'s trigger is `-m-4 p-4` inside this surface: it fills the card,
                // so the card's padding is the trigger's, and its hover reaches every edge.
                .p_0()
                .w_full()
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    fade::fill(div().id(server_menu::TRIGGER).role(gpui::Role::Button).aria_label("Server menu"), rgba(t::NEUTRAL_3 << 8), rgb(t::NEUTRAL_3))
                        .relative()
                        .flex()
                        .w_full()
                        .p_4()
                        .items_center()
                        .gap_2()
                        .rounded(px(t::radius_lg()))
                        .cursor_pointer()
                        .child(probe::probe(server_menu::TRIGGER))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let open = !this.shared.lock().expect("ui state").server_menu;
                                this.close_row_menu();
                                if open {
                                    this.shared.lock().expect("ui state").server_menu = true;
                                } else {
                                    this.close_server_menu();
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_size(px(t::TEXT_BASE))
                                        .line_height(px(24.0))
                                        .text_color(rgb(t::TEXT))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(ui::lift(name)),
                                )
                                .children(status.map(|status| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_size(px(t::TEXT_XS))
                                        .text_color(rgb(t::WARNING_11))
                                        .child(div().size(px(7.0)).rounded(px(3.5)).bg(rgb(t::WARNING_9)))
                                        .child(status)
                                })),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(t::MUTED))
                                .opacity(0.7)
                                .child(icons::icon(icons::CARET_DOWN_FILL, 12.0, t::MUTED)),
                        ),
                ),
        )
        .child(
            // The scroller, with its pills over it. They are children of the
            // wrapper rather than of the list, so scrolling does not move
            // them, and they come after it so they paint on top.
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(
            div()
                .id("channels")
                .role(gpui::Role::Navigation)
                .aria_label("Channels")
                .track_scroll(&scroll)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                        this.open_list_menu(e.position);
                        cx.notify();
                    }),
                )
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .gap_3()
                .items_center()
                .py(px(2.0))
                .pl(px(6.0))
                .pr(px(if ui::overflows(&scroll) { 6.0 + ui::SCROLLBAR } else { 6.0 }))
                .overflow_y_scroll()
                .child(listed)
                .children(hidden_line),
                )
                .children(ui::scrollbar(&scroll))
                .children(pill_above)
                .children(pill_below),
        )
}

/// Each overlay drawn lately, with the frame it was last open in and, once shut, when that was.
static OVERLAYS: Mutex<Option<std::collections::HashMap<&'static str, (Arc<Shared>, Option<std::time::Instant>)>>> = Mutex::new(None);

/// A dialog or menu that fades in as it opens and out as it shuts, as @gryt/ui's do. Shut, it is
/// drawn from the last frame it was open in until the fade is over.
fn pop(
    id: &'static str,
    view: &Arc<Shared>,
    mut draw: impl FnMut(&Arc<Shared>) -> Option<gpui::AnyElement>,
) -> Option<gpui::AnyElement> {
    let mut overlays = OVERLAYS.lock().unwrap();
    let overlays = overlays.get_or_insert_with(std::collections::HashMap::new);
    if let Some(open) = draw(view) {
        overlays.insert(id, (view.clone(), None));
        return Some(ui::appear(id, open));
    }
    let (last, shut) = overlays.get_mut(id)?;
    let last = last.clone();
    if shut.get_or_insert_with(std::time::Instant::now).elapsed() >= ui::DISAPPEAR {
        overlays.remove(id);
        return None;
    }
    let drawn = draw(&last).map(|o| ui::disappear(id, o));
    if drawn.is_none() {
        overlays.remove(id);
    }
    drawn
}

/// `watchAway`'s ticks, every 15 seconds. It starts at not away, which each new session already says.
/// `shot <path>`: draws a fresh frame and saves it as a PNG without presenting it, so a hidden window still answers.
#[cfg(feature = "shot")]
fn shot(path: String, window: &mut Window, cx: &mut Context<Client>) {
    if let Some(path) = path.strip_prefix("popout:") {
        return call_popout::shot(path.to_string(), cx);
    }
    if let Some(path) = path.strip_prefix("video:") {
        return video_popout::debug(path.to_string(), false, cx);
    }
    window.defer(cx, move |window, cx| {
        window.draw(cx).clear(cx);
        match window.render_to_image().map_err(|e| e.to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
            Ok(()) => println!("shot     {path}"),
            Err(e) => eprintln!("shot     {path}: {e}"),
        }
        window.refresh();
    });
}

#[cfg(not(feature = "shot"))]
fn shot(_: String, _: &mut Window, _: &mut Context<Client>) {
    eprintln!("shot     needs a build with --features shot");
}

/// The debug socket's DOM: every element of one frame with its bounds, nesting, source
/// line and text, written to `path` as JSON.
fn tree(path: String, window: &mut Window, cx: &mut Context<Client>) {
    if let Some(path) = path.strip_prefix("video:") {
        return video_popout::debug(path.to_string(), true, cx);
    }
    window.capture_layout();
    window.defer(cx, move |window, cx| {
        window.draw(cx).clear(cx);
        match window.debug_layout_json() {
            Some(json) => match std::fs::write(&path, json) {
                Ok(()) => println!("tree     {path}"),
                Err(e) => eprintln!("tree     {path}: {e}"),
            },
            None => eprintln!("tree     nothing captured yet; ask again"),
        }
        window.refresh();
    });
}

/// What a screen reader gets: GPUI's accessibility tree, built for one frame without one
/// connected, and written to `path`.
fn a11y_tree(path: String, window: &mut Window, cx: &mut Context<Client>) {
    window.force_a11y_active();
    window.defer(cx, move |window, cx| {
        window.draw(cx).clear(cx);
        match window.debug_a11y_tree_json() {
            Some(json) => match std::fs::write(&path, json) {
                Ok(()) => println!("a11y     {path}"),
                Err(e) => eprintln!("a11y     {path}: {e}"),
            },
            None => eprintln!("a11y     nothing built yet; ask again"),
        }
        window.refresh();
    });
}

fn start_away(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| {
        loop {
            let wait = gryt_core::desktop_away::TICK_MS as u64;
            cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
            if this.update(cx, |client, _| client.away_flip(away::tick())).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// `useRememberView`: restore once, first, then write after every move. Writing first
/// would record the launch's own default over the page that was actually open.
fn start_last_view(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| {
        let _ = this.update(cx, |client, cx| {
            client.apply_server_order();
            client.restore_last_view();
            cx.notify();
        });
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            if this.update(cx, |client, _| last_view::write(client.current_view())).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// `tick` drains the voice engine but runs from `render`, which a hidden window skips. In a call
/// it runs on this timer too, so the call settles and the queue empties with the window away.
fn start_engine_drain(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
        let alive = this.update(cx, |client, cx| {
            let in_call = client.servers.iter().any(|s| s.shared.lock().expect("ui state").in_voice.is_some());
            if client.real_voice && in_call {
                client.tick();
                cx.notify();
            }
        });
        if alive.is_err() {
            break;
        }
    })
    .detach();
}

/// `CallStatsRecorder`'s once a second: whether any server has you in voice, and that server's socket ping.
fn start_call_stats(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
        let alive = this.update(cx, |client, cx| {
            // The pills on watched shares read stats that roll over once a second.
            if !crate::share_ui::watched().is_empty() {
                cx.notify();
            }
            let voice = client.servers.iter().find_map(|s| {
                let st = s.shared.lock().expect("ui state");
                st.in_voice.is_some().then_some((st.latency_ms, &s.commands))
            });
            // Pinged every second during a call, as the debug overlay does; the transport's own is every 25.
            let voice = voice.map(|(latency, commands)| {
                let _ = commands.send(Command::Ping);
                latency
            });
            call_stats::tick(voice.is_some(), voice.flatten(), away::focused());
        });
        if alive.is_err() {
            break;
        }
    })
    .detach();
}

/// `useContactPrefsSync`: the answer resolved for this server. The session holds it for each join.
fn push_contact_prefs(server: &Server) {
    let prefs = gryt_core::contact_prefs::resolve(&server.shared.lock().expect("ui state").contact_prefs, &server.host);
    let _ = server.commands.send(Command::SetContactPrefs(prefs));
}

/// `hiddenLine` in `ChannelList`: styled like the Hidden row over conversations, and
/// pressing it shows them all again.
fn hidden_muted_line(count: usize, host: String, cx: &mut Context<Client>) -> gpui::AnyElement {
    div()
        .id("hidden-muted")
        .relative()
        .child(probe::probe("hidden-muted"))
        .flex()
        .w_full()
        .items_center()
        .gap_2()
        .rounded(px(t::radius_md()))
        .px_2()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .cursor_pointer()
        .hover(|d| d.text_color(rgb(t::TEXT)))
        .child(div().flex_none().child(ui::lift("Hidden")))
        .child(div().h(px(1.0)).min_w(px(8.0)).flex_1().bg(rgb(t::BORDER)))
        .child(div().flex_none().opacity(0.7).child(ui::lift(count.to_string())))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, _, cx| {
                notify_prefs::set_hide_muted(&host, false);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// Three states, not two. The engine being spawned is not the same as audio
/// flowing, and calling it live before a route answers would mislead exactly
/// like the synthetic halos did.
#[derive(Clone, Copy, PartialEq)]
enum VoiceState {
    /// No real engine: the feeder is driving the levels.
    Synthetic,
    /// The engine is running and the pipe is open, but no address has
    /// answered.
    Spawned,
    /// A route answered, so the levels on screen are somebody's microphone.
    Flowing,
}

/// `MemberIdentityCard` and `memberCard.css`. A 320px card on
/// `--gryt-surface` at `--gryt-radius-surface`: a band with the avatar and the
/// name, then a body holding the fingerprint and the action row. In the real
/// client it is a popover off the member row; here it opens above the list,
/// because that is where the click is.
///
/// The fingerprint is the point of this card. The note under it is the real
/// client's own line, and it is the reason the card exists at all.
/// `GameBand` in `MemberCardView`: a game's Rich Presence, as the band
/// between the banner and the rest of the card.
///
/// `.gmc-band` is `14px 16px` at gap 10 with a rule under it. The verb is 12px
/// at weight 700 in the card's accent; the clock is 24px mono at weight 600
/// on the other end of that row. The name is 20px at weight 800, with the
/// details and the state under it at 12.5px. Party pips are 14×6 at radius 3,
/// and a button is a solid accent row at `7px 10px` with its host on the
/// right.
///
/// Two gaps. The clock is read per frame rather than on a one-second timer,
/// which is the same thing while the window draws and stops when it does not.
/// And the game's icon is an AVIF on jsDelivr, which GPUI cannot decode, so
/// the slot stays empty \u2014 the same AV1 wall as `findings/avif-avatars.md`.
/// The band's colours, which `member-card.css` takes from the card: its own ink on a card coloured whole.
pub(crate) struct BandInk {
    pub verb: gpui::Rgba,
    pub muted: gpui::Rgba,
    pub line: Option<gpui::Rgba>,
    pub pip_on: gpui::Rgba,
    pub pip_off: gpui::Rgba,
    pub slot: (gpui::Rgba, gpui::Rgba),
    pub slot_ink: gpui::Rgba,
}

pub(crate) fn game_band(game: &gryt_core::activity::RichActivity, ink: &BandInk) -> gpui::AnyElement {
    use gryt_core::activity;
    let verb = activity::card_heading(&game.kind);
    let time = activity::elapsed(game.started_at, now_ms());
    let links: Vec<(String, String, String)> = game
        .buttons
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|b| {
            activity::button_link(&b.url).map(|(href, host)| (b.label.clone(), href, host))
        })
        .collect();

    let mut band = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .px_4()
        .py(px(14.0))
        .when_some(ink.line, |d, line| d.border_b_1().border_color(line))
        .child(
            div()
                .flex()
                .justify_between()
                .items_baseline()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(ink.verb)
                        .child(verb),
                )
                .children(time.map(|time| {
                    div()
                        .font_family(t::font_mono_semibold())
                        .text_size(px(24.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .line_height(px(24.0))
                        .child(time)
                })),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .gap_3()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w(px(0.0))
                        .text_size(px(12.5))
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_family(t::font_body_extrabold())
                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                .line_height(px(23.0))
                                .child(game.name.clone()),
                        )
                        .children(game.details.clone().map(|d| div().child(d)))
                        .children(
                            game.state
                                .clone()
                                .map(|s| div().text_color(ink.muted).child(s)),
                        ),
                )
                .child(game_icon_slot(game.app_id.as_deref(), ink)),
        );

    if let Some(party) = &game.party {
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.0))
            .text_color(ink.muted);
        // `MAX_PIPS`: past that the pips stop saying anything the words do not.
        if let Some(max) = party.max.filter(|m| *m <= 8) {
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .children((0..max).map(|i| {
                        div()
                            .w(px(14.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(if i < party.size { ink.pip_on } else { ink.pip_off })
                    })),
            );
        }
        row = row.child(div().child(activity::band_party_text(party)));
        band = band.child(row);
    }

    for (label, href, host) in links {
        band = band.child(
            div()
                .id(gpui::SharedString::from(format!("game-link-{href}")))
                .flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap(px(10.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(t::radius_sm()))
                .bg(rgb(t::ACCENT_9))
                .text_size(px(13.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::ON_ACCENT))
                .cursor_pointer()
                .child(label)
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family(t::font_body())
                        .font_weight(gpui::FontWeight::NORMAL)
                        .opacity(0.8)
                        .child(host),
                ),
        );
    }

    band.into_any_element()
}

/// `GameIconSlot`: the mirrored icon at 56px, and the pad while it loads or when there's none.
fn game_icon_slot(app_id: Option<&str>, ink: &BandInk) -> gpui::AnyElement {
    const SIDE: f32 = 56.0;
    let slot = div().relative().flex_none().size(px(SIDE)).rounded(px((SIDE * 0.24).min(t::radius_md())));
    match gryt_core::activity::game_icon_url(app_id).and_then(|url| images::cache().get(&url)) {
        Some(icon) => slot.overflow_hidden().child(gpui::img(icon).size_full()).into_any_element(),
        None => slot
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::linear_gradient(160.0, gpui::linear_color_stop(ink.slot.0, 0.0), gpui::linear_color_stop(ink.slot.1, 1.0)))
            // shortcut: Phosphor's controller stands in for `CardIcon.pad`; draw Gryt's own glyph if they differ visibly.
            .child(icons::icon_rgba(icons::GAME_CONTROLLER_FILL, SIDE * 0.46, ink.slot_ink))
            .into_any_element(),
    }
}

/// The members pane, or whatever panel is open in its place.
/// `inbound` in `contactFilter.ts`, over this port's own events.
///
/// Returns false to drop the event. A judgement that fails is recorded so the
/// Filtered strip has something to show, which is the whole point of holding
/// it back quietly rather than refusing it loudly.
/// What the window draws: with a DM open over MLS, its archive in place of the channel's
/// history. Everything that draws the chat goes through this, rows included.
pub fn shown(mut s: Shared) -> Shared {
    if let (Panel::Messages, Some(id), true) = (s.panel, s.dm_open.clone(), s.mls.is_some()) {
        s.messages = s.dm_messages.get(&id).cloned().unwrap_or_default();
        // MLS only, so an open DM is always encrypted, archive or not.
        s.dm_seal = gryt_core::dm_privacy::Decision::Seal;
        // The list keys on `open`, so the DM is its own conversation there, not the channel's.
        s.open = Some(id);
    }
    s
}

/// A message in what the chat pane shows, the open DM's included.
fn shown_message(st: &Shared, id: &str) -> Option<Message> {
    let dm = match (st.panel, st.dm_open.as_ref(), st.mls.is_some()) {
        (Panel::Messages, Some(c), true) => st.dm_messages.get(c),
        _ => None,
    };
    dm.unwrap_or(&st.messages).iter().find(|m| m.message_id == id).cloned()
}

fn guard_lets_in(st: &mut Shared, event: &Event) -> bool {
    use gryt_core::contact_filter::{Judgement, Kind, Reason, ViewKind};

    let now = now_ms();
    let prefs = gryt_core::contact_prefs::resolve(&st.contact_prefs, &st.host.clone());
    let host = st.host.clone();

    let (kind, verdict, id, from_id, from_name) = match event {
        Event::DirectMessages { conversations, .. } => {
            for c in conversations {
                remember_view(st, c);
            }
            let ids: Vec<String> =
                conversations.iter().map(|c| c.conversation_id.clone()).collect();
            // The first list is where this device starts. Later ones name
            // conversations but do not vouch for them, so each goes through
            // the same check a `dm:opened` would.
            st.contact.baseline(&ids);
            return true;
        }
        Event::DirectOpened(c) => {
            remember_view(st, c);
            let kind = if c.is_group() { ViewKind::Group } else { ViewKind::Dm };
            let verdict = st.contact.judge_opened(&c.conversation_id, kind, &prefs, now);
            let other = st.contact.other_in(&c.conversation_id).map(str::to_string);
            let name = c
                .other
                .as_ref()
                .map(|o| o.nickname.clone())
                .or_else(|| c.name.clone());
            (
                Kind::Conversation,
                verdict,
                c.conversation_id.clone(),
                if c.is_group() { None } else { other },
                name,
            )
        }
        Event::Message(m) => {
            let sender = m.sender_id.clone();
            let verdict =
                st.contact
                    .judge_message(&m.conversation_id, sender.as_deref(), &prefs, now);
            (
                Kind::Message,
                verdict,
                m.conversation_id.clone(),
                sender,
                m.sender_nickname.clone(),
            )
        }
        _ => return true,
    };

    let Judgement::Fail(reason) = verdict else {
        return true;
    };
    let _: Reason = reason;
    let item = gryt_core::contact_filter::Event {
        host,
        conversation_id: id,
        kind,
        reason,
        from_id,
        from_name,
        at: now,
    };
    st.filtered = gryt_core::contact_filter::record(&st.filtered, &item);
    false
}

/// `remember`: the members a view names, `other` folded in, so a one-to-one
/// can be checked against its derived id without asking the server.
fn remember_view(st: &mut Shared, c: &gryt_core::dm::Conversation) {
    let kind = if c.is_group() {
        gryt_core::contact_filter::ViewKind::Group
    } else {
        gryt_core::contact_filter::ViewKind::Dm
    };
    let members: Vec<String> =
        c.members.iter().map(|m| m.server_user_id.clone()).collect();
    st.contact.remember(
        &c.conversation_id,
        kind,
        members,
        c.other.as_ref().map(|o| o.server_user_id.as_str()),
    );
}

/// The dialog's own effect: `dm:open` and `dm:group:create` answer the asker
/// with nothing but the conversation arriving, so this looks for it every
/// time the directory changes.
///
/// A create also opens the name-and-picture step there. `GroupFaceFields` is
/// `GroupDialog`'s row, so this opens the group and stops.
fn settle_new_message(st: &mut Shared) {
    let Some((host, server_user_id)) = st.new_message_waiting.clone() else {
        return;
    };
    let entries = dm_feeds::store().all();
    let found = if server_user_id.is_empty() {
        let Some((picked, before)) = st.new_message_before.clone() else {
            return;
        };
        gryt_core::new_message::created_group(&entries, &host, &before, &picked)
            .map(|c| c.conversation_id.clone())
    } else {
        gryt_core::new_message::direct_with(&entries, &host, &server_user_id)
            .map(|c| c.conversation_id.clone())
    };
    let Some(id) = found else {
        // Not here yet, and the deadline is what gives up.
        if st.new_message_deadline.is_some_and(|at| now_ms() > at) {
            let name = dm_feeds::store().name(&host);
            st.new_message_waiting = None;
            st.new_message_before = None;
            st.new_message_deadline = None;
            st.new_message_problem = Some(gryt_core::new_message::no_answer(&name));
        }
        return;
    };
    st.new_message_waiting = None;
    st.new_message_before = None;
    st.new_message_deadline = None;
    st.new_message_open = false;
    st.dm_open = Some(id.clone());
    st.unread.remove(&id);
}

fn members_pane_or_panel(
    view: &Shared,
    panel: Option<gpui::AnyElement>,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> gpui::AnyElement {
    match panel {
        Some(panel) => panel,
        // `sidePanelOf`: inside the Messages space the slot is the open DM's
        // info panel or nothing, since the member list is closed there.
        None if view.panel == Panel::Messages => {
            dm_info::panel(view, cx).unwrap_or_else(|| div().into_any_element())
        }
        None if view.member_faces => {
            let width = gryt_core::narrow_layout::AVATAR_COLUMN_WIDTH as f32;
            side_fold::wrap(side_fold::Side::Right, &view.right_fold, width, face_strip(view, cx), now_ms(), cx)
        }
        None => side_fold::wrap(side_fold::Side::Right, &view.right_fold, SIDEBAR_WIDTH, members_pane(view, scroll, cx).into_any_element(), now_ms(), cx),
    }
}

/// `effects <nine numbers>`, in `gv_effect_settings` order.
fn effects_line(fx: &[f64; 9]) -> String {
    format!("effects {}", fx.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(" "))
}

/// The id in groups of four, which is what `.gmc-code` does to a fingerprint
/// so two people can read it to each other.
fn grouped(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + value.len() / 4);
    for (i, c) in value.chars().enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `mainApp`'s screen for no server at all, in the server view's place beside the rail.
fn nothing_here(cx: &mut Context<Client>) -> gpui::AnyElement {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .max_w(px(384.0))
                .text_center()
                .child(div().text_size(px(t::TEXT_LG)).line_height(px(28.0)).child("Nothing here yet"))
                .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ui::lift("Gryt is empty until you join a server. Add a friend\u{2019}s with an invite, or start one of your own.")))
                .child(ui::button("nothing-here-add", ui::Tone::Primary, ui::Size::Medium).child("Add a server").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        add_server::open(this, window, cx);
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

/// `MemberSidebar.tsx`: a `--gryt-neutral-3` card at `--gryt-radius-lg`,
/// `SIDEBAR_WIDTH_PX` wide, `flex flex-col h-full p-3 gap-1` inside. Rows are
/// 12px-radius, `8px 12px`, and take `--gryt-neutral-4` under the cursor.
/// There is deliberately no "Members — n" heading above the groups: GRYT-904
/// took it out because it and a group heading were the same construct.
fn members_pane(view: &Shared, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> impl IntoElement {
    // `groupMembersByRole`: online people by role, highest rank first, then
    // anyone whose role isn't known, then everyone offline.
    let roles: Vec<gryt_core::member_groups::RoleInfo> = view
        .roles
        .iter()
        .map(|r| gryt_core::member_groups::RoleInfo { id: &r.id, rank: r.rank, name: &r.name, color: r.color.as_deref() })
        .collect();
    let groups: Vec<(String, Vec<Row>)> = gryt_core::member_groups::group_by_role(
        &view.members,
        &roles,
        |m: &Row| m.name.clone(),
        |m: &Row| m.role.clone(),
        |m: &Row| m.presence == "offline",
    )
    .into_iter()
    .map(|g| (g.title, g.members))
    .collect();
    // `UserSkeleton` while the list has not arrived. Four of them, which is
    // about what a small server fills the column with.
    let loading = view.members.is_empty() && !view.failed;
    let any_group = groups.iter().any(|(_, rows)| !rows.is_empty());

    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        // The pane's padding is outside the scroller, so the thumb and the clip sit 12px in.
        .p_3()
        .child(
            div().relative().flex().flex_col().flex_1().min_h(px(0.0)).children(ui::scrollbar(scroll)).child(
            div()
                .id("members")
                .role(gpui::Role::Complementary)
                .aria_label("Members")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .when(ui::overflows(scroll), |d| d.pr(px(ui::SCROLLBAR)))
                .gap_1()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children((0..if loading { 4 } else { 0 }).map(|_| skeletons::user()))
                // The sections share one gapless column, so the list's gap-1 isn't between them.
                .child(div().flex().flex_col().children(
                    groups
                        .into_iter()
                        .filter(|(_, rows)| !rows.is_empty())
                        .enumerate()
                        .map(|(ix, (title, rows))| {
                            let count = rows.len();
                            div()
                                .flex()
                                .flex_col()
                                .when(ix > 0, |d| d.mt_4())
                                .child(
                                    div()
                                        .id(gpui::SharedString::from(format!("member-group-{ix}")))
                                        .role(gpui::Role::Heading)
                                        .aria_level(3)
                                        .aria_label(format!("{title} \u{2014} {count}"))
                                        .px_1()
                                        .pt(px(2.0))
                                        .pb(px(6.0))
                                        .text_size(px(t::TEXT_XS))
                                        .line_height(px(16.0))
                                        .font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                                        // `tracking-wide`: 0.025em.
                                        .letter_spacing(px(t::TEXT_XS * 0.025))
                                        .text_color(rgb(t::MUTED))
                                        .child(ui::lift(format!("{} \u{2014} {count}", title.to_uppercase()))),
                                )
                                .child(
                                    div().flex().flex_col().gap_1().children(
                                        rows.into_iter().map(|m| member_row(&m, view, cx)),
                                    ),
                                )
                        }),
                ))
                .children(discord_members::section(view, false, any_group, cx))
                .children(server_plugins::panels(view)),
            ),
        )

}

/// `MemberSidebar` with `avatarsOnly`, beside a call with no room for names: a people icon, then each
/// group's faces at 24px in `MemberItem`'s compact rows, the headings left for screen readers.
// shortcut: a face opens the card on click; Gryt's opens it on hover after 250ms. Add the hover when the card can follow it.
fn face_strip(view: &Shared, cx: &mut Context<Client>) -> gpui::AnyElement {
    let roles: Vec<gryt_core::member_groups::RoleInfo> = view
        .roles
        .iter()
        .map(|r| gryt_core::member_groups::RoleInfo { id: &r.id, rank: r.rank, name: &r.name, color: r.color.as_deref() })
        .collect();
    let groups = gryt_core::member_groups::group_by_role(&view.members, &roles, |m: &Row| m.name.clone(), |m: &Row| m.role.clone(), |m: &Row| m.presence == "offline");
    let face = |m: &Row, cx: &mut Context<Client>| {
        let id = m.id.clone();
        let picture = view.avatar_url(&m.id).and_then(|url| images::cache().get(&url));
        let shown = if view.card.as_deref() == Some(m.id.as_str()) { rgb(t::NEUTRAL_4) } else { rgba(t::NEUTRAL_4 << 8) };
        fade::fill(div().id(gpui::SharedString::from(format!("face-{}", m.id))), shown, rgb(t::NEUTRAL_4))
            .relative()
            .child(probe::probe(format!("member-row:{}", m.id)))
            .flex()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .child(ui::avatar_for(&m.name, m.worn.as_deref(), picture, 24.0).text_size(px(10.0)).when(m.presence == "offline", |d| d.opacity(0.4)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.toggle_card(&id);
                cx.notify();
            }))
            .into_any_element()
    };
    let any_group = groups.iter().any(|g| !g.members.is_empty());
    let sections: Vec<gpui::AnyElement> = groups
        .into_iter()
        .filter(|g| !g.members.is_empty())
        .enumerate()
        .map(|(ix, g)| div().flex().flex_col().gap_1().when(ix > 0, |d| d.mt_2()).children(g.members.iter().map(|m| face(m, cx)).collect::<Vec<_>>()).into_any_element())
        .collect();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(gryt_core::narrow_layout::AVATAR_COLUMN_WIDTH as f32))
        .h_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .py_3()
        .px_1()
        .gap(px(6.0))
        .child(div().flex().justify_center().pt(px(2.0)).pb(px(6.0)).child(icons::icon(icons::USERS_BOLD, 18.0, t::MUTED)))
        .child(div().id("member-faces").flex().flex_col().flex_1().min_h(px(0.0)).overflow_y_scroll().children(sections).children(discord_members::section(view, true, any_group, cx)))
        .into_any_element()
}

/// `MemberItem`: `flex items-center gap-2 w-full`, a 32px avatar, then the
/// name over the status in a 1px-gap column.
/// `MemberSidebar`'s activity line: 14px of game icon, then what they are
/// doing, on one line in `--gryt-neutral-11`. Offline says nothing, which is
/// what `offline ? null` does on the card.
fn activity_line(m: &Row) -> Option<gpui::AnyElement> {
    if m.presence == "offline" {
        return None;
    }
    let text = m.activity.clone()?;
    if text.trim().is_empty() {
        return None;
    }
    let icon = m
        .game
        .as_ref()
        .and_then(|g| gryt_core::activity::game_icon_url(g.app_id.as_deref()))
        .and_then(|url| images::cache().get(&url));
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(t::TEXT_XS))
            .line_height(px(t::TEXT_XS * 1.2))
            .text_color(rgb(t::NEUTRAL_11))
            .children(icon.map(|image| {
                gpui::img(image)
                    .flex_none()
                    .size(px(14.0))
                    .rounded(px(t::radius_sm()))
            }))
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(text),
            )
            .into_any_element(),
    )
}

/// A role's colour, through `readableRoleColor` for the dark theme.
fn role_colour(view: &Shared, role: &str) -> Option<u32> {
    let hex = view.roles.iter().find(|r| r.id == role)?.color.clone()?;
    let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some(gryt_core::role_color::readable(rgb, true))
}

pub(crate) fn member_row(m: &Row, view: &Shared, cx: &mut Context<Client>) -> gpui::AnyElement {
    let id = m.id.clone();
    let open = view.card.as_deref() == Some(m.id.as_str());
    let picture = view
        .avatar_url(&m.id)
        .and_then(|url| images::cache().get(&url));
    let group = gpui::SharedString::from(format!("member-row-{}", m.id));
    div()
        .id(gpui::SharedString::from(m.id.clone()))
        .role(gpui::Role::Button)
        .aria_expanded(open)
        .relative()
        .child(probe::probe(format!("member-row:{}", m.id)))
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(12.0))
        .cursor_pointer()
        .group(group.clone())
        .children(member_card::row_layers(m, group.clone(), open, 12.0))
        // `Avatar size="small"`, at 0.4 when offline. The member list has no
        // speaking halo; that's the voice channel's rows and tiles.
        .child(
            ui::avatar_for(&m.name, m.worn.as_deref(), picture, 32.0)
                .text_size(px(t::TEXT_XS))
                .when(m.presence == "offline", |d| d.opacity(0.4)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    // `flex items-center gap-1` at the inherited 16px, which is what the tag's 0.85em is of.
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        // The role's colour, dimmed to 0.7 rather than greyed
                        // when offline, so it still reads as that role.
                        .child(
                            div()
                                .text_color(rgb(role_colour(view, &m.role).unwrap_or(if open { 0xffffff } else { t::TEXT })))
                                .when(role_colour(view, &m.role).is_none(), |d| d.group_hover(group.clone(), |s| s.text_color(rgb(0xffffff))))
                                .when(m.presence == "offline", |d| d.opacity(0.7))
                                .child(ui::lift(m.name.clone())),
                        )
                        .children(m.tag.as_deref().map(|tag| chat::name_tag(tag, 16.0))),
                )
                // Only In Voice and AFK say anything. A column of "Online"
                // under people who are all here says nothing.
                .children(gryt_core::member_groups::status_line(&m.presence).map(|label| {
                    div()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(t::TEXT_XS * 1.2))
                        .text_color(rgb(t::presence_colour(&m.presence)))
                        .child(label)
                }))
                // `MemberSidebar`: the activity line under the presence, with
                // the game's own icon in front of it at 14px.
                .children(activity_line(m)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.toggle_card(&id);
                cx.notify();
            }),
        )
        .on_mouse_down(MouseButton::Right, {
            let (id, nickname, role) = (m.id.clone(), m.name.clone(), m.role.clone());
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                st.row_menu = None;
                st.user_menu = Some(user_menu::Open { at: e.position, server_user_id: id.clone(), nickname: nickname.clone(), role: role.clone(), popout: None });
                drop(st);
                cx.notify();
            })
        })
        .into_any_element()
}

/// What the rail needs from one server, read once a frame so no lock is held
/// while the tree is built.
pub struct RailItem {
    pub host: String,
    pub name: String,
    pub unread: usize,
    pub mentions: usize,
    pub failed: bool,
    pub awaiting: bool,
    pub link: gryt_core::server_ring::Link,
    pub starting: bool,
}

/// `src/components/sidebar.tsx`: a column, `gap-4 items-center
/// justify-between`, the top group `gap-4 pt-2`. The direct-messages button
/// and the add-server button are drawn as they are there even though neither
/// does anything yet, because their absence is what makes the column read as
/// the wrong width.
#[allow(clippy::too_many_arguments)]
/// `ServerStatusRing`: the sweep, 3px outside the icon. Butt caps, where the
/// SVG's are round: GPUI's stroke has no cap option.
/// `serverView`'s effect: a mention in the conversation on screen is read as
/// it lands, and the server is told.
fn seen_open(st: &mut Shared, tx: &tokio::sync::mpsc::UnboundedSender<Command>) {
    let Some(open) = st.open.clone() else { return };
    if st.mentions.contains_key(&open) {
        gryt_core::unread::clear_mentions(&mut st.mentions, &open, 0);
        let _ = tx.send(Command::MarkRead(gryt_core::mark_read::Emit::MentionsSeen {
            conversation_id: Some(open),
            include_threads: false,
        }));
    }
}

fn server_ring(ring: gryt_core::server_ring::Ring) -> Option<gpui::AnyElement> {
    use gryt_core::server_ring as sr;
    let colour = match ring {
        sr::Ring::None => return None,
        sr::Ring::Starting => t::ACCENT_9,
        sr::Ring::Connecting => t::NEUTRAL_10,
        sr::Ring::Reconnecting => t::WARNING_9,
    };
    let side = t::AVATAR_SM + 6.0;
    Some(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let scale = f32::from(bounds.size.width) / sr::VIEWBOX;
                let mut path = gpui::PathBuilder::stroke(px(sr::STROKE * scale));
                for (i, (x, y)) in sr::sweep(now_ms()).into_iter().enumerate() {
                    let p = gpui::point(bounds.origin.x + px(x * scale), bounds.origin.y + px(y * scale));
                    if i == 0 { path.move_to(p) } else { path.line_to(p) }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(colour));
                }
            },
        )
        .absolute()
        .top(px(-3.0))
        .left(px(-3.0))
        .size(px(side))
        .into_any_element(),
    )
}

fn server_rail(
    items: &[RailItem],
    active: usize,
    dms_open: bool,
    in_call: bool,
    live_call: bool,
    capsule_face: Option<gpui::AnyElement>,
    muted: bool,
    deafened: bool,
    media: (bool, bool),
    me_name: &str,
    me_worn: Option<&str>,
    discovery_button: gpui::AnyElement,
    cx: &mut Context<Client>,
) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .h_full()
        .flex_none()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .pt_2()
                .items_center()
                // Above the servers, because a conversation is not one of them.
                .child(
                    ui::icon_button("dms", if dms_open { ui::Tone::Primary } else { ui::Tone::Ghost }, ui::Size::Medium)
                        .aria_label("Direct messages")
                        .aria_toggled(if dms_open { gpui::Toggled::True } else { gpui::Toggled::False })
                        .child(icons::icon(icons::CHATS_TEARDROP_FILL, 20.0, if dms_open { t::ACCENT_11 } else { t::MUTED }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.open_panel(Panel::Messages);
                                cx.notify();
                            }),
                        ),
                )
                .child(div().w(px(26.0)).h(px(1.0)).bg(rgb(t::NEUTRAL_6)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .children(items.iter().enumerate().map(|(ix, item)| {
                            let selected = ix == active;
                            // Avatar size="small" with the radius overridden to
                            // --gryt-radius-md, which is what makes a server a
                            // rounded square rather than a circle.
                            // `iconOpacity`, and grey for gone, reconnecting or waiting.
                            let reconnecting = item.link == gryt_core::server_ring::Link::Reconnecting;
                            let opacity = if selected || item.starting {
                                1.0
                            } else if item.failed {
                                0.45
                            } else if item.awaiting {
                                0.4
                            } else if reconnecting {
                                1.0
                            } else {
                                0.5
                            };
                            let grey = !item.starting && (item.failed || reconnecting || item.awaiting);
                            div()
                                .id(ix)
                                .role(gpui::Role::Button)
                                .aria_label(item.name.clone())
                                .aria_selected(selected)
                                .relative()
                                .child(
                                    div()
                                        .size(px(t::AVATAR_SM))
                                        .rounded(px(t::radius_md()))
                                        .overflow_hidden()
                                        .bg(rgb(t::SURFACE_RAISED))
                                        .border_1()
                                        .border_color(rgb(t::BORDER))
                                        .cursor_pointer()
                                        .opacity(opacity)
                                        .child(
                                            gpui::img(crate::owls::for_server(&item.name))
                                                .size_full()
                                                .rounded(px(t::radius_md()))
                                                .grayscale(grey),
                                        ),
                                )
                                .children(server_ring(gryt_core::server_ring::ring(item.link, item.starting)))
                                // Bottom-right, as in the TSX: the mic pill has
                                // the top corner while a call is up.
                                .children(gryt_core::unread::indicator(item.unread, item.mentions).map(|(count, named)| {
                                    div()
                                        .absolute()
                                        // Measured against Gryt: its ring sits 2px past the pill's `-right-1`,
                                        // and the pill's bottom meets the icon's.
                                        .bottom(px(-3.0))
                                        .right(px(-6.0))
                                        .child(ui::server_badge(count, named))
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.leave_dms();
                                        this.switch_to(ix);
                                        this.leave_dms();
                                        cx.notify();
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                        this.open_rail_menu(ix, e.position);
                                        cx.notify();
                                    }),
                                )
                                // `Reorder.Group` on the rail: drag a server onto another to put it there.
                                .on_drag(rail_order::RailDrag { host: item.host.clone() }, {
                                    let image = crate::owls::for_server(&item.name);
                                    move |_, _, _, cx| cx.new(|_| rail_order::RailGhost { image: image.clone(), since: now_ms() })
                                })
                                .drag_over::<rail_order::RailDrag>(|style, _, _, _| style.opacity(0.6))
                                .on_drop(cx.listener({
                                    let to = item.host.clone();
                                    move |this, drag: &rail_order::RailDrag, _, cx| {
                                        this.reorder_servers(&drag.host, &to);
                                        cx.notify();
                                    }
                                }))
                        })),
                )
                .child(
                    ui::icon_button("add-server", ui::Tone::Neutral, ui::Size::XSmall)
                        .aria_label("Add new server")
                        .relative()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            add_server::open(this, window, cx);
                            cx.notify();
                        }))
                        .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::MUTED))
                        .child(tour::anchor("add-server")),
                )
                .child(discovery_button),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                // `gap: isColumn ? "5px" : "8px"`.
                .pb_3()
                .gap(px(5.0))
                .children((in_call).then(|| {
                    let mut rows: Vec<gpui::AnyElement> = Vec::new();
                    rows.extend(capsule_face);
                    rows.extend(call_motion::stagger(voice_rail_controls(in_call, muted, deafened, media, cx)));
                    call_capsule::capsule(live_call, rows)
                }))
                // The settings-and-account menu's trigger: your own 40px `Avatar` in an xsmall
                // `IconButton`. The button is 32px, so the avatar spills 4px over each edge.
                .child(
                    div()
                        .id(account_menu::TRIGGER)
                        .role(gpui::Role::Button)
                        .aria_label("Settings and account")
                        .relative()
                        .size(px(32.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(ui::avatar_for(me_name, me_worn, None, 40.0).flex_none())
                        .child(tour::anchor("profile"))
                        .child(probe::probe(account_menu::TRIGGER))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let open = !this.shared.lock().expect("ui state").account_menu;
                                this.close_row_menu();
                                this.close_server_menu();
                                this.shared.lock().expect("ui state").account_menu = open;
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

/// `MiniControls direction="column"`: mute and deafen, always there, because
/// they are how you stop talking in a hurry. The camera and the share follow where the room allows them.
fn voice_rail_controls(
    in_call: bool,
    muted: bool,
    deafened: bool,
    (camera_allowed, share_allowed): (bool, bool),
    cx: &mut Context<Client>,
) -> Vec<gpui::AnyElement> {
    // Nothing at all when there is no call: `MiniControls` is inside an
    // AnimatePresence that only mounts while `voice.inCall`.
    if !in_call {
        return Vec::new();
    }
    vec![
        ui::icon_button(
            "rail-mute",
            if muted { ui::Tone::Danger } else { ui::Tone::Ghost },
            ui::Size::XSmall,
        )
        .aria_label(if muted { "Unmute microphone" } else { "Mute microphone" })
        .child(icons::icon(
            if muted {
                icons::MICROPHONE_SLASH_FILL
            } else {
                icons::MICROPHONE_FILL
            },
            16.0,
            if muted { t::DANGER_11 } else { t::MUTED },
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.set_muted(!muted);
                cx.notify();
            }),
        )
        .into_any_element(),
        ui::icon_button(
            "rail-deafen",
            if deafened { ui::Tone::Danger } else { ui::Tone::Ghost },
            ui::Size::XSmall,
        )
        .aria_label(if deafened { "Undeafen" } else { "Deafen" })
        .child(icons::icon(
            if deafened {
                icons::SPEAKER_SLASH_FILL
            } else {
                icons::SPEAKER_HIGH_FILL
            },
            16.0,
            if deafened { t::DANGER_11 } else { t::MUTED },
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.set_deafened(!deafened);
                cx.notify();
            }),
        )
        .into_any_element(),
    ]
    .into_iter()
    .chain({
        #[cfg(target_os = "macos")]
        {
            camera_ui::rail_button(camera_allowed, cx)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = camera_allowed;
            None
        }
    })
    .chain(share_ui::rail_button(share_allowed, cx))
    .chain([ui::icon_button("rail-leave", ui::Tone::Danger, ui::Size::XSmall)
            .aria_label("Leave voice channel")
            .child(icons::icon(icons::PHONE_DISCONNECT_FILL, 16.0, t::DANGER_11))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.hang_up();
                    cx.notify();
                }),
            )
            .into_any_element()])
    .collect()
}

/// Redraws when `WAKE` moves. Motion asks the display for its next frame in
/// `render` instead, and nothing redraws while the window is still.
fn start_frames(window: &Window, cx: &mut Context<Client>) {
    reduced_motion::watch();
    let handle = window.window_handle();
    cx.spawn(async move |this, cx| {
        let mut last = u64::MAX;
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            let now = WAKE.load(std::sync::atomic::Ordering::Relaxed);
            let alive = this.update(cx, |client, cx| {
                // Here rather than in render, which a covered window doesn't run.
                pairing_run::join_pending(client);
                client.tick_tray(cx);
                // A jump keeps going while the window is covered.
                if client.jump_search.is_some() || client.window_tried.is_some() {
                    let view = client.shared.lock().expect("ui state").clone();
                    client.advance_jump(&view);
                }
                if now != last || client.in_call() {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
            // Sounds play here rather than in render, so they play behind other windows too.
            let _ = this.update(cx, |client, _| {
                let ringing = client.servers.iter().any(|s| s.shared.lock().expect("ui state").ringing.is_some());
                sounds::tick(ringing);
            });
            if let Some((host, channel)) = os_notify::tick() {
                let _ = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    let _ = this.update(cx, |client, cx| {
                        client.open_from_notification(&host, &channel);
                        cx.notify();
                    });
                });
            }
            // A hidden window doesn't render, and the debug socket (`shot` above all) must still answer.
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |client, cx| {
                    if !client.debug.is_empty() {
                        client.drain_debug(window, cx);
                        cx.notify();
                    }
                });
            });
            last = now;
        }
    })
    .detach();
}

impl Client {
    /// A call's clock and voice levels move on their own, and this timer's 60 a second is plenty for them.
    /// Video doesn't wait for GPUI, so a call needn't redraw at the display's rate.
    fn in_call(&self) -> bool {
        let st = self.shared.lock().expect("ui state");
        st.in_voice.is_some() || st.call_since.is_some()
    }

    /// What changes on screen with no event behind it, at the display's rate: toasts expiring,
    /// a spinner, a deadline being waited out.
    fn animating(&self) -> bool {
        let ringing = self.servers.iter().any(|s| {
            gryt_core::server_ring::ring(s.shared.lock().expect("ui state").link, embedded_server::starting_at(&s.host)) != gryt_core::server_ring::Ring::None
        });
        let mut st = self.shared.lock().expect("ui state");
        let now = now_ms();
        st.left_fold.tick(now);
        st.right_fold.tick(now);
        ringing
            || st.left_fold.amount(now).1
            || st.right_fold.amount(now).1
            || now < ANIMATE_UNTIL.load(std::sync::atomic::Ordering::Relaxed)
            || !st.toasts.is_empty()
            || st.new_message_deadline.is_some()
            || !st.report_waiting.is_empty()
            || st.reports_loading
            || st.dragging.is_some()
            || st.bug_report.as_ref().is_some_and(|f| f.sending)
            || st.linking.ticking()
            || st.tour.is_some()
    }
}

impl Render for Client {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        confirm_dialog::begin_frame();
        let _timed = frame_timing::Timed::start();
        frame_timing::display(window.refresh_interval(cx));
        appearance::follow(window.appearance());
        if !FONTS_KNOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            appearance::know_fonts(window.text_system().all_font_names());
        }
        google_fonts::sync(window, cx);
        #[cfg(target_os = "macos")]
        media_player::sweep(window);
        // UI scale is the window's zoom, as Electron's page zoom is Gryt's.
        if (window.zoom() - display::ui_scale()).abs() > 0.001 {
            window.set_zoom(display::ui_scale(), cx);
        }
        self.drain_debug(window, cx);
        links::drain(self, window, cx);
        self.sync_tray(window, cx);
        self.sync_hotkeys(cx);
        watched_programs::sync(self);
        addons::sync(self);
        pairing::start_inline(self);
        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        static RENEWED: std::sync::Once = std::sync::Once::new();
        RENEWED.call_once(|| account::renew(self.shared.clone()));
        #[cfg(target_os = "macos")]
        if let Some(host) = RESUME_HOST.lock().expect("resume").take() {
            if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
                self.switch_to(ix);
            }
        }
        #[cfg(target_os = "macos")]
        {
            let in_call = self.servers.iter().any(|s| s.shared.lock().expect("ui state").in_voice.is_some());
            let host = self.servers.get(self.active).map(|s| s.host.clone()).unwrap_or_default();
            updater::tick(in_call, window.is_window_active(), window.window_bounds(), &host);
            updater::pump(&mut self.shared.lock().expect("ui state"));
            if window.is_window_active() {
                updater::announce(&mut self.shared.lock().expect("ui state"));
            }
        }
        #[cfg(target_os = "macos")]
        camera_ui::sync(self.shared.lock().expect("ui state").device_menu == Some(call_devices::Menu::Camera));
        // The next frame comes from the display, so motion runs at the
        // monitor's refresh rate rather than the background timer's 60.
        #[cfg(target_os = "macos")]
        let playing = media_player::any_playing();
        #[cfg(not(target_os = "macos"))]
        let playing = false;
        if lightbox::take_finished() {
            self.close_lightbox();
        }
        if let Some(i) = lightbox::index() {
            self.shared.lock().expect("ui state").lightbox_at = i;
        }
        #[cfg(target_os = "macos")]
        let playing = playing || camera::previewing();
        if self.animating() || playing || lightbox::animating() {
            window.request_animation_frame();
        }
        {
            let w = f32::from(window.viewport_size().width).round() as i64;
            let mut st = self.shared.lock().expect("ui state");
            if st.real_width != Some(w) {
                st.real_width = Some(w);
            }
            st.real_height = f32::from(window.viewport_size().height);
        }
        self.tick();

        {
            // GPUI has no drag-end hook on the source element, so the dimmed
            // tile is cleared here instead: the drag is over when the app
            // stops holding one.
            let mut st = self.shared.lock().expect("ui state");
            if st.dragging.is_some() && !cx.has_active_drag() {
                st.dragging = None;
            }
            if st.drag_handle.strong_count() == 0 {
                st.drag_handle = Arc::downgrade(&self.shared);
            }
        }
        // Cloned so the lock is not held while the element tree is built.
        add_server::sync(self, cx);
        let view = Arc::new(shown(self.shared.lock().expect("ui state").clone()));
        crash::ask(window, cx);
        if *SHOWN_HOST.lock().expect("shown host") != view.host {
            *SHOWN_HOST.lock().expect("shown host") = view.host.clone();
        }
        self.sync_list(&view);
        if view.to_present {
            self.shared.lock().expect("ui state").to_present = false;
            self.messages.scroll_to_end();
        }
        self.settle_jump(&view);
        let items: Vec<RailItem> = self
            .servers
            .iter()
            .map(|s| {
                let st = s.shared.lock().expect("ui state");
                RailItem {
                    host: s.host.clone(),
                    name: if st.server.is_empty() { s.host.clone() } else { st.server.clone() },
                    // Muted conversations stay out of the rail (GRYT-1465).
                    unread: notify_prefs::visible_sum(&st, &st.unread),
                    mentions: notify_prefs::visible_sum(&st, &st.mentions),
                    failed: st.link == gryt_core::server_ring::Link::Down,
                    awaiting: st.awaiting_approval,
                    link: st.link,
                    starting: embedded_server::starting_at(&s.host),
                }
            })
            .collect();
        let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
        {
            let rail: Vec<(String, String)> = hosts.iter().cloned().zip(items.iter().map(|i| i.name.clone())).collect();
            let mut st = self.shared.lock().expect("ui state");
            if st.rail_servers != rail {
                st.rail_servers = rail;
            }
        }
        let discovery_button = discovery::rail_button(view.discovery_opened.is_some(), &hosts, cx);
        // `MiniControls` mounts only while the call is off screen: another server, another channel, or the panel hidden.
        let call_on_screen = view.in_voice.is_some()
            && view.open == view.in_voice
            && view.voice_stop != gryt_core::voice_grip::Stop::Hidden;
        let call = self.call_server().0;
        let (rail_call, rail_live, rail_face, rail_muted, rail_deafened, rail_media) = if Arc::ptr_eq(&call, &self.shared) {
            let media = (view.may_in_call("share_video"), view.may_in_call("share_screen"));
            (view.in_voice.is_some() && !call_on_screen, view.call_since.is_some(), call_capsule::face(&view, cx), view.muted, view.deafened, media)
        } else {
            let st = call.lock().expect("ui state");
            let media = (st.may_in_call("share_video"), st.may_in_call("share_screen"));
            (true, st.call_since.is_some(), call_capsule::face(&st, cx), st.muted, st.deafened, media)
        };
        // `dmSpaceOpen`: the button goes primary and no server is the selected one.
        let dms_open = view.panel == Panel::Messages;
        let rail = server_rail(
            &items,
            if dms_open { usize::MAX } else { self.active },
            dms_open,
            rail_call,
            rail_live,
            rail_face,
            rail_muted,
            rail_deafened,
            rail_media,
            &view
                .members
                .iter()
                .find(|m| m.id == view.me)
                .map(|m| m.name.clone())
                .unwrap_or_default(),
            view.worn_of(&view.me),
            discovery_button,
            cx,
        );

        // A live message scrolls to the end only if the end is where you
        // already were. Scrolling somebody back down while they are reading
        // is the behaviour `ChatView` has a whole pill to avoid.
        if view.appended > self.scrolled_at {
            let landed = view.appended - self.scrolled_at;
            self.scrolled_at = view.appended;
            if self.messages.is_scrolled_to_end().unwrap_or(true) {
                self.messages.scroll_to_end();
            } else {
                self.new_below += landed;
            }
        }
        // Reaching the end clears the count, which is what pressing the pill
        // does and what scrolling there by hand does too.
        if self.messages.is_scrolled_to_end().unwrap_or(false) {
            self.new_below = 0;
            if view.present.is_some() {
                self.load_newer();
            }
        }

        // Fullscreen is the voice panel alone at the window's size, with nothing else drawn.
        if view.voice_fullscreen {
            let size = window.viewport_size();
            let (w, h) = (f32::from(size.width), f32::from(size.height));
            match voice_view::panel(&view, view.open.as_deref(), w, h, false, cx) {
                Some(panel) => {
                    let fullscreen = true;
                    return div()
                        .size_full()
                        .track_focus(&self.fullscreen_focus)
                        .bg(rgb(t::NEUTRAL_1))
                        .on_mouse_move(cx.listener(move |_, _: &gpui::MouseMoveEvent, _, _| voice_view::touched(fullscreen)))
                        .capture_any_mouse_down(cx.listener(move |_, _: &gpui::MouseDownEvent, _, _| voice_view::touched(fullscreen)))
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                            voice_view::touched(true);
                            if e.keystroke.key == "escape" {
                                this.set_voice_fullscreen(false, window, cx);
                                cx.notify();
                            }
                        }))
                        .child(panel)
                        .into_any_element();
                }
                // The call it was showing has gone.
                None => self.set_voice_fullscreen(false, window, cx),
            }
        }
        let voice_open = view.open.as_deref().filter(|id| view.channels.iter().any(|c| c.id == *id && c.kind == "voice"));
        let width = gryt_core::voice_grip::shown_width(view.voice_stop, voice_view::ROOM) as f32;
        let voice_panel = panel_motion::voice(voice_open, width, view.grip_target.is_some())
            .and_then(|(id, width, full)| voice_view::panel(&view, Some(&id), full, voice_view::PANEL_HEIGHT, true, cx).map(|p| panel_motion::voice_slot(p, width, full)));
        // `memberListMode`. The strip of faces it allows beside a call isn't drawn yet, so that folds too.
        {
            let shown = voice_panel.is_some();
            let mode = gryt_core::narrow_layout::member_list_mode(
                view.window_width(),
                if shown { gryt_core::voice_grip::shown_width(view.voice_stop, voice_view::ROOM) } else { 0 },
                shown && view.voice_stop == gryt_core::voice_grip::Stop::Full,
                if view.thread.is_some() { gryt_core::narrow_layout::THREAD_PANEL_WIDTH } else { 0 },
                view.left_fold.open(),
            );
            let room = mode != gryt_core::narrow_layout::MemberListMode::None;
            let faces = mode == gryt_core::narrow_layout::MemberListMode::Avatars;
            let mut st = self.shared.lock().expect("ui state");
            let changed = st.member_faces != faces;
            st.member_faces = faces;
            if st.right_fold.set_room(room, now_ms()) || changed {
                window.request_animation_frame();
            }
        }
        // Only where there is a panel to resize.
        let grip = voice_panel
            .is_some()
            .then(|| voice_grip::handle(&view, cx));
        let panel = panels::pane(self, &view, cx);
        // `MessagesHome` is what the middle shows while the messages space
        // is open with nothing selected. The chat takes it back the moment a
        // conversation is.
        let chat = if view.panel == Panel::Messages && view.dm_open.is_none() {
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                // `MessagesHome`'s `main` has no panel of its own: it sits on the page.
                .child(messages_home::pane(&view, cx))
                .into_any_element()
        } else if view.panel == Panel::Messages && view.mls.is_none() {
            // The DM's own `ChatView` needs MLS, so the middle says so rather
            // than showing whichever server channel was open last.
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .justify_center()
                .rounded(px(t::radius_lg()))
                .bg(rgb(t::NEUTRAL_2))
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child("The conversation itself is its own row, not ported yet.")
                .into_any_element()
        } else {
            chat::pane(
                &view,
                &self.composer.clone(),
                &self.topic_title.clone(),
                &self.topic_body.clone(),
                self.messages.clone(),
                self.new_below,
                cx,
            )
        };
        // `mainApp.tsx`: `flex gap-4 p-4`. The gutters are what make Gryt read
        // as panels on a page rather than as flush columns.
        let app = div()
            .key_context("Gryt")
            // `onPointerMove` and `onPointerUp` on the grip itself there,
            // which has the pointer captured. GPUI routes a drag's moves to
            // whatever is under the pointer, so the root takes them: the
            // pointer leaves the 22px pill the moment it starts moving.
            .on_drag_move(cx.listener(
                |this, e: &gpui::DragMoveEvent<voice_grip::GripDrag>, _, cx| {
                    this.grip_dragged(f32::from(e.event.position.x));
                    cx.notify();
                },
            ))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip_released();
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|this, _: &GripWider, _, cx| {
                this.grip_step(1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GripNarrower, _, cx| {
                this.grip_step(-1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ChannelUp, _, cx| {
                this.step_channel(-1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ChannelDown, _, cx| {
                this.step_channel(1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ServerNext, _, cx| {
                this.step_server(1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ServerPrev, _, cx| {
                this.step_server(-1);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Disconnect, _, cx| {
                this.hang_up();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| {
                let muted = this.shared.lock().expect("ui state").muted;
                this.set_muted(!muted);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleDeafen, _, cx| {
                let deafened = this.shared.lock().expect("ui state").deafened;
                this.set_deafened(!deafened);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                this.open_panel(Panel::Search);
                cx.notify();
            }))
            .relative()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap_4()
            .p_4()
            // `ServiceStatusBanner` is a strip above the app, so the panels
            // start under it.
            .when(service_banner::shown(&view).is_some(), |d| d.pt(px(16.0 + service_banner::HEIGHT)))
            .overflow_hidden()
            .bg(rgb(t::BG))
            .font(t::font())
            // Tailwind's base `line-height: 1.5`, where GPUI's default is 1.618.
            .line_height(gpui::relative(1.5))
            .text_color(rgb(t::TEXT))
            .children(service_banner::strip(&view, cx))
            .child(rail)
            // `Discovery` takes the server view's place, next to the rail.
            .children(if let Some(d) = discovery::pane(&view, &hosts, cx) { vec![d] } else if self.servers.is_empty() { vec![nothing_here(cx)] } else { match states::pane(&view, cx) {
                // `ServerLoadingStates` and `UnreachableServer` replace the
                // whole view, sidebar included: there are no channels to show
                // from a server that has not answered.
                Some(state) => vec![state],
                None => vec![
                    // `dmSpace` swaps the channel list for every server's
                    // conversations, in the same slot.
                    {
                        let (list, width) = if view.panel == Panel::Messages {
                            (dm_space::column(&view, cx), dm_space::WIDTH)
                        } else {
                            (sidebar(&view, self.channels.clone(), cx).into_any_element(), SIDEBAR_WIDTH)
                        };
                        side_fold::wrap(side_fold::Side::Left, &view.left_fold, width, list, now_ms(), cx)
                    },
                ]
                .into_iter()
                // Left of the chat, the way `serverView` lays the middle out:
                // the call panel, the grip in the gap after it, then the chat.
                // Absent rather than empty, or each one takes a `gap-4`.
                .chain(voice_panel)
                .chain(grip)
                .chain([
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        // `handleViewDrop`: files dropped anywhere on the chat are staged in the composer.
                        .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                            let paths = paths.paths().to_vec();
                            this.composer.update(cx, |c, cx| c.stage(paths, cx));
                        }))
                        .child(chat)
                        .child(probe::probe("thread-slot"))
                        // `.chat-view-drop-overlay`, shown only while files are dragged over the chat.
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(t::radius_lg()))
                                .border_2()
                                .border_dashed()
                                .border_color(rgb(t::ACCENT_9))
                                .bg(gpui::Rgba { a: 0.85, ..rgb(t::ACCENT_3) })
                                .opacity(0.0)
                                // Its own hitbox: GPUI only applies drag-over styles to an element that has one.
                                .drag_over::<gpui::ExternalPaths>(|s, _, _, _| s.opacity(1.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_2()
                                        .text_size(px(16.0))
                                        .font_family(t::font_body_bold())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::ACCENT_11))
                                        .child(icons::icon(icons::CLOUD_ARROW_UP_FILL, 48.0, t::ACCENT_11))
                                        .child("Drop files here"),
                                ),
                        )
                        .children({
                            chat::set_thread_placeholder(&view, &self.thread_composer, cx);
                            None::<gpui::AnyElement>
                        })
                        .children(thread_panel::panel(
                            &view,
                            true,
                            &self.thread_scroll,
                            &self.actions,
                            &self.thread_composer,
                            cx,
                        ))
                        .into_any_element(),
                    members_pane_or_panel(&view, panel, &self.members_scroll, cx),
                ])
                .collect(),
            }})
            // The member card is a popover in the real client, so it is drawn
            // over the layout rather than inside the 200px column it opens
            // from: at 320 it would wrap a name one character per line. After
            // the panes, because a later child paints over an earlier one and
            // a card drawn before the chat is a card the chat covers.
            .children(chat::picker_overlay(&view, &self.emoji_search, &self.emoji_scroll, cx))
            .children(member_card::card(&view, window.scale_factor(), &self.card_menu_focus, cx).or_else(|| discord_members::card(&view)).map(|card| {
                // Base UI's popover: 8px left of the row, its top level with the row's, kept on screen.
                match view.card.as_deref().and_then(|id| probe::bounds(&format!("member-row:{id}"))) {
                    Some(row) => gpui::anchored()
                        .position(gpui::point(row.origin.x - px(8.0), row.origin.y))
                        .anchor(gpui::Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.0))
                        .child(card)
                        .into_any_element(),
                    None => div().absolute().top(px(72.0)).right(px(SIDEBAR_WIDTH + 24.0)).child(card).into_any_element(),
                }
            }))
            // Last, because a later child paints over an earlier one: the
            // lightbox covers the whole window including the rail.
            .children(lightbox::render(&view, window, cx))
            .children(mobile_sheet::button(&view, cx))
            .children(mobile_sheet::voice_sheet(&view, cx))
            // The marks span the whole middle, so they are drawn here
            // rather than by the zero-width grip.
            .children(voice_grip::marks(&view, cx))
            .children(call_capsule::card(&view, cx))
            .children(pop("device_switch_dialog", &view, |view| device_switch::dialog(&view, cx)))
            .children(pop("sidebar_menu_menu", &view, |view| sidebar_menu::menu(&view, cx)))
            .children(pop("server_menu_menu", &view, |view| server_menu::menu(&view, cx)))
            .children(pop("plus_menu", &view, |view| plus_menu::menu(&view, cx)))
            .children(pop("account_menu_menu", &view, |view| account_menu::menu(&view, cx)))
            .children({
                let contact = view
                    .rail_menu
                    .as_ref()
                    .and_then(|o| self.servers.iter().find(|s| s.host == o.host))
                    .map(|s| s.shared.lock().expect("ui state").contact_prefs.clone())
                    .unwrap_or_default();
                let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
                pop("rail_menu_menu", &view, |view| rail_menu::menu(&view, &contact, &hosts, cx))
            })
            .children(pop("list_menu_menu", &view, |view| list_menu::menu(&view, cx)))
            .children(pop("user_menu_menu", &view, |view| user_menu::menu(&view, cx)))
            .children(pop("chat_context_menu", &view, |view| chat::context_menu(&view, cx)))
            .children(pop("doctor_dialog", &view, |view| doctor::dialog(&view, &self.doctor, cx)))
            .children(pop("sidebar_edit_new_folder", &view, |view| sidebar_edit::new_folder(&view, &self.folder_name, cx)))
            .children(pop("sidebar_edit_edit", &view, |view| sidebar_edit::edit(
                &view,
                &sidebar_edit::EditFields {
                    name: &self.edit_name,
                    description: &self.edit_desc,
                    label: &self.edit_label,
                    height: &self.edit_height,
                    tags: &self.edit_tag,
                },
                cx,
            )))
            .children(pop("create_channel_dialog", &view, |view| create_channel::dialog(
                &view,
                &self.create_name,
                &self.create_desc,
                &self.create_tag,
                cx,
            )))
            .children(pop("emoji_list_confirm", &view, |view| emoji_list::confirm(&view, cx)))
            .children(pop("embeds_dismiss_dialog", &view, |view| embeds::dismiss_dialog(&view, cx)))
            .children(pop("poll_dialog_dialog", &view, |view| poll_dialog::dialog(
                &view,
                &self.poll_question,
                &self.poll_options,
                cx,
            )))
            // Mounted once above the server view, which a conversation on
            // another server moves.
            .children(pop("new_message_dialog", &view, |view| new_message::dialog(&view, cx)))
            // Both are above the card, since both are opened from one.
            .children(pop("server_settings_dialog", &view, |view| server_settings::dialog(&view, &self.emoji_fields(), &self.overview_fields, &self.settings_scroll, cx)))
            .children(pop("overview_clear_icon", &view, |view| server_overview::clear_icon_confirm(&view, cx)))
            .children(pop("storage_free_dialog", &view, |view| storage_tab::free_dialog(&view, cx)))
            .children(pop("discord_link_dialog", &view, |view| discord_link::dialog(&view, cx)))
            .children(pop("plan_why_dialog", &view, |view| plan_mode::why(&view, cx)))
            .children(pop("storage_files_confirm", &view, |view| storage_files::confirm(&view, cx)))
            .children(pop("group_dialog_dialog", &view, |view| group_dialog::dialog(&view, cx)))
            .children(pop("friend_button_request_dialog", &view, |view| friend_button::request_dialog(&view, cx)))
            .children(pop("friend_button_confirm", &view, |view| friend_button::confirm(&view, cx)))
            .children(pop("user_replace_dialog", &view, |view| user_replace::dialog(&view, cx)))
            .children(pop("user_replace_confirm", &view, |view| user_replace::confirm(&view, cx)))
            .children(pop("reports_confirms", &view, |view| reports::confirms(&view, cx)))
            .children(pop("rail_menu_merge_confirm", &view, |view| rail_menu::merge_confirm(&view, cx)))
            .children(pop("clear_history_confirm", &view, |view| chat::clear_history_confirm(&view, cx)))
            .children(confirm_dialog::notice_layer(cx))
            .children(compare_codes::dialog(&view, cx))
            .children(pop("report_user_dialog", &view, |view| report_user::dialog(&view, &self.report_reason.clone(), cx)))
            .children(pop("call_devices_menu", &view, |view| call_devices::menu(&view, self, cx)))
            .children(pop("server_confirm_folder_move", &view, |view| server_confirm::folder_move(&view, cx)))
            .children(pop("server_confirm_dialog", &view, |view| server_confirm::dialog(
                &view,
                server_confirm::Fields { kick_reason: &self.kick_reason.clone(), ban_reason: &self.ban_reason.clone(), ban_phrase: &self.ban_phrase.clone() },
                cx,
            )))
            .children(pop("bug_report_dialog", &view, |view| bug_report::dialog(&view, &self.bug_message.clone(), cx)))
            .children(pop("server_plugins_modal", &view, |view| server_plugins::modal(&view, cx)))
            .children(pop("discord_import_dialog", &view, |view| discord_import::dialog(&view, &self.discord_query.clone(), cx)))
            .children(pop("discord_import_receipt", &view, |view| discord_import::receipt(&view, cx)))
            .children({
                #[cfg(target_os = "macos")]
                let full = media_player::fullscreen(cx);
                #[cfg(not(target_os = "macos"))]
                let full: Option<gpui::AnyElement> = None;
                full
            })
            .children(pop("identity_prompts_claim", &view, |view| identity_prompts::claim(&view, cx)))
            .children(pop("identity_prompts_save_words", &view, |view| identity_prompts::save_words(&view, cx)))
            .children(pop("pairing_sign_in", &view, |view| pairing::sign_in(&view, &self.pairing_words.clone(), cx)))
            .children(pop("pairing_warning", &view, |view| pairing::warning(&view, cx)))
            .children({
                let h = f32::from(window.viewport_size().height) - titlebar::HEIGHT;
                pop("user_settings_dialog", &view, |view| user_settings::dialog(&view, self, &self.settings_search.clone(), h, cx))
            })
            // Over the settings dialog it was opened from.
            .children({
                let h = f32::from(window.viewport_size().height) - titlebar::HEIGHT;
                pop("card_page_dialog", &view, |view| card_page::dialog(self, h, cx))
            })
            .children(pop("owl_designer_dialog", &view, |view| owl_designer::dialog(self, cx)))
            // Over the settings dialog it was opened from.
            .children(pop("user_settings_identity_confirm", &view, |view| user_settings::identity_confirm(&view, cx)))
            .children(user_settings::own_device_confirm(self, cx))
            .children(user_settings::unused_devices_confirm(self, cx))
            .children(user_settings::linked_device_confirm(self, cx))
            .children(my_servers::delete_dialog(self, cx))
            .children({
                #[cfg(target_os = "macos")]
                let d = updates_page::switch_dialog(cx);
                #[cfg(not(target_os = "macos"))]
                let d: Option<gpui::AnyElement> = None;
                d
            })
            .children(profile::remove_confirm(self, cx))
            .children(pop("theme_library_delete_dialog", &view, |view| theme_library::delete_dialog(cx)))
            .children(pop("theme_import_dialog", &view, |view| theme_import::dialog(self, cx)))
            .children(pop("ptt_modal_dialog", &view, |view| ptt_modal::dialog(self, cx)))
            .children(pop("share_ui_dialog", &view, |shown| share_ui::dialog(cx, !Arc::ptr_eq(shown, &view))))
            .children(theme_editor::panel(self, window, cx))
            .children(pop("whats_new_dialog", &view, |view| whats_new::dialog(&view, cx)))
            .children(pop("invite_accept_dialog", &view, |view| invite_accept::dialog(&view, &self.invite_code.clone(), &self.invite_note.clone(), cx)))
            .children(pop("invite_accept_leave", &view, |view| invite_accept::leave(&view, cx)))
            .children(pop("add_server_dialog", &view, |view| add_server::dialog(&view, self, cx)))
            .children(pop("picture_crop_dialog", &view, |_| picture_crop::dialog(self, window, cx)))
            .children(pop("terms_prompt", &view, |view| terms::prompt(&view, cx)))
            .children(pop("first_run_welcome", &view, |view| first_run::welcome(&view, cx)))
            .children(pop("linking_link", &view, |view| linking::link(&view, cx)))
            .children(pop("linking_approve", &view, |view| linking::approve(&view, &self.approve_code.clone(), cx)))
            // `--gryt-z-toast` is 80, over dialogs at 30 and menus at 35, so
            // a toast from inside the settings dialog shows above it.
            .children(debug_overlay::mic(&view, self))
            .children(debug_overlay::video(&view))
            .children(toasts::stack(&view, cx))
            // One rung over the toasts, which share this corner: one covered
            // Decline in testing (GRYT-1759).
            .children(incoming_call::card(&view, cx))
            // `--gryt-z-splash`: over everything, toasts and calls included.
            .children({
                let size = window.viewport_size();
                tour::overlay(&view, (f32::from(size.width), f32::from(size.height) - titlebar::HEIGHT), cx)
            })
            .children(first_run::splash(&view));
        // Everything sits under the bar, dialogs and the splash included, the
        // way `--titlebar-inset` keeps Gryt's overlays off the drag region.
        div()
            .flex()
            .flex_col()
            .size_full()
            // `browserAwayDeps`' input: only the time of the last one matters, so nothing redraws.
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
            }))
            .capture_any_mouse_down(cx.listener(|this, _: &gpui::MouseDownEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
            }))
            .on_scroll(cx.listener(|this, _: &gpui::ScrollEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
            }))
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                this.away_flip(away::input());
                this.voice_activity();
                if display::zoom_key(e) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            // Escape is the composer's `Cancel` binding everywhere, so it never arrives as a key here.
            .capture_action(cx.listener(|_, _: &composer::Cancel, _, cx| {
                if voice_view::leave_focus() {
                    cx.notify();
                }
            }))
            .child(titlebar::bar(window))
            .child(app)
            .child(frame_timing::painted())
            .into_any_element()
    }
}

struct Args {
    hosts: Vec<String>,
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
    /// Opens a line protocol on loopback for reading and driving the window.
    debug_port: Option<u16>,
    /// A `gryt://` link, as Windows passes one to the app it's registered to.
    link: Option<String>,
    register_protocol: bool,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut out =
        Args { hosts: Vec::new(), secure: false, nickname: String::new(), secret: None, invite: None, activate: false, voice_exe: None, join_voice: None, debug_port: None, link: None, register_protocol: false };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--focus" => out.activate = true,
            "--voice" => out.voice_exe = Some(it.next().ok_or("--voice wants a path")?),
            "--join-voice" => out.join_voice = Some(it.next().ok_or("--join-voice wants a channel id")?),
            "--debug-port" => {
                out.debug_port = Some(
                    it.next()
                        .ok_or("--debug-port wants a port")?
                        .parse()
                        .map_err(|_| "--debug-port wants a number")?,
                )
            }
            "--nickname" => out.nickname = it.next().ok_or("--nickname wants a value")?,
            "--secret" => out.secret = Some(it.next().ok_or("--secret wants a value")?),
            "--invite" => out.invite = Some(it.next().ok_or("--invite wants a value")?),
            "--register-protocol" => out.register_protocol = true,
            "--crashed" => crash::crashed(it.next().ok_or("--crashed wants a message")?),
            link if gryt_core::deep_link::in_args([link]).is_some() => out.link = Some(link.to_string()),
            flag if flag.starts_with("--") => return Err(format!("unknown argument {flag}")),
            host => out.hosts.push(host.to_string()),
        }
    }
    Ok(out)
}

static SFU_LEAVE: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<()>> = std::sync::OnceLock::new();

/// Drops the SFU signalling socket along with the engine, which is how the SFU hears we left.
fn close_sfu() {
    if let Some(tx) = SFU_LEAVE.get() {
        let _ = tx.send(());
    }
}

/// Turns a voice grant into a running session: connect to the SFU, join the
/// room, hand the engine its start line, then hold the signalling socket open
/// because the SFU sweeps a session whose signalling has gone. Leaving, or a
/// grant for another call, drops it.
/// What a fresh helper needs from the stored settings: it starts on its own defaults, which leave the compressor off.
fn configure_engine(engine: &voice::Engine) {
    let (_, esports, output) = user_store_file::switches();
    let stored = effects_line(&gryt_core::voice_effects::effect_values(&gryt_core::voice_effects::transport_effects(&user_store_file::audio(), esports)));
    println!("voice    {stored}");
    engine.send(&stored);
    println!("voice    output {output}");
    engine.send(&format!("output {output}"));
    engine.send(&format!("bitrate {}", user_store_file::bitrate_kbps() * 1000));
    let (mic, speaker) = user_store_file::devices();
    engine.send(&format!("mic {mic}"));
    engine.send(&format!("speaker {speaker}"));
}

fn spawn_voice_joiner(
    mut grants: tokio::sync::mpsc::UnboundedReceiver<gryt_core::protocol::VoiceGrant>,
    shared: Arc<Mutex<Shared>>,
) {
    let (leave_tx, mut leaves) = tokio::sync::mpsc::unbounded_channel();
    let _ = SFU_LEAVE.set(leave_tx);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            let mut next = grants.recv().await;
            while let Some(grant) = next.take() {
                // Leaves from before this grant were for calls already gone.
                while leaves.try_recv().is_ok() {}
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
                        voice::command(line);
                        let open = SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed);
                        voice::command(format!("sending {}", u8::from(open)));
                        // Holds the socket until it closes, then loops for the
                        // next grant rather than ending the thread.
                        let video = link.video.clone().map(|offer| tokio::spawn(video_receive::run(offer)));
                        let held = link.keep_alive_with_video(
                            |senders| {
                                let mut st = shared.lock().expect("ui state");
                                st.voice_senders = senders;
                                st.senders_seen += 1;
                            },
                            video_receive::set_senders,
                        );
                        let replaced = tokio::select! {
                            _ = held => {
                                shared.lock().expect("ui state").status = "voice signalling closed".into();
                                false
                            }
                            _ = leaves.recv() => false,
                            g = grants.recv() => {
                                next = g;
                                true
                            }
                        };
                        if let Some(v) = video {
                            v.abort();
                        }
                        let mut st = shared.lock().expect("ui state");
                        st.voice_senders.clear();
                        st.senders_seen += 1;
                        drop(st);
                        if !replaced {
                            next = grants.recv().await;
                        }
                    }
                    Err(e) => {
                        eprintln!("voice    {e}");
                        shared.lock().expect("ui state").status = e.to_string();
                        next = grants.recv().await;
                    }
                }
            }
        });
    });
}

/// What a server that can't be reached looks like: the ring, the unreachable
/// card, and its rows forgotten. `gave_up` adds Gryt's toast.
fn show_down(st: &mut Shared, gave_up: bool) {
    st.link = if gave_up { gryt_core::server_ring::Link::Down } else { gryt_core::server_ring::Link::Reconnecting };
    if gave_up {
        // `showReconnectGaveUpToast`.
        let name = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
        let id = format!("conn-{}", st.host);
        let mut toast = toasts::line(&id, gryt_core::connection::gave_up(&name), toasts::Tone::Bad, now_ms());
        toast.until = now_ms() + gryt_core::connection::GAVE_UP_MS;
        toasts::push(st, toast);
        wake();
    }
    st.failed = true;
    st.blocked.clear();
    st.report_waiting.clear();
    if st.reports_loading {
        st.reports_loading = false;
        st.reports_error = Some(gryt_core::reports::LOST.to_string());
    }
    // Rows stay while it reconnects, as `HostFeed` keeps them; removing the server forgets them.
}

/// The session runs on its own thread with its own current-thread runtime and
/// talks to the window through the mutex, so GPUI's loop stays synchronous.
fn spawn_session(
    host: String,
    secure: bool,
    nickname: String,
    invite: Option<String>,
    key: Option<String>,
    shared: Arc<Mutex<Shared>>,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    voice_grants: Option<UnboundedSender<gryt_core::protocol::VoiceGrant>>,
    auto_voice: Option<String>,
    auto_tx: UnboundedSender<Command>,
) {
    let identity = match &key {
        Some(s) => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(s)
                .expect("--secret is base64url");
            Identity::from_secret(&bytes, SELF_ISSUER).expect("--secret is a P-256 scalar")
        }
        None => match seed_store::seed() {
            Ok(seed) => {
                let origin = pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).origin_key_id(&host);
                gryt_core::seed::local_identity(&seed, &gryt_core::seed::identity_scope_for(&host, origin.as_deref())).expect("a usable seed")
            }
            Err(e) => {
                shared.lock().expect("ui state").status = e;
                return;
            }
        },
    };
    println!("subject  {}  on {host}", identity.subject());
    // Without --secret this is a guest, and each server's key comes from the seed at its challenge.
    let seed = if key.is_none() { seed_store::seed().ok() } else { None };

    let nudge = std::sync::Arc::new(tokio::sync::Notify::new());
    {
        let mut st = shared.lock().expect("ui state");
        st.status = format!("connecting to {host}");
        st.host = host.clone();
        st.secure = secure;
        st.retry_now = Some(nudge.clone());
    }

    let secret = identity.secret_bytes();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        // `--secure` forces https; otherwise what answered before, or `ensureSchemeKnown`'s probe.
        let secure = secure || {
            use gryt_core::server_scheme as ss;
            let stored = local_store::get_item(ss::KEY);
            ss::remembered(stored.as_deref(), &host).unwrap_or_else(|| match rt.block_on(ss::probe(&host)) {
                Some(found) => {
                    local_store::set_item(ss::KEY, ss::remember(local_store::get_item(ss::KEY).as_deref(), &host, found));
                    found
                }
                None => false,
            })
        };
        shared.lock().expect("ui state").secure = secure;
        rt.block_on(async move {
            // MLS rides on this connection's runtime; its requests wait here across reconnects.
            let (mls_requests, mut mls_requests_rx) = tokio::sync::mpsc::unbounded_channel();
            let mls = seed.map(|seed| mls_desktop::start(seed, gryt_core::mls_driver::Wire::new(mls_requests), shared.clone(), auto_tx.clone()));
            if let Some((jobs, _)) = &mls {
                shared.lock().expect("ui state").mls = Some(jobs.clone());
            }
            // Tokens belong to one connection, so a reconnect is a fresh
            // session on the same key. socket.io's numbers in `useSockets`:
            // the wait doubles to 10s, and 15 misses in a row is giving up.
            let mut backoff = 1u64;
            let mut misses = 0u32;
            loop {
            if shared.lock().expect("ui state").closing {
                return;
            }
            let came_up = std::cell::Cell::new(false);
            let refused = std::cell::Cell::new(false);
            let rejoin = std::cell::Cell::new(false);
            let identity = Identity::from_secret(&secret, SELF_ISSUER).expect("our own key");
            let mut session = Session::new(identity, &nickname, &host).with_pins(pins_store::shared());
            if let Some(seed) = seed {
                session = session.with_seed(seed);
            }
            if let Some((key, certificate, sub)) = account::for_session() {
                session = session.with_account(key, certificate, sub).with_claim_link(guest_claim::signs_link(&host));
            }
            if let Some(code) = invite.clone() {
                session = session.with_invite(code);
            }
            guest_claim::offer(&mut shared.lock().expect("ui state"));
            let signed_out = gryt_core::signed_out::is_signed_out(SIGNED_OUT.lock().expect("signed-out record").as_deref(), &host);
            session = session.with_signed_out(signed_out);
            // Every connection is a new session, and Gryt sends both again on each one.
            let prefs = gryt_core::contact_prefs::resolve(&shared.lock().expect("ui state").contact_prefs, &host);
            let _ = session.apply(Command::SetContactPrefs(prefs));
            let _ = session.apply(Command::SetBackground(away::current()));
            {
                let mut st = shared.lock().expect("ui state");
                st.failed = false;
                st.failure = None;
                st.failure_message = None;
                st.latency_ms = None;
            }
            let shared = shared.clone();
            let voice_grants = voice_grants.clone();
            let auto_voice = auto_voice.clone();
            let auto_tx = auto_tx.clone();
            let channels = mls.as_ref().map(|(_, pushes)| transport::MlsChannels { requests: &mut mls_requests_rx, pushes: pushes.clone() });
            let jobs = mls.as_ref().map(|(jobs, _)| jobs.clone());
            let result =
                transport::run_with_mls(&host, secure, &mut session, &mut commands, channels, |s, event| {
                    if let Some(jobs) = &jobs {
                        mls_desktop::observe(jobs, s, &event);
                    }
                    let mut st = shared.lock().expect("ui state");
                    wake();
                    // `installContactGuard` wraps `onevent`, so an event that
                    // fails never reaches a listener: no notification, badge,
                    // unread mark or ring.
                    // True keeps the session running: the event is dropped,
                    // not the socket.
                    if !guard_lets_in(&mut st, &event) {
                        return true;
                    }
                    match event {
                        // `useServerPermissions` reads the latest details, so a role given or taken shows at once.
                        Event::InfoUpdated => {
                            if let Some(info) = s.info() {
                                st.role = info.role.clone();
                                st.permissions_known = info.permissions.is_some();
                                st.permissions = info.permissions.clone().unwrap_or_default();
                                st.catalogue = info.permission_catalogue.clone();
                                st.roles = info.roles.clone();
                                st.is_owner = info.is_owner;
                                st.plugins = gryt_core::server_plugins::announced(&info.plugins);
                                addons::announce(&st.host, &st.plugins);
                            }
                        }
                        Event::Ready => {
                            came_up.set(true);
                            avatar_change::joined(&st.host);
                            st.grace.reconnected();
                            st.link = gryt_core::server_ring::Link::Up;
                            // The grace timer can fire between the connect and Ready and leave the card up.
                            st.failed = false;
                            if let Some(info) = s.info() {
                                st.server = info.name.clone();
                            }
                            guest_claim::joined(&mut st, s);
                            // Said out loud: the dialog that asked closed long ago.
                            if std::mem::take(&mut st.awaiting_approval) {
                                let name = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
                                let mut toast = toasts::line(&format!("let-in-{}", st.host), gryt_core::add_server::let_in(&name), toasts::Tone::Good, now_ms());
                                toast.until = now_ms() + 8000;
                                toasts::push(&mut st, toast);
                            }
                            if let Some(info) = s.info() {
                                // The Messages column names any server, not
                                // just the one on screen.
                                dm_feeds::store()
                                    .set_name(&st.host.clone(), &info.name);
                                user_store_file::save_server(&st.host, &info.name);
                                // `useAllFriends` asks each socket as it
                                // comes up.
                                let _ = auto_tx.send(Command::ListFriends);
                                let _ = auto_tx.send(Command::ListRead);
                                let _ = auto_tx.send(Command::ListMentions);
                                let _ = auto_tx.send(Command::ListBlocks);
                                st.server_id = info.server_id.clone();
                                st.role = info.role.clone();
                                st.permissions_known = info.permissions.is_some();
                                // The form starts from what the handshake
                                // already said, so it is not blank before
                                // `server:settings` answers.
                                if st.overview.display_name.is_empty() {
                                    st.overview.display_name = info.name.clone();
                                    st.overview.description = info.description.clone();
                                    st.overview.discoverable = true;
                                    st.overview.spam_filter = true;
                                }
                                st.permissions =
                                    info.permissions.clone().unwrap_or_default();
                                st.catalogue = info.permission_catalogue.clone();
                                st.avatar_max_bytes = info.avatar_max_bytes;
                                st.upload_max_bytes = info.upload_max_bytes;
                                st.takes_video = info.video_profiles;
                                st.discord_bridge = info.discord_bridge;
                                (st.discord_offer, st.discord_live) = (info.discord_offer, info.discord_live);
                                st.plan_mode = info.plan_mode.clone();
                                st.plan_dates = gryt_core::plan_mode::Dates {
                                    read_only_at: info.plan_read_only_at.map(|v| v as i64),
                                    paused_at: info.plan_paused_at.map(|v| v as i64),
                                    deleted_at: info.plan_deleted_at.map(|v| v as i64),
                                };
                                st.version = info.version.clone();
                                st.roles = info.roles.clone();
                                st.plugins = gryt_core::server_plugins::announced(&info.plugins);
                                addons::announce(&st.host, &st.plugins);
                                st.sfu_hosts = s.sfu_hosts().to_vec();
                                st.is_owner = info.is_owner;
                            }
                            st.subject = s.subject().to_string();
                            st.me = s.server_user_id().unwrap_or_default();
                            st.hidden = hidden_dms::load(&st.host, &st.me);
                            // The contact guard admits a DM you opened by pairing your id with theirs.
                            st.contact.self_id = Some(st.me.clone()).filter(|m| !m.is_empty());
                            st.contact.host = st.host.clone();
                            st.file_access = s.file_access().clone();
                            st.token = s.access_token().unwrap_or_default().to_string();
                            discord_members::load(&st);
                            if let Some(ch) = &auto_voice {
                                // As `join_voice` does, so the window knows it's in the call.
                                st.in_voice = Some(ch.clone());
                                let _ = auto_tx.send(Command::JoinVoice(ch.clone()));
                            }
                            // `useDirectMessages` asks as soon as the
                            // socket is up. A server from before direct
                            // messages answers neither this nor `dm:opened`,
                            // so the list stays empty and nothing appears.
                            let _ = auto_tx.send(Command::ListDirectMessages);
                            st.status = "joined".into();
                        }
                        // `thread:created` and `thread:updated` are the same
                        // summary, and both land on whatever is open.
                        Event::Topics(list) => {
                            if st.open.as_deref() == Some(list.conversation_id.as_str())
                                || list.conversation_id.is_empty()
                            {
                                st.forum.topics = list.topics;
                                st.forum.loading = false;
                            }
                        }
                        // The list is asked for again rather than appended
                        // to, which is what `useForum` does on every create,
                        // update and delete.
                        Event::TopicCreated => {
                            st.forum.creating = false;
                            st.forum.composing = false;
                            st.forum.error = None;
                            st.forum.new_tags.clear();
                            if let Some(id) = st.open.clone() {
                                let _ = auto_tx.send(Command::FetchTopics { conversation_id: id });
                            }
                        }
                        Event::ForumError(said) => {
                            st.forum.creating = false;
                            st.forum.error = Some(said);
                        }
                        Event::ThreadSummary { kind, payload } => {
                            let open = st.open.clone().unwrap_or_default();
                            let s = &mut st.thread_summaries;
                            match kind {
                                "history" => s.on_channel_history(&payload),
                                "created" => s.on_created(&payload, &open),
                                "updated" => s.on_updated(&payload, &open),
                                _ => s.on_deleted(&payload, &open),
                            }
                            st.revision += 1;
                        }
                        Event::ThreadChanged(t) => {
                            if let Some(open) = st.thread.as_mut() {
                                // `thread:create` answers with the summary
                                // and nothing else, so the replies are asked
                                // for on the back of it.
                                if open.thread.thread_id.is_empty() {
                                    open.thread = t.clone();
                                    let _ = auto_tx.send(Command::FetchThread {
                                        conversation_id: t.conversation_id,
                                        thread_id: t.thread_id,
                                        limit: 50,
                                        before: None,
                                    });
                                } else if open.thread.thread_id == t.thread_id {
                                    open.thread = t;
                                }
                            }
                        }
                        Event::ThreadHistory(h) => {
                            let fresh = st
                                .thread
                                .as_ref()
                                .is_none_or(|o| o.thread.thread_id != h.thread.thread_id);
                            let open = st.thread.get_or_insert_with(Default::default);
                            open.thread = h.thread;
                            open.loading = false;
                            open.loading_older = false;
                            open.error = None;
                            open.has_older = h.has_more;
                            if h.before.is_some() && !fresh {
                                // A page goes in above what is there.
                                let mut older = h.items;
                                older.extend(open.replies.drain(..));
                                open.replies = older;
                            } else {
                                open.replies = h.items;
                                open.root = h.root;
                            }
                        }
                        Event::ThreadError(said) => {
                            if let Some(open) = st.thread.as_mut() {
                                open.loading = false;
                                open.loading_older = false;
                                open.error = Some(said);
                            }
                        }
                        Event::Scope(state) => {
                            // The reply names the item it is about: without
                            // this, opening one row and quickly opening
                            // another paints the first one's rules into the
                            // second.
                            let about = state
                                .channel_id
                                .clone()
                                .or_else(|| state.folder_id.clone());
                            let want = st.edit_item.as_ref().map(|item| {
                                item.channel_id.clone().unwrap_or_else(|| item.id.clone())
                            });
                            if let Some(mv) = st.folder_move.as_ref().filter(|m| !m.asking && about.as_deref() == Some(m.channel_id.as_str())) {
                                st.folder_move_action = Some(gryt_core::scope::folder_move_action(
                                    mv.from.as_deref(),
                                    Some(mv.folder_id.as_str()),
                                    Some((state.scope_id.as_deref(), Some(state.follows_folder))),
                                ));
                            }
                            if about.is_some() && about == want {
                                st.scope.choice = gryt_core::scope::choice_value(
                                    state.scope_id.as_deref(),
                                    state.is_template,
                                );
                                st.scope.rules = state.rules;
                                st.scope.templates = state
                                    .templates
                                    .into_iter()
                                    .map(|t| (t.id, t.name))
                                    .collect();
                                if !state.permissions.is_empty() {
                                    st.scope.permissions = state.permissions;
                                }
                                st.scope.folder = state.folder.map(|f| (f.id, f.name));
                                st.scope.follows_folder = state.follows_folder;
                                st.scope.loading = false;
                            }
                        }
                        Event::Sidebar(items) => {
                            st.sidebar = items;
                        }
                        Event::Channels(cs) => {
                            st.channels = cs
                                .into_iter()
                                .map(|c| ChannelRow {
                                    id: c.id,
                                    name: c.name,
                                    kind: c.kind,
                                    description: c.description.unwrap_or_default(),
                                    layout: c.layout,
                                    automated: c.automated,
                                    level: c.default_level,
                                    require_ptt: c.require_ptt,
                                    disable_rnnoise: c.disable_rnnoise,
                                    esports: c.esports,
                                    text_in_voice: c.text_in_voice,
                                    max_bitrate: c.max_bitrate,
                                    forum_tags: c.forum_tags,
                                    answers: gryt_core::permissions::ChannelAnswers {
                                        my_permissions: c.my_permissions,
                                        can_send: c.can_send,
                                        can_join: c.can_join,
                                    },
                                })
                                .collect();
                            // `selectChannel`: the open one while it exists, the
                            // first text channel when there's none or it went.
                            let next = {
                                use gryt_core::channel_selection::{select_channel, ChannelSelection, Selectable};
                                let current = ChannelSelection { host: Some(st.host.clone()), channel_id: st.open.clone() };
                                let list: Vec<Selectable> = st.channels.iter().map(|c| Selectable { id: &c.id, kind: &c.kind }).collect();
                                let saved = last_channels::get(&st.host);
                                select_channel(&current, Some(&st.host), Some(&list), saved.as_deref()).channel_id
                            };
                            if next != st.open {
                                let fetch = switch_open(&mut st, next.clone());
                                st.typing.clear();
                                st.loading_older = false;
                                st.exhausted = false;
                                st.revision += 1;
                                if let Some(id) = next {
                                    if fetch {
                                        let _ = auto_tx.send(Command::FetchHistory { conversation_id: id.clone(), limit: PAGE });
                                    }
                                    let _ = auto_tx.send(Command::FetchPins { conversation_id: id });
                                }
                            }
                        }
                        Event::DiscordPeople => discord_members::load(&st),
                        Event::PluginMessage { plugin_id, topic, data } => addons::deliver(&st.host, plugin_id, topic, data),
                        Event::Members(ms) => {
                            // One pass per member-list update, which is what
                            // `nameTagsFor`'s cache buys in the web client.
                            let taggable: Vec<gryt_core::name_tags::Taggable> = ms
                                .iter()
                                .map(|m| gryt_core::name_tags::Taggable {
                                    server_user_id: m.server_user_id.clone(),
                                    nickname: m.nickname.clone(),
                                    joined_ms: m.joined_ms(),
                                })
                                .collect();
                            let tags = gryt_core::name_tags::name_tags(&taggable);
                            st.members = ms
                                .into_iter()
                                .map(|m| Row {
                                    joined_ms: m.joined_ms(),
                                    profile: gryt_core::card_generated::card_profile_for(
                                        &serde_json::json!({ "cardStyle": m.card_style, "bio": m.bio, "pronouns": m.pronouns, "statusLine": m.status_line }),
                                        &m.nickname,
                                    ),
                                    fingerprint: m.identity_fingerprint.clone(),
                                    renames: (m.nickname_change_count, m.nickname_changed_at.clone()),
                                    tag: tags.get(&m.server_user_id).cloned(),
                                    id: m.server_user_id,
                                    name: m.nickname,
                                    roles: m.roles.unwrap_or_else(|| vec![m.role.clone()]),
                                    role: m.role,
                                    presence: m.status,
                                    level: 0.0,
                                    target: 0.0,
                                    avatar: m.avatar_file_id,
                                    avatar_video: m.avatar_video,
                                    worn: m.avatar_worn,
                                    banner: m.banner_file_id.map(|id| (id, m.banner_video)),
                                    activity: m.activity,
                                    game: m.rich_activity,
                                    tier: m.identity_tier.unwrap_or_default(),
                                })
                                .collect();
                            avatar_change::on_members(&st, &auto_tx);
                        }
                        // `onEmojisUpdated`: the list moved for somebody, so
                        // drop what is held and let the next frame ask again.
                        Event::EmojiQueue(q) => {
                            st.emoji_jobs = q
                                .jobs
                                .into_iter()
                                .filter(|j| j.status == "queued" || j.status == "processing")
                                .collect();
                        }
                        Event::EmojisUpdated => {
                            // `st` is already held here, so this reads it
                            // rather than locking again.
                            custom_emoji::cache().refresh(&st.http_base());
                        }
                        Event::PollUpdated(u) => {
                            // The server sends the poll rather than the whole
                            // message, so this patches the row it is about.
                            let hit = match message_lists(&mut st).flat_map(|l| l.iter_mut()).find(|m| m.message_id == u.message_id) {
                                Some(m) => {
                                    m.poll = Some(u.poll);
                                    true
                                }
                                None => false,
                            };
                            if hit {
                                st.revision += 1;
                            }
                        }
                        Event::Pins(ps) => {
                            if st.open.as_deref() == Some(ps.conversation_id.as_str()) {
                                st.pins = ps.items;
                            } else if st.dm_open.as_deref()
                                == Some(ps.conversation_id.as_str())
                            {
                                st.dm_message_pins = ps.items;
                            }
                        }
                        Event::Pinned(ps) => {
                            // The server sends the state rather than the whole
                            // message, so this patches the row it is about.
                            let hit = match message_lists(&mut st).flat_map(|l| l.iter_mut()).find(|m| m.message_id == ps.message_id) {
                                Some(m) => {
                                    m.pinned_at = ps.pinned_at.clone().map(Into::into);
                                    true
                                }
                                None => false,
                            };
                            if hit {
                                st.revision += 1;
                            }
                            if st.panel == Panel::Pins {
                                if let Some(conversation_id) = st.open.clone() {
                                    let _ =
                                        auto_tx.send(Command::FetchPins { conversation_id });
                                }
                            }
                        }
                        Event::SearchResults(r) => {
                            search_panel::results(&mut st, r);
                        }
                        Event::History(ms, of) => {
                            st.revision += 1;
                            // `handleHistoryPayload`: merged into what's shown, and a page
                            // for a channel no longer open into its cached copy.
                            let open = st.open.clone();
                            let (page, elsewhere): (Vec<Message>, Vec<Message>) =
                                ms.into_iter().partition(|m| open.as_deref() == Some(m.conversation_id.as_str()));
                            if of.around.is_some() || of.after.is_some() {
                                window_page(&mut st, &page, &of);
                            } else if of.before.is_none() && st.present.is_some() {
                                // The newest page belongs to the channel's run, below the window's gap.
                                let st = &mut *st;
                                let (run, _) = st.present.as_mut().expect("window open");
                                *run = gryt_core::message_merge::merge_messages(run, &page, &st.deleted_ids, &|_| false);
                            } else {
                                // A server without `around` answers it with the newest page, so the jump pages back instead.
                                if of.before.is_none() {
                                    st.opening_at = None;
                                }
                                st.exhausted = !of.has_more.unwrap_or(page.len() >= PAGE as usize);
                                st.loading_older = false;
                                st.messages = gryt_core::message_merge::merge_messages(&st.messages, &page, &st.deleted_ids, &|_| false);
                            }
                            let mut by_channel: std::collections::HashMap<String, Vec<Message>> = Default::default();
                            for m in elsewhere {
                                by_channel.entry(m.conversation_id.clone()).or_default().push(m);
                            }
                            for (id, page) in by_channel {
                                let held = st.cache.remove(&id).unwrap_or_default();
                                let merged = gryt_core::message_merge::merge_messages(&held, &page, &st.deleted_ids, &|_| false);
                                st.cache.insert(id, merged);
                            }
                        }
                        Event::Message(m) => {
                            st.revision += 1;
                            // `shouldNotifyForMessage`, which the badge and the desktop notification will ask too.
                            let notify = {
                                let id = m.conversation_id.clone();
                                let level = crate::notify_prefs::prefs().conversation_level(&st.host, &id, Some(&crate::notify_prefs::placement(&st, &id)));
                                let roles: Vec<String> = (!st.role.is_empty()).then(|| st.role.clone()).into_iter().collect();
                                let mentions_me = gryt_core::mentions::mentions_viewer(
                                    m.body(),
                                    m.text_fallback,
                                    m.sender_id.as_deref(),
                                    Some(st.me.as_str()),
                                    Some((crate::notify_prefs::suppress_everyone(&st.host), roles.as_slice())),
                                );
                                gryt_core::notification_prefs::should_notify(level, &gryt_core::notification_prefs::Arrival {
                                    sender: m.sender_id.as_deref(),
                                    me: (!st.me.is_empty()).then_some(st.me.as_str()),
                                    in_thread: m.thread_id.as_deref().is_some_and(|t| !t.is_empty()),
                                    viewing_this_server: shown_host() == st.host,
                                    window_focused: crate::away::focused(),
                                    mentions_me,
                                })
                            };
                            // An MLS message notifies once it's decrypted, from `mls_desktop`.
                            if notify && m.mls_placeholder.is_none() {
                                sounds::message_arrived();
                                let channel = |id: &str, _: Option<&str>| st.channels.iter().find(|c| c.id == id).map(|c| c.name.clone());
                                let plain = gryt_core::mentions::plain_text(m.body(), &channel);
                                let attachments = m.attachments.as_ref().map_or(0, Vec::len);
                                let is_channel = st.channels.iter().any(|c| c.id == m.conversation_id);
                                os_notify::arrived(os_notify::Note {
                                    title: m.sender_nickname.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "New message".into()),
                                    body: gryt_core::notification_prefs::notification_body(&plain, attachments),
                                    to: is_channel.then(|| (st.host.clone(), m.conversation_id.clone())),
                                    face: m.sender_id.as_deref().and_then(|id| {
                                        let name = m.sender_nickname.as_deref().unwrap_or_default();
                                        gryt_core::owl_avatar::face(st.avatar_url(id), name, st.worn_of(id))
                                    }),
                                });
                            }
                            // `useCallBubbles` listens to the same `chat:new`
                            // as the stream does, filtered to the channel the
                            // call is in.
                            if let Some(call) = st.in_voice.clone() {
                                let plain = gryt_core::mentions::plain_text(
                                    m.body(),
                                    &|_, _| None,
                                );
                                let said = gryt_core::call_bubbles::Said {
                                    message_id: &m.message_id,
                                    conversation_id: &m.conversation_id,
                                    sender_id: m.sender_id.as_deref().unwrap_or(""),
                                    nickname: m.sender_nickname.as_deref(),
                                    thread_id: m.thread_id.as_deref(),
                                    reply_to: m.reply_to.as_deref(),
                                    text: &plain,
                                    raw: m.body(),
                                    text_fallback: false,
                                };
                                st.call_bubbles.said(&said, &call, now_ms());
                            }
                            // A reply in a thread belongs to the panel, not
                            // to the channel's stream. Drawn in both is what
                            // the web client filters out in `ChatView`.
                            let in_thread = m.thread_id.clone().filter(|id| !id.is_empty());
                            if let Some(thread_id) = in_thread {
                                if let Some(open) = st.thread.as_mut() {
                                    if open.thread.thread_id == thread_id {
                                        open.replies.push(m);
                                    }
                                }
                            } else if st.open.as_deref() == Some(m.conversation_id.as_str()) && st.present.is_some() {
                                let st = &mut *st;
                                let (run, _) = st.present.as_mut().expect("window open");
                                *run = gryt_core::message_merge::merge_messages(run, std::slice::from_ref(&m), &st.deleted_ids, &|_| false);
                            } else if st.open.as_deref() == Some(m.conversation_id.as_str()) {
                                let before = st.messages.len();
                                st.messages = gryt_core::message_merge::merge_messages(&st.messages, &[m], &st.deleted_ids, &|_| false);
                                if st.messages.len() > before {
                                    st.appended += 1;
                                }
                            } else {
                                st.first_unread
                                    .entry(m.conversation_id.clone())
                                    .or_insert(m.message_id.clone());
                                *st.unread.entry(m.conversation_id.clone()).or_insert(0) += 1;
                                // `handleNewMessage` caches it whether or not the channel is open.
                                let held = st.cache.remove(&m.conversation_id).unwrap_or_default();
                                let merged = gryt_core::message_merge::merge_messages(&held, std::slice::from_ref(&m), &st.deleted_ids, &|_| false);
                                st.cache.insert(m.conversation_id.clone(), merged);
                            }
                        }
                        // A refusal after the handshake is a report: a
                        // contact preference turning down one DM, or a
                        // message the server would not take. Only a session
                        // that actually gave up marks the server unreachable.
                        Event::Refused(why, refusal) => {
                            // `socket.once("server:error")` there: any refusal
                            // ends a replace that was out, whatever it was for.
                            st.replace_since = None;
                            if st.reports_loading {
                                st.reports_loading = false;
                                st.reports_error = Some(
                                    refusal
                                        .message
                                        .clone()
                                        .unwrap_or_else(|| gryt_core::reports::LOAD_FAILED.to_string()),
                                );
                            }
                            st.status = format!("refused: {why}");
                            if st.overview.saves.refused(refusal.error.as_deref()) {
                                st.overview.saving = false;
                                let _ = auto_tx.send(Command::GetServerSettings);
                            }
                            // The waiting state already says it; the rail is greyed.
                            if st.awaiting_approval && refusal.error.as_deref() == Some("approval_pending") {
                                // Reachable and answering, so no ring.
                                st.link = gryt_core::server_ring::Link::Up;
                                return true;
                            }
                            let fatal = s.state() == gryt_core::session::State::Failed;
                            if fatal {
                                st.failed = true;
                                st.failure = refusal.error.clone().or(refusal.code.clone());
                                st.failure_message = refusal.message.clone();
                            } else {
                                toasts::push(
                                    &mut st,
                                    toasts::line(
                                        "refused",
                                        refusal
                                            .message
                                            .clone()
                                            .unwrap_or_else(|| why.clone()),
                                        toasts::Tone::Bad,
                                        now_ms(),
                                    ),
                                );
                            }
                        }
                        Event::Edited(m) => {
                            st.revision += 1;
                            if let Some(slot) = message_lists(&mut st).flat_map(|l| l.iter_mut()).find(|old| old.message_id == m.message_id) {
                                *slot = m;
                            }
                        }
                        Event::AttachmentsSettled(a) => {
                            st.revision += 1;
                            let list = if st.open.as_deref() == Some(a.conversation_id.as_str()) {
                                Some(&mut st.messages)
                            } else {
                                st.cache.get_mut(&a.conversation_id)
                            };
                            for m in list.into_iter().flat_map(|l| l.iter_mut()).filter(|m| m.message_id == a.message_id) {
                                m.enriched_attachments = Some(a.enriched_attachments.clone());
                            }
                        }
                        Event::TokenError { message, terminal } => {
                            let host = st.host.clone();
                            let text = message.unwrap_or_else(|| {
                                if terminal {
                                    format!("Signed out of {host}.")
                                } else {
                                    format!("Couldn't sign you in to {host}. Try joining it again.")
                                }
                            });
                            toasts::push(&mut st, toasts::line("token", text, toasts::Tone::Bad, now_ms()));
                            st.token = s.access_token().unwrap_or_default().to_string();
                        }
                        Event::TokenRefreshed => {
                            println!("token    refreshed on {}", st.host);
                            st.token = s.access_token().unwrap_or_default().to_string();
                            st.file_access = s.file_access().clone();
                        }
                        Event::Revoked { message, outcome } => {
                            use gryt_core::session::Revocation;
                            st.token = s.access_token().unwrap_or_default().to_string();
                            let host = st.host.clone();
                            match outcome {
                                // Once: five toasts about a replaced session is worse than none.
                                Revocation::Retrying { retry } => {
                                    if let Some(m) = message.filter(|_| retry == 1) {
                                        toasts::push(&mut st, toasts::line("revoked", m, toasts::Tone::Bad, now_ms()));
                                    }
                                }
                                Revocation::Ended => {
                                    let now = gryt_core::js::iso_string(now_ms());
                                    signed_out_store(|stored| gryt_core::signed_out::mark_signed_out(stored, &host, &now));
                                    let text = message.unwrap_or_else(|| format!("Your session on {host} was ended."));
                                    toasts::push(&mut st, toasts::line("session-ended", text, toasts::Tone::Bad, now_ms()));
                                    st.failed = true;
                                    st.failure = Some("session_ended".into());
                                    st.failure_message = Some("Sign in again to reconnect to this server.".into());
                                }
                                Revocation::GaveUp => {
                                    let text = format!("Stopped reconnecting to {host}. It keeps ending your session.");
                                    toasts::push(&mut st, toasts::line("session-ended", text.clone(), toasts::Tone::Bad, now_ms()));
                                    st.failed = true;
                                    st.failure = Some("revocation_loop".into());
                                    st.failure_message = Some(text);
                                }
                            }
                        }
                        // `console.error` there, and nothing on screen.
                        Event::WrongHost { claimed } => {
                            println!("verify   refusing to sign for {}: challenge claims to be {:?}", st.host, claimed.as_deref().unwrap_or("undefined"));
                        }
                        Event::SignedOutHere => {
                            st.failed = true;
                            st.failure = Some("session_ended".into());
                            st.failure_message = Some("You signed this device out. Sign in again to use this server here.".into());
                        }
                        Event::TokenInvalid => {
                            st.token = s.access_token().unwrap_or_default().to_string();
                            let text = format!("You were signed out of {}. Reloading to sign you back in\u{2026}", st.host);
                            toasts::push(&mut st, toasts::line("token-invalid", text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::MergeUser { from, to } => {
                            st.revision += 1;
                            for list in message_lists(&mut st) {
                                gryt_core::sender_merge::merge_senders(list, &from, &to);
                            }
                            if let Some(open) = st.thread.as_mut() {
                                if let Some(root) = open.root.as_ref().and_then(|r| gryt_core::sender_merge::merge_sender(r, &from, &to)) {
                                    open.root = Some(root);
                                }
                                gryt_core::sender_merge::merge_senders(&mut open.replies, &from, &to);
                            }
                        }
                        Event::PurgeUser { gone } => {
                            st.revision += 1;
                            for list in message_lists(&mut st) {
                                gryt_core::sender_merge::purge_user(list, &gone);
                            }
                        }
                        Event::Deleted(d) => {
                            st.revision += 1;
                            st.deleted_ids.insert(d.message_id.clone());
                            for list in message_lists(&mut st) {
                                list.retain(|m| m.message_id != d.message_id);
                            }
                            st.pins.retain(|m| m.message_id != d.message_id);
                        }
                        Event::DirectMessages { conversations, allow_dms } => {
                            let host = st.host.clone();
                            dm_feeds::store().set_host(&host, conversations);
                            // `pendingFiltered`: the row the strip admitted,
                            // opened now that the list it was missing from
                            // has been asked for again.
                            if let Some((h, id)) = st.pending_filtered.clone()
                                && h == host
                                && dm_feeds::store().for_host(&host).iter().any(|c| {
                                    c.conversation_id == id
                                })
                            {
                                st.pending_filtered = None;
                                st.dm_open = Some(id.clone());
                                st.unread.remove(&id);
                            }
                            settle_new_message(&mut st);
                            // An older server never says, and is heard from
                            // when it refuses one.
                            if let Some(allow) = allow_dms {
                                dm_feeds::store().set_dms_off(&host, !allow);
                            }
                        }
                        Event::DirectOpened(c) => {
                            // Replaces the one with this id, or goes on the
                            // end: the directory sorts it either way.
                            let host = st.host.clone();
                            let mut held = dm_feeds::store().for_host(&host);
                            match held
                                .iter()
                                .position(|h| h.conversation_id == c.conversation_id)
                            {
                                Some(at) => held[at] = *c,
                                None => held.push(*c),
                            }
                            dm_feeds::store().set_host(&host, held);
                            settle_new_message(&mut st);
                        }
                        Event::ServerSettings(s) => {
                            use gryt_core::server_overview as so;
                            let toast = st.overview.saves.answered(&s);
                            let o = &mut st.overview;
                            o.profanity = s.profanity;
                            o.censor = s.censor;
                            o.system_channel = s.system_channel.clone();
                            o.lan_open = s.lan_open;
                            o.join = s.join;
                            o.discoverable = s.discoverable;
                            o.spam_filter = s.spam_filter;
                            o.sensitivity = s.sensitivity;
                            o.video_profiles = s.video_profiles;
                            o.external_emojis = s.external_emojis;
                            o.media = s.media;
                            o.has_icon = s.has_icon;
                            if s.message_count.is_some() {
                                o.message_count = s.message_count;
                            }
                            if !toast {
                                o.display_name = s.display_name.clone();
                                o.description = s.description.clone();
                                o.avatar_max_mb = so::bytes_to_mb(s.avatar_max_bytes);
                                o.upload_max_mb = so::bytes_to_mb(s.upload_max_bytes);
                                o.emoji_max_mb = so::bytes_to_mb(s.emoji_max_bytes);
                                o.filled += 1;
                            }
                            o.saving = o.saves.saving();
                            if toast {
                                toasts::push(&mut st, toasts::line("overview-saved", so::SAVED, toasts::Tone::Good, now_ms()));
                            }
                        }
                        Event::StorageOverview(o) => st.storage = Some(*o),
                        Event::StoragePurged(p) => {
                            if storage_tab::purged(&mut st, p) {
                                let _ = auto_tx.send(Command::StorageOverview);
                            }
                        }
                        Event::StorageError(why) => storage_tab::refused(&mut st, why),
                        Event::StorageFiles(p) => storage_files::page(&mut st, *p),
                        Event::StorageDeleted(d) => {
                            if let Some(again) = storage_files::deleted(&mut st, d) {
                                let _ = auto_tx.send(Command::StorageFiles(again));
                            }
                        }
                        // `ServerRolesTab` toasts it, so only while that tab is open.
                        Event::MemberRoleUpdated(one) => {
                            let held = one.held();
                            if st.server_settings_open && server_settings::shown(&st) == Some("roles") {
                                let names: Vec<String> = held
                                    .iter()
                                    .map(|r| st.roles.iter().find(|d| &d.id == r).map(|d| d.name.clone()).unwrap_or_else(|| r.clone()))
                                    .collect();
                                let line = toasts::line("member-role", gryt_core::server_roles::updated(&names), toasts::Tone::Good, now_ms());
                                toasts::push(&mut st, line);
                            }
                            st.member_roles.insert(one.server_user_id.clone(), held);
                        }
                        Event::MemberRoles(list) => {
                            // A whole list replaces; one member patches.
                            if list.len() == 1 {
                                let one = &list[0];
                                st.member_roles
                                    .insert(one.server_user_id.clone(), one.held());
                            } else {
                                st.member_roles = list
                                    .iter()
                                    .map(|r| (r.server_user_id.clone(), r.held()))
                                    .collect();
                            }
                        }
                        Event::Clients(clients) => {
                            st.clients = clients;
                        }
                        // `useHeldVoicePresence`. The port can't see anyone else's stream, so only your own
                        // presence is held; somebody else's drops the moment their new socket leaves it out.
                        Event::Roster(roster) => {
                            let (me, in_voice) = (st.me.clone(), st.in_voice.is_some());
                            let live = |c: &serde_json::Value| in_voice && c.get("serverUserId").and_then(serde_json::Value::as_str) == Some(me.as_str());
                            let (shown, held) = gryt_core::held_presence::hold_voice_presence(&roster, &st.held_voice, &live);
                            st.roster = shown;
                            st.held_voice = held;
                        }
                        // For `call_members`, which only a DM call uses, and the port has none.
                        Event::CallMembers { .. } => {}
                        Event::Framing { client_id, x, y } => {
                            let user = st.roster.iter().find(|(id, _)| *id == client_id).and_then(|(_, c)| c.get("serverUserId")?.as_str().map(str::to_string));
                            if let Some(user) = user {
                                st.framing.insert(user, (x, y));
                            }
                        }
                        Event::OwnClient(me) => {
                            st.server_muted = me.is_server_muted;
                            let host = st.host.clone();
                            st.text_mutes.note_server_mute(&host, me.is_server_muted);
                            st.server_deafened = me.is_server_deafened;
                        }
                        Event::ServerMuted { muted, until, reason } => {
                            st.server_muted = muted;
                            let host = st.host.clone();
                            st.text_mutes.set(&host, muted.then_some(gryt_core::text_mute::TextMute { until }));
                            redraw_at(st.text_mutes.next_lift(now_ms() as f64));
                            let at = until.map(|u| mute_lifts_at(u as i64, now_ms()));
                            let text = gryt_core::text_mute::muted_toast(muted, reason.as_deref(), at.as_deref());
                            toasts::push(&mut st, toasts::line("server-muted", text, toasts::Tone::Plain, now_ms()));
                        }
                        Event::ServerDeafened(deafened) => {
                            st.server_deafened = deafened;
                            let text = gryt_core::text_mute::deafened_toast(deafened);
                            toasts::push(&mut st, toasts::line("server-deafened", text, toasts::Tone::Plain, now_ms()));
                        }
                        Event::ChatError(error) => {
                            let now = now_ms();
                            let active = st.open.is_some();
                            let out = gryt_core::chat_error::handle_chat_error(&error, active, &mut st.recent_toasts, now as f64);
                            if let Some(until) = out.muted {
                                let host = st.host.clone();
                                let until = until.and_then(|u| gryt_core::text_mute::parse_mute_expiry(&serde_json::Value::String(u)));
                                st.text_mutes.set(&host, Some(gryt_core::text_mute::TextMute { until }));
                                redraw_at(st.text_mutes.next_lift(now as f64));
                            }
                            // `rateLimitedUntilMs`: no history fetch for this channel until it passes.
                            if let (Some(until), Some(open)) = (out.rate_limited_until, st.open.clone()) {
                                st.cache_meta.entry(open).or_default().rate_limited_until_ms = Some(until);
                            }
                            if let Some(seconds) = out.countdown {
                                let until = now + (seconds * 1000.0) as i64;
                                st.rate_limited_until = Some(until);
                                // A redraw each second, as the countdown's interval ticks.
                                std::thread::spawn(move || {
                                    while now_ms() < until {
                                        std::thread::sleep(std::time::Duration::from_millis(((until - now_ms()) % 1000).max(1) as u64));
                                        wake();
                                    }
                                });
                            }
                            if let Some(t) = out.toast {
                                let id = t.id.unwrap_or_else(|| format!("rate-limit:{}", t.text));
                                toasts::push(&mut st, toasts::line(&id, t.text, toasts::Tone::Bad, now));
                            }
                        }
                        Event::ModerationDone(text) => {
                            toasts::push(&mut st, toasts::line("moderation", text, toasts::Tone::Good, now_ms()));
                        }
                        Event::UserReplaced { target, owner_updated } => {
                            st.replace_since = None;
                            st.replace_target.clear();
                            st.replace_new.clear();
                            toasts::push(
                                &mut st,
                                toasts::line(
                                    "replace",
                                    gryt_core::user_replace::success_toast(&target, owner_updated),
                                    toasts::Tone::Good,
                                    now_ms(),
                                ),
                            );
                        }
                        Event::Invites(list) => {
                            st.invites = list;
                        }
                        Event::InviteCreated(invite) => {
                            gryt_core::invites::add_created(&mut st.invites, invite);
                            toasts::push(
                                &mut st,
                                toasts::line(
                                    "invites",
                                    gryt_core::invites::CREATED,
                                    toasts::Tone::Good,
                                    now_ms(),
                                ),
                            );
                        }
                        Event::InviteRevoked { code, revoked } => {
                            gryt_core::invites::mark_revoked(&mut st.invites, &code, revoked);
                            // The roles tab's row says whether the door is still open.
                            for invite in st.member_invites.iter_mut().flat_map(|m| m.values_mut()).filter(|i| i.code == code) {
                                invite.revoked = Some(true);
                            }
                        }
                        Event::MemberInvites(members) => st.member_invites = Some(members.into_iter().collect()),
                        Event::Reports { reports, user_reports } => {
                            st.reports = reports;
                            st.user_reports = user_reports;
                            st.reports_loading = false;
                            st.reports_error = None;
                        }
                        Event::ReportResolved { message_id, action, deleted_count } => {
                            let unverified = st
                                .reports
                                .iter()
                                .find(|r| r.message_id == message_id)
                                .is_some_and(|r| r.unverified);
                            gryt_core::reports::apply_resolved(&mut st.reports, &message_id, action);
                            if let Some(text) = gryt_core::reports::resolved_toast(action, unverified, deleted_count) {
                                toasts::push(&mut st, toasts::line("reports", text, toasts::Tone::Good, now_ms()));
                            }
                            st.report_confirm = None;
                        }
                        Event::Blocks(list) => st.blocked = list,
                        Event::VersionStatus(status) => st.version_status = Some(status),
                        Event::ReadList { counts, marked } => {
                            gryt_core::unread::set_server_unread(&mut st.unread, &counts, &marked);
                            if let Some(open) = st.open.clone() {
                                st.unread.remove(&open);
                            }
                        }
                        Event::MentionCounts(counts, rows) => {
                            let counts = gryt_core::unread::mention_counts(&counts, &rows, notify_prefs::suppress_everyone(&st.host));
                            gryt_core::unread::set_mentions(&mut st.mentions, &counts);
                            seen_open(&mut st, &auto_tx);
                        }
                        Event::MentionNew(id, kind) => {
                            if !gryt_core::unread::suppressed(kind.as_deref(), notify_prefs::suppress_everyone(&st.host)) {
                                gryt_core::unread::add_mention(&mut st.mentions, &id);
                                seen_open(&mut st, &auto_tx);
                            }
                        }
                        Event::ServerNotice(payload) => {
                            let host = st.host.clone();
                            st.server_notices.set(&host, &payload);
                        }
                        Event::Reachable(ids) => {
                            if st.new_message_open {
                                st.reachable = Some(ids.into_iter().collect());
                            }
                        }
                        // `setServerJoinPolicy`: what "Copy invite link" is offered on.
                        Event::JoinPolicy(policy) => st.overview.join = gryt_core::server_overview::JoinPolicy::parse(&policy),
                        Event::UserReportSubmitted(id) => {
                            if st.report_waiting.settle(&id) {
                                let line = toasts::line("report-user", gryt_core::report_user::SENT, toasts::Tone::Good, now_ms());
                                toasts::push(&mut st, line);
                            }
                        }
                        Event::UserReportAlready(id) => {
                            if st.report_waiting.settle(&id) {
                                let line = toasts::line("report-user", gryt_core::report_user::ALREADY, toasts::Tone::Plain, now_ms());
                                toasts::push(&mut st, line);
                            }
                        }
                        // `onReportSubmitted` and `onAlreadyReported` in `useChat`.
                        Event::MessageReported { new, .. } => {
                            let (text, tone) = if new {
                                ("Report submitted", toasts::Tone::Good)
                            } else {
                                ("You\u{2019}ve already reported this message", toasts::Tone::Plain)
                            };
                            let line = toasts::line("report-message", text, tone, now_ms());
                            toasts::push(&mut st, line);
                        }
                        Event::UserReportResolved { reported, action } => {
                            st.user_reports.retain(|r| r.reported_server_user_id != reported);
                            if let Some(a) = action {
                                toasts::push(&mut st, toasts::line("reports", a.toast(), toasts::Tone::Good, now_ms()));
                            }
                            st.user_report_confirm = None;
                        }
                        Event::RoleSaved => {
                            st.role_saves = st.role_saves.saturating_sub(1);
                            // The server answers with the saved role, and two
                            // people can have this open, so ask for the list.
                            if st.role_saves == 0 {
                                let _ = auto_tx.send(Command::ListRoleDefinitions);
                            }
                        }
                        Event::RoleDefinitions { roles: defs, listed, permissions, defaults, identity_tiers } => {
                            if !listed.is_empty() {
                                st.roles = listed;
                            }
                            st.role_defaults = defaults;
                            st.identity_tiers = identity_tiers;
                            // The auto-grant fields start from what the server holds.
                            st.role_auto = defs
                                .iter()
                                .map(|d| {
                                    (
                                        d.id.clone(),
                                        (
                                            gryt_core::role_settings::count_text(d.auto_grant_after_days),
                                            gryt_core::role_settings::count_text(d.auto_grant_after_messages),
                                        ),
                                    )
                                })
                                .collect();
                            if !permissions.is_empty() {
                                st.role_catalogue = permissions;
                            }
                            // Not while a save is out: this list doesn't know
                            // about it, and would untick it.
                            if st.role_saves == 0 {
                                st.role_drafts = defs
                                    .iter()
                                    .map(|d| (d.id.clone(), d.permissions.clone()))
                                    .collect();
                            }
                            if st.grid_pair.is_none() {
                                let roles: Vec<gryt_core::role_grid::GridRole> = defs
                                    .iter()
                                    .map(|d| gryt_core::role_grid::GridRole {
                                        id: d.id.clone(),
                                        name: d.name.clone(),
                                        color: d.color.clone(),
                                        rank: d.rank,
                                        permissions: d.permissions.clone(),
                                    })
                                    .collect();
                                st.grid_pair = gryt_core::role_grid::default_pair(
                                    &roles,
                                    &[gryt_core::role_order::OWNER_ROLE],
                                );
                            }
                            st.role_defs = defs.clone();
                            st.invite_roles = gryt_core::invites::grantable(&defs);
                            st.tpl_roles = defs
                                .iter()
                                .map(|d| scope_picker::Role {
                                    id: d.id.clone(),
                                    name: d.name.clone(),
                                    rank: d.rank,
                                    permissions: d.permissions.clone(),
                                })
                                .collect();
                        }
                        Event::PermissionTemplates { permissions, templates } => {
                            use gryt_core::templates::{reconcile, Reconcile};
                            if !permissions.is_empty() {
                                st.tpl_permissions = permissions;
                            }
                            st.tpl_saving = false;
                            match reconcile(st.tpl_selected.as_deref(), &templates) {
                                Reconcile::Replace { name, rules } => {
                                    st.tpl_name = name;
                                    st.tpl_rules = rules;
                                }
                                Reconcile::Deselect => st.tpl_selected = None,
                                Reconcile::KeepNew | Reconcile::Nothing => {}
                            }
                            st.tpl_list = templates;
                        }
                        Event::Bots { bots, policy } => {
                            // Seeded once per registration: a refresh
                            // must not put back what was unticked.
                            for bot in &bots {
                                if let Some(seeded) = gryt_core::bots::seed(
                                    st.bot_ticked.get(&bot.registration_id),
                                    gryt_core::bots::Status::parse(&bot.status),
                                    &bot.requested,
                                    &bot.more,
                                ) {
                                    st.bot_ticked
                                        .insert(bot.registration_id.clone(), seeded);
                                }
                            }
                            st.bots = Some(bots);
                            st.bot_policy = policy;
                            st.bots_busy = false;
                        }
                        Event::BotRegistered { nickname, claim_token } => {
                            st.bot_token = Some((nickname, claim_token));
                        }
                        Event::Bans(bans) => {
                            st.bans = bans;
                            st.bans_loaded = true;
                        }
                        Event::Unbanned => {
                            toasts::push(&mut st, toasts::line("moderation", "Unbanned.", toasts::Tone::Good, now_ms()));
                            // Answered on its own rather than with a
                            // fresh list, so ask for one.
                            let _ = auto_tx.send(Command::ListBans);
                        }
                        Event::Audit(items) => {
                            st.audit = items;
                        }
                        Event::JoinRequests(requests) => {
                            st.join_requests = requests;
                            st.join_requests_loaded = true;
                            st.deciding = None;
                        }
                        Event::JoinRequestDecided { decision, .. } => {
                            toasts::push(
                                &mut st,
                                toasts::line(
                                    "join-decided",
                                    decision.toast(),
                                    toasts::Tone::Good,
                                    now_ms(),
                                ),
                            );
                            // Two moderators can be in the same queue,
                            // so ask again rather than dropping the row.
                            let _ = auto_tx.send(Command::ListJoinRequests);
                        }
                        Event::Friends(list) => {
                            // Reconciled into the book rather than taken as
                            // it is: the server's word adds nobody this
                            // device did not say yes to (GRYT-1471).
                            let host = st.host.clone();
                            friends::store().reconcile(&host, list, now_ms());
                            // The contact guard's friend gate reads the book,
                            // so a new friend loosens `friends` at once.
                            st.contact.friends.ids =
                                friends::store().ids_on(&host).into_iter().collect();
                        }
                        Event::FriendRequest(p) => {
                            // Held back where a message from them would be.
                            let prefs = gryt_core::contact_prefs::resolve(
                                &st.contact_prefs,
                                &st.host.clone(),
                            );
                            if gryt_core::friend_list::request_allowed(&prefs)
                                && friends::store().first_notice(&st.host.clone(), &p.server_user_id)
                            {
                                let who = p
                                    .nickname
                                    .clone()
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or_else(|| gryt_core::friend_button::SOMEBODY.to_string());
                                let until = now_ms() + gryt_core::friend_button::TOAST_MS;
                                let where_ = st.host.clone();
                                let server =
                                    dm_feeds::store().name(&where_);
                                toasts::push(
                                    &mut st,
                                    toasts::Toast {
                                        id: format!("friend:{}:{}", where_, p.server_user_id),
                                        text: gryt_core::friend_button::toast_line(
                                            &who, &server,
                                        ),
                                        action: Some((
                                            gryt_core::friend_button::SEE_WHO
                                                .to_string(),
                                            toasts::Action::OpenFriendRequest {
                                                host: where_,
                                                server_user_id: p
                                                    .server_user_id
                                                    .clone(),
                                            },
                                        )),
                                        until,
                                        tone: toasts::Tone::Plain,
                                        stacked: false,
                                        close: false,
                                        second: None,
                                    },
                                );
                            }
                        }
                        Event::DirectLeft(id) => {
                            let host = st.host.clone();
                            let held: Vec<gryt_core::dm::Conversation> = dm_feeds::store()
                                .for_host(&host)
                                .into_iter()
                                .filter(|c| c.conversation_id != id)
                                .collect();
                            dm_feeds::store().set_host(&host, held);
                        }
                        Event::VoiceDropped { reason, toast } => {
                            if let Some(text) = toast {
                                toasts::push(&mut st, toasts::line("voice-dropped", text, toasts::Tone::Bad, now_ms()));
                            }
                            hang_up(&mut st, reason);
                        }
                        Event::Kicked { reason, ban } => {
                            st.token = String::new();
                            st.file_access = s.file_access().clone();
                            let name = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
                            let text = match reason {
                                Some(reason) => format!("{name}: {reason}"),
                                None => format!("You were removed from {name}."),
                            };
                            toasts::push(&mut st, toasts::line("server-kicked", &text, toasts::Tone::Bad, now_ms()));
                            hang_up(&mut st, if ban { "banned_from_server" } else { "kicked_from_server" });
                            st.force_remove = true;
                        }
                        Event::SessionReplaced(text) => {
                            st.token = String::new();
                            let mut toast = toasts::line("session-replaced", &text, toasts::Tone::Plain, now_ms());
                            toast.until = now_ms() + 8_000;
                            toasts::push(&mut st, toast);
                            hang_up(&mut st, "session_replaced");
                        }
                        Event::Closed => {
                            let again = std::mem::take(&mut st.rejoin);
                            if !again {
                                addons::forget(&st.host);
                            }
                            rejoin.set(again);
                            return false;
                        }
                        Event::MediaRefused(text) => {
                            toasts::push(&mut st, toasts::line("media-refused", &text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::ProfileError(text) => st.card_refusal = Some(text),
                        // Ahead of the three events that actually drop this
                        // device, so the modal is up before the status line
                        // says the server ended it.
                        Event::DeviceSwitch { message, new_device } => {
                            st.device_switch = Some(device_switch::Switch {
                                message,
                                new_device,
                            });
                        }
                        Event::VoiceGranted(g) => {
                            // A seat is the start of the way in, not the
                            // call being up: a route has to answer first.
                            st.voice_state =
                                gryt_core::voice_lifecycle::Connection::Connecting;
                            st.status = format!("voice seat in {}", g.room_id);
                            let _ = auto_tx.send(Command::VoiceJoined(true));
                            if let Some(tx) = voice_grants.as_ref() {
                                let _ = tx.send(g);
                            }
                        }
                        Event::Typing(who, typing) => {
                            // The call's own layer takes it too, which is the
                            // dots over a tile rather than the line under the
                            // composer.
                            if st.in_voice.as_deref() == Some(who.conversation_id.as_str()) {
                                st.call_bubbles.set_typing(
                                    &who.server_user_id,
                                    typing,
                                    now_ms(),
                                );
                            }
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
                        Event::ServerClock(us) => {
                            st.server_clock_us = Some(us);
                            if st.in_voice.is_some() {
                                video_receive::set_server_clock(us);
                            }
                        }
                        Event::Stale => {
                            st.status = "the server does not recognise this session".into();
                            st.failed = true;
                        }
                        Event::Undecodable(what) => st.status = format!("unread: {what}"),
                        Event::PinsChanged(pins) => pins_store::save(&pins),
                        Event::IdentityLog(line) => println!("identity {line}"),
                        // `guardSocket`'s refuse: no more reconnecting, and the reason on screen for 12s.
                        Event::IdentityRefused { reason, message, help_url } => {
                            println!("identity refused {host}: {reason}");
                            st.failed = true;
                            st.failure = Some(format!("identity_{reason}"));
                            st.failure_message = Some(message.clone());
                            st.status = format!("refused: {message}");
                            st.link = gryt_core::server_ring::Link::Down;
                            refused.set(true);
                            let text = match help_url {
                                Some(url) => format!("{message} {url}"),
                                None => message,
                            };
                            let mut toast = toasts::line("server-identity", text, toasts::Tone::Bad, now_ms());
                            toast.until = now_ms() + 12_000;
                            toasts::push(&mut st, toast);
                            return false;
                        }
                    }
                    true
                })
                .await;
            match result {
                // A refused identity waits for Retry, which asks again and is refused again
                // until the block is lifted. Any other false is this client closing.
                Ok(()) if refused.get() => {
                    nudge.notified().await;
                    shared.lock().expect("ui state").link = gryt_core::server_ring::Link::Connecting;
                }
                Ok(()) if rejoin.get() => {}
                Ok(()) => return,
                Err(e) => {
                    if came_up.get() {
                        misses = 0;
                        backoff = 1;
                    }
                    misses += 1;
                    let gave_up = misses >= RECONNECT_ATTEMPTS;
                    println!("connect  {host} miss {misses}{}: {e}", if gave_up { ", gave up" } else { "" });
                    {
                        let mut st = shared.lock().expect("ui state");
                        st.status = if gave_up { format!("{e} — gave up") } else { format!("{e} — retrying in {backoff}s") };
                        if gave_up {
                            st.grace.disconnected(false, now_ms());
                            show_down(&mut st, true);
                        } else if came_up.get() {
                            // A live session dropped: socket.io's quick retry gets the grace first.
                            st.grace.disconnected(true, now_ms());
                            let shared = shared.clone();
                            tokio::spawn(async move {
                                let wait = gryt_core::reconnect_grace::RECONNECT_GRACE_MS as u64;
                                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                                let mut st = shared.lock().expect("ui state");
                                let active = !st.closing;
                                if st.grace.tick(now_ms(), active) == Some(gryt_core::reconnect_grace::Shown::Reconnecting) {
                                    show_down(&mut st, false);
                                    wake();
                                }
                            });
                        } else if st.grace.due().is_none() {
                            show_down(&mut st, false);
                        }
                    }
                    // Whichever comes first: the backoff running out, or
                    // somebody pressing Try now. Having given up, only the latter.
                    if gave_up {
                        tokio::select! {
                            _ = nudge.notified() => {}
                            _ = transport::refuse_while_down(&mut mls_requests_rx) => {}
                        }
                        shared.lock().expect("ui state").link = gryt_core::server_ring::Link::Connecting;
                        misses = 0;
                        backoff = 1;
                        continue;
                    }
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(backoff)) => {}
                        _ = nudge.notified() => {}
                        _ = transport::refuse_while_down(&mut mls_requests_rx) => {}
                    }
                    backoff = (backoff * 2).min(10);
                }
            }
            }
        });
    });
}

/// `RECONNECT_ATTEMPTS` in `useSockets`.
const RECONNECT_ATTEMPTS: u32 = 15;

fn main() {
    bug_report::mark_started();
    sealed_files::clear_temp();
    prefs::load();
    let mut args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    crash::install();
    #[cfg(target_os = "macos")]
    updater::start();
    if args.register_protocol {
        match links::register() {
            Ok(command) => println!("link     gryt:// opens {command}"),
            Err(why) => eprintln!("link     could not register gryt://: {why}"),
        }
    }
    if let Some(url) = &args.link {
        if links::hand_over(url) {
            println!("link     handed {url} to the port already running");
            return;
        }
    }
    // No server named: the ones joined before, as Gryt reopens with its `servers`. None at all
    // opens on "Nothing here yet".
    if args.hosts.is_empty() {
        args.hosts = user_store_file::servers();
    }
    // `useSettings`: the stored name, or one from the pool written back, so nobody joins as a default.
    if args.nickname.is_empty() {
        args.nickname = user_store_file::read().get("nickname", serde_json::json!("")).as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| {
            let name = gryt_core::random_name::pick().to_string();
            user_store_file::set("nickname", serde_json::json!(name));
            name
        });
    }
    links::listen();
    tray::start();
    global_hotkeys::start();
    watched_programs::start();
    addons::start();
    hotkeys::load();
    if let Some(url) = &args.link {
        links::queue(url);
    }

    let activate = args.activate;

    // The real engine if a path was given and it starts, the feeder otherwise.
    // Falling back silently would be worse than saying which one is running.
    // A bundle carries the helper next to the app, so `--voice` is only needed outside one.
    let bundled = std::env::current_exe().ok().map(|e| e.with_file_name("gryt-voice")).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned());
    let (engine, real_voice) = match args.voice_exe.as_ref().or(bundled.as_ref()) {
        Some(path) => match voice::Engine::spawn(path) {
            Ok(engine) => {
                println!("voice    {path}");
                configure_engine(&engine);
                audio_devices::watch();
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

    // One session per host, each with its own state and its own channel. The
    // identity is the same across all of them when --secret is given, which is
    // how a Gryt account works: one keypair, many servers.
    let mut servers: Vec<Server> = Vec::new();
    for (ix, host) in args.hosts.iter().enumerate() {
        let shared = Arc::new(Mutex::new(Shared {
            dm_key_warnings_off: local_store::get_item(gryt_core::user_settings::KEY_WARNINGS_OFF_KEY).as_deref() == Some("1"),
            status: "starting".into(),
            left_fold: side_fold::Fold::load(side_fold::LEFT_KEY),
            right_fold: side_fold::Fold::load(side_fold::RIGHT_KEY),
            ..Default::default()
        }));
        let (tx, rx) = unbounded_channel();
        spawn_session(
            host.clone(),
            args.secure,
            args.nickname.clone(),
            args.invite.clone(),
            args.secret.clone(),
            shared.clone(),
            rx,
            voice_grants.clone(),
            // There is one engine, so one server auto-joins voice.
            if ix == 0 { args.join_voice.clone() } else { None },
            tx.clone(),
        );
        servers.push(Server { host: host.clone(), shared, commands: tx });
        push_contact_prefs(servers.last().expect("just pushed"));
    }

    // One socket, on the server the panes are showing. Switching servers
    // re-points the window, and `state` follows it.
    // Always made, because the message list posts its own clicks through it.
    // The socket is what `--debug-port` adds.
    let (debug_tx, debug_rx) = unbounded_channel();

    let (shared, tx) = match servers.first() {
        Some(first) => (first.shared.clone(), first.commands.clone()),
        None => {
            let off = local_store::get_item(gryt_core::user_settings::KEY_WARNINGS_OFF_KEY).as_deref() == Some("1");
            (Arc::new(Mutex::new(Shared { status: "no servers".into(), dm_key_warnings_off: off, ..Default::default() })), unbounded_channel().0)
        }
    };
    let target = Arc::new(Mutex::new(ActiveTarget {
        shared: shared.clone(),
        commands: tx.clone(),
    }));
    if let Some(port) = args.debug_port {
        debug::serve(port, target.clone(), debug_tx.clone());
    }
    embedded_server::auto_start_if_needed();
    if real_voice {
        spawn_voice_joiner(grant_rx, shared.clone());
    }

    let app = application().with_assets(icons::Assets);
    app.on_open_urls(|urls| urls.iter().for_each(|url| links::queue(url)));
    app.run(move |cx: &mut App| {
        cx.on_app_quit(|_| async { sealed_files::clear_temp() }).detach();
        cx.on_app_quit(|_| async { embedded_server::stop_all() }).detach();
        icons::load_fonts(cx);
        hotkeys::apply(cx);
        // After the bindings, which is where the menu reads its shortcuts from.
        #[cfg(target_os = "macos")]
        app_menu::install(cx);
        hotkeys::intercept(cx);
        os_notify::prepare();
        // Gryt's `BrowserWindow`: 1600x900 with a 300x300 floor, and the
        // OS titlebar hidden for its own.
        let bounds = Bounds::centered(None, size(px(1600.0), px(900.0)), cx);
        // Back where it was, after an update swapped the app.
        #[cfg(target_os = "macos")]
        let resumed = updater::resume();
        #[cfg(not(target_os = "macos"))]
        let resumed: Option<WindowBounds> = None;
        #[cfg(target_os = "macos")]
        let resumed = resumed.map(|r| {
            *RESUME_HOST.lock().expect("resume") = Some(r.host);
            r.bounds
        });
        cx.open_window(
            WindowOptions {
                window_bounds: Some(resumed.unwrap_or(WindowBounds::Windowed(bounds))),
                window_min_size: Some(size(px(300.0), px(300.0))),
                titlebar: Some(TitlebarOptions { title: Some("Gryt".into()), appears_transparent: true, ..Default::default() }),
                // Opens behind whatever has focus unless `--focus`, like the
                // activate below: a rebuild must not pull somebody out of a game.
                focus: activate,
                // GPUI holds an inactive window to 30 fps. Electron doesn't, so animations and shares beside another app keep their rate.
                inactive_frame_interval: None,
                ..Default::default()
            },
            |window, cx| {
                let composer = cx.new(|cx| {
                    let mut c = composer::Composer::new(cx, target.clone());
                    let post = debug_tx.clone();
                    c.on_button = Some(std::rc::Rc::new(move |name: &str| {
                        match name {
                            "emoji" => drop(post.send(debug::Request::Picker(chat::COMPOSER_EMOJI.into()))),
                            "plus" => drop(post.send(debug::Request::PlusMenu("toggle".into()))),
                            _ => {}
                        }
                    }));
                    c
                });
                let thread_composer = cx.new(|cx| composer::Composer::thread(cx, target.clone()));
                let card_field = |cx: &mut App, placeholder: &'static str, max: usize| {
                    cx.new(|cx| {
                        let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                        f.max_utf16 = Some(max);
                        f
                    })
                };
                let card_pronouns = card_field(cx, gryt_core::card_editor::PRONOUNS.2, gryt_core::card_style::PRONOUNS_MAX);
                let card_bio = card_field(cx, gryt_core::card_editor::BIO_PLACEHOLDER, gryt_core::card_style::BIO_MAX);
                card_bio.update(cx, |f, _| f.min_rows = 2);
                let card_status = card_field(cx, gryt_core::card_editor::STATUS.2, gryt_core::card_style::STATUS_LINE_MAX);
                let card_c1 = card_field(cx, "#7c5cff", 7);
                let card_c2 = card_field(cx, "#ff7a59", 7);
                let card_ink = card_field(cx, "#ffffff", 7);
                let card_icon_search = card_field(cx, gryt_core::card_icons::PLACEHOLDER, 64);
                let theme_import_input = card_field(cx, theme_import::PLACEHOLDER, 64 * 1024);
                theme_import_input.update(cx, |f, _| f.min_rows = 2);
                let recovery_input = card_field(cx, "word word word \u{2026}", 1024);
                let auth_issuer_input = card_field(cx, gryt_core::oidc::DEFAULT_ISSUER, 512);
                let auth_identity_input = card_field(cx, gryt_core::oidc::IDENTITY_SERVICE, 512);
                for (field, key) in [(&auth_issuer_input, account::CUSTOM_AUTH_KEY), (&auth_identity_input, account::CUSTOM_IDENTITY_KEY)] {
                    if let Some(stored) = local_store::get_item(key) {
                        field.update(cx, |f, cx| f.set_text_quietly(stored, cx));
                    }
                }
                let theme_import_name = card_field(cx, theme_import::NAME_PLACEHOLDER, gryt_core::theme::document::THEME_NAME_MAX);
                let theme_fields: Vec<_> = theme_editor::FIELDS
                    .iter()
                    .map(|k| match *k {
                        "name" => card_field(cx, gryt_core::theme::editor::UNTITLED, gryt_core::theme::document::THEME_NAME_MAX),
                        "load" => card_field(cx, "{ \u{2026}", 64 * 1024),
                        k if k.starts_with("font:") => card_field(cx, gryt_core::theme::editor::FAMILY_PLACEHOLDER, 120),
                        _ => card_field(cx, "#000000", 9),
                    })
                    .collect();
                let emoji_search = cx.new(|cx| {
                    composer::Composer::search(cx, target.clone(), "Search emoji")
                });
                let emoji_name =
                    cx.new(|cx| composer::Composer::bare(cx, target.clone(), "name"));
                let emoji_names: Vec<_> = (0..emoji_upload::ROWS)
                    .map(|_| {
                        let target = target.clone();
                        cx.new(move |cx| composer::Composer::bare(cx, target, "shortcode"))
                    })
                    .collect();
                let create_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "support"));
                let discord_query = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), gryt_core::discord_import::SEARCH_PLACEHOLDER)
                });
                let bug_message = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        gryt_core::bug_report::copy(gryt_core::bug_report::Kind::Bug).placeholder,
                    );
                    f.max_utf16 = Some(gryt_core::bug_report::MESSAGE_MAX);
                    f.min_rows = 5;
                    f
                });
                let search_box = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), "Search");
                    f.keys_pass = true;
                    // `py-0.5 text-sm` inside the box that draws the border.
                    f.height = Some(24.0);
                    f
                });
                let settings_search = cx.new(|cx| composer::Composer::settings_search(cx, target.clone(), gryt_core::user_settings::SEARCH_PLACEHOLDER));
                let invite_code = cx.new(|cx| composer::Composer::field(cx, target.clone(), gryt_core::invite_dialog::CODE_PLACEHOLDER));
                let invite_note = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::invite_dialog::NOTE_PLACEHOLDER);
                    f.max_utf16 = Some(gryt_core::invite_dialog::NOTE_MAX);
                    f
                });
                let add_address = cx.new(|cx| composer::Composer::field(cx, target.clone(), gryt_core::add_server::EXAMPLES[0]));
                let add_note = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::add_server::NOTE_PLACEHOLDER);
                    f.max_utf16 = Some(gryt_core::invite_dialog::NOTE_MAX);
                    f
                });
                let host_name = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::hosted_servers::DEFAULT_NAME);
                    f.max_utf16 = Some(gryt_core::hosted_servers::NAME_MAX);
                    f
                });
                let host_port = cx.new(|cx| composer::Composer::field(cx, target.clone(), "5000"));
                // Enter saves, as both boxes bind it there.
                let profile_field = |placeholder: &'static str, max: usize, what: &'static str, cx: &mut App| {
                    let post = debug_tx.clone();
                    cx.new(|cx| {
                        let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                        f.max_utf16 = Some(max);
                        f.keys = Some((
                            std::rc::Rc::new(move |_: &str| {
                                let _ = post.send(debug::Request::Profile(format!("save {what}")));
                            }),
                            std::rc::Rc::new(|_: &str| {}),
                        ));
                        f
                    })
                };
                let profile_name = profile_field(gryt_core::profile_settings::NICKNAME_PLACEHOLDER, gryt_core::profile_settings::NICKNAME_MAX, "name", cx);
                let profile_activity = profile_field(gryt_core::profile_settings::ACTIVITY_PLACEHOLDER, gryt_core::profile_settings::ACTIVITY_MAX, "activity", cx);
                let watch_label = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::watched_programs::CALL_IT_PLACEHOLDER);
                    f.max_utf16 = Some(gryt_core::watched_programs::LABEL_MAX);
                    f
                });
                let approve_code = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), gryt_core::pairing::CODE_PLACEHOLDER)
                });
                let pairing_words = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), gryt_core::pairing::WORDS_PLACEHOLDER)
                });
                let report_reason = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        gryt_core::report_user::PLACEHOLDER,
                    );
                    f.max_utf16 = Some(gryt_core::report_user::REASON_MAX);
                    f.min_rows = 3;
                    f
                });
                let reason_field = |cx: &mut Context<composer::Composer>, placeholder: &'static str| {
                    let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                    f.max_utf16 = Some(gryt_core::server_confirm::REASON_MAX);
                    f
                };
                let kick_reason = cx.new(|cx| reason_field(cx, gryt_core::server_confirm::KICK_PLACEHOLDER));
                let ban_reason = cx.new(|cx| reason_field(cx, gryt_core::server_confirm::BAN_PLACEHOLDER));
                let ban_phrase = cx.new(|cx| composer::Composer::field(cx, target.clone(), ""));
                let create_desc = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), "What's this channel for?")
                });
                let topic_title =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "Title"));
                let topic_body = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        "Describe what\u{2019}s happening\u{2026}",
                    );
                    f.min_rows = 5;
                    f
                });
                let create_tag = cx.new(|cx| {
                    composer::Composer::bare(cx, target.clone(), "Linux, macOS, Voice\u{2026}")
                });
                let edit_tag = cx.new(|cx| {
                    composer::Composer::bare(cx, target.clone(), "Linux, macOS, Voice\u{2026}")
                });
                let folder_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "Games"));
                let edit_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "Channel name"));
                let edit_desc = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), "What's this channel for?")
                });
                let edit_label =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "Optional"));
                let edit_height =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "16"));
                let import_url = cx.new(|cx| {
                    composer::Composer::field(
                        cx,
                        target.clone(),
                        "https://emoji.gg/pack/... or https://betterttv.com/users/...",
                    )
                });
                let import_filter = cx.new(|cx| {
                    composer::Composer::search(cx, target.clone(), "Filter emotes...")
                });
                let import_names: Vec<_> = (0..emote_import::ROWS)
                    .map(|_| {
                        let target = target.clone();
                        cx.new(move |cx| composer::Composer::bare(cx, target, "shortcode"))
                    })
                    .collect();
                let poll_question = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), "What are we playing Friday?")
                });
                let poll_options: Vec<_> = (0..gryt_core::polls::POLL_OPTIONS_MAX)
                    .map(|i| {
                        let target = target.clone();
                        cx.new(move |cx| {
                            // `Option 1`, `Option 2`, then `Add an option`.
                            let hint = if i < 2 {
                                format!("Option {}", i + 1)
                            } else {
                                "Add an option".to_string()
                            };
                            composer::Composer::bare(cx, target, hint)
                        })
                    })
                    .collect();
                let handle = composer.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
                cx.new(|cx| {
                start_frames(window, cx);
                // Base UI shuts a menu on Escape wherever focus is. An interceptor runs before the
                // focused field's own Escape binding, which would otherwise take it.
                let weak = cx.entity().downgrade();
                cx.intercept_keystrokes(move |e, window, cx| {
                    if e.keystroke.key == "escape" {
                        if confirm_dialog::escape(window, cx) {
                            cx.stop_propagation();
                            let _ = weak.update(cx, |_, cx| cx.notify());
                            return;
                        }
                        // Base UI shuts any open menu on Escape, before the field under it sees the key.
                        let _ = weak.update(cx, |this, cx| {
                            let (more, other) = {
                                let st = this.shared.lock().expect("ui state");
                                (st.more_menu, st.row_menu.is_some() || st.user_menu.is_some() || st.server_menu || st.plus_menu || st.account_menu || st.list_menu.is_some() || st.menu.is_some() || st.panel == Panel::Pins)
                            };
                            let rail = this.servers.iter().any(|s| s.shared.lock().expect("ui state").rail_menu.is_some());
                            if !(more || other || rail) {
                                return;
                            }
                            if more {
                                chat::close_more(this);
                            }
                            this.close_row_menu();
                            this.close_server_menu();
                            this.shared.lock().expect("ui state").plus_menu = false;
                            this.close_account_menu();
                            this.close_list_menu();
                            this.close_rail_menu();
                            this.close_menu();
                            if this.shared.lock().expect("ui state").panel == Panel::Pins {
                                panels::close_pins(this);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        });
                    }
                })
                .detach();
                away::start(window.is_window_active());
                start_away(cx);
                start_call_stats(cx);
                start_engine_drain(cx);
                start_last_view(cx);
                cx.observe_window_activation(window, |this: &mut Client, window, _| {
                    if window.is_window_active() {
                        os_notify::clear();
                    }
                    this.away_flip(away::focus(window.is_window_active()));
                })
                .detach();
                let overview_field = |placeholder: &'static str, rows: usize, cx: &mut App| {
                    cx.new(|cx| {
                        let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                        f.min_rows = rows;
                        f
                    })
                };
                use gryt_core::server_overview as so;
                let overview_fields = server_overview::Fields {
                    name: overview_field(so::DISPLAY_NAME_PLACEHOLDER, 0, cx),
                    description: overview_field(so::DESCRIPTION_PLACEHOLDER, 3, cx),
                    avatar: overview_field("e.g. 5", 0, cx),
                    upload: overview_field("e.g. 25", 0, cx),
                    emoji: overview_field("e.g. 5", 0, cx),
                    role_name: overview_field(gryt_core::role_order::NAME_PLACEHOLDER, 0, cx),
                    seen: Default::default(),
                };
                let role_focus = overview_fields.role_name.read(cx).focus_handle.clone();
                let role_blur = cx.on_blur(&role_focus, window, |this: &mut Client, _, cx| this.commit_new_role(cx));
                let mut _overview_blur: Vec<gpui::Subscription> = ["name", "description", "avatar", "upload", "emoji"]
                    .into_iter()
                    .map(|which| {
                        let focus = overview_fields.get(which).expect("field").read(cx).focus_handle.clone();
                        cx.on_blur(&focus, window, move |this: &mut Client, _, cx| this.save_overview_field(which, cx))
                    })
                    .collect();
                _overview_blur.push(role_blur);
                let name_focus = profile_name.read(cx).focus_handle.clone();
                let activity_focus = profile_activity.read(cx).focus_handle.clone();
                let _profile_blur = vec![
                    cx.on_blur(&name_focus, window, |this: &mut Client, _, cx| profile::save_name(this, cx)),
                    cx.on_blur(&activity_focus, window, |this: &mut Client, _, cx| profile::save_activity(this, cx)),
                ];
                Client {
                    session: SessionArgs {
                        secure: args.secure,
                        nickname: args.nickname.clone(),
                        secret: args.secret.clone(),
                        voice_grants: voice_grants.clone(),
                    },
                    servers,
                    active: 0,
                    target: target.clone(),
                    shared: shared.clone(),
                    commands: tx.clone(),
                    engine,
                    real_voice,
                    routed: false,
                    messages: ListState::new(0, ListAlignment::Bottom, px(400.0)),
                    doctor: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                    channels: gpui::ScrollHandle::new(),
                    thread_scroll: gpui::ScrollHandle::new(),
                    emoji_scroll: gpui::ScrollHandle::new(),
                    settings_rail_scroll: gpui::ScrollHandle::new(),
                    settings_page_scroll: gpui::ScrollHandle::new(),
                    settings_scroll: gpui::ScrollHandle::new(),
                    members_scroll: gpui::ScrollHandle::new(),
                    search_scroll: gpui::ScrollHandle::new(),
                    search_near_end: Default::default(),
                    listed: (None, 0, String::new(), String::new(), 0),
                    centre_on: None,
                    jump_search: None,
                    window_tried: None,
                    scrolled_at: 0,
                    fullscreen_focus: cx.focus_handle(),
                    card_menu_focus: cx.focus_handle(),
                    composer,
                    thread_composer,
                    card_edit: card_page::Edit::default(),
                    card_pronouns,
                    card_bio,
                    card_status,
                    card_c1,
                    card_c2,
                    card_ink,
                    card_icon_search,
                    theme_import_input,
                    recovery_input,
                    auth_issuer_input,
                    auth_identity_input,
                    theme_import_name,
                    theme_fields,
                    card_ink_shown: std::sync::Mutex::new(None),
                    emoji_search,
                    emoji_name,
                    emoji_names,
                    create_name,
                    report_reason,
                    kick_reason,
                    ban_reason,
                    ban_phrase,
                    pairing_words,
                    approve_code,
                    invite_code,
                    settings_search,
                    search_box,
                    invite_note,
                    add_address,
                    add_note,
                    host_name,
                    host_port,
                    profile_name,
                    profile_activity,
                    watch_label,
                    _profile_blur,
                    overview_fields,
                    _overview_blur,
                    bug_message,
                    discord_query,
                    create_desc,
                    topic_title,
                    topic_body,
                    create_tag,
                    edit_tag,
                    folder_name,
                    edit_name,
                    edit_desc,
                    edit_label,
                    edit_height,
                    import_url,
                    import_filter,
                    import_names,
                    poll_question,
                    poll_options,
                    // The helper's own defaults, so the panel shows what the
                    // engine is actually running rather than zeroes.
                    effects: gryt_core::voice_effects::effect_values(&gryt_core::voice_effects::transport_effects(&user_store_file::audio(), user_store_file::switches().1)),
                    audio: user_store_file::audio(),
                    rnnoise: user_store_file::switches().0,
                    esports_mode: user_store_file::switches().1,
                    push_to_talk: gryt_core::push_to_talk::is_push_to_talk(user_store_file::read().get(gryt_core::push_to_talk::INPUT_MODE_KEY, serde_json::Value::Null).as_str().map(serde_json::Value::from).as_ref()),
                    ptt_held: false,
                    audio_select_open: false,
                    audio_device_open: None,
                    audio_devices_asked: false,
                    test_mic: false,
                    monitor_sent: 0,
                    output_gain: user_store_file::switches().2,
                    bitrate: user_store_file::bitrate_kbps() as i32 * 1000,
                    gains: std::collections::HashMap::new(),
                    senders_applied: 0,
                    listing: (Vec::new(), Vec::new()),
                    mics_seen: None,
                    folder_move_asked: 0,
                    voice_afk: None,
                    afk_minutes: user_store_file::afk_minutes(),
                    silence: None,
                    warned_silent: false,
                    debug: debug_rx,
                    actions: debug_tx,
                    new_below: 0,
                }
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

/// `blockAndHide`'s second half: a DM with them goes off the list too,
/// quietly, since hiding is this device's own.
fn hide_dm_with(st: &mut Shared, server_user_id: &str) {
    let found = dm_feeds::store().all().iter().find_map(|e| {
        let c = &e.conversation;
        (c.kind != "group"
            && c.other.as_ref().is_some_and(|o| o.server_user_id == server_user_id))
        .then(|| c.conversation_id.clone())
    });
    if let Some(id) = found {
        gryt_core::hidden::hide(&mut st.hidden, &id, now_ms());
        hidden_dms::save(&st.host, &st.me, &st.hidden);
        st.unread.remove(&id);
        st.first_unread.remove(&id);
    }
}

#[cfg(test)]
mod message_time_tests {
    use super::{day_label, message_time};
    use chrono::{Local, TimeZone};

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        Local.with_ymd_and_hms(y, mo, d, h, mi, 0).single().expect("a local time").timestamp_millis()
    }

    #[test]
    fn today_is_the_time_and_yesterday_says_so() {
        let now = at(2026, 11, 9, 14, 0);
        let today = message_time(at(2026, 11, 9, 13, 5), now);
        assert_eq!(message_time(at(2026, 11, 8, 13, 5), now), format!("Yesterday at {today}"));
        if cfg!(not(target_os = "macos")) {
            assert_eq!(today, "1:05 PM");
            assert_eq!(message_time(at(2026, 11, 8, 9, 30), now), "Yesterday at 9:30 AM");
        }
        assert_eq!(day_label(at(2026, 11, 9, 1, 0), now), "Today");
        assert_eq!(day_label(at(2026, 11, 8, 23, 0), now), "Yesterday");
    }

    #[test]
    fn under_a_week_counts_days_and_after_that_the_date() {
        let now = at(2026, 11, 9, 14, 0);
        assert_eq!(message_time(at(2026, 11, 6, 14, 0), now), "3 days ago");
        if cfg!(not(target_os = "macos")) {
            assert_eq!(message_time(at(2026, 10, 30, 12, 0), now), "Oct 30, 2026");
            assert_eq!(day_label(at(2026, 11, 6, 10, 0), now), "Friday, November 6, 2026");
        }
    }
}

#[cfg(test)]
mod history_window_tests {
    use super::{leave_window, switch_open, window_page, Message, Shared};
    use gryt_core::protocol::PageOf;

    fn run(from: u32, to: u32) -> Vec<Message> {
        (from..=to)
            .map(|i| {
                let at = format!("2026-11-20T{:02}:{:02}:00.000Z", 8 + i / 60, i % 60);
                serde_json::from_value(serde_json::json!({ "conversation_id": "c", "message_id": format!("m{i:03}"), "created_at": at })).unwrap()
            })
            .collect()
    }

    fn ends(list: &[Message]) -> (usize, String, String) {
        (list.len(), list[0].message_id.clone(), list[list.len() - 1].message_id.clone())
    }

    fn opened_at(id: &str) -> Shared {
        let mut st = Shared { open: Some("c".into()), messages: run(100, 149), ..Default::default() };
        st.opening_at = Some((id.into(), i64::MAX));
        st.pending_jump = Some(id.into());
        st
    }

    #[test]
    fn a_window_opens_pages_down_and_joins_the_present() {
        let mut st = opened_at("m020");
        let around = PageOf { around: Some("m020".into()), anchor_found: true, has_newer: true, has_more: Some(false), ..Default::default() };
        window_page(&mut st, &run(1, 45), &around);
        assert_eq!(ends(&st.messages), (45, "m001".into(), "m045".into()));
        assert_eq!(st.present.as_ref().map(|(r, _)| ends(r)), Some((50, "m100".into(), "m149".into())));
        assert!(st.exhausted && st.opening_at.is_none());

        let after = |more| PageOf { after: Some("x".into()), has_newer: more, ..Default::default() };
        window_page(&mut st, &run(46, 95), &after(true));
        assert_eq!(ends(&st.messages), (95, "m001".into(), "m095".into()));
        window_page(&mut st, &run(96, 120), &after(false));
        assert!(st.present.is_none());
        assert_eq!(ends(&st.messages), (149, "m001".into(), "m149".into()));
    }

    #[test]
    fn a_message_gone_ends_the_jump_and_another_answer_is_ignored() {
        let mut st = opened_at("m020");
        let other = PageOf { around: Some("m030".into()), anchor_found: true, has_newer: true, ..Default::default() };
        window_page(&mut st, &run(5, 55), &other);
        assert!(st.present.is_none() && st.opening_at.is_some());

        window_page(&mut st, &[], &PageOf { around: Some("m020".into()), ..Default::default() });
        assert!(st.present.is_none() && st.pending_jump.is_none() && st.opening_at.is_none());
        assert_eq!(ends(&st.messages), (50, "m100".into(), "m149".into()));
    }

    #[test]
    fn a_window_that_reaches_the_present_joins_it_at_once() {
        let mut st = opened_at("m090");
        window_page(&mut st, &run(65, 115), &PageOf { around: Some("m090".into()), anchor_found: true, ..Default::default() });
        assert!(st.present.is_none());
        assert_eq!(ends(&st.messages), (85, "m065".into(), "m149".into()));
    }

    #[test]
    fn leaving_or_switching_away_keeps_the_channel_run() {
        let around = PageOf { around: Some("m020".into()), anchor_found: true, has_newer: true, has_more: Some(false), ..Default::default() };
        let mut st = opened_at("m020");
        window_page(&mut st, &run(1, 45), &around);
        leave_window(&mut st);
        assert_eq!(ends(&st.messages), (50, "m100".into(), "m149".into()));
        assert!(!st.exhausted && st.to_present);

        let mut st = opened_at("m020");
        window_page(&mut st, &run(1, 45), &around);
        switch_open(&mut st, Some("d".into()));
        assert!(st.present.is_none());
        assert_eq!(ends(&st.cache["c"]), (50, "m100".into(), "m149".into()));
    }
}
