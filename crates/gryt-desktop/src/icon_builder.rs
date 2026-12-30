use gryt_core::lang::{Msg, msg, tr};
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, RenderImage};
use gryt_core::app_icon::{self as art, Owl, Spec};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, ui, Client};

struct Draft {
    editing: Option<String>,
    spec: Spec,
    shown: Option<Arc<RenderImage>>,
}

static DRAFT: Mutex<Option<Draft>> = Mutex::new(None);

const SWATCH_KEYS: [&str; 7] = ["icon-tile0", "icon-tile1", "icon-body", "icon-face", "icon-wing", "icon-eye", "icon-ink"];
const PREVIEW: f32 = 128.0;
const SWATCH: f32 = 40.0;

pub fn open(editing: Option<String>, spec: Spec) {
    *DRAFT.lock().expect("icon draft") = Some(Draft { editing, spec, shown: None });
}

fn close() {
    *DRAFT.lock().expect("icon draft") = None;
    crate::colour_picker::close();
}

fn edit(f: impl FnOnce(&mut Spec)) {
    if let Some(d) = DRAFT.lock().expect("icon draft").as_mut() {
        f(&mut d.spec);
    }
}

fn picked(_: &mut Client, key: &'static str, value: String, cx: &mut Context<Client>) {
    edit(|s| s.set_swatch(key.trim_start_matches("icon-"), &value));
    cx.notify();
}

fn live(spec: &Spec) -> Spec {
    let mut s = spec.clone();
    for key in SWATCH_KEYS {
        if let Some(v) = crate::colour_picker::live(key) {
            s.set_swatch(key.trim_start_matches("icon-"), &v);
        }
    }
    s
}

// theme::rgb would swap a stock Gryt colour for the active theme's; a swatch shows the colour as picked.
fn raw_colour(hex: &str) -> gpui::Rgba {
    gpui::rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x888888))
}

fn control(name: &'static str, readout: String, id: &'static str, value: u32, set: fn(&mut Spec, f64), cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .min_w(px(180.0))
        .flex_1()
        .child(div().flex().justify_between().child(label(name)).child(label_owned(readout)))
        .child(crate::display::slider(id, value, 0, 100, 1, move |_, v| edit(|s| set(s, v as f64 / 100.0)), cx))
        .into_any_element()
}

fn label_owned(text: String) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(text)
}

fn label(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(text)
}

fn swatch(key: &'static str, name: &'static str, value: &str, cx: &mut Context<Client>) -> AnyElement {
    let shown = crate::colour_picker::live(key).unwrap_or_else(|| value.to_string());
    let value = value.to_string();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .id(key)
                .size(px(28.0))
                .rounded_full()
                .border_1()
                .border_color(rgb(t::BORDER))
                .bg(raw_colour(&shown))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    crate::colour_picker::toggle(key, &value, picked);
                    window.refresh();
                }),
        )
        .child(label(name))
        .children(crate::colour_picker::is_open(key).then(|| crate::colour_picker::popup(&shown, cx)).flatten())
        .into_any_element()
}

fn chips<T: Copy + PartialEq + 'static>(id: &'static str, items: &[(Msg, T)], on: T, set: fn(&mut Spec, T)) -> gpui::Div {
    ui::toggle_group().children(items.iter().map(|&(name, v)| {
        ui::toggle(gpui::SharedString::from(format!("{id}-{}", name.english())), tr(name), v == on, false).on_release(move |_, window, _| {
            edit(|s| set(s, v));
            window.refresh();
        })
    }))
}

fn pattern_grid(spec: &Spec, cx: &mut Context<Client>) -> AnyElement {
    let cells = art::patterns().into_iter().map(|id| {
        let mut look = spec.clone();
        look.pattern = id.to_string();
        if look.ink_alpha < 0.2 {
            look.ink_alpha = 0.3;
        }
        let face = crate::app_icon::tile_face(crate::app_icon::picture(&look, (SWATCH * 2.0) as u32, true, cx), SWATCH);
        div()
            .id(gpui::SharedString::from(format!("icon-pattern-{id}")))
            .p_0p5()
            .rounded(px(12.0))
            .border_2()
            .border_color(gpui::transparent_black())
            .when(spec.pattern == id, |d| d.border_color(rgb(t::ACCENT_9)))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
            .tooltip(ui::tip(if id == "none" { tr("No pattern").to_string() } else { id.replace('-', " ") }))
            .child(face)
            .on_release(move |_, window, _| {
                edit(|s| s.pattern = id.to_string());
                window.refresh();
            })
    });
    crate::ui::with_bar("icon-patterns", div()
        .id("icon-patterns")
        .max_h(px(200.0))
        .overflow_y_scroll()
        .child(div().flex().flex_wrap().gap_0p5().children(cells)))
        .into_any_element()
}

