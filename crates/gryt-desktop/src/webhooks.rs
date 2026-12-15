use std::rc::Rc;
use std::sync::Mutex;

use gpui::{div, img, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};

use gryt_core::webhooks as wh;

use crate::composer::Composer;
use crate::select::Pick;
use crate::{icons, images, theme as t, toasts, ui, ChannelRow, Client, Shared};

static PICKED_CHANNEL: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn drain(client: &mut Client, cx: &mut Context<Client>) {
    let picked = PICKED_CHANNEL.lock().expect("webhook channel").take();
    if let Some((id, channel)) = picked {
        client.set_webhook_channel(&id, &channel, cx);
    }
}

pub fn tab(view: &Shared, name: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let text_channels: Vec<&ChannelRow> =
        view.channels.iter().filter(|c| wh::is_text(&c.kind)).collect();
    let can_create = !text_channels.is_empty();

    let mut create = ui::button("webhook-create", ui::Tone::Primary, ui::Size::Small)
        .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::ON_ACCENT))
        .child(crate::ui::lift(wh::CREATE));
    if can_create {
        create = create.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.create_webhook(cx)),
        );
    } else {
        create = ui::off(create);
    }

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(text(wh::INTRO))
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(wh::HEADING),
                )
                .child(create),
        );

    for line in wh::lines(text_channels.len(), view.webhooks_loading, view.webhooks.len()) {
        page = page.child(text(line.text()));
    }

    page.child(
        div().flex().w_full().flex_col().gap_3().children(
            view.webhooks
                .iter()
                .map(|w| card(view, w, &text_channels, name, cx))
                .collect::<Vec<_>>(),
        ),
    )
    .into_any_element()
}

fn card(
    view: &Shared,
    hook: &wh::Webhook,
    text_channels: &[&ChannelRow],
    name: &Entity<Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let typed = view
        .webhook_names
        .get(&hook.webhook_id)
        .cloned()
        .unwrap_or_else(|| hook.display_name.clone());
    let channel = text_channels
        .iter()
        .find(|c| c.id == hook.channel_id)
        .map(|c| wh::channel_option(&c.name));
    let url = wh::url(hook, &view.http_base());
    let options: Vec<(String, bool, Pick)> = text_channels
        .iter()
        .map(|c| {
            let (hook_id, channel_id) = (hook.webhook_id.clone(), c.id.clone());
            let pick: Pick = Rc::new(move |_: &mut Client| {
                *PICKED_CHANNEL.lock().expect("webhook channel") = Some((hook_id.clone(), channel_id.clone()));
            });
            (wh::channel_option(&c.name), c.id == hook.channel_id, pick)
        })
        .collect();
    let picker = crate::select::select_small(
        crate::select::key(format!("webhook-channel-{}", hook.webhook_id)),
        channel.clone().unwrap_or_else(|| wh::CHANNEL_PLACEHOLDER.to_string()),
        options,
        cx,
    );
    let copy_id = hook.webhook_id.clone();
    let delete_id = hook.webhook_id.clone();
    let name_field = if view.webhook_editing.as_deref() == Some(hook.webhook_id.as_str()) {
        field_box(wh::NAME, div().flex_1().min_w(px(0.0)).child(name.clone()).into_any_element(), None)
    } else {
        let id = hook.webhook_id.clone();
        div()
            .id(gpui::SharedString::from(format!("webhook-name-{id}")))
            .flex_1()
            .min_w(px(160.0))
            .cursor(gpui::CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.edit_webhook_name(&id, window, cx);
            }))
            .child(field(wh::NAME, &typed, wh::NAME_PLACEHOLDER, None))
            .into_any_element()
    };

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(avatar_button(&hook.webhook_id, avatar(view, hook, &typed), cx))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .w_full()
                                .items_end()
                                .gap_2()
                                .child(name_field)
                                .child(labelled(wh::CHANNEL, picker))
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .gap_1()
                                        .pb(px(1.0))
                                        .child(icon_button(
                                            format!("webhook-copy-{copy_id}"),
                                            icons::COPY_FILL,
                                            cx.listener(move |this, _, _, cx| {
                                                this.copy_webhook_url(&copy_id.clone(), cx);
                                                cx.notify();
                                            }),
                                        ))
                                        .child(icon_button(
                                            format!("webhook-delete-{delete_id}"),
                                            icons::TRASH_SIMPLE_FILL,
                                            cx.listener(move |this, _, _, cx| {
                                                this.delete_webhook(&delete_id.clone(), cx);
                                            }),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(t::TEXT_XS))
                                        .font_family(t::font_mono())
                                        .opacity(0.6)
                                        .child(url),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn avatar_button(id: &str, face: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let id = id.to_string();
    div()
        .id(gpui::SharedString::from(format!("webhook-avatar-{id}")))
        .flex_none()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| choose_avatar(id.clone(), cx)))
        .child(face)
        .into_any_element()
}

