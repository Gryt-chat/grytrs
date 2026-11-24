//! `ImageLightbox` on react-motion-lightbox's moves: it opens out of the thumbnail and closes
//! back into it, the pictures sit on a track that drags, flicks and glides, and the one in the
//! middle zooms, pans and pulls down to close.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, img, prelude::*, px, AnyElement, Bounds, Context, MouseButton, Pixels, Window};
use gryt_core::lightbox_track::{self as lt, Track, WheelSwipe};

use crate::theme::{self as t, rgba};
use crate::{icons, images, now_ms, Client, Shared};

const OPEN_MS: f64 = 500.0;
const CLOSE_MS: f64 = 450.0;
/// `FADE`: with no thumbnail to come out of, it fades and grows from 0.96.
const FADE_MS: f64 = 220.0;
/// `EASE_OUT`: `cubic-bezier(0.16, 1, 0.3, 1)`.
const EASE_OUT: [f32; 4] = [0.16, 1.0, 0.3, 1.0];
const RADIUS: f32 = 12.0;
/// The room the toolbar and the thumbnail row take, and either side for the carets.
const TOP: f32 = 68.0;
const BOTTOM: f32 = 96.0;
const SIDE: f32 = 72.0;
const THUMB: f32 = 48.0;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Opening(f64),
    Open,
    Closing(f64),
}

struct Drag {
    from: (f32, f32),
    last: (f32, f32),
    at: f64,
    velocity: (f64, f64),
    moved: bool,
    on_picture: bool,
    /// Locked once it's moved 8px: sideways drags the track, down pulls the picture.
    axis: Option<char>,
    /// Where a zoomed picture was panned to at the press, and whether the drag ran past its edge.
    pan0: (f64, f64),
    over_edge: bool,
}

/// `zs`, `zx`, `zy`: the middle picture's zoom and pan, which pulling borrows too.
#[derive(Clone, Copy)]
struct Zoom {
    s: f64,
    x: f64,
    y: f64,
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    start: Option<f64>,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { s: 1.0, x: 0.0, y: 0.0, from: (1.0, 0.0, 0.0), to: (1.0, 0.0, 0.0), start: None }
    }
}

impl Zoom {
    fn zoomed(&self) -> bool {
        self.s > 1.01
    }

    fn set(&mut self, (s, x, y): (f64, f64, f64)) {
        *self = Zoom { s, x, y, from: (s, x, y), to: (s, x, y), start: None };
    }

    /// On motion's 380/36 spring.
    fn spring_to(&mut self, to: (f64, f64, f64), now: f64) {
        self.from = (self.s, self.x, self.y);
        self.to = to;
        self.start = Some(now);
    }

    fn tick(&mut self, now: f64) -> bool {
        let Some(start) = self.start else { return false };
        let t = (now - start) / 1000.0;
        let one = |a: f64, b: f64, unit: f64| {
            let (d, v, _) = lt::spring((a - b) * unit, 0.0, 380.0, 36.0, t);
            (b + d / unit, d.abs() < 0.5 && v.abs() < 10.0)
        };
        let ((s, rs), (x, rx), (y, ry)) = (one(self.from.0, self.to.0, 1000.0), one(self.from.1, self.to.1, 1.0), one(self.from.2, self.to.2, 1.0));
        if rs && rx && ry {
            self.set(self.to);
            return false;
        }
        (self.s, self.x, self.y) = (s, x, y);
        true
    }
}

struct Motion {
    items: Vec<String>,
    track: Track,
    phase: Phase,
    /// The thumbnail it came out of, and the part of the picture that showed.
    origin: Option<(Bounds<Pixels>, [f64; 4])>,
    drag: Option<Drag>,
    sizes: HashMap<String, (f64, f64)>,
    focus: Option<gpui::FocusHandle>,
    zoom: Zoom,
    wheel: WheelSwipe,
    /// Pulled down to close: the backdrop lightens with it.
    pulling: bool,
    /// The middle picture's size, the box, and the box's centre on the window, from the last frame.
    here: (f64, f64),
    room: (f64, f64),
    centre: (f32, f32),
    last_index: usize,
    /// Where the middle picture was drawn last, to tell a press on it from one on the backdrop.
    shown: Option<Bounds<Pixels>>,
    /// The middle item is a video: a click plays it rather than zooming.
    video_now: bool,
    finished: bool,
}

