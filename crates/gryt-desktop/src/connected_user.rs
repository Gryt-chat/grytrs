//! `ConnectedUser`: the people under a voice channel in the sidebar.

use gpui::{div, img, prelude::*, px, rgb, AnyElement, AnimationExt, Context, MouseButton};
use serde_json::Value;

use crate::{icons, images, skeletons, theme as t, Client, Shared};

/// Radix Avatar size="1", and the ring two pixels outside it, thinner than the tile's.
const AVATAR: f32 = 24.0;
const RING: f32 = 2.0;
/// `px-3 py-2` round the 24px avatar.
const ROW_HEIGHT: f32 = 40.0;
const ENTER_MS: u64 = 250;
/// `LiveDot`'s `h-7 w-7`, and Base UI `PreviewCard`'s default open and close delays.
const LIVE: f32 = 28.0;
const CARD_OPEN_MS: i64 = 600;
const CARD_CLOSE_MS: i64 = 300;

/// The one LiveDot the pointer is on or just left, and whether its card has opened.
struct Pointed {
    client: String,
    entered: i64,
    over: bool,
    left: i64,
    open: bool,
}

static POINTED: std::sync::Mutex<Option<Pointed>> = std::sync::Mutex::new(None);

/// The pointer onto or off a dot or its card.
fn point(client: &str, over: bool) {
    let now = crate::now_ms();
    let mut p = POINTED.lock().unwrap();
    match p.as_mut() {
        Some(q) if q.client == client => {
            if over && !q.over && !q.open {
                q.entered = now;
            }
            q.over = over;
            q.left = now;
        }
        _ if over => *p = Some(Pointed { client: client.into(), entered: now, over: true, left: now, open: false }),
        _ => {}
    }
    crate::ANIMATE_UNTIL.fetch_max(now + CARD_OPEN_MS + 50, std::sync::atomic::Ordering::Relaxed);
}

/// Open once the pointer has stayed 600 ms, and shut 300 ms after it leaves both dot and card.
fn settle(q: &mut Pointed, now: i64) -> bool {
    if q.over && now - q.entered >= CARD_OPEN_MS {
        q.open = true;
    }
    if !q.over && now - q.left >= CARD_CLOSE_MS {
        q.open = false;
    }
    q.open
}

fn card_open(client: &str) -> bool {
    let mut p = POINTED.lock().unwrap();
    let open = p.as_mut().filter(|q| q.client == client).is_some_and(|q| settle(q, crate::now_ms()));
    if p.as_ref().is_some_and(|q| q.client == client && !q.over && !q.open) {
        *p = None;
    }
    open
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    pub client: String,
    pub user: String,
    pub name: String,
    pub muted: bool,
    pub deafened: bool,
    pub afk: bool,
    pub camera: bool,
    pub shares: usize,
    pub connecting: bool,
}

/// One per client whose `voiceChannelId` is this channel, in the server's order, as `Object.keys(clients)` gives them.
pub fn seats(roster: &gryt_core::held_presence::Roster, channel: &str) -> Vec<Seat> {
    let flag = |c: &Value, k: &str| c.get(k).and_then(Value::as_bool).unwrap_or(false);
    roster
        .iter()
        .filter(|(_, c)| c.get("voiceChannelId").and_then(Value::as_str) == Some(channel))
        .map(|(client, c)| Seat {
            client: client.clone(),
            user: c.get("serverUserId").and_then(Value::as_str).unwrap_or_default().to_string(),
            name: c.get("nickname").and_then(Value::as_str).unwrap_or_default().to_string(),
            muted: flag(c, "isMuted"),
            deafened: flag(c, "isDeafened"),
            afk: flag(c, "isAFK"),
            camera: flag(c, "cameraEnabled"),
            // `shareCount`: the list when the server sends one, else the one share the flag says.
            shares: match c.get("screenShares").and_then(Value::as_array) {
                Some(list) if !list.is_empty() => list.len(),
                _ => usize::from(flag(c, "screenShareEnabled")),
            },
            connecting: c.get("isConnectedToVoice").and_then(Value::as_bool) == Some(false),
        })
        .collect()
}

