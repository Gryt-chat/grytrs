//! `ChatMediaPlayer` and `@gryt/ui`'s `VideoPlayer` in a chat message, over `avplayer`. macOS
//! only so far: elsewhere the attachment stays a file card.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::protocol::Attachment;
use gryt_core::video_player::{self as vp, State};

use crate::avplayer::{Player, Status};
use crate::theme::{rgb, rgba};
use crate::{icons, now_ms, theme as t, ui, Client};

/// The web player is as wide as the 480px single picture.
const WIDTH: f32 = 480.0;

#[derive(Default)]
struct Media {
    player: Option<Player>,
    /// A DM's file being fetched and opened before it can play (`useSealedVideo`).
    opening: bool,
    video: bool,
    focus: Option<gpui::FocusHandle>,
    failed: bool,
    muted: bool,
    awake_until: i64,
    pinned: bool,
    scrubbing: bool,
    /// A card's video avatar or banner: muted, looping, and dropped once it isn't drawn.
    looping: bool,
    /// The frame it was last drawn in.
    seen: u64,
    /// Its latest frame as an image, which can be rounded where a surface can't.
    still: Option<std::sync::Arc<gpui::RenderImage>>,
}

thread_local!(static MEDIA: RefCell<HashMap<String, Media>> = Default::default());
// The video filling the window, if one is: its file and address.
thread_local!(static FULL: RefCell<Option<(Attachment, String)>> = Default::default());

/// Opened DM files, by id, handed back from the thread that opened them.
static OPENED: LazyLock<std::sync::Mutex<HashMap<String, Option<std::path::PathBuf>>>> = LazyLock::new(Default::default);

fn volume_path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("chat-media-volume"))
}

/// `chatMediaVolume`: one level for every player, kept between runs.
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

/// While anything plays, the window draws every frame.
pub fn any_playing() -> bool {
    MEDIA.with_borrow(|m| m.values().any(|x| x.player.as_ref().is_some_and(Player::playing)))
}

static FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
// Frames replaced last frame, released from GPUI's atlas once they're off screen.
thread_local!(static RETIRED: RefCell<Vec<std::sync::Arc<gpui::RenderImage>>> = Default::default());

/// Each frame, before drawing: replaced frames are released, and a looping video not drawn last
/// frame has gone with its card.
pub fn sweep(window: &mut gpui::Window) {
    for image in RETIRED.with_borrow_mut(std::mem::take) {
        let _ = window.drop_image(image);
    }
    let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
    MEDIA.with_borrow_mut(|m| {
        m.retain(|_, x| {
            let keep = !x.looping || x.seen + 1 >= frame;
            if !keep {
                RETIRED.with_borrow_mut(|r| r.extend(x.still.take()));
            }
            keep
        })
    });
}

/// `CardVideo`: plays `url` muted and looped, filling its box, with `poster` until it starts.
/// `shape` rounds it, since each frame is drawn as an image.
pub fn looping(url: &str, poster: Option<std::sync::Arc<gpui::Image>>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    looping_with(url, poster, None, shape)
}

/// A banner video on a card coloured whole: each frame cut to the banner's `aspect` and faded by
/// `fade`, as `mask-image: var(--fade)` does on the web card.
pub fn looping_faded(url: &str, aspect: f32, fade: &str, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    looping_with(url, None, Some((aspect, fade)), shape)
}

/// Centre-cuts a BGRA frame to `aspect` and scales each row's alpha by the fade at that height.
fn masked(w: u32, h: u32, bgra: Vec<u8>, aspect: f32, fade: &str) -> (u32, u32, Vec<u8>) {
    let (cw, ch) = if w as f32 / h.max(1) as f32 > aspect { (((h as f32 * aspect) as u32).max(1), h) } else { (w, ((w as f32 / aspect) as u32).max(1)) };
    let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in 0..ch {
        let a = gryt_core::card_pattern::fade_alpha(Some(fade), (y as f64 + 0.5) / ch as f64);
        let start = (((y0 + y) * w + x0) * 4) as usize;
        for p in bgra[start..start + (cw * 4) as usize].chunks_exact(4) {
            out.extend_from_slice(&[p[0], p[1], p[2], (p[3] as f64 * a).round() as u8]);
        }
    }
    (cw, ch, out)
}

