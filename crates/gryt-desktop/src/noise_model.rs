use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::lang::tr;
use gryt_core::noise_program as np;
use gryt_core::packs::Pinned;
use gryt_core::server_program as sp;
use gryt_core::trf;
use gryt_core::update_check as uc;

use crate::theme::{self as t, rgb};
use crate::ui::{self, Release};
use crate::Client;

const HOST: &str = "https://github.com/Gryt-chat/models/releases/download";
// DeepFilterNet3, as gryt-voice reads it.
const MODEL: Pinned = Pinned {
    sha256: "c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616",
    size: 7_983_136,
    at: "noise-1/c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616.tar.gz",
};
// About what the library is to download. Only its signed list has the exact size, and that comes with Install.
const PROGRAM_SIZE: usize = 4_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Missing,
    Downloading(u64),
    Failed,
    Ready,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn dir() -> Option<PathBuf> {
    crate::local_store::root().map(|r| r.join("gryt-rs").join("packs"))
}

pub fn path() -> Option<PathBuf> {
    (state() == State::Ready).then(|| dir().map(|d| d.join(MODEL.sha256))).flatten()
}

pub fn state() -> State {
    let held = || dir().is_some_and(|d| program_there(&d) && MODEL.held(&d).is_some());
    *STATE.lock().expect("noise model").get_or_insert_with(|| if held() { State::Ready } else { State::Missing })
}

fn set(now: State) {
    if STATE.lock().expect("noise model").replace(now) != Some(now) {
        crate::wake();
    }
}

fn host() -> String {
    std::env::var("GRYT_MODELS_URL").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| HOST.into())
}

// A debug build runs the one built next to it.
fn beside() -> Option<PathBuf> {
    let library = std::env::current_exe().ok()?.with_file_name(np::file_name());
    (cfg!(debug_assertions) && library.exists()).then_some(library)
}

fn program_there(dir: &Path) -> bool {
    beside().is_some() || np::there(&dir.join(np::TAG))
}

fn model_there(dir: &Path) -> bool {
    dir.join(MODEL.sha256).exists()
}

static LOADED_FOR: Mutex<Option<Instant>> = Mutex::new(None);

// Once per voice helper, and checked before each time, since anything the user runs can write to this folder.
pub fn load() {
    let helper = crate::voice::started_at();
    if helper.is_none() || std::mem::replace(&mut *LOADED_FOR.lock().expect("noise library"), helper) == helper {
        return;
    }
    std::thread::spawn(|| {
        let library = beside().map(Ok).or_else(|| Some(np::library(&dir()?.join(np::TAG))));
        match library.unwrap_or_else(|| Err(tr("there's no folder for it").into())) {
            Ok(path) => crate::voice::command(format!("denoiser {}", path.display())),
            Err(e) => broken(&e),
        }
    });
}

// Without its list it isn't installed, so Install fetches it again.
pub fn broken(why: &str) {
    eprintln!("voice    the noise library: {why}");
    if let Some(dir) = dir() {
        let _ = std::fs::remove_file(dir.join(np::TAG).join(sp::MANIFEST));
    }
    *LOADED_FOR.lock().expect("noise library") = None;
    set(State::Missing);
}

fn fetch() -> Result<(), String> {
    let dir = dir().ok_or(tr("there's nowhere to keep it"))?;
    let base = uc::download_base(&crate::updater::feed(), np::TAG);
    let program = if program_there(&dir) { None } else { Some(offered(&base)?) };
    let model = if MODEL.held(&dir).is_some() { 0 } else { MODEL.size as u64 };
    let total = (model + program.as_ref().map_or(0, |(list, _)| list.size())).max(1);
    let show = |got: u64| set(State::Downloading(got * 100 / total));
    if model > 0 {
        crate::updater::block_on(MODEL.fetch(&host(), &dir, |percent| show(model * percent / 100)))?;
    }
    program.map_or(Ok(()), |(list, sealed)| keep_program(&base, &list.parts[0], &sealed, &dir.join(np::TAG), &|n| show(model + n)))
}

fn offered(base: &str) -> Result<(sp::Manifest, Vec<u8>), String> {
    let platform = np::PLATFORM.ok_or(tr("there's none for this computer"))?;
    let r = crate::updater::block_on(gryt_core::http::get_following(&format!("{base}{}", np::manifest_asset(platform)), 64 * 1024)).map_err(|e| e.0)?;
    if r.status != 200 {
        return Err(trf!("the noise library's list answered {status}", status = r.status));
    }
    Ok((np::open(&r.body)?, r.body))
}

