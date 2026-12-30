use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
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
            tr("2-32 letters (case-sensitive), numbers, or underscores.").into(),
        );
    }
    if taken.iter().any(|n| n == to) {
        return Rename::Refused(trf!("\":{to}:\" already exists.", to));
    }
    Rename::Send(to.to_string())
}

pub const NOT_JOINED: Msg = msg("You're not signed in to this server. Join it first.");

#[derive(Clone, Debug, PartialEq)]
pub struct Sent(pub String, pub String);

impl Sent {
    pub fn done(&self) -> String {
        trf!("Renamed :{from}: to :{to}:", from = self.0, to = self.1)
    }
}

// Everything between two tiles in reading order, either way round.
pub fn span(order: &[String], from: &str, to: &str) -> Option<Vec<String>> {
    let at = |n: &str| order.iter().position(|o| o == n);
    let (a, b) = (at(from)?, at(to)?);
    Some(order[a.min(b)..=a.max(b)].to_vec())
}

// Shift-click and drag repeat the anchor click (select or deselect) over the span, on top of the selection from before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub selected: Vec<String>,
    anchor: Option<String>,
    on: bool,
    base: Vec<String>,
    drag: Option<(String, bool)>,
}

impl Picks {
    fn spread(&mut self, order: &[String], to: &str) -> bool {
        let Some(run) = self.anchor.as_deref().and_then(|a| span(order, a, to)) else { return false };
        let mut next: Vec<String> = self.base.iter().filter(|n| !run.contains(n)).cloned().collect();
        if self.on {
            next.extend(run);
        }
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    pub fn click(&mut self, order: &[String], name: &str, range: bool, toggle: bool) {
        if range && self.anchor.is_some() {
            self.spread(order, name);
            return;
        }
        let was = self.selected.contains(&name.to_string());
        if !toggle {
            self.selected.clear();
        }
        self.on = !toggle || !was;
        self.selected.retain(|n| n != name);
        self.base = self.selected.clone();
        if self.on {
            self.selected.push(name.to_string());
        }
        self.anchor = Some(name.to_string());
    }

    pub fn press(&mut self, name: &str) {
        self.drag = Some((name.to_string(), false));
    }

    pub fn drag(&mut self, order: &[String], name: &str) -> bool {
        let Some((from, moved)) = self.drag.clone() else { return false };
        if !moved {
            if from == name {
                return false;
            }
            self.on = !self.selected.contains(&from);
            self.base = self.selected.iter().filter(|n| **n != from).cloned().collect();
            self.anchor = Some(from.clone());
            self.drag = Some((from, true));
        }
        self.spread(order, name)
    }

    // A release that ends a drag is not also a click.
    pub fn dragged(&mut self) -> bool {
        self.drag.take().is_some_and(|d| d.1)
    }

    pub fn all(&mut self, order: &[String]) {
        *self = Picks { selected: order.to_vec(), ..Picks::default() };
    }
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
    let (border, fill) = if on { (t::ACCENT_9, t::ACCENT_3) } else { (t::NEUTRAL_3, t::NEUTRAL_3) };
    let mark = div()
        .absolute()
        .top(px(6.0))
        .left(px(6.0))
        .size(px(16.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.bg(rgb(t::ACCENT_9)).child(icons::icon(icons::CHECK_BOLD, 10.0, t::ON_ACCENT)))
        .when(!on, |d| d.bg(rgb(t::NEUTRAL_2)).border(px(1.5)).border_color(rgb(t::NEUTRAL_9)))
        .when(!selecting && !on, |d| d.invisible().group_hover(group.clone(), |s| s.visible()));
    let label = if editing {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(field.clone())
            .children(error.map(|m| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(m.to_string())))
            .into_any_element()
    } else {
        div()
            .id(("emoji-name", ix as u64))
            .relative()
            .flex()
            .justify_center()
            .w_full()
            .h(px(22.0))
            .px(px(2.0))
            .rounded(px(t::radius_control()))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::NEUTRAL_5)))
            .child(div().min_w_0().truncate().line_height(px(22.0)).text_size(px(t::TEXT_XS)).font_family(t::font_mono()).text_color(rgb(t::TEXT)).child(item.name.clone()))
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .right(px(2.0))
                    .p(px(2.0))
                    .rounded(px(t::radius_control()))
                    .bg(rgb(t::NEUTRAL_5))
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .child(icons::icon(icons::PENCIL_SIMPLE_FILL, 11.0, t::MUTED)),
            )
            .on_release(cx.listener(move |this, _, window, cx| {
                this.start_renaming(&edit, window, cx);
                cx.notify();
            }))
            .into_any_element()
    };
    let (start, over) = (item.name.clone(), item.name.clone());
    div()
        .group(group)
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, _, _| this.press_emoji(&start)))
        .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
            if e.pressed_button == Some(gpui::MouseButton::Left) && this.drag_emoji(&over) {
                cx.notify();
            }
        }))
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .w(px(104.0))
        .pt(px(8.0))
        .pb(px(4.0))
        .px(px(4.0))
        .rounded(px(t::radius_field()))
        .border(px(1.5))
        .border_color(rgb(border))
        .bg(rgb(fill))
        .child(
            div()
                .id(("emoji-tile", ix as u64))
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .h(px(44.0))
                .cursor_pointer()
                .children(picture.map(|image| gpui::img(image).id("emoji-list-face").size(px(40.0)).object_fit(gpui::ObjectFit::Contain)))
                .on_release(cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.click_emoji(&pick, e.modifiers.shift, e.modifiers.platform || e.modifiers.control);
                    cx.notify();
                })),
        )
        .child(mark)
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
                .aria_label(tr("Clear selection"))
                .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.clear_emoji_selection();
                    cx.notify();
                })),
        )
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).text_color(rgb(t::TEXT)).child(format!("{count} selected")))
        .child(div().flex_1())
        .when(count < total, |d| {
            d.child(quiet("emoji-select-all", tr("Select all")).on_release(cx.listener(|this, _, _, cx| {
                this.select_all_emoji();
                cx.notify();
            })))
        })
        .when(count == 1, |d| {
            d.child(quiet("emoji-rename-one", tr("Rename")).on_release(cx.listener(|this, _, window, cx| {
                let one = this.shared.lock().expect("ui state").emoji_picks.selected.first().cloned();
                if let Some(name) = one {
                    this.start_renaming(&name, window, cx);
                }
                cx.notify();
            })))
        })
        .child(
            ui::button("emoji-delete-picked", Tone::Danger, Size::XSmall)
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::ON_DANGER))
                .child(crate::ui::lift(tr("Delete")))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.delete_picked_emoji(cx);
                    cx.notify();
                })),
        )
}

