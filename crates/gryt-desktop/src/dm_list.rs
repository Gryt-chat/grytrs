use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use crate::theme::rgb;

use gryt_core::dm::{conversation_title, Entry};
use gryt_core::{dm_rows, trf};

use crate::{emoji, icons, images, theme as t, Client, Shared};

const FACE: f32 = 48.0;

thread_local! {
    static UNREAD: std::cell::RefCell<std::collections::HashMap<(String, String), usize>> = Default::default();
}

// Every server's counts, since the list mixes conversations from all of them.
pub fn set_unread(counts: std::collections::HashMap<(String, String), usize>) {
    UNREAD.with(|u| *u.borrow_mut() = counts);
}

pub fn unread(host: &str, id: &str) -> usize {
    UNREAD.with(|u| u.borrow().get(&(host.to_string(), id.to_string())).copied().unwrap_or(0))
}

pub fn list(
    view: &Shared,
    entries: &[Entry],
    hidden: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let clashes = gryt_core::dm_rows::clashes(entries);
    div()
        .flex()
        .flex_col()
        .children(
            entries
                .iter()
                .map(|e| row(view, e, hidden, clashes.contains(&conversation_title(&e.conversation)), cx))
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

pub fn pinned(view: &Shared, entries: &[Entry], cx: &mut Context<Client>) -> AnyElement {
    let clashes = gryt_core::dm_rows::clashes(entries);
    let n = entries.len();
    let rows: Vec<AnyElement> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let face = row(view, e, false, clashes.contains(&conversation_title(&e.conversation)), cx);
            let key = format!("{}/{}", e.host, e.conversation.conversation_id);
            crate::drag_list::row("dm-pins", crate::drag_list::Axis::Y, i, n, &key, true, face, |d| d, cx)
        })
        .collect();
    let order: Vec<dm_rows::Pin> = entries.iter().map(|e| dm_rows::pin_for(e, &view.me)).collect();
    crate::drag_list::list("dm-pins", div().flex().flex_col(), move |_: &mut Client, from, to, cx| {
        let mut order = order.clone();
        let moved = order.remove(from);
        order.insert(to, moved);
        crate::dm_menu::change_pins(|p| p.reorder(order));
        cx.notify();
    }, cx)
    .children(rows)
    .into_any_element()
}

