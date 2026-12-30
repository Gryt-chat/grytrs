use gryt_core::lang::tr;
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
pub fn frame(cx: &mut Context<Client>) {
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

pub fn mute_button(id: &'static str, b: &ChannelBrowser, cx: &mut Context<Client>) -> Option<AnyElement> {
    let a = audio(b)?;
    let on = voice_view::share_volume(a) > 0;
    let label = if on { tr("Mute the browser") } else { tr("Unmute the browser") };
    Some(
        sb::round_button(id, if on { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, label)
            .stop_press()
            .on_release(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_share_volume(a, if on { 0 } else { 100 });
                cx.notify();
            }))
            .into_any_element(),
    )
}

pub fn volume(place: &'static str, b: &ChannelBrowser, cx: &mut Context<Client>) -> Option<AnyElement> {
    let a = audio(b)?;
    Some(crate::display::slider(voice_view::share_slider_id(a, place), voice_view::share_volume(a), 0, 200, 1, move |c, v| c.set_share_volume(a, v), cx))
}

// The browser as one of the people in the call: its site's icon as it is, and the page's title for a name.
pub fn tile(b: &ChannelBrowser, w: f32, h: f32, radius: f32, cx: &mut Context<Client>) -> AnyElement {
    let page = sb::page_in(b);
    let muted = audio(b).is_some_and(|a| voice_view::share_volume(a) == 0);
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
        .children(volume("browser-tile", b, cx).map(|v| div().w(px(90.0)).pl(px(8.0)).child(v)))
        .children(mute_button("browser-tile-mute", b, cx))
        .child(sb::round_button("browser-tile-leave", icons::X_BOLD, tr("Leave the browser")).stop_press().on_release(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            sb::leave(&leave);
            cx.notify();
        })));
    let ring = div().absolute().inset_0().rounded(px(radius)).border(px(3.0)).border_color(rgb(t::SUCCESS_9)).opacity(crate::call_motion::fade("browser-plays", plays, 150.0, crate::now_ms(), |p| p));
    div()
        .id("browser-tile")
        .group("browser-tile")
        .role(gpui::Role::Button)
        .aria_label(format!("Open {}", page.title))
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

fn row_sound(b: &ChannelBrowser, muted: bool, cx: &mut Context<Client>) -> AnyElement {
    let glyph = icons::icon(if muted { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, 14.0, t::TEXT);
    let Some(a) = audio(b) else { return glyph.into_any_element() };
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
            this.set_share_volume(a, if muted { 100 } else { 0 });
            cx.notify();
        }))
        .into_any_element()
}

// Only those in the browser see which page it's on. To anyone else it's just open.
pub fn row(view: &Shared, channel: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let b = view.browser.clone();
    if !b.is_open_in(channel) || !b.live {
        return None;
    }
    let inside = inside(&b);
    let page = inside.then(|| sb::page_in(&b));
    let muted = inside && audio(&b).is_some_and(|a| voice_view::share_volume(a) == 0);
    let playing = page.as_ref().is_some_and(|p| p.playing);
    let (icon, title) = page.map_or((0, tr("Shared browser").to_string()), |p| (p.icon, p.title));
    let channel = channel.to_string();
    let in_call = view.in_voice.as_deref() == Some(channel.as_str());
    Some(
        div()
            .id("browser-row")
            .role(gpui::Role::Button)
            .aria_label(title.clone())
            .tooltip(ui::tip(title.clone()))
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(40.0))
            .px_3()
            .rounded(px(14.0))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::NEUTRAL_4)))
            .child(div().flex().flex_none().items_center().justify_center().size(px(24.0)).child(sb::site_icon(icon, 20.0)))
            .child(div().flex_1().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(title))
            .children((playing || muted).then(|| row_sound(&b, muted, cx)))
            .on_release(cx.listener(move |this, _, _, cx| {
                this.open_channel(&channel);
                if inside {
                    show(&mut this.shared.lock().expect("ui state"));
                } else if in_call {
                    sb::join(&b);
                }
                cx.notify();
            }))
            .into_any_element(),
    )
}
