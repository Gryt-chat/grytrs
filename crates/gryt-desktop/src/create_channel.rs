//! `CreateChannelDialog`, `ChannelKindPicker` and `ChannelDescription`.
//!
//! The Tags block is not here: `ForumTagsField` is its own row, so a forum
//! channel is created without any and they are added afterwards.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::channel_kind::{self as kinds, Kind, Level};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

/// What a control hands back when it is used. `Rc`, because a picker makes
/// one closure per card and a menu one per row.
pub type OnKind = std::rc::Rc<dyn Fn(&mut Client, Kind)>;
pub type OnToggle = std::rc::Rc<dyn Fn(&mut Client, bool)>;
pub type OnPick = std::rc::Rc<dyn Fn(&mut Client, Option<String>)>;

/// Which dropdown is open. `Select` is a popup there; GPUI has no select, so
/// this is the trigger and a list under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Folder,
    Level,
}

fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Chat => icons::CHAT_TEARDROP_TEXT_FILL,
        Kind::Voice => icons::SPEAKER_HIGH_FILL,
        Kind::Forum => icons::CHATS_TEARDROP_FILL,
        Kind::Automated => icons::ROBOT_FILL,
    }
}

/// `ChannelKindPicker`: four cards two to a row, 10px apart, 12px inside, the
/// glyph at 22 on `--gryt-accent-11` and a 13.5/11.5 pair beside it. The
/// picked one takes accent-3 behind accent-9.
pub fn kind_picker(
    chosen: Kind,
    id: &'static str,
    picked: OnKind,
    cx: &mut Context<Client>,
) -> AnyElement {
    let card = |n: usize, kind: Kind, label: &'static str, desc: &'static str, picked: OnKind, cx: &mut Context<Client>| {
        let on = chosen == kind;
        div()
            .id((id, n as u64))
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_start()
            .gap(px(11.0))
            .p(px(12.0))
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .bg(rgb(if on { t::ACCENT_3 } else { t::NEUTRAL_3 }))
            .border_1()
            .border_color(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
            .child(
                div()
                    .flex_none()
                    .mt(px(1.0))
                    .child(icons::icon(glyph(kind), 22.0, t::ACCENT_11)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(t::NEUTRAL_12))
                            .child(label),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(11.5))
                            .line_height(px(11.5 * 1.35))
                            .text_color(rgb(t::NEUTRAL_10))
                            .child(desc),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    picked(this, kind);
                    cx.notify();
                }),
            )
    };

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .children(kinds::PICKER.chunks(2).enumerate().map(|(row, pair)| {
            let pair: Vec<_> = pair.to_vec();
            div()
                .flex()
                .gap(px(10.0))
                .children(
                    pair.into_iter()
                        .enumerate()
                        .map(|(col, (kind, label, desc))| {
                            card(row * 2 + col, kind, label, desc, picked.clone(), cx)
                        }),
                )
        }))
        .into_any_element()
}

/// A field's own label: `text-sm font-medium`, with an optional "(optional)"
/// in `--gryt-neutral-10` at normal weight.
pub fn field_label(text: &str, optional: bool) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::TEXT))
        .child(text.to_string())
        .children(optional.then(|| {
            div()
                .font_family(t::font_body())
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(rgb(t::NEUTRAL_10))
                .child("(optional)")
        }))
        .into_any_element()
}

/// `Select`: the trigger is `--gryt-radius-field` over `--gryt-surface-raised`
/// behind a hairline, `min-h-9 px-3 text-sm`, with a caret on the right. The
/// popup is the popup surface with 4px of padding and its rows at
/// `--gryt-radius-md`.
pub fn menu(
    id: &'static str,
    chosen: String,
    options: Vec<(String, Option<String>)>,
    open: bool,
    on_toggle: OnToggle,
    on_pick: OnPick,
    cx: &mut Context<Client>,
) -> AnyElement {
    let mut wrap = div().relative().w_full().child(
        div()
            .id(id)
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .min_h(px(36.0))
            .px_3()
            .rounded(px(t::radius_field()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(t::ACCENT_LIGHT)))
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::TEXT))
            .line_height(px(20.0))
            .child(ui::lift(chosen))
            .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    on_toggle(this, !open);
                    cx.notify();
                }),
            ),
    );

    if open {
        // `deferred` paints it after everything else in the frame. Without
        // it the popup is a child of the Folder block, and the blocks below
        // are later siblings, so they paint over it.
        wrap = wrap.child(gpui::deferred(
            div()
                .id(gpui::SharedString::from(format!("{id}-popup")))
                .absolute()
                .top_full()
                .left_0()
                .right_0()
                .mt_1()
                .flex()
                .flex_col()
                .max_h(px(384.0))
                .p_1()
                .overflow_y_scroll()
                .rounded(px(t::radius_popup()))
                .bg(rgb(t::SURFACE))
                .border_1()
                .border_color(rgb(t::BORDER))
                .shadow_lg()
                .children(options.into_iter().enumerate().map(|(n, (text, value))| {
                    let on_pick = on_pick.clone();
                    div()
                        .id(("select-row", n as u64))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(px(t::radius_md()))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::TEXT))
                        .child(text)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                on_pick(this, value.clone());
                                cx.notify();
                            }),
                        )
                })),
        ));
    }
    wrap.into_any_element()
}

