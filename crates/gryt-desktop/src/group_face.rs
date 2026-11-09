//! `GroupFace.tsx`: a group's picture, or up to four of its faces.
//!
//! Rounded rather than round, scaled off `--gryt-radius-md` so a group never
//! reads as a person at any size. `gridTemplateAreas` there; GPUI has no
//! grid, so the cells come from `group_face.rs` in Core and each face is
//! absolutely placed inside the square.
//!
//! You go on the end, to fill the grid when the group has fewer than four
//! other people.

use gpui::{div, img, prelude::*, px, rgb, AnyElement};

use gryt_core::dm::{Conversation, Participant};
use gryt_core::group_face as gf;

use crate::{images, theme as t, Shared};

/// The face a conversation shows in a list, a panel or a dialog.
pub fn face(view: &Shared, c: &Conversation, size: f32) -> AnyElement {
    let radius = gf::radius(t::RADIUS_MD, size);

    // An uploaded picture short-circuits the grid.
    if let Some(file) = c.icon_file_id.as_deref()
        && let Some(image) = view.file_url(file, true).and_then(|url| images::cache().get(&url))
    {
        return img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(radius))
            .into_any_element();
    }

    // `self` is you, so the grid fills out on a group of three.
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
        // The grid's own background, which shows where a face is missing.
        .bg(rgb(t::NEUTRAL_4))
        .children(
            people
                .iter()
                .zip(cells)
                .map(|(p, cell)| one(view, p, cell))
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

fn one(view: &Shared, p: &Participant, cell: gf::Cell) -> AnyElement {
    let slot = div()
        .absolute()
        .left(px(cell.left))
        .top(px(cell.top))
        .w(px(cell.width))
        .h(px(cell.height))
        .overflow_hidden();

    match view
        .avatar_url(&p.server_user_id)
        .and_then(|url| images::cache().get(&url))
    {
        Some(image) => slot.child(img(image).size_full()).into_any_element(),
        // `resolveAvatarSrc` draws an owl here. `@gryt/owl` is a TypeScript
        // package this crate does not carry, so a letter on their own colour
        // stands in, as it does everywhere else.
        None => slot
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
