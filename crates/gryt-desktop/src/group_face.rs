use gpui::{div, img, prelude::*, px, AnyElement};
use crate::theme::{rgb};

use gryt_core::dm::{Conversation, Participant};
use gryt_core::group_face as gf;

use crate::{images, theme as t, Shared};

pub fn face(view: &Shared, c: &Conversation, size: f32) -> AnyElement {
    face_on(view, &view.host.clone(), c, size)
}

pub fn face_on(view: &Shared, host: &str, c: &Conversation, size: f32) -> AnyElement {
    let radius = gf::radius(t::radius_md(), size);

    if let Some(file) = c.icon_file_id.as_deref()
        && let Some(image) = crate::file_url_on(view, host, file, true).and_then(|url| images::cache().get(&url))
    {
        return img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(radius))
            .into_any_element();
    }

    let me = Participant {
        server_user_id: view.me.clone(),
        nickname: view
            .members
            .iter()
            .find(|m| m.id == view.me)
            .map(|m| m.name.clone())
            .unwrap_or_default(),
        avatar_file_id: None,
        avatar_worn: None,
    };
    let people = gf::faces(&c.members, Some(&me));
    let cells = gf::cells(people.len(), size);

    div()
        .relative()
        .flex_none()
        .size(px(size))
        .overflow_hidden()
        .rounded(px(radius))
        .bg(rgb(t::NEUTRAL_4))
        .children(
            people
                .iter()
                .zip(cells)
                .map(|(p, cell)| one(view, host, p, cell, size, radius))
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

fn one(view: &Shared, host: &str, p: &Participant, cell: gf::Cell, size: f32, radius: f32) -> AnyElement {
    let (l, tp) = (cell.left < 0.5, cell.top < 0.5);
    let (r, b) = (cell.left + cell.width > size - 0.5, cell.top + cell.height > size - 0.5);
    let round = |d: gpui::Div| {
        let c = px(radius);
        d.when(l && tp, |d| d.rounded_tl(c)).when(r && tp, |d| d.rounded_tr(c)).when(l && b, |d| d.rounded_bl(c)).when(r && b, |d| d.rounded_br(c))
    };
    let slot = div()
        .absolute()
        .left(px(cell.left))
        .top(px(cell.top))
        .w(px(cell.width))
        .h(px(cell.height))
        .overflow_hidden();

    match crate::owls::designed_for(&p.nickname, p.avatar_worn.as_deref())
        .or_else(|| p.avatar_file_id.as_deref().and_then(|f| crate::file_url_on(view, host, f, true)).and_then(|url| images::cache().get(&url)))
        .or_else(|| (host == view.host).then(|| view.avatar_url(&p.server_user_id)).flatten().and_then(|url| images::cache().get(&url)))
    {
        Some(image) => {
            let c = px(radius);
            let pic = img(image).size_full().when(l && tp, |d| d.rounded_tl(c)).when(r && tp, |d| d.rounded_tr(c)).when(l && b, |d| d.rounded_bl(c)).when(r && b, |d| d.rounded_br(c));
            slot.child(pic).into_any_element()
        }
        None => round(slot)
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t::tile_colour(&p.server_user_id)))
            .text_size(px((cell.height * 0.4).max(8.0)))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(&p.nickname))
            .into_any_element(),
    }
}