/// `ChannelList`'s voice item: the row and its people in one card, outlined in the accent and filled when it's your call.
/// Each channel's seats as last drawn, and the ones that left with where they sat and when.
static LAST: std::sync::Mutex<Option<std::collections::HashMap<String, Vec<Seat>>>> = std::sync::Mutex::new(None);
static LEAVING: std::sync::Mutex<Vec<(String, usize, Seat, i64)>> = std::sync::Mutex::new(Vec::new());

/// The seats to draw: those here, and for 250 ms those that just left, at the place they had.
fn with_leavers(channel: &str, here: &[Seat]) -> Vec<(Seat, bool)> {
    let now = crate::now_ms();
    let mut last = LAST.lock().unwrap();
    let before = last.get_or_insert_with(Default::default).insert(channel.into(), here.to_vec()).unwrap_or_default();
    let mut leaving = LEAVING.lock().unwrap();
    for (ix, seat) in before.into_iter().enumerate() {
        if !here.iter().any(|s| s.client == seat.client) && !leaving.iter().any(|(c, _, s, _)| c == channel && s.client == seat.client) {
            leaving.push((channel.into(), ix, seat, now));
        }
    }
    leaving.retain(|(c, _, s, at)| now - at < ENTER_MS as i64 && !(c == channel && here.iter().any(|h| h.client == s.client)));
    let mut out: Vec<(Seat, bool)> = here.iter().cloned().map(|s| (s, false)).collect();
    for (_, ix, seat, _) in leaving.iter().filter(|(c, ..)| c == channel) {
        out.insert((*ix).min(out.len()), (seat.clone(), true));
    }
    if leaving.iter().any(|(c, ..)| c == channel) {
        crate::ANIMATE_UNTIL.fetch_max(now + ENTER_MS as i64 + 50, std::sync::atomic::Ordering::Relaxed);
    }
    out
}

pub fn card(view: &Shared, channel: &str, row: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let here = with_leavers(channel, &seats(&view.roster, channel));
    if here.is_empty() {
        return row;
    }
    let in_call = view.in_voice.as_deref() == Some(channel);
    let edge = if in_call { rgb(t::ACCENT_6) } else { gpui::rgba(t::ACCENT_A3) };
    let people: Vec<AnyElement> = here
        .iter()
        .map(|(seat, leaving)| {
            let drawn = self::row(view, seat, channel, cx);
            if !leaving {
                return drawn;
            }
            // `AnimatePresence`'s exit: the row folds and fades over the same 250 ms it came in over.
            let exit = gpui::Animation::new(std::time::Duration::from_millis(ENTER_MS)).with_easing(t::motion_ease_in_out);
            div()
                .w_full()
                .overflow_hidden()
                .child(drawn)
                .with_animation(gpui::ElementId::Name(format!("seat-leave-{}", seat.client).into()), exit, |d, v| d.h(px(ROW_HEIGHT * (1.0 - v))).opacity(1.0 - v))
                .into_any_element()
        })
        .collect();
    div()
        .relative()
        .flex()
        .flex_col()
        .items_start()
        .w_full()
        // `outline: 1px`, which sits outside the box and takes no room. GPUI has no outline, so a border 1px out.
        .child(div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).bottom(px(-1.0)).rounded(px(21.0)).border_1().border_color(edge))
        // Behind the lower half of the round row, so the people read as part of it, not a box under it.
        .when(in_call, |d| d.child(div().absolute().top(px(18.0)).left_0().right_0().h(px(22.0)).bg(rgb(t::ACCENT_3))))
        .child(row)
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .pt_2()
                .rounded_b(px(18.0))
                .when(in_call, |d| d.bg(rgb(t::ACCENT_3)))
                .children(people),
        )
        .into_any_element()
}

