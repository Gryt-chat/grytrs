use gryt_core::trn;
use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, MouseButton, RenderImage, div, img, prelude::*, px};
use crate::ui::Release;

use gryt_core::stream_quality::ShareChoice;

use crate::capture_sources::{self, Source};
use crate::theme::rgb;
use crate::{Client, icons, theme as t, ui};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Windows,
    Screens,
}

#[derive(Clone)]
struct Pick {
    source: Source,
    preset: ShareChoice,
    sound: bool,
}

#[derive(Clone)]
struct Picker {
    tab: Tab,
    sources: Vec<(Source, Option<Arc<RenderImage>>)>,
    picks: Vec<Pick>,
    access: bool,
    adding: bool,
}

#[derive(Clone)]
struct Share {
    track: u8,
    source: Source,
    name: String,
    preset: ShareChoice,
    sound: bool,
}

struct Audio {
    open: bool,
    extra: Vec<Source>,
    windows: Vec<Source>,
}

static AUDIO: Mutex<Audio> = Mutex::new(Audio { open: false, extra: Vec::new(), windows: Vec::new() });

static PICKER: Mutex<Option<Picker>> = Mutex::new(None);
static LAST_SHOWN: Mutex<Option<Picker>> = Mutex::new(None);
static MENU: Mutex<bool> = Mutex::new(false);
static SHARING: Mutex<Vec<Share>> = Mutex::new(Vec::new());
const HEIGHT_IDS: [&str; 8] = ["share-height-1", "share-height-2", "share-height-3", "share-height-4", "share-height-5", "share-height-6", "share-height-7", "share-height-8"];
const FPS_IDS: [&str; 8] = ["share-fps-1", "share-fps-2", "share-fps-3", "share-fps-4", "share-fps-5", "share-fps-6", "share-fps-7", "share-fps-8"];
const SLIDERS_H: f32 = 40.0;
const MENU_HEIGHT_IDS: [&str; 8] = ["share-row-height-1", "share-row-height-2", "share-row-height-3", "share-row-height-4", "share-row-height-5", "share-row-height-6", "share-row-height-7", "share-row-height-8"];
const MENU_FPS_IDS: [&str; 8] = ["share-row-fps-1", "share-row-fps-2", "share-row-fps-3", "share-row-fps-4", "share-row-fps-5", "share-row-fps-6", "share-row-fps-7", "share-row-fps-8"];

static WATCHED: Mutex<Option<std::collections::HashSet<(String, u8)>>> = Mutex::new(None);
// Linux has no capture of what the shared screen plays, as Gryt's Linux app has none.
const NO_SOUND: bool = cfg!(target_os = "linux");

pub fn watched() -> Vec<(String, u8)> {
    WATCHED.lock().unwrap().as_ref().map(|w| w.iter().cloned().collect()).unwrap_or_default()
}

pub fn is_watched(user: &str, track: u8) -> bool {
    WATCHED.lock().unwrap().as_ref().is_some_and(|w| w.contains(&(user.to_string(), track)))
}

pub fn set_watched(user: &str, track: u8, on: bool) {
    let mut w = WATCHED.lock().unwrap();
    let w = w.get_or_insert_with(Default::default);
    if on {
        w.insert((user.to_string(), track));
    } else {
        w.remove(&(user.to_string(), track));
    }
    crate::video_receive::watch(user, track, on);
    crate::shared_browser::watch_changed(user, on);
}

pub fn unwatch_all() {
    for (user, track) in watched() {
        set_watched(&user, track, false);
    }
}

pub fn own_sound(track: u8) -> bool {
    shares().iter().any(|s| s.track == track && s.sound)
}

fn shares() -> Vec<Share> {
    SHARING.lock().unwrap().clone()
}

static DRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn dry() -> bool {
    DRY.load(std::sync::atomic::Ordering::Relaxed)
}

static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn still_open(opened: u64) -> bool {
    OPENED.load(std::sync::atomic::Ordering::Relaxed) == opened && PICKER.lock().unwrap().is_some()
}

pub fn open_picker(adding: bool) {
    #[cfg(target_os = "linux")]
    capture_sources::forget_pick();
    *PICKER.lock().unwrap() = Some(Picker { tab: Tab::Windows, sources: Vec::new(), picks: Vec::new(), access: screen_access(), adding });
    let opened = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    std::thread::Builder::new()
        .name("share-sources".into())
        .spawn(move || {
            while still_open(opened) {
                let sources = capture_sources::list();
                match PICKER.lock().unwrap().as_mut() {
                    Some(p) if OPENED.load(std::sync::atomic::Ordering::Relaxed) == opened => {
                        // An empty answer is a failed read; taking it would drop what's picked.
                        if !sources.is_empty() {
                            refresh(p, &sources);
                        }
                    }
                    _ => return,
                }
                crate::wake();
                std::thread::sleep(RELIST);
            }
        })
        .ok();
    std::thread::Builder::new()
        .name("share-pictures".into())
        .spawn(move || {
            let Some(thumbs) = capture_sources::Thumbnailer::new() else { return };
            let mut taken: Vec<(Source, Instant)> = Vec::new();
            while still_open(opened) {
                let sources: Vec<Source> = PICKER.lock().unwrap().iter().flat_map(|p| p.sources.iter().map(|(s, _)| s.clone())).collect();
                taken.retain(|(t, _)| sources.iter().any(|s| s.same(t)));
                let Some(source) = next_picture(&sources, &taken, Instant::now()) else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let picture = thumbs.of(&source, 320).and_then(|(w, h, bgra)| {
                    let frame = image::RgbaImage::from_raw(w, h, bgra)?;
                    Some(Arc::new(RenderImage::new(vec![image::Frame::new(frame)])))
                });
                if let Some(slot) = PICKER.lock().unwrap().as_mut().and_then(|p| p.sources.iter_mut().find(|(s, _)| s.same(&source))) {
                    slot.1 = picture.or(slot.1.take());
                }
                taken.retain(|(t, _)| !t.same(&source));
                taken.push((source, Instant::now()));
                crate::wake();
            }
        })
        .ok();
}

const RELIST: Duration = Duration::from_millis(500);
const NEW_PICTURE_AFTER: Duration = Duration::from_secs(3);

