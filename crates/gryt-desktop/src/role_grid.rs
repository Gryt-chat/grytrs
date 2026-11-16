//! `RolePermissionGrid.tsx`: every role's permissions at once, in its own
//! Surface under the role editor.
//!
//! A toolbar (the filter, the "only where they differ" comparison and a
//! count), then either a matrix or a ladder. The matrix is roles across and
//! permissions down, in groups. The ladder is one role at a time, each
//! showing what it adds to the rank below. Which one is decided by the
//! container's width.
//!
//! Two gaps. The filter draws its text rather than taking the caret, and
//! the two role `Select`s draw their current option, with the menus their
//! own row. The info mark has no tooltip, because GPUI here has none.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::role_grid as rg;

use crate::{icons, theme as t, ui, Client, Shared};

fn grid_roles(view: &Shared) -> Vec<rg::GridRole> {
    view.role_defs
        .iter()
        .map(|d| rg::GridRole {
            id: d.id.clone(),
            name: d.name.clone(),
            color: d.color.clone(),
            rank: d.rank,
            permissions: view.role_drafts.get(&d.id).cloned().unwrap_or_else(|| d.permissions.clone()),
        })
        .collect()
}

pub fn section(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let mut body = div().flex().w_full().min_w(px(0.0)).flex_col().gap_3().child(
        div()
            .flex()
            .w_full()
            .flex_col()
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(rg::SECTION_TITLE),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .line_height(px(t::TEXT_XS * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(rg::SECTION_NOTE),
            ),
    );

    if view.role_defs.is_empty() {
        body = body.child(muted(gryt_core::role_order::LOADING, t::TEXT_SM));
        return ui::surface(false).child(body).into_any_element();
    }

    let roles = grid_roles(view);
    let groups = rg::group_permissions(&view.role_catalogue);
    let pair = view.grid_pair.clone();
    let compare = if view.grid_compare { pair.as_ref().map(|(l, r)| (l.as_str(), r.as_str())) } else { None };
    let visible = rg::visible(&groups, &view.grid_query, &roles, compare);
    let shown = rg::shown(&visible);
    // The Surface's padding and border come off the page width.
    let width = crate::server_settings::page_width(view) - 2.0 * 16.0 - 2.0;
    let as_matrix = rg::has_room_for_matrix(width, roles.len());

    body = body.child(toolbar(view, &roles, as_matrix, shown, cx));
    if shown == 0 {
        body = body.child(
            div()
                .w_full()
                .py_6()
                .flex()
                .justify_center()
                .child(muted(rg::empty_line(view.grid_compare), t::TEXT_SM)),
        );
    } else if as_matrix {
        let highlight: Vec<String> = match (&compare, &pair) {
            (Some(_), Some((l, r))) => vec![l.clone(), r.clone()],
            _ => Vec::new(),
        };
        body = body.child(matrix(&visible, &roles, &highlight, cx));
    } else {
        body = body.child(ladder(&visible, &roles, cx));
    }
    ui::surface(false).child(body).into_any_element()
}

fn toolbar(
    view: &Shared,
    roles: &[rg::GridRole],
    as_matrix: bool,
    shown: usize,
    cx: &mut Context<Client>,
) -> AnyElement {
    let query = view.grid_query.clone();
    let empty = query.is_empty();
    let mut row = div()
        .flex()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(180.0))
                .items_center()
                .gap_2()
                .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 14.0, t::MUTED))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .items_center()
                        .h(px(32.0))
                        .px_3()
                        .rounded(px(t::radius_md()))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .bg(rgb(t::SURFACE_RAISED))
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                        .child(if empty { rg::FILTER_PLACEHOLDER.to_string() } else { query }),
                ),
        );

    if as_matrix && roles.len() > 1 {
        let (left, right) = view.grid_pair.clone().unwrap_or_default();
        let name = |id: &str| roles.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
        let on = view.grid_compare;
        row = row.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(
                    div()
                        .id("grid-compare")
                        .cursor_pointer()
                        .child(checkbox(on, false, false))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.set_grid_compare(!on);
                                cx.notify();
                            }),
                        ),
                )
                .child(div().whitespace_nowrap().child(rg::ONLY_WHERE))
                .child(select(&name(&left)))
                .child(div().whitespace_nowrap().child(rg::DIFFERS_FROM))
                .child(select(&name(&right))),
        );
    }

    row.child(
        div()
            .flex_none()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child(rg::count_line(view.grid_compare, shown, view.role_catalogue.len())),
    )
    .into_any_element()
}