thread_local!(static M: RefCell<Option<Motion>> = Default::default());

fn ease(t: f64) -> f32 {
    let [a, b, c, d] = EASE_OUT;
    crate::theme::cubic_bezier(a, b, c, d, t.clamp(0.0, 1.0) as f32)
}

fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

/// Its pixels, read off the encoded file's header once.
fn natural(sizes: &mut HashMap<String, (f64, f64)>, url: &str) -> Option<(f64, f64)> {
    if let Some(s) = sizes.get(url) {
        return Some(*s);
    }
    let image = images::cache().get(url)?;
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(image.bytes())).with_guessed_format().ok()?.into_dimensions().ok()?;
    sizes.insert(url.to_string(), (f64::from(w), f64::from(h)));
    Some((f64::from(w), f64::from(h)))
}

/// While it opens, closes or glides, the window draws every frame.
pub fn animating() -> bool {
    M.with_borrow(|m| m.as_ref().is_some_and(|m| m.phase != Phase::Open || m.track.moving() || m.drag.is_some() || m.zoom.start.is_some() || m.pulling))
}

/// The close animation ended: the shell drops the lightbox's state.
pub fn take_finished() -> bool {
    M.with_borrow_mut(|m| {
        let done = m.as_ref().is_some_and(|m| m.finished);
        if done {
            *m = None;
        }
        done
    })
}

pub fn index() -> Option<usize> {
    M.with_borrow(|m| m.as_ref().map(|m| m.track.index))
}

/// The thumbnail an item opens out of and closes into, and the crop it showed: the whole
/// picture, or for a grid tile filling its square, a NaN that asks for its middle at 1:1.
fn origin_of(file_id: &str) -> Option<(Bounds<Pixels>, [f64; 4])> {
    if let Some(b) = crate::probe::bounds(&format!("thumb:{file_id}")) {
        return Some((b, [0.0, 0.0, 1.0, 1.0]));
    }
    crate::probe::bounds(&format!("thumb-fill:{file_id}")).map(|b| (b, [f64::NAN; 4]))
}

/// Esc, the close button or a press on the backdrop: it goes back into its thumbnail.
pub fn close() {
    M.with_borrow_mut(|m| {
        if let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) {
            m.zoom.set((1.0, 0.0, 0.0));
            m.pulling = false;
            m.origin = m.items.get(m.track.index).and_then(|f| origin_of(f));
            m.phase = Phase::Closing(now_ms() as f64);
        }
    });
}

pub fn go(step: i8, offsets: &dyn Fn(usize) -> (f64, f64)) {
    M.with_borrow_mut(|m| {
        if let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) {
            m.track.go(step, now_ms() as f64, offsets);
        }
    });
}

/// Opening and closing end by the clock, so a key that comes before the next frame sees it open.
fn advance(m: &mut Motion, now: f64) {
    m.phase = match m.phase {
        Phase::Opening(s) if now - s >= if m.origin.is_some() { OPEN_MS } else { FADE_MS } => Phase::Open,
        Phase::Closing(s) if now - s >= if m.origin.is_some() { CLOSE_MS } else { FADE_MS } => {
            m.finished = true;
            m.phase
        }
        p => p,
    };
}

/// The wheel and a pinch zoom straight to `s` around the pointer, with no spring.
fn zoom_at(m: &mut Motion, s: f64, at: gpui::Point<Pixels>) {
    if s <= 1.0 {
        m.zoom.set((1.0, 0.0, 0.0));
        return;
    }
    let point = (f64::from(f32::from(at.x) - m.centre.0), f64::from(f32::from(at.y) - m.centre.1));
    let (x, y) = lt::zoom_around(m.zoom.s, (m.zoom.x, m.zoom.y), s, point);
    let (x, y) = lt::clamp_pan(s, x, y, m.here, m.room);
    m.zoom.set((s, x, y));
}

