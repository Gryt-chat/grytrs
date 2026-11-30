//! `ScreenShareControl` and `ScreenSharePickerModal`: the call bar's share button, the picker it opens, and the
//! "You're sharing" menu while live. Several windows go out at once where `video_send::MULTI` says so.

use std::sync::{Arc, Mutex};

use gpui::{AnyElement, Context, MouseButton, RenderImage, div, img, prelude::*, px};

use gryt_core::stream_quality::ShareChoice;

use crate::capture_sources::{self, Source};
use crate::theme::rgb;
use crate::{Client, icons, theme as t, ui};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Windows,
    Screens,
}

/// A picked card: the source, the quality and frame rate its select has, and its sound switch.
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
    /// In the order picked, which is the order they're numbered and go out in.
    picks: Vec<Pick>,
    /// `getScreenCaptureAccess() === "granted"`, asked when the picker opens.
    access: bool,
    /// "Add a window": the picks go next to what's already out.
    adding: bool,
}

/// A window going out: the track it's on, what it is, its name and quality.
#[derive(Clone)]
struct Share {
    track: u8,
    source: Source,
    name: String,
    preset: ShareChoice,
}

/// The window whose sound goes out. The voice helper captures one app at a time, so turning one
/// window's sound on turns the others' off.
static SOUND: Mutex<Option<u8>> = Mutex::new(None);

static PICKER: Mutex<Option<Picker>> = Mutex::new(None);
/// The picker as last drawn open, so it can be drawn again while it fades out.
static LAST_SHOWN: Mutex<Option<Picker>> = Mutex::new(None);
static MENU: Mutex<bool> = Mutex::new(false);
/// What we're sharing, first window first.
static SHARING: Mutex<Vec<Share>> = Mutex::new(Vec::new());
/// Each picked card's quality select needs an id of its own.
const MENU_QUALITY_IDS: [&str; 8] = ["share-row-quality-1", "share-row-quality-2", "share-row-quality-3", "share-row-quality-4", "share-row-quality-5", "share-row-quality-6", "share-row-quality-7", "share-row-quality-8"];
const HEIGHT_IDS: [&str; 8] = ["share-height-1", "share-height-2", "share-height-3", "share-height-4", "share-height-5", "share-height-6", "share-height-7", "share-height-8"];
const FPS_IDS: [&str; 8] = ["share-fps-1", "share-fps-2", "share-fps-3", "share-fps-4", "share-fps-5", "share-fps-6", "share-fps-7", "share-fps-8"];
/// What the two sliders under a picked card add to its height.
const SLIDERS_H: f32 = 56.0;
const QUALITY_IDS: [&str; 8] = ["share-quality-1", "share-quality-2", "share-quality-3", "share-quality-4", "share-quality-5", "share-quality-6", "share-quality-7", "share-quality-8"];

/// `watchedShares`: remote shares are opt-in, by member and track.
static WATCHED: Mutex<Option<std::collections::HashSet<(String, u8)>>> = Mutex::new(None);

pub fn watched() -> Vec<(String, u8)> {
    WATCHED.lock().unwrap().as_ref().map(|w| w.iter().cloned().collect()).unwrap_or_default()
}

pub fn is_watched(user: &str, track: u8) -> bool {
    WATCHED.lock().unwrap().as_ref().is_some_and(|w| w.contains(&(user.to_string(), track)))
}

/// `watchShare` / `stopWatchingShare`: the SFU sends this share's frames only while it's watched.
pub fn set_watched(user: &str, track: u8, on: bool) {
    let mut w = WATCHED.lock().unwrap();
    let w = w.get_or_insert_with(Default::default);
    if on {
        w.insert((user.to_string(), track));
    } else {
        w.remove(&(user.to_string(), track));
    }
    crate::video_receive::watch(user, track, on);
}

fn shares() -> Vec<Share> {
    SHARING.lock().unwrap().clone()
}

