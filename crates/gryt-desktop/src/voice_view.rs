//! `VoiceView.tsx`: the call panel, which is what the voice view actually is.
//!
//! This port drew the tiles as a band above the chat. The real one is a panel
//! beside it, at a width the grip sets, with its own header and its own
//! controls floating over the grid. The band was the grid with nothing around
//! it, so the panel is this row and the band is gone.
//!
//!
//! Geometry. The panel is `--gryt-neutral-3` at `--gryt-radius-lg` with
//! `p-3`. The header is `h-10 shrink-0 items-baseline gap-2.5 px-2 pt-2`,
//! with the channel name at 17px weight 800 and the count at 13px on
//! `--gryt-muted`, then the text-chat button on the end. The alone-in-call
//! bar is `mb-2 px-3 py-2 text-xs` on `--gryt-neutral-4` under
//! `--gryt-neutral-11`, with Stay in the call on the right. The grid takes
//! `GRID_PADDING` all round and `CONTROLS_HEIGHT` at the bottom, because the
//! bar floats over it and a full-height tile would put a name behind the mute
//! button. The bar itself reaches 12px past the panel's padding on each side,
//! since at preset 1 it needs 334 of its 352.
//!
//! Both tile rules are here. `voiceTileLayout` is `"bento"` out of the box, so
//! that is what the panel draws unless `tiles meet` says otherwise on the
//! debug socket, and the `meet` grid stays for the setting that picks it.
//!
//! Three things are not here, each with a row of its own.
//! `FocusedVideoView`, screen shares and the dnd-kit reordering. And
//! `Controls` is `packages/webRTC`'s, so the bar here carries the three
//! buttons this client already has rather than the camera and share
//! controls.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::theme::{rgb, rgba};

use crate::{icons, images, theme as t, ui, voice_layout, Client, Shared};

/// `visibleClients`: whoever the roster puts in this channel, one tile a person, and your own
/// while you're joining it. Gryt keys tiles by socket, so two of your devices would be two.
pub fn in_channel(roster: &gryt_core::held_presence::Roster, channel: &str, joining: Option<&str>, me: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (_, client) in roster {
        if client.get("voiceChannelId").and_then(serde_json::Value::as_str) != Some(channel) {
            continue;
        }
        if let Some(user) = client.get("serverUserId").and_then(serde_json::Value::as_str).filter(|u| !u.is_empty())
            && !ids.iter().any(|i| i == user)
        {
            ids.push(user.to_string());
        }
    }
    if joining == Some(channel) && !me.is_empty() && !ids.iter().any(|i| i == me) {
        ids.push(me.to_string());
    }
    ids
}

/// `useIdle`: three seconds with no pointer or key, while the call is fullscreen.
pub const IDLE_MS: i64 = 3000;
static LAST_INPUT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Any pointer or key input. In fullscreen it also asks for the frame that fades the chrome.
pub fn touched(fullscreen: bool) {
    let now = crate::now_ms();
    LAST_INPUT.store(now, std::sync::atomic::Ordering::Relaxed);
    if fullscreen {
        crate::redraw_at(Some((now + IDLE_MS + 20) as f64));
    }
}

pub fn idle(view: &Shared) -> bool {
    view.voice_fullscreen && crate::now_ms() - LAST_INPUT.load(std::sync::atomic::Ordering::Relaxed) >= IDLE_MS
}

/// `FullscreenLabel`: top left, which call this is and how to leave.
fn fullscreen_label(channel_name: &str, server: &str, people: usize, shown: f32) -> AnyElement {
    div()
        .absolute()
        .left(px(20.0))
        .top(px(20.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .rounded_full()
        .px(px(14.0))
        .py(px(6.0))
        .text_size(px(13.0))
        .text_color(rgb(t::TEXT))
        .bg(rgba(0x111318d9))
        .opacity(shown)
        .child(div().size(px(8.0)).rounded_full().bg(rgb(t::SUCCESS_9)))
        .child(div().font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(crate::emoji::shortcodes(channel_name).into_owned()))
        .child(div().text_color(rgb(t::MUTED)).child(format!("{server} \u{b7} {}", gryt_core::voice_call::people_line(people))))
        .child(div().text_color(rgb(t::MUTED)).child("Esc to exit"))
        .into_any_element()
}

/// A row the panel draws a tile for.
#[derive(Clone)]
struct Tile {
    id: String,
    name: String,
    worn: Option<String>,
    level: f32,
    muted: bool,
    deafened: bool,
    rtt: Option<f32>,
    /// The camera's picture, by its underlay id, while it's on.
    camera: Option<u64>,
}

/// Track 0 of the own video transport, where a camera goes.
const CAMERA_TRACK: u8 = 0;

/// Whether `id` has a camera on: ours from the capture, anyone else's from `cameraEnabled`.
fn camera_on(view: &Shared, id: &str) -> bool {
    if id == view.me {
        #[cfg(target_os = "macos")]
        return crate::camera::running();
        #[cfg(not(target_os = "macos"))]
        return false;
    }
    view.clients.iter().any(|c| c.server_user_id == id && c.has_joined_channel && c.camera_enabled)
}

/// Where `id`'s camera shows from, watching it while it's on and letting it go when it's off.
pub(crate) fn camera_underlay(view: &Shared, id: &str) -> Option<u64> {
    let on = camera_on(view, id);
    if id == view.me {
        let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, CAMERA_TRACK);
        #[cfg(target_os = "macos")]
        {
            let (x, y) = crate::face::local();
            crate::video_presenter::set_framing(own, x, y);
        }
        return on.then_some(own);
    }
    if on != crate::share_ui::is_watched(id, CAMERA_TRACK) {
        crate::share_ui::set_watched(id, CAMERA_TRACK, on);
    }
    let underlay = on.then(|| crate::video_receive::sender_of(id).map(|s| crate::video_receive::underlay_of(s, CAMERA_TRACK))).flatten();
    #[cfg(target_os = "macos")]
    if let (Some(u), Some((x, y))) = (underlay, view.framing.get(id)) {
        crate::video_presenter::set_framing(u, *x, *y);
    }
    underlay
}

thread_local!(static IN_POPOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// `inPopout`: set only while the popout window draws, so the layout helpers below see it.
fn in_popout() -> bool {
    IN_POPOUT.get()
}

/// The call as the popout window draws it: no header, padding or bar, and everyone laid out.
pub fn popout_panel(view: &Shared, width: f32, height: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    IN_POPOUT.set(true);
    let panel = panel(view, view.in_voice.as_deref(), width, height, false, cx);
    IN_POPOUT.set(false);
    panel
}

/// `channel_id` is the channel the panel is for. Beside the chat that is
/// whatever is open; in the sheet it is the call this device is in, which is
/// the whole point of the sheet — you press it from somewhere else.
pub fn panel(
    view: &Shared,
    channel_id: Option<&str>,
    width: f32,
    // The box the panel has to fill: the row's own height beside the chat,
    // and the sheet's 75% inside one.
    height: f32,
    gutter: bool,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let open = channel_id?;
    let channel = view.channels.iter().find(|c| c.id == open)?;
    if channel.kind != "voice" {
        return None;
    }
    // `orderedItems` then `prioritisedPeople`: what a drag put where,
    // filtered to who is here, then video first. Both stable, so a drag
    // holds within a rank and not across one.
    let present = in_channel(&view.roster, open, view.in_voice.as_deref(), &view.me);
    let order = gryt_core::voice_order::ordered(&view.tile_order, &present);
    let order = gryt_core::voice_order::prioritise(&order, |id| {
        let sharing = view.clients.iter().any(|c| c.server_user_id == id && c.screen_share_enabled);
        if camera_on(view, id) || sharing { gryt_core::voice_order::Rank::Live } else { gryt_core::voice_order::Rank::Plain }
    });
    let here: Vec<Tile> = order
        .iter()
        .filter_map(|id| view.members.iter().find(|m| &m.id == id))
        .map(|m| {
            // Your own state is local and goes out before the server echoes it back.
            let (muted, deafened) = if m.id == view.me {
                (view.muted, view.deafened)
            } else {
                view.clients
                    .iter()
                    .find(|c| c.server_user_id == m.id && c.has_joined_channel)
                    .map_or((false, false), |c| (c.is_muted, c.is_deafened))
            };
            // Others: their measured round trip. Yourself: the engine's own round trip to the SFU.
            let rtt = crate::debug_overlay::SHOW_PEER_LATENCY
                .load(std::sync::atomic::Ordering::Relaxed)
                .then(|| if m.id == view.me { crate::call_stats::rtt().map(|r| r as f32) } else { view.peer_rtt.get(&m.id).copied() })
                .flatten();
            Tile { id: m.id.clone(), name: m.name.clone(), worn: m.worn.clone(), level: m.level, muted, deafened, rtt, camera: camera_underlay(view, &m.id) }
        })
        .collect();
    let mut shares = shares_here(view, open, &order);
    // `displayItems`: what's popped out leaves the grid until its window closes.
    let out = crate::video_popout::popped();
    shares.retain(|s| !out.contains(&s.id));
    let tiles: Vec<Tile> = here.iter().filter(|m| !out.contains(&camera_focus_id(&m.id))).cloned().collect();
    let connected = view.in_voice.as_deref() == Some(open);
    let (fullscreen, hidden) = (view.voice_fullscreen, idle(view));
    // `transition-opacity duration-300` on the label and motion's opacity tween on the bar.
    let shown = crate::call_motion::fade("voice-chrome", !hidden, 300.0, crate::now_ms(), |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p));
    let popout = in_popout();

    // `VoiceViewSkeleton`: asked for a seat and not in yet, so the tiles have
    // nobody to draw but are about to.
    let body = if here.is_empty() && connected {
        crate::skeletons::voice_view()
    } else if here.is_empty() {
        empty(connected)
    } else {
        grid(view, &tiles, &shares, if gutter { width - GUTTER_WIDTH } else { width }, height, cx)
    };

    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(width))
            .h_full()
            // `paddingRight: 16` while the chat is beside it. No chat at
            // 100%, so no gap to keep for one.
            .when(gutter, |d| d.pr_4())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .h_full()
                    .w_full()
                    .when(!popout, |d| d.p_3())
                    .when(!fullscreen && !popout, |d| d.rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_3)))
                    .when(fullscreen, |d| d.bg(rgb(t::NEUTRAL_1)))
                    .map(|d| {
                        if popout {
                            d
                        } else if fullscreen {
                            let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
                            d.child(fullscreen_label(&channel.name, &server, here.len(), shown))
                        } else {
                            d.child(header(view, &channel.name, here.len(), cx))
                        }
                    })
                    .children(alone_bar(view, cx))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(body)
                            .children((connected && !popout).then(|| bar(view, width >= CORNER_FULLSCREEN_MIN, shown, cx))),
                    ),
            )
            .into_any_element(),
    )
}

