use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{icons, theme as t, Client, Shared};

pub const DURATIONS: [(&str, Option<i64>); 5] = [
    ("1 hour", Some(60 * 60)),
    ("1 day", Some(24 * 60 * 60)),
    ("2 days", Some(2 * 24 * 60 * 60)),
    ("1 week", Some(7 * 24 * 60 * 60)),
    ("Never", None),
];

pub const DEFAULT_DURATION: Option<i64> = DURATIONS[1].1;

#[derive(Clone)]
pub struct Draft {
    pub multi: bool,
    pub anonymous: bool,
    pub limit_roles: bool,
    pub roles: Vec<String>,
    pub ends_in_seconds: Option<i64>,
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            multi: false,
            anonymous: false,
            limit_roles: false,
            roles: Vec::new(),
            ends_in_seconds: DEFAULT_DURATION,
        }
    }
}

fn label(text: &'static str) -> AnyElement {
    div()
        .text_size(px(13.0))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(t::NEUTRAL_11))
        .child(text)
        .into_any_element()
}

fn hint(text: String, error: bool) -> AnyElement {
    div()
        .text_size(px(13.0))
        .text_color(rgb(if error { t::DANGER_11 } else { t::NEUTRAL_11 }))
        .child(text)
        .into_any_element()
}

fn pill(
    id: (&'static str, u64),
    text: String,
    on: bool,
    swatch: Option<u32>,
    cx: &mut Context<Client>,
    press: impl Fn(&mut Client) + 'static,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(32.0))
        .px(px(14.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
        .when(on, |d| d.bg(rgb(t::ACCENT_4)))
        .id(id)
        .text_size(px(14.0))
        .text_color(rgb(t::NEUTRAL_12))
        .cursor_pointer()
        .children(swatch.map(|colour| {
            div().flex_none().size(px(10.0)).rounded(px(5.0)).bg(rgb(colour))
        }))
        .child(text)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                press(this);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn switch(id: &'static str, on: bool) -> AnyElement {
    crate::ui::switch(id, on).into_any_element()
}

fn toggle(
    id: &'static str,
    title: &'static str,
    sub: &'static str,
    on: bool,
    cx: &mut Context<Client>,
    press: impl Fn(&mut Draft) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .text_size(px(15.0))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().child(title))
                .child(hint(sub.to_string(), false)),
        )
        .child(switch(id, on))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                press(&mut st.poll);
                drop(st);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn pickable_roles(view: &Shared) -> Vec<(String, String, Option<u32>)> {
    view.roles
        .iter()
        .filter(|r| r.id != "owner")
        .map(|r| {
            let swatch = r.color.as_deref().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok());
            (r.id.clone(), r.name.clone(), swatch)
        })
        .collect()
}

pub fn rows_shown(options: &[String]) -> usize {
    let filled = options.iter().filter(|o| !o.trim().is_empty()).count();
    (filled + 1).clamp(2, gryt_core::polls::POLL_OPTIONS_MAX)
}

pub fn can_post(question: &str, options: &[String], draft: &Draft) -> bool {
    let filled: Vec<String> = options
        .iter()
        .map(|o| o.trim().to_lowercase())
        .filter(|o| !o.is_empty())
        .collect();
    let mut seen = filled.clone();
    seen.sort();
    seen.dedup();
    !question.trim().is_empty()
        && filled.len() >= 2
        && seen.len() == filled.len()
        && (!draft.limit_roles || !draft.roles.is_empty())
}

pub fn repeated(options: &[String]) -> bool {
    let filled: Vec<String> = options
        .iter()
        .map(|o| o.trim().to_lowercase())
        .filter(|o| !o.is_empty())
        .collect();
    let mut seen = filled.clone();
    seen.sort();
    seen.dedup();
    seen.len() != filled.len()
}

pub fn dialog(
    view: &Shared,
    question: &gpui::Entity<crate::composer::Composer>,
    options: &[gpui::Entity<crate::composer::Composer>],
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.poll_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, window, cx| c.close_poll(window, cx));
    let draft = view.poll.clone();
    let texts: Vec<String> = options.iter().map(|o| o.read(cx).text().to_string()).collect();
    let question_text = question.read(cx).text().to_string();
    let shown = rows_shown(&texts);
    let same = repeated(&texts);
    let ready = can_post(&question_text, &texts, &draft);
    let roles = pickable_roles(view);

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(440.0))
        .max_w_full()
        .gap(px(14.0))
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .map(|d| t::glass_bg(d, "menu", t::SURFACE))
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
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(32.0))
                                .rounded(px(16.0))
                                .bg(rgb(t::ACCENT_9))
                                .child(icons::icon(icons::CHART_BAR_FILL, 18.0, t::ON_ACCENT)),
                        )
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .child("New poll"),
                        ),
                )
                .child(
                    div()
                        .id("poll-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.0))
                        .rounded(px(t::radius_control()))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_poll(window, cx);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(label("Question"))
                .child(question.clone()),
        );

    let mut list = div().flex().flex_col().gap(px(6.0)).child(label("Options"));
    let mut rows = Vec::new();
    for (i, field) in options.iter().enumerate().take(shown) {
        let filled = !texts[i].trim().is_empty();
        let key = format!("{}", field.entity_id());
        let face = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(40.0))
                .pl_2()
                .pr(px(6.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .bg(rgb(t::NEUTRAL_2))
                .child(crate::drag_list::grab(
                    div()
                        .id(("poll-grip", i as u64))
                        .flex()
                        .flex_none()
                        .cursor_grab()
                        .child(icons::icon(icons::DOTS_SIX_VERTICAL_FILL, 16.0, t::NEUTRAL_8)),
                    "poll-options",
                    crate::drag_list::Axis::Y,
                    i,
                    shown,
                    &key,
                ))
                .child(div().flex_1().min_w(px(0.0)).child(field.clone()))
                .children(filled.then(|| {
                    div()
                        .id(("poll-remove", i as u64))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(24.0))
                        .rounded(px(t::radius_control()))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.remove_poll_option(i, window, cx);
                                cx.notify();
                            }),
                        )
                }));
        rows.push(crate::drag_list::row("poll-options", crate::drag_list::Axis::Y, i, shown, &key, false, face.into_any_element(), |d| d.shadow_md(), cx));
    }
    list = list.child(
        crate::drag_list::list("poll-options", div().flex().flex_col().gap(px(6.0)), |this: &mut Client, from, to, cx| {
            let moved = this.poll_options.remove(from);
            this.poll_options.insert(to, moved);
            cx.notify();
        }, cx)
        .children(rows),
    );
    if same {
        list = list.child(hint("Two of the options are the same.".into(), true));
    }
    card = card.child(list);

    card = card
        .child(toggle(
            "poll-multi",
            "Allow more than one answer",
            "People can pick several options.",
            draft.multi,
            cx,
            |d| d.multi = !d.multi,
        ))
        .child(toggle(
            "poll-anon",
            "Anonymous",
            "Nobody sees who voted for what, only the totals.",
            draft.anonymous,
            cx,
            |d| d.anonymous = !d.anonymous,
        ))
        .child(toggle(
            "poll-roles",
            "Only some roles can answer",
            "Everyone else sees the results.",
            draft.limit_roles,
            cx,
            |d| d.limit_roles = !d.limit_roles,
        ));

    if draft.limit_roles {
        card = card.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .children(roles.into_iter().enumerate().map(|(i, (role, name, swatch))| {
                    let on = draft.roles.contains(&role);
                    pill(
                        ("poll-role", i as u64),
                        name,
                        on,
                        swatch,
                        cx,
                        move |this| {
                            let mut st = this.shared.lock().expect("ui state");
                            match st.poll.roles.iter().position(|r| *r == role) {
                                Some(at) => {
                                    st.poll.roles.remove(at);
                                }
                                None => st.poll.roles.push(role.clone()),
                            }
                        },
                    )
                })),
        );
    }

    card = card.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(label("Ends"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(DURATIONS.iter().enumerate().map(|(i, (text, seconds))| {
                        let on = draft.ends_in_seconds == *seconds;
                        let seconds = *seconds;
                        div()
                            .flex()
                            .items_center()
                            .h(px(32.0))
                            .px(px(14.0))
                            .rounded(px(t::radius_control()))
                            .border_1()
                            .border_color(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
                            .when(on, |d| d.bg(rgb(t::ACCENT_4)))
                            .id(("poll-ends", i as u64))
                            .text_size(px(14.0))
                            .text_color(rgb(t::NEUTRAL_12))
                            .cursor_pointer()
                            .child(*text)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.shared.lock().expect("ui state").poll.ends_in_seconds =
                                        seconds;
                                    cx.notify();
                                }),
                            )
                    })),
            ),
    );

    card = card.child(
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .mt(px(4.0))
            .child(
                crate::ui::button("poll-cancel", crate::ui::Tone::Neutral, crate::ui::Size::Small)
                    .child(crate::ui::lift("Cancel"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_poll(window, cx);
                            cx.notify();
                        }),
                    ),
            )
            .child(
                crate::ui::button("poll-post", crate::ui::Tone::Primary, crate::ui::Size::Small)
                    .when(!ready, crate::ui::off)
                    .child(crate::ui::lift("Post poll"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            if ready {
                                this.post_poll(window, cx);
                            }
                            cx.notify();
                        }),
                    ),
            ),
    );

    Some(
        crate::ui::backdrop("poll-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_empty_row_waits_at_the_end_up_to_ten() {
        assert_eq!(rows_shown(&opts(&["", ""])), 2);
        assert_eq!(rows_shown(&opts(&["a", ""])), 2);
        assert_eq!(rows_shown(&opts(&["a", "b"])), 3);
        assert_eq!(rows_shown(&opts(&["a", "b", "c"])), 4);
        let ten = opts(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        assert_eq!(rows_shown(&ten), 10, "no eleventh row");
    }

    #[test]
    fn posting_wants_a_question_and_two_different_options() {
        let draft = Draft::default();
        assert!(!can_post("", &opts(&["a", "b"]), &draft), "no question");
        assert!(!can_post("q", &opts(&["a", ""]), &draft), "one option");
        assert!(!can_post("q", &opts(&["a", "A"]), &draft), "the same twice");
        assert!(can_post("q", &opts(&["a", "b"]), &draft));
    }

    #[test]
    fn a_role_limited_poll_wants_a_role() {
        let mut draft = Draft::default();
        draft.limit_roles = true;
        assert!(!can_post("q", &opts(&["a", "b"]), &draft));
        draft.roles.push("mods".into());
        assert!(can_post("q", &opts(&["a", "b"]), &draft));
    }

    #[test]
    fn the_same_option_twice_is_said_out_loud() {
        assert!(repeated(&opts(&["a", "A "])));
        assert!(!repeated(&opts(&["a", "b", ""])));
    }
}
