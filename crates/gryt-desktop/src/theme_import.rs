use gryt_core::lang::{Msg, msg, tr};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use crate::ui::Release;
use gryt_core::theme::create::{create_gryt_theme, Appearance};
use gryt_core::theme::document::{theme_to_options, GrytTheme};
use gryt_core::theme::library as lib;

use crate::theme::{self as t, rgb};
use crate::{ui, Client};

pub const TITLE: Msg = msg("Import a theme");
pub const TEXT: Msg = msg("Paste a link from the theme generator, or the JSON it exports.");
pub const PLACEHOLDER: &str = "https://ui.gryt.chat/theme/generator?accent=\u{2026}";
pub const NAME_PLACEHOLDER: Msg = msg("Imported theme");
pub const READ: Msg = msg("Read it");
pub const BUILD_ONE: Msg = msg("Build one on ui.gryt.chat");
pub const PREVIEW: Msg = msg("Preview");
pub const SAVE: Msg = msg("Save and use it");
pub const NO_JSON: Msg = msg("There is no theme in that JSON.");
pub const NO_LINK: Msg = msg("There is no theme in that link. Copy it from the generator with Copy link.");
const BUBBLES: [(Msg, bool); 2] =
    [(msg("The SFU is dropping its second rebroadcast layer on Firefox again."), false), (msg("Only on the 4-person calls, which is why nobody noticed."), true)];

#[derive(Default)]
struct State {
    open: bool,
    error: Option<&'static str>,
    incoming: Option<GrytTheme>,
    light: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().expect("theme import").get_or_insert_with(State::default))
}

pub fn open(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    with(|s| *s = State { open: true, light: !crate::appearance::is_dark(), ..State::default() });
    c.theme_import_input.update(cx, |f, cx| f.set_text(String::new(), window, cx));
    c.theme_import_name.update(cx, |f, cx| f.set_text(String::new(), window, cx));
}

pub fn close() {
    with(|s| *s = State::default());
}

pub fn flip() {
    with(|s| s.light = !s.light);
}

pub fn read(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let text = c.theme_import_input.read(cx).text().to_string();
    let got = gryt_core::theme::document::decode_gryt_theme(&text).ok_or(if text.trim().starts_with('{') { tr(NO_JSON) } else { tr(NO_LINK) });
    let name = got.as_ref().ok().map(|(theme, _)| theme.name.clone().unwrap_or_else(|| tr(NAME_PLACEHOLDER).into()));
    with(|s| match got {
        Ok((theme, appearance)) => {
            s.incoming = Some(theme);
            s.light = appearance == Appearance::Light;
            s.error = None;
        }
        Err(why) => {
            s.incoming = None;
            s.error = Some(why);
        }
    });
    if let Some(name) = name {
        c.theme_import_name.update(cx, |f, cx| f.set_text(name, window, cx));
    }
}

pub fn save(c: &mut Client, cx: &mut Context<Client>) {
    let Some(theme) = with(|s| s.incoming.clone()) else { return };
    let name = c.theme_import_name.read(cx).text().to_string();
    let now = crate::now_ms() as u64;
    let id = gryt_core::theme::saved::new_id(now, (now % 9973) as f64 / 9973.0);
    let mut saved = crate::theme_library::saved();
    saved.save(id, &name, &theme, now as f64);
    crate::theme_library::store(&saved);
    close();
    cx.refresh_windows();
}

fn preview(theme: &GrytTheme, light: bool) -> AnyElement {
    let vars = create_gryt_theme(&theme_to_options(theme, if light { Appearance::Light } else { Appearance::Dark }));
    t::scoped(&vars, light, || {
        let button = |id: &'static str, tone, label: &'static str| ui::button(id, tone, ui::Size::Small).child(label);
        let chip = div()
            .flex()
            .items_center()
            .px_3()
            .py_1()
            .rounded(px(t::radius_control()))
            .border_1()
            .border_color(rgb(t::DANGER_6))
            .bg(rgb(t::DANGER_3))
            .text_color(rgb(t::DANGER_11))
            .text_size(px(t::TEXT_XS))
            .font_family(t::font_body_medium())
            .font_weight(gpui::FontWeight::MEDIUM)
            .child("3");
        let bubbles = BUBBLES.iter().map(|&(text, mine)| {
            div()
                .max_w(relative_85())
                .p(px(10.0))
                .rounded(px(t::radius_md() + 10.0))
                .bg(rgb(if mine { t::ACCENT_4 } else { t::NEUTRAL_4 }))
                .text_color(rgb(t::NEUTRAL_12))
                .line_height(gpui::relative(1.5))
                .text_size(px(t::TEXT_BASE))
                .child(tr(text))
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(t::radius_lg()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::BG))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(button("import-join", ui::Tone::Primary, tr("Join")))
                    .child(button("import-invite", ui::Tone::Secondary, tr("Invite")))
                    .child(button("import-cancel-demo", ui::Tone::Neutral, tr("Cancel")))
                    .child(button("import-leave", ui::Tone::Danger, tr("Leave")))
                    .child(chip),
            )
            .children(bubbles)
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Muted text, on the page it will sit on.")))
            .into_any_element()
    })
}

fn relative_85() -> gpui::DefiniteLength {
    gpui::relative(0.85)
}

pub fn dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (open, error, incoming, light) = with(|s| (s.open, s.error, s.incoming.clone(), s.light));
    if !open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |_, _, _| close());
    let typed = !c.theme_import_input.read(cx).text().trim().is_empty();
    let read_button = ui::button("import-read", ui::Tone::Primary, ui::Size::Small).child(tr(READ));
    let read_button = if typed {
        read_button.on_release(cx.listener(|this, _, window, cx| {
            read(this, window, cx);
            cx.notify();
        }))
    } else {
        ui::off(read_button)
    };
    let found = incoming.as_ref().map(|theme| {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr(PREVIEW)))
                    .child(
                        div()
                            .id("import-light")
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(tr("Light"))
                            .child(ui::switch("import-light-switch", light))
                            .on_release(cx.listener(|_, _, _, cx| {
                                flip();
                                cx.notify();
                            })),
                    ),
            )
            .child(preview(theme, light))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Name")))
                    .child(c.theme_import_name.clone()),
            )
    });
    let save_button = ui::button("import-save", ui::Tone::Primary, ui::Size::Small).child(tr(SAVE));
    let save_button = if incoming.is_some() {
        save_button.on_release(cx.listener(|this, _, _, cx| save(this, cx)))
    } else {
        ui::off(save_button)
    };
    let popup = crate::ui::with_bar("theme-import", div()
        .id("theme-import")
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .max_h(px(720.0))
        .overflow_y_scroll()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(TITLE)))
                .child(div().mt_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(TEXT))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(c.theme_import_input.clone()))
                .child(
                    div().flex().items_center().gap_3().child(read_button).child(
                        div()
                            .id("import-build-one")
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::ACCENT_11))
                            .underline()
                            .cursor_pointer()
                            .child(tr(BUILD_ONE))
                            .on_release(|_, _, cx| cx.open_url(lib::GENERATOR)),
                    ),
                )
                .children(error.map(|why| crate::pairing::alert(crate::pairing::Severity::Error, why)))
                .children(found),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap_3()
                .child(ui::button("import-cancel", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(|_, _, _, cx| {
                    close();
                    cx.notify();
                })))
                .child(save_button),
        ));
    Some(
        crate::ui::scrim_layer("theme-import-backdrop")
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close();
                cx.notify();
            }))
            .child(popup)
            .into_any_element(),
    )
}
