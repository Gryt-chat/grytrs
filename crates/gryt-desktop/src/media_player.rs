use gryt_core::lang::tr;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::protocol::Attachment;
use gryt_core::video_player::{self as vp, State};

use crate::media_worker::{Player, Status};
use crate::theme::{rgb, rgba};
use crate::{icons, now_ms, theme as t, ui, Client};

// Gryt's .chat-video-player: 480 wide and at most 480 tall, or 700 and 620 from 1500px.
fn video_box(large: bool, ratio: f32) -> (f32, f32) {
    let (w, tallest) = if large { (700.0, 620.0) } else { (480.0, 480.0) };
    let w = crate::chat::room(w);
    (w, (w / ratio).min(tallest))
}

#[derive(Default)]
struct Media {
    player: Option<Player>,
    opening: bool,
    video: bool,
    focus: Option<gpui::FocusHandle>,
    failed: bool,
    muted: bool,
    awake_until: i64,
    pinned: bool,
    scrubbing: bool,
    hovered: bool,
    cursor_hidden: bool,
    looping: bool,
    held: bool,
    seen: u64,
    rate: f64,
    repeat: bool,
    seek_over: u8,
    seek_hot: Hot,
    level_over: u8,
    vol_hot: Hot,
    still: Option<std::sync::Arc<gpui::RenderImage>>,
    frames: u32,
    frame: Option<std::sync::Arc<(u32, u32, Vec<u8>)>>,
    cuts: Vec<Cut>,
}

type Slot = std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<gpui::RenderImage>>>>;

// One shape of a looping video's frame. `shown` stays up until the worker has the next one ready.
struct Cut {
    key: String,
    shown: Option<std::sync::Arc<gpui::RenderImage>>,
    of: u32,
    making: Option<(Slot, u32)>,
}

// Cropping and halving a 1080p frame takes tens of milliseconds, too long for the frame that draws it.
fn on_worker(job: Box<dyn FnOnce() + Send>) {
    use std::sync::mpsc;
    static JOBS: std::sync::OnceLock<std::sync::Mutex<mpsc::Sender<Box<dyn FnOnce() + Send>>>> = std::sync::OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        for i in 0..2 {
            let rx = rx.clone();
            let _ = std::thread::Builder::new().name(format!("video-cut-{i}")).spawn(move || loop {
                let Ok(job) = rx.lock().expect("video cuts").recv() else { break };
                job();
            });
        }
        std::sync::Mutex::new(tx)
    });
    if let Err(mpsc::SendError(job)) = jobs.lock().expect("video cuts").send(job) {
        job();
    }
}

fn cut_frame(raw: &(u32, u32, Vec<u8>), mask: Option<(f32, &str)>) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let (w, h, bgra) = match mask {
        Some((aspect, fade)) => masked(raw.0, raw.1, &raw.2, aspect, fade),
        None => (raw.0, raw.1, raw.2.clone()),
    };
    let image = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, bgra)?)]).halved_when_drawn());
    // The halves a card or the sidebar draws it at, made here so the frame that shows it finds them done.
    let mut level = 1;
    while w >> level >= 240 && level <= 2 {
        image.mip(0, level);
        level += 1;
    }
    Some(image)
}

// One frame per looping video, kept after its player closes, so it reopens on a picture rather than nothing.
thread_local!(static STILLS: RefCell<Vec<(String, std::sync::Arc<gpui::RenderImage>)>> = Default::default());

pub fn still(url: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let file = gryt_core::files::cache_key(url);
    STILLS.with_borrow(|s| s.iter().find(|(u, _)| *u == file).map(|(_, i)| i.clone()))
}

thread_local!(static CUT: RefCell<Vec<(String, std::sync::Arc<gpui::RenderImage>)>> = Default::default());

// Cover doesn't clip, so the still is cut to the box's shape first, as each frame is.
pub fn still_for(url: &str, aspect: f32) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let key = format!("{}:{aspect:.2}", gryt_core::files::cache_key(url));
    if let Some(cut) = CUT.with_borrow(|c| c.iter().find(|(k, _)| *k == key).map(|(_, i)| i.clone())) {
        return Some(cut);
    }
    let whole = still(url)?;
    let s = whole.size(0);
    let (w, h, bgra) = masked(s.width.0 as u32, s.height.0 as u32, whole.as_bytes(0)?, aspect, "none");
    let cut = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, bgra)?)]));
    CUT.with_borrow_mut(|c| {
        if c.len() >= 8 {
            RETIRED.with_borrow_mut(|r| r.push(c.remove(0).1));
        }
        c.push((key, cut.clone()));
    });
    Some(cut)
}

// The first frame that isn't near black, since clips often open on a fade; any frame after three seconds.
fn keep_still(url: &str, w: u32, h: u32, bgra: &[u8], frames: u32) {
    if still(url).is_some() {
        return;
    }
    let sampled: Vec<u32> = bgra.chunks_exact(4).step_by(97).map(|p| (u32::from(p[0]) + 3 * u32::from(p[1]) + 2 * u32::from(p[2])) / 6).collect();
    if frames < 180 && sampled.iter().sum::<u32>() < 24 * sampled.len().max(1) as u32 {
        return;
    }
    let Some(b) = image::RgbaImage::from_raw(w, h, bgra.to_vec()) else { return };
    STILLS.with_borrow_mut(|s| {
        if s.len() >= 16 {
            RETIRED.with_borrow_mut(|r| r.push(s.remove(0).1));
        }
        s.push((gryt_core::files::cache_key(url), std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(b)]))));
    });
}

thread_local!(static MEDIA: RefCell<HashMap<String, Media>> = Default::default());
thread_local!(static FULL: RefCell<Option<(Attachment, String)>> = Default::default());

static OPENED: LazyLock<std::sync::Mutex<HashMap<String, Option<std::path::PathBuf>>>> = LazyLock::new(Default::default);
fn volume_path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("chat-media-volume"))
}

static VOLUME: LazyLock<AtomicU8> = LazyLock::new(|| {
    let saved = volume_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse().ok());
    AtomicU8::new(saved.unwrap_or(vp::DEFAULT_VOLUME))
});