pub fn row(view: &Shared, seat: &Seat, channel: &str, cx: &mut Context<Client>) -> AnyElement {
    let me = seat.user == view.me;
    let member = view.members.iter().find(|m| m.id == seat.user);
    let worn = member.and_then(|m| m.worn.clone());
    let level = member.map_or(0.0, |m| m.level);
    // Your own state is local and goes out before the server echoes it back.
    let (muted, deafened) = if me { (view.muted, view.deafened) } else { (seat.muted, seat.deafened) };
    let connecting = if me {
        view.in_voice.as_deref() == Some(channel) && view.voice_state == gryt_core::voice_lifecycle::Connection::Connecting
    } else {
        seat.connecting
    };
    let hue = gryt_core::tile_tint::tile_tint(&seat.name, None, Some((Some(&seat.name), worn.as_deref()))).hue;
    let speaking = level > 0.25;
    let picture = crate::owls::designed_for(&seat.name, worn.as_deref())
        .or_else(|| view.avatar_url(&seat.user).and_then(|url| images::cache().get(&url)));
    // `liveCameraFor`: in the call you're in, while its view is hidden, a camera replaces the avatar.
    let hidden = view.in_voice.as_deref() == Some(channel) && view.open.as_deref() != Some(channel);
    let live = hidden.then(|| crate::voice_view::camera_underlay(view, &seat.user)).flatten();
    let card = live.is_some() && card_open(&seat.client);
    let face = match picture {
        Some(image) => img(image).size(px(AVATAR)).rounded(px(AVATAR / 2.0)).into_any_element(),
        None => crate::ui::avatar_for(&seat.name, worn.as_deref(), None, AVATAR).into_any_element(),
    };
    // `speakingRingStyle`: an outline two pixels off the avatar, in its own hue, drawn above the halo.
    let ring = div()
        .absolute()
        .top(px(-2.0 - RING))
        .left(px(-2.0 - RING))
        .size(px(AVATAR + 2.0 * (2.0 + RING)))
        .rounded_full()
        .border(px(RING))
        .border_color(if speaking { gpui::hsla((hue / 360.0) as f32, 0.65, 0.68, 1.0) } else { gpui::transparent_black() });
    let icon = |glyph, colour| icons::icon(glyph, 14.0, colour);
    let status = div()
        .flex()
        .flex_none()
        .gap_1()
        .items_center()
        .when(connecting, |d| d.child(skeletons::bar(skeletons::Variant::Circular, 12.0, Some(12.0))))
        .when(seat.shares > 0, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .text_size(px(t::TEXT_XS))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::ACCENT_9))
                    .child(icon(icons::MONITOR_ARROW_UP_FILL, t::ACCENT_9))
                    .when(seat.shares > 1, |d| d.child(seat.shares.to_string())),
            )
        })
        .when(seat.camera, |d| d.child(icon(icons::CAMERA_FILL, t::ACCENT_9)))
        .when(deafened, |d| d.child(icon(icons::SPEAKER_SLASH_FILL, t::DANGER_8)))
        .when(!deafened && muted, |d| d.child(icon(icons::MICROPHONE_SLASH_FILL, t::DANGER_8)))
        .when(seat.afk, |d| {
            d.child(
                div()
                    .text_size(px(t::TEXT_XS))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::WARNING))
                    .child(crate::ui::lift("AFK")),
            )
        });
    let enter = gpui::Animation::new(std::time::Duration::from_millis(ENTER_MS)).with_easing(t::motion_ease_in_out);
    // `RowPeek`: in the call you're in, while its view is hidden, their newest call message beside the row.
    let peek = hidden.then(|| view.call_bubbles.bubbles.get(&seat.user).and_then(|l| l.last()).map(|b| b.text.clone())).flatten().filter(|t| !t.is_empty());
    let (id, nickname, role) = (seat.user.clone(), seat.name.clone(), member.map(|m| m.role.clone()).unwrap_or_default());
    div()
        .id(gpui::SharedString::from(format!("seat-row-{}", seat.client)))
        .relative()
        .w_full()
        .overflow_hidden()
        // `UserContextMenu`, as on a member row: disconnect, mute and deafen on the server, kick, ban, roles.
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            st.row_menu = None;
            st.user_menu = Some(crate::user_menu::Open { at: e.position, server_user_id: id.clone(), nickname: nickname.clone(), role: role.clone(), popout: None });
            drop(st);
            cx.stop_propagation();
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .px_3()
                .py_2()
                .w_full()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(if live.is_some() { LIVE } else { AVATAR }))
                                .child(crate::voice_view::halo(hue, level, AVATAR))
                                .child(match live {
                                    // Without a second view (Windows) the dot shows the avatar while its card has the camera.
                                    Some(underlay) => live_dot(&seat.client, channel, if card && crate::video_presenter::second_view(underlay).is_none() { face } else { crate::video_presenter::video_tile(underlay, LIVE / 2.0).into_any_element() }, cx),
                                    None => div().relative().size(px(AVATAR)).child(face).child(ring).into_any_element(),
                                }),
                        )
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(t::TEXT_SM))
                                .child(crate::ui::lift(seat.name.clone())),
                        ),
                )
                .child(status),
        )
        .child(crate::probe::probe(format!("seat-row:{}", seat.client)))
        // Placed against where the row was drawn last frame, as the port's other popups are.
        .children(peek.zip(crate::probe::bounds(&format!("seat-row:{}", seat.client))).map(|(text, at)| {
            let slide = gpui::Animation::new(std::time::Duration::from_millis(ENTER_MS)).with_easing(t::motion_ease_in_out);
            // Deferred and anchored, as Gryt portals it: the card and the list both clip, and the peek reaches past them.
            let left = at.left() + px(96.0_f32.min(f32::from(at.size.width) - 8.0));
            div().child(gpui::deferred(
                gpui::anchored().position(gpui::point(left, at.top() + px(2.0))).child(
                    div()
                        .max_w(px(260.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(t::TEXT_XS))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .bg(rgb(0xf4f3ff))
                        .text_color(rgb(0x16151f))
                        .rounded_tl(px(12.0))
                        .rounded_tr(px(12.0))
                        .rounded_br(px(12.0))
                        .rounded_bl(px(4.0))
                        .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.45), offset: gpui::point(px(0.0), px(8.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false }])
                        .child(crate::ui::lift(text.clone()))
                        .with_animation(gpui::ElementId::Name(format!("peek-{}-{text}", seat.client).into()), slide, |d, v| d.opacity(v).ml(px(-6.0 * (1.0 - v)))),
                ),
            )
            .with_priority(1))
        }))
        .children(live.filter(|_| card).zip(crate::probe::bounds(&format!("seat-row:{}", seat.client))).map(|(underlay, at)| {
            live_card(&seat.client, &seat.name, channel, underlay, at, cx)
        }))
        .with_animation(gpui::ElementId::Name(format!("seat-{}", seat.client).into()), enter, |d, v| {
            d.h(px(ROW_HEIGHT * v)).opacity(v)
        })
        .into_any_element()
}

