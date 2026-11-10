//! `wrapWithContextMenu` in `ChannelList.tsx`: the right-click menu on a
//! channel row and on a folder row, and the home of `MarkAsReadItem`.
//!
//! A separator and a spacer are decoration and carry nothing, so neither gets
//! a menu unless this member can manage the server. A channel and a folder
//! always do: how loud they are, and whether you are finished with them, is
//! that person's own setting rather than an admin action, which is why Mark as
//! read is offered to everybody (GRYT-1030).
//!
//! Geometry from `@gryt/ui`'s `Menu`. The popup is `min-w-44` at
//! `--gryt-radius-popup` with `p-2` on `--gryt-surface` behind a
//! `--gryt-border` border; an item is `px-3 py-2 text-sm` at
//! `--gryt-radius-md` with `gap-2`, `--gryt-surface-raised` under the pointer
//! and `opacity-50` with no pointer when disabled. A group label is
//! `px-3 pt-1.5 pb-1 text-xs` at weight 500 on `--gryt-muted`, and a
//! separator is `my-1 h-px bg-gryt-border`. The positioner sits 2px off the
//! pointer rather than Menu's 8, because it anchors to the cursor.
//!
//! Move up, Move down and Delete are not here: they need a reorder and a
//! delete emit this client does not send. The arithmetic for the first two
//! is already in `sidebar::move_among_drawn`.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton, Window};
use gryt_core::notification_prefs as np;

use crate::{emoji, icons, theme as t, Client, Shared};

/// Whether the Notifications submenu is out. Base UI opens it on hover.
static SUB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn open_sub() {
    SUB.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn close_sub() {
    SUB.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Which row was right-clicked, and what it is.
#[derive(Clone, Debug)]
pub struct Open {
    pub at: gpui::Point<gpui::Pixels>,
    /// The sidebar item's own id, which is what Edit and Add act on.
    pub item_id: String,
    /// The channel it points at, for a channel row.
    pub channel_id: Option<String>,
    pub folder: bool,
    /// `rowLabel`: the channel's name, or the folder's label.
    pub name: String,
}

fn item(
    id: &'static str,
    label: String,
    colour: u32,
    enabled: bool,
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    item_in(id, None, label, colour, enabled, Client::close_row_menu, on, cx)
}

/// A `Menu.Item`, in whichever menu `close` shuts. `icon` is its path, size and the gap before the label.
#[allow(clippy::too_many_arguments)]
pub fn item_in(
    id: &'static str,
    icon: Option<(&'static str, f32, f32)>,
    label: String,
    colour: u32,
    enabled: bool,
    close: fn(&Client),
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let row = div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::RADIUS_MD))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(colour))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(icon.map_or(0.0, |i| i.2)))
                .children(icon.map(|(path, size, _)| icons::icon(path, size, colour)))
                .child(crate::ui::lift(label)),
        );
    if !enabled {
        // `data-disabled:cursor-not-allowed data-disabled:opacity-50`. Drawn
        // rather than left out, because the row being there and dead is what
        // says there is nothing waiting.
        return row.opacity(0.5).into_any_element();
    }
    row.id(id)
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
            if *hovered && SUB.swap(false, std::sync::atomic::Ordering::Relaxed) {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                on(this, window, cx);
                close(this);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// A `CheckboxItem`: pressing it leaves the menu open.
pub fn check_item(id: &'static str, label: &'static str, on: bool, toggle: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::RADIUS_MD))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(crate::ui::lift(label))
        .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT_11)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                toggle(this, !on);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn rule() -> AnyElement {
    div().my_1().h(px(1.0)).bg(rgb(t::BORDER)).into_any_element()
}

/// The label names a group. Without one Base UI throws, and a right-click on
/// a channel took the app down.
pub fn group_label(name: &str) -> AnyElement {
    div()
        .px_3()
        .pt(px(6.0))
        .pb_1()
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::MUTED))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(crate::ui::lift(emoji::shortcodes(name).into_owned()))
        .into_any_element()
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.row_menu.clone()?;
    let may_manage = view.permissions.iter().any(|p| p == "manage_channels");

    let scope = scope_for(view, &open);
    let waiting = gryt_core::mark_read::waiting_in(&scope, &tallies(view));

    let mut items: Vec<AnyElement> = vec![group_label(&open.name)];
    // A separator carries nothing; a channel and a folder always do.
    let level_scope = match (&open.channel_id, open.folder) {
        (Some(id), _) => Some(np::Scope::Channel(id.clone())),
        (None, true) => Some(np::Scope::Folder(open.item_id.clone())),
        _ => None,
    };
    if let Some(level_scope) = level_scope {
        items.push(level_menu(view, view.host.clone(), level_scope, None, Client::close_row_menu, cx));
    }

    // Under how loud it is in the real menu, because they are the same kind
    // of thing. A folder has nothing to read of its own, so it stands for its
    // channels.
    let read_scope = scope.clone();
    items.push(item(
        "row-menu-read",
        "Mark as read".into(),
        t::TEXT,
        waiting > 0,
        move |this, _, _| this.mark_read(&read_scope),
        cx,
    ));

    if let Some(channel_id) = open.channel_id.clone() {
        let host = view.host.clone();
        items.push(item(
            "row-menu-mention",
            "Copy channel mention".into(),
            t::TEXT,
            true,
            move |this, _, cx| this.copy_channel_mention(&channel_id, &host, cx),
            cx,
        ));
    }

    if may_manage {
        items.push(rule());
        let edit_id = open.item_id.clone();
        items.push(item(
            "row-menu-edit",
            "Edit".into(),
            t::TEXT,
            true,
            move |this, window, cx| this.open_sidebar_edit(&edit_id, window, cx),
            cx,
        ));
        if open.folder {
            let folder_id = open.item_id.clone();
            items.push(item(
                "row-menu-in-folder",
                "Create channel in this folder".into(),
                t::TEXT,
                true,
                move |this, window, cx| this.create_channel_in_folder(&folder_id, window, cx),
                cx,
            ));
        } else {
            let after = open.item_id.clone();
            items.push(item(
                "row-menu-below",
                "Create channel below".into(),
                t::TEXT,
                true,
                move |this, window, cx| this.create_channel_below(&after, window, cx),
                cx,
            ));
        }
        // Right-click anywhere in the list to start a folder. The new one
        // lands at the end, empty.
        items.push(item(
            "row-menu-folder",
            "Add folder".into(),
            t::TEXT,
            true,
            move |this, window, cx| this.open_new_folder(window, cx),
            cx,
        ));
    }

    Some(
        div()
            .id("row-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_row_menu();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.close_row_menu();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(open.at.x + px(2.0))
                    .top(open.at.y - px(crate::titlebar::HEIGHT) + px(2.0))
                    .flex()
                    .flex_col()
                    .min_w(px(176.0))
                    .max_w(px(260.0))
                    .p_2()
                    .rounded(px(t::RADIUS_POPUP))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .children(items),
            )
            .into_any_element(),
    )
}