/// Set by the debug verb `fake`: sources are made up, and a share asks nothing of the capture or the encoder.
static DRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn dry() -> bool {
    DRY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Which opening of the picker the source thread belongs to, so a closed one's thread stops.
static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn still_open(opened: u64) -> bool {
    OPENED.load(std::sync::atomic::Ordering::Relaxed) == opened && PICKER.lock().unwrap().is_some()
}

/// Opens the picker and fills it in the background: the list, then a picture per source, again
/// every three seconds while it's open, as Gryt's `loadSources` interval does.
pub fn open_picker(adding: bool) {
    *PICKER.lock().unwrap() = Some(Picker { tab: Tab::Windows, sources: Vec::new(), picks: Vec::new(), access: screen_access(), adding });
    let opened = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    std::thread::Builder::new()
        .name("share-sources".into())
        .spawn(move || {
            let thumbs = capture_sources::Thumbnailer::new();
            loop {
                let sources = capture_sources::list();
                match PICKER.lock().unwrap().as_mut() {
                    Some(p) if OPENED.load(std::sync::atomic::Ordering::Relaxed) == opened => refresh(p, &sources),
                    _ => return,
                }
                crate::wake();
                for source in sources.iter().filter(|_| thumbs.is_some()) {
                    if !still_open(opened) {
                        return;
                    }
                    let picture = thumbs.as_ref().and_then(|t| t.of(source, 320)).and_then(|(w, h, bgra)| {
                        let frame = image::RgbaImage::from_raw(w, h, bgra)?;
                        Some(Arc::new(RenderImage::new(vec![image::Frame::new(frame)])))
                    });
                    if let Some(slot) = PICKER.lock().unwrap().as_mut().and_then(|p| p.sources.iter_mut().find(|(s, _)| s == source)) {
                        slot.1 = picture.or(slot.1.take());
                    }
                    crate::wake();
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
                if !still_open(opened) {
                    return;
                }
            }
        })
        .ok();
}

/// A fresh source list: pictures carry over until new ones come, and a pick whose source has gone is dropped.
fn refresh(p: &mut Picker, sources: &[Source]) {
    let old = std::mem::take(&mut p.sources);
    p.sources = sources.iter().map(|s| (s.clone(), old.iter().find(|(o, _)| o.same(s)).and_then(|(_, i)| i.clone()))).collect();
    let now = &p.sources;
    p.picks.retain_mut(|pick| match now.iter().find(|(s, _)| s.same(&pick.source)) {
        Some((s, _)) => {
            pick.source = s.clone();
            true
        }
        None => false,
    });
}

/// Picks `source`, or unpicks it if it's picked. Where only one window can go out, a pick replaces the last.
fn toggle(p: &mut Picker, source: &Source) {
    if let Some(at) = p.picks.iter().position(|x| x.source == *source) {
        p.picks.remove(at);
        return;
    }
    if !crate::video_send::MULTI {
        p.picks.clear();
    }
    let taken = p.picks.iter().any(|x| x.sound) || (p.adding && SOUND.lock().unwrap().is_some());
    let sound = !taken && !crate::video_send::is_own(source);
    p.picks.push(Pick { source: source.clone(), preset: remembered(source), sound });
}

/// `sharepicker open|add|cancel|go [fps height kbps]|menu|remove <n>|sound <n> on|off|quality <n> <q@fps>|tab windows|tab screens|pick <n>`, as the clicks do.
pub fn debug(c: &mut Client, line: &str) {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("open") => open_picker(false),
        Some("add") => open_picker(true),
        // fake: a picker with a screen and a window that aren't there, and no capture behind `go`.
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
        // custom <pick n> <height> <fps>: a picked card's two sliders, as far as they go.
        Some("custom") => {
            let mut num = || words.next().and_then(|n| n.parse::<u32>().ok());
            if let (Some(n), Some(height), Some(fps)) = (num(), num(), num())
                && let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(n.wrapping_sub(1) as usize))
            {
                pick.preset = within(&pick.source, ShareChoice { height, fps });
                println!("share    pick {n}: {} ({})", pick.preset.key(), pick.preset.name());
            }
        }
        // sound <row> on|off, quality <row> <quality@fps>: a live menu row's switch and select.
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
        // pick <n>, or pick <part of a window's title>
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
        // go [fps] [height] [kbps]: what's left out comes from each picked card's quality, as the button does.
        Some("go") => {
            let fixed: Vec<Option<u32>> = (0..3).map(|_| words.next().and_then(|w| w.parse().ok())).collect();
            let picks = PICKER.lock().unwrap().as_ref().map(|p| p.picks.clone()).unwrap_or_default();
            let starts = picks
                .into_iter()
                .map(|pick| {
                    let name = match &pick.source {
                        Source::Monitor { .. } => "Screen 1".to_string(),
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
        // noaccess: draws the Screen Recording warning as if macOS hadn't granted it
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

/// One window about to go out, at its card's preset unless the debug verb says otherwise.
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

/// Sends each window on the lowest free track and tells the server the whole list. The pick with its
/// sound on takes the share's sound.
fn go(c: &mut Client, starts: Vec<Start>) {
    let fresh = SHARING.lock().unwrap().is_empty();
    let mut sound = None;
    for s in starts {
        remember(&s.source, s.preset);
        let mut out = SHARING.lock().unwrap();
        let track = (1..64).find(|t| !out.iter().any(|x| x.track == *t)).unwrap_or(63);
        start_track(track, &s.source, s.fps, s.height, s.kbps);
        if s.sound && sound.is_none() {
            sound = Some((track, s.source.clone()));
        }
        out.push(Share { track, source: s.source, name: s.name, preset: s.preset });
    }
    match sound {
        Some((track, source)) => {
            if !dry() {
                crate::video_send::sound_to(track, &source);
            }
            *SOUND.lock().unwrap() = Some(track);
        }
        None if fresh && !dry() => crate::video_send::sound_off(),
        None => {}
    }
    announce(c);
}

/// Hands a window to the encoder. The debug verb `fake` turns the capture off and only says what it would have asked for.
fn start_track(track: u8, source: &Source, fps: u32, height: u32, kbps: u32) {
    println!("share    track {track}: {fps} fps, height {}, {kbps} kbps", if height == u32::MAX { "native".into() } else { height.to_string() });
    if !dry() {
        crate::video_send::start_on(track, source, fps, height, kbps, false);
    }
}

/// A window's quality from the menu: its capture starts again at the preset, keeping its sound.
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
    if *SOUND.lock().unwrap() == Some(track) && !dry() {
        crate::video_send::sound_to(track, &share.source);
    }
}

/// A window's sound switch in the menu. On takes the sound from whichever window had it.
fn set_sound(track: u8, on: bool) {
    let mut sound = SOUND.lock().unwrap();
    if on {
        if let Some(share) = shares().into_iter().find(|s| s.track == track) {
            crate::video_send::sound_to(track, &share.source);
            *sound = Some(track);
        }
    } else if *sound == Some(track) {
        crate::video_send::sound_off();
        *sound = None;
    }
}

/// `voice:screen:state`: every window out, by the stream id that names its track.
fn announce(c: &mut Client) {
    let shares = shares().into_iter().map(|s| (format!("gryt-video:{}", s.track), s.name)).collect();
    let _ = c.commands.send(gryt_core::session::Command::ScreenState { shares });
}

/// Stops one window and keeps the rest; the last one stops the share.
fn stop_one(c: &mut Client, track: u8) {
    if shares().len() <= 1 {
        return stop(c);
    }
    crate::video_send::stop_track(track);
    SHARING.lock().unwrap().retain(|s| s.track != track);
    let mut sound = SOUND.lock().unwrap();
    if *sound == Some(track) {
        *sound = None;
    }
    drop(sound);
    announce(c);
}

pub fn stop(c: &mut Client) {
    *SOUND.lock().unwrap() = None;
    if !std::mem::take(&mut *SHARING.lock().unwrap()).is_empty() {
        crate::video_send::stop();
        let _ = c.commands.send(gryt_core::session::Command::ScreenState { shares: Vec::new() });
    }
    *MENU.lock().unwrap() = false;
}

/// The bar button: idle opens the picker, live opens the menu of what's shared.
pub fn button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let out = shares().len();
    let live = out > 0;
    if !allowed && !live {
        return None;
    }
    let click = cx.listener(move |_, _, _, cx| {
        if live {
            let mut open = MENU.lock().unwrap();
            *open = !*open;
        } else {
            open_picker(false);
        }
        cx.notify();
    });
    let state = if live { gryt_core::call_controls::State::Live } else { gryt_core::call_controls::State::Idle };
    let button = crate::voice_view::bar_button_pub("call-share", icons::MONITOR_ARROW_UP_FILL, state, click);
    let menu = (live && *MENU.lock().unwrap()).then(|| gpui::deferred(live_menu(cx)).with_priority(1));
    // How many windows are out, once there's more than one.
    let count = (out > 1).then(|| {
        div()
            .absolute()
            .top(px(-4.0))
            .right(px(-4.0))
            .size(px(18.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(t::SUCCESS_9))
            .text_color(rgb(t::SUCCESS_1))
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::EXTRA_BOLD)
            .child(out.to_string())
    });
    Some(div().relative().child(button).children(count).children(menu).into_any_element())
}

/// `MiniControls`' share: off, it brings the call back and opens the picker there; on, it stops every window.
pub fn rail_button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let out = shares().len();
    let live = out > 0;
    if !allowed && !live {
        return None;
    }
    let count = (out > 1).then(|| {
        div()
            .absolute()
            .top(px(-4.0))
            .right(px(-4.0))
            .size(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(t::SUCCESS_9))
            .text_color(rgb(t::SUCCESS_1))
            .text_size(px(10.0))
            .font_weight(gpui::FontWeight::EXTRA_BOLD)
            .child(out.to_string())
    });
    let button = crate::call_capsule::media_button("rail-share", icons::MONITOR_ARROW_UP_FILL, live)
        .aria_label(if live { "Stop sharing" } else { "Share your screen" })
        .children(count)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            if live {
                stop(this);
            } else {
                this.back_to_call();
                open_picker(false);
            }
            cx.notify();
        }));
    Some(button.into_any_element())
}

