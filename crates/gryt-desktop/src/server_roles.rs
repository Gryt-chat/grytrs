use gryt_core::trf;
use gryt_core::lang::tr;
use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::member_facts::{self as mf, RoleSummary};
use gryt_core::server_roles as sr;

use crate::composer::Composer;
use crate::{emoji, icons, theme as t, toasts, ui, Client, Shared};

impl Client {
    pub fn member_role(&self, add: bool, server_user_id: &str, role: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let refused = if st.failed {
            Some(tr(sr::NOT_CONNECTED))
        } else if st.token.is_empty() {
            Some(tr(sr::JOIN_FIRST))
        } else {
            None
        };
        if let Some(why) = refused {
            return toasts::push(&mut st, toasts::line("member-role", why, toasts::Tone::Bad, crate::now_ms()));
        }
        if add && role == sr::OWNER_ROLE {
            let name = st.members.iter().find(|m| m.id == server_user_id).map_or_else(|| server_user_id.to_string(), |m| m.name.clone());
            st.server_confirm = Some(crate::server_confirm::Pending::MakeOwner { id: server_user_id.to_string(), name });
            return;
        }
        let _ = self.commands.send(gryt_core::session::Command::MemberRole {
            add,
            server_user_id: server_user_id.to_string(),
            role: role.to_string(),
        });
    }
}

pub fn tab(view: &Shared, find: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    Composer::sync(find, &view.roles_query, cx);
    let want = sr::search_placeholder(view.members.len());
    if find.read(cx).placeholder() != want {
        find.update(cx, |f, _| f.set_placeholder(want));
    }
    let focus = find.read(cx).focus_handle.clone();
    let roles: Vec<RoleSummary> = view
        .roles
        .iter()
        .map(|r| RoleSummary {
            id: r.id.clone(),
            name: r.name.clone(),
            rank: r.rank,
        })
        .collect();
    let my_role = (!view.role.is_empty()).then(|| view.role.clone());
    let query = view.roles_query.clone();

    let shown: Vec<&crate::Row> = view
        .members
        .iter()
        .filter(|m| sr::matches(&m.name, &m.id, &query))
        .collect();

    let may_kick = view.permissions.iter().any(|p| p == sr::KICK);
    let may_ban = view.permissions.iter().any(|p| p == sr::BAN);
    let may_replace = view.permissions.iter().any(|p| p == "replace_identity");

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .line_height(px(t::TEXT_SM * 1.5))
                .text_color(rgb(t::MUTED))
                .child(tr(sr::HEADING)),
        )
        .child(
            div()
                .flex()
                .w_full()
                .items_end()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_center()
                        .h(px(36.0))
                        .px_3()
                        .rounded(px(t::radius_control()))
                        .bg(rgb(t::NEUTRAL_3))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_6))
                        .text_size(px(t::TEXT_SM))
                        .cursor(gpui::CursorStyle::IBeam)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            let focus = focus.clone();
                            window.defer(cx, move |w, cx| w.focus(&focus, cx));
                        })
                        .child(div().flex_1().min_w(px(0.0)).child(find.clone())),
                )
                .child(
                    ui::button("roles-refresh", ui::Tone::Neutral, ui::Size::Small)
                        .flex_none()
                        .child(crate::ui::lift(tr(sr::REFRESH)))
                        .on_release(
                            cx.listener(|this, _, _, cx| {
                                this.refresh_roles();
                                cx.notify();
                            }),
                        ),
                ),
        );

    if shown.is_empty() {
        return page
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::MUTED))
                    .child(if query.trim().is_empty() {
                        tr(sr::NO_MEMBERS).to_string()
                    } else {
                        sr::no_match(&query)
                    }),
            )
            .into_any_element();
    }

    page = page.child(
        div().flex().w_full().flex_col().gap_2().children(
            shown
                .into_iter()
                .map(|m| row(view, m, &roles, my_role.as_deref(), may_kick, may_ban, may_replace, cx))
                .collect::<Vec<_>>(),
        ),
    );
    page.into_any_element()
}

