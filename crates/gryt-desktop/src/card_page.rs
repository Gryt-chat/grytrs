//! `CardSettings`: Edit my card, with the card beside it, and the editor in a dialog with the
//! colour and the words about you. Save sends the whole card to every server, as Gryt does to
//! stay under a server's ten updates in ten seconds.

use std::rc::Rc;

use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, MouseButton, Window};
use gryt_core::card_editor as ce;
use gryt_core::card_style::{card_text, CardProfile, Fade, Fill, BIO_MAX, EDGE, PRONOUNS_MAX, STATUS_LINE_MAX};

use crate::select::{select, Pick};
use crate::{icons, theme as t, toasts, ui, Client, Shared};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    #[default]
    Colour,
    About,
}

#[derive(Default)]
pub struct Edit {
    pub open: bool,
    pub draft: CardProfile,
    pub saved: CardProfile,
    pub pane: Pane,
    pub copied_until: i64,
}

/// The card you have: your own row on the server on screen.
fn my_row(view: &Shared) -> Option<crate::Row> {
    view.members.iter().find(|m| m.id == view.me).cloned()
}

fn text_of(c: &Client, field: &gpui::Entity<crate::composer::Composer>, cx: &Context<Client>) -> String {
    field.read(cx).text().to_string()
}

/// The draft with what the fields hold: the words trimmed to their limits, and the colours typed.
pub fn draft_now(c: &Client, cx: &Context<Client>) -> CardProfile {
    let mut d = c.card_edit.draft.clone();
    let words = |s: String, max: usize| card_text(&serde_json::Value::String(s), max);
    d.pronouns = words(text_of(c, &c.card_pronouns, cx), PRONOUNS_MAX);
    d.bio = words(text_of(c, &c.card_bio, cx), BIO_MAX);
    d.status_line = words(text_of(c, &c.card_status, cx), STATUS_LINE_MAX);
    if d.card_style.fill != Fill::Owl {
        if let Some(c1) = ce::hex_input(&text_of(c, &c.card_c1, cx)) {
            d.card_style.c1 = Some(c1.clone());
            if d.card_style.fill == Fill::Solid {
                d.card_style.c2 = Some(c1);
            }
        }
        if d.card_style.fill == Fill::Gradient {
            if let Some(c2) = ce::hex_input(&text_of(c, &c.card_c2, cx)) {
                d.card_style.c2 = Some(c2);
            }
        }
    }
    d
}

fn fill_fields(c: &Client, card: &CardProfile, window: &mut Window, cx: &mut Context<Client>) {
    let set = |field: &gpui::Entity<crate::composer::Composer>, text: String, window: &mut Window, cx: &mut Context<Client>| {
        field.update(cx, |f, cx| f.set_text(text, window, cx));
    };
    set(&c.card_pronouns, card.pronouns.clone().unwrap_or_default(), window, cx);
    set(&c.card_bio, card.bio.clone().unwrap_or_default(), window, cx);
    set(&c.card_status, card.status_line.clone().unwrap_or_default(), window, cx);
    set(&c.card_c1, card.card_style.c1.clone().unwrap_or_else(|| ce::START.0.into()), window, cx);
    set(&c.card_c2, card.card_style.c2.clone().unwrap_or_else(|| ce::START.1.into()), window, cx);
}

pub fn open(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let saved = my_row(&c.shared.lock().expect("ui state")).map(|r| r.profile).unwrap_or_default();
    c.card_edit = Edit { open: true, draft: saved.clone(), saved: saved.clone(), ..Edit::default() };
    fill_fields(c, &saved, window, cx);
}

pub fn save(c: &mut Client, cx: &mut Context<Client>) {
    let card = draft_now(c, cx);
    let payload = ce::payload(&card);
    for s in &c.servers {
        let _ = s.commands.send(gryt_core::session::Command::ProfileUpdate(payload.clone()));
    }
    c.card_edit.saved = card.clone();
    c.card_edit.draft = card;
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("card", ce::SAVED, toasts::Tone::Good, crate::now_ms()));
}