fn live_menu(cx: &mut Context<Client>) -> AnyElement {
    let sound = *SOUND.lock().unwrap();
    let rows: Vec<AnyElement> = shares().into_iter().enumerate().map(|(i, share)| {
        let track = share.track;
        let on = sound == Some(track);
        let own = crate::video_send::is_own(&share.source);
        let qualities = presets(share.preset)
            .into_iter()
            .map(|choice| {
                let pick: crate::select::Pick = std::rc::Rc::new(move |_: &mut Client| set_quality(track, choice));
                (choice.name(), choice == share.preset, pick)
            })
            .collect();
        let short = share.preset.preset_name().map_or_else(|| share.preset.name(), str::to_string);
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(px(10.0))
            .text_size(px(t::TEXT_SM))
            .child(badge(&(i + 1).to_string(), 22.0))
            .child(div().flex_1().min_w(px(0.0)).truncate().font_weight(gpui::FontWeight::BOLD).child(share.name.clone()))
            .child(div().flex_none().w(px(110.0)).child(crate::select::select_small(MENU_QUALITY_IDS[i.min(MENU_QUALITY_IDS.len() - 1)], short, qualities, cx)))
            .child(icons::icon(if on { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, 14.0, if on { t::ACCENT_11 } else { t::MUTED }))
            .child(
                ui::switch(("share-sound", i), on)
                    .when(own, |d| d.opacity(0.5))
                    .when(!own, |d| {
                        d.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                            set_sound(track, !on);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                ui::icon_button(("share-stop-one", i), ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label(format!("Stop sharing {}", share.name))
                    .child(icons::icon(icons::X, 14.0, t::DANGER))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        stop_one(this, track);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }).collect();
    let add = crate::video_send::MULTI.then(|| {
        div()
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
            .child("Add a window")
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                *MENU.lock().unwrap() = false;
                open_picker(true);
                cx.notify();
            }))
    });
    let item = |id: &'static str, label: &'static str, colour: u32| {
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().px_2p5().py_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("You\u{2019}re sharing"))
        .children(rows)
        .children(add)
        .child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER)))
        .child(item("share-stop", "Stop sharing", t::DANGER).child("Stop sharing").on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                stop(this);
                cx.notify();
            }),
        ))
        .into_any_element()
}