fn header(
    view: &Shared,
    channel_name: &str,
    people: usize,
    cx: &mut Context<Client>,
) -> AnyElement {
    let _ = view;
    div()
        .flex()
        .flex_none()
        .h(px(40.0))
        .items_baseline()
        .gap(px(10.0))
        .overflow_hidden()
        .px_2()
        .pt_2()
        .child(
            div()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(17.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                .text_color(rgb(t::TEXT))
                .child(crate::emoji::shortcodes(channel_name).into_owned()),
        )
        .child(
            div()
                .flex_1()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .text_color(rgb(t::MUTED))
                .child(gryt_core::voice_call::people_line(people)),
        )
        // `onShowChat` swaps the call for its channel's text chat where the
        // two cannot share the middle. Here the chat is always beside it, so
        // there is nothing to swap to, and this takes the grip's click
        // instead: preset 1, preset 2, full, hidden, round again. The grip is
        // a drag handle on the panel's edge and is its own row.
        .child(
            ui::icon_button("voice-grip", ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label("Voice view size")
                .flex_none()
                .child(icons::icon(icons::CORNERS_OUT_FILL, 16.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.cycle_voice_stop(ROOM);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// `useAloneInCall`'s warning. Nothing above `WARN_SECONDS`, so the bar is
/// absent rather than empty for most of the wait.
fn alone_bar(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let left = view.alone_countdown?;
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_3()
            .mb_2()
            .px_3()
            .py_2()
            .rounded(px(4.0))
            .bg(rgb(t::NEUTRAL_4))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::NEUTRAL_11))
            // The line wraps rather than pushing the button off the edge:
            // at preset 1 the panel is 352 and the sentence does not fit on
            // one line.
            .child(
                div()
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .child(gryt_core::voice_call::alone_line(left)),
            )
            .child(
                ui::button("voice-stay", ui::Tone::Ghost, ui::Size::XSmall)
                    .flex_none()
                    .child(gryt_core::voice_call::STAY_LABEL)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.stay_in_call();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

fn empty(connected: bool) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .w_full()
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgba(0xffffff99))
                .child(if connected {
                    "You are the only one here"
                } else {
                    "Nobody is in this channel"
                }),
        )
        .into_any_element()
}

/// The middle area the call and the chat share, which the real client
/// measures with a `ResizeObserver`. A GPUI tree is built before it is laid
/// out, so both of these are the window's own numbers walked across the row:
/// `p-4` either side, the rail at a medium icon button's 40, `gap-4` three
/// times, and the channel column and the member list at `SIDEBAR_WIDTH`.
const RAIL: f32 = 40.0;
const GUTTER: f32 = 16.0;

/// Where the middle starts, which is what a pointer's x is measured against.
pub const MIDDLE_LEFT: f32 = GUTTER + RAIL + GUTTER + 200.0 + GUTTER;

pub const ROOM: i64 =
    (1282.0 - MIDDLE_LEFT - GUTTER - 200.0 - GUTTER) as i64;

/// The panel's height is not known while the tree is built, so this is the row's at a 1600x900 window:
/// the client area under the titlebar less the app's `p-4` gutters, as measured on Gryt.
pub const WINDOW_HEIGHT: f32 = 832.0;
/// The panel's own `p-3` above and below, and its 40px header.
const CHROME_ABOVE: f32 = 12.0 + 40.0 + 12.0;

/// How tall the panel is beside the chat, which the grid fills and the grip is centred against.
pub const PANEL_HEIGHT: f32 = WINDOW_HEIGHT;
/// The panel's `pr-4` beside the grip, which the tiles don't get.
const GUTTER_WIDTH: f32 = 16.0;

/// One shared window in the call: `screenItems` for a remote member.
pub struct ShareTile {
    /// Ours, shown from our own encoder: always on, with no pill and nothing to stop watching.
    own: bool,
    id: String,
    user: String,
    nickname: String,
    name: Option<String>,
    track: u8,
}

/// `gridItems`' screens: every window each member here shares, in the order the people are in.
fn shares_here(view: &Shared, channel: &str, order: &[String]) -> Vec<ShareTile> {
    use gryt_core::screen_items as si;
    let mut out = Vec::new();
    for user in order {
        let Some(client) = view.clients.iter().find(|c| &c.server_user_id == user && c.has_joined_channel && c.voice_channel_id == channel) else {
            continue;
        };
        let nickname = view.members.iter().find(|m| &m.id == user).map(|m| m.name.clone()).unwrap_or_default();
        for i in 0..si::share_count(client) {
            out.push(ShareTile {
                own: *user == view.me,
                id: si::screen_item_id(user, i),
                user: user.clone(),
                nickname: nickname.clone(),
                name: si::share_of(client, i).name,
                track: si::track_of(&si::share_of(client, i), i),
            });
        }
    }
    out
}

/// `VoiceParticipantCard`'s screen half: a card with Watch until watched, then the picture with a way to stop.
/// `screenTitle`: "Your Screen" for ours, the sharer's name for anyone else's, with the window's name when it has one.
fn share_title(s: &ShareTile) -> String {
    match (&s.name, s.own) {
        (Some(n), true) => format!("Your {n}"),
        (None, true) => "Your Screen".to_string(),
        (Some(n), false) => format!("{} \u{b7} {n}", s.nickname),
        (None, false) => format!("{}'s Screen", s.nickname),
    }
}

fn shown(s: &ShareTile) -> bool {
    s.own || crate::share_ui::is_watched(&s.user, s.track)
}

/// Where a share's picture comes from: our own decoder for ours, the hub's sender id for anyone else's.
fn share_underlay(s: &ShareTile) -> Option<u64> {
    let sender = if s.own { Some(crate::video_receive::OWN_SENDER) } else { crate::video_receive::sender_of(&s.user) };
    sender.map(|id| crate::video_receive::underlay_of(id, s.track))
}

fn share_tile(s: &ShareTile, w: f32, h: f32, cx: &mut Context<Client>) -> AnyElement {
    share_tile_view(s, w, h, false, cx)
}

/// A share's tile, drawn from its second view when `second`, so it can sit in the strip under its own focus.
fn share_tile_view(s: &ShareTile, w: f32, h: f32, second: bool, cx: &mut Context<Client>) -> AnyElement {
    let title = share_title(s);
    let watched = shown(s);
    let base = div().relative().flex_none().w(px(w)).h(px(h)).rounded(px(voice_layout::tile_radius(h))).overflow_hidden();
    if !watched {
        let (user, track) = (s.user.clone(), s.track);
        return base
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(rgb(t::NEUTRAL_4))
            .child(icons::icon(icons::MONITOR_ARROW_UP_FILL, 28.0, t::TEXT))
            .child(div().text_size(px(13.0)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(title))
            .child(ui::button(gpui::ElementId::Name(format!("watch-{}", s.id).into()), ui::Tone::Primary, ui::Size::Small).child("Watch").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    crate::share_ui::set_watched(&user, track, true);
                    cx.notify();
                }),
            ))
            .into_any_element();
    }
    let underlay = share_underlay(s);
    let (user, track) = (s.user.clone(), s.track);
    let stats = underlay.and_then(crate::video_receive::stats_of).filter(|st| st.height > 0 && st.fps > 0.0 && !s.own);
    let own = s.own;
    let group: gpui::SharedString = format!("share-{}", s.id).into();
    let (focus_id, bar_id, full_id) = (s.id.clone(), s.id.clone(), s.id.clone());
    let (bar_user, bar_track) = (s.user.clone(), s.track);
    base.id(gpui::ElementId::Name(format!("share-tile-{}", s.id).into()))
        .group(group.clone())
        .bg(rgb(0x000000))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            toggle_focus(&focus_id);
            cx.notify();
        }))
        .when(!in_popout(), |d| {
            let (user, nickname, item, title) = (s.user.clone(), s.nickname.clone(), s.id.clone(), title.clone());
            d.on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                crate::user_menu::open_from_tile(this, e.position, &user, &nickname, Some((item.clone(), title.clone())));
                cx.stop_propagation();
                cx.notify();
            }))
        })
        .children(underlay.map(|id| {
            let id = if second { crate::video_presenter::second_view(id).unwrap_or(id) } else { id };
            crate::video_presenter::video_tile(id, voice_layout::tile_radius(h))
        }))
        .children(underlay.is_none().then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(if s.own { "Starting your screen share\u{2026}".to_string() } else { format!("{} is starting their screen share\u{2026}", s.nickname) })
        }))
        .child(video_card_name(&title))
        .children(stats.as_ref().map(|st| div().absolute().top(px(10.0)).left(px(10.0)).child(quality_pill(&s.id, st, cx))))
        .children(stats.filter(|_| pill_open(&s.id)).map(|st| quality_details(&st)))
        .children((!own).then(|| share_tile_bar(&group, move |cx| {
            crate::share_ui::set_watched(&bar_user, bar_track, false);
            cx.notify();
        }, move |this, window, cx| {
            *FOCUSED.lock().unwrap() = Some(full_id.clone());
            this.set_voice_fullscreen(true, window, cx);
            cx.notify();
        }, &bar_id, crate::video_receive::sender_of(&s.user).map(gryt_core::video_wire::share_audio_id), cx)))
        .when(!own, |d| d.child(
            div()
                .id(gpui::ElementId::Name(format!("stop-watching-{}", s.id).into()))
                .absolute()
                .top(px(10.0))
                .right(px(10.0))
                .size(px(26.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::theme::rgba(0x111318d9))
                .cursor_pointer()
                .child(icons::icon(icons::X, 12.0, 0xffffff))
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    crate::share_ui::set_watched(&user, track, false);
                    cx.notify();
                })),
        ))
        .into_any_element()
}

