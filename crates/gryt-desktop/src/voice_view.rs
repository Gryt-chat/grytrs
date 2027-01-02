use gryt_core::{trf, trn};
use gryt_core::lang::tr;
use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use crate::{icons, images, theme as t, ui, Client, Shared};
use gryt_core::voice_layout;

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

pub const IDLE_MS: i64 = 3000;
static LAST_INPUT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub fn touched(fullscreen: bool) {
    let now = crate::now_ms();
    LAST_INPUT.store(now, std::sync::atomic::Ordering::Relaxed);
    if fullscreen {
        crate::redraw_at(Some((now + IDLE_MS + 20) as f64));
    }
}

static CURSOR_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Gryt's `cursor: none` while idle. GPUI has no such style, so the OS hides it until the pointer moves, which ends the idle too.
fn hide_cursor_when_idle(hidden: bool) {
    if !hidden || CURSOR_HIDDEN.swap(hidden, std::sync::atomic::Ordering::Relaxed) {
        CURSOR_HIDDEN.store(hidden, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    #[cfg(target_os = "macos")]
    objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true);
    #[cfg(windows)]
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetCursor(None);
    }
}

pub fn idle(view: &Shared) -> bool {
    view.voice_fullscreen && crate::now_ms() - LAST_INPUT.load(std::sync::atomic::Ordering::Relaxed) >= IDLE_MS
}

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
        .child(div().text_color(rgb(t::MUTED)).child(tr("Esc to exit")))
        .into_any_element()
}

#[derive(Clone)]
struct Tile {
    id: String,
    name: String,
    worn: Option<String>,
    level: f32,
    target: f32,
    muted: bool,
    deafened: bool,
    rtt: Option<f32>,
    camera: Option<u64>,
}

const CAMERA_TRACK: u8 = 0;

fn camera_on(view: &Shared, id: &str) -> bool {
    if id == view.me {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        return crate::camera::running();
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        return false;
    }
    let call = view.in_voice.as_deref();
    view.clients.iter().any(|c| c.server_user_id == id && c.has_joined_channel && c.camera_enabled && call == Some(c.voice_channel_id.as_str()))
}

pub(crate) fn watch_call_cameras(view: &Shared) {
    let Some(channel) = view.in_voice.as_deref() else { return };
    for c in view.clients.iter().filter(|c| c.server_user_id != view.me && c.voice_channel_id == channel) {
        let on = c.has_joined_channel && c.camera_enabled;
        if on != crate::share_ui::is_watched(&c.server_user_id, CAMERA_TRACK) {
            crate::share_ui::set_watched(&c.server_user_id, CAMERA_TRACK, on);
        }
    }
}

pub(crate) fn camera_underlay(view: &Shared, id: &str) -> Option<u64> {
    let on = camera_on(view, id);
    if id == view.me {
        let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, CAMERA_TRACK);
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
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
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    if let (Some(u), Some((x, y))) = (underlay, view.framing.get(id)) {
        crate::video_presenter::set_framing(u, *x, *y);
    }
    underlay
}

thread_local!(static IN_POPOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

fn in_popout() -> bool {
    IN_POPOUT.get()
}

pub fn popout_panel(view: &Shared, width: f32, height: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    IN_POPOUT.set(true);
    let panel = panel(view, view.in_voice.as_deref(), width, height, 0.0, cx);
    IN_POPOUT.set(false);
    panel
}

pub fn panel(
    view: &Shared,
    channel_id: Option<&str>,
    width: f32,
    height: f32,
    gutter: f32,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let open = channel_id?;
    let name = match view.channels.iter().find(|c| c.id == open) {
        Some(c) if c.kind == "voice" => c.name.clone(),
        None if view.in_voice.as_deref() == Some(open) => tr("Voice").to_string(),
        _ => return None,
    };
    let failed = view.in_voice.as_deref() == Some(open) && view.voice_state == gryt_core::voice_lifecycle::Connection::Failed;
    let present = in_channel(&view.roster, open, view.in_voice.as_deref().filter(|_| !failed), &view.me);
    let order = gryt_core::voice_order::ordered(&view.tile_order, &present);
    let order = gryt_core::voice_order::prioritise(&order, |id| {
        let sharing = view.clients.iter().any(|c| c.server_user_id == id && c.screen_share_enabled);
        if camera_on(view, id) || sharing { gryt_core::voice_order::Rank::Live } else { gryt_core::voice_order::Rank::Plain }
    });
    let here: Vec<Tile> = order
        .iter()
        .filter_map(|id| view.members.iter().find(|m| &m.id == id))
        .map(|m| {
            let (muted, deafened) = if m.id == view.me {
                (view.muted, view.deafened)
            } else {
                view.clients
                    .iter()
                    .find(|c| c.server_user_id == m.id && c.has_joined_channel)
                    .map_or((false, false), |c| (c.is_muted, c.is_deafened))
            };
            let rtt = crate::debug_overlay::SHOW_PEER_LATENCY
                .load(std::sync::atomic::Ordering::Relaxed)
                .then(|| if m.id == view.me { crate::call_stats::rtt().map(|r| r as f32) } else { view.peer_rtt.get(&m.id).copied() })
                .flatten();
            Tile { id: m.id.clone(), name: m.name.clone(), worn: m.worn.clone(), level: m.level, target: m.target, muted, deafened, rtt, camera: camera_underlay(view, &m.id) }
        })
        .collect();
    let mut shares = shares_here(view, open, &order);
    let out = crate::video_popout::popped();
    shares.retain(|s| !out.contains(&s.id));
    let tiles: Vec<Tile> = here.iter().filter(|m| !out.contains(&camera_focus_id(&m.id))).cloned().collect();
    let connected = view.in_voice.as_deref() == Some(open);
    let (fullscreen, hidden) = (view.voice_fullscreen, idle(view));
    hide_cursor_when_idle(hidden);
    let shown = crate::call_motion::fade("voice-chrome", !hidden, 300.0, crate::now_ms(), |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p));
    let popout = in_popout();
    let page_fills = fullscreen && !popout && browser_is_big() && shares.iter().any(|s| s.browser);

    // Over the chat, the call covers the chat's own button for the servers and channels.

    let body = if here.is_empty() && connected && !failed {
        crate::skeletons::voice_view()
    } else if here.is_empty() {
        empty(connected && !failed)
    } else {
        grid(view, &tiles, &shares, (width - gutter).max(0.0), height, cx)
    };

    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(width))
            .h_full()
            .pr(px(gutter))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .h_full()
                    .w_full()
                    .when(!popout && !page_fills, |d| d.p_3())
                    .when(!popout, |d| d.child(crate::probe::probe(crate::call_devices::VOICE_PANEL)))
                    .when(!fullscreen && !popout, |d| d.rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_3)))
                    .when(fullscreen, |d| d.bg(rgb(t::NEUTRAL_1)))
                    .map(|d| {
                        if popout {
                            d
                        } else if fullscreen {
                            let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
                            d.when(!page_fills, |d| d.child(fullscreen_label(&name, &server, here.len(), shown)))
                        } else {
                            d.child(header(&name, &view.http_base(), here.len(), (connected && !failed && !popout && !corner_fits(view, width)).then(|| crate::shared_browser::call_button(view, true, cx)).flatten()))
                        }
                    })
                    .children(failed.then(|| voice_down_bar(cx)))
                    .children(alone_bar(view, cx))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(body)
                            .children((connected && !popout).then(|| {
                                let controls = bar(view, corner_fits(view, width), if page_fills { 1.0 } else { shown }, cx);
                                // Over a page that fills the screen, the call's buttons only come out from under the pointer.
                                if page_fills { div().id("call-over-page").absolute().bottom_0().left_0().right_0().h(px(voice_layout::CONTROLS_HEIGHT)).opacity(0.0).hover(|s| s.opacity(1.0)).child(controls).into_any_element() } else { controls }
                            })),
                    ),
            )
            .into_any_element(),
    )
}

