use gryt_core::lang::{Msg, msg, tr};
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, WindowAppearance};
use crate::ui::Release;
use gryt_core::theme::create::{create_gryt_theme, Appearance};
use gryt_core::theme::document::{gryt_theme, theme_to_options};
use gryt_core::theme::saved::{SavedThemes, ACTIVE_KEY, THEMES_KEY};

use crate::theme::{self as t, rgb};
use crate::Client;

static SYSTEM_DARK: AtomicBool = AtomicBool::new(true);
static INSTALLED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn know_fonts(names: Vec<String>) {
    *INSTALLED.lock().expect("fonts") = names;
    refresh();
}

pub fn on_machine(family: &str) -> bool {
    if family == ".SystemUIFont" {
        return cfg!(target_os = "macos");
    }
    let fetched = crate::google_fonts::FETCHED.lock().expect("fonts").contains(&family.to_lowercase());
    !fetched && INSTALLED.lock().expect("fonts").iter().any(|n| n.eq_ignore_ascii_case(family))
}

pub fn theme_stacks() -> Vec<String> {
    let theme = shown_theme();
    ["body", "display", "mono"].iter().map(|r| gryt_core::theme::fonts::font_for(theme.fonts.as_ref(), r)).collect()
}
static DRAFT: std::sync::Mutex<Option<gryt_core::theme::document::GrytTheme>> = std::sync::Mutex::new(None);

pub fn set_draft(draft: Option<gryt_core::theme::document::GrytTheme>) {
    *DRAFT.lock().expect("theme draft") = draft;
    refresh();
}

static SERVER_THEME: std::sync::Mutex<Option<gryt_core::theme::document::GrytTheme>> = std::sync::Mutex::new(None);

pub fn set_server_theme(theme: Option<gryt_core::theme::document::GrytTheme>) {
    let mut current = SERVER_THEME.lock().expect("server theme");
    if *current == theme {
        return;
    }
    *current = theme;
    drop(current);
    refresh();
}

fn shown_theme() -> gryt_core::theme::document::GrytTheme {
    if let Some(d) = DRAFT.lock().expect("theme draft").clone() {
        return d;
    }
    let own = own_theme();
    match SERVER_THEME.lock().expect("server theme").as_ref() {
        Some(server) => gryt_core::server_theme::over(&own, server),
        None => own,
    }
}

pub fn own_theme() -> gryt_core::theme::document::GrytTheme {
    if let Some(d) = DRAFT.lock().expect("theme draft").clone() {
        return d;
    }
    if let Some(trial) = crate::theme_card::trial() {
        return trial;
    }
    let get = |k: &str| crate::local_store::get_item(k);
    let saved = SavedThemes::load(get(THEMES_KEY).as_deref(), get(ACTIVE_KEY).as_deref());
    saved.active_theme().cloned().unwrap_or_else(|| gryt_theme().clone())
}

// The picture that comes with the app's own theme when it's a painted one.
pub fn own_chat() -> Option<gryt_core::dm_theme::DmTheme> {
    if DRAFT.lock().expect("theme draft").is_some() || crate::theme_card::trial().is_some() {
        return None;
    }
    gryt_core::dm_theme_art::app_theme(&crate::local_store::get_item(ACTIVE_KEY)?).map(|a| a.chat.clone())
}

static DARK: AtomicBool = AtomicBool::new(true);
static DM_THEME: std::sync::Mutex<Option<gryt_core::dm_theme::DmTheme>> = std::sync::Mutex::new(None);
static DM_LOOK: std::sync::RwLock<Option<gryt_core::dm_theme::Look>> = std::sync::RwLock::new(None);
static DM_PICTURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// The open DM's own picture for this mode.
pub fn set_dm_picture(url: Option<String>) {
    let changed = std::mem::replace(&mut *DM_PICTURE.lock().expect("dm picture"), url.clone()) != url;
    if changed && dm_theme().is_some_and(|d| d.modes.is_some()) {
        refresh();
    }
}

