use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::theme::{self as t, rgb};
use crate::{pages, Client, Panel, Shared};

const NAME: &str = "tiny-side";

// What a wider window shows in its right column.
fn side(c: &Client, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let info = view.panel == Panel::Messages && view.dm_info_drawer.open();
    crate::panels::pane(c, view, cx).or_else(|| info.then(|| crate::dm_info::panel(view, cx)).flatten())
}

pub fn close(c: &Client) {
    let mut st = c.shared.lock().expect("ui state");
    if st.dm_search {
        st.dm_search = false;
    } else if st.panel == Panel::Messages {
        st.dm_info_drawer.shut(crate::now_ms());
    } else {
        st.panel = Panel::None;
    }
}

// In a phone-sized window that column is a page over the chat. Says whether it's there, too: it's then the one dragged back.
pub fn over_chat(c: &Client, view: &Shared, chat: AnyElement, cx: &mut Context<Client>) -> (AnyElement, bool) {
    thread_local!(static SHOWN: crate::chat_motion::Ghost<Shared> = const { crate::chat_motion::Ghost::new() });
    let open = side(c, view, cx);
    let p = pages::slide(NAME, open.is_some());
    let kept = SHOWN.with(|g| g.hold(open.is_some().then(|| view.clone()), p));
    let page = open.or_else(|| kept.filter(|_| p > 0.0).and_then(|gone| side(c, &gone, cx)));
    let Some(page) = page else { return (chat, false) };
    let page = div().flex().flex_1().min_w(px(0.0)).h_full().bg(rgb(t::NEUTRAL_2)).child(page).into_any_element();
    let page = pages::pulled(NAME, page, |c, _, _| close(c), cx);
    (pages::over(p, |_| chat, |_| page, cx), true)
}

// The right column's own shape, or all of a phone-sized window.
pub fn column(d: gpui::Div, width: f32) -> gpui::Div {
    let d = d.flex().flex_col().h_full();
    if crate::phone_sheet::on() { d.flex_1().min_w(px(0.0)) } else { d.flex_none().w(px(width)).rounded(px(t::radius_lg())) }
}