fn header(channel_name: &str, base: &str, people: usize, browser: Option<AnyElement>) -> AnyElement {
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
                .child(crate::chat::channel_name(channel_name, base, true)),
        )
        .child(
            div()
                .flex_1()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .text_color(rgb(t::MUTED))
                .child(gryt_core::voice_call::people_line(people)),
        )
        .children(browser.map(|b| div().self_center().child(b)))
        .into_any_element()
}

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
            .child(
                div()
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .child(gryt_core::voice_call::alone_line(left)),
            )
            .child(
                ui::button("voice-stay", ui::Tone::Ghost, ui::Size::XSmall)
                    .flex_none()
                    .child(tr(gryt_core::voice_call::STAY_LABEL))
                    .on_release(
                        cx.listener(|this, _, _, cx| {
                            this.stay_in_call();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

fn voice_down_bar(cx: &mut Context<Client>) -> AnyElement {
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
        .bg(rgb(t::DANGER_3))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::DANGER_11))
        .child(div().flex_shrink(1.0).min_w(px(0.0)).child(tr(gryt_core::voice_lifecycle::ENGINE_DOWN)))
        .child(
            ui::button("voice-retry", ui::Tone::Ghost, ui::Size::XSmall)
                .flex_none()
                .child(tr("Try again"))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.retry_voice();
                    cx.notify();
                })),
        )
        .into_any_element()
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
                .text_color(rgb(t::MUTED))
                .child(if connected {
                    tr("You are the only one here")
                } else {
                    tr("Nobody is in this channel")
                }),
        )
        .into_any_element()
}

pub const RAIL: f32 = 40.0;
pub const GUTTER: f32 = 16.0;

pub const MIDDLE_LEFT: f32 = GUTTER + RAIL + GUTTER + 200.0 + GUTTER;

pub const WINDOW_HEIGHT: f32 = 832.0;
const CHROME_ABOVE: f32 = 12.0 + 40.0 + 12.0;

pub const PANEL_HEIGHT: f32 = WINDOW_HEIGHT;

static MEASURED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn panel_height() -> f32 {
    Some(f32::from_bits(MEASURED.load(std::sync::atomic::Ordering::Relaxed))).filter(|h| *h > 0.0).unwrap_or(PANEL_HEIGHT)
}

pub fn measured(panel: AnyElement) -> AnyElement {
    let probe = gpui::canvas(
        // From the top edge and the window, since the panel's own height follows its tiles mid-slide.
        |b, window, _| {
            let h = (f32::from(window.viewport_size().height) - f32::from(b.origin.y) - GUTTER).to_bits();
            if MEASURED.swap(h, std::sync::atomic::Ordering::Relaxed) != h {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    );
    div().relative().flex_none().h_full().child(panel).child(probe.absolute().inset_0()).into_any_element()
}
pub const GUTTER_WIDTH: f32 = 16.0;

#[derive(Clone)]
pub struct ShareTile {
    own: bool,
    id: String,
    user: String,
    nickname: String,
    name: Option<String>,
    track: u8,
    browser: bool,
    sound: bool,
    worn: Option<String>,
}

const BROWSER_ITEM: &str = "browser";

pub fn focus_browser(on: bool) {
    let mut focused = FOCUSED.lock().unwrap();
    if on {
        *focused = Some(BROWSER_ITEM.into());
    } else if focused.as_deref() == Some(BROWSER_ITEM) {
        *focused = None;
    }
}

pub fn browser_is_big() -> bool {
    FOCUSED.lock().unwrap().as_deref() == Some(BROWSER_ITEM)
}

// In a window of its own, or in the popped-out call.
pub fn browser_is_elsewhere() -> bool {
    crate::video_popout::popped().iter().any(|i| i == BROWSER_ITEM) || browser_is_big() && crate::call_popout::is_open()
}

pub fn pop_out_browser(cx: &mut Context<Client>) {
    focus_browser(false);
    crate::video_popout::open(BROWSER_ITEM.into(), tr("Shared browser").into(), cx);
}

// It sits among the people, whatever way they're laid out.
fn browser_person() -> Tile {
    Tile { id: BROWSER_ITEM.into(), name: String::new(), worn: None, level: 0.0, target: 0.0, muted: false, deafened: false, rtt: None, camera: None }
}

fn browser_door(view: &Shared, w: f32, h: f32, cx: &mut Context<Client>) -> AnyElement {
    let can_join = view.in_voice.as_deref().is_some_and(|v| view.browser.is_open_in(v));
    let radius = px(voice_layout::tile_radius(h));
    div().flex_none().w(px(w)).h(px(h)).rounded(radius).overflow_hidden().border_1().border_color(rgb(t::NEUTRAL_6)).child(crate::shared_browser::door(&view.browser, &view.me, browser_owner(view), browser_people(view), can_join, h < 150.0, cx)).into_any_element()
}

fn browser_owner(view: &Shared) -> Option<&str> {
    let owner = view.browser.owner.as_ref()?;
    Some(view.members.iter().find(|m| &m.id == owner).map_or(tr("Someone"), |m| m.name.as_str()))
}

fn browser_others(view: &Shared, here: &[Tile]) -> Vec<crate::shared_browser::Other> {
    let b = &view.browser;
    let others = here.iter().filter(|t| t.id != view.me && t.id != b.host).filter_map(|t| view.members.iter().find(|m| m.id == t.id));
    others.map(|m| crate::shared_browser::Other { id: m.id.clone(), who: person(view, m), access: b.access(&m.id), kept_out: b.kept_out.contains(&m.id) }).collect()
}

fn people_of<'a>(view: &Shared, ids: impl Iterator<Item = &'a String>) -> Vec<crate::cursors::Person> {
    ids.filter_map(|id| view.members.iter().find(|m| &m.id == id)).map(|m| person(view, m)).collect()
}

fn browser_people(view: &Shared) -> Vec<crate::cursors::Person> {
    people_of(view, view.browser.here.iter())
}

fn shares_here(view: &Shared, channel: &str, order: &[String]) -> Vec<ShareTile> {
    use gryt_core::screen_items as si;
    let mut out = Vec::new();
    if view.browser.is_open_in(channel) {
        out.push(ShareTile {
            own: false,
            id: BROWSER_ITEM.into(),
            user: view.browser.host.clone(),
            nickname: tr("Channel browser").into(),
            sound: false,
            browser: true,
            name: None,
            worn: None,
            track: gryt_core::channel_browser::TRACK,
        });
    }
    for user in order {
        let Some(client) = view.clients.iter().find(|c| &c.server_user_id == user && c.has_joined_channel && c.voice_channel_id == channel) else {
            continue;
        };
        let member = view.members.iter().find(|m| &m.id == user);
        let nickname = member.map(|m| m.name.clone()).unwrap_or_default();
        let worn = member.and_then(|m| m.worn.clone());
        for i in 0..si::share_count(client) {
            let share = si::share_of(client, i);
            let (own, track) = (*user == view.me, si::track_of(&share, i));
            out.push(ShareTile {
                own,
                id: si::screen_item_id(user, i),
                user: user.clone(),
                nickname: nickname.clone(),
                sound: if own { crate::share_ui::own_sound(track) } else { !share.audio_stream_id.is_empty() },
                browser: false,
                name: share.name,
                worn: worn.clone(),
                track,
            });
        }
    }
    out
}

fn share_title(s: &ShareTile) -> String {
    if s.browser {
        return s.nickname.clone();
    }
    match (&s.name, s.own) {
        (Some(n), true) => trf!("Your {source}", source = n),
        (None, true) => tr("Your Screen").to_string(),
        (Some(n), false) => format!("{} \u{b7} {n}", s.nickname),
        (None, false) => trf!("{name}'s Screen", name = s.nickname),
    }
}

fn shown(s: &ShareTile) -> bool {
    s.own || crate::share_ui::is_watched(&s.user, s.track)
}

fn share_underlay(s: &ShareTile) -> Option<u64> {
    let sender = if s.own { Some(crate::video_receive::OWN_SENDER) } else { crate::video_receive::sender_of(&s.user).or_else(|| crate::developer::fake_sender(&s.user)) };
    sender.map(|id| crate::video_receive::underlay_of(id, s.track))
}

fn share_tile(s: &ShareTile, w: f32, h: f32, cx: &mut Context<Client>) -> AnyElement {
    share_tile_view(s, w, h, false, cx)
}

fn share_tile_view(s: &ShareTile, w: f32, h: f32, second: bool, cx: &mut Context<Client>) -> AnyElement {
    let title = share_title(s);
    let watched = shown(s);
    let base = div().relative().flex_none().w(px(w)).h(px(h)).rounded(px(voice_layout::tile_radius(h))).overflow_hidden();
    if !watched {
        let (user, track) = (s.user.clone(), s.track);
        let tint = gryt_core::tile_tint::tile_tint(&s.nickname, None, Some((Some(&s.nickname), s.worn.as_deref())));
        let (edge, glow) = tint_fill(&tint, w, h);
        let rim = gpui::hsla((tint.hue / 360.0) as f32, (tint.sat / 100.0) as f32, ((tint.light + 18.0).min(70.0) / 100.0) as f32, 1.0);
        return base
            .bg(edge)
            .border_2()
            .border_color(rim)
            .children(glow)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(div().relative().child(icons::icon(icons::MONITOR_ARROW_UP_FILL, 28.0, 0xffffff)))
            .child(div().relative().text_size(px(13.0)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(0xffffff)).child(title))
            .child(ui::button(gpui::ElementId::Name(format!("watch-{}", s.id).into()), ui::Tone::Primary, ui::Size::Small).child(tr("Watch")).on_release(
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
        .on_release(cx.listener(move |_, _, _, cx| {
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
                .child(if s.own { tr("Starting your screen share\u{2026}").to_string() } else { trf!("{name} is starting their screen share\u{2026}", name = s.nickname) })
        }))
        .child(video_card_name(&title))
        .children(s.sound.then(|| {
            div()
                .absolute()
                .bottom(px(10.0))
                .right(px(10.0))
                .px_2()
                .py(px(2.0))
                .rounded_full()
                .text_size(px(t::TEXT_XS))
                .bg(crate::theme::rgba(ON_VIDEO_GLASS))
                .text_color(rgb(ON_VIDEO_SOUND))
                .child(if own { tr("\u{266a} sound on") } else { tr("\u{266a} sound") })
        }))
        .children(stats.as_ref().map(|st| div().absolute().top(px(10.0)).left(px(10.0)).child(quality_pill(&s.id, st, cx))))
        .children(stats.filter(|_| pill_open(&s.id)).map(|st| quality_details(&st)))
        .children((!own).then(|| share_tile_bar(&group, move |cx| {
            crate::share_ui::set_watched(&bar_user, bar_track, false);
            cx.notify();
        }, move |this, window, cx| {
            *FOCUSED.lock().unwrap() = Some(full_id.clone());
            this.set_voice_fullscreen(true, window, cx);
            cx.notify();
        }, &bar_id, crate::video_receive::sender_of(&s.user).map(|id| gryt_core::video_wire::share_audio_id(id, s.track)), cx)))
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
                .bg(gpui::rgba(0x111318d9))
                .cursor_pointer()
                .child(icons::icon(icons::X, 12.0, 0xffffff))
                .stop_press().on_release(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    crate::share_ui::set_watched(&user, track, false);
                    cx.notify();
                })),
        ))
        .into_any_element()
}