fn level() -> u8 {
    VOLUME.load(Ordering::Relaxed)
}

fn set_level(v: f64) {
    let v = vp::clamp_volume(v);
    VOLUME.store(v, Ordering::Relaxed);
    if let Some(p) = volume_path() {
        let _ = std::fs::write(p, v.to_string());
    }
}

pub fn any_playing() -> bool {
    MEDIA.with_borrow(|m| m.values().any(|x| x.player.as_ref().is_some_and(Player::playing) || x.seek_hot.moving() || x.vol_hot.moving()))
}

static FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
thread_local!(static RETIRED: RefCell<Vec<std::sync::Arc<gpui::RenderImage>>> = Default::default());

pub fn sweep(window: &mut gpui::Window) {
    for image in RETIRED.with_borrow_mut(std::mem::take) {
        let _ = window.drop_image(image);
    }
    let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
    MEDIA.with_borrow_mut(|m| {
        m.retain(|_, x| {
            let keep = !(x.looping || (cfg!(target_os = "linux") && x.video)) || x.seen + 1 >= frame;
            if !keep {
                RETIRED.with_borrow_mut(|r| r.extend(x.still.take().into_iter().chain(x.cuts.drain(..).filter_map(|c| c.shown))));
            }
            keep
        })
    });
}

// Gryt's rows unmount when the conversation changes, and a removed <audio> or <video> pauses; scrolling away keeps them.
pub fn shown_in(conversation: &str) {
    thread_local!(static SHOWN: RefCell<String> = Default::default());
    if SHOWN.with_borrow_mut(|s| std::mem::replace(s, conversation.to_string()) == conversation) {
        return;
    }
    let full = FULL.with_borrow(|f| f.as_ref().map(|(f, _)| f.file_id.clone()));
    MEDIA.with_borrow_mut(|m| {
        m.retain(|id, x| {
            let keep = x.looping || full.as_deref() == Some(id.as_str());
            if !keep {
                RETIRED.with_borrow_mut(|r| r.extend(x.still.take().into_iter().chain(x.cuts.drain(..).filter_map(|c| c.shown))));
            }
            keep
        })
    });
}

pub fn looping(url: &str, poster: Option<std::sync::Arc<gpui::Image>>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    looping_with(url, poster, None, None, shape)
}

// Paused rather than dropped while `playing` is false, so it keeps its last frame and picks up from there.
pub fn looping_held(url: &str, poster: Option<std::sync::Arc<gpui::Image>>, playing: bool, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    looping_with(url, poster, None, Some(playing), shape)
}

pub fn looping_faded(url: &str, aspect: f32, fade: &str, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    looping_with(url, None, Some((aspect, fade)), None, shape)
}

fn masked(w: u32, h: u32, bgra: &[u8], aspect: f32, fade: &str) -> (u32, u32, Vec<u8>) {
    let (cw, ch) = if w as f32 / h.max(1) as f32 > aspect { (((h as f32 * aspect) as u32).max(1), h) } else { (w, ((w as f32 / aspect) as u32).max(1)) };
    let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in 0..ch {
        let a = gryt_core::card_pattern::fade_alpha(Some(fade), (y as f64 + 0.5) / ch as f64);
        let start = (((y0 + y) * w + x0) * 4) as usize;
        let row = &bgra[start..start + (cw * 4) as usize];
        if a >= 1.0 {
            out.extend_from_slice(row);
            continue;
        }
        for p in row.chunks_exact(4) {
            out.extend_from_slice(&[p[0], p[1], p[2], (p[3] as f64 * a).round() as u8]);
        }
    }
    (cw, ch, out)
}

fn looping_with(url: &str, poster: Option<std::sync::Arc<gpui::Image>>, mask: Option<(f32, &str)>, held: Option<bool>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    // Keyed by the file alone: a box that changes shape, or a URL that's signed again, keeps its player.
    let key = format!("loop:{}:{}", gryt_core::files::cache_key(url), held.is_some());
    let cut = mask.map_or_else(String::new, |(aspect, fade)| format!("{aspect:.3}:{fade}"));
    let playing = held.unwrap_or(true);
    let frame = MEDIA.with_borrow_mut(|all| {
        let m = all.entry(key).or_default();
        m.looping = true;
        m.seen = FRAME.load(Ordering::Relaxed);
        if m.player.is_none() && !m.failed {
            m.player = Player::open_bgra(url);
            m.failed = m.player.is_none();
            if let Some(p) = &m.player {
                p.set_volume(0.0, true);
                p.set_loop(true);
                p.play();
            }
        }
        let p = m.player.as_ref()?;
        if m.held == playing {
            m.held = !playing;
            if playing { p.play() } else { p.pause() }
        }
        if let Some((w, h, bgra)) = p.frame_bgra() {
            m.frames = m.frames.saturating_add(1);
            keep_still(url, w, h, &bgra, m.frames);
            m.frame = Some(std::sync::Arc::new((w, h, bgra)));
        }
        let (newest, raw) = (m.frames, m.frame.clone());
        let at = match m.cuts.iter().position(|c| c.key == cut) {
            Some(at) => at,
            None => {
                if m.cuts.len() >= 4 {
                    RETIRED.with_borrow_mut(|r| r.extend(m.cuts.remove(0).shown));
                }
                m.cuts.push(Cut { key: cut, shown: None, of: 0, making: None });
                m.cuts.len() - 1
            }
        };
        let c = &mut m.cuts[at];
        if let Some((slot, of)) = &c.making {
            let done = slot.lock().expect("video cut").take();
            if let Some(done) = done {
                c.of = *of;
                c.making = None;
                RETIRED.with_borrow_mut(|r| r.extend(c.shown.replace(done)));
            }
        }
        if let (None, true, Some(raw)) = (&c.making, c.of < newest, raw) {
            let slot = Slot::default();
            let (filled, mask) = (slot.clone(), mask.map(|(aspect, fade)| (aspect, fade.to_string())));
            on_worker(Box::new(move || {
                *filled.lock().expect("video cut") = cut_frame(&raw, mask.as_ref().map(|(a, f)| (*a, f.as_str())));
                crate::wake();
            }));
            c.making = Some((slot, newest));
        }
        c.shown.clone()
    });
    match (frame, poster) {
        (Some(f), _) => shape(gpui::img(gpui::ImageSource::Render(f))).object_fit(gpui::ObjectFit::Cover).size_full().into_any_element(),
        (None, Some(image)) => shape(gpui::img(image)).object_fit(gpui::ObjectFit::Cover).size_full().into_any_element(),
        (None, None) => match mask.map_or_else(|| still(url), |(aspect, _)| still_for(url, aspect)) {
            Some(f) => shape(gpui::img(gpui::ImageSource::Render(f))).object_fit(gpui::ObjectFit::Cover).size_full().into_any_element(),
            None => div().size_full().into_any_element(),
        },
    }
}