/// Roles across, permissions down. The only thing here allowed to scroll
/// sideways, so the overflow lives on this container.
fn matrix(
    groups: &[rg::Group],
    roles: &[rg::GridRole],
    highlight: &[String],
    cx: &mut Context<Client>,
) -> AnyElement {
    let lit = |id: &str| highlight.iter().any(|h| h == id);
    let accent_tint = rgba((t::ACCENT_9 << 8) | 0x1a);

    let mut header = div()
        .flex()
        .bg(rgb(t::SURFACE_RAISED))
        .child(
            div()
                .flex_none()
                .w(px(rg::PERMISSION_COLUMN))
                .px_3()
                .py_2()
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(rg::PERMISSION_HEADER),
        );
    for role in roles {
        header = header.child(
            div()
                .flex()
                .flex_none()
                .w(px(rg::ROLE_COLUMN))
                .px_1()
                .py_2()
                .flex_col()
                .items_center()
                .justify_end()
                .gap_1()
                .when(lit(&role.id), |d| d.bg(accent_tint))
                .child(dot(role.color.as_deref()))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(t::TEXT_XS * 1.2))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(role.name.clone()),
                )
                .child(div().text_size(px(10.0)).text_color(rgb(t::MUTED)).child(role.rank.to_string())),
        );
    }

    let mut table = div()
        .id("role-grid")
        .flex()
        .flex_col()
        .w_full()
        .overflow_x_scroll()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_size(px(t::TEXT_SM))
        .child(header);

    for group in groups {
        table = table.child(
            div()
                .w_full()
                .bg(rgb(t::SURFACE_RAISED))
                .px_3()
                .py(px(6.0))
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::MUTED))
                .child(group.title.to_uppercase()),
        );
        for permission in &group.permissions {
            let danger = rg::is_destructive(&permission.id);
            let mut row = div()
                .relative()
                .flex()
                .items_center()
                .border_t_1()
                .border_color(rgba((t::BORDER << 8) | 0x80))
                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                // `inset 3px 0 0 var(--gryt-danger)`: a stripe over the left
                // edge. Its own child, because a border colour is every side's.
                .children(danger.then(|| {
                    div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(rgb(t::DANGER_9))
                }))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .w(px(rg::PERMISSION_COLUMN))
                        .items_center()
                        .gap(px(6.0))
                        .px_3()
                        .py(px(6.0))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(permission.label.clone()),
                        )
                        .children((!permission.description.is_empty()).then(|| {
                            div().flex_none().child(icons::icon(icons::INFO_BOLD, 12.0, t::MUTED))
                        })),
                );
            for role in roles {
                let locked = gryt_core::role_order::read_only(&role.id);
                let on = role.permissions.iter().any(|p| *p == permission.id);
                let role_id = role.id.clone();
                let perm = permission.id.clone();
                let mut cell = div()
                    .id(gpui::SharedString::from(format!("grid-{}-{}", role.id, permission.id)))
                    .flex()
                    .flex_none()
                    .w(px(rg::ROLE_COLUMN))
                    .justify_center()
                    .py(px(6.0))
                    .when(lit(&role.id), |d| d.bg(accent_tint))
                    .child(checkbox(on, locked, danger));
                if !locked {
                    cell = cell.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_grid_cell(&role_id.clone(), &perm.clone());
                            cx.notify();
                        }),
                    );
                }
                row = row.child(cell);
            }
            table = table.child(row);
        }
    }
    table.into_any_element()
}

