#![recursion_limit = "512"]
// Release builds open no console. Every console child it spawns must pass CREATE_NO_WINDOW, or each opens its own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod typed;
mod call_bubbles;
mod picture_worker;
mod media_worker;
mod call_motion;
mod fade;
mod mini_motion;
mod dms_later;
mod lazy;
mod browser_tab_menu;
mod float_window;
mod tab_motion;
mod reduced_motion;
mod pages;
mod phone_pages;
mod phone_sheet;
mod phone_size;
mod panel_motion;
mod reveal;
#[allow(dead_code)]
mod addon_host;
mod addons;
mod guest_claim;
mod mls_desktop;
mod sealed_files;
mod av1;
mod cursors;
mod drawn_page;
mod glide;
mod paint_list;
mod page_engine;
mod page_fades;
mod page_map;
mod page_tools;
mod tab_book;
mod film;
mod embedded_server;
mod server_program;
mod create_server;
mod my_servers;
mod google_fonts;
mod lightbox;
mod linked_devices;
mod history_asks;
mod compare_codes;
mod seed_store;
#[cfg(target_os = "linux")]
mod secret_service;
#[cfg(windows)]
mod dpapi;

pub const APP_ID: &str = "chat.gryt.rs";
#[cfg_attr(target_os = "macos", path = "h264_mac.rs")]
#[cfg_attr(target_os = "linux", path = "h264_linux.rs")]
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod h264;
mod frame_timing;
#[cfg_attr(target_os = "macos", path = "video_presenter_mac.rs")]
#[cfg_attr(target_os = "linux", path = "video_presenter_linux.rs")]
#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), path = "video_presenter_off.rs")]
mod video_presenter;
mod video_receive;
#[cfg_attr(target_os = "macos", path = "video_send_mac.rs")]
#[cfg_attr(target_os = "linux", path = "video_send_linux.rs")]
#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), path = "video_send_off.rs")]
mod video_send;
#[cfg(target_os = "linux")]
#[path = "pipewire_linux.rs"]
mod pipewire;
#[cfg(target_os = "linux")]
#[path = "x11_share_linux.rs"]
mod x11_share;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod share_health;
#[cfg(windows)]
mod amf;
#[cfg(windows)]
mod screen_capture;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[cfg_attr(target_os = "macos", path = "capture_sources_mac.rs")]
#[cfg_attr(target_os = "linux", path = "capture_sources_linux.rs")]
mod capture_sources;
#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), path = "share_ui_off.rs")]
mod share_ui;
mod browser_backgrounds;
mod gifs;
mod browser_page_menu;
mod shared_browser;
mod shortcuts;
mod browser_tile;
mod banner;
mod search_panel;
mod search_window;
mod connected_user;
mod side_fold;
mod sounds;
mod sound_settings;
#[cfg(target_os = "macos")]
mod app_menu;
mod press_scale;
mod os_notify;
mod channel_look;
mod channel_sheet;
mod colour_picker;
mod channel_motion;
#[cfg(target_os = "macos")]
mod locale_mac;
mod card_presets;
mod app_icon;
mod icon_builder;
mod appearance;
mod owl_designer;
mod links;
mod electron_cleanup;
mod handover_import;
mod handover_status;
mod login_item;
mod eyedropper;
mod tray;
mod global_hotkeys;
mod global_store;
mod game_detect;
mod game_list;
mod now_playing;
mod rich_presence;
mod rich_presence_page;
mod run_state;
mod native_crash;
mod watched_programs;
mod wakeups;
mod rail_cache;
mod rail_hover;
mod voice_moved;
mod view_cache;
mod member_cache;
mod chat_cache;
mod sidebar_cache;
mod ptt_modal;

static SEND_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static OUTPUT_SENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
static CLOSE_HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FONTS_KNOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
mod theme_library;
mod theme_pictures;
mod server_theme_ui;
mod theme_import;
mod theme_editor;
mod addons_page;
mod call_devices;
mod card_page;
mod tile_picker;
mod server_card;
mod server_menu;
mod plus_menu;
mod attach_upload;
#[cfg(target_os = "macos")]
mod avplayer;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod cursor_hide;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod media_player;
#[cfg(target_os = "linux")]
mod mpv_player;
#[cfg(windows)]
mod mf_player;
mod account_menu;
mod accounts;
mod accounts_menu;
mod local_store;
mod channel_drafts;
mod prefs;
mod user_store_file;
mod debug_overlay;
mod log_console;
mod avatar_change;
mod avatar_store;
mod pins_store;
mod rail_menu;
mod list_menu;
mod call_request;
mod friend_menu;
mod smiley_prefs;
mod noise_model;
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
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod call_permissions;
mod camera_ui;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod camera_settings;
mod recovery_key;
mod reencrypt_run;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod updater;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod updates_page;
mod account;
mod approve_ask;
mod account_key;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[cfg_attr(target_os = "macos", path = "face_mac.rs")]
#[cfg_attr(windows, path = "face_win.rs")]
#[cfg_attr(target_os = "linux", path = "face_linux.rs")]
mod face;
#[cfg(windows)]
mod face_debug;
#[cfg(any(windows, target_os = "linux"))]
mod face_gpu;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[cfg_attr(target_os = "macos", path = "camera_mac.rs")]
#[cfg_attr(windows, path = "camera_win.rs")]
#[cfg_attr(target_os = "linux", path = "camera_linux.rs")]
mod camera;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod camera_synth;
#[cfg(all(test, target_os = "macos"))]
mod video_bench_mac;
mod bots;
mod bug_report;
mod log_capture;
mod chat;
mod text_select;
mod chat_motion;
mod composer;
mod icons;
mod invites;
mod incoming_call;
mod ui;
mod voice_grip;
mod voice_recorder;
mod voice_view;
mod webhooks;
mod user_replace;
mod templates;
mod create_channel;
mod custom_emoji;
mod emoji_list;
mod emoji_motion;
mod emoji_pack;
mod emoji_upload;
mod emote_import;
mod embeds;
#[cfg_attr(not(any(target_os = "macos", windows)), path = "webview_off.rs")]
mod webview;
mod debug;
pub use gryt_session::{dm_feeds, let_in};
mod cheer;
mod cloud_away;
mod cloud_sync;
mod cloud_usage;
mod discord_bridge;
mod discord_link;
mod discord_setup;
mod discord_import;
mod discord_job;
mod discord_members;
mod hidden_dms;
mod encrypted_since;
mod not_encrypted;
mod dm_info;
mod dm_theme_sheet;
mod dm_pattern;
mod dm_theme_custom;
mod theme_art;
mod dm_list;
mod dm_menu;
mod drag_list;
mod dm_space;
mod contact_store;
mod message_requests;
mod device_switch;
mod doctor;
use gryt_core::lang::Msg;
use gryt_core::emoji;
mod forum;
mod readme;
mod readme_collab;
mod friend_button;
mod dm_privacy;
mod friends;
mod group_dialog;
mod group_dm;
mod group_face;
mod forum_tags;
mod identity_prompts;
mod pairing;
mod passkeys;
mod picture_crop;
mod pairing_run;
mod linking;
mod first_run;
mod audio_settings;
mod member_card;
mod presence;
mod probe;
mod owl;
mod tour;
mod terms;
mod whats_new;
mod sticky;
mod service_banner;
mod service_watch;
mod os_online;
mod os_away;
mod add_server;
mod invite_accept;
mod invite_card;
mod theme_card;
mod discovery;
mod user_settings;
mod you;
mod hotkeys;
mod images;
mod inbox;
mod picture_copy;
mod notices;
mod states;
mod poll_dialog;
mod poster;
mod previews;
mod scope_picker;
mod server_notice;
mod plan_mode;
mod server_colour;
mod server_details;
mod server_home;
mod storage_files;
mod storage_full;
mod storage_tab;
mod server_overview;
mod server_pictures;
mod server_plugins;
mod role_editor;
mod report_user;
mod away;
mod call_stats;
mod language;
mod language_add;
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
mod settings_drawer;
mod sidebar_edit;
mod sidebar_menu;
mod skeletons;
mod markdown;
mod moderation;
mod mobile_sheet;
mod new_message;
mod owls;
mod panels;
mod theme;
mod transition;
mod welcome;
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
use crate::ui::Release;
use gpui_platform::application;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::lang::{msg, tr};
use gryt_core::protocol::Message;
use gryt_core::session::{Command, Event, Session};
use gryt_core::{trf, trn};
use theme as t;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

static SHOWN_HOST: Mutex<String> = Mutex::new(String::new());
// Messages covers the open channel, so new messages there stay unread.
static SHOWN_DMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHOWN_COVERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Frames before the last view is restored show server 0 to nobody, so they read nothing.
static VIEW_RESTORED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn shown_host() -> String {
    SHOWN_HOST.lock().expect("shown host").clone()
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
static RESUME_HOST: Mutex<Option<String>> = Mutex::new(None);

pub use wakeups::wake;

// The xdg-activation token (or X11 startup id) of the click or launch that asked for the window.
#[cfg(target_os = "linux")]
pub static ACTIVATION_TOKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn activate(window: &Window) {
    #[cfg(target_os = "linux")]
    if let Some(token) = ACTIVATION_TOKEN.lock().expect("token").take() {
        return window.activate_window_with_token(token);
    }
    window.activate_window();
}

pub static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static ANIMATE_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
const JUMP_GLIDE_ROWS: usize = 40;
const JUMP_MARK_MS: i64 = 5_000;
const GRIP_DEADZONE: f32 = 8.0;
const JUMP_MAX_PAGES: u32 = 20;
const JUMP_PAGE_GAP_MS: i64 = 750;
const JUMP_TOAST: &str = "jump-to-message";
const JUMP_OPEN_TIMEOUT_MS: i64 = 8_000;
const JUMP_NOT_FOUND: Msg = msg("Couldn\u{2019}t find that message in this conversation\u{2019}s history.");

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
        SearchEverything,
        GripWider,
        GripNarrower,
        ToggleLogs,
    ]
);

pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    app_menu::bind_keys(cx);
    cx.bind_keys([
        gpui::KeyBinding::new("alt-up", ChannelUp, None),
        gpui::KeyBinding::new("alt-down", ChannelDown, None),
        gpui::KeyBinding::new("ctrl-tab", ServerNext, None),
        gpui::KeyBinding::new("ctrl-shift-tab", ServerPrev, None),
        gpui::KeyBinding::new("alt-right", GripWider, None),
        gpui::KeyBinding::new("alt-left", GripNarrower, None),
        gpui::KeyBinding::new("ctrl-f", FocusSearch, None),
        gpui::KeyBinding::new(if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" }, SearchEverything, None),
        gpui::KeyBinding::new("f2", ToggleLogs, None),
    ]);
}

const SIDEBAR_WIDTH: f32 = 200.0;

const PAGE: u32 = 50;

fn clock(m: &Message) -> String {
    m.created_at_ms().map(|ms| message_time(ms, now_ms())).unwrap_or_default()
}

fn local(ms: i64) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::from_timestamp_millis(ms).map(chrono::DateTime::<chrono::Local>::from)
}

fn moment(d: &chrono::DateTime<chrono::Local>) -> gryt_core::lang::dates::Moment {
    use chrono::{Datelike, Timelike};
    gryt_core::lang::dates::Moment {
        year: d.year().into(),
        month: d.month() as usize,
        day: d.day().into(),
        weekday: d.weekday().num_days_from_monday() as usize,
        hour: d.hour().into(),
        minute: d.minute().into(),
        second: d.second().into(),
    }
}

fn locale_date(ms: i64, d: &chrono::DateTime<chrono::Local>, skeleton: &'static str, pattern: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        let _ = (d, pattern);
        locale_mac::format(ms, skeleton)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ms, skeleton);
        moment(d).show(pattern)
    }
}

pub fn locale_skeleton(ms: i64, skeleton: &'static str, pattern: &str) -> String {
    local(ms).map(|d| locale_date(ms, &d, skeleton, pattern)).unwrap_or_default()
}

pub fn compact_clock(ms: i64) -> String {
    local(ms).map(|d| locale_date(ms, &d, "jjmm", tr("{hh}:{minute} {ampm}"))).unwrap_or_default()
}

pub fn full_date(ms: i64) -> String {
    locale_skeleton(ms, "yMMMMEEEEdjmmss", tr("{weekday}, {month} {day}, {year} at {hour}:{minute}:{second} {ampm}"))
}

pub fn locale_stamp(ms: i64) -> String {
    locale_skeleton(ms, "yMdjmmss", tr("{month_number}/{day}/{year}, {hour}:{minute}:{second} {ampm}"))
}

pub fn message_time(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    let time = locale_date(ms, &d, "jmm", tr("{hour}:{minute} {ampm}"));
    if d.date_naive() == n.date_naive() {
        return time;
    }
    if n.date_naive().pred_opt() == Some(d.date_naive()) {
        return trf!("Yesterday at {time}", time);
    }
    let days = (now - ms).div_euclid(86_400_000);
    if days < 7 {
        return trn!(days, "{count} day ago", "{count} days ago");
    }
    locale_date(ms, &d, "yMMMd", tr("{mon} {day}, {year}"))
}

pub fn mute_lifts_at(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    let time = moment(&d).show(tr("{hour}:{minute} {ampm}"));
    if d.date_naive() == n.date_naive() {
        time
    } else {
        moment(&d).show(tr("{mon} {day}, {hour}:{minute} {ampm}"))
    }
}

fn server_hint(shared: &Arc<Mutex<Shared>>, st: &mut Shared, hint: gryt_core::server_error::Hint) {
    use gryt_core::server_error::Look;
    let tone = if hint.look == Look::Error { toasts::Tone::Bad } else { toasts::Tone::Plain };
    let id = hint.id.clone().unwrap_or_else(|| format!("refused:{}", hint.text));
    let toast = move |now: i64| {
        let mut toast = toasts::line(&id, hint.text.clone(), tone, now);
        toast.until = now + hint.for_ms;
        toast.icon = match hint.look {
            Look::Info => Some(icons::INFO_FILL),
            Look::Clock => Some(icons::CLOCK_FILL),
            _ => None,
        };
        toast
    };
    if hint.after_ms == 0 {
        return toasts::push(st, toast(now_ms()));
    }
    let (shared, wait) = (shared.clone(), hint.after_ms as u64);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        toasts::push(&mut shared.lock().expect("ui state"), toast(now_ms()));
        wake();
    });
}

// Every render asks again, so only one wake waits per moment.
fn redraw_once_at(at: i64) {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let pending = NEXT.load(std::sync::atomic::Ordering::Relaxed);
    if pending > now_ms() && pending <= at {
        return;
    }
    NEXT.store(at, std::sync::atomic::Ordering::Relaxed);
    redraw_at(Some(at as f64));
}

fn redraw_at(at: Option<f64>) {
    let Some(at) = at else { return };
    let wait = (at - now_ms() as f64).max(0.0) as u64;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        wake();
    });
}

pub fn short_month_date(ms: i64) -> String {
    local(ms).map(|d| locale_date(ms, &d, "yMMMd", tr("{mon} {day}, {year}"))).unwrap_or_default()
}

pub fn day_label(ms: i64, now: i64) -> String {
    let (Some(d), Some(n)) = (local(ms), local(now)) else { return String::new() };
    let far = || locale_date(ms, &d, "yMMMMEEEEd", tr("{weekday}, {month} {day}, {year}"));
    near_day(d.date_naive(), n.date_naive()).map_or_else(far, Into::into)
}

pub fn near_day(day: chrono::NaiveDate, today: chrono::NaiveDate) -> Option<&'static str> {
    if day == today {
        Some(tr("Today"))
    } else if today.pred_opt() == Some(day) {
        Some(tr("Yesterday"))
    } else {
        None
    }
}

pub fn local_day(ms: i64) -> Option<chrono::NaiveDate> {
    local(ms).map(|d| d.date_naive())
}

pub fn clock_at(ms: i64) -> String {
    at_pattern(ms, tr("{day} {mon} {year}, {hour24}:{minute}"))
}

pub fn at_pattern(ms: i64, pattern: &str) -> String {
    local(ms).map(|d| moment(&d).show(pattern)).unwrap_or_default()
}

#[derive(Clone)]
pub enum Hook {
    Listed,
    Created,
    Saved(String),
    Deleted(String),
}

static SIGNED_OUT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn signed_out_store(change: impl FnOnce(Option<&str>) -> Option<String>) {
    let mut stored = SIGNED_OUT.lock().expect("signed-out record");
    if let Some(next) = change(stored.as_deref()) {
        *stored = Some(next);
    }
}

fn switch_open(st: &mut Shared, next: Option<String>) -> bool {
    if let Some(id) = next.as_ref().filter(|id| st.channels.iter().any(|c| c.id == **id && (c.kind != "voice" || c.text_in_voice))) {
        last_channels::set(&st.host, id);
    }
    st.state.switch_open(next, now_ms() as f64)
}

fn jump_gone(st: &mut Shared) {
    st.pending_jump = None;
    toasts::push(st, toasts::line(JUMP_TOAST, tr("That message isn\u{2019}t there any more."), toasts::Tone::Bad, now_ms()));
}

// Toasts and the "said no" dialog are app-wide in Gryt, whichever server relayed them.
fn take_app_wide(from: &mut Shared) -> (Vec<toasts::Toast>, bool) {
    (std::mem::take(&mut from.toasts), std::mem::take(&mut from.pairing.denied))
}

fn show_app_wide(to: &mut Shared, (moved, denied): (Vec<toasts::Toast>, bool)) {
    for toast in moved {
        toasts::push(to, toast);
    }
    to.pairing.denied |= denied;
}

// chat:error carries no request id, so any refusal ends a page that's still out, channel or group.
fn fetch_refused(st: &mut Shared) {
    group_dm::fetch_refused(&st.host);
    (st.loading_older, st.loading_newer) = (false, false);
}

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

fn hang_up(st: &mut Shared, reason: &str) {
    st.status = st.state.hang_up(reason);
}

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
            failed(st, tr(wh::LOAD_FAILED));
        }
        (Hook::Created, Some(body)) => match serde_json::from_value::<wh::Webhook>(body) {
            Ok(created) => {
                st.webhooks.insert(0, created);
                toasts::push(st, toasts::line("webhooks", tr(wh::CREATED), toasts::Tone::Good, now_ms()));
            }
            Err(_) => failed(st, tr(wh::CREATE_FAILED)),
        },
        (Hook::Created, None) => failed(st, tr(wh::CREATE_FAILED)),
        (Hook::Saved(id), Some(body)) => {
            if let Some(slot) = st.webhooks.iter_mut().find(|w| w.webhook_id == id) {
                let old = serde_json::to_value(&*slot).unwrap_or_default();
                if let Ok(merged) = serde_json::from_value(wh::merge(&old, &body)) {
                    *slot = merged;
                }
            }
        }
        (Hook::Saved(_), None) => failed(st, tr(wh::SAVE_FAILED)),
        (Hook::Deleted(id), Some(_)) => {
            st.webhooks.retain(|w| w.webhook_id != id);
            st.webhook_names.remove(&id);
            toasts::push(st, toasts::line("webhooks", tr(wh::DELETED), toasts::Tone::Good, now_ms()));
        }
        (Hook::Deleted(_), None) => failed(st, tr(wh::DELETE_FAILED)),
    }
}

#[derive(Default, Clone)]
pub struct Shared {
    pub server_icon: Option<String>,
    pub server_theme: Option<String>,
    pub mls: Option<tokio::sync::mpsc::UnboundedSender<mls_desktop::Job>>,
    pub dm_search: bool,
    pub dm_info_shut: bool,
    pub dm_info_drawer: side_fold::Fold,
    pub dm_full_card: bool,
    pub info_before_call: Option<bool>,
    pub hidden_for_chat: bool,
    pub own_compare: Option<(String, String)>,
    pub compare: Option<compare_codes::Compare>,
    pub dm_archive_failed: bool,
    pub dm_copy: std::collections::HashMap<String, mls_desktop::Copy>,
    pub clear_history_confirm: bool,
    pub delete_confirm: Option<String>,
    pub own_devices: Option<Result<Vec<gryt_core::mls_driver::OwnDevice>, String>>,
    pub awaiting_link: bool,
    pub own_device_remove: Option<(String, Option<String>)>,
    pub left_fold: side_fold::Fold,
    pub right_fold: side_fold::Fold,
    pub member_faces: bool,
    pub more_menu: bool,
    pub channel_sheet: Option<channel_sheet::Page>,
    pub link: gryt_core::server_ring::Link,
    pub grace: gryt_core::reconnect_grace::ReconnectWatch,
    pub status: String,
    pub loading_since: i64,
    pub doctor_open: bool,
    doctor_reply: Arc<Mutex<Option<tokio::sync::oneshot::Sender<Result<gryt_core::protocol::VoiceGrant, String>>>>>,
    pub retry_now: Option<std::sync::Arc<tokio::sync::Notify>>,
    pub state: gryt_session::state::ServerState,
    pub replying_to: Option<Message>,
    pub chain: Option<thread_panel::Chain>,
    pub editing: Option<String>,
    pub jump_mark: Option<(String, i64)>,
    pub pending_jump: Option<String>,
    pub panel: Panel,
    pub search: search_panel::State,
    pub search_window: Option<search_window::State>,
    pub picking_for: Option<String>,
    pub picking_from: Option<String>,
    pub hovering: Option<String>,
    pub picker_group: usize,
    pub unfolded: std::collections::HashSet<String>,
    pub revealed: std::collections::HashMap<String, Vec<usize>>,
    pub lightbox: Vec<String>,
    pub lightbox_at: usize,
    pub menu: Option<ContextMenu>,
    pub row_menu: Option<sidebar_menu::Open>,
    pub server_menu: bool,
    pub plus_menu: bool,
    pub account_menu: bool,
    pub rail_menu: Option<rail_menu::Open>,
    pub list_menu: Option<gpui::Point<gpui::Pixels>>,
    pub friend_menu: Option<friend_menu::Open>,
    pub user_menu: Option<user_menu::Open>,
    pub version_status: Option<gryt_core::protocol::VersionStatus>,
    pub version_checking: bool,
    pub tile_order: Vec<String>,
    pub dragging: Option<String>,
    pub drag_handle: std::sync::Weak<Mutex<Shared>>,
    pub bubble_hover: Option<String>,
    pub capsule_card: bool,
    pub capsule_hover: (bool, bool, u64),
    pub ringing: Option<incoming_call::Ringing>,
    pub outgoing_call: Option<gryt_core::dm_call::Ring>,
    pub call_since: Option<i64>,
    pub friend_requests_open: bool,
    pub dm_open: Option<String>,
    // Mini mode's list was opened over this conversation; picking any conversation clears it.
    pub tiny_list_over: Option<String>,
    pub tiny_home: bool,
    pub tiny_drawer: Option<phone_size::Drawer>,
    pub dm_menu: Option<dm_menu::Open>,
    pub dm_message_pins: Vec<Message>,
    pub dm_reencrypt: Option<(usize, usize)>,
    pub contact_prefs: gryt_core::contact_prefs::Stored,
    pub requests_expanded: bool,
    pub friend_requests: gryt_core::contact_filter::FloodLimiter,
    pub pending_request: Option<String>,
    pub new_message_open: bool,
    pub new_message_mode: gryt_core::new_message::Mode,
    pub new_message_query: String,
    pub new_message_picked: Vec<String>,
    pub new_message_group_host: Option<String>,
    pub new_message_waiting: Option<(String, String)>,
    pub new_message_before: Option<(Vec<String>, std::collections::BTreeSet<String>)>,
    pub new_message_deadline: Option<i64>,
    pub new_message_problem: Option<String>,
    pub friend_pending: Option<(String, String, gryt_core::friend_button::Step)>,
    pub friend_request_open: Option<(String, String)>,
    pub invite_spent: bool,
    pub group_open: Option<String>,
    pub server_settings_open: bool,
    pub details: server_details::Draft,
    pub roles_draft: role_editor::RoleDraft,
    pub server_settings_tab: String,
    setup_seen: Option<String>,
    pub server_settings_page: String,
    pub card_refusal: Option<String>,
    pub discord_link_open: bool,
    pub discord_link_busy: bool,
    pub plan_why: bool,
    pub plan_usage: Option<gryt_core::cloud::Usage>,
    pub cloud_welcome_copied: bool,
    pub roles_query: String,
    pub role_editing: Option<String>,
    pub role_new: Option<gryt_core::invites::Definition>,
    pub bot_name: String,
    pub identity_confirm: Option<user_settings::IdentityConfirm>,
    pub blocked: Vec<gryt_core::report_user::BlockedPerson>,
    pub report_user: Option<gryt_core::report_user::Draft>,
    pub report_host: Option<String>,
    pub bug_report: Option<bug_report::Form>,
    pub plugins_open: bool,
    pub discord_dialog: Option<discord_import::Dialog>,
    pub discord_job: Option<gryt_core::discord_import::State>,
    pub discord_owner: Option<String>,
    pub discord_asked_dismissed: std::collections::HashSet<String>,
    pub discord_receipt: bool,
    pub claim_ask: Option<(String, Option<i64>)>,
    pub rejoin: bool,
    pub voice_deadline: Option<i64>,
    pub voice_epoch: u64,
    pub engine: &'static str,
    pub game_prompts: Vec<(String, Option<String>)>,
    pub pairing: pairing::State,
    pub linking: linking::State,
    pub first_run: first_run::State,
    pub tour: Option<tour::State>,
    pub tour_settings: Option<(String, String)>,
    pub terms_files: Vec<composer::Staged>,
    pub terms_queued: Option<Command>,
    pub whats_new: Option<whats_new::Shown>,
    pub service_banner: Option<gryt_core::service_status::Banner>,
    pub update_toast: Option<gryt_core::update_toast::Shown>,
    pub invite: Option<invite_accept::Invite>,
    pub leave_server: Option<(String, bool)>,
    // `server:leave` sent: the try and when it went; `left` once the server says it's done.
    pub leaving: Option<(u32, i64)>,
    pub left: bool,
    pub voice_fullscreen: bool,
    pub merge_confirm: Option<(String, Vec<String>)>,
    pub awaiting_approval: bool,
    pub add_server: Option<add_server::AddServer>,
    pub discovery_opened: Option<i64>,
    pub user_settings: Option<String>,
    pub user_settings_picked: Option<&'static str>,
    pub user_settings_picked_query: Option<String>,
    pub settings_drawer_open: bool,
    pub save_words: Option<Option<String>>,
    pub panels: gryt_core::server_plugins::Panels,
    pub reports_url: Option<String>,
    pub server_confirm: Option<server_confirm::Pending>,
    pub roles_menu: Option<String>,
    pub folder_move: Option<sidebar_drag::FolderMove>,
    pub folder_move_action: Option<&'static str>,
    pub follow_after_move: Option<(String, String, String, i64)>,
    pub grid_query: String,
    pub grid_compare: bool,
    pub replace_open: Option<u8>,
    pub replace_confirm: bool,
    pub replace_dialog: Option<String>,
    pub invite_draft: gryt_core::invites::Draft,
    pub webhooks: Vec<gryt_core::webhooks::Webhook>,
    pub webhooks_loading: bool,
    pub webhook_names: std::collections::HashMap<String, String>,
    pub webhook_editing: Option<String>,
    pub webhook_name_wait: u64,
    pub storage: Option<gryt_core::storage::Overview>,
    pub storage_ui: storage_tab::Ui,
    pub cloud_usage: Option<gryt_core::cloud::Usage>,
    pub discord: discord_bridge::State,
    pub group_name: String,
    pub group_made: bool,
    pub group_picked: Vec<String>,
    pub dm_seal: gryt_core::dm_privacy::Decision,
    pub dm_blocked: Vec<gryt_core::dm_privacy::Blocked>,
    pub dm_group: bool,
    pub mls_reports: bool,
    pub mls_capable: bool,
    pub dm_shown: std::collections::HashMap<String, usize>,
    pub group_plaintext: Option<group_dm::Held>,
    pub leaving_group: Option<(String, String)>,
    pub dm_peer_in_clear: Option<String>,
    pub pretend_width: Option<i64>,
    pub real_width: Option<i64>,
    pub real_height: f32,
    pub voice_sheet: bool,
    pub grip_target: Option<gryt_core::voice_grip::Stop>,
    pub grip_from: Option<f32>,
    pub voice_stop: gryt_core::voice_grip::Stop,
    pub voice_shown: Option<gryt_core::voice_grip::Stop>,
    pub alone_since: Option<i64>,
    pub voice_retries: u32,
    pub voice_retry_at: Option<i64>,
    pub alone_countdown: Option<i64>,
    pub mass_send: Option<(gryt_core::mention_bar::MassAsk, bool)>,
    pub new_marker: Option<String>,
    pub toasts: Vec<toasts::Toast>,
    pub hidden: gryt_core::hidden::HiddenAt,
    pub loaded_embeds: std::collections::HashSet<String>,
    pub dismissing_embed: Option<(String, String)>,
    pub folder_open: bool,
    pub edit_item: Option<gryt_core::sidebar::Item>,
    pub edit_kind: gryt_core::channel_kind::Kind,
    pub edit_level: gryt_core::channel_kind::Level,
    pub edit_menu: Option<sidebar_edit::Menu>,
    pub edit_page: sidebar_edit::Page,
    pub edit_poster: Option<serde_json::Value>,
    pub edit_colour: Option<String>,
    pub edit_icon: Option<&'static str>,
    pub edit_icon_at: usize,
    pub edit_ptt: bool,
    pub edit_rnnoise: bool,
    pub edit_esports: bool,
    pub edit_text_in_voice: bool,
    pub edit_bitrate: Option<i64>,
    pub edit_tags: Vec<gryt_core::forum_tags::Tag>,
    pub scope_menu: bool,
    pub create_open: bool,
    pub create_kind: gryt_core::channel_kind::Kind,
    pub create_level: Option<gryt_core::channel_kind::Level>,
    pub create_folder: Option<String>,
    pub create_after: Option<String>,
    pub create_menu: Option<create_channel::Menu>,
    pub create_tags: Vec<gryt_core::forum_tags::Tag>,
    pub collapsed: Vec<String>,
    pub import_emotes: Vec<emote_import::Row>,
    pub import_title: Option<String>,
    pub import_problem: Option<String>,
    pub import_note: Option<String>,
    pub import_fetching: bool,
    pub import_fetch: u64,
    pub importing: bool,
    pub import_open: bool,
    pub import_local: bool,
    pub emoji_skipped: Option<String>,
    pub emoji_editing: Option<String>,
    pub emoji_error: Option<String>,
    pub emoji_picks: emoji_list::Picks,
    pub emoji_selecting: bool,
    pub emoji_doomed: Vec<String>,
    pub emoji_doom: u64,
    pub poll_open: bool,
    pub poll: poll_dialog::Draft,
    pub card: Option<String>,
    pub card_who: bool,
    pub card_host: Option<String>,
    pub card_from: Option<String>,
    pub card_menu: bool,
    pub card_menu_at: usize,
    pub card_menu_keyed: bool,
    pub divider: Option<String>,
    pub host: String,
    pub secure: bool,
    pub revision: u64,
    pub peer_rtt: std::collections::HashMap<String, f32>,
    pub voice_senders: std::collections::HashMap<u64, String>,
    pub mic_devices: Vec<String>,
    pub speaker_devices: Vec<String>,
    pub fresh_mics: Vec<String>,
    pub os_mic: Option<String>,
    pub os_speaker: Option<String>,
    pub device_menu: Option<call_devices::Menu>,
    pub device_select_open: bool,
    pub mic_name: String,
    pub speaker_name: String,
    pub mic_db: f32,
    pub mic_raw_db: f32,
    pub gate_level: Option<f32>,
    pub meter_shown: f32,
    pub mic_spectrum: Vec<u8>,
    pub senders_seen: u64,
    pub to_present: bool,
    pub rail_servers: Vec<(String, String)>,
    pub emoji_servers: Vec<(String, String)>,
    pub force_remove: bool,
    pub closing: bool,
    pub muted: bool,
    pub deafened: bool,
    pub muted_before_deafen: bool,
    pub appended: u64,
    pub sends: gryt_core::send_queue::SendQueue<Command>,
    pub failed_sends: std::collections::HashSet<String>,
    pub pending_files: std::collections::HashMap<String, Vec<composer::Staged>>,
    pub returned_uploads: Vec<attach_upload::Draft>,
}

impl std::ops::Deref for Shared {
    type Target = gryt_session::state::ServerState;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl std::ops::DerefMut for Shared {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

impl Shared {
    pub fn sender_of(&self, member_id: &str) -> Option<u32> {
        if self.voice_senders.is_empty() {
            return self.members.iter().position(|m| m.id == member_id).map(|ix| ix as u32 + 1);
        }
        self.voice_senders.iter().find(|(_, u)| u.as_str() == member_id).and_then(|(id, _)| u32::try_from(*id).ok())
    }

    pub fn may_here(&self, permission: &str) -> bool {
        let channel = self.channels.iter().find(|c| Some(c.id.as_str()) == self.open.as_deref());
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| self.can(p), permission)
    }

    pub fn mention_roles(&self) -> Vec<&gryt_core::protocol::Role> {
        let dm = self.panel == Panel::Messages && self.dm_open.is_some() && self.mls.is_some();
        if dm || !gryt_core::permissions::knows(&self.catalogue, "mention_everyone") {
            return Vec::new();
        }
        let all = self.may_here("mention_everyone");
        self.roles.iter().filter(|r| all || r.mentionable).collect()
    }

    pub fn may_mention_everyone(&self) -> bool {
        let dm = self.panel == Panel::Messages && self.dm_open.is_some() && self.mls.is_some();
        !dm && gryt_core::permissions::knows(&self.catalogue, "mention_everyone") && self.may_here("mention_everyone")
    }

    pub fn foreign_emojis(&self) -> Vec<(String, Vec<custom_emoji::Custom>)> {
        if !self.external_emojis || !self.may_here("use_external_emojis") {
            return Vec::new();
        }
        self.emoji_servers.iter().map(|(base, name)| (name.clone(), custom_emoji::cache().get(base))).filter(|(_, list)| !list.is_empty()).collect()
    }

    pub fn external_emoji_url(&self, src: &str) -> Option<String> {
        if !self.external_emojis || self.file_access.is_none() || self.host.is_empty() {
            return None;
        }
        Some(self.file_access.external_emoji_url(&self.host, self.secure, src, now_ms()))
    }

    pub fn may_in_call(&self, permission: &str) -> bool {
        let channel = self.channels.iter().find(|c| Some(c.id.as_str()) == self.in_voice.as_deref());
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| self.can(p), permission)
    }

    pub fn call_media(&self) -> (bool, bool) {
        let working = self.voice_state != gryt_core::voice_lifecycle::Connection::Failed;
        (working && self.may_in_call("share_video"), working && self.may_in_call("share_screen"))
    }
}

impl Shared {
    // `status` is a line for the log that voice writes over, so it can't answer this.
    pub fn connected(&self) -> bool {
        self.link == gryt_core::server_ring::Link::Up && !self.failed
    }

    pub fn window_width(&self) -> i64 {
        self.pretend_width.or(self.real_width).unwrap_or(1600)
    }

    // Mini mode: a narrow window with a mouse, which keeps only the open channel.
    pub fn tiny(&self) -> bool {
        gryt_core::narrow_layout::is_tiny_window(self.window_width(), true)
    }

    // Mini mode in the direct messages space: the list and a conversation take turns filling the window.
    pub fn tiny_list(&self) -> bool {
        self.tiny() && self.panel == Panel::Messages && (self.dm_open.is_none() || self.tiny_list_over == self.dm_open)
    }

    pub fn middle_left(&self) -> f32 {
        let list = if self.panel == Panel::Messages { dm_space::WIDTH } else { SIDEBAR_WIDTH };
        if self.left_fold.inline() { voice_view::MIDDLE_LEFT - SIDEBAR_WIDTH + list } else { voice_view::GUTTER }
    }

    // A menu or the tour hangs off something in the drawer, so it stays open under it.
    pub fn holds_drawer(&self) -> bool {
        self.tour.is_some() || ui::stack_open()
    }

    pub fn shut_drawers(&mut self, now: i64) -> bool {
        if self.holds_drawer() {
            return false;
        }
        let mut shut = false;
        for f in [&mut self.left_fold, &mut self.right_fold, &mut self.dm_info_drawer] {
            if f.open() && !f.in_row() {
                f.shut(now);
                shut = true;
            }
        }
        shut
    }

    fn beside_chat(&self) -> bool {
        self.thread.is_some() || self.chain.is_some()
    }

    fn panel_expanded(&mut self) -> Option<&mut bool> {
        match &mut self.chain {
            Some(chain) => Some(&mut chain.expanded),
            None => self.state.thread.as_mut().map(|open| &mut open.expanded),
        }
    }

    // Picking the conversation in the sidebar leaves the panel that covers it.
    fn leave_expanded(&mut self, id: &str) {
        if self.thread.as_ref().is_some_and(|t| t.expanded && t.thread.conversation_id == id) {
            self.thread = None;
        }
        if self.chain.as_ref().is_some_and(|c| c.expanded && c.conversation_id == id) {
            self.chain = None;
        }
    }

    // What the main box, or the chain panel's, answers and edits.
    pub fn take_composing(&mut self, panel: bool) -> (Option<String>, Option<String>) {
        if !panel {
            return (self.replying_to.take().map(|m| m.message_id), self.editing.take());
        }
        let view = shown(self.clone());
        let answers = view.chain.as_ref().zip(view.thread.as_ref()).and_then(|(chain, open)| chain.answers(open));
        if let Some(chain) = &mut self.chain {
            chain.reply = None;
        }
        (answers, None)
    }

    pub fn resting_stop(&self) -> gryt_core::voice_grip::Stop {
        self.grip_target.unwrap_or(self.voice_stop)
    }

    pub fn landing(&self, at: i64) -> gryt_core::voice_grip::Stop {
        gryt_core::voice_grip::dragged_stop(at, self.grip_room(), self.call_without_chat())
    }

    pub fn voice_room(&self) -> i64 {
        self.room_beside(self.resting_stop())
    }

    fn room_beside(&self, rest: gryt_core::voice_grip::Stop) -> i64 {
        use gryt_core::{narrow_layout as nl, voice_grip as vg};
        let w = self.window_width();
        let left = self.middle_left() as i64;
        let strip = 16 + side_fold::HOVER_PX as i64 + 16;
        let widest = (w - left - strip).max(0);
        let (panel, full) = match rest {
            vg::Stop::Hidden => (0, false),
            rest => (vg::shown_width(rest, self.grip_room()), rest == vg::Stop::Full || vg::forced_full(widest)),
        };
        let mode = nl::member_list_mode(w, panel, full, if self.beside_chat() { nl::THREAD_PANEL_WIDTH } else { 0 }, self.left_fold.inline());
        (w - left - Self::members_width(mode)).max(0)
    }

    // The room at Full, where the members list is faces or gone: stops measured here stay put as the list folds.
    pub fn grip_room(&self) -> i64 {
        let w = self.window_width();
        let mode = gryt_core::narrow_layout::member_list_mode(w, 0, true, 0, self.left_fold.inline());
        (w - self.middle_left() as i64 - Self::members_width(mode)).max(0)
    }

    fn members_width(mode: gryt_core::narrow_layout::MemberListMode) -> i64 {
        use gryt_core::narrow_layout as nl;
        match mode {
            nl::MemberListMode::Full => 16 + SIDEBAR_WIDTH as i64 + 16,
            nl::MemberListMode::Avatars => 16 + nl::AVATAR_COLUMN_WIDTH + 16,
            nl::MemberListMode::None => 16 + side_fold::HOVER_PX as i64 + 16,
        }
    }

    pub fn server_call(&self) -> Option<&str> {
        let voice = |id: &&str| self.channels.iter().any(|c| c.id == *id && c.kind == "voice");
        // The panel is the call you're in; an open voice channel you've left only shows its chat.
        let open = self.open.as_deref().filter(voice).filter(|id| self.in_voice.as_deref() == Some(*id));
        let call = self.in_voice.as_deref().filter(voice).filter(|_| self.panel != Panel::Messages);
        open.or(call).filter(|_| self.voice_stop != gryt_core::voice_grip::Stop::Hidden)
    }

    // Hides the call and keeps how wide it was, so showing it again puts it back there.
    pub fn hide_call(&mut self) {
        self.keep_call_width();
        self.voice_stop = gryt_core::voice_grip::Stop::Hidden;
    }

    pub fn keep_call_width(&mut self) {
        use gryt_core::voice_grip::Stop;
        if !matches!(self.voice_stop, Stop::Hidden) && !matches!(self.voice_stop, Stop::At(px) if px <= 0) {
            self.voice_shown = Some(self.voice_stop);
        }
    }

    pub fn reopen_call(&mut self) {
        self.voice_stop = self.voice_shown.unwrap_or(gryt_core::voice_grip::Stop::At(gryt_core::voice_grip::PRESET_1));
    }

    // Hidden for its chat because the window was too narrow, the call comes back when it widens.
    pub fn restore_hidden_for_chat(&mut self) -> bool {
        use gryt_core::voice_grip::{forced_full, Stop};
        if self.voice_stop != Stop::Hidden || self.in_voice.is_none() {
            self.hidden_for_chat = false;
        }
        if !self.hidden_for_chat || forced_full(self.room_beside(Stop::At(gryt_core::voice_grip::PRESET_1))) {
            return false;
        }
        self.hidden_for_chat = false;
        self.reopen_call();
        true
    }

    // The narrowest call and the narrowest chat don't fit side by side, so one takes the middle and buttons switch them.
    pub fn too_narrow_for_both(&self) -> bool {
        use gryt_core::voice_grip::{widest, Stop, PRESET_1};
        widest(self.room_beside(Stop::At(PRESET_1))).is_none()
    }

    pub fn call_has_chat(&self) -> bool {
        !self.call_without_chat()
    }

    pub fn shows_switch_to_chat(&self) -> bool {
        self.too_narrow_for_both() && !self.voice_fullscreen && !self.voice_sheet && !self.tiny() && self.call_has_chat()
    }

    // A server call hidden in a window too narrow for both; the Messages panel goes back to it too.
    pub fn shows_switch_to_call(&self) -> bool {
        let server_call = self.in_voice.as_deref().is_some_and(|id| self.channels.iter().any(|c| c.id == id && c.kind == "voice"));
        let away = self.voice_stop == gryt_core::voice_grip::Stop::Hidden || self.panel == Panel::Messages;
        server_call && away && self.too_narrow_for_both() && !self.tiny()
    }

    // The chat a full call hides, which is what Show chat brings back; its messages stay unread until then.
    pub fn chat_under_call(&self) -> Option<&str> {
        if self.call_without_chat() || self.voice_stop == gryt_core::voice_grip::Stop::Hidden || !self.voice_full() {
            return None;
        }
        let dm = self.dm_open.as_deref().filter(|id| self.panel == Panel::Messages && self.in_voice.as_deref() == Some(*id));
        dm.or_else(|| self.server_call().and(self.open.as_deref()))
    }

    pub fn chat_badge(&self) -> Option<ChatBadge> {
        let id = self.chat_under_call()?;
        let (unread, mentions) = if self.panel == Panel::Messages { (self.unread.get(id).copied().unwrap_or(0), 0) } else { row_activity(self, false, id, 0) };
        if mentions > 0 {
            Some(ChatBadge::Mentions(mentions))
        } else {
            (unread > 0).then_some(ChatBadge::Dot)
        }
    }

    pub fn step_grip(&mut self, by: i64) {
        use gryt_core::voice_grip as grip;
        if let Some(next) = grip::step(self.voice_stop, by, self.grip_room()) {
            self.keep_call_width();
            self.voice_stop = next;
            self.hidden_for_chat |= next == grip::Stop::Hidden && self.too_narrow_for_both();
        }
    }

    pub fn drop_grip_if_too_narrow(&mut self) -> bool {
        if (self.grip_from.is_none() && self.grip_target.is_none()) || !self.too_narrow_for_both() {
            return false;
        }
        self.grip_from = None;
        if let Some(target) = self.grip_target.take() {
            self.voice_stop = target;
        }
        true
    }

    pub fn voice_full(&self) -> bool {
        self.resting_stop() == gryt_core::voice_grip::Stop::Full || self.full_whatever_the_stop()
    }

    fn full_whatever_the_stop(&self) -> bool {
        self.resting_stop() != gryt_core::voice_grip::Stop::Hidden && (gryt_core::voice_grip::forced_full(self.voice_room()) || self.call_without_chat())
    }

    pub fn members_side(&self, room: i64) -> (i64, bool) {
        gryt_core::voice_grip::members_side(self.voice_stop, self.grip_target, self.full_whatever_the_stop(), room, self.grip_room())
    }

    // What the middle shows: a call that leaves no room for the chat, or the channel that's open.
    pub fn in_view(&self) -> Option<&str> {
        self.server_call().filter(|_| self.voice_full()).or(self.open.as_deref())
    }

    // Beside a voice channel whose text chat is off there is nothing to read, so the call takes the room.
    fn call_without_chat(&self) -> bool {
        let open = self.open.as_deref().filter(|id| self.in_voice.as_deref() == Some(*id));
        open.is_some_and(|id| self.channels.iter().any(|c| c.id == id && c.kind == "voice" && !c.text_in_voice))
    }

    // A voice channel with its text chat off is only worth having open while its call is on screen. Otherwise, what to open instead.
    pub fn instead_of_silence(&self) -> Option<String> {
        let silent = self.open.as_deref().and_then(|id| self.channels.iter().find(|c| c.id == id)).filter(|c| c.kind == "voice" && !c.text_in_voice)?;
        if self.in_voice.as_deref() == Some(silent.id.as_str()) && self.voice_stop != gryt_core::voice_grip::Stop::Hidden {
            return None;
        }
        let last = last_channels::get(&self.host).filter(|id| self.channels.iter().any(|c| c.id == *id && c.kind != "voice"));
        last.or_else(|| self.channels.iter().find(|c| c.kind == "text").map(|c| c.id.clone()))
    }

    pub fn file_url(&self, file_id: &str, thumb: bool) -> Option<String> {
        sealed_files::url(file_id).or_else(|| self.server_file_url(file_id, thumb))
    }

    pub fn attachment(&self, file_id: &str) -> Option<&gryt_core::protocol::Attachment> {
        let dm = open_dm_rows(self).iter();
        let thread = self.thread.iter().flat_map(|t| t.root.iter().chain(&t.replies));
        self.messages.iter().chain(dm).chain(thread).flat_map(|m| m.files()).find(|a| a.file_id == file_id)
    }

    pub fn server_file_url(&self, file_id: &str, thumb: bool) -> Option<String> {
        if self.file_access.is_none() || self.host.is_empty() || file_id.is_empty() {
            return None;
        }
        Some(
            self.file_access
                .url(&self.host, self.secure, file_id, thumb, now_ms()),
        )
    }

    pub fn http_base(&self) -> String {
        if self.host.is_empty() {
            return String::new();
        }
        format!("{}://{}", if self.secure { "https" } else { "http" }, self.host)
    }

    pub fn preview_image_url(&self, id: &str) -> Option<String> {
        if self.file_access.is_none() || self.host.is_empty() || id.is_empty() {
            return None;
        }
        Some(
            self.file_access
                .preview_image_url(&self.host, self.secure, id, now_ms()),
        )
    }

    pub fn worn_of(&self, id: &str) -> Option<&str> {
        self.members.iter().find(|m| m.id == id)?.worn.as_deref()
    }

    pub fn avatar_url(&self, id: &str) -> Option<String> {
        if let Some(row) = self.members.iter().find(|m| m.id == id) {
            return self.file_url(row.avatar.as_deref()?, true);
        }
        let discord = self.roster.iter().find(|(_, c)| c.get("serverUserId").and_then(|v| v.as_str()) == Some(id))?.1.get("discord")?;
        self.preview_image_url(discord.get("avatarId")?.as_str().filter(|a| !a.is_empty())?)
    }

    pub fn typing_line(&self) -> Option<String> {
        self.typing_label(&self.typing)
    }

    pub fn thread_typing_line(&self) -> Option<String> {
        self.typing_label(&self.thread_typing)
    }

    fn typing_label(&self, typing: &[(String, String)]) -> Option<String> {
        let name = |(id, nickname): &(String, String)| match self.members.iter().find(|m| &m.id == id).and_then(|m| m.tag.as_deref()) {
            Some(tag) => format!("{nickname} {tag}"),
            None => nickname.clone(),
        };
        match typing.len() {
            0 => None,
            1 => Some(trf!("{name} is typing...", name = name(&typing[0]))),
            2 => Some(trf!("{names} are typing...", names = gryt_core::lang::list(&[name(&typing[0]), name(&typing[1])]))),
            _ => Some(tr("Several people are typing...").to_string()),
        }
    }
}

pub use gryt_session::state::ChannelRow;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Pins,
    Messages,
    Search,
    Settings,
    Emoji,
}

#[derive(Clone)]
pub struct ContextMenu {
    pub at: gpui::Point<gpui::Pixels>,
    pub message: String,
    pub file: Option<String>,
    pub emoji: bool,
    pub go_to: bool,
    // Opened on a row of the chain panel, not the chat's.
    pub chain: bool,
}

pub use gryt_session::state::MemberRow as Row;
pub use gryt_session::state::Overview;

pub struct Server {
    pub host: String,
    pub shared: Arc<Mutex<Shared>>,
    pub commands: UnboundedSender<Command>,
}

pub struct ActiveTarget {
    pub shared: Arc<Mutex<Shared>>,
    pub commands: UnboundedSender<Command>,
}

struct SessionArgs {
    secure: bool,
    nickname: String,
    secret: Option<String>,
    voice_grants: Option<UnboundedSender<Granted>>,
}

struct Client {
    session: SessionArgs,
    servers: Vec<Server>,
    active: usize,
    pub(crate) target: Arc<Mutex<ActiveTarget>>,
    shared: Arc<Mutex<Shared>>,
    commands: UnboundedSender<Command>,
    engine: voice::Engine,
    real_voice: bool,
    test_voice: bool,
    routed: bool,
    messages: ListState,
    doctor: doctor::Results,
    channels: gpui::ScrollHandle,
    thread_scroll: gpui::ScrollHandle,
    emoji_scroll: gpui::ScrollHandle,
    settings_rail_scroll: gpui::ScrollHandle,
    settings_page_scroll: gpui::ScrollHandle,
    settings_scroll: gpui::ScrollHandle,
    members_scroll: gpui::ScrollHandle,
    search_scroll: gpui::ScrollHandle,
    search_near_end: std::rc::Rc<std::cell::Cell<bool>>,
    listed: (Option<String>, usize, String, String, u64),
    listed_ids: Vec<String>,
    listed_host: String,
    scroll_kept: std::collections::HashMap<String, (String, gpui::Pixels, Option<String>)>,
    scroll_restore: Option<(String, gpui::Pixels, Option<String>)>,
    centre_on: Option<(usize, u8)>,
    glide_to: Option<(usize, i64, i64)>,
    older_top: Option<gpui::ListOffset>,
    older_wheel: std::rc::Rc<std::cell::Cell<bool>>,
    older_keep: Option<(String, gpui::Pixels)>,
    older_line: bool,
    jump_search: Option<(String, Option<String>, u32, i64)>,
    window_tried: Option<String>,
    scrolled_at: u64,
    landed: usize,
    fullscreen_focus: gpui::FocusHandle,
    pub card_menu_focus: gpui::FocusHandle,
    composer: gpui::Entity<composer::Composer>,
    composer_at: Option<(Arc<Mutex<Shared>>, bool, String)>,
    disk_drafts: channel_drafts::Disk,
    thread_composer: gpui::Entity<composer::Composer>,
    panel_box_at: String,
    pub(crate) card_edit: card_page::Edit,
    card_pronouns: gpui::Entity<composer::Composer>,
    card_bio: gpui::Entity<composer::Composer>,
    card_status: gpui::Entity<composer::Composer>,
    card_c1: gpui::Entity<composer::Composer>,
    card_c2: gpui::Entity<composer::Composer>,
    card_ink: gpui::Entity<composer::Composer>,
    card_icon_search: gpui::Entity<composer::Composer>,
    theme_import_input: gpui::Entity<composer::Composer>,
    recovery_input: gpui::Entity<composer::Composer>,
    backup_password_input: gpui::Entity<composer::Composer>,
    auth_issuer_input: gpui::Entity<composer::Composer>,
    auth_identity_input: gpui::Entity<composer::Composer>,
    theme_import_name: gpui::Entity<composer::Composer>,
    theme_fields: Vec<gpui::Entity<composer::Composer>>,
    card_ink_shown: std::sync::Mutex<Option<String>>,
    emoji_search: gpui::Entity<composer::Composer>,
    emoji_name: gpui::Entity<composer::Composer>,
    topic_title: gpui::Entity<composer::Composer>,
    topic_body: gpui::Entity<composer::Composer>,
    readme_title: gpui::Entity<composer::Composer>,
    readme_body: gpui::Entity<composer::Composer>,
    readme_collab: Option<readme_collab::Collab>,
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
    language_search: gpui::Entity<composer::Composer>,
    nm_find: gpui::Entity<composer::Composer>,
    search_window_field: gpui::Entity<composer::Composer>,
    invite_note: gpui::Entity<composer::Composer>,
    add_address: gpui::Entity<composer::Composer>,
    add_note: gpui::Entity<composer::Composer>,
    host_name: gpui::Entity<composer::Composer>,
    host_port: gpui::Entity<composer::Composer>,
    profile_name: gpui::Entity<composer::Composer>,
    profile_activity: gpui::Entity<composer::Composer>,
    watch_label: gpui::Entity<composer::Composer>,
    rp_name: gpui::Entity<composer::Composer>,
    _profile_blur: Vec<gpui::Subscription>,
    pub overview_fields: server_overview::Fields,
    _overview_blur: Vec<gpui::Subscription>,
    bug_message: gpui::Entity<composer::Composer>,
    discord_query: gpui::Entity<composer::Composer>,
    create_desc: gpui::Entity<composer::Composer>,
    create_tag: gpui::Entity<composer::Composer>,
    edit_tag: gpui::Entity<composer::Composer>,
    edit_icon_search: gpui::Entity<composer::Composer>,
    folder_name: gpui::Entity<composer::Composer>,
    group_name_field: gpui::Entity<composer::Composer>,
    console_field: gpui::Entity<composer::Composer>,
    focus_before_console: Option<gpui::FocusHandle>,
    edit_name: gpui::Entity<composer::Composer>,
    edit_desc: gpui::Entity<composer::Composer>,
    edit_label: gpui::Entity<composer::Composer>,
    edit_height: gpui::Entity<composer::Composer>,
    import_url: gpui::Entity<composer::Composer>,
    import_filter: gpui::Entity<composer::Composer>,
    import_names: Vec<gpui::Entity<composer::Composer>>,
    poll_question: gpui::Entity<composer::Composer>,
    poll_options: Vec<gpui::Entity<composer::Composer>>,
    effects: [f64; 9],
    audio: gryt_core::voice_effects::Audio,
    rnnoise: bool,
    esports_mode: bool,
    push_to_talk: bool,
    channel_rules: Option<(bool, bool, bool)>,
    ptt_held: bool,
    ptm_muted: bool,
    audio_select_open: bool,
    audio_device_open: Option<call_devices::Menu>,
    audio_devices_asked: bool,
    engine_restart_due: bool,
    pub(crate) test_mic: bool,
    monitor_sent: u8,
    spectrum_sent: &'static str,
    output_gain: f32,
    bitrate: i32,
    gains: std::collections::HashMap<u32, f32>,
    senders_applied: u64,
    listing: (Vec<String>, Vec<String>),
    mics_seen: Option<Vec<String>>,
    devices: Option<(Vec<String>, Vec<String>)>,
    folder_move_asked: i64,
    voice_afk: Option<gryt_core::voice_afk::VoiceAfk>,
    truly_away: gryt_core::truly_away::TrulyAway,
    deafened_away: Option<Arc<Mutex<Shared>>>,
    pub(crate) afk_minutes: u32,
    pub(crate) away_deafen: bool,
    silence: Option<gryt_core::mic_silence::SilenceWatch>,
    warned_silent: bool,
    debug: tokio::sync::mpsc::UnboundedReceiver<debug::Request>,
    actions: tokio::sync::mpsc::UnboundedSender<debug::Request>,
    new_below: u64,
    marker: (Option<String>, Option<String>, Option<i64>),
}

fn unit(db: f32) -> f32 {
    gryt_core::speaking::volume_to_level(db)
}

fn retarget(levels: &std::collections::HashMap<u32, f32>, sender: Option<u32>) -> f32 {
    sender.and_then(|id| levels.get(&id).copied()).map(unit).unwrap_or(0.0)
}

impl Client {
    fn drain_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut queued = Vec::new();
        while let Ok(request) = self.debug.try_recv() {
            queued.push(request);
        }
        for request in queued {
            use debug::Request as R;
            match request {
                R::Open(id) => self.open_channel(&id),
                R::OpenOn { host, id } => {
                    self.go_to_host(&host);
                    self.open_channel(&id);
                }
                R::MentionCard { member, anchor } => self.toggle_card_from(&member, &anchor),
                R::Send(text) => {
                    {
                        let mut st = self.shared.lock().expect("ui state");
                        if let (Panel::Messages, Some(conversation_id), Some(_)) = (st.panel, st.dm_open.clone(), st.mls.as_ref())
                            && group_dm::group(&st.host, &conversation_id).is_some()
                        {
                            let (reply_to, edit) = (st.replying_to.take().map(|m| m.message_id), st.editing.take());
                            drop(st);
                            group_dm::send(&self.shared, self.commands.clone(), group_dm::Held { conversation_id, text, reply_to, files: Vec::new(), edit, edit_files: false, asked_for: None }, false);
                            continue;
                        }
                        if let (Panel::Messages, Some(conversation_id), Some(mls)) = (st.panel, st.dm_open.clone(), st.mls.clone()) {
                            let reply_to = st.replying_to.take().map(|m| m.message_id);
                            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content: mls_desktop::message(text, reply_to), attachment_ids: Vec::new(), local: Default::default() });
                            continue;
                        }
                    }
                    let open = self.shared.lock().expect("ui state").open.clone();
                    let (editing, reply_to, thread_id) = {
                        let mut st = self.shared.lock().expect("ui state");
                        (
                            st.editing.take(),
                            st.replying_to.take().map(|m| m.message_id),
                            st.thread.as_ref().map(|o| o.thread.thread_id.clone()),
                        )
                    };
                    if let Some(conversation_id) = open {
                        self.note_wrote(&conversation_id);
                        if editing.is_none() && thread_id.is_none() {
                            leave_window(&mut self.shared.lock().expect("ui state"));
                        }
                        send_chat(&self.shared, &self.commands, match editing {
                            Some(message_id) => Command::Edit { conversation_id, message_id, text, attachments: None },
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
                        let content = gryt_core::dm_archive::Content::Edit { id: message_id, text, attachments: None };
                        let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new(), local: Default::default() });
                    } else if let Some(conversation_id) =
                        self.shared.lock().expect("ui state").open.clone()
                    {
                        let _ = self.commands.send(Command::Edit {
                            conversation_id,
                            message_id,
                            text,
                            attachments: None,
                        });
                    }
                }
                R::Delete(id) => self.delete(&id),
                R::Pin { message_id, on } => self.pin(&message_id, on),
                R::Reply(id) => self.reply_to(&id, window, cx),
                R::Search(rest) if rest.starts_with("window") => {
                    if self.shared.lock().expect("ui state").search_window.is_none() {
                        self.open_search_window(window, cx);
                    }
                    let query = rest[6..].trim().to_string();
                    self.search_window_field.update(cx, |b, cx| b.set_text_quietly(query, cx));
                }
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
                    let open = self.shared.lock().expect("ui state").open.clone();
                    if let Some(conversation_id) = open {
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
                R::Segfault => unsafe { std::ptr::null_mut::<u8>().wrapping_add(16).write_volatile(1) },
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
                        images::allow_local(&id);
                        self.open_lightbox(vec![id], 0);
                    } else {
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
                        "add" => self.take_emoji_files(vec![rest.trim().into()], cx),
                        "rename" => {
                            if let Some((from, to)) = rest.split_once(' ') {
                                self.start_renaming(from, window, cx);
                                self.emoji_name
                                    .update(cx, |f, cx| f.set_text(to.to_string(), window, cx));
                                self.rename_emoji(from, to, cx);
                            }
                        }
                        "drop" => {
                            self.shared.lock().expect("ui state").emoji_picks.selected = rest.split(',').filter(|n| !n.is_empty()).map(str::to_string).collect();
                            self.delete_picked_emoji(cx);
                        }
                        "undo" => self.toast_action("emoji-undo", &toasts::Action::UndoEmojiDelete),
                        "edit" => self.start_renaming(rest, window, cx),
                        "pick" => {
                            let paths = rest
                                .split(',')
                                .filter(|p| !p.is_empty())
                                .map(std::path::PathBuf::from)
                                .collect();
                            self.take_emoji_files(paths, cx);
                        }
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
                R::Grip => self.cycle_voice_stop(),
                R::GripAt(what) => match what.split_once(' ') {
                    Some(("drag", x)) => {
                        if let Ok(at) = x.trim().parse::<f32>() {
                            let left = self.shared.lock().expect("ui state").middle_left();
                            self.grip_dragged(at + left + 8.0);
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
                        "askmove" => {
                            let (channel_id, folder_id) = arg.split_once(' ').unwrap_or((arg, ""));
                            self.shared.lock().expect("ui state").folder_move = Some(sidebar_drag::FolderMove {
                                order: Vec::new(),
                                item_id: String::new(),
                                channel_id: channel_id.into(),
                                folder_id: folder_id.into(),
                                from: None,
                                before: Vec::new(),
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
                    "language add" => language_add::open(),
                    "language open" => select::open("language"),
                    other if other.starts_with("language remove ") => language::remove(&other[16..]),
                    other if other.starts_with("language ") => language::set(&other[9..]),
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
                        Some(("presence", verb)) => rich_presence_page::verb(self, verb.trim(), window, cx),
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
                    } else if rest.trim() == "fail" {
                        if let Some(s) = self.shared.lock().expect("ui state").add_server.as_mut() {
                            s.draft.error = tr(gryt_core::hosted_servers::CREATE_FAILED).into();
                        }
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
                #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                R::Camera(on) => self.set_camera(on),
                #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
                R::Camera(_) => {}
                R::Framing(x, y) => {
                    let _ = self.call_server().1.send(Command::Framing { x, y });
                }
                R::Animate(ms) => {
                    let ms: i64 = ms.trim().parse().unwrap_or(1000);
                    ANIMATE_UNTIL.store(now_ms() + ms, std::sync::atomic::Ordering::Relaxed);
                }
                R::Volume(rest) => {
                    if let [id, n] = rest.split_whitespace().collect::<Vec<_>>()[..] {
                        self.set_user_volume(id, n.parse().ok());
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
                        if name == "ptm" {
                            return Some(hotkeys::PTM);
                        }
                        gryt_core::hotkeys::ACTIONS.iter().position(|(a, _, _)| *a == name)
                    };
                    match words.as_slice() {
                        ["listen", a] => hotkeys::listen(index(a)),
                        [how @ ("down" | "up" | "tap"), a] => {
                            if let Some(i) = index(a) {
                                let events: Vec<(usize, bool)> = match *how { "down" => vec![(i, true)], "up" => vec![(i, false)], _ => vec![(i, true), (i, false)] };
                                global_hotkeys::inject(&events);
                            }
                        }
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
                    Ok(k) => window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(k, cx);
                    }),
                    Err(e) => println!("press    {e:?}"),
                },
                R::Focused => {
                    let root = text_select::root_focus();
                    let f = window.focused(cx);
                    println!("focused  {:?} root={}", f, f.is_some() && f == root);
                }
                R::Click(x, y) => window.defer(cx, move |window, cx| {
                    let position = gpui::point(gpui::px(x), gpui::px(y));
                    let down = gpui::MouseDownEvent { button: gpui::MouseButton::Left, position, modifiers: Default::default(), click_count: 1, first_mouse: false };
                    let up = gpui::MouseUpEvent { button: gpui::MouseButton::Left, position, modifiers: Default::default(), click_count: 1 };
                    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: None, modifiers: Default::default() }), cx);
                    window.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
                    window.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
                }),
                R::Mouse(kind, x, y) => window.defer(cx, move |window, cx| {
                    let (position, button) = (gpui::point(gpui::px(x), gpui::px(y)), gpui::MouseButton::Left);
                    let event = match kind.as_str() {
                        "mdown" => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, modifiers: Default::default(), click_count: 1, first_mouse: false }),
                        "mup" => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, modifiers: Default::default(), click_count: 1 }),
                        _ => gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: Some(button), modifiers: Default::default() }),
                    };
                    window.dispatch_event(event, cx);
                }),
                R::Wheel(x, y, dy) => window.defer(cx, move |window, cx| {
                    let position = gpui::point(gpui::px(x), gpui::px(y));
                    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: None, modifiers: Default::default() }), cx);
                    let delta = gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(dy)));
                    window.dispatch_event(gpui::PlatformInput::Scroll(gpui::ScrollEvent { position, delta, ..Default::default() }), cx);
                }),
                R::UserSettings(rest) => {
                    if let Some(y) = rest.trim().strip_prefix("scroll ").and_then(|y| y.trim().parse::<f32>().ok()) {
                        self.settings_page_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(-y)));
                        return;
                    }
                    let mut st = self.shared.lock().expect("ui state");
                    if let Some(query) = rest.strip_prefix("hit ") {
                        user_settings::pick_first(&mut st, query);
                        return;
                    }
                    let (tab, open) = match rest.trim().strip_suffix(" open") {
                        Some(tab) => (tab.trim(), true),
                        None => (rest.trim(), false),
                    };
                    st.settings_drawer_open = open;
                    st.user_settings = match tab {
                        "off" => None,
                        "" => Some(String::new()),
                        tab => Some(tab.to_string()),
                    };
                }
                R::LeaveServer(rest) if rest.trim() == "confirm" => {
                    let open = self.shared.lock().expect("ui state").leave_server.take();
                    match open {
                        Some((host, true)) => self.leave_server(&host),
                        Some((host, false)) => self.remove_servers(&[host]),
                        None => {}
                    }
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
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                        ["check"] => return updater::check_now(),
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                        ["restart"] => return updater::restart_now(),
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                        ["auto", on] => return updater::set_auto_update(*on == "on"),
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                        ["beta", on] => return updates_page::ask_beta(*on == "on"),
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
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
                R::WhatsNew(rest) if rest.trim() == "checking" => self.shared.lock().expect("ui state").version_checking = true,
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
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.trim() {
                        "off" => st.tour = None,
                        "escape" => tour::escape(&mut st),
                        "owner" => tour::start_owner(&mut st),
                        "welcome" => tour::welcome_owner(&mut st),
                        arg => {
                            tour::start(&mut st);
                            if let (Ok(n), Some(t)) = (arg.parse::<usize>(), st.tour.as_mut()) {
                                tour::go_to(t, n.max(1) - 1);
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
                            st.first_run.settled = None;
                        }
                        "welcome" => st.first_run.welcome = true,
                        "off" => {
                            if st.first_run.welcome {
                                first_run::complete_welcome(&mut st);
                            }
                            st.first_run.settled.get_or_insert(now);
                        }
                        _ => println!("firstrun usage: firstrun splash [slow|down|offline] | welcome | off"),
                    }
                }
                R::Link(rest) => {
                    use gryt_core::pairing_steps::Step;
                    use linking::{Approver, Device, NewDevice};
                    let now = now_ms();
                    let mut st = self.shared.lock().expect("ui state");
                    let (side, rest) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    let (verb, arg) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                    if side == "new" && matches!(verb, "run" | "match" | "mismatch") {
                        drop(st);
                        match verb {
                            "run" => pairing_run::start_link(self),
                            "match" => pairing_run::link_matched(self),
                            _ => pairing_run::stop_link("mismatch"),
                        }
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
                        ("new", "comparing") => l.link = Some(NewDevice::Comparing { emoji: linking::sample_emoji(), deadline: now + 60_000, matched: false }),
                        ("new", "other") => l.link = Some(NewDevice::OtherIdentity { deadline: now + 60_000 }),
                        ("new", "signing") => {
                            l.reach(Step::SigningIn, |s| s.account = Some("sam".into()));
                            l.link = Some(NewDevice::SigningIn);
                        }
                        ("new", "joining") => {
                            l.reach(Step::Joining, |s| s.servers = Some((1, arg.parse().unwrap_or(3))));
                            l.link = Some(NewDevice::Joining);
                        }
                        ("new", "linked" | "done") => {
                            let done = verb == "done";
                            l.replaces = if arg == "replaces" { 1 } else { 0 };
                            l.history = Some(history(done));
                            l.reach(if done { Step::Done } else { Step::Messages }, |s| s.history = Some(history(done)));
                            l.link = Some(NewDevice::Linked { done });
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
                        ("approve", "signing") => {
                            l.reach(Step::SigningIn, |_| {});
                            l.approve = Some(Approver::SigningIn("Pixel 8".into()));
                        }
                        ("approve", "browser") => l.approve = Some(Approver::Browser("Pixel 8".into())),
                        ("approve", "ready") => {
                            l.reach(Step::Joining, |_| {});
                            l.approve = Some(Approver::WaitingReady("Pixel 8".into()));
                        }
                        ("approve", "adding") => {
                            l.reach(Step::Chats, |s| s.chats = Some((3, 8)));
                            l.approve = Some(Approver::Adding { name: "Pixel 8".into(), done: 3, total: 8 });
                        }
                        ("approve", "sending") => {
                            l.history = Some(history(false));
                            l.reach(Step::Messages, |s| s.history = Some(history(false)));
                            l.approve = Some(Approver::Sending("Pixel 8".into()));
                        }
                        ("approve", "done") => {
                            l.history = Some(history(true));
                            l.reach(Step::Done, |s| s.history = Some(history(true)));
                            l.approve = Some(Approver::Done { name: "Pixel 8".into(), failed: arg.parse().unwrap_or(0) });
                        }
                        ("approve", "ended") => l.approve = Some(Approver::Ended(if arg.is_empty() { "unknown_code".into() } else { arg.into() })),
                        ("approve", "failure") => l.approve = Some(Approver::Failure("Couldn't reach the linking service.".into())),
                        (_, "off") | ("off", _) => {
                            linking::over();
                            *l = linking::State::default();
                        }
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
                        ["open", on] => self.pick_overview("join", if on == "on" { "open" } else { "invite" }),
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
                        ["list"] => {
                            let st = self.shared.lock().expect("ui state");
                            for w in &st.webhooks {
                                let editing = st.webhook_editing.as_deref() == Some(w.webhook_id.as_str());
                                println!("webhook  {} {:?} typed {:?} editing {editing}", w.webhook_id, w.display_name, st.webhook_names.get(&w.webhook_id));
                            }
                        }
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
                        ("discard", _) => self.discard_new_role(cx),
                        (_, name) => {
                            let f = self.overview_fields.role_name.clone();
                            f.update(cx, |f, cx| f.set_text_quietly(name.to_string(), cx));
                            self.commit_role_name(cx);
                        }
                    }
                }
                R::Role(rest) => match rest.trim() {
                    "none" | "" => self.shared.lock().expect("ui state").role_editing = None,
                    which => self.edit_role(which, cx),
                },
                R::Readme(rest) => self.debug_readme(&rest, window, cx),
                R::Overview(rest) if rest.trim().starts_with("clearicon") => match rest.trim() {
                    "clearicon yes" => self.clear_icon(),
                    _ => self.shared.lock().expect("ui state").overview.confirm_clear_icon = true,
                },
                R::Overview(rest) if rest.trim().starts_with("iconfile ") => {
                    let path = std::path::Path::new(rest.trim()[9..].trim());
                    match std::fs::read(path) {
                        Ok(bytes) => self.upload_icon(path.file_name().unwrap_or_default().to_string_lossy().into_owned(), bytes),
                        Err(e) => println!("overview {e}"),
                    }
                }
                R::Overview(rest) if rest.trim().starts_with("scene ") => self.pick_invite_scene(rest.trim()[6..].trim()),
                R::Overview(rest) if rest.trim().starts_with("bannerfile ") => self.send_server_picture(server_pictures::Which::Banner, std::path::Path::new(rest.trim()[11..].trim())),
                R::Overview(rest) if rest.trim().starts_with("backgroundfile ") => self.send_server_picture(server_pictures::Which::InviteBackground, std::path::Path::new(rest.trim()[15..].trim())),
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
                    ["close"] => self.close_server_settings(cx),
                    ["scroll", y] => {
                        let y: f32 = y.parse().unwrap_or(0.0);
                        self.settings_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(-y)));
                    }
                    ["perms", ref names @ ..] => {
                        let mut st = self.shared.lock().expect("ui state");
                        st.permissions =
                            names.iter().map(|n| (*n).to_string()).collect();
                        st.permissions_known = true;
                    }
                    ["discord", ref rest @ ..] => self.discord_debug(rest, cx),
                    ["discordlink", ref rest @ ..] => self.discord_link_debug(rest, cx),
                    ["drawer"] => self.shared.lock().expect("ui state").settings_drawer_open = true,
                    ["planwhy"] => self.shared.lock().expect("ui state").plan_why = true,
                    ["plan", mode] => self.shared.lock().expect("ui state").plan_mode = Some(mode.to_string()),
                    ["cloud", ref json @ ..] => {
                        let usage = gryt_core::cloud::usage_from(json.join(" ").as_bytes());
                        let mut st = self.shared.lock().expect("ui state");
                        st.plan_usage = usage.clone();
                        st.cloud_usage = usage;
                    }
                    ["storage", "files", ref rest @ ..] => self.files_debug(rest, cx),
                    ["storage", ref rest @ ..] => self.storage_debug(rest),
                    ["at", tab, page] => {
                        self.open_server_settings(tab, cx);
                        self.set_server_settings_tab(tab, page, cx);
                    }
                    ["unknown"] => {
                        let mut st = self.shared.lock().expect("ui state");
                        st.permissions.clear();
                        st.permissions_known = false;
                    }
                    [tab] => {
                        self.open_server_settings(tab, cx);
                        let (tab, page) = {
                            let st = self.shared.lock().expect("ui state");
                            (st.server_settings_tab.clone(), st.server_settings_page.clone())
                        };
                        self.set_server_settings_tab(&tab, &page, cx);
                    }
                    [] => self.open_server_settings("overview", cx),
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
                    ["commit", ..] => {
                        let typed = rest.trim_start().trim_start_matches("commit").trim().to_string();
                        self.commit_open_group_name(&typed);
                    }
                    _ => println!("group    usage: open <id>|name <text>|add <id>|leave|close"),
                },
                R::Seal(rest) => {
                    use gryt_core::dm_privacy::{Blocked, Decision};
                    let parts: Vec<&str> = rest.split_whitespace().collect();
                    match parts[..] {
                        ["send-anyway"] => {
                            let held = self.shared.lock().expect("ui state").group_plaintext.take();
                            if let Some(held) = held {
                                group_dm::send(&self.shared, self.commands.clone(), held, true);
                            }
                        }
                        ["blocked", ref kinds @ ..] => {
                            let mut st = self.shared.lock().expect("ui state");
                            st.dm_blocked = kinds
                                .iter()
                                .filter_map(|k| match *k {
                                    "changed" => Some(Blocked::Changed),
                                    "unusable" => Some(Blocked::Unusable),
                                    "no-key" => Some(Blocked::NoKey),
                                    "own-key" => Some(Blocked::OwnKey),
                                    "conflict" => Some(Blocked::Conflict),
                                    "claimed" => Some(Blocked::Claimed),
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
                    ["open"] => self.open_new_message(window, cx),
                    ["close"] => self.close_new_message(),
                    ["create"] => self.create_group(),
                    ["mode", which] => self.set_new_message_mode(which == "group"),
                    ["find", ..] => {
                        self.set_new_message_query(rest.trim_start().trim_start_matches("find").trim(), cx)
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
                    ["fake"] => self.fake_friends(),
                    [action, id] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.friend_action(&host, action, id);
                    }
                    _ => println!("friend   usage: friend list|fake|<action> <id>"),
                },
                R::Contact(rest) => match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    ["requests"] => self.toggle_requests(),
                    ["answer", id, yes] => {
                        let host = self.shared.lock().expect("ui state").host.clone();
                        self.answer_message_request(&host, id, yes == "accept");
                    }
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
                R::Dm(rest) if rest.trim() == "back" => self.back_to_tiny_list(),
                R::Dm(rest) => match rest.split_once(' ') {
                    Some(("select", id)) => self.open_dm(id.trim()),
                    Some(("failed", text)) => {
                        let mut st = self.shared.lock().expect("ui state");
                        let (me, open) = (st.me.clone(), st.open.clone().unwrap_or_default());
                        let id = format!("failed-{}", st.messages.len());
                        let row = serde_json::json!({ "conversationId": open, "messageId": id, "senderServerUserId": me, "senderNickname": "me", "text": text.trim(), "createdAt": now_ms(), "failed": true });
                        if let Ok(m) = serde_json::from_value(row) {
                            st.messages.push(m);
                        }
                    }
                    Some(("info", _)) => dm_info::toggle(&mut self.shared.lock().expect("ui state")),
                    Some(("theme", id)) => dm_theme_sheet::pick(gryt_core::dm_theme::preset(id.trim()).map(gryt_core::dm_theme::of_preset)),
                    Some(("themes", "off")) => dm_theme_sheet::close(),
                    Some(("themes", _)) => self.open_dm_theme(),
                    Some(("picture", path)) => {
                        let (mode, path) = path.trim().strip_prefix("dark ").map_or((gryt_core::dm_theme::Mode::Light, path.trim()), |p| (gryt_core::dm_theme::Mode::Dark, p));
                        theme_pictures::add(&self.shared, mode, path.into());
                    }
                    Some(("wear", _)) => theme_pictures::wear(self, cx),
                    Some(("make", to)) => dm_theme_custom::open(dm_theme_sheet::draft().as_ref(), "Otter".into(), dm_theme_custom::Pane::Pictures, to == "server"),
                    Some(("hide", id)) => self.hide_dm(id.trim()),
                    Some(("asks", on)) => self.show_friend_requests(on.trim() == "on"),
                    Some(("pin", id)) => {
                        let st = self.shared.lock().expect("ui state");
                        let pin = gryt_core::dm_rows::Pin {
                            host: st.host.clone(),
                            server_user_id: st.me.clone(),
                            conversation_id: id.trim().to_string(),
                        };
                        dm_menu::change_pins(|p| p.set(&pin, !p.is_pinned(&pin)));
                    }
                    Some(("open", who)) => {
                        self.note_opening(who.trim());
                        let _ = self.commands.send(Command::OpenDirectMessage {
                            target_server_user_id: who.trim().to_string(),
                        });
                    }
                    _ => {
                        let _ = self.commands.send(Command::ListDirectMessages);
                    }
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
                R::VoiceFail(why) => {
                    let mut st = self.shared.lock().expect("ui state");
                    st.voice_error = Some(if why.is_empty() {
                        "reconnect-failed".to_string()
                    } else {
                        why
                    });
                }
                R::Console(line) => {
                    log_console::run(&line, window, cx);
                    self.console_field.update(cx, |f, cx| f.clear(window, cx));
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
                            expires_at: i64::MAX,
                        });
                    }
                }
                R::Tiles(which) => tile_picker::show_layout(tile_picker::layout_from(which.trim())),
                R::Alone(rest) => {
                    *SFU_ALONE_SECONDS.lock().expect("alone") = rest.trim().parse().ok();
                    let mut st = self.shared.lock().expect("ui state");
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
                    if rest.trim() == "switch" {
                        sidebar_menu::open_slot(sidebar_menu::ACCOUNTS);
                    }
                }
                R::PlusMenu(rest) => {
                    let mut st = self.shared.lock().expect("ui state");
                    match rest.split_once(' ') {
                        Some(("stage", paths)) => {
                            drop(st);
                            let paths = paths.split(',').map(std::path::PathBuf::from).collect();
                            self.composer.update(cx, |c, cx| c.stage(paths, cx));
                        }
                        _ if rest.trim() == "submit" => {
                            drop(st);
                            self.composer.update(cx, |c, cx| c.submit_now(window, cx));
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
                        "older" => self.thread_scrolled(),
                        "attach" => self.choose_attachments(self.thread_composer.clone(), cx),
                        "reply" => self.reply_from(true, rest.trim(), window, cx),
                        "stage" => self.thread_composer.update(cx, |c, cx| c.stage(vec![rest.trim().into()], cx)),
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
                        "page" => {
                            use sidebar_edit::Page;
                            let page = match rest.trim() {
                                "voice" => Page::Voice,
                                "look" => Page::Look,
                                "notifications" => Page::Notifications,
                                "permissions" => Page::Permissions,
                                _ => Page::Overview,
                            };
                            self.shared.lock().expect("ui state").edit_page = page;
                        }
                        "level" => {
                            if let Some((_, l)) = gryt_core::channel_kind::LEVELS.iter().find(|(_, l)| l.wire() == rest.trim()) {
                                self.shared.lock().expect("ui state").edit_level = *l;
                            }
                        }
                        "bitrate" => self.pick_edit_option(
                            sidebar_edit::Menu::Bitrate,
                            (rest.trim() != "default").then(|| rest.trim().to_string()),
                        ),
                        "menu" => {
                            let which = match rest.trim() {
                                "bitrate" => Some(sidebar_edit::Menu::Bitrate),
                                "icon" => Some(sidebar_edit::Menu::Icon),
                                _ => None,
                            };
                            self.shared.lock().expect("ui state").edit_menu = which;
                        }
                        "lookfile" => channel_look::upload_media(self, std::path::Path::new(rest.trim())),
                        "looksave" => channel_look::save(self),
                        "lookcancel" => channel_look::cancel(self),
                        "iconsearch" => {
                            let field = self.edit_icon_search.clone();
                            field.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx));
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
                                self.click_scope_cell(role, permission, cx);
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
                        "readme" => Kind::Readme,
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
                        "open" => self.shared.lock().expect("ui state").import_open = true,
                        "clear" => self.clear_import(window, cx),
                        "close" => self.close_import(window, cx),
                        "scroll" => emote_import::scroll_to(rest.trim().parse().unwrap_or(0.0)),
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
                        "play" => {
                            if let Some((m, u)) = rest.split_once(' ') {
                                crate::webview::play(gryt_core::embeds::dismissal_key(m, u));
                            }
                        }
                        "drop" => st.dismissing_embed = rest.split_once(' ').map(|(m, u)| (m.to_string(), u.to_string())),
                        "auto" => prefs::set(&prefs::AUTO_LOAD_EMBEDS, rest != "off"),
                        _ => {}
                    }
                }
                R::Doctor => self.run_doctor(),
                R::PollPost => self.post_poll(window, cx),
                R::Format(name) => {
                    use gryt_core::format_bar::Format;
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
                R::Menu { message, file, at } => {
                    let (x, y) = at.unwrap_or((420.0, 300.0));
                    self.open_menu(gpui::point(px(x), px(y)), &message, file);
                }
                R::Type(text) => {
                    let (picking, settings, words) = {
                        let st = self.shared.lock().expect("ui state");
                        (st.picking_for.is_some(), st.user_settings.is_some() || you::is_open(), st.pairing.words)
                    };
                    let focused = [self.recovery_input.clone(), self.backup_password_input.clone(), self.theme_import_input.clone(), self.language_search.clone(), self.auth_issuer_input.clone(), self.auth_identity_input.clone(), self.add_address.clone(), self.profile_name.clone(), self.profile_activity.clone(), self.overview_fields.name.clone(), self.overview_fields.upload.clone(), self.overview_fields.role_name.clone()].into_iter().chain(self.composer.read(cx).link_field.clone()).find(|f| f.read(cx).focus_handle.is_focused(window));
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
                    let held = ["press", "hold", "release"].iter().position(|w| at.starts_with(w));
                    let input = if let (Some(step), &[x, y]) = (held, &n[..]) {
                        let (position, button) = (gpui::point(px(x), px(y)), gpui::MouseButton::Left);
                        Some(match step {
                            0 => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }),
                            1 => gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: Some(button), modifiers: Default::default() }),
                            _ => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: 1, ..Default::default() }),
                        })
                    } else { match n[..] {
                        [x, y, lines] if at.contains("wheel") => Some(gpui::PlatformInput::Scroll(gpui::ScrollEvent { position: gpui::point(px(x), px(y)), delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -lines)), ..Default::default() })),
                        [x, y, dy] if at.contains("scroll") => Some(gpui::PlatformInput::Scroll(gpui::ScrollEvent { position: gpui::point(px(x), px(y)), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-dy))), ..Default::default() })),
                        [x, y, delta] => Some(gpui::PlatformInput::Pinch(gpui::PinchEvent { position: gpui::point(px(x), px(y)), delta, ..Default::default() })),
                        [x, y] => Some(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: gpui::point(px(x), px(y)), pressed_button: None, modifiers: Default::default() })),
                        _ => None,
                    } };
                    if let Some(input) = input {
                        window.defer(cx, move |window, cx| {
                            window.dispatch_event(input, cx);
                        });
                    }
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
                    if let ([x, y], true) = (&n[..], at.trim_end().ends_with("click")) {
                        let position = gpui::point(px(*x), px(*y));
                        let button = if at.contains("right") { gpui::MouseButton::Right } else { gpui::MouseButton::Left };
                        window.defer(cx, move |window, cx| {
                            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
                        });
                    }
                }
                R::VoiceNote(what) => self.voice_note(what.trim(), window, cx),
                R::Older => self.load_older(),
                R::Newer => self.load_newer(),
                R::Present => self.jump_to_present(),
                R::JoinVoice(id) => self.join_voice(&id),
                R::LeaveVoice => self.hang_up(),
                R::Mute(on) => self.set_muted(on),
                R::Deafen(on) => self.set_deafened(on),
                R::Away(word) => os_away::pretend(&word),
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
        for server in self.servers.iter().filter(|s| !Arc::ptr_eq(&s.shared, &self.shared)) {
            let carried = take_app_wide(&mut server.shared.lock().expect("ui state"));
            if !carried.0.is_empty() || carried.1 {
                show_app_wide(&mut self.shared.lock().expect("ui state"), carried);
            }
        }
        let opened = {
            let mut st = self.shared.lock().expect("ui state");
            if !st.toasts.is_empty() {
                friend_button::settle_toasts(&mut st, now_ms());
                toasts::expire(&mut st, now_ms());
            }
            tour::tick(&mut st);
            if tour::take_owner_seen() {
                let _ = self.commands.send(Command::SeeTip(gryt_core::tour::OWNER_TIP));
            }
            let opened = if st.new_message_deadline.is_some() { settle_new_message(&mut st) } else { None };
            if !st.report_waiting.is_empty() {
                for _ in st.report_waiting.expired(now_ms()) {
                    let line = toasts::line(
                        "report-user",
                        tr(gryt_core::report_user::TOO_OLD),
                        toasts::Tone::Bad,
                        now_ms(),
                    );
                    toasts::push(&mut st, line);
                }
            }
            opened
        };
        if let Some(id) = opened {
            self.open_dm(&id);
        }
        {
            let live = self.real_voice && self.routed;
            let engine = match self.voice_state() {
                VoiceState::Flowing => "voice engine live",
                VoiceState::Spawned => "engine idle, no route",
                VoiceState::Synthetic => "halos simulated",
            };
            self.shared.lock().expect("ui state").engine = engine;
            let call = self.call_server().0;
            let mut st = call.lock().expect("ui state");
            if live
                && gryt_core::voice_lifecycle::peer_connected_settles(st.voice_state)
            {
                st.voice_state = gryt_core::voice_lifecycle::Connection::Connected;
                sounds::voice(sounds::Voice::Connect);
            }
            let held = self.test_voice && st.voice_state == gryt_core::voice_lifecycle::Connection::Connected;
            let running = st.in_voice.is_some() && (live || held);
            drop(st);
            settle_call_clocks(&self.servers, &call, running, now_ms());
        }
        if self.sending_open() != SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
            self.apply_sending();
        }
        if self.output_now().to_bits() != OUTPUT_SENT.load(std::sync::atomic::Ordering::Relaxed) {
            self.apply_output();
        }
        self.tick_alone();
        self.tick_peer_sounds();
        self.tick_hang_ups();
        self.tick_removals();
        self.tick_voice_retry();
        self.tick_voice_life();
        self.tick_lost_permissions();
        {
            let mut st = self.shared.lock().expect("ui state");
            if !st.call_bubbles.bubbles.is_empty() || !st.call_bubbles.typing.is_empty() {
                st.call_bubbles.expire(now_ms());
            }
        }
        let in_call = self.call_server().0.lock().expect("ui state").in_voice.is_some();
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
        self.tick_truly_away(in_call);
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
        if self.devices.is_none() {
            self.devices = Some(Default::default());
            self.ask_devices();
        }
        let on_audio = {
            let mut st = self.shared.lock().expect("ui state");
            if let Some((mics, speakers)) = self.devices.as_ref().filter(|(m, s)| st.mic_devices != *m || st.speaker_devices != *s) {
                (st.mic_devices, st.speaker_devices) = (mics.clone(), speakers.clone());
            }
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
                self.engine_restart_due = true;
            } else {
                self.engine.send(&format!("mic {mic}"));
            }
        }
        if self.engine_restart_due && voice::restart_allowed() {
            self.engine_restart_due = false;
            self.restart_engine();
        }
        let in_call = self.shared.lock().expect("ui state").in_voice.is_some();
        let monitor = match (on_audio, self.test_mic, in_call) {
            (true, true, _) => 2,
            (true, false, false) => 1,
            _ => 0,
        };
        if monitor != self.monitor_sent {
            self.monitor_sent = monitor;
            self.engine.send(&format!("monitor {monitor}"));
            self.apply_sending();
            if monitor == 0 {
                let mut st = self.shared.lock().expect("ui state");
                st.gate_level = None;
                st.meter_shown = 0.0;
            }
        }
        let spectrum = match (on_audio, self.esports_mode) {
            (false, _) => "spectrum 0",
            (true, false) => "spectrum 256 0.8",
            (true, true) => "spectrum 128 0.3",
        };
        if spectrum != self.spectrum_sent {
            self.spectrum_sent = spectrum;
            self.engine.send(spectrum);
            self.shared.lock().expect("ui state").mic_spectrum.clear();
        }
        self.audio_devices_asked = on_audio;
    }

    fn poll_engine(&mut self) {
        let before = voice_moved::Snap::of(&self.shared.lock().expect("ui state"));
        let mut levels: Option<std::collections::HashMap<u32, f32>> = None;
        let mut rtt: Option<std::collections::HashMap<u32, f32>> = None;
        let mut mine: Option<f32> = None;
        let mut helper_exited = false;
        while let Ok(line) = self.engine.rx.try_recv() {
            let r = match line {
                voice::Line::Report(r) => r,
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
                st.mic_spectrum = r.spectrum.clone();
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
                        self.warned_silent = true;
                        let mut st = self.shared.lock().expect("ui state");
                        let mut toast = toasts::line(ms::TOAST_ID, tr(ms::TOAST_TEXT), toasts::Tone::Plain, now_ms());
                        toast.until = now_ms() + ms::TOAST_MS;
                        toast.stacked = true;
                        toast.icon = Some(icons::MICROPHONE_SLASH_FILL);
                        toast.action = Some((tr(ms::OPEN_SETTINGS).into(), toasts::Action::SoundSettings));
                        toast.second = Some((tr(ms::DONT_SHOW_AGAIN).into(), toasts::Action::SilenceMicWarning));
                        toasts::push(&mut st, toast);
                    }
                    Some(false) => toasts::dismiss(&mut self.shared.lock().expect("ui state"), ms::TOAST_ID),
                    _ => {}
                }
            }
            log_console::voices_on(r.route);
            if r.route >= 0 && self.real_voice && !self.routed && takes_route(&self.call_server().0.lock().expect("ui state")) {
                self.routed = true;
                println!("routed   address {} answered, mic {:.1} dBFS", r.route, r.mic_db);
            }
            call_stats::note_rtt(&r.rtt);
            call_stats::note_worst(&r.rtt, &r.buffered);
            call_stats::note_concealed(&r.concealed);
            call_stats::note_devices(r.device_ms);
            rtt = Some(r.rtt.clone());
            levels = Some(r.levels.clone());
            mine = Some(if r.mic_speaking { unit(r.mic_db) } else { 0.0 });
        }
        if helper_exited && tray::session_ending() {
            eprintln!("engine   helper exited as the session ends");
        } else if helper_exited {
            eprintln!("engine   helper exited");
            self.restart_engine();
        }
        let call = self.call_server().0;
        let gains = {
            let call = call.lock().expect("ui state");
            (call.senders_seen != self.senders_applied).then(|| {
                let volumes = crate::prefs::user_volumes();
                let gains = volumes.keys().filter_map(|m| Some((call.sender_of(m)?, gryt_core::user_store::user_volume_gain(&volumes, m)))).collect();
                (call.senders_seen, gains)
            })
        };
        if let Some((seen, gains)) = gains {
            self.senders_applied = seen;
            self.gains = gains;
            let line = self.gains_line();
            self.engine.send(&format!("gains {line}"));
        }
        let mut shared = self.shared.lock().expect("ui state");
        let senders: Vec<Option<u32>> = shared.members.iter().map(|m| shared.sender_of(&m.id)).collect();
        if let Some(rtt) = rtt {
            let by_member = shared.members.iter().zip(&senders).filter_map(|(m, id)| Some((m.id.clone(), *rtt.get(&(*id)?)?))).collect();
            shared.peer_rtt = by_member;
        }
        let me = shared.me.clone();
        for (row, id) in shared.members.iter_mut().zip(senders) {
            if let Some(levels) = &levels {
                // The engine only reports senders it receives, so our own row follows the mic.
                row.target = match mine { Some(level) if row.id == me => level, _ => retarget(levels, id) };
            }
            row.level = gryt_core::speaking::smooth(row.level, row.target);
        }
        if before.moved(&voice_moved::Snap::of(&shared)) {
            wakeups::wake_topics(wakeups::topic::VOICE);
        }
    }

    pub fn add_server(&mut self, host: &str, invite: Option<String>) {
        let ix = self.add_server_quietly(host, invite);
        self.switch_to(ix);
    }

    pub fn add_server_quietly(&mut self, host: &str, invite: Option<String>) -> usize {
        let host = gryt_core::invites::normalize_host(host);
        if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
            return ix;
        }
        let contact_prefs = local_store::contact_prefs();
        let mut shared = Shared { status: "starting".into(), contact_prefs, ..Default::default() };
        shared.state.hidden = true;
        let shared = Arc::new(Mutex::new(shared));
        server_notice::restore(&shared);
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
        if self.servers.len() == 1 {
            self.switch_to(0);
        }
        self.servers.len() - 1
    }

    pub fn join_key(&self) -> Option<String> {
        self.session.secret.clone()
    }

    fn open_from_notification(&mut self, host: &str, channel: &str) {
        let Some(ix) = self.servers.iter().position(|s| s.host == host) else { return };
        self.switch_to(ix);
        self.shared.lock().expect("ui state").panel = Panel::None;
        self.open_channel(channel);
    }

    pub fn press_server_menu(&self, at: gpui::Point<gpui::Pixels>) {
        let open = !self.shared.lock().expect("ui state").server_menu;
        self.close_row_menu();
        if open {
            ui::menu_pressed(at);
            self.shared.lock().expect("ui state").server_menu = true;
            self.ask_menu_chips();
        } else {
            self.close_server_menu();
        }
    }

    // What a click on a channel in the list does: joins a voice channel, opens a page or a chat.
    fn pick_channel(&mut self, c: &ChannelRow) {
        let (selected, home) = {
            let st = self.shared.lock().expect("ui state");
            (st.open.as_deref() == Some(c.id.as_str()), st.tiny_home)
        };
        if c.kind == "voice" {
            if c.text_in_voice && !selected {
                self.open_channel(&c.id);
            }
            let here = {
                let st = self.shared.lock().expect("ui state");
                st.in_voice.as_deref() == Some(c.id.as_str()) && (st.voice_state == gryt_core::voice_lifecycle::Connection::Connected || gryt_core::voice_lifecycle::opening(st.voice_state))
            };
            if here {
                self.toggle_call();
            } else {
                self.show_call();
                self.join_voice(&c.id);
                self.set_muted(false);
            }
        } else if self.shared.lock().expect("ui state").book(&c.id).is_some() {
            self.open_page(&c.id, None);
        } else {
            self.open_channel(&c.id);
        }
        // On the phone a voice channel opens its call, not its chat.
        self.shared.lock().expect("ui state").tiny_home = home && c.kind == "voice";
    }

    pub fn press_account(&self, at: gpui::Point<gpui::Pixels>) {
        let open = !self.shared.lock().expect("ui state").account_menu;
        if open {
            ui::menu_pressed(at);
        }
        self.close_row_menu();
        self.close_server_menu();
        self.shared.lock().expect("ui state").account_menu = open;
    }

    // The messages page goes back to the chat you had open last, whichever server it's on.
    fn toggle_messages(&mut self) {
        self.open_panel(Panel::Messages);
        let view = self.shared.lock().expect("ui state").clone();
        if let Some(id) = dm_space::first(&view).filter(|_| view.panel == Panel::Messages && !view.tiny()) {
            self.open_dm(&id);
        }
    }

    // It never sits empty beside a list of chats. In a phone-sized window the list comes first.
    fn open_a_chat(&mut self, view: &Shared) {
        if view.panel != Panel::Messages || view.dm_open.is_some() || view.tiny() {
            return;
        }
        if let Some(id) = dm_space::first(view) {
            self.open_dm(&id);
        }
    }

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
        let folds = {
            let st = self.shared.lock().expect("ui state");
            (st.left_fold.clone(), st.right_fold.clone(), st.tiny_home)
        };
        self.shared = server.shared.clone();
        {
            let mut st = self.shared.lock().expect("ui state");
            (st.left_fold, st.right_fold, st.tiny_home) = folds;
        }
        self.commands = server.commands.clone();
        for (i, s) in self.servers.iter().enumerate() {
            if i != ix {
                s.shared.lock().expect("ui state").state.hidden = true;
            }
        }
        let mut target = self.target.lock().expect("active target");
        target.shared = server.shared.clone();
        target.commands = server.commands.clone();
    }

    fn call_server(&self) -> (Arc<Mutex<Shared>>, UnboundedSender<Command>) {
        self.servers
            .iter()
            .find(|s| s.shared.lock().expect("ui state").in_voice.is_some())
            .map_or_else(|| (self.shared.clone(), self.commands.clone()), |s| (s.shared.clone(), s.commands.clone()))
    }

    pub fn jump_to_message(&mut self, message_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(book) = st.open.clone().filter(|id| st.panel != Panel::Messages && st.book(id).is_some_and(|b| b.pages.iter().any(|p| p.id == message_id))) {
            st.pending_jump = None;
            drop(st);
            return self.open_page(&book, Some(message_id.to_string()));
        }
        let group = group_dm::open_group(&st).is_some();
        let dm = jump_rows(&st, group);
        let in_dm = dm.is_some();
        let Some(mut ix) = dm.unwrap_or(&st.messages).iter().filter(|m| !sent_by(&st.blocked, m)).position(|m| m.message_id == message_id) else {
            if in_dm || (st.exhausted && st.present.is_none()) {
                st.pending_jump = None;
                self.jump_search = None;
                toasts::push(&mut st, toasts::line(JUMP_TOAST, tr(JUMP_NOT_FOUND), toasts::Tone::Bad, now_ms()));
                return;
            }
            st.pending_jump = Some(message_id.to_string());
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
                toasts::push(&mut st, toasts::line(JUMP_TOAST, tr("Looking further back\u{2026}"), toasts::Tone::Plain, now_ms()));
            }
            return;
        };
        if let Some(id) = st.dm_open.clone().filter(|_| in_dm && !group) {
            let len = st.dm_messages.get(&id).map_or(0, Vec::len);
            let start = gryt_core::chat_view::archive_page(len, dm_shown_of(&st, &id)).0;
            if ix < start {
                st.dm_shown.insert(id, len - ix);
                st.pending_jump = Some(message_id.to_string());
                wake();
                return;
            }
            ix -= start;
        }
        if self.jump_search.take().is_some() {
            toasts::dismiss(&mut st, JUMP_TOAST);
        }
        self.window_tried = None;
        st.pending_jump = None;
        st.jump_mark = Some((message_id.to_string(), now_ms() + JUMP_MARK_MS));
        drop(st);
        let top = self.messages.logical_scroll_top().item_ix;
        if ix + JUMP_GLIDE_ROWS >= top && ix <= top + JUMP_GLIDE_ROWS && !gryt_core::spring::reduced() {
            self.glide_to = Some((ix, now_ms(), now_ms()));
            self.centre_on = None;
            ANIMATE_UNTIL.fetch_max(now_ms() + 100, std::sync::atomic::Ordering::Relaxed);
        } else {
            self.glide_to = None;
            self.messages.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.0) });
            self.centre_on = Some((ix, 10));
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(JUMP_MARK_MS as u64 + 20));
            wake();
        });
    }

    // Rows above the top one have no bounds, so until the row is drawn the glide aims at a 60px-per-row guess.
    fn jump_offset(&self, ix: usize) -> f32 {
        let view = self.messages.viewport_bounds();
        if let Some(row) = self.messages.bounds_for_item(ix) {
            return f32::from(row.center().y - view.center().y);
        }
        let top = self.messages.logical_scroll_top();
        let height = f32::from(view.size.height);
        let pinned = if top.item_ix >= self.messages.item_count() { height } else { 0.0 };
        (ix as f32 - top.item_ix as f32) * 60.0 - f32::from(top.offset_in_item) + pinned - height / 2.0
    }

    fn settle_jump(&mut self, view: &Shared) {
        self.advance_jump(view);
        if let Some((ix, since, started)) = self.glide_to {
            let now = now_ms();
            let off = self.jump_offset(ix);
            if off.abs() <= 1.0 {
                self.glide_to = None;
            } else if now - started > 1500 {
                self.glide_to = None;
                self.messages.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.0) });
                self.centre_on = Some((ix, 10));
            } else {
                // The wheel glide's decay, tau 0.0995 s.
                let step = 1.0 - (-((now - since) as f32) / 99.5).exp();
                // Pinned to the end, the list's top is the end itself; step from the view's real top or it re-pins.
                let pinned = self.messages.logical_scroll_top().item_ix >= self.messages.item_count();
                let lift = if pinned { f32::from(self.messages.viewport_bounds().size.height) } else { 0.0 };
                self.messages.scroll_by(px(off * step - lift));
                self.glide_to = Some((ix, now, started));
                ANIMATE_UNTIL.fetch_max(now + 100, std::sync::atomic::Ordering::Relaxed);
            }
        }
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
            return give_up(self, Some(tr(JUMP_NOT_FOUND)));
        }
        ANIMATE_UNTIL.fetch_max(now_ms() + JUMP_PAGE_GAP_MS + 50, std::sync::atomic::Ordering::Relaxed);
        if now_ms() < last_at + JUMP_PAGE_GAP_MS {
            return;
        }
        self.jump_search = Some((view.pending_jump.clone().unwrap_or_default(), conversation, pages + 1, now_ms()));
        self.load_older();
    }

    fn sync_list(&mut self, view: &Shared) {
        let len = view.messages.len();
        let first = view.messages.first().map(|m| m.message_id.clone()).unwrap_or_default();
        let last = view.messages.last().map(|m| m.message_id.clone()).unwrap_or_default();
        let now = (view.open.clone(), len, first.clone(), last.clone(), view.revision);
        let line_was_on = self.listed_ids.first().cloned();
        let line_moved = std::mem::replace(&mut self.older_line, view.loading_older) != view.loading_older;
        if now == self.listed {
            if line_moved {
                self.messages.remeasure_items(0..len.min(1));
            }
            return;
        }
        self.older_top = None;
        let (was_open, was_len, ..) = self.listed.clone();
        let ids: Vec<String> = view.messages.iter().map(|m| m.message_id.clone()).collect();
        if was_open != view.open {
            self.keep_scroll(was_open.as_deref());
            self.messages.reset(len);
            let key = view.open.as_deref().map(|open| scroll_key(&view.host, open));
            self.scroll_restore = key.and_then(|k| self.scroll_kept.remove(&k)).filter(|_| view.pending_jump.is_none());
        } else if len > was_len && ids.starts_with(&self.listed_ids) {
            self.messages.splice(was_len..was_len, len - was_len);
        } else if let Some(added) = self.listed_ids.first().and_then(|f| ids.iter().position(|m| m == f)).filter(|p| *p > 0 && self.listed_ids.starts_with(&ids[*p..])) {
            // The first row loses its divider and header to the page above it, so hold the row after it still.
            if self.messages.logical_scroll_top().item_ix == 0 {
                let top = self.messages.viewport_bounds().top();
                self.older_keep = self.listed_ids.get(1).zip(self.messages.bounds_for_item(1)).map(|(id, b)| (id.clone(), b.top() - top));
            }
            self.messages.splice(len - added..was_len, 0);
            self.messages.splice(0..0, added);
        } else if ids == self.listed_ids {
            self.messages.remeasure_items(0..len);
        } else {
            // A sent row swapped for the server's copy changes only the tail; remeasuring all of it zeroes every height for a frame.
            let same = ids.iter().zip(&self.listed_ids).take_while(|(a, b)| a == b).count();
            self.messages.splice(same..was_len, len - same);
        }
        self.listed = now;
        self.listed_ids = ids;
        self.listed_host = view.host.clone();
        if line_moved {
            let at = line_was_on.and_then(|id| self.listed_ids.iter().position(|m| *m == id)).unwrap_or(0);
            for ix in [0, at].into_iter().filter(|ix| *ix < len) {
                self.messages.remeasure_items(ix..ix + 1);
            }
        }
        self.restore_scroll();
    }

    fn hold_older(&mut self) {
        let Some((id, y)) = self.older_keep.take() else { return };
        let row = self.listed_ids.iter().position(|m| *m == id).and_then(|ix| self.messages.bounds_for_item(ix));
        if let Some(row) = row {
            self.messages.scroll_by(row.top() - self.messages.viewport_bounds().top() - y);
        }
    }

    fn keep_scroll(&mut self, open: Option<&str>) {
        let Some(open) = open else { return };
        let key = scroll_key(&self.listed_host, open);
        let top = self.messages.logical_scroll_top();
        match self.listed_ids.get(top.item_ix) {
            Some(id) => {
                self.scroll_kept.insert(key, (id.clone(), top.offset_in_item, self.listed_ids.last().cloned()));
            }
            _ => {
                self.scroll_kept.remove(&key);
            }
        }
    }

    fn restore_scroll(&mut self) {
        let Some((id, offset, last)) = self.scroll_restore.clone() else { return };
        if self.listed_ids.is_empty() {
            return;
        }
        // New messages since you left: open at the bottom, as Gryt always does.
        if self.listed_ids.last() != last.as_ref() {
            self.scroll_restore = None;
            return;
        }
        if let Some(ix) = self.listed_ids.iter().position(|m| *m == id) {
            self.messages.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: offset });
        }
        self.scroll_restore = None;
    }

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
        self.switch_to(0);
    }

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

    // Notes the call for the next start, or takes the one an update, restart or crash cut off.
    fn keep_call(&mut self) {
        let (call, now_in) = {
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            // Deafened mutes as well, so what to go back to is the mute from before it.
            let muted = if st.deafened { st.muted_before_deafen } else { st.muted };
            (st.in_voice.is_some(), st.in_voice.clone().map(|channel| run_state::Call { host: st.host.clone(), channel, muted, deafened: st.deafened }))
        };
        let Some(last) = run_state::waiting() else { return run_state::note(now_in) };
        if call {
            return run_state::rejoined(false);
        }
        let ready = self.servers.iter().position(|s| {
            let st = s.shared.lock().expect("ui state");
            s.host == last.host
                && st.link == gryt_core::server_ring::Link::Up
                && (st.channels.iter().any(|c| c.id == last.channel) || dm_feeds::store().for_host(&s.host).iter().any(|c| c.conversation_id == last.channel))
        });
        let Some(ix) = ready else { return };
        let shown = self.active;
        self.switch_to(ix);
        self.join_voice(&last.channel);
        self.set_muted(last.muted);
        if last.deafened {
            self.set_deafened(true);
        }
        self.switch_to(shown);
        run_state::rejoined(true);
    }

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

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    pub fn has_no_video(&mut self) -> bool {
        let none = SFU_NO_VIDEO.load(std::sync::atomic::Ordering::Relaxed);
        if none {
            let text = tr("Camera and screen sharing don't work on this server. Whoever runs it has to upgrade it.");
            toasts::push(&mut self.shared.lock().expect("ui state"), toasts::line("no-video", text, toasts::Tone::Bad, now_ms()));
        }
        none
    }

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
            toasts::push(&mut st, toasts::camera(e, now_ms()));
            return;
        }
        let _ = commands.send(Command::CameraState(true));
        face::follow(commands);
    }

    pub fn choose_camera(&mut self, id: String) {
        user_store_file::set("cameraID", serde_json::json!(id));
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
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

    pub fn ask_devices(&mut self) {
        match audio_devices::list() {
            Some((mics, speakers)) => self.set_devices(mics, speakers),
            None => self.engine.send("devices"),
        }
    }

    fn set_devices(&mut self, mics: Vec<String>, speakers: Vec<String>) {
        let mut st = self.shared.lock().expect("ui state");
        if st.device_menu == Some(call_devices::Menu::Mic) {
            st.fresh_mics = gryt_core::call_devices::fresh(self.mics_seen.as_deref(), &mics);
            self.mics_seen = Some(mics.clone());
        }
        st.mic_devices = mics.clone();
        st.speaker_devices = speakers.clone();
        (st.os_mic, st.os_speaker) = audio_devices::defaults();
        self.devices = Some((mics, speakers));
    }

    fn restart_engine(&mut self) {
        let Some(exe) = voice::exe().filter(|_| self.real_voice) else { return };
        let started = voice::restart_allowed().then(|| voice::Engine::spawn(&exe).ok()).flatten();
        let in_call = self.call_server().0.lock().expect("ui state").in_voice.is_some();
        let Some(engine) = started else {
            self.routed = false;
            voice::DOWN.store(true, std::sync::atomic::Ordering::Relaxed);
            if in_call {
                self.leave_voice_after_engine_loss();
            }
            return;
        };
        configure_engine(&engine);
        self.engine = engine;
        voice::DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        if in_call {
            self.send_bitrate(self.call_cap());
        }
        self.routed = false;
        self.monitor_sent = 0;
        self.spectrum_sent = "spectrum 0";
        if let (true, Some(start)) = (in_call, voice::last_start()) {
            self.engine.send(&start);
            self.engine.sending(SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed));
            self.call_server().0.lock().expect("ui state").voice_state = gryt_core::voice_lifecycle::Connection::Reconnecting;
        }
    }

    fn leave_voice_after_engine_loss(&mut self) {
        let (call, commands) = self.call_server();
        let channel = call.lock().expect("ui state").in_voice.take();
        share_ui::unwatch_all();
        close_sfu();
        let _ = commands.send(Command::VoiceJoined(false));
        let _ = commands.send(Command::VoiceStream(String::new()));
        self.restore_channel_rules();
        if let Some(channel) = channel {
            voice_failed(&mut call.lock().expect("ui state"), &channel);
        }
    }

    pub fn choose_mic(&mut self, name: String) {
        self.engine.send(&format!("mic {name}"));
        user_store_file::set("micID", serde_json::json!(if name.is_empty() { "default" } else { name.as_str() }));
        self.shared.lock().expect("ui state").mic_name = name;
    }

    pub fn choose_speaker(&mut self, name: Option<String>) {
        let name = name.unwrap_or_default();
        self.engine.send(&format!("speaker {name}"));
        user_store_file::set("outputDeviceID", serde_json::json!(if name.is_empty() { "default" } else { name.as_str() }));
        self.shared.lock().expect("ui state").speaker_name = name;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn offer_invite(&mut self, host: &str, code: &str, guest: bool, refused: bool, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let host = gryt_core::invites::normalize_host(host);
        let code = gryt_core::invites::normalize_code(code);
        let already_member = add_server::joined(self, &host) && !guest;
        if already_member && self.servers.iter().any(|s| s.host == host) {
            return self.go_to_host(&host);
        }
        self.invite_code.update(cx, |f, cx| f.clear(window, cx));
        self.invite_note.update(cx, |f, cx| f.clear(window, cx));
        self.shared.lock().expect("ui state").invite = Some(invite_accept::Invite {
            host: host.clone(),
            code: code.clone(),
            lookup: gryt_core::invite_dialog::Lookup::Loading,
            sent: Default::default(),
            already_member,
            invite_required: refused,
            account_required: false,
            awaiting: asked,
            joining: false,
            join_error: String::new(),
        });
        invite_accept::look_up(host, code, self.shared.clone());
    }

    fn sync_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tray::remember_window();
        if !CLOSE_HOOKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            window.on_window_should_close(cx, |_, cx| {
                if tray::keep_on_close() && tray::hide_window() {
                    return false;
                }
                if linking::holds_quit() {
                    return false;
                }
                tray::stop();
                if cfg!(target_os = "macos") {
                    cx.defer(|cx| cx.quit());
                }
                true
            });
        }
    }

    fn tick_tray(&mut self, cx: &mut Context<Self>) {
        let state = {
            let rail = self.shared.lock().expect("ui state").rail_servers.clone();
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            let name = rail.iter().find(|(h, _)| *h == st.host).map(|(_, n)| n.clone());
            gryt_core::tray::VoiceState {
                in_voice: st.in_voice.is_some(),
                muted: st.muted || st.server_muted,
                deafened: st.deafened || st.server_deafened,
                server_name: name,
            }
        };
        tray::show(state);
        for command in tray::take() {
            match command {
                gryt_core::tray::Command::ToggleMute if self.call_server().0.lock().expect("ui state").deafened => {
                    let mut st = self.shared.lock().expect("ui state");
                    toasts::push(&mut st, toasts::line("tray-deafened", tr(gryt_core::tray::DEAFENED_MUTE), toasts::Tone::Plain, now_ms()));
                }
                gryt_core::tray::Command::ToggleMute => self.press_mic(),
                gryt_core::tray::Command::ToggleDeafen => self.press_headset(),
                gryt_core::tray::Command::Quit | gryt_core::tray::Command::Restart if linking::holds_quit() => {}
                gryt_core::tray::Command::Restart => {
                    tray::stop();
                    crash::restart_from_tray();
                }
                gryt_core::tray::Command::Quit => {
                    tray::stop();
                    cx.quit();
                }
                gryt_core::tray::Command::ToggleWindow => tray::toggle_window(),
            }
        }
    }

    fn sync_hotkeys(&mut self, cx: &mut Context<Self>) {
        if hotkeys::set_ptt_mode(self.push_to_talk_now()) {
            self.ptt_held = false;
            user_store_file::set(gryt_core::push_to_talk::INPUT_MODE_KEY, serde_json::json!(gryt_core::push_to_talk::input_mode(self.push_to_talk)));
            self.apply_sending();
        }
        if global_hotkeys::take_changed() {
            hotkeys::apply(cx);
        }
        match (global_hotkeys::take_caught(), hotkeys::listening()) {
            (Some(combo), Some(i)) => {
                hotkeys::listen(None);
                hotkeys::set(i, combo, cx);
            }
            (Some(combo), None) if ptt_modal::open() => ptt_modal::capture(combo),
            _ => {}
        }
        for (action, down) in global_hotkeys::take() {
            if !down {
                if action == hotkeys::PTT && self.ptt_held {
                    self.ptt_held = false;
                    self.apply_sending();
                    cx.notify();
                }
                if action == hotkeys::PTM && self.ptm_muted {
                    self.ptm_muted = false;
                    self.set_muted(false);
                    cx.notify();
                }
                continue;
            }
            if action == hotkeys::PTT {
                if !self.ptt_held {
                    self.ptt_held = true;
                    self.apply_sending();
                    cx.notify();
                }
                continue;
            }
            if action == hotkeys::PTM {
                if !self.call_server().0.lock().expect("ui state").muted {
                    self.ptm_muted = true;
                    self.set_muted(true);
                    cx.notify();
                }
                continue;
            }
            if hotkeys::blocked_by_typing(action) {
                continue;
            }
            println!("hotkeys  {}", gryt_core::hotkeys::ACTIONS.get(action).map_or("?", |a| a.0));
            match action {
                0 => self.press_mic(),
                1 => self.press_headset(),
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

    pub fn toggle_card(&self, member_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.card = match st.card.as_deref() {
            Some(open) if open == member_id => None,
            _ => Some(member_id.to_string()),
        };
        st.card_who = false;
        st.card_menu = false;
        st.card_host = None;
        st.card_from = None;
    }

    pub fn toggle_card_from(&self, member_id: &str, anchor: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let open = st.card.as_deref() == Some(member_id) && st.card_from.as_deref() == Some(anchor);
        st.card = (!open).then(|| member_id.to_string());
        st.card_from = (!open).then(|| anchor.to_string());
        st.card_who = false;
        st.card_menu = false;
        st.card_host = None;
    }

    pub fn open_friend_card(&mut self, host: &str, id: &str) {
        let active = self.shared.lock().expect("ui state").host.clone();
        let mut hosts: Vec<&Server> = self.servers.iter().collect();
        hosts.sort_by_key(|s| s.host != host);
        let Some(found) = hosts.into_iter().find(|s| s.shared.lock().expect("ui state").members.iter().any(|m| m.id == id)).map(|s| s.host.clone()) else { return };
        if found == active {
            return self.toggle_card(id);
        }
        let mut st = self.shared.lock().expect("ui state");
        if st.card.as_deref() == Some(id) {
            st.card = None;
            return;
        }
        st.card = Some(id.to_string());
        st.card_who = false;
        st.card_menu = false;
        st.card_host = Some(found);
        st.card_from = None;
    }

    fn any_card(&self, view: &Shared, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.foreign_card(view, scale, cx).or_else(|| member_card::card(view, scale, &self.card_menu_focus, cx)).or_else(|| discord_members::card(view))
    }

    fn card_sheet(&self, view: &Shared, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let card = self.any_card(view, scale, cx).filter(|_| view.tiny())?;
        confirm_dialog::escape_closes(cx, |c, _, _| c.shared.lock().expect("ui state").card = None);
        Some(ui::scrim("member-card").child(ui::dialog(div().flex().justify_center()).pt_6().pb_4().child(card)).into_any_element())
    }

    fn foreign_card(&self, view: &Shared, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let id = view.card.clone()?;
        let host = view.card_host.clone()?;
        let mut source: Shared = self.servers.iter().find(|s| s.host == host).map(|s| s.shared.lock().expect("ui state").clone())?;
        let row = source.members.iter().find(|m| m.id == id).cloned()?;
        source.card_host = Some(host);
        member_card::draw(&source, &row, scale, Some(&self.card_menu_focus), cx)
    }

    fn mention(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let composer = self.composer.clone();
        let text = format!("@{name} ");
        composer.update(cx, |c, cx| c.append(&text, window, cx));
        window.focus(&composer.read(cx).focus_handle.clone(), cx);
    }

    pub fn set_user_volume(&mut self, member_id: &str, percent: Option<u32>) {
        crate::prefs::set_user_volume(member_id, percent);
        let slot = self.call_server().0.lock().expect("ui state").sender_of(member_id);
        let Some(id) = slot else { return };
        self.gains.insert(id, gryt_core::user_store::user_volume_gain(&crate::prefs::user_volumes(), member_id));
        let line = self.gains_line();
        self.engine.send(&format!("gains {line}"));
    }

    fn gains_line(&self) -> String {
        self.gains.iter().map(|(id, g)| (*id, *g)).chain(voice_view::share_gains()).map(|(id, g)| format!("{id}={g}")).collect::<Vec<_>>().join(" ")
    }

    pub fn turn_share(&mut self, audio: u32, percent: u32) {
        voice_view::keep_share_volume(audio, percent);
        self.set_share_volume(audio, percent);
    }

    pub fn set_share_volume(&mut self, audio: u32, percent: u32) {
        voice_view::set_share_volume(audio, percent);
        let line = self.gains_line();
        self.engine.send(&format!("gains {line}"));
    }

    pub fn send_mass(&mut self, thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.lock().expect("ui state").mass_send = None;
        let composer = if thread { self.thread_composer.clone() } else { self.composer.clone() };
        composer.update(cx, |c, cx| c.send_confirmed(window, cx));
    }

    fn far_from_bottom(&self) -> bool {
        let height = f32::from(self.messages.viewport_bounds().size.height);
        let below = f32::from(self.messages.max_offset_for_scrollbar().y) + f32::from(self.messages.scroll_px_offset_for_scrollbar().y);
        height > 0.0 && below > height * gryt_core::chat_view::FAR_SCREENS
    }

    fn jump_to_present(&mut self) {
        leave_window(&mut self.shared.lock().expect("ui state"));
        self.messages.scroll_to_end();
        self.new_below = 0;
    }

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
        let chain = st.chain.is_some() && in_panel(at);
        st.menu = Some(ContextMenu { at, message: message.to_string(), file, emoji: false, go_to: false, chain });
    }

    pub fn open_go_to_menu(&self, at: gpui::Point<gpui::Pixels>, message: &str, file: String) {
        let mut st = self.shared.lock().expect("ui state");
        st.menu = Some(ContextMenu { at, message: message.to_string(), file: Some(file), emoji: false, go_to: true, chain: false });
    }

    fn open_row_menu(&self, open: sidebar_menu::Open) {
        let mut st = self.shared.lock().expect("ui state");
        st.menu = None;
        st.user_menu = None;
        st.server_menu = false;
        st.row_menu = Some(open);
    }

    pub fn set_fake_participants(&self, count: usize, muted: usize) {
        self.set_fakes(gryt_core::fake_participants::options(count, 0, muted, false, false, true));
    }

    pub fn set_fakes(&self, options: Option<gryt_core::fake_participants::Options>) {
        developer::set_active(options);
        let mut st = self.shared.lock().expect("ui state");
        add_fake_members(&mut st);
        rehold_roster(&mut st);
    }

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

    pub fn open_dm_theme(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.dm_info_shut = false;
        let (host, open) = (st.host.clone(), st.dm_open.clone());
        drop(st);
        if let Some(c) = dm_feeds::store().for_host(&host).into_iter().find(|c| Some(&c.conversation_id) == open.as_ref()) {
            dm_theme_sheet::open(self, &host, &c);
        }
    }

    pub fn hover_bubble(&self, on: Option<&str>, leaving: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match on {
            Some(id) => st.bubble_hover = Some(id.to_string()),
            None if st.bubble_hover.as_deref() == Some(leaving) => st.bubble_hover = None,
            None => {}
        }
    }

    pub fn bubble_action(
        &mut self,
        kind: &str,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            "reply" => self.reply_to(message_id, window, cx),
            "react" => self.toggle_picker(message_id, window, cx),
            _ => {
                let mut st = self.shared.lock().expect("ui state");
                st.hidden_for_chat = st.voice_stop != gryt_core::voice_grip::Stop::Hidden && gryt_core::voice_grip::forced_full(st.voice_room());
                st.hide_call();
            }
        }
    }

    pub fn toggle_capsule_card(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.capsule_card = !st.capsule_card;
    }

    // Base UI's PreviewCard timing, which the TS capsule uses: open after 600 ms, close 300 ms after leaving both.
    pub fn capsule_hover(&mut self, face: bool, on: bool, cx: &mut Context<Self>) {
        let (turn, wait) = {
            let mut st = self.shared.lock().expect("ui state");
            let h = &mut st.capsule_hover;
            if face { h.0 = on } else { h.1 = on }
            h.2 += 1;
            let want = h.0 || h.1;
            (h.2, if want && !st.capsule_card { 600 } else { 300 })
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
            let _ = this.update(cx, |this, cx| {
                let mut st = this.shared.lock().expect("ui state");
                if st.capsule_hover.2 == turn {
                    st.capsule_card = st.capsule_hover.0 || st.capsule_hover.1;
                    drop(st);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn back_to_call(&mut self) {
        self.shared.lock().expect("ui state").capsule_card = false;
        let on = self.servers.iter().position(|s| s.shared.lock().expect("ui state").in_voice.is_some());
        if let Some(ix) = on.filter(|ix| *ix != self.active) {
            self.leave_dms();
            self.switch_to(ix);
        }
        let channel = {
            let mut st = self.shared.lock().expect("ui state");
            if st.voice_stop == gryt_core::voice_grip::Stop::Hidden {
                st.reopen_call();
            }
            st.in_voice.clone()
        };
        match channel {
            Some(id) if dm_feeds::store().all().iter().any(|e| e.conversation.conversation_id == id) => {
                self.shared.lock().expect("ui state").panel = Panel::Messages;
                self.open_dm(&id);
            }
            Some(id) => {
                self.leave_dms();
                // The server refuses history for a voice channel with its text chat off.
                if self.shared.lock().expect("ui state").channels.iter().any(|c| c.id == id && c.text_in_voice) {
                    self.open_channel(&id);
                }
            }
            None => {}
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
            self.shared.lock().expect("ui state").panel = Panel::Messages;
            self.open_dm(&id);
            self.show_call();
            self.join_voice(&id);
        }
    }

    // The caller sits in the room while it rings, or answering joins an empty one.
    pub fn start_call(&mut self, conversation_id: &str) {
        let _ = self.commands.send(Command::RingCall(conversation_id.to_string()));
        self.show_call();
        self.join_voice(conversation_id);
    }

    pub fn stop_call(&mut self, conversation_id: &str) {
        self.shared.lock().expect("ui state").outgoing_call = None;
        let _ = self.commands.send(Command::CancelCall(conversation_id.to_string()));
        self.hang_up();
    }

    pub fn show_call(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if st.voice_stop == gryt_core::voice_grip::Stop::Hidden {
            st.reopen_call();
        }
    }

    // Shown again after a full call covered it, the DM reads as it does when opened.
    fn reread_dm_under_call(&self, view: &Shared) {
        let Some(id) = view.dm_open.clone() else { return };
        let mut st = self.shared.lock().expect("ui state");
        st.unread.remove(&id);
        dm_menu::set_unread(&st.host, &id, false);
        if let Some(mls) = st.mls.clone() {
            let _ = mls.send(mls_desktop::Job::Opened { conversation_id: id });
        }
    }

    pub fn show_chat(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.hide_call();
        st.hidden_for_chat = true;
    }

    pub fn toggle_call(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if st.voice_stop == gryt_core::voice_grip::Stop::Hidden {
            st.reopen_call();
        } else {
            st.hide_call();
        }
    }

    pub fn decline_call(&self) {
        let ringing = self.shared.lock().expect("ui state").ringing.take();
        if let Some(r) = ringing {
            let _ = self.commands.send(Command::DeclineCall(r.conversation_id));
        }
    }

    pub fn grip_dragged(&self, x: f32) {
        use gryt_core::voice_grip as grip;
        let mut st = self.shared.lock().expect("ui state");
        let Some(from) = st.grip_from else { return };
        if st.grip_target.is_none() && (x - from).abs() <= GRIP_DEADZONE {
            return;
        }
        let room = st.grip_room();
        let at = grip::drag_width((x - st.middle_left() - 8.0).round() as i64, room);
        // Hiding drops the grip, so a drag to the edge draws the call at zero and only hides on release.
        st.voice_stop = grip::Stop::At(at);
        st.grip_target = Some(st.landing(at));
    }

    pub fn grip_released(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.grip_from = None;
        if let Some(target) = st.grip_target.take() {
            st.voice_stop = target;
        }
    }

    pub fn grip_held(&self, x: f32) {
        let mut st = self.shared.lock().expect("ui state");
        st.keep_call_width();
        st.grip_from = Some(x);
    }

    pub fn grip_step(&self, by: i64) {
        self.shared.lock().expect("ui state").step_grip(by);
    }

    fn tick_voice_retry(&mut self) {
        use gryt_core::voice_lifecycle::{connect_timed_out, recover, Connection, Recovery};
        let (call, commands) = self.call_server();
        let dropped = SFU_DROPPED.swap(false, std::sync::atomic::Ordering::Relaxed);
        let no_udp = SFU_NO_UDP.swap(false, std::sync::atomic::Ordering::Relaxed);
        let mut st = call.lock().expect("ui state");
        if st.voice_state == Connection::Failed {
            return;
        }
        // Retrying cannot help: the SFU is up but was started without a UDP voice port.
        if no_udp && st.in_voice.is_some() {
            st.voice_deadline = None;
            st.voice_retry_at = None;
            st.voice_error = Some(tr(gryt_core::voice_lifecycle::NO_UDP).into());
            drop(st);
            self.leave_voice();
            return;
        }
        if st.voice_state == Connection::Connected {
            st.voice_retries = 0;
            st.voice_deadline = None;
        }
        let timed_out = connect_timed_out(st.voice_state, st.voice_deadline, now_ms());
        if (dropped || timed_out) && st.in_voice.is_some() {
            st.voice_deadline = None;
            let Recovery::Retry { attempt, delay_ms } = recover(st.voice_retries) else {
                st.voice_error = Some("reconnect-failed".into());
                drop(st);
                self.leave_voice();
                return;
            };
            st.voice_retries = attempt;
            st.voice_retry_at = Some(now_ms() + delay_ms);
            mark_reconnecting(&mut st);
            drop(st);
            if timed_out {
                close_sfu();
            }
            self.routed = false;
            self.engine.send("stop");
            return;
        }
        if st.voice_retry_at.is_some_and(|at| now_ms() >= at) {
            st.voice_retry_at = None;
            if let Some(channel) = st.in_voice.clone() {
                let _ = commands.send(Command::JoinVoice(channel));
            }
        }
    }

    fn tick_voice_life(&mut self) {
        use gryt_core::voice_lifecycle as life;
        for server in &self.servers {
            let mut st = server.shared.lock().expect("ui state");
            let state = st.voice_state;
            let in_voice = st.in_voice.clone();
            let host = st.host.clone();
            st.voice_life.remember(Some(&host), in_voice.as_deref());
            if st.voice_life.saw(state) {
                st.status = "voice connected".into();
            }
            let channel = in_voice.unwrap_or_else(|| st.voice_life.last_channel.clone());
            let ever = st.voice_life.ever_connected();
            let Some(message) = life::failure_message(st.voice_error.as_deref(), state, &channel, ever) else {
                continue;
            };
            st.voice_error = None;
            sounds::voice(sounds::Voice::Failed);
            let server = if st.server.is_empty() { host } else { st.server.clone() };
            let channel = st.channels.iter().find(|c| c.id == channel).map(|c| c.name.clone());
            let mut toast = toasts::line("voice-connection", message, toasts::Tone::Bad, now_ms());
            toast.until = now_ms() + 8_000;
            toast.place = Some(toasts::Place { server, channel });
            toasts::push(&mut st, toast);
        }
    }

    fn tick_lost_permissions(&mut self) {
        static LAST: Mutex<Option<call_permissions::May>> = Mutex::new(None);
        let (now, muted) = {
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            screen_share_settings::set_video_max(st.video_max);
            (call_permissions::May::now(&st), st.muted)
        };
        let before = std::mem::replace(&mut *LAST.lock().unwrap(), now.clone());
        let lost = call_permissions::lost(before.as_ref(), now.as_ref());
        let mut said = Vec::new();
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        if lost.video && camera::running() {
            self.set_camera(false);
            said.push(("share-video-taken", tr("You can't share video in this channel any more, so your camera is off.")));
        }
        if lost.screen && share_ui::screen_state().is_some() {
            share_ui::stop(self);
            said.push(("share-screen-taken", tr("You can't share your screen in this channel any more, so the share stopped.")));
        }
        if lost.speak && !muted {
            self.set_muted(true);
            said.push(("speak-taken", tr("You can't speak in this channel any more, so you're muted.")));
        }
        let mut st = self.shared.lock().expect("ui state");
        for (id, text) in said {
            toasts::push(&mut st, toasts::line(id, text, toasts::Tone::Bad, now_ms()));
        }
    }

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
                share_ui::stop(self);
                #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                camera::stop();
                self.routed = false;
                self.engine.send("stop");
                close_sfu();
                let _ = self.servers[ix].commands.send(Command::VoiceJoined(false));
                let _ = self.servers[ix].commands.send(Command::VoiceStream(String::new()));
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

    pub fn leave_server(&self, host: &str) {
        let Some(server) = self.servers.iter().find(|s| s.host == host) else { return };
        let mut st = server.shared.lock().expect("ui state");
        let up = st.link == gryt_core::server_ring::Link::Up;
        // Nothing to ask when it's offline: settle_leaves takes it off the sidebar on the next pass.
        st.leaving = Some(if up { (1, now_ms()) } else { (5, 0) });
        drop(st);
        if up {
            let _ = server.commands.send(Command::LeaveServer);
        }
    }

    // As the web's leaveServer: off the sidebar on `server:left`, or after five tries six seconds apart.
    fn settle_leaves(&mut self) -> bool {
        let now = now_ms();
        let mut gone = Vec::new();
        for server in &self.servers {
            let mut st = server.shared.lock().expect("ui state");
            let host = server.host.clone();
            if st.left {
                gone.push((host.clone(), toasts::Tone::Good, trf!("Left {server}", server = host)));
            } else if let Some((n, at)) = st.leaving
                && now - at > 6000
            {
                if n >= 5 {
                    gone.push((host.clone(), toasts::Tone::Bad, trf!("{server} didn't answer, so it may still list you as a member. It's off your sidebar.", server = host)));
                } else {
                    st.leaving = Some((n + 1, now));
                    let _ = server.commands.send(Command::LeaveServer);
                }
            }
        }
        if gone.is_empty() {
            return false;
        }
        let hosts: Vec<String> = gone.iter().map(|(h, _, _)| h.clone()).collect();
        self.remove_servers(&hosts);
        let mut st = self.shared.lock().expect("ui state");
        for (host, tone, text) in gone {
            toasts::push(&mut st, toasts::line(&format!("leave-{host}"), text, tone, now));
        }
        true
    }

    fn remove_servers(&mut self, hosts: &[String]) {
        let viewing = self.servers.get(self.active).map(|s| s.host.clone());
        let mut call_gone = None;
        let mut carried = Vec::new();
        for host in hosts {
            let Some(ix) = self.servers.iter().position(|s| &s.host == host) else { continue };
            let server = self.servers.remove(ix);
            user_store_file::forget_server(host);
            cloud_sync::forget(host);
            history_asks::forget_host(host);
            {
                let mut st = server.shared.lock().expect("ui state");
                st.closing = true;
                carried.append(&mut st.toasts);
                if st.in_voice.is_some() {
                    call_gone = Some((st.voice_state, host.clone()));
                }
                if let Some(nudge) = st.retry_now.clone() {
                    nudge.notify_one();
                }
            }
            let _ = server.commands.send(Command::Close);
            {
                let pins = pins_store::shared();
                let mut pins = pins.lock().unwrap_or_else(|e| e.into_inner());
                pins.forget_host(host);
                pins_store::save(&pins);
            }
            dm_feeds::store().forget_host(host);
            let_in::store().forget_host(host);
            friends::store().forget_host(host);
            signed_out_store(|stored| gryt_core::signed_out::clear_signed_out(stored, host));
        }
        if self.servers.is_empty() {
            let shared = Arc::new(Mutex::new(Shared { status: "no servers".into(), ..Default::default() }));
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
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            (st.server_muted, st.muted)
        };
        if blocked {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(
                &mut st,
                toasts::with_icon(
                    toasts::line("server-muted", blocked_reason(Which::Mic), toasts::Tone::Plain, now_ms()),
                    icons::MICROPHONE_SLASH_FILL,
                ),
            );
            return;
        }
        self.set_muted(!muted);
    }

    pub fn press_headset(&mut self) {
        use gryt_core::call_controls::{blocked_reason, Which};
        let (blocked, deafened) = {
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            (st.server_deafened, st.deafened)
        };
        if blocked {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(
                &mut st,
                toasts::with_icon(
                    toasts::line("server-deafened", blocked_reason(Which::Headset), toasts::Tone::Plain, now_ms()),
                    icons::SPEAKER_SLASH_FILL,
                ),
            );
            return;
        }
        self.set_deafened(!deafened);
    }

    pub fn show_friend_requests(&self, open: bool) {
        self.shared.lock().expect("ui state").friend_requests_open = open;
    }

    #[track_caller]
    pub fn toast_bad(&self, key: &'static str, text: &str) {
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line(key, text.to_string(), toasts::Tone::Bad, now_ms()));
    }

    pub fn hide_dm(&self, conversation_id: &str) {
        let title = dm_feeds::store()
            .all()
            .iter()
            .find(|e| e.conversation.conversation_id == conversation_id)
            .map(|e| gryt_core::dm::conversation_title(&e.conversation))
            .unwrap_or_else(|| conversation_id.to_string());
        self.hide_conversation(conversation_id, &title);
    }

    fn note_wrote(&self, conversation_id: &str) {
        let_in::store().wrote(&self.shared.lock().expect("ui state").host.clone(), conversation_id);
    }

    fn note_opening(&self, target_server_user_id: &str) {
        let_in::store().expect_open(&self.shared.lock().expect("ui state").host, target_server_user_id);
    }

    fn try_contact(&self, who: &str, times: usize) {
        let st = self.shared.lock().expect("ui state");
        let me = st.me.clone();
        let id = gryt_core::contact_filter::direct_conversation_id(&me, who);
        for n in 0..times.max(1) {
            let m: gryt_core::protocol::Message = serde_json::from_value(serde_json::json!({
                "conversation_id": id,
                "message_id": format!("m-{}-{n}", now_ms()),
                "sender_server_id": who,
                "sender_nickname": who,
                "text": "hello",
            }))
            .expect("a message");
            if let_in::store().comes_in(&st.host, &Event::Message(m), now_ms()) {
                println!("contact  let in");
            }
        }
    }

    fn fake_friends(&self) {
        use gryt_core::fake_participants::dms;
        let host = self.shared.lock().expect("ui state").host.clone();
        let people = dms::people();
        let person = |ix: usize| gryt_core::friend_list::Person {
            server_user_id: people[ix].0.clone(),
            nickname: Some(people[ix].1.to_string()),
            at: "2026-10-02T19:20:00Z".into(),
        };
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

    pub fn friend_action(&self, host: &str, action: &str, server_user_id: &str) {
        let Some(server) = self.servers.iter().find(|s| s.host == host) else { return };
        let event = format!("friend:{action}");
        friends::store().note_outbound(host, &event, server_user_id, now_ms());
        contact_store::save_friends(host);
        let _ = server.commands.send(Command::Friend {
            action: action.to_string(),
            server_user_id: server_user_id.to_string(),
        });
    }

    pub fn confirm_server_friend(&self, host: &str, server_user_id: &str) {
        let Some(person) = friends::store().person(host, server_user_id) else {
            return;
        };
        friends::store().confirm(host, &person, now_ms());
        contact_store::save_friends(host);
    }

    // Every server says who you can write to there, while something that lists them is open.
    pub fn ask_reachable(&self, open: impl Fn(&mut Shared)) {
        for server in &self.servers {
            let mut st = server.shared.lock().expect("ui state");
            open(&mut st);
            st.reachable = None;
            let ids: Vec<String> = st.members.iter().map(|m| m.id.clone()).take(500).collect();
            if !ids.is_empty() {
                let _ = server.commands.send(Command::ContactReachable(ids));
            }
        }
    }

    pub fn open_new_message(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.nm_find.read(cx).focus_handle.clone();
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.ask_reachable(|st| st.new_message_open = true);
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_mode = gryt_core::new_message::Mode::Message;
        st.new_message_query.clear();
        st.new_message_picked.clear();
        st.new_message_group_host = None;
        st.new_message_waiting = None;
        st.new_message_before = None;
        st.new_message_deadline = None;
        st.new_message_problem = None;
    }

    pub fn close_new_message(&self) {
        for server in self.servers.iter().filter(|s| !Arc::ptr_eq(&s.shared, &self.shared)) {
            let mut other = server.shared.lock().expect("ui state");
            other.new_message_open = false;
            other.reachable = None;
        }
        let mut st = self.shared.lock().expect("ui state");
        st.new_message_open = false;
        st.reachable = None;
        st.new_message_waiting = None;
        st.new_message_before = None;
        st.new_message_deadline = None;
    }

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

    pub fn set_new_message_query(&self, query: &str, cx: &mut Context<Self>) {
        let query = query.to_string();
        self.nm_find.update(cx, |f, cx| f.set_text_quietly(query, cx));
    }

    fn nm_find_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.nm_find.read(cx).text().to_string();
        let mut st = self.shared.lock().expect("ui state");
        if st.new_message_query != text {
            st.new_message_query = text;
            drop(st);
            cx.notify();
        }
    }

    pub fn unpick_last_new_message(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(last) = st.new_message_picked.last().cloned() else { return };
        let host = st.new_message_group_host.clone().unwrap_or_default();
        (st.new_message_picked, st.new_message_group_host) = gryt_core::new_message::toggle(&st.new_message_picked, &host, &last);
    }

    pub fn toggle_new_message_pick(&self, host: &str, server_user_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let (picked, group_host) =
            gryt_core::new_message::toggle(&st.new_message_picked, host, server_user_id);
        st.new_message_picked = picked;
        st.new_message_group_host = group_host;
    }

    pub fn start_direct_message(&mut self, host: &str, server_user_id: &str) {
        let existing = gryt_core::new_message::direct_with(
            &dm_feeds::store().all(),
            host,
            server_user_id,
        )
        .map(|c| c.conversation_id.clone());
        if let Some(id) = existing {
            self.shared.lock().expect("ui state").panel = Panel::Messages;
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
        let server = self.servers.iter().find(|s| s.host == host);
        if let Some(server) = server.filter(|s| !Arc::ptr_eq(&s.shared, &self.shared)) {
            let_in::store().expect_open(&server.host, server_user_id);
        } else {
            self.note_opening(server_user_id);
        }
        let commands = server.map_or(&self.commands, |s| &s.commands);
        let _ = commands.send(Command::OpenDirectMessage {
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
        let server = self.servers.iter().find(|s| s.host == host);
        let_in::store().expect_group(&host, now_ms());
        let commands = server.map_or(&self.commands, |s| &s.commands);
        let _ = commands.send(Command::CreateGroup { member_ids: picked });
    }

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

    pub fn answer_friend_request(&self, host: &str, server_user_id: &str, action: &str) {
        self.friend_action(host, action, server_user_id);
        self.close_friend_request();
    }

    pub fn open_group_dialog(&self, conversation_id: &str) {
        let name = crate::dm_feeds::store()
            .all()
            .into_iter()
            .find(|e| e.conversation.conversation_id == conversation_id)
            .and_then(|e| e.conversation.name.clone())
            .unwrap_or_default();
        let mut st = self.shared.lock().expect("ui state");
        st.group_open = Some(conversation_id.to_string());
        st.group_made = false;
        st.group_name = name;
        st.group_picked.clear();
    }

    pub fn close_group_dialog(&self) {
        let (id, typed) = {
            let st = self.shared.lock().expect("ui state");
            (st.group_open.clone(), st.group_name.clone())
        };
        if let Some(id) = id {
            self.commit_group_name(&id, &typed);
        }
        let mut st = self.shared.lock().expect("ui state");
        st.group_open = None;
    }

    pub fn commit_group_field(&self, cx: &gpui::App) {
        let typed = self.group_name_field.read(cx).text().to_string();
        self.commit_open_group_name(&typed);
    }

    fn commit_open_group_name(&self, typed: &str) {
        let Some(id) = self.shared.lock().expect("ui state").group_open.clone() else { return };
        self.set_group_name(typed);
        self.commit_group_name(&id, typed);
    }

    pub fn finish_group_dialog(&self, cx: &gpui::App) {
        let typed = self.group_name_field.read(cx).text().to_string();
        self.set_group_name(&typed);
        self.close_group_dialog();
    }

    pub fn set_group_name(&self, name: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.group_name = name.chars().take(gryt_core::group_dialog::MAX_NAME).collect();
    }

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

    pub fn ask_leave_group(&self, conversation_id: &str) {
        let title = dm_feeds::store().all().iter().find(|e| e.conversation.conversation_id == conversation_id).map(|e| gryt_core::dm::conversation_title(&e.conversation)).unwrap_or_else(|| tr("this group").into());
        self.shared.lock().expect("ui state").leaving_group = Some((conversation_id.to_string(), title));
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

    pub fn open_server_settings(&mut self, tab: &str, cx: &mut Context<Self>) {
        let mut st = self.shared.lock().expect("ui state");
        st.server_settings_open = true;
        let listed = tab.is_empty() && st.tiny();
        let (tab, page) = gryt_core::server_settings::moved(tab);
        (st.server_settings_tab, st.server_settings_page) = (if listed { "" } else { tab }.into(), page.into());
        if matches!(tab, "overview" | "settings") {
            let _ = self.commands.send(Command::GetServerSettings);
        }
        if st.permissions.iter().any(|p| p == "view_server_status") {
            st.version_checking = self.commands.send(Command::CheckVersion).is_ok();
        }
        let home = tab == "overview";
        let shown = server_settings::shown(&st);
        drop(st);
        self.ask_cloud_usage();
        match shown {
            Some(shown) => self.load_settings_tab(shown, cx),
            None if home => self.ask_home(),
            None => {}
        }
    }

    pub fn open_server_notes(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(server) = st.version_status.as_ref().map(|v| v.server.clone()) else { return };
        let Some(running) = server.current.clone() else { return };
        if let Err(why) = whats_new::open_ahead(&mut st, &running, Some(&server.latest), server.channel == "beta") {
            println!("notes    {why}");
        }
    }

    pub fn close_server_settings(&mut self, cx: &mut Context<Self>) {
        self.commit_role_name(cx);
        self.revert_details(cx);
        self.revert_roles(cx);
        let mut st = self.shared.lock().expect("ui state");
        st.server_settings_open = false;
        st.settings_drawer_open = false;
        st.server_settings_tab = "overview".into();
        st.server_settings_page.clear();
        st.storage_ui.view.files = None;
        st.replace_dialog = None;
        st.cloud_usage = None;
        st.webhook_editing = None;
        st.role_editing = None;
    }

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
            "emojis" => send(self, Command::EmojiQueue),
            "audit" => send(self, Command::ListAudit),
            "requests" => send(self, Command::ListJoinRequests),
            "bots" => send(self, Command::ListBots),
            "role-editor" => send(self, Command::ListRoleDefinitions),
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
                static TICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if !TICKING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_secs(60)).await;
                            let on_tab = this.update(cx, |this, cx| {
                                let on_tab = {
                                    let st = this.shared.lock().expect("ui state");
                                    st.server_settings_open && server_settings::shown(&st) == Some("invites")
                                };
                                if on_tab {
                                    cx.notify();
                                }
                                on_tab
                            });
                            if !on_tab.unwrap_or(false) {
                                break;
                            }
                        }
                        TICKING.store(false, std::sync::atomic::Ordering::Relaxed);
                    })
                    .detach();
                }
            }
            "webhooks" => self.refresh_webhooks(cx),
            "home" => self.ask_home(),
            "storage" => self.ask_storage(cx),
            "discord" => self.open_discord(cx),
            s if s.starts_with("settings-") => self.ask_overview(cx),
            _ => {}
        }
    }

    pub fn refresh_roles(&self) {
        let _ = self.commands.send(Command::ListMemberRoles);
        self.ask_member_invites();
    }

    fn ask_menu_chips(&self) {
        let (version, reports, bots) = {
            let st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                return;
            }
            let has = |p: &str| st.permissions.iter().any(|h| h == p);
            (has("view_server_status"), has("view_reports"), has("manage_bots"))
        };
        if version {
            let _ = self.commands.send(Command::CheckVersion);
        }
        if reports {
            self.fetch_reports();
        }
        if bots {
            let _ = self.commands.send(Command::ListBots);
        }
    }

    fn ask_member_invites(&self) {
        let has = {
            let st = self.shared.lock().expect("ui state");
            st.permissions_known && st.permissions.iter().any(|p| p == "manage_invites")
        };
        if has {
            let _ = self.commands.send(Command::ListMemberInvites);
        }
    }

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

    pub fn decide_join_request(&self, gryt_user_id: &str, approved: bool) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.failed || st.token.is_empty() {
                toasts::push(
                    &mut st,
                    toasts::line(
                        "moderation-refused",
                        tr(gryt_core::moderation::NOT_CONNECTED),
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

    pub fn toggle_bot_permission(&self, registration_id: &str, permission: &str) {
        self.shared.lock().expect("ui state").tick_bot(registration_id, permission);
    }

    pub fn decide_bot(&self, registration_id: &str, approved: bool) {
        let Some(command) = self.shared.lock().expect("ui state").answer_bot(registration_id, approved) else { return };
        self.bot_emit(command);
    }

    pub fn revoke_bot(&self, registration_id: &str) {
        self.bot_emit(Command::RevokeBot(registration_id.to_string()));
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

    pub fn delete_webhook(&mut self, id: &str, cx: &mut Context<Self>) {
        self.webhook_request("DELETE", format!("/{id}"), None, Hook::Deleted(id.to_string()), cx);
    }

    pub fn type_webhook_name(&self, id: &str, text: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.webhook_names.insert(id.to_string(), text.to_string());
    }

    pub fn edit_webhook_name(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = {
            let mut st = self.shared.lock().expect("ui state");
            let current = st.webhooks.iter().find(|w| w.webhook_id == id).map(|w| w.display_name.clone()).unwrap_or_default();
            let text = st.webhook_names.entry(id.to_string()).or_insert(current).clone();
            st.webhook_editing = Some(id.to_string());
            text
        };
        let field = self.overview_fields.webhook_name.clone();
        field.update(cx, |f, cx| f.set_text_quietly(text, cx));
        let focus = field.read(cx).focus_handle.clone();
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    fn webhook_name_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.overview_fields.webhook_name.read(cx).text().to_string();
        let (id, wait) = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(id) = st.webhook_editing.clone() else { return };
            if st.webhook_names.get(&id) == Some(&text) {
                return;
            }
            st.webhook_names.insert(id.clone(), text);
            st.webhook_name_wait += 1;
            (id, st.webhook_name_wait)
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| {
                if this.shared.lock().expect("ui state").webhook_name_wait == wait {
                    this.commit_webhook_name(&id, cx);
                }
            });
        })
        .detach();
    }

    fn leave_webhook_name(&mut self, cx: &mut Context<Self>) {
        let id = {
            let mut st = self.shared.lock().expect("ui state");
            st.webhook_name_wait += 1;
            st.webhook_editing.take()
        };
        if let Some(id) = id {
            self.commit_webhook_name(&id, cx);
            cx.notify();
        }
    }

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

    pub fn set_webhook_channel(&mut self, id: &str, channel_id: &str, cx: &mut Context<Self>) {
        self.webhook_request(
            "PATCH",
            format!("/{id}"),
            Some(serde_json::json!({ "channel_id": channel_id }).to_string()),
            Hook::Saved(id.to_string()),
            cx,
        );
    }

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
            toasts::line("webhook-copied", tr(gryt_core::webhooks::COPIED), toasts::Tone::Good, now_ms()),
        );
    }

    pub fn copy_bot_token(&self, cx: &mut Context<Self>) {
        let token = self.shared.lock().expect("ui state").bot_token.clone();
        let Some((_, token)) = token else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(token));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(
            &mut st,
            toasts::line("bot-copied", tr(gryt_core::bots::COPIED), toasts::Tone::Good, now_ms()),
        );
    }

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

    fn fake_grid(&self) {
        use gryt_core::invites::Definition;
        let all: Vec<String> = gryt_core::permission_labels::LABELS.iter().map(|(id, _, _)| id.to_string()).collect();
        let take = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let guest = take(&["read_messages", "add_reactions", "join_voice", "view_members"]);
        let mut member = guest.clone();
        member.extend(take(&["send_messages", "attach_files", "speak", "share_video", "share_screen", "join_browser", "change_nickname", "change_avatar", "create_invite", "send_direct_messages"]));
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

    pub fn open_report_user(
        &self,
        target: gryt_core::report_user::Target,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.open_report_user_on(None, target, window, cx);
    }

    pub fn open_report_user_on(
        &self,
        host: Option<String>,
        target: gryt_core::report_user::Target,
        window: &mut Window,
        cx: &mut App,
    ) {
        let there = self.report_server(host.as_deref());
        let already = gryt_core::report_user::is_blocked(&there.0.lock().expect("ui state").blocked, &target.server_user_id);
        {
            let mut st = self.shared.lock().expect("ui state");
            st.report_host = host;
            st.report_user = Some(gryt_core::report_user::Draft::open(target, already));
        }
        self.report_reason.update(cx, |f, cx| f.clear(window, cx));
        let handle = self.report_reason.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn open_server_confirm(&self, pending: server_confirm::Pending, window: &mut Window, cx: &mut App) {
        for f in [&self.kick_reason, &self.ban_reason, &self.ban_phrase] {
            f.update(cx, |f, cx| f.clear(window, cx));
        }
        let focus = match pending {
            server_confirm::Pending::Kick { .. } => Some(self.kick_reason.read(cx).focus_handle.clone()),
            server_confirm::Pending::Ban { .. } => Some(self.ban_reason.read(cx).focus_handle.clone()),
            server_confirm::Pending::Disconnect { .. } | server_confirm::Pending::MakeOwner { .. } | server_confirm::Pending::DeleteItem { .. } => None,
        };
        self.shared.lock().expect("ui state").server_confirm = Some(pending);
        if let Some(handle) = focus {
            window.focus(&handle, cx);
        }
    }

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

    pub fn drop_sidebar_item(&mut self, moved: &str, target: &str, dx: f32) {
        let mut st = self.shared.lock().expect("ui state");
        let Some((order, parent)) = sidebar_drag::plan(&st, moved, target, dx) else { return };
        let item = st.sidebar.iter().find(|i| i.id == moved).cloned();
        let from = gryt_core::sidebar::folder_of(&st.sidebar, moved);
        let into_folder = item.as_ref().is_some_and(|i| i.kind == gryt_core::sidebar::Kind::Channel) && parent.is_some() && parent != from;
        let (Some(item), Some(folder_id), true) = (item, parent, into_folder) else {
            sidebar_drag::apply(&mut st.sidebar, &order);
            channel_motion::placed_by_hand();
            drop(st);
            let _ = self.commands.send(Command::SidebarReorder(order));
            return;
        };
        let channel_id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
        let before = st.sidebar.clone();
        sidebar_drag::apply(&mut st.sidebar, &order);
        channel_motion::placed_by_hand();
        st.folder_move = Some(sidebar_drag::FolderMove { order, item_id: item.id, channel_id: channel_id.clone(), folder_id, from, asking: false, before });
        st.folder_move_action = None;
        self.folder_move_asked = now_ms();
        drop(st);
        let _ = self.commands.send(Command::GetScope { channel_id: Some(channel_id), folder_id: None });
    }

    pub fn answer_folder_move(&self, follow: Option<bool>) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(mv) = st.folder_move.take() else { return };
        let Some(follow) = follow else {
            if !mv.before.is_empty() {
                st.sidebar = mv.before;
            }
            return;
        };
        if follow {
            // A follow that reaches the server before the move follows nothing, so it waits for the sidebar.
            st.follow_after_move = Some((mv.item_id, mv.channel_id, mv.folder_id, now_ms() + 10_000));
        }
        drop(st);
        let _ = self.commands.send(Command::SidebarReorder(mv.order));
    }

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
            Pending::MakeOwner { id, .. } => Command::MemberRole { add: true, server_user_id: id, role: gryt_core::server_roles::OWNER_ROLE.into() },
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
        {
            let mut st = self.shared.lock().expect("ui state");
            st.report_user = None;
            st.report_host = None;
        }
        let handle = self.composer.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn dismiss_server_notice(&self, kind: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let host = st.host.clone();
        st.server_notices.dismiss(&host, kind);
        server_notice::save(&st);
    }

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

    pub fn answer_game(&self, app_id: &str, answer: &str) {
        game_detect::answer(app_id, Some(answer));
        self.shared.lock().expect("ui state").game_prompts.retain(|(id, _)| id != app_id);
    }

    pub fn toggle_report_user_block(&self) {
        if let Some(d) = self.shared.lock().expect("ui state").report_user.as_mut() {
            d.also_block = !d.also_block;
        }
    }

    fn report_server(&self, host: Option<&str>) -> (Arc<Mutex<Shared>>, UnboundedSender<Command>) {
        host.and_then(|h| self.servers.iter().find(|s| s.host == h))
            .map(|s| (s.shared.clone(), s.commands.clone()))
            .unwrap_or_else(|| (self.shared.clone(), self.commands.clone()))
    }

    pub fn submit_report_user(&self, window: &mut Window, cx: &mut App) {
        let reason = self.report_reason.read(cx).text().to_string();
        let (draft, host) = {
            let st = self.shared.lock().expect("ui state");
            let Some(draft) = st.report_user.clone() else { return };
            (draft, st.report_host.clone())
        };
        let (shared, commands) = self.report_server(host.as_deref());
        let submit = {
            let mut st = shared.lock().expect("ui state");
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
        let _ = commands.send(Command::ReportUser {
            server_user_id: submit.server_user_id.clone(),
            reason: submit.reason,
        });
        if submit.also_block {
            let _ = commands.send(Command::Block(submit.server_user_id));
        }
        self.close_report_user(window, cx);
    }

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
        let placeholder = gryt_core::bug_report::copy(kind).placeholder.english();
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
        crash::install();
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

    pub fn toggle_bug_logs(&self) {
        if let Some(f) = self.shared.lock().expect("ui state").bug_report.as_mut() {
            f.logs = if f.logs.is_some() { None } else { Some([log_capture::recent(), call_stats::lines()].concat()) };
        }
    }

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
                    let assertion = seed_store::seed()
                        .and_then(|seed| br::sign(&seed, &body, (now_ms() / 1000) as u64, &br::random_uuid()))
                        .map_err(|e| eprintln!("reports  not signed: {e}"))
                        .ok();
                    let mut headers = vec![("X-Gryt-App", br::APP)];
                    headers.extend(assertion.as_deref().map(|a| ("X-Gryt-Identity", a)));
                    tokio::time::timeout(
                        std::time::Duration::from_millis(br::TIMEOUT_MS),
                        gryt_core::http::post_with_headers(&url, 64 * 1024, &sent, &headers),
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
                    Some(tr(br::NETWORK_FAILED).to_string())
                }
                Err(_) => Some(tr(br::NETWORK_FAILED).to_string()),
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
                st.reports_error = Some(tr(rp::NOT_CONNECTED).to_string());
                false
            } else if st.token.is_empty() {
                st.reports_loading = false;
                st.reports_error = Some(tr(rp::JOIN_AGAIN).to_string());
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

    pub fn toggle_grid_cell(&self, role_id: &str, permission: &str) {
        use gryt_core::role_grid as rg;
        if gryt_core::role_order::read_only(role_id) {
            return;
        }
        let mut st = self.shared.lock().expect("ui state");
        let Some(def) = st.role_defs.iter().find(|d| d.id == role_id).cloned() else {
            return;
        };
        let current = st.role_drafts.get(role_id).cloned().unwrap_or_else(|| def.permissions.clone());
        let on = !current.iter().any(|p| p == permission);
        st.role_drafts.insert(role_id.to_string(), rg::with_permission(&current, permission, on));
    }

    pub fn set_grid_compare(&self, on: bool) {
        self.shared.lock().expect("ui state").grid_compare = on;
    }

    pub fn set_grid_side(&self, left: bool, role_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let (mut l, mut r) = st.grid_pair.clone().unwrap_or_default();
        if left { l = role_id.to_string() } else { r = role_id.to_string() }
        st.grid_pair = Some((l, r));
        st.grid_compare = true;
    }

    fn save_role_def(&self, change: impl FnOnce(&mut gryt_core::invites::Definition)) {
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            if st.role_editing.as_deref() == Some(gryt_core::role_order::NEW_ROLE) {
                if let Some(def) = st.role_new.as_mut() {
                    change(def);
                }
                return;
            }
            st.role_editing.clone()
        };
        if let Some(id) = payload {
            self.stage_role_def(&id, change);
        }
    }

    pub fn toggle_role_mention(&self) {
        self.save_role_def(|d| d.mentionable = d.mentionable.map(|m| !m));
    }

    pub fn toggle_role_invite(&self) {
        self.save_role_def(|d| d.grantable_by_invite = !d.grantable_by_invite);
    }

    pub fn commit_role_auto(&self) {
        let typed = {
            let st = self.shared.lock().expect("ui state");
            let id = st.role_editing.as_ref();
            let held = id.and_then(|id| st.role_defs.iter().find(|d| &d.id == id));
            let typed = id.and_then(|id| st.role_auto.get(id).cloned());
            typed.filter(|(days, messages)| {
                held.is_some_and(|d| {
                    d.auto_grant_after_days != gryt_core::role_settings::parse_count(days)
                        || d.auto_grant_after_messages != gryt_core::role_settings::parse_count(messages)
                })
            })
        };
        let Some((days, messages)) = typed else { return };
        self.save_role_def(move |d| {
            d.auto_grant_after_days = gryt_core::role_settings::parse_count(&days);
            d.auto_grant_after_messages = gryt_core::role_settings::parse_count(&messages);
        });
    }

    pub fn set_role_default(&self, account: bool, role_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let saved = if account { &st.role_defaults.account } else { &st.role_defaults.local };
        st.roles_draft.defaults[account as usize] = (saved != role_id).then(|| role_id.to_string());
    }

    pub fn send_role_default(&self, account: bool, role_id: &str) {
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
                &user_replace::members(&st),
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

    pub fn pick_invite_role(&self, role: String) {
        self.shared.lock().expect("ui state").invite_draft.grants_role = role;
    }

    pub fn toggle_infinite_uses(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.invite_draft.infinite = !st.invite_draft.infinite;
    }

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
                let mut wrong = toasts::line("invite-unreachable", tr(inv::UNREACHABLE), toasts::Tone::Bad, now);
                wrong.until = now + inv::UNREACHABLE_MS;
                let mut fix = toasts::line("invite-unreachable-fix", tr(inv::UNREACHABLE_FIX), toasts::Tone::Plain, now);
                fix.until = now + inv::UNREACHABLE_FIX_MS;
                fix.stacked = true;
                toasts::push(&mut st, wrong);
                toasts::push(&mut st, fix);
            }
        }
    }

    pub fn copy_open_link(&self, cx: &mut Context<Self>) {
        let host = self.shared.lock().expect("ui state").host.clone();
        self.copy_open_link_at(&host, cx);
    }

    pub fn copy_open_link_at(&self, host: &str, cx: &mut Context<Self>) {
        use gryt_core::invites as inv;
        let mut st = self.shared.lock().expect("ui state");
        match inv::open_server_link(host, invites::hosted(host).as_ref()) {
            inv::OpenLink::Ok(url) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
                toasts::push(&mut st, toasts::line("invite-copy", tr(inv::COPIED), toasts::Tone::Good, now_ms()));
            }
            inv::OpenLink::NoPublicAddress { hosted } => {
                let mut no = toasts::line("invite-no-address", tr(inv::NO_PUBLIC_ADDRESS), toasts::Tone::Bad, now_ms());
                no.until = now_ms() + 7_000;
                toasts::push(&mut st, no);
                if hosted {
                    let text = tr("Add a public IP or hostname under Settings \u{2192} My servers, then copy the link again.");
                    let mut add = toasts::line("invite-add-address", text, toasts::Tone::Plain, now_ms());
                    (add.until, add.icon) = (now_ms() + 10_000, Some(icons::INFO_FILL));
                    toasts::push(&mut st, add);
                }
            }
        }
    }

    pub fn emoji_fields(&self) -> emoji_upload::Fields<'_> {
        emoji_upload::Fields {
            rename: &self.emoji_name,
        }
    }

    pub fn dismiss_bot_token(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.bot_token = None;
    }

    pub fn unban(&self, gryt_user_id: &str) {
        let _ = self.commands.send(Command::Unban { gryt_user_id: gryt_user_id.to_string() });
    }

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
                        reason: Some(tr("Flood: 40 messages in 12 seconds.").into()),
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
                        meta: Some(json!(tr("Flood: 40 messages in 12 seconds."))),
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
                        note: Some(tr("Henrik sent me, we play on Thursdays.").into()),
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

    fn typed_into(&mut self, field: &gpui::Entity<composer::Composer>, slot: fn(&mut Shared) -> &mut String, cx: &mut Context<Self>) {
        let text = field.read(cx).text().to_string();
        let mut st = self.shared.lock().expect("ui state");
        let at = slot(&mut st);
        if *at != text {
            *at = text;
            drop(st);
            cx.notify();
        }
    }

    pub fn edit_role(&self, id: &str, cx: &mut Context<Self>) {
        self.commit_role_name(cx);
        self.shared.lock().expect("ui state").role_editing = Some(id.to_string());
        self.show_role_name(cx);
    }

    // Says why when nothing more can be sent to this person yet.
    fn dm_waits(&self) -> bool {
        let mut st = self.shared.lock().expect("ui state");
        let Some(why) = message_requests::standing(&st).and_then(|(s, name)| s.text_refusal(&name, "")) else { return false };
        toasts::push(&mut st, toasts::line("message-request", why, toasts::Tone::Plain, now_ms()));
        true
    }

    pub fn toggle_requests(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.requests_expanded = !st.requests_expanded;
    }

    pub fn answer_message_request(&mut self, host: &str, conversation_id: &str, accept: bool) {
        let Some(at) = self.servers.iter().position(|s| s.host == host) else { return };
        let commands = self.servers[at].commands.clone();
        // True only when the server is waiting for the answer as well.
        let asked = let_in::store().answer(host, conversation_id, accept);
        {
            let mut st = self.servers[at].shared.lock().expect("ui state");
            if accept {
                st.pending_request = Some(conversation_id.to_string());
            } else if let Some(mls) = &st.mls {
                let _ = mls.send(mls_desktop::Job::Forget { conversation_id: conversation_id.to_string() });
            }
        }
        if asked {
            let _ = commands.send(Command::AnswerMessageRequest { conversation_id: conversation_id.to_string(), accept });
        } else if accept {
            return self.open_dm(conversation_id);
        }
        if accept && at != self.active {
            self.switch_to(at);
            self.shared.lock().expect("ui state").panel = Panel::Messages;
        }
    }

    pub fn back_to_tiny_list(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.tiny_list_over = st.dm_open.clone();
    }

    pub fn open_dm(&mut self, conversation_id: &str) {
        let here = self.shared.lock().expect("ui state").host.clone();
        let entries = dm_feeds::store().all();
        let on = |h: &str| entries.iter().any(|e| e.host == h && e.conversation.conversation_id == conversation_id);
        // As DmSpaceSidebar: a DM on another server moves that server underneath and stays in Messages.
        if !on(&here) && let Some(ix) = self.servers.iter().position(|s| on(&s.host)) {
            self.switch_to(ix);
            self.shared.lock().expect("ui state").panel = Panel::Messages;
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            st.left_fold.shut(now_ms());
            st.leave_expanded(conversation_id);
            st.dm_open = Some(conversation_id.to_string());
            dm_space::note_open(conversation_id);
            st.tiny_list_over = None;
            st.dm_message_pins.clear();
            st.unread.remove(conversation_id);
            dm_menu::set_unread(&st.host, conversation_id, false);
            if let Some(mls) = st.mls.clone() {
                let _ = mls.send(mls_desktop::Job::Opened { conversation_id: conversation_id.to_string() });
            }
        }
        let _ = self.commands.send(Command::FetchPins {
            conversation_id: conversation_id.to_string(),
        });
        // A 1:1 needs it too: the server's own lines (theme changes) aren't in the local archive.
        let _ = self.commands.send(Command::FetchHistory { conversation_id: conversation_id.to_string(), limit: PAGE });
    }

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
        for (id, name, status) in dms::people() {
            st.members.push(Row {
                id,
                name: name.to_string(),
                tag: None,
                role: "member".into(),
                presence: status.into(),
                voice: None,
                level: 0.0,
                target: 0.0,
                avatar: None,
                worn: None,
                banner: None,
                avatar_video: false,
                activity: (name == "Carlo").then(|| "Factorio".to_string()),
                game: None,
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
        let mut st = self.shared.lock().expect("ui state");
        st.keep_call_width();
        st.voice_stop = stop;
    }

    pub fn cycle_voice_stop(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let room = st.grip_room();
        st.voice_stop = gryt_core::voice_grip::next_stop(st.voice_stop, room);
    }

    pub fn stay_in_call(&self) {
        if let Some(tx) = SFU_STILL_HERE.get() {
            let _ = tx.send(());
        }
        let call = self.call_server().0;
        let mut st = call.lock().expect("ui state");
        if st.alone_since.is_some() {
            st.alone_since = Some(now_ms());
            st.alone_countdown = None;
        }
    }

    fn tick_peer_sounds(&self) {
        use gryt_core::voice_call::{peer_change, peers_in_channel, PeerChange};
        type Seen = (usize, String, std::collections::BTreeSet<String>);
        static LAST: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
        let now: Option<Seen> = {
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            (st.voice_state == gryt_core::voice_lifecycle::Connection::Connected).then_some(()).and(st.in_voice.clone()).map(|ch| {
                let peers = peers_in_channel(&st.roster, &ch, &st.me);
                (std::sync::Arc::as_ptr(&call) as usize, ch, peers)
            })
        };
        let before = std::mem::replace(&mut *LAST.lock().expect("peer sounds"), now.clone());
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
            let call = self.call_server().0;
            let mut st = call.lock().expect("ui state");
            let alone = !gryt_core::voice_lifecycle::opening(st.voice_state)
                && st.in_voice.as_deref().is_some_and(|ch| {
                    dm_feeds::store().for_host(&st.host).iter().any(|c| c.conversation_id == ch)
                        && crate::voice_view::in_channel(&st.roster, ch, Some(ch), &st.me).iter().all(|id| *id == st.me)
                });
            if !alone {
                st.alone_since = None;
                st.alone_countdown = None;
                (false, false)
            } else {
                let since = *st.alone_since.get_or_insert_with(now_ms);
                let limit = SFU_ALONE_SECONDS.lock().expect("alone").unwrap_or(ALONE_SECONDS);
                let count = call_countdown((now_ms() - since) / 1000, limit);
                st.alone_countdown = count.seconds_left;
                (count.ended, true)
            }
        };
        if ended && alone_now {
            self.leave_voice();
        }
    }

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

    pub fn set_contact_global(&self, kind: gryt_core::contact_prefs::Kind, rule: gryt_core::contact_prefs::Rule) {
        use gryt_core::contact_prefs::Kind;
        let mut stored = local_store::contact_prefs();
        match kind {
            Kind::Messages => stored.global.messages = rule,
            Kind::Calls => stored.global.calls = rule,
        }
        local_store::save_contact_prefs(&stored);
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

    pub fn set_contact_override(&self, host: &str, kind: gryt_core::contact_prefs::Kind, rule: Option<gryt_core::contact_prefs::Rule>) {
        let mut stored = local_store::contact_prefs();
        gryt_core::contact_prefs::set_server_rule(&mut stored, host, kind, rule);
        local_store::save_contact_prefs(&stored);
        if let Some(server) = self.servers.iter().find(|s| s.host == host) {
            gryt_core::contact_prefs::set_server_rule(&mut server.shared.lock().expect("ui state").contact_prefs, host, kind, rule);
            push_contact_prefs(server);
        }
    }

    pub fn close_dm_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").dm_menu = None;
    }

    pub fn open_dm_menu(&self, open: dm_menu::Open) {
        self.close_row_menu();
        self.close_list_menu();
        self.shared.lock().expect("ui state").dm_menu = Some(open);
    }

    pub fn close_list_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").list_menu = None;
    }

    pub fn close_friend_menu(&self) {
        self.shared.lock().expect("ui state").friend_menu = None;
    }

    pub fn open_friend_menu(&self, open: friend_menu::Open) {
        self.close_row_menu();
        self.close_server_menu();
        self.close_account_menu();
        self.close_rail_menu();
        self.close_list_menu();
        self.shared.lock().expect("ui state").friend_menu = Some(open);
    }

    pub fn open_list_menu(&self, at: gpui::Point<gpui::Pixels>) {
        if !self.shared.lock().expect("ui state").permissions.iter().any(|p| p == "manage_channels") {
            return;
        }
        self.close_row_menu();
        self.close_server_menu();
        self.close_account_menu();
        self.close_rail_menu();
        self.shared.lock().expect("ui state").list_menu = Some(at);
    }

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

    pub fn set_suppress_everyone(&self, host: &str, on: bool) {
        notify_prefs::set_suppress_everyone(host, on);
        if let Some(server) = self.servers.iter().find(|s| s.host == host) {
            let _ = server.commands.send(Command::ListMentions);
        }
    }

    pub fn close_account_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").account_menu = false;
    }

    pub fn close_server_menu(&self) {
        sidebar_menu::close_sub();
        self.shared.lock().expect("ui state").server_menu = false;
    }

    pub fn copy_server_address(&self, host: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(host.to_string()));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("server-address", tr("Server address copied"), toasts::Tone::Good, now_ms()));
    }

    pub fn close_row_menu(&self) {
        sidebar_menu::close_sub();
        let mut st = self.shared.lock().expect("ui state");
        st.row_menu = None;
        st.user_menu = None;
    }

    pub fn copy_user_id(&self, server_user_id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(server_user_id.to_string()));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("copy-id", tr(gryt_core::user_menu::COPIED), toasts::Tone::Good, now_ms()));
    }

    pub fn block(&self, server_user_id: &str, on: bool) {
        if on {
            hide_dm_with(&mut self.shared.lock().expect("ui state"), server_user_id);
        }
        let id = server_user_id.to_string();
        let _ = self.commands.send(if on { Command::Block(id) } else { Command::Unblock(id) });
    }

    pub fn mark_read(&self, scope: &gryt_core::mark_read::Scope) {
        mark_read_in(&self.shared, &self.commands, scope);
    }

    pub fn mark_host_read(&self, host: &str) {
        self.mark_read_on(host, &gryt_core::mark_read::Scope::Server);
    }

    pub fn mark_read_on(&self, host: &str, scope: &gryt_core::mark_read::Scope) {
        if let Some(s) = self.servers.iter().find(|s| s.host == host) {
            mark_read_in(&s.shared, &s.commands, scope);
        }
    }

    pub fn unblock_on(&self, host: &str, server_user_id: &str) {
        if let Some(s) = self.servers.iter().find(|s| s.host == host) {
            let _ = s.commands.send(Command::Unblock(server_user_id.to_string()));
        }
    }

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
                tr("Channel mention copied. Paste it into any message."),
                toasts::Tone::Good,
                now_ms(),
            ),
        );
    }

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

    pub fn hide_conversation(&self, conversation_id: &str, title: &str) {
        let mut st = self.shared.lock().expect("ui state");
        gryt_core::hidden::hide(&mut st.hidden, conversation_id, now_ms());
        hidden_dms::save(&st.host, &st.me, &st.hidden);
        st.unread.remove(conversation_id);
        st.first_unread.remove(conversation_id);
        let until = now_ms() + gryt_core::hidden::UNDO_MS as i64;
        toasts::push(
            &mut st,
            toasts::Toast {
                id: format!("hidden:{conversation_id}"),
                text: gryt_core::hidden::hid_line(title),
                action: Some((
                    tr("Undo").into(),
                    toasts::Action::UnhideConversation {
                        conversation_id: conversation_id.to_string(),
                    },
                )),
                until,
                tone: toasts::Tone::Plain,
                stacked: false,
                close: false,
                second: None,
                place: None,
                icon: None,
            },
        );
    }

    pub fn toast_action(&mut self, id: &str, action: &toasts::Action) {
        if *action == toasts::Action::RetryVoice {
            toasts::dismiss(&mut self.shared.lock().expect("ui state"), id);
            self.retry_voice();
            return;
        }
        if *action == toasts::Action::RetryCamera {
            toasts::dismiss(&mut self.shared.lock().expect("ui state"), id);
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            self.set_camera(true);
            return;
        }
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
            toasts::Action::NotMe { host, ask_id } => {
                if let Some(s) = self.servers.iter().find(|s| s.host == *host) {
                    let _ = s.commands.send(Command::ApproveDeny(ask_id.clone()));
                }
                st.pairing.not_me = true;
            }
            toasts::Action::ApproveDevice => {
                st.linking.approve = Some(crate::linking::Approver::Code { wrong: false });
            }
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
            toasts::Action::VoiceSettings => {
                st.user_settings = Some("sound-video/voice".into());
            }
            toasts::Action::SilenceMicWarning => {
                crate::prefs::set(&crate::prefs::MIC_SILENT_DISMISSED, true);
            }
            toasts::Action::RetryCamera | toasts::Action::RetryVoice => {}
            toasts::Action::Restart => crate::crash::relaunch(),
            toasts::Action::UndoReadme { channel_id, own } => {
                let _ = self.commands.send(Command::Readme(gryt_core::protocol::events::README_SET, serde_json::json!({ "channelId": channel_id, "own": own })));
            }
            toasts::Action::UndoEmojiDelete => st.emoji_doomed.clear(),
        }
        toasts::dismiss(&mut st, id);
    }

    fn agree_to_terms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        terms::agree();
        let (command, files, active) = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(command) = st.terms_queued.take() else { return };
            let active = match &command {
                Command::Send { conversation_id, thread_id: Some(t), .. } =>
                    st.thread.as_ref().is_some_and(|o| &o.thread.thread_id == t && &o.thread.conversation_id == conversation_id),
                Command::Send { conversation_id, .. } | Command::Edit { conversation_id, .. } =>
                    st.open.as_ref() == Some(conversation_id) && !(st.panel == Panel::Messages && st.dm_open.is_some()),
                _ => false,
            };
            (command, std::mem::take(&mut st.terms_files), active)
        };
        let thread = matches!(&command, Command::Send { thread_id: Some(_), .. });
        let thread = thread || self.shared.lock().expect("ui state").chain.is_some() && matches!(&command, Command::Send { text, .. } if self.thread_composer.read(cx).wire_text().trim() == text);
        let field = if thread { &self.thread_composer } else { &self.composer };
        let editor = field.read(cx);
        let same = active && editor.staged == files && match &command {
            Command::Send { text, .. } | Command::Edit { text, .. } => editor.wire_text().trim() == text,
            _ => false,
        };
        if same {
            field.update(cx, |c, cx| {
                c.staged.clear();
                c.clear(window, cx);
                cx.notify();
            });
        }
        if !files.is_empty() && matches!(command, Command::Send { .. }) {
            attach_upload::send(&self.shared, self.commands.clone(), files, command);
        } else {
            send_chat(&self.shared, &self.commands, command);
        }
    }

    fn close_menu(&self) {
        self.shared.lock().expect("ui state").menu = None;
        lightbox::close_menu();
    }

    fn open_poll(&self, window: &mut Window, cx: &mut App) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.poll_open = true;
            st.poll = poll_dialog::Draft::default();
        }
        self.poll_question.update(cx, |f, cx| f.clear(window, cx));
        for (i, field) in self.poll_options.iter().enumerate() {
            field.update(cx, |f, cx| {
                f.clear(window, cx);
                if i < 2 {
                    f.set_placeholder(trf!("Option {number}", number = i + 1));
                }
            });
        }
        let handle = self.poll_question.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    fn choose_attachments(&self, composer: gpui::Entity<composer::Composer>, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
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
        let for_page = self.shared.lock().expect("ui state").readme.edit.as_mut().map(|edit| {
            let roles = draft.limit_roles.then(|| draft.roles.clone());
            edit.poll = Some(serde_json::json!({ "question": question, "options": options, "multi": draft.multi, "anonymous": draft.anonymous, "ends_in_seconds": draft.ends_in_seconds, "allowed_roles": roles }));
            edit.poll_changed = true;
        });
        if for_page.is_some() {
            self.close_poll(window, cx);
            return;
        }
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

    fn vote(&self, conversation_id: &str, message_id: &str, choices: Vec<usize>) {
        let _ = self.commands.send(Command::Vote {
            conversation_id: conversation_id.to_string(),
            message_id: message_id.to_string(),
            choices,
        });
    }

    pub fn fetch_emotes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let link = self.import_url.read(cx).text().trim().to_string();
        let (base, token) = {
            let st = self.shared.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        let Some(listing) = gryt_core::emote_import::listing_for(&link) else {
            let mut st = self.shared.lock().expect("ui state");
            st.import_problem = Some(gryt_core::emote_import::problem_for(&link).to_string());
            cx.notify();
            return;
        };
        {
            let mut st = self.shared.lock().expect("ui state");
            st.import_fetching = true;
            st.import_problem = None;
            st.import_note = None;
            st.import_fetch += 1;
        }
        let fetch = self.shared.lock().expect("ui state").import_fetch;

        let url = format!("{base}{}", listing.path);
        let source = listing.source;
        let fixed = listing.title;
        type Listing = Option<(Option<String>, Vec<gryt_core::emote_import::Emote>, Option<String>)>;
        let (done, wait) = tokio::sync::oneshot::channel::<(Listing, Option<Vec<String>>)>();
        std::thread::spawn(move || {
            let existing = custom_emoji::fetch_names(&base);
            let _ = done.send((emote_import::fetch_listing(&url, &token, &base, source, fixed), existing));
        });
        cx.spawn(async move |this, cx| {
            let Ok((got, existing)) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.shared.lock().expect("ui state").import_fetch == fetch {
                    this.take_listing(got, existing, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn take_listing(
        &mut self,
        got: Option<(Option<String>, Vec<gryt_core::emote_import::Emote>, Option<String>)>,
        existing: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        use gryt_core::emote_import as core;
        let names = {
            let mut st = self.shared.lock().expect("ui state");
            st.import_fetching = false;
            let Some((title, emotes, problem)) = got else {
                st.import_problem = Some(tr("Could not read that listing.").into());
                return;
            };
            st.import_note = problem;
            if emotes.is_empty() {
                st.import_problem = Some(tr("No emotes found on that link.").into());
                return;
            }
            let existing = existing.unwrap_or_else(|| custom_emoji::cache().get(&st.http_base()).into_iter().map(|c| c.name).collect());
            let local = st.import_local;
            // One emote was asked for by name, so a clash shows it unticked, to replace or skip, rather than hiding it.
            let single = emotes.len() == 1;
            let fresh: Vec<_> = emotes.into_iter().filter(|e| local || single || !existing.contains(&core::sanitize_name(&e.code))).collect();
            if fresh.is_empty() {
                st.import_problem = Some(tr("You already have every emote on that link.").into());
                return;
            }
            if fresh.len() > emote_import::FETCH_CAP {
                st.import_note = Some(trf!(
                    "Showing {shown} of the {total} you don't have yet. Import these, then fetch again for the next ones.",
                    shown = emote_import::FETCH_CAP,
                    total = fresh.len()
                ));
            }
            let emotes: Vec<_> = fresh.into_iter().take(emote_import::FETCH_CAP).collect();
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
                    selected: winners.iter().any(|(_, w)| *w == at) && (local || !existing.contains(&core::sanitize_name(&e.code))),
                    check: Default::default(),
                    status: emote_import::Status::Idle,
                    progress: 0,
                    last_error: None,
                    finished_at: 0,
                    job: None,
                })
                .collect();
            st.import_title = title;
            emote_import::settle(&mut st.import_emotes, &existing);
            st.import_emotes.iter().map(|r| r.name.clone()).collect::<Vec<_>>()
        };
        while self.import_names.len() < names.len() {
            let target = self.target.clone();
            let field = cx.new(move |cx| composer::Composer::bare(cx, target, "shortcode"));
            self._overview_blur.push(cx.observe(&field, |this: &mut Client, _, cx| this.import_name_typed(cx)));
            self.import_names.push(field);
        }
        self.sync_import_fields(&names, cx);
        self.import_url.update(cx, |f, cx| f.set_text_quietly("", cx));
    }

    fn sync_import_fields(&mut self, names: &[String], cx: &mut Context<Self>) {
        let fields = self.import_names.clone();
        for (field, name) in fields.iter().zip(names) {
            let name = name.clone();
            field.update(cx, |f, cx| f.set_text_quietly(name, cx));
        }
    }

    fn import_name_typed(&mut self, cx: &mut Context<Self>) {
        self.read_import_fields(cx);
        cx.notify();
    }

    fn read_import_fields(&mut self, cx: &mut Context<Self>) {
        let texts: Vec<String> = self
            .import_names
            .iter()
            .map(|f| f.read(cx).text().to_string())
            .collect();
        let mut st = self.shared.lock().expect("ui state");
        for (row, text) in st.import_emotes.iter_mut().zip(&texts) {
            row.name = text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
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
            st.import_note = None;
            if std::mem::take(&mut st.import_local) {
                emoji_upload::sweep_unpacked();
            }
        }
        self.import_filter.update(cx, |f, cx| f.set_text_quietly("", cx));
        cx.notify();
    }

    // Closing drops a listing that's loading or waiting to be picked from; an import that has started keeps going.
    pub fn close_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keep = {
            let mut st = self.shared.lock().expect("ui state");
            st.import_open = false;
            if !st.importing {
                st.import_fetch += 1;
                st.import_fetching = false;
            }
            st.importing
        };
        if !keep {
            self.clear_import(window, cx);
            self.import_url.update(cx, |f, cx| f.set_text_quietly("", cx));
        }
        cx.notify();
    }

    pub fn finish_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_import(window, cx);
        self.shared.lock().expect("ui state").import_open = false;
    }

    pub fn import_emotes(&mut self, cx: &mut Context<Self>) {
        self.read_import_fields(cx);
        emote_import::IMPORTED.store(0, std::sync::atomic::Ordering::Relaxed);
        for _ in 0..emote_import::CONCURRENCY {
            let next = {
                let st = self.shared.lock().expect("ui state");
                emote_import::next_to_import(&st.import_emotes, true)
            };
            let Some(at) = next else { break };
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
            row.job = None;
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
            let queued = st.import_emotes.get(at).is_some_and(|r| r.job.is_some());
            let status = match (ok, queued) {
                (false, _) => emote_import::Status::Error,
                (true, true) => emote_import::Status::Processing,
                (true, false) => emote_import::Status::Done,
            };
            emote_import::resolve(&mut st, at, status);
            drop(st);
            if status == emote_import::Status::Done {
                custom_emoji::cache().refresh(&base);
            }
            let _ = done.send(ok);
        });
        cx.spawn(async move |this, cx| {
            let Ok(_) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                let next = {
                    let st = this.shared.lock().expect("ui state");
                    emote_import::next_to_import(&st.import_emotes, false)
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

    pub fn take_emoji_files(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let max = gryt_core::emoji_files::DEFAULT_MAX_EMOJI_BYTES;
        let (zips, mut paths): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| gryt_core::emoji_files::is_zip(&p.to_string_lossy()));
        let (mut zip_non_image, mut zip_dropped) = (0, 0);
        let mut zip_notes: Vec<String> = Vec::new();
        let mut said: Vec<(String, String, toasts::Tone)> = Vec::new();
        for zip in zips {
            let unpacked = emoji_upload::unpack_zip(&zip, max);
            zip_non_image += unpacked.non_image;
            zip_dropped += unpacked.dropped;
            let id = format!("emoji-zip-{}", unpacked.label);
            match unpacked.note {
                Some(note) => {
                    said.push((id, note.clone(), toasts::Tone::Bad));
                    zip_notes.push(note);
                }
                None => said.push((id, trn!(unpacked.paths.len(), "Extracted {count} image from \"{file}\".", "Extracted {count} images from \"{file}\".", file = unpacked.label), toasts::Tone::Good)),
            }
            paths.extend(unpacked.paths);
        }
        let sized: Vec<(String, u64)> = paths
            .iter()
            .map(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                (name, size)
            })
            .collect();
        let (taken, mut skipped) = gryt_core::emoji_files::sort_selection(&sized, max);
        let skipped_toast = emoji_upload::skipped_line(&skipped, zip_non_image, zip_dropped, max);
        skipped.unsupported += zip_non_image + zip_dropped;
        let mut st = self.shared.lock().expect("ui state");
        for (id, text, tone) in said {
            toasts::push(&mut st, toasts::line(&id, text, tone, now_ms()));
        }
        if let Some(text) = skipped_toast {
            toasts::push(&mut st, toasts::line("emoji-skipped", text, toasts::Tone::Bad, now_ms()));
        }
        let notes: Vec<String> = skipped.line().into_iter().chain(zip_notes).collect();
        st.emoji_skipped = (!notes.is_empty()).then(|| notes.join(" "));
        if st.importing {
            toasts::push(&mut st, toasts::line("emoji-busy", tr("Wait for the import that's running to finish."), toasts::Tone::Bad, now_ms()));
            return;
        }
        let emotes: Vec<gryt_core::emote_import::Emote> = paths
            .iter()
            .filter(|p| taken.contains(&p.file_name().unwrap_or_default().to_string_lossy().to_string()))
            .map(|p| {
                let path = p.to_string_lossy().to_string();
                let filename = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                images::allow_local(&path);
                gryt_core::emote_import::Emote {
                    id: path.clone(),
                    code: gryt_core::emoji_files::derive_name(&filename),
                    animated: matches!(ext.as_str(), "webm" | "mp4") || std::fs::read(p).is_ok_and(|b| emoji_motion::moves(&b)),
                    image_type: if ext == "jpg" { "jpeg".into() } else { ext },
                    preview_url: path.clone(),
                    file_url: path,
                }
            })
            .collect();
        if emotes.is_empty() {
            return;
        }
        st.import_open = true;
        st.import_local = true;
        st.import_problem = None;
        drop(st);
        self.take_listing(Some((None, emotes, None)), None, cx);
        cx.notify();
    }

    pub fn start_renaming(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.emoji_editing = Some(name.to_string());
            st.emoji_error = None;
        }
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

    pub fn clear_renaming(&mut self, cx: &mut Context<Self>) {
        let mut st = self.shared.lock().expect("ui state");
        st.emoji_editing = None;
        st.emoji_error = None;
        drop(st);
        cx.notify();
    }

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
            emoji_list::Rename::Unchanged => self.clear_renaming(cx),
            emoji_list::Rename::Refused(why) => {
                self.shared.lock().expect("ui state").emoji_error = Some(why);
            }
            emoji_list::Rename::Send(_) if token.is_empty() => {}
            emoji_list::Rename::Send(to) => {
                let url = format!("{base}/api/emojis/{}", custom_emoji::escape(from));
                let body = serde_json::json!({ "name": to }).to_string();
                let sent = emoji_list::Sent(from.to_string(), to);
                self.emoji_request("PATCH", url, token, Some(body), base, sent, cx);
            }
        }
    }

    fn emoji_names(&self) -> Vec<String> {
        let st = self.shared.lock().expect("ui state");
        custom_emoji::cache().get(&st.http_base()).into_iter().map(|c| c.name).filter(|n| !st.emoji_doomed.contains(n)).collect()
    }

    pub fn press_emoji(&mut self, name: &str) {
        self.shared.lock().expect("ui state").emoji_picks.press(name);
    }

    pub fn drag_emoji(&mut self, name: &str) -> bool {
        let order = self.emoji_names();
        self.shared.lock().expect("ui state").emoji_picks.drag(&order, name)
    }

    pub fn click_emoji(&mut self, name: &str, range: bool, toggle: bool) {
        let order = self.emoji_names();
        let mut st = self.shared.lock().expect("ui state");
        if st.emoji_picks.dragged() {
            return;
        }
        let toggle = toggle || st.emoji_selecting || !st.emoji_picks.selected.is_empty();
        st.emoji_picks.click(&order, name, range, toggle);
    }

    pub fn select_all_emoji(&mut self) {
        let all = self.emoji_names();
        self.shared.lock().expect("ui state").emoji_picks.all(&all);
    }

    pub fn clear_emoji_selection(&mut self) {
        let mut st = self.shared.lock().expect("ui state");
        st.emoji_picks = Default::default();
        st.emoji_selecting = false;
    }

    // Hidden at once, sent after the Undo toast runs out; a second delete sends the first right away.
    pub fn delete_picked_emoji(&mut self, cx: &mut Context<Self>) {
        self.send_doomed_emoji();
        let doom = {
            let mut st = self.shared.lock().expect("ui state");
            let picked = std::mem::take(&mut st.emoji_picks).selected;
            if picked.is_empty() {
                return;
            }
            st.emoji_selecting = false;
            let mut toast = toasts::line("emoji-undo", trn!(picked.len(), "Deleted {count} emoji", "Deleted {count} emoji"), toasts::Tone::Plain, now_ms());
            toast.until = now_ms() + 5_000;
            toast.action = Some((tr("Undo").into(), toasts::Action::UndoEmojiDelete));
            toasts::push(&mut st, toast);
            st.emoji_doomed = picked;
            st.emoji_doom += 1;
            st.emoji_doom
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
            let _ = this.update(cx, |this, cx| {
                if this.shared.lock().expect("ui state").emoji_doom == doom {
                    this.send_doomed_emoji();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send_doomed_emoji(&mut self) {
        let (names, all, base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            let names = std::mem::take(&mut st.emoji_doomed);
            let base = st.http_base();
            let all = custom_emoji::cache().get(&base).iter().all(|c| names.contains(&c.name));
            toasts::dismiss(&mut st, "emoji-undo");
            (names, all, base, st.token.clone())
        };
        if names.is_empty() {
            return;
        }
        if token.is_empty() {
            let mut st = self.shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("emoji", tr(emoji_list::NOT_JOINED), toasts::Tone::Bad, now_ms()));
            return;
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            let urls: Vec<String> = if all { vec![format!("{base}/api/emojis/all")] } else { names.iter().map(|n| format!("{base}/api/emojis/{}", custom_emoji::escape(n))).collect() };
            let mut failed = None;
            for url in urls {
                match rt.block_on(gryt_core::http::send("DELETE", &url, 64 * 1024, Some(&token), None)) {
                    Ok(r) if (200..300).contains(&r.status) => {}
                    Ok(r) => failed = Some(emoji_list::refusal(r.status, &serde_json::from_slice(&r.body).unwrap_or(serde_json::Value::Null))),
                    Err(_) => failed = Some(tr("Failed to fetch").to_string()),
                }
            }
            custom_emoji::cache().refresh(&base);
            if let Some(why) = failed {
                toasts::push(&mut shared.lock().expect("ui state"), toasts::line("emoji", why, toasts::Tone::Bad, now_ms()));
            }
            crate::wake();
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn emoji_request(
        &mut self,
        method: &'static str,
        url: String,
        token: String,
        body: Option<String>,
        base: String,
        sent: emoji_list::Sent,
        cx: &mut Context<Self>,
    ) {
        let (done, wait) = tokio::sync::oneshot::channel::<Result<String, String>>();
        let what = sent.clone();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("emoji    no runtime: {e}");
                    return;
                }
            };
            let bearer = (!token.is_empty()).then_some(token.as_str());
            let body = body.as_deref().map(|b| gryt_core::http::Body::json(b.as_bytes()));
            let answer = match rt.block_on(gryt_core::http::send(method, &url, 64 * 1024, bearer, body.as_ref())) {
                Ok(r) => {
                    let said: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or(serde_json::Value::Null);
                    if (200..300).contains(&r.status) {
                        custom_emoji::cache().refresh(&base);
                        Ok(what.done())
                    } else {
                        Err(emoji_list::refusal(r.status, &said))
                    }
                }
                Err(_) => Err(tr("Failed to fetch").to_string()),
            };
            let _ = done.send(answer);
        });
        cx.spawn(async move |this, cx| {
            let Ok(answer) = wait.await else { return };
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(text) => {
                        toasts::push(&mut this.shared.lock().expect("ui state"), toasts::line("emoji", text, toasts::Tone::Good, now_ms()));
                        this.clear_renaming(cx);
                    }
                    Err(why) => this.shared.lock().expect("ui state").emoji_error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.lock().expect("ui state").folder_open = true;
        self.folder_name.update(cx, |f, cx| f.clear(window, cx));
        let handle = self.folder_name.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
    }

    pub fn close_sidebar_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shared.lock().expect("ui state").edit_item.is_some() {
            self.save_edit(cx);
        }
        scope_picker::flush(self);
        {
            let mut st = self.shared.lock().expect("ui state");
            st.folder_open = false;
            st.edit_item = None;
            st.edit_menu = None;
        }
        colour_picker::close();
        self.folder_name.update(cx, |f, cx| f.clear(window, cx));
    }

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
            st.edit_page = sidebar_edit::Page::Overview;
            st.edit_poster = channel.as_ref().and_then(|c| c.poster.as_ref()).map(gryt_core::channel_poster::to_value);
            st.edit_colour = channel.as_ref().and_then(|c| c.colour.clone());
            st.edit_icon = channel.as_ref().and_then(|c| c.icon);
            st.edit_item = Some(item.clone());
        }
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

    pub fn set_edit_kind(&mut self, kind: gryt_core::channel_kind::Kind) {
        self.shared.lock().expect("ui state").edit_kind = kind;
    }

    pub fn pick_scope(&mut self, value: Option<String>) {
        use gryt_core::scope;
        let Some(value) = value else { return };
        scope_picker::cancel();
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

    pub fn click_scope_cell(&mut self, role_id: &str, permission: &str, cx: &mut Context<Self>) {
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
        scope_picker::later(self, Command::SetScope { channel_id, folder_id, payload }, cx);
    }

    pub fn open_edit_menu(&mut self, which: sidebar_edit::Menu, open: bool) {
        self.shared.lock().expect("ui state").edit_menu = open.then_some(which);
    }

    pub fn pick_edit_option(&mut self, which: sidebar_edit::Menu, value: Option<String>) {
        if matches!(which, sidebar_edit::Menu::Poster | sidebar_edit::Menu::Fill | sidebar_edit::Menu::Icon) {
            channel_look::pick(self, which, value);
            self.shared.lock().expect("ui state").edit_menu = None;
            return;
        }
        let mut st = self.shared.lock().expect("ui state");
        match which {
            sidebar_edit::Menu::Bitrate => {
                st.edit_bitrate = value.and_then(|v| v.parse().ok())
            }
            sidebar_edit::Menu::Poster | sidebar_edit::Menu::Fill | sidebar_edit::Menu::Icon => {}
        }
        st.edit_menu = None;
    }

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
                    Some(item.label.clone().unwrap_or_else(|| tr("New folder").into()))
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
        let new = gryt_core::channel_edit::New { name, description, kind, level, place: gryt_core::sidebar::Placement { folder_id: folder, after_item_id: after }, tags };
        for command in gryt_core::channel_edit::create(&items, new, format!("chan_{}", create_channel::short_id()), format!("sb_{}", create_channel::short_id())) {
            let _ = self.commands.send(command);
        }
        self.close_create_channel(window, cx);
    }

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

    pub fn load_topics(&self, conversation_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.forum = forum::State { loading: true, ..Default::default() };
        }
        let _ = self.commands.send(Command::FetchTopics {
            conversation_id: conversation_id.to_string(),
        });
    }

    pub fn forum_scrolled(&self) {
        self.ask_topics(|f| f.ask_older(forum::near_end()));
    }

    pub fn fill_forum(&self) {
        self.ask_topics(|f| f.fill(forum::too_short()));
    }

    fn ask_topics(&self, ask: impl FnOnce(&mut forum::State) -> Option<(String, String)>) {
        let ask = {
            let mut st = self.shared.lock().expect("ui state");
            match st.open.clone() {
                Some(id) => ask(&mut st.forum).map(|(before, before_thread_id)| (id, before, before_thread_id)),
                None => None,
            }
        };
        if let Some((conversation_id, before, before_thread_id)) = ask {
            let _ = self.commands.send(Command::FetchTopicsBefore { conversation_id, before, before_thread_id });
        }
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
            st.chain = None;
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
            before_id: None,
        });
    }

    pub fn open_thread(&mut self, message_id: &str, title: Option<String>) {
        let conversation_id = {
            let mut st = self.shared.lock().expect("ui state");
            let view = shown(st.clone());
            if matches!(thread_panel::opens(&view, message_id), thread_panel::Opens::Chain | thread_panel::Opens::Alone) {
                let already = view.chain.is_some() && view.thread.as_ref().is_some_and(|o| o.root.iter().chain(&o.replies).any(|m| m.message_id == message_id));
                if let Some(id) = view.open.clone().filter(|_| !already) {
                    st.thread = None;
                    st.chain = Some(thread_panel::Chain::new(id, message_id, &view.messages));
                }
                return;
            }
            st.chain = None;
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

    pub fn load_thread(&mut self, thread_id: &str, conversation_id: &str, before: Option<(String, String)>) {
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
            before: before.as_ref().map(|b| b.0.clone()),
            before_id: before.map(|b| b.1),
        });
    }

    pub fn thread_scrolled(&mut self) {
        let ask = {
            let st = self.shared.lock().expect("ui state");
            st.thread.as_ref().and_then(|open| thread_panel::ask_older(&self.thread_scroll, open))
        };
        if let Some((thread_id, conversation_id, before)) = ask {
            self.load_thread(&thread_id, &conversation_id, Some(before));
        }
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
        let mut st = self.shared.lock().expect("ui state");
        (st.chain, st.thread) = (None, None);
    }

    pub fn toggle_thread_expanded(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(expanded) = st.panel_expanded() {
            *expanded = !*expanded;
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

    pub fn toggle_folder(&self, id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        match st.collapsed.iter().position(|c| c == id) {
            Some(at) => {
                st.collapsed.remove(at);
            }
            None => st.collapsed.push(id.to_string()),
        }
    }

    pub fn run_doctor(&mut self) {
        let (host, connected, sfu_hosts) = {
            let mut st = self.shared.lock().expect("ui state");
            st.doctor_open = true;
            (st.host.clone(), !st.failed, st.sfu_hosts.clone())
        };
        self.doctor = Default::default();
        doctor::run(self.doctor.clone(), host, connected, sfu_hosts, self.shared.clone(), self.commands.clone());
    }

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

    // Enter and Escape are bound actions, so they never reach a key listener; Gryt's focused Not now takes both.
    fn terms_not_now(&mut self, cx: &mut Context<Self>) {
        if self.shared.lock().expect("ui state").terms_queued.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }

    // One box serves every conversation, so leaving one puts its unsent text aside for it, as TS ChatView does.
    fn park_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = {
            let st = self.shared.lock().expect("ui state");
            let dm = st.panel == Panel::Messages && st.dm_open.is_some();
            (if dm { &st.dm_open } else { &st.open }).clone().map(|id| (dm, id))
        };
        let same = match (&self.composer_at, &now) {
            (Some((shared, dm, id)), Some((now_dm, now_id))) => Arc::ptr_eq(shared, &self.shared) && dm == now_dm && id == now_id,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let before = std::mem::replace(&mut self.composer_at, now.map(|(dm, id)| (self.shared.clone(), dm, id)));
        let Some((shared, dm, conversation_id)) = before else { return };
        shared.lock().expect("ui state").chain = None;
        if shared.lock().expect("ui state").editing.is_some() {
            return;
        }
        let parked = self.composer.update(cx, |c, cx| {
            let text = c.wire_text();
            if text.trim().is_empty() && c.staged.is_empty() {
                return None;
            }
            let files = std::mem::take(&mut c.staged);
            c.clear(window, cx);
            Some((text, files))
        });
        if let Some((text, files)) = parked {
            shared.lock().expect("ui state").returned_uploads.push(attach_upload::Draft { dm, conversation_id, thread_id: None, text, files, reply_to: None, edit: None });
        }
    }

    // A chain's text stays on screen only: it's from an encrypted chat, and must not turn up in another thread's box or its saved draft.
    fn clear_panel_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = {
            let st = self.shared.lock().expect("ui state");
            st.chain.as_ref().map(thread_panel::Chain::key).or_else(|| st.thread.as_ref().map(|o| o.thread.thread_id.clone()))
        };
        let Some(now) = now.filter(|now| *now != self.panel_box_at) else { return };
        if now.starts_with("chain:") || self.panel_box_at.starts_with("chain:") {
            self.thread_composer.update(cx, |c, cx| {
                c.staged.clear();
                c.clear(window, cx);
            });
        }
        self.panel_box_at = now;
    }

    fn reconnect(&self) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(nudge) = st.retry_now.clone() {
            st.status = "trying again".into();
            nudge.notify_one();
        }
    }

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

    fn dm_shown(&self) -> Option<(String, tokio::sync::mpsc::UnboundedSender<mls_desktop::Job>)> {
        let st = self.shared.lock().expect("ui state");
        match (st.panel, st.dm_open.clone(), st.mls.clone()) {
            (Panel::Messages, Some(id), Some(mls)) => Some((id, mls)),
            _ => None,
        }
    }

    fn react(&self, message_id: &str, src: &str) {
        if self.dm_waits() {
            return;
        }
        let (open, host, mine, group) = {
            let st = self.shared.lock().expect("ui state");
            let mine = shown_message(&st, message_id).and_then(|m| m.reactions).is_some_and(|r| r.iter().any(|r| r.src == src && r.users.contains(&st.me)));
            (st.open.clone(), st.host.clone(), mine, group_dm::open_group(&st))
        };
        crate::reactions::record(&host, src);
        // A sealed row lives on the server, so its reaction is plain chat:react; only an MLS row's reaction is sealed.
        if group.is_none() && let Some((conversation_id, mls)) = self.dm_shown() {
            let content = gryt_core::dm_archive::Content::Reaction { id: message_id.into(), emoji: src.into(), add: !mine };
            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new(), local: Default::default() });
            return;
        }
        let Some(conversation_id) = group.or(open) else { return };
        let _ = self.commands.send(Command::React {
            conversation_id,
            message_id: message_id.to_string(),
            src: src.to_string(),
        });
    }

    // From a row in the chat, or from one in the chain panel.
    fn reply_from(&self, chain: bool, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !chain {
            return self.reply_to(message_id, window, cx);
        }
        if let Some(chain) = &mut self.shared.lock().expect("ui state").chain {
            chain.reply = Some(message_id.to_string());
        }
        let handle = self.thread_composer.read(cx).focus_handle.clone();
        window.defer(cx, move |window, cx| window.focus(&handle, cx));
    }

    fn reply_to(&self, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.replying_to = shown_message(&st, message_id);
            st.editing = None;
            st.picking_for = None;
        }
        // After the event: the format bar blurs the composer on any mouse-down outside it.
        let handle = self.composer.read(cx).focus_handle.clone();
        window.defer(cx, move |window, cx| window.focus(&handle, cx));
    }

    fn start_edit(&self, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(m) = shown_message(&st, message_id).filter(|m| m.readable()) else {
                return;
            };
            st.editing = Some(message_id.to_string());
            st.replying_to = None;
            st.picking_for = None;
            let names: Vec<(String, String)> = st.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
            let files: Vec<composer::Staged> = m.files().iter().filter(|f| !f.deleted).map(|f| composer::Staged::kept(f, st.file_url(&f.file_id, false))).collect();
            (m.body().to_string(), names, files)
        };
        let (text, names, files) = text;
        let composer = self.composer.clone();
        let name = move |id: &str| names.iter().find(|(c, _)| c == id).map(|(_, n)| n.clone());
        composer.update(cx, |c, cx| {
            c.set_text_with_mentions(&text, &name, window, cx);
            c.edit_files(files);
        });
        window.focus(&composer.read(cx).focus_handle.clone(), cx);
    }

    fn cancel_composing(&self, panel: bool) {
        let mut st = self.shared.lock().expect("ui state");
        if panel {
            st.chain.iter_mut().for_each(|c| c.reply = None);
            return;
        }
        st.editing = None;
        st.replying_to = None;
        st.picking_for = None;
    }

    fn discard_failed(&self, message_id: &str) {
        // A group DM goes through the plain send queue, so its failed row is ours to drop.
        if let Some(nonce) = message_id.strip_prefix("pending-") {
            return drop_failed_send(&mut self.shared.lock().expect("ui state"), nonce);
        }
        let Some((conversation_id, mls)) = self.dm_shown() else { return };
        let _ = mls.send(mls_desktop::Job::Discard { conversation_id, id: message_id.to_string() });
    }

    fn request_delete(&self, message_id: &str) {
        let failed = self.dm_shown().is_some() && shown_message(&self.shared.lock().expect("ui state"), message_id).is_some_and(|m| m.failed);
        if failed {
            return self.discard_failed(message_id);
        }
        if self.dm_waits() {
            return;
        }
        self.shared.lock().expect("ui state").delete_confirm = Some(message_id.to_string());
    }

    fn delete(&self, message_id: &str) {
        let failed = self.dm_shown().is_some() && shown_message(&self.shared.lock().expect("ui state"), message_id).is_some_and(|m| m.failed);
        if failed {
            return self.discard_failed(message_id);
        }
        let group = group_dm::open_group(&self.shared.lock().expect("ui state"));
        if group.is_none() && let Some((conversation_id, mls)) = self.dm_shown() {
            let content = gryt_core::dm_archive::Content::Delete { id: message_id.into() };
            let _ = mls.send(mls_desktop::Job::Send { conversation_id, content, attachment_ids: Vec::new(), local: Default::default() });
            return;
        }
        let Some(conversation_id) = group.or_else(|| self.shared.lock().expect("ui state").open.clone()) else {
            return;
        };
        let _ = self.commands.send(Command::Delete {
            conversation_id,
            message_id: message_id.to_string(),
        });
    }

    fn report_message(&self, message_id: &str) {
        let st = self.shared.lock().expect("ui state");
        let message_id = message_id.to_string();
        let dm = st.dm_open.clone().filter(|_| st.panel == Panel::Messages && st.mls.is_some());
        let command = match (group_dm::open_group(&st), dm) {
            (Some(conversation_id), _) => Command::ReportMessage { conversation_id, message_id },
            (None, Some(conversation_id)) => {
                let Some(m) = shown_message(&st, &message_id) else { return };
                let (sender_server_user_id, text) = (m.sender_id.unwrap_or_default(), m.text.unwrap_or_default());
                Command::ReportMlsMessage { conversation_id, message_id, sender_server_user_id, text }
            }
            (None, None) => {
                let Some(conversation_id) = st.open.clone() else { return };
                Command::ReportMessage { conversation_id, message_id }
            }
        };
        drop(st);
        let _ = self.commands.send(command);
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

    fn toggle_menu_picker(&self, window: &mut Window, cx: &mut App) {
        let open = self.shared.lock().expect("ui state").menu.as_mut().is_some_and(|m| {
            m.emoji = !m.emoji;
            m.emoji
        });
        self.emoji_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        let field = self.emoji_search.clone();
        field.update(cx, |f, cx| f.clear(window, cx));
        let handle = if open { field.read(cx).focus_handle.clone() } else { self.composer.read(cx).focus_handle.clone() };
        window.focus(&handle, cx);
    }

    fn restart_picker(&self, window: &mut Window, cx: &mut App) {
        self.emoji_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        let field = self.emoji_search.clone();
        field.update(cx, |f, cx| f.clear(window, cx));
        window.focus(&field.read(cx).focus_handle.clone(), cx);
    }

    fn toggle_picker(&self, message_id: &str, window: &mut Window, cx: &mut App) {
        let (open, thread) = {
            let mut st = self.shared.lock().expect("ui state");
            let thread = [st.picking_for.as_deref(), Some(message_id)].contains(&Some(chat::THREAD_EMOJI));
            st.picking_for = match st.picking_for.as_deref() {
                Some(open) if open == message_id => None,
                _ if message_id.is_empty() => None,
                _ => Some(message_id.to_string()),
            };
            let mouse = window.mouse_position();
            st.picking_from = st.picking_for.as_ref().and_then(|id| {
                chat::picker_triggers(id).into_iter().find(|k| crate::probe::bounds(k).is_some_and(|b| b.contains(&mouse)))
            });
            if st.picking_for.is_some() {
                gifs::opened(&st);
            }
            (st.picking_for.is_some(), thread)
        };
        self.emoji_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        let field = self.emoji_search.clone();
        field.update(cx, |f, cx| f.clear(window, cx));
        let handle = if open {
            field.read(cx).focus_handle.clone()
        } else {
            let field = if thread { &self.thread_composer } else { &self.composer };
            field.read(cx).focus_handle.clone()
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
            self.ask_pins(&mut st);
        }
        if st.panel == Panel::Emoji {
            let _ = self.commands.send(Command::EmojiQueue);
        }
    }

    fn ask_pins(&self, st: &mut Shared) {
        if let Some(conversation_id) = st.open.clone() {
            let now = now_ms();
            st.state.ask_pins(now);
            redraw_at(Some((now + 6_000) as f64));
            let _ = self.commands.send(Command::FetchPins { conversation_id });
        }
    }

    pub fn retry_pins(&self) {
        let mut st = self.shared.lock().expect("ui state");
        self.ask_pins(&mut st);
    }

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

    pub(crate) fn apply_audio(&mut self) {
        self.effects = gryt_core::voice_effects::sent_values(&self.audio, self.esports_mode);
        self.engine.send(&effects_line(&self.effects));
        self.engine.send(&denoise_line(self.rnnoise, self.esports_mode));
        user_store_file::save_audio(&self.audio);
        user_store_file::set("rnnoiseEnabled", serde_json::json!(self.rnnoise));
        user_store_file::set("eSportsModeEnabled", serde_json::json!(self.esports_mode));
    }

    fn output_now(&self) -> f32 {
        let call = self.call_server().0;
        let st = call.lock().expect("ui state");
        if st.deafened || st.server_deafened { 0.0 } else { self.output_gain }
    }

    fn apply_output(&self) {
        let gain = self.output_now();
        OUTPUT_SENT.store(gain.to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.engine.send(&format!("output {gain}"));
    }

    fn set_output(&mut self, gain: f32) {
        self.output_gain = gain;
        self.apply_output();
        user_store_file::set("outputVolume", serde_json::json!((gain * 100.0).round()));
    }

    pub(crate) fn set_bitrate(&mut self, bitrate: i32) {
        self.bitrate = bitrate;
        self.send_bitrate(self.call_cap());
    }

    fn call_cap(&self) -> Option<i64> {
        let server = self.call_server().0;
        let st = server.lock().expect("ui state");
        let id = st.in_voice.clone()?;
        st.channels.iter().find(|c| c.id == id).and_then(|c| c.max_bitrate)
    }

    fn send_bitrate(&self, cap: Option<i64>) {
        self.engine.send(&format!("bitrate {}", capped_bitrate(self.bitrate, cap)));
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
            st.leave_expanded(id);
            st.tiny_home = false;
        }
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
        if self.shared.lock().expect("ui state").book(id).is_some() {
            self.load_pages(id);
        }
        let (fetch, reads, chat) = {
            let mut st = self.shared.lock().expect("ui state");
            let fetch = switch_open(&mut st, Some(id.to_string()));
            st.pending_jump = None;
            st.typing.clear();
            st.loading_older = false;
            let reads = st.mark_opened_read(id);
            st.pins.clear();
            st.replying_to = None;
            st.editing = None;
            st.picking_for = None;
            st.revision += 1;
            (fetch, reads, !st.has_no_chat(id))
        };
        for read in reads {
            let _ = self.commands.send(read);
        }
        if fetch {
            let _ = self.commands.send(Command::FetchHistory {
                conversation_id: id.to_string(),
                limit: PAGE,
            });
        }
        if chat {
            let _ = self.commands.send(Command::FetchPins { conversation_id: id.to_string() });
        }
    }

    pub fn join_voice(&mut self, channel_id: &str) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(left) = st.voice_wait_until.map(|until| until - now_ms()).filter(|left| *left > 0) {
                toasts::push(&mut st, toasts::line("voice-wait", gryt_core::voice_lifecycle::join_wait_text(left), toasts::Tone::Bad, now_ms()));
                return;
            }
            if let Some(gate) = st.agree_first.clone() {
                toasts::push(&mut st, toasts::line("agree-first", tr("Agree to the rules to talk here."), toasts::Tone::Plain, now_ms()));
                drop(st);
                self.open_page(&gate.channel_id, Some(gate.page_id));
                return;
            }
        }
        if !Arc::ptr_eq(&self.call_server().0, &self.shared) {
            self.leave_voice();
        }
        if voice::down() && !self.revive_voice() {
            voice_failed(&mut self.shared.lock().expect("ui state"), channel_id);
            return;
        }
        self.restore_channel_rules();
        self.apply_channel_rules(channel_id);
        {
            let mut st = self.shared.lock().expect("ui state");
            st.status = "asking for a voice seat".into();
            st.in_voice = Some(channel_id.to_string());
            if st.voice_state == gryt_core::voice_lifecycle::Connection::Failed {
                st.voice_state = gryt_core::voice_lifecycle::Connection::Disconnected;
            }
        }
        let cap = self.shared.lock().expect("ui state").channels.iter().find(|c| c.id == channel_id).and_then(|c| c.max_bitrate);
        self.send_bitrate(cap);
        // `voice:channel:joined` waits for the grant: the server only knows the room once the request has finished.
        let _ = self.commands.send(Command::JoinVoice(channel_id.to_string()));
    }

    fn revive_voice(&mut self) -> bool {
        let Some(exe) = voice::wanted() else { return false };
        let name = std::path::Path::new(&exe).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let engine = match voice::Engine::spawn(&exe) {
            Ok(engine) => engine,
            Err(e) => {
                eprintln!("voice    {name} still would not start: {e}");
                return false;
            }
        };
        println!("voice    {name} started on retry");
        configure_engine(&engine);
        if !self.real_voice {
            audio_devices::watch();
        }
        self.engine = engine;
        self.real_voice = true;
        self.routed = false;
        self.monitor_sent = 0;
        self.spectrum_sent = "spectrum 0";
        voice::DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        true
    }

    pub fn retry_voice(&mut self) {
        let call = self.call_server().0;
        let failed = {
            let mut st = call.lock().expect("ui state");
            toasts::dismiss(&mut st, toasts::VOICE_DOWN);
            st.in_voice.clone().filter(|_| st.voice_state == gryt_core::voice_lifecycle::Connection::Failed)
        };
        match failed {
            Some(channel) if Arc::ptr_eq(&call, &self.shared) => self.join_voice(&channel),
            failed if voice::down() && self.revive_voice() => {
                if failed.is_some() {
                    self.leave_voice();
                }
                return;
            }
            _ => {}
        }
        if voice::down() {
            toasts::push(&mut call.lock().expect("ui state"), toasts::voice_down(now_ms(), true));
        }
    }

    fn apply_channel_rules(&mut self, channel_id: &str) {
        let Some((ptt, no_rnnoise, esports)) = self.shared.lock().expect("ui state").channels.iter().find(|c| c.id == channel_id).map(|c| {
            (c.require_ptt && !self.push_to_talk_now(), c.disable_rnnoise && self.rnnoise, c.esports && !self.esports_mode)
        }) else {
            return;
        };
        if !(ptt || no_rnnoise || esports) {
            return;
        }
        self.channel_rules = Some((self.push_to_talk, self.rnnoise, self.esports_mode));
        let mut applied = Vec::new();
        if esports {
            self.esports_mode = true;
            applied.push(tr("eSports mode activated"));
        } else {
            if ptt {
                self.push_to_talk = true;
                applied.push(tr("Push to Talk enabled"));
            }
            if no_rnnoise {
                self.rnnoise = false;
                applied.push(tr("Noise suppression off"));
            }
        }
        self.apply_audio();
        let text = trf!("Channel rules applied: {rules}", rules = applied.join(", "));
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::with_icon(toasts::line("channel-rules", text, toasts::Tone::Plain, now_ms()), icons::FADERS_HORIZONTAL_FILL));
    }

    fn restore_channel_rules(&mut self) {
        self.send_bitrate(None);
        let Some((ptt, rnnoise, esports)) = self.channel_rules.take() else {
            return;
        };
        self.push_to_talk = ptt;
        self.rnnoise = rnnoise;
        self.esports_mode = esports;
        self.apply_audio();
        let mut st = self.shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::with_icon(toasts::line("channel-rules", tr("Settings restored to your defaults"), toasts::Tone::Plain, now_ms()), icons::CLOCK_CLOCKWISE_FILL));
    }

    pub(crate) fn hang_up(&mut self) {
        let was_in = self.call_server().0.lock().expect("ui state").in_voice.is_some();
        self.leave_voice();
        // After leaving, so in exclusive mode it waits for the speaker rather than going to a helper that is stopping.
        if was_in {
            sounds::voice(sounds::Voice::Disconnect);
        }
    }

    fn leave_voice(&mut self) {
        share_ui::stop(self);
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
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
            st.voice_state = gryt_core::voice_lifecycle::Connection::Disconnected;
            st.voice_retries = 0;
            st.voice_retry_at = None;
            st.voice_deadline = None;
            st.status = "left voice".into();
            st.voice_shown = None;
            st.voice_stop = gryt_core::voice_grip::Stop::At(gryt_core::voice_grip::PRESET_1);
        }
        self.routed = false;
        self.engine.send("stop");
        share_ui::unwatch_all();
        close_sfu();
        let _ = commands.send(Command::VoiceJoined(false));
        let _ = commands.send(Command::VoiceStream(String::new()));
        self.restore_channel_rules();
    }

    fn set_muted(&mut self, muted: bool) {
        {
            let call = self.call_server().0;
            let mut st = call.lock().expect("ui state");
            st.muted = muted;
            if !muted {
                st.deafened = false;
            }
        }
        self.apply_output();
        self.apply_sending();
        self.push_voice_state();
    }

    fn sending_open(&self) -> bool {
        let muted = {
            let call = self.call_server().0;
            let st = call.lock().expect("ui state");
            st.muted || st.server_muted
        };
        self.monitor_sent != 2 && gryt_core::push_to_talk::sending(muted, self.push_to_talk_now(), self.ptt_held)
    }

    fn apply_sending(&self) {
        let open = self.sending_open();
        SEND_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
        self.engine.sending(open);
    }

    fn set_deafened(&mut self, deafened: bool) {
        {
            let call = self.call_server().0;
            let mut st = call.lock().expect("ui state");
            if deafened && !st.deafened {
                st.muted_before_deafen = st.muted;
            }
            st.muted = if deafened { true } else { st.muted_before_deafen };
            st.deafened = deafened;
        }
        self.apply_output();
        self.apply_sending();
        self.push_voice_state();
    }

    fn push_voice_state(&self) {
        let (call, commands) = self.call_server();
        let (muted, deafened) = {
            let st = call.lock().expect("ui state");
            (st.muted, st.deafened)
        };
        let afk = self.voice_afk.is_some_and(|w| w.afk()) || (self.voice_afk.is_some() && self.truly_away.away());
        VOICE_AFK.store(afk, std::sync::atomic::Ordering::Relaxed);
        let _ = commands.send(Command::VoiceState { muted, deafened, afk });
    }

    fn tick_truly_away(&mut self, in_call: bool) {
        use gryt_core::truly_away::{Act, IDLE_MS};
        if os_away::slept() {
            self.truly_away.suspended();
        }
        self.truly_away.lock(os_away::locked());
        if let Some(input_ms) = away::idle_ms() {
            let silent_ms = self.voice_afk.map_or(i64::MAX, |w| w.silent_for(now_ms()));
            let watching = input_ms >= IDLE_MS && !share_ui::watched().is_empty();
            self.truly_away.idle(input_ms, silent_ms, watching);
        }
        let call = self.call_server().0;
        let deafened = call.lock().expect("ui state").deafened;
        match self.truly_away.settle(in_call && self.away_deafen, deafened) {
            Some(Act::Deafen) => {
                self.deafened_away = Some(call);
                self.set_deafened(true);
                toasts::push(&mut self.shared.lock().expect("ui state"), away_toast("away-deafened", tr("You were away, so you're deafened. Move the mouse or press a key to come back."), i64::MAX));
            }
            Some(Act::Undeafen) => {
                self.undeafen_after_away();
                toasts::push(&mut self.shared.lock().expect("ui state"), away_toast("away-back", tr("You're back, so you're undeafened."), now_ms() + 8000));
            }
            None if !self.truly_away.ours() => toasts::dismiss(&mut self.shared.lock().expect("ui state"), "away-deafened"),
            None => {}
        }
        let afk = self.voice_afk.is_some_and(|w| w.afk()) || self.truly_away.away();
        if in_call && afk != VOICE_AFK.load(std::sync::atomic::Ordering::Relaxed) {
            self.push_voice_state();
        }
    }

    fn undeafen_after_away(&mut self) {
        let Some(shared) = self.deafened_away.take() else { return };
        if Arc::ptr_eq(&shared, &self.call_server().0) {
            if shared.lock().expect("ui state").deafened {
                self.set_deafened(false);
            }
            return;
        }
        let mut st = shared.lock().expect("ui state");
        if st.deafened {
            st.deafened = false;
            st.muted = st.muted_before_deafen;
        }
    }

    fn voice_activity(&mut self) {
        let flipped = self.voice_afk.as_mut().and_then(|w| w.activity(now_ms()));
        if flipped.is_some() {
            self.push_voice_state();
        }
    }

    fn load_older(&self) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(id) = group_dm::open_group(&st) {
                if let Some(command) = group_dm::load_older(&st, &id) {
                    let _ = self.commands.send(command);
                }
                return;
            }
            if let (Panel::Messages, Some(id), true) = (st.panel, st.dm_open.clone(), st.mls.is_some()) {
                let more = dm_shown_of(&st, &id) + PAGE as usize;
                st.dm_shown.insert(id, more);
                return;
            }
        }
        let (open, oldest) = {
            let mut st = self.shared.lock().expect("ui state");
            if st.loading_older || st.exhausted {
                return;
            }
            let oldest = gryt_core::chat_view::older_cursor(&st.messages, false, false);
            st.loading_older = true;
            (st.open.clone(), oldest)
        };
        match (open, oldest) {
            (Some(conversation_id), Some((before, before_id))) => {
                let _ = self.commands.send(Command::FetchBefore {
                    conversation_id,
                    limit: PAGE,
                    before,
                    before_id: Some(before_id),
                });
            }
            _ => self.shared.lock().expect("ui state").loading_older = false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChatBadge {
    Dot,
    Mentions(usize),
}

// What the row's own badge counts, so the pill never points at a row without one.
fn row_activity(view: &Shared, selected: bool, id: &str, threads: usize) -> (usize, usize) {
    let silent = notify_prefs::muted(view, id);
    let unread = gryt_core::unread::row_waiting(selected, silent, view.unread.get(id).copied().unwrap_or(0), threads);
    (unread, if silent { 0 } else { view.mentions.get(id).copied().unwrap_or(0) })
}

// Off-screen activity on one side: its mentions, and the row a click goes to, as UnreadScroller picks it.
fn waiting(
    scroll: &gpui::ScrollHandle,
    drawn: &[(usize, (usize, usize))],
    above: bool,
) -> Option<(usize, usize)> {
    let viewport = scroll.bounds();
    let mut off: Vec<(usize, usize)> = Vec::new();
    for &(ix, (unread, mentions)) in drawn {
        if unread == 0 && mentions == 0 {
            continue;
        }
        let Some(row) = list_row(ix) else { continue };
        if row.size.height <= px(0.0) {
            continue;
        }
        let middle = row.origin.y + row.size.height / 2.0;
        if if above { middle < viewport.origin.y } else { middle > viewport.bottom() } {
            off.push((ix, mentions));
        }
    }
    if above {
        off.reverse();
    }
    let total: usize = off.iter().map(|(_, m)| m).sum();
    let target = off.iter().find(|(_, m)| total == 0 || *m > 0).or(off.first())?.0;
    Some((total, target))
}

thread_local! {
    static LIST_ROWS: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
}

// The rows sit in one wrapper inside the scroller, so the handle's bounds_for_item only knows the first.
fn list_row(ix: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
    LIST_ROWS.with(|r| r.borrow().get(ix).copied())
}

// CSS brightness(1.1), which the pill takes on hover.
fn brighter(c: u32) -> u32 {
    let ch = |s: u32| ((((c >> s) & 0xff) as f32 * 1.1).round() as u32).min(255);
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

// Gryt masks the list's ends; GPUI has no mask, so the window background is laid over them.
fn list_edge_fade(above: bool) -> gpui::AnyElement {
    let (solid, clear) = (rgb(t::BG), rgba(t::BG << 8));
    let (from, to) = if above { (solid, clear) } else { (clear, solid) };
    let fade = div().absolute().left_0().right_0().h(px(48.0)).bg(gpui::linear_gradient(180.0, gpui::linear_color_stop(from, 0.0), gpui::linear_color_stop(to, 1.0)));
    let fade = if above { fade.top_0() } else { fade.bottom_0() };
    fade.into_any_element()
}

fn unread_pill(above: bool, (mentions, target): (usize, usize), scroll: gpui::ScrollHandle, cx: &mut Context<Client>) -> gpui::AnyElement {
    let label = if mentions > 0 {
        trn!(mentions, "{count} mention", "{count} mentions")
    } else {
        tr("New activity").to_string()
    };
    let colour = if mentions > 0 { t::ACCENT_11 } else { t::UNREAD };
    let group = if above { "unread-above" } else { "unread-below" };
    let arrow = icons::icon(
        if above { icons::ARROW_UP_BOLD } else { icons::ARROW_DOWN_BOLD },
        12.0,
        t::NEUTRAL_12,
    );
    let body = div()
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(colour))
        .group_hover(group, move |d| d.text_color(rgb(brighter(colour))))
        .child(label);
    let pill = div()
        .id(group)
        .group(group)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(14.0))
        .py(px(6.0))
        .rounded_full()
        .map(|d| crate::ui::bar_glass_or(d, t::NEUTRAL_3, t::NEUTRAL_6))
        .when(!crate::ui::glassy(), |d| d.hover(|d| d.bg(rgb(brighter(t::NEUTRAL_3))).border_color(rgb(brighter(t::NEUTRAL_6)))))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::NEUTRAL_12))
        .shadow_lg()
        .cursor_pointer();
    let pill = if above { pill.child(arrow).child(body) } else { pill.child(body).child(arrow) };
    let pill = pill.stop_press().on_release(
        cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            if let Some(row) = list_row(target) {
                crate::call_motion::scroll_centre("channels", &scroll, row);
            }
            cx.notify();
        }),
    );
    let lane = div().absolute().left_0().right_0().flex().justify_center();
    let lane = if above { lane.top(px(8.0)) } else { lane.bottom(px(8.0)) };
    lane.child(pill).into_any_element()
}

fn session_time(channel: &str, time: &str, colour: u32) -> gpui::AnyElement {
    div()
        .id(gpui::SharedString::from(format!("session-time:{channel}")))
        .flex_none()
        .ml_1()
        .text_size(px(12.0))
        .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
        .text_color(rgb(colour))
        .aria_label(trf!("Call running for {time}", time = time))
        .child(time.to_string())
        .into_any_element()
}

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
                        .child(tr("RAW")),
                )
            })
            .when(c.max_bitrate.is_some(), |d| d.child(glyph(icons::GAUGE_FILL)))
            .into_any_element(),
    )
}

fn mark_read_in(shared: &Mutex<Shared>, commands: &UnboundedSender<Command>, scope: &gryt_core::mark_read::Scope) {
    let reads = shared.lock().expect("ui state").state.mark_read(scope);
    for read in reads {
        let _ = commands.send(read);
    }
}

#[allow(clippy::too_many_arguments)]
const INDENT_PX: f32 = 14.0;

fn sidebar_row(
    n: usize,
    row: &gryt_core::sidebar::Row,
    channels: &[ChannelRow],
    open: &Option<String>,
    unread: &std::collections::HashMap<String, usize>,
    thread_unread: &std::collections::HashMap<String, usize>,
    mentions: &gryt_core::unread::Counts,
    muted: &[String],
    base: &str,
    in_voice: &Option<String>,
    collapsed: &[String],
    rollup: &[(String, gryt_core::sidebar::Rollup)],
    sessions: &std::collections::HashMap<String, String>,
    cx: &mut Context<Client>,
) -> gpui::AnyElement {
    use gryt_core::sidebar::Kind;
    let inset = f32::from(row.depth) * INDENT_PX;

    match row.item.kind {
        Kind::Spacer => {
            let h = row.item.spacer_height.unwrap_or(16).clamp(0, 500) as f32;
            div().w_full().h(px(h)).flex_none().into_any_element()
        }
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
        Kind::Folder => {
            let id = row.item.id.clone();
            let label = row.item.label.clone().unwrap_or_default();
            let label = if label.is_empty() { tr("Folder").to_string() } else { label };
            let collapsed = collapsed.iter().any(|c| *c == id);
            let inside = rollup.iter().find(|(f, _)| *f == id).map(|(_, r)| r.clone()).unwrap_or_default();
            let holds_selected = collapsed && inside.holds_selected;
            let (waiting, named) = if collapsed { (inside.unread, inside.mentions) } else { (0, 0) };
            let indicator = gryt_core::unread::indicator(waiting, named);
            let (menu_item_id, menu_label) = (row.item.id.clone(), label.clone());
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
                .children((collapsed && inside.children > 0).then(|| div().flex_none().child(inside.children.to_string())))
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
                .on_release(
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
                return div().into_any_element();
            };
            let selected = open.as_deref() == Some(c.id.as_str());
            let picked = c.clone();
            let silent = muted.contains(&c.id);
            let waiting = gryt_core::unread::row_waiting(selected, silent, unread.get(&c.id).copied().unwrap_or(0), thread_unread.get(&c.id).copied().unwrap_or(0));
            let named = if silent { 0 } else { mentions.get(&c.id).copied().unwrap_or(0) };
            let indicator = gryt_core::unread::indicator(waiting, named);
            let connected = in_voice.as_deref() == Some(c.id.as_str());
            let tint = connected_user::tint(&c.id, connected);
            let locked = c.answers.locked(&c.kind);
            let (menu_item_id, menu_channel, menu_name) =
                (row.item.id.clone(), c.id.clone(), c.name.clone());
            // Cupertino, measured from Music on macOS 26: 32pt flush rows, no hover, a grey fill and semibold label on the picked row.
            let apple = t::cupertino();
            let drawn = ui::button(
                gpui::SharedString::from(c.id.clone()),
                if selected && !apple { ui::Tone::Primary } else { ui::Tone::Ghost },
                ui::Size::Small,
            )
            .when(apple, |d| {
                let fill = match (selected, t::is_light()) { (false, _) => gpui::transparent_black(), (true, true) => gpui::black().opacity(t::size("selectionLight", 0.1)), (true, false) => gpui::white().opacity(t::size("selection", 0.14)) };
                d.still(fill, rgb(if connected && !selected { t::ACCENT_11 } else { t::TEXT })).rounded(px(t::size("rowRadius", 8.0))).min_h(px(t::size("row", 32.0)))
                    .when(selected, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
            })
            .w_full()
            .justify_start()
            .when(locked, |d| d.tooltip(ui::tip(tr("You cannot join this voice channel."))))
            .when(locked, |d| d.opacity(0.55))
            .overflow_hidden()
            // The voice card behind the row carries the in-call fill; a fill here too would stack with it.
            .when(tint > 0.0 && !selected, |d| {
                let text = rgb(t::mix(t::ACCENT_11, t::TEXT, tint));
                d.fills(gpui::transparent_black(), gpui::transparent_black()).text(text, text)
            })
            .when(tint > 0.0 && !selected, |d| d.rounded(px(20.0)).press(press_scale::Scales { rest: 1.0, hover: 1.0, press: 1.0 }))
            .child(
                div().flex().flex_none().items_center().child({
                    let size = if apple { 18.0 } else { 16.0 };
                    let colour = if selected && !apple { t::ON_ACCENT } else { crate::poster::tint(&c).unwrap_or(if apple { t::ACCENT } else { t::MUTED }) };
                    if locked { icons::icon(icons::LOCK_SIMPLE_FILL, size, colour) } else { channel_look::glyph(&c, size, colour) }
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .when(indicator.is_some() && !selected, |d| d.text_color(rgb(t::TEXT)))
                    .child(ui::lift(chat::channel_name(&c.name, base, selected || connected || emoji_motion::pointed(&c.id)))),
            )
            .children(channel_badges(&c))
            .children(sessions.get(&c.id).map(|time| session_time(&c.id, time, if selected && !apple { t::ON_ACCENT } else { t::MUTED })))
            .children(indicator.map(|(count, named)| div().flex_none().child(ui::badge(count, named))))
            .on_release(
                cx.listener(move |this, _, _, cx| {
                    this.shared.lock().expect("ui state").left_fold.shut(now_ms());
                    this.pick_channel(&picked);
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
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element();
            let pointed = c.id.clone();
            let own = c.name.matches(':').count() > 1;
            if inset <= 0.0 && !own { return drawn }
            div()
                .id(gpui::SharedString::from(format!("channel-point-{}", c.id)))
                .w_full()
                .pl(px(inset))
                .when(own, |d| d.on_hover(move |over, _, _| emoji_motion::point(&pointed, *over)))
                .child(drawn)
                .into_any_element()
        }
    }
}

// The rows of the channel list as they're drawn: hidden ones gone, folders folded.
fn list_rows(view: &Shared) -> Vec<gryt_core::sidebar::Row> {
    let plain = |id: &str| gryt_core::sidebar::Item { id: id.into(), kind: gryt_core::sidebar::Kind::Channel, position: None, channel_id: Some(id.into()), spacer_height: None, label: None, parent_item_id: None };
    let items: Vec<gryt_core::sidebar::Item> = if view.sidebar.is_empty() { view.channels.iter().map(|c| plain(&c.id)).collect() } else { view.sidebar.clone() };
    let gone = notify_prefs::hidden_rows(view, &items).map(|(gone, _)| gone);
    let items: Vec<gryt_core::sidebar::Item> = items.into_iter().filter(|i| !gone.as_ref().is_some_and(|g| g.contains(&i.id))).collect();
    if view.sidebar.is_empty() {
        return items.into_iter().map(|item| gryt_core::sidebar::Row { item, depth: 0 }).collect();
    }
    gryt_core::sidebar::flatten(&items, &view.collapsed, !view.permissions.iter().any(|p| p == "manage_channels"))
}

fn sidebar(
    view: &Shared,
    scroll: gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> impl IntoElement {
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
    let thread_unread: std::collections::HashMap<String, usize> = view.thread_unread_in().into_iter().map(|(c, n)| (c.to_string(), n)).collect();
    let rollup = gryt_core::sidebar::folder_rollup(
        &items,
        view.open.as_deref(),
        &|c| view.unread.get(c).copied().unwrap_or(0),
        &|c| thread_unread.get(c).copied().unwrap_or(0),
        &|c| view.mentions.get(c).copied().unwrap_or(0),
        &|c| notify_prefs::muted(view, c),
    );
    let rows: Vec<gryt_core::sidebar::Row> = if from_channels {
        items.into_iter().map(|item| gryt_core::sidebar::Row { item, depth: 0 }).collect()
    } else {
        gryt_core::sidebar::flatten(&items, &view.collapsed, !view.permissions.iter().any(|p| p == "manage_channels"))
    };
    let hidden_line = hiding.map(|(_, n)| n).filter(|n| *n > 0).map(|n| hidden_muted_line(n, view.host.clone(), cx));
    let thread_here = view.thread.as_ref().map(|t| (t.thread.conversation_id.clone(), t.thread.title.clone().filter(|s| !s.is_empty()), t.expanded));
    // The browser has a row of its own, under its channel.
    let open = view.in_view().filter(|_| !browser_tile::fills(view)).map(String::from).filter(|o| !thread_here.as_ref().is_some_and(|(c, _, expanded)| *expanded && c == o));
    let drawn: Vec<(usize, (usize, usize))> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.item.kind == gryt_core::sidebar::Kind::Channel)
        .map(|(ix, r)| {
            let id = r.item.channel_id.as_ref().unwrap_or(&r.item.id);
            (ix, row_activity(view, open.as_deref() == Some(id.as_str()), id, thread_unread.get(id).copied().unwrap_or(0)))
        })
        .collect();

    let base = view.http_base();
    let side = 6.0;
    crate::call_motion::step_scroll("channels", &scroll);
    let waiting_above = waiting(&scroll, &drawn, true);
    let waiting_below = waiting(&scroll, &drawn, false);
    let fade_above = waiting_above.map(|_| list_edge_fade(true));
    let fade_below = waiting_below.map(|_| list_edge_fade(false));
    let pill_above = waiting_above.map(|n| unread_pill(true, n, scroll.clone(), cx));
    let pill_below = waiting_below.map(|n| unread_pill(false, n, scroll.clone(), cx));
    let unread = view.unread.clone();
    let mentions = view.mentions.clone();
    let muted: Vec<String> = view.channels.iter().filter(|c| notify_prefs::muted(view, &c.id)).map(|c| c.id.clone()).collect();
    let in_voice = view.in_voice.clone();
    let channels = view.channels.clone();
    let collapsed = view.collapsed.clone();
    let now = now_ms();
    let running: Vec<(&String, i64)> = view.state.session_starts.iter().filter(|(room, _)| channels.iter().any(|c| &c.id == *room)).map(|(r, s)| (r, *s)).collect();
    let sessions: std::collections::HashMap<String, String> =
        running.iter().map(|(room, start)| ((*room).clone(), gryt_core::call_clock::session_clock((now - start).max(0) / 1000))).collect();
    if let Some(next) = running.iter().map(|(_, start)| gryt_core::call_clock::session_next_change(*start, now)).min() {
        redraw_once_at(next);
    }
    let may_drag = view.permissions.iter().any(|p| p == "manage_channels");
    let entries: Vec<(String, gryt_core::sidebar::Row, Option<ChannelRow>)> = rows
        .iter()
        .map(|r| (r.item.id.clone(), r.clone(), r.item.channel_id.as_deref().and_then(|c| channels.iter().find(|ch| ch.id == c)).cloned()))
        .collect();
    let motion = channel_motion::plan(&entries);
    let total = rows.len();
    let row_ids: Vec<String> = rows.iter().map(|r| r.item.id.clone()).collect();
    let carried: Vec<Vec<String>> = rows
        .iter()
        .map(|r| if r.item.kind == gryt_core::sidebar::Kind::Folder { gryt_core::sidebar::folder_children(&rows, &r.item.id).into_iter().map(|i| i.id).collect() } else { Vec::new() })
        .collect();
    let nesting = drag_list::held(sidebar_drag::LIST).and_then(|h| {
        let row = rows.get(h.from).filter(|r| r.item.kind == gryt_core::sidebar::Kind::Channel)?;
        Some((h.from, u8::from(sidebar_drag::pending_parent(view, &row.item.id, row_ids.get(h.over)?, h.side).is_some())))
    });
    let mut drawn_rows: Vec<gpui::AnyElement> = Vec::new();
    let mut seen_rows = std::collections::HashSet::new();
    for (n, row) in rows.into_iter().enumerate() {
        let drawn = sidebar_row(n, &row, &channels, &open, &unread, &thread_unread, &mentions, &muted, &base, &in_voice, &collapsed, &rollup, &sessions, cx);
        let row_id = row.item.channel_id.clone().unwrap_or_else(|| row.item.id.clone());
        // A server emoji in the name plays while the channel is open or pointed at, so that row is drawn every frame.
        let plays = channels.iter().any(|c| c.id == row_id && c.name.matches(':').count() > 1)
            && (open.as_deref() == Some(row_id.as_str()) || in_voice.as_deref() == Some(row_id.as_str()) || emoji_motion::pointed(&row_id));
        let drawn = sidebar_cache::wrap(
            &row.item.id,
            drawn,
            sidebar_cache::key(&sidebar_cache::Inputs {
                n,
                row: &row,
                channel: (row.item.kind == gryt_core::sidebar::Kind::Channel).then(|| channels.iter().find(|c| c.id == row_id)).flatten(),
                selected: open.as_deref() == Some(row_id.as_str()),
                unread: unread.get(&row_id).copied().unwrap_or(0),
                thread_unread: thread_unread.get(&row_id).copied().unwrap_or(0),
                mentions: mentions.get(&row_id).copied().unwrap_or(0),
                muted: muted.contains(&row_id),
                connected: in_voice.as_deref() == Some(row_id.as_str()),
                tint: connected_user::tint(&row_id, in_voice.as_deref() == Some(row_id.as_str())),
                collapsed: collapsed.iter().any(|c| *c == row.item.id),
                rollup: rollup.iter().find(|(f, _)| *f == row.item.id).map(|(_, r)| r),
                session: sessions.get(&row_id).map(String::as_str),
                width: SIDEBAR_WIDTH,
            }),
            plays,
            cx,
        );
        seen_rows.insert(row.item.id.clone());
        let voice_channel = row.item.channel_id.as_deref().and_then(|c| channels.iter().find(|ch| ch.id == c && ch.kind == "voice"));
        let drawn = match voice_channel {
            Some(ch) => connected_user::card(view, &ch.id, drawn, cx),
            None => drawn,
        };
        let drawn = match row.item.channel_id.as_deref().and_then(|id| channels.iter().find(|c| c.id == id)).and_then(|c| readme::rows(view, c, cx)) {
            Some(pages) => div().flex().flex_col().w_full().child(drawn).child(pages).into_any_element(),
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
                        .on_release(cx.listener(|this, _, _, cx| {
                            let mut st = this.shared.lock().expect("ui state");
                            if let Some(expanded) = st.panel_expanded() {
                                *expanded = true;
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
            // A held channel steps in or out of a folder as it would land; the rest of the row stays as it's cached.
            let step = match &nesting {
                Some((at, depth)) if *at == n => (f32::from(*depth) - f32::from(row.depth)) * INDENT_PX,
                _ => 0.0,
            };
            let step = call_motion::glide(&format!("nest-{}", row.item.id), step, 160.0, now_ms(), |p| t::cubic_bezier(0.0, 0.0, 0.2, 1.0, p));
            let drawn = if step > 0.0 { div().w_full().pl(px(step)).child(drawn).into_any_element() } else if step < 0.0 { div().relative().w_full().left(px(step)).child(drawn).into_any_element() } else { drawn };
            let mut keys = vec![row.item.id.clone()];
            keys.extend(carried.get(n).into_iter().flatten().cloned());
            drag_list::row_with(sidebar_drag::LIST, drag_list::Axis::Y, n, total, keys, true, drawn, sidebar_drag::lift, cx)
        };
        let (opacity, dy) = motion.rows.get(n).copied().unwrap_or((1.0, 0.0));
        drawn_rows.push(div().relative().w_full().top(px(dy)).opacity(opacity).child(drawn).into_any_element());
    }
    sidebar_cache::retain(&seen_rows);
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
                .child(sidebar_row(100_000 + i, &g.row, &own, &open, &unread, &thread_unread, &mentions, &muted, &base, &in_voice, &collapsed, &rollup, &sessions, cx))
                .into_any_element()
        })
        .collect();
    let listed = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .when(!t::cupertino(), |d| d.gap_3())
        .items_center()
        .children(drawn_rows)
        .children(ghosts)
        .on_children_prepainted(move |bounds, window, _| {
            let rows = &bounds[..shown.min(bounds.len())];
            LIST_ROWS.with(|r| *r.borrow_mut() = rows.to_vec());
            channel_motion::measured(rows, window)
        });
    let listed = drag_list::list_with(sidebar_drag::LIST, listed, move |this: &mut Client, h, cx| {
        if let (Some(moved), Some(target)) = (row_ids.get(h.from), row_ids.get(h.over)) {
            this.drop_sidebar_item(moved, target, h.side);
        }
        cx.notify();
    }, cx);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .items_center()
        .gap_4()
        .child(
            (if t::cupertino() { div() } else { ui::surface(false) }).p_0().w(px(SIDEBAR_WIDTH - 2.0 * side)).flex_none().flex().flex_col().child(server_card::card(view, SIDEBAR_WIDTH - 2.0 * side, None, cx)),
        )
        .child(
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
                .aria_label(tr("Channels"))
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
                .pl(px(side))
                .pr(px(if ui::overflows(&scroll) { side + ui::SCROLLBAR } else { side }))
                .overflow_y_scroll()
                .child(listed)
                .children(hidden_line),
                )
                .children(fade_above)
                .children(fade_below)
                .children(ui::scrollbar("sidebar-bar", &scroll))
                .children(pill_above)
                .children(pill_below),
        )
}

// Overlays are built in the order they opened, so the newest is on top, gets Escape, and the oldest keeps the backdrop.
macro_rules! stack {
    ($($id:literal => $e:expr),* $(,)?) => {{
        let mut out: Vec<gpui::AnyElement> = Vec::new();
        for id in ui::stack_order(&[$($id),*]) {
            let el: Option<gpui::AnyElement> = match id { $($id => $e,)* _ => None };
            ui::stack_seen(id, el.is_some());
            out.extend(el);
        }
        out
    }};
}

static OVERLAYS: Mutex<Option<std::collections::HashMap<&'static str, (Arc<Shared>, Option<std::time::Instant>)>>> = Mutex::new(None);

fn pop(
    id: &'static str,
    view: &Arc<Shared>,
    mut draw: impl FnMut(&Arc<Shared>) -> Option<gpui::AnyElement>,
) -> Option<gpui::AnyElement> {
    let mut overlays = OVERLAYS.lock().unwrap();
    let overlays = overlays.get_or_insert_with(std::collections::HashMap::new);
    let below = ui::scrims_drawn();
    if let Some(open) = draw(view) {
        let fresh = overlays.insert(id, (view.clone(), None)).is_none_or(|(_, shut)| shut.is_some());
        if fresh && ui::scrims_drawn() > below {
            ui::dialog_opened();
        }
        let sheet = phone_sheet::on() && ui::scrims_drawn() > below;
        return Some(ui::over_nested(id, below, None, if sheet { open } else { ui::appear(id, open) }));
    }
    let (last, shut) = overlays.get_mut(id)?;
    let last = last.clone();
    if shut.get_or_insert_with(std::time::Instant::now).elapsed() >= phone_sheet::disappears_in() {
        overlays.remove(id);
        return None;
    }
    let gone = shut.map(|s| s.elapsed());
    phone_sheet::closing(gone.filter(|_| phone_sheet::on()));
    let last = draw(&last);
    phone_sheet::closing(None);
    let sheet = phone_sheet::on() && ui::scrims_drawn() > below;
    let drawn = last.map(|o| ui::over_nested(id, below, gone, if sheet { o } else { ui::disappear(id, o) }));
    if drawn.is_none() {
        overlays.remove(id);
    }
    drawn
}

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
    os_away::watch();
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

fn start_last_view(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| {
        let _ = this.update(cx, |client, cx| {
            client.apply_server_order();
            client.restore_last_view();
            VIEW_RESTORED.store(true, std::sync::atomic::Ordering::Relaxed);
            SHOWN_HOST.lock().expect("shown host").clear();
            cx.notify();
        });
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            let ticked = this.update(cx, |client, _| {
                last_view::write(client.current_view());
                client.keep_call();
            });
            if ticked.is_err() {
                break;
            }
        }
    })
    .detach();
}

fn start_engine_drain(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
        let alive = this.update(cx, |client, cx| {
            if client.settle_leaves() {
                cx.notify();
            }
            let in_call = client.servers.iter().any(|s| {
                let st = s.shared.lock().expect("ui state");
                st.in_voice.is_some() || st.hung_up.is_some()
            });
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

fn start_call_stats(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| {
        let mut reported_at: Option<i64> = None;
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let alive = this.update(cx, |client, cx| {
                if !crate::share_ui::watched().is_empty() {
                    cx.notify();
                }
                let voice = client.servers.iter().find_map(|s| {
                    let st = s.shared.lock().expect("ui state");
                    let connected = st.voice_state == gryt_core::voice_lifecycle::Connection::Connected;
                    st.in_voice.is_some().then_some((st.latency_ms, connected, &s.commands))
                });
                let voice = voice.map(|(latency, connected, commands)| {
                    let _ = commands.send(Command::Ping);
                    if !connected {
                        reported_at = None;
                    } else if reported_at.is_none_or(|t| now_ms() - t >= LATENCY_REPORT_MS) {
                        reported_at = Some(now_ms());
                        let _ = commands.send(Command::LatencyReport(latency_report()));
                    }
                    latency
                });
                if voice.is_none() {
                    reported_at = None;
                }
                call_stats::tick(voice.is_some(), voice.flatten(), away::focused(), client.denoising());
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

const LATENCY_REPORT_MS: i64 = 2000;

fn latency_report() -> gryt_core::session::LatencyReport {
    let rtt = call_stats::worst().0;
    gryt_core::session::LatencyReport {
        estimated_one_way_ms: rtt.map(|r| r / 2.0),
        network_rtt_ms: rtt,
        codec: Some("audio/opus".into()),
        ..Default::default()
    }
}

fn push_contact_prefs(server: &Server) {
    let prefs = gryt_core::contact_prefs::resolve(&server.shared.lock().expect("ui state").contact_prefs, &server.host);
    let_in::store().set_prefs(&server.host, prefs);
    let _ = server.commands.send(Command::SetContactPrefs(prefs));
}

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
        .child(div().flex_none().child(ui::lift(tr("Hidden"))))
        .child(div().h(px(1.0)).min_w(px(8.0)).flex_1().bg(rgb(t::BORDER)))
        .child(div().flex_none().child(ui::lift(count.to_string())))
        .on_release(
            cx.listener(move |_, _, _, cx| {
                notify_prefs::set_hide_muted(&host, false);
                cx.notify();
            }),
        )
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
enum VoiceState {
    Synthetic,
    Spawned,
    Flowing,
}

pub(crate) struct BandInk {
    pub verb: gpui::Rgba,
    pub muted: gpui::Rgba,
    pub line: Option<gpui::Rgba>,
    pub pip_on: gpui::Rgba,
    pub pip_off: gpui::Rgba,
    pub slot: (gpui::Rgba, gpui::Rgba),
    pub slot_ink: gpui::Rgba,
}

pub(crate) fn game_band(game: &gryt_core::activity::RichActivity, ink: &BandInk, server: (&str, bool)) -> gpui::AnyElement {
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
                .child(game_icon_slot(game.app_id.as_deref(), ink, server)),
        );

    if let Some(party) = &game.party {
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.0))
            .text_color(ink.muted);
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

fn game_icon_slot(app_id: Option<&str>, ink: &BandInk, server: (&str, bool)) -> gpui::AnyElement {
    const SIDE: f32 = 56.0;
    let slot = div().relative().flex_none().size(px(SIDE)).rounded(px((SIDE * 0.24).min(t::radius_md())));
    match gryt_core::activity::game_icon_url(app_id, Some(server)).and_then(|url| images::cache().get(&url)) {
        Some(icon) => slot.overflow_hidden().child(gpui::img(icon).size_full().rounded(px((SIDE * 0.24).min(t::radius_md())))).into_any_element(),
        None => slot
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::linear_gradient(160.0, gpui::linear_color_stop(ink.slot.0, 0.0), gpui::linear_color_stop(ink.slot.1, 1.0)))
            .child(icons::icon_rgba(icons::GAME_CONTROLLER_FILL, SIDE * 0.46, ink.slot_ink))
            .into_any_element(),
    }
}

pub fn shown(mut s: Shared) -> Shared {
    // Back at the list in a phone-sized window, the chat takes its theme with it once it has slid away.
    let away = s.tiny_list() && pages::slide("tiny-chat", false) <= 0.0;
    let open_dm = s.dm_open.as_deref().filter(|_| s.panel == Panel::Messages && !away);
    let dm_theme = open_dm.and_then(|id| dm_feeds::store().for_host(&s.host).into_iter().find(|c| c.conversation_id == id));
    let dm_worn = dm_theme_sheet::worn(&s.host, open_dm, dm_theme.as_ref().and_then(dm_theme_sheet::stored));
    let own = dm_worn.is_none() && (s.panel == Panel::Messages || server_theme_ui::worn(&s).is_none());
    let worn = dm_worn.or_else(|| server_theme_ui::everyday_chat(&s));
    theme_art::met(worn.as_ref(), own, &s);
    appearance::set_dm_picture(worn.as_ref().and_then(|d| d.image.as_ref()).and_then(|p| s.file_url(p.dark.as_ref().filter(|_| appearance::is_dark()).unwrap_or(&p.file), false)));
    appearance::set_dm_theme(worn);
    appearance::set_server_theme(server_theme_ui::worn(&s).filter(|_| s.panel != Panel::Messages));
    if let (Panel::Messages, Some(id), true) = (s.panel, s.dm_open.clone(), s.mls.is_some()) {
        if let Some(c) = group_dm::group(&s.host, &id) {
            (s.dm_seal, s.dm_blocked) = group_dm::shown(&group_dm::decision(&s, &c));
            encrypted_since::seen(&s.host, &id, s.dm_seal);
            (s.loading_older, s.exhausted) = group_dm::older(&s.host, &id);
            s.dm_group = true;
            s.messages = s.state.cache.get(&id).cloned().unwrap_or_default();
            s.messages.retain(|m| m.mls_placeholder.is_none());
        } else {
            let all = mls_desktop::with_server_lines(s.dm_messages.get(&id).map(Vec::as_slice).unwrap_or_default(), s.state.cache.get(&id).map(Vec::as_slice).unwrap_or_default());
            let all = all.as_slice();
            let (start, exhausted) = gryt_core::chat_view::archive_page(all.len(), dm_shown_of(&s, &id));
            s.messages = all[start..].to_vec();
            (s.loading_older, s.exhausted) = (false, exhausted);
            s.dm_seal = gryt_core::dm_privacy::Decision::Seal;
        }
        s.open = Some(id);
    }
    if !s.blocked.is_empty() {
        let blocked = std::mem::take(&mut s.blocked);
        s.messages.retain(|m| !sent_by(&blocked, m));
        s.blocked = blocked;
    }
    let chain = s.chain.take().filter(|c| Some(&c.conversation_id) == s.open.as_ref());
    if let Some((chain, open)) = chain.and_then(|c| c.open(&s.messages).map(|open| (c, open))) {
        s.thread = Some(open);
        s.chain = Some(chain);
    }
    s
}

// Group and sealed_v1 DM rows live in the message cache, not dm_messages.
pub fn open_dm_rows(st: &Shared) -> &[Message] {
    let Some(id) = st.dm_open.as_ref() else { return &[] };
    let rows = if group_dm::group(&st.host, id).is_some() { st.state.cache.get(id) } else { st.dm_messages.get(id) };
    rows.map_or(&[], Vec::as_slice)
}

// The rows a jump searches in an open DM: a group's server history, or the 1:1 archive. None outside DMs.
fn jump_rows(st: &Shared, group: bool) -> Option<&[Message]> {
    let (Panel::Messages, Some(id), true) = (st.panel, st.dm_open.as_ref(), st.mls.is_some()) else { return None };
    let rows = if group { st.state.cache.get(id) } else { st.dm_messages.get(id) };
    Some(rows.map_or(&[], Vec::as_slice))
}

pub fn sent_by(blocked: &[gryt_core::report_user::BlockedPerson], m: &Message) -> bool {
    m.sender_id.as_deref().is_some_and(|id| gryt_core::report_user::is_blocked(blocked, id))
}

fn dm_shown_of(st: &Shared, conversation_id: &str) -> usize {
    st.dm_shown.get(conversation_id).copied().unwrap_or(PAGE as usize)
}

fn shown_message(st: &Shared, id: &str) -> Option<Message> {
    let dm = match (st.panel, st.dm_open.as_ref(), st.mls.is_some()) {
        (Panel::Messages, Some(c), true) if group_dm::group(&st.host, c).is_some() => st.state.cache.get(c),
        (Panel::Messages, Some(c), true) => st.dm_messages.get(c),
        _ => None,
    };
    dm.unwrap_or(&st.messages).iter().find(|m| m.message_id == id).cloned()
}

fn open_accepted(st: &mut Shared) {
    let listed = dm_feeds::store().for_host(&st.host);
    if let Some(id) = st.pending_request.take_if(|id| listed.iter().any(|c| c.conversation_id == *id)) {
        if let Some(mls) = &st.mls {
            let _ = mls.send(mls_desktop::Job::Opened { conversation_id: id.clone() });
        }
        st.unread.remove(&id);
        st.dm_open = Some(id);
    }
}

fn settle_new_message(st: &mut Shared) -> Option<String> {
    let Some((host, server_user_id)) = st.new_message_waiting.clone() else {
        return None;
    };
    let entries = dm_feeds::store().all();
    let found = if server_user_id.is_empty() {
        let Some((picked, before)) = st.new_message_before.clone() else {
            return None;
        };
        gryt_core::new_message::created_group(&entries, &host, &before, &picked)
            .map(|c| c.conversation_id.clone())
    } else {
        gryt_core::new_message::direct_with(&entries, &host, &server_user_id)
            .map(|c| c.conversation_id.clone())
    };
    let Some(id) = found else {
        if st.new_message_deadline.is_some_and(|at| now_ms() > at) {
            let name = dm_feeds::store().name(&host);
            st.new_message_waiting = None;
            st.new_message_before = None;
            st.new_message_deadline = None;
            let problem = gryt_core::new_message::no_answer(&name);
            if !st.new_message_open {
                toasts::push(st, toasts::line("new-message", problem.clone(), toasts::Tone::Bad, now_ms()));
            }
            st.new_message_problem = Some(problem);
        }
        return None;
    };
    st.new_message_waiting = None;
    st.new_message_before = None;
    st.new_message_deadline = None;
    st.new_message_open = false;
    if server_user_id.is_empty() {
        st.group_open = Some(id.clone());
        st.group_made = true;
        st.group_name.clear();
        st.group_picked.clear();
    }
    st.panel = Panel::Messages;
    st.tiny_list_over = None;
    st.dm_open = Some(id.clone());
    st.unread.remove(&id);
    Some(id)
}

// Cupertino: the server rail and the channel list share one floating sidebar, never two slabs.
fn apple_sidebar(rail: gpui::AnyElement, list: Option<(gpui::AnyElement, f32)>, share: f32) -> gpui::AnyElement {
    let rail = side_fold::shrink(voice_view::RAIL, share, 8.0, rail);
    let list = list.map(|(list, width)| side_fold::shrink(width, share, 8.0, list));
    if !titlebar::flush() {
        return crate::ui::glass(div().flex().flex_none().gap_2().p(px(8.0)).mr(px(-24.0 * (1.0 - share))).opacity(share).rounded(px(18.0))).child(rail).children(list).into_any_element();
    }
    // The negative margins take back the window's padding so the sidebar meets three edges.
    div()
        .flex()
        .flex_col()
        .flex_none()
        .ml(px(-16.0))
        .mr(px(-8.0 * (1.0 - share)))
        .opacity(share)
        .mt(px(-16.0 - titlebar::inset()))
        .mb(px(-16.0))
        .map(|d| crate::ui::pane(d, t::SURFACE_RAISED))
        .child(
            div().id("sidebar-drag").flex_none().h(px(36.0)).on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 { window.zoom_window() } else { window.start_window_move() }
            }),
        )
        .child(div().flex().flex_1().min_h(px(0.0)).gap_2().px(px(8.0)).pb(px(8.0)).child(rail).children(list))
        .into_any_element()
}

fn with_banners(view: &Shared, row: Vec<gpui::AnyElement>, cx: &mut Context<Client>) -> Vec<gpui::AnyElement> {
    let banners: Vec<gpui::AnyElement> = notices::banner(view, cx).into_iter().chain(plan_mode::banner(view, cx)).collect();
    if banners.is_empty() {
        return row;
    }
    vec![div().flex().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0)).gap_4().children(banners).child(div().flex().flex_1().min_h(px(0.0)).when(!view.tiny(), |d| d.gap_4()).children(row)).into_any_element()]
}

fn members_pane_or_panel(
    view: &Shared,
    panel: Option<gpui::AnyElement>,
    open: f32,
    scroll: &gpui::ScrollHandle,
    window_zoom: f32,
    cx: &mut Context<Client>,
) -> (gpui::AnyElement, Option<gpui::AnyElement>) {
    let Some(panel) = panel else { return members_or_info(view, scroll, window_zoom, cx) };
    if open >= 1.0 {
        return (panel, None);
    }
    // Opening or closing, the column's width moves between what the members or the DM info had and what the panel takes.
    let width = |name: &str, or: f32| probe::bounds(name).map_or(or, |b| f32::from(b.size.width));
    let from = match view.panel {
        Panel::Messages if dm_info::fits(view) && !view.dm_info_shut => dm_info::PANEL_WIDTH,
        Panel::Messages => 0.0,
        _ => width("right-fold", SIDEBAR_WIDTH),
    };
    let to = width("right-panel", 380.0);
    // The members fade out under the panel as it opens and back in as it folds away, so neither pops at the end.
    let (under, drawer) = members_or_info(view, scroll, window_zoom, cx);
    let under = div().absolute().top_0().left_0().h_full().flex().opacity(1.0 - open).child(under);
    let inner = div().relative().flex().flex_none().h_full().opacity(open).child(panel).child(probe::probe("right-panel"));
    let slot = div()
        .relative()
        .flex()
        .flex_none()
        .h_full()
        .overflow_hidden()
        .occlude()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .w(px(from + (to - from) * open))
        // A shut DM info gives back the row's gap, so the panel takes it from there.
        .when(from <= 0.0, |d| d.ml(px(-16.0 * (1.0 - open))))
        .child(under)
        .child(inner);
    (slot.into_any_element(), drawer)
}

fn members_or_info(view: &Shared, scroll: &gpui::ScrollHandle, window_zoom: f32, cx: &mut Context<Client>) -> (gpui::AnyElement, Option<gpui::AnyElement>) {
    match view.panel {
        Panel::Messages => dm_info::slot(view, cx),
        _ => {
            let faces_w = gryt_core::narrow_layout::AVATAR_COLUMN_WIDTH as f32;
            let k = member_mix(view.member_faces);
            let list = |cx: &mut Context<Client>| {
                let pane = div().relative().flex().size_full().child(probe::probe("member-list-origin")).child(members_pane(view, scroll, cx));
                member_cache::wrap(view, pane.into_any_element(), window_zoom, scroll, cx)
            };
            let (width, content) = if k >= 1.0 {
                (faces_w, face_strip(view, cx))
            } else if k <= 0.0 {
                (SIDEBAR_WIDTH, list(cx))
            } else {
                let width = SIDEBAR_WIDTH + (faces_w - SIDEBAR_WIDTH) * k;
                let names = 1.0 - (k / 0.25).clamp(0.0, 1.0);
                let both = div()
                    .relative()
                    .flex()
                    .w(px(width))
                    .h_full()
                    .overflow_hidden()
                    .rounded(px(t::radius_lg()))
                    .bg(rgb(t::NEUTRAL_3))
                    .child(div().flex().flex_none().w(px(SIDEBAR_WIDTH)).h_full().opacity(names).child(list(cx)))
                    .child(member_morph(view, k))
                    .into_any_element();
                (width, both)
            };
            side_fold::wrap(side_fold::Side::Right, &view.right_fold, width, content, now_ms(), cx)
        }
    }
}

// The list's own avatars shrink and slide onto the face strip's slots once the names have faded.
fn member_morph(view: &Shared, k: f32) -> gpui::AnyElement {
    let roles: Vec<gryt_core::member_groups::RoleInfo> = view
        .roles
        .iter()
        .map(|r| gryt_core::member_groups::RoleInfo { id: &r.id, rank: r.rank, name: &r.name, color: r.color.as_deref() })
        .collect();
    let groups = gryt_core::member_groups::group_by_role(&view.members, &roles, |m: &Row| m.name.clone(), |m: &Row| m.role.clone(), |m: &Row| m.presence == "offline");
    let origin = probe::bounds("member-list-origin").map(|b| b.origin);
    let shown = (k / 0.25).clamp(0.0, 1.0);
    let e = t::cubic_bezier(0.4, 0.0, 0.2, 1.0, ((k - 0.25) / 0.75).clamp(0.0, 1.0));
    let lerp = |a: f32, b: f32| a + (b - a) * e;
    // Face strip slots: 12 padding, 26 header, 6 gap, then 24 px faces 4 apart and 8 between groups.
    let mut top = 44.0;
    let mut faces = Vec::new();
    for (ix, g) in groups.iter().filter(|g| !g.members.is_empty()).enumerate() {
        if ix > 0 {
            top += 8.0 - 4.0;
        }
        for m in &g.members {
            let row = origin.zip(probe::bounds(&format!("member-list-row:{}", m.id)));
            if let Some((o, b)) = row {
                let (x0, y0) = (f32::from(b.origin.x - o.x) + 12.0, f32::from(b.origin.y - o.y) + (f32::from(b.size.height) - 32.0) / 2.0);
                let size = lerp(32.0, 24.0);
                let picture = view.avatar_url(&m.id).and_then(|url| images::cache().get(&url));
                let alpha = if m.presence == "offline" { 0.4 } else { 1.0 } * shown;
                faces.push(
                    div()
                        .absolute()
                        .left(px(lerp(x0, 8.0)))
                        .top(px(lerp(y0, top)))
                        .child(ui::avatar_for(&m.name, m.worn.as_deref(), picture, size).text_size(px(size * 0.42)).opacity(alpha))
                        .into_any_element(),
                );
            }
            top += 28.0;
        }
    }
    let header = ((k - 0.75) / 0.25).clamp(0.0, 1.0);
    div()
        .absolute()
        .inset_0()
        .children(faces)
        .child(div().absolute().top(px(14.0)).left(px(11.0)).opacity(header).child(icons::icon(icons::USERS_BOLD, 18.0, t::MUTED)))
        .into_any_element()
}

fn member_mix(faces: bool) -> f32 {
    thread_local!(static MIX: std::cell::Cell<Option<(f32, i64)>> = const { std::cell::Cell::new(None) });
    let now = now_ms();
    let target = if faces { 1.0 } else { 0.0 };
    let k = match MIX.get() {
        Some((was, at)) => {
            let step = (now - at) as f32 / 260.0;
            if was < target { (was + step).min(target) } else { (was - step).max(target) }
        }
        None => target,
    };
    MIX.set(Some((k, now)));
    if k != target {
        call_motion::keep_drawing(now);
    }
    k
}

fn effects_line(fx: &[f64; 9]) -> String {
    format!("effects {}", fx.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(" "))
}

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

fn member_heading(title: &str, count: usize) -> gpui::Div {
    div()
        .px_1()
        .pt(px(2.0))
        .pb(px(6.0))
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .text_color(rgb(t::MUTED))
        .map(|d| if t::cupertino() {
            d.text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(ui::lift(format!("{title} \u{2014} {count}")))
        } else {
            d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).letter_spacing(px(t::TEXT_XS * 0.025)).child(ui::lift(format!("{} \u{2014} {count}", title.to_uppercase())))
        })
}

fn members_pane(view: &Shared, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> impl IntoElement {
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
    let loading = view.members.is_empty() && !view.failed;
    let any_group = groups.iter().any(|(_, rows)| !rows.is_empty());
    sticky::begin("members");
    let pinned = sticky::pinned("members", scroll, 0.0, if ui::overflows(scroll) { ui::SCROLLBAR } else { 0.0 });

    div()
        .flex()
        .flex_col()
        .flex_none()
        .map(|d| if view.tiny() { d.w_full() } else { d.w(px(SIDEBAR_WIDTH)) })
        .h_full()
        .overflow_hidden()
        .p_3()
        // Cupertino: an inspector sits on the window behind a hairline, not on a card.
        .map(|d| if ui::over_picture() { d } else if t::cupertino() { d.bg(rgb(t::BG)).border_l_1().border_color(rgb(t::BORDER)) } else { d.rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_3)) })
        .child(
            div().relative().flex().flex_col().flex_1().min_h(px(0.0)).overflow_hidden().child(
            div()
                .id("members")
                .role(gpui::Role::Complementary)
                .aria_label(tr("Members"))
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .when(ui::overflows(scroll), |d| d.pr(px(ui::SCROLLBAR)))
                .gap_1()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children((0..if loading { 4 } else { 0 }).map(|_| skeletons::user()))
                .child(div().flex().flex_col().children(
                    groups
                        .into_iter()
                        .filter(|(_, rows)| !rows.is_empty())
                        .enumerate()
                        .map(|(ix, (title, rows))| {
                            let count = rows.len();
                            let copy = title.clone();
                            let pin = move || div().when(!ui::over_picture(), |d| d.bg(rgb(if t::cupertino() { t::BG } else { t::NEUTRAL_3 }))).child(member_heading(&copy, count)).into_any_element();
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .when(ix > 0, |d| d.mt_4())
                                .child(sticky::measure("members", scroll, 0.0, 24.0, pin))
                                .child(
                                    member_heading(&title, count)
                                        .id(gpui::SharedString::from(format!("member-group-{ix}")))
                                        .role(gpui::Role::Heading)
                                        .aria_level(3)
                                        .aria_label(format!("{title} \u{2014} {count}")),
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
            )
            .children(pinned)
            .children(ui::scrollbar("members-bar", scroll)),
        )

}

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
        let tip = rail_hover::Target::Face { key: m.id.clone(), name: m.name.clone(), status: face_status(m) };
        fade::fill(div().id(gpui::SharedString::from(format!("face-{}", m.id))), shown, rgb(t::NEUTRAL_4))
            .relative()
            .child(probe::probe(format!("member-row:{}", m.id)))
            .child(rail_hover::anchor(&tip))
            .on_hover({
                let tip = tip.clone();
                move |over, _, _| rail_hover::point(tip.clone(), *over)
            })
            .flex()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .child(ui::avatar_for(&m.name, m.worn.as_deref(), picture, 24.0).text_size(px(10.0)).when(m.presence == "offline", |d| d.opacity(0.4)))
            .on_release(cx.listener(move |this, _, _, cx| {
                rail_hover::point(tip.clone(), false);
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

fn face_status(m: &Row) -> Option<String> {
    let custom = m.activity.as_deref().map(str::trim).filter(|a| !a.is_empty() && m.presence != "offline");
    custom.or_else(|| Some(t::presence_label(&m.presence)).filter(|l| !l.is_empty())).map(str::to_string)
}

fn activity_line(m: &Row, view: &Shared) -> Option<gpui::AnyElement> {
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
        .and_then(|g| gryt_core::activity::game_icon_url(g.app_id.as_deref(), Some((&view.host, view.secure))))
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

fn role_colour(view: &Shared, role: &str) -> Option<u32> {
    let hex = view.roles.iter().find(|r| r.id == role)?.color.clone()?;
    let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some(gryt_core::role_color::readable(rgb, !t::is_light()))
}

pub(crate) fn member_row(m: &Row, view: &Shared, cx: &mut Context<Client>) -> gpui::AnyElement {
    let shown = view.card.as_deref() == Some(m.id.as_str()) || member_card::hovered(&m.id);
    // The layers pick their own colours, so they're looked up outside the card's.
    let layers = member_card::row_layers(m, &m.id, view.card.as_deref() == Some(m.id.as_str()), 12.0);
    member_card::on_card(m, shown, || member_row_on(m, view, shown, layers, cx))
}

fn member_row_on(m: &Row, view: &Shared, shown: bool, layers: Vec<gpui::AnyElement>, cx: &mut Context<Client>) -> gpui::AnyElement {
    let id = m.id.clone();
    let open = view.card.as_deref() == Some(m.id.as_str());
    let picture = view
        .avatar_url(&m.id)
        .and_then(|url| images::cache().get(&url));
    div()
        .id(gpui::SharedString::from(m.id.clone()))
        .role(gpui::Role::Button)
        .aria_expanded(open)
        .relative()
        .child(probe::probe(format!("member-row:{}", m.id)))
        .child(probe::probe(format!("member-list-row:{}", m.id)))
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(12.0))
        .cursor_pointer()
        .children(layers)
        .on_hover({
            let id = m.id.clone();
            move |on, window, _| {
                member_card::row_hovered(&id, *on);
                window.refresh();
            }
        })
        .child(
            match shown.then(|| member_card::moving_face(view, m, picture.clone())).flatten() {
                Some(face) => {
                    member_card::list_moves();
                    ui::avatar_frame(32.0).child(face)
                }
                None => ui::avatar_for(&m.name, m.worn.as_deref(), picture, 32.0),
            }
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
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .child(
                            div()
                                .text_color(rgb(role_colour(view, &m.role).unwrap_or(t::TEXT)))
                                .when(m.presence == "offline" && !shown, |d| d.opacity(0.7))
                                .child(ui::lift(m.name.clone())),
                        )
                        .children(m.tag.as_deref().map(|tag| chat::name_tag(tag, 16.0)))
                        .children((m.tier == "bot").then(|| chat::bot_tag(gpui::SharedString::from(format!("bot-tag:{}", m.id)), rgb(t::TEXT), true))),
                )
                .children(gryt_core::member_groups::status_line(&m.presence).map(|label| {
                    div()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(t::TEXT_XS * 1.2))
                        .text_color(rgb(t::ink(t::presence_colour(&m.presence))))
                        .child(label)
                }))
                .children(activity_line(m, view)),
        )
        .on_release(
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

static FILE_ACCESS: Mutex<Option<std::collections::HashMap<String, (bool, gryt_core::files::Access)>>> = Mutex::new(None);

fn remember_file_access(host: &str, secure: bool, access: &gryt_core::files::Access) {
    FILE_ACCESS.lock().expect("file access").get_or_insert_with(std::collections::HashMap::new).insert(host.to_string(), (secure, access.clone()));
}

pub fn file_url_on(view: &Shared, host: &str, file_id: &str, thumb: bool) -> Option<String> {
    if host == view.host {
        return view.file_url(file_id, thumb);
    }
    let held = FILE_ACCESS.lock().expect("file access");
    let (secure, access) = held.as_ref()?.get(host)?;
    (!access.is_none() && !file_id.is_empty()).then(|| access.url(host, *secure, file_id, thumb, now_ms()))
}

static SERVER_LOOKS: Mutex<Option<std::collections::HashMap<String, (bool, Option<String>)>>> = Mutex::new(None);

fn remember_server_look(host: &str, secure: bool, icon_url: Option<&str>) {
    let mut held = SERVER_LOOKS.lock().expect("server looks");
    let held = held.get_or_insert_with(std::collections::HashMap::new);
    if held.get(host).is_none_or(|(s, i)| *s != secure || i.as_deref() != icon_url) {
        held.insert(host.to_string(), (secure, icon_url.map(str::to_string)));
    }
}

pub fn knows_server(host: &str) -> bool {
    SERVER_LOOKS.lock().expect("server looks").as_ref().is_some_and(|h| h.contains_key(host))
}

// For views that only know a host, like the friends list in DMs.
pub fn server_icon_for(host: &str) -> Option<Arc<gpui::Image>> {
    let (secure, icon) = SERVER_LOOKS.lock().expect("server looks").as_ref()?.get(host)?.clone();
    server_icon_image(host, secure, icon.as_deref())
}

pub fn server_icon_image(host: &str, secure: bool, icon_url: Option<&str>) -> Option<Arc<gpui::Image>> {
    let v = gryt_core::invites::encode_uri_component(icon_url?);
    images::cache().get(&format!("{}://{host}/icon?v={v}", if secure { "https" } else { "http" }))
}

pub fn server_icon_video(host: &str, secure: bool, icon_url: Option<&str>) -> Option<String> {
    let v = gryt_core::invites::encode_uri_component(icon_url.filter(|k| gryt_core::server_overview::icon_is_video(k))?);
    Some(format!("{}://{host}/icon/video?v={v}", if secure { "https" } else { "http" }))
}

pub fn server_face(still: Arc<gpui::Image>, video: Option<&str>, play: bool, shape: impl Fn(gpui::Img) -> gpui::Img) -> gpui::AnyElement {
    match video {
        Some(url) => member_card::card_video(url, Some(still), shape),
        // An img only plays a GIF or WebP when it has an id to keep its frame under.
        None if play => {
            let id = gpui::ElementId::NamedInteger("server-face".into(), still.id);
            shape(gpui::img(still)).id(id).size_full().into_any_element()
        }
        None => shape(gpui::img(still)).size_full().into_any_element(),
    }
}

pub struct RailItem {
    pub icon: Option<Arc<gpui::Image>>,
    pub video: Option<String>,
    pub moving: bool,
    pub host: String,
    pub name: String,
    pub unread: usize,
    pub mentions: usize,
    pub failed: bool,
    pub awaiting: bool,
    pub link: gryt_core::server_ring::Link,
    pub starting: bool,
    pub call: Option<(bool, bool)>,
    pub others_in_voice: bool,
}

#[allow(clippy::too_many_arguments)]
fn server_ring(ring: gryt_core::server_ring::Ring, icon: f32) -> Option<gpui::AnyElement> {
    use gryt_core::server_ring as sr;
    let colour = match ring {
        sr::Ring::None => return None,
        sr::Ring::Starting => t::ACCENT_9,
        sr::Ring::Connecting => t::NEUTRAL_10,
        sr::Ring::Reconnecting => t::WARNING_9,
    };
    let side = icon + 6.0;
    Some(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let scale = f32::from(bounds.size.width) / sr::VIEWBOX;
                let mut path = gpui::PathBuilder::stroke(px(sr::STROKE * scale));
                for (i, (x, y)) in sr::sweep(if gryt_core::spring::reduced() { 0 } else { now_ms() }).into_iter().enumerate() {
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

fn rail_top(items: &[RailItem], active: usize, dms_open: bool, dms_waiting: usize, discovery_button: gpui::AnyElement, cx: &mut Context<Client>) -> gpui::AnyElement {
    div()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .pt(px(8.0))
                .items_center()
                .when(items.is_empty(), |d| d.child(dms_later::trigger(cx)))
                .when(!items.is_empty(), |d| d.child(
                    ui::icon_button("dms", if dms_open { ui::Tone::Primary } else { ui::Tone::Ghost }, ui::Size::Medium)
                        .aria_label(if dms_waiting > 0 { trn!(dms_waiting, "Direct messages, {count} waiting", "Direct messages, {count} waiting") } else { tr("Direct messages").into() })
                        .aria_toggled(if dms_open { gpui::Toggled::True } else { gpui::Toggled::False })
                        .relative()
                        .on_hover(|over, _, _| rail_hover::point(rail_hover::Target::Tip(tr("Direct messages")), *over))
                        .child(rail_hover::anchor(&rail_hover::Target::Tip(tr("Direct messages"))))
                        .child(icons::icon(icons::CHATS_TEARDROP_FILL, 20.0, if dms_open { t::ACCENT_11 } else { t::MUTED }))
                        .children((dms_waiting > 0).then(|| div().absolute().top(px(-4.0)).right(px(-4.0)).child(ui::badge(dms_waiting, false))))
                        .on_release(
                            cx.listener(|this, _, _, cx| {
                                this.toggle_messages();
                                cx.notify();
                            }),
                        ),
                ))
                .child(div().w(px(26.0)).h(px(1.0)).bg(rgb(t::NEUTRAL_6)))
                .child(
                    drag_list::list(rail_order::LIST, div().flex().flex_col().gap(px(16.0)), |this: &mut Client, from, to, cx| {
                        let host = |i: usize| this.servers.get(i).map(|s| s.host.clone());
                        if let (Some(moved), Some(target)) = (host(from), host(to)) {
                            this.reorder_servers(&moved, &target);
                        }
                        cx.notify();
                    }, cx)
                        .children(items.iter().enumerate().map(|(ix, item)| {
                            let selected = ix == active;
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
                            let corner = if t::cupertino() { t::AVATAR_SM * 0.225 } else { t::radius_md() };
                            let face = div()
                                .id(ix)
                                .role(gpui::Role::Button)
                                .aria_label(if item.others_in_voice { trf!("{server}, someone in voice", server = item.name) } else { item.name.clone() })
                                .aria_selected(selected)
                                .relative()
                                .child(
                                    div()
                                        .size(px(t::AVATAR_SM))
                                        .rounded(px(corner))
                                        .overflow_hidden()
                                        .bg(rgb(t::SURFACE_RAISED))
                                        .when(selected && gryt_core::server_ring::ring(item.link, item.starting) == gryt_core::server_ring::Ring::None, |d| d.shadow(vec![
                                            // GPUI paints shadows in order, so the ring goes first and the gap over it, unlike CSS.
                                            gpui::BoxShadow { color: rgb(t::ACCENT_9).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(4.0), inset: false },
                                            gpui::BoxShadow { color: rgb(t::NEUTRAL_1).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false },
                                        ]))
                                        .cursor_pointer()
                                        .opacity(opacity)
                                        .child(server_face(item.icon.clone().unwrap_or_else(|| crate::owls::for_server(&item.name)), item.video.as_deref(), item.moving, |i| {
                                            i.rounded(px(corner)).grayscale(grey)
                                        })),
                                )
                                .children(server_ring(gryt_core::server_ring::ring(item.link, item.starting), t::AVATAR_SM))
                                .child(rail_hover::anchor(&rail_hover::Target::Card(item.host.clone())))
                                .on_hover({
                                    let host = item.host.clone();
                                    move |over, _, _| rail_hover::point(rail_hover::Target::Card(host.clone()), *over)
                                })
                                .children(match item.call {
                                    Some((live, transmitting)) => Some((if live { t::ACCENT_9 } else { t::WARNING_9 }, if transmitting { icons::MICROPHONE_FILL } else { icons::MICROPHONE_SLASH_FILL }, 8.0, t::ON_ACCENT)),
                                    None => item.others_in_voice.then_some((t::SUCCESS_9, icons::USERS_THREE_FILL, 10.0, t::ON_ACCENT)),
                                }.map(|(fill, icon, side, ink)| {
                                    div()
                                        .absolute()
                                        .top(px(-2.0))
                                        .right(px(-2.0))
                                        .size(px(16.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .border_2()
                                        .border_color(rgb(t::NEUTRAL_1))
                                        .bg(rgb(fill))
                                        .child(icons::icon(icon, side, ink))
                                }))
                                .children(gryt_core::unread::indicator(item.unread, item.mentions).map(|(count, named)| {
                                    div()
                                        .absolute()
                                        .bottom(px(-1.4))
                                        .right(px(-4.0))
                                        .child(ui::server_badge(count, named))
                                }))
                                .on_release(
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
                                );
                            let lift = move |d: gpui::Div| d.rounded(px(corner)).bg(rgb(t::NEUTRAL_1)).shadow(vec![gpui::BoxShadow { color: gpui::black().opacity(0.3), offset: gpui::point(px(0.0), px(4.0)), blur_radius: px(12.0), spread_radius: px(0.0), inset: false }]);
                            drag_list::row(rail_order::LIST, drag_list::Axis::Y, ix, items.len(), &item.host, items.len() > 1, face.into_any_element(), lift, cx)
                        })),
                )
                .child(
                    ui::icon_button("add-server", ui::Tone::Neutral, ui::Size::XSmall)
                        .aria_label(tr("Add new server"))
                        .relative()
                        .on_hover(|over, _, _| rail_hover::point(rail_hover::Target::Tip(tr("Add new server")), *over))
                        .child(rail_hover::anchor(&rail_hover::Target::Tip(tr("Add new server"))))
                        .on_release(cx.listener(|this, _, window, cx| {
                            add_server::open(this, window, cx);
                            cx.notify();
                        }))
                        .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::MUTED))
                        .child(tour::anchor("add-server")),
                )
                .child(discovery_button)
        .relative()
        .child(rail_cache::probe())
        .into_any_element()
}

// Room each side of the scrolling server list for selection pills and badges, which sit past the column.
const RAIL_BLEED: f32 = 16.0;

fn server_rail(
    items: &[RailItem],
    active: usize,
    dms_open: bool,
    dms_waiting: usize,
    in_call: bool,
    live_call: bool,
    capsule_face: Option<gpui::AnyElement>,
    muted: bool,
    deafened: bool,
    media: (bool, bool),
    me_face: gpui::AnyElement,
    discovery_button: gpui::AnyElement,
    rail_key: u64,
    top_live: bool,
    cx: &mut Context<Client>,
) -> gpui::AnyElement {
    let capsule_left = call_motion::fade("mini-capsule", in_call, 200.0, now_ms(), |p| crate::theme::cubic_bezier(0.4, 0.0, 0.2, 1.0, p));
    div()
        .flex()
        .flex_col()
        .h_full()
        .flex_none()
        .items_center()
        .justify_between()
        .relative()
        // The scroll sits outside the cached view, since a cached view doesn't repaint for its own scrolling.
        .child(
            ui::with_bar(
                "server-rail",
                div()
                    .id("server-rail-scroll")
                    .size_full()
                    .px(px(RAIL_BLEED))
                    .overflow_y_scroll()
                    .child(rail_cache::wrap(rail_top(items, active, dms_open, dms_waiting, discovery_button, cx), rail_key, top_live, cx)),
            )
            .flex_1()
            .mx(px(-RAIL_BLEED)),
        )
        .children(items.is_empty().then(|| dms_later::popover(cx)).flatten())
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .pt(px(12.0))
                .pb(px(12.0))
                .gap(px(5.0))
                .children((in_call || capsule_left > 0.0).then(|| {
                    let mut rows: Vec<gpui::AnyElement> = Vec::new();
                    rows.extend(capsule_face);
                    rows.extend(call_motion::stagger(voice_rail_controls(true, muted, deafened, media, cx)));
                    let capsule = call_capsule::capsule(live_call, rows);
                    // 44 px wide on a 40 px rail: it hangs into the gutters, and mb clears the avatar's -4 px.
                    div()
                        .relative()
                        .mx(px(-2.0))
                        .mb(px(7.0))
                        .when(in_call, |d| d.top(px(8.0 * (1.0 - capsule_left))))
                        .when(!in_call, |d| d.left(px(-15.0 * (1.0 - capsule_left))))
                        .opacity(capsule_left)
                        .child(capsule)
                        .into_any_element()
                }))
                .child(
                    div()
                        .id(account_menu::TRIGGER)
                        .role(gpui::Role::Button)
                        .aria_label(if whats_new::unread() { tr("Settings and account, something new") } else { tr("Settings and account") })
                        .relative()
                        .size(px(40.0))
                        .my(px(-4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(me_face)
                        .on_hover(|on, window, _| {
                            member_card::row_hovered(account_menu::TRIGGER, *on);
                            window.refresh();
                        })
                        .children(whats_new::unread().then(|| whats_new::unread_dot().size(px(14.0)).border_2().border_color(rgb(t::NEUTRAL_1)).absolute().top(px(-1.0)).right(px(-1.0))))
                        .child(tour::anchor("profile"))
                        .child(probe::probe(account_menu::TRIGGER))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                                this.press_account(e.position);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

fn voice_rail_controls(
    in_call: bool,
    muted: bool,
    deafened: bool,
    (camera_allowed, share_allowed): (bool, bool),
    cx: &mut Context<Client>,
) -> Vec<gpui::AnyElement> {
    if !in_call {
        return Vec::new();
    }
    vec![
        ui::icon_button(
            "rail-mute",
            if muted { ui::Tone::Danger } else { ui::Tone::Ghost },
            ui::Size::XSmall,
        )
        .aria_label(if muted { tr("Unmute microphone") } else { tr("Mute microphone") })
        .child(icons::icon(
            if muted {
                icons::MICROPHONE_SLASH_FILL
            } else {
                icons::MICROPHONE_FILL
            },
            16.0,
            if muted { t::DANGER_11 } else { t::MUTED },
        ))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.press_mic();
                cx.notify();
            }),
        )
        .into_any_element(),
        ui::icon_button(
            "rail-deafen",
            if deafened { ui::Tone::Danger } else { ui::Tone::Ghost },
            ui::Size::XSmall,
        )
        .aria_label(if deafened { tr("Undeafen") } else { tr("Deafen") })
        .child(icons::icon(
            if deafened {
                icons::SPEAKER_SLASH_FILL
            } else {
                icons::SPEAKER_HIGH_FILL
            },
            16.0,
            if deafened { t::DANGER_11 } else { t::MUTED },
        ))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.press_headset();
                cx.notify();
            }),
        )
        .into_any_element(),
    ]
    .into_iter()
    .chain({
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            camera_ui::rail_button(camera_allowed, cx)
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = camera_allowed;
            None
        }
    })
    .chain(share_ui::rail_button(share_allowed, cx))
    .chain([ui::icon_button("rail-leave", ui::Tone::Danger, ui::Size::XSmall)
            .aria_label(tr("Leave voice channel"))
            .child(icons::icon(icons::PHONE_DISCONNECT_FILL, 16.0, t::DANGER_11))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.hang_up();
                    cx.notify();
                }),
            )
            .into_any_element()])
    .collect()
}

fn start_frames(window: &Window, cx: &mut Context<Client>) {
    reduced_motion::watch();
    app_icon::apply(window, cx);
    let handle = window.window_handle();
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            let woken = (wakeups::take() != 0) | emoji_motion::due(now_ms());
            let alive = this.update(cx, |client, cx| {
                pairing_run::join_pending(client);
                rich_presence::sync(client);
                watched_programs::sync(client);
                client.tick_tray(cx);
                crate::pairing::drop_unseen_scan(client);
                linking::take_quit(&mut client.shared.lock().expect("ui state"));
                client.poll_engine();
                if client.jump_search.is_some() || client.window_tried.is_some() {
                    let view = client.shared.lock().expect("ui state").clone();
                    client.advance_jump(&view);
                }
                if woken || (client.in_call() && !client.real_voice) {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
            let _ = this.update(cx, |client, _| {
                let ringing = client
                    .servers
                    .iter()
                    .filter(|s| {
                        let mut st = s.shared.lock().expect("ui state");
                        if st.sends.next_at().is_some_and(|at| at <= now_ms() as f64) {
                            pump_sends(&mut st, &s.commands);
                            wake();
                        }
                        if st.ringing.as_ref().is_some_and(|r| r.expires_at <= now_ms()) {
                            st.ringing = None;
                            wake();
                        }
                        if st.outgoing_call.as_ref().is_some_and(|r| r.expired(now_ms())) {
                            st.outgoing_call = None;
                            wake();
                        }
                        st.ringing.is_some()
                    })
                    .count()
                    > 0;
                sounds::tick(ringing);
            });
            if let Some((host, channel)) = handle.update(cx, |_, window, cx| os_notify::tick(window, cx)).ok().flatten() {
                let _ = handle.update(cx, |_, window, cx| {
                    activate(window);
                    let _ = this.update(cx, |client, cx| {
                        client.open_from_notification(&host, &channel);
                        cx.notify();
                    });
                });
            }
            // A hidden window doesn't render, so Show and a handed-over link can't wait for render.
            #[cfg(target_os = "linux")]
            let _ = handle.update(cx, |_, window, cx| {
                tray::apply(window);
                let _ = this.update(cx, |client, cx| links::drain(client, window, cx));
            });
            // A hidden window doesn't render, and the debug socket (`shot` above all) must still answer.
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |client, cx| {
                    if !client.debug.is_empty() {
                        client.drain_debug(window, cx);
                        cx.notify();
                    }
                });
            });
        }
    })
    .detach();
}

impl Client {
    fn in_call(&self) -> bool {
        let st = self.shared.lock().expect("ui state");
        st.in_voice.is_some() || st.call_since.is_some()
    }

    fn animating(&self) -> bool {
        let ringing = self.servers.iter().any(|s| {
            gryt_core::server_ring::ring(s.shared.lock().expect("ui state").link, embedded_server::starting_at(&s.host)) != gryt_core::server_ring::Ring::None
        });
        let mut st = self.shared.lock().expect("ui state");
        let now = now_ms();
        if !st.holds_drawer() {
            st.left_fold.tick(now);
        }
        st.right_fold.tick(now);
        st.dm_info_drawer.tick(now);
        ringing
            || st.left_fold.amount(now).1
            || st.right_fold.amount(now).1
            || st.dm_info_drawer.amount(now).1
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
        browser_tile::frame(self, cx);
        shared_browser::follow_focus(window, cx);
        ui::dialog_focus_pool(cx);
        ui::focus_opened(window, cx);
        // Focus on nothing, or on something no longer drawn (a closed dialog), leaves keys short of the window's actions.
        window.defer(cx, |window, cx| {
            let root = text_select::focus_handle(cx);
            if !root.contains_focused(window, cx) {
                window.focus(&root, cx);
            }
        });
        self.page_files(window, cx);
        self.sync_draft(window, cx);
        ui::scrims_begin(self.shared.lock().expect("ui state").tiny());
        call_motion::next_frame();
        let _timed = frame_timing::Timed::start();
        frame_timing::display(window.refresh_interval(cx));
        appearance::follow(window.appearance());
        if !FONTS_KNOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            appearance::know_fonts(window.text_system().all_font_names());
        }
        google_fonts::sync(window, cx);
        theme_art::sync(cx);
        language::sync(cx);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        media_player::sweep(window);
        images::sweep(window, cx);
        banner::sweep(window, cx);
        #[cfg(windows)]
        face_debug::sweep(window);
        if (window.zoom() - display::ui_scale()).abs() > 0.001 {
            window.set_zoom(display::ui_scale(), cx);
        }
        self.drain_debug(window, cx);
        links::drain(self, window, cx);
        webhooks::drain(self, cx);
        self.park_draft(window, cx);
        self.clear_panel_box(window, cx);
        let host = self.servers.get(self.active).map(|s| s.host.clone()).unwrap_or_default();
        for (thread, field) in [(false, &self.composer), (true, &self.thread_composer)] {
            let editor = field.read(cx);
            let (draft, names) = {
                let mut st = self.shared.lock().expect("ui state");
                if st.editing.is_some() || st.replying_to.is_some() || st.terms_queued.is_some() {
                    continue;
                }
                let Some((dm, id, thread_id)) = composer_target(&st, thread) else { continue };
                let occupied = !editor.text().is_empty() || !editor.staged.is_empty();
                let saved = (!dm && !host.is_empty()).then(|| channel_drafts::key(&host, &id, thread_id.as_deref())).and_then(|key| self.disk_drafts.first_load(&key, occupied));
                let from_disk = saved.map(|text| attach_upload::Draft { dm, conversation_id: id.clone(), thread_id: thread_id.clone(), text, files: vec![], reply_to: None, edit: None });
                let Some(draft) = take_draft(&mut st, &id, thread_id.as_deref(), dm, occupied).or(from_disk) else { continue };
                st.editing = draft.edit.clone();
                st.replying_to = draft.reply_to.as_deref().and_then(|id| shown_message(&st, id));
                let names: Vec<_> = st.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
                (draft, names)
            };
            field.update(cx, |c, cx| {
                c.set_text_with_mentions(&draft.text, &|id| names.iter().find(|(k, _)| k == id).map(|(_, name)| name.clone()), window, cx);
                if draft.edit.is_some() { c.edit_files(draft.files) } else { c.staged = draft.files }
            });
        }
        for (thread, field) in [(false, &self.composer), (true, &self.thread_composer)] {
            let target = {
                let st = self.shared.lock().expect("ui state");
                // While editing, the box holds the message being edited, not a draft.
                if st.editing.is_some() { None } else { composer_target(&st, thread) }
            };
            if let Some((false, id, thread_id)) = target.filter(|_| !host.is_empty()) {
                self.disk_drafts.keep(&channel_drafts::key(&host, &id, thread_id.as_deref()), &field.read(cx).wire_text());
            }
        }
        self.sync_tray(window, cx);
        self.sync_hotkeys(cx);
        addons::sync(self);
        pairing::start_inline(self);
        approve_ask::broadcast(self);
        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        static RENEWED: std::sync::Once = std::sync::Once::new();
        RENEWED.call_once(|| {
            account::renew(self.shared.clone());
            accounts_menu::at_launch(self, cx);
            noise_model::at_launch(self, cx);
            first_run::launched(&mut self.shared.lock().expect("ui state"), now_ms());
            service_watch::start(self.shared.clone());
        });
        first_run::tick(&mut self.shared.lock().expect("ui state"), now_ms());
        whats_new::at_launch(self);
        if self.call_server().0.lock().expect("ui state").in_voice.is_none() {
            let mut st = self.shared.lock().expect("ui state");
            if matches!(st.device_menu, Some(call_devices::Menu::Mic | call_devices::Menu::Speaker)) {
                st.device_menu = None;
                st.device_select_open = false;
            }
        }
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        if let Some(host) = RESUME_HOST.lock().expect("resume").take() {
            if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
                self.switch_to(ix);
            }
        }
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        {
            let host = self.servers.get(self.active).map(|s| s.host.clone()).unwrap_or_default();
            updater::tick(window.window_bounds(), &host);
            updater::pump(&mut self.shared.lock().expect("ui state"));
            embedded_server::pump(&mut self.shared.lock().expect("ui state"));
            if window.is_window_active() {
                updater::announce(&mut self.shared.lock().expect("ui state"));
            }
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            let mut st = self.shared.lock().expect("ui state");
            if camera_ui::sync(st.device_menu == Some(call_devices::Menu::Camera)) {
                st.device_menu = None;
            }
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        if let Some(e) = camera::take_failure() {
            self.set_camera(false);
            toasts::push(&mut self.shared.lock().expect("ui state"), toasts::camera(e, now_ms()));
        }
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        let playing = media_player::any_playing();
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        let playing = false;
        if lightbox::take_finished() {
            self.close_lightbox();
        }
        if let Some(i) = lightbox::index() {
            self.shared.lock().expect("ui state").lightbox_at = i;
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        let playing = playing || camera::previewing();
        #[cfg(windows)]
        let playing = playing || face::watching();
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
        let tour_settings = self.shared.lock().expect("ui state").tour_settings.take();
        if let Some((tab, page)) = tour_settings {
            self.open_server_settings(&tab, cx);
            self.set_server_settings_tab(&tab, &page, cx);
        }
        let press = self.shared.lock().expect("ui state").tour.as_mut().and_then(|t| t.press.take());
        if let Some((x, y)) = press {
            let (position, button) = (gpui::point(px(x), px(y)), gpui::MouseButton::Left);
            window.defer(cx, move |window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
            });
        }

        {
            let mut st = self.shared.lock().expect("ui state");
            if st.dragging.is_some() && !cx.has_active_drag() {
                st.dragging = None;
            }
            if st.drag_handle.strong_count() == 0 {
                st.drag_handle = Arc::downgrade(&self.shared);
            }
        }
        if self.servers.is_empty() && self.shared.lock().expect("ui state").add_server.is_none() {
            add_server::open_inline(self, window, cx);
        }
        add_server::sync(self, cx);
        let view = Arc::new(shown(self.shared.lock().expect("ui state").clone()));
        text_select::retarget();
        text_select::new_frame();
        text_select::sync_order(text_select::Panel::Main, &view.messages);
        if let Some(dy) = text_select::edge_scroll(text_select::Panel::Main, self.messages.viewport_bounds()) {
            self.messages.scroll_by(px(dy));
            window.request_animation_frame();
        }
        if let Some(dy) = text_select::edge_scroll(text_select::Panel::Thread, self.thread_scroll.bounds()) {
            let (at, max) = (self.thread_scroll.offset(), self.thread_scroll.max_offset().y);
            let y = (f32::from(at.y) - dy).clamp(-f32::from(max), 0.0);
            self.thread_scroll.set_offset(gpui::point(at.x, px(y)));
            self.thread_scrolled();
            window.request_animation_frame();
        }
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        media_player::shown_in(&if view.panel == Panel::Messages { format!("dm {:?}", view.dm_open) } else { format!("{} {:?}", view.host, view.open) });
        crash::ask(self, window, cx);
        let in_dms = view.panel == Panel::Messages;
        let covered = view.chat_under_call().is_some();
        let was_covered = SHOWN_COVERED.swap(covered, std::sync::atomic::Ordering::Relaxed);
        if was_covered && !covered && in_dms {
            self.reread_dm_under_call(&view);
        }
        if *SHOWN_HOST.lock().expect("shown host") != view.host || SHOWN_DMS.load(std::sync::atomic::Ordering::Relaxed) != in_dms || was_covered != covered {
            *SHOWN_HOST.lock().expect("shown host") = view.host.clone();
            SHOWN_DMS.store(in_dms, std::sync::atomic::Ordering::Relaxed);
            for s in self.servers.iter().filter(|_| VIEW_RESTORED.load(std::sync::atomic::Ordering::Relaxed)) {
                for read in s.shared.lock().expect("ui state").state.set_hidden(s.host != view.host || in_dms || covered) {
                    let _ = s.commands.send(read);
                }
            }
        }
        self.hold_older();
        self.sync_list(&view);
        if self.older_keep.is_some() {
            window.request_animation_frame();
        }
        // Rows just off screen keep the height they were measured at, so a card landing there goes stale.
        let landed = previews::cache().landed() + images::cache().loaded();
        if landed != self.landed {
            self.landed = landed;
            self.messages.remeasure_items(0..self.messages.item_count());
        }
        if view.to_present {
            self.shared.lock().expect("ui state").to_present = false;
            self.messages.scroll_to_end();
        }
        self.settle_jump(&view);
        self.open_a_chat(&view);
        search_window::ask(self, cx);
        search_window::ask_servers(self);
        let dms_open = view.panel == Panel::Messages;
        let items: Vec<RailItem> = self
            .servers
            .iter()
            .enumerate()
            .map(|(ix, s)| {
                let st = s.shared.lock().expect("ui state");
                let (unread, mentions) = notify_prefs::rail_counts(&st);
                remember_server_look(&s.host, st.secure, st.server_icon.as_deref());
                let playing = (ix == self.active && !dms_open) || rail_hover::over(&s.host);
                let icon = server_icon_image(&s.host, st.secure, st.server_icon.as_deref());
                RailItem {
                    icon: icon.clone(),
                    video: server_icon_video(&s.host, st.secure, st.server_icon.as_deref()).filter(|_| playing),
                    moving: playing && icon.as_deref().is_some_and(emoji_motion::image_moves),
                    host: s.host.clone(),
                    name: if st.server.is_empty() { s.host.clone() } else { st.server.clone() },
                    unread,
                    mentions,
                    failed: st.link == gryt_core::server_ring::Link::Down,
                    awaiting: st.awaiting_approval,
                    link: st.link,
                    starting: embedded_server::starting_at(&s.host),
                    call: st.in_voice.is_some().then(|| {
                        let live = st.call_since.is_some();
                        (live, live && !(st.muted || st.server_muted))
                    }),
                    others_in_voice: st.link != gryt_core::server_ring::Link::Down && !gryt_core::rail_card::voice_nicknames(&st.roster).is_empty(),
                }
            })
            .collect();
        let dm_unread: std::collections::HashMap<(String, String), usize> = self
            .servers
            .iter()
            .flat_map(|s| notify_prefs::dm_unread(&s.shared.lock().expect("ui state")).into_iter().map(|(id, n)| ((s.host.clone(), id), n)))
            .collect();
        let (incoming, unconfirmed, _) = friends::store().groups();
        let dms_waiting = dm_unread.values().sum::<usize>() + incoming.len() + unconfirmed.len();
        dm_list::set_unread(dm_unread);
        if view.panel == Panel::Messages {
            friends::note(&self.servers);
        }
        let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
        {
            let rail: Vec<(String, String)> = hosts.iter().cloned().zip(items.iter().map(|i| i.name.clone())).collect();
            let others: Vec<(String, String)> = self
                .servers
                .iter()
                .zip(&items)
                .filter(|(s, _)| s.host != view.host)
                .filter_map(|(s, i)| {
                    let other = s.shared.lock().expect("ui state");
                    (!other.keep_emojis).then(|| (other.http_base(), i.name.clone()))
                })
                .collect();
            let mut st = self.shared.lock().expect("ui state");
            if st.rail_servers != rail {
                inbox::servers_changed(&rail);
                st.rail_servers = rail;
            }
            if st.emoji_servers != others {
                st.emoji_servers = others;
            }
        }
        let special = if let Some(d) = discovery::pane(&view, &hosts, cx) { Some(d) } else if self.servers.is_empty() { Some(welcome::page(&view, self, cx)) } else { states::pane(&view, cx) };
        let special = special.map(|pane| {
            if view.tiny() && view.discovery_opened.is_none() && !self.servers.is_empty() {
                let page = phone_size::server_with(&view, pane, cx);
                phone_size::tabs(&view, self, dms_waiting, Some(page), cx)
            } else if view.tiny() && view.discovery_opened.is_some() {
                let back = phone_size::round("tiny-discovery-back", gryt_core::lang::tr("Back"), icons::CARET_LEFT_BOLD, 20.0, |c| c.toggle_discovery(), cx);
                div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().child(div().flex().flex_none().px_3().pt_2().child(back)).child(div().flex().flex_1().min_h(px(0.0)).child(pane)).into_any_element()
            } else {
                pane
            }
        });
        let folds = special.is_none() && !view.tiny();
        side_fold::set_waiting(dms_waiting > 0 || items.iter().any(|i| i.unread > 0 || i.mentions > 0));
        let discovery_button = discovery::rail_button(view.discovery_opened.is_some(), &hosts, cx);
        let dm_call_open = view.panel == Panel::Messages && view.dm_open == view.in_voice && view.voice_stop != gryt_core::voice_grip::Stop::Hidden;
        let call_on_screen = view.in_voice.is_some() && (dm_call_open || view.server_call() == view.in_voice.as_deref());
        let call = self.call_server().0;
        let (rail_call, rail_live, rail_face, rail_muted, rail_deafened, rail_media) = if Arc::ptr_eq(&call, &self.shared) {
            let media = view.call_media();
            (view.in_voice.is_some() && !call_on_screen, view.call_since.is_some(), call_capsule::face(&view, cx), view.muted || view.server_muted, view.deafened || view.server_deafened, media)
        } else {
            let st = call.lock().expect("ui state");
            let media = st.call_media();
            (true, st.call_since.is_some(), call_capsule::face(&st, cx), st.muted || st.server_muted, st.deafened || st.server_deafened, media)
        };
        let rail_key = rail_cache::key(&rail_cache::Inputs {
            items: &items,
            active: if dms_open { usize::MAX } else { self.active },
            dms_open,
            dms_waiting,
            discovery: (view.discovery_opened.is_some(), discovery::new_count(&hosts)),
            zoom: window.zoom(),
            dragging: cx.has_active_drag(),
        });
        let top_live = view.tour.is_some() || drag_list::busy(rail_order::LIST) || items.iter().any(|i| i.video.is_some() || i.moving || gryt_core::server_ring::ring(i.link, i.starting) != gryt_core::server_ring::Ring::None);
        let me_face = {
            let me = view.members.iter().find(|m| m.id == view.me);
            let picture = view.avatar_url(&view.me).and_then(|url| images::cache().get(&url));
            let moving = me.filter(|_| member_card::hovered(account_menu::TRIGGER)).and_then(|m| member_card::moving_face(&view, m, picture.clone()));
            match moving {
                Some(face) => ui::avatar_frame(40.0).child(face).into_any_element(),
                None => ui::avatar_for(me.map_or("", |m| &m.name), view.worn_of(&view.me), picture, 40.0).flex_none().into_any_element(),
            }
        };
        let rail = server_rail(
            &items,
            if dms_open { usize::MAX } else { self.active },
            dms_open,
            dms_waiting,
            rail_call,
            rail_live,
            rail_face,
            rail_muted,
            rail_deafened,
            rail_media,
            me_face,
            discovery_button,
            rail_key,
            top_live,
            cx,
        );

        let (rail, side_rail) = if t::cupertino() && !view.tiny() { (None, Some(rail)) } else { (Some(rail), None) };
        let (in_conversation, last_seen, read_at) = &mut self.marker;
        let mut marker = view.new_marker.clone();
        if *in_conversation != view.open {
            *in_conversation = view.open.clone();
            *last_seen = None;
            marker = None;
            chat_motion::stop_glide();
        }
        if view.appended > self.scrolled_at {
            let landed = view.appended - self.scrolled_at;
            self.scrolled_at = view.appended;
            let mine = view.messages.last().is_some_and(|m| m.sender_id.as_deref() == Some(view.me.as_str()));
            let near = at_bottom(&self.messages) || chat_motion::gliding();
            let at_end = near || mine;
            if mine && !near {
                self.messages.scroll_to_end();
            } else if at_end {
                chat_motion::start_glide(&self.messages);
            } else {
                self.new_below += landed;
            }
            if (!at_end || !window.is_window_active()) && view.present.is_none() && marker.is_none() {
                marker = last_seen.clone();
                *read_at = None;
            }
        }
        chat_motion::glide(&self.messages);
        *last_seen = view.messages.last().map(|m| m.message_id.clone());
        if marker.is_some() && window.is_window_active() && at_bottom(&self.messages) {
            let now = now_ms();
            match *read_at {
                None => {
                    *read_at = Some(now);
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(gryt_core::chat_view::NEW_LINE_READ_MS as u64 + 50)).await;
                        wake();
                    })
                    .detach();
                }
                Some(at) if now - at >= gryt_core::chat_view::NEW_LINE_READ_MS => {
                    marker = None;
                    *read_at = None;
                }
                Some(_) => {}
            }
        }
        if marker != view.new_marker {
            self.shared.lock().expect("ui state").new_marker = marker;
            wake();
        }
        if at_bottom(&self.messages) || chat_motion::gliding() {
            self.new_below = 0;
        }
        if view.present.is_some() && view.pending_jump.is_none() && self.centre_on.is_none() && near_newer(&self.messages) {
            self.load_newer();
        }
        let top = self.messages.logical_scroll_top();
        let wheeled = self.older_wheel.replace(false);
        let scrolled = self.older_top.replace(top).is_some_and(|was| wheeled || was != top);
        if scrolled && !view.loading_older && !view.exhausted && view.pending_jump.is_none() && self.centre_on.is_none() && near_older(&self.messages) {
            self.load_older();
        }

        if call_request::waiting() && view.panel == Panel::Messages {
            let asked = view.dm_open.as_deref().and_then(|id| dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id && !c.is_group()));
            if let Some(c) = asked.filter(|c| c.other.as_ref().is_some_and(|o| call_request::take(&view.host, &o.server_user_id))) {
                self.start_call(&c.conversation_id);
                wake();
            }
        }
        let dm_call = view.dm_open.as_deref().filter(|id| view.panel == Panel::Messages && view.in_voice.as_deref() == Some(*id));
        // The call, the chat and the info panel don't fit side by side, so the panel steps aside.
        {
            let mut st = self.shared.lock().expect("ui state");
            match (dm_call.is_some(), st.info_before_call) {
                (true, None) => {
                    st.info_before_call = Some(st.dm_info_shut);
                    st.dm_info_shut = true;
                    window.request_animation_frame();
                }
                (false, Some(shut)) => {
                    st.dm_info_shut = shut;
                    st.info_before_call = None;
                    window.request_animation_frame();
                }
                _ => {}
            }
            if st.restore_hidden_for_chat() | st.drop_grip_if_too_narrow() {
                window.request_animation_frame();
            }
            let instead = st.instead_of_silence();
            drop(st);
            if let Some(id) = instead {
                self.open_channel(&id);
                window.request_animation_frame();
            }
        }
        if view.voice_fullscreen {
            let size = window.viewport_size();
            let (w, h) = (f32::from(size.width), f32::from(size.height));
            match voice_view::panel(&view, dm_call.or(view.server_call()).or(view.open.as_deref()), w, h, 0.0, cx) {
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
                None => self.set_voice_fullscreen(false, window, cx),
            }
        }
        let voice_open = dm_call.filter(|_| view.voice_stop != gryt_core::voice_grip::Stop::Hidden).or_else(|| view.server_call());
        let room = view.voice_room();
        let voice_full = view.voice_full();
        let width = match view.voice_stop {
            gryt_core::voice_grip::Stop::At(px) if view.grip_target.is_some() => gryt_core::voice_grip::held_width(px, room),
            // The column took back the row's gap, and at Full the panel's gutter stands in for it.
            _ if voice_full => gryt_core::voice_grip::full_width(room),
            stop => gryt_core::voice_grip::shown_width(stop, view.grip_room()).min(room),
        } as f32;
        let motion = panel_motion::voice(voice_open, width, view.grip_target.is_some());
        let voice_drawn = motion.as_ref().map_or(0.0, |m| m.1);
        {
            let st = self.shared.lock().expect("ui state");
            // A release outside the window never reaches it; the drag ending is the release.
            if st.grip_from.is_some() && st.grip_target.is_some() && !cx.has_active_drag() {
                drop(st);
                self.grip_released();
            }
        }
        // Preset 1's width is the panel's floor: narrower, it keeps that layout and goes behind the chat.
        let voice_min = ((gryt_core::voice_grip::PRESET_1 + 16) as f32).min(room as f32);
        let voice_panel = motion
            .and_then(|(id, width, full, sliding)| voice_view::panel(&view, Some(&id), (if sliding { full } else { width }).max(voice_min), voice_view::panel_height(), voice_view::GUTTER_WIDTH, cx).map(voice_view::measured));
        {
            let shown = voice_panel.is_some();
            let (rest_width, rest_full) = view.members_side(room);
            let mode = gryt_core::narrow_layout::member_list_mode(
                view.window_width(),
                if shown { rest_width } else { 0 },
                shown && rest_full,
                if view.thread.is_some() { gryt_core::narrow_layout::THREAD_PANEL_WIDTH } else { 0 },
                view.left_fold.inline(),
            );
            // A thread is what you came to read, so the member list steps aside even when it would fit.
            let room = mode != gryt_core::narrow_layout::MemberListMode::None && view.thread.is_none();
            let faces = mode == gryt_core::narrow_layout::MemberListMode::Avatars;
            let mut st = self.shared.lock().expect("ui state");
            let changed = st.member_faces != faces;
            st.member_faces = faces;
            if st.right_fold.set_room(room, now_ms()) || changed {
                window.request_animation_frame();
            }
            let list_w = if view.panel == Panel::Messages { dm_space::WIDTH } else { SIDEBAR_WIDTH };
            let chat_with_list = view.window_width() as f32 - (voice_view::MIDDLE_LEFT - SIDEBAR_WIDTH + list_w) - 16.0;
            if st.left_fold.set_room(gryt_core::narrow_layout::side_panel_fits(chat_with_list), now_ms()) {
                window.request_animation_frame();
            }
            if st.tour.is_some() && !st.left_fold.open() {
                st.left_fold.show(now_ms());
            }
            if dm_info::fits(&st) {
                st.dm_info_drawer.shut(now_ms());
            }
            // The sheet is the phone-sized window's call; a wider one has its own place for it.
            if st.voice_sheet && !st.tiny() {
                st.voice_sheet = false;
                window.request_animation_frame();
            }
        }
        // The grip is deferred, so it would paint over any open menu or dialog.
        let grip = (voice_panel.is_some() && !ui::stack_open() && !view.too_narrow_for_both()).then(|| voice_grip::handle(&view, cx));
        let (panel, panel_open) = panels::held(self, &view, cx);
        // In a phone-sized window the chat is a page over the list.
        let in_messages = view.panel == Panel::Messages;
        let page_name = if in_messages { "tiny-chat" } else { "tiny-channel" };
        let page = if view.tiny() { pages::slide(page_name, !view.phone_list()) } else { 1.0 };
        let list = |cx: &mut Context<Client>| phone_size::tabs(&view, self, dms_waiting, None, cx);
        phone_size::note(view.tiny());
        if page >= 1.0 && !view.phone_list() || !view.tiny() {
            phone_size::rest_tabs(&view);
        }
        let nothing_open = if in_messages { view.dm_open.is_none() } else { view.open.is_none() };
        if let Some(id) = if in_messages { &view.dm_open } else { &view.open } && special.is_none() && !(view.tiny() && view.phone_list()) && away::focused() {
            inbox::reading(&view.host, id);
        }
        let chat = if view.tiny() && (nothing_open || page <= 0.0) {
            list(cx)
        } else if view.panel == Panel::Messages && view.dm_open.is_none() {
            dm_space::no_chats(cx)
        } else if view.panel == Panel::Messages && view.mls.is_none() {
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
                .child(gryt_core::mls_notice::notice(Some("no_mls"), &Default::default(), "", false, false).unwrap_or_default())
                .into_any_element()
        } else {
            chat::pane(
                &view,
                &self.composer.clone(),
                &self.topic_title.clone(),
                &self.topic_body.clone(),
                &readme::Fields { title: self.readme_title.clone(), body: self.readme_body.clone(), actions: self.actions.clone(), draft: self.draft_info(&view, cx) },
                self.messages.clone(),
                self.new_below,
                self.far_from_bottom(),
                window,
                cx,
            )
        };
        let (chat, over) = if view.tiny() && !nothing_open { phone_pages::over_chat(self, &view, chat, cx) } else { (chat, false) };
        let chat = if view.tiny() && page > 0.0 && !nothing_open && !over { pages::pulled(page_name, chat, |c, _, _| c.phone_back(), cx) } else { chat };
        let chat = if page > 0.0 && page < 1.0 && !nothing_open { pages::over(page, list, |_| chat, cx) } else { chat };
        #[cfg(target_os = "linux")]
        let keyring_banner = secret_service::strip(cx);
        #[cfg(not(target_os = "linux"))]
        let keyring_banner: Option<gpui::AnyElement> = None;
        let no_servers = self.servers.is_empty();
        let mut drawers: Vec<gpui::AnyElement> = Vec::new();
        // Folded, the rail leaves the row with the list and comes back in the drawer.
        let row_share = if folds { view.left_fold.row_share(now_ms()) } else { 1.0 };
        let (rail, side_rail, mut drawer_rail) = if row_share > 0.0 { (rail, side_rail, None) } else { (None, None, rail.or(side_rail)) };
        let rail = rail.map(|r| side_fold::shrink(voice_view::RAIL, row_share, 16.0, r));
        // The Mac's window buttons sit on the Cupertino sidebar, so without it the content starts below them.
        let lights = if titlebar::flush() && cfg!(target_os = "macos") { 24.0 * (1.0 - row_share) } else { 0.0 };
        let bannered = theme_card::previewing() || service_banner::shown(&view).is_some() || keyring_banner.is_some();
        let top = if bannered { service_banner::HEIGHT } else { titlebar::inset() + lights };
        let app = div()
            .key_context("Gryt")
            .track_focus(&text_select::focus_handle(cx))
            .on_action(|_: &composer::Complete, window, cx| composer::tab(true, window, cx))
            .on_action(|_: &composer::FocusPrev, window, cx| composer::tab(false, window, cx))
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
            // The voice panel occludes, so a release over it reaches the root as one outside it.
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip_released();
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|_, _: &composer::Copy, _, cx| {
                if let Some(text) = text_select::copied() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }))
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
                this.press_mic();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleDeafen, _, cx| {
                this.press_headset();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if this.shared.lock().expect("ui state").panel == Panel::Messages {
                    this.open_search_window(window, cx);
                } else {
                    this.open_panel(Panel::Search);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SearchEverything, window, cx| {
                this.open_search_window(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLogs, window, cx| log_console::toggle(this, window, cx)))
            .relative()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .when(!view.tiny(), |d| d.gap_4().p_4())
            .when(titlebar::inset() > 0.0, |d| d.pt(px(if view.tiny() { 0.0 } else { 16.0 } + titlebar::inset())))
            .when(lights > 0.0, |d| d.pt(px(16.0 + lights)))
            .when(bannered, |d| d.pt(px(if view.tiny() { 0.0 } else { 16.0 } + service_banner::HEIGHT)))
            .overflow_hidden()
            .bg(rgb(t::BG))
            .children(ui::picture_layer())
            .font(t::font())
            .line_height(gpui::relative(1.5))
            .text_color(rgb(t::TEXT))
            .children(theme_card::bar(cx).or_else(|| service_banner::strip(&view, cx)).or(keyring_banner))
            .when(!view.tiny(), |d| d.children(rail))
            .when(!view.tiny(), |d| d.children(rail_hover::overlay(&self.servers, view.rail_menu.is_some() || cx.has_active_drag(), view.card.is_some(), window)))
            .children(match special {
                Some(pane) => side_rail.map(|r| apple_sidebar(r, None, 1.0)).into_iter().chain([pane]).collect(),
                None => { let row: Vec<gpui::AnyElement> = (!view.tiny()).then(|| {
                        let (list, width) = if view.panel == Panel::Messages {
                            (dm_space::column(&view, cx), dm_space::WIDTH)
                        } else {
                            (sidebar(&view, self.channels.clone(), cx).into_any_element(), SIDEBAR_WIDTH)
                        };
                        if row_share <= 0.0 {
                            drawers.push(side_fold::left_drawer(&view, top, width, drawer_rail.take(), list, cx));
                            return None;
                        }
                        Some(match side_rail {
                            Some(r) => apple_sidebar(r, Some((list, width)), row_share),
                            None => side_fold::shrink(width, row_share, 16.0, list),
                        })
                    })
                .flatten()
                .into_iter()
                .chain([{
                    let voice_panel = voice_panel.filter(|_| !view.tiny());
                    // Dragged past Wide the chat keeps its width and fades out behind the panel, gone by the time half of it is covered.
                    let floor = gryt_core::voice_grip::CHAT_FADES_UNDER as f32;
                    let (chat_left, covered) = if voice_panel.is_some() {
                        let left = voice_drawn.min((room as f32 - floor).max(0.0));
                        (left, ((voice_drawn - left) / (floor * 0.5)).clamp(0.0, 1.0))
                    } else {
                        (0.0, 0.0)
                    };
                    let editing_page = view.readme.edit.is_some();
                    let droppable = editing_page || !view.open.as_deref().is_some_and(|id| view.book(id).is_some());
                    let chat_slot = div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, window, cx| {
                            let paths = paths.paths().to_vec();
                            if editing_page {
                                this.readme_body.update(cx, |b, cx| b.stage(paths, cx));
                                this.page_files(window, cx);
                            } else if droppable {
                                this.composer.update(cx, |c, cx| c.stage(paths, cx));
                            }
                        }))
                        .child(chat_cache::wrap(&view, chat.into_any_element(), cx))
                        .child(probe::probe("thread-slot"))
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
                                .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| if droppable { s.opacity(1.0) } else { s })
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
                                        .child(tr("Drop files here")),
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
                        ));
                    let chat_opacity = 1.0 - covered;
                    let chat_layer = div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(16.0))
                        .left(px(chat_left))
                        .flex()
                        .opacity(chat_opacity)
                        .child(ui::scaled(1.0 - 0.06 * covered, mini_motion::wrap(view.tiny(), chat_slot, window)))
                    .into_any_element();
                    let behind = voice_panel.is_some() && voice_drawn < voice_min;
                    let hidden = if behind { ((voice_min - voice_drawn) / voice_min.max(1.0)).clamp(0.0, 1.0) } else { 0.0 };
                    let voice_panel = voice_panel.map(|p| {
                        div()
                            .flex_none()
                            .h_full()
                            .w(px(voice_drawn))
                            .when(!behind, |d| d.overflow_hidden().occlude())
                            .opacity(1.0 - hidden)
                            .child(ui::scaled(1.0 - 0.06 * hidden, p))
                            .into_any_element()
                    });
                    let grip = grip.filter(|_| !view.tiny());
                    let strip = voice_panel
                        .as_ref()
                        .filter(|_| !ui::over_picture())
                        .and_then(|_| voice_grip::gap_strip(voice_grip::Column { voice_drawn, voice_min, chat_left, covered, chat_opacity }))
                        .map(voice_grip::gap_strip_element);
                    // Paint order is the stacking order: whichever is being covered goes first, and the gap strip sits on it.
                    let column = div().relative().flex().flex_1().min_w(px(0.0))
                        // The voice panel's gutter is the row's gap, so the column takes that gap back and the chat stops short of it.
                        .mr(px(-16.0));
                    if behind {
                        column.children(voice_panel).children(strip).children(grip).child(chat_layer).into_any_element()
                    } else {
                        column.child(chat_layer).children(strip).children(voice_panel).children(grip).into_any_element()
                    }
                }])
                .chain((!view.tiny()).then(|| {
                    let (pane, drawer) = members_pane_or_panel(&view, panel, panel_open, &self.members_scroll, window.zoom(), cx);
                    drawers.extend(drawer);
                    pane
                }))
                .collect();
                with_banners(&view, row, cx) }
            })
            .children(side_fold::scrim(&view, top, cx))
            .children(drawers)
            .children(chat::picker_overlay(&view, &self.emoji_search, &self.emoji_scroll, cx))
            .children(self.any_card(&view, window.scale_factor(), cx).filter(|_| !view.tiny()).map(|card| {
                let card = div().on_mouse_down_out(cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    let on_row = st.card.as_deref().is_some_and(|id| [format!("member-row:{id}"), format!("friend-row:{id}")].iter().chain(st.card_from.as_ref()).any(|k| probe::bounds(k).is_some_and(|b| b.contains(&e.position))));
                    if st.picking_for.is_none() && !on_row && st.card.take().is_some() {
                        cx.notify();
                    }
                })).child(card);
                let beside_friend = view.card.as_deref().and_then(|id| probe::drawn_since(&format!("friend-row:{id}"), now_ms() - 250));
                let beside_avatar = view.card_from.as_deref().and_then(|key| probe::drawn_since(key, now_ms() - 250));
                match view.card.as_deref().and_then(|id| probe::bounds(&format!("member-row:{id}"))) {
                    _ if beside_avatar.is_some() => {
                        let face = beside_avatar.expect("checked");
                        gpui::anchored()
                            .position(gpui::point(face.origin.x + face.size.width + px(8.0), face.origin.y))
                            .anchor(gpui::Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.0))
                            .child(card)
                            .into_any_element()
                    }
                    _ if beside_friend.is_some() => {
                        let row = beside_friend.expect("checked");
                        gpui::anchored()
                            .position(gpui::point(row.origin.x + row.size.width + px(12.0), row.origin.y))
                            .anchor(gpui::Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.0))
                            .child(card)
                            .into_any_element()
                    }
                    Some(row) => gpui::anchored()
                        .position(gpui::point(row.origin.x - px(8.0), row.origin.y))
                        .anchor(gpui::Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.0))
                        .child(card)
                        .into_any_element(),
                    None => div().absolute().top(px(72.0)).right(px(SIDEBAR_WIDTH + 24.0)).child(card).into_any_element(),
                }
            }))
            .children(phone_size::drawer(&view, &items, if dms_open { usize::MAX } else { self.active }, |cx| members_pane(&view, &self.members_scroll, cx).into_any_element(), cx))
            .children(mobile_sheet::button(&view, cx))
            .children(mobile_sheet::voice_sheet(&view, f32::from(window.viewport_size().height), cx))
            .children(call_capsule::card(&view, cx))
            .children(shared_browser::request(&view, cx))
            .children(stack! {
                "device_switch_dialog" => pop("device_switch_dialog", &view, |view| device_switch::dialog(&view, cx)),
                "browser_dialog" => pop("browser_dialog", &view, |v| shared_browser::dialog(v, cx)),
                "browser_warning" => pop("browser_warning", &view, |v| shared_browser::warning(v, cx)),
                "sidebar_menu_menu" => pop("sidebar_menu_menu", &view, |view| sidebar_menu::menu(&view, cx)),
                "server_menu_menu" => pop("server_menu_menu", &view, |view| server_menu::menu(&view, cx)),
                "plus_menu" => pop("plus_menu", &view, |view| plus_menu::menu(&view, cx)),
                "account_menu_menu" => pop("account_menu_menu", &view, |view| account_menu::menu(&view, cx)),
                "accounts_more" => pop("accounts_more", &view, |_| accounts_menu::more_menu(cx)),
                "accounts_dialog" => pop("accounts_dialog", &view, |_| accounts_menu::dialog(cx)),
                "accounts_switching" => accounts_menu::switching(),
                "rail_menu_menu" => {
                let target = view
                    .rail_menu
                    .as_ref()
                    .and_then(|o| self.servers.iter().find(|s| s.host == o.host))
                    .map(|s| rail_menu::Target::of(&s.shared.lock().expect("ui state")))
                    .unwrap_or_default();
                let hosts: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
                pop("rail_menu_menu", &view, |view| rail_menu::menu(&view, &target, &hosts, cx))
            },
                "list_menu_menu" => pop("list_menu_menu", &view, |view| list_menu::menu(&view, cx)),
                "dm_menu" => pop("dm_menu", &view, |view| dm_menu::menu(&view, cx)),
                "friend_menu_menu" => pop("friend_menu_menu", &view, |view| friend_menu::menu(&view, cx)),
                "user_menu_menu" => pop("user_menu_menu", &view, |view| user_menu::menu(&view, cx)),
                "chat_context_menu" => pop("chat_context_menu", &view, |view| chat::context_menu(&view, &self.emoji_search, &self.emoji_scroll, cx)),
                "channel_sheet" => pop("channel_sheet", &view, |view| channel_sheet::dialog(&view, cx)),
                "member_card_sheet" => pop("member_card_sheet", &view, |view| self.card_sheet(&view, window.scale_factor(), cx)),
                "emoji_sheet" => pop("emoji_sheet", &view, |view| chat::picker_sheet(&view, &self.emoji_search, &self.emoji_scroll, cx)),
                "pins_sheet" => pop("pins_sheet", &view, |view| panels::pins_sheet(&view, cx)),
                "doctor_dialog" => pop("doctor_dialog", &view, |view| doctor::dialog(&view, &self.doctor, cx)),
                "sidebar_edit_new_folder" => pop("sidebar_edit_new_folder", &view, |view| sidebar_edit::new_folder(&view, &self.folder_name, cx)),
                "sidebar_edit_edit" => pop("sidebar_edit_edit", &view, |view| sidebar_edit::edit(
                &view,
                &sidebar_edit::EditFields {
                    name: &self.edit_name,
                    description: &self.edit_desc,
                    label: &self.edit_label,
                    height: &self.edit_height,
                    tags: &self.edit_tag,
                    icon: &self.edit_icon_search,
                },
                cx,
            )),
                "create_channel_dialog" => pop("create_channel_dialog", &view, |view| create_channel::dialog(
                &view,
                &self.create_name,
                &self.create_desc,
                &self.create_tag,
                cx,
            )),
                "embeds_dismiss_dialog" => pop("embeds_dismiss_dialog", &view, |view| embeds::dismiss_dialog(&view, cx)),
                "mass_mention_confirm" => pop("mass_mention_confirm", &view, |view| composer::mass_confirm(&view, cx)),
                "poll_dialog_dialog" => pop("poll_dialog_dialog", &view, |view| poll_dialog::dialog(
                &view,
                &self.poll_question,
                &self.poll_options,
                cx,
            )),
                "search_window" => pop("search_window", &view, |view| search_window::dialog(self, view, cx)),
                "new_message_dialog" => pop("new_message_dialog", &view, |view| new_message::dialog(&view, &self.servers, &self.shared, &self.nm_find, cx)),
                "server_settings_dialog" => if view.tiny() {
                OVERLAYS.lock().unwrap().get_or_insert_default().remove("server_settings_dialog");
                server_settings::phone_page(self, &view, &self.emoji_fields(), &self.overview_fields, &self.settings_scroll, cx)
            } else { pop("server_settings_dialog", &view, |view| server_settings::dialog(self, &view, &self.emoji_fields(), &self.overview_fields, &self.settings_scroll, cx)) },
                "emote_import_dialog" => pop("emote_import_dialog", &view, |view| emote_import::dialog(&view, &self.import_url, &self.import_filter, &self.import_names, cx)),
                "overview_clear_icon" => pop("overview_clear_icon", &view, |view| server_overview::clear_icon_confirm(&view, cx)),
                "details_discard" => pop("details_discard", &view, |view| server_details::discard_confirm(&view, cx)),
                "storage_free_dialog" => pop("storage_free_dialog", &view, |view| storage_tab::free_dialog(&view, cx)),
                "discord_link_dialog" => pop("discord_link_dialog", &view, |view| discord_link::dialog(&view, cx)),
                "plan_why_dialog" => pop("plan_why_dialog", &view, |view| plan_mode::why(&view, cx)),
                "storage_files_confirm" => pop("storage_files_confirm", &view, |view| storage_files::confirm(&view, cx)),
                "group_dialog_dialog" => pop("group_dialog_dialog", &view, |view| group_dialog::dialog(&view, &self.group_name_field, cx)),
                "group_dm_plaintext" => pop("group_dm_plaintext", &view, |view| group_dm::prompt(&view, cx)),
                "group_dm_leave" => pop("group_dm_leave", &view, |view| group_dm::leave_prompt(&view, cx)),
                "friend_button_request_dialog" => pop("friend_button_request_dialog", &view, |view| friend_button::request_dialog(&view, cx)),
                "friend_button_confirm" => pop("friend_button_confirm", &view, |view| friend_button::confirm(&view, cx)),
                "user_replace_dialog" => pop("user_replace_dialog", &view, |view| user_replace::dialog(&view, &self.overview_fields, cx)),
                "user_replace_confirm" => pop("user_replace_confirm", &view, |view| user_replace::confirm(&view, cx)),
                "reports_confirms" => pop("reports_confirms", &view, |view| reports::confirms(&view, cx)),
                "rail_menu_merge_confirm" => pop("rail_menu_merge_confirm", &view, |view| rail_menu::merge_confirm(&view, cx)),
                "clear_history_confirm" => pop("clear_history_confirm", &view, |view| chat::clear_history_confirm(&view, cx)),
                "readme_delete_confirm" => pop("readme_delete_confirm", &view, |view| readme::delete_confirm(&view, cx)),
                "delete_confirm" => pop("delete_confirm", &view, |view| chat::delete_confirm(&view, cx)),
                "confirm_dialog_notice_layer" => confirm_dialog::notice_layer(cx),
                "confirm_dialog_link_layer" => confirm_dialog::link_layer(cx),
                "compare_codes_dialog" => compare_codes::dialog(&view, cx),
                "report_user_dialog" => {
                let blocked = match view.report_host.as_deref() {
                    Some(h) => self.report_server(Some(h)).0.lock().expect("ui state").blocked.clone(),
                    None => view.blocked.clone(),
                };
                pop("report_user_dialog", &view, |view| report_user::dialog(&view, &blocked, &self.report_reason.clone(), cx))
            },
                "call_devices_menu" => pop("call_devices_menu", &view, |view| call_devices::menu(&view, self, cx)),
                "server_confirm_folder_move" => pop("server_confirm_folder_move", &view, |view| server_confirm::folder_move(&view, cx)),
                "server_confirm_dialog" => pop("server_confirm_dialog", &view, |view| server_confirm::dialog(
                &view,
                server_confirm::Fields { kick_reason: &self.kick_reason.clone(), ban_reason: &self.ban_reason.clone(), ban_phrase: &self.ban_phrase.clone() },
                cx,
            )),
                "bug_report_dialog" => pop("bug_report_dialog", &view, |view| bug_report::dialog(&view, &self.bug_message.clone(), cx)),
                "server_plugins_modal" => pop("server_plugins_modal", &view, |view| server_plugins::modal(&view, cx)),
                "discord_import_dialog" => pop("discord_import_dialog", &view, |view| discord_import::dialog(&view, &self.discord_query.clone(), cx)),
                "discord_import_receipt" => pop("discord_import_receipt", &view, |view| discord_import::receipt(&view, cx)),
                "media_player_fullscreen" => {
                #[cfg(any(target_os = "macos", target_os = "linux", windows))]
                let full = media_player::fullscreen(cx);
                #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
                let full: Option<gpui::AnyElement> = None;
                full
            },
                "identity_prompts_claim" => pop("identity_prompts_claim", &view, |view| identity_prompts::claim(&view, cx)),
                "identity_prompts_save_words" => pop("identity_prompts_save_words", &view, |view| identity_prompts::save_words(&view, cx)),
                "pairing_sign_in" => pop("pairing_sign_in", &view, |view| pairing::sign_in(&view, &self.pairing_words.clone(), cx)),
                "pairing_warning" => pop("pairing_warning", &view, |view| pairing::warning(&view, cx)),
                "pairing_new_key" => pop("pairing_new_key", &view, |view| pairing::new_key(&view, cx)),
                "approve_not_me" => pop("approve_not_me", &view, |view| pairing::not_me(&view, cx)),
                "approve_denied" => pop("approve_denied", &view, |view| pairing::denied(&view, cx)),
                "user_settings_dialog" => if view.tiny() {
                OVERLAYS.lock().unwrap().get_or_insert_default().remove("user_settings_dialog");
                user_settings::phone_page(&view, self, cx)
            } else {
                let h = f32::from(window.viewport_size().height) - titlebar::height();
                pop("user_settings_dialog", &view, |view| user_settings::dialog(&view, self, &self.settings_search.clone(), h, cx))
            },
                "card_page_dialog" => {
                let h = f32::from(window.viewport_size().height) - titlebar::height();
                pop("card_page_dialog", &view, |_view| card_page::dialog(self, h, cx))
            },
                "dm_theme_custom" => {
                let h = f32::from(window.viewport_size().height) - titlebar::height();
                pop("dm_theme_custom", &view, |_view| dm_theme_custom::dialog(h, cx))
            },
                "owl_designer_dialog" => pop("owl_designer_dialog", &view, |_view| owl_designer::dialog(self, cx)),
                "user_settings_identity_confirm" => pop("user_settings_identity_confirm", &view, |view| user_settings::identity_confirm(&view, cx)),
                "user_settings_own_device_confirm" => user_settings::own_device_confirm(self, cx),
                "user_settings_unused_devices_confirm" => user_settings::unused_devices_confirm(self, cx),
                "user_settings_linked_device_confirm" => user_settings::linked_device_confirm(self, cx),
                "passkeys_confirm" => passkeys::confirm(self, cx),
                "my_servers_delete_dialog" => my_servers::delete_dialog(self, cx),
                "updates_page_switch_dialog" => {
                #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                let d = updates_page::switch_dialog(cx);
                #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
                let d: Option<gpui::AnyElement> = None;
                d
            },
                "profile_remove_confirm" => profile::remove_confirm(self, cx),
                "profile_discard" => profile::discard_confirm(self, cx),
                "theme_library_delete_dialog" => pop("theme_library_delete_dialog", &view, |_view| theme_library::delete_dialog(cx)),
                "language_add_dialog" => {
                language_add::ready(self, window, cx);
                pop("language_add_dialog", &view, |_view| language_add::dialog(self, cx))
            },
                "theme_import_dialog" => pop("theme_import_dialog", &view, |_view| theme_import::dialog(self, cx)),
                "server_theme_prompt" => pop("server_theme_prompt", &view, |view| server_theme_ui::prompt(view, cx)),
                "server_theme_chooser" => pop("server_theme_chooser", &view, |_view| server_theme_ui::chooser(cx)),
                "ptt_modal_dialog" => pop("ptt_modal_dialog", &view, |_view| ptt_modal::dialog(self, cx)),
                "share_ui_dialog" => pop("share_ui_dialog", &view, |shown| share_ui::dialog(cx, !Arc::ptr_eq(shown, &view))),
                "share_ui_audio_dialog" => share_ui::audio_dialog(cx),
                "theme_editor_panel" => theme_editor::panel(self, window, cx),
                "whats_new_dialog" => pop("whats_new_dialog", &view, |view| whats_new::dialog(&view, cx)),
                "invite_accept_dialog" => pop("invite_accept_dialog", &view, |view| invite_accept::dialog(&view, &self.invite_code.clone(), &self.invite_note.clone(), cx)),
                "invite_accept_leave" => pop("invite_accept_leave", &view, |view| invite_accept::leave(&view, cx)),
                "add_server_dialog" => pop("add_server_dialog", &view, |view| add_server::dialog(&view, self, cx)),
                "picture_crop_dialog" => pop("picture_crop_dialog", &view, |_| picture_crop::dialog(self, window, cx)),
                "terms_prompt" => pop("terms_prompt", &view, |view| terms::prompt(&view, cx)),
                "first_run_welcome" => pop("first_run_welcome", &view, |view| (no_servers && view.discovery_opened.is_none()).then(|| first_run::welcome(&view, cx)).flatten()),
                "linking_link" => pop("linking_link", &view, |view| linking::link(&view, cx)),
                "linking_approve" => pop("linking_approve", &view, |view| linking::approve(&view, &self.approve_code.clone(), cx)),
                "linking_still" => pop("linking_still", &view, |view| linking::still_linking(&view, cx)),
            })
            .children(lightbox::render(&view, window, cx))
            .children(debug_overlay::mic(&view, self))
            .children(debug_overlay::video(&view))
            .children(debug_overlay::browser(&view))
            .children(toasts::stack(&view, cx))
            .children(log_console::panel(&self.console_field, window, cx))
            .children(incoming_call::card(&view, cx))
            .children({
                let size = window.viewport_size();
                tour::overlay(&view, (f32::from(size.width), f32::from(size.height) - titlebar::height()), window, cx)
            })
            .children(first_run::splash(&view));
        // An animation that started while building `app` asked for frames after the check above ran.
        if now_ms() < ANIMATE_UNTIL.load(std::sync::atomic::Ordering::Relaxed) {
            window.request_animation_frame();
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
                this.truly_away.input();
            }))
            .capture_any_mouse_down(cx.listener(|this, _: &gpui::MouseDownEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
                this.truly_away.input();
            }))
            .on_scroll(cx.listener(|this, _: &gpui::ScrollEvent, _, _| {
                this.away_flip(away::input());
                this.voice_activity();
                this.truly_away.input();
            }))
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                this.away_flip(away::input());
                this.voice_activity();
                this.truly_away.input();
                if e.keystroke.key == "escape" {
                    let mut st = this.shared.lock().expect("ui state");
                    tour::escape(&mut st);
                    if st.picking_for.take().is_some() || (!st.card_menu && st.card.take().is_some()) {
                        drop(st);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if st.left_fold.open() && !st.left_fold.in_row() && !st.holds_drawer() {
                        st.left_fold.shut(now_ms());
                        drop(st);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
                if display::zoom_key(e) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && theme_card::previewing() {
                    theme_card::revert();
                    cx.stop_propagation();
                    cx.refresh_windows();
                }
            }))
            .capture_action(cx.listener(|this, _: &composer::Submit, _, cx| this.terms_not_now(cx)))
            .capture_action(cx.listener(|this, _: &composer::Cancel, _, cx| {
                if theme_card::previewing() {
                    theme_card::revert();
                    cx.stop_propagation();
                    cx.refresh_windows();
                    return;
                }
                if this.shared.lock().expect("ui state").picking_for.take().is_some() {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if shared_browser::shut_top() {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                this.terms_not_now(cx);
                if voice_view::leave_focus() {
                    cx.notify();
                }
            }))
            .child(titlebar::bar(window))
            .child(app)
            .children(titlebar::overlay(window))
            .child(frame_timing::painted())
            .child(webview::sweep(OVERLAYS.lock().unwrap().as_ref().is_some_and(|o| !o.is_empty())))
            .children(titlebar::resize_edges(window))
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
    voice_exe: Option<String>,
    test_voice: bool,
    join_voice: Option<String>,
    debug_port: Option<u16>,
    link: Option<String>,
    register_protocol: bool,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut out =
        Args { hosts: Vec::new(), secure: false, nickname: String::new(), secret: None, invite: None, activate: false, voice_exe: None, test_voice: false, join_voice: None, debug_port: None, link: None, register_protocol: false };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--focus" => out.activate = true,
            "--voice" => out.voice_exe = Some(it.next().ok_or("--voice wants a path")?),
            "--test-voice" => out.test_voice = true,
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
            gryt_core::handover::AFTER_FLAG => drop(it.next()),
            gryt_core::handover::IMPORT_FLAG => {}
            login_item::AUTO_START_ARG => {}
            "-Embedding" => {}
            "--crashed" => crash::crashed(it.next().ok_or("--crashed wants a message")?),
            // The shell passes a link as "%1", so a quote inside it can add arguments; none after it count.
            link if link.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("gryt:")) => {
                out.link = gryt_core::deep_link::in_args([link]).map(str::to_string);
                break;
            }
            flag if flag.starts_with("--") => return Err(format!("unknown argument {flag}")),
            host => out.hosts.push(host.to_string()),
        }
    }
    if out.link.is_some() && (out.secret.is_some() || out.voice_exe.is_some() || out.debug_port.is_some()) {
        return Err("a gryt:// link can't come with --secret, --voice or --debug-port".into());
    }
    Ok(out)
}

static SFU_LEAVE: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<()>> = std::sync::OnceLock::new();
static SFU_DROPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SFU_NO_UDP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SFU_NO_VIDEO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn away_toast(id: &str, text: &str, until: i64) -> toasts::Toast {
    let mut toast = toasts::line(id, text, toasts::Tone::Plain, now_ms());
    (toast.until, toast.close) = (until, true);
    toast.action = Some((tr("Settings").into(), toasts::Action::VoiceSettings));
    toast
}

static VOICE_AFK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SFU_STILL_HERE: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<()>> = std::sync::OnceLock::new();
static SFU_ALONE_SECONDS: std::sync::Mutex<Option<i64>> = std::sync::Mutex::new(None);

fn close_sfu() {
    if let Some(tx) = SFU_LEAVE.get() {
        let _ = tx.send(());
    }
}

// The helper's DeepFilterNet, on with Gryt's noise suppression and off in eSports. Without its two downloads there's none.
fn denoise_line(rnnoise: bool, esports: bool) -> String {
    noise_model::path().filter(|_| rnnoise && !esports).inspect(|_| noise_model::load()).map_or("denoise 0".into(), |model| format!("denoise 1 {}", model.display()))
}

// A channel's maxBitrate caps the user's own setting, as in @gryt/voice.
fn capped_bitrate(user: i32, cap: Option<i64>) -> i64 {
    cap.filter(|c| *c > 0).map_or(user as i64, |c| c.min(user as i64))
}

fn configure_engine(engine: &voice::Engine) {
    let (rnnoise, esports, output) = user_store_file::switches();
    let stored = effects_line(&gryt_core::voice_effects::sent_values(&user_store_file::audio(), esports));
    println!("voice    {stored}");
    engine.send(&stored);
    engine.send(&denoise_line(rnnoise, esports));
    println!("voice    output {output}");
    OUTPUT_SENT.store(output.to_bits(), std::sync::atomic::Ordering::Relaxed);
    engine.send(&format!("output {output}"));
    engine.send(&format!("bitrate {}", user_store_file::bitrate_kbps() * 1000));
    let (mic, speaker) = user_store_file::devices();
    #[cfg(windows)]
    engine.send(&format!("exclusive {}", crate::prefs::exclusive_mask()));
    engine.send(&format!("mic {mic}"));
    engine.send(&format!("speaker {speaker}"));
}

fn add_fake_members(st: &mut Shared) {
    use gryt_core::fake_participants as fake;
    st.members.retain(|m| !fake::is_participant_id(&m.id));
    let Some(o) = developer::active() else {
        return;
    };
    let row = |id: String, name: &str, presence: &str, level: f32| Row {
        id,
        name: name.to_string(),
        tag: None,
        role: "member".into(),
        presence: presence.into(),
        voice: None,
        level,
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
        let silent = ix < o.muted || (o.deafened && ix + 1 == o.count) || !o.speak;
        let level = if silent { 0.0 } else { (ix % 4) as f32 / 3.0 };
        st.members.push(row(fake::participant_id(ix), fake::participant_name(ix), "in_voice", level));
    }
    for ix in 0..o.members {
        st.members.push(row(fake::member_id(ix), fake::member_name(ix), fake::member_status(ix), 0.0));
    }
}

// Holds a peer the server dropped while the SFU still carries their audio, as the web client does.
fn rehold_roster(st: &mut Shared) {
    let (me, in_voice) = (st.me.clone(), st.in_voice.is_some());
    let senders: std::collections::HashSet<String> = st.voice_senders.values().cloned().collect();
    let live = |c: &serde_json::Value| match c.get("serverUserId").and_then(serde_json::Value::as_str) {
        Some(u) if u == me => in_voice,
        Some(u) => senders.contains(u),
        None => false,
    };
    st.state.rehold(&live);
    developer::add_to_roster(st);
    voice_view::watch_call_cameras(st);
}

// A rejoin finds the server with none of this, as the web client re-sends on voice:room:granted.
fn announce_seat(server: &UnboundedSender<Command>, shared: &Arc<Mutex<Shared>>, stream: &str, joined: Command) {
    let _ = server.send(Command::VoiceStream(stream.to_string()));
    let _ = server.send(joined);
    let (muted, deafened) = {
        let st = shared.lock().expect("ui state");
        (st.muted, st.deafened)
    };
    let _ = server.send(Command::VoiceState { muted, deafened, afk: VOICE_AFK.load(std::sync::atomic::Ordering::Relaxed) });
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    if camera::running() {
        let _ = server.send(Command::CameraState(true));
    }
    if let Some(shares) = share_ui::screen_state() {
        let _ = server.send(shares);
    }
}

// The call's own server comes with its grant: the joiner serves every server.
type Granted = (gryt_core::protocol::VoiceGrant, UnboundedSender<Command>, Command, Arc<Mutex<Shared>>);

fn report_connected(st: &Shared, server: &UnboundedSender<Command>) {
    for stream in gryt_core::voice_seats::unreported(&st.roster, |u| st.voice_senders.values().any(|s| s == u)) {
        let _ = server.send(Command::PeerConnected(stream));
    }
}

fn settle_call_clocks(servers: &[Server], call: &Arc<Mutex<Shared>>, running: bool, now: i64) {
    {
        let mut st = call.lock().expect("ui state");
        match (running, st.call_since) {
            (true, None) => st.call_since = Some(now),
            (false, Some(_)) => st.call_since = None,
            _ => {}
        }
    }
    for server in servers.iter().filter(|s| !Arc::ptr_eq(&s.shared, call)) {
        let mut st = server.shared.lock().expect("ui state");
        if st.in_voice.is_none() {
            st.call_since = None;
        }
    }
}

fn mark_reconnecting(st: &mut Shared) {
    st.voice_epoch += 1;
    st.voice_state = gryt_core::voice_lifecycle::Connection::Reconnecting;
}

static STARTED_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn note_start(st: &Shared) {
    STARTED_EPOCH.store(st.voice_epoch, std::sync::atomic::Ordering::Relaxed);
}

fn takes_route(st: &Shared) -> bool {
    STARTED_EPOCH.load(std::sync::atomic::Ordering::Relaxed) == st.voice_epoch
}

fn settle_answered(st: &mut Shared, epoch: u64) {
    if st.voice_epoch == epoch && gryt_core::voice_lifecycle::peer_connected_settles(st.voice_state) {
        st.voice_state = gryt_core::voice_lifecycle::Connection::Connected;
    }
}

fn spawn_voice_joiner(mut grants: tokio::sync::mpsc::UnboundedReceiver<Granted>, real_voice: bool) {
    let (leave_tx, mut leaves) = tokio::sync::mpsc::unbounded_channel();
    let _ = SFU_LEAVE.set(leave_tx);
    let (here_tx, mut still_here) = tokio::sync::mpsc::unbounded_channel();
    let _ = SFU_STILL_HERE.set(here_tx);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            let mut next = grants.recv().await;
            while let Some((grant, server, joined, shared)) = next.take() {
                while leaves.try_recv().is_ok() {}
                let attempt = tokio::select! {
                    r = gryt_core::sfu::join(&grant) => r,
                    _ = leaves.recv() => {
                        next = grants.recv().await;
                        continue;
                    }
                };
                match attempt {
                    Ok((udp, link)) => {
                        #[cfg(target_os = "linux")]
                        let mut udp = udp;
                        #[cfg(target_os = "linux")]
                        if let Some(url) = udp.ws_url.take() {
                            udp.ws_url = Some(gryt_core::ws_relay::local_url(&url).await.unwrap_or(url));
                        }
                        *SFU_ALONE_SECONDS.lock().expect("alone") = link.alone_seconds;
                        while still_here.try_recv().is_ok() {}
                        let line = udp.start_line(gryt_core::sfu::PERIOD_FRAMES);
                        log_console::voices_offered(&udp.addrs);
                        println!(
                            "engine   session {} to {}",
                            udp.session,
                            udp.addrs.join(", ")
                        );
                        {
                            let mut st = shared.lock().expect("ui state");
                            st.status = format!("voice on {}", udp.addrs.join(", "));
                            note_start(&st);
                        }
                        voice::command(line);
                        let stream = format!("gryt-voice:{}", udp.session);
                        announce_seat(&server, &shared, &stream, joined);
                        let silent = (!real_voice).then(|| {
                            let (udp, shared) = (udp.clone(), shared.clone());
                            let epoch = shared.lock().expect("ui state").voice_epoch;
                            let answered = move || settle_answered(&mut shared.lock().expect("ui state"), epoch);
                            tokio::spawn(async move {
                                if let Err(e) = gryt_core::silent_call::hold(udp, answered).await {
                                    eprintln!("voice    audio address: {e}");
                                }
                            })
                        });
                        let open = SEND_OPEN.load(std::sync::atomic::Ordering::Relaxed);
                        voice::command(format!("sending {}", u8::from(open)));
                        SFU_NO_VIDEO.store(link.video.is_none(), std::sync::atomic::Ordering::Relaxed);
                        let video = link.video.clone().map(|offer| tokio::spawn(video_receive::run(offer)));
                        let mut held = Box::pin(link.keep_alive_answering(
                            |senders| {
                                let mut st = shared.lock().expect("ui state");
                                st.voice_senders = senders;
                                st.senders_seen += 1;
                                rehold_roster(&mut st);
                                report_connected(&st, &server);
                            },
                            video_receive::set_senders,
                            &mut still_here,
                        ));
                        let replaced = loop {
                            tokio::select! {
                                clean = &mut held => {
                                    shared.lock().expect("ui state").status = "voice signalling closed".into();
                                    SFU_DROPPED.fetch_or(!clean, std::sync::atomic::Ordering::Relaxed);
                                    wake();
                                    break false;
                                }
                                _ = leaves.recv() => break false,
                                g = grants.recv() => match g {
                                    // A server socket blip re-grants the same room while the media never dropped.
                                    Some((again, server, joined, _)) if again.room_id == grant.room_id => {
                                        println!("engine   kept session {} through a rejoin", udp.session);
                                        let mut st = shared.lock().expect("ui state");
                                        st.voice_state = gryt_core::voice_lifecycle::Connection::Connected;
                                        st.status = format!("voice on {}", udp.addrs.join(", "));
                                        drop(st);
                                        announce_seat(&server, &shared, &stream, joined);
                                    }
                                    g => {
                                        next = g;
                                        break true;
                                    }
                                },
                            }
                        };
                        // Dropped here: a socket held open while waiting for the next call keeps us in the room until the SFU times out.
                        drop(held);
                        SFU_NO_VIDEO.store(false, std::sync::atomic::Ordering::Relaxed);
                        for task in [video, silent].into_iter().flatten() {
                            task.abort();
                        }
                        let mut st = shared.lock().expect("ui state");
                        st.voice_senders.clear();
                        st.senders_seen += 1;
                        rehold_roster(&mut st);
                        drop(st);
                        if !replaced {
                            next = grants.recv().await;
                        }
                    }
                    Err(e) => {
                        eprintln!("voice    {e}");
                        shared.lock().expect("ui state").status = e.to_string();
                        if matches!(e, gryt_core::sfu::Error::NoUdpOffer) {
                            SFU_NO_UDP.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        SFU_DROPPED.store(true, std::sync::atomic::Ordering::Relaxed);
                        wake();
                        next = grants.recv().await;
                    }
                }
            }
        });
    });
}

fn below_end(list: &ListState) -> f32 {
    f32::from(list.max_offset_for_scrollbar().y) + f32::from(list.scroll_px_offset_for_scrollbar().y)
}

fn at_bottom(list: &ListState) -> bool {
    below_end(list) < gryt_core::chat_view::AT_BOTTOM_PX
}

fn near_older(list: &ListState) -> bool {
    f32::from(list.viewport_bounds().size.height) > 0.0 && -f32::from(list.scroll_px_offset_for_scrollbar().y) < gryt_core::chat_view::OLDER_PX
}

fn near_newer(list: &ListState) -> bool {
    // Unmeasured rows count as no height, so the distance only holds once the last row is laid out.
    let laid_out = list.item_count().checked_sub(1).is_some_and(|last| list.bounds_for_item(last).is_some());
    laid_out && below_end(list) < gryt_core::chat_view::NEWER_PX
}

fn in_panel(at: gpui::Point<gpui::Pixels>) -> bool {
    probe::bounds("thread-panel").is_some_and(|b| b.contains(&at))
}

fn composer_target(st: &Shared, thread: bool) -> Option<(bool, String, Option<String>)> {
    let dm = st.panel == Panel::Messages && st.dm_open.is_some();
    if thread && st.chain.is_some() {
        None
    } else if thread {
        st.thread.as_ref().map(|o| (dm, o.thread.conversation_id.clone(), Some(o.thread.thread_id.clone())))
    } else {
        (if dm { &st.dm_open } else { &st.open }).clone().map(|id| (dm, id, None))
    }
}

fn take_draft(st: &mut Shared, id: &str, thread: Option<&str>, dm: bool, occupied: bool) -> Option<attach_upload::Draft> {
    if occupied {
        return None;
    }
    let index = st.returned_uploads.iter().position(|d| d.conversation_id == id && d.thread_id.as_deref() == thread && d.dm == dm)?;
    Some(st.returned_uploads.remove(index))
}

pub fn send_chat(shared: &Arc<Mutex<Shared>>, commands: &UnboundedSender<Command>, command: Command) {
    send_with_files(shared, commands, command, vec![]);
}

fn send_with_files(shared: &Arc<Mutex<Shared>>, commands: &UnboundedSender<Command>, command: Command, files: Vec<composer::Staged>) {
    let Command::Send { thread_id: None, conversation_id, text, reply_to, .. } = &command else {
        if let Err(tokio::sync::mpsc::error::SendError(Command::Send { conversation_id, thread_id, text, reply_to, .. })) = commands.send(command) {
            attach_upload::restore(shared, attach_upload::Draft { dm: false, conversation_id, thread_id, text, reply_to, files, edit: None }, tr("Disconnected before sending.").into());
        }
        return;
    };
    let nonce = mls_desktop::new_id();
    let mut st = shared.lock().expect("ui state");
    let me = st.me.clone();
    let name = st.members.iter().find(|m| m.id == me).map(|m| m.name.clone());
    let row = serde_json::json!({
        "conversationId": conversation_id, "messageId": format!("pending-{nonce}"), "senderServerUserId": me,
        "senderNickname": name, "text": text, "createdAt": now_ms(), "replyToMessageId": reply_to,
    });
    if let Ok(row) = serde_json::from_value(row) {
        st.revision += 1;
        if st.state.apply_message(row).0 {
            st.appended += 1;
            st.to_present = true;
        }
    }
    if !files.is_empty() {
        st.pending_files.insert(nonce.clone(), files);
    }
    st.sends.add(&nonce, command, now_ms() as f64);
    pump_sends(&mut st, commands);
}

fn pump_sends(st: &mut Shared, commands: &UnboundedSender<Command>) {
    for step in st.sends.due(now_ms() as f64) {
        match step {
            gryt_core::send_queue::Step::Send(nonce, send) => {
                let _ = commands.send(Command::Nonced { nonce, send: Box::new(send) });
            }
            gryt_core::send_queue::Step::Fail(nonce, send) => give_back(st, nonce, send),
        }
    }
    mark_sends(st);
}

fn send_echoed(st: &mut Shared, commands: &UnboundedSender<Command>, nonce: &str) {
    st.pending_files.remove(nonce);
    st.sends.echoed(nonce);
    st.failed_sends.remove(nonce);
    let id = format!("pending-{nonce}");
    for list in st.state.lists_mut() {
        list.retain(|r| r.message_id != id);
    }
    pump_sends(st, commands);
}

fn drop_failed_send(st: &mut Shared, nonce: &str) {
    st.failed_sends.remove(nonce);
    st.pending_files.remove(nonce);
    let id = format!("pending-{nonce}");
    for list in st.state.lists_mut() {
        list.retain(|r| r.message_id != id);
    }
    st.revision += 1;
    wake();
}

fn give_back(st: &mut Shared, nonce: String, send: Command) {
    if let Command::Send { conversation_id, text, thread_id, reply_to, .. } = send {
        let files = st.pending_files.remove(&nonce).unwrap_or_default();
        st.returned_uploads.push(attach_upload::Draft { dm: false, conversation_id, thread_id, text, reply_to, files, edit: None });
    }
    st.failed_sends.insert(nonce);
}

fn mark_sends(st: &mut Shared) {
    let (sends, failed, mut changed) = (&st.sends, &st.failed_sends, false);
    for list in st.state.lists_mut() {
        for m in list.iter_mut() {
            if let Some(nonce) = m.message_id.strip_prefix("pending-") {
                let (waiting, gone) = (sends.waiting(nonce), failed.contains(nonce));
                changed |= (m.waiting, m.failed) != (waiting, gone);
                (m.waiting, m.failed) = (waiting, gone);
            }
        }
    }
    if changed {
        st.revision += 1;
        wake();
    }
}

fn show_down(st: &mut Shared, gave_up: bool) {
    st.link = if gave_up { gryt_core::server_ring::Link::Down } else { gryt_core::server_ring::Link::Reconnecting };
    if gave_up {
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
        st.reports_error = Some(tr(gryt_core::reports::LOST).to_string());
    }
}

fn voice_failed(st: &mut Shared, channel: &str) {
    fail_call(st, channel);
    sounds::voice(sounds::Voice::Failed);
}

#[derive(Debug, PartialEq)]
enum Rejoin {
    Ask(String),
    Failed,
    Nothing,
}

fn rejoin(st: &mut Shared, auto_voice: Option<&str>, down: bool) -> Rejoin {
    let Some(ch) = st.in_voice.clone().or_else(|| auto_voice.map(str::to_string)) else { return Rejoin::Nothing };
    if !down {
        st.in_voice = Some(ch.clone());
        return Rejoin::Ask(ch);
    }
    if st.voice_state == gryt_core::voice_lifecycle::Connection::Failed {
        return Rejoin::Nothing;
    }
    fail_call(st, &ch);
    Rejoin::Failed
}

fn fail_call(st: &mut Shared, channel: &str) {
    st.in_voice = Some(channel.to_string());
    st.voice_state = gryt_core::voice_lifecycle::Connection::Failed;
    st.voice_deadline = None;
    st.voice_retry_at = None;
    st.status = "voice engine would not start".into();
    toasts::push(st, toasts::voice_down(now_ms(), false));
}

fn spawn_session(
    host: String,
    secure: bool,
    nickname: String,
    invite: Option<String>,
    key: Option<String>,
    shared: Arc<Mutex<Shared>>,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    voice_grants: Option<UnboundedSender<Granted>>,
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
                seed_store::identity_for(&seed, &gryt_core::seed::identity_scope_for(&host, origin.as_deref())).expect("a usable seed")
            }
            Err(e) => {
                shared.lock().expect("ui state").status = e;
                return;
            }
        },
    };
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
        let secure = secure || {
            use gryt_core::server_scheme as ss;
            rt.block_on(ss::pick(&host, || local_store::get_item(ss::KEY), |v| local_store::set_item(ss::KEY, v)))
        };
        shared.lock().expect("ui state").secure = secure;
        rt.block_on(async move {
            let (mls_requests, mut mls_requests_rx) = tokio::sync::mpsc::unbounded_channel();
            let pins_broken = seed.is_some() && mls_desktop::pins_unreadable();
            if pins_broken {
                eprintln!("mls      peer-pins.json doesn't parse, DMs stay off");
                let toast = toasts::line("dm-pins", tr("Your saved DM keys couldn't be read, so DMs are off."), toasts::Tone::Bad, now_ms());
                toasts::push(&mut shared.lock().expect("ui state"), toasts::Toast { until: i64::MAX, close: true, ..toast });
            }
            let mls = seed.filter(|_| !pins_broken).map(|seed| mls_desktop::start(seed, gryt_core::mls_driver::Wire::new(mls_requests), shared.clone(), auto_tx.clone()));
            if let Some((jobs, _)) = &mls {
                shared.lock().expect("ui state").mls = Some(jobs.clone());
                inbox::keep_keys(&host, shared.clone());
                reencrypt_run::watch(shared.clone(), auto_tx.clone());
            }
            let jobs = mls.as_ref().map(|(jobs, _)| jobs.clone());
            let pushes = mls.as_ref().map(|(_, pushes)| pushes.clone());
            let mut app = Connection { shared: shared.clone(), host: host.clone(), secret, seed, nickname, invite };
                gryt_session::connection::run(&host, secure, &mut commands, &mut mls_requests_rx, pushes, &nudge, &mut app, |s, event, at| {
                    if matches!(event, Event::Ready) {
                        contact_store::open(&host, s, seed);
                    }
                    if !let_in::store().comes_in(&host, &event, now_ms()) {
                        wake();
                        return true;
                    }
                    if let Some(jobs) = &jobs {
                        mls_desktop::observe(jobs, s, &event);
                    }
                    let new_friends = matches!(event, Event::Friends(_));
                    let new_requests = matches!(event, Event::Ready | Event::Friends(_) | Event::DirectMessages { .. } | Event::DirectOpened(_) | Event::DirectLeft(_) | Event::MessageRequests(_));
                    let mut st = shared.lock().expect("ui state");
                    wake();
                    if matches!(&event, Event::Ready | Event::InfoUpdated | Event::ServerSettings(_)) {
                        if let Some((id, name, description)) = s.setup_defaults() {
                            if st.setup_seen.as_deref() != Some(id) {
                                st.setup_seen = Some(id.into());
                                st.overview.display_name = name.into();
                                st.overview.description = description.into();
                                st.overview.filled += 1;
                            }
                        }
                    }
                    match event {
                        Event::InfoUpdated => {
                            if let Some(info) = s.info() {
                                st.server_icon = info.icon_url.clone();
                                if st.server_theme != info.theme {
                                    theme_art::server_changed(&st.host);
                                }
                                st.server_theme = info.theme.clone();
                                st.state.apply_info(info);
                                addons::announce(&st.host, &st.plugins);
                            }
                        }
                        Event::Ready => {
                            at.came_up = true;
                            st.sends.restored();
                            pump_sends(&mut st, &auto_tx);
                            avatar_change::joined(&st.host);
                            gryt_core::packs::connected(&st.host);
                            st.grace.reconnected();
                            st.link = gryt_core::server_ring::Link::Up;
                            st.failed = false;
                            // A page asked for before the drop never answers, so let scrolling ask again.
                            (st.loading_older, st.loading_newer) = (false, false);
                            if let Some(info) = s.info() {
                                st.state.apply_ready_info(info, s.sfu_hosts());
                            }
                            guest_claim::joined(&mut st, s);
                            if let Some(ticket) = approve_ask::ticket() {
                                let _ = auto_tx.send(Command::ApproveAsk(ticket));
                            }
                            if std::mem::take(&mut st.awaiting_approval) {
                                let name = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
                                let mut toast = toasts::line(&format!("let-in-{}", st.host), gryt_core::add_server::let_in(&name), toasts::Tone::Good, now_ms());
                                toast.until = now_ms() + 8000;
                                toasts::push(&mut st, toast);
                            }
                            if let Some(info) = s.info() {
                                dm_feeds::store()
                                    .set_name(&st.host.clone(), &info.name);
                                user_store_file::save_server(&st.host, &info.name);
                                let _ = auto_tx.send(Command::ListFriends);
                                let _ = auto_tx.send(Command::ListRead);
                                let _ = auto_tx.send(Command::ListMentions);
                                let _ = auto_tx.send(Command::ListTips);
                                let _ = auto_tx.send(Command::ListBlocks);
                                let _ = auto_tx.send(Command::GetServerSettings);
                                st.server_id = info.server_id.clone();
                                st.server_icon = info.icon_url.clone();
                                st.server_theme = info.theme.clone();
                                st.state.apply_info(info);
                                if st.overview.display_name.is_empty() {
                                    st.overview.display_name = info.name.clone();
                                    st.overview.description = info.description.clone();
                                    st.overview.discoverable = true;
                                    st.overview.spam_filter = true;
                                }
                                if st.plan_mode.is_some() && st.role == "owner" {
                                    cloud_usage::ask_plan_usage(&shared, &st.host);
                                } else {
                                    st.plan_usage = None;
                                }
                                addons::announce(&st.host, &st.plugins);
                            }
                            st.subject = s.subject().to_string();
                            st.me = s.server_user_id().unwrap_or_default();
                            st.mls_capable = s.mls_capable();
                            st.hidden = hidden_dms::load(&st.host, &st.me);
                            st.file_access = s.file_access().clone();
                            remember_file_access(&st.host, st.secure, &st.file_access);
                            st.token = s.access_token().unwrap_or_default().to_string();
                            discord_members::load(&st);
                            // A reconnect leaves the server with no seat for us, so a call we were in asks again, as the web engine does.
                            match rejoin(&mut st, auto_voice.as_deref(), voice::down()) {
                                Rejoin::Ask(ch) => {
                                    let _ = auto_tx.send(Command::JoinVoice(ch));
                                }
                                Rejoin::Failed => sounds::voice(sounds::Voice::Failed),
                                Rejoin::Nothing => {}
                            }
                            let _ = auto_tx.send(Command::ListDirectMessages);
                            st.status = "joined".into();
                        }
                        Event::Topics(list) => st.state.apply_topics(list),
                        Event::ReadmePages { channel_id, messages } => st.state.apply_readme(&channel_id, messages),
                        Event::ReadmeSaved { page_id } => st.state.apply_readme_saved(page_id),
                        Event::ReadmeDraft { event, data } => {
                            st.state.readme.drafts.push((event, data));
                            crate::wake();
                        }
                        Event::TopicCreated => {
                            st.state.apply_topic_created();
                            if let Some(id) = st.open.clone() {
                                let _ = auto_tx.send(Command::FetchTopics { conversation_id: id });
                            }
                        }
                        Event::ForumError(said) => st.state.apply_forum_error(said),
                        Event::ThreadSummary { kind, payload } => {
                            st.state.apply_thread_summary(kind, &payload);
                            st.revision += 1;
                        }
                        Event::ThreadChanged(t) => {
                            if let Some(fetch) = st.state.apply_thread_changed(t) {
                                let _ = auto_tx.send(fetch);
                            }
                        }
                        Event::ThreadHistory(h) => {
                            let entered = h.before.is_none().then(|| h.thread.thread_id.clone());
                            st.state.apply_thread_history(h);
                            if let Some(seen) = entered.and_then(|id| st.state.enter_thread(&id)) {
                                let _ = auto_tx.send(seen);
                            }
                        }
                        Event::ThreadError(said) => st.state.apply_thread_error(said),
                        Event::Scope(state) => {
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
                            st.state.apply_scope(state, want);
                        }
                        Event::Sidebar(items) => {
                            st.state.apply_sidebar(items);
                            if let Some((item, channel_id, folder, until)) = st.follow_after_move.take() {
                                if gryt_core::sidebar::folder_of(&st.sidebar, &item).as_deref() == Some(folder.as_str()) {
                                    let _ = auto_tx.send(Command::FollowFolder { channel_id });
                                } else if now_ms() <= until {
                                    st.follow_after_move = Some((item, channel_id, folder, until));
                                }
                            }
                        }
                        Event::Channels(cs) => {
                            let before = st.open.clone().and_then(|id| Some((st.book(&id)?.clone(), id)));
                            st.state.apply_channels(cs);
                            // The channel list says a page changed; its text is asked for only while it's open.
                            if let Some(id) = st.open.clone().filter(|id| st.book(id).is_some_and(|now| before.as_ref().is_none_or(|(was, at)| at != id || was != now))) {
                                let _ = auto_tx.send(Command::Readme(gryt_core::protocol::events::README_GET, serde_json::json!({ "channelId": id })));
                            }
                            markdown::remember_channels(&st.host, st.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect());
                            let (host, saved) = (st.host.clone(), last_channels::get(&st.host));
                            if let Some(fetches) = st.state.pick_channel(&host, saved.as_deref(), now_ms() as f64, PAGE) {
                                if let Some(id) = st.open.clone() {
                                    last_channels::set(&host, &id);
                                }
                                st.revision += 1;
                                for fetch in fetches {
                                    let _ = auto_tx.send(fetch);
                                }
                            }
                        }
                        Event::DiscordPeople => discord_members::load(&st),
                        Event::ApproveAsked { ask_id, ticket } => approve_ask::asked(shared.clone(), ask_id, ticket),
                        Event::ApproveDenied => st.pairing.denied = true,
                        Event::PluginMessage { plugin_id, topic, data } => addons::deliver(&st.host, plugin_id, topic, data),
                        Event::Members(ms) => {
                            st.state.apply_members(ms);
                            add_fake_members(&mut st);
                            avatar_change::on_members(&st, &auto_tx);
                        }
                        Event::EmojiQueue(q) => {
                            emote_import::on_queue(&mut st, &q.jobs);
                            st.state.apply_emoji_queue(q);
                        }
                        Event::EmojisUpdated => {
                            custom_emoji::cache().refresh(&st.http_base());
                        }
                        Event::PollUpdated(u) => {
                            if st.state.apply_poll_updated(u) {
                                st.revision += 1;
                            }
                        }
                        Event::Pins(ps) => {
                            if let Some(ps) = st.state.apply_pins(ps) {
                                if st.dm_open.as_deref() == Some(ps.conversation_id.as_str()) {
                                    st.dm_message_pins = ps.items;
                                }
                            }
                        }
                        Event::Pinned(ps) => {
                            if st.state.apply_pinned(&ps) {
                                st.revision += 1;
                            }
                            if st.panel == Panel::Pins {
                                if let Some(conversation_id) = st.open.clone() {
                                    let _ =
                                        auto_tx.send(Command::FetchPins { conversation_id });
                                }
                            }
                        }
                        Event::SearchResults(r) => st.state.apply_search_results(r),
                        Event::History(mut ms, of) => {
                            st.revision += 1;
                            for m in &mut ms {
                                group_dm::open(&shared, &st.host, m);
                            }
                            reencrypt_run::history(&st.host, &of);
                            if group_dm::paged(&st.host, &of, ms.len()) {
                                st.state.cache_pages(ms);
                            } else if st.state.apply_history(ms, &of, PAGE as usize) {
                                jump_gone(&mut st);
                            }
                        }
                        Event::Message(mut m) => {
                            st.revision += 1;
                            if let Some(nonce) = m.nonce.clone() {
                                send_echoed(&mut st, &auto_tx, &nonce);
                            }
                            group_dm::open(&shared, &st.host, &mut m);
                            let id = m.conversation_id.clone();
                            let level = crate::notify_prefs::prefs().conversation_level(&st.host, &id, Some(&crate::notify_prefs::placement(&st, &id)));
                            let suppress = crate::notify_prefs::suppress_everyone(&st.host);
                            let viewing = shown_host() == st.host;
                            inbox::message(&st, &m, level, suppress);
                            if let Some(note) = st.state.message_notice(&m, level, suppress, viewing, crate::away::focused()).filter(|_| sounds::first_arrival(&st.host, &m.message_id)) {
                                sounds::message_arrived();
                                os_notify::arrived(os_notify::Note {
                                    title: note.title,
                                    body: note.body,
                                    to: note.in_channel.then(|| (st.host.clone(), m.conversation_id.clone())),
                                    face: m.sender_id.as_deref().and_then(|id| {
                                        let name = m.sender_nickname.as_deref().unwrap_or_default();
                                        gryt_core::owl_avatar::face(st.avatar_url(id), name, st.worn_of(id))
                                    }),
                                });
                            }
                            let (appended, read) = st.state.apply_message_arrival(m, now_ms());
                            group_dm::cap_history(&mut st);
                            if appended {
                                st.appended += 1;
                            }
                            // Sealed and group DMs arrive here, where the Messages panel counts as hidden.
                            if viewing && st.panel == Panel::Messages && st.dm_open.as_deref() == Some(id.as_str()) {
                                st.unread.remove(&id);
                                st.first_unread.remove(&id);
                            }
                            if let Some(read) = read {
                                let _ = auto_tx.send(read);
                            }
                        }
                        Event::LeftServer => st.left = st.leaving.is_some(),
                        Event::Refused(_, refusal)
                            if st.leaving.is_some() && (refusal.plain || refusal.error.as_deref().is_some_and(|e| ["owner_cannot_leave", "leave_failed", "not_registered"].contains(&e))) =>
                        {
                            st.leaving = None;
                            let text = refusal.message.clone().or_else(|| refusal.error.as_deref().filter(|_| refusal.plain).map(gryt_core::lang::server)).unwrap_or_else(|| tr("The server refused.").into());
                            toasts::push(&mut st, toasts::line("leave-refused", text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::Refused(why, refusal) => {
                            st.replace_since = None;
                            if let Some(edit) = &mut st.readme.edit {
                                edit.saving = false;
                            }
                            // As Gryt: a dm:error ends New message's wait; the refusal toasts below.
                            if st.new_message_waiting.as_ref().is_some_and(|(h, _)| *h == st.host) {
                                st.new_message_waiting = None;
                                st.new_message_before = None;
                                st.new_message_deadline = None;
                            }
                            st.status = format!("refused: {why}");
                            let fatal = s.state() == gryt_core::session::State::Failed;
                            let awaiting = st.awaiting_approval;
                            let shown = st.state.apply_refused(&why, &refusal, awaiting, fatal);
                            if let Some(again) = shown.again {
                                let _ = auto_tx.send(again);
                            }
                            if refusal.voice_room && refusal.rate_limited() {
                                let until = now_ms() + refusal.join_wait_ms();
                                st.voice_wait_until = Some(until);
                                hang_up(&mut st, "too fast");
                                toasts::push(&mut st, toasts::line("voice-wait", gryt_core::voice_lifecycle::join_wait_text(until - now_ms()), toasts::Tone::Bad, now_ms()));
                                return true;
                            }
                            if refusal.voice_room && let Some(channel) = st.in_voice.clone() {
                                if refusal.voice_retries() {
                                    SFU_DROPPED.store(true, std::sync::atomic::Ordering::Relaxed);
                                    wake();
                                    return true;
                                }
                                hang_up(&mut st, "refused");
                                if !channel.starts_with("dm_") {
                                    let host = st.host.clone();
                                    st.voice_life.remember(Some(&host), Some(&channel));
                                    st.voice_error = Some(refusal.voice_reason());
                                    return true;
                                }
                            }
                            if shown.approval_pending {
                                st.link = gryt_core::server_ring::Link::Up;
                                return true;
                            }
                            if refusal.server_error {
                                let host = st.host.clone();
                                let shown = gryt_core::server_error::hints(&refusal, &host, &mut st.state.recent_toasts, now_ms() as f64);
                                st.invite_spent |= shown.drop_invite;
                                for hint in shown.hints {
                                    server_hint(&shared, &mut st, hint);
                                }
                            } else if let Some(text) = shown.toast {
                                toasts::push(&mut st, toasts::line("refused", text, toasts::Tone::Bad, now_ms()));
                            }
                            if fatal {
                                // A failed session never recovers on this socket; end it so Retry starts a new one.
                                st.link = gryt_core::server_ring::Link::Down;
                                at.refused = true;
                                return false;
                            }
                        }
                        Event::Edited(mut m) => {
                            st.revision += 1;
                            group_dm::open(&shared, &st.host, &mut m);
                            let before = st.messages.iter().chain(st.cache.get(&m.conversation_id).into_iter().flatten()).find(|x| x.message_id == m.message_id);
                            if m.text.is_some() && before.is_some_and(|b| b.text != m.text) {
                                embeds::clear_dismissed_for(&m.message_id);
                            }
                            st.state.apply_edited(m);
                        }
                        Event::AttachmentsSettled(a) => {
                            st.revision += 1;
                            st.state.apply_attachments(&a);
                        }
                        Event::TokenError { message, terminal } => {
                            let host = st.host.clone();
                            let text = st.state.apply_token_error(message, terminal, &host, s);
                            toasts::push(&mut st, toasts::line("token", text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::TokenRefreshed => {
                            println!("token    refreshed on {}", st.host);
                            st.state.apply_token_refreshed(s);
                        }
                        Event::Revoked { message, outcome } => {
                            let host = st.host.clone();
                            if outcome == gryt_core::session::Revocation::Ended {
                                let now = gryt_core::js::iso_string(now_ms());
                                signed_out_store(|stored| gryt_core::signed_out::mark_signed_out(stored, &host, &now));
                            }
                            if let Some((id, text)) = st.state.apply_revoked(message, outcome, &host, s) {
                                toasts::push(&mut st, toasts::line(id, text, toasts::Tone::Bad, now_ms()));
                            }
                        }
                        Event::WrongHost { claimed } => {
                            println!("verify   refusing to sign for {}: challenge claims to be {:?}", st.host, claimed.as_deref().unwrap_or("undefined"));
                        }
                        Event::SignedOutHere => st.state.apply_signed_out_here(),
                        Event::TokenInvalid => {
                            let host = st.host.clone();
                            let text = st.state.apply_token_invalid(&host, s);
                            toasts::push(&mut st, toasts::line("token-invalid", text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::MergeUser { from, to } => {
                            st.revision += 1;
                            st.state.apply_merge_user(&from, &to);
                        }
                        Event::PurgeUser { gone } => {
                            st.revision += 1;
                            for list in st.state.lists_mut() {
                                gryt_core::sender_merge::purge_user(list, &gone);
                            }
                        }
                        Event::Deleted(d) => {
                            st.revision += 1;
                            st.state.apply_deleted(&d.message_id);
                        }
                        Event::DirectMessages { conversations, allow_dms } => {
                            let host = st.host.clone();
                            let_in::store().list(&host, conversations, allow_dms);
                            open_accepted(&mut st);
                            settle_new_message(&mut st);
                        }
                        Event::DirectOpened(c) => {
                            let host = st.host.clone();
                            let_in::store().opened(&host, *c, now_ms());
                            open_accepted(&mut st);
                            settle_new_message(&mut st);
                        }
                        Event::MessageRequests(list) => let_in::store().asked(&st.host, list),
                        Event::ServerSettings(s) => {
                            if st.state.apply_server_settings(&s) {
                                let saved = tr(gryt_core::server_overview::SAVED);
                                toasts::push(&mut st, toasts::line("overview-saved", saved, toasts::Tone::Good, now_ms()));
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
                        Event::MemberRoleUpdated(one) => {
                            let names = st.state.apply_member_role_updated(&one);
                            if st.server_settings_open && server_settings::shown(&st) == Some("roles") {
                                let line = toasts::line("member-role", gryt_core::server_roles::updated(&names), toasts::Tone::Good, now_ms());
                                toasts::push(&mut st, line);
                            }
                        }
                        Event::MemberRoles(list) => st.state.apply_member_roles(&list),
                        Event::Clients(_) => {}
                        Event::Roster(roster) => {
                            gryt_core::call_clock::heard_roster(&mut st.state.session_starts, &roster, now_ms());
                            st.state.raw_roster = roster;
                            rehold_roster(&mut st);
                            report_connected(&st, &auto_tx);
                        }
                        Event::CallIncoming(r) => {
                            let title = dm_feeds::store()
                                .for_host(&st.host)
                                .iter()
                                .find(|c| c.conversation_id == r.conversation_id)
                                .map_or_else(|| r.from_nickname.clone(), gryt_core::dm::conversation_title);
                            st.ringing = Some(incoming_call::Ringing {
                                conversation_id: r.conversation_id,
                                from_id: r.from_id,
                                from_nickname: r.from_nickname,
                                title,
                                expires_at: r.expires_at,
                            });
                        }
                        Event::CallWithdrawn(w) => {
                            if st.ringing.as_ref().is_some_and(|r| w.conversation_id.as_deref() == Some(r.conversation_id.as_str())) {
                                st.ringing = None;
                            }
                            if st.outgoing_call.as_ref().is_some_and(|r| w.conversation_id.as_deref() == Some(r.conversation_id.as_str())) {
                                st.outgoing_call = None;
                            }
                            let own = w.reason.as_deref() == Some("declined") && w.ended_by.as_deref() == Some(st.me.as_str());
                            if let (Some(text), false) = (w.said(), own) {
                                toasts::push(&mut st, toasts::line("call-ended", text, toasts::Tone::Plain, now_ms()));
                            }
                        }
                        Event::CallRinging(r) => st.outgoing_call = Some(r),
                        Event::CallError { error, message } => {
                            let id = if error.as_deref() == Some("contact_refused") { "voice-connection" } else { "call-error" };
                            if let Some(text) = message {
                                toasts::push(&mut st, toasts::line(id, text, toasts::Tone::Bad, now_ms()));
                            }
                        }
                        Event::CallMembers { conversation_id, server_user_ids, session_ms } => {
                            gryt_core::call_clock::heard_session(&mut st.state.session_starts, &conversation_id, session_ms, now_ms());
                            st.state.call_members = gryt_core::call_members::remember_call_members(&st.state.call_members, &conversation_id, &server_user_ids);
                            rehold_roster(&mut st);
                        }
                        Event::Browser(b) => shared_browser::changed(&mut st, b, &auto_tx),
                        Event::BrowserError(text) => toasts::push(&mut st, toasts::line("shared-browser", text, toasts::Tone::Bad, now_ms())),
                        Event::BrowserRoom(_) => {}
                        Event::BrowserBackgrounds(all) => st.state.backgrounds = all,
                        Event::Framing { client_id, x, y } => st.state.apply_framing(&client_id, x, y),
                        Event::OwnClient(me) => {
                            let host = st.host.clone();
                            st.state.apply_own_client(&me, &host);
                        }
                        Event::ServerMuted { muted, until, reason } => {
                            let host = st.host.clone();
                            st.state.apply_server_muted(&host, muted, until);
                            redraw_at(st.text_mutes.next_lift(now_ms() as f64));
                            let at = until.map(|u| mute_lifts_at(u as i64, now_ms()));
                            let text = gryt_core::text_mute::muted_toast(muted, reason.as_deref(), at.as_deref());
                            let icon = if muted { icons::MICROPHONE_SLASH_FILL } else { icons::MICROPHONE_FILL };
                            toasts::push(&mut st, toasts::with_icon(toasts::line("server-muted", text, toasts::Tone::Plain, now_ms()), icon));
                        }
                        Event::ServerDeafened(deafened) => {
                            let text = st.state.apply_server_deafened(deafened);
                            let icon = if deafened { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL };
                            toasts::push(&mut st, toasts::with_icon(toasts::line("server-deafened", text, toasts::Tone::Plain, now_ms()), icon));
                        }
                        Event::ChatError(error, nonce) => {
                            st.state.pins_refused();
                            if nonce.is_none() {
                                fetch_refused(&mut st);
                            }
                            let now = now_ms();
                            let host = st.host.clone();
                            let shown = st.state.apply_chat_error(&error, &host, now);
                            if let Some(gryt_core::send_queue::Step::Fail(nonce, send)) = st.sends.refused(nonce.as_deref(), &error, now as f64) {
                                give_back(&mut st, nonce, send);
                            }
                            pump_sends(&mut st, &auto_tx);
                            redraw_at(shown.redraw_at);
                            if let Some(until) = shown.countdown_until {
                                std::thread::spawn(move || {
                                    while now_ms() < until {
                                        std::thread::sleep(std::time::Duration::from_millis(((until - now_ms()) % 1000).max(1) as u64));
                                        wake();
                                    }
                                });
                            }
                            if let Some((id, text)) = shown.toast {
                                toasts::push(&mut st, toasts::line(&id, text, toasts::Tone::Bad, now));
                            }
                        }
                        Event::ModerationDone(text) => {
                            toasts::push(&mut st, toasts::line("moderation", text, toasts::Tone::Good, now_ms()));
                        }
                        Event::UserReplaced { target, owner_updated } => {
                            let text = st.state.apply_user_replaced(&target, owner_updated);
                            toasts::push(&mut st, toasts::line("replace", text, toasts::Tone::Good, now_ms()));
                        }
                        Event::Invites(list) => st.state.apply_invites(list),
                        Event::InviteCreated(invite) => {
                            st.state.apply_invite_created(invite);
                            toasts::push(
                                &mut st,
                                toasts::line(
                                    "invites",
                                    tr(gryt_core::invites::CREATED),
                                    toasts::Tone::Good,
                                    now_ms(),
                                ),
                            );
                        }
                        Event::InviteRevoked { code, revoked } => st.state.apply_invite_revoked(&code, revoked),
                        Event::MemberInvites(members) => st.state.apply_member_invites(members),
                        Event::Reports { reports, user_reports } => st.state.apply_reports(reports, user_reports),
                        Event::ReportResolved { message_id, action, deleted_count } => {
                            if let Some(text) = st.state.apply_report_resolved(&message_id, action, deleted_count) {
                                toasts::push(&mut st, toasts::line("reports", text, toasts::Tone::Good, now_ms()));
                            }
                        }
                        Event::Blocks(list) => st.blocked = list,
                        Event::VersionStatus(status) => (st.version_status, st.version_checking) = (Some(status), false),
                        Event::ReadList { counts, marked } => st.state.apply_read_list(&counts, &marked),
                        // Seen here before servers remembered it, or it was seen on another device.
                        Event::TipsSeen(seen) => match (seen.iter().any(|t| t == gryt_core::tour::OWNER_TIP), tour::owner_seen_here()) {
                            (false, true) if st.is_owner => {
                                let _ = auto_tx.send(Command::SeeTip(gryt_core::tour::OWNER_TIP));
                            }
                            (true, false) => crate::local_store::set_item(gryt_core::tour::OWNER_SEEN_KEY, "true".into()),
                            _ => {}
                        },
                        Event::MentionCounts(counts, rows) => {
                            let suppress = notify_prefs::suppress_everyone(&st.host);
                            st.state.apply_thread_mentions(&rows, suppress);
                            if let Some(seen) = st.state.apply_mention_counts(&counts, &rows, suppress) {
                                let _ = auto_tx.send(seen);
                            }
                        }
                        Event::MentionNew(id, kind, thread) => {
                            let suppress = notify_prefs::suppress_everyone(&st.host);
                            if let Some(thread) = &thread {
                                st.state.add_thread_mention(&id, thread, kind.as_deref(), suppress);
                            }
                            if let Some(seen) = st.state.apply_mention_new(&id, kind.as_deref(), suppress) {
                                let _ = auto_tx.send(seen);
                            }
                            let shown = st.state.thread.as_ref().map(|o| o.thread.thread_id.clone());
                            if let Some(seen) = shown.filter(|s| thread.as_ref() == Some(s)).and_then(|s| st.state.enter_thread(&s)) {
                                let _ = auto_tx.send(seen);
                            }
                        }
                        Event::ServerNotice(payload) => {
                            let host = st.host.clone();
                            st.state.apply_server_notice(&host, &payload);
                        }
                        Event::PlanModeRefused(mode) => {
                            let id = format!("plan-mode-{}", st.host);
                            toasts::push(&mut st, toasts::line(&id, gryt_core::plan_mode::refusal_text(mode), toasts::Tone::Plain, now_ms()));
                        }
                        Event::Reachable(ids) => {
                            let asking = st.new_message_open || st.search_window.is_some();
                            st.state.apply_reachable(ids, asking);
                        }
                        Event::JoinPolicy(policy) => st.overview.join = gryt_core::server_overview::JoinPolicy::parse(&policy),
                        Event::MlsReports(taken) => {
                            st.mls_reports = taken;
                            st.mls_capable = s.mls_capable();
                        }
                        Event::UserReportSubmitted(id) => {
                            if let Some(text) = st.state.apply_user_report_answer(&id, false) {
                                let line = toasts::line("report-user", text, toasts::Tone::Good, now_ms());
                                toasts::push(&mut st, line);
                            }
                        }
                        Event::UserReportAlready(id) => {
                            if let Some(text) = st.state.apply_user_report_answer(&id, true) {
                                let line = toasts::line("report-user", text, toasts::Tone::Plain, now_ms());
                                toasts::push(&mut st, line);
                            }
                        }
                        Event::MessageReported { new, .. } => {
                            let (text, tone) = if new {
                                (tr("Report submitted"), toasts::Tone::Good)
                            } else {
                                (tr("You\u{2019}ve already reported this message"), toasts::Tone::Plain)
                            };
                            let mut line = toasts::line("report-message", text, tone, now_ms());
                            if !new {
                                line.icon = Some(icons::INFO_FILL);
                            }
                            toasts::push(&mut st, line);
                        }
                        Event::UserReportResolved { reported, action } => {
                            st.state.apply_user_report_resolved(&reported);
                            if let Some(a) = action {
                                toasts::push(&mut st, toasts::line("reports", a.toast(), toasts::Tone::Good, now_ms()));
                            }
                        }
                        Event::RoleSaved => {
                            if let Some(again) = st.state.apply_role_saved() {
                                let _ = auto_tx.send(again);
                            }
                        }
                        Event::RoleDefinitions { roles: defs, listed, permissions, defaults, identity_tiers } => {
                            st.state.apply_role_definitions(defs, listed, permissions, defaults, identity_tiers);
                        }
                        Event::PermissionTemplates { permissions, templates } => st.state.apply_permission_templates(permissions, templates),
                        Event::Bots { bots, policy } => st.state.apply_bots(bots, policy),
                        Event::BotRegistered { nickname, claim_token } => st.state.apply_bot_registered(nickname, claim_token),
                        Event::Bans(bans) => st.state.apply_bans(bans),
                        Event::Unbanned => {
                            toasts::push(&mut st, toasts::line("moderation", tr("Unbanned."), toasts::Tone::Good, now_ms()));
                            let _ = auto_tx.send(Command::ListBans);
                        }
                        Event::Audit(items) => st.state.apply_audit(items),
                        Event::JoinRequests(requests) => st.state.apply_join_requests(requests),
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
                            let _ = auto_tx.send(Command::ListJoinRequests);
                        }
                        Event::Friends(list) => {
                            let host = st.host.clone();
                            friends::store().reconcile(&host, list, now_ms());
                            contact_store::save_friends(&host);
                        }
                        Event::FriendRequest(p) => {
                            let prefs = gryt_core::contact_prefs::resolve(
                                &st.contact_prefs,
                                &st.host.clone(),
                            );
                            if gryt_core::friend_list::request_allowed(&prefs)
                                && st.friend_requests.admit(now_ms())
                                && friends::store().first_notice(&st.host.clone(), &p.server_user_id)
                            {
                                contact_store::save_friends(&st.host);
                                let who = p
                                    .nickname
                                    .clone()
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or_else(|| tr(gryt_core::friend_button::SOMEBODY).to_string());
                                friend_button::toast_request(&mut st, &p.server_user_id, &who, now_ms());
                            }
                        }
                        Event::DirectLeft(id) => {
                            let host = st.host.clone();
                            let_in::store().left(&host, &id);
                        }
                        Event::VoiceDropped { reason, toast } => {
                            if let Some(text) = toast {
                                toasts::push(&mut st, toasts::line("voice-dropped", text, toasts::Tone::Bad, now_ms()));
                            }
                            hang_up(&mut st, reason);
                        }
                        Event::Kicked { reason, ban } => {
                            let host = st.host.clone();
                            let (text, why) = st.state.apply_kicked(reason, ban, &host, s);
                            toasts::push(&mut st, toasts::line("server-kicked", &text, toasts::Tone::Bad, now_ms()));
                            hang_up(&mut st, why);
                            st.force_remove = true;
                        }
                        Event::SessionReplaced(text) => {
                            st.state.apply_session_replaced();
                            let mut toast = toasts::line("session-replaced", &text, toasts::Tone::Plain, now_ms());
                            toast.until = now_ms() + 8_000;
                            toast.icon = Some(icons::ARROWS_CLOCKWISE_FILL);
                            toasts::push(&mut st, toast);
                            hang_up(&mut st, "session_replaced");
                        }
                        Event::Closed => {
                            let again = std::mem::take(&mut st.rejoin);
                            if !again {
                                addons::forget(&st.host);
                            }
                            at.rejoin = again;
                            return false;
                        }
                        Event::MediaRefused(text) => {
                            toasts::push(&mut st, toasts::line("media-refused", &text, toasts::Tone::Bad, now_ms()));
                        }
                        Event::ProfileError(text) => st.card_refusal = Some(text),
                        Event::DeviceSwitch { message, new_device } => st.state.apply_device_switch(message, new_device),
                        Event::DoctorRoom(result) => {
                            if let Some(reply) = st.doctor_reply.lock().expect("doctor reply").take() {
                                let _ = reply.send(result);
                            }
                        }
                        Event::VoiceGranted(g) => {
                            let (status, joined) = st.state.apply_voice_granted(&g);
                            st.status = status;
                            match voice_grants.as_ref() {
                                Some(tx) => {
                                    st.voice_deadline = Some(now_ms() + gryt_core::voice_lifecycle::CONNECT_TIMEOUT_MS);
                                    let _ = tx.send((g, auto_tx.clone(), joined, shared.clone()));
                                }
                                None => {
                                    let _ = auto_tx.send(joined);
                                }
                            }
                        }
                        Event::Typing(who, typing) => st.state.apply_typing(who, typing, now_ms()),
                        Event::Latency(ms) => st.state.apply_latency(ms),
                        Event::ServerClock(us) => {
                            if st.state.apply_server_clock(us) {
                                video_receive::set_server_clock(us);
                            }
                        }
                        Event::Stale => {
                            st.status = tr("the server does not recognise this session").into();
                            st.failed = true;
                        }
                        Event::Undecodable(what) => st.status = format!("unread: {what}"),
                        Event::PinsChanged(pins) => pins_store::save(&pins),
                        Event::IdentityLog(line) => println!("identity {line}"),
                        Event::IdentityRefused { reason, message, help_url } => {
                            println!("identity refused {host}: {reason}");
                            st.failed = true;
                            st.failure = Some(format!("identity_{reason}"));
                            st.failure_message = Some(message.clone());
                            st.status = format!("refused: {message}");
                            st.link = gryt_core::server_ring::Link::Down;
                            at.refused = true;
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
                    if new_friends {
                        inbox::friends(&host);
                    }
                    if new_requests {
                        inbox::requests(&host);
                    }
                    true
                })
                .await;
        });
    });
}

struct Connection {
    shared: Arc<Mutex<Shared>>,
    host: String,
    secret: [u8; 32],
    seed: Option<[u8; gryt_core::seed::SEED_BYTES]>,
    nickname: String,
    invite: Option<String>,
}

impl gryt_session::connection::Host for Connection {
    fn closing(&mut self) -> bool {
        self.shared.lock().expect("ui state").closing
    }

    fn session(&mut self) -> Session {
        let (shared, host) = (&self.shared, &self.host);
        let identity = Identity::from_secret(&self.secret, SELF_ISSUER).expect("our own key");
        let mut session = Session::new(identity, &self.nickname, host).with_pins(pins_store::shared());
        if let Some(seed) = self.seed {
            let imported = seed_store::imported_keys().unwrap_or_default().into_iter().map(|k| (k.scope, k.identity.secret_bytes().to_vec()));
            session = session.with_seed(seed).with_imported(imported.collect());
        }
        match account::for_session() {
            Ok(Some((key, certificate, sub))) => session = session.with_account(key, certificate, sub).with_claim_link(guest_claim::signs_link(host)),
            Ok(None) => {}
            Err(_) => session = session.with_account_unreadable(true),
        }
        if std::mem::take(&mut shared.lock().expect("ui state").invite_spent) {
            self.invite = None;
        }
        if let Some(code) = self.invite.clone() {
            session = session.with_invite(code);
        }
        guest_claim::offer(&mut shared.lock().expect("ui state"));
        let signed_out = gryt_core::signed_out::is_signed_out(SIGNED_OUT.lock().expect("signed-out record").as_deref(), host);
        session = session.with_signed_out(signed_out);
        let prefs = gryt_core::contact_prefs::resolve(&shared.lock().expect("ui state").contact_prefs, host);
        let _ = session.apply(Command::SetContactPrefs(prefs));
        let _ = session.apply(Command::SetBackground(away::current()));
        {
            let mut st = shared.lock().expect("ui state");
            st.failed = false;
            st.failure = None;
            st.failure_message = None;
            st.latency_ms = None;
            st.loading_since = now_ms();
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(crate::states::LOADING_TIMEOUT_MS as u64));
            wake();
        });
        session
    }

    fn dropped(&mut self, d: gryt_session::connection::Dropped<'_>) {
        let (e, backoff, gave_up) = (d.error, d.backoff, d.gave_up);
        let mut st = self.shared.lock().expect("ui state");
        st.sends.lost();
        mark_sends(&mut st);
        st.status = if gave_up { trf!("{why} — gave up", why = e) } else { trf!("{why} — retrying in {seconds}s", why = e, seconds = backoff) };
        if gave_up {
            st.grace.disconnected(false, now_ms());
            show_down(&mut st, true);
        } else if d.came_up {
            st.grace.disconnected(true, now_ms());
            let shared = self.shared.clone();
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

    fn connecting(&mut self) {
        self.shared.lock().expect("ui state").link = gryt_core::server_ring::Link::Connecting;
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(picture_worker::FLAG) {
        picture_worker::serve();
    }
    if std::env::args().nth(1).as_deref() == Some(media_worker::FLAG) {
        media_worker::serve();
    }
    // The Windows setup runs this once it has unpacked, before anything else starts.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--install-shortcuts") {
        let made = os_notify::install_shortcuts(std::env::args().any(|a| a == "--desktop"));
        std::process::exit(made.map_or_else(|e| { eprintln!("shortcuts: {e}"); 1 }, |_| 0));
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--quit-running") {
        std::process::exit(if links::quit_running() { 0 } else { 1 });
    }
    match std::env::args().nth(1).as_deref() {
        Some(gryt_core::handover::STATUS_FLAG) => handover_status::print(),
        Some(gryt_core::handover::IMPORT_FLAG) => handover_import::begin(),
        _ => {}
    }
    bug_report::mark_started();
    sealed_files::clear_temp();
    dm_theme_sheet::load_with_art();
    prefs::load();
    language::load();
    let mut args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    log_capture::install();
    crash::install();
    if std::env::args().nth(1).as_deref() == Some(gryt_core::handover::AFTER_FLAG) {
        match std::env::args().nth(2).and_then(|p| p.parse().ok()) {
            Some(pid) => electron_cleanup::after(pid),
            None => eprintln!("{} wants a process id", gryt_core::handover::AFTER_FLAG),
        }
    }
    std::thread::spawn(electron_cleanup::sweep);
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    updater::start();
    // Gryt registers gryt:// on every launch, so the last client started owns it.
    #[cfg(windows)]
    if !args.register_protocol {
        std::thread::spawn(|| {
            if let Err(why) = links::register() {
                eprintln!("link     could not register gryt://: {why}");
            }
        });
    }
    if args.register_protocol {
        match links::register() {
            Ok(command) => println!("link     gryt:// opens {command}"),
            Err(why) => eprintln!("link     could not register gryt://: {why}"),
        }
    }
    if let Some(url) = &args.link {
        if links::hand_over(url) {
            println!("link     handed the link to the copy already running");
            return;
        }
    }
    // An installed copy runs once per profile, as Gryt does: starting it again brings the running one forward.
    #[cfg(windows)]
    if args.link.is_none() && std::env::var_os(crash::RESTARTED).is_none() && updater::install_root().is_some() {
        let at_login = std::env::args().any(|a| a == login_item::AUTO_START_ARG);
        // Holding the pipe is the lock, so two copies started at once can't both get past this.
        if !links::claim() {
            let handed = (0..10).any(|_| {
                let ok = if at_login { links::hand_over("") } else { links::show_running() };
                if !ok {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                ok
            });
            if handed {
                println!("link     GrytRS is already running on this profile");
                return;
            }
        }
    }
    if args.hosts.is_empty() {
        args.hosts = user_store_file::servers();
    }
    if args.nickname.is_empty() {
        args.nickname = user_store_file::read().get("nickname", serde_json::json!("")).as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| {
            let name = gryt_core::random_name::pick().to_string();
            user_store_file::set("nickname", serde_json::json!(name));
            name
        });
    }
    links::listen();
    if let Some(died) = run_state::begin(std::env::var_os(crash::RESTARTED).is_some(), crash::reopened()) {
        crash::watch(died);
    }
    tray::start();
    login_item::sync();
    global_hotkeys::start();
    watched_programs::start();
    rich_presence::start();
    addons::start();
    hotkeys::load();
    if let Some(url) = &args.link {
        links::queue(url);
    }

    let activate = args.activate || std::env::var_os(crash::RESTARTED).is_some();

    voice::want(args.voice_exe.clone());
    let (engine, real_voice) = match voice::wanted() {
        Some(path) => match voice::Engine::spawn(&path) {
            Ok(engine) => {
                println!("voice    {}", std::path::Path::new(&path).file_name().unwrap_or_default().to_string_lossy());
                configure_engine(&engine);
                audio_devices::watch();
                (engine, true)
            }
            Err(e) => {
                eprintln!("voice    {} would not start: {e} — falling back to synthetic", std::path::Path::new(&path).file_name().unwrap_or_default().to_string_lossy());
                (voice::Engine::synthetic(12), false)
            }
        },
        None => (voice::Engine::synthetic(12), false),
    };

    let (grant_tx, grant_rx) = unbounded_channel();
    let test_voice = !real_voice && args.test_voice;
    voice::DOWN.store(!real_voice && !test_voice, std::sync::atomic::Ordering::Relaxed);
    let voice_grants = Some(grant_tx.clone());

    let mut servers: Vec<Server> = Vec::new();
    let contact_prefs = local_store::contact_prefs();
    for (ix, host) in args.hosts.iter().enumerate() {
        let mut shared = Shared {
            contact_prefs: contact_prefs.clone(),
            status: "starting".into(),
            left_fold: side_fold::Fold::load(side_fold::LEFT_KEY),
            right_fold: side_fold::Fold::load(side_fold::RIGHT_KEY),
            dm_info_drawer: side_fold::Fold::away(),
            ..Default::default()
        };
        shared.state.hidden = true;
        let shared = Arc::new(Mutex::new(shared));
        server_notice::restore(&shared);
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
            if ix == 0 { args.join_voice.clone() } else { None },
            tx.clone(),
        );
        servers.push(Server { host: host.clone(), shared, commands: tx });
        push_contact_prefs(servers.last().expect("just pushed"));
    }

    let (debug_tx, debug_rx) = unbounded_channel();

    let (shared, tx) = match servers.first() {
        Some(first) => (first.shared.clone(), first.commands.clone()),
        None => {
            (Arc::new(Mutex::new(Shared { status: "no servers".into(), contact_prefs, ..Default::default() })), unbounded_channel().0)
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
    spawn_voice_joiner(grant_rx, !test_voice);

    let app = application().with_assets(icons::Assets);
    app.on_open_urls(|urls| urls.iter().for_each(|url| links::queue(url)));
    app.run(move |cx: &mut App| {
        cx.set_global(gpui::ScrollGlide);
        cx.on_app_quit(|_| {
            run_state::quit();
            async { sealed_files::clear_temp() }
        })
        .detach();
        cx.on_app_quit(|_| async { rich_presence::stop_and_release() }).detach();
        cx.on_app_quit(|_| async { user_store_file::flush() }).detach();
        cx.on_app_quit(|_| async { local_store::flush() }).detach();
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        cx.on_app_quit(|_| async { camera::stop() }).detach();
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        cx.on_app_quit(|_| async { updater::apply_on_quit() }).detach();
        #[cfg(windows)]
        cx.on_app_quit(|_| async {
            if tray::session_ending() {
                crash::leave(0);
            }
        })
        .detach();
        icons::load_fonts(cx);
        hotkeys::apply(cx);
        #[cfg(target_os = "macos")]
        app_menu::install(cx);
        hotkeys::intercept(cx);
        os_notify::prepare();
        let bounds = Bounds::centered(None, size(px(1600.0), px(900.0)), cx);
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        let resumed = updater::resume();
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        let resumed: Option<WindowBounds> = None;
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        let resumed = resumed.map(|r| {
            *RESUME_HOST.lock().expect("resume") = Some(r.host);
            r.bounds
        });
        cx.open_window(
            WindowOptions {
                window_bounds: Some(resumed.unwrap_or(WindowBounds::Windowed(bounds))),
                window_min_size: Some(size(px(gryt_core::narrow_layout::PHONE_WIDTH as f32), px(300.0))),
                titlebar: Some(TitlebarOptions { title: Some(titlebar::test_label().unwrap_or("Gryt").to_string().into()), appears_transparent: true, ..Default::default() }),
                #[cfg(target_os = "linux")]
                window_decorations: Some(gpui::WindowDecorations::Client),
                app_id: Some(APP_ID.into()),
                focus: activate,
                // GPUI holds an inactive window to 30 fps. Electron doesn't, so animations and shares beside another app keep their rate.
                inactive_frame_interval: None,
                ..Default::default()
            },
            |window, cx| {
                let composer = cx.new(|cx| {
                    let mut c = composer::Composer::new(cx, target.clone());
                    c.live = true;
                    let post = debug_tx.clone();
                    c.on_button = Some(std::rc::Rc::new(move |name: &str| {
                        match name {
                            "emoji" => drop(post.send(debug::Request::Picker(chat::COMPOSER_EMOJI.into()))),
                            "plus" => drop(post.send(debug::Request::PlusMenu("toggle".into()))),
                            _ => if let Some(what) = name.strip_prefix("voice:") {
                                drop(post.send(debug::Request::VoiceNote(what.into())));
                            }
                        }
                    }));
                    c
                });
                let link_field = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), gryt_core::format_bar::LINK_PLACEHOLDER.english());
                    f.roomy = true;
                    f.height = Some(30.0);
                    f
                });
                let back = composer.read(cx).focus_handle.clone();
                link_field.update(cx, |f, _| f.back_to = Some(back));
                composer.update(cx, |c, _| c.link_field = Some(link_field));
                let thread_composer = cx.new(|cx| {
                    let mut c = composer::Composer::thread(cx, target.clone());
                    c.live = true;
                    let post = debug_tx.clone();
                    c.on_button = Some(std::rc::Rc::new(move |name: &str| {
                        let _ = post.send(match name {
                            "emoji" => debug::Request::Picker(chat::THREAD_EMOJI.into()),
                            _ => debug::Request::Thread("attach".into()),
                        });
                    }));
                    c
                });
                let card_field = |cx: &mut App, placeholder: &'static str, max: usize| {
                    cx.new(|cx| {
                        let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                        f.max_utf16 = Some(max);
                        f
                    })
                };
                let card_pronouns = card_field(cx, gryt_core::card_editor::PRONOUNS.2, gryt_core::card_style::PRONOUNS_MAX);
                let card_bio = card_field(cx, gryt_core::card_editor::BIO_PLACEHOLDER.english(), gryt_core::card_style::BIO_MAX);
                card_bio.update(cx, |f, _| f.min_rows = 2);
                let card_status = card_field(cx, gryt_core::card_editor::STATUS.2.english(), gryt_core::card_style::STATUS_LINE_MAX);
                let card_c1 = card_field(cx, "#7c5cff", 7);
                let card_c2 = card_field(cx, "#ff7a59", 7);
                let card_ink = card_field(cx, "#ffffff", 7);
                let card_icon_search = card_field(cx, gryt_core::card_icons::PLACEHOLDER.english(), 64);
                let theme_import_input = card_field(cx, theme_import::PLACEHOLDER, 64 * 1024);
                theme_import_input.update(cx, |f, _| f.min_rows = 2);
                let masked_field = |cx: &mut App, placeholder: &'static str| {
                    cx.new(|cx| {
                        let mut f = composer::Composer::masked(cx, target.clone(), placeholder);
                        f.max_utf16 = Some(1024);
                        f
                    })
                };
                let recovery_input = masked_field(cx, "word word word \u{2026}");
                let backup_password_input = masked_field(cx, "");
                let auth_issuer_input = card_field(cx, gryt_core::oidc::DEFAULT_ISSUER, 512);
                let auth_identity_input = card_field(cx, gryt_core::oidc::IDENTITY_SERVICE, 512);
                for (field, key) in [(&auth_issuer_input, account::CUSTOM_AUTH_KEY), (&auth_identity_input, account::CUSTOM_IDENTITY_KEY)] {
                    if let Some(stored) = local_store::get_item(key) {
                        field.update(cx, |f, cx| f.set_text_quietly(stored, cx));
                    }
                }
                let theme_import_name = card_field(cx, theme_import::NAME_PLACEHOLDER.english(), gryt_core::theme::document::THEME_NAME_MAX);
                let theme_fields: Vec<_> = theme_editor::FIELDS
                    .iter()
                    .map(|k| match *k {
                        "name" => card_field(cx, gryt_core::theme::editor::UNTITLED.english(), gryt_core::theme::document::THEME_NAME_MAX),
                        "load" => card_field(cx, "{ \u{2026}", 64 * 1024),
                        k if k.starts_with("font:") => card_field(cx, gryt_core::theme::editor::FAMILY_PLACEHOLDER.english(), 120),
                        _ => card_field(cx, "#000000", 9),
                    })
                    .collect();
                let emoji_search = cx.new(|cx| {
                    composer::Composer::search(cx, target.clone(), msg("Search emoji").english())
                });
                let emoji_name =
                    cx.new(|cx| composer::Composer::bare(cx, target.clone(), msg("name").english()));
                let create_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), msg("support").english()));
                let discord_query = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), gryt_core::discord_import::SEARCH_PLACEHOLDER.english())
                });
                let bug_message = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        gryt_core::bug_report::copy(gryt_core::bug_report::Kind::Bug).placeholder.english(),
                    );
                    f.max_utf16 = Some(gryt_core::bug_report::MESSAGE_MAX);
                    f.min_rows = 5;
                    f
                });
                let search_box = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), msg("Search").english());
                    f.keys_pass = true;
                    f.height = Some(24.0);
                    f
                });
                let language_search = cx.new(|cx| {
                    let mut f = composer::Composer::settings_search(cx, target.clone(), language_add::SEARCH.english());
                    f.on_enter = Some(std::rc::Rc::new(|typed: &str| language_add::pick_first(typed)));
                    f
                });
                let settings_search = cx.new(|cx| {
                    let mut f = composer::Composer::settings_search(cx, target.clone(), gryt_core::user_settings::SEARCH_PLACEHOLDER.english());
                    let post = debug_tx.clone();
                    f.on_enter = Some(std::rc::Rc::new(move |query: &str| {
                        let _ = post.send(debug::Request::UserSettings(format!("hit {query}")));
                    }));
                    f
                });
                let nm_find = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), gryt_core::new_message::SEARCH_PLACEHOLDER.english());
                    f.roomy = true;
                    f.keys_pass = true;
                    f.height = Some(20.0);
                    f
                });
                let search_window_field = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), msg("Search").english());
                    f.roomy = true;
                    f.keys_pass = true;
                    f.height = Some(26.0);
                    f
                });
                let invite_code = cx.new(|cx| composer::Composer::field(cx, target.clone(), gryt_core::invite_dialog::CODE_PLACEHOLDER.english()));
                let invite_note = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::invite_dialog::NOTE_PLACEHOLDER.english());
                    f.max_utf16 = Some(gryt_core::invite_dialog::NOTE_MAX);
                    f
                });
                let add_address = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::add_server::EXAMPLES[0]);
                    f.keys_pass = true;
                    f.pad_right = Some(44.0);
                    f
                });
                let add_note = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::add_server::NOTE_PLACEHOLDER.english());
                    f.max_utf16 = Some(gryt_core::invite_dialog::NOTE_MAX);
                    f
                });
                let host_name = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::hosted_servers::DEFAULT_NAME.english());
                    f.max_utf16 = Some(gryt_core::hosted_servers::NAME_MAX);
                    f
                });
                let host_port = cx.new(|cx| composer::Composer::field(cx, target.clone(), "5000"));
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
                let profile_name = profile_field(gryt_core::profile_settings::NICKNAME_PLACEHOLDER.english(), gryt_core::profile_settings::NICKNAME_MAX, "name", cx);
                let profile_activity = profile_field(gryt_core::profile_settings::ACTIVITY_PLACEHOLDER.english(), gryt_core::profile_settings::ACTIVITY_MAX, "activity", cx);
                let watch_label = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::watched_programs::CALL_IT_PLACEHOLDER);
                    f.max_utf16 = Some(gryt_core::watched_programs::LABEL_MAX);
                    f
                });
                let rp_name = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), gryt_core::rich_presence_page::NAME_PLACEHOLDER.english());
                    f.max_utf16 = Some(gryt_core::rich_presence_page::NAME_MAX);
                    f
                });
                let approve_code = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), gryt_core::pairing::CODE_PLACEHOLDER)
                });
                let pairing_words = cx.new(|cx| {
                    composer::Composer::masked(cx, target.clone(), gryt_core::pairing::WORDS_PLACEHOLDER)
                });
                let report_reason = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        gryt_core::report_user::PLACEHOLDER.english(),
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
                let kick_reason = cx.new(|cx| reason_field(cx, gryt_core::server_confirm::KICK_PLACEHOLDER.english()));
                let ban_reason = cx.new(|cx| reason_field(cx, gryt_core::server_confirm::BAN_PLACEHOLDER.english()));
                let ban_phrase = cx.new(|cx| composer::Composer::field(cx, target.clone(), ""));
                let create_desc = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), msg("What's this channel for?").english())
                });
                let topic_title =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), msg("Title").english()));
                let topic_body = cx.new(|cx| {
                    let mut f = composer::Composer::field(
                        cx,
                        target.clone(),
                        msg("Describe what\u{2019}s happening\u{2026}").english(),
                    );
                    f.min_rows = 5;
                    f
                });
                let readme_title = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), msg("Title").english());
                    f.max_utf16 = Some(80);
                    f
                });
                let readme_body = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), msg("Write like in chat. Paste a link or a file, or type @ # :").english());
                    (f.min_rows, f.writes_page, f.live) = (18, true, true);
                    f
                });
                let create_tag = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), msg("Linux, macOS, Voice\u{2026}").english());
                    f.keys_pass = true;
                    f
                });
                let edit_icon_search = card_field(cx, channel_look::ICON_SEARCH.english(), 64);
                let edit_tag = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), msg("Linux, macOS, Voice\u{2026}").english());
                    f.keys_pass = true;
                    f
                });
                let folder_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), msg("Games").english()));
                let group_name_field = cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), "");
                    f.keys_pass = true;
                    f.max_utf16 = Some(gryt_core::group_dialog::MAX_NAME);
                    let post = debug_tx.clone();
                    f.on_enter = Some(std::rc::Rc::new(move |text: &str| {
                        let _ = post.send(debug::Request::Group(format!("commit {text}")));
                    }));
                    f
                });
                let console_field = cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), log_console::PLACEHOLDER);
                    f.keys_pass = true;
                    let post = debug_tx.clone();
                    f.on_enter = Some(std::rc::Rc::new(move |text: &str| {
                        let _ = post.send(debug::Request::Console(text.into()));
                    }));
                    f
                });
                let edit_name =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), msg("Channel name").english()));
                let edit_desc = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), msg("What's this channel for?").english())
                });
                let edit_label =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), msg("Optional").english()));
                let edit_height =
                    cx.new(|cx| composer::Composer::field(cx, target.clone(), "16"));
                let import_url = cx.new(|cx| {
                    composer::Composer::small_field(
                        cx,
                        target.clone(),
                        gryt_core::emote_import::LINK_PLACEHOLDER,
                    )
                });
                let import_filter = cx.new(|cx| {
                    composer::Composer::search(cx, target.clone(), msg("Filter emotes...").english())
                });
                let import_names: Vec<_> = (0..emote_import::START_FIELDS)
                    .map(|_| {
                        let target = target.clone();
                        cx.new(move |cx| composer::Composer::bare(cx, target, msg("shortcode").english()))
                    })
                    .collect();
                let poll_question = cx.new(|cx| {
                    composer::Composer::field(cx, target.clone(), msg("What are we playing Friday?").english())
                });
                let poll_options: Vec<_> = (0..gryt_core::polls::POLL_OPTIONS_MAX)
                    .map(|i| {
                        let target = target.clone();
                        cx.new(move |cx| {
                            let hint = if i < 2 { "" } else { msg("Add an option").english() };
                            composer::Composer::bare(cx, target, hint)
                        })
                    })
                    .collect();
                let handle = composer.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
                cx.new(|cx| {
                start_frames(window, cx);
                let weak = cx.entity().downgrade();
                cx.intercept_keystrokes(move |e, window, cx| {
                    if e.keystroke.key == "escape" {
                        if confirm_dialog::escape(window, cx) {
                            cx.stop_propagation();
                            let _ = weak.update(cx, |_, cx| cx.notify());
                            return;
                        }
                        if not_encrypted::close_if_open() || dms_later::close_if_open() {
                            cx.stop_propagation();
                            let _ = weak.update(cx, |_, cx| cx.notify());
                            return;
                        }
                        let _ = weak.update(cx, |this, cx| {
                            let (more, other) = {
                                let st = this.shared.lock().expect("ui state");
                                (st.more_menu, st.row_menu.is_some() || st.user_menu.is_some() || st.server_menu || st.plus_menu || st.account_menu || st.list_menu.is_some() || st.friend_menu.is_some() || st.menu.is_some() || st.panel == Panel::Pins)
                            };
                            let rail = this.servers.iter().any(|s| s.shared.lock().expect("ui state").rail_menu.is_some());
                            if !(more || other || rail) {
                                if this.shared.lock().expect("ui state").new_message_open {
                                    this.close_new_message();
                                    cx.stop_propagation();
                                    cx.notify();
                                }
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
                            this.close_friend_menu();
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
                cloud_sync::start(cx);
                cx.observe_window_activation(window, |this: &mut Client, window, cx| {
                    if window.is_window_active() {
                        os_notify::clear();
                        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                        updater::on_focus();
                        this.sync_cloud_servers(cx);
                        let gave_up = {
                            let st = this.shared.lock().expect("ui state");
                            st.link == gryt_core::server_ring::Link::Down && st.failure.is_none()
                        };
                        if gave_up {
                            this.reconnect();
                        }
                    }
                    this.away_flip(away::focus(window.is_window_active()));
                })
                .detach();
                let overview_field = |placeholder: &'static str, rows: usize, cx: &mut App| {
                    cx.new(|cx| {
                        let mut f = composer::Composer::field(cx, target.clone(), placeholder);
                        f.min_rows = rows;
                        f.height = (rows > 0).then_some(90.0);
                        f
                    })
                };
                use gryt_core::server_overview as so;
                let on_page = |placeholder: &'static str, size: f32, rows: usize, height: f32, cx: &mut gpui::Context<Client>| {
                    let target = target.clone();
                    cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target, placeholder);
                        (f.on_page, f.min_rows, f.height) = (Some(size), rows, Some(height));
                        f
                    })
                };
                let overview_fields = server_overview::Fields {
                    name: on_page(so::DISPLAY_NAME_PLACEHOLDER.english(), 30.0, 0, 48.0, cx),
                    description: on_page(so::DESCRIPTION_PLACEHOLDER.english(), t::TEXT_SM, 3, 80.0, cx),
                    avatar: overview_field(msg("e.g. 5").english(), 0, cx),
                    upload: overview_field(msg("e.g. 25").english(), 0, cx),
                    emoji: overview_field(msg("e.g. 5").english(), 0, cx),
                    giphy: cx.new(|cx| composer::Composer::masked(cx, target.clone(), gryt_core::gifs::KEY.english())),
                    role_name: {
                        let f = overview_field(gryt_core::role_order::NAME_PLACEHOLDER.english(), 0, cx);
                        f.update(cx, |f, _| f.max_utf16 = Some(gryt_core::role_order::MAX_NAME));
                        f
                    },
                    role_auto: [0, 1].map(|_| {
                        cx.new(|cx| {
                            let mut f = composer::Composer::bare(cx, target.clone(), gryt_core::role_settings::COUNT_PLACEHOLDER);
                            f.roomy = true;
                            f.height = Some(30.0);
                            f
                        })
                    }),
                    roles_query: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), "");
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    grid_query: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::role_grid::FILTER_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(30.0);
                        f
                    }),
                    browser_address: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(shared_browser::SEARCH));
                        f.height = Some(24.0);
                        f.letters = Some(shared_browser::ADDRESS_LETTERS);
                        f
                    }),
                    bot_name: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::bots::NAME_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(21.0);
                        f.max_utf16 = Some(gryt_core::bots::MAX_NICKNAME);
                        f
                    }),
                    tpl_name: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::templates::NAME_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    invite_max: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), "1");
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    invite_hours: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), gryt_core::invites::EXPIRES_PLACEHOLDER.english());
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    invite_code: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::invites::CUSTOM_CODE_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    invite_note: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::invites::NOTE_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    replace: [
                        cx.new(|cx| {
                            let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::user_replace::OLD_PLACEHOLDER));
                            f.roomy = true;
                            f.height = Some(34.0);
                            f
                        }),
                        cx.new(|cx| {
                            let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::user_replace::NEW_PLACEHOLDER));
                            f.roomy = true;
                            f.height = Some(34.0);
                            f
                        }),
                    ],
                    webhook_name: cx.new(|cx| {
                        let mut f = composer::Composer::bare(cx, target.clone(), tr(gryt_core::webhooks::NAME_PLACEHOLDER));
                        f.roomy = true;
                        f.height = Some(34.0);
                        f
                    }),
                    seen: Default::default(),
                    filled_with: Default::default(),
                };
                shared_browser::keep_field(overview_fields.browser_address.clone());
                page_tools::keep_field(cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), tr("Find on this page"));
                    f.roomy = true;
                    f.height = Some(34.0);
                    f
                }));
                shortcuts::keep_fields(["Gryt", "gryt.chat"].map(|hint| cx.new(|cx| {
                    let mut f = composer::Composer::field(cx, target.clone(), hint);
                    f.height = Some(40.0);
                    f
                })));
                tab_book::keep_field(cx.new(|cx| {
                    let mut f = composer::Composer::bare(cx, target.clone(), tr("Group name"));
                    f.roomy = true;
                    f.height = Some(30.0);
                    f.max_utf16 = Some(gryt_core::tab_book::MAX_NAME);
                    f
                }));
                let role_focus = overview_fields.role_name.read(cx).focus_handle.clone();
                let role_blur = cx.on_blur(&role_focus, window, |this: &mut Client, _, cx| this.commit_role_name(cx));
                let mut _overview_blur: Vec<gpui::Subscription> = vec![role_blur];
                for which in 0..2u8 {
                    let field = &overview_fields.role_auto[which as usize];
                    let focus = field.read(cx).focus_handle.clone();
                    _overview_blur.push(cx.on_blur(&focus, window, |this: &mut Client, _, _| this.commit_role_auto()));
                    _overview_blur.push(cx.observe(field, move |this: &mut Client, _, cx| this.role_auto_typed(which, cx)));
                }
                let typed: [(&gpui::Entity<composer::Composer>, fn(&mut Shared) -> &mut String); 7] = [
                    (&overview_fields.roles_query, |st| &mut st.roles_query),
                    (&overview_fields.grid_query, |st| &mut st.grid_query),
                    (&overview_fields.bot_name, |st| &mut st.bot_name),
                    (&overview_fields.tpl_name, |st| &mut st.tpl_name),
                    (&overview_fields.invite_max, |st| &mut st.invite_draft.max_uses),
                    (&overview_fields.invite_hours, |st| &mut st.invite_draft.expires_in_hours),
                    (&overview_fields.invite_note, |st| &mut st.invite_draft.note),
                ];
                for (field, slot) in typed {
                    _overview_blur.push(cx.observe(field, move |this: &mut Client, f, cx| this.typed_into(&f, slot, cx)));
                }
                _overview_blur.push(cx.observe(&overview_fields.invite_code, |this: &mut Client, f, cx| {
                    let typed = f.read(cx).text().to_string();
                    let clean = gryt_core::invites::filter_code_input(&typed);
                    if clean != typed {
                        f.update(cx, |f, cx| f.set_text_quietly(clean, cx));
                    }
                    this.typed_into(&f, |st| &mut st.invite_draft.custom_code, cx);
                }));
                _overview_blur.push(cx.observe(&invite_code, |_: &mut Client, f, cx| {
                    let typed = f.read(cx).text().to_string();
                    let clean = gryt_core::invites::normalize_code(&typed);
                    if clean != typed {
                        f.update(cx, |f, cx| f.set_text_quietly(clean, cx));
                    }
                }));
                for which in 0..2u8 {
                    _overview_blur.push(cx.observe(&overview_fields.replace[which as usize], move |this: &mut Client, _, cx| this.replace_typed(which, cx)));
                }
                for field in &import_names {
                    _overview_blur.push(cx.observe(field, |this: &mut Client, _, cx| this.import_name_typed(cx)));
                }
                _overview_blur.push(cx.observe(&search_window_field, |_: &mut Client, _, cx| cx.notify()));
                _overview_blur.push(cx.observe(&nm_find, |this: &mut Client, _, cx| this.nm_find_typed(cx)));
                let hook_focus = overview_fields.webhook_name.read(cx).focus_handle.clone();
                _overview_blur.push(cx.on_blur(&hook_focus, window, |this: &mut Client, _, cx| this.leave_webhook_name(cx)));
                _overview_blur.push(cx.observe(&overview_fields.webhook_name, |this: &mut Client, _, cx| this.webhook_name_typed(cx)));
                let group_focus = group_name_field.read(cx).focus_handle.clone();
                _overview_blur.push(cx.on_blur(&group_focus, window, |this: &mut Client, _, cx| this.commit_group_field(cx)));
                let _profile_blur: Vec<gpui::Subscription> = Vec::new();
                let messages = ListState::new(0, ListAlignment::Bottom, px(400.0)).top_when_short();
                let older_wheel = std::rc::Rc::new(std::cell::Cell::new(false));
                let wheel = older_wheel.clone();
                messages.set_scroll_handler(move |_, _, _| wheel.set(true));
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
                    test_voice,
                    routed: false,
                    messages,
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
                    listed_ids: Vec::new(),
                    listed_host: String::new(),
                    scroll_kept: std::collections::HashMap::new(),
                    scroll_restore: None,
                    centre_on: None,
                    glide_to: None,
                    older_top: None,
                    older_wheel,
                    older_keep: None,
                    older_line: false,
                    jump_search: None,
                    window_tried: None,
                    scrolled_at: 0,
                    landed: 0,
                    fullscreen_focus: cx.focus_handle(),
                    card_menu_focus: cx.focus_handle(),
                    composer,
                    composer_at: None,
                    disk_drafts: channel_drafts::Disk::default(),
                    thread_composer,
                    panel_box_at: String::new(),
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
                    backup_password_input,
                    auth_issuer_input,
                    auth_identity_input,
                    theme_import_name,
                    theme_fields,
                    card_ink_shown: std::sync::Mutex::new(None),
                    emoji_search,
                    emoji_name,
                    create_name,
                    report_reason,
                    kick_reason,
                    ban_reason,
                    ban_phrase,
                    pairing_words,
                    approve_code,
                    invite_code,
                    settings_search,
                    language_search,
                    nm_find,
                    search_window_field,
                    search_box,
                    invite_note,
                    add_address,
                    add_note,
                    host_name,
                    host_port,
                    profile_name,
                    profile_activity,
                    watch_label,
                    rp_name,
                    _profile_blur,
                    overview_fields,
                    _overview_blur,
                    bug_message,
                    discord_query,
                    create_desc,
                    topic_title,
                    topic_body,
                    readme_title,
                    readme_body,
                    readme_collab: None,
                    create_tag,
                    edit_tag,
                    edit_icon_search,
                    folder_name,
                    group_name_field,
                    console_field,
                    focus_before_console: None,
                    edit_name,
                    edit_desc,
                    edit_label,
                    edit_height,
                    import_url,
                    import_filter,
                    import_names,
                    poll_question,
                    poll_options,
                    effects: gryt_core::voice_effects::sent_values(&user_store_file::audio(), user_store_file::switches().1),
                    audio: user_store_file::audio(),
                    rnnoise: user_store_file::switches().0,
                    esports_mode: user_store_file::switches().1,
                    channel_rules: None,
                    push_to_talk: gryt_core::push_to_talk::is_push_to_talk(user_store_file::read().get(gryt_core::push_to_talk::INPUT_MODE_KEY, serde_json::Value::Null).as_str().map(serde_json::Value::from).as_ref()),
                    ptt_held: false,
                    ptm_muted: false,
                    audio_select_open: false,
                    audio_device_open: None,
                    audio_devices_asked: false,
                    engine_restart_due: false,
                    test_mic: false,
                    monitor_sent: 0,
                    spectrum_sent: "spectrum 0",
                    output_gain: user_store_file::switches().2,
                    bitrate: user_store_file::bitrate_kbps() as i32 * 1000,
                    gains: std::collections::HashMap::new(),
                    senders_applied: 0,
                    listing: (Vec::new(), Vec::new()),
                    mics_seen: None,
                    devices: None,
                    folder_move_asked: 0,
                    voice_afk: None,
                    truly_away: Default::default(),
                    deafened_away: None,
                    afk_minutes: user_store_file::afk_minutes(),
                    away_deafen: user_store_file::away_deafen(),
                    silence: None,
                    warned_silent: false,
                    debug: debug_rx,
                    actions: debug_tx,
                    new_below: 0,
                    marker: (None, None, None),
                }
                })
            },
        )
        .unwrap();
        if activate {
            cx.activate(true);
        }
    });
}

fn hide_dm_with(st: &mut Shared, server_user_id: &str) {
    let_in::store().shut_out(&st.host, server_user_id);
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
mod bitrate_tests {
    #[test]
    fn a_channel_cap_lowers_but_never_raises_the_bitrate() {
        assert_eq!(super::capped_bitrate(64_000, Some(32_000)), 32_000);
        assert_eq!(super::capped_bitrate(64_000, Some(128_000)), 64_000);
        assert_eq!(super::capped_bitrate(64_000, None), 64_000);
        assert_eq!(super::capped_bitrate(64_000, Some(0)), 64_000);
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
    use super::{jump_gone, leave_window, switch_open, Message, Shared};
    use gryt_core::protocol::PageOf;

    fn window_page(st: &mut Shared, page: &[Message], of: &PageOf) {
        if st.state.window_page(page, of) {
            jump_gone(st);
        }
    }

    fn cap_older_page(st: &mut Shared) {
        st.state.cap_older_page();
    }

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
        let mut st = Shared { state: gryt_session::state::ServerState { open: Some("c".into()), messages: run(100, 149), ..Default::default() }, ..Default::default() };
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
    fn a_window_stays_at_300_and_a_long_list_detaches() {
        let mut st = opened_at("m020");
        let around = PageOf { around: Some("m020".into()), anchor_found: true, has_newer: true, has_more: Some(true), ..Default::default() };
        window_page(&mut st, &run(100, 349), &around);
        let after = PageOf { after: Some("x".into()), has_newer: true, ..Default::default() };
        window_page(&mut st, &run(350, 409), &after);
        assert_eq!(ends(&st.messages), (300, "m110".into(), "m409".into()));
        assert!(!st.exhausted);
        st.messages = run(1, 350);
        cap_older_page(&mut st);
        assert_eq!(ends(&st.messages), (300, "m001".into(), "m300".into()));

        let mut st = opened_at("m020");
        st.messages = run(1, 350);
        cap_older_page(&mut st);
        assert_eq!(ends(&st.messages), (300, "m001".into(), "m300".into()));
        assert_eq!(st.present.as_ref().map(|(r, e)| (ends(r), *e)), Some(((50, "m301".into(), "m350".into()), false)));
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

#[cfg(test)]
mod call_clock_tests {
    use super::{settle_call_clocks, Server, Shared};
    use std::sync::{Arc, Mutex};

    fn server(host: &str, in_voice: Option<&str>, since: Option<i64>) -> Server {
        let mut shared = Shared { call_since: since, ..Default::default() };
        shared.in_voice = in_voice.map(str::to_string);
        Server { host: host.into(), shared: Arc::new(Mutex::new(shared)), commands: tokio::sync::mpsc::unbounded_channel().0 }
    }

    #[test]
    fn leaving_a_call_on_another_server_stops_its_clock() {
        let servers = [server("active", None, None), server("left", None, Some(5)), server("other", Some("v"), Some(7))];
        settle_call_clocks(&servers, &servers[0].shared, false, 10);
        let since = |ix: usize| servers[ix].shared.lock().unwrap().call_since;
        assert_eq!((since(0), since(1), since(2)), (None, None, Some(7)));
        settle_call_clocks(&servers, &servers[0].shared, true, 10);
        assert_eq!(since(0), Some(10));
    }
}

#[cfg(test)]
mod voice_epoch_tests {
    use super::{mark_reconnecting, note_start, settle_answered, takes_route, Shared};
    use gryt_core::voice_lifecycle::Connection;

    #[test]
    fn a_ping_from_the_call_being_torn_down_does_not_mark_it_connected() {
        let mut st = Shared::default();
        st.voice_state = Connection::Connecting;
        let old = st.voice_epoch;
        mark_reconnecting(&mut st);
        settle_answered(&mut st, old);
        assert_eq!(st.voice_state, Connection::Reconnecting);
        let current = st.voice_epoch;
        settle_answered(&mut st, current);
        assert_eq!(st.voice_state, Connection::Connected);
    }

    #[test]
    fn an_engine_route_queued_before_the_retry_is_not_taken() {
        let mut st = Shared::default();
        note_start(&st);
        assert!(takes_route(&st));
        mark_reconnecting(&mut st);
        assert!(!takes_route(&st));
        note_start(&st);
        assert!(takes_route(&st));
    }
}

#[cfg(test)]
mod send_queue_tests {
    use super::{give_back, mark_sends, pump_sends, send_chat, Command, Shared};
    use std::sync::{Arc, Mutex};

    #[test]
    fn disconnected_thread_recovers_files_and_reply_only_in_that_thread() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        drop(rx);
        let file = super::composer::Staged { name: "a".into(), size: 2, path: "a".into(), mime: "text/plain", kept: None, url: None, voice: None };
        super::send_with_files(&shared, &tx, Command::Send {
            conversation_id: "c".into(), thread_id: Some("t".into()), text: String::new(),
            reply_to: Some("parent".into()), attachments: vec![],
        }, vec![file]);
        let mut st = shared.lock().unwrap();
        assert!(super::take_draft(&mut st, "c", None, false, false).is_none());
        let recovered = super::take_draft(&mut st, "c", Some("t"), false, false).unwrap();
        assert_eq!(recovered.files[0].name, "a");
        assert_eq!(recovered.reply_to.as_deref(), Some("parent"));
    }

    #[test]
    fn reconnect_echo_immediately_releases_the_next_message() {
        let mut st = Shared::default();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        for id in ["a", "b"] {
            let command = Command::Send {
                conversation_id: "c".into(), thread_id: None, text: id.into(), reply_to: None, attachments: vec![],
            };
            st.sends.add(id, command, super::now_ms() as f64);
        }
        st.sends.restored();
        pump_sends(&mut st, &tx);
        assert!(matches!(rx.try_recv(), Ok(Command::Nonced { nonce, .. }) if nonce == "a"));
        assert!(rx.try_recv().is_err());
        super::send_echoed(&mut st, &tx, "a");
        assert!(matches!(rx.try_recv(), Ok(Command::Nonced { nonce, .. }) if nonce == "b"));
        super::send_echoed(&mut st, &tx, "a");
        super::send_echoed(&mut st, &tx, "b");
        assert!(rx.try_recv().is_err());
        assert_eq!(st.sends.next_at(), None);
    }

    #[test]
    fn a_channel_send_waits_goes_with_its_nonce_and_fails_on_a_second_refusal() {
        let state = gryt_session::state::ServerState { open: Some("c".into()), me: "u1".into(), ..Default::default() };
        let shared = Arc::new(Mutex::new(Shared { state, ..Default::default() }));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        send_chat(&shared, &tx, Command::Send { thread_id: None, conversation_id: "c".into(), text: "hi".into(), reply_to: None, attachments: vec![] });
        let mut st = shared.lock().unwrap();
        assert!(rx.try_recv().is_err());
        let row = st.messages[0].clone();
        assert!(row.message_id.starts_with("pending-") && row.waiting && !row.failed);
        st.sends.restored();
        pump_sends(&mut st, &tx);
        let Ok(Command::Nonced { nonce, .. }) = rx.try_recv() else { panic!("a nonced send") };
        assert_eq!(row.message_id, format!("pending-{nonce}"));
        assert!(!st.messages[0].waiting);
        for _ in 0..2 {
            if let Some(gryt_core::send_queue::Step::Fail(n, send)) = st.sends.refused(Some(nonce.as_str()), &serde_json::json!({ "error": "x" }), 0.0) {
                give_back(&mut st, n, send);
            }
        }
        mark_sends(&mut st);
        assert!(st.messages[0].failed);
        assert!(super::take_draft(&mut st, "c", None, false, true).is_none());
        assert!(super::take_draft(&mut st, "c", None, true, false).is_none());
        assert!(super::take_draft(&mut st, "c", Some("thread"), false, false).is_none());
        assert_eq!(super::take_draft(&mut st, "c", None, false, false).unwrap().text, "hi");
        assert!(st.returned_uploads.is_empty());
    }

    #[test]
    fn deleting_a_failed_group_send_drops_its_row() {
        let state = gryt_session::state::ServerState { open: Some("c".into()), me: "u1".into(), ..Default::default() };
        let shared = Arc::new(Mutex::new(Shared { state, ..Default::default() }));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        send_chat(&shared, &tx, Command::Send { thread_id: None, conversation_id: "c".into(), text: "hi".into(), reply_to: None, attachments: vec![] });
        let mut st = shared.lock().unwrap();
        let row = st.messages.remove(0);
        st.state.cache.insert("group".into(), vec![row]);
        st.sends.restored();
        pump_sends(&mut st, &tx);
        let Ok(Command::Nonced { nonce, .. }) = rx.try_recv() else { panic!("a nonced send") };
        for _ in 0..2 {
            if let Some(gryt_core::send_queue::Step::Fail(n, send)) = st.sends.refused(Some(nonce.as_str()), &serde_json::json!({ "error": "x" }), 0.0) {
                give_back(&mut st, n, send);
            }
        }
        mark_sends(&mut st);
        assert!(st.state.cache["group"][0].failed);
        super::drop_failed_send(&mut st, &nonce);
        assert!(st.state.cache["group"].is_empty());
        assert!(!st.failed_sends.contains(&nonce));
    }
}

#[cfg(test)]
mod jump_tests {
    use super::*;

    fn row(id: &str) -> Message {
        serde_json::from_value(serde_json::json!({ "conversation_id": "c", "message_id": id, "text": "hi" })).expect("a message")
    }

    #[test]
    fn a_jump_in_a_group_dm_searches_the_group_not_the_channel() {
        let (mls, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut st = Shared { panel: Panel::Messages, mls: Some(mls), ..Default::default() };
        st.dm_open = Some("g".into());
        st.state.messages = vec![row("channel")];
        st.state.cache.insert("g".into(), vec![row("group")]);
        let ids = |rows: Option<&[Message]>| rows.map(|r| r.iter().map(|m| m.message_id.clone()).collect::<Vec<_>>());
        assert_eq!(ids(jump_rows(&st, true)), Some(vec!["group".to_string()]));
        assert_eq!(ids(jump_rows(&st, false)), Some(vec![]), "a 1:1 with no archive yet isn't the channel either");
        st.panel = Panel::default();
        assert_eq!(ids(jump_rows(&st, true)), None);
    }
}

#[cfg(test)]
mod fetch_refused_tests {
    use super::*;

    #[test]
    fn a_refused_page_lets_scrolling_ask_again() {
        let mut st = Shared::default();
        (st.loading_older, st.loading_newer) = (true, true);
        fetch_refused(&mut st);
        assert!(!st.loading_older && !st.loading_newer);
    }
}

#[cfg(test)]
mod carry_tests {
    use super::*;

    #[test]
    fn a_background_servers_toast_and_denial_reach_the_active_one() {
        let (mut from, mut to) = (Shared::default(), Shared::default());
        toasts::push(&mut from, toasts::line("approve-ask-Mac", "A Mac wants to be approved", toasts::Tone::Plain, now_ms()));
        from.pairing.denied = true;
        show_app_wide(&mut to, take_app_wide(&mut from));
        assert!(from.toasts.is_empty() && !from.pairing.denied);
        assert_eq!(to.toasts.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["approve-ask-Mac"]);
        assert!(to.pairing.denied);
    }
}

#[cfg(test)]
mod retarget_tests {
    use super::{retarget, unit};
    use std::collections::HashMap;

    #[test]
    fn a_member_with_no_report_targets_silence() {
        let levels = HashMap::from([(7, -20.0)]);
        assert_eq!(retarget(&levels, None), 0.0);
        assert_eq!(retarget(&levels, Some(8)), 0.0);
        assert_eq!(retarget(&levels, Some(7)), unit(-20.0));
    }
}

fn scroll_key(host: &str, open: &str) -> String {
    format!("{host}\u{1f}{open}")
}

#[cfg(test)]
mod avatar_tests {
    use super::Shared;

    #[test]
    fn a_discord_voice_seat_shows_its_discord_picture() {
        let roster = vec![("discord-voice:discord:7".to_string(), serde_json::json!({ "serverUserId": "discord:7", "discord": { "name": "K", "avatarId": "lp-7" } }))];
        let st = Shared {
            state: gryt_session::state::ServerState { roster, file_access: gryt_core::files::Access::Token("t".into()), ..Default::default() },
            host: "h".into(),
            ..Default::default()
        };
        assert!(st.avatar_url("discord:7").is_some_and(|u| u.contains("/api/link-preview/image/lp-7")));
        assert_eq!(st.avatar_url("someone"), None);
    }
}

#[cfg(test)]
mod voice_down_tests {
    use super::{fail_call, rejoin, toasts, Rejoin, Shared};
    use gryt_core::voice_lifecycle::Connection;

    #[test]
    fn a_join_without_a_voice_engine_fails_in_the_open_and_offers_a_retry() {
        let mut st = Shared { voice_deadline: Some(1), ..Default::default() };
        fail_call(&mut st, "v");
        assert_eq!((st.in_voice.as_deref(), st.voice_state, st.voice_deadline), (Some("v"), Connection::Failed, None));
        let toast = st.toasts.iter().find(|t| t.id == "voice-engine").expect("a toast");
        assert_eq!((toast.tone, toast.action.as_ref().map(|a| &a.1)), (toasts::Tone::Bad, Some(&toasts::Action::RetryVoice)));
        assert_eq!(toasts::voice_down(0, true).action.map(|a| a.1), Some(toasts::Action::Restart));
    }

    #[test]
    fn a_reconnect_with_no_voice_engine_fails_the_call_instead_of_asking_for_a_seat() {
        let mut st = Shared::default();
        assert_eq!(rejoin(&mut st, Some("v"), true), Rejoin::Failed);
        assert_eq!((st.in_voice.as_deref(), st.voice_state), (Some("v"), Connection::Failed));
        st.toasts.clear();
        assert_eq!(rejoin(&mut st, None, true), Rejoin::Nothing);
        assert!(st.toasts.is_empty());
        assert_eq!(rejoin(&mut st, None, false), Rejoin::Ask("v".into()));
        assert_eq!(rejoin(&mut Shared::default(), None, true), Rejoin::Nothing);
    }
}
