//! `DmInfoPanel.tsx`: the panel beside an open conversation.
//!
//! 336px of `--gryt-neutral-2` at `--gryt-radius-lg`, in the slot the member
//! list takes in a channel — `sidePanel === "dm-member"` there, so the two
//! never share the row.
//!
//! Board D1 is a person: `p-2` and `gap-3`, their card as the first row, then
//! the options bare at `gap-4 px-1.5`, then Pinned and Shared files, and Hide
//! conversation pushed to the bottom by `mt-auto`.
//!
//! Board 3 is a group: `px-4 pb-2 pt-5` and `gap-5`, the 72px face and the
//! name centred, then who is in it with a presence dot and a status on the
//! right, then the same files section, then Leave group in `--gryt-danger`.
//!
//! The card row is `MemberCardView compact` from `@gryt/ui`: the banner
//! collapses to the row's height and the over paints its surface gradient
//! over the owl colour, so what shows is a tint at the top fading to surface.
//! A 48px face with a 13px dot, the name at 17px weight 800, the status at
//! 12.5px in the presence colour, and Full card on the end.
//!
//! Three things are not here. `MemberIdentityCard` is the full card and has
//! its own row, so Full card opens the popover this client already draws.
//! `GroupFace` is a grid of up to four faces and has its own row too; a
//! group takes one disc for now, as it does in the list. And the import card
//! is `DiscordImportCard`, which is the Discord import's row.
//!
//! Shared files reads this device's own MLS archive, which this port has
//! none of, so the section says what the real client says on a device with
//! no archive: nothing shared that this device has. The pinned section is
//! absent rather than empty, because a message sent over MLS cannot be
//! pinned and since 1.12 that is every new one in a DM.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::dm::{conversation_title, Conversation, Participant};
use gryt_core::dm_info as info;

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

pub const PANEL_WIDTH: f32 = 336.0;

/// The 48px face on the compact card, and the 72px one on a group.
const CARD_FACE: f32 = 48.0;
const GROUP_FACE: f32 = 72.0;

/// `grid-cols-3 gap-1.5`: GPUI has no grid, so the cell is worked out from
/// what the section is given rather than by the browser.
const FILE_GAP: f32 = 6.0;

pub fn panel(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.dm_open.as_deref()?;
    let entry = crate::dm_feeds::store()
        .all()
        .into_iter()
        .find(|e| e.conversation.conversation_id == open)?;
    let c = entry.conversation;
    Some(if c.is_group() {
        group_panel(view, &c, cx)
    } else {
        person_panel(view, &c, cx)
    })
}

/// The shell both boards share: the width, the colour and the scroll.
fn aside() -> gpui::Stateful<gpui::Div> {
    div()
        .id("dm-info")
        .flex()
        .flex_none()
        .flex_col()
        .w(px(PANEL_WIDTH))
        .h_full()
        .overflow_y_scroll()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_2))
}

fn person_panel(view: &Shared, c: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let who = c.other.clone().unwrap_or_default();
    let member = view.members.iter().find(|m| m.id == who.server_user_id).cloned();
    let name = member
        .as_ref()
        .map(|m| m.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| who.nickname.clone());
    let conversation_id = c.conversation_id.clone();

    aside()
        .gap_3()
        .p_2()
        .child(match member {
            // `shrink-0`: the card clips its overflow, so in this column it
            // was squeezed and cut off instead of the panel scrolling.
            Some(m) => div().flex_none().child(mini_card(view, &m, cx)).into_any_element(),
            None => no_member_header(view, &who, &name).into_any_element(),
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .px(px(6.0))
                // `DirectMessagePrivacyNotice` sits above the composer in the
                // conversation there. No body here yet, so it stands under
                // the card instead.
                .child(crate::dm_privacy::notice(view))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(option(
                            "dm-info-search",
                            icons::MAGNIFYING_GLASS_BOLD,
                            info::SEARCH_LABEL,
                            None,
                            true,
                            cx,
                        ))
                        .child(option(
                            "dm-info-import",
                            icons::ARCHIVE_FILL,
                            info::IMPORT_LABEL,
                            None,
                            true,
                            cx,
                        ))
                        // `reencryptProgress`: absent until the archive is
                        // being rewritten, and not clickable when it is.
                        .children(view.dm_reencrypt.map(|(done, total)| {
                            option(
                                "dm-info-reencrypt",
                                icons::LOCK_FILL,
                                info::ENCRYPTING_LABEL,
                                Some(info::encrypting_detail(done, total)),
                                false,
                                cx,
                            )
                        })),
                )
                .children(crate::discord_import::card(view, cx))
                .children(pinned(view, cx))
                .child(shared_files(view, PANEL_WIDTH - 16.0 - 12.0)),
        )
        .child(
            // `footerButton`: `mt-auto` so it sits on the bottom of a short
            // panel rather than under the last section.
            div()
                .id("dm-info-hide")
                .mt_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .mx_2()
                .px_1()
                .py_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_11))
                .hover(|d| d.text_color(rgb(t::TEXT)))
                .child(icons::icon(icons::EYE_SLASH_FILL, 16.0, t::NEUTRAL_11))
                .child(info::HIDE_LABEL)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.hide_dm(&conversation_id);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// The row a conversation with somebody the member list has never carried
