use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::rgb;

use gryt_core::channel_kind as kinds;
use gryt_core::sidebar::Kind;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

const FOLDER_NOTE: &str = "Channels in this folder follow these permissions unless they have their own. If someone can\u{2019}t see any of its channels, they won\u{2019}t see the folder either.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Bitrate,
    Poster,
    Fill,
}

pub const BITRATES: [(&str, Option<i64>); 7] = [
    ("Default", None),
    ("32 kbps", Some(32_000)),
    ("64 kbps", Some(64_000)),
    ("96 kbps", Some(96_000)),
    ("128 kbps", Some(128_000)),
    ("256 kbps", Some(256_000)),
    ("510 kbps", Some(510_000)),
];

fn shell(
    id: &'static str,
    title: String,
    body: Vec<AnyElement>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let close: &'static str = id;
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

    crate::ui::scrim(id)
        .child(card)
        .into_any_element()
}

fn block(text: &str, optional: bool, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(crate::create_channel::field_label(text, optional))
        .child(control)
        .into_any_element()
}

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
                        .line_height(px(20.0))
                        .text_color(rgb(t::TEXT))
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .text_color(rgb(t::TEXT))
                        .child(note.to_string()),
                ),
        )
        .child(switch(id, on, enabled, cx))
        .into_any_element()
}

pub fn new_folder(
    view: &Shared,
    name: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.folder_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, window, cx| c.close_sidebar_dialogs(window, cx));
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
                        .map(|b| if !ready { crate::ui::off(b) } else { b })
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

pub fn edit(
    view: &Shared,
    fields: &EditFields<'_>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let item = view.edit_item.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, window, cx| {
        let mut st = c.shared.lock().expect("ui state");
        if st.edit_menu.is_some() || st.scope_menu {
            (st.edit_menu, st.scope_menu) = (None, false);
        } else {
            drop(st);
            c.close_sidebar_dialogs(window, cx);
        }
    });
    let mut body: Vec<AnyElement> = Vec::new();

    match item.kind {
        Kind::Channel => {
            let kind = view.edit_kind;
            let page = shown(view.edit_page, kind);
            if page == Page::Overview {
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
            }
            if page == Page::Look {
                body.push(crate::channel_look::page(view, cx));
            }
            if page == Page::Notifications {
                body.push(levels(view, cx));
            }
            if page == Page::Permissions {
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
            }

            if page == Page::Voice {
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
                    crate::create_channel::menu_large(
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
        Kind::Separator | Kind::Folder => {
            body.push(block(
                if item.kind == Kind::Folder { "Name" } else { "Label" },
                false,
                fields.label.clone().into_any_element(),
            ));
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
                                .line_height(px(16.0))
                                .text_color(rgb(t::TEXT))
                                .child(FOLDER_NOTE),
                        )
                        .children(crate::scope_picker::picker(view, &view.scope, true, cx))
                        .into_any_element(),
                );
            }
        }
    }

    if item.kind == Kind::Channel {
        let name = fields.name.read(cx).text().to_string();
        return Some(paged(view, &name, body, cx));
    }
    Some(shell(
        "sidebar-edit",
        gryt_core::sidebar::settings_title(Some(item.kind)).to_string(),
        body,
        cx,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Overview,
    Voice,
    Look,
    Notifications,
    Permissions,
}

pub fn pages(kind: kinds::Kind) -> Vec<(Page, &'static str)> {
    let mut all = vec![(Page::Overview, "Overview")];
    if kind == kinds::Kind::Voice {
        all.push((Page::Voice, "Voice"));
    } else {
        all.push((Page::Look, "Look"));
    }
    all.push((Page::Notifications, "Notifications"));
    all.push((Page::Permissions, "Permissions"));
    all
}

// A type change can take away the page you were on.
pub fn shown(page: Page, kind: kinds::Kind) -> Page {
    if pages(kind).iter().any(|(p, _)| *p == page) { page } else { Page::Overview }
}

fn kind_label(kind: kinds::Kind) -> &'static str {
    match kind {
        kinds::Kind::Chat => "Text channel",
        kinds::Kind::Voice => "Voice channel",
        kinds::Kind::Forum => "Forum",
        kinds::Kind::Automated => "Automated channel",
    }
}

