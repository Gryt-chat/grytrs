use gryt_core::trf;
use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::role_grid as rg;

use crate::composer::Composer;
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

pub fn section(view: &Shared, find: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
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
                    .child(tr(rg::SECTION_TITLE)),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .line_height(px(t::TEXT_XS * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(tr(rg::SECTION_NOTE)),
            ),
    );

    if view.role_defs.is_empty() {
        body = body.child(muted(tr(gryt_core::role_order::LOADING), t::TEXT_SM));
        return ui::surface(false).child(body).into_any_element();
    }

    let mut roles = grid_roles(view);
    let groups = rg::group_permissions(&view.role_catalogue);
    let pair = view.grid_pair.clone();
    let compare = if view.grid_compare { pair.as_ref().map(|(l, r)| (l.as_str(), r.as_str())) } else { None };
    let mut visible = rg::visible(&groups, &view.grid_query, &roles, compare);
    let shown = rg::shown(&visible);
    if view.grid_query.trim().is_empty() && compare.is_none() {
        visible.push(rg::owner_group(&mut roles, view.is_main_owner.is_some()));
    }
    let width = crate::server_settings::page_width(view) - 2.0 * 16.0 - 2.0;
    let as_matrix = rg::has_room_for_matrix(width, roles.len());

    body = body.child(toolbar(view, &roles, as_matrix, shown, find, cx));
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
    find: &Entity<Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    Composer::sync(find, &view.grid_query, cx);
    let focus = find.read(cx).focus_handle.clone();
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
                        .h(px(36.0))
                        .px_3()
                        .rounded(px(t::radius_field()))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .bg(rgb(t::SURFACE_RAISED))
                        .text_size(px(t::TEXT_SM))
                        .cursor(gpui::CursorStyle::IBeam)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            let focus = focus.clone();
                            window.defer(cx, move |w, cx| w.focus(&focus, cx));
                        })
                        .child(div().flex_1().min_w(px(0.0)).child(find.clone())),
                ),
        );

    if as_matrix && roles.len() > 1 {
        let (left, right) = view.grid_pair.clone().unwrap_or_default();
        let name = |id: &str| roles.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
        let side = |left: bool, current: &str| -> Vec<(String, bool, crate::select::Pick)> {
            roles
                .iter()
                .map(|r| {
                    let id = r.id.clone();
                    let pick: crate::select::Pick = std::rc::Rc::new(move |c: &mut Client| c.set_grid_side(left, &id));
                    (r.name.clone(), r.id == current, pick)
                })
                .collect()
        };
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
                        .on_release(
                            cx.listener(move |this, _, _, cx| {
                                this.set_grid_compare(!on);
                                cx.notify();
                            }),
                        ),
                )
                .child(div().whitespace_nowrap().child(tr(rg::ONLY_WHERE)))
                .child(crate::select::select_small("grid-left", name(&left), side(true, &left), cx))
                .child(div().whitespace_nowrap().child(tr(rg::DIFFERS_FROM)))
                .child(crate::select::select_small("grid-right", name(&right), side(false, &right), cx)),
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

fn matrix(
    groups: &[rg::Group],
    roles: &[rg::GridRole],
    highlight: &[String],
    cx: &mut Context<Client>,
) -> AnyElement {
    let lit = |id: &str| highlight.iter().any(|h| h == id);
    let accent_tint = rgba((t::ACCENT_9 << 8) | 0x1a);

    let r = t::inner(t::radius_md());
    let last_role = roles.len().saturating_sub(1);
    let rows = groups.iter().map(|g| g.permissions.len()).sum::<usize>();
    let mut row_ix = 0;
    let mut header = div()
        .flex()
        .bg(rgb(t::SURFACE_RAISED))
        .rounded_t(r)
        .child(
            div()
                .flex_1()
                .self_center()
                .min_w(px(rg::PERMISSION_COLUMN))
                .px_3()
                .py_2()
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(tr(rg::PERMISSION_HEADER)),
        );
    for (i, role) in roles.iter().enumerate() {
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
                .when(i == last_role, |d| d.rounded_tr(r))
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
            row_ix += 1;
            let bottom = row_ix == rows;
            let cells: Vec<Cell> = roles
                .iter()
                .map(|role| Cell {
                    role: role.id.clone(),
                    on: role.permissions.iter().any(|p| *p == permission.id),
                    locked: gryt_core::role_order::read_only(&role.id) || group.title == tr(gryt_core::role_order::ONLY_OWNERS),
                    lit: lit(&role.id),
                })
                .collect();
            let (label, info, perm, client) = (permission.label.clone(), !permission.description.is_empty(), permission.id.clone(), cx.entity().downgrade());
            table = table.child(crate::lazy::lazy_row(px(ROW_HEIGHT), move |_, _| grid_row(label, info, perm, bottom, cells, client)));
        }
    }
    table.into_any_element()
}

