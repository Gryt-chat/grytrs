//! `ServerUserReplaceTab.tsx`: hand an existing membership to a different
//! account, keeping its server user id, messages and roles.
//!
//! A `gap-4` column: the intro, then one Surface with the two member
//! comboboxes and the button. The button opens a `ConfirmDialog`, which is
//! mounted over the settings dialog by `confirm`.
//!
//! The second field fills with a server user id when a member is picked,
//! as it does there. `findings/user-replace.md` has what the server then
//! does with that.
//!
//! One gap: the fields draw their text rather than taking the caret.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::user_replace as ur;

use crate::{images, theme as t, ui, Client, Shared};

fn members(view: &Shared) -> Vec<ur::Member> {
    view.members
        .iter()
        .filter(|m| !gryt_core::fake_participants::is_participant_id(&m.id))
        .map(|m| ur::Member { server_user_id: m.id.clone(), nickname: m.name.clone() })
        .collect()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let list = members(view);
    let submitting = ur::still_submitting(view.replace_since, crate::now_ms());
    let ready = ur::can_submit(submitting, &view.replace_target, &view.replace_new);

    let mut button = ui::button("replace-go", ui::Tone::Primary, ui::Size::Small)
        .child(crate::ui::lift(ur::button_label(submitting)));
    button = if ready {
        button.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.set_replace_confirm(true);
                cx.notify();
            }),
        )
    } else {
        button.opacity(0.5)
    };

    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .line_height(px(t::TEXT_SM * 1.5))
                .child(ur::INTRO),
        )
        .child(
            ui::surface(false).child(
                div()
                    .flex()
                    .w_full()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .w_full()
                            .child(heading(ur::OLD_USER))
                            .child(combobox(view, &list, 0, &view.replace_target, ur::OLD_PLACEHOLDER, cx)),
                    )
                    .child(
                        div()
                            .w_full()
                            .child(heading(ur::NEW_ID))
                            .child(combobox(view, &list, 1, &view.replace_new, ur::NEW_PLACEHOLDER, cx))
                            .child(
                                div()
                                    .mt_1()
                                    .w_full()
                                    .text_size(px(t::TEXT_XS))
                                    .child(ur::NEW_HINT),
                            ),
                    )
                    .child(div().flex().w_full().justify_end().mt_2().child(button)),
            ),
        )
        .into_any_element()
}

fn heading(text: &str) -> AnyElement {
    div()
        .mb_1()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.to_string())
        .into_any_element()
}

/// `MemberCombobox`: the picked member's avatar, a field showing their name
/// or what was typed, and under it the first twelve matches.
fn combobox(
    view: &Shared,
    list: &[ur::Member],
    which: u8,
    value: &str,
    placeholder: &str,
    cx: &mut Context<Client>,
) -> AnyElement {
    let picked = view.members.iter().find(|m| m.id == value);
    let shown = ur::display_value(value, list).to_string();
    let empty = shown.is_empty();
    let open = view.replace_open == Some(which);

    let mut wrap = div()
        .relative()
        .w_full()
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .gap_2()
                .children(picked.map(|m| avatar(view, &m.id, &m.name)))
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("replace-field-{which}")))
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_center()
                        .h(px(36.0))
                        .px_3()
                        .rounded(px(t::radius_md()))
                        .border_1()
                        .border_color(rgb(if open { t::ACCENT_9 } else { t::BORDER }))
                        .bg(rgb(t::SURFACE_RAISED))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                        .cursor_text()
                        .child(if empty { placeholder.to_string() } else { shown })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.focus_replace_field(which);
                                cx.notify();
                            }),
                        ),
                ),
        );

    let matches = ur::filter(list, if picked.is_some() { "" } else { value });
    if open && !matches.is_empty() {
        let rows: Vec<AnyElement> = matches
            .iter()
            .map(|m| {
                let row_view = view.members.iter().find(|r| r.id == m.server_user_id);
                let joined = row_view
                    .and_then(|r| r.joined_ms)
                    .map(|ms| crate::at_format(ms, "%-d %b %Y"))
                    .unwrap_or_else(|| ur::UNKNOWN_JOINED.to_string());
                let id = m.server_user_id.clone();
                div()
                    .id(gpui::SharedString::from(format!("replace-pick-{which}-{}", m.server_user_id)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(6.0))
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                    .child(avatar(view, &m.server_user_id, &m.nickname))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_col()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(t::TEXT_SM))
                                    .child(m.nickname.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(t::TEXT_XS))
                                    .child(format!("Joined {joined}")),
                            ),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.pick_replace_member(which, &id.clone());
                            cx.notify();
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        // Deferred, or the second field's block paints over the first one's
        // list: it is a later sibling.
        wrap = wrap.child(gpui::deferred(
            div()
                .id(gpui::SharedString::from(format!("replace-list-{which}")))
                .absolute()
                .top_full()
                .left_0()
                .right_0()
                .mt_1()
                .flex()
                .flex_col()
                .max_h(px(220.0))
                .p_1()
                .overflow_y_scroll()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::NEUTRAL_2))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .shadow_lg()
                .children(rows),
        ));
    }
    wrap.into_any_element()
}

