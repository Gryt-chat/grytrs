use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::lang::tr;
use gryt_core::dm_rows::{Pin, Pins, PINS_KEY};
use gryt_core::notification_prefs as np;

use crate::sidebar_menu::{group_label, item_in, level_menu, rule};
use crate::theme::rgb;
use crate::{theme as t, Client, Shared};

#[derive(Clone, Debug)]
pub struct Open {
    pub at: gpui::Point<gpui::Pixels>,
    pub host: String,
    pub conversation_id: String,
    pub title: String,
    pub pin: Pin,
}

// One list for every server, saved under the TS client's key, as pins are per device.
fn store() -> &'static Mutex<Pins> {
    static PINS: OnceLock<Mutex<Pins>> = OnceLock::new();
    PINS.get_or_init(|| Mutex::new(Pins::from_json(crate::local_store::get_item(PINS_KEY).as_deref())))
}

pub fn pins() -> Pins {
    store().lock().unwrap().clone()
}

pub fn change_pins(f: impl FnOnce(&mut Pins)) {
    let mut pins = store().lock().unwrap();
    f(&mut pins);
    crate::local_store::set_item(PINS_KEY, pins.to_json());
}

const UNREAD_KEY: &str = "gryt.unreadDms";

// The ones marked unread by hand, on this device only.
fn unread() -> &'static Mutex<BTreeSet<String>> {
    static UNREAD: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    UNREAD.get_or_init(|| Mutex::new(crate::local_store::get_item(UNREAD_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()))
}

pub fn marked_unread(host: &str, id: &str) -> bool {
    let unread = unread().lock().unwrap();
    !unread.is_empty() && unread.contains(&format!("{host}/{id}"))
}

pub fn set_unread(host: &str, id: &str, on: bool) {
    let mut unread = unread().lock().unwrap();
    let key = format!("{host}/{id}");
    if if on { unread.insert(key) } else { unread.remove(&key) } {
        crate::local_store::set_item(UNREAD_KEY, serde_json::to_string(&*unread).unwrap_or_default());
    }
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.dm_menu.clone()?;
    let close: fn(&Client) = Client::close_dm_menu;
    let pinned = pins().is_pinned(&open.pin);
    let waiting = crate::dm_list::unread(&open.host, &open.conversation_id) > 0;

    let mut items: Vec<AnyElement> = vec![group_label(&open.title)];
    let pin = open.pin.clone();
    items.push(item_in("dm-menu-pin", None, if pinned { tr("Unpin") } else { tr("Pin to the top") }.into(), t::TEXT, true, close, move |_, _, _| change_pins(|p| p.set(&pin, !pinned)), cx));
    let (host, id) = (open.host.clone(), open.conversation_id.clone());
    items.push(item_in("dm-menu-read", None, if waiting { tr("Mark as read") } else { tr("Mark as unread") }.into(), t::TEXT, true, close, move |this, _, _| {
        set_unread(&host, &id, !waiting);
        if waiting {
            this.mark_read_on(&host, &gryt_core::mark_read::Scope::Conversation { id: id.clone() });
        }
    }, cx));
    items.push(level_menu(view, open.host.clone(), np::Scope::Channel(open.conversation_id.clone()), None, cx));
    items.push(rule());
    let id = open.conversation_id.clone();
    items.push(item_in("dm-menu-hide", None, tr("Hide this conversation").into(), t::TEXT, true, close, move |this, _, _| this.hide_dm(&id), cx));
    items.push(div().px_3().pb_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Only on this device. Comes back when either of you writes.")).into_any_element());

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_dm_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_dm_menu();
        cx.notify();
    };
    Some(
        crate::ui::backdrop("dm-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    open.at + gpui::point(px(2.0), px(2.0)),
                    gpui::Anchor::TopLeft,
                    div()
                        .id("dm-menu")
                        .child(crate::ui::popup_mark())
                        .flex()
                        .flex_col()
                        .min_w(px(220.0))
                        .max_w(px(280.0))
                        .p_2()
                        .rounded(px(t::radius_popup()))
                        .map(crate::ui::glass)
                        .text_color(rgb(t::TEXT))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(items),
                ),
            )
            .into_any_element(),
    )
}
