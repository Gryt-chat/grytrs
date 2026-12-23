use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::channel_poster as cp;
use gryt_core::role_order::PRESETS;
use gryt_core::session::Command;
use serde_json::{json, Value};

use crate::sidebar_edit::Menu;
use crate::theme::{self as t, rgb};
use crate::{Client, Shared};

static SAVES: AtomicU64 = AtomicU64::new(0);
// The colour the pattern swatches keep while the picker is dragged, so they aren't re-derived and re-drawn per move.
static SWATCH_COLOUR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn apply(this: &mut Client, f: impl FnOnce(&mut Option<Value>, &mut Option<String>)) -> Option<Command> {
    let mut st = this.shared.lock().expect("ui state");
    let st = &mut *st;
    let item = st.edit_item.as_ref()?;
    let channel_id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
    f(&mut st.edit_poster, &mut st.edit_colour);
    Some(Command::SaveChannelLook { channel_id, poster: st.edit_poster.clone(), color: st.edit_colour.clone() })
}

// A click writes at once. A drag on the colour picker writes once it has been still for 400ms, as Gryt's debounce does.
fn change(this: &mut Client, f: impl FnOnce(&mut Option<Value>, &mut Option<String>)) {
    SAVES.fetch_add(1, Ordering::Relaxed);
    if let Some(command) = apply(this, f) {
        let _ = this.commands.send(command);
    }
}

fn change_later(this: &mut Client, f: impl FnOnce(&mut Option<Value>, &mut Option<String>), cx: &mut Context<Client>) {
    let saves = SAVES.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(command) = apply(this, f) else { return };
    let commands = this.commands.clone();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
        if SAVES.load(Ordering::Relaxed) == saves {
            let _ = commands.send(command);
        }
    })
    .detach();
}

fn custom(this: &mut Client, key: &'static str, hex: String, cx: &mut Context<Client>) {
    match key {
        "look-c1" => change_later(this, |p, _| *p = Some(cp::patched(p.as_ref(), json!({ "c1": hex }))), cx),
        "look-c2" => change_later(this, |p, _| *p = Some(cp::patched(p.as_ref(), json!({ "c2": hex }))), cx),
        _ => change_later(this, |_, colour| *colour = Some(hex), cx),
    }
    cx.notify();
}

fn edit(this: &mut Client, patch: Value) {
    change(this, |p, _| *p = Some(cp::patched(p.as_ref(), patch)));
}

pub fn pick(this: &mut Client, which: Menu, value: Option<String>) {
    match which {
        Menu::Poster => match value.as_deref() {
            None | Some("none") => change(this, |p, _| *p = None),
            Some(layout) => edit(this, json!({ "layout": layout })),
        },
        Menu::Fill => change(this, |p, _| {
            if let Some(cur) = p.as_ref() {
                *p = Some(cp::with_fill(cur, value.as_deref() == Some("gradient")));
            }
        }),
        _ => {}
    }
}