/// The same state one role at a time, for a container too narrow for the
/// grid. Each role shows what it adds to the rank below, which is what a
/// role is.
fn ladder(groups: &[rg::Group], roles: &[rg::GridRole], cx: &mut Context<Client>) -> AnyElement {
    let ids: Vec<String> = groups.iter().flat_map(|g| g.permissions.iter().map(|p| p.id.clone())).collect();
    let label = |id: &str| {
        groups
            .iter()
            .flat_map(|g| g.permissions.iter())
            .find(|p| p.id == id)
            .map(|p| p.label.clone())
            .unwrap_or_else(|| id.to_string())
    };

    let mut col = div().flex().w_full().flex_col();
    for (i, step) in rg::ladder(roles, &ids).into_iter().enumerate() {
        let locked = gryt_core::role_order::read_only(&step.role.id);
        let mut rung = div()
            .flex()
            .w_full()
            .flex_col()
            .gap_2()
            .py_3()
            .when(i > 0, |d| d.border_t_1().border_color(rgb(t::BORDER)))
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(dot(step.role.color.as_deref()))
                    .child(
                        div()
                            .text_size(px(t::TEXT_SM))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(step.role.name.clone()),
                    )
                    .child(muted(&format!("rank {}", step.role.rank), t::TEXT_XS))
                    .child(div().ml_auto().child(muted(&rg::permission_count(step.role.permissions.len()), t::TEXT_XS))),
            )
            .child(match rg::rung_line(&step) {
                Some((before, name, after)) => div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(ui::with_bold(before, &name, after, t::TEXT))
                    .into_any_element(),
                None => muted(rg::FLOOR, t::TEXT_XS),
            });

        if !step.added.is_empty() {
            let mut chips = div().flex().w_full().flex_wrap().gap(px(6.0));
            for id in &step.added {
                let danger = rg::is_destructive(id);
                let role_id = step.role.id.clone();
                let perm = id.clone();
                let mut chip = div()
                    .id(gpui::SharedString::from(format!("rung-{}-{id}", step.role.id)))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(t::radius_sm()))
                    .border_1()
                    .border_color(rgb(if danger { t::DANGER_7 } else { t::BORDER }))
                    .px_2()
                    .py_1()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(if danger { t::DANGER_9 } else { t::TEXT }))
                    .child(label(id));
                if locked {
                    chip = chip.opacity(0.6);
                } else {
                    chip = chip
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(div().text_color(rgb(t::MUTED)).child("\u{d7}"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_grid_cell(&role_id.clone(), &perm.clone());
                                cx.notify();
                            }),
                        );
                }
                chips = chips.child(chip);
            }
            rung = rung.child(chips);
        }
        if !step.removed.is_empty() {
            let names: Vec<String> = step.removed.iter().map(|id| label(id)).collect();
            rung = rung.child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(ui::with_bold(rg::TAKES_AWAY, &names.join(", "), "", t::TEXT)),
            );
        }
        col = col.child(rung);
    }
    col.into_any_element()
}

fn dot(colour: Option<&str>) -> AnyElement {
    let fill = colour
        .and_then(|c| c.strip_prefix('#'))
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or(t::MUTED);
    div().flex_none().size(px(8.0)).rounded(px(4.0)).bg(rgb(fill)).into_any_element()
}

/// `Checkbox`, with the danger tone for a destructive row.
fn checkbox(checked: bool, disabled: bool, danger: bool) -> AnyElement {
    let tone = if danger { t::DANGER_9 } else { t::ACCENT_9 };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(if checked { tone } else { t::NEUTRAL_7 }))
        .when(checked, |d| d.bg(rgb(tone)))
        .when(disabled, |d| d.opacity(0.5))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}

/// `Select size="small"`, drawing its current option.
fn select(current: &str) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(32.0))
        .px_3()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_color(rgb(t::TEXT))
        .child(current.to_string())
        .child(icons::icon(icons::CARET_DOWN_FILL, 10.0, t::MUTED))
        .into_any_element()
}

fn muted(text: &str, size: f32) -> AnyElement {
    div()
        .text_size(px(size))
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}