#[cfg(target_os = "linux")]
pub use crate::mpv_player::available;

#[cfg(not(target_os = "linux"))]
pub fn available() -> bool { true }

fn picture_of(frame: std::sync::Arc<gpui::RenderImage>, radius: f32) -> AnyElement {
    gpui::img(gpui::ImageSource::Render(frame)).object_fit(gpui::ObjectFit::Contain).size_full().rounded(px(radius)).into_any_element()
}

struct Seen {
    state: State,
    time: f64,
    duration: f64,
    buffered: f64,
    shown: bool,
    silent: bool,
    frame: Option<std::sync::Arc<gpui::RenderImage>>,
}

fn look(id: &str) -> Seen {
    MEDIA.with_borrow_mut(|all| {
        let m = all.entry(id.to_string()).or_default();
        if let Some(opened) = m.opening.then(|| OPENED.lock().expect("opened").remove(id)).flatten() {
            m.opening = false;
            let video = m.video;
            start(m, opened.as_deref().and_then(std::path::Path::to_str), video);
        }
        let (status, playing, time, duration) = m.player.as_ref().map_or((Status::Loading, false, 0.0, 0.0), |p| (p.status(), p.playing(), p.time(), p.duration()));
        m.failed |= status == Status::Failed;
        let loaded = m.player.is_some();
        let ended = loaded && !playing && duration > 0.0 && time >= duration - 0.05;
        let state = vp::state(m.failed, loaded || m.opening, ended, m.opening || (loaded && status == Status::Loading), playing);
        let awake = now_ms() < m.awake_until;
        let shown = vp::controls_shown(state, awake, m.pinned, m.scrubbing);
        let hide = vp::cursor_hidden(state, shown, m.hovered);
        if hide && !m.cursor_hidden {
            crate::cursor_hide::until_moved();
        }
        m.cursor_hidden = hide;
        Seen {
            state,
            time,
            duration,
            buffered: m.player.as_ref().map_or(0.0, Player::buffered_end),
            shown,
            silent: m.muted || level() == 0,
            frame: {
                m.seen = FRAME.load(Ordering::Relaxed);
                if let Some(pixels) = m.player.as_ref().and_then(Player::frame_bgra)
                    .and_then(|(w, h, bytes)| image::RgbaImage::from_raw(w, h, bytes)) {
                    let image = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]).halved_when_drawn());
                    RETIRED.with_borrow_mut(|r| r.extend(m.still.replace(image)));
                }
                m.still.clone()
            },
        }
    })
}

fn with(id: &str, f: impl FnOnce(&mut Media)) {
    MEDIA.with_borrow_mut(|all| f(all.entry(id.to_string()).or_default()));
}

fn wake(m: &mut Media) {
    m.awake_until = now_ms() + vp::HIDE_AFTER_MS;
}

fn apply_volume(m: &Media) {
    if let Some(p) = &m.player {
        p.set_volume(f32::from(level()) / 100.0, m.muted);
    }
}

fn start(m: &mut Media, source: Option<&str>, video: bool) {
    m.player = source.and_then(|s| Player::open(s, video));
    m.failed = m.player.is_none();
    apply_volume(m);
    if let Some(p) = &m.player {
        if m.rate > 0.0 {
            p.set_rate(m.rate);
        }
        p.set_loop(m.repeat);
        p.play();
    }
}

fn toggle(id: &str, url: &str, video: bool) {
    if !video {
        MEDIA.with_borrow(|all| {
            for p in all.iter().filter(|(k, m)| k.as_str() != id && !m.video).filter_map(|(_, m)| m.player.as_ref()) {
                p.pause();
            }
        });
    }
    with(id, |m| {
        m.video = video;
        match &m.player {
            None if m.opening => {}
            None => {
                m.failed = false;
                match url.strip_prefix(crate::sealed_files::PREFIX) {
                    Some(file_id) => {
                        m.opening = true;
                        m.video = video;
                        let file_id = file_id.to_string();
                        std::thread::spawn(move || {
                            let path = crate::sealed_files::to_temp(&file_id);
                            OPENED.lock().expect("opened").insert(file_id, path);
                            crate::wake();
                        });
                    }
                    None => start(m, Some(url), video),
                }
            }
            Some(p) if p.playing() => p.pause(),
            Some(p) => {
                if p.duration() > 0.0 && p.time() >= p.duration() - 0.05 {
                    p.seek(0.0);
                }
                p.play();
            }
        }
        wake(m);
    });
}

fn retry(id: &str, url: &str, video: bool) {
    let at = MEDIA.with_borrow(|all| all.get(id).and_then(|m| m.player.as_ref()).map_or(0.0, Player::time));
    with(id, |m| *m = Media { muted: m.muted, rate: m.rate, repeat: m.repeat, ..Default::default() });
    toggle(id, url, video);
    with(id, |m| {
        if let Some(p) = &m.player {
            p.seek(at);
        }
    });
}

fn toggle_mute(id: &str) {
    with(id, |m| {
        if level() == 0 {
            set_level(f64::from(vp::UNMUTE_TO));
            m.muted = false;
        } else {
            m.muted = !m.muted;
        }
        apply_volume(m);
        wake(m);
    });
}

