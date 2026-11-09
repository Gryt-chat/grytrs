//! `DeveloperSettings`. Gryt draws it only in a dev build, which this port is.
//! The choices are `settingsStorage`'s dev fields, kept in memory here.

use crate::user_settings::{container, group};
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};
use gryt_core::developer_settings as ds;
use gryt_core::fake_participants as fake;
use std::sync::Mutex;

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

/// The debug verb's way in: `dev <field> <value>`, through the same change.
pub fn set_field(c: &Client, field: &str, value: &str) {
    let n = value.parse::<usize>().unwrap_or(0);
    let on = matches!(value, "on" | "1" | "true");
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
                        .child(icons::icon(icons::PLAY_FILL, 16.0, t::ON_ACCENT))
                        .child("Start")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.say_not_ported("Fake chat");
                            cx.notify();
                        })),
                )
                .child(muted(ds::STOPPED)),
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
                        .font_family(t::FONT_BODY_MEDIUM)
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
                .child(div().font_family(t::FONT_MONO).child(ds::QUERY_FAKE))
                .child(div().flex().flex_wrap().child(div().font_family(t::FONT_MONO).child("?fakedms")).child(ds::QUERY_DMS_TAIL)),
        )
        .into_any_element()
}