fn row(
    view: &Shared,
    m: &crate::Row,
    roles: &[RoleSummary],
    my_role: Option<&str>,
    may_kick: bool,
    may_ban: bool,
    may_replace: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let held: Vec<String> = view
        .member_roles
        .get(&m.id)
        .cloned()
        .unwrap_or_else(|| if m.role.is_empty() { Vec::new() } else { vec![m.role.clone()] });
    let main_owner = view.chooses_owners() && m.id != view.me;
    let outranked = sr::outranked(roles, my_role, &held);
    let (may_kick, may_ban) = (may_kick && outranked, may_ban && outranked);
    let can_act = may_kick || may_ban || may_replace;
    let offered = sr::available(roles, &held, main_owner);
    let name_of = |id: &str| {
        roles
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let tier = mf::Tier::parse(&m.tier);

    div()
        .flex()
        .w_full()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .p_3()
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .max_w_full()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(t::TEXT_SM))
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(emoji::shortcodes(&m.name).to_string()),
                        )
                        .children(tier.map(|tier| {
                            if tier.amber() { crate::server_settings::warning_chip(tier.label().into()) } else { crate::server_settings::neutral_chip(tier.label().into()) }
                        })),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(match m.joined_ms {
                            Some(ms) => trf!("ID: {id} \u{b7} Joined {date}", id = m.id, date = gryt_core::storage::short_day(ms)),
                            None => format!("ID: {}", m.id),
                        }),
                )
                .children(joined_with(view, &m.id, cx)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_2()
                .children(held.is_empty().then(|| {
                    div()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::MUTED))
                        .child(tr(sr::NO_ROLE))
                }))
                .children(
                    held.iter()
                        .map(|r| role_chip(&m.id, r, &name_of(r), main_owner, cx))
                        .collect::<Vec<_>>(),
                )
                .children(sr::shows_picker(&held, &offered, main_owner).then(|| {
                    let options = offered
                        .iter()
                        .map(|r| {
                            let (member, role) = (m.id.clone(), r.id.clone());
                            let pick: crate::select::Pick = Rc::new(move |c: &mut Client| c.member_role(true, &member, &role));
                            (r.name.clone(), false, pick)
                        })
                        .collect();
                    // Full width, as Gryt's is: the group takes its one-line width, then wraps to a column.
                    div().w_full().child(crate::select::select_small(give_id(&m.id), tr(sr::GIVE_A_ROLE), options, cx))
                }))
                .children(can_act.then(|| {
                    let open = view.roles_menu.as_deref() == Some(m.id.as_str());
                    let toggle_id = m.id.clone();
                    let item = |ix: usize, icon: &'static str, label: &'static str, danger: bool, ban: bool| {
                        let colour = if danger { t::DANGER_11 } else { t::TEXT };
                        let (id, name) = (m.id.clone(), m.name.clone());
                        div()
                            .id((gpui::SharedString::from(format!("roles-menu-item-{}", m.id)), ix))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded(px(t::radius_md()))
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(colour))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                            .child(icons::icon(icon, 16.0, colour))
                            .child(label)
                            .on_pick(cx.listener(move |this, _, window, cx| {
                                use crate::server_confirm::Pending;
                                this.shared.lock().expect("ui state").roles_menu = None;
                                let (id, name) = (id.clone(), name.clone());
                                let pending = if ban {
                                    Pending::Ban { id, name, duration: gryt_core::server_confirm::DEFAULT_DURATION, delete_content: true, choosing: false, roles: true }
                                } else {
                                    Pending::Kick { id, name, roles: true }
                                };
                                this.open_server_confirm(pending, window, cx);
                                cx.notify();
                            }))
                    };
                    let kick = may_kick.then(|| item(0, icons::BOOT_FILL, tr("Kick from server"), false, false));
                    let ban = may_ban.then(|| item(1, icons::PROHIBIT_FILL, tr("Ban from server"), true, true));
                    let replace = may_replace.then(|| {
                        let (id, name) = (m.id.clone(), m.name.clone());
                        div()
                            .id(gpui::SharedString::from(format!("roles-menu-replace-{}", m.id)))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded(px(t::radius_md()))
                            .text_size(px(t::TEXT_SM))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                            .child(icons::icon(icons::ARROWS_LEFT_RIGHT_FILL, 16.0, t::TEXT))
                            .child(tr(gryt_core::user_replace::MENU_ITEM))
                            .on_pick(cx.listener(move |this, _, _, cx| {
                                this.open_replace_dialog(&id, &name);
                                cx.notify();
                            }))
                    });
                    let rows = [kick.is_some(), replace.is_some(), ban.is_some()].iter().filter(|x| **x).count();
                    let menu = open.then(|| {
                        let list = div().flex().flex_col().children(kick).children(replace).children(ban);
                        div().absolute().top_0().right_0().w(px(180.0)).h_full().child(gpui::deferred(crate::select::dropdown(&format!("roles-menu-{}", m.id), rows, None, list)).with_priority(1))
                    });
                    div().relative().child(div()
                        .id(gpui::SharedString::from(format!("roles-menu-{}", m.id)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(48.0))
                        .h(px(36.0))
                        .rounded(px(t::radius_control()))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(icons::icon(icons::DOTS_THREE_VERTICAL_BOLD, 16.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                let mut st = this.shared.lock().expect("ui state");
                                st.roles_menu = if st.roles_menu.as_deref() == Some(toggle_id.as_str()) { None } else { Some(toggle_id.clone()) };
                                if st.roles_menu.is_some() {
                                    crate::ui::menu_pressed(e.position);
                                }
                                drop(st);
                                cx.notify();
                            }),
                        )).children(menu)
                })),
        )
        .into_any_element()
}