const ON_VIDEO_GLASS: u32 = 0x111318cc;
const ON_VIDEO_TEXT: u32 = 0xe0e0e6;
const ON_VIDEO_FPS_BG: u32 = 0x2b2a47;
const ON_VIDEO_FPS: u32 = 0xc3c1ff;
const ON_VIDEO_SOUND: u32 = 0x93e0a7;

static PILLS_OPEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn pill_open(tile: &str) -> bool {
    PILLS_OPEN.lock().unwrap().iter().any(|t| t == tile)
}

fn quality_pill(tile: &str, st: &crate::video_receive::StreamStats, cx: &mut Context<Client>) -> AnyElement {
    let tile = tile.to_string();
    div()
        .id(gpui::SharedString::from(format!("quality-pill-{tile}")))
        .flex()
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(crate::theme::rgba(ON_VIDEO_GLASS))
        .font_family(t::font_mono_semibold())
        .text_size(px(t::TEXT_XS))
        .cursor_pointer()
        .child(div().pl(px(9.0)).pr(px(6.0)).py(px(2.0)).text_color(rgb(ON_VIDEO_TEXT)).child(gryt_core::stream_quality::resolution_label(st.height)))
        .child(div().pl(px(6.0)).pr(px(9.0)).py(px(2.0)).rounded_r_full().bg(rgb(ON_VIDEO_FPS_BG)).text_color(rgb(ON_VIDEO_FPS)).child(trf!("{fps} fps", fps = st.fps.round() as u32)))
        .stop_press().on_release(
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

fn quality_details(st: &crate::video_receive::StreamStats) -> AnyElement {
    let ms = |v: Option<f32>| v.map_or("\u{2013}".to_string(), |v| format!("{v:.1} ms"));
    let rows = [
        (tr("Size"), format!("{} \u{d7} {}", st.width, st.height)),
        (tr("Frame rate"), trf!("{fps} fps", fps = st.fps.round() as u32)),
        (tr("Codec"), "H.264".to_string()),
        (tr("Bitrate"), gryt_core::stream_quality::bitrate_label(st.kbps)),
        (tr("Capture to arrival"), ms(st.arrival_ms)),
        (tr("Decode"), ms(Some(st.decode_ms))),
        (tr("Capture to screen"), ms(st.shown_ms)),
        (tr("Freezes"), if st.freezes == 0 { "none".to_string() } else { st.freezes.to_string() }),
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

static FOCUSED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn leave_focus() -> bool {
    FOCUSED.lock().unwrap().take().is_some()
}

const HIDE_DELAY: std::time::Duration = std::time::Duration::from_millis(2500);
static LAST_MOVE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static HIDE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn controls_shown() -> bool {
    LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < HIDE_DELAY)
}

struct Focus {
    id: String,
    title: String,
    underlay: Option<u64>,
    stop: Option<(String, u8)>,
    audio: Option<u32>,
    browser: Option<(u32, u8)>,
}

fn camera_focus_id(member: &str) -> String {
    format!("camera:{member}")
}

fn toggle_focus(id: &str) {
    let mut focused = FOCUSED.lock().unwrap();
    *focused = (focused.as_deref() != Some(id)).then(|| id.to_string());
}

fn focused_item(view: &Shared, here: &[Tile], shares: &[ShareTile]) -> Option<Focus> {
    let mut focused = FOCUSED.lock().unwrap();
    let id = focused.clone()?;
    let camera = here.iter().find(|m| m.camera.is_some() && camera_focus_id(&m.id) == id).map(|m| Focus {
        id: id.clone(),
        title: if m.id == view.me { tr("Your Camera").to_string() } else { trf!("{name}'s Camera", name = m.name) },
        underlay: m.camera,
        stop: None,
        audio: None,
        browser: None,
    });
    let found = camera.or_else(|| {
        shares.iter().find(|s| s.id == id && shown(s)).map(|s| Focus {
            id: s.id.clone(),
            title: share_title(s),
            underlay: share_underlay(s),
            stop: (!s.own).then(|| (s.user.clone(), s.track)),
            audio: if s.own { None } else { crate::video_receive::sender_of(&s.user).map(|id| gryt_core::video_wire::share_audio_id(id, s.track)) },
            browser: crate::video_receive::sender_of(&s.user).filter(|_| s.browser && !s.own).map(|id| (id, s.track)),
        })
    });
    if found.is_none() {
        *focused = None;
    }
    found
}

pub fn popout_item(view: &Shared, item: &str) -> Option<(Option<u64>, Option<u32>)> {
    let channel = view.in_voice.as_deref()?;
    let present = in_channel(&view.roster, channel, Some(channel), &view.me);
    if let Some(member) = item.strip_prefix("camera:") {
        present.iter().find(|m| *m == member)?;
        return Some((Some(camera_underlay(view, member)?), None));
    }
    let s = shares_here(view, channel, &present).into_iter().find(|s| s.id == item && shown(s))?;
    let audio = if s.own { None } else { crate::video_receive::sender_of(&s.user).map(|id| gryt_core::video_wire::share_audio_id(id, s.track)) };
    Some((share_underlay(&s), audio))
}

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

static SHARE_VOLUMES: std::sync::Mutex<Option<std::collections::HashMap<u32, u32>>> = std::sync::Mutex::new(None);

// What someone's shares are turned to. A new connection gives them new sound ids, so it's kept by person.
const SHARES: &str = "shareVolumes";

fn sharer(audio: u32) -> Option<String> {
    let id = |user: &str, track: u8| crate::video_receive::sender_of(user).map(|s| gryt_core::video_wire::share_audio_id(s, track));
    crate::share_ui::watched().into_iter().find(|(user, track)| id(user, *track) == Some(audio)).map(|(user, _)| user)
}

fn kept_volume(audio: u32) -> Option<u32> {
    let all = crate::user_store_file::read().get(SHARES, serde_json::Value::Null);
    all[sharer(audio)?].as_u64().map(|v| v.min(200) as u32)
}

pub fn keep_share_volume(audio: u32, percent: u32) {
    if let Some(user) = sharer(audio) {
        let mut all = crate::user_store_file::read().get(SHARES, serde_json::json!({}));
        all[user] = percent.into();
        crate::user_store_file::set(SHARES, all);
    }
}

// Shares that came up since the last look and were turned up or down before.
pub fn returning_shares() -> Vec<(u32, u32)> {
    let new = |id: &u32| SHARE_VOLUMES.lock().unwrap().as_ref().is_none_or(|v| !v.contains_key(id));
    let ids = crate::share_ui::watched().into_iter().filter_map(|(user, track)| Some(gryt_core::video_wire::share_audio_id(crate::video_receive::sender_of(&user)?, track)));
    ids.filter(new).map(|id| (id, kept_volume(id).unwrap_or(100))).collect()
}

pub fn set_share_volume(audio: u32, percent: u32) {
    SHARE_VOLUMES.lock().unwrap().get_or_insert_with(Default::default).insert(audio, percent.min(200));
}

pub fn share_gains() -> Vec<(u32, f32)> {
    let volumes = SHARE_VOLUMES.lock().unwrap();
    volumes.iter().flatten().map(|(id, v)| (*id, gryt_core::sound::slider_to_gain(f64::from(*v), 200.0) as f32)).collect()
}

pub fn share_volume(audio: u32) -> u32 {
    SHARE_VOLUMES.lock().unwrap().as_ref().and_then(|v| v.get(&audio).copied()).unwrap_or(100)
}

pub fn share_slider_id(audio: u32, place: &'static str) -> &'static str {
    static IDS: std::sync::Mutex<Option<std::collections::HashMap<(u32, &'static str), &'static str>>> = std::sync::Mutex::new(None);
    let mut ids = IDS.lock().unwrap();
    ids.get_or_insert_with(Default::default).entry((audio, place)).or_insert_with(|| Box::leak(format!("{place}-volume-{audio}").into_boxed_str()))
}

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
            .child(div().w(px(90.0)).child(crate::display::slider(share_slider_id(a, "share"), share_volume(a), 0, 200, 1, move |c, v| c.turn_share(a, v), cx)))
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
        .bg(gpui::rgba(0x111318d9))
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
                .bg(gpui::rgba(0xffffff24))
                .text_size(px(t::TEXT_XS))
                .font_weight(gpui::FontWeight::BOLD)
                .cursor_pointer()
                .child(tr("Stop watching"))
                .stop_press().on_release(cx.listener(move |_, _, _, cx| {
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
                .stop_press().on_release(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    fullscreen(this, window, cx);
                })),
        )
        .into_any_element()
}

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
        .on_release(cx.listener(|_, _, _, cx| {
            *FOCUSED.lock().unwrap() = None;
            cx.notify();
        }))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn person(view: &Shared, m: &gryt_session::state::MemberRow) -> crate::cursors::Person {
    let picture = m.avatar.as_ref().and_then(|f| view.file_url(f, true)).and_then(|url| crate::images::cache().get(&url));
    crate::cursors::Person { name: m.name.clone(), worn: m.worn.clone(), picture }
}

fn focused(view: &Shared, here: &[Tile], shares: &[ShareTile], f: Focus, padding: f32, controls: f32, cx: &mut Context<Client>) -> AnyElement {
    const STRIP_W: f32 = 140.0;
    const STRIP_H: f32 = STRIP_W * 9.0 / 16.0;
    let Focus { id: focus_id, title, underlay, stop, audio, browser } = f;
    let shown_now = controls_shown();
    let on = view.voice_fullscreen;
    let edge = if on { 0.0 } else if browser.is_some() { t::radius_lg() } else { t::radius_md() };
    if browser.is_some() {
        crate::browser_tile::drawn();
    }
    let icon_button = |id: &str, icon: &'static str| {
        div().id(gpui::ElementId::Name(format!("focused-{id}").into())).role(gpui::Role::Button).flex().p(px(6.0)).rounded(px(t::radius_sm())).cursor_pointer().child(icons::icon(icon, 16.0, 0xffffff))
    };
    let people = || view.members.iter().filter(|m| view.browser.may_use(&m.id)).filter_map(|m| Some((crate::video_receive::sender_of(&m.id)?, person(view, m)))).collect();
    let main = div()
        .id("focused-share")
        .group("focused-share")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .rounded_b(px(edge))
        .when(browser.is_none(), |d| d.rounded_t(px(edge)))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .when(browser.is_none(), |d| {
            d.cursor_pointer().on_release(cx.listener(|_, _, _, cx| {
                *FOCUSED.lock().unwrap() = None;
                cx.notify();
            }))
        })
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
        .children(underlay.map(|id| crate::video_presenter::video_tile_in(id, if browser.is_some() { 0.0 } else { edge }, edge)))
        .children(browser.zip(underlay).map(|((host, track), id)| {
            crate::shared_browser::surface(crate::shared_browser::Page { host, track, underlay: id }, people(), (view.http_base(), view.token.clone()), cx)
        }))
        .children(browser.and_then(|(host, track)| crate::shared_browser::over_page(view, host, track, people(), cx)))
        .when(browser.is_none(), |d| d.child(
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
                        .child(icon_button("mute", if at > 0 { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }).aria_label(if at > 0 { tr("Mute stream") } else { tr("Unmute stream") }).stop_press().on_release(
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.turn_share(a, if at > 0 { 0 } else { 100 });
                                cx.notify();
                            }),
                        ))
                        .child(div().w(px(80.0)).child(crate::display::slider(share_slider_id(a, "focused"), at, 0, 200, 1, move |c, v| c.turn_share(a, v), cx)))
                }))
                .children(stop.map(|(user, track)| icon_button("stop-watching", icons::EYE_SLASH_FILL).aria_label(tr("Stop watching")).stop_press().on_release(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    *FOCUSED.lock().unwrap() = None;
                    crate::share_ui::set_watched(&user, track, false);
                    cx.notify();
                }))))
                .children(underlay.map(|_| {
                    let (item, title) = (focus_id.clone(), title.clone());
                    icon_button("popout", icons::ARROW_SQUARE_OUT_FILL).aria_label(tr("Pop out video")).stop_press().on_release(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        *FOCUSED.lock().unwrap() = None;
                        crate::video_popout::open(item.clone(), title.clone(), cx);
                    }))
                }))
                .child(
                    icon_button("fullscreen", if on { icons::CORNERS_IN_FILL } else { icons::CORNERS_OUT_FILL }).aria_label(if on { tr("Exit fullscreen") } else { tr("Fullscreen") }).stop_press().on_release(
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.set_voice_fullscreen(!on, window, cx);
                            cx.notify();
                        }),
                    ),
                )
                .child(icon_button("minimize", icons::ARROW_LINE_LEFT_FILL).aria_label(tr("Minimize")).stop_press().on_release(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    *FOCUSED.lock().unwrap() = None;
                    cx.notify();
                }))),
        ));
    let strip_shown = here.iter().any(|m| m.camera.is_some()) || shares.iter().any(|s| !s.browser);
    let strip = div()
        .id("focused-strip")
        .flex()
        .flex_none()
        .gap(px(8.0))
        .pt(px(8.0))
        .px(px(3.0))
        .pb(px(3.0))
        .overflow_x_scroll()
        // The browser takes that room: who's in the call is in the channel list, so only pictures are worth a tile.
        .children(here.iter().filter(|m| browser.is_none() || m.camera.is_some()).map(|m| {
            if camera_focus_id(&m.id) != focus_id {
                return tile(view, m, STRIP_W, STRIP_H, None, cx);
            }
            let second = Tile { camera: m.camera.and_then(crate::video_presenter::second_view), ..m.clone() };
            tile(view, &second, STRIP_W, STRIP_H, None, cx)
        }))
        .children(shares.iter().filter(|s| !s.browser).map(|s| match (s.id == focus_id, share_underlay(s).and_then(crate::video_presenter::second_view)) {
            (true, None) => focused_card(s, STRIP_W, STRIP_H, cx),
            (focused, _) => share_tile_view(s, STRIP_W, STRIP_H, focused, cx),
        }));
    if let Some((host, track)) = browser {
        let b = &view.browser;
        let look = crate::shared_browser::Look {
            me: view.members.iter().find(|m| m.id == view.me).map_or_else(|| crate::cursors::Person { name: tr("You").into(), worn: None, picture: None }, |m| person(view, m)),
            here: people_of(view, b.here.iter().filter(|p| !b.listening.contains(p))),
            listening: people_of(view, b.listening.iter()),
            people: here.iter().filter_map(|p| Some((crate::video_receive::sender_of(&p.id)?, person(view, view.members.iter().find(|m| m.id == p.id)?)))).collect(),
            role: crate::shared_browser::Role { private: b.owner.is_some(), mine: b.owner.as_deref() == Some(view.me.as_str()), may_close: b.may_use(&view.me), guests: b.guests, others: browser_others(view, here) },
            fullscreen: on,
        };
        let (bar, panel) = crate::shared_browser::bar(host, track, b, look, cx);
        let card = div().flex().flex_col().flex_1().min_h(px(0.0)).rounded(px(edge)).overflow_hidden().bg(rgb(t::NEUTRAL_1)).text_color(rgb(t::TEXT)).child(bar).child(main);
        return div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .when(!on, |d| d.pt(px(padding)).px(px(padding)).pb(px(controls)))
            .child(card)
            .children((!on && strip_shown).then_some(strip))
            .children(panel)
            .into_any_element();
    }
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
    let large = crate::tile_picker::layout() == TileLayout::Large;
    let focus = focused_item(view, here, shares);
    let people = here;
    let browser = shares.iter().any(|s| s.browser) && focus.as_ref().is_none_or(|f| f.id != BROWSER_ITEM);
    let here: &[Tile] = &people.iter().cloned().chain(browser.then(browser_person)).collect::<Vec<_>>();
    let shares: &[ShareTile] = &shares.iter().filter(|s| !s.browser).cloned().collect::<Vec<_>>();
    if let Some(f) = focus {
        return focused(view, here, shares, f, padding, controls, cx);
    }
    let capacity = voice_layout::grid_capacity(usable_w, area_h, here.len(), large);
    let slots = voice_layout::plan_slots(here.len(), capacity, in_popout());
    if crate::tile_picker::layout() == TileLayout::Bento {
        return bento(view, here, shares, &slots, usable_w, area_h, padding, controls, cx);
    }
    if !shares.is_empty() && usable_w > 0.0 && area_h > 0.0 {
        return share_grid(view, here, shares, usable_w, area_h, padding, controls, large, cx);
    }

    if slots.laid_out == 2 && here.len() == 2 && !browser && shares.is_empty() && crate::tile_picker::two() == TwoPerson::Hero {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileLayout {
    #[default]
    Bento,
    Meet,
    Large,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TwoPerson {
    #[default]
    Hero,
    Equal,
}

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
            kind: if m.camera.is_some() { bento::Kind::Cam } else { bento::Kind::Avatar },
            ratio: None,
        })
        .collect();
    items.extend(shares.iter().map(|s| bento::Item {
        id: s.id.clone(),
        kind: if shown(s) { bento::Kind::Share } else { bento::Kind::Avatar },
        ratio: None,
    }));
    if slots.hidden > 0 {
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

const OVERFLOW_ITEM_ID: &str = "overflow:more";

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

#[derive(Clone, Debug)]
pub struct TileDrag {
    pub id: String,
}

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

fn glow_steps(reach: f32) -> usize {
    ((reach / 8.0).round() as usize).clamp(24, 96)
}

fn tint_fill(tint: &gryt_core::tile_tint::TileTint, w: f32, h: f32) -> (gpui::Hsla, impl Iterator<Item = gpui::Div>) {
    let hsl = |s: f64, l: f64| gpui::hsla((tint.hue / 360.0) as f32, (s / 100.0) as f32, (l / 100.0) as f32, 1.0);
    let edge = hsl((tint.sat + 7.0).min(100.0), (tint.light * 0.48).round());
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
    (edge, glow)
}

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
    if m.id == BROWSER_ITEM {
        if !crate::browser_tile::inside(&view.browser) {
            return browser_door(view, w, h, cx);
        }
        return crate::browser_tile::tile(&view.browser, w, h, radius.unwrap_or_else(|| voice_layout::tile_radius(h)), cx);
    }
    let speaking = crate::member_card::speaking(&m.id, m.level);
    let avatar = voice_layout::avatar_size_for_height(h);
    let still = crate::owls::designed_for(&m.name, m.worn.as_deref()).or_else(|| view.avatar_url(&m.id).and_then(|url| images::cache().get(&url)));
    let talking = view.members.iter().find(|r| r.id == m.id).and_then(|r| crate::member_card::talking_face(view, r, still.clone(), speaking));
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
    let tint = gryt_core::tile_tint::tile_tint(&m.name, None, Some((Some(&m.name), m.worn.as_deref())));
    let hsl = |s: f64, l: f64| gpui::hsla((tint.hue / 360.0) as f32, (s / 100.0) as f32, (l / 100.0) as f32, 1.0);
    let (edge, glow) = tint_fill(&tint, w, h);
    let ring = div()
        .absolute()
        .top(px(-2.0 - voice_layout::SPEAKING_RING))
        .left(px(-2.0 - voice_layout::SPEAKING_RING))
        .size(px(avatar + 2.0 * (2.0 + voice_layout::SPEAKING_RING)))
        .rounded_full()
        .border(px(voice_layout::SPEAKING_RING))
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
        .when(dragging, |d| d.opacity(0.85))
        .children(glow)
        .child(halo(&m.id, tint.hue, m.target, avatar))
        .child(div().relative().flex_none().size(px(avatar)).rounded(px(avatar / 2.0)).shadow(ui::avatar_ring()).child(
            match (talking, still) {
                (Some(face), _) => div().flex_none().size(px(avatar)).rounded(px(avatar / 2.0)).overflow_hidden().child(face).into_any_element(),
                (None, Some(image)) => img(image)
                    .flex_none()
                    .size(px(avatar))
                    .rounded(px(avatar / 2.0))
                    .into_any_element(),
                (None, None) => div()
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
                .children(m.rtt.filter(|_| h >= 110.0).map(|rtt| {
                    let colour = match gryt_core::debug_overlay::latency_level(f64::from(rtt)) {
                        gryt_core::debug_overlay::Level::Low => t::SUCCESS_9,
                        gryt_core::debug_overlay::Level::Warm => t::WARNING_9,
                        gryt_core::debug_overlay::Level::Hot => t::DANGER_9,
                    };
                    div().flex_none().text_size(px(t::TEXT_XS)).text_color(rgb(colour)).child(gryt_core::debug_overlay::latency_label(f64::from(rtt)))
                })),
        )
        .children(crate::call_bubbles::stack(view, &m.id, w, false, cx))
        .id(gpui::SharedString::from(format!("tile-{}", m.id)))
        .cursor_grab()
        .when(!in_popout(), |d| {
            let (id, name) = (m.id.clone(), m.name.clone());
            let title = if m.id == view.me { tr("Your Camera").to_string() } else { trf!("{name}'s Camera", name = m.name) };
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
            if let Some(held) = held.upgrade()
                && let Ok(mut st) = held.lock()
            {
                st.dragging = Some(drag.id.clone());
            }
            cx.new(|_| Ghost { ..ghost.clone() })
        })
        .drag_over::<TileDrag>(|style, _, _, _| style.opacity(0.7))
        .on_drop(cx.listener(move |this, drag: &TileDrag, _, cx| {
            this.reorder_tiles(&drag.id, &drop_id);
            cx.notify();
        }))
        .into_any_element()
}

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

// Widths from bar_button (44), call_devices::split (74) and the three 32 px corner buttons.
fn corner_fits(view: &Shared, width: f32) -> bool {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    let camera = view.may_here("share_video") || crate::camera::running();
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let camera = false;
    let sharing = crate::share_ui::screen_state().is_some();
    let splits = 2 + camera as usize;
    let singles = 1 + (view.may_here("share_screen") || sharing) as usize + (cfg!(windows) && sharing) as usize + crate::shared_browser::shows_call_button(view) as usize;
    let controls = splits as f32 * 74.0 + singles as f32 * 44.0 + (splits + singles - 1) as f32 * 6.0 + if t::cupertino() { 12.0 } else { 0.0 };
    width + 24.0 >= 24.0 + controls + 12.0 + 3.0 * 32.0 + 2.0 * 8.0 + 24.0
}

fn fullscreen_button(on: bool, cx: &mut Context<Client>) -> AnyElement {
    let toggle = cx.listener(move |this, _, window, cx| {
        this.set_voice_fullscreen(!on, window, cx);
        cx.notify();
    });
    if on {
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
            .on_release(toggle)
            .into_any_element()
    } else {
        ui::icon_button("voice-fullscreen", ui::Tone::Neutral, ui::Size::XSmall)
            .aria_label(tr("Fullscreen voice view"))
            .child(icons::icon(icons::CORNERS_OUT_FILL, 18.0, t::TEXT))
            .on_release(toggle)
            .into_any_element()
    }
}

fn bar(view: &Shared, corner: bool, shown: f32, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::call_controls::{control_state, State};
    let (muted, deafened) = (view.muted, view.deafened);
    let mic = control_state(view.server_muted, muted);
    let headset = control_state(view.server_deafened, deafened);
    let working = view.voice_state != gryt_core::voice_lifecycle::Connection::Failed;
    let in_a_call = view
        .in_voice
        .as_deref()
        .is_some_and(|id| crate::dm_feeds::store().all().iter().any(|e| e.conversation.conversation_id == id));
    let fullscreen = view.voice_fullscreen;
    let full = view.resting_stop() == gryt_core::voice_grip::Stop::Full;
    // The browser has these on its own bar.
    let browser = browser_is_big();
    let narrow = view.too_narrow_for_both();
    let toggle = (FOCUSED.lock().unwrap().is_some() && !browser && !fullscreen && !narrow && (full || !view.voice_full())).then(|| chat_toggle(full, cx));
    let toggle = toggle.or_else(|| (view.shows_switch_to_chat() && !in_popout()).then(|| show_chat_button(view.chat_badge(), cx)));
    let fits = corner;
    let corner = corner && !fullscreen;
    let right = if corner && !browser {
        let pop = ui::icon_button("voice-popout", ui::Tone::Neutral, ui::Size::XSmall)
            .aria_label(tr("Pop the call out into its own window"))
            .tooltip(ui::tip(tr("Pop out").to_string()))
            .child(icons::icon(icons::ARROW_SQUARE_OUT_FILL, 18.0, t::TEXT))
            .on_release(cx.listener(|this, _, _, cx| {
                crate::call_popout::open(this, cx);
                cx.notify();
            }));
        Some(div().flex().gap_2().children(toggle).child(pop).child(fullscreen_button(false, cx)))
    } else {
        toggle.map(|t| div().child(t))
    };
    div()
        .absolute()
        .bottom(px(0.0))
        .left(px(-12.0))
        .right(px(-12.0))
        .flex()
        .items_end()
        .py_3()
        .opacity(shown)
        // Two equal halves keep the controls centred until the corner buttons need the room.
        .child(div().flex_1().min_w(px(0.0)).pl(px(24.0)))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                // Cupertino: one floating glass capsule holds the controls, as FaceTime's does.
                .when(t::cupertino(), |d| d.p(px(6.0)).rounded_full().map(ui::bar_glass))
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
                    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                    {
                        crate::camera_ui::button(view, working && view.may_here("share_video"), |id, glyph, state, click| bar_button(id, glyph, state, false, true, click), cx)
                    }
                    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
                    None::<AnyElement>
                })
                .children(crate::share_ui::button(working && view.may_here("share_screen"), cx))
                .children(crate::share_ui::audio_button(cx))
                // A narrow call has no room for a sixth button, so there it sits in the header.
                .children((fits && working).then(|| crate::shared_browser::call_button(view, false, cx)).flatten())
                .child(bar_button(
                    "call-leave",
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
        .children(fullscreen.then(|| div().flex_none().ml_3().child(fullscreen_button(true, cx))))
        .child(div().flex_1().flex().justify_end().pl_3().pr(px(24.0)).pb(px(8.0)).children(right))
        .into_any_element()
}

static BEFORE_FULL: std::sync::Mutex<Option<gryt_core::voice_grip::Stop>> = std::sync::Mutex::new(None);

// Someone in the browser gets the whole middle, and their chat back when they step out.
pub fn make_room(st: &mut Shared, inside: bool) {
    use gryt_core::voice_grip::Stop;
    static WAS_IN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WAS_IN.swap(inside, std::sync::atomic::Ordering::Relaxed) == inside {
        return;
    }
    let mut before = BEFORE_FULL.lock().unwrap();
    if inside && st.voice_stop != Stop::Full {
        *before = Some(std::mem::replace(&mut st.voice_stop, Stop::Full));
    } else if !inside
        && st.voice_stop == Stop::Full
        && let Some(stop) = before.take()
    {
        st.voice_stop = stop;
    }
}

fn show_chat_button(badge: Option<crate::ChatBadge>, cx: &mut Context<Client>) -> AnyElement {
    use crate::ChatBadge;
    let label = match badge {
        Some(ChatBadge::Mentions(n)) => trn!(n, "Show chat, {count} mention", "Show chat, {count} mentions"),
        Some(ChatBadge::Dot) => tr("Show chat, new messages").to_string(),
        None => tr("Show chat").to_string(),
    };
    let button = ui::icon_button("voice-show-chat", ui::Tone::Neutral, ui::Size::XSmall)
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 16.0, t::TEXT))
        .on_release(cx.listener(|this, _, _, cx| {
            this.show_chat();
            cx.notify();
        }));
    div()
        .relative()
        .child(button)
        .children(badge.map(|b| match b {
            ChatBadge::Dot => crate::whats_new::unread_dot().border_2().border_color(rgb(t::NEUTRAL_1)).absolute().top(px(-3.0)).right(px(-3.0)).into_any_element(),
            ChatBadge::Mentions(n) => div().absolute().top(px(-6.0)).right(px(-8.0)).child(ui::server_badge(n, true)).into_any_element(),
        }))
        .into_any_element()
}