pub fn pane(view: &Shared, field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    let list: Vec<Custom> = crate::custom_emoji::cache().get(&view.http_base()).into_iter().filter(|c| !view.emoji_doomed.contains(&c.name)).collect();
    let picked = view.emoji_picks.selected.iter().filter(|n| list.iter().any(|c| &c.name == *n)).count();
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
                    .child(trf!("Custom emojis ({total})", total = list.len())),
            )
            .when(!list.is_empty(), |d| {
                d.child(ui::button("emoji-select", Tone::Neutral, Size::XSmall).child(crate::ui::lift(tr("Select"))).on_release(cx.listener(|this, _, _, cx| {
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
        .children(list.is_empty().then(|| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).child(tr("No custom emojis yet."))))
        .child(div().flex().flex_wrap().gap_2().children(list.iter().enumerate().map(|(ix, item)| {
            let editing = view.emoji_editing.as_deref() == Some(item.name.as_str());
            let on = view.emoji_picks.selected.contains(&item.name);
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

    fn names() -> Vec<String> {
        ["a", "b", "c", "d", "e"].map(String::from).to_vec()
    }

    #[test]
    fn shift_repeats_the_anchor_click_either_way() {
        let (order, mut p) = (names(), Picks::default());
        p.click(&order, "b", false, false);
        p.click(&order, "d", true, false);
        assert_eq!(p.selected, ["b", "c", "d"]);
        p.click(&order, "a", true, false);
        assert_eq!(p.selected, ["a", "b"], "the other way replaces the span");
        p.click(&order, "e", false, true);
        p.click(&order, "b", false, true);
        assert_eq!(p.selected, ["a", "e"], "toggling b off makes it a deselect anchor");
        p.click(&order, "e", true, false);
        assert_eq!(p.selected, ["a"], "shift then deselects b..e");
    }

    #[test]
    fn a_drag_selects_or_deselects_like_its_first_tile() {
        let (order, mut p) = (names(), Picks::default());
        p.click(&order, "e", false, false);
        p.press("a");
        assert!(!p.drag(&order, "a"), "no move, no change");
        assert!(p.drag(&order, "c"));
        assert_eq!(p.selected, ["e", "a", "b", "c"]);
        assert!(p.dragged());
        p.press("b");
        p.drag(&order, "e");
        assert_eq!(p.selected, ["a"], "starting on a picked tile deselects");
        assert!(p.dragged());
        p.press("a");
        assert!(!p.dragged(), "a press without a move is a click");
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