fn undo(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let saved = c.card_edit.saved.clone();
    c.card_edit.draft = saved.clone();
    fill_fields(c, &saved, window, cx);
}

fn surprise(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let mut seed = crate::now_ms() as u64 | 1;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let style = gryt_core::card_builtins::random_card_style(&mut random);
    c.card_edit.draft.card_style = style;
    let draft = c.card_edit.draft.clone();
    fill_fields(c, &draft, window, cx);
}

fn paste(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let text = cx.read_from_clipboard().and_then(|i| i.text()).unwrap_or_default();
    match gryt_core::card_style::decode(&text) {
        Some(style) => {
            c.card_edit.draft.card_style = style;
            let draft = c.card_edit.draft.clone();
            fill_fields(c, &draft, window, cx);
        }
        None => {
            let mut st = c.shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("card", ce::NO_CARD_COPIED, toasts::Tone::Bad, crate::now_ms()));
        }
    }
}

/// The card as it'd be drawn now.
fn preview(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let card = draft_now(c, cx);
    let shared = c.shared.clone();
    let view = shared.lock().expect("ui state");
    let mut row = my_row(&view)?;
    row.profile = card;
    row.tag = None;
    row.fingerprint = None;
    crate::member_card::draw(&view, &row, 1.0, None, cx)
}

/// `Group` in `MemberCardEditor`: a bold title, a muted line, then the control.
fn group(title: &str, description: &str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).child(title.to_string()))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(description.to_string())),
        )
}

fn field(f: &gpui::Entity<crate::composer::Composer>) -> AnyElement {
    div().w_full().overflow_hidden().rounded(px(t::RADIUS_FIELD)).child(f.clone()).into_any_element()
}

fn swatch(hex: Option<&str>) -> AnyElement {
    let fill = hex.and_then(crate::member_card::css_colour).unwrap_or_else(|| rgb(t::SURFACE));
    div().flex_none().w(px(44.0)).h(px(32.0)).rounded(px(t::RADIUS_SM)).border_1().border_color(rgb(t::BORDER)).p(px(2.0)).child(div().size_full().rounded(px(3.0)).bg(fill)).into_any_element()
}

fn pick(f: impl Fn(&mut Client) + 'static) -> Pick {
    Rc::new(f)
}

