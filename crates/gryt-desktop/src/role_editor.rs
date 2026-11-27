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
//! `RolePermissionGrid` draws in its own Surface under the two columns.
//!
//! A new role is held in `role_new` until its name field loses focus, then
//! saved under the slug of that name.
//!
//! Gaps. An existing role's name field draws its text rather than taking the
//! caret, and so do the two auto-grant fields.

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};

use gryt_core::role_order as ro;

use crate::composer::Composer;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

const LIST: f32 = 260.0;

impl Client {
    /// `createRole`: a colour nobody has yet, and nothing granted.
    pub fn new_role(&self, cx: &mut Context<Client>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.role_editing.as_deref() == Some(ro::NEW_ROLE) {
                return;
            }
            let taken: Vec<Option<String>> = st.roles.iter().map(|r| r.color.clone()).collect();
            st.role_new = Some(gryt_core::invites::Definition {
                id: ro::NEW_ROLE.into(),
                rank: ro::NEW_RANK,
                color: Some(ro::next_unused_preset(&taken).into()),
                mentionable: Some(false),
                ..Default::default()
            });
            st.role_editing = Some(ro::NEW_ROLE.into());
        }
        self.overview_fields.role_name.update(cx, |f, cx| f.set_text_quietly("", cx));
    }

    /// `commitSettings` while creating: the slug becomes the id, once.
    pub fn commit_new_role(&self, cx: &mut Context<Client>) {
        let name = self.overview_fields.role_name.read(cx).text().to_string();
        let id = ro::slugify(&name);
        let payload = {
            let mut st = self.shared.lock().expect("ui state");
            if st.role_editing.as_deref() != Some(ro::NEW_ROLE) || id.is_empty() {
                return;
            }
            let Some(mut def) = st.role_new.clone() else { return };
            let refused = gryt_core::moderation::refusal(!st.failed, Some(st.token.as_str())).map(|r| r.text().to_string());
            let why = refused.or_else(|| st.roles.iter().any(|r| r.id == id).then(|| ro::taken(&name)));
            if let Some(why) = why {
                toasts::push(&mut st, toasts::line("roles", why, toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            def.id = id.clone();
            def.name = name;
            st.role_editing = Some(id);
            st.role_new = None;
            st.role_saves += 1;
            gryt_core::role_grid::save_payload(&def, &[])
        };
        let _ = self.commands.send(gryt_core::session::Command::SaveRole(payload));
    }

    /// `handleReorder`: the ranks the drop changed, saved one role at a time, and shown at once.
    pub fn reorder_roles(&self, active: &str, over: &str) {
        let payloads = {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(refused) = gryt_core::moderation::refusal(!st.failed, Some(st.token.as_str())) {
                toasts::push(&mut st, toasts::line("roles", refused.text(), toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            let ranked: Vec<ro::Ranked> = st.roles.iter().map(|r| ro::Ranked { id: r.id.clone(), rank: r.rank }).collect();
            let mut payloads = Vec::new();
            for moved in ro::ranks_after_move(&ranked, active, over) {
                if let Some(r) = st.roles.iter_mut().find(|r| r.id == moved.id) {
                    r.rank = moved.rank;
                }
                if let Some(def) = st.role_defs.iter_mut().find(|d| d.id == moved.id) {
                    def.rank = moved.rank;
                    payloads.push(gryt_core::role_grid::save_payload(def, &def.permissions));
                }
            }
            st.role_saves += payloads.len() as u32;
            payloads
        };
        for payload in payloads {
            let _ = self.commands.send(gryt_core::session::Command::SaveRole(payload));
        }
    }

    /// The bin on a role nobody has saved: back to the first role that isn't the owner.
    pub fn discard_new_role(&self) {
        let mut st = self.shared.lock().expect("ui state");
        st.role_new = None;
        st.role_editing = st.roles.iter().find(|r| r.id != ro::OWNER_ROLE).map(|r| r.id.clone());
    }
}

pub fn tab(view: &Shared, name: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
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
                .child(list(view, &ordered, picked.as_deref(), name, cx))
                .child(panel(view, picked.as_deref(), name, cx)),
        )
        .child(crate::role_grid::section(view, cx))
        .children(joins(view))
        .into_any_element()
}

fn list(
    view: &Shared,
    ordered: &[ro::Ranked],
    picked: Option<&str>,
    name: &Entity<Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let creating = picked == Some(ro::NEW_ROLE);
    let typed = name.read(cx).text().to_string();
    let focus = name.read(cx).focus_handle.clone();
    div()
        .id("role-list")
        .flex()
        .flex_none()
        .flex_col()
        .gap_2()
        .w(px(LIST))
        .overflow_y_scroll()
        .children(ordered.iter().filter(|r| r.id == ro::OWNER_ROLE).map(|r| row(view, &r.id, picked == Some(r.id.as_str()), cx)).collect::<Vec<_>>())
        .child({
            let movable: Vec<String> = ordered.iter().filter(|r| r.id != ro::OWNER_ROLE).map(|r| r.id.clone()).collect();
            let n = movable.len();
            let rows: Vec<AnyElement> = movable
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let face = row(view, id, picked == Some(id.as_str()), cx);
                    crate::drag_list::row("roles", crate::drag_list::Axis::Y, i, n, id, true, face, |d| d.opacity(0.85), cx)
                })
                .collect();
            crate::drag_list::list("roles", div().flex().flex_col().gap_2(), move |this: &mut Client, from, to, cx| {
                this.reorder_roles(&movable[from], &movable[to]);
                cx.notify();
            }, cx)
            .children(rows)
        })
        .children(creating.then(|| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::SURFACE_RAISED))
                .px_3()
                .py_2()
                .text_size(px(t::TEXT_SM))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(if typed.is_empty() { "New role".to_string() } else { typed.clone() }),
                )
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ro::UNSAVED))
        }))
        .child(
            ui::button("role-add", ui::Tone::Neutral, ui::Size::Small)
                .flex_none()
                .gap_1()
                .child(icons::icon(icons::PLUS_BOLD, 12.0, t::TEXT))
                .child(crate::ui::lift("New role"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.new_role(cx);
                        window.focus(&focus, cx);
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
        .rounded(px(t::radius_lg()))
        .bg(rgb(if picked { t::NEUTRAL_4 } else { t::SURFACE }))
        .border_1()
        .border_color(rgb(if picked { t::ACCENT_9 } else { t::BORDER }))
        .px_3()
        .py_2()
        // The handle is the whole row, as there; GPUI's 3px threshold keeps a click a click.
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

fn panel(view: &Shared, picked: Option<&str>, name: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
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
    if id == ro::NEW_ROLE {
        return creating(page, view, name, cx);
    }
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
                            .font_family(t::font_body_bold())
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
                    .rounded(px(t::radius_control()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::TRASH_SIMPLE_BOLD, 14.0, t::DANGER))
            })),
    )
    .child(label("Colour"))
    .child(swatches(role.color.as_deref(), cx))
    .children(settings(view, &role.id, role.is_system, cx))
    .into_any_element()
}