/// `ON_VIDEO`: drawn over video, so the dark theme's colours in either theme.
const ON_VIDEO_GLASS: u32 = 0x111318cc;
const ON_VIDEO_TEXT: u32 = 0xe0e0e6;
const ON_VIDEO_FPS_BG: u32 = 0x2b2a47;
const ON_VIDEO_FPS: u32 = 0xc3c1ff;

/// Share tiles whose pill has its details open.
static PILLS_OPEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn pill_open(tile: &str) -> bool {
    PILLS_OPEN.lock().unwrap().iter().any(|t| t == tile)
}

/// `StreamQualityPill`: what you're receiving, top left on a share tile. A click shows the details, as hover does in Gryt.
fn quality_pill(tile: &str, st: &crate::video_receive::StreamStats, cx: &mut Context<Client>) -> AnyElement {
    let tile = tile.to_string();
    div()
        .flex()
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(crate::theme::rgba(ON_VIDEO_GLASS))
        .font_family(t::font_mono_semibold())
        .text_size(px(t::TEXT_XS))
        .cursor_pointer()
        .child(div().pl(px(9.0)).pr(px(6.0)).py(px(2.0)).text_color(rgb(ON_VIDEO_TEXT)).child(gryt_core::stream_quality::resolution_label(st.height)))
        .child(div().pl(px(6.0)).pr(px(9.0)).py(px(2.0)).bg(rgb(ON_VIDEO_FPS_BG)).text_color(rgb(ON_VIDEO_FPS)).child(format!("{} fps", st.fps.round() as u32)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                let mut open = PILLS_OPEN.lock().unwrap();
                match open.iter().position(|t| *t == tile) {
                    Some(i) => {
                        open.remove(i);
                    }
                    None => open.push(tile.clone()),
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `qualityDetails`, with how far behind the sender the picture is in place of WebRTC's loss and jitter.
fn quality_details(st: &crate::video_receive::StreamStats) -> AnyElement {
    let ms = |v: Option<f32>| v.map_or("\u{2013}".to_string(), |v| format!("{v:.1} ms"));
    let rows = [
        ("Size", format!("{} \u{d7} {}", st.width, st.height)),
        ("Frame rate", format!("{} fps", st.fps.round() as u32)),
        ("Codec", "H.264".to_string()),
        ("Bitrate", gryt_core::stream_quality::bitrate_label(st.kbps)),
        ("Capture to arrival", ms(st.arrival_ms)),
        ("Decode", ms(Some(st.decode_ms))),
        ("Capture to screen", ms(st.shown_ms)),
        ("Freezes", if st.freezes == 0 { "none".to_string() } else { st.freezes.to_string() }),
    ];
    div()
        .absolute()
        .top(px(36.0))
        .left(px(10.0))
        .p(px(8.0))
        .rounded(px(8.0))
        .bg(crate::theme::rgba(ON_VIDEO_GLASS))
        .flex()
        .gap(px(12.0))
        .text_size(px(t::TEXT_XS))
        .child(div().flex().flex_col().gap(px(2.0)).text_color(rgb(t::NEUTRAL_11)).children(rows.iter().map(|(l, _)| div().child(*l))))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .font_family(t::font_mono())
                .text_color(rgb(ON_VIDEO_TEXT))
                .children(rows.iter().map(|(_, v)| div().child(v.clone()))),
        )
        .into_any_element()
}

/// `focusedStream` for a share: the tile id of the one filling the call, if any.
static FOCUSED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// `FocusedVideoView`'s Escape outside fullscreen. True when a share was focused.
pub fn leave_focus() -> bool {
    FOCUSED.lock().unwrap().take().is_some()
}

/// `HIDE_DELAY_MS`: the focused view's title and controls stay this long after the pointer last moved.
const HIDE_DELAY: std::time::Duration = std::time::Duration::from_millis(2500);
static LAST_MOVE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// One redraw is waiting for the controls to hide; more moves don't queue more.
static HIDE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn controls_shown() -> bool {
    LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < HIDE_DELAY)
}

/// `FocusedStreamInfo`: a watched share, or someone's camera, filling the call.
struct Focus {
    id: String,
    title: String,
    underlay: Option<u64>,
    /// Someone else's share: what Stop watching lets go of.
    stop: Option<(String, u8)>,
    /// The share's sound on the engine, for the volume.
    audio: Option<u32>,
}

fn camera_focus_id(member: &str) -> String {
    format!("camera:{member}")
}

/// `handleFocus`: the item fills the call, or leaves it when it already does.
fn toggle_focus(id: &str) {
    let mut focused = FOCUSED.lock().unwrap();
    *focused = (focused.as_deref() != Some(id)).then(|| id.to_string());
}

/// The focused item while it's still here; a share unwatched or a camera turned off takes the focus with it.
fn focused_item(view: &Shared, here: &[Tile], shares: &[ShareTile]) -> Option<Focus> {
    let mut focused = FOCUSED.lock().unwrap();
    let id = focused.clone()?;
    let camera = here.iter().find(|m| m.camera.is_some() && camera_focus_id(&m.id) == id).map(|m| Focus {
        id: id.clone(),
        title: if m.id == view.me { "Your Camera".to_string() } else { format!("{}'s Camera", m.name) },
        underlay: m.camera,
        stop: None,
        audio: None,
    });
    let found = camera.or_else(|| {
        shares.iter().find(|s| s.id == id && shown(s)).map(|s| Focus {
            id: s.id.clone(),
            title: share_title(s),
            underlay: share_underlay(s),
            stop: (!s.own).then(|| (s.user.clone(), s.track)),
            audio: if s.own { None } else { crate::video_receive::sender_of(&s.user).map(gryt_core::video_wire::share_audio_id) },
        })
    });
    if found.is_none() {
        *focused = None;
    }
    found
}

/// A popped-out item's picture and the share's sound, or None once it has left the call.
pub fn popout_item(view: &Shared, item: &str) -> Option<(Option<u64>, Option<u32>)> {
    let channel = view.in_voice.as_deref()?;
    let present = in_channel(&view.roster, channel, Some(channel), &view.me);
    if let Some(member) = item.strip_prefix("camera:") {
        present.iter().find(|m| *m == member)?;
        return Some((Some(camera_underlay(view, member)?), None));
    }
    let s = shares_here(view, channel, &present).into_iter().find(|s| s.id == item && shown(s))?;
    let audio = if s.own { None } else { crate::video_receive::sender_of(&s.user).map(gryt_core::video_wire::share_audio_id) };
    Some((share_underlay(&s), audio))
}

/// `VideoCard`'s name, bottom left, with the screen mark after it.
fn video_card_name(title: &str) -> AnyElement {
    div()
        .absolute()
        .bottom(px(9.0))
        .left(px(12.0))
        .right(px(12.0))
        .flex()
        .items_center()
        .gap_1()
        .child(div().min_w(px(0.0)).truncate().text_size(px(16.0)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(0xffffff)).child(title.to_string()))
        .child(icons::icon(icons::MONITOR_ARROW_UP_FILL, 10.0, t::SECONDARY_9))
        .into_any_element()
}

/// Each share's slider position, by the id its sound has on the engine. A share left alone isn't here.
static SHARE_VOLUMES: std::sync::Mutex<Option<std::collections::HashMap<u32, u32>>> = std::sync::Mutex::new(None);

pub fn set_share_volume(audio: u32, percent: u32) {
    SHARE_VOLUMES.lock().unwrap().get_or_insert_with(Default::default).insert(audio, percent.min(200));
}

/// The engine gains the share sliders ask for, through `sliderToGain`.
pub fn share_gains() -> Vec<(u32, f32)> {
    let volumes = SHARE_VOLUMES.lock().unwrap();
    volumes.iter().flatten().map(|(id, v)| (*id, gryt_core::sound::slider_to_gain(f64::from(*v), 200.0) as f32)).collect()
}

pub fn share_volume(audio: u32) -> u32 {
    SHARE_VOLUMES.lock().unwrap().as_ref().and_then(|v| v.get(&audio).copied()).unwrap_or(100)
}

/// The slider's id, one per share's sound and place (its tile, the focused view or its popout), kept for as long as the app runs.
pub fn share_slider_id(audio: u32, place: &'static str) -> &'static str {
    static IDS: std::sync::Mutex<Option<std::collections::HashMap<(u32, &'static str), &'static str>>> = std::sync::Mutex::new(None);
    let mut ids = IDS.lock().unwrap();
    ids.get_or_insert_with(Default::default).entry((audio, place)).or_insert_with(|| Box::leak(format!("{place}-volume-{audio}").into_boxed_str()))
}

/// `ShareTileBar`'s hover half: the share's own volume, Stop watching and fullscreen along the bottom,
/// shown while the tile is pointed at.
fn share_tile_bar(
    group: &gpui::SharedString,
    stop: impl Fn(&mut Context<Client>) + 'static,
    fullscreen: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    id: &str,
    audio: Option<u32>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let volume = audio.map(|a| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .child(icons::icon(icons::SPEAKER_HIGH_FILL, 14.0, 0xffffff))
            .child(div().w(px(90.0)).child(crate::display::slider(share_slider_id(a, "share"), share_volume(a), 0, 200, 1, move |c, v| c.set_share_volume(a, v), cx)))
    });
    div()
        .absolute()
        .left(px(10.0))
        .right(px(10.0))
        .bottom(px(44.0))
        .h(px(38.0))
        .px_3()
        .flex()
        .items_center()
        .gap(px(10.0))
        .rounded_full()
        .bg(crate::theme::rgba(0x111318d9))
        .text_size(px(13.0))
        .text_color(rgb(0xffffff))
        .invisible()
        .group_hover(group.clone(), |s| s.visible())
        .children(volume)
        .child(div().flex_1())
        .child(
            div()
                .id(gpui::ElementId::Name(format!("share-bar-stop-{id}").into()))
                .px(px(10.0))
                .py(px(4.0))
                .rounded_full()
                .bg(rgb(t::NEUTRAL_5))
                .text_size(px(t::TEXT_XS))
                .font_weight(gpui::FontWeight::BOLD)
                .cursor_pointer()
                .child("Stop watching")
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    stop(cx);
                })),
        )
        .child(
            div()
                .id(gpui::ElementId::Name(format!("share-bar-full-{id}").into()))
                .flex()
                .cursor_pointer()
                .child(icons::icon(icons::CORNERS_OUT_FILL, 16.0, 0xffffff))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    fullscreen(this, window, cx);
                })),
        )
        .into_any_element()
}