fn keep_program(base: &str, part: &sp::Part, sealed: &[u8], dir: &Path, reading: &(dyn Fn(u64) + Sync)) -> Result<(), String> {
    use crate::server_program::{download, write};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (library, list) = (dir.join(&part.name), dir.join(sp::MANIFEST));
    let raw = download(base, part, dir, reading)?;
    // A new file rather than new bytes in the old one, which macOS may remember the signature of.
    let _ = std::fs::remove_file(&library);
    write(&library, &raw, false)?;
    let _ = std::fs::remove_file(dir.join(format!("{}.part", part.at)));
    // Last, since this is what says the library is complete.
    write(&list, sealed, false)?;
    np::library(dir).map(drop).inspect_err(|_| drop(std::fs::remove_file(&list)))
}

const LEFT_INSTALLER: &str = "gryt_rs_noise_model";

#[derive(Debug, PartialEq)]
enum Launch {
    Fetch,
    Ask,
}

// All of it used to be in the app, so somebody who had noise suppression on gets what's missing without asking, once.
fn at_first_launch(remembered: Option<&str>, had_the_app: bool, on: bool, only_model: bool) -> Launch {
    match remembered {
        Some("fetch") => Launch::Fetch,
        None if had_the_app && on => Launch::Fetch,
        Some(seen) if seen != np::TAG && only_model && on => Launch::Fetch,
        _ => Launch::Ask,
    }
}

pub fn at_launch(c: &Client, cx: &mut Context<Client>) {
    let remembered = crate::local_store::get_item(LEFT_INSTALLER);
    let only_model = dir().is_some_and(|d| model_there(&d) && !program_there(&d));
    let next = at_first_launch(remembered.as_deref(), crate::whats_new::seen().is_some() || !c.servers.is_empty(), c.rnnoise, only_model);
    if next == Launch::Fetch && state() != State::Ready {
        crate::local_store::set_item(LEFT_INSTALLER, "fetch".into());
        install(false, cx);
    } else if !matches!(remembered.as_deref(), Some("ask" | np::TAG)) {
        crate::local_store::set_item(LEFT_INSTALLER, "ask".into());
    }
}

fn install(turn_on: bool, cx: &mut Context<Client>) {
    if matches!(state(), State::Downloading(_) | State::Ready) {
        return;
    }
    set(State::Downloading(0));
    let (tx, rx) = tokio::sync::oneshot::channel();
    // The background executor's threads have too small a stack for a download.
    std::thread::spawn(move || drop(tx.send(fetch())));
    cx.spawn(async move |this, cx| {
        let done = rx.await.unwrap_or_else(|_| Err(tr("the download stopped").into()));
        set(if done.is_ok() { State::Ready } else { State::Failed });
        if let Err(e) = done {
            return eprintln!("voice    noise suppression: {e}");
        }
        crate::local_store::set_item(LEFT_INSTALLER, np::TAG.into());
        let _ = this.update(cx, |c, cx| {
            c.rnnoise |= turn_on;
            c.apply_audio();
            cx.notify();
        });
    })
    .detach();
}

pub fn install_button(id: &'static str, cx: &mut Context<Client>) -> AnyElement {
    let has = |there: fn(&Path) -> bool| dir().is_some_and(|d| there(&d));
    let mb = (if has(model_there) { 0 } else { MODEL.size } + if has(program_there) { 0 } else { PROGRAM_SIZE }).div_ceil(1_000_000);
    let label = match state() {
        State::Downloading(percent) => trf!("Downloading\u{2026} {percent}%", percent),
        State::Failed => tr("Try again").to_string(),
        State::Missing | State::Ready => trf!("Install ({mb} MB)", mb),
    };
    ui::button(id, ui::Tone::Primary, ui::Size::Small).child(label).on_release(cx.listener(|_, _, _, cx| install(true, cx))).into_any_element()
}

pub fn setting(cx: &mut Context<Client>) -> AnyElement {
    let note = match state() {
        State::Failed => tr("Couldn't download it. Check your connection and try again."),
        _ => tr("It's a separate download. Calls work without it."),
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(ui::lift(note)))
        .child(install_button("noise-install", cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_somebody_who_had_it_on_before_gets_it_without_asking() {
        let at = |remembered, had_the_app, on| at_first_launch(remembered, had_the_app, on, false);
        assert_eq!(at(None, true, true), Launch::Fetch);
        assert_eq!(at(None, true, false), Launch::Ask, "it was off");
        assert_eq!(at(None, false, true), Launch::Ask, "a new install, where on is only the default");
        assert_eq!(at(Some("fetch"), true, true), Launch::Fetch, "the last try didn't get through");
        assert_eq!(at(Some("ask"), true, true), Launch::Ask);
    }

    #[test]
    fn somebody_with_only_the_model_gets_the_library_once() {
        assert_eq!(at_first_launch(Some("ask"), true, true, true), Launch::Fetch);
        assert_eq!(at_first_launch(Some("ask"), true, false, true), Launch::Ask, "it's off");
        assert_eq!(at_first_launch(Some(np::TAG), true, true, true), Launch::Ask, "it had the library, which broke since");
    }
}