fn fraction(name: &str, x: gpui::Pixels) -> Option<f64> {
    let b = crate::probe::bounds(name)?;
    let w = f32::from(b.size.width);
    (w > 0.0).then(|| (f64::from((f32::from(x) - f32::from(b.origin.x)) / w)).clamp(0.0, 1.0))
}

fn key(id: &str, url: &str, video: bool, e: &gpui::KeyDownEvent) -> bool {
    let m = &e.keystroke.modifiers;
    if m.control || m.alt || m.platform {
        return false;
    }
    match e.keystroke.key.as_str() {
        "space" | "k" => toggle(id, url, video),
        "m" => toggle_mute(id),
        k @ ("left" | "right") => with(id, |m| {
            if let Some(p) = &m.player {
                let step = if k == "left" { -vp::SEEK_STEP } else { vp::SEEK_STEP };
                p.seek((p.time() + step).clamp(0.0, p.duration()));
            }
            wake(m);
        }),
        _ => return false,
    }
    true
}

fn seek_to(id: &str, name: &str, x: gpui::Pixels) {
    let Some(f) = fraction(name, x) else { return };
    with(id, |m| {
        if let Some(p) = &m.player {
            p.seek(f * p.duration());
        }
        wake(m);
    });
}

fn pill(child: impl IntoElement) -> gpui::Div {
    div().px(px(10.0)).py(px(4.0)).rounded_full().bg(rgba(0x00000099)).text_size(px(12.0)).text_color(rgb(0xffffff)).child(child)
}

fn round_button(id: impl Into<gpui::ElementId>, glyph: &'static str, label: &'static str, quiet: bool, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(56.0))
        .rounded(px(t::radius_control()))
        .cursor_pointer()
        .bg(if quiet { rgba(0x00000099) } else { rgb(t::ACCENT_9) })
        .hover(move |d| d.bg(if quiet { rgba(0x000000bf) } else { rgb(t::ACCENT_10) }))
        .aria_label(label)
        .child(icons::icon(glyph, 24.0, if quiet { 0xffffff } else { t::ON_ACCENT }))
        .stop_press().on_release(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            on(this);
            cx.notify();
        }))
        .into_any_element()
}

fn volume_glyph(silent: bool) -> &'static str {
    match () {
        _ if silent => icons::SPEAKER_X_FILL,
        _ if level() < 50 => icons::SPEAKER_LOW_FILL,
        _ => icons::SPEAKER_HIGH_FILL,
    }
}

fn track(name: String, done: f32, behind: f32, thin: bool, on: impl Fn(&str, gpui::Pixels) + Clone + 'static, cx: &mut Context<Client>) -> AnyElement {
    let (n1, n2) = (name.clone(), name.clone());
    let (on1, on2) = (on.clone(), on);
    div()
        .id(gpui::SharedString::from(name.clone()))
        .relative()
        .w_full()
        .h(px(if thin { 3.0 } else { 14.0 }))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(crate::probe::probe(name))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(if thin { 3.0 } else { 4.0 }))
                .rounded_full()
                .bg(rgba(0xffffff47))
                .child(div().absolute().top_0().left_0().h_full().w(gpui::relative(behind)).rounded_full().bg(rgba(0xffffff70)))
                .child(div().absolute().top_0().left_0().h_full().w(gpui::relative(done)).rounded_full().bg(rgb(t::ACCENT_9))),
        )
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            cx.stop_propagation();
            on1(&n1, e.position.x);
            cx.notify();
        }))
        .on_mouse_move(cx.listener(move |_, e: &gpui::MouseMoveEvent, _, cx| {
            if e.pressed_button == Some(MouseButton::Left) {
                on2(&n2, e.position.x);
                cx.notify();
            }
        }))
        .into_any_element()
}

fn toggle_full(file: &Attachment, url: &str, window: &mut gpui::Window) {
    FULL.with_borrow_mut(|f| *f = if f.is_some() { None } else { Some((file.clone(), url.to_string())) });
    window.toggle_fullscreen();
}

pub fn fullscreen(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (file, url) = FULL.with_borrow(Clone::clone)?;
    Some(div().absolute().inset_0().bg(rgb(0x000000)).child(player(&file, url, None, None, false, cx)).into_any_element())
}

pub fn video(file: &Attachment, url: String, poster: Option<String>, large: bool, cx: &mut Context<Client>) -> AnyElement {
    if FULL.with_borrow(|f| f.as_ref().is_some_and(|(f, _)| f.file_id == file.file_id)) {
        let (w, h) = video_box(large, vp::video_ratio(file.width, file.height).unwrap_or(16.0 / 9.0));
        return div().w(px(w)).max_w_full().h(px(h)).rounded(px(t::radius_md())).bg(rgb(0x000000)).into_any_element();
    }
    player(file, url, poster, None, large, cx)
}

pub fn sized(file: &Attachment, url: String, poster: Option<String>, (w, h): (f32, f32), cx: &mut Context<Client>) -> AnyElement {
    player(file, url, poster, Some((w, h)), false, cx)
}