/// The focused share in the strip under it where a stream has one layer (Windows), so it can't draw twice.
fn focused_card(s: &ShareTile, w: f32, h: f32, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(gpui::ElementId::Name(format!("focused-card-{}", s.id).into()))
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(voice_layout::tile_radius(h)))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_4))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icons::icon(icons::MONITOR_ARROW_UP_FILL, 20.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            *FOCUSED.lock().unwrap() = None;
            cx.notify();
        }))
        .into_any_element()
}

/// `FocusedVideoView` and the strip of everyone under it, as VoiceView lays them out while a share or camera is focused.
#[allow(clippy::too_many_arguments)]
fn focused(view: &Shared, here: &[Tile], shares: &[ShareTile], f: Focus, padding: f32, controls: f32, cx: &mut Context<Client>) -> AnyElement {
    const STRIP_W: f32 = 140.0;
    const STRIP_H: f32 = STRIP_W * 9.0 / 16.0;
    let Focus { id: focus_id, title, underlay, stop, audio } = f;
    let shown_now = controls_shown();
    let on = view.voice_fullscreen;
    let icon_button = |id: &str, icon: &'static str| {
        div().id(gpui::ElementId::Name(format!("focused-{id}").into())).role(gpui::Role::Button).flex().p(px(6.0)).rounded(px(t::radius_sm())).cursor_pointer().child(icons::icon(icon, 16.0, 0xffffff))
    };
    let main = div()
        .id("focused-share")
        .group("focused-share")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .rounded(px(if on { 0.0 } else { t::radius_md() }))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            *FOCUSED.lock().unwrap() = None;
            cx.notify();
        }))
        .on_mouse_move(cx.listener(|_, _: &gpui::MouseMoveEvent, _, cx| {
            let was = controls_shown();
            *LAST_MOVE.lock().unwrap() = Some(std::time::Instant::now());
            if !was {
                cx.notify();
            }
            if !HIDE_PENDING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(HIDE_DELAY).await;
                        let left = LAST_MOVE.lock().unwrap().map(|t| HIDE_DELAY.saturating_sub(t.elapsed()));
                        if left.is_none_or(|l| l.is_zero()) {
                            break;
                        }
                        cx.background_executor().timer(left.unwrap()).await;
                        if !controls_shown() {
                            break;
                        }
                    }
                    HIDE_PENDING.store(false, std::sync::atomic::Ordering::Relaxed);
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }))
        .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
            if !*hovered {
                *LAST_MOVE.lock().unwrap() = None;
                cx.notify();
            }
        }))
        .children(underlay.map(|id| crate::video_presenter::video_tile(id, if on { 0.0 } else { t::radius_md() })))
        .child(
            div()
                .absolute()
                .top(px(10.0))
                .left(px(12.0))
                .max_w(gpui::relative(0.6))
                .truncate()
                .text_size(px(t::TEXT_XS))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(0xffffff))
                .when(!shown_now, |d| d.invisible())
                .child(title.clone()),
        )
        .child(
            div()
                .absolute()
                .bottom(px(12.0))
                .right(px(12.0))
                .flex()
                .items_center()
                .gap_2()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(t::radius_md()))
                .bg(crate::theme::rgba(0x000000a6))
                .id("focused-controls")
                .group("focused-controls")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!shown_now, |d| d.invisible().group_hover("focused-controls", |s| s.visible()))
                .children(audio.map(|a| {
                    let at = share_volume(a);
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icon_button("mute", if at > 0 { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }).aria_label(if at > 0 { "Mute stream" } else { "Unmute stream" }).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_share_volume(a, if at > 0 { 0 } else { 100 });
                                cx.notify();
                            }),
                        ))
                        .child(div().w(px(80.0)).child(crate::display::slider(share_slider_id(a, "focused"), at, 0, 200, 1, move |c, v| c.set_share_volume(a, v), cx)))
                }))
                .children(stop.map(|(user, track)| icon_button("stop-watching", icons::EYE_SLASH_FILL).aria_label("Stop watching").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    *FOCUSED.lock().unwrap() = None;
                    crate::share_ui::set_watched(&user, track, false);
                    cx.notify();
                }))))
                .children(underlay.map(|_| {
                    let (item, title) = (focus_id.clone(), title.clone());
                    icon_button("popout", icons::ARROW_SQUARE_OUT_FILL).aria_label("Pop out video").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        *FOCUSED.lock().unwrap() = None;
                        crate::video_popout::open(item.clone(), title.clone(), cx);
                    }))
                }))
                .child(
                    icon_button("fullscreen", if on { icons::CORNERS_IN_FILL } else { icons::CORNERS_OUT_FILL }).aria_label(if on { "Exit fullscreen" } else { "Fullscreen" }).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.set_voice_fullscreen(!on, window, cx);
                            cx.notify();
                        }),
                    ),
                )
                .child(icon_button("minimize", icons::ARROW_LINE_LEFT_FILL).aria_label("Minimize").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    *FOCUSED.lock().unwrap() = None;
                    cx.notify();
                }))),
        );
    let strip = div()
        .id("focused-strip")
        .flex()
        .flex_none()
        .gap(px(8.0))
        .pt(px(8.0))
        .px(px(3.0))
        .pb(px(3.0))
        .overflow_x_scroll()
        .children(here.iter().map(|m| {
            if camera_focus_id(&m.id) != focus_id {
                return tile(view, m, STRIP_W, STRIP_H, None, cx);
            }
            // The focused camera draws in the strip from its second view; where there's none (Windows), the avatar shows.
            let second = Tile { camera: m.camera.and_then(crate::video_presenter::second_view), ..m.clone() };
            tile(view, &second, STRIP_W, STRIP_H, None, cx)
        }))
        .children(shares.iter().map(|s| match (s.id == focus_id, share_underlay(s).and_then(crate::video_presenter::second_view)) {
            (true, None) => focused_card(s, STRIP_W, STRIP_H, cx),
            (focused, _) => share_tile_view(s, STRIP_W, STRIP_H, focused, cx),
        }));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .pt(px(padding))
        .px(px(padding))
        .pb(px(controls))
        .child(main)
        .child(strip)
        .into_any_element()
}