/// gets: `linear-gradient(135deg, accent-9 at 22%, neutral-3 70%)` at radius
/// 20, with the face and the name and nothing else to say.
fn no_member_header(view: &Shared, who: &Participant, name: &str) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(px(20.0))
        // GPUI has no gradient on a div, so this is the 135° ramp's middle.
        .bg(rgb(t::mix(t::ACCENT_9, t::NEUTRAL_3, 0.22)))
        .child(disc(view, &who.server_user_id, name, who.avatar_worn.as_deref(), 48.0))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .text_size(px(17.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(emoji::shortcodes(name).to_string()),
        )
}

/// `MemberCardView compact`: the banner collapsed to one row, the over's
/// gradient over the owl colour, and Full card on the end.
fn mini_card(view: &Shared, m: &crate::Row, cx: &mut Context<Client>) -> AnyElement {
    let label = t::presence_label(&m.presence).to_string();
    let where_line = info::where_line(Some(&label), m.activity.as_deref());
    let id = m.id.clone();

    div()
        // `.gmc-frame.compact`: full width, and the 1px edge is the card's
        // own border below.
        .flex()
        .flex_col()
        .w_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .child(
            // `.gmc.compact .gmc-over`: `10px 14px 10px 10px`, items centred.
            // The owl colour shows through the top of the surface gradient;
            // GPUI paints one colour, so this is that ramp's own middle.
            div()
                .flex()
                .items_center()
                .gap_3()
                .pt(px(10.0))
                .pr(px(14.0))
                .pb(px(10.0))
                .pl(px(10.0))
                // The member's own card, as their row in the member list paints it.
                .relative()
                // Inside the card's 1px border, so its corner less that.
                .children(crate::member_card::row_layers(m, "dm-mini-card".into(), true, t::radius_lg() - 1.0))
                .child(face_with_dot(view, m))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(17.0))
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(emoji::shortcodes(&m.name).to_string()),
                                )
                                // `NameTag` in the card's own muted ink, so
                                // it reads on a card coloured whole.
                                .children(m.tag.clone().map(|tag| {
                                    div()
                                        .flex_none()
                                        .text_size(px(t::TEXT_XS))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(rgb(t::MUTED))
                                        .child(tag)
                                })),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(12.5))
                                .text_color(rgb(t::presence_colour(&m.presence)))
                                .child(if where_line.is_empty() { label } else { where_line }),
                        ),
                )
                .child(
                    // `children` on a compact card. `MemberIdentityCard` is
                    // its own row, so this opens the card this client draws.
                    div()
                        .id("dm-info-full-card")
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::TEXT))
                        .underline()
                        .child(info::FULL_CARD_LABEL)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_card(&id);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

/// `.gmc-av` at 48px with `.gmc.compact .gmc-dot` on the corner: 13px with a
/// 2px surface edge, at `right: 0; bottom: 0`.
fn face_with_dot(view: &Shared, m: &crate::Row) -> AnyElement {
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc(view, &m.id, &m.name, m.worn.as_deref(), CARD_FACE))
        .child(
            div()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .p(px(2.0))
                .rounded_full()
                .bg(rgb(t::SURFACE))
                .child(
                    div()
                        .size(px(13.0))
                        .rounded(px(6.5))
                        .bg(rgb(t::presence_colour(&m.presence))),
                ),
        )
        .into_any_element()
}

