use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::lang::tr;

use crate::phone_size::{plate, row};
use crate::theme::{self as t, rgb};
use crate::{icons, ui, Client, Shared};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    About,
    Notifications,
}

fn close(c: &Client) {
    c.shared.lock().expect("ui state").channel_sheet = None;
}

// What a channel is for and what can be done with it, from a click on its name in a phone-sized window.
pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let page = view.channel_sheet?;
    let channel = view.channels.iter().find(|c| Some(&c.id) == view.open.as_ref())?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close(c));
    let id = channel.id.clone();
    let bold = |size: f32| div().text_size(px(size)).line_height(px(size * 1.3)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT));
    let body = match page {
        Page::About => {
            let about = crate::emoji::shortcodes(channel.description.trim()).into_owned();
            let name = div().flex().items_center().gap_2().child(crate::channel_look::glyph(channel, 20.0, crate::poster::tint(channel).unwrap_or(t::TEXT))).child(bold(20.0).min_w(px(0.0)).truncate().child(crate::chat::channel_name(&channel.name, &view.http_base(), false)));
            let rows = vec![
                row("sheet-pins", icons::PINNED_MESSAGES, tr("Pinned messages"), |c, _, _| {
                    close(c);
                    crate::panels::toggle_pins(c);
                }, cx),
                row("sheet-search", icons::MAGNIFYING_GLASS_BOLD, tr("Search this channel"), |c, _, _| {
                    close(c);
                    c.open_panel(crate::Panel::Search);
                }, cx),
                row("sheet-notifications", icons::BELL, tr("Notifications"), |c, _, _| c.shared.lock().expect("ui state").channel_sheet = Some(Page::Notifications), cx),
                row("sheet-read", icons::CHECK_BOLD, tr("Mark as read"), move |c, _, _| {
                    close(c);
                    c.mark_read(&gryt_core::mark_read::Scope::Conversation { id: id.clone() });
                }, cx),
            ];
            div().flex().flex_col().gap_3().child(name).children((!about.is_empty()).then(|| div().text_size(px(14.5)).line_height(px(21.0)).text_color(rgb(t::MUTED)).child(about))).child(plate(rows))
        }
        Page::Notifications => {
            let rows = crate::sidebar_menu::level_rows(view, &view.host, &gryt_core::notification_prefs::Scope::Channel(id), cx);
            div().flex().flex_col().gap_3().child(bold(20.0).child(tr("Notifications"))).child(div().flex().flex_col().children(rows))
        }
    };
    Some(ui::scrim("channel-sheet").child(ui::dialog(body.p(px(20.0)).pt_6()).text_color(rgb(t::TEXT))).into_any_element())
}