fn grid(
    view: &Shared,
    here: &[Tile],
    shares: &[ShareTile],
    width: f32,
    height: f32,
    cx: &mut Context<Client>,
) -> AnyElement {
    let popout = in_popout();
    let box_h = if popout { height } else { (height - CHROME_ABOVE).max(0.0) };
    let (usable_w, area_h, padding, controls) =
        voice_layout::grid_area(if popout { width } else { width - 24.0 }, box_h, popout);
    // `gridCapacity` is asked even under bento, which is the one place the
    // two rules meet: how many tiles fit is decided by the grid search and
    // then handed to the packer.
    let large = view.tile_layout == TileLayout::Large;
    let capacity = voice_layout::grid_capacity(usable_w, area_h, here.len(), large);
    let slots = voice_layout::plan_slots(here.len(), capacity, in_popout());

    if let Some(f) = focused_item(view, here, shares) {
        return focused(view, here, shares, f, padding, controls, cx);
    }
    if view.tile_layout == TileLayout::Bento {
        return bento(view, here, shares, &slots, usable_w, area_h, padding, controls, cx);
    }
    if !shares.is_empty() && usable_w > 0.0 && area_h > 0.0 {
        return share_grid(view, here, shares, usable_w, area_h, padding, controls, large, cx);
    }

    // `isHeroPip`: two people, nothing shared, so the one you are talking to
    // gets the stage and you get the corner. Not under bento, which packs
    // them itself.
    if slots.laid_out == 2 && here.len() == 2 && shares.is_empty() && view.two_person == TwoPerson::Hero {
        return hero_pip(view, here, usable_w, area_h, padding, controls, cx);
    }

    let layout = voice_layout::compute_grid_layout(usable_w, area_h, slots.laid_out, large);
    let mut faces = here.iter().take(slots.visible);
    let rows: Vec<AnyElement> = layout
        .rows
        .iter()
        .map(|row| {
            div()
                .flex()
                .justify_center()
                .gap(px(voice_layout::GRID_GAP))
                .h(px(row.height))
                .children((0..row.count).map(|_| match faces.next() {
                    Some(m) => tile(view, m, row.width, row.height, None, cx),
                    None => overflow(slots.hidden, row.width, row.height),
                }))
                .into_any_element()
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .items_center()
        .justify_center()
        .gap(px(voice_layout::GRID_GAP))
        .overflow_hidden()
        .pt(px(padding))
        .px(px(padding))
        .pb(px(controls))
        .children(rows)
        .into_any_element()
}

/// `voiceTileLayout`. Bento out of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileLayout {
    #[default]
    Bento,
    Meet,
    Large,
}

/// `voiceTwoPersonLayout`: what a one-to-one call does under the grids.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TwoPerson {
    #[default]
    Hero,
    Equal,
}