pub fn render(view: &Shared, window: &mut Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.lightbox.is_empty() {
        M.with_borrow_mut(|m| *m = None);
        return None;
    }
    let now = now_ms() as f64;
    let size = window.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    let (bw, bh) = ((vw - 2.0 * SIDE).max(80.0), (vh - TOP - BOTTOM).max(80.0));
    let (cx0, cy0) = (vw / 2.0, TOP + bh / 2.0);
    // A staged file is a path on this machine, opened before it's sent.
    let urls: Vec<String> = view.lightbox.iter().map(|f| if f.starts_with('/') { f.clone() } else { view.file_url(f, false).unwrap_or_default() }).collect();
    // Each item's attachment, from the chat it was opened in: a video's size and poster.
    let files: Vec<Option<gryt_core::protocol::Attachment>> = view
        .lightbox
        .iter()
        .map(|id| view.messages.iter().flat_map(|m| m.files()).find(|a| &a.file_id == id).cloned())
        .collect();
    let is_video = |i: usize| files[i].as_ref().is_some_and(|a| a.mime.as_deref().unwrap_or("").starts_with("video/"));

    M.with_borrow_mut(|m| {
        if m.as_ref().is_none_or(|m| m.items != view.lightbox) {
            let at = view.lightbox_at.min(view.lightbox.len() - 1);
            let origin = origin_of(&view.lightbox[at]);
            *m = Some(Motion {
                items: view.lightbox.clone(),
                track: Track::new(view.lightbox.len(), at),
                phase: Phase::Opening(now),
                origin,
                drag: None,
                sizes: HashMap::new(),
                focus: None,
                shown: None,
                video_now: false,
                finished: false,
                zoom: Zoom::default(),
                wheel: WheelSwipe::default(),
                pulling: false,
                here: (1.0, 1.0),
                room: (1.0, 1.0),
                centre: (0.0, 0.0),
                last_index: at,
            });
        }
    });

    // Every slide's size in the box, which also gives the track its stops.
    let fitted: Vec<(f64, f64)> = M.with_borrow_mut(|m| {
        let m = m.as_mut().expect("just made");
        urls.iter()
            .enumerate()
            .map(|(i, u)| {
                let video = files[i].as_ref().filter(|_| is_video(i)).and_then(|a| Some((f64::from(a.width?), f64::from(a.height?))));
                let (w, h, known) = video.or_else(|| natural(&mut m.sizes, u)).map_or((16.0, 9.0, false), |(w, h)| (w, h, true));
                lt::fit(f64::from(bw), f64::from(bh), w, h, known)
            })
            .collect()
    });
    let widths: Vec<f64> = fitted.iter().map(|f| f.0).collect();
    let offsets = move |i: usize| lt::offsets(&widths, i);

    let (index, x, phase, origin, many, n, focus, zoom, pulling) = M.with_borrow_mut(|m| {
        let m = m.as_mut().expect("just made");
        m.track.tick(now, &offsets);
        m.wheel.tick(now, &mut m.track, &offsets);
        m.zoom.tick(now);
        if m.pulling && m.zoom.start.is_none() && m.drag.is_none() {
            m.pulling = false;
        }
        // A new picture in the middle starts unzoomed.
        if m.track.index != m.last_index {
            m.last_index = m.track.index;
            m.zoom.set((1.0, 0.0, 0.0));
        }
        let (w, h) = fitted[m.track.index];
        m.video_now = is_video(m.track.index);
        (m.here, m.room, m.centre) = ((w, h), (f64::from(bw), f64::from(bh)), (cx0, cy0));
        advance(m, now);
        let focus = m.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        (m.track.index, m.track.x as f32, m.phase, m.origin, m.track.many(), m.track.n, focus, m.zoom, m.pulling)
    });
    if !focus.is_focused(window) {
        window.focus(&focus, cx);
    }
    // Asked here, since the shell checks before this frame has made the lightbox's state.
    if animating() {
        window.request_animation_frame();
    }

    // How far open it is, 0 to 1.
    let p = match phase {
        Phase::Opening(s) => ease((now - s) / if origin.is_some() { OPEN_MS } else { FADE_MS }),
        Phase::Open => 1.0,
        Phase::Closing(s) => 1.0 - ease((now - s) / if origin.is_some() { CLOSE_MS } else { FADE_MS }),
    };
    let (next_off, prev_off) = offsets(index);

    let slide = |k: i32, cx: &mut Context<Client>| -> Option<AnyElement> {
        let i = ((index as i32 + k).rem_euclid(n as i32)) as usize;
        let (w, h) = fitted[i];
        let (w, h) = (w as f32, h as f32);
        let shift = match k {
            1 => next_off as f32,
            -1 => -(prev_off as f32),
            _ => 0.0,
        };
        let (left, top) = (cx0 + x + shift - w / 2.0, cy0 - h / 2.0);
        // A video shows its poster until it's the one in the middle.
        let still = if is_video(i) { files[i].as_ref().filter(|a| a.has_thumbnail).and_then(|a| view.file_url(&a.file_id, true)) } else { Some(urls[i].clone()) };
        let picture = still.and_then(|u| images::cache().get(&u)).map(|image| img(image).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element());
        let picture = picture.unwrap_or_else(|| div().size_full().bg(rgba(0xffffff14)).into_any_element());
        let el = match (k, origin) {
            // Out of the thumbnail: the box runs from the thumbnail to its place, and the picture
            // inside from the crop that showed to the whole of it.
            (0, Some((b, crop))) if p < 1.0 => {
                let crop = if crop[0].is_nan() {
                    let (nw, nh) = M.with_borrow(|m| m.as_ref().and_then(|m| m.sizes.get(&urls[i]).copied())).unwrap_or((w as f64, h as f64));
                    let tw = f64::from(f32::from(b.size.width));
                    let th = f64::from(f32::from(b.size.height));
                    lt::crop_of(nw, nh, (0.5, 0.5), 1.0, tw / th.max(1.0))
                } else {
                    crop
                };
                let (tl, tt, tw, th) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
                let scale0 = tw / (crop[2] as f32 * w);
                let (iw, ih) = (lerp(w * scale0, w, p), lerp(h * scale0, h, p));
                div()
                    .absolute()
                    .left(px(lerp(tl, left, p)))
                    .top(px(lerp(tt, top, p)))
                    .w(px(lerp(tw, w, p)))
                    .h(px(lerp(th, h, p)))
                    .overflow_hidden()
                    .rounded(px(RADIUS))
                    .child(
                        div()
                            .absolute()
                            .left(px(-(crop[0] as f32) * iw * (1.0 - p)))
                            .top(px(-(crop[1] as f32) * ih * (1.0 - p)))
                            .w(px(iw))
                            .h(px(ih))
                            .child(picture),
                    )
                    .into_any_element()
            }
            #[cfg(target_os = "macos")]
            (0, _) if phase == Phase::Open && is_video(i) && !pulling => {
                let file = files[i].clone().expect("a video has its attachment");
                let poster = file.has_thumbnail.then(|| view.file_url(&file.file_id, true)).flatten();
                div().absolute().left(px(left)).top(px(top)).child(crate::media_player::sized(&file, urls[i].clone(), poster, (w, h), cx)).into_any_element()
            }
            (0, _) if phase == Phase::Open && (zoom.zoomed() || pulling || zoom.start.is_some()) => {
                let (zw, zh) = (w * zoom.s as f32, h * zoom.s as f32);
                let (zl, zt) = (cx0 + x - zw / 2.0 + zoom.x as f32, cy0 - zh / 2.0 + zoom.y as f32);
                let pic = div().absolute().w(px(zw)).h(px(zh)).overflow_hidden().rounded(px(RADIUS)).child(picture);
                if pulling {
                    pic.left(px(zl)).top(px(zt)).into_any_element()
                } else {
                    // Zoomed in, it's cut off at the box.
                    let (bl, btop) = (cx0 - bw / 2.0, TOP);
                    div().absolute().left(px(bl)).top(px(btop)).w(px(bw)).h(px(bh)).overflow_hidden().child(pic.left(px(zl - bl)).top(px(zt - btop))).into_any_element()
                }
            }
            _ => {
                let grow = if k == 0 && origin.is_none() { lerp(0.96, 1.0, p) } else { 1.0 };
                div()
                    .absolute()
                    .left(px(cx0 + x + shift - w * grow / 2.0))
                    .top(px(cy0 - h * grow / 2.0))
                    .w(px(w * grow))
                    .h(px(h * grow))
                    .overflow_hidden()
                    .rounded(px(RADIUS))
                    .when(k == 0 && origin.is_none(), |d| d.opacity(p))
                    // The neighbours only show once it's fully open.
                    .when(k != 0, |d| d.opacity(if phase == Phase::Open { 1.0 } else { 0.0 }))
                    .child(picture)
                    .into_any_element()
            }
        };
        if k == 0 {
            M.with_borrow_mut(|m| {
                if let Some(m) = m.as_mut() {
                    m.shown = Some(Bounds::new(gpui::point(px(left), px(top)), gpui::size(px(w), px(h))));
                }
            });
        }
        Some(el)
    };

    let chrome = |d: gpui::Div| d.opacity(if phase == Phase::Open { 1.0 } else { p });
    let thumbs = many.then(|| {
        chrome(div())
            .absolute()
            .bottom(px(16.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .gap_2()
            .children(urls.iter().enumerate().map(|(i, u)| {
                let on = i == index;
                let o = offsets.clone();
                div()
                    .id(("lightbox-thumb", i))
                    .size(px(THUMB))
                    .flex_none()
                    .overflow_hidden()
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .border_2()
                    .border_color(if on { rgba(0xffffffff) } else { rgba(0x00000000) })
                    .opacity(if on { 1.0 } else { 0.55 })
                    .children(images::cache().get(u).map(|image| img(image).size_full().object_fit(gpui::ObjectFit::Cover)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        M.with_borrow_mut(|m| {
                            if let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) {
                                m.track.show(i, now_ms() as f64, &o);
                            }
                        });
                        cx.notify();
                    }))
            }))
    });

    let (o_move, o_up, o_key, o_wheel) = (offsets.clone(), offsets.clone(), offsets.clone(), offsets.clone());
    let caret = |id: &'static str, glyph: &'static str, step: i8, cx: &mut Context<Client>| {
        let o = offsets.clone();
        crate::chat::rml_button(id, glyph, cx).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            go(step, &o);
            cx.notify();
        }))
    };

    Some(
        div()
            .id("lightbox")
            .absolute()
            .inset_0()
            // Nothing under it sees a press, or the chat's video player would take focus and the keys.
            .occlude()
            .track_focus(&focus)
            // --rml-backdrop, faded in with the opening.
            .bg(rgba(0x06070a00 | (240.0 * p * if pulling { 1.0 - (zoom.y.abs() as f32 / (bh * 0.6)).min(1.0) * 0.8 } else { 1.0 }) as u32))
            .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                let k = e.keystroke.key.as_str();
                let pan = match k {
                    "left" => Some((lt::KEY_PAN, 0.0)),
                    "right" => Some((-lt::KEY_PAN, 0.0)),
                    "up" => Some((0.0, lt::KEY_PAN)),
                    "down" => Some((0.0, -lt::KEY_PAN)),
                    _ => None,
                };
                let handled = M.with_borrow_mut(|m| {
                    let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) else { return k == "escape" };
                    let now = now_ms() as f64;
                    match (k, pan) {
                        ("escape", _) => return true,
                        ("+" | "=", _) if !m.zoom.zoomed() => {
                            let (x, y) = lt::clamp_pan(lt::CLICK_ZOOM, 0.0, 0.0, m.here, m.room);
                            m.zoom.spring_to((lt::CLICK_ZOOM, x, y), now);
                        }
                        ("-", _) => m.zoom.spring_to((1.0, 0.0, 0.0), now),
                        (_, Some((dx, dy))) if m.zoom.zoomed() => {
                            let (x, y) = lt::clamp_pan(m.zoom.s, m.zoom.x + dx, m.zoom.y + dy, m.here, m.room);
                            m.zoom.spring_to((m.zoom.s, x, y), now);
                        }
                        ("left", _) => m.track.go(-1, now, &o_key),
                        ("right", _) => m.track.go(1, now, &o_key),
                        _ => return false,
                    }
                    true
                });
                if k == "escape" {
                    close();
                }
                if handled {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                let at = (f32::from(e.position.x), f32::from(e.position.y));
                M.with_borrow_mut(|m| {
                    let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) else { return };
                    let on_picture = m.shown.is_some_and(|b| b.contains(&e.position)) || m.zoom.zoomed();
                    let pan0 = (m.zoom.x, m.zoom.y);
                    m.drag = Some(Drag { from: at, last: at, at: now_ms() as f64, velocity: (0.0, 0.0), moved: false, on_picture, axis: None, pan0, over_edge: false });
                });
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |_, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let at = (f32::from(e.position.x), f32::from(e.position.y));
                M.with_borrow_mut(|m| {
                    let Some(m) = m.as_mut() else { return };
                    let Some(d) = m.drag.as_mut() else { return };
                    let t = now_ms() as f64;
                    if t > d.at {
                        let secs = (t - d.at) / 1000.0;
                        d.velocity = (
                            0.6 * f64::from(at.0 - d.last.0) / secs + 0.4 * d.velocity.0,
                            0.6 * f64::from(at.1 - d.last.1) / secs + 0.4 * d.velocity.1,
                        );
                    }
                    d.last = at;
                    d.at = t;
                    let (dx, dy) = (f64::from(at.0 - d.from.0), f64::from(at.1 - d.from.1));
                    d.moved |= dx.abs().max(dy.abs()) > 4.0;
                    if m.zoom.zoomed() && !m.pulling {
                        // Zoomed in, a drag pans; past the edge, the rest drags the track.
                        let want = d.pan0.0 + dx;
                        let (x, y) = lt::clamp_pan(m.zoom.s, want, d.pan0.1 + dy, m.here, m.room);
                        m.zoom.set((m.zoom.s, x, y));
                        let over = want - x;
                        if over != 0.0 && !d.over_edge {
                            d.over_edge = true;
                            m.track.pan_start();
                        }
                        if d.over_edge {
                            m.track.pan(over, &o_move);
                        }
                        return;
                    }
                    if d.axis.is_none() {
                        if dx.abs().max(dy.abs()) < 8.0 {
                            return;
                        }
                        d.axis = Some(if dy.abs() > dx.abs() { 'y' } else { 'x' });
                        if d.axis == Some('x') {
                            m.track.pan_start();
                        }
                    }
                    if d.axis == Some('y') {
                        // `pull`: it follows the pointer and shrinks to three quarters at the box's height.
                        let p = (dy.abs() / m.room.1.max(1.0)).min(1.0);
                        m.pulling = true;
                        m.zoom.set((1.0 - p * 0.25, 0.0, dy));
                    } else {
                        m.track.pan(dx, &o_move);
                    }
                });
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseUpEvent, _, cx| {
                let mut shut = false;
                M.with_borrow_mut(|m| {
                    let Some(m) = m.as_mut() else { return };
                    let Some(d) = m.drag.take() else { return };
                    let now = now_ms() as f64;
                    if d.over_edge {
                        m.track.pan_end(d.velocity.0, now, &o_up);
                    } else if d.axis == Some('y') {
                        let dy = f64::from(d.last.1 - d.from.1);
                        if dy.abs() > lt::DISMISS || d.velocity.1.abs() > lt::DISMISS_SPEED {
                            shut = true;
                        } else {
                            m.zoom.spring_to((1.0, 0.0, 0.0), now);
                        }
                    } else if d.axis == Some('x') {
                        m.track.pan_end(d.velocity.0, now, &o_up);
                    } else if !d.moved && !m.zoom.zoomed() && !d.on_picture {
                        shut = true;
                    } else if !d.moved && m.video_now {
                    } else if !d.moved {
                        // `toggleZoom`: in 2.5x around the click, or back out.
                        if m.zoom.zoomed() {
                            m.zoom.spring_to((1.0, 0.0, 0.0), now);
                        } else {
                            let point = (f64::from(f32::from(e.position.x) - m.centre.0), f64::from(f32::from(e.position.y) - m.centre.1));
                            let (x, y) = lt::zoom_around(m.zoom.s, (m.zoom.x, m.zoom.y), lt::CLICK_ZOOM, point);
                            let (x, y) = lt::clamp_pan(lt::CLICK_ZOOM, x, y, m.here, m.room);
                            m.zoom.spring_to((lt::CLICK_ZOOM, x, y), now);
                        }
                    }
                });
                if shut {
                    close();
                }
                cx.notify();
            }))
            .on_scroll(cx.listener(move |_, e: &gpui::ScrollEvent, _, cx| {
                // Browser deltas: positive is right and down, which is GPUI's the other way round.
                let d = e.delta.pixel_delta(px(16.0));
                let (dx, dy) = (-f64::from(f32::from(d.x)), -f64::from(f32::from(d.y)));
                M.with_borrow_mut(|m| {
                    let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) else { return };
                    let now = now_ms() as f64;
                    if e.modifiers.control {
                        zoom_at(m, lt::wheel_zoom(m.zoom.s, dy), e.position);
                    } else if !m.wheel.wheel(dx, dy, e.modifiers.shift, now, &mut m.track, &o_wheel) && m.zoom.zoomed() {
                        let (x, y) = lt::clamp_pan(m.zoom.s, m.zoom.x, m.zoom.y - dy, m.here, m.room);
                        m.zoom.set((m.zoom.s, x, y));
                    }
                });
                cx.stop_propagation();
                cx.notify();
            }))
            .on_pinch(|e: &gpui::PinchEvent, window, _| {
                M.with_borrow_mut(|m| {
                    if let Some(m) = m.as_mut().map(|m| {
                        advance(m, now_ms() as f64);
                        m
                    }).filter(|m| m.phase == Phase::Open) {
                        let s = (m.zoom.s * (1.0 + f64::from(e.delta))).clamp(1.0, lt::MAX_ZOOM);
                        zoom_at(m, s, e.position);
                    }
                });
                window.refresh();
            })
            .children(if many { vec![slide(-1, cx), slide(1, cx)] } else { vec![] }.into_iter().flatten())
            .children(slide(0, cx))
            .child(
                chrome(div())
                    .absolute()
                    .top_4()
                    .left_4()
                    .right_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_size(px(t::TEXT_SM)).text_color(rgba(0xffffff8c)).child(if many { format!("{} / {}", index + 1, n) } else { String::new() }))
                    .children(urls.get(index).cloned().filter(|u| !u.is_empty()).map(|u| {
                        crate::chat::rml_button("lightbox-save", icons::CLOUD_ARROW_DOWN_FILL, cx).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            crate::sealed_files::open_url(cx, &u);
                        }))
                    }))
                    .child(crate::chat::rml_button("lightbox-close", icons::X_BOLD, cx).on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                        close();
                        cx.notify();
                    }))),
            )
            .children(many.then(|| chrome(div()).absolute().left_4().top(px(cy0 - 18.0)).child(caret("lightbox-prev", icons::CARET_LEFT_BOLD, -1, cx))))
            .children(many.then(|| chrome(div()).absolute().right_4().top(px(cy0 - 18.0)).child(caret("lightbox-next", icons::CARET_RIGHT_BOLD, 1, cx))))
            .children(thumbs)
            .into_any_element(),
    )
}