fn swatches(key: &'static str, value: Option<&str>, none: bool, on_pick: fn(&mut Client, Option<String>), cx: &mut Context<Client>) -> AnyElement {
    let held = value.map(str::to_lowercase);
    let ring = |d: gpui::Stateful<gpui::Div>, on: bool| {
        d.when(on, |d| d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).size(px(30.0)).rounded_full().border_2().border_color(rgb(t::TEXT))))
    };
    let dot = move |i: usize, colour: Option<&str>, on: bool, cx: &mut Context<Client>| {
        let pick = colour.map(str::to_string);
        ring(
            div()
                .id((key, i as u64))
                .relative()
                .flex_none()
                .size(px(22.0))
                .rounded_full()
                .cursor_pointer()
                .map(|d| match colour.and_then(crate::member_card::css_colour) {
                    Some(c) => d.bg(c),
                    None => d.border_1().border_dashed().border_color(rgb(t::NEUTRAL_8)),
                })
                .on_release(cx.listener(move |this, _, _, cx| {
                    on_pick(this, pick.clone());
                    cx.notify();
                })),
            on,
        )
        .into_any_element()
    };
    let mut row: Vec<AnyElement> = Vec::new();
    if none {
        row.push(dot(0, None, held.is_none(), cx));
    }
    for (i, (_, c)) in PRESETS.iter().enumerate() {
        row.push(dot(i + 1, Some(c), held.as_deref() == Some(c), cx));
    }
    let shown = value.unwrap_or("#888888").to_string();
    let live = crate::colour_picker::live(key).unwrap_or_else(|| shown.clone());
    let any = div()
        .flex_none()
        .child(
            div()
                .id((key, 99u64))
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.0))
                .cursor_pointer()
                .tooltip(crate::ui::tip("Any other colour"))
                .child(div().w(px(18.0)).h(px(14.0)).border_1().border_color(gpui::rgb(0x777777)).bg(crate::member_card::css_colour(&live).unwrap_or_else(|| gpui::rgb(0x888888))))
                .on_mouse_down(MouseButton::Left, {
                    let shown = shown.clone();
                    move |_, window, cx| {
                        cx.stop_propagation();
                        crate::colour_picker::toggle(key, &shown, custom);
                        window.refresh();
                    }
                }),
        )
        .children(crate::colour_picker::is_open(key).then(|| crate::colour_picker::popup(&shown, cx)).flatten());
    row.push(any.into_any_element());
    div().flex().flex_wrap().items_center().gap_2().children(row).into_any_element()
}

fn field(label: &str, control: AnyElement) -> AnyElement {
    div().flex().flex_col().gap_2().child(crate::create_channel::field_label(label, false)).child(control).into_any_element()
}

fn pattern_swatch(i: usize, c1: &str, pattern: Option<&'static str>, picked: bool, w: f32, cx: &mut Context<Client>) -> AnyElement {
    let border = if picked { 2.0 } else { 1.0 };
    let (c1, client) = (c1.to_string(), cx.entity().downgrade());
    crate::lazy::lazy(gpui::size(px(w), px(44.0)), move |_, _| {
        crate::poster::swatch(&c1, pattern, w, 44.0)
            .id(("look-pattern", i as u64))
            .cursor_pointer()
            .text_size(px(t::TEXT_XS))
            .when(pattern.is_none(), |d| d.child(div().relative().child("None")))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(t::radius_md()))
                    .border(px(border))
                    .border_color(rgb(if picked { t::ACCENT_9 } else { t::NEUTRAL_6 })),
            )
            .on_release(move |_, _, cx| {
                let _ = client.update(cx, |this, cx| {
                    edit(this, json!({ "pattern": pattern }));
                    cx.notify();
                });
            })
            .into_any_element()
    })
    .into_any_element()
}