/// `computeBentoLayout` over the same slots the grid would take. Every tile
/// here is an avatar: a camera needs a live video track and a share needs a
/// picture, and neither is wired in this client yet, so the kinds that carry
/// weight never appear. What the rule still decides is the packing — rows of
/// different sizes rather than one box per row.
/// `computeShareLayout` at work: a strip of people above the shares at stage proportions, the shares above
/// the grid in a sidebar.
#[allow(clippy::too_many_arguments)]
fn share_grid(
    view: &Shared,
    here: &[Tile],
    shares: &[ShareTile],
    usable_w: f32,
    area_h: f32,
    padding: f32,
    controls: f32,
    large: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    use voice_layout::{GRID_GAP, ShareOrientation};
    let layout = voice_layout::compute_share_layout(usable_w, area_h, 16.0 / 9.0);
    let (pw, ph) = layout.participants;
    let capacity = match layout.orientation {
        ShareOrientation::StripAbove => voice_layout::SHARE_STRIP_MAX_SLOTS,
        ShareOrientation::ShareAbove => voice_layout::grid_capacity(pw, ph, here.len(), large),
    };
    let slots = voice_layout::plan_slots(here.len(), capacity, in_popout());
    let mut faces = here.iter().take(slots.visible);
    let rows: Vec<AnyElement> = match layout.orientation {
        ShareOrientation::StripAbove => {
            let n = slots.laid_out.max(1);
            let tile_w = (pw - (n as f32 - 1.0) * GRID_GAP) / n as f32;
            vec![div()
                .flex()
                .justify_center()
                .gap(px(GRID_GAP))
                .h(px(ph))
                .children((0..n).map(|_| match faces.next() {
                    Some(m) => tile(view, m, tile_w, ph, None, cx),
                    None => overflow(slots.hidden, tile_w, ph),
                }))
                .into_any_element()]
        }
        ShareOrientation::ShareAbove => voice_layout::compute_grid_layout(pw, ph, slots.laid_out, large)
            .rows
            .iter()
            .map(|row| {
                div()
                    .flex()
                    .justify_center()
                    .gap(px(GRID_GAP))
                    .h(px(row.height))
                    .children((0..row.count).map(|_| match faces.next() {
                        Some(m) => tile(view, m, row.width, row.height, None, cx),
                        None => overflow(slots.hidden, row.width, row.height),
                    }))
                    .into_any_element()
            })
            .collect(),
    };
    let (sw, sh) = layout.share;
    let strip_above = layout.orientation == ShareOrientation::StripAbove;
    let share_row = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(GRID_GAP))
        .when(strip_above, |d| d.flex_1().min_h(px(0.0)))
        .when(!strip_above, |d| d.h(px(sh)).flex_none())
        .children(shares.iter().map(|s| share_tile(s, sw, sh, cx)));
    let people = div().flex().flex_col().gap(px(GRID_GAP)).children(rows);
    let (first, second) = if strip_above { (people.into_any_element(), share_row.into_any_element()) } else { (share_row.into_any_element(), people.into_any_element()) };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(GRID_GAP))
        .overflow_hidden()
        .pt(px(padding))
        .px(px(padding))
        .pb(px(controls))
        .child(first)
        .child(second)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn bento(
    view: &Shared,
    here: &[Tile],
    shares: &[ShareTile],
    slots: &voice_layout::Slots,
    usable_w: f32,
    area_h: f32,
    padding: f32,
    controls: f32,
    cx: &mut Context<Client>,
) -> AnyElement {
    use gryt_core::bento_layout as bento;
    let mut items: Vec<bento::Item> = here
        .iter()
        .take(slots.visible)
        .map(|m| bento::Item {
            id: m.id.clone(),
            kind: bento::Kind::Avatar,
            ratio: None,
        })
        .collect();
    // A share is `kind: share` once it's watched, and an avatar-sized card until then.
    items.extend(shares.iter().map(|s| bento::Item {
        id: s.id.clone(),
        kind: if shown(s) { bento::Kind::Share } else { bento::Kind::Avatar },
        ratio: None,
    }));
    if slots.hidden > 0 {
        // `OVERFLOW_ITEM_ID`: no client behind it, so it falls through to an
        // avatar tile there too.
        items.push(bento::Item {
            id: OVERFLOW_ITEM_ID.to_string(),
            kind: bento::Kind::Avatar,
            ratio: None,
        });
    }
    let rects = bento::compute(
        &items,
        usable_w as f64,
        area_h as f64,
        voice_layout::GRID_GAP as f64,
    );

    div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .pt(px(padding))
        .px(px(padding))
        .pb(px(controls))
        .child(
            div()
                .relative()
                .size_full()
                .children(rects.into_iter().map(|r| {
                    let (w, h) = (r.width as f32, r.height as f32);
                    let inner = match (here.iter().find(|m| m.id == r.id), shares.iter().find(|s| s.id == r.id)) {
                        (Some(m), _) => tile(view, m, w, h, None, cx),
                        (None, Some(s)) => share_tile(s, w, h, cx),
                        (None, None) => overflow(slots.hidden, w, h),
                    };
                    div()
                        .absolute()
                        .left(px(r.x as f32))
                        .top(px(r.y as f32))
                        .child(inner)
                })),
        )
        .into_any_element()
}

/// Not a client id — the "+N" tile standing in for everyone past the cap.
const OVERFLOW_ITEM_ID: &str = "overflow:more";

/// The hero takes a one-tile grid so its shape is the ordinary one, and the
/// PiP anchors to the box rather than to the hero's own corner.
#[allow(clippy::too_many_arguments)]
fn hero_pip(
    view: &Shared,
    here: &[Tile],
    usable_w: f32,
    area_h: f32,
    padding: f32,
    controls: f32,
    cx: &mut Context<Client>,
) -> AnyElement {
    let hero = voice_layout::compute_grid_layout(usable_w, area_h, 1, false);
    let (w, h) = hero
        .rows
        .first()
        .map(|r| (r.width, r.height))
        .unwrap_or((usable_w, area_h));
    div()
        .relative()
        .flex()
        .flex_1()
        .min_h(px(0.0))
        .items_center()
        .justify_center()
        .pt(px(padding))
        .px(px(padding))
        .pb(px(controls))
        .child(tile(view, &here[0], w, h, None, cx))
        .child(
            div()
                .absolute()
                .right(px(voice_layout::PIP_INSET))
                .bottom(px(voice_layout::PIP_INSET + controls))
                .child(tile(
                    view,
                    &here[1],
                    voice_layout::PIP_WIDTH,
                    voice_layout::PIP_HEIGHT,
                    Some(voice_layout::PIP_RADIUS),
                    cx,
                )),
        )
        .into_any_element()
}

/// What a drag carries. `useSortable`'s id, as its own type so a drop
/// listener only ever sees a tile.
#[derive(Clone, Debug)]
pub struct TileDrag {
    pub id: String,
}

/// The thing that follows the pointer.
///
/// dnd-kit does not have one: `SortableParticipant` moves the element itself
/// with a transform at `opacity: 0.85` and a `0 8px 24px rgba(0,0,0,0.35)`
/// shadow. GPUI draws a separate view instead and leaves the source where it
/// is, so this is that card at the same opacity and shadow, and the source
/// tile is dimmed to match.
#[derive(Clone)]
pub struct Ghost {
    name: String,
    colour: u32,
    initial: String,
    width: f32,
    height: f32,
    radius: f32,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let avatar = voice_layout::avatar_size_for_height(self.height);
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .rounded(px(self.radius))
            .bg(rgb(0x000000))
            .opacity(0.85)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .size(px(avatar))
                    .rounded(px(avatar / 2.0))
                    .bg(rgb(self.colour))
                    .text_size(px(avatar * 0.4))
                    .text_color(rgb(t::ON_ACCENT))
                    .child(self.initial.clone()),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(9.0))
                    .left(px(12.0))
                    .text_size(px(16.0))
                    .font_family(t::font_body_medium())
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(0xffffff))
                    .child(self.name.clone()),
            )
    }
}

/// `VoiceParticipantCard`: a black box at `tileRadius(height)` with the
/// avatar centred and the name at `bottom: 9, left: 12`. Whoever is speaking
/// gets a 2.5px `--gryt-accent-9` ring drawn inside the tile rather than
/// outside it, because the tile fills its cell and an outline drawn outside
/// lands in the gap.
/// One disc per 8px of radius, so a fullscreen tile shows no rings, from 24 up to 96.
fn glow_steps(reach: f32) -> usize {
    ((reach / 8.0).round() as usize).clamp(24, 96)
}

/// `MutedBadge`: top right, a step darker than the tile, at 28px on a tile 170px or taller.
fn muted_badge(tint: &gryt_core::tile_tint::TileTint, deafened: bool, h: f32) -> AnyElement {
    let size = if h >= 170.0 { 28.0 } else { 20.0 };
    let bg = gpui::hsla(
        (tint.hue / 360.0) as f32,
        ((tint.sat - 3.0).min(100.0).round() / 100.0) as f32,
        ((tint.light * 0.62).round() / 100.0) as f32,
        1.0,
    );
    let icon = if deafened { icons::SPEAKER_SLASH_FILL } else { icons::MICROPHONE_SLASH_FILL };
    div()
        .absolute()
        .top(px(12.0))
        .right(px(12.0))
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .child(icons::icon(icon, (size * 0.55_f32).round(), 0xffffff))
        .into_any_element()
}