// A window that has no picture yet goes first, then the one whose picture is oldest.
fn next_picture(sources: &[Source], taken: &[(Source, Instant)], now: Instant) -> Option<Source> {
    let at = |s: &Source| taken.iter().find(|(t, _)| t.same(s)).map(|(_, at)| *at);
    let next = sources.iter().min_by_key(|s| at(s))?;
    at(next).is_none_or(|t| now.duration_since(t) >= NEW_PICTURE_AFTER).then(|| next.clone())
}

fn refresh(p: &mut Picker, sources: &[Source]) {
    let old = std::mem::take(&mut p.sources);
    p.sources = sources.iter().map(|s| (s.clone(), old.iter().find(|(o, _)| o.same(s)).and_then(|(_, i)| i.clone()))).collect();
    // New ones go last, so nothing moves under the pointer.
    p.sources.sort_by_key(|(s, _)| old.iter().position(|(o, _)| o.same(s)).unwrap_or(usize::MAX));
    let now = &p.sources;
    p.picks.retain_mut(|pick| match now.iter().find(|(s, _)| s.same(&pick.source)) {
        Some((s, _)) => {
            pick.source = s.clone();
            true
        }
        None => false,
    });
}

fn toggle(p: &mut Picker, source: &Source) {
    if let Some(at) = p.picks.iter().position(|x| x.source == *source) {
        p.picks.remove(at);
        return;
    }
    let sound = !crate::video_send::is_own(source) && !NO_SOUND;
    p.picks.push(Pick { source: source.clone(), preset: remembered(source), sound });
}

pub fn debug(c: &mut Client, line: &str) {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("started") => {
            let mut num = || words.next().and_then(|n| n.parse::<u32>().ok());
            if let (Some(track), Some(n), Some(height), Some(fps)) = (num(), num(), num(), num())
                && let Some(source) = crate::capture_sources::list().into_iter().nth(n as usize)
            {
                let (track, name) = (track as u8, source.label(n as usize));
                let mut all = SHARING.lock().unwrap();
                all.retain(|s| s.track != track);
                all.push(Share { track, source, name, preset: ShareChoice { height, fps }, sound: false });
                drop(all);
                announce(c);
            }
        }
        Some("open") => open_picker(false),
        Some("add") => open_picker(true),
        #[cfg(target_os = "macos")]
        Some("fake") => {
            DRY.store(true, std::sync::atomic::Ordering::Relaxed);
            OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let sources = vec![
                (Source::Monitor { id: 1, width: 3024, height: 1964 }, None),
                (Source::Window { id: 2, title: "Fake window".into(), width: 1200, height: 800 }, None),
            ];
            *PICKER.lock().unwrap() = Some(Picker { tab: Tab::Windows, sources, picks: Vec::new(), access: true, adding: false });
        }
        Some("custom") => {
            let mut num = || words.next().and_then(|n| n.parse::<u32>().ok());
            if let (Some(n), Some(height), Some(fps)) = (num(), num(), num())
                && let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(n.wrapping_sub(1) as usize))
            {
                pick.preset = within(&pick.source, ShareChoice { height, fps });
                println!("share    pick {n}: {} ({})", pick.preset.key(), pick.preset.name());
            }
        }
        Some("sound") => {
            let row = words.next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| shares().get(n.wrapping_sub(1)).map(|s| s.track));
            if let Some(track) = row {
                set_sound(track, words.next() == Some("on"));
            }
        }
        Some("quality") => {
            let row = words.next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| shares().get(n.wrapping_sub(1)).map(|s| s.track));
            let wanted = words.next().unwrap_or_default();
            if let (Some(track), Some(preset)) = (row, ShareChoice::parse(wanted)) {
                set_quality(track, preset);
            }
        }
        Some("remove") => {
            if let Some(track) = words.next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| shares().get(n.wrapping_sub(1)).map(|s| s.track)) {
                stop_one(c, track);
            }
        }
        Some("audio") => match words.next() {
            Some("open") => open_audio(),
            Some("whole") => tick(None),
            Some("app") => {
                let window = words.next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| AUDIO.lock().unwrap().windows.get(n).cloned());
                if let Some(window) = window {
                    tick(Some(&window));
                }
            }
            _ => close_audio(),
        },
        Some("cancel") => close_picker(),
        Some("menu") => {
            let mut open = MENU.lock().unwrap();
            *open = !*open;
        }
        Some("tab") => {
            if let Some(p) = PICKER.lock().unwrap().as_mut() {
                p.tab = if words.next() == Some("screens") { Tab::Screens } else { Tab::Windows };
            }
        }
        Some("pick") => {
            let rest = words.collect::<Vec<_>>().join(" ");
            if let Some(p) = PICKER.lock().unwrap().as_mut() {
                let tab = p.tab;
                let out = shares();
                let mut shown = p
                    .sources
                    .iter()
                    .map(|(s, _)| s)
                    .filter(|s| matches!((tab, s), (Tab::Windows, Source::Window { .. }) | (Tab::Screens, Source::Monitor { .. })))
                    .filter(|s| !p.adding || !out.iter().any(|x| x.source == **s));
                let found = match rest.parse::<usize>() {
                    Ok(n) => shown.nth(n),
                    Err(_) if rest.is_empty() => shown.next(),
                    Err(_) => shown.find(|s| matches!(s, Source::Window { title, .. } if title.contains(rest.as_str()))),
                }
                .cloned();
                if let Some(source) = &found {
                    toggle(p, source);
                }
                println!("share    {} sources, {} picked", p.sources.len(), p.picks.len());
            }
        }
        Some("go") => {
            let fixed: Vec<Option<u32>> = (0..3).map(|_| words.next().and_then(|w| w.parse().ok())).collect();
            let picks = PICKER.lock().unwrap().as_ref().map(|p| p.picks.clone()).unwrap_or_default();
            let starts = picks
                .into_iter()
                .map(|pick| {
                    let name = match &pick.source {
                        Source::Monitor { .. } => tr("Screen 1").to_string(),
                        Source::Window { title, .. } => title.clone(),
                    };
                    let mut start = Start::of(pick, name);
                    start.fps = fixed[0].unwrap_or(start.fps);
                    start.height = fixed[1].unwrap_or(start.height);
                    start.kbps = fixed[2].unwrap_or(start.kbps);
                    start
                })
                .collect::<Vec<_>>();
            if !starts.is_empty() {
                close_picker();
                go(c, starts);
            }
        }
        Some("stop") => stop(c),
        Some("noaccess") => {
            if let Some(p) = PICKER.lock().unwrap().as_mut() {
                p.access = false;
            }
        }
        Some(w @ ("watch" | "unwatch")) => {
            if let Some(user) = words.next() {
                let track = words.next().and_then(|t| t.parse().ok()).unwrap_or(1);
                set_watched(user, track, w == "watch");
            }
        }
        _ => {}
    }
}