fn levels(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let level = view.edit_level;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(crate::create_channel::field_label(
            "Default notifications",
            false,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .max_w(px(448.0))
                .children(kinds::LEVELS.iter().enumerate().map(|(i, (label, l))| {
                    let pick = *l;
                    let on = *l == level;
                    div()
                        .id(("edit-level", i as u64))
                        .flex()
                        .items_center()
                        .min_h(px(52.0))
                        .px(px(14.0))
                        .rounded(px(t::radius_md()))
                        .cursor_pointer()
                        .map(|d| {
                            if on {
                                d.border_2().border_color(rgb(t::ACCENT_9)).bg(rgb(t::NEUTRAL_4))
                            } else {
                                d.border_1().border_color(rgb(t::NEUTRAL_6)).bg(rgb(t::NEUTRAL_3))
                            }
                        })
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::NEUTRAL_12))
                        .child(*label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.shared.lock().expect("ui state").edit_level = pick;
                                cx.notify();
                            }),
                        )
                })),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(
                    "What members get from this channel until they pick their own level for it.",
                ),
        )
        .into_any_element()
}

// Gryt's channel dialog: 60rem wide, pages down the left from `sm` up and along the top below it.
fn paged(view: &Shared, name: &str, body: Vec<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    let kind = view.edit_kind;
    let page = shown(view.edit_page, kind);
    let wide = view.window_width() >= 640;
    let room = view.window_width() as f32 - 48.0;
    let tall = if view.real_height > 0.0 { (view.real_height - 48.0).min(680.0) } else { 680.0 };
    let all = pages(kind);
    let title = all.iter().find(|(p, _)| *p == page).map_or("Overview", |(_, l)| *l);
    let buttons = all.iter().enumerate().map(|(i, (p, label))| {
        let on = *p == page;
        let p = *p;
        div()
            .id(("edit-page", i as u64))
            .flex()
            .flex_none()
            .items_center()
            .h(px(40.0))
            .px_3()
            .rounded(px(t::radius_sm()))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .map(|d| {
                if on {
                    d.bg(rgb(t::ACCENT_9))
                        .text_color(rgb(t::ON_ACCENT))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                } else {
                    d.text_color(rgb(t::NEUTRAL_11)).hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                }
            })
            .child(*label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.shared.lock().expect("ui state").edit_page = p;
                    cx.notify();
                }),
            )
    });
    let nav = div()
        .id("edit-nav")
        .flex()
        .flex_none()
        .gap_1()
        .p_2()
        .rounded(px(t::radius_xl() - 12.0))
        .bg(rgb(t::NEUTRAL_2))
        .map(|d| if wide { d.flex_col().w(px(232.0)).py_4() } else { d.overflow_x_scroll() })
        .when(wide, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .px_3()
                    .pb_3()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.0))
                            .font_family(t::font_body_extrabold())
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .child(if name.trim().is_empty() { "Channel".to_string() } else { name.to_string() }),
                    )
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(kind_label(kind))),
            )
        })
        .children(buttons);
    let section = div()
        .id("edit-section")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap_5()
        .overflow_y_scroll()
        .map(|d| if wide { d.px_6().py_5() } else { d.p_2() })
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
                    ui::icon_button(("sidebar-edit", 0u64), Tone::Ghost, Size::XSmall)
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
    let card = div()
        .id(("sidebar-edit", 2u64))
        .flex()
        .map(|d| if wide { d.flex_row() } else { d.flex_col() })
        .gap_3()
        .w(px(960.0))
        .max_w(px(room))
        .h(px(tall))
        .p_3()
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(nav)
        .child(section);
    crate::ui::scrim("sidebar-edit").child(card).into_any_element()
}

pub struct EditFields<'a> {
    pub name: &'a gpui::Entity<crate::composer::Composer>,
    pub description: &'a gpui::Entity<crate::composer::Composer>,
    pub label: &'a gpui::Entity<crate::composer::Composer>,
    pub height: &'a gpui::Entity<crate::composer::Composer>,
    pub tags: &'a gpui::Entity<crate::composer::Composer>,
}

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
        assert_eq!(spacer_height("32px"), 32);
    }

    #[test]
    fn voice_has_its_own_page_and_a_type_change_falls_back_to_overview() {
        let voice: Vec<Page> = pages(kinds::Kind::Voice).into_iter().map(|(p, _)| p).collect();
        assert_eq!(voice, [Page::Overview, Page::Voice, Page::Notifications, Page::Permissions]);
        assert!(pages(kinds::Kind::Chat).iter().all(|(p, _)| *p != Page::Voice));
        assert_eq!(pages(kinds::Kind::Forum)[1].0, Page::Look);
        assert_eq!(shown(Page::Look, kinds::Kind::Voice), Page::Overview);
        assert_eq!(shown(Page::Voice, kinds::Kind::Chat), Page::Overview);
        assert_eq!(shown(Page::Permissions, kinds::Kind::Forum), Page::Permissions);
    }

    #[test]
    fn default_is_the_first_bitrate_and_means_none() {
        assert_eq!(BITRATES[0], ("Default", None));
        assert_eq!(BITRATES.len(), 7);
        assert_eq!(BITRATES[4], ("128 kbps", Some(128_000)));
    }
}