fn player(file: &Attachment, url: String, poster: Option<String>, size: Option<(f32, f32)>, large: bool, cx: &mut Context<Client>) -> AnyElement {
    let id = file.file_id.clone();
    let full = size.is_none() && FULL.with_borrow(|f| f.as_ref().is_some_and(|(f, _)| f.file_id == id));
    let tag = match (full, size) {
        (true, _) => "full:",
        (_, Some(_)) => "box:",
        _ => "",
    };
    let s = look(&id);
    let ratio = vp::video_ratio(file.width, file.height).unwrap_or(16.0 / 9.0);
    let label = vp::media_label(Some(file.name()), file.size);
    let at_start = s.state == State::Idle || (s.state == State::Paused && s.time == 0.0);
    let chrome = !matches!(s.state, State::Idle | State::Error);
    let thin = !s.shown;
    let (i1, i2, i3, i4, i5, i6) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let ih = id.clone();
    let (u1, u2, u3) = (url.clone(), url.clone(), url.clone());
    let pct = |a: f64| if s.duration > 0.0 { (a / s.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let focus = MEDIA.with_borrow_mut(|all| all.entry(id.clone()).or_default().focus.get_or_insert_with(|| cx.focus_handle()).clone());
    let (ik, uk, fk) = (id.clone(), url.clone(), focus.clone());
    let (ff, uf) = (file.clone(), url.clone());
    let (fb, ub) = (file.clone(), url.clone());

    let radius = if full { 0.0 } else if size.is_some() { 12.0 } else { t::radius_md() };
    let picture: AnyElement = match (&s.frame, poster.and_then(|p| crate::images::cache().get(&p))) {
        (Some(f), _) => picture_of(f.clone(), radius),
        (None, Some(p)) => gpui::img(p).size_full().rounded(px(radius)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
        (None, None) => div().size_full().rounded(px(radius)).flex().items_center().justify_center().bg(rgb(t::SURFACE_RAISED)).child(icons::icon(icons::FILM_STRIP_REGULAR, 40.0, t::MUTED)).into_any_element(),
    };

    div()
        .id(gpui::SharedString::from(format!("video:{tag}{id}")))
        .relative()
        .overflow_hidden()
        .bg(rgb(0x000000))
        .when(full, |d| d.size_full())
        .when_some(size, |d, (w, h)| d.w(px(w)).h(px(h)).rounded(px(12.0)))
        .when(!full && size.is_none(), |d| {
            let (w, h) = video_box(large, ratio);
            d.w(px(w)).max_w_full().h(px(h)).rounded(px(t::radius_md()))
        })
        .track_focus(&focus)
        .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, window, cx| {
            let k = e.keystroke.key.as_str();
            let plain = !(e.keystroke.modifiers.control || e.keystroke.modifiers.alt || e.keystroke.modifiers.platform);
            let handled = match k {
                "f" if plain => {
                    toggle_full(&ff, &uf, window);
                    true
                }
                "escape" if full => {
                    toggle_full(&ff, &uf, window);
                    true
                }
                _ => key(&ik, &uk, true, e),
            };
            if handled {
                window.focus(&fk, cx);
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .capture_any_mouse_down(cx.listener({
            let fk = focus.clone();
            move |_, _, window, cx| window.focus(&fk, cx)
        }))
        .child(picture)
        .on_hover(move |over, _, _| with(&ih, |m| m.hovered = *over))
        .on_mouse_move(cx.listener(move |_, _: &gpui::MouseMoveEvent, _, cx| {
            with(&i1, wake);
            cx.notify();
        }))
        .when(chrome, |d| {
            d.on_release(cx.listener(move |_, _, _, cx| {
                toggle(&i2, &u1, true);
                cx.notify();
            }))
        })
        .child(
            div()
                .absolute()
                .top(px(8.0))
                .left(px(8.0))
                .right(px(8.0))
                .flex()
                .justify_between()
                .gap_2()
                .when(chrome && !s.shown, |d| d.invisible())
                .child(label.map(|l| pill(l).truncate().min_w_0()).unwrap_or_else(div))
                .children(chrome.then(|| {
                    pill(div().flex().child(vp::format_time(s.time)).child(div().opacity(0.6).child(format!(" / {}", vp::format_time(s.duration))))).flex_none()
                })),
        )
        .when(chrome && !at_start && !matches!(s.state, State::Loading | State::Ended) && s.shown, |d| {
            let (i, u) = (i3.clone(), u2.clone());
            let playing = s.state == State::Playing;
            d.child(
                div().absolute().inset_0().flex().items_center().justify_center().child(round_button(
                    "video-pause",
                    if playing { icons::PAUSE_FILL } else { icons::PLAY_FILL },
                    if playing { tr("Pause") } else { tr("Play") },
                    true,
                    move |_| toggle(&i, &u, true),
                    cx,
                )),
            )
        })
        .when(at_start || s.state == State::Ended, |d| {
            let (i, u) = (i3.clone(), u2.clone());
            let again = s.state == State::Ended;
            d.child(div().absolute().inset_0().flex().items_center().justify_center().child(round_button(
                "video-play",
                if again { icons::ARROW_COUNTER_CLOCKWISE_BOLD } else { icons::PLAY_FILL },
                if again { tr("Play again") } else { tr("Play video") },
                false,
                move |_| toggle(&i, &u, true),
                cx,
            )))
        })
        .when(s.state == State::Loading, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().child(ui::spinner("video-loading", 40.0))))
        .when(s.state == State::Error, |d| {
            let (i, u) = (i4.clone(), u3.clone());
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .rounded(px(radius))
                    .bg(rgba(0x000000bf))
                    .text_color(rgb(0xffffff))
                    .child(icons::icon(icons::WARNING_CIRCLE_REGULAR, 32.0, 0xffffff))
                    .child(div().text_size(px(t::TEXT_SM)).child(tr("This video couldn\u{2019}t be played.")))
                    .child(ui::button("video-retry", ui::Tone::Neutral, ui::Size::XSmall).child(tr("Try again")).stop_press().on_release(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        retry(&i, &u, true);
                        cx.notify();
                    }))),
            )
        })
        .when(chrome, |d| {
            let (iv, im) = (i5.clone(), i6.clone());
            d.child(
                div()
                    .id("video-volume")
                    .absolute()
                    .right(px(8.0))
                    .bottom(px(32.0))
                    .flex()
                    .items_center()
                    .px_1()
                    .rounded_full()
                    .bg(rgba(0x00000099))
                    .when(!s.shown, |d| d.invisible())
                    .on_hover(cx.listener({
                        let id = iv.clone();
                        move |_, on: &bool, _, _| with(&id, |m| m.pinned = *on)
                    }))
                    .child(
                        ui::icon_button("video-mute", ui::Tone::Ghost, ui::Size::XSmall)
                            .aria_label(if s.silent { tr("Unmute") } else { tr("Mute") })
                            .tooltip(ui::tip(if s.silent { tr("Unmute (M)") } else { tr("Mute (M)") }))
                            .child(icons::icon(volume_glyph(s.silent), 18.0, 0xffffff))
                            .stop_press().on_release(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                toggle_mute(&im);
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(64.0)).pr_2().child(track(
                        format!("video-level:{tag}{iv}"),
                        if s.silent { 0.0 } else { f32::from(level()) / 100.0 },
                        0.0,
                        false,
                        move |name, x| {
                            if let Some(f) = fraction(name, x) {
                                set_level(f * 100.0);
                                with(&iv, |m| {
                                    m.muted = false;
                                    apply_volume(m);
                                });
                            }
                        },
                        cx,
                    )))
                    .child(
                        ui::icon_button("video-full", ui::Tone::Ghost, ui::Size::XSmall)
                            .aria_label(if full { tr("Exit fullscreen") } else { tr("Fullscreen") })
                            .tooltip(ui::tip(if full { tr("Exit fullscreen (F)") } else { tr("Fullscreen (F)") }))
                            .child(icons::icon(if full { icons::CORNERS_IN_FILL } else { icons::CORNERS_OUT_FILL }, 18.0, 0xffffff))
                            .stop_press().on_release(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                toggle_full(&fb, &ub, window);
                                cx.notify();
                            })),
                    ),
            )
            .child({
                let i = i5.clone();
                div()
                    .absolute()
                    .when(thin, |d| d.left_0().right_0().bottom_0())
                    .when(!thin, |d| d.left(px(8.0)).right(px(8.0)).bottom(px(8.0)))
                    .child(track(format!("video-seek:{tag}{i}"), pct(s.time), pct(s.buffered), thin, move |name, x| seek_to(&i, name, x), cx))
            })
        })
        .into_any_element()
}