pub fn close_picker() {
    *PICKER.lock().unwrap() = None;
}

struct Start {
    source: Source,
    name: String,
    preset: ShareChoice,
    sound: bool,
    fps: u32,
    height: u32,
    kbps: u32,
}

impl Start {
    fn of(pick: Pick, name: String) -> Start {
        let kbps = crate::screen_share_settings::kbps(pick.preset);
        Start { source: pick.source, name, preset: pick.preset, sound: pick.sound, fps: pick.preset.fps, height: pick.preset.cap(), kbps }
    }
}

fn go(c: &mut Client, starts: Vec<Start>) {
    for s in starts {
        remember(&s.source, s.preset);
        let mut out = SHARING.lock().unwrap();
        let track = (1..64).find(|t| !out.iter().any(|x| x.track == *t)).unwrap_or(63);
        start_track(track, &s.source, s.fps, s.height, s.kbps);
        out.push(Share { track, source: s.source, name: s.name, preset: s.preset, sound: s.sound });
    }
    sync_sound();
    announce(c);
}

const MAX_SOUNDS: usize = 8;
const OWN_SOUND_TIP: Msg = msg("Gryt can't share its own sound. Everyone would hear the call played back to them.");

static LAST_SOUND: Mutex<Option<String>> = Mutex::new(None);

fn sound_plan(own: u32, screen: Option<u8>, heard: &[(u8, u32)]) -> (String, Option<u8>, Vec<(u32, u8)>) {
    if let Some(track) = screen {
        return (format!("share exclude {own}"), Some(track), Vec::new());
    }
    let mut routes: Vec<(u32, u8)> = Vec::new();
    for &(track, pid) in heard {
        if pid != own && routes.len() < MAX_SOUNDS && !routes.iter().any(|(p, _)| *p == pid) {
            routes.push((pid, track));
        }
    }
    if routes.is_empty() {
        return ("share off".into(), None, routes);
    }
    let line = format!("share include {}", routes.iter().map(|(p, _)| p.to_string()).collect::<Vec<_>>().join(" "));
    (line, routes.first().map(|(_, t)| *t), routes)
}

fn sync_sound() {
    let out = shares();
    let mut audio = AUDIO.lock().unwrap();
    let screen_track = screen(&out).map(|s| s.track);
    if screen_track.is_none() {
        audio.extra.clear();
    }
    let whole = screen(&out).filter(|s| s.sound).map(|s| s.track);
    let heard: Vec<(u8, u32)> = out
        .iter()
        .filter(|s| s.sound && matches!(s.source, Source::Window { .. }))
        .map(|s| (s.track, &s.source))
        .chain(screen_track.into_iter().flat_map(|t| audio.extra.iter().map(move |w| (t, w))))
        .filter_map(|(t, w)| Some((t, crate::video_send::pid_of(w)?)))
        .collect();
    drop(audio);
    let (line, untagged, routes) = sound_plan(std::process::id(), whole, &heard);
    let asked = if untagged.is_some() { routes.len().max(1) } else { 0 };
    if !dry() {
        crate::video_send::sound_tracks(untagged, routes);
    }
    let mut last = LAST_SOUND.lock().unwrap();
    if last.as_deref() == Some(line.as_str()) {
        return;
    }
    println!("share    {line}");
    *last = Some(line.clone());
    if !dry() {
        crate::voice::SHARE_ASKED.store(asked, std::sync::atomic::Ordering::Relaxed);
        crate::voice::command(line);
    }
}

fn start_track(track: u8, source: &Source, fps: u32, height: u32, kbps: u32) {
    let max = crate::screen_share_settings::video_max();
    let (height, fps, kbps) = max.map_or((height, fps, kbps), |m| (height.min(m.max_height), fps.min(m.max_fps), kbps.min(m.kbps())));
    println!("share    track {track}: {fps} fps, height {}, {kbps} kbps", if height == u32::MAX { "native".into() } else { height.to_string() });
    if !dry() {
        crate::video_send::start_on(track, source, fps, height, kbps);
    }
}

fn set_quality(track: u8, preset: ShareChoice) {
    let Some(share) = SHARING.lock().unwrap().iter_mut().find(|s| s.track == track).map(|s| {
        s.preset = within(&s.source, preset);
        s.clone()
    }) else {
        return;
    };
    let preset = share.preset;
    remember(&share.source, preset);
    let start = Start::of(Pick { source: share.source.clone(), preset, sound: false }, share.name);
    start_track(track, &share.source, start.fps, start.height, start.kbps);
}

fn set_sound(track: u8, on: bool) {
    if let Some(share) = SHARING.lock().unwrap().iter_mut().find(|s| s.track == track) {
        share.sound = on;
    }
    sync_sound();
}

fn announce(c: &mut Client) {
    let shares = screen_shares();
    let _ = c.call_server().1.send(gryt_core::session::Command::ScreenState { shares });
}

fn screen_shares() -> Vec<(String, String)> {
    shares().into_iter().map(|s| (format!("gryt-video:{}", s.track), s.name)).collect()
}

pub fn screen_state() -> Option<gryt_core::session::Command> {
    let shares = screen_shares();
    (!shares.is_empty()).then_some(gryt_core::session::Command::ScreenState { shares })
}

fn stop_one(c: &mut Client, track: u8) {
    if shares().len() <= 1 {
        return stop(c);
    }
    crate::video_send::stop_track(track);
    SHARING.lock().unwrap().retain(|s| s.track != track);
    sync_sound();
    announce(c);
}

