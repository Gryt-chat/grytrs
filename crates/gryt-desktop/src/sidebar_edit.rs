//! `NewFolderDialog` and `SidebarEditDialog`.
//!
//! The two `ScopePicker` blocks are not here — who may use a channel or a
//! folder is its own component and its own pair of events, and it belongs
//! with server administration. Nor is the Tags block, which is
//! `ForumTagsField`.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::channel_kind::{self as kinds, Level};
use gryt_core::sidebar::Kind;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

/// The line under "Who can use this folder".
const FOLDER_NOTE: &str = "Channels in this folder follow these permissions unless they have their own. If someone can\u{2019}t see any of its channels, they won\u{2019}t see the folder either.";

/// Which dropdown in the edit dialog is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Level,
    Bitrate,
}

/// `Max Bitrate`'s options. Default is the first of them rather than being
/// separated off: the library's `Select` takes a flat list and it reads well
/// enough without a rule.
pub const BITRATES: [(&str, Option<i64>); 7] = [
    ("Default", None),
    ("32 kbps", Some(32_000)),
    ("64 kbps", Some(64_000)),
    ("96 kbps", Some(96_000)),
    ("128 kbps", Some(128_000)),
    ("256 kbps", Some(256_000)),
    ("510 kbps", Some(510_000)),
];

/// The dialog shell both share: a 32rem card over `bg-black/60`, with the
/// title and a close button at the top.
fn shell(
    id: &'static str,
    title: String,
    body: Vec<AnyElement>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let close: &'static str = id;
    // `max-h-[calc(100dvh-3rem)] overflow-y-auto`: the voice block makes
    // this the one dialog tall enough to need it.
    let card = div()
        .id((id, 2u64))
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .max_h(px(784.0))
        .overflow_y_scroll()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(t::TEXT_BASE))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    ui::icon_button((close, 0u64), Tone::Ghost, Size::XSmall)
                        .aria_label("Close")
                        .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_sidebar_dialogs(window, cx);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .children(body);

    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000099))
        .backdrop_blur(px(t::BACKDROP_BLUR))
        .child(card)
        .into_any_element()
}

/// A labelled block: `text-sm font-medium` over the control, 8px apart.
fn block(text: &str, optional: bool, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(crate::create_channel::field_label(text, optional))
        .child(control)
        .into_any_element()
}

/// `Switch`: a 24x40 track at the pill radius over `--gryt-surface-raised`
/// behind a hairline, 2px of padding, and an 18px thumb that travels 16px.
/// Checked, the track takes the accent and the thumb takes the background.
fn switch(id: &'static str, on: bool, enabled: bool, cx: &mut Context<Client>) -> AnyElement {
    let which: &'static str = id;
    div()
        .id((which, 1u64))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .w(px(40.0))
        .h(px(24.0))
        .p(px(2.0))
        .rounded(px(12.0))
        .when(!on, |d| {
            d.border_1()
                .border_color(rgb(t::BORDER))
                .bg(rgb(t::SURFACE_RAISED))
        })
        .when(on, |d| d.bg(rgb(t::ACCENT_9)))
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| d.cursor_pointer())
        .child(
            div()
                .absolute()
                .left(px(if on { 2.0 + 16.0 } else { 2.0 }))
                .size(px(18.0))
                .rounded(px(9.0))
                .bg(rgb(if on { t::BG } else { t::TEXT })),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if enabled {
                    this.toggle_edit_switch(which);
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

/// A switch with its name and its line beside it, which is the shape every
/// voice setting takes.
fn toggle(
    id: &'static str,
    name: &str,
    note: &str,
    on: bool,
    enabled: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(note.to_string()),
                ),
        )
        .child(switch(id, on, enabled, cx))
        .into_any_element()
}

