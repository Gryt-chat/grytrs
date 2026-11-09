//! `ServerRoleEditorTab.tsx`: the roles down the left, the one you picked
//! on the right.
//!
//! A column at `gap-6`: the heading, then a two-column row. The list is a
//! `Surface` per role, highest rank first, draggable except for the owner.
//! Each row carries the colour dot, the name, a clock where the role is
//! given out automatically, and the member count.
//!
//! The owner's panel offers a colour and nothing else, with the reason
//! written out: the server takes a colour-only save for it and refuses the
//! rest.
//!
//! Three gaps. The grid of every role against every permission is
//! `RolePermissionGrid` and has its own row. Dragging a role is `dnd-kit`
//! there; `ranks_after_move` is ported and tested, and no row is draggable
//! here yet. And the name field draws its text rather than taking the
//! caret.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

use gryt_core::role_order as ro;

use crate::{icons, theme as t, ui, Client, Shared};

const LIST: f32 = 260.0;

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    if view.roles.is_empty() {
        return div()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::MUTED))
            .child(ro::LOADING)
            .into_any_element();
    }

    let ranked: Vec<ro::Ranked> = view
        .roles
        .iter()
        .map(|r| ro::Ranked { id: r.id.clone(), rank: r.rank })
        .collect();
    let ordered = ro::by_rank(&ranked);
    let picked = view.role_editing.clone();

    div()
        .flex()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .line_height(px(t::TEXT_SM * 1.5))
                .text_color(rgb(t::MUTED))
                .child(ro::HEADING),
        )
        .child(
            div()
                .flex()
                .w_full()
                .gap_4()
                .flex_1()
                .min_h(px(0.0))
                .child(list(view, &ordered, picked.as_deref(), cx))
                .child(panel(view, picked.as_deref(), cx)),
        )
        .into_any_element()
}

fn list(
    view: &Shared,
    ordered: &[ro::Ranked],
    picked: Option<&str>,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .id("role-list")
        .flex()
        .flex_none()
        .flex_col()
        .gap_2()
        .w(px(LIST))
        .overflow_y_scroll()
        .children(
            ordered
                .iter()
                .map(|r| row(view, &r.id, picked == Some(r.id.as_str()), cx))
                .collect::<Vec<_>>(),
        )
        .child(
            ui::button("role-add", ui::Tone::Neutral, ui::Size::Small)
                .flex_none()
                .gap_1()
                .child(icons::icon(icons::PLUS_BOLD, 12.0, t::TEXT))
                .child("New role")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.new_role();
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn row(view: &Shared, id: &str, picked: bool, cx: &mut Context<Client>) -> AnyElement {
    let Some(role) = view.roles.iter().find(|r| r.id == id) else {
        return div().into_any_element();
    };
    let colour = role
        .color
        .as_deref()
        .and_then(hex)
        .unwrap_or(t::NEUTRAL_8);
    let auto = role.auto_grant_after_days.is_some() || role.auto_grant_after_messages.is_some();
    let which = id.to_string();

    div()
        .id(gpui::SharedString::from(format!("role-{id}")))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(t::RADIUS_LG))
        .bg(rgb(if picked { t::NEUTRAL_4 } else { t::SURFACE }))
        .border_1()
        .border_color(rgb(if picked { t::ACCENT_9 } else { t::BORDER }))
        .px_3()
        .py_2()
        // The handle is the whole row there, with a 5px threshold so a click
        // still selects. Nothing drags here, so a click only selects.
        .cursor_pointer()
        .child(
            div()
                .flex_none()
                .size(px(10.0))
                .rounded(px(5.0))
                .bg(rgb(colour)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::TEXT))
                .child(role.name.clone()),
        )
        // A clock where the role is handed out without anybody doing it.
        .children(auto.then(|| icons::icon(icons::CLOCK_FILL, 12.0, t::MUTED)))
        .child(
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(role.member_count.to_string()),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.edit_role(&which.clone());
                cx.notify();
            }),
        )
        .into_any_element()
}

fn panel(view: &Shared, picked: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let page = div()
        .id("role-panel")
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap_4()
        .overflow_y_scroll();

    let Some(id) = picked else {
        return page
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::MUTED))
                    .child(ro::PICK_ONE),
            )
            .into_any_element();
    };
    let Some(role) = view.roles.iter().find(|r| r.id == id) else {
        return page.into_any_element();
    };

    // The server takes a colour-only save for the owner and refuses the
    // rest, so this panel offers that and says why.
    if ro::read_only(id) {
        return page
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(t::TEXT_SM * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(ro::OWNER_NOTE),
            )
            .child(label("Colour"))
            .child(swatches(role.color.as_deref(), cx))
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .line_height(px(t::TEXT_XS * 1.4))
                    .text_color(rgb(t::MUTED))
                    .child(ro::OWNER_COLOUR_NOTE),
            )
            .into_any_element();
    }

    page.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_family(t::FONT_BODY_BOLD)
                            .font_weight(gpui::FontWeight::BOLD)
                            .border_b_1()
                            .border_color(rgb(t::BORDER))
                            .child(if role.name.is_empty() {
                                ro::NAME_PLACEHOLDER.to_string()
                            } else {
                                role.name.clone()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(ro::id_line(false, &role.id, &role.name, role.is_system)),
                    ),
            )
            // A built-in role has no delete: the server would refuse it.
            .children((!role.is_system).then(|| {
                div()
                    .id("role-delete")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .rounded(px(t::RADIUS_CONTROL))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::TRASH_SIMPLE_BOLD, 14.0, t::DANGER))
            })),
    )
    .child(label("Colour"))
    .child(swatches(role.color.as_deref(), cx))
    .child(label("Permissions"))
    .child(
        // `RolePermissionGrid` is its own row.
        div()
            .w_full()
            .rounded(px(t::RADIUS_MD))
            .bg(rgb(t::NEUTRAL_3))
            .px_3()
            .py_2()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::NEUTRAL_10))
            .child(format!(
                "{} held. The grid is its own row.",
                role.permissions.len()
            )),
    )
    .into_any_element()
}

fn label(text: &str) -> AnyElement {
    div()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}

/// Swatches first, since these ten are one family by construction. Marked
/// with a ring, because no tick colour reads on all ten.
fn swatches(current: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let _ = cx;
    let held = current.map(str::to_lowercase);
    div()
        .flex()
        .flex_wrap()
        .gap_2()
        .children(
            ro::PRESETS
                .iter()
                .map(|(name, value)| {
                    let on = held.as_deref() == Some(&value.to_lowercase());
                    div()
                        .id(gpui::SharedString::from(format!("swatch-{name}")))
                        .flex_none()
                        .size(px(24.0))
                        .rounded(px(12.0))
                        .bg(rgb(hex(value).unwrap_or(t::NEUTRAL_8)))
                        .when(on, |d| {
                            d.border_2().border_color(rgb(t::NEUTRAL_12))
                        })
                        .cursor_pointer()
                })
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

/// `#rrggbb` as the server stores it.
fn hex(value: &str) -> Option<u32> {
    let raw = value.strip_prefix('#')?;
    (raw.len() == 6).then(|| u32::from_str_radix(raw, 16).ok())?
}