fn row(
    view: &Shared,
    entry: &Entry,
    hidden: bool,
    clash: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let c = &entry.conversation;
    let title = conversation_title(c);
    let id = c.conversation_id.clone();
    let selected = view.dm_open.as_deref() == Some(id.as_str());
    let unread = unread(&entry.host, &id);
    let pin = dm_rows::pin_for(entry, &view.me);
    let pinned = crate::dm_menu::pins().is_pinned(&pin);

    let quiet = crate::notify_prefs::prefs().conversation_setting(&entry.host, &id, None) == gryt_core::notification_prefs::Level::None;
    let unread = !quiet && unread > 0;
    let last = crate::dm_feeds::store().preview(&dm_rows::preview_key(&entry.host, &id)).filter(|l| !l.is_empty()).unwrap_or_else(|| dm_rows::no_preview_line(entry));
    let when = dm_rows::short_ago(c.last_message_at.as_deref(), crate::now_ms());
    let when = if last.is_empty() || when.is_empty() { when } else { format!("\u{b7} {when}") };
    let clipped = || div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap();
    let rest = if selected { t::ACCENT_3 } else { t::NEUTRAL_2 };

    let open_id = id.clone();
    let menu = crate::dm_menu::Open { at: Default::default(), host: entry.host.clone(), conversation_id: id.clone(), title: title.clone(), pin };
    crate::fade::fill(
        div().id(gpui::SharedString::from(format!("dm-{}-{id}", entry.host))).role(gpui::Role::Button).aria_selected(selected).aria_label(if unread { trf!("{name}, unread", name = title) } else { title.clone() }),
        rgb(rest),
        rgb(if selected { t::ACCENT_3 } else { t::NEUTRAL_4 }),
    )
    .flex()
    .flex_none()
    .w_full()
    .items_center()
    .gap_3()
    .p_2()
    .rounded(px(t::radius_md()))
    .cursor_pointer()
    .when(hidden && !selected, |d| d.opacity(0.55))
    .child(face(view, entry, FACE, rest))
    .child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        clipped()
                            .text_size(px(16.0))
                            .font_family(if unread { t::font_body_bold() } else { t::font_body_medium() })
                            .font_weight(if unread { gpui::FontWeight::BOLD } else { gpui::FontWeight::MEDIUM })
                            .text_color(rgb(t::TEXT))
                            .child(emoji::shortcodes(&title).into_owned()),
                    )
                    .children(clash.then(|| div().flex_none().whitespace_nowrap().text_size(px(14.0)).text_color(rgb(t::MUTED)).child(format!("\u{b7} {}", crate::dm_feeds::store().name(&entry.host))))),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .text_size(px(14.5))
                    .text_color(rgb(t::MUTED))
                    .children((!last.is_empty()).then(|| {
                        clipped()
                            .when(unread, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)))
                            .child(if entry.host == view.host { crate::chat::channel_name(&last, &view.http_base(), false) } else { emoji::shortcodes(&last).into_owned().into_any_element() })
                    }))
                    .children((!when.is_empty()).then(|| div().flex_none().child(when))),
            ),
    )
    .children(quiet.then(|| icons::icon(icons::BELL_SLASH_FILL, 16.0, t::MUTED)))
    .children(pinned.then(|| icons::icon(icons::PUSH_PIN_FILL, 16.0, t::MUTED)))
    .children(unread.then(|| div().flex_none().size(px(9.0)).rounded_full().bg(rgb(t::ACCENT_9))))
    .on_release(
        cx.listener(move |this, _, _, cx| {
            this.open_dm(&open_id);
            cx.notify();
        }),
    )
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.open_dm_menu(crate::dm_menu::Open { at: e.position, ..menu.clone() });
            cx.notify();
        }),
    )
    .into_any_element()
}

// Somebody's picture, or their owl when this app hasn't got one.
pub fn disc(view: &Shared, host: &str, name: &str, worn: Option<&str>, file: Option<&str>, seed: &str, size: f32) -> AnyElement {
    match crate::owls::designed_for(name, worn).or_else(|| file.and_then(|f| crate::file_url_on(view, host, f, true)).and_then(|url| images::cache().get(&url))) {
        Some(image) => img(image).flex_none().size(px(size)).rounded(px(size / 2.0)).into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .bg(rgb(t::tile_colour(seed)))
            .text_size(px(size * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(name))
            .into_any_element(),
    }
}

pub fn face(view: &Shared, entry: &Entry, size: f32, rim: u32) -> AnyElement {
    let c = &entry.conversation;
    let who = c.other.clone().unwrap_or_default();
    if c.is_group() {
        return crate::group_face::face_on(view, &entry.host, c, size);
    }

    // The conversation keeps the picture they had when it was listed. The member list follows a change.
    let (worn, file) = match view.members.iter().find(|m| entry.host == view.host && m.id == who.server_user_id) {
        Some(m) => (m.worn.as_deref(), m.avatar.as_deref()),
        None => (who.avatar_worn.as_deref(), who.avatar_file_id.as_deref()),
    };
    let disc = disc(view, &entry.host, &who.nickname, worn, file, &who.server_user_id, size);

    let presence = (!c.is_group())
        .then(|| {
            view.members
                .iter()
                .find(|m| m.id == who.server_user_id)
                .map(|m| m.presence.clone())
        })
        .flatten();

    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc)
        .children(presence.map(|p| {
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .p(px(3.0))
                .rounded_full()
                .bg(rgb(rim))
                .child(
                    div()
                        .size(px(10.0))
                        .rounded(px(5.0))
                        .bg(rgb(t::presence_colour(&p))),
                )
        }))
        .into_any_element()
}