fn looping_with(url: &str, poster: Option<std::sync::Arc<gpui::Image>>, mask: Option<(f32, &str)>, shape: impl Fn(gpui::Img) -> gpui::Img) -> AnyElement {
    let key = format!("loop:{url}:{mask:?}");
    let frame = MEDIA.with_borrow_mut(|all| {
        let m = all.entry(key).or_default();
        m.looping = true;
        m.seen = FRAME.load(Ordering::Relaxed);
        if m.player.is_none() && !m.failed {
            m.player = Player::open_bgra(url);
            m.failed = m.player.is_none();
            if let Some(p) = &m.player {
                p.set_volume(0.0, true);
                p.play();
            }
        }
        let p = m.player.as_ref()?;
        if !p.playing() && p.duration() > 0.0 && p.time() >= p.duration() - 0.05 {
            p.seek(0.0);
            p.play();
        }
        let image = p
            .frame_bgra()
            .map(|(w, h, bgra)| match mask {
                Some((aspect, fade)) => masked(w, h, bgra, aspect, fade),
                None => (w, h, bgra),
            })
            .and_then(|(w, h, bgra)| image::RgbaImage::from_raw(w, h, bgra)).map(|b| std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(b)])));
        if let Some(image) = image {
            RETIRED.with_borrow_mut(|r| r.extend(m.still.replace(image)));
        }
        m.still.clone()
    });
    match (frame, poster) {
        (Some(f), _) => shape(gpui::img(gpui::ImageSource::Render(f))).object_fit(gpui::ObjectFit::Cover).size_full().into_any_element(),
        (None, Some(image)) => shape(gpui::img(image)).object_fit(gpui::ObjectFit::Cover).size_full().into_any_element(),
        (None, None) => div().size_full().into_any_element(),
    }
}

