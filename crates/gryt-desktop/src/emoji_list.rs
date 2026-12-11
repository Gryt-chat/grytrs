use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::rgb;

use crate::custom_emoji::Custom;
use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    One(String),
    All,
}

pub enum Rename {
    Unchanged,
    Refused(String),
    Send(String),
}

pub fn check(from: &str, to: &str, taken: &[String]) -> Rename {
    let to = to.trim();
    if to == from {
        return Rename::Unchanged;
    }
    if !crate::custom_emoji::valid_name(to) {
        return Rename::Refused(
            "2-32 letters (case-sensitive), numbers, or underscores.".into(),
        );
    }
    if taken.iter().any(|n| n == to) {
        return Rename::Refused(format!("\":{to}:\" already exists."));
    }
    Rename::Send(to.to_string())
}

pub const NOT_JOINED: &str = "You're not signed in to this server. Join it first.";

#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    One(String),
    All,
    Rename(String, String),
}

impl Sent {
    pub fn done(&self, answer: &serde_json::Value) -> String {
        match self {
            Sent::One(name) => format!("Emoji :{name}: deleted."),
            Sent::All => {
                let n = match answer.get("deleted") {
                    None | Some(serde_json::Value::Null) => "all".to_string(),
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(v) => v.to_string(),
                };
                format!("Deleted {n} emoji(s).")
            }
            Sent::Rename(from, to) => format!("Renamed :{from}: to :{to}:"),
        }
    }
}

pub fn refusal(status: u16, answer: &serde_json::Value) -> String {
    let said = |k: &str| answer.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    said("message").or_else(|| said("error")).unwrap_or_else(|| format!("HTTP {status}"))
}

pub fn delete_all_text(n: usize) -> String {
    format!(
        "This will permanently delete all {n} custom emoji{} from this server. This cannot be undone.",
        if n == 1 { "" } else { "s" }
    )
}

fn row(
    item: &Custom,
    editing: bool,
    error: Option<&str>,
    taken: usize,
    field: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let picture = crate::images::cache().get(&item.url);
    let name = item.name.clone();
    let mut r = div()
        .flex()
        .items_center()
        .gap_3()
        .py_1()
        .px_2()
        .rounded(px(t::radius_sm()))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .children(picture.map(|image| {
                    gpui::img(image)
                        .size(px(32.0))
                        .object_fit(gpui::ObjectFit::Contain)
                })),
        );

    if editing {
        let save = name.clone();
        let mut box_ = div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w(px(0.0)).child(field.clone()))
                    .child(
                        ui::icon_button("emoji-save", Tone::Ghost, Size::XSmall)
                            .aria_label("Save")
                            .child(icons::icon(icons::CHECK_BOLD, 14.0, t::MUTED))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    let to = this.emoji_name.read(cx).text().to_string();
                                    this.rename_emoji(&save, &to, cx);
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        ui::icon_button("emoji-cancel", Tone::Ghost, Size::XSmall)
                            .aria_label("Cancel")
                            .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.stop_renaming(window, cx);
                                    cx.notify();
                                }),
                            ),
                    ),
            );
        if let Some(message) = error {
            box_ = box_.child(
                div()
                    .text_size(px(t::TEXT_XS))
                    .line_height(px(t::TEXT_XS * 1.2))
                    .text_color(rgb(t::TEXT))
                    .child(message.to_string()),
            );
        }
        return r.child(box_).into_any_element();
    }

    let edit = name.clone();
    let drop = name.clone();
    r = r
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_mono())
                .text_color(rgb(t::TEXT))
                .child(format!(":{name}:")),
        )
        .child(
            ui::icon_button(("emoji-rename", taken as u64), Tone::Ghost, Size::XSmall)
                .aria_label(format!("Rename :{name}:"))
                .child(icons::icon(icons::PENCIL_SIMPLE_FILL, 14.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.start_renaming(&edit, window, cx);
                        cx.notify();
                    }),
                ),
        )
        .child(
            ui::icon_button(("emoji-delete", taken as u64), Tone::Ghost, Size::XSmall)
                .aria_label(format!("Delete :{name}:"))
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").emoji_confirm =
                            Some(Confirm::One(drop.clone()));
                        cx.notify();
                    }),
                ),
        );
    r.into_any_element()
}

