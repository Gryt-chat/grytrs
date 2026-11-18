//! `ImportThemeDialog`: a theme somebody sent you, read from a generator link or its JSON,
//! looked at on real components, and only then saved and put in use.

use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use gryt_core::theme::create::{create_gryt_theme, Appearance};
use gryt_core::theme::document::{theme_to_options, GrytTheme};
use gryt_core::theme::library as lib;

use crate::theme::{self as t, rgb, rgba};
use crate::{ui, Client};

pub const TITLE: &str = "Import a theme";
pub const TEXT: &str = "Paste a link from the theme generator, or the JSON it exports.";
pub const PLACEHOLDER: &str = "https://ui.gryt.chat/theme/generator?accent=\u{2026}";
pub const NAME_PLACEHOLDER: &str = "Imported theme";
pub const READ: &str = "Read it";
pub const BUILD_ONE: &str = "Build one on ui.gryt.chat";
pub const PREVIEW: &str = "Preview";
pub const SAVE: &str = "Save and use it";
pub const NO_JSON: &str = "There is no theme in that JSON.";
pub const NO_LINK: &str = "There is no theme in that link. Copy it from the generator with Copy link.";
const BUBBLES: [(&str, bool); 2] =
    [("The SFU is dropping its second rebroadcast layer on Firefox again.", false), ("Only on the 4-person calls, which is why nobody noticed.", true)];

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

/// `read`: the name rides in the link, so the field starts with it.
pub fn read(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let text = c.theme_import_input.read(cx).text().to_string();
    let got = gryt_core::theme::document::decode_gryt_theme(&text).ok_or(if text.trim().starts_with('{') { NO_JSON } else { NO_LINK });
    let name = got.as_ref().ok().map(|(theme, _)| theme.name.clone().unwrap_or_else(|| NAME_PLACEHOLDER.into()));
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

/// `saveTheme`: kept on this machine under a new id, and put in use.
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

/// The dialog's `ThemePreview`: buttons, a chip and two bubbles, in the incoming theme.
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
                .child(text)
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
                    .child(button("import-join", ui::Tone::Primary, "Join"))
                    .child(button("import-invite", ui::Tone::Secondary, "Invite"))
                    .child(button("import-cancel-demo", ui::Tone::Neutral, "Cancel"))
                    .child(button("import-leave", ui::Tone::Danger, "Leave"))
                    .child(chip),
            )
            .children(bubbles)
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Muted text, on the page it will sit on."))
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
    let typed = !c.theme_import_input.read(cx).text().trim().is_empty();
    let read_button = ui::button("import-read", ui::Tone::Primary, ui::Size::Small).child(READ);
    let read_button = if typed {
        read_button.on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
            read(this, window, cx);
            cx.notify();
        }))
    } else {
        read_button.opacity(0.5).cursor_default()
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
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(PREVIEW))
                    .child(
                        div()
                            .id("import-light")
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child("Light")
                            .child(ui::switch("import-light-switch", light))
                            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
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
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Name"))
                    .child(c.theme_import_name.clone()),
            )
    });
    let save_button = ui::button("import-save", ui::Tone::Primary, ui::Size::Small).child(SAVE);
    let save_button = if incoming.is_some() {
        save_button.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| save(this, cx)))
    } else {
        save_button.opacity(0.5).cursor_default()
    };
    let popup = div()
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(TITLE))
                .child(div().mt_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(TEXT)),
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
                            .text_color(rgb(t::ACCENT_LIGHT))
                            .underline()
                            .cursor_pointer()
                            .child(BUILD_ONE)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.open_url(lib::GENERATOR)),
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
                .child(ui::button("import-cancel", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    close();
                    cx.notify();
                })))
                .child(save_button),
        );
    Some(
        div()
            .id("theme-import-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close();
                cx.notify();
            }))
            .child(popup)
            .into_any_element(),
    )
}
