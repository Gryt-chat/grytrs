//! `ThemeSettings`, the Theme page: its Mode, and the theme in use put on the window the way
//! Gryt's `main.tsx` puts it on the document.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, WindowAppearance};
use gryt_core::theme::create::{create_gryt_theme, Appearance};
use gryt_core::theme::document::{gryt_theme, theme_to_options};
use gryt_core::theme::saved::{SavedThemes, ACTIVE_KEY, THEMES_KEY};

use crate::theme::{self as t, rgb};
use crate::Client;

static SYSTEM_DARK: AtomicBool = AtomicBool::new(true);
static DARK: AtomicBool = AtomicBool::new(true);

pub static GOOGLE_FONTS: AtomicBool = AtomicBool::new(false);

pub const MODES: [(&str, &str); 3] = [("system", "System"), ("light", "Light"), ("dark", "Dark")];
pub const THEME_GROUP: (&str, &str) = (
    "Theme",
    "Pick one, or open the editor and change it while you use the app. A theme is a couple of dozen hex values, so a link is the whole thing \u{2014} paste one somebody sent you, or send yours.",
);
pub const GOOGLE_GROUP: (&str, &str) = (
    "Typefaces from Google",
    "A theme can name any typeface. Turning this on lets Gryt fetch the ones that are not already on this machine from fonts.google.com, which means Google sees your address and that you are running Gryt. Off, a theme that names one of those falls back to a face you already have.",
);

/// `resolvedAppearance`: anything but `dark` draws light, as Gryt's class toggle does.
pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// The window's own appearance, for `system`. Checked every frame; a change re-applies.
pub fn follow(system: WindowAppearance) {
    let dark = matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    if SYSTEM_DARK.swap(dark, Ordering::Relaxed) != dark {
        refresh();
    }
}

/// The theme in use, as variables in either appearance.
pub fn vars(light: bool) -> std::collections::BTreeMap<String, String> {
    let get = |k: &str| crate::local_store::get_item(k);
    let saved = SavedThemes::load(get(THEMES_KEY).as_deref(), get(ACTIVE_KEY).as_deref());
    let theme = saved.active_theme().cloned().unwrap_or_else(|| gryt_theme().clone());
    create_gryt_theme(&theme_to_options(&theme, if light { Appearance::Light } else { Appearance::Dark }))
}

/// The stored mode and theme, turned into the colours every `rgb` call draws with.
pub fn refresh() {
    let get = |k: &str| crate::local_store::get_item(k);
    let settings = crate::local_store::theme_with(SYSTEM_DARK.load(Ordering::Relaxed));
    let dark = settings.resolved_appearance() == "dark";
    let saved = SavedThemes::load(get(THEMES_KEY).as_deref(), get(ACTIVE_KEY).as_deref());
    let theme = saved.active_theme().cloned().unwrap_or_else(|| gryt_theme().clone());
    t::apply(&create_gryt_theme(&theme_to_options(&theme, if dark { Appearance::Dark } else { Appearance::Light })));
    DARK.store(dark, Ordering::Relaxed);
}

/// `setAppearancePreference`.
pub fn set_mode(mode: &str) {
    crate::local_store::set_item("theme.appearancePreference", mode.to_string());
    refresh();
}

/// `Radio`: 20px round on surface-raised with a border, the border and a 10px dot in the
/// accent once picked.
fn radio(on: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded_full()
        .border_1()
        .border_color(rgb(if on { t::ACCENT } else { t::BORDER }))
        .bg(rgb(t::SURFACE_RAISED))
        .children(on.then(|| div().size(px(10.0)).rounded_full().bg(rgb(t::ACCENT))))
        .into_any_element()
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let mode = crate::local_store::theme().appearance_preference;
    let radios = MODES.iter().map(|&(value, label)| {
        div()
            .id(gpui::SharedString::from(format!("theme-mode-{value}")))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(t::TEXT_SM))
            .cursor_pointer()
            .child(radio(mode == value))
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                set_mode(value);
                cx.refresh_windows();
            }))
    });
    let google = GOOGLE_FONTS.load(Ordering::Relaxed);
    crate::user_settings::container()
        .child(crate::user_settings::heading("Theme"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::FONT_BODY_MEDIUM).font_weight(gpui::FontWeight::MEDIUM).child("Mode"))
                .child(div().flex().flex_col().gap_2().children(radios)),
        )
        .child(crate::user_settings::group(THEME_GROUP.0, THEME_GROUP.1).child(crate::theme_library::library(cx)))
        .child(crate::user_settings::group(GOOGLE_GROUP.0, GOOGLE_GROUP.1).child(
            div()
                .id("theme-google-fonts")
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(t::TEXT_SM))
                .cursor_pointer()
                .child(crate::ui::switch("theme-google-switch", google))
                .child("Enable Google Fonts")
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    crate::prefs::set(&GOOGLE_FONTS, !google);
                    cx.notify();
                })),
        ))
        .into_any_element()
}