/// `resolveAvatarSrc` draws an owl when there is no file. `@gryt/owl` is a
/// TypeScript package this crate does not carry, so a letter on the member's
/// own colour stands in — the same stand-in the list's rows use.
fn disc(view: &Shared, id: &str, name: &str, worn: Option<&str>, size: f32) -> AnyElement {
    let still = crate::owls::designed_for(name, worn).or_else(|| view.avatar_url(id).and_then(|url| images::cache().get(&url)));
    // `MiniCard`'s `avatarType="video"`: a video avatar plays here too.
    if let Some(url) = view.members.iter().find(|m| m.id == id).and_then(|row| crate::member_card::playing_avatar(view, row)) {
        return div().flex_none().size(px(size)).child(crate::member_card::card_video(&url, still, |i| i.rounded(px(size / 2.0)))).into_any_element();
    }
    match still {
        Some(image) => img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .bg(rgb(t::tile_colour(id)))
            .text_size(px(size * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(name))
            .into_any_element(),
    }
}

/// `Heading`: `items-baseline px-0.5`, the title at 13px bold in
/// `neutral-11`, the detail pushed right at 12px in `muted`.
fn heading(title: &str, detail: Option<String>) -> AnyElement {
    div()
        .flex()
        .items_baseline()
        .px(px(2.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::NEUTRAL_11))
                .child(title.to_string()),
        )
        .children(detail.map(|d| {
            div()
                .ml_auto()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(d)
        }))
        .into_any_element()
}

/// `Option`: a 38px pill, the icon in `muted`, the label taking the room and
/// a detail on the end. Not clickable reads at 50% with no hover.
fn option(
    id: &'static str,
    icon: &'static str,
    label: &str,
    detail: Option<String>,
    enabled: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let what = label.to_string();
    div()
        .flex()
        .w_full()
        .items_center()
        .gap(px(10.0))
        .h(px(38.0))
        .px(px(10.0))
        .rounded(px(t::radius_full()))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::NEUTRAL_11))
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|h| h.bg(rgb(t::NEUTRAL_3)).text_color(rgb(t::TEXT)))
        })
        .child(icons::icon(icon, 16.0, t::MUTED))
        .child(div().flex_1().min_w(px(0.0)).child(label.to_string()))
        .children(detail.map(|d| {
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(d)
        }))
        .id(id)
        .when(enabled, |d| {
            d.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    // Search is the DM search panel's own row.
                    if what == info::IMPORT_LABEL {
                        this.open_discord_dialog();
                    } else if what == info::SEARCH_LABEL {
                        crate::search_panel::toggle_dm(this);
                    } else {
                        this.say_not_ported(&what);
                    }
                    cx.notify();
                }),
            )
        })
        .into_any_element()
}

