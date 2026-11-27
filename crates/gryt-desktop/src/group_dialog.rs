//! `GroupDialog.tsx`: a group's settings, and `GroupFaceFields` with it.
//!
//! There is no owner. Anybody in a group can rename it, add somebody or
//! leave, and nobody can remove anybody else, which is what the description
//! says in as many words.
//!
//! The card is 440px at `--gryt-radius-popup`. The title and description,
//! then the face fields — an 80px square at `--gryt-radius-md` over Choose a
//! picture, the caption, and the name field with its 80-character cap and
//! its hint. Then Add people at `max-h-60` and `gap-1`, each row a
//! `px-2 py-1` label at `--gryt-radius-md` hovering to
//! `--gryt-surface-raised`. The footer puts Leave group on the left in
//! `--gryt-danger` and Done on the right.
//!
//! Adding is one way once picked: there is no Save to cancel out of, so a
//! click goes straight to the server (GRYT-1350). A ticked row is locked.
//!
//! One gap. The egg is `@gryt/owl`, a TypeScript package this crate does not
//! carry, so a group with no picture shows a letter on its own colour.

use std::collections::BTreeSet;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::group_dialog as gd;

use crate::{emoji, icons, theme as t, ui, Client, Shared};

const CARD: f32 = 440.0;
const FACE: f32 = 80.0;
/// `max-h-60`.
const LIST_MAX: f32 = 240.0;

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let conversation_id = view.group_open.clone()?;
    let entry = crate::dm_feeds::store()
        .all()
        .into_iter()
        .find(|e| e.conversation.conversation_id == conversation_id)?;
    let c = entry.conversation;
    let title = gryt_core::dm::conversation_title(&c);
    let can_add = view.permissions.iter().any(|p| p == "create_groups");

    let already: BTreeSet<String> =
        c.members.iter().map(|m| m.server_user_id.clone()).collect();
    let members: Vec<gd::Member> = view
        .members
        .iter()
        .map(|m| gd::Member {
            server_user_id: m.id.clone(),
            nickname: m.name.clone(),
            is_bot: m.role == "bot",
        })
        .collect();
    // `contact:reachable` has no caller here, and unset offers everybody.
    let people = gd::candidates(&members, Some(&view.me), None, &already);

    let typed = view.group_name.clone();
    let seed = gd::seed(&typed, &title).to_string();
    let picture = c
        .icon_file_id
        .as_deref()
        .map(|file| view.file_url(file, true).and_then(|url| crate::images::cache().get(&url)));

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(CARD))
        .max_w_full()
        .gap(px(14.0))
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(18.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(gd::TITLE),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(gd::description(can_add)),
        )
        .child(face_fields(&seed, picture, &conversation_id, &typed, &title, cx));

    if can_add {
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(gd::ADD_LABEL),
                )
                .child(
                    div()
                        .id("group-add-list")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(LIST_MAX))
                        .overflow_y_scroll()
                        .children(
                            people
                                .iter()
                                .map(|p| row(view, &conversation_id, p, cx))
                                .collect::<Vec<_>>(),
                        ),
                ),
        );
    }

    let leaving = conversation_id.clone();
    card = card.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .child(
                ui::button("group-leave", ui::Tone::Danger, ui::Size::Medium)
                    .flex_none()
                    .child(crate::ui::lift(gd::LEAVE))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.leave_group(&leaving.clone());
                            cx.notify();
                        }),
                    ),
            )
            .child(
                ui::button("group-done", ui::Tone::Primary, ui::Size::Medium)
                    .flex_none()
                    .child(crate::ui::lift(gd::DONE))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.close_group_dialog();
                            cx.notify();
                        }),
                    ),
            ),
    );

    Some(
        div()
            .id("group-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}

/// `GroupFaceFields`: the picture, its two buttons and its caption, then the
/// name with its hint.
fn face_fields(
    seed: &str,
    picture: Option<Option<std::sync::Arc<gpui::Image>>>,
    conversation_id: &str,
    typed: &str,
    placeholder: &str,
    cx: &mut Context<Client>,
) -> AnyElement {
    let empty = typed.trim().is_empty();
    let has_icon = picture.is_some();
    let conversation_id = conversation_id.to_string();
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    // `h-20 w-20 rounded-(--gryt-radius-md) text-2xl`. The egg
                    // is `@gryt/owl`, so this is a letter on the group's own
                    // colour.
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_none()
                        .size(px(FACE))
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::tile_colour(seed)))
                        .text_size(px(24.0))
                        .text_color(rgb(t::ON_ACCENT))
                        .overflow_hidden()
                        .child(match picture.flatten() {
                            Some(image) => gpui::img(image).size(px(FACE)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
                            None => t::initial(seed).into_any_element(),
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            ui::button("group-pic", ui::Tone::Ghost, ui::Size::Small)
                                .flex_none()
                                .child(crate::ui::lift(gd::CHOOSE_PICTURE))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| choose_picture(this, conversation_id.clone(), cx)),
                                ),
                        )
                        .children(has_icon.then(|| {
                            ui::button("group-egg", ui::Tone::Ghost, ui::Size::Small)
                                .flex_none()
                                .child(crate::ui::lift(gd::USE_THE_EGG))
                        })),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(gd::picture_caption(has_icon)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(gd::NAME_LABEL),
                )
                .child(
                    // `TextField` with `maxLength={80}`. This one draws its
                    // text rather than taking the caret, as the DM search
                    // does.
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .h(px(40.0))
                        .px_3()
                        .rounded(px(t::radius_control()))
                        .bg(rgb(t::NEUTRAL_3))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_6))
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                        .child(if empty {
                            placeholder.to_string()
                        } else {
                            typed.chars().take(gd::MAX_NAME).collect::<String>()
                        }),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(gd::NAME_HINT),
                ),
        )
        .into_any_element()
}