pub fn stop(c: &mut Client) {
    *LAST_SOUND.lock().unwrap() = None;
    *AUDIO.lock().unwrap() = Audio { open: false, extra: Vec::new(), windows: Vec::new() };
    if !std::mem::take(&mut *SHARING.lock().unwrap()).is_empty() {
        crate::video_send::stop();
        let _ = c.call_server().1.send(gryt_core::session::Command::ScreenState { shares: Vec::new() });
    }
    *MENU.lock().unwrap() = false;
}

pub fn button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let out = shares().len();
    let live = out > 0;
    if !allowed && !live {
        return None;
    }
    let click = cx.listener(move |this, _, _, cx| {
        if live {
            let mut open = MENU.lock().unwrap();
            *open = !*open;
        } else if !this.has_no_video() {
            open_picker(false);
        }
        cx.notify();
    });
    let state = if live { gryt_core::call_controls::State::Live } else { gryt_core::call_controls::State::Idle };
    let button = crate::voice_view::bar_button_pub("call-share", icons::MONITOR_ARROW_UP_FILL, state, click);
    let menu = (live && *MENU.lock().unwrap()).then(|| gpui::deferred(live_menu(cx)).with_priority(1));
    let count = count_badge(out, 18.0, 11.0);
    Some(div().relative().child(button).children(count).children(menu).into_any_element())
}

fn custom_row(i: usize, track: u8, source: &Source, current: ShareChoice, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::stream_quality as sq;
    let (max_height, max_fps) = limits(source);
    let pick = move |choice: ShareChoice| -> crate::select::Pick { std::rc::Rc::new(move |_: &mut Client| set_quality(track, choice)) };
    let size = |h: u32| if h == 0 { tr("Native").to_string() } else { format!("{h}p") };
    let heights = sq::share_heights(max_height, current.height)
        .into_iter()
        .map(|h| (size(h), h == current.height, pick(ShareChoice { height: h, ..current })))
        .collect();
    let rates = sq::share_rates(max_fps, current.fps)
        .into_iter()
        .map(|f| (format!("{f} fps"), f == current.fps, pick(ShareChoice { fps: f, ..current })))
        .collect();
    let at = i.min(MENU_HEIGHT_IDS.len() - 1);
    div()
        .flex()
        .items_center()
        .gap_2()
        .pl(px(40.0))
        .pr_2p5()
        .pb_1p5()
        .child(div().flex_none().w(px(104.0)).child(crate::select::select_small(MENU_HEIGHT_IDS[at], size(current.height), heights, cx)))
        .child(div().flex_none().w(px(100.0)).child(crate::select::select_small(MENU_FPS_IDS[at], format!("{} fps", current.fps), rates, cx)))
        .into_any_element()
}

fn strained() -> bool {
    shares().iter().any(|s| crate::share_health::strain(s.track).is_some())
}

fn count_badge(out: usize, size: f32, text: f32) -> Option<gpui::Div> {
    let warn = strained();
    (out > 1 || warn).then(|| {
        div()
            .absolute()
            .top(px(-4.0))
            .right(px(-4.0))
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(if warn { t::WARNING_9 } else { t::SUCCESS_9 }))
            .text_color(rgb(if warn { t::WARNING_1 } else { t::SUCCESS_1 }))
            .text_size(px(text))
            .font_weight(gpui::FontWeight::EXTRA_BOLD)
            .child(if out > 1 { out.to_string() } else { "!".to_string() })
    })
}

fn strain_text(s: &crate::share_health::Strain) -> String {
    use gryt_core::stream_quality::bitrate_label;
    let why = if s.loss > 0 { tr("Some of the video isn't reaching viewers.") } else { tr("Your upload can't keep up.") };
    let (rate, chosen) = (bitrate_label(s.kbps as f32), bitrate_label(s.chosen as f32));
    let sending = match s.lowered {
        Some(height) => trf!("Sending {rate} of {chosen} at {height}p for now.", rate, chosen, height),
        None => trf!("Sending {rate} of {chosen}.", rate, chosen),
    };
    format!("{why} {sending}")
}

fn lighter(current: ShareChoice) -> Option<ShareChoice> {
    let p = &gryt_core::stream_quality::SCREEN_PRESETS[2];
    let less = ShareChoice::of(p.quality, p.fps);
    (current.height == 0 || current.height > less.height || current.fps > less.fps).then_some(less)
}

fn strain_row(i: usize, track: u8, current: ShareChoice, cx: &mut Context<Client>) -> Option<AnyElement> {
    let strain = crate::share_health::strain(track)?;
    let action = lighter(current).map(|less| {
        div()
            .id(("share-lighter", i))
            .flex_none()
            .px_2()
            .py_0p5()
            .rounded(px(8.0))
            .cursor_pointer()
            .text_color(rgb(t::ACCENT_11))
            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
            .child(trf!("Use {height}p at {fps} fps", height = less.height, fps = less.fps))
            .on_release(cx.listener(move |_, _, _, cx| {
                set_quality(track, less);
                cx.notify();
            }))
    });
    Some(
        div()
            .flex()
            .items_center()
            .gap_2()
            .mx_2p5()
            .mb_1p5()
            .px_2()
            .py_1()
            .rounded(px(8.0))
            .bg(rgb(t::WARNING_3))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::WARNING_11))
            .child(icons::icon(icons::WARNING_FILL, 12.0, t::WARNING))
            .child(div().flex_1().min_w(px(0.0)).child(strain_text(&strain)))
            .children(action)
            .child(crate::probe::probe(format!("share-strain-{}", i + 1)))
            .into_any_element(),
    )
}

pub fn rail_button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let out = shares().len();
    let live = out > 0;
    if !allowed && !live {
        return None;
    }
    let count = count_badge(out, 16.0, 10.0);
    let button = crate::call_capsule::media_button("rail-share", icons::MONITOR_ARROW_UP_FILL, live)
        .aria_label(if live { tr("Stop sharing") } else { tr("Share your screen") })
        .children(count)
        .on_release(cx.listener(move |this, _, _, cx| {
            if live {
                stop(this);
            } else if !this.has_no_video() {
                this.back_to_call();
                open_picker(false);
            }
            cx.notify();
        }));
    Some(button.into_any_element())
}

