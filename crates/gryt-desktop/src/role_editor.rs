use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::role_order as ro;

use crate::composer::Composer;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

const LIST: f32 = 220.0;

// Role edits wait here until Save; the grid's permission edits wait in role_drafts. Dragging to reorder still sends at once.
#[derive(Clone, Default)]
pub struct RoleDraft {
    pub defs: std::collections::HashMap<String, gryt_core::invites::Definition>,
    pub defaults: [Option<String>; 2],
}

pub fn def(view: &Shared, id: &str) -> Option<gryt_core::invites::Definition> {
    if id == ro::NEW_ROLE {
        return view.role_new.clone();
    }
    view.roles_draft.defs.get(id).cloned().or_else(|| view.role_defs.iter().find(|d| d.id == id).cloned())
}

fn look(view: &Shared, id: &str, name: &str, color: Option<&str>) -> (String, Option<String>) {
    match view.roles_draft.defs.get(id) {
        Some(d) => (d.name.clone(), d.color.clone()),
        None => (name.to_string(), color.map(String::from)),
    }
}

pub fn default_role(view: &Shared, account: bool) -> String {
    let saved = if account { &view.role_defaults.account } else { &view.role_defaults.local };
    view.roles_draft.defaults[account as usize].clone().unwrap_or_else(|| saved.clone())
}

fn same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.contains(p))
}

fn changed_permissions(view: &Shared) -> Vec<String> {
    view.role_defs
        .iter()
        .filter(|d| view.role_drafts.get(&d.id).is_some_and(|draft| !same(draft, &d.permissions)))
        .map(|d| d.id.clone())
        .collect()
}

pub fn dirty(view: &Shared, name: &Entity<Composer>, cx: &gpui::App) -> bool {
    let typed = name.read(cx).text().to_string();
    let renamed = view.role_editing.as_deref().is_some_and(|id| {
        !ro::read_only(id) && id != ro::NEW_ROLE && !typed.is_empty() && def(view, id).is_some_and(|d| d.name != typed)
    });
    let auto = view.role_auto.iter().any(|(id, (days, messages))| {
        id != ro::NEW_ROLE
            && def(view, id).is_some_and(|d| {
                d.auto_grant_after_days != gryt_core::role_settings::parse_count(days)
                    || d.auto_grant_after_messages != gryt_core::role_settings::parse_count(messages)
            })
    });
    view.role_new.is_some()
        || !view.roles_draft.defs.is_empty()
        || view.roles_draft.defaults.iter().any(Option::is_some)
        || !changed_permissions(view).is_empty()
        || renamed
        || auto
}