// How much of the ground covers a theme's picture so the chat reads on it.
pub fn dm_veil() -> f32 {
    let modes = dm_theme().and_then(|d| d.modes);
    modes.map_or(0.0, |m| f32::from(if is_dark() { m.dark.veil } else { m.light.veil }) / 100.0)
}

pub fn dm_picture() -> Option<String> {
    DM_PICTURE.lock().expect("dm picture").clone()
}

// The open DM's theme, laid over the app theme on the next refresh; None takes it off.
pub fn set_dm_theme(theme: Option<gryt_core::dm_theme::DmTheme>) {
    let mut current = DM_THEME.lock().expect("dm theme");
    if *current == theme {
        return;
    }
    *current = theme;
    drop(current);
    refresh();
}

pub fn dm_theme() -> Option<gryt_core::dm_theme::DmTheme> {
    DM_THEME.lock().expect("dm theme").clone()
}

pub fn dm_look() -> Option<gryt_core::dm_theme::Look> {
    DM_LOOK.read().expect("dm look").clone()
}

pub static GOOGLE_FONTS: AtomicBool = AtomicBool::new(false);

pub const MODES: [(&str, Msg); 3] = [("system", msg("System")), ("light", msg("Light")), ("dark", msg("Dark"))];
pub const THEME_GROUP: (Msg, Msg) = (
    msg("Theme"),
    msg("Pick one, or open the editor and change it while you use the app. A theme is a couple of dozen hex values, so a link is the whole thing \u{2014} paste one somebody sent you, or send yours."),
);
pub const EMOJI_GROUP: (Msg, Msg) = (
    msg("Emoji style"),
    msg("Gryt draws emoji the same on every computer and phone. System uses the emoji that come with your device."),
);
pub const EMOJI_CREDIT: Msg = msg("Emoji from Microsoft Fluent Emoji (MIT). Flags from Twemoji, \u{a9} Twitter, Inc and other contributors, CC-BY 4.0.");
pub const GOOGLE_GROUP: (Msg, Msg) = (
    msg("Typefaces from Google"),
    msg("A theme can name any typeface. Turning this on lets Gryt fetch the ones that are not already on this machine from fonts.google.com, which means Google sees your address and that you are running Gryt. Off, a theme that names one of those falls back to a face you already have."),
);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn follow(system: WindowAppearance) {
    let dark = matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    if SYSTEM_DARK.swap(dark, Ordering::Relaxed) != dark {
        refresh();
    }
}

pub fn vars(light: bool) -> std::collections::BTreeMap<String, String> {
    let theme = shown_theme();
    create_gryt_theme(&theme_to_options(&theme, if light { Appearance::Light } else { Appearance::Dark }))
}

pub fn refresh() {
    let settings = crate::local_store::theme_with(SYSTEM_DARK.load(Ordering::Relaxed));
    let dark = settings.resolved_appearance() == "dark";
    let theme = shown_theme();
    let google = GOOGLE_FONTS.load(Ordering::Relaxed);
    let installed = |f: &str| on_machine(f) || (google && crate::google_fonts::FETCHED.lock().expect("fonts").contains(&f.to_lowercase()));
    use gryt_core::theme::fonts::face_for;
    t::set_faces(face_for(theme.fonts.as_ref(), "body", &installed), face_for(theme.fonts.as_ref(), "mono", &installed));
    let mut vars = create_gryt_theme(&theme_to_options(&theme, if dark { Appearance::Dark } else { Appearance::Light }));
    vars.extend(crate::addons::theme_vars());
    let mode = if dark { gryt_core::dm_theme::Mode::Dark } else { gryt_core::dm_theme::Mode::Light };
    let dm = DM_THEME.lock().expect("dm theme").clone();
    *DM_LOOK.write().expect("dm look") = dm.as_ref().map(|d| {
        let look = gryt_core::dm_theme::look(d, mode);
        // A theme made from pictures shows them whole, like Gryt's own artwork.
        if d.modes.is_some() { gryt_core::dm_theme::Look { art: dm_picture(), ..look } } else { look }
    });
    let worn = dm.map(|d| gryt_core::dm_theme::app_vars(&d, mode)).unwrap_or_default();
    let painted = worn.contains_key("--gryt-surface");
    vars.extend(worn);
    if painted {
        gryt_core::dm_theme::fit_to_ground(&mut vars, mode);
    }
    t::apply(&vars);
    DARK.store(dark, Ordering::Relaxed);
    crate::addons::theme_changed();
}