fn colour_pane(c: &Client, card: &CardProfile, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let style = &card.card_style;
    let fill_tab = |id: &'static str, label: &'static str, fill: Fill, cx: &mut Context<Client>| {
        ui::tab(id, label, style.fill == fill).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
            let now = draft_now(this, cx);
            let picks = (
                now.card_style.c1.clone().unwrap_or_else(|| ce::START.0.into()),
                now.card_style.c2.clone().unwrap_or_else(|| ce::START.1.into()),
                if now.card_style.fill == Fill::Gradient { now.card_style.angle } else { ce::START.2 },
            );
            this.card_edit.draft = now.clone();
            this.card_edit.draft.card_style = ce::with_fill(&now.card_style, fill, &picks);
            let draft = this.card_edit.draft.clone();
            fill_fields(this, &draft, window, cx);
            cx.notify();
        }))
    };
    let mut colour = group(ce::CARD_COLOUR.0, ce::CARD_COLOUR.1).child(
        div().flex().child(
            ui::tab_list()
                .child(fill_tab("card-fill-owl", "Owl colour", Fill::Owl, cx))
                .child(fill_tab("card-fill-solid", "Solid", Fill::Solid, cx))
                .child(fill_tab("card-fill-gradient", "Gradient", Fill::Gradient, cx)),
        ),
    );
    if style.fill != Fill::Owl {
        let mut row = div().flex().flex_wrap().items_center().gap(px(10.0)).child(swatch(style.c1.as_deref())).child(div().w(px(110.0)).child(field(&c.card_c1)));
        if style.fill == Fill::Gradient {
            let angle = style.angle;
            row = row
                .child(swatch(style.c2.as_deref()))
                .child(div().w(px(110.0)).child(field(&c.card_c2)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w(px(180.0))
                        .child(div().flex_1().child(crate::display::slider("card-angle", angle as u32, 0, 360, 15, |c, v| {
                            c.card_edit.draft.card_style.angle = i64::from(v);
                        }, cx)))
                        .child(div().w(px(44.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{angle}\u{b0}"))),
                );
        }
        colour = colour.child(row);
    }
    let choices = |list: &[(&'static str, &'static str)], on: &str, set: fn(&mut gryt_core::card_style::CardStyle, &str)| -> Vec<(String, bool, Pick)> {
        list.iter()
            .map(|(value, label)| {
                let v = *value;
                (label.to_string(), *value == on, pick(move |c: &mut Client| set(&mut c.card_edit.draft.card_style, v)))
            })
            .collect()
    };
    let fills_on = if style.colours_banner { "banner" } else { "card" };
    let fills = choices(&ce::FILL_CHOICES, fills_on, |s, v| {
        s.colours_banner = v == "banner";
        if s.colours_banner && s.pattern != "none" {
            s.p_layer_front = true;
        }
    });
    let fade_on = ce::fade_value(style.fade);
    let fades = choices(&ce::FADES, fade_on, |s, v| {
        s.fade = match v {
            "banner" => Fade::Banner,
            "none" => Fade::None,
            _ => Fade::Bottom,
        };
    });
    let height_on = if style.banner_short { "short" } else { "tall" };
    let heights = choices(&ce::HEIGHTS, height_on, |s, v| s.banner_short = v == "short");
    let label = |list: &[(&str, &'static str)], on: &str| list.iter().find(|(v, _)| *v == on).map_or("", |(_, l)| *l).to_string();
    let edge = style.edge.unwrap_or(EDGE.2);
    vec![
        colour.into_any_element(),
        group(ce::FILLS.0, ce::FILLS.1).child(select("card-fills", label(&ce::FILL_CHOICES, fills_on), fills, cx)).into_any_element(),
        group(ce::FADE.0, ce::FADE.1).child(select("card-fade", label(&ce::FADES, fade_on), fades, cx)).into_any_element(),
        group(ce::HEIGHT.0, ce::HEIGHT.1).child(select("card-height", label(&ce::HEIGHTS, height_on), heights, cx)).into_any_element(),
        group(ce::OUTLINE.0, ce::OUTLINE.1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(crate::display::slider("card-edge", edge as u32, EDGE.0 as u32, EDGE.1 as u32, 1, |c, v| {
                        let v = i64::from(v);
                        c.card_edit.draft.card_style.edge = (v != EDGE.2).then_some(v);
                    }, cx)))
                    .child(div().w(px(44.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{edge}px"))),
            )
            .into_any_element(),
    ]
}

fn about_pane(c: &Client) -> Vec<AnyElement> {
    vec![
        crate::user_settings::group(ce::PRONOUNS.0, ce::PRONOUNS.1).child(field(&c.card_pronouns)).into_any_element(),
        crate::user_settings::group("Bio", ce::bio_text()).child(field(&c.card_bio)).into_any_element(),
        crate::user_settings::group(ce::STATUS.0, ce::STATUS.1).child(field(&c.card_status)).into_any_element(),
    ]
}

/// The settings page: the card, and the way into the editor.
pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    crate::user_settings::container()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(crate::user_settings::heading(ce::TITLE))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ce::PAGE_TEXT)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap_6()
                .child(div().flex_none().p_4().rounded(px(t::RADIUS_LG)).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::BG)).children(preview(c, cx)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w(px(200.0))
                        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ce::OPEN_TEXT))
                        .child(div().flex().child(ui::button("card-open", ui::Tone::Primary, ui::Size::Small).child(ce::OPEN_EDITOR).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                open(this, window, cx);
                                cx.notify();
                            }),
                        ))),
                ),
        )
        .into_any_element()
}