impl Client {
    pub fn stage_role_def(&self, id: &str, change: impl FnOnce(&mut gryt_core::invites::Definition)) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(saved) = st.role_defs.iter().find(|d| d.id == id).cloned() else { return };
        let mut next = st.roles_draft.defs.get(id).cloned().unwrap_or_else(|| saved.clone());
        change(&mut next);
        if next == saved {
            st.roles_draft.defs.remove(id);
        } else {
            st.roles_draft.defs.insert(id.to_string(), next);
        }
    }

    pub fn save_roles(&mut self, cx: &mut Context<Client>) {
        self.commit_role_name(cx);
        self.commit_role_auto();
        let (payloads, defaults, create) = {
            let mut st = self.shared.lock().expect("ui state");
            if let Some(refused) = gryt_core::moderation::refusal(!st.failed, Some(st.token.as_str())) {
                toasts::push(&mut st, toasts::line("roles", refused.text(), toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            let mut ids: Vec<String> = st.roles_draft.defs.keys().cloned().collect();
            ids.extend(changed_permissions(&st).into_iter().filter(|id| !st.roles_draft.defs.contains_key(id)));
            let mut payloads = Vec::new();
            for id in ids {
                let Some(mut next) = def(&st, &id) else { continue };
                next.permissions = st.role_drafts.get(&id).cloned().unwrap_or_else(|| next.permissions.clone());
                payloads.push(gryt_core::role_grid::save_payload(&next, &next.permissions));
                if let Some(r) = st.roles.iter_mut().find(|r| r.id == id) {
                    (r.name, r.color) = (next.name.clone(), next.color.clone());
                }
                if let Some(d) = st.role_defs.iter_mut().find(|d| d.id == id) {
                    *d = next;
                }
            }
            st.role_saves += payloads.len() as u32;
            let defaults = std::mem::take(&mut st.roles_draft).defaults;
            (payloads, defaults, st.role_new.is_some())
        };
        for payload in payloads {
            let _ = self.commands.send(gryt_core::session::Command::SaveRole(payload));
        }
        for (account, id) in [false, true].into_iter().zip(defaults) {
            if let Some(id) = id {
                self.send_role_default(account, &id);
            }
        }
        if create {
            self.commit_new_role(cx);
        }
    }

    pub fn revert_roles(&mut self, cx: &mut Context<Client>) {
        let creating = {
            let mut st = self.shared.lock().expect("ui state");
            st.roles_draft = RoleDraft::default();
            st.role_drafts = st.role_defs.iter().map(|d| (d.id.clone(), d.permissions.clone())).collect();
            st.role_auto = st
                .role_defs
                .iter()
                .map(|d| {
                    use gryt_core::role_settings::count_text;
                    (d.id.clone(), (count_text(d.auto_grant_after_days), count_text(d.auto_grant_after_messages)))
                })
                .collect();
            st.role_new.is_some()
        };
        if creating {
            self.discard_new_role(cx);
        } else {
            self.show_role_name(cx);
        }
    }

    pub fn new_role(&self, cx: &mut Context<Client>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.role_editing.as_deref() == Some(ro::NEW_ROLE) {
                return;
            }
            let taken: Vec<Option<String>> = st.roles.iter().map(|r| r.color.clone()).collect();
            st.role_auto.remove(ro::NEW_ROLE);
            st.role_new = Some(gryt_core::invites::Definition {
                id: ro::NEW_ROLE.into(),
                rank: ro::NEW_RANK,
                color: Some(ro::next_unused_preset(&taken).into()),
                mentionable: Some(false),
                ..Default::default()
            });
            st.role_editing = Some(ro::NEW_ROLE.into());
        }
        self.show_role_name(cx);
    }

    pub fn commit_role_name(&self, cx: &mut Context<Client>) {
        let (editing, saved) = {
            let st = self.shared.lock().expect("ui state");
            let editing = st.role_editing.clone();
            let saved = editing.as_ref().and_then(|id| def(&st, id)).map(|d| d.name.clone());
            (editing, saved)
        };
        let name = self.overview_fields.role_name.read(cx).text().to_string();
        match editing.as_deref() {
            Some(ro::NEW_ROLE) => {
                if let Some(d) = self.shared.lock().expect("ui state").role_new.as_mut() {
                    d.name = name;
                }
            }
            Some(id) if !ro::read_only(id) => {
                if !name.is_empty() && saved.is_some() {
                    self.stage_role_def(id, move |d| d.name = name);
                }
            }
            _ => {}
        }
    }

    pub fn show_role_name(&self, cx: &mut Context<Client>) {
        let name = {
            let st = self.shared.lock().expect("ui state");
            let id = st.role_editing.clone().unwrap_or_default();
            match def(&st, &id) {
                Some(d) if id != ro::NEW_ROLE => d.name,
                _ => st.roles.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default(),
            }
        };
        self.overview_fields.role_name.update(cx, |f, cx| f.set_text_quietly(name, cx));
        let (days, messages) = {
            let st = self.shared.lock().expect("ui state");
            st.role_editing.as_ref().and_then(|id| st.role_auto.get(id).cloned()).unwrap_or_default()
        };
        for (field, text) in self.overview_fields.role_auto.iter().zip([days, messages]) {
            field.update(cx, |f, cx| f.set_text_quietly(text, cx));
        }
    }

    fn commit_new_role(&self, _cx: &mut Context<Client>) {
        let name = self.shared.lock().expect("ui state").role_new.as_ref().map(|d| d.name.clone()).unwrap_or_default();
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
            let (days, messages) = st.role_auto.remove(ro::NEW_ROLE).unwrap_or_default();
            def.auto_grant_after_days = gryt_core::role_settings::parse_count(&days);
            def.auto_grant_after_messages = gryt_core::role_settings::parse_count(&messages);
            st.role_editing = Some(id);
            st.role_new = None;
            st.role_saves += 1;
            gryt_core::role_grid::save_payload(&def, &[])
        };
        let _ = self.commands.send(gryt_core::session::Command::SaveRole(payload));
    }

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

    pub fn pick_role_colour(&self, value: &str) {
        let creating = {
            let mut st = self.shared.lock().expect("ui state");
            let creating = st.role_editing.as_deref() == Some(ro::NEW_ROLE);
            if creating {
                if let Some(def) = st.role_new.as_mut() {
                    def.color = Some(value.to_string());
                }
            }
            creating
        };
        if !creating {
            let value = value.to_string();
            self.save_role_def(move |d| d.color = Some(value));
        }
    }

    pub fn role_auto_typed(&self, which: u8, cx: &mut Context<Client>) {
        let text = self.overview_fields.role_auto[which as usize].read(cx).text().to_string();
        let mut st = self.shared.lock().expect("ui state");
        let Some(id) = st.role_editing.clone() else { return };
        let held = st.role_auto.entry(id).or_default();
        *(if which == 0 { &mut held.0 } else { &mut held.1 }) = text;
    }

    pub fn discard_new_role(&self, cx: &mut Context<Client>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            st.role_new = None;
            st.role_auto.remove(ro::NEW_ROLE);
            st.role_editing = st.roles.iter().find(|r| r.id != ro::OWNER_ROLE).map(|r| r.id.clone());
        }
        self.show_role_name(cx);
    }
}