/// The dialog. `Dialog.Popup` is a 32rem card at `--gryt-radius-surface` with
/// 20px of padding and 16px between its parts, over `bg-black/60`.
pub fn dialog(
    view: &Shared,
    name: &gpui::Entity<crate::composer::Composer>,
    description: &gpui::Entity<crate::composer::Composer>,
    tags: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.create_open {
        return None;
    }
    let kind = view.create_kind;
    let level = view.create_level.unwrap_or_else(|| kinds::default_level(kind));
    let can_create = !name.read(cx).text().trim().is_empty();

    // `flattenSidebar(...).filter(kind === "folder")`: the folders in drawn
    // order rather than in the order the server stored them.
    let folders: Vec<(String, String)> =
        gryt_core::sidebar::flatten(&view.sidebar, &[], false)
            .into_iter()
            .filter(|r| r.item.kind == gryt_core::sidebar::Kind::Folder)
            .map(|r| {
                let label = r.item.label.clone().unwrap_or_default();
                let label = if label.is_empty() { "Folder".into() } else { label };
                (r.item.id, label)
            })
            .collect();
    let picked = view
        .create_folder
        .as_deref()
        .filter(|id| folders.iter().any(|(f, _)| f == id))
        .map(str::to_string);

    let mut card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .max_h(px(760.0))
        .overflow_hidden()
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
                        .child("Create channel"),
                )
                .child(
                    ui::icon_button("create-close", Tone::Ghost, Size::XSmall)
                        .aria_label("Close")
                        .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_create_channel(window, cx);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .child(
            div()
                .mt(px(-8.0))
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_11))
                .child("Set it up here \u{2014} the channel is created only when you hit Create."),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Channel name", false))
                .child(name.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Channel type", false))
                .child(kind_picker(
                    kind,
                    "kind",
                    std::rc::Rc::new(|this, kind| {
                        this.shared.lock().expect("ui state").create_kind = kind;
                    }),
                    cx,
                )),
        );

    if kind == kinds::Kind::Forum {
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Tags", true))
                .child(crate::forum_tags::field(
                    view,
                    crate::forum_tags::Owner::Create,
                    tags,
                    cx,
                )),
        );
    }

    if !folders.is_empty() {
        let chosen = picked
            .as_ref()
            .and_then(|id| folders.iter().find(|(f, _)| f == id))
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| "No folder".to_string());
        let mut options: Vec<(String, Option<String>)> =
            vec![("No folder".to_string(), None)];
        options.extend(folders.iter().map(|(id, l)| (l.clone(), Some(id.clone()))));
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Folder", false))
                .child(menu(
                    "select-folder",
                    chosen,
                    options,
                    view.create_menu == Some(Menu::Folder),
                    std::rc::Rc::new(|this, open| {
                        this.shared.lock().expect("ui state").create_menu =
                            open.then_some(Menu::Folder);
                    }),
                    std::rc::Rc::new(|this, value| {
                        this.pick_create_option(Menu::Folder, value)
                    }),
                    cx,
                )),
        );
    }

    let level_label = kinds::LEVELS
        .iter()
        .find(|(_, l)| *l == level)
        .map(|(text, _)| (*text).to_string())
        .unwrap_or_default();
    card = card
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Default notifications", false))
                .child(menu(
                    "select-level",
                    level_label,
                    kinds::LEVELS
                        .iter()
                        .map(|(text, l)| ((*text).to_string(), Some(l.wire().to_string())))
                        .collect(),
                    view.create_menu == Some(Menu::Level),
                    std::rc::Rc::new(|this, open| {
                        this.shared.lock().expect("ui state").create_menu =
                            open.then_some(Menu::Level);
                    }),
                    std::rc::Rc::new(|this, value| {
                        this.pick_create_option(Menu::Level, value)
                    }),
                    cx,
                ))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(
                            "What members get from this channel until they pick their own level for it.",
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field_label("Description", true))
                .child(description.clone()),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .mt_1()
                .child(
                    ui::button("create-cancel", Tone::Neutral, Size::Small)
                        .child(crate::ui::lift("Cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_create_channel(window, cx);
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("create-go", Tone::Primary, Size::Small)
                        .when(!can_create, |d| d.opacity(0.4))
                        .child(crate::ui::lift("Create channel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if can_create {
                                    this.create_channel(window, cx);
                                }
                                cx.notify();
                            }),
                        ),
                ),
        );

    Some(
        div()
            .id("create-backdrop")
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

/// `ChannelDescription`: what a channel is for, beside its name in the
/// header. One line, on `--gryt-neutral-11`, behind a 1px rule on its left
/// with 10px of padding and 2px of margin.
pub fn beside_the_name(text: &str) -> Option<AnyElement> {
    if text.is_empty() {
        return None;
    }
    Some(
        div()
            .min_w(px(0.0))
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .ml(px(2.0))
            .pl(px(10.0))
            .border_l_1()
            .border_color(rgb(t::NEUTRAL_6))
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::NEUTRAL_11))
            .child(crate::emoji::shortcodes(text).into_owned())
            .into_any_element(),
    )
}

/// `uuidv4().slice(0, 10)`: eight hex digits, a dash and one more, which is
/// the shape of the ids the web client makes. From the clock and a counter
/// rather than from a uuid crate, since nothing here needs it to be a uuid.
pub fn short_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = now ^ (NEXT.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed));
    format!("{:08x}-{:01x}", n as u32, (n >> 32) & 0xf)
}
