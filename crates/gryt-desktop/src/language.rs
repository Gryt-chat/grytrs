use gpui::{div, prelude::*, px, AnyElement, Context};
use std::sync::atomic::{AtomicBool, Ordering};

use gryt_core::lang::download::{self, Change, State};
use gryt_core::lang::{self, msg, tr};

use crate::theme::rgb;
use crate::{theme as t, Client};

const UNFINISHED: bool = cfg!(debug_assertions);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn follow(choice: &str) {
    download::follow(choice, &system(), UNFINISHED, |change| {
        CHANGED.fetch_or(change == Change::Text, Ordering::Relaxed);
        crate::wake();
    });
}

pub fn sync(cx: &mut gpui::App) {
    if CHANGED.swap(false, Ordering::Relaxed) {
        cx.refresh_windows();
    }
}

pub fn choice() -> String {
    crate::user_store_file::read().get("language", lang::SYSTEM.into()).as_str().unwrap_or(lang::SYSTEM).to_string()
}

pub fn load() {
    follow(&choice());
}

pub fn set(code: &str) {
    crate::user_store_file::set("language", code.into());
    follow(code);
}

#[cfg(target_os = "macos")]
fn system() -> Vec<String> {
    crate::locale_mac::preferred()
}

#[cfg(windows)]
fn system() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut len) = (0, 0);
    // SAFETY: the first call asks for the size, the second fills a buffer of it with names that each end in a zero.
    let names = unsafe {
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len);
        let mut names = vec![0u16; len as usize];
        let read = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(windows::core::PWSTR(names.as_mut_ptr())), &mut len);
        if read.is_ok() { names } else { Vec::new() }
    };
    names.split(|c| *c == 0).filter(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(target_os = "linux")]
fn system() -> Vec<String> {
    let first = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
    let list = std::env::var("LANGUAGE").unwrap_or_default();
    list.split(':').map(str::to_string).chain(first).filter(|l| !l.is_empty()).collect()
}

pub fn spoken() -> &'static str {
    lang::spoken(&system())
}

// The one in use goes back to English, even when the system would pick it again.
pub fn remove(code: &str) {
    if lang::code() == code || choice() == code {
        set("en");
    }
    download::remove(code);
}

// For a text a shared piece of UI was handed, such as a field's placeholder. Anything unknown stays as it is.
pub fn shown(text: gpui::SharedString) -> gpui::SharedString {
    lang::find(&text).map_or(text, Into::into)
}

// Nothing to choose until there's a language to download.
pub fn section(cx: &mut Context<Client>) -> Option<AnyElement> {
    download::look_soon(gryt_core::packs::HOUR);
    let offers = download::offers();
    if offers.is_empty() && !UNFINISHED {
        return None;
    }
    let chosen = choice();
    let mut names = vec![(lang::SYSTEM, tr("System"))];
    names.extend(lang::here(UNFINISHED));
    names.extend(offers.iter().filter(|o| o.language.code == chosen && !matches!(o.state, State::Here | State::Wanted)).map(|o| (o.language.code.as_str(), o.language.name.as_str())));
    let current = names.iter().find(|(code, _)| *code == chosen).unwrap_or(&names[0]).1;
    let options: Vec<(String, bool, crate::select::Pick)> = names.iter().map(|&(code, name)| {
        let pick: crate::select::Pick = std::rc::Rc::new(move |_: &mut Client| set(code));
        (name.to_string(), code == chosen, pick)
    }).collect();
    let add: crate::select::Pick = std::rc::Rc::new(|_: &mut Client| crate::language_add::open());
    let select = crate::select::select_or("language", current, options, (tr("Add a language\u{2026}").to_string(), crate::icons::PLUS_BOLD, add), cx);
    // For somebody who can't read the language they're looking to change.
    let globe = crate::icons::icon(crate::icons::GLOBE_FILL, 20.0, t::MUTED);
    let row = div().flex().items_center().gap_2().max_w(px(320.0)).child(globe).child(div().flex_1().min_w(px(0.0)).child(select));
    let state = match download::state(&chosen) {
        State::Getting(_) => Some(tr("Downloading\u{2026}")),
        State::Failed => Some(tr("Couldn't download it. Check your connection and try again.")),
        State::Away | State::Here | State::Wanted => None,
    };
    let state = state.map(|text| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(text));
    Some(crate::user_settings::group(msg("Language").english(), "").child(row).children(state).into_any_element())
}