pub fn tab(view: &Shared, name: &Entity<Composer>, grid: &Entity<Composer>, auto: &[Entity<Composer>; 2], cx: &mut Context<Client>) -> AnyElement {
    if view.roles.is_empty() {
        return div()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::MUTED))
            .child(tr(ro::LOADING))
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
                .child(tr(ro::HEADING)),
        )
        .child(
            div()
                .flex()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap_4()
                .child(list(view, &ordered, picked.as_deref(), name, cx))
                .child(ui::surface(false).flex_1().flex_basis(px(380.0)).min_w(px(320.0)).child(panel(view, picked.as_deref(), name, auto, cx))),
        )
        .child(crate::role_grid::section(view, grid, cx))
        .children(joins(view, cx))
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
    crate::ui::with_bar("role-list", div()
        .id("role-list")
        .flex()
        .flex_none()
        .flex_1()
        .min_h_0()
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
                        .child(if typed.is_empty() { tr("New role").to_string() } else { typed.clone() }),
                )
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ro::UNSAVED))
        }))
        .child(
            ui::button("role-add", ui::Tone::Neutral, ui::Size::Small)
                .flex_none()
                .gap_1()
                .child(icons::icon(icons::PLUS_BOLD, 12.0, t::TEXT))
                .child(crate::ui::lift(tr("New role")))
                .on_release(
                    cx.listener(move |this, _, window, cx| {
                        this.new_role(cx);
                        window.focus(&focus, cx);
                        cx.notify();
                    }),
                ),
        )).flex_none()
        .into_any_element()
}

fn row(view: &Shared, id: &str, picked: bool, cx: &mut Context<Client>) -> AnyElement {
    let Some(role) = view.roles.iter().find(|r| r.id == id) else {
        return div().into_any_element();
    };
    let (shown_name, shown_colour) = look(view, id, &role.name, role.color.as_deref());
    let colour = shown_colour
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
        .rounded(px(t::radius_md()))
        .when(picked, |d| d.bg(rgb(t::SURFACE_RAISED)))
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .px_3()
        .py_2()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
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
                .text_color(rgb(t::TEXT))
                .child(shown_name),
        )
        .children(auto.then(|| div().flex_none().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ro::AUTO)))
        .child(
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .text_color(rgb(t::MUTED))
                .child(role.member_count.to_string()),
        )
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.edit_role(&which.clone(), cx);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn panel(view: &Shared, picked: Option<&str>, name: &Entity<Composer>, auto: &[Entity<Composer>; 2], cx: &mut Context<Client>) -> AnyElement {
    let page = div().id("role-panel").flex().flex_col().gap_4();

    let Some(id) = picked else {
        return page
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::MUTED))
                    .child(tr(ro::PICK_ONE)),
            )
            .into_any_element();
    };
    if id == ro::NEW_ROLE {
        return creating(page, view, name, auto, cx);
    }
    let Some(role) = view.roles.iter().find(|r| r.id == id) else {
        return page.into_any_element();
    };

    if ro::read_only(id) {
        return page
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(t::TEXT_SM * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(tr(ro::OWNER_NOTE)),
            )
            .child(label(tr("Colour")))
            .child(swatches(look(view, &role.id, &role.name, role.color.as_deref()).1.as_deref(), cx))
            .child(
                div()
                    .w_full()
                    .text_size(px(t::TEXT_XS))
                    .line_height(px(t::TEXT_XS * 1.4))
                    .text_color(rgb(t::MUTED))
                    .child(tr(ro::OWNER_COLOUR_NOTE)),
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
                        div().w(px(240.0)).child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(ro::id_line(false, &role.id, &role.name, role.is_system)),
                    ),
            )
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
    .child(label(tr("Colour")))
    .child(swatches(look(view, &role.id, &role.name, role.color.as_deref()).1.as_deref(), cx))
    .children(settings(view, &role.id, role.is_system, auto, cx))
    .into_any_element()
}