fn row(
    view: &Shared,
    conversation_id: &str,
    person: &gd::Candidate,
    cx: &mut Context<Client>,
) -> AnyElement {
    let picked = view.group_picked.iter().any(|p| p == &person.server_user_id);
    let locked = person.already_in || picked;
    let args = (conversation_id.to_string(), person.server_user_id.clone());

    div()
        .id(gpui::SharedString::from(format!("group-add-{}", person.server_user_id)))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(t::radius_md()))
        .px_2()
        .py_1()
        .when(!locked, |d| {
            d.cursor_pointer().hover(|h| h.bg(rgb(t::SURFACE_RAISED)))
        })
        .child(checkbox(locked))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(32.0))
                .rounded(px(16.0))
                .bg(rgb(t::tile_colour(&person.server_user_id)))
                .text_size(px(13.0))
                .text_color(rgb(t::ON_ACCENT))
                .child(crate::ui::owl_fill_for(&person.nickname, view.worn_of(&person.server_user_id))),
        )
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_SM))
                .child(emoji::shortcodes(&person.nickname).to_string()),
        )
        .children(person.already_in.then(|| {
            div()
                .ml_auto()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(gd::ALREADY_IN)
        }))
        .when(!locked, |d| {
            d.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let (conversation, id) = args.clone();
                    this.add_to_group(&conversation, &id);
                    cx.notify();
                }),
            )
        })
        .into_any_element()
}

fn checkbox(checked: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(if checked { t::ACCENT_9 } else { t::NEUTRAL_7 }))
        .when(checked, |d| d.bg(rgb(t::ACCENT_9)).opacity(0.5))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}

/// `uploadGroupPicture`: the platform picker, then the file to `/api/uploads/group-icon`, then
/// the group's `icon_file_id`. A file the server would not take says so in a toast.
fn choose_picture(c: &mut Client, conversation_id: String, cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, _| upload(this, conversation_id, path));
    })
    .detach();
}

fn upload(c: &Client, conversation_id: String, path: std::path::PathBuf) {
    let (shared, commands) = (c.shared.clone(), c.commands.clone());
    let (base, token) = {
        let st = shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    std::thread::spawn(move || {
        let sent = (|| -> Result<String, String> {
            let bytes = std::fs::read(&path).map_err(|_| "That file couldn't be read.".to_string())?;
            let mime = crate::avatar_change::mime_of(&bytes).ok_or("That isn't a picture the server takes.")?;
            let boundary = gryt_core::http::boundary();
            let form = gryt_core::http::multipart(&[], "file", "group.png", mime, &bytes, &boundary);
            let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            let url = format!("{base}/api/uploads/group-icon");
            let r = rt
                .block_on(gryt_core::http::send("POST", &url, 64 * 1024, (!token.is_empty()).then_some(token.as_str()), Some(&body)))
                .map_err(|e| e.to_string())?;
            if r.status == 404 {
                return Err("This server needs an update before groups can have their own picture.".into());
            }
            let data: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            match data["fileId"].as_str() {
                Some(id) if (200..300).contains(&r.status) => Ok(id.to_string()),
                _ => Err(data["message"].as_str().unwrap_or("The server would not take that picture").to_string()),
            }
        })();
        match sent {
            Ok(id) => {
                let _ = commands.send(gryt_core::session::Command::UpdateGroup { conversation_id, name: None, icon_file_id: Some(id) });
            }
            Err(text) => {
                let mut st = shared.lock().expect("ui state");
                crate::toasts::push(&mut st, crate::toasts::line("group-icon", text, crate::toasts::Tone::Bad, crate::now_ms()));
            }
        }
        crate::wake();
    });
}