/// `shareSoundHint`. Sound is captured per app here on both systems, so a window's comes from its own app.
fn sound_hint(picks_screen: bool) -> String {
    let lead = "Each picked window sets its own quality and sound";
    let lead = if crate::video_send::MULTI { format!("Click more than one to share several windows. {lead}") } else { lead.to_string() };
    if picks_screen {
        format!("{lead}. Sound comes from everything playing on this computer except Gryt.")
    } else {
        format!("{lead}, and sound only ever comes from the windows you pick.")
    }
}

/// The screen presets, and `also` (a card's own choice, the stored default) where it isn't one of them.
fn presets(also: ShareChoice) -> Vec<ShareChoice> {
    let mut all: Vec<ShareChoice> = gryt_core::stream_quality::SCREEN_PRESETS.iter().map(|p| ShareChoice::of(p.quality, p.fps)).collect();
    for extra in [crate::screen_share_settings::default_preset(), also] {
        if !all.contains(&extra) {
            all.push(extra);
        }
    }
    all
}

/// `choice` held to what `source` is and the display can show.
fn within(source: &Source, choice: ShareChoice) -> ShareChoice {
    let (height, fps) = source.limits();
    choice.clamped(height, fps)
}

/// `shareQualityByApp` is keyed by the app's icon where the OS gives one. Sources here carry no
/// icon, so it's the window's name, as Gryt does on macOS.
fn app_key(source: &Source) -> String {
    let name = match source {
        Source::Window { title, .. } => title.as_str(),
        Source::Monitor { .. } => "Screen",
    };
    gryt_core::stream_quality::share_app_key("", name)
}

