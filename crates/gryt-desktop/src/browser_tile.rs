use gryt_core::lang::{Msg, msg, tr};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{AnyElement, Context, div, prelude::*, px};
use gryt_core::channel_browser::{ChannelBrowser, TRACK};

use crate::shared_browser as sb;
use crate::theme::rgb;
use crate::ui::Release;
use crate::{Client, Shared, icons, theme as t, ui, voice_view};

// Whether the page was drawn in the last frame. Out of sight, it's heard and not sent.
static DRAWN: AtomicBool = AtomicBool::new(false);

pub fn drawn() {
    DRAWN.store(true, Relaxed);
}

// Runs once per frame, after the window is drawn.
pub fn frame(c: &mut Client, cx: &mut Context<Client>) {
    let b = c.shared.lock().expect("ui state").browser.clone();
    let own = sounds(&b);
    for (id, percent) in voice_view::returning_shares().into_iter().filter(|(id, _)| !own.contains(id)) {
        c.set_share_volume(id, percent);
    }
    if let Some(host) = crate::video_receive::sender_of(&b.host) {
        sb::pick_sound(host, inside(&b));
        crate::film::allow(if inside(&b) { sb::loud_tab(host) } else { 0 });
        if inside(&b) && crate::drawn_page::ON.load(Relaxed) {
            let st = c.shared.lock().expect("ui state");
            crate::tab_book::keep(host, (st.http_base(), st.token.clone()));
        }
    }
    apply(c, &b);
    DRAWN.store(false, Relaxed);
    cx.defer(|_| sb::listen_only(!DRAWN.load(Relaxed) && !voice_view::browser_is_elsewhere()));
}

pub fn inside(b: &ChannelBrowser) -> bool {
    !b.host.is_empty() && crate::share_ui::is_watched(&b.host, TRACK)
}

pub fn show(st: &mut Shared) {
    voice_view::focus_browser(true);
    voice_view::make_room(st, true);
}

pub fn minimise(st: &mut Shared) {
    st.voice_fullscreen = false;
    voice_view::focus_browser(false);
    voice_view::make_room(st, false);
}

fn audio(b: &ChannelBrowser) -> Option<u32> {
    crate::video_receive::sender_of(&b.host).map(|id| gryt_core::video_wire::share_audio_id(id, TRACK))
}

fn sounds(b: &ChannelBrowser) -> Vec<u32> {
    let id = crate::video_receive::sender_of(&b.host);
    id.map(|id| sb::sounds_of(id).into_iter().map(|t| gryt_core::video_wire::share_audio_id(id, t)).collect()).unwrap_or_default()
}

// Out of the browser and still in the call.
pub const STOP: Msg = msg("Stop watching");
const SOUND: &str = "browserSound";
static LEVEL: Mutex<Option<Level>> = Mutex::new(None);

// How loud this person has the browser, in every call. All the way up is as loud as the page itself.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Level {
    percent: u32,
    muted: bool,
}

impl Level {
    fn read(v: &serde_json::Value) -> Level {
        Level { percent: v["volume"].as_u64().unwrap_or(50).min(100) as u32, muted: v["muted"] == true }
    }

    fn heard(self) -> u32 {
        if self.muted { 0 } else { self.percent }
    }

    // Sliding to nothing mutes it, and unmuting never leaves it silent.
    fn slid(self, percent: u32) -> Level {
        if percent == 0 { Level { muted: true, ..self } } else { Level { percent, muted: false } }
    }
}

fn level() -> Level {
    *LEVEL.lock().unwrap().get_or_insert_with(|| Level::read(&crate::user_store_file::read().get(SOUND, serde_json::Value::Null)))
}

fn set_level(c: &mut Client, b: &ChannelBrowser, to: Level) {
    *LEVEL.lock().unwrap() = Some(to);
    crate::user_store_file::set(SOUND, serde_json::json!({ "volume": to.percent, "muted": to.muted }));
    apply(c, b);
}

fn apply(c: &mut Client, b: &ChannelBrowser) {
    for a in sounds(b).into_iter().filter(|a| voice_view::share_volume(*a) != level().heard()) {
        c.set_share_volume(a, level().heard());
    }
    for (_, a, loud) in crate::film::heard() {
        let percent = (level().heard() as f32 * loud.clamp(0.0, 1.0)).round() as u32;
        if voice_view::share_volume(a) != percent {
            c.set_share_volume(a, percent);
        }
    }
}

pub fn mute_button(id: &'static str, b: &ChannelBrowser, cx: &mut Context<Client>) -> Option<AnyElement> {
    audio(b)?;
    let (muted, b) = (level().muted, b.clone());
    let label = if muted { tr("Unmute the browser") } else { tr("Mute the browser") };
    Some(
        sb::round_button(id, if muted { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, label)
            .stop_press()
            .on_release(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                set_level(this, &b, Level { muted: !muted, ..level() });
                cx.notify();
            }))
            .into_any_element(),
    )
}