fn live_menu(cx: &mut Context<Client>) -> AnyElement {
    let rows: Vec<AnyElement> = shares().into_iter().enumerate().map(|(i, share)| {
        let track = share.track;
        let on = share.sound;
        let own = crate::video_send::is_own(&share.source);
        let custom = custom_row(i, track, &share.source, share.preset, cx);
        let warning = strain_row(i, track, share.preset, cx);
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(px(10.0))
            .text_size(px(t::TEXT_SM))
            .child(badge(&(i + 1).to_string(), 22.0))
            .child(div().flex_1().min_w(px(0.0)).truncate().font_weight(gpui::FontWeight::BOLD).child(share.name.clone()))
            .child(icons::icon(if on { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, 14.0, if on { t::ACCENT_11 } else { t::MUTED }))
            .child(
                ui::switch(("share-sound", i), on)
                    .when(own, |d| d.opacity(0.5).tooltip(ui::tip(tr(OWN_SOUND_TIP))))
                    .when(!own, |d| {
                        d.cursor_pointer().on_release(cx.listener(move |_, _, _, cx| {
                            set_sound(track, !on);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                ui::icon_button(("share-stop-one", i), ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label(trf!("Stop sharing {source}", source = share.name))
                    .child(icons::icon(icons::X, 14.0, t::DANGER))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        stop_one(this, track);
                        cx.notify();
                    })),
            );
        div().flex().flex_col().child(line).child(custom).children(warning).into_any_element()
    }).collect();
    let add = div()
        .id("share-add")
        .flex()
        .items_center()
        .gap_2()
        .px_2p5()
        .py_1p5()
        .rounded(px(10.0))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::ACCENT_11))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(t::NEUTRAL_3)))
        .child(icons::icon(icons::PLUS, 14.0, t::ACCENT_11))
        .child(tr("Add a window"))
        .on_pick(cx.listener(|_, _, _, cx| {
            *MENU.lock().unwrap() = false;
            open_picker(true);
            cx.notify();
        }));
    let item = |id: &'static str, _label: &'static str, colour: u32| {
        div()
            .id(id)
            .px_2p5()
            .py_1p5()
            .rounded(px(10.0))
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(colour))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::NEUTRAL_3)))
    };
    div()
        .absolute()
        .bottom(px(52.0))
        .left(px(-178.0))
        .w(px(400.0))
        .p_1()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::dialog)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().px_2p5().py_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("You\u{2019}re sharing")))
        .children(rows)
        .child(add)
        .child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER)))
        .child(item("share-stop", tr("Stop sharing"), t::DANGER_11).child(tr("Stop sharing")).on_pick(
            cx.listener(|this, _, _, cx| {
                stop(this);
                cx.notify();
            }),
        ))
        .into_any_element()
}

fn sound_hint(picks_screen: bool) -> String {
    if picks_screen {
        tr("Click more than one to share several windows. Each picked window sets its own quality and sound. Sound comes from everything playing on this computer except Gryt.")
    } else {
        tr("Click more than one to share several windows. Each picked window sets its own quality and sound, and sound only ever comes from the windows you pick.")
    }
    .into()
}

fn limits(source: &Source) -> (u32, u32) {
    let (height, fps) = source.limits();
    crate::screen_share_settings::video_max().map_or((height, fps), |m| (height.min(m.max_height), fps.min(m.max_fps)))
}

fn within(source: &Source, choice: ShareChoice) -> ShareChoice {
    let (height, fps) = limits(source);
    choice.clamped(height, fps)
}

fn app_key(source: &Source) -> String {
    let name = match source {
        Source::Window { title, .. } => title.as_str(),
        Source::Monitor { .. } => tr("Screen"),
    };
    gryt_core::stream_quality::share_app_key("", name)
}

fn remembered(source: &Source) -> ShareChoice {
    use gryt_core::stream_quality as sq;
    let choice = sq::remembered_preset(crate::local_store::get_item(sq::SHARE_QUALITY_BY_APP).as_deref(), &app_key(source))
        .and_then(|key| ShareChoice::parse(&key))
        .unwrap_or_else(crate::screen_share_settings::default_preset);
    within(source, choice)
}

fn remember(source: &Source, preset: ShareChoice) {
    use gryt_core::stream_quality as sq;
    let stored = crate::local_store::get_item(sq::SHARE_QUALITY_BY_APP);
    crate::local_store::set_item(sq::SHARE_QUALITY_BY_APP, sq::remember_preset(stored.as_deref(), &app_key(source), &preset.key()));
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
}

fn screen_access() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: a plain CoreGraphics query with no arguments.
    return unsafe { CGPreflightScreenCaptureAccess() };
    #[cfg(not(target_os = "macos"))]
    true
}

fn access_banner(cx: &mut Context<Client>) -> AnyElement {
    const TEXT: Msg = msg("macOS needs Screen Recording permission. Turn on Gryt in {place}, then restart the app.");
    const PLACE: Msg = msg("System Settings \u{2192} Privacy & Security \u{2192} Screen Recording");
    let (text, at) = gryt_core::spans!(TEXT, place = tr(PLACE));
    let run = |len: usize, family: &'static str| gpui::TextRun { len, font: gpui::font(family), color: rgb(t::WARNING).into(), ..Default::default() };
    let runs = [run(at[0].start, t::font_body()), run(at[0].len(), t::font_body_bold()), run(text.len() - at[0].end, t::font_body())].into_iter().filter(|r| r.len > 0).collect();
    let open = ui::button("share-access-settings", ui::Tone::Neutral, ui::Size::XSmall)
        .child(tr("Open Settings"))
        .on_release(cx.listener(|_, _, _, cx| {
            cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
        }));
    div()
        .mt_3()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(px(12.0))
        .bg(rgb(t::WARNING_3))
        .border_1()
        .border_color(rgb(t::WARNING_6))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::WARNING_11))
                .child(gpui::StyledText::new(text).with_runs(runs)),
        )
        .child(open)
        .child(crate::probe::probe("share-access-banner"))
        .into_any_element()
}