pub fn pane(
    view: &Shared,
    field: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let list = crate::custom_emoji::cache().get(&view.http_base());
    let editing = view.emoji_editing.clone();
    let error = view.emoji_error.clone();

    let mut head = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child(format!("Custom emojis ({})", list.len())),
        );
    if !list.is_empty() {
        head = head.child(
            ui::button("emoji-delete-all", Tone::Neutral, Size::XSmall)
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::TEXT))
                .child(crate::ui::lift("Delete all"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").emoji_confirm = Some(Confirm::All);
                        cx.notify();
                    }),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(head)
        .children(list.is_empty().then(|| {
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child("No custom emojis yet.")
        }))
        .children((!list.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(list.iter().enumerate().map(|(ix, item)| {
                    let on = editing.as_deref() == Some(item.name.as_str());
                    row(
                        item,
                        on,
                        if on { error.as_deref() } else { None },
                        ix,
                        field,
                        cx,
                    )
                }))
        }))
        .into_any_element()
}

pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let about = view.emoji_confirm.clone()?;
    let count = crate::custom_emoji::cache().get(&view.http_base()).len();
    let (title, text, label) = match &about {
        Confirm::One(name) => (
            format!("Delete :{name}:?"),
            "It's removed from this server for everyone, and this can't be undone.".to_string(),
            "Delete",
        ),
        Confirm::All => (
            "Delete all emojis?".to_string(),
            delete_all_text(count),
            "Delete all",
        ),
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
                .child(title),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .text_color(rgb(t::MUTED))
                .child(text),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(
                    ui::button("emoji-confirm-no", Tone::Neutral, Size::Small)
                        .child(crate::ui::lift("Cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.shared.lock().expect("ui state").emoji_confirm = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("emoji-confirm-yes", Tone::Danger, Size::Small)
                        .child(crate::ui::lift(label))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.run_emoji_confirm(cx);
                                cx.notify();
                            }),
                        ),
                ),
        );

    Some(
        crate::ui::scrim("emoji-confirm")
            .child(card)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken() -> Vec<String> {
        vec!["yes".into(), "no".into()]
    }

    #[test]
    fn the_toasts_say_what_gryt_says() {
        use serde_json::json;
        assert_eq!(Sent::One("yes".into()).done(&json!({})), "Emoji :yes: deleted.");
        assert_eq!(Sent::All.done(&json!({ "deleted": 3 })), "Deleted 3 emoji(s).");
        assert_eq!(Sent::All.done(&json!({})), "Deleted all emoji(s).");
        assert_eq!(Sent::Rename("a".into(), "b".into()).done(&json!({})), "Renamed :a: to :b:");
        assert_eq!(refusal(403, &json!({ "error": "forbidden" })), "forbidden");
        assert_eq!(refusal(403, &json!({ "message": "No", "error": "forbidden" })), "No");
        assert_eq!(refusal(500, &json!(null)), "HTTP 500");
    }

    #[test]
    fn the_same_name_back_is_a_cancel() {
        assert!(matches!(check("yes", "yes", &taken()), Rename::Unchanged));
        assert!(
            matches!(check("yes", " yes ", &taken()), Rename::Unchanged),
            "trimmed first"
        );
    }

    #[test]
    fn the_shape_is_checked_before_the_name_is_taken() {
        let Rename::Refused(why) = check("yes", "a", &taken()) else {
            panic!("one letter is too short");
        };
        assert!(why.starts_with("2-32 letters"));
        let Rename::Refused(why) = check("yes", "no", &taken()) else {
            panic!("already there");
        };
        assert_eq!(why, "\":no:\" already exists.");
    }

    #[test]
    fn anything_else_goes() {
        let Rename::Send(to) = check("yes", "maybe", &taken()) else {
            panic!("fine");
        };
        assert_eq!(to, "maybe");
    }

    #[test]
    fn the_count_is_pluralised() {
        assert!(delete_all_text(1).contains("all 1 custom emoji from"));
        assert!(delete_all_text(2).contains("all 2 custom emojis from"));
    }
}