/// `LiveDot`: their camera in a 28px circle ringed in `--gryt-success-11`. A press opens the call.
fn live_dot(client: &str, channel: &str, picture: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let (who, channel) = (client.to_string(), channel.to_string());
    div()
        .id(gpui::SharedString::from(format!("live-dot-{client}")))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(LIVE))
        .rounded_full()
        .bg(rgb(t::ACCENT_4))
        .cursor_pointer()
        .child(picture)
        .child(div().absolute().top(px(-2.0)).left(px(-2.0)).size(px(LIVE + 4.0)).rounded_full().border(px(2.0)).border_color(rgb(t::SUCCESS_11)))
        .on_hover(move |over, _, _| point(&who, *over))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.open_channel(&channel);
            cx.notify();
        }))
        .into_any_element()
}

/// `PreviewCard.Popup`: 208 wide, 16px right of the whole row and centred on it, with the camera and Open the call.
fn live_card(client: &str, name: &str, channel: &str, underlay: u64, row: gpui::Bounds<gpui::Pixels>, cx: &mut Context<Client>) -> AnyElement {
    const HEIGHT: f32 = 8.0 + 108.0 + 8.0 + 32.0 + 8.0;
    let (who, channel) = (client.to_string(), channel.to_string());
    let at = gpui::point(row.right() + px(16.0), row.center().y - px(HEIGHT / 2.0));
    div()
        .child(
            gpui::deferred(
                gpui::anchored().position(at).child(
                    div()
                        .id(gpui::SharedString::from(format!("live-card-{client}")))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w(px(208.0))
                        .p_2()
                        .rounded(px(16.0))
                        .bg(rgb(t::NEUTRAL_2))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_6))
                        .on_hover({
                            let who = who.clone();
                            move |over, _, _| point(&who, *over)
                        })
                        .child(
                            div()
                                .relative()
                                .h(px(108.0))
                                .rounded(px(12.0))
                                .overflow_hidden()
                                .bg(rgb(t::ACCENT_4))
                                .child(crate::video_presenter::video_tile(crate::video_presenter::second_view(underlay).unwrap_or(underlay), 12.0))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(6.0))
                                        .left(px(8.0))
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded_full()
                                        .bg(gpui::rgba(0x111318cc))
                                        .text_size(px(t::TEXT_XS))
                                        .font_family(t::font_body_bold())
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(crate::ui::lift(name.to_string())),
                                ),
                        )
                        .child(
                            div()
                                .id(gpui::SharedString::from(format!("live-open-{client}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(32.0))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(rgb(t::NEUTRAL_5))
                                .hover(|d| d.bg(rgb(t::NEUTRAL_6)))
                                .text_size(px(13.0))
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(t::NEUTRAL_12))
                                .child(crate::ui::lift("Open the call"))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.open_channel(&channel);
                                    cx.notify();
                                })),
                        ),
                ),
            )
            .with_priority(1),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::seats;

    #[test]
    fn the_card_opens_after_a_hover_and_outlasts_the_gap_to_it() {
        let mut q = super::Pointed { client: "c".into(), entered: 0, over: true, left: 0, open: false };
        assert!(!super::settle(&mut q, 500));
        assert!(super::settle(&mut q, 600));
        (q.over, q.left) = (false, 700);
        assert!(super::settle(&mut q, 900), "still open crossing to the card");
        assert!(!super::settle(&mut q, 1000));
    }

    #[test]
    fn a_seat_that_leaves_stays_in_its_place_while_it_folds_away() {
        let seat = |c: &str| super::Seat { client: c.into(), user: c.into(), name: c.into(), muted: false, deafened: false, afk: false, camera: false, shares: 0, connecting: false };
        let shown = |v: Vec<(super::Seat, bool)>| v.into_iter().map(|(s, l)| (s.client, l)).collect::<Vec<_>>();
        assert_eq!(shown(super::with_leavers("leave-test", &[seat("a"), seat("b"), seat("c")])).len(), 3);
        let after = shown(super::with_leavers("leave-test", &[seat("a"), seat("c")]));
        assert_eq!(after, [("a".into(), false), ("b".into(), true), ("c".into(), false)]);
        let back = shown(super::with_leavers("leave-test", &[seat("a"), seat("b"), seat("c")]));
        assert!(back.iter().all(|(_, l)| !l), "coming back cancels the exit");
    }
    use serde_json::json;

    #[test]
    fn a_seat_per_client_in_the_channel_with_its_flags() {
        let roster = vec![
            ("c1".to_string(), json!({ "serverUserId": "a", "nickname": "Druid", "voiceChannelId": "voice", "isMuted": true })),
            ("c2".to_string(), json!({ "serverUserId": "b", "nickname": "Sivert", "voiceChannelId": "other" })),
            ("c3".to_string(), json!({ "serverUserId": "c", "nickname": "Echo", "voiceChannelId": "voice", "isAFK": true, "screenShares": [{}, {}], "isConnectedToVoice": false })),
        ];
        let here = seats(&roster, "voice");
        assert_eq!(here.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Druid", "Echo"]);
        assert!(here[0].muted && !here[0].afk && here[0].shares == 0 && !here[0].connecting);
        assert!(here[1].afk && here[1].shares == 2 && here[1].connecting);
    }
}