/// The editor: panes on the left, the card on the right, Save at the top.
pub fn dialog(c: &Client, window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !c.card_edit.open {
        return None;
    }
    let card = draft_now(c, cx);
    let dirty = ce::payload(&card) != ce::payload(&c.card_edit.saved);
    let copied = crate::now_ms() < c.card_edit.copied_until;
    let button = |id: &'static str, tone: ui::Tone, label: &'static str, enabled: bool| {
        let b = ui::button(id, tone, ui::Size::Small).child(label);
        if enabled { b } else { b.opacity(0.5).cursor_default() }
    };
    let link = ce::link(&card.card_style);
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD).child(ce::TITLE))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(dirty.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ce::NOT_SAVED)))
                .child(button("card-copy", ui::Tone::Neutral, if copied { ce::COPIED } else { ce::COPY_LINK }, true).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
                        this.card_edit.copied_until = crate::now_ms() + 1600;
                        std::thread::spawn(|| {
                            std::thread::sleep(std::time::Duration::from_millis(1650));
                            crate::wake();
                        });
                        cx.notify();
                    }),
                ))
                .child(button("card-paste", ui::Tone::Neutral, ce::PASTE_LINK, true).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        paste(this, window, cx);
                        cx.notify();
                    }),
                ))
                .child({
                    let b = button("card-undo", ui::Tone::Neutral, ce::UNDO, dirty);
                    if dirty { b.on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| { undo(this, window, cx); cx.notify(); })) } else { b }
                })
                .child({
                    let b = button("card-save", ui::Tone::Primary, ce::SAVE, dirty);
                    if dirty { b.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { save(this, cx); cx.notify(); })) } else { b }
                })
                .child(button("card-close", ui::Tone::Neutral, ce::CLOSE, true).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.card_edit.open = false;
                        crate::select::close();
                        cx.notify();
                    }),
                )),
        );
    let pane = c.card_edit.pane;
    let pane_tab = |id: &'static str, glyph: &'static str, label: &'static str, which: Pane, cx: &mut Context<Client>| {
        ui::tab_with_icon(id, glyph, label, pane == which)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.card_edit.draft = draft_now(this, cx);
                this.card_edit.pane = which;
                crate::select::close();
                cx.notify();
            }))
    };
    let content = match pane {
        Pane::Colour => colour_pane(c, &card, cx),
        Pane::About => about_pane(c),
    };
    let editor = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .pt_3()
                .child(ui::tab_list().child(pane_tab("card-pane-colour", icons::PALETTE_FILL, ce::COLOUR_PANE, Pane::Colour, cx)).child(pane_tab("card-pane-about", icons::USER_FILL, ce::ABOUT_PANE, Pane::About, cx)))
                .child(ui::button("card-surprise", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::SHUFFLE_BOLD, 14.0, t::TEXT)).child(ce::SURPRISE).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        surprise(this, window, cx);
                        cx.notify();
                    }),
                )),
        )
        .child(div().id("card-pane").flex().flex_col().flex_1().min_h(px(0.0)).gap_6().p_4().overflow_y_scroll().children(content));
    let figure = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(384.0))
        .gap_3()
        .p_4()
        .border_l_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .child(div().p_4().rounded(px(t::RADIUS_LG)).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::BG)).children(preview(c, cx)));
    Some(
        div()
            .id("card-editor")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(1024.0))
                    .max_w_full()
                    .h(px(736.0_f32.min(window_h - 32.0)))
                    .overflow_hidden()
                    .rounded(px(t::RADIUS_SURFACE))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(header)
                    .child(div().flex().flex_1().min_h(px(0.0)).child(editor).child(figure)),
            )
            .into_any_element(),
    )
}