pub fn set_mode(mode: &str) {
    crate::local_store::set_item("theme.appearancePreference", mode.to_string());
    refresh();
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let mode = crate::local_store::theme().appearance_preference;
    let radios = MODES.iter().map(|&(value, label)| {
        div()
            .id(gpui::SharedString::from(format!("theme-mode-{value}")))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(t::TEXT_SM)).line_height(px(20.0))
            .cursor_pointer()
            .child(crate::ui::radio(gpui::SharedString::from(format!("theme-mode-{value}-dot")), mode == value))
            .child(tr(label))
            .on_release(cx.listener(move |_, _, _, cx| {
                set_mode(value);
                cx.refresh_windows();
            }))
    });
    let google = GOOGLE_FONTS.load(Ordering::Relaxed);
    let gryt_emoji = crate::emoji_pack::GRYT_EMOJI.load(Ordering::Relaxed);
    let emoji_radios = [(true, "Gryt"), (false, tr("System"))].map(|(on, label)| {
        div()
            .id(gpui::SharedString::from(format!("emoji-style-{label}")))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(t::TEXT_SM)).line_height(px(20.0))
            .cursor_pointer()
            .child(crate::ui::radio(gpui::SharedString::from(format!("emoji-style-{on}-dot")), gryt_emoji == on))
            .child(label)
            .on_release(cx.listener(move |_, _, _, cx| {
                crate::emoji_pack::set(on);
                cx.refresh_windows();
            }))
    });
    crate::user_settings::container()
        .child(crate::user_settings::heading(msg("Theme").english()))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Mode")))
                .child(div().flex().flex_col().gap_2().children(radios)),
        )
        .child(crate::server_theme_ui::settings(cx))
        .child(
            crate::user_settings::group(THEME_GROUP.0, tr(THEME_GROUP.1)).child(crate::theme_library::library(cx)).child(
                div()
                    .pt_2()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(
                        crate::ui::button("theme-open-editor", crate::ui::Tone::Neutral, crate::ui::Size::Small)
                            .child(crate::icons::icon(crate::icons::PENCIL_SIMPLE_REGULAR, 15.0, t::TEXT))
                            .child(tr(gryt_core::theme::editor::OPEN_EDITOR))
                            .on_release(cx.listener(|_, _, _, cx| {
                                crate::theme_editor::open();
                                cx.refresh_windows();
                            })),
                    )
                    .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(gryt_core::theme::editor::OPEN_EDITOR_TEXT))),
            ),
        )
        .child(
            crate::user_settings::group(EMOJI_GROUP.0, tr(EMOJI_GROUP.1))
                .child(div().flex().flex_col().gap_2().children(emoji_radios))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(EMOJI_CREDIT))),
        )
        .child(crate::user_settings::group(GOOGLE_GROUP.0, tr(GOOGLE_GROUP.1)).child(
            div()
                .id("theme-google-fonts")
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(t::TEXT_SM)).line_height(px(20.0))
                .cursor_pointer()
                .child(crate::ui::switch("theme-google-switch", google))
                .child(tr("Enable Google Fonts"))
                .on_release(cx.listener(move |_, _, _, cx| {
                    crate::prefs::set(&GOOGLE_FONTS, !google);
                    refresh();
                    cx.refresh_windows();
                })),
        ))
        .into_any_element()
}