/// `NotificationLevelMenu`: "Notifications" with a caret, and beside it the
/// four choices with the current one ticked.
/// `icon` is the server menu's bell; `close` is whichever menu this sits in.
pub fn level_menu(view: &Shared, host: String, scope: np::Scope, icon: Option<&'static str>, close: fn(&Client), cx: &mut Context<Client>) -> AnyElement {
    use std::sync::atomic::Ordering;
    let p = crate::notify_prefs::prefs().clone();
    let own = p.own_level(&host, &scope);
    // What "Default" comes out as: a channel its folder or server, quietened
    // by its default; a folder the server; the server everything.
    let inherited = match &scope {
        np::Scope::Channel(id) => p.inherited(&host, Some(&crate::notify_prefs::placement(view, id))),
        _ => p.own_level(&host, &np::Scope::Server).unwrap_or_default(),
    };
    let overruled = np::global_overrules(p.global, own.unwrap_or(inherited));
    let open = SUB.load(Ordering::Relaxed);
    let trigger = div()
        .id("row-menu-notify")
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::RADIUS_MD))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .when(open, |d| d.bg(rgb(t::SURFACE_RAISED)))
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(icon.map(|i| icons::icon(i, 16.0, t::TEXT)))
                .child(crate::ui::lift("Notifications")),
        )
        .child(icons::icon(icons::CARET_RIGHT_BOLD, 12.0, t::MUTED))
        .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
            if *hovered && !SUB.swap(true, Ordering::Relaxed) {
                cx.notify();
            }
        }));
    let mut wrap = div().relative().child(trigger);
    if open {
        let rows = np::menu_choices(inherited).into_iter().enumerate().map(|(n, (label, level))| {
            let (host, scope) = (host.clone(), scope.clone());
            div()
                .id(("notify-choice", n))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(t::RADIUS_MD))
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                .child(crate::ui::lift(label))
                .children((own == level).then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT_11)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        crate::notify_prefs::prefs().set_level(&host, &scope, level);
                        close(this);
                        cx.notify();
                    }),
                )
        });
        let mut popup = div()
            .absolute()
            .left_full()
            .top_0()
            .ml(px(2.0))
            .flex()
            .flex_col()
            .min_w(px(176.0))
            .p_2()
            .rounded(px(t::RADIUS_POPUP))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .text_color(rgb(t::TEXT))
            .children(rows);
        if overruled {
            popup = popup.child(rule()).child(group_label(np::menu_overruled(p.global)));
        }
        // Deferred, or the parent menu's border paints over it: GPUI draws a border after its children.
        wrap = wrap.child(gpui::deferred(popup));
    }
    wrap.into_any_element()
}

/// A folder stands for the channels under it, read off the sidebar items the
/// same way `wrapWithContextMenu` filters by `parentItemId`.
pub fn scope_for(view: &Shared, open: &Open) -> gryt_core::mark_read::Scope {
    if !open.folder {
        return gryt_core::mark_read::Scope::Conversation {
            id: open
                .channel_id
                .clone()
                .unwrap_or_else(|| open.item_id.clone()),
        };
    }
    // `folder_children` reads the drawn rows, so a collapsed folder still
    // stands for its channels: the menu is about the folder, not about what
    // happens to be on screen.
    let rows = gryt_core::sidebar::flatten(&view.sidebar, &[], false);
    gryt_core::mark_read::Scope::Folder {
        channel_ids: gryt_core::sidebar::folder_children(&rows, &open.item_id)
            .into_iter()
            .filter(|i| i.kind == gryt_core::sidebar::Kind::Channel)
            .map(|i| i.channel_id.unwrap_or(i.id))
            .collect(),
    }
}

/// What this client can actually count. The unread map is real; mentions and
/// thread replies are not counted per channel here, so those two stay empty
/// and a channel whose only waiting thing is a naming reads as nothing
/// waiting. The arithmetic in `mark_read` takes all three, so filling them in
/// later is one line each.
pub fn tallies(view: &Shared) -> gryt_core::mark_read::Tallies {
    gryt_core::mark_read::Tallies {
        unread: view.unread.clone(),
        ..Default::default()
    }
}