fn joined_with(view: &Shared, member: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let may = view.permissions_known && view.permissions.iter().any(|p| p == "manage_invites");
    let invite = view.member_invites.as_ref()?.get(member).filter(|_| may)?.clone();
    let state = gryt_core::gallery::invite_state(&invite);
    let label = div()
        .id(gpui::SharedString::from(format!("joined-{member}")))
        .tooltip(ui::tip(state.hint.clone()))
        .font_family(t::font_mono())
        .text_color(rgb(if state.dead { t::NEUTRAL_10 } else { t::TEXT }))
        .when(state.dead, |d| d.line_through())
        .child(state.label.clone());
    let code = invite.code.clone();
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(t::TEXT_XS))
            .child(div().text_color(rgb(t::MUTED)).child(tr("Joined with")))
            .child(label)
            .children(state.reason.map(|r| div().text_color(rgb(t::MUTED)).child(format!("\u{b7} {r}"))))
            .children((!state.dead).then(|| {
                ui::button(gpui::SharedString::from(format!("revoke-{member}")), ui::Tone::Danger, ui::Size::XSmall)
                    .child(tr("Revoke"))
                    .on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.revoke_invite(&code);
                            cx.notify();
                        }),
                    )
            }))
            .into_any_element(),
    )
}

fn give_id(member: &str) -> &'static str {
    static IDS: std::sync::Mutex<std::collections::BTreeMap<String, &'static str>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    IDS.lock()
        .expect("give ids")
        .entry(member.to_string())
        .or_insert_with(|| Box::leak(format!("roles-give-{member}").into_boxed_str()))
}

fn role_chip(member: &str, role: &str, label: &str, main_owner: bool, cx: &mut Context<Client>) -> AnyElement {
    let (owner, removable) = (role == sr::OWNER_ROLE, sr::can_remove(role, main_owner));
    let (member, role) = (member.to_string(), role.to_string());
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .rounded(px(t::radius_control()))
        .px_3()
        .py_1()
        .border_1()
        .border_color(rgb(if owner { t::ACCENT_6 } else { t::BORDER }))
        .bg(rgb(if owner { t::ACCENT_3 } else { t::SURFACE_RAISED }))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(if owner { t::ACCENT_11 } else { t::TEXT }))
        .child(label.to_string())
        .children(removable.then(|| {
            div()
                .id(gpui::SharedString::from(format!("roles-take-{member}-{role}")))
                .cursor_pointer()
                .child(icons::icon(icons::X_BOLD, 10.0, t::MUTED))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.member_role(false, &member, &role);
                        cx.notify();
                    }),
                )
        }))
        .into_any_element()
}
