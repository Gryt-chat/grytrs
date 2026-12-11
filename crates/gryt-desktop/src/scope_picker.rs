use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::permission_labels::label_for;
use gryt_core::scope::{self, Cell, Rule};

use crate::theme as t;
use crate::{icons, Client, Shared};

pub use gryt_session::state::ScopePicker as State;
pub use gryt_session::state::TemplateRole as Role;

pub fn cell_label(state: Cell) -> &'static str {
    match state {
        Cell::Inherit => "Inherits from the role",
        Cell::Allow => "Allowed here, even if the role cannot elsewhere",
        Cell::Deny => "Denied here, even if the role can elsewhere",
    }
}

fn cell_icon(state: Cell, inherited: bool) -> AnyElement {
    let (glyph, colour, dim) = match state {
        Cell::Allow => (icons::CHECK_BOLD, t::SUCCESS_11, false),
        Cell::Deny => (icons::PROHIBIT_BOLD, t::DANGER_11, false),
        Cell::Inherit if inherited => (icons::CHECK_BOLD, t::MUTED, true),
        Cell::Inherit => (icons::MINUS_BOLD, t::MUTED, true),
    };
    div()
        .when(dim, |d| d.opacity(0.4))
        .child(icons::icon(glyph, 13.0, colour))
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Scope,
    Template,
}

static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PENDING: std::sync::Mutex<Option<gryt_core::session::Command>> = std::sync::Mutex::new(None);

pub fn later(this: &Client, command: gryt_core::session::Command, cx: &mut Context<Client>) {
    *PENDING.lock().expect("pending scope") = Some(command);
    let saves = SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let commands = this.commands.clone();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
        if SAVES.load(std::sync::atomic::Ordering::Relaxed) == saves {
            if let Some(command) = PENDING.lock().expect("pending scope").take() {
                let _ = commands.send(command);
            }
        }
    })
    .detach();
}

pub fn flush(this: &Client) {
    if let Some(command) = cancel() {
        let _ = this.commands.send(command);
    }
}

pub fn cancel() -> Option<gryt_core::session::Command> {
    SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    PENDING.lock().expect("pending scope").take()
}

pub fn matrix(state: &State, locked: bool, target: Target, cx: &mut Context<Client>) -> AnyElement {
    let mut roles = state.roles.clone();
    roles.sort_by_key(|r| r.rank);

    if roles.is_empty() || state.permissions.is_empty() {
        return div()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child("This server has no roles to set permissions for yet.")
            .into_any_element();
    }

    let disabled = locked || state.loading;
    let rules = state.rules.clone();
    div()
        .id("scope-matrix")
        .flex()
        .flex_col()
        .overflow_x_scroll()
        .text_size(px(t::TEXT_XS))
        .child(
            div()
                .flex()
                .items_end()
                .gap_1()
                .p_1()
                .child(
                    div()
                        .flex_none()
                        .w(px(150.0))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child("Permission"),
                )
                .children(roles.iter().map(|role| {
                    div()
                        .flex_none()
                        .w(px(72.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child(role.name.clone())
                })),
        )
        .children(state.permissions.iter().enumerate().map(|(row, permission)| {
            let permission = permission.clone();
            let rules = rules.clone();
            div()
                .flex()
                .items_center()
                .gap_1()
                .p_1()
                .child(
                    div()
                        .flex_none()
                        .w(px(150.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(rgb(t::MUTED))
                        .child(label_for(&permission).to_string()),
                )
                .children(roles.iter().enumerate().map(|(col, role)| {
                    let cell = scope::cell_state(&rules, &role.id, &permission);
                    let inherited = role.permissions.iter().any(|p| *p == permission);
                    let role_id = role.id.clone();
                    let permission = permission.clone();
                    div()
                        .flex()
                        .flex_none()
                        .w(px(72.0))
                        .justify_center()
                        .child(
                            div()
                                .id((
                                    if target == Target::Scope { "cell" } else { "tpl-cell" },
                                    (row * 64 + col) as u64,
                                ))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(24.0))
                                .rounded(px(4.0))
                                .tooltip(crate::ui::tip(cell_label(cell)))
                                .when(!disabled, |d| {
                                    d.cursor_pointer().hover(|s| s.bg(rgb(t::NEUTRAL_4)))
                                })
                                .child(cell_icon(cell, inherited))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        if !disabled {
                                            match target {
                                                Target::Scope => {
                                                    this.click_scope_cell(&role_id, &permission, cx)
                                                }
                                                Target::Template => {
                                                    this.click_template_cell(&role_id, &permission)
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }),
                                ),
                        )
                }))
        }))
        .into_any_element()
}

pub fn picker(
    view: &Shared,
    state: &State,
    folder_half: bool,
    cx: &mut Context<Client>,
) -> Vec<AnyElement> {
    let following = state.folder.is_some() && state.follows_folder;
    let locked = following && state.choice == scope::CUSTOM_VALUE;

    let mut options = Vec::new();
    if !folder_half {
        if let Some((_, name)) = &state.folder {
            options.push((
                scope::follow_folder_label(name.as_deref()),
                Some(scope::FOLLOW_FOLDER_VALUE.to_string()),
            ));
        }
    }
    options.extend(
        scope::options(&state.templates)
            .into_iter()
            .map(|(label, value)| (label, Some(value))),
    );

    let shown = if following {
        scope::FOLLOW_FOLDER_VALUE.to_string()
    } else if state.choice.is_empty() {
        scope::EVERYONE_VALUE.to_string()
    } else {
        state.choice.clone()
    };
    let chosen = options
        .iter()
        .find(|(_, v)| v.as_deref() == Some(shown.as_str()))
        .map(|(label, _)| label.clone())
        .unwrap_or_else(|| "Everyone".to_string());

    let names: Vec<(String, String)> = state
        .roles
        .iter()
        .map(|r| (r.id.clone(), r.name.clone()))
        .collect();
    let line = if following {
        let template = (state.choice != scope::EVERYONE_VALUE
            && state.choice != scope::CUSTOM_VALUE)
            .then(|| {
                state
                    .templates
                    .iter()
                    .find(|(id, _)| *id == state.choice)
                    .and_then(|(_, name)| name.clone())
            })
            .flatten();
        scope::following_folder_description(
            state.folder.as_ref().and_then(|(_, n)| n.as_deref()),
            &state.rules,
            &names,
            template.as_deref(),
        )
    } else if folder_half {
        scope::folder_line(&state.choice, &state.rules, &names)
    } else {
        scope::channel_line(&state.choice, &state.rules, &names)
    };

    let open = view.scope_menu;
    let mut out = vec![crate::create_channel::menu_large(
        if folder_half { "scope-folder" } else { "scope-channel" },
        chosen,
        options,
        open,
        std::rc::Rc::new(|this, open| {
            this.shared.lock().expect("ui state").scope_menu = open;
        }),
        std::rc::Rc::new(|this, value| this.pick_scope(value)),
        cx,
    )];
    out.push(
        div()
            .text_size(px(t::TEXT_XS))
            .line_height(px(16.0))
            .text_color(rgb(t::TEXT))
            .child(line)
            .into_any_element(),
    );
    if state.choice == scope::CUSTOM_VALUE || locked {
        out.push(matrix(state, locked, Target::Scope, cx));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_says_what_it_is() {
        assert_eq!(cell_label(Cell::Inherit), "Inherits from the role");
        assert!(cell_label(Cell::Deny).starts_with("Denied here"));
    }
}