fn sliders(index: usize, source: &Source, current: ShareChoice, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::stream_quality as sq;
    let (max_height, max_fps) = limits(source);
    let pick = move |choice: ShareChoice| -> crate::select::Pick {
        std::rc::Rc::new(move |_: &mut Client| {
            if let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(index)) {
                pick.preset = choice;
            }
        })
    };
    let size = |h: u32| if h == 0 { tr("Native").to_string() } else { format!("{h}p") };
    let heights = sq::share_heights(max_height, current.height)
        .into_iter()
        .map(|h| (size(h), h == current.height, pick(ShareChoice { height: h, ..current })))
        .collect();
    let rates = sq::share_rates(max_fps, current.fps)
        .into_iter()
        .map(|f| (format!("{f} fps"), f == current.fps, pick(ShareChoice { fps: f, ..current })))
        .collect();
    let at = index.min(HEIGHT_IDS.len() - 1);
    div()
        .absolute()
        .left_3()
        .right_3()
        .bottom(px(4.0))
        .flex()
        .items_center()
        .gap_2()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex_1().min_w(px(0.0)).child(crate::select::select_small(HEIGHT_IDS[at], size(current.height), heights, cx)))
        .child(div().flex_1().min_w(px(0.0)).child(crate::select::select_small(FPS_IDS[at], format!("{} fps", current.fps), rates, cx)))
        .into_any_element()
}

fn quality_bar(index: usize, sound: bool, own: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .absolute()
        .left(px(6.0))
        .right(px(6.0))
        .bottom(px(6.0 + 38.0 + SLIDERS_H))
        .flex()
        .items_center()
        .gap_2()
        .p_1()
        .rounded(px(10.0))
        .bg(crate::theme::rgba(0x111318e0))
        .text_color(rgb(0xe0e0e6))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex_1())
        .child(if NO_SOUND {
            div().into_any_element()
        } else if own {
            div()
                .id(("share-pick-echo", index))
                .tooltip(ui::tip(tr(OWN_SOUND_TIP)))
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .pr_1()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(icons::icon(icons::SPEAKER_SLASH_FILL, 16.0, t::MUTED))
                .child(tr("Would echo"))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(icons::icon(if sound { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, 16.0, if sound { t::ACCENT_11 } else { t::MUTED }))
                .child(ui::switch(("share-pick-sound", index), sound).cursor_pointer().on_release(cx.listener(move |_, _, _, cx| {
                    if let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(index)) {
                        pick.sound = !sound;
                    }
                    cx.notify();
                })))
                .into_any_element()
        })
        .child(crate::probe::probe("share-quality-bar"))
        .into_any_element()
}

fn badge(text: &str, size: f32) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .bg(rgb(t::ACCENT))
        .text_color(rgb(t::ON_ACCENT))
        .text_size(px(if size > 24.0 { t::TEXT_SM } else { t::TEXT_XS }))
        .font_weight(gpui::FontWeight::EXTRA_BOLD)
        .child(text.to_string())
}

pub fn dialog(cx: &mut Context<Client>, replay: bool) -> Option<AnyElement> {
    let picker = if replay { LAST_SHOWN.lock().unwrap().clone() } else { PICKER.lock().unwrap().clone() };
    let p = picker.as_ref()?;
    if !replay {
        *LAST_SHOWN.lock().unwrap() = Some(p.clone());
    }
    let tab = p.tab;
    let out = shares();
    let shown: Vec<(usize, Source, Option<Arc<RenderImage>>)> = p
        .sources
        .iter()
        .enumerate()
        .filter(|(_, (s, _))| matches!((tab, s), (Tab::Windows, Source::Window { .. }) | (Tab::Screens, Source::Monitor { .. })))
        .filter(|(_, (s, _))| !p.adding || !out.iter().any(|x| x.source == *s))
        .map(|(i, (s, pic))| (i, s.clone(), pic.clone()))
        .collect();
    let screens_before = |i: usize| p.sources[..i].iter().filter(|(s, _)| matches!(s, Source::Monitor { .. })).count();
    let picks = p.picks.clone();
    let adding = p.adding;
    let access = p.access;
    let any = !p.sources.is_empty();
    let tabs = div()
        .flex()
        .p(px(3.0))
        .rounded_full()
        .bg(rgb(t::NEUTRAL_3))
        .text_size(px(13.0))
        .font_weight(gpui::FontWeight::BOLD)
        .children([(Tab::Windows, tr("Windows"), "share-tab-windows"), (Tab::Screens, tr("Whole screen"), "share-tab-screens")].map(|(which, label, id)| {
            let on = which == tab;
            div()
                .id(id)
                .px(px(14.0))
                .py(px(6.0))
                .rounded_full()
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(t::ACCENT)).text_color(rgb(t::ON_ACCENT)))
                .on_release(cx.listener(move |_, _, _, cx| {
                    if let Some(p) = PICKER.lock().unwrap().as_mut() {
                        p.tab = which;
                    }
                    cx.notify();
                }))
                .child(label)
        }));
    let cards: Vec<AnyElement> = shown
        .into_iter()
        .map(|(i, source, picture)| {
            let label = match &source {
                Source::Monitor { .. } => source.label(screens_before(i)),
                Source::Window { .. } => source.label(i),
            };
            let at = picks.iter().position(|x| x.source == source);
            let on = at.is_some();
            let glyph = if matches!(source, Source::Monitor { .. }) { icons::MONITOR_FILL } else { icons::SQUARES_FOUR_FILL };
            let toggle_source = source.clone();
            div()
                .id(("share-card", i))
                .relative()
                .h(px(if on { 150.0 + SLIDERS_H } else { 150.0 }))
                .rounded(px(14.0))
                .border_2()
                .border_color(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
                .bg(rgb(if on { t::ACCENT_3 } else { t::NEUTRAL_2 }))
                .overflow_hidden()
                .cursor_pointer()
                .on_release(cx.listener(move |_, _, _, cx| {
                    if let Some(p) = PICKER.lock().unwrap().as_mut() {
                        toggle(p, &toggle_source);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .h(px(108.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(0x000000))
                        .rounded_t(px(12.0))
                        .child(match picture {
                            Some(p) => img(p).size_full().rounded_t(px(12.0)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
                            None => icons::icon(glyph, 24.0, t::MUTED).into_any_element(),
                        }),
                )
                .child(div().h(px(38.0)).px_3().flex().items_center().text_size(px(t::TEXT_SM)).font_weight(gpui::FontWeight::BOLD).child(div().truncate().child(label)))
                .children(at.map(|n| div().absolute().left_2().top_2().child(badge(&(n + 1).to_string(), 26.0))))
                .children(at.map(|n| quality_bar(n, picks[n].sound, crate::video_send::is_own(&picks[n].source), cx)))
                .children(at.map(|n| sliders(n, &picks[n].source, picks[n].preset, cx)))
                .into_any_element()
        })
        .collect();
    let empty = cards.is_empty();
    let n = picks.len();
    let picks_screen = picks.iter().any(|x| matches!(x.source, Source::Monitor { .. }));
    let screens = picks.iter().all(|x| matches!(x.source, Source::Monitor { .. }));
    let go_label = match (adding, screens) {
        _ if n == 0 => if adding { tr("Add") } else { tr("Share") }.to_string(),
        (true, true) => trn!(n, "Add {count} screen", "Add {count} screens"),
        (true, false) => trn!(n, "Add {count} window", "Add {count} windows"),
        (false, true) => trn!(n, "Share {count} screen", "Share {count} screens"),
        (false, false) => trn!(n, "Share {count} window", "Share {count} windows"),
    };
    let mut go_button = ui::button("share-go", ui::Tone::Primary, ui::Size::Small).child(go_label);
    if n > 0 {
        let names: Vec<String> = picks
            .iter()
            .map(|x| {
                p.sources
                    .iter()
                    .position(|(s, _)| *s == x.source)
                    .map(|i| match &x.source {
                        Source::Monitor { .. } => x.source.label(screens_before(i)),
                        Source::Window { .. } => x.source.label(i),
                    })
                    .unwrap_or_default()
            })
            .collect();
        go_button = go_button.on_release(cx.listener(move |this, _, _, cx| {
            close_picker();
            go(this, picks.iter().cloned().zip(names.iter().cloned()).map(|(pick, name)| Start::of(pick, name)).collect());
            cx.notify();
        }));
    } else {
        go_button = go_button.opacity(0.5);
    }
    drop(picker);
    let card = div()
        .w(px(820.0))
        .max_w_full()
        .p_4()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .h(px(44.0))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(div().text_size(px(18.0)).font_weight(gpui::FontWeight::EXTRA_BOLD).child(if adding { tr("Add a window") } else { tr("Share your screen") }))
                .child(tabs),
        )
        .children((!access).then(|| access_banner(cx)))
        .child(
            crate::ui::with_bar("share-grid", div()
                .id("share-grid")
                .mt_3()
                .max_h(px(474.0))
                .overflow_y_scroll()
                .grid()
                .grid_cols(3)
                .gap_3()
                .children(cards)
                .children(empty.then(|| {
                    div()
                        .col_span(3)
                        .p_6()
                        .text_center()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::MUTED))
                        .child(if !any { tr("Looking for windows\u{2026}") } else if tab == Tab::Windows { tr("No windows found") } else { tr("No screens found") })
                }))),
        )
        .child(
            div()
                .mt_4()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(div().flex_1().min_w(px(0.0)).text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sound_hint(picks_screen)))
                .child(div().flex().flex_none().gap_2()
                .child(ui::button("share-cancel", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_release(
                    cx.listener(|_, _, _, cx| {
                        close_picker();
                        cx.notify();
                    }),
                ))
                .child(go_button)),
        );
    Some(
        crate::ui::scrim_layer("share-backdrop")
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close_picker();
                cx.notify();
            }))
            .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card))
            .into_any_element(),
    )
}