// `ChannelLookField`: the poster on top, its controls in a 14rem column, the patterns beside them.
pub fn page(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let poster = view.edit_poster.clone();
    let parsed = cp::parse(poster.as_ref());
    let layout = poster.as_ref().and_then(|p| p.get("layout")).and_then(Value::as_str).unwrap_or("none").to_string();
    let gradient = poster.as_ref().and_then(|p| p.get("fill")).and_then(Value::as_str) == Some("gradient");
    let quiet = layout == "quiet";
    let c1 = poster.as_ref().and_then(|p| p.get("c1")).and_then(Value::as_str).unwrap_or(cp::default_c1()).to_string();
    let c2 = poster.as_ref().and_then(|p| p.get("c2")).and_then(Value::as_str).map(str::to_string);
    let pattern = poster.as_ref().and_then(|p| p.get("pattern")).and_then(Value::as_str).map(str::to_string);

    let ww = view.window_width() as f32;
    let wide = ww >= 640.0;
    let inner = 960f32.min(ww - 48.0) - 26.0 - if wide { 292.0 } else { 16.0 };
    let two = inner >= 576.0;
    let right = if two { inner - 248.0 } else { inner } - 4.0;
    let cols = if wide { 5.0 } else { 3.0 };
    let sw = ((right - (cols - 1.0) * 8.0) / cols).floor();
    let swatch_colour = {
        let mut held = SWATCH_COLOUR.lock().expect("swatch colour");
        if crate::colour_picker::dragging() { held.get_or_insert_with(|| c1.clone()).clone() } else { *held = None; c1.clone() }
    };

    let mut out = div().flex().flex_col().gap_4();
    if let Some(p) = parsed {
        let id = view.edit_item.as_ref().and_then(|i| i.channel_id.clone()).unwrap_or_default();
        let row = view.channels.iter().find(|c| c.id == id).cloned();
        if let Some(mut row) = row {
            row.poster = Some(p);
            out = out.children(crate::poster::preview(view, &row, cx));
        }
    }

    let chosen = |list: &[(&str, &str)], v: &str| list.iter().find(|(_, w)| *w == v).map_or(String::new(), |(l, _)| (*l).to_string());
    let options = |list: &[(&str, &str)]| list.iter().map(|(l, v)| ((*l).to_string(), Some((*v).to_string()))).collect::<Vec<_>>();
    let column: gpui::Length = if two { px(224.0).into() } else { gpui::relative(1.0).into() };
    let mut controls = div().flex().flex_col().gap_4().w(column).flex_none().child(field(
        "Poster",
        crate::create_channel::menu_large(
            "look-poster",
            chosen(&cp::LAYOUTS, &layout),
            options(&cp::LAYOUTS),
            view.edit_menu == Some(Menu::Poster),
            std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Poster, open)),
            std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Poster, value)),
            cx,
        ),
    ));
    if poster.is_some() {
        if !quiet {
            controls = controls.child(field(
                "Fill",
                crate::create_channel::menu_large(
                    "look-fill",
                    chosen(&cp::FILLS, if gradient { "gradient" } else { "solid" }),
                    options(&cp::FILLS),
                    view.edit_menu == Some(Menu::Fill),
                    std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Fill, open)),
                    std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Fill, value)),
                    cx,
                ),
            ));
        }
        controls = controls.child(field(
            if gradient { "First colour" } else { "Colour" },
            swatches("look-c1", Some(&c1), false, |this, c| if let Some(c) = c { edit(this, json!({ "c1": c })) }, cx),
        ));
        if gradient && !quiet {
            controls = controls.child(field(
                "Second colour",
                swatches("look-c2", c2.as_deref(), false, |this, c| if let Some(c) = c { edit(this, json!({ "c2": c })) }, cx),
            ));
        }
    }
    controls = controls.child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(crate::create_channel::field_label("Channel colour", false))
            .child(swatches("look-colour", view.edit_colour.as_deref(), true, |this, c| change(this, |_, colour| *colour = c), cx))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(cp::COLOUR_NOTE)),
    );

    let patterns = (poster.is_some() && !quiet).then(|| {
        let grid = |cells: Vec<AnyElement>| div().flex().flex_wrap().gap_2().children(cells);
        let mut n = 0;
        let mut list = div()
            .id("look-patterns")
            .flex()
            .flex_col()
            .gap_3()
            .max_h(px(416.0))
            .overflow_y_scroll()
            .pr_1()
            .child(grid(vec![pattern_swatch(n, &swatch_colour, None, pattern.is_none(), sw, cx)]));
        for (group, ids) in cp::swatch_patterns() {
            let cells = ids
                .into_iter()
                .map(|id| {
                    n += 1;
                    pattern_swatch(n, &swatch_colour, Some(id), pattern.as_deref() == Some(id), sw, cx)
                })
                .collect();
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::NEUTRAL_11)).child(group))
                    .child(grid(cells)),
            );
        }
        field("Pattern", crate::ui::with_bar("look-patterns", list).into_any_element())
    });

    out.child(
        div()
            .flex()
            .map(|d| if two { d.flex_row().gap_6() } else { d.flex_col().gap_6() })
            .child(controls)
            .children(patterns.map(|p| div().flex_1().min_w(px(0.0)).child(p))),
    )
    .into_any_element()
}