fn creating(page: gpui::Stateful<gpui::Div>, view: &Shared, name: &Entity<Composer>, auto: &[Entity<Composer>; 2], cx: &mut Context<Client>) -> AnyElement {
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
                    .on_release(
                        cx.listener(|this, _, _, cx| {
                            this.discard_new_role(cx);
                            cx.notify();
                        }),
                    ),
            ),
    )
    .child(label(tr("Colour")))
    .child(swatches(colour.as_deref(), cx))
    .children(settings(view, ro::NEW_ROLE, false, auto, cx))
    .into_any_element()
}

fn settings(view: &Shared, id: &str, is_system: bool, auto: &[Entity<Composer>; 2], cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::role_settings as rs;
    let held = def(view, id);
    let Some(def) = held.as_ref() else {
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
                .child(check_row("role-mention", on, tr(rs::MENTION_LABEL), cx.listener(|this, _, _, cx| {
                    this.toggle_role_mention();
                    cx.notify();
                })))
                .child(note(&rs::mention_note(&def.name)))
                .into_any_element(),
        );
    }

    if rs::shows_invite_and_auto(is_system) {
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
                        .child(check_row("role-invite", def.grantable_by_invite, tr(rs::INVITE_LABEL), cx.listener(|this, _, _, cx| {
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
                        .child(bold(tr(rs::AUTO_TITLE)))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(t::TEXT_XS))
                                .line_height(px(t::TEXT_XS * 1.5))
                                .text_color(rgb(t::MUTED))
                                .child(ui::with_italic(tr(rs::AUTO_NOTE_BEFORE), rs::AUTO_NOTE_AND, tr(rs::AUTO_NOTE_AFTER))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_4()
                        .child(count_field(tr(rs::AFTER_DAYS), &auto[0]))
                        .child(count_field(tr(rs::AFTER_MESSAGES), &auto[1])),
                )
                .child(note(tr(rs::AUTO_PROMOTES)))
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
        .on_release(on_click)
        .into_any_element()
}

fn count_field(name: &str, field: &Entity<Composer>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(t::TEXT_SM))
        .child(div().text_color(rgb(t::MUTED)).child(name.to_string()))
        .child(div().w(px(96.0)).child(field.clone()))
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

fn joins(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::role_settings as rs;
    if view.role_defs.is_empty() {
        return None;
    }
    let name = |id: &str| {
        view.role_defs.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default()
    };
    let tiers = view.identity_tiers.as_deref();
    let refused = rs::guests_refused(tiers);
    let mut picker = |id: &'static str, label: &str, account: bool, current: String, refused: bool| {
        let held = &default_role(view, account);
        let options = view
            .role_defs
            .iter()
            .map(|d| {
                let role = d.id.clone();
                let pick: crate::select::Pick = std::rc::Rc::new(move |c: &mut Client| {
                    if refused {
                        c.toast_bad("role-guests", tr(rs::NO_GUESTS));
                    } else {
                        c.set_role_default(account, &role);
                    }
                });
                (d.name.clone(), d.id == *held, pick)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(t::TEXT_SM))
            .child(div().text_color(rgb(t::MUTED)).child(label.to_string()))
            .child(crate::select::select_small(id, current, options, cx))
    };

    let mut guest = picker("role-default-guest", tr(rs::AS_GUEST), false, name(&default_role(view, false)), refused);
    if refused {
        guest = guest.child(div().max_w(px(260.0)).child(note(tr(rs::NO_GUESTS))));
    }

    let mut body = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_3()
        .child(div().flex().w_full().flex_col().child(bold(tr(rs::JOINS_TITLE))).child(note(tr(rs::JOINS_NOTE))))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_4()
                .child(picker("role-default-account", tr(rs::WITH_ACCOUNT), true, name(&default_role(view, true)), false))
                .child(guest),
        );
    if rs::shows_tier_note(tiers) {
        body = body.child(note(tr(rs::TIER_NOTE)));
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

fn swatches(current: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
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
                        .id(gpui::SharedString::from(format!("swatch-{}", name.english())))
                        .flex_none()
                        .size(px(24.0))
                        .rounded(px(12.0))
                        .bg(rgb(hex(value).unwrap_or(t::NEUTRAL_8)))
                        .when(on, |d| {
                            d.border_2().border_color(rgb(t::NEUTRAL_12))
                        })
                        .cursor_pointer()
                        .on_release(
                            cx.listener({
                                let value = value.to_string();
                                move |this, _, _, cx| {
                                    this.pick_role_colour(&value);
                                    cx.notify();
                                }
                            }),
                        )
                })
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

fn hex(value: &str) -> Option<u32> {
    let raw = value.strip_prefix('#')?;
    (raw.len() == 6).then(|| u32::from_str_radix(raw, 16).ok())?
}