struct Seen {
    state: State,
    time: f64,
    duration: f64,
    buffered: f64,
    shown: bool,
    silent: bool,
    frame: Option<gpui::SurfaceSource>,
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
        Seen {
            state,
            time,
            duration,
            buffered: m.player.as_ref().map_or(0.0, Player::buffered_end),
            shown: vp::controls_shown(state, awake, m.pinned, m.scrubbing),
            silent: m.muted || level() == 0,
            frame: m.player.as_ref().and_then(Player::frame).map(gpui::SurfaceSource::Surface),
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

/// Opens and plays it, or fails when there's nothing to open.
fn start(m: &mut Media, source: Option<&str>, video: bool) {
    m.player = source.and_then(|s| Player::open(s, video));
    m.failed = m.player.is_none();
    apply_volume(m);
    if let Some(p) = &m.player {
        p.play();
    }
}

/// `togglePlay`: start it, play it again from the top, or flip it. A DM's file is fetched and
/// opened first, on its own thread.
fn toggle(id: &str, url: &str, video: bool) {
    with(id, |m| {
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

/// `retry`: from the same spot, playing.
fn retry(id: &str, url: &str, video: bool) {
    let at = MEDIA.with_borrow(|all| all.get(id).and_then(|m| m.player.as_ref()).map_or(0.0, Player::time));
    with(id, |m| *m = Media { muted: m.muted, ..Default::default() });
    toggle(id, url, video);
    with(id, |m| {
        if let Some(p) = &m.player {
            p.seek(at);
        }
    });
}

/// `toggleMute`: from 0 it turns up rather than staying silent.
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

/// `onKeyDown`: space or K plays and pauses, the arrows jump `SEEK_STEP`, M mutes.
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
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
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

/// A track that seeks or sets the level where it's pressed and dragged.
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

/// `toggleFullscreen`: the window goes fullscreen with this video filling it, or back.
fn toggle_full(file: &Attachment, url: &str, window: &mut gpui::Window) {
    FULL.with_borrow_mut(|f| *f = if f.is_some() { None } else { Some((file.clone(), url.to_string())) });
    window.toggle_fullscreen();
}

/// The fullscreen player, drawn last over the whole window.
pub fn fullscreen(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (file, url) = FULL.with_borrow(Clone::clone)?;
    Some(div().absolute().inset_0().bg(rgb(0x000000)).child(player(&file, url, None, None, cx)).into_any_element())
}

/// `MessageAttachment`'s video: the `VideoPlayer` in the chat's 480px box. While it fills the
/// window, the box here stays black.
pub fn video(file: &Attachment, url: String, poster: Option<String>, cx: &mut Context<Client>) -> AnyElement {
    if FULL.with_borrow(|f| f.as_ref().is_some_and(|(f, _)| f.file_id == file.file_id)) {
        let ratio = vp::video_ratio(file.width, file.height).unwrap_or(16.0 / 9.0);
        return div().w(px(WIDTH)).max_w_full().h(px(WIDTH / ratio)).rounded(px(t::radius_md())).bg(rgb(0x000000)).into_any_element();
    }
    player(file, url, poster, None, cx)
}

/// The lightbox's video, at the slide's size, as `renderVideo` draws `VideoPlayer autoLoad`.
pub fn sized(file: &Attachment, url: String, poster: Option<String>, (w, h): (f32, f32), cx: &mut Context<Client>) -> AnyElement {
    player(file, url, poster, Some((w, h)), cx)
}

/// `size`: the box, with `Some` for the lightbox's slide. Filling the window is `FULL`.
fn player(file: &Attachment, url: String, poster: Option<String>, size: Option<(f32, f32)>, cx: &mut Context<Client>) -> AnyElement {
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
    let (u1, u2, u3) = (url.clone(), url.clone(), url.clone());
    let pct = |a: f64| if s.duration > 0.0 { (a / s.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let focus = MEDIA.with_borrow_mut(|all| all.entry(id.clone()).or_default().focus.get_or_insert_with(|| cx.focus_handle()).clone());
    let (ik, uk, fk) = (id.clone(), url.clone(), focus.clone());
    let (ff, uf) = (file.clone(), url.clone());
    let (fb, ub) = (file.clone(), url.clone());

    let picture: AnyElement = match (&s.frame, poster) {
        (Some(f), _) => gpui::surface(f.clone()).size_full().into_any_element(),
        (None, Some(p)) => gpui::img(p).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
        (None, None) => div().size_full().flex().items_center().justify_center().bg(rgb(t::SURFACE_RAISED)).child(icons::icon(icons::FILM_STRIP_REGULAR, 40.0, t::MUTED)).into_any_element(),
    };

    div()
        .id(gpui::SharedString::from(format!("video:{tag}{id}")))
        .relative()
        .overflow_hidden()
        .bg(rgb(0x000000))
        .when(full, |d| d.size_full())
        .when_some(size, |d, (w, h)| d.w(px(w)).h(px(h)).rounded(px(12.0)))
        .when(!full && size.is_none(), |d| d.w(px(WIDTH)).max_w_full().h(px(WIDTH / ratio)).rounded(px(t::radius_md())))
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
        .on_mouse_move(cx.listener(move |_, _: &gpui::MouseMoveEvent, _, cx| {
            with(&i1, wake);
            cx.notify();
        }))
        // The surface: a press anywhere else plays or pauses.
        .when(chrome, |d| {
            d.on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
                    if playing { "Pause" } else { "Play" },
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
                if again { "Play again" } else { "Play video" },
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
                    .bg(rgba(0x000000bf))
                    .text_color(rgb(0xffffff))
                    .child(icons::icon(icons::WARNING_CIRCLE_REGULAR, 32.0, 0xffffff))
                    .child(div().text_size(px(t::TEXT_SM)).child("This video couldn\u{2019}t be played."))
                    .child(ui::button("video-retry", ui::Tone::Neutral, ui::Size::XSmall).child("Try again").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
                            .aria_label(if s.silent { "Unmute" } else { "Mute" })
                            .tooltip(ui::tip(if s.silent { "Unmute (M)" } else { "Mute (M)" }))
                            .child(icons::icon(volume_glyph(s.silent), 18.0, 0xffffff))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
                            .aria_label(if full { "Exit fullscreen" } else { "Fullscreen" })
                            .tooltip(ui::tip(if full { "Exit fullscreen (F)" } else { "Fullscreen (F)" }))
                            .child(icons::icon(if full { icons::CORNERS_IN_FILL } else { icons::CORNERS_OUT_FILL }, 18.0, 0xffffff))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, window, cx| {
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

/// `ChatAudio`: the name above a bar. Gryt draws the browser's own `<audio controls>`.
pub fn audio(file: &Attachment, url: String, cx: &mut Context<Client>) -> AnyElement {
    let id = file.file_id.clone();
    let s = look(&id);
    let (i1, i2, i3) = (id.clone(), id.clone(), id.clone());
    let playing = s.state == State::Playing;
    let pct = |a: f64| if s.duration > 0.0 { (a / s.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w(px(340.0))
        .max_w_full()
        .children(vp::media_label(Some(file.name()), file.size).map(|l| div().truncate().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(l)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_full()
                .bg(rgb(t::NEUTRAL_3))
                .child(
                    ui::icon_button(gpui::SharedString::from(format!("audio-play:{id}")), ui::Tone::Ghost, ui::Size::XSmall)
                        .aria_label(if playing { "Pause" } else { "Play" })
                        .child(icons::icon(if playing { icons::PAUSE_FILL } else { icons::PLAY_FILL }, 16.0, t::TEXT))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                            toggle(&i1, &url, false);
                            cx.notify();
                        })),
                )
                .child(div().flex_none().text_size(px(12.0)).text_color(rgb(t::MUTED)).child(format!("{} / {}", vp::format_time(s.time), vp::format_time(s.duration))))
                .child(div().flex_1().child(track(format!("audio-seek:{i2}"), pct(s.time), pct(s.buffered), false, move |name, x| seek_to(&i2, name, x), cx)))
                .child(
                    ui::icon_button(gpui::SharedString::from(format!("audio-mute:{id}")), ui::Tone::Ghost, ui::Size::XSmall)
                        .aria_label(if s.silent { "Unmute" } else { "Mute" })
                        .child(icons::icon(volume_glyph(s.silent), 16.0, t::TEXT))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                            toggle_mute(&i3);
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}