/// `rememberedPreset`, whatever it was set to; the settings' default otherwise.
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

/// Screen Recording, without asking for it. Only macOS has the question.
fn screen_access() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: a plain CoreGraphics query with no arguments.
    return unsafe { CGPreflightScreenCaptureAccess() };
    #[cfg(not(target_os = "macos"))]
    true
}

/// The picker's warning while macOS hasn't let Gryt record the screen.
fn access_banner(cx: &mut Context<Client>) -> AnyElement {
    const LEAD: &str = "macOS needs Screen Recording permission. Turn on Gryt in ";
    const PLACE: &str = "System Settings \u{2192} Privacy & Security \u{2192} Screen Recording";
    const TAIL: &str = ", then restart the app.";
    // The body face's weights are families of their own, so the bold part is a run in the bold one.
    let run = |text: &str, family: &'static str| gpui::TextRun { len: text.len(), font: gpui::font(family), color: rgb(t::WARNING).into(), ..Default::default() };
    let runs = vec![run(LEAD, t::font_body()), run(PLACE, t::font_body_bold()), run(TAIL, t::font_body())];
    let open = ui::button("share-access-settings", ui::Tone::Neutral, ui::Size::XSmall)
        .child("Open Settings")
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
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
                .text_color(rgb(t::WARNING))
                .child(gpui::StyledText::new(format!("{LEAD}{PLACE}{TAIL}")).with_runs(runs)),
        )
        .child(open)
        .child(crate::probe::probe("share-access-banner"))
        .into_any_element()
}

/// Under a picked card: its height and frame rate, each from the least up to the source's own and the display's rate.
fn sliders(index: usize, source: &Source, current: ShareChoice, cx: &mut Context<Client>) -> AnyElement {
    let (max_height, max_fps) = source.limits();
    let height = if current.height == 0 { max_height } else { current.height.min(max_height) };
    let set = move |change: fn(&mut ShareChoice, u32, u32), v: u32| {
        if let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(index)) {
            change(&mut pick.preset, v, max_height);
        }
    };
    let row = |readout: String, slider: AnyElement| {
        div().flex().items_center().gap_2().child(div().flex_none().w(px(56.0)).child(readout)).child(div().flex_1().min_w(px(0.0)).child(slider))
    };
    let (min_height, min_fps) = (gryt_core::stream_quality::SHARE_MIN_HEIGHT.min(max_height), 5.min(max_fps));
    div()
        .absolute()
        .left_3()
        .right_3()
        .bottom(px(2.0))
        .h(px(SLIDERS_H - 6.0))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(row(
            if current.height == 0 { "Native".into() } else { format!("{height}p") },
            crate::display::slider(HEIGHT_IDS[index.min(7)], height, min_height, max_height, 2, move |_: &mut Client, v| set(|c, v, max| c.height = if v >= max { 0 } else { v }, v), cx),
        ))
        .child(row(
            format!("{} fps", current.fps.min(max_fps)),
            crate::display::slider(FPS_IDS[index.min(7)], current.fps.min(max_fps), min_fps, max_fps, 1, move |_: &mut Client, v| set(|c, v, _| c.fps = v, v), cx),
        ))
        .into_any_element()
}

