use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::rgb;

use crate::custom_emoji::Custom;
use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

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
pub struct Sent(pub String, pub String);

impl Sent {
    pub fn done(&self) -> String {
        format!("Renamed :{}: to :{}:", self.0, self.1)
    }
}

// Shift extends from the anchor, Cmd/Ctrl or select mode toggles, a plain click picks one.
pub fn click(selected: &mut Vec<String>, anchor: &mut Option<String>, order: &[String], name: &str, range: bool, toggle: bool) {
    let at = |n: &str| order.iter().position(|o| o == n);
    if let (true, Some(from), Some(to)) = (range, anchor.as_deref().and_then(at), at(name)) {
        for n in &order[from.min(to)..=from.max(to)] {
            if !selected.contains(n) {
                selected.push(n.clone());
            }
        }
        return;
    }
    if toggle {
        match selected.iter().position(|n| n == name) {
            Some(i) => {
                selected.remove(i);
            }
            None => selected.push(name.to_string()),
        }
    } else {
        *selected = vec![name.to_string()];
    }
    *anchor = Some(name.to_string());
}

pub fn refusal(status: u16, answer: &serde_json::Value) -> String {
    let said = |k: &str| answer.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    said("message").or_else(|| said("error")).unwrap_or_else(|| format!("HTTP {status}"))
}

fn tile(item: &Custom, selecting: bool, on: bool, editing: bool, error: Option<&str>, ix: usize, field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    let picture = crate::images::cache().get(&item.url);
    let group: gpui::SharedString = format!("emoji-tile-{ix}").into();
    let pick = item.name.clone();
    let edit = item.name.clone();
    let (border, fill) = if on { (t::ACCENT_9, t::ACCENT_3) } else { (t::NEUTRAL_5, t::NEUTRAL_3) };
    let mark = div()
        .absolute()
        .top(px(-4.0))
        .left(px(-4.0))
        .size(px(16.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.bg(rgb(t::ACCENT_9)).child(icons::icon(icons::CHECK_BOLD, 10.0, t::ON_ACCENT)))
        .when(!on, |d| d.bg(rgb(t::NEUTRAL_2)).border(px(1.5)).border_color(rgb(t::NEUTRAL_9)))
        .when(!selecting && !on, |d| d.invisible().group_hover(group.clone(), |s| s.visible()));
    let thumb = div()
        .id(("emoji-tile", ix as u64))
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .cursor_pointer()
        .children(picture.map(|image| gpui::img(image).size(px(32.0)).object_fit(gpui::ObjectFit::Contain)))
        .child(mark)
        .on_release(cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.click_emoji(&pick, e.modifiers.shift, e.modifiers.platform || e.modifiers.control);
            cx.notify();
        }));
    let label = if editing {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(200.0))
            .child(field.clone())
            .children(error.map(|m| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(m.to_string())))
            .into_any_element()
    } else {
        div()
            .id(("emoji-name", ix as u64))
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .h(px(24.0))
            .px_1()
            .rounded(px(t::radius_control()))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::NEUTRAL_5)))
            .child(div().min_w_0().truncate().text_size(px(t::TEXT_SM)).font_family(t::font_mono()).text_color(rgb(t::TEXT)).child(item.name.clone()))
            .child(div().flex_none().invisible().group_hover(group.clone(), |s| s.visible()).child(icons::icon(icons::PENCIL_SIMPLE_FILL, 12.0, t::MUTED)))
            .on_release(cx.listener(move |this, _, window, cx| {
                this.start_renaming(&edit, window, cx);
                cx.notify();
            }))
            .into_any_element()
    };
    div()
        .group(group)
        .flex()
        .items_center()
        .gap_2()
        .max_w(px(280.0))
        .py(px(6.0))
        .pl(px(8.0))
        .pr_1()
        .rounded(px(t::radius_field()))
        .border(px(1.5))
        .border_color(rgb(border))
        .bg(rgb(fill))
        .child(thumb)
        .child(label)
        .into_any_element()
}

fn bar(count: usize, total: usize, cx: &mut Context<Client>) -> gpui::Div {
    let quiet = |id: &'static str, text: &'static str| ui::button(id, Tone::Ghost, Size::XSmall).child(crate::ui::lift(text));
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            ui::icon_button("emoji-select-clear", Tone::Ghost, Size::XSmall)
                .aria_label("Clear selection")
                .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.clear_emoji_selection();
                    cx.notify();
                })),
        )
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).text_color(rgb(t::TEXT)).child(format!("{count} selected")))
        .child(div().flex_1())
        .when(count < total, |d| {
            d.child(quiet("emoji-select-all", "Select all").on_release(cx.listener(|this, _, _, cx| {
                this.select_all_emoji();
                cx.notify();
            })))
        })
        .when(count == 1, |d| {
            d.child(quiet("emoji-rename-one", "Rename").on_release(cx.listener(|this, _, window, cx| {
                let one = this.shared.lock().expect("ui state").emoji_selected.first().cloned();
                if let Some(name) = one {
                    this.start_renaming(&name, window, cx);
                }
                cx.notify();
            })))
        })
        .child(
            ui::button("emoji-delete-picked", Tone::Danger, Size::XSmall)
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::ON_DANGER))
                .child(crate::ui::lift("Delete"))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.delete_picked_emoji(cx);
                    cx.notify();
                })),
        )
}

pub fn pane(view: &Shared, field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    let list: Vec<Custom> = crate::custom_emoji::cache().get(&view.http_base()).into_iter().filter(|c| !view.emoji_doomed.contains(&c.name)).collect();
    let picked = view.emoji_selected.iter().filter(|n| list.iter().any(|c| &c.name == *n)).count();
    let selecting = view.emoji_selecting || picked > 0;
    let head = if selecting {
        bar(picked, list.len(), cx)
    } else {
        div()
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
            )
            .when(!list.is_empty(), |d| {
                d.child(ui::button("emoji-select", Tone::Neutral, Size::XSmall).child(crate::ui::lift("Select")).on_release(cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").emoji_selecting = true;
                    cx.notify();
                })))
            })
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(head.h(px(32.0)))
        .children(list.is_empty().then(|| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).child("No custom emojis yet.")))
        .child(div().flex().flex_wrap().gap_2().children(list.iter().enumerate().map(|(ix, item)| {
            let editing = view.emoji_editing.as_deref() == Some(item.name.as_str());
            let on = view.emoji_selected.contains(&item.name);
            tile(item, selecting, on, editing, if editing { view.emoji_error.as_deref() } else { None }, ix, field, cx)
        })))
        .into_any_element()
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
        assert_eq!(Sent("a".into(), "b".into()).done(), "Renamed :a: to :b:");
        assert_eq!(refusal(403, &json!({ "error": "forbidden" })), "forbidden");
        assert_eq!(refusal(403, &json!({ "message": "No", "error": "forbidden" })), "No");
        assert_eq!(refusal(500, &json!(null)), "HTTP 500");
    }

    #[test]
    fn clicks_pick_toggle_and_extend() {
        let order: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let (mut sel, mut anchor) = (Vec::new(), None);
        click(&mut sel, &mut anchor, &order, "b", false, false);
        assert_eq!(sel, ["b"]);
        click(&mut sel, &mut anchor, &order, "d", true, false);
        assert_eq!(sel, ["b", "c", "d"], "shift fills the range from the anchor");
        click(&mut sel, &mut anchor, &order, "c", false, true);
        assert_eq!(sel, ["b", "d"], "toggle takes one out");
        click(&mut sel, &mut anchor, &order, "a", false, false);
        assert_eq!(sel, ["a"], "a plain click starts over");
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
}