/// `Pinned`. Absent rather than empty: a message sent over MLS cannot be
/// pinned, which since 1.12 is every new one in a DM, so an empty section
/// would promise a feature the conversation does not have.
fn pinned(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let list = &view.dm_message_pins;
    if list.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Pinned", Some(list.len().to_string())))
            .children(
                list.iter()
                    .take(info::PINNED_SHOWN)
                    .map(|m| {
                        let id = m.message_id.clone();
                        div()
                            .id(gpui::SharedString::from(format!("dm-pin-{id}")))
                            .overflow_hidden()
                            .text_ellipsis()
                            .rounded(px(t::radius_md()))
                            .bg(rgb(t::NEUTRAL_3))
                            .px(px(10.0))
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .text_color(rgb(t::TEXT))
                            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                            .child(
                                emoji::shortcodes(info::pinned_text(m.text.as_deref()))
                                    .to_string(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    // `setPendingJump`, which the DM
                                    // conversation body reads. That body is
                                    // its own row, so there is nothing to
                                    // jump in yet.
                                    let _ = &id;
                                    this.say_not_ported("Jump to a pinned message");
                                    cx.notify();
                                }),
                            )
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any_element(),
    )
}

/// `SharedFiles`. The count and the newest few, read out of this device's own
/// archive; nothing is asked of the server but the bytes of a picture.
fn shared_files(view: &Shared, room: f32) -> AnyElement {
    let files: Vec<gryt_core::protocol::Attachment> = view
        .dm_open
        .as_ref()
        .and_then(|id| view.dm_messages.get(id))
        .map(|list| list.iter().rev().flat_map(|m| m.files().to_vec()).collect())
        .unwrap_or_default();
    let cell = ((room - FILE_GAP * 2.0) / 3.0).floor();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(heading(
            "Shared files",
            Some(info::shared_files_detail(files.len())),
        ))
        .child(if files.is_empty() {
            div()
                .px(px(2.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(info::NO_FILES)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(FILE_GAP))
                .children(files.iter().take(info::THUMBS).map(|f| {
                    let picture = f.is_image().then(|| view.file_url(&f.file_id, false)).flatten().and_then(|url| crate::images::cache().get(&url));
                    let cell_div = div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(cell))
                        .overflow_hidden()
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::NEUTRAL_4));
                    match picture {
                        Some(image) => cell_div.child(gpui::img(image).size_full().object_fit(gpui::ObjectFit::Cover)),
                        None => cell_div.child(icons::icon(icons::FILE_FILL, 20.0, t::ACCENT_11)),
                    }
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn group_panel(view: &Shared, c: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let named = conversation_title(c);
    aside()
        .gap_5()
        .px_4()
        .pb_2()
        .pt_5()
        .child(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .items_center()
                .gap_2()
                .child(crate::group_face::face(view, c, GROUP_FACE))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&named).to_string()),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(t::MUTED))
                        .child(info::GROUP_NOTE),
                )
                .child(
                    ui::button("dm-info-edit-group", ui::Tone::Neutral, ui::Size::Small)
                        .flex_none()
                        .child(crate::ui::lift(info::EDIT_GROUP_LABEL))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener({
                                let id = c.conversation_id.clone();
                                move |this, _, _, cx| {
                                    this.open_group_dialog(&id);
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading(
                    "Members",
                    Some(info::members_detail(c.members.len())),
                ))
                .children(
                    c.members
                        .iter()
                        .map(|p| member_row(view, p))
                        .collect::<Vec<_>>(),
                )
                .child(
                    div()
                        .id("dm-info-add")
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(2.0))
                        .py(px(6.0))
                        .cursor_pointer()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::ACCENT_LIGHT))
                        .hover(|d| d.text_color(rgb(t::TEXT)))
                        .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::ACCENT_LIGHT))
                        .child(info::ADD_LABEL)
                        // `onAdd` opens the same dialog there, scrolled
                        // to Add people.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener({
                                let id = c.conversation_id.clone();
                                move |this, _, _, cx| {
                                    this.open_group_dialog(&id);
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
        .child(shared_files(view, PANEL_WIDTH - 32.0))
        .child(
            div()
                .id("dm-info-leave")
                .mt_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_1()
                .py_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::DANGER))
                .hover(|d| d.opacity(0.8))
                .child(icons::icon(icons::DOOR_OPEN_BOLD, 16.0, t::DANGER))
                .child(info::LEAVE_LABEL)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener({
                        let id = c.conversation_id.clone();
                        move |this, _, _, cx| {
                            this.leave_group(&id);
                            cx.notify();
                        }
                    }),
                ),
        )
        .into_any_element()
}

/// One person in a group: a 32px `Avatar size="small"` with the dot cut out
/// by the panel's own colour, the name, and the status on the right in its
/// own colour.
fn member_row(view: &Shared, p: &Participant) -> AnyElement {
    let m = view.members.iter().find(|r| r.id == p.server_user_id);
    let presence = m.map(|r| r.presence.clone());
    let name = m
        .map(|r| r.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| p.nickname.clone());
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(2.0))
        .py(px(6.0))
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .child(disc(view, &p.server_user_id, &name, p.avatar_worn.as_deref(), 32.0))
                .children(presence.clone().map(|s| {
                    div()
                        .absolute()
                        .right(px(-1.0))
                        .bottom(px(-1.0))
                        .p(px(2.0))
                        .rounded_full()
                        .bg(rgb(t::NEUTRAL_2))
                        .child(
                            div()
                                .size(px(9.0))
                                .rounded(px(4.5))
                                .bg(rgb(t::presence_colour(&s))),
                        )
                })),
        )
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child(emoji::shortcodes(&name).to_string()),
        )
        .children(presence.map(|s| {
            div()
                .ml_auto()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::presence_colour(&s)))
                .child(t::presence_label(&s).to_string())
        }))
        .into_any_element()
}