/// A picked card's bar over its picture: the quality select and the sound switch, or "Would echo" on
/// one of Gryt's own windows.
fn quality_bar(index: usize, source: &Source, current: ShareChoice, sound: bool, own: bool, cx: &mut Context<Client>) -> AnyElement {
    let options = presets(current)
        .into_iter()
        .map(|choice| {
            let source = source.clone();
            let pick: crate::select::Pick = std::rc::Rc::new(move |_: &mut Client| {
                if let Some(pick) = PICKER.lock().unwrap().as_mut().and_then(|p| p.picks.get_mut(index)) {
                    pick.preset = within(&source, choice);
                }
            });
            (choice.name(), choice == current, pick)
        })
        .collect();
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
        // Its own clicks, so they don't also toggle the card under it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex_1().min_w(px(0.0)).child(crate::select::select_small(QUALITY_IDS[index.min(QUALITY_IDS.len() - 1)], current.name(), options, cx)))
        .child(if own {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .pr_1()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(icons::icon(icons::SPEAKER_SLASH_FILL, 16.0, t::MUTED))
                .child("Would echo")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(icons::icon(if sound { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, 16.0, if sound { t::ACCENT_11 } else { t::MUTED }))
                .child(ui::switch(("share-pick-sound", index), sound).cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    if let Some(p) = PICKER.lock().unwrap().as_mut() {
                        for (i, pick) in p.picks.iter_mut().enumerate() {
                            pick.sound = if i == index { !sound } else { false };
                        }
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

/// The picker, or with `replay` the one last drawn open, for the overlay fading it out.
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
        .children([(Tab::Windows, "Windows", "share-tab-windows"), (Tab::Screens, "Whole screen", "share-tab-screens")].map(|(which, label, id)| {
            let on = which == tab;
            div()
                .id(id)
                .px(px(14.0))
                .py(px(6.0))
                .rounded_full()
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(t::ACCENT)).text_color(rgb(t::ON_ACCENT)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
                        .child(match picture {
                            Some(p) => img(p).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
                            None => icons::icon(glyph, 24.0, t::MUTED).into_any_element(),
                        }),
                )
                .child(div().h(px(38.0)).px_3().flex().items_center().text_size(px(t::TEXT_SM)).font_weight(gpui::FontWeight::BOLD).child(div().truncate().child(label)))
                .children(at.map(|n| div().absolute().left_2().top_2().child(badge(&(n + 1).to_string(), 26.0))))
                .children(at.map(|n| quality_bar(n, &picks[n].source, picks[n].preset, picks[n].sound, crate::video_send::is_own(&picks[n].source), cx)))
                .children(at.map(|n| sliders(n, &picks[n].source, picks[n].preset, cx)))
                .into_any_element()
        })
        .collect();
    let empty = cards.is_empty();
    let noun = if tab == Tab::Windows { "windows" } else { "screens" };
    let n = picks.len();
    let picks_screen = picks.iter().any(|x| matches!(x.source, Source::Monitor { .. }));
    let go_noun = if picks.iter().all(|x| matches!(x.source, Source::Monitor { .. })) { "screen" } else { "window" };
    let verb = if adding { "Add" } else { "Share" };
    let go_label = if n > 0 { format!("{verb} {n} {go_noun}{}", if n > 1 { "s" } else { "" }) } else { verb.to_string() };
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
        go_button = go_button.on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .h(px(44.0))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(div().text_size(px(18.0)).font_weight(gpui::FontWeight::EXTRA_BOLD).child(if adding { "Add a window" } else { "Share your screen" }))
                .child(tabs),
        )
        .children((!access).then(|| access_banner(cx)))
        .child(
            div()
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
                        .child(if any { format!("No {noun} found") } else { "Looking for windows\u{2026}".to_string() })
                })),
        )
        .child(
            div()
                .mt_4()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sound_hint(picks_screen)))
                .child(div().flex().flex_none().gap_2()
                .child(ui::button("share-cancel", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        close_picker();
                        cx.notify();
                    }),
                ))
                .child(go_button)),
        );
    Some(
        div()
            .id("share-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(crate::theme::rgba(0x06070ab8))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close_picker();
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
        refresh(&mut p, &[window(1, "New title"), window(3, "New")]);
        assert_eq!(p.sources.len(), 2);
        assert!(p.sources[0].1.as_ref().is_some_and(|i| Arc::ptr_eq(i, &picture)));
        assert!(p.sources[1].1.is_none());
        assert_eq!(p.picks.len(), 1);
        assert_eq!(p.picks[0].source, window(1, "New title"));
    }
}