const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const HOVER_MS: i64 = 150;
const THUMB: f32 = 12.0;

// A CSS `transition: 150ms` on a hover: eased, and a reversal starts from wherever it was.
#[derive(Default, Clone, Copy)]
struct Hot {
    on: bool,
    from: f32,
    since: i64,
}

impl Hot {
    fn value(&self) -> f32 {
        let e = ((now_ms() - self.since) as f32 / HOVER_MS as f32).clamp(0.0, 1.0);
        let to = if self.on { 1.0 } else { 0.0 };
        self.from + (to - self.from) * t::cubic_bezier(0.25, 0.1, 0.25, 1.0, e)
    }

    fn moving(&self) -> bool {
        now_ms() - self.since < HOVER_MS
    }

    fn set(&mut self, on: bool) {
        if on != self.on {
            self.from = self.value();
            self.on = on;
            self.since = now_ms();
        }
    }
}

thread_local!(static MORE: RefCell<(Option<String>, i64)> = Default::default());

fn close_more(_: &Client) {
    MORE.with_borrow_mut(|m| *m = (None, now_ms()));
}

fn toggle_more(id: &str) {
    MORE.with_borrow_mut(|(open, closed)| {
        *open = match open {
            Some(o) if o.as_str() == id => None,
            _ if now_ms() - *closed < 50 => None,
            _ => Some(id.to_string()),
        };
    });
}

fn bits(mask: &mut u8, bit: u8, on: bool) -> bool {
    if on { *mask |= bit } else { *mask &= !bit }
    *mask != 0
}

// A range input's thumb stays inside it, so the value runs over the width less one thumb.
fn thumb_fraction(name: &str, x: gpui::Pixels) -> Option<f64> {
    let b = crate::probe::bounds(name)?;
    let w = f32::from(b.size.width) - THUMB;
    (w > 0.0).then(|| f64::from((f32::from(x) - f32::from(b.origin.x) - THUMB / 2.0) / w).clamp(0.0, 1.0))
}

const WAVE_BARS: usize = 32;

// A voice message's sound wave, filled as far as it has played. A press goes there.
fn wave(id: &str, bars: &[f64], done: f32, on: impl Fn(&str, gpui::Pixels) + 'static, cx: &mut Context<Client>) -> AnyElement {
    let name = format!("audio-wave:{id}");
    // The loudest of each share: all of a long wave's bars don't fit side by side.
    let bars: Vec<f64> = bars.chunks(bars.len().div_ceil(WAVE_BARS).max(1)).map(|share| share.iter().copied().fold(0.0, f64::max)).collect();
    let count = bars.len().max(1) as f32;
    let press = name.clone();
    div()
        .id(gpui::SharedString::from(name.clone()))
        .relative()
        .flex()
        .w_full()
        .h(px(28.0))
        .items_center()
        .justify_between()
        .cursor_pointer()
        .aria_label(tr("Sound wave"))
        .child(crate::probe::probe(name))
        .children(bars.iter().enumerate().map(|(i, level)| {
            let heard = (i as f32 + 0.5) / count <= done;
            div().flex_none().w(px(3.0)).h(px(3.0 + 23.0 * *level as f32)).rounded_full().bg(rgb(if heard { t::ACCENT_9 } else { t::NEUTRAL_8 }))
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            cx.stop_propagation();
            on(&press, e.position.x);
            cx.notify();
        }))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn slider(
    name: String,
    done: f32,
    behind: f32,
    height: f32,
    thumb: bool,
    enabled: bool,
    over: impl Fn(u8, bool) + Clone + 'static,
    on: impl Fn(&str, gpui::Pixels) + Clone + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let press = |name: String, on: Box<dyn Fn(&str, gpui::Pixels)>| {
        move |_: &mut Client, e: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
            cx.stop_propagation();
            on(&name, e.position.x);
            cx.notify();
        }
    };
    let drag = |name: String, on: Box<dyn Fn(&str, gpui::Pixels)>| {
        move |_: &mut Client, e: &gpui::MouseMoveEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
            if e.pressed_button == Some(MouseButton::Left) {
                on(&name, e.position.x);
                cx.notify();
            }
        }
    };
    let hover = |bit: u8, over: Box<dyn Fn(u8, bool)>| {
        move |_: &mut Client, hovered: &bool, _: &mut gpui::Window, cx: &mut Context<Client>| {
            over(bit, *hovered);
            cx.notify();
        }
    };
    let track = t::NEUTRAL_12 << 8;
    div()
        .id(gpui::SharedString::from(name.clone()))
        .relative()
        .flex_none()
        .w_full()
        .h(px(height))
        .when(enabled, |d| d.cursor_pointer())
        .child(crate::probe::probe(name.clone()))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .overflow_hidden()
                .bg(rgba(track | 0x26))
                .child(div().absolute().top_0().bottom_0().left_0().w(gpui::relative(behind.max(done))).rounded_l_full().when(behind.max(done) >= 0.995, |d| d.rounded_r_full()).bg(rgba(track | 0x4d)))
                .child(div().absolute().top_0().bottom_0().left_0().w(gpui::relative(done)).rounded_l_full().when(done >= 0.995, |d| d.rounded_r_full()).bg(rgb(t::ACCENT_9))),
        )
        .child(
            div().absolute().left_0().right(px(THUMB)).top(px(height / 2.0 - THUMB / 2.0)).h(px(THUMB)).child(
                div()
                    .id(gpui::SharedString::from(format!("{name}:thumb")))
                    .absolute()
                    .top_0()
                    .left(gpui::relative(done))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .when(!thumb, |d| d.opacity(0.0))
                    .when(enabled, |d| d.cursor_pointer())
                    .on_hover(cx.listener(hover(2, Box::new(over.clone()))))
                    .on_mouse_down(MouseButton::Left, cx.listener(press(name.clone(), Box::new(on.clone()))))
                    .on_mouse_move(cx.listener(drag(name.clone(), Box::new(on.clone())))),
            ),
        )
        .on_hover(cx.listener(hover(1, Box::new(over))))
        .on_mouse_down(MouseButton::Left, cx.listener(press(name.clone(), Box::new(on.clone()))))
        .on_mouse_move(cx.listener(drag(name, Box::new(on))))
        .into_any_element()
}

