use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::lang::{self, msg, tr};

use crate::Client;

const UNFINISHED: bool = cfg!(debug_assertions);

fn choice() -> String {
    crate::user_store_file::read().get("language", lang::SYSTEM.into()).as_str().unwrap_or(lang::SYSTEM).to_string()
}

pub fn load() {
    lang::set(&choice(), &system(), UNFINISHED);
}

pub fn set(code: &str) {
    crate::user_store_file::set("language", code.into());
    lang::set(code, &system(), UNFINISHED);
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

// For a text a shared piece of UI was handed, such as a field's placeholder. Anything unknown stays as it is.
pub fn shown(text: gpui::SharedString) -> gpui::SharedString {
    lang::find(&text).map_or(text, Into::into)
}

// Nothing to choose until a language is finished, so people only see it then.
pub fn section(cx: &mut Context<Client>) -> Option<AnyElement> {
    let languages = lang::available(UNFINISHED);
    if languages.len() < 2 {
        return None;
    }
    let chosen = choice();
    let mut names = vec![(lang::SYSTEM, tr("System"))];
    names.extend(languages);
    let current = names.iter().find(|(code, _)| *code == chosen).unwrap_or(&names[0]).1;
    let options = names.iter().map(|&(code, name)| {
        let pick: crate::select::Pick = std::rc::Rc::new(move |_: &mut Client| set(code));
        (name.to_string(), code == chosen, pick)
    });
    let select = crate::select::select("language", current, options.collect(), cx);
    Some(crate::user_settings::group(msg("Language").english(), "").child(div().max_w(px(320.0)).child(select)).into_any_element())
}