const ROW_HEIGHT: f32 = 37.0;

struct Cell {
    role: String,
    on: bool,
    locked: bool,
    lit: bool,
}

fn grid_row(label: String, info: bool, perm: String, bottom: bool, cells: Vec<Cell>, client: gpui::WeakEntity<Client>) -> AnyElement {
    let r = t::inner(t::radius_md());
    let accent_tint = rgba((t::ACCENT_9 << 8) | 0x1a);
    let last = cells.len().saturating_sub(1);
    let danger = rg::is_destructive(&perm);
    let mut row = div()
        .relative()
        .size_full()
        .flex()
        .items_center()
        .border_t_1()
        .border_color(rgba((t::BORDER << 8) | 0x80))
        .when(bottom, |d| d.rounded_b(r))
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        .children(danger.then(|| div().absolute().left_0().top_0().bottom_0().w(px(3.0)).when(bottom, |d| d.rounded_bl(r)).bg(rgb(t::DANGER_9))))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(rg::PERMISSION_COLUMN))
                .items_center()
                .gap(px(6.0))
                .px_3()
                .py(px(6.0))
                .child(div().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
                .children(info.then(|| div().flex_none().child(icons::icon(icons::INFO_BOLD, 12.0, t::MUTED)))),
        );
    for (i, c) in cells.into_iter().enumerate() {
        let mut cell = div()
            .id(gpui::SharedString::from(format!("grid-{}-{}", c.role, perm)))
            .flex()
            .flex_none()
            .w(px(rg::ROLE_COLUMN))
            .justify_center()
            .py(px(6.0))
            .when(bottom && i == last, |d| d.rounded_br(r))
            .when(c.lit, |d| d.bg(accent_tint))
            .children((c.on || !c.locked).then(|| pill(c.on, c.locked)));
        if !c.locked {
            let (client, perm) = (client.clone(), perm.clone());
            cell = cell.cursor_pointer().on_release(move |_, _, cx| {
                let _ = client.update(cx, |this, cx| {
                    this.toggle_grid_cell(&c.role, &perm);
                    cx.notify();
                });
            });
        }
        row = row.child(cell);
    }
    row.into_any_element()
}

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
                    .child(muted(&trf!("rank {rank}", rank = step.role.rank), t::TEXT_XS))
                    .child(div().ml_auto().child(muted(&rg::permission_count(step.role.permissions.len()), t::TEXT_XS))),
            )
            .child(match rg::rung_line(&step) {
                Some(line) => div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(ui::bold_in(line, t::TEXT))
                    .into_any_element(),
                None => muted(tr(rg::FLOOR), t::TEXT_XS),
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
                    .text_color(rgb(if danger { t::ink(t::DANGER_9) } else { t::TEXT }))
                    .child(label(id));
                if locked {
                    chip = chip.opacity(0.6);
                } else {
                    chip = chip
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(div().text_color(rgb(t::MUTED)).child("\u{d7}"))
                        .on_release(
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
                    .child(ui::bold_in(gryt_core::spans!(rg::TAKES_AWAY, permissions = names.join(", ")), t::TEXT)),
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

// Gryt's PermissionCell in its allow and off states.
fn pill(on: bool, locked: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(40.0))
        .h(px(24.0))
        .rounded_full()
        .border_1()
        .map(|d| if on {
            d.bg(rgba(0x9184ff34)).border_color(rgba((t::ACCENT_9 << 8) | 0x73)).when(!locked, |d| d.hover(|d| d.bg(rgba(0x9083ff42))))
        } else {
            d.bg(rgb(t::SURFACE_RAISED)).border_color(rgb(t::BORDER)).when(!locked, |d| d.hover(|d| d.bg(rgb(t::SURFACE_HOVER)).border_color(rgb(t::ACCENT_LIGHT))))
        })
        .when(locked, |d| d.opacity(0.5))
        .children(on.then(|| icons::icon(icons::CHECK_CIRCLE_FILL, 16.0, t::ACCENT_LIGHT)))
        .into_any_element()
}

fn muted(text: &str, size: f32) -> AnyElement {
    div()
        .text_size(px(size))
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}