fn screen(out: &[Share]) -> Option<&Share> {
    out.iter().find(|s| matches!(s.source, Source::Monitor { .. }))
}

fn heard(audio: &Audio, out: &[Share], window: &Source) -> bool {
    match out.iter().find(|s| s.source.same(window)) {
        Some(share) => share.sound,
        None => !screen(out).is_some_and(|s| s.sound) && audio.extra.iter().any(|x| x.same(window)),
    }
}

fn tick_window(audio: &mut Audio, out: &mut [Share], window: &Source, on: bool) {
    if let Some(share) = out.iter_mut().find(|s| s.source.same(window)) {
        share.sound = on;
        return;
    }
    let Some(screen) = out.iter_mut().find(|s| matches!(s.source, Source::Monitor { .. })) else { return };
    if on {
        screen.sound = false;
        audio.extra.push(window.clone());
    } else {
        audio.extra.retain(|x| !x.same(window));
        screen.sound = audio.extra.is_empty();
    }
}

fn tick_whole(audio: &mut Audio, out: &mut [Share]) {
    if let Some(screen) = out.iter_mut().find(|s| matches!(s.source, Source::Monitor { .. })) {
        screen.sound = true;
        audio.extra.clear();
    }
}

fn tick(window: Option<&Source>) {
    let mut out = SHARING.lock().unwrap();
    let mut audio = AUDIO.lock().unwrap();
    match window {
        Some(w) => {
            let on = !heard(&audio, &out, w);
            tick_window(&mut audio, &mut out, w, on);
        }
        None => tick_whole(&mut audio, &mut out),
    }
    drop((audio, out));
    sync_sound();
}

fn open_audio() {
    let mut audio = AUDIO.lock().unwrap();
    let out = shares();
    audio.windows = match screen(&out) {
        Some(_) => capture_sources::list().into_iter().filter(|s| matches!(s, Source::Window { .. })).collect(),
        None => out.into_iter().map(|s| s.source).filter(|s| matches!(s, Source::Window { .. })).collect(),
    };
    audio.open = true;
}

fn hearing() -> bool {
    let out = shares();
    let audio = AUDIO.lock().unwrap();
    !out.is_empty() && (!audio.extra.is_empty() || out.iter().any(|s| s.sound))
}

pub fn audio_button(cx: &mut Context<Client>) -> Option<AnyElement> {
    if !cfg!(windows) || !hearing() {
        return None;
    }
    let click = cx.listener(|_, _, _, cx| {
        open_audio();
        cx.notify();
    });
    let tip = tr("Choose which apps you're sharing audio from");
    Some(div().id("call-share-audio-tip").tooltip(ui::tip(tip)).child(crate::voice_view::bar_button_pub("call-share-audio", icons::SLIDERS_HORIZONTAL_FILL, gryt_core::call_controls::State::Idle, click)).into_any_element())
}

fn close_audio() {
    AUDIO.lock().unwrap().open = false;
}