fn quiet_button(id: String, glyph: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    let group = gpui::SharedString::from(id.clone());
    div()
        .id(gpui::SharedString::from(id))
        .group(group.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded_full()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_6)))
        .aria_label(label)
        .child(gpui::svg().path(glyph).size(px(18.0)).flex_none().text_color(rgb(t::NEUTRAL_11)).group_hover(group, |s| s.text_color(rgb(t::NEUTRAL_12))))
}

fn clock(seconds: f64, known: bool) -> String {
    if known { vp::format_time(seconds) } else { "\u{2013}:\u{2013}\u{2013}".into() }
}

fn more_menu(file: &Attachment, rate: f64, repeat: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::sidebar_menu::{check_item, item_in, radio_row, rule};
    let id = file.file_id.as_str();
    let trigger = crate::probe::bounds(&format!("audio-more:{id}"))?;
    let (i, name) = (id.to_string(), crate::sealed_files::save_name(file));
    let mut items = vec![
        item_in("audio-more-download", None, tr("Download").into(), t::TEXT, true, close_more, move |this, _, cx| crate::sealed_files::save_as(this, &i, &name, cx), cx),
        rule(),
    ];
    for (n, speed) in SPEEDS.into_iter().enumerate() {
        let i = id.to_string();
        let label = if speed == 1.0 { tr("Normal speed").to_string() } else { format!("{speed}\u{d7}") };
        let now = if rate > 0.0 { rate } else { 1.0 };
        items.push(radio_row(gpui::SharedString::from(format!("audio-speed-{n}")), label, now == speed, move |_| set_rate(&i, speed), cx));
    }
    items.push(rule());
    let i = id.to_string();
    items.push(check_item("audio-more-loop", tr("Loop"), repeat, move |_, on| with(&i, |m| {
        m.repeat = on;
        if let Some(p) = &m.player {
            p.set_loop(on);
        }
    }), cx));
    let spring = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    use gpui::AnimationExt;
    Some(
        gpui::deferred(
            gpui::anchored()
                .attach(trigger, gpui::Anchor::BottomCenter)
                .anchor(gpui::Anchor::TopCenter)
                .offset(gpui::point(px(0.0), px(8.0)))
                .snap_to_window_with_margin(px(8.0))
                .child(
                    div()
                        .id("audio-more-menu")
                        .occlude()
                        .flex()
                        .flex_col()
                        .min_w(px(176.0))
                        .p_2()
                        .rounded(px(t::radius_popup()))
                        .map(crate::ui::glass)
                        .text_color(rgb(t::TEXT))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            close_more(this);
                            cx.notify();
                        }))
                        .children(items)
                        .with_animation("audio-more-in", spring, |d, v| d.opacity(v.clamp(0.0, 1.0))),
                ),
        )
        .with_priority(1)
        .into_any_element(),
    )
}

fn set_rate(id: &str, rate: f64) {
    with(id, |m| {
        m.rate = rate;
        if let Some(p) = &m.player {
            p.set_rate(rate);
        }
    });
}