// While a stream is focused, hides the chat by giving the call the whole middle, and puts it back.
fn chat_toggle(hidden: bool, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::voice_grip::{Stop, PRESET_1};
    let label = if hidden { tr("Show chat") } else { tr("Hide chat") };
    ui::icon_button("voice-chat-toggle", ui::Tone::Neutral, ui::Size::XSmall)
        .aria_label(label)
        .tooltip(ui::tip(label.to_string()))
        .opacity(if hidden { 0.5 } else { 1.0 })
        .child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 16.0, t::TEXT))
        .on_release(cx.listener(move |this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            let mut before = BEFORE_FULL.lock().unwrap();
            st.voice_stop = if hidden { before.take().unwrap_or(Stop::At(PRESET_1)) } else {
                *before = Some(st.voice_stop);
                Stop::Full
            };
            cx.notify();
        }))
        .into_any_element()
}

pub fn bar_button_pub(
    id: &'static str,
    glyph: &'static str,
    state: gryt_core::call_controls::State,
    click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    bar_button(id, glyph, state, false, false, click)
}

fn server_block_tip(id: &str) -> Option<&'static str> {
    match id {
        "call-mute" => Some(tr("Server muted by admin")),
        "call-deafen" => Some(tr("Server deafened by admin")),
        _ => None,
    }
}