// The slider, and how loud that is in numbers.
pub fn volume(place: &'static str, b: &ChannelBrowser, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (a, b) = (audio(b)?, b.clone());
    let heard = level().heard();
    let slider = crate::display::slider(voice_view::share_slider_id(a, place), heard, 0, 100, 1, move |c, v| set_level(c, &b, level().slid(v)), cx);
    let number = div().flex_none().w(px(40.0)).text_right().text_size(px(t::TEXT_SM)).text_color(rgb(if heard == 0 { t::MUTED } else { t::TEXT })).child(format!("{heard}%"));
    Some(div().flex().flex_1().items_center().gap_2().child(div().flex_1().min_w(px(0.0)).child(slider)).child(number).into_any_element())
}

// The browser as one of the people in the call: its site's icon as it is, and the page's title for a name.
pub fn tile(b: &ChannelBrowser, w: f32, h: f32, radius: f32, cx: &mut Context<Client>) -> AnyElement {
    let page = sb::page_in(b);
    let muted = level().muted;
    let plays = page.playing && !muted;
    let small = h < 110.0;
    let leave = b.clone();
    let acts = div()
        .absolute()
        .top(px(10.0))
        .right(px(10.0))
        .flex()
        .items_center()
        .gap_1()
        .p(px(3.0))
        .rounded(px(13.0))
        .bg(crate::theme::rgba(0x111318e6))
        .invisible()
        .group_hover("browser-tile", |s| s.visible())
        .id("browser-tile-acts")
        .stop_press()
        .children(volume("browser-tile", b, cx).map(|v| div().flex().w(px(138.0)).pl(px(8.0)).child(v)))
        .children(mute_button("browser-tile-mute", b, cx))
        .child(sb::round_button("browser-tile-leave", icons::X_BOLD, tr(STOP)).stop_press().on_release(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            sb::leave(&leave);
            cx.notify();
        })));
    let ring = div().absolute().inset_0().rounded(px(radius)).border(px(3.0)).border_color(rgb(t::SUCCESS_9)).opacity(crate::call_motion::fade("browser-plays", plays, 150.0, crate::now_ms(), |p| p));
    div()
        .id("browser-tile")
        .group("browser-tile")
        .role(gpui::Role::Button)
        .aria_label(gryt_core::trf!("Open {page}", page = page.title))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_4))
        .hover(|s| s.bg(rgb(t::NEUTRAL_5)))
        .cursor_pointer()
        .on_release(cx.listener(|this, _, _, cx| {
            show(&mut this.shared.lock().expect("ui state"));
            cx.notify();
        }))
        .child(sb::site_icon(page.icon, (h * 0.32).clamp(24.0, 84.0)))
        .child(
            div()
                .absolute()
                .bottom(px(if small { 6.0 } else { 9.0 }))
                .left(px(if small { 9.0 } else { 12.0 }))
                .right(px(12.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .children((page.playing || muted).then(|| icons::icon(if muted { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, if small { 12.0 } else { 15.0 }, t::TEXT)))
                .child(div().min_w(px(0.0)).truncate().text_size(px(if small { 13.0 } else { 16.0 })).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::TEXT)).child(page.title)),
        )
        .child(ring)
        .children((!small).then_some(acts))
        .into_any_element()
}

fn row_sound(b: &ChannelBrowser, muted: bool, ink: u32, cx: &mut Context<Client>) -> AnyElement {
    let glyph = icons::icon(if muted { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, 14.0, ink);
    if audio(b).is_none() {
        return glyph.into_any_element();
    }
    let b = b.clone();
    let label = if muted { tr("Unmute the browser") } else { tr("Mute the browser") };
    div()
        .id("browser-row-sound")
        .role(gpui::Role::Button)
        .aria_label(label)
        .tooltip(ui::tip(label.to_string()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded_full()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(t::NEUTRAL_6)))
        .child(glyph)
        .stop_press()
        .on_release(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            set_level(this, &b, Level { muted: !muted, ..level() });
            cx.notify();
        }))
        .into_any_element()
}

// What the menu was opened from. Only that one draws it.
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    Row,
    Button,
}

#[derive(Clone, Copy)]
struct Menu {
    from: From,
    at: gpui::Point<gpui::Pixels>,
    // It's asking before it closes the browser.
    closing: bool,
}