/// `NewFolderDialog`: names a folder before it exists, the way Create
/// channel does.
pub fn new_folder(
    view: &Shared,
    name: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.folder_open {
        return None;
    }
    let ready = !name.read(cx).text().trim().is_empty();
    Some(shell(
        "new-folder",
        "New folder".to_string(),
        vec![
            block("Folder name", false, name.clone().into_any_element()),
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .mt_1()
                .child(
                    ui::button("folder-cancel", Tone::Neutral, Size::Small)
                        .child(crate::ui::lift("Cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_sidebar_dialogs(window, cx);
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("folder-go", Tone::Primary, Size::Small)
                        .when(!ready, |d| d.opacity(0.4))
                        .child(crate::ui::lift("Create folder"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if ready {
                                    this.create_folder(window, cx);
                                }
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element(),
        ],
        cx,
    ))
}

/// `SidebarEditDialog`. One form per kind, and the title says which.
pub fn edit(
    view: &Shared,
    fields: &EditFields<'_>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let item = view.edit_item.clone()?;
    let mut body: Vec<AnyElement> = Vec::new();

    match item.kind {
        Kind::Channel => {
            let kind = view.edit_kind;
            body.push(block("Name", false, fields.name.clone().into_any_element()));
            body.push(block(
                "Description",
                true,
                fields.description.clone().into_any_element(),
            ));
            body.push(block(
                "Channel type",
                false,
                crate::create_channel::kind_picker(
                    kind,
                    "edit-kind",
                    std::rc::Rc::new(|this, kind| this.set_edit_kind(kind)),
                    cx,
                ),
            ));
            if kind == kinds::Kind::Forum {
                body.push(block(
                    "Tags",
                    false,
                    crate::forum_tags::field(view, crate::forum_tags::Owner::Edit, fields.tags, cx),
                ));
            }
            let level = view.edit_level;
            body.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(crate::create_channel::field_label(
                        "Default notifications",
                        false,
                    ))
                    .child(crate::create_channel::menu(
                        "edit-level",
                        kinds::LEVELS
                            .iter()
                            .find(|(_, l)| *l == level)
                            .map(|(text, _)| (*text).to_string())
                            .unwrap_or_default(),
                        kinds::LEVELS
                            .iter()
                            .map(|(text, l)| ((*text).to_string(), Some(l.wire().to_string())))
                            .collect(),
                        view.edit_menu == Some(Menu::Level),
                        std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Level, open)),
                        std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Level, value)),
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(
                                "What members get from this channel until they pick their own level for it.",
                            ),
                    )
                    .into_any_element(),
            );

            // `Who can use this channel`, with the folder note above it when
            // the channel has struck out on its own.
            let mut who = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(crate::create_channel::field_label(
                    "Who can use this channel",
                    false,
                ));
            if let Some((_, folder)) = &view.scope.folder {
                if !view.scope.follows_folder {
                    who = who.child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(gryt_core::scope::folder_follow_note(folder.as_deref())),
                    );
                }
            }
            body.push(
                who.children(crate::scope_picker::picker(view, &view.scope, false, cx))
                    .into_any_element(),
            );

            if kind == kinds::Kind::Voice {
                body.push(toggle(
                    "esports",
                    "eSports Mode",
                    "Lowest latency: PTT, no RNNoise, 128 kbps bitrate, 10ms Opus",
                    view.edit_esports,
                    true,
                    cx,
                ));
                body.push(toggle(
                    "ptt",
                    "Require Push to Talk",
                    "Users must hold a key to transmit",
                    view.edit_ptt,
                    true,
                    cx,
                ));
                body.push(toggle(
                    "rnnoise",
                    "Disable Noise Reduction",
                    "Raw audio with no processing for lower latency",
                    view.edit_rnnoise,
                    // eSports mode turns it on and locks it.
                    !view.edit_esports,
                    cx,
                ));
                let chosen = BITRATES
                    .iter()
                    .find(|(_, v)| *v == view.edit_bitrate)
                    .map(|(text, _)| (*text).to_string())
                    .unwrap_or_else(|| "Default".to_string());
                body.push(block(
                    "Max Bitrate",
                    false,
                    crate::create_channel::menu(
                        "edit-bitrate",
                        chosen,
                        BITRATES
                            .iter()
                            .map(|(text, v)| {
                                ((*text).to_string(), v.map(|n| n.to_string()))
                            })
                            .collect(),
                        view.edit_menu == Some(Menu::Bitrate),
                        std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Bitrate, open)),
                        std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Bitrate, value)),
                        cx,
                    ),
                ));
                body.push(toggle(
                    "textinvoice",
                    "Enable Text Chat",
                    "Allow text messages in this voice channel",
                    view.edit_text_in_voice,
                    true,
                    cx,
                ));
            }
        }
        Kind::Spacer => {
            body.push(block(
                "Height",
                false,
                fields.height.clone().into_any_element(),
            ));
        }
        // A folder is renamed through the field a separator uses. The
        // difference is the empty case: a nameless separator is a rule, a
        // nameless folder is a row nobody can tell apart.
        Kind::Separator | Kind::Folder => {
            body.push(block(
                if item.kind == Kind::Folder { "Name" } else { "Label" },
                false,
                fields.label.clone().into_any_element(),
            ));
            // Channels in this folder follow these unless they have their
            // own, and somebody who cannot see any of its channels does not
            // see the folder either.
            if item.kind == Kind::Folder {
                body.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(crate::create_channel::field_label(
                            "Who can use this folder",
                            false,
                        ))
                        .child(
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(FOLDER_NOTE),
                        )
                        .children(crate::scope_picker::picker(view, &view.scope, true, cx))
                        .into_any_element(),
                );
            }
        }
    }

    Some(shell(
        "sidebar-edit",
        gryt_core::sidebar::settings_title(Some(item.kind)).to_string(),
        body,
        cx,
    ))
}

/// The dialog's four text fields, handed in rather than reached for.
pub struct EditFields<'a> {
    pub name: &'a gpui::Entity<crate::composer::Composer>,
    pub description: &'a gpui::Entity<crate::composer::Composer>,
    pub label: &'a gpui::Entity<crate::composer::Composer>,
    pub height: &'a gpui::Entity<crate::composer::Composer>,
    pub tags: &'a gpui::Entity<crate::composer::Composer>,
}

/// The height a spacer is saved at: `Math.max(0, Math.min(500, parseInt(...)))`
/// with anything unreadable counting as nought.
pub fn spacer_height(typed: &str) -> i64 {
    let n: i64 = typed
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    n.clamp(0, 500)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_height_is_clamped_and_anything_else_is_nought() {
        assert_eq!(spacer_height("24"), 24);
        assert_eq!(spacer_height(" 900 "), 500);
        assert_eq!(spacer_height("-4"), 0);
        assert_eq!(spacer_height("tall"), 0);
        assert_eq!(spacer_height(""), 0);
        // `parseInt` takes the digits it finds and stops.
        assert_eq!(spacer_height("32px"), 32);
    }

    #[test]
    fn default_is_the_first_bitrate_and_means_none() {
        assert_eq!(BITRATES[0], ("Default", None));
        assert_eq!(BITRATES.len(), 7);
        assert_eq!(BITRATES[4], ("128 kbps", Some(128_000)));
    }
}