fn bar_button(
    id: &'static str,
    glyph: &'static str,
    state: gryt_core::call_controls::State,
    leave: bool,
    split: bool,
    click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    use gryt_core::call_controls::State;
    let (fill, colour) = match (leave, state) {
        (true, _) => (t::DANGER, t::ON_DANGER),
        (false, State::Off) => (t::DANGER_4, t::DANGER_11),
        (false, State::Live) => (t::SUCCESS_6, t::SUCCESS_11),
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
        .map(|d| if t::cupertino() && !leave && state == State::Idle { d.bg(ui::system_fill(false)) } else { d.bg(rgb(fill)) })
        .when(blocked, |d| d.opacity(0.6).cursor_not_allowed())
        .when(!blocked, |d| d.cursor_pointer())
        .when_some(blocked.then(|| server_block_tip(id)).flatten(), |d, tip| d.tooltip(ui::tip(tip)))
        .child(icons::icon(glyph, 20.0, colour))
        .children(blocked.then(|| {
            div()
                .absolute()
                .right(px(2.0))
                .bottom(px(2.0))
                .child(icons::icon(icons::LOCK_SIMPLE_FILL, 9.0, t::DANGER_11))
        }))
        .on_release(click)
        .into_any_element()
}

thread_local! {
    static HALOS: std::cell::RefCell<std::collections::HashMap<String, (f32, std::time::Instant, u64)>> = Default::default();
}

fn eased(id: &str, target: f32) -> (f32, bool) {
    let (now, frame) = (std::time::Instant::now(), crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed));
    HALOS.with(|all| {
        let mut all = all.borrow_mut();
        let (v, at, drawn) = all.entry(id.to_string()).or_insert((target, now, frame));
        if *drawn + 1 < frame {
            *v = target;
        }
        *v = gryt_core::speaking::ease(*v, target, now.duration_since(*at).as_secs_f32());
        let moving = (*v - target).abs() > 0.002;
        if !moving {
            *v = target;
        }
        (*at, *drawn) = (now, frame);
        (*v, moving)
    })
}