fn tile(
    view: &Shared,
    m: &Tile,
    w: f32,
    h: f32,
    radius: Option<f32>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let speaking = m.level > 0.25;
    let avatar = voice_layout::avatar_size_for_height(h);
    let corner = radius.unwrap_or_else(|| voice_layout::tile_radius(h));
    let dragging = view.dragging.as_deref() == Some(m.id.as_str());
    let ghost = Ghost {
        name: m.name.clone(),
        colour: t::tile_colour(&m.id),
        initial: t::initial(&m.name),
        width: w,
        height: h,
        radius: corner,
    };
    let (drag_id, drop_id) = (m.id.clone(), m.id.clone());
    let held = view.drag_handle.clone();
    // `tileTint`, from the nickname the avatar is drawn from. The port's members carry no avatarColor.
    let tint = gryt_core::tile_tint::tile_tint(&m.name, None, Some((Some(&m.name), m.worn.as_deref())));
    let hsl = |s: f64, l: f64| gpui::hsla((tint.hue / 360.0) as f32, (s / 100.0) as f32, (l / 100.0) as f32, 1.0);
    let edge = hsl((tint.sat + 7.0).min(100.0), (tint.light * 0.48).round());
    // `radial-gradient(circle at 50% 42%, centre, edge 75%)`. GPUI has no radial gradient, so it's
    // `glow_steps` discs; disc k from the outside at 1/(N-k+1) makes the blend linear in the radius.
    let reach = 0.75 * ((w * 0.5).powi(2) + (h * 0.58).powi(2)).sqrt();
    let centre = hsl(tint.sat.round(), tint.light.round());
    let (gx, gy) = (w * 0.5, h * 0.42);
    let steps = glow_steps(reach);
    let glow = (1..=steps).map(move |k| {
        let r = reach * (steps - k + 1) as f32 / steps as f32;
        div()
            .absolute()
            .left(px(gx - r))
            .top(px(gy - r))
            .size(px(2.0 * r))
            .rounded_full()
            .bg(gpui::Hsla { a: 1.0 / (steps - k + 1) as f32, ..centre })
    });
    // `speakingRingStyle`: on the avatar, 2px off it, in the person's own hue.
    let ring = div()
        .absolute()
        .top(px(-2.0 - voice_layout::SPEAKING_RING))
        .left(px(-2.0 - voice_layout::SPEAKING_RING))
        .size(px(avatar + 2.0 * (2.0 + voice_layout::SPEAKING_RING)))
        .rounded_full()
        .border(px(voice_layout::SPEAKING_RING))
        // `transition: outline-color 0.1s ease`, timed by itself: the 16ms wake in a call isn't a frame clock.
        .border_color(gpui::Hsla { a: crate::call_motion::fade(&format!("ring-{}", m.id), speaking, 100.0, crate::now_ms(), |p| t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p)), ..hsl(65.0, 68.0) });
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .rounded(px(corner))
        .bg(edge)
        // The source while it is being dragged. dnd-kit puts the 0.85 on the
        // element it is moving; here it is on the one left behind.
        .when(dragging, |d| d.opacity(0.85))
        .children(glow)
        // `SpeakingHalo`: the disc behind the avatar that grows with how
        // loudly somebody is talking. Before the avatar, so it is behind it.
        .child(halo(tint.hue, m.level, avatar))
        .child(div().relative().flex_none().size(px(avatar)).child(
            match crate::owls::designed_for(&m.name, m.worn.as_deref())
                .or_else(|| view.avatar_url(&m.id).and_then(|url| images::cache().get(&url)))
            {
                Some(image) => img(image)
                    .flex_none()
                    .size(px(avatar))
                    .rounded(px(avatar / 2.0))
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .size(px(avatar))
                    .rounded(px(avatar / 2.0))
                    .bg(rgb(t::tile_colour(&m.id)))
                    .text_size(px(avatar * 0.4))
                    .text_color(rgb(t::ON_ACCENT))
                    .child(crate::ui::owl_fill(&m.name))
                    .into_any_element(),
            },
        ).child(ring))
        // The camera covers the tile, over the avatar and under the name and badges.
        .children(m.camera.map(|id| div().absolute().inset_0().rounded(px(corner)).bg(rgb(0x000000)).child(crate::video_presenter::video_tile(id, corner))))
        .children((m.muted || m.deafened).then(|| muted_badge(&tint, m.deafened, h)))
        .child(
            div()
                .absolute()
                .bottom(px(9.0))
                .left(px(12.0))
                .right(px(12.0))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(16.0))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(0xffffff))
                        .child(m.name.clone()),
                )
                // `LatencyBadge`, gone on a tile under `SMALL_TILE_HEIGHT`.
                .children(m.rtt.filter(|_| h >= 110.0).map(|rtt| {
                    let colour = match gryt_core::debug_overlay::latency_level(f64::from(rtt)) {
                        gryt_core::debug_overlay::Level::Low => t::SUCCESS_9,
                        gryt_core::debug_overlay::Level::Warm => t::WARNING_9,
                        gryt_core::debug_overlay::Level::Hot => t::DANGER_9,
                    };
                    div().flex_none().text_size(px(t::TEXT_XS)).text_color(rgb(colour)).child(gryt_core::debug_overlay::latency_label(f64::from(rtt)))
                })),
        )
        // `CallBubbles` over the tile, not over a screen share: a share is
        // not a face and has nobody typing behind it.
        .children(crate::call_bubbles::stack(view, &m.id, w, false, cx))
        .id(gpui::SharedString::from(format!("tile-{}", m.id)))
        .cursor_grab()
        .when(!in_popout(), |d| {
            let (id, name) = (m.id.clone(), m.name.clone());
            let title = if m.id == view.me { "Your Camera".to_string() } else { format!("{}'s Camera", m.name) };
            let popout = m.camera.map(|_| (camera_focus_id(&m.id), title));
            d.on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                crate::user_menu::open_from_tile(this, e.position, &id, &name, popout.clone());
                cx.stop_propagation();
                cx.notify();
            }))
        })
        .when(m.camera.is_some(), |d| {
            let focus = camera_focus_id(&m.id);
            d.on_click(cx.listener(move |_, _, _, cx| {
                toggle_focus(&focus);
                cx.notify();
            }))
        })
        .on_drag(TileDrag { id: drag_id }, move |drag, _at, _window, cx| {
            // No drag-end hook on the source, so this is cleared in `render`
            // off `has_active_drag` rather than when the pointer goes up.
            if let Some(held) = held.upgrade()
                && let Ok(mut st) = held.lock()
            {
                st.dragging = Some(drag.id.clone());
            }
            cx.new(|_| Ghost { ..ghost.clone() })
        })
        // `closestCenter`: whichever tile the pointer is over takes the drop.
        .drag_over::<TileDrag>(|style, _, _, _| style.opacity(0.7))
        .on_drop(cx.listener(move |this, drag: &TileDrag, _, cx| {
            this.reorder_tiles(&drag.id, &drop_id);
            cx.notify();
        }))
        .into_any_element()
}

/// `renderOverflowTile`: a real slot rather than something floating, so the
/// geometry is unchanged. Not sortable there — there is no participant
/// behind it.
fn overflow(hidden: usize, w: f32, h: f32) -> AnyElement {
    let (count, word) = gryt_core::voice_call::overflow_lines(hidden);
    div()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .w(px(w))
        .h(px(h))
        .rounded(px(voice_layout::tile_radius(h)))
        .bg(rgb(t::NEUTRAL_4))
        .child(
            div()
                .text_size(px(20.0))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::NEUTRAL_12))
                .child(count),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_11))
                .child(word),
        )
        .into_any_element()
}

/// The call bar, floating over the bottom of the grid. It reaches 12px past
/// the panel's padding on each side: at preset 1 it needs 334 of its 352.
///
/// `Controls` proper is `packages/webRTC`'s, with the camera and share split
/// buttons and the preset row. These three are what this client can do, at
/// the bar's own size: 44px square, `gap-1.5` between, `--gryt-neutral-5`
/// under 20px glyphs, and the leave button on `--gryt-danger`.
/// `Controls`: the call bar, as `controls.tsx` lays it out.
///
/// `flex flex-wrap items-center justify-center gap-1.5`, 48px targets that
/// wrap and close up under 400px, where an Electron window can go. Every
/// button is `BAR_BUTTON_STYLE`'s 44 square with a 20px glyph.
///
/// The state language is `CallControlButton`'s four: idle rests on
/// `BAR_SOLO_CLASS`'s `--gryt-neutral-5`, off is `--gryt-danger-4` under
/// `--gryt-danger-11`, live is `--gryt-success-6` under `--gryt-success-11`,
/// and blocked is danger text at 60% with a 9px lock in the corner and no
/// press. Leave is the only solid red, so it reads as leaving rather than as
/// another toggle.
///
/// Three things are not here. The camera and the share are their own blocked
/// rows. The split arrows that open `MicMenu` and `HeadsetMenu` go with those
/// menus: a split control exists because there is a menu behind it, so
/// drawing the pill with no arrow would be a shape that means nothing. And
/// `isServerMuted` is an admin's mute, which this client has no event for —
/// the blocked state is ported and reachable from the debug socket.
/// `cornerFullscreen`: the grid has room for the corner button from 424px.
const CORNER_FULLSCREEN_MIN: f32 = 424.0;