fn choose_avatar(id: String, cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, _| upload_avatar(this, id, path));
    })
    .detach();
}

fn upload_avatar(c: &Client, id: String, path: std::path::PathBuf) {
    let (base, token) = {
        let st = c.shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    let shared = c.shared.clone();
    std::thread::spawn(move || {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let mime = gryt_core::emoji_files::mime_of(&name);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let uploaded = (|| -> Result<String, String> {
            let bytes = std::fs::read(&path).map_err(|_| wh::AVATAR_FAILED.to_string())?;
            if !matches!(mime, "image/png" | "image/jpeg" | "image/webp" | "image/gif") {
                return Err(wh::AVATAR_FAILED.to_string());
            }
            let boundary = gryt_core::http::boundary();
            let form = gryt_core::http::multipart(&[], "file", &name, mime, &bytes, &boundary);
            let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
            let url = format!("{base}/api/uploads/webhook-avatar");
            let r = rt.block_on(gryt_core::http::send("POST", &url, 64 * 1024, Some(&token), Some(&body))).map_err(|_| wh::AVATAR_FAILED.to_string())?;
            let data: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            if r.status == 404 {
                return Err(wh::AVATAR_NEEDS_UPDATE.to_string());
            }
            match data.get("fileId").and_then(|v| v.as_str()) {
                Some(file_id) if (200..300).contains(&r.status) => Ok(file_id.to_string()),
                _ => Err(data.get("message").and_then(|v| v.as_str()).filter(|m| !m.is_empty()).unwrap_or(wh::AVATAR_FAILED).to_string()),
            }
        })();
        let answer = uploaded.map(|file_id| {
            let patch = serde_json::json!({ "avatar_file_id": file_id }).to_string();
            let url = format!("{base}/api/webhooks/{id}");
            let sent = rt.block_on(gryt_core::http::send("PATCH", &url, 256 * 1024, Some(&token), Some(&gryt_core::http::Body::json(patch.as_bytes()))));
            sent.ok().filter(|r| (200..300).contains(&r.status)).map(|r| serde_json::from_slice::<serde_json::Value>(&r.body).unwrap_or_default())
        });
        let mut st = shared.lock().expect("ui state");
        match answer {
            Ok(saved) => {
                let ok = saved.is_some();
                crate::apply_webhook_answer(&mut st, crate::Hook::Saved(id), saved);
                if ok {
                    toasts::push(&mut st, toasts::line("webhooks", wh::AVATAR_UPDATED, toasts::Tone::Good, crate::now_ms()));
                }
            }
            Err(why) => toasts::push(&mut st, toasts::line("webhooks", &why, toasts::Tone::Bad, crate::now_ms())),
        }
        crate::wake();
    });
}

fn avatar(view: &Shared, hook: &wh::Webhook, name: &str) -> AnyElement {
    let picture = hook
        .avatar_file_id
        .as_deref()
        .and_then(|id| view.file_url(id, true))
        .and_then(|url| images::cache().get(&url));
    let frame = ui::avatar_frame(48.0).text_size(px(16.0));
    match picture {
        Some(image) => frame
            .child(img(image).size_full().rounded_full().object_fit(gpui::ObjectFit::Cover))
            .into_any_element(),
        None => frame.child(wh::fallback_letter(name)).into_any_element(),
    }
}

fn field(label: &str, value: &str, placeholder: &str, max_w: Option<f32>) -> AnyElement {
    let empty = value.is_empty();
    let shown = div()
        .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
        .child(if empty { placeholder.to_string() } else { value.to_string() })
        .into_any_element();
    field_box(label, shown, max_w)
}

fn labelled(label: &str, body: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .min_w(px(160.0))
        .max_w(px(320.0))
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(label.to_string()),
        )
        .child(body)
        .into_any_element()
}

fn field_box(label: &str, inner: AnyElement, max_w: Option<f32>) -> AnyElement {
    let mut col = div()
        .flex()
        .flex_1()
        .min_w(px(160.0))
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .h(px(36.0))
                .px_3()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .bg(rgb(t::SURFACE_RAISED))
                .text_size(px(t::TEXT_SM))
                .overflow_hidden()
                .child(inner),
        );
    if let Some(max) = max_w {
        col = col.max_w(px(max));
    }
    col.into_any_element()
}

fn icon_button(
    id: String,
    glyph: &'static str,
    on_click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(px(t::radius_control()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        .child(icons::icon(glyph, 16.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, on_click)
        .into_any_element()
}

fn text(content: &str) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_SM))
        .line_height(px(t::TEXT_SM * 1.5))
        .text_color(rgb(t::TEXT))
        .child(content.to_string())
        .into_any_element()
}