pub fn panel(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (editing, spec, shown) = {
        let held = DRAFT.lock().expect("icon draft");
        let d = held.as_ref()?;
        (d.editing.clone(), d.spec.clone(), d.shown.clone())
    };
    let look = live(&spec);
    let fresh = crate::app_icon::picture(&look, (PREVIEW * 2.0) as u32, false, cx);
    if let Some(f) = &fresh {
        if let Some(d) = DRAFT.lock().expect("icon draft").as_mut() {
            d.shown = Some(f.clone());
        }
    }
    let preview = crate::app_icon::tile_face(fresh.or(shown), PREVIEW);

    let swatches = div().flex().flex_wrap().gap_3().children(
        art::SWATCHES
            .iter()
            .chain(std::iter::once(&("ink", msg("Pattern colour"))))
            .map(|(k, name)| {
                let key = SWATCH_KEYS.iter().find(|s| s.trim_start_matches("icon-") == *k).copied().unwrap_or("icon-body");
                swatch(key, tr(*name), spec.swatch(k), cx)
            })
            .collect::<Vec<_>>(),
    );
    let owl = chips("icon-owl", &Owl::ALL.map(|(o, n)| (n, o)), spec.owl, |s, o| s.owl = o);
    let pct = |v: f64| (v * 100.0).round() as u32;
    let pattern_sliders = div()
        .flex()
        .flex_wrap()
        .gap_x_5()
        .child(control(tr("Pattern strength"), format!("{}%", pct(spec.ink_alpha)), "icon-ink-alpha", pct(spec.ink_alpha), |s, v| s.ink_alpha = v, cx))
        .child(control(tr("Pattern size"), format!("{:.1}x", spec.pattern_scale), "icon-pattern-scale", pct((spec.pattern_scale - 1.0) / 11.0), |s, v| s.pattern_scale = 1.0 + v * 11.0, cx));
    let apple = (spec.corners - art::APPLE_CORNERS).abs() < 0.005;
    let corners = div()
        .flex()
        .items_end()
        .gap_4()
        .child(control(tr("Corners"), if apple { tr("Apple").into() } else { format!("{}%", pct(spec.corners)) }, "icon-corners", pct(spec.corners), |s, v| s.corners = v, cx))
        .child(chips("icon-corners-preset", &[("0%".into(), 0.0), (msg("Apple"), art::APPLE_CORNERS), ("100%".into(), 1.0)], if apple { art::APPLE_CORNERS } else { spec.corners }, |s, v| s.corners = v));
    let glass_sliders = (spec.owl == Owl::Glass).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap_x_5()
            .child(control(tr("Blur"), format!("{}%", pct(spec.frost)), "icon-frost", pct(spec.frost), |s, v| s.frost = v, cx))
            .child(control(tr("Colour fill"), format!("{}%", pct(spec.fill)), "icon-fill", pct(spec.fill), |s, v| s.fill = v, cx))
            .child(control(tr("Glass strength"), format!("{}%", pct(spec.refraction)), "icon-refraction", pct(spec.refraction), |s, v| s.refraction = v, cx))
    });

    let save = ui::button("icon-save", ui::Tone::Primary, ui::Size::Small).child(tr("Save and use")).on_release({
        let editing = editing.clone();
        move |_, window, cx| {
            let Some(spec) = DRAFT.lock().expect("icon draft").as_ref().map(|d| d.spec.clone()) else { return };
            let id = crate::app_icon::save_custom(editing.clone(), &spec);
            crate::app_icon::choose(&id, window, cx);
            close();
            window.refresh();
        }
    });
    let cancel = ui::button("icon-cancel", ui::Tone::Neutral, ui::Size::Small).child(tr("Cancel")).on_release(|_, window, _| {
        close();
        window.refresh();
    });
    let delete = editing.clone().map(|id| {
        ui::button("icon-delete", ui::Tone::Danger, ui::Size::Small).child(tr("Delete")).on_release(move |_, window, cx| {
            crate::app_icon::delete_custom(&id, window, cx);
            close();
            window.refresh();
        })
    });

    Some(
        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .rounded(px(t::radius_lg()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE))
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(if editing.is_some() { tr("Edit icon") } else { tr("New icon") }))
            .child(
                div()
                    .flex()
                    .gap_5()
                    .child(preview)
                    .child(div().flex().flex_col().gap_3().flex_1().min_w_0().child(div().flex().flex_col().gap_1().child(label(tr("Owl"))).child(owl)).child(swatches).children(glass_sliders)),
            )
            .child(corners)
            .child(div().flex().flex_col().gap_2().child(label(tr("Pattern"))).child(pattern_sliders).child(pattern_grid(&spec, cx)))
            .child(div().flex().gap_2().child(save).child(cancel).children(delete))
            .into_any_element(),
    )
}