static MENU: Mutex<Option<Menu>> = Mutex::new(None);
// The press that closed the menu. On the button that opened it, the same press mustn't open it again.
static SHUT_BY: Mutex<Option<gpui::Point<gpui::Pixels>>> = Mutex::new(None);

pub fn open_from_button(press: gpui::Point<gpui::Pixels>) {
    if SHUT_BY.lock().unwrap().take() != Some(press) {
        *MENU.lock().unwrap() = Some(Menu { from: From::Button, at: press - gpui::point(px(0.0), px(28.0)), closing: false });
    }
}

fn shut_menu() {
    *MENU.lock().unwrap() = None;
}

// The browser's own menu has more to it. This one is for getting in, getting out and the sound.
pub fn menu(from: From, view: &Shared, b: &ChannelBrowser, channel: &str, inside: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::chat::{menu_item, menu_rule};
    let open_now = (*MENU.lock().unwrap()).filter(|m| m.from == from)?;
    let shut = shut_menu;
    let corner = if from == From::Button { gpui::Anchor::BottomCenter } else { gpui::Anchor::TopLeft };
    let place = |popup: AnyElement| Some(gpui::deferred(ui::edge_padded(open_now.at, corner, popup)).with_priority(2).into_any_element());
    if open_now.closing {
        return place(sb::close_panel(b, shut, cx));
    }
    let mut rows = vec![];
    let (channel, open) = (channel.to_string(), b.clone());
    if inside {
        let go = channel.clone();
        let big = voice_view::browser_is_big();
        rows.push(menu_item("browser-row-show", if big { icons::MINUS_BOLD } else { icons::GLOBE_BOLD }, if big { tr(sb::MINIMISE) } else { tr("Show the browser") }.into(), t::TEXT, move |this, _, _| {
            shut();
            if big {
                return minimise(&mut this.shared.lock().expect("ui state"));
            }
            this.open_channel(&go);
            show(&mut this.shared.lock().expect("ui state"));
        }, cx));
        if let Some(v) = volume("browser-row", b, cx) {
            rows.push(div().flex().items_center().gap_1().h(px(40.0)).pr(px(8.0)).children(mute_button("browser-row-mute", b, cx)).child(v).into_any_element());
        }
        rows.push(menu_rule());
        rows.push(menu_item("browser-row-leave", icons::DOOR_OPEN_BOLD, tr(STOP).into(), t::TEXT, move |this, _, _| {
            shut();
            minimise(&mut this.shared.lock().expect("ui state"));
            sb::leave(&open);
        }, cx));
    } else {
        rows.push(menu_item("browser-row-join", icons::GLOBE_BOLD, tr("Join the browser").into(), t::TEXT, move |_, _, _| {
            shut();
            sb::join(&open);
        }, cx));
    }
    if b.free && !b.all.is_empty() && ["open_private_browser", "open_public_browser"].iter().any(|p| view.may_in_call(p)) {
        rows.push(menu_item("browser-row-another", icons::PLUS_BOLD, tr("Open another browser").into(), t::TEXT, move |_, _, _| {
            shut();
            sb::choose();
        }, cx));
    }
    if sb::may_close(b, &view.me) {
        rows.push(menu_item("browser-row-close", icons::X_BOLD, tr("Close it for everyone").into(), t::DANGER_11, move |_, _, _| {
            *MENU.lock().unwrap() = Some(Menu { closing: true, ..open_now });
        }, cx));
    }
    let popup = ui::popover("browser-row-menu").p(px(4.0)).w(px(230.0)).occlude().on_mouse_down_out(cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
        *SHUT_BY.lock().unwrap() = Some(e.position);
        shut();
        cx.notify();
    })).children(rows);
    place(popup.into_any_element())
}

// Whether the browser is what's shown, with no chat beside it.
pub fn fills(view: &Shared) -> bool {
    view.server_call().is_some() && view.voice_full() && voice_view::browser_is_big() && inside(&view.browser)
}

// The colours of a row that's picked, as the channels have them.
pub fn picked(on: bool) -> Option<(gpui::Rgba, gpui::Rgba)> {
    on.then(|| if t::cupertino() { (rgb(t::NEUTRAL_5), rgb(t::TEXT)) } else { (rgb(t::ACCENT), rgb(t::ON_ACCENT)) })
}