/// A role nobody has saved: the name takes the caret, and the id line follows it.
fn creating(page: gpui::Stateful<gpui::Div>, view: &Shared, name: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let typed = name.read(cx).text().to_string();
    let colour = view.role_new.as_ref().and_then(|d| d.color.clone());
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
                    .child(div().w(px(240.0)).child(name.clone()))
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(ro::id_line(true, ro::NEW_ROLE, &typed, false)),
                    ),
            )
            .child(
                div()
                    .id("role-discard")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .rounded(px(t::radius_control()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::TRASH_SIMPLE_BOLD, 14.0, t::DANGER))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.discard_new_role();
                            cx.notify();
                        }),
                    ),
            ),
    )
    .child(label("Colour"))
    .child(swatches(colour.as_deref(), cx))
    .into_any_element()
}

/// Mention, invite and auto-grant, from the role definition. Without the
/// definitions there is nothing true to draw, so nothing is.
fn settings(view: &Shared, id: &str, is_system: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::role_settings as rs;
    let Some(def) = view.role_defs.iter().find(|d| d.id == id) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(on) = def.mentionable.filter(|_| rs::shows_mention(def.mentionable)) {
        out.push(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_1()
                .child(check_row("role-mention", on, rs::MENTION_LABEL, cx.listener(|this, _, _, cx| {
                    this.toggle_role_mention();
                    cx.notify();
                })))
                .child(note(&rs::mention_note(&def.name)))
                .into_any_element(),
        );
    }

    if rs::shows_invite_and_auto(is_system) {
        let (days, messages) = view.role_auto.get(id).cloned().unwrap_or_default();
        out.push(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .w_full()
                        .flex_col()
                        .gap_1()
                        .child(check_row("role-invite", def.grantable_by_invite, rs::INVITE_LABEL, cx.listener(|this, _, _, cx| {
                            this.toggle_role_invite();
                            cx.notify();
                        })))
                        .child(note(&rs::invite_note(is_system))),
                )
                .child(
                    div()
                        .flex()
                        .w_full()
                        .flex_col()
                        .child(bold(rs::AUTO_TITLE))
                        // `<em>and</em>`.
                        .child(
                            div()
                                .w_full()
                                .text_size(px(t::TEXT_XS))
                                .line_height(px(t::TEXT_XS * 1.5))
                                .text_color(rgb(t::MUTED))
                                .child(ui::with_italic(rs::AUTO_NOTE_BEFORE, rs::AUTO_NOTE_AND, rs::AUTO_NOTE_AFTER)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_4()
                        .child(count_field(rs::AFTER_DAYS, &days))
                        .child(count_field(rs::AFTER_MESSAGES, &messages)),
                )
                .child(note(rs::AUTO_PROMOTES))
                .into_any_element(),
        );
    }
    out
}

fn check_row(
    id: &'static str,
    on: bool,
    text: &str,
    on_click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(18.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_7 }))
                .when(on, |d| d.bg(rgb(t::ACCENT_9)))
                .children(on.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT))),
        )
        .child(text.to_string())
        .on_mouse_down(MouseButton::Left, on_click)
        .into_any_element()
}