pub fn audio(file: &Attachment, url: String, large: bool, cx: &mut Context<Client>) -> AnyElement {
    let id = file.file_id.clone();
    let s = look(&id);
    let (seek_k, seek_thumb, vol_k, vol_on, level_thumb, rate, repeat) = MEDIA.with_borrow(|all| {
        all.get(&id).map_or((0.0, false, 0.0, false, false, 0.0, false), |m| {
            (m.seek_hot.value(), m.seek_over != 0, m.vol_hot.value(), m.vol_hot.on, m.level_over != 0, m.rate, m.repeat)
        })
    });
    let voice = file.voice.clone();
    let known = s.duration > 0.0;
    let played = if known { (s.time / s.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let buffered = if known { (s.buffered / s.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let name = format!("audio:{id}");
    let narrow = crate::probe::bounds(&name).is_some_and(|b| f32::from(b.size.width) - 16.0 <= 320.0);
    let open = MORE.with_borrow(|(o, _)| o.as_deref() == Some(id.as_str()));
    let capsule = div()
        .id(gpui::SharedString::from(name.clone()))
        .relative()
        .flex()
        .items_center()
        .gap(px(12.0))
        .h(px(56.0))
        .p(px(8.0))
        .rounded(px(28.0))
        .bg(rgb(t::NEUTRAL_4))
        .text_color(rgb(t::NEUTRAL_11))
        .child(crate::probe::probe(name));
    let capsule = if s.state == State::Error {
        let (i, u) = (id.clone(), url.clone());
        capsule
            .child(div().flex_none().ml(px(12.0)).child(icons::icon(icons::WARNING_CIRCLE_REGULAR, 18.0, t::DANGER_11)))
            .child(div().flex_1().text_size(px(14.0)).text_color(rgb(t::NEUTRAL_12)).child(tr("This file couldn\u{2019}t be played.")))
            .child(
                div()
                    .id(gpui::SharedString::from(format!("audio-retry:{id}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(40.0))
                    .px(px(16.0))
                    .rounded_full()
                    .bg(rgb(t::NEUTRAL_6))
                    .text_color(rgb(t::NEUTRAL_12))
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .child(tr("Try again"))
                    .on_release(cx.listener(move |_, _, _, cx| {
                        retry(&i, &u, false);
                        cx.notify();
                    })),
            )
    } else {
        let (ip, is, il, iv, im) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let playing = s.state == State::Playing;
        let waiting = s.state == State::Loading;
        let u = url.clone();
        let seek = move |name: &str, x: gpui::Pixels| {
            if let Some(f) = thumb_fraction(name, x) {
                with(&il, |m| {
                    if let Some(p) = &m.player {
                        p.seek(f * p.duration());
                    }
                });
            }
        };
        capsule
            .child(
                div()
                    .id(gpui::SharedString::from(format!("audio-play:{id}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(40.0))
                    .rounded_full()
                    .bg(rgb(t::ACCENT_9))
                    .hover(|d| d.bg(rgb(t::ACCENT_10)))
                    .cursor_pointer()
                    .aria_label(if playing || waiting { tr("Pause") } else { tr("Play") })
                    .child(match () {
                        _ if waiting => ui::spinner("audio-wait", 20.0),
                        _ if playing => icons::icon(icons::PAUSE_FILL, 16.0, t::ON_ACCENT),
                        _ => icons::icon(icons::PLAY_FILL, 16.0, t::ON_ACCENT),
                    })
                    .on_release(cx.listener(move |_, _, _, cx| {
                        toggle(&ip, &u, false);
                        cx.notify();
                    })),
            )
            .when(voice.is_none(), |d| d.child(div().flex_none().font_family(t::font_ui_mono()).text_size(px(12.0)).child(vp::format_time(s.time))))
            .child(div().flex_1().min_w(px(0.0)).flex().items_center().child(if let Some(note) = &voice { wave(&id, &note.bars(), played, seek, cx) } else { slider(
                format!("audio-seek:{id}"),
                played,
                buffered,
                4.0 + 2.0 * seek_k,
                seek_thumb,
                known,
                move |bit, on| with(&is, |m| {
                    let any = bits(&mut m.seek_over, bit, on);
                    m.seek_hot.set(any);
                }),
                seek,
                cx,
            ) }))
            .child(div().flex_none().font_family(t::font_ui_mono()).text_size(px(12.0)).child({
                match &voice {
                    Some(_) if s.time > 0.0 => vp::format_time(s.time),
                    Some(note) => vp::format_time(f64::from(note.seconds)),
                    None => clock(s.duration, known),
                }
            }))
            .when(!narrow && voice.is_none(), |d| {
                let (ih, ia) = (iv.clone(), iv.clone());
                d.child(
                    div()
                        .id(gpui::SharedString::from(format!("audio-volume:{iv}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .rounded_full()
                        .when(vol_on, |d| d.bg(rgb(t::NEUTRAL_5)).pr(px(10.0)))
                        .on_hover(cx.listener(move |_, on: &bool, _, cx| {
                            with(&ih, |m| m.vol_hot.set(*on));
                            cx.notify();
                        }))
                        .child(
                            quiet_button(format!("audio-mute:{iv}"), if s.silent { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, if s.silent { tr("Unmute") } else { tr("Mute") })
                                .on_release(cx.listener(move |_, _, _, cx| {
                                    toggle_mute(&im);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div().flex_none().w(px(64.0 * vol_k)).opacity(vol_k).when(vol_on, |d| d.ml(px(4.0))).when(vol_k > 0.0, |d| {
                                let (ib, ic) = (ia.clone(), ia.clone());
                                d.child(slider(
                                    format!("audio-level:{ia}"),
                                    if s.silent { 0.0 } else { f32::from(level()) / 100.0 },
                                    0.0,
                                    4.0,
                                    level_thumb,
                                    true,
                                    move |bit, on| with(&ib, |m| {
                                        bits(&mut m.level_over, bit, on);
                                    }),
                                    move |name, x| {
                                        if let Some(f) = thumb_fraction(name, x) {
                                            set_level(f * 100.0);
                                            with(&ic, |m| {
                                                m.muted = false;
                                                apply_volume(m);
                                            });
                                        }
                                    },
                                    cx,
                                ))
                            }),
                        ),
                )
            })
    };
    let iz = id.clone();
    let capsule = capsule.child(div().relative().flex_none().child(crate::probe::probe(format!("audio-more:{iz}"))).child(
        quiet_button(format!("audio-more-button:{iz}"), icons::DOTS_THREE_BOLD, tr("More")).on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            cx.stop_propagation();
            crate::ui::menu_pressed(e.position);
            toggle_more(&iz);
            cx.notify();
        })),
    ));
    div()
        .flex()
        .flex_col()
        .w(px(if file.voice.is_some() { 340.0 } else if large { 620.0 } else { 480.0 }))
        .max_w_full()
        .min_w(px(if large { 320.0 } else { 260.0 }))
        .children(vp::media_label(Some(file.name()), file.size).filter(|_| file.voice.is_none()).map(|l| div().mb(px(4.0)).truncate().text_size(px(12.0)).text_color(rgb(t::NEUTRAL_11)).child(l)))
        .child(capsule)
        .children(if open { more_menu(file, rate, repeat, cx) } else { None })
        .into_any_element()
}