pub fn halo(id: &str, hue: f64, target: f32, avatar: f32) -> AnyElement {
    use gryt_core::speaking;
    let (level, moving) = eased(id, target);
    let size = avatar * speaking::halo_scale(level);
    div()
        .absolute()
        .flex_none()
        .size(px(size))
        .rounded(px(size / 2.0))
        .bg(gpui::hsla((hue / 360.0) as f32, 0.6, 0.62, 1.0))
        .opacity(speaking::halo_opacity(level))
        .child(crate::display::keep_drawing(moving))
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

    #[test]
    fn the_switch_buttons_take_over_exactly_where_the_narrowest_call_and_chat_stop_fitting() {
        use gryt_core::voice_grip::{forced_full, Stop, PRESET_1};
        let mut flips = 0;
        let mut was = true;
        for width in 700..=2400 {
            let mut st = crate::Shared { real_width: Some(width), voice_stop: Stop::Hidden, hidden_for_chat: true, ..Default::default() };
            st.in_voice = Some("v".into());
            let narrow = st.too_narrow_for_both();
            assert_eq!(narrow, forced_full(st.room_beside(Stop::At(PRESET_1))), "{width}: narrow is where a call at its narrowest fills the middle");
            assert_eq!(st.restore_hidden_for_chat(), !narrow, "{width}: the call comes back beside its chat exactly when the buttons go");
            flips += usize::from(narrow != was);
            was = narrow;
        }
        assert_eq!(flips, 1, "one threshold: narrow below it, room for both above it");
    }

    fn narrow_call_over(open: &str) -> crate::Shared {
        use gryt_core::voice_grip::{Stop, PRESET_1};
        use gryt_session::state::ChannelRow;
        let mut st = crate::Shared { real_width: Some(900), voice_stop: Stop::At(PRESET_1), ..Default::default() };
        st.channels = vec![
            ChannelRow { id: "v".into(), kind: "voice".into(), text_in_voice: true, ..Default::default() },
            ChannelRow { id: "t".into(), kind: "text".into(), ..Default::default() },
            ChannelRow { id: "other".into(), kind: "text".into(), ..Default::default() },
        ];
        st.in_voice = Some("v".into());
        st.open = Some(open.into());
        assert!(st.too_narrow_for_both());
        st
    }

    #[test]
    fn too_narrow_for_both_always_lays_the_call_out_full() {
        use gryt_core::voice_grip::{Stop, PRESET_1};
        for width in (521..=2400).step_by(3) {
            for stop in [Stop::At(PRESET_1), Stop::At(600), Stop::At(900), Stop::Widest, Stop::Full] {
                let mut st = narrow_call_over("t");
                st.real_width = Some(width);
                st.voice_stop = stop;
                if st.too_narrow_for_both() {
                    assert!(st.voice_full(), "{width} {stop:?}: no room for both, so the call takes the middle");
                }
            }
        }
    }

    #[test]
    fn show_chat_is_offered_only_over_a_chat_in_a_window_too_narrow_for_both() {
        let st = narrow_call_over("t");
        assert!(st.shows_switch_to_chat());
        let mut wide = narrow_call_over("t");
        wide.real_width = Some(2400);
        assert!(!wide.shows_switch_to_chat());
        for off in [|s: &mut crate::Shared| s.voice_sheet = true, |s: &mut crate::Shared| s.voice_fullscreen = true, |s: &mut crate::Shared| s.real_width = Some(500)] {
            let mut st = narrow_call_over("t");
            off(&mut st);
            assert!(!st.shows_switch_to_chat());
        }
        let mut silent = narrow_call_over("v");
        silent.channels[0].text_in_voice = false;
        assert!(!silent.shows_switch_to_chat(), "a call with its text chat off has no chat to show");
    }

    #[test]
    fn show_call_is_offered_only_for_a_hidden_server_call_in_a_window_too_narrow_for_both() {
        use gryt_core::voice_grip::Stop;
        let mut st = narrow_call_over("t");
        assert!(!st.shows_switch_to_call(), "the call is on screen");
        st.voice_stop = Stop::Hidden;
        assert!(st.shows_switch_to_call());
        st.real_width = Some(2400);
        assert!(!st.shows_switch_to_call(), "with room for both the grip brings it back");
        st.real_width = Some(500);
        assert!(!st.shows_switch_to_call(), "the phone layout has its own sheet");
        let mut dms = narrow_call_over("t");
        dms.panel = crate::Panel::Messages;
        assert!(dms.shows_switch_to_call(), "from the Messages panel the server call is away too");
        let mut none = narrow_call_over("t");
        none.voice_stop = Stop::Hidden;
        none.in_voice = None;
        assert!(!none.shows_switch_to_call());
    }

    #[test]
    fn a_key_step_that_hides_the_call_in_a_narrow_window_brings_it_back_on_widening() {
        use gryt_core::voice_grip::Stop;
        let mut st = narrow_call_over("t");
        st.voice_stop = Stop::Full;
        while st.voice_stop != Stop::Hidden {
            let before = st.voice_stop;
            st.step_grip(-1);
            assert_ne!(st.voice_stop, before, "each step moves");
        }
        assert!(st.hidden_for_chat);
        st.real_width = Some(2400);
        assert!(st.restore_hidden_for_chat());
        assert_ne!(st.voice_stop, Stop::Hidden);
        let mut wide = narrow_call_over("t");
        wide.real_width = Some(2400);
        wide.voice_stop = gryt_core::voice_grip::Stop::At(gryt_core::voice_grip::PRESET_1);
        wide.step_grip(-1);
        assert_eq!((wide.voice_stop, wide.hidden_for_chat), (Stop::Hidden, false), "with room for both, hiding is the user's choice");
    }

    #[test]
    fn the_show_chat_badge_is_a_dot_for_new_messages_in_the_chat_it_opens() {
        let mut st = narrow_call_over("t");
        assert_eq!(st.chat_badge(), None);
        st.unread.insert("t".into(), 3);
        assert_eq!(st.chat_badge(), Some(crate::ChatBadge::Dot));
        let mut st = narrow_call_over("v");
        st.unread.insert("v".into(), 1);
        assert_eq!(st.chat_badge(), Some(crate::ChatBadge::Dot), "the call's own text chat counts when it's the one open");
    }

    #[test]
    fn the_show_chat_badge_counts_mentions_of_you_in_the_chat_it_opens() {
        let mut st = narrow_call_over("t");
        st.unread.insert("t".into(), 5);
        st.mentions.insert("t".into(), 2);
        assert_eq!(st.chat_badge(), Some(crate::ChatBadge::Mentions(2)));
    }

    #[test]
    fn the_show_chat_badge_ignores_other_channels() {
        let mut st = narrow_call_over("t");
        st.unread.insert("other".into(), 4);
        st.mentions.insert("other".into(), 1);
        st.unread.insert("v".into(), 2);
        assert_eq!(st.chat_badge(), None);
    }

    #[test]
    fn in_a_dm_call_the_show_chat_badge_counts_that_dm() {
        use gryt_core::voice_grip::{Stop, PRESET_1};
        let mut st = crate::Shared { real_width: Some(900), voice_stop: Stop::At(PRESET_1), panel: crate::Panel::Messages, ..Default::default() };
        st.dm_open = Some("d".into());
        st.in_voice = Some("d".into());
        st.unread.insert("e".into(), 2);
        assert_eq!(st.chat_badge(), None);
        st.unread.insert("d".into(), 1);
        assert_eq!(st.chat_badge(), Some(crate::ChatBadge::Dot));
    }

    #[test]
    fn showing_the_chat_clears_the_badge_and_reads_the_chat() {
        let mut st = narrow_call_over("t");
        assert_eq!(st.chat_under_call(), Some("t"));
        let _ = st.state.set_hidden(st.chat_under_call().is_some());
        st.unread.insert("t".into(), 3);
        assert_eq!(st.chat_badge(), Some(crate::ChatBadge::Dot));
        st.hide_call();
        st.hidden_for_chat = true;
        assert_eq!((st.chat_under_call(), st.chat_badge()), (None, None));
        let _ = st.state.set_hidden(st.chat_under_call().is_some());
        assert_eq!(st.unread.get("t"), None, "shown again, the chat is read");
    }

    #[test]
    fn a_grip_held_as_the_window_gets_too_narrow_lets_go_where_it_would_have_landed() {
        use gryt_core::voice_grip::{Stop, PRESET_1};
        for target in [Stop::At(600), Stop::At(PRESET_1), Stop::Full, Stop::Hidden] {
            let mut st = crate::Shared { real_width: Some(2400), voice_stop: Stop::At(700), grip_from: Some(900.0), grip_target: Some(target), ..Default::default() };
            st.in_voice = Some("v".into());
            assert!(!st.drop_grip_if_too_narrow(), "with room for both the drag goes on");
            assert_eq!((st.grip_from, st.grip_target), (Some(900.0), Some(target)));
            st.real_width = Some(900);
            assert!(st.drop_grip_if_too_narrow());
            assert_eq!((st.grip_from, st.grip_target, st.voice_stop), (None, None, target));
            assert!(!st.drop_grip_if_too_narrow(), "nothing left to drop");
        }
        let mut st = crate::Shared { real_width: Some(900), voice_stop: Stop::At(700), grip_from: Some(900.0), ..Default::default() };
        assert!(st.drop_grip_if_too_narrow(), "a press that never moved is dropped too");
        assert_eq!((st.grip_from, st.voice_stop), (None, Stop::At(700)));
    }

    #[test]
    fn the_call_hidden_for_its_chat_stays_hidden_while_narrow_and_returns_when_wide() {
        use gryt_core::voice_grip::{forced_full, Stop, PRESET_1};
        let mut st = crate::Shared { real_width: Some(900), voice_stop: Stop::At(PRESET_1), ..Default::default() };
        st.in_voice = Some("v".into());
        assert!(forced_full(st.voice_room()), "narrow enough that the call fills the middle");
        st.voice_stop = Stop::Hidden;
        st.hidden_for_chat = true;
        assert!(!st.restore_hidden_for_chat());
        assert_eq!(st.voice_stop, Stop::Hidden);
        st.real_width = Some(2400);
        assert!(st.restore_hidden_for_chat());
        assert_eq!(st.voice_stop, Stop::At(PRESET_1));
        assert!(!st.hidden_for_chat);
    }

    #[test]
    fn a_held_grip_lays_out_the_room_and_members_as_after_letting_go() {
        use gryt_core::voice_grip::{drag_width, Stop};
        for text in [true, false] {
            for width in [1200, 1280, 1700, 2400] {
                let mut st = crate::Shared { real_width: Some(width), ..Default::default() };
                st.channels = vec![gryt_session::state::ChannelRow { id: "v".into(), kind: "voice".into(), text_in_voice: text, ..Default::default() }];
                st.open = Some("v".into());
                st.in_voice = Some("v".into());
                let room = st.grip_room();
                for x in (-16..=room).step_by(8) {
                    let lands = st.landing(x);
                    st.voice_stop = Stop::At(drag_width(x, room));
                    st.grip_target = Some(lands);
                    let held = (st.voice_room(), st.members_side(st.voice_room()), st.voice_full());
                    st.voice_stop = lands;
                    st.grip_target = None;
                    assert_eq!(held, (st.voice_room(), st.members_side(st.voice_room()), st.voice_full()), "{x} in {width}, text {text}");
                }
            }
        }
    }

    #[test]
    fn with_text_chat_off_a_release_lands_on_the_nearer_of_hidden_and_full() {
        use gryt_core::voice_grip::{full_width, Stop};
        let mut st = crate::Shared { real_width: Some(1700), ..Default::default() };
        st.channels = vec![gryt_session::state::ChannelRow { id: "v".into(), kind: "voice".into(), text_in_voice: false, ..Default::default() }];
        st.open = Some("v".into());
        st.in_voice = Some("v".into());
        let line = full_width(st.grip_room()) / 2 - 16;
        assert_eq!(st.landing(300), Stop::Hidden);
        assert_eq!(st.landing(line - 1), Stop::Hidden);
        assert_eq!(st.landing(line), Stop::Full);
    }

    #[test]
    fn a_drag_toward_hidden_is_never_full_even_with_text_chat_off() {
        use gryt_core::voice_grip::Stop;
        let mut st = crate::Shared { real_width: Some(1700), voice_stop: Stop::At(120), grip_target: Some(Stop::Hidden), ..Default::default() };
        st.channels = vec![gryt_session::state::ChannelRow { id: "v".into(), kind: "voice".into(), text_in_voice: false, ..Default::default() }];
        st.open = Some("v".into());
        st.in_voice = Some("v".into());
        assert!(!st.voice_full());
        st.grip_target = Some(Stop::Full);
        assert!(st.voice_full());
    }

    #[test]
    fn a_call_hidden_for_its_chat_returns_by_the_narrowest_call_in_a_mid_sized_window() {
        use gryt_core::voice_grip::{forced_full, Stop, PRESET_1};
        for width in (1184..=1343).step_by(8) {
            let mut at_rest = crate::Shared { real_width: Some(width), voice_stop: Stop::At(PRESET_1), ..Default::default() };
            at_rest.in_voice = Some("v".into());
            let fits = !forced_full(at_rest.voice_room());
            let mut st = crate::Shared { real_width: Some(width), voice_stop: Stop::Hidden, hidden_for_chat: true, ..Default::default() };
            st.in_voice = Some("v".into());
            assert_eq!(st.restore_hidden_for_chat(), fits, "{width}");
            assert_eq!(st.voice_stop, if fits { Stop::At(PRESET_1) } else { Stop::Hidden }, "{width}");
        }
    }

    #[test]
    fn a_drag_into_the_hide_zone_lays_the_members_out_with_no_call() {
        use gryt_core::voice_grip::Stop;
        let mut st = crate::Shared { real_width: Some(1700), voice_stop: Stop::At(200), grip_target: Some(Stop::Hidden), ..Default::default() };
        st.in_voice = Some("v".into());
        assert_eq!(st.members_side(st.voice_room()), (0, false));
    }

    #[test]
    fn hiding_the_call_another_way_drops_the_restore() {
        use gryt_core::voice_grip::Stop;
        let mut st = crate::Shared { real_width: Some(2400), voice_stop: Stop::Hidden, hidden_for_chat: true, ..Default::default() };
        assert!(!st.restore_hidden_for_chat());
        assert_eq!(st.voice_stop, Stop::Hidden);
        assert!(!st.hidden_for_chat);
    }

    #[test]
    fn a_hidden_call_comes_back_at_the_width_it_had() {
        use gryt_core::voice_grip::{Stop, PRESET_1};
        let mut st = crate::Shared { voice_stop: Stop::Full, ..Default::default() };
        st.reopen_call();
        assert_eq!(st.voice_stop, Stop::At(PRESET_1), "nothing kept yet");
        st.voice_stop = Stop::Full;
        st.hide_call();
        assert_eq!(st.voice_stop, Stop::Hidden);
        st.reopen_call();
        assert_eq!(st.voice_stop, Stop::Full);
        st.voice_stop = Stop::At(0);
        st.hide_call();
        st.reopen_call();
        assert_eq!(st.voice_stop, Stop::Full, "a drag down to zero doesn't count as a width");
    }

    #[test]
    fn a_voice_channel_without_a_chat_is_open_only_with_its_call() {
        use gryt_core::voice_grip::Stop;
        let row = |id: &str, kind: &str| gryt_session::state::ChannelRow { id: id.into(), kind: kind.into(), ..Default::default() };
        let mut st = crate::Shared { host: "silence.test".into(), voice_stop: Stop::At(448), ..Default::default() };
        st.channels = vec![row("v", "voice"), row("t", "text")];
        (st.open, st.in_voice) = (Some("v".into()), Some("v".into()));
        assert_eq!(st.instead_of_silence(), None);
        st.hide_call();
        assert_eq!(st.instead_of_silence(), Some("t".into()), "the call was put away");
        (st.voice_stop, st.in_voice) = (Stop::At(448), None);
        assert_eq!(st.instead_of_silence(), Some("t".into()), "left the call");
        st.channels[0].text_in_voice = true;
        assert_eq!(st.instead_of_silence(), None, "it has a chat");
    }

    #[test]
    fn an_open_voice_channel_shows_the_call_only_while_you_are_in_it() {
        use gryt_core::voice_grip::Stop;
        let voice = |id: &str| gryt_session::state::ChannelRow { id: id.into(), kind: "voice".into(), ..Default::default() };
        let mut st = crate::Shared { voice_stop: Stop::At(448), ..Default::default() };
        st.channels = vec![voice("a"), voice("b")];
        st.open = Some("a".into());
        assert_eq!(st.server_call(), None, "left the call, so no empty panel");
        st.in_voice = Some("a".into());
        assert_eq!(st.server_call(), Some("a"));
        st.in_voice = Some("b".into());
        assert_eq!(st.server_call(), Some("b"), "reading another channel keeps your own call beside it");
    }
}