// Only those in the browser see which page it's on. To anyone else it's just open.
pub fn row(view: &Shared, channel: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let b = view.browser.clone();
    let others: Vec<AnyElement> = b.all.iter().filter(|o| o.is_open_in(channel) && o.live && o.host != b.host).map(|o| other(view, o, channel, cx)).collect();
    if !b.is_open_in(channel) || !b.live {
        return (!others.is_empty()).then(|| div().flex().flex_col().w_full().children(others).into_any_element());
    }
    let inside = inside(&b);
    let page = inside.then(|| sb::page_in(&b));
    let muted = inside && level().muted;
    let playing = page.as_ref().is_some_and(|p| p.playing);
    let (icon, title) = page.map_or((0, tr("Shared browser").to_string()), |p| (p.icon, p.title));
    let channel = channel.to_string();
    let in_call = view.in_voice.as_deref() == Some(channel.as_str());
    let menu = menu(From::Row, view, &b, &channel, inside, cx);
    let host = crate::video_receive::sender_of(&b.host).filter(|_| inside);
    let on = fills(view);
    let there = channel.clone();
    let groups = host.map(|h| crate::tab_book::rows(h, TRACK, move |c: &mut Client| {
        c.open_channel(&there);
        show(&mut c.shared.lock().expect("ui state"));
    }, on, cx)).unwrap_or_default();
    // With several groups it's the one that's open that's picked.
    let look = picked(on && groups.is_empty());
    let quiet = if look.is_some() && !t::cupertino() { t::ON_ACCENT } else { t::MUTED };
    // With several groups it goes by whose it is, and each of them by what's in it.
    let title = if groups.is_empty() && others.is_empty() { title } else { whose(view, &b).unwrap_or(title) };
    Some(div().flex().flex_col().w_full().child(
        div()
            .id("browser-row")
            .role(gpui::Role::Button)
            .aria_label(title.clone())
            .when(menu.is_none(), |d| d.tooltip(ui::tip(title.clone())))
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(40.0))
            .px_3()
            .rounded(px(14.0))
            .cursor_pointer()
            .map(|d| match look { Some((fill, ink)) => d.bg(fill).text_color(ink), None => d.hover(|s| s.bg(rgb(t::NEUTRAL_4))) })
            .child(div().flex().flex_none().items_center().justify_center().size(px(24.0)).child(sb::site_icon_in(icon, 20.0, quiet)))
            .child(div().flex_1().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(title))
            .children(private(&b, quiet))
            .children((playing || muted).then(|| row_sound(&b, muted, if look.is_some() && !t::cupertino() { t::ON_ACCENT } else { t::TEXT }, cx)))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                *MENU.lock().unwrap() = (inside || in_call).then_some(Menu { from: From::Row, at: e.position, closing: false });
                cx.notify();
            }))
            .children(menu)
            .on_release(cx.listener(move |this, _, _, cx| {
                if in_call {
                    this.open_channel(&channel);
                }
                if inside {
                    show(&mut this.shared.lock().expect("ui state"));
                } else if in_call {
                    sb::join(&b);
                }
                cx.notify();
            })),
    ).children(groups).children(others).into_any_element())
}

// It goes by its owner, or by whoever opened it when it's for everyone.
fn whose(view: &Shared, b: &ChannelBrowser) -> Option<String> {
    let id = b.owner.as_ref().unwrap_or(&b.opener);
    view.members.iter().find(|m| m.id == *id).map(|m| gryt_core::trf!("{name}\u{2019}s browser", name = m.name))
}

fn private(b: &ChannelBrowser, ink: u32) -> Option<AnyElement> {
    b.owner.is_some().then(|| icons::icon(icons::EYE_SLASH_FILL, 14.0, ink).into_any_element())
}

// One that's open beside the one this person is in, or would join first.
fn other(view: &Shared, b: &ChannelBrowser, channel: &str, cx: &mut Context<Client>) -> AnyElement {
    let title = whose(view, b).unwrap_or_else(|| tr("Shared browser").into());
    let (host, channel, in_call) = (b.host.clone(), channel.to_string(), view.in_voice.as_deref() == Some(channel));
    div()
        .id(gpui::ElementId::Name(format!("browser-row-{host}").into()))
        .role(gpui::Role::Button)
        .aria_label(title.clone())
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .h(px(40.0))
        .px_3()
        .rounded(px(14.0))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(t::NEUTRAL_4)))
        .child(div().flex().flex_none().items_center().justify_center().size(px(24.0)).child(sb::site_icon(0, 20.0)))
        .child(div().flex_1().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(title))
        .children(private(b, t::MUTED))
        .on_release(cx.listener(move |this, _, _, cx| {
            this.open_channel(&channel);
            if in_call {
                sb::go_to(&mut this.shared.lock().expect("ui state"), &host);
            }
            cx.notify();
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_starts_halfway_and_comes_back_as_loud_as_it_was() {
        let first = Level::read(&serde_json::Value::Null);
        assert_eq!((first.heard(), first.slid(80).heard()), (50, 80));
        let quiet = first.slid(80).slid(0);
        assert_eq!((quiet.heard(), Level { muted: false, ..quiet }.heard()), (0, 80));
    }
}
