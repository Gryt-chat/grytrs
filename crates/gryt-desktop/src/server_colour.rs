use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::role_order::PRESETS;
use gryt_core::server_overview as so;

use crate::server_pictures::{self as pictures, Which};
use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client};

static OPEN: Mutex<Option<Which>> = Mutex::new(None);

fn key(which: Which) -> &'static str {
    if which == Which::Banner { pictures::COLOUR_KEY } else { pictures::INVITE_COLOUR_KEY }
}

fn pick(c: &mut Client, which: Which, colour: Option<String>) {
    *OPEN.lock().expect("colour menu") = None;
    if which == Which::Banner { pictures::pick_colour(c, colour) } else { pictures::pick_invite_colour(c, colour) }
}

fn custom(c: &mut Client, key: &'static str, hex: String, cx: &mut Context<Client>) {
    pick(c, if key == pictures::COLOUR_KEY { Which::Banner } else { Which::InviteBackground }, Some(hex));
    cx.notify();
}

fn dot(size: f32, colour: Option<u32>) -> gpui::Div {
    let d = div().flex_none().size(px(size)).rounded_full();
    match colour {
        Some(c) => d.bg(gpui::rgb(c)).border_1().border_color(gpui::rgba(0xffffff40)),
        None => d.border_1().border_dashed().border_color(rgb(t::NEUTRAL_8)),
    }
}

// `shown` is what the slot is drawn in now, `held` the colour the owner picked, if there is one.
pub fn button(which: Which, shown: u32, held: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let key = key(which);
    let open = *OPEN.lock().expect("colour menu") == Some(which);
    let hex = format!("#{shown:06x}");
    let trigger = ui::button(("server-colour", which as u64), ui::Tone::Neutral, ui::Size::Small)
        .gap_2()
        .child(dot(14.0, Some(shown)))
        .child(ui::lift(so::COLOUR))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, window, cx| {
            cx.stop_propagation();
            *OPEN.lock().expect("colour menu") = (!open).then_some(which);
            window.refresh();
        }));
    div()
        .flex_none()
        .child(trigger)
        .children(open.then(|| menu(which, held, &hex, cx)))
        .children(crate::colour_picker::is_open(key).then(|| crate::colour_picker::popup(&hex, cx)).flatten())
        .into_any_element()
}

fn menu(which: Which, held: Option<&str>, hex: &str, cx: &mut Context<Client>) -> AnyElement {
    let held = held.map(str::to_lowercase);
    let swatches = PRESETS.iter().enumerate().map(|(i, (name, c))| {
        let on = held.as_deref() == Some(*c);
        div()
            .id(("server-colour-preset", i))
            .relative()
            .cursor_pointer()
            .tooltip(ui::tip(*name))
            .child(dot(22.0, gryt_core::links::parse_hex(c)))
            .when(on, |d| d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).size(px(30.0)).rounded_full().border_2().border_color(rgb(t::TEXT))))
            .on_release(cx.listener(move |this, _, _, cx| {
                pick(this, which, Some(c.to_string()));
                cx.notify();
            }))
    });
    let row = |id: &'static str, lead: AnyElement, label: &str, on: bool| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.0))
            .px_2()
            .rounded(px(t::radius_sm()))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
            .text_size(px(t::TEXT_SM))
            .child(div().flex().flex_none().items_center().justify_center().size(px(16.0)).child(lead))
            .child(div().flex_1().child(label.to_string()))
            .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
    };
    let automatic = if which == Which::Banner { so::AUTOMATIC_COLOUR } else { so::BANNER_COLOUR };
    let hex = hex.to_string();
    gpui::deferred(
        gpui::anchored().snap_to_window_with_margin(px(8.0)).child(
            ui::popover("server-colour-menu")
                .mt_1()
                .p_3()
                .gap_2()
                .occlude()
                .child(div().flex().gap_2().p_1().children(swatches))
                .child(row("server-colour-auto", dot(14.0, None).into_any_element(), automatic, held.is_none()).on_release(cx.listener(move |this, _, _, cx| {
                    pick(this, which, None);
                    cx.notify();
                })))
                .child(row("server-colour-custom", icons::icon(icons::EYEDROPPER_BOLD, 14.0, t::TEXT).into_any_element(), so::CUSTOM_COLOUR, false).on_release(cx.listener(move |_, _, window, cx| {
                    *OPEN.lock().expect("colour menu") = None;
                    crate::colour_picker::toggle(key(which), &hex, custom);
                    window.refresh();
                    cx.notify();
                })))
                .on_mouse_down_out(|_, window, _| {
                    *OPEN.lock().expect("colour menu") = None;
                    window.refresh();
                }),
        ),
    )
    .with_priority(2)
    .into_any_element()
}