pub fn audio_dialog(cx: &mut Context<Client>) -> Option<AnyElement> {
    let out = shares();
    let audio = AUDIO.lock().unwrap();
    if !audio.open {
        return None;
    }
    let whole = screen(&out).map(|s| s.sound);
    let row = |id: gpui::ElementId, on: bool| {
        let mark = gpui::SharedString::from(format!("{id}-box"));
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py(px(6.0))
            .rounded(px(t::radius_md()))
            .bg(rgb(if on { t::ACCENT_3 } else { t::NEUTRAL_3 }))
            .text_size(px(t::TEXT_SM))
            .cursor_pointer()
            .child(crate::ui::checkbox(mark, on))
    };
    let apps: Vec<AnyElement> = audio
        .windows
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let window = w.clone();
            row(("share-audio-app", i).into(), heard(&audio, &out, w))
                .child(icons::icon(icons::SQUARES_FOUR_FILL, 16.0, t::MUTED))
                .child(div().flex_1().min_w(px(0.0)).truncate().child(w.label(i)))
                .on_release(cx.listener(move |_, _, _, cx| {
                    tick(Some(&window));
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();
    let none = apps.is_empty();
    drop(audio);
    let card = div()
        .w(px(460.0))
        .max_w_full()
        .p_4()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .child(div().text_size(px(18.0)).font_weight(gpui::FontWeight::EXTRA_BOLD).child(tr("Audio you're sharing")))
        .child(div().mt_1().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr("Pick the applications to send. Anything you leave out stays out of the share, including a voice app you're in.")))
        .child(
            div()
                .py_3()
                .flex()
                .flex_col()
                .gap_2()
                .children(whole.map(|on| {
                    row("share-audio-whole".into(), on).child(tr("Everything except Gryt")).on_release(cx.listener(|_, _, _, cx| {
                        tick(None);
                        cx.notify();
                    }))
                }))
                .child(
                    crate::ui::with_bar("share-audio-apps", div()
                        .id("share-audio-apps")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(260.0))
                        .overflow_y_scroll()
                        .children(apps)
                        .children(none.then(|| div().p_3().text_center().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr("No open windows found"))))),
                ),
        )
        .child(div().flex().justify_end().child(ui::button("share-audio-done", ui::Tone::Primary, ui::Size::Small).child(tr("Done")).on_release(
            cx.listener(|_, _, _, cx| {
                close_audio();
                cx.notify();
            }),
        )));
    Some(
        crate::ui::scrim_layer("share-audio-backdrop")
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close_audio();
                cx.notify();
            }))
            .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card))
            .into_any_element(),
    )
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn window(id: u32, title: &str) -> Source {
        Source::Window { id, title: title.into(), width: 800, height: 600 }
    }

    #[test]
    fn a_refresh_keeps_pictures_and_picks_by_id_and_drops_what_went() {
        let picture = Arc::new(RenderImage::new(Vec::new()));
        let mut p = Picker {
            tab: Tab::Windows,
            sources: vec![(window(1, "Old title"), Some(picture.clone())), (window(2, "Gone"), None)],
            picks: vec![Pick { source: window(1, "Old title"), preset: ShareChoice { height: 1080, fps: 30 }, sound: true }, Pick { source: window(2, "Gone"), preset: ShareChoice { height: 1080, fps: 30 }, sound: false }],
            access: true,
            adding: false,
        };
        refresh(&mut p, &[window(3, "New"), window(1, "New title")]);
        assert_eq!(p.sources.len(), 2);
        assert!(p.sources[0].1.as_ref().is_some_and(|i| Arc::ptr_eq(i, &picture)));
        assert!(p.sources[1].1.is_none());
        assert_eq!(p.picks.len(), 1);
        assert_eq!(p.picks[0].source, window(1, "New title"));
    }

    #[test]
    fn a_new_window_gets_its_picture_before_an_old_one_is_redone() {
        let now = Instant::now();
        let (a, b, new) = (window(1, "A"), window(2, "B"), window(3, "New"));
        let taken = [(a.clone(), now - Duration::from_secs(4)), (b.clone(), now - Duration::from_secs(1))];
        assert_eq!(next_picture(&[a.clone(), b.clone(), new.clone()], &taken, now), Some(new));
        assert_eq!(next_picture(&[a.clone(), b.clone()], &taken, now), Some(a));
        assert_eq!(next_picture(&[b], &taken, now), None);
    }

    #[test]
    fn sound_comes_from_each_heard_app_once_or_from_everything_but_us() {
        assert_eq!(sound_plan(9, None, &[(1, 40), (2, 41), (3, 40), (4, 9)]), ("share include 40 41".into(), Some(1), vec![(40, 1), (41, 2)]));
        assert_eq!(sound_plan(9, Some(2), &[(1, 40)]), ("share exclude 9".into(), Some(2), vec![]));
        assert_eq!(sound_plan(9, None, &[(1, 9)]).0, "share off");
        let many: Vec<(u8, u32)> = (0..12).map(|i| (i as u8 + 1, 100 + i)).collect();
        assert_eq!(sound_plan(9, None, &many).2.len(), MAX_SOUNDS);
    }

    #[test]
    fn apps_go_with_the_screen_and_a_window_keeps_its_own_sound() {
        let share = |track, source| Share { track, source, name: String::new(), preset: ShareChoice { height: 1080, fps: 30 }, sound: true };
        let music = window(7, "Music");
        let mut audio = Audio { open: true, extra: Vec::new(), windows: Vec::new() };
        let mut windows_only = vec![share(1, window(1, "Shared"))];
        tick_window(&mut audio, &mut windows_only, &music, true);
        assert!(audio.extra.is_empty() && !heard(&audio, &windows_only, &music));
        let mut out = vec![share(1, window(1, "Shared")), share(2, Source::Monitor { id: 5, width: 1920, height: 1080 })];
        tick_window(&mut audio, &mut out, &music, true);
        assert!(!out[1].sound && out[0].sound && heard(&audio, &out, &music));
        tick_window(&mut audio, &mut out, &window(1, "Shared"), false);
        assert!(!out[0].sound && heard(&audio, &out, &music));
        tick_window(&mut audio, &mut out, &music, false);
        assert!(out[1].sound && audio.extra.is_empty());
        tick_window(&mut audio, &mut out, &music, true);
        tick_whole(&mut audio, &mut out);
        assert!(out[1].sound && audio.extra.is_empty() && !heard(&audio, &out, &music));
    }
}