/// `w-20` with a bottom border, the way the number inputs are drawn.
fn count_field(name: &str, value: &str) -> AnyElement {
    let empty = value.is_empty();
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(t::TEXT_SM))
        .child(div().text_color(rgb(t::MUTED)).child(name.to_string()))
        .child(
            div()
                .w(px(80.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                .child(if empty {
                    gryt_core::role_settings::COUNT_PLACEHOLDER.to_string()
                } else {
                    value.to_string()
                }),
        )
        .into_any_element()
}

fn note(text: &str) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.5))
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}

fn bold(text: &str) -> AnyElement {
    div()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.to_string())
        .into_any_element()
}

/// "When somebody joins": the role a new member starts in, by how they
/// signed in. Its own Surface under the grid.
fn joins(view: &Shared) -> Option<AnyElement> {
    use gryt_core::role_settings as rs;
    if view.role_defs.is_empty() {
        return None;
    }
    let name = |id: &str| {
        view.role_defs.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default()
    };
    let tiers = view.identity_tiers.as_deref();
    let refused = rs::guests_refused(tiers);
    let picker = |label: &str, current: String, disabled: bool| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(t::TEXT_SM))
            .child(div().text_color(rgb(t::MUTED)).child(label.to_string()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .px_3()
                    .rounded(px(t::radius_md()))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .bg(rgb(t::SURFACE_RAISED))
                    .when(disabled, |d| d.opacity(0.5))
                    .child(current)
                    .child(icons::icon(icons::CARET_DOWN_FILL, 10.0, t::MUTED)),
            )
    };

    let mut guest = picker(rs::AS_GUEST, name(&view.role_defaults.local), refused);
    if refused {
        guest = guest.child(div().max_w(px(260.0)).child(note(rs::NO_GUESTS)));
    }

    let mut body = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_3()
        .child(div().flex().w_full().flex_col().child(bold(rs::JOINS_TITLE)).child(note(rs::JOINS_NOTE)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_4()
                .child(picker(rs::WITH_ACCOUNT, name(&view.role_defaults.account), false))
                .child(guest),
        );
    if rs::shows_tier_note(tiers) {
        body = body.child(note(rs::TIER_NOTE));
    }
    Some(ui::surface(false).child(body).into_any_element())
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
