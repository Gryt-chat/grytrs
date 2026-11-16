//! `ForumTagChip` and `ForumTagsField`: a forum's tag palette, edited as
//! chips.
//!
//! Shared by the create dialog and the channel edit dialog, so tags can be
//! set when a forum is made and changed after.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::forum_tags::{chip_label, Tag};

use crate::theme as t;
use crate::{icons, Client, Shared};

/// Where the field is being drawn, since both dialogs have one and they
/// write to different places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Create,
    Edit,
}

/// `ForumTagChip`: a colour swatch, the emoji if it has one, and the name.
/// A square swatch, because a round one next to a round pill reads as a
/// bullet.
pub fn chip(tag: &Tag, active: bool) -> AnyElement {
    let (border, fill, ink) = if active {
        (t::ACCENT_6, t::ACCENT_3, t::ACCENT_11)
    } else {
        (t::BORDER, t::SURFACE_RAISED, t::TEXT)
    };
    let swatch = tag
        .color
        .as_deref()
        .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .unwrap_or(t::ACCENT_9);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(2.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .text_size(px(11.5))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(ink))
        .child(
            div()
                .flex_none()
                .size(px(7.0))
                .rounded(px(2.0))
                .bg(rgb(swatch)),
        )
        .child(crate::emoji::shortcodes(&chip_label(tag)).into_owned())
        .into_any_element()
}

/// One chip in the field, with `Chip`'s own delete button: a 16px X at 70%
/// that comes up to full on hover.
fn editable(owner: Owner, n: usize, tag: &Tag, cx: &mut Context<Client>) -> AnyElement {
    let id = tag.id.clone();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(2.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::TEXT))
        .child(tag.name.clone())
        .child(
            div()
                .id(("tag-x", n as u64))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(16.0))
                .mr(px(-4.0))
                .rounded(px(t::radius_control()))
                .opacity(0.7)
                .cursor_pointer()
                .hover(|d| d.opacity(1.0))
                .child(icons::icon(icons::X_BOLD, 10.0, t::TEXT))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.drop_forum_tag(owner, &id);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// `ForumTagsField`: the chips and the bare input in one box, and the line
/// under it.
pub fn field(
    view: &Shared,
    owner: Owner,
    draft: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let tags = match owner {
        Owner::Create => view.create_tags.clone(),
        Owner::Edit => view.edit_tags.clone(),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(7.0))
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(t::radius_sm()))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .bg(rgb(t::NEUTRAL_3))
                .children(
                    tags.iter()
                        .enumerate()
                        .map(|(n, tag)| editable(owner, n, tag, cx)),
                )
                // The input is bare: no border of its own, since the box
                // around the chips is the control.
                .child(div().flex_1().min_w(px(120.0)).child(draft.clone())),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(rgb(t::NEUTRAL_10))
                .child("Press Enter to add a tag. People pick from these when they post a topic."),
        )
        .into_any_element()
}