/// `Avatar size="small" className="h-6 w-6 text-[10px]"`.
fn avatar(view: &Shared, id: &str, name: &str) -> AnyElement {
    let frame = ui::avatar_frame(24.0).text_size(px(10.0));
    match view.avatar_url(id).and_then(|url| images::cache().get(&url)) {
        Some(image) => frame
            .child(img(image).size_full().object_fit(gpui::ObjectFit::Cover))
            .into_any_element(),
        None => frame
            .child(name.chars().next().map(String::from).unwrap_or_default())
            .into_any_element(),
    }
}

/// The `ConfirmDialog`, over the settings dialog it was opened from.
pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.replace_confirm {
        return None;
    }
    let list = members(view);
    let name = ur::confirm_name(&view.replace_target, &list).to_string();
    let submitting = ur::still_submitting(view.replace_since, crate::now_ms());

    let mut yes = ui::button("replace-confirm-yes", ui::Tone::Danger, ui::Size::Small)
        .child(crate::ui::lift(ur::CONFIRM_LABEL));
    yes = if submitting {
        yes.opacity(0.5)
    } else {
        yes.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.replace_user();
                cx.notify();
            }),
        )
    };

    let card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(t::TEXT_LG))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(ur::CONFIRM_TITLE),
        )
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .text_color(rgb(t::MUTED))
                .child(ui::with_bold(ur::CONFIRM_BEFORE, &name, ur::CONFIRM_AFTER, t::TEXT)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(
                    ui::button("replace-confirm-no", ui::Tone::Neutral, ui::Size::Small)
                        .child(crate::ui::lift("Cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.set_replace_confirm(false);
                                cx.notify();
                            }),
                        ),
                )
                .child(yes),
        );

    Some(
        div()
            .id("replace-confirm")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(card)
            .into_any_element(),
    )
}

/// `ServerRolesTab`'s Replace dialog: the tab with the member already picked, `min(36rem, 100vw - 32px)` wide.
pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let name = view.replace_dialog.clone()?;
    let me = cx.entity().downgrade();
    crate::confirm_dialog::on_escape(move |_, app| {
        let _ = me.update(app, |c, cx| {
            c.shared.lock().expect("ui state").replace_dialog = None;
            cx.notify();
        });
    });
    let popup = crate::confirm_dialog::popup(576.0, ur::dialog_title(&name).into()).occlude().child(tab(view, cx));
    Some(crate::confirm_dialog::backdrop("user-replace-dialog", popup))
}

impl Client {
    /// From a member's menu: that member already picked as the one replaced.
    pub fn open_replace_dialog(&self, id: &str, name: &str) {
        let mut st = self.shared.lock().expect("ui state");
        st.roles_menu = None;
        st.replace_target = id.to_string();
        st.replace_new.clear();
        st.replace_open = None;
        st.replace_dialog = Some(name.to_string());
    }
}