fn fullscreen_button(on: bool, cx: &mut Context<Client>) -> AnyElement {
    let toggle = cx.listener(move |this, _, window, cx| {
        this.set_voice_fullscreen(!on, window, cx);
        cx.notify();
    });
    if on {
        // "Leave fullscreen": 44px round, neutral-5, beside the controls.
        div()
            .id("leave-fullscreen")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(44.0))
            .rounded_full()
            .cursor_pointer()
            .bg(rgb(t::NEUTRAL_5))
            .hover(|s| s.bg(rgb(t::NEUTRAL_6)))
            .child(icons::icon(icons::CORNERS_IN_FILL, 18.0, t::NEUTRAL_12))
            .on_mouse_down(MouseButton::Left, toggle)
            .into_any_element()
    } else {
        ui::icon_button("voice-fullscreen", ui::Tone::Neutral, ui::Size::XSmall)
            .aria_label("Fullscreen voice view")
            .child(icons::icon(icons::CORNERS_OUT_FILL, 18.0, t::TEXT))
            .on_mouse_down(MouseButton::Left, toggle)
            .into_any_element()
    }
}

fn bar(view: &Shared, corner: bool, shown: f32, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::call_controls::{control_state, State};
    let (muted, deafened) = (view.muted, view.deafened);
    let mic = control_state(view.server_muted, muted);
    let headset = control_state(view.server_deafened, deafened);
    // `connectedToACall`: the room joined is one of your DMs, looked up rather than read off the id.
    let in_a_call = view
        .in_voice
        .as_deref()
        .is_some_and(|id| crate::dm_feeds::store().all().iter().any(|e| e.conversation.conversation_id == id));
    let fullscreen = view.voice_fullscreen;
    div()
        .absolute()
        .bottom(px(0.0))
        .left(px(-12.0))
        .right(px(-12.0))
        .flex()
        .items_end()
        .justify_center()
        .gap_3()
        .py_3()
        .opacity(shown)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .child({
                    let button = bar_button(
                        "call-mute",
                        if matches!(mic, State::Off | State::Blocked) {
                            icons::MICROPHONE_SLASH_FILL
                        } else {
                            icons::MICROPHONE_FILL
                        },
                        mic,
                        false,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.press_mic();
                            cx.notify();
                        }),
                    );
                    crate::call_devices::split(view, crate::call_devices::Menu::Mic, mic, button, cx)
                })
                .child({
                    let button = bar_button(
                        "call-deafen",
                        if matches!(headset, State::Off | State::Blocked) {
                            icons::SPEAKER_SLASH_FILL
                        } else {
                            icons::SPEAKER_HIGH_FILL
                        },
                        headset,
                        false,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.press_headset();
                            cx.notify();
                        }),
                    );
                    crate::call_devices::split(view, crate::call_devices::Menu::Speaker, headset, button, cx)
                })
                .children({
                    #[cfg(target_os = "macos")]
                    {
                        crate::camera_ui::button(view, view.may_here("share_video"), |id, glyph, state, click| bar_button(id, glyph, state, false, true, click), cx)
                    }
                    #[cfg(not(target_os = "macos"))]
                    None::<AnyElement>
                })
                .children(crate::share_ui::button(view.may_here("share_screen"), cx))
                .child(bar_button(
                    "call-leave",
                    // A call is hung up; a voice channel is only left.
                    if in_a_call { icons::PHONE_DISCONNECT_FILL } else { icons::SIGN_OUT_FILL },
                    State::Idle,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.hang_up();
                        cx.notify();
                    }),
                )),
        )
        .children(fullscreen.then(|| fullscreen_button(true, cx)))
        .children((corner && !fullscreen).then(|| {
            let pop = ui::icon_button("voice-popout", ui::Tone::Neutral, ui::Size::XSmall)
                .aria_label("Pop the call out into its own window")
                .tooltip(ui::tip("Pop out".to_string()))
                .child(icons::icon(icons::ARROW_SQUARE_OUT_FILL, 18.0, t::TEXT))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    crate::call_popout::open(this, cx);
                    cx.notify();
                }));
            div().absolute().right(px(24.0)).bottom(px(20.0)).flex().gap_2().child(pop).child(fullscreen_button(false, cx))
        }))
        .into_any_element()
}

/// A plain call bar button, for controls that live in other modules.
pub fn bar_button_pub(
    id: &'static str,
    glyph: &'static str,
    state: gryt_core::call_controls::State,
    click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    bar_button(id, glyph, state, false, false, click)
}

fn bar_button(
    id: &'static str,
    glyph: &'static str,
    state: gryt_core::call_controls::State,
    leave: bool,
    // Inside a `SplitControl`, where an idle button is a step lighter than the pill.
    split: bool,
    click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    use gryt_core::call_controls::State;
    let (fill, colour) = match (leave, state) {
        (true, _) => (t::DANGER, t::ON_DANGER),
        (false, State::Off) => (t::DANGER_4, t::DANGER_11),
        (false, State::Live) => (t::SUCCESS_6, t::SUCCESS_11),
        // `blocked` keeps the neutral rest fill and only reddens the glyph.
        (false, State::Blocked) => (t::NEUTRAL_5, t::DANGER_11),
        (false, State::Idle) => (if split { t::NEUTRAL_6 } else { t::NEUTRAL_5 }, t::NEUTRAL_12),
    };
    let blocked = !leave && state == State::Blocked;
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.0))
        .rounded(px(22.0))
        .bg(rgb(fill))
        .when(blocked, |d| d.opacity(0.6).cursor_not_allowed())
        .when(!blocked, |d| d.cursor_pointer())
        .child(icons::icon(glyph, 20.0, colour))
        // A 9px padlock in the corner, so the refusal reads without the
        // colour alone having to carry it.
        .children(blocked.then(|| {
            div()
                .absolute()
                .right(px(2.0))
                .bottom(px(2.0))
                .child(icons::icon(icons::LOCK_SIMPLE_FILL, 9.0, t::DANGER_11))
        }))
        .on_mouse_down(MouseButton::Left, click)
        .into_any_element()
}

/// `SpeakingHalo`: a disc the avatar's own size, scaled and faded by how loud
/// somebody is. Never off — at rest it is 18% of the colour, which is what
/// makes it part of the avatar rather than something that appears.
///
/// The colour is `hsl(hue 60% 62%)` there, the tile's own hue from `tileTint`.
pub fn halo(hue: f64, level: f32, avatar: f32) -> AnyElement {
    use gryt_core::speaking;
    let size = avatar * speaking::halo_scale(level);
    div()
        .absolute()
        .flex_none()
        .size(px(size))
        .rounded(px(size / 2.0))
        .bg(gpui::hsla((hue / 360.0) as f32, 0.6, 0.62, 1.0))
        .opacity(speaking::halo_opacity(level))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::in_channel;
    use serde_json::json;

    #[test]
    fn a_channel_shows_only_who_the_roster_puts_in_it() {
        let roster = vec![
            ("s1".to_string(), json!({ "serverUserId": "a", "voiceChannelId": "voice", "hasJoinedChannel": true })),
            ("s2".to_string(), json!({ "serverUserId": "b", "voiceChannelId": "other", "hasJoinedChannel": true })),
            ("s3".to_string(), json!({ "serverUserId": "a", "voiceChannelId": "voice" })),
            ("s4".to_string(), json!({ "serverUserId": "c" })),
        ];
        assert_eq!(in_channel(&roster, "voice", None, "me"), ["a"]);
        assert_eq!(in_channel(&roster, "other", None, "me"), ["b"]);
        assert_eq!(in_channel(&roster, "voice", Some("voice"), "me"), ["a", "me"]);
        assert_eq!(in_channel(&roster, "other", Some("voice"), "me"), ["b"]);
    }
}
