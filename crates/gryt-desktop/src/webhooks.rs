//! `ServerWebhooksTab.tsx`: a URL per webhook that lets something outside
//! post into a text channel.
//!
//! A `gap-4` column: the intro, a header row with Create on the right, the
//! empty lines, then a `gap-3` list of cards. Each card is the avatar, then
//! the name and channel fields with copy and delete beside them, and the
//! URL under all of it at 0.6.
//!
//! Three gaps. The name field draws its text rather than taking the caret,
//! so there is nothing to start the 600ms wait and only leaving the field
//! saves. The channel `Select` draws its current option, with the menu its
//! own row. And the avatar upload is `uploadWebhookAvatar`, not ported.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::webhooks as wh;

use crate::{icons, images, theme as t, ui, ChannelRow, Client, Shared};

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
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
        create = create.opacity(0.5);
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
                .map(|w| card(view, w, &text_channels, cx))
                .collect::<Vec<_>>(),
        ),
    )
    .into_any_element()
}

fn card(
    view: &Shared,
    hook: &wh::Webhook,
    text_channels: &[&ChannelRow],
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
    let copy_id = hook.webhook_id.clone();
    let delete_id = hook.webhook_id.clone();

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(avatar(view, hook, &typed))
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
                                .child(field(wh::NAME, &typed, wh::NAME_PLACEHOLDER, None))
                                .child(field(
                                    wh::CHANNEL,
                                    channel.as_deref().unwrap_or_default(),
                                    wh::CHANNEL_PLACEHOLDER,
                                    Some(320.0),
                                ))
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
                                        // Deletes on the first click. There is no
                                        // confirmation there either.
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

/// `Avatar size="large"`: 48 across, `text-base`, the first letter of the
/// name or W.
fn avatar(view: &Shared, hook: &wh::Webhook, name: &str) -> AnyElement {
    let picture = hook
        .avatar_file_id
        .as_deref()
        .and_then(|id| view.file_url(id, true))
        .and_then(|url| images::cache().get(&url));
    let frame = ui::avatar_frame(48.0).text_size(px(16.0));
    match picture {
        Some(image) => frame
            .child(img(image).size_full().object_fit(gpui::ObjectFit::Cover))
            .into_any_element(),
        None => frame.child(wh::fallback_letter(name)).into_any_element(),
    }
}

/// A labelled field drawing its value. `flex: 1`, at least 160 wide, and the
/// channel one at most 320.
fn field(label: &str, value: &str, placeholder: &str, max_w: Option<f32>) -> AnyElement {
    let empty = value.is_empty();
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
                .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                .overflow_hidden()
                .child(if empty { placeholder.to_string() } else { value.to_string() }),
        );
    if let Some(max) = max_w {
        col = col.max_w(px(max));
    }
    col.into_any_element()
}

/// `IconButton size="xsmall"` with a 16px glyph.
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

/// `text-sm` and not muted: this tab writes its lines in the body colour,
/// where the other settings tabs use the muted one.
fn text(content: &str) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_SM))
        .line_height(px(t::TEXT_SM * 1.5))
        .text_color(rgb(t::TEXT))
        .child(content.to_string())
        .into_any_element()
}
