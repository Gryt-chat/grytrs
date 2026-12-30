use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use gryt_core::spring::{Preset, Spring};
use crate::theme::{rgb};
use gryt_core::debug_overlay as dbg;

use crate::{icons, theme as t, Client, Shared};

pub static SHOW_ADVANCED: AtomicBool = AtomicBool::new(false);
pub static SHOW_MIC: AtomicBool = AtomicBool::new(false);
pub static SHOW_VIDEO: AtomicBool = AtomicBool::new(false);
pub static SHOW_PEER_LATENCY: AtomicBool = AtomicBool::new(true);

pub fn advanced_page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let shown = SHOW_ADVANCED.load(Ordering::Relaxed);
    let mut page = crate::user_settings::container()
        .child(crate::user_settings::plain_heading(dbg::ADVANCED_TITLE))
        .child(crate::user_settings::toggle("show-advanced", dbg::SHOW_ADVANCED, dbg::SHOW_ADVANCED_TEXT, shown, |_, on| crate::prefs::set(&SHOW_ADVANCED, on), cx));
    if shown {
        page = page.child(crate::latency_panel::panel(c, cx));
        let kbps = (c.bitrate / 1000).max(0) as u32;
        let (min, max, step) = dbg::VOICE_QUALITY_RANGE;
        page = page
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(crate::user_settings::group(dbg::voice_quality_title(kbps), dbg::VOICE_QUALITY_TEXT).child(crate::display::slider(
                "voice-quality",
                kbps,
                min,
                max,
                step,
                |c, v| {
                    c.set_bitrate(v as i32 * 1000);
                    crate::user_store_file::set("voiceBitrateKbps", serde_json::json!(v));
                },
                cx,
            )))
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(div().text_color(rgb(t::MUTED)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(dbg::DIAGNOSTICS))
            .child(crate::user_settings::toggle("show-peer-latency", dbg::SHOW_PEER_LATENCY, dbg::SHOW_PEER_LATENCY_TEXT, SHOW_PEER_LATENCY.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_PEER_LATENCY, on), cx))
            .child(crate::user_settings::toggle("show-mic-overlay", dbg::SHOW_MIC_OVERLAY, dbg::SHOW_MIC_OVERLAY_TEXT, SHOW_MIC.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_MIC, on), cx))
            .child(crate::user_settings::toggle("show-video-overlay", dbg::SHOW_VIDEO_OVERLAY, dbg::SHOW_VIDEO_OVERLAY_TEXT, SHOW_VIDEO.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_VIDEO, on), cx));
    }
    page.into_any_element()
}

fn section(title: impl Into<gpui::SharedString>, lines: Vec<AnyElement>) -> gpui::Div {
    div()
        .mb(px(8.0))
        .child(div().text_color(rgb(t::SECONDARY_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).child(title.into()))
        .child(div().ml(px(8.0)).text_size(px(11.0)).flex().flex_col().children(lines))
}

fn line(text: impl Into<gpui::SharedString>) -> AnyElement {
    div().child(text.into()).into_any_element()
}

fn dot(on: bool) -> gpui::Div {
    div().size(px(8.0)).rounded_full().bg(rgb(if on { t::SUCCESS_11 } else { t::DANGER_11 }))
}

fn frame(icon: &'static str, title: &'static str, on: bool, status: String) -> gpui::Div {
    div()
        .w(px(WIDTH))
        .p(px(12.0))
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_7))
        .bg(t::rgba(t::NEUTRAL_A3))
        .backdrop_blur(px(12.0))
        .shadow_md()
        .text_color(rgb(t::NEUTRAL_12))
        .font_family(t::font_mono())
        .text_size(px(12.0))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .gap(px(8.0))
                .mb(px(8.0))
                .pb(px(6.0))
                .border_b_1()
                .border_color(rgb(t::NEUTRAL_7))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(rgb(t::SUCCESS_11))
                        .font_family(t::font_mono_semibold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(icons::icon(icon, 16.0, t::SUCCESS_11))
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(4.0))
                        .text_size(px(10.0))
                        .text_color(rgb(t::NEUTRAL_9))
                        .child(div().flex_none().child(icons::icon(icons::DOTS_SIX_VERTICAL_FILL, 12.0, t::NEUTRAL_9)))
                        .child(dot(on).flex_none())
                        .child(div().min_w_0().child(status)),
                ),
        )
}

fn or_dash(v: Option<f64>, unit: &str, decimals: usize) -> String {
    v.map_or("\u{2014}".to_string(), |v| format!("{v:.decimals$}{unit}"))
}

pub fn video(view: &Shared, window: &mut Window) -> Option<AnyElement> {
    if !SHOW_VIDEO.load(Ordering::Relaxed) {
        hidden("video");
        return None;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let (sending, inbound) = {
        let s = crate::video_send::verb("stats");
        let sending = s.get("sharing").and_then(serde_json::Value::as_bool).unwrap_or(false).then_some(s);
        let inbound: Vec<crate::video_receive::StreamStats> = crate::video_receive::shown().into_iter().filter_map(crate::video_receive::stats_of).collect();
        (sending, inbound)
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let (sending, inbound): (Option<serde_json::Value>, Vec<()>) = (None, Vec::new());
    let connected = view.voice_state == gryt_core::voice_lifecycle::Connection::Connected;
    let has_video = sending.is_some() || !inbound.is_empty();
    let encoder = if cfg!(target_os = "macos") { "VideoToolbox" } else { "Media Foundation" };
    let active = connected && has_video;
    let mut panel = frame(icons::CAMERA_FILL, dbg::VIDEO_TITLE, active, dbg::status(active, dbg::video_status(connected, has_video))).child(section(
        "Connection:",
        vec![
            line(format!("RTT: {}", dbg::ms(connected.then(crate::call_stats::rtt).flatten()))),
            line(if crate::video_receive::THROUGH_WEB.load(std::sync::atomic::Ordering::Relaxed) { "Path: WebSocket through the web server" } else { "Path: UDP to the SFU (Gryt's own transport)" }),
            line(format!("State: {}", format!("{:?}", view.voice_state).to_lowercase())),
        ],
    ));
    if let Some(s) = sending {
        let num = |k: &str| s.get(k).and_then(serde_json::Value::as_f64);
        panel = panel.child(section(
            "Outbound #1:",
            vec![
                line("Codec: H.264"),
                line(format!("FPS: {}", or_dash(num("fps"), "", 0))),
                line(format!("Bitrate: {}", or_dash(num("kbps"), " kbps", 1))),
                line(format!("Target: {}", or_dash(num("targetKbps"), " kbps", 0))),
                line(format!("Encode: {}", or_dash(num("encodeMs"), " ms/frame avg", 2))),
                line(format!("Dropped: {}", or_dash(num("dropped"), "", 0))),
                line(format!("Encoder: {encoder}")),
            ],
        ));
    }
    #[cfg(any(windows, target_os = "macos"))]
    for (i, s) in inbound.iter().enumerate() {
        panel = panel.child(section(
            format!("Inbound #{}:", i + 1),
            vec![
                line("Codec: H.264"),
                line(format!("Resolution: {}x{}", s.width, s.height)),
                line(format!("FPS: {:.0}", s.fps)),
                line(format!("Bitrate: {:.1} kbps", s.kbps)),
                line(format!("Decode: {:.2} ms/frame avg", s.decode_ms)),
                line(format!("Behind the sender: {}", or_dash(s.shown_ms.map(f64::from), " ms", 0))),
                line(format!("Freezes: {}", s.freezes)),
                line(format!("Decoder: {}", if cfg!(target_os = "macos") { "VideoToolbox" } else { "software" })),
            ],
        ));
    }
    Some(float("video", 680.0, panel, window))
}

pub fn mic(view: &Shared, c: &Client, window: &mut Window) -> Option<AnyElement> {
    if !SHOW_MIC.load(Ordering::Relaxed) {
        hidden("mic");
        return None;
    }
    let in_call = view.in_voice.is_some();
    let level = view.members.iter().find(|m| m.id == view.me).map_or(0.0, |m| f64::from(m.level) * 100.0);
    let (muted, deafened) = (view.muted, view.deafened);
    let gate = c.audio.noise_gate;
    let sending = dbg::transmitting(level, gate, muted, deafened);
    let bar = match dbg::volume_level(level) {
        dbg::Level::Hot => t::DANGER_9,
        dbg::Level::Warm => t::WARNING_9,
        dbg::Level::Low => t::SUCCESS_9,
    };
    let with_dot = |label: &'static str, on: bool| div().flex().items_center().gap(px(4.0)).child(label).child(dot(on)).child(dbg::yes_no(on)).into_any_element();
    let panel = frame(icons::MICROPHONE_FILL, dbg::MIC_TITLE, in_call, dbg::status(in_call, &format!("{:?}", view.voice_state).to_lowercase()))
        .child(section("Audio Levels:", vec![line(format!("Processed: {level:.1}%")), line(format!("dB: {}", dbg::db(level)))]))
        .child(section(
            "Settings:",
            vec![
                line(format!("Volume: {}%", c.audio.volume.round())),
                line(format!("Noise Gate: {}%", gate.round())),
                line(format!("Muted: {}", dbg::yes_no(muted))),
                line(format!("Deafened: {}", dbg::yes_no(deafened))),
            ],
        ))
        .child(section("Status:", vec![with_dot("Transmitting:", sending), with_dot("Stream Active:", in_call), line(format!("Engine: {}", view.engine))]))
        .child(
            div()
                .mt(px(8.0))
                .child(div().text_color(rgb(t::SECONDARY_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).mb(px(4.0)).child("Level:"))
                .child(div().w_full().h(px(8.0)).rounded(px(4.0)).overflow_hidden().bg(rgb(t::NEUTRAL_7)).child(div().h_full().w(gpui::relative((level.min(100.0) / 100.0) as f32)).bg(rgb(bar))))
                .child(div().flex().justify_end().mt(px(2.0)).text_size(px(10.0)).text_color(rgb(t::NEUTRAL_9)).child(format!("{level:.1}%"))),
        )
        .child(
            div().mt(px(12.0)).child(section(
                "Latency:",
                vec![
                    line(format!("Socket RTT: {}", dbg::whole_ms(view.latency_ms.map(|v| v as f64)))),
                    line(format!("Voice RTT: {}", dbg::ms(crate::call_stats::rtt()))),
                ],
            )),
        );
    Some(float("mic", 340.0, panel, window))
}

const WIDTH: f32 = 320.0;
const TOP: f32 = 10.0;
// Gryt's panel: drag, dragElastic 0.2, dragMomentum, and the spring 300/10 its transition names.
const POP: Preset = Preset { stiffness: 300.0, damping: 10.0, mass: 1.0 };
// What motion gives inertia's edge bounce when dragElastic is set.
const EDGE: Preset = Preset { stiffness: 200.0, damping: 40.0, mass: 1.0 };
const ELASTIC: f32 = 0.2;
const POWER: f32 = 0.8;
const TIME_CONSTANT: f32 = 750.0;
const THRESHOLD: f32 = 3.0;
const FADE_MS: f32 = 300.0;
// Gryt's panel scale at rest, under whileHover and under whileDrag; it enters from 0.8.
const SCALES: [f64; 3] = [1.0, 1.02, 1.05];

#[derive(Clone, Copy)]
enum Motion {
    Glide { amp: f32, target: f32, start: i64 },
    Spring { spring: Spring, start: i64 },
}

#[derive(Clone, Copy, Default)]
struct Axis {
    value: f32,
    motion: Option<Motion>,
}

impl Axis {
    fn spring_to(&mut self, to: f32, velocity: f32, preset: Preset, now: i64) {
        let mut spring = Spring::new(f64::from(self.value), preset);
        spring.velocity = f64::from(velocity);
        spring.set_target(f64::from(to));
        self.motion = Some(Motion::Spring { spring, start: now });
    }

    fn fling(&mut self, velocity: f32, bounds: (f32, f32), now: i64) {
        let amp = POWER * velocity;
        self.motion = Some(Motion::Glide { amp, target: self.value + amp, start: now });
        self.step(bounds, now);
    }

    fn shift(&mut self, by: i64) {
        match &mut self.motion {
            Some(Motion::Glide { start, .. } | Motion::Spring { start, .. }) => *start += by,
            None => {}
        }
    }

    // Motion's inertia: an exponential glide that hands over to a spring on the frame it crosses an edge.
    fn step(&mut self, (min, max): (f32, f32), now: i64) {
        match self.motion {
            None => {}
            Some(Motion::Glide { amp, target, start }) => {
                let t = (now - start) as f32;
                let at = |t: f32| target - amp * (-t / TIME_CONSTANT).exp();
                if gryt_core::spring::reduced() {
                    self.value = target.clamp(min, max);
                    self.motion = None;
                    return;
                }
                if (amp * (-t / TIME_CONSTANT).exp()).abs() <= 1.0 {
                    self.value = target;
                    self.motion = None;
                } else {
                    self.value = at(t);
                }
                if self.value < min || self.value > max {
                    let edge = if (min - self.value).abs() < (max - self.value).abs() { min } else { max };
                    let back = (t - 5.0).max(0.0);
                    let v = if t > back { (self.value - at(back)) / (t - back) * 1000.0 } else { 0.0 };
                    self.spring_to(edge, v, EDGE, now);
                }
            }
            Some(Motion::Spring { spring, start }) => {
                let (x, v) = spring.at((now - start) as f64 / 1000.0);
                if (x - spring.target).abs() <= 1.0 && v.abs() <= 10.0 {
                    self.value = spring.target as f32;
                    self.motion = None;
                } else {
                    self.value = x as f32;
                }
            }
        }
    }
}

fn elastic(raw: f32, (min, max): (f32, f32)) -> f32 {
    if raw < min {
        min + (raw - min) * ELASTIC
    } else if raw > max {
        max + (raw - max) * ELASTIC
    } else {
        raw
    }
}

// Motion's pan velocity: the last point against the newest one more than 100ms older.
fn velocity(points: &[(i64, f32, f32)]) -> (f32, f32) {
    let Some(&(last_t, lx, ly)) = points.last() else { return (0.0, 0.0) };
    if points.len() < 2 {
        return (0.0, 0.0);
    }
    let mut pick = points[0];
    for p in points.iter().rev() {
        pick = *p;
        if last_t - p.0 > 100 {
            break;
        }
    }
    if pick == points[0] && points.len() > 2 && last_t - pick.0 > 200 {
        pick = points[1];
    }
    let dt = (last_t - pick.0) as f32 / 1000.0;
    if dt == 0.0 {
        return (0.0, 0.0);
    }
    ((lx - pick.1) / dt, (ly - pick.2) / dt)
}

struct Grab {
    at: (f32, f32),
    from: (f32, f32),
    dragging: bool,
    points: Vec<(i64, f32, f32)>,
    since: i64,
}

struct Panel {
    x: Axis,
    y: Axis,
    home: Option<f32>,
    room: Option<(f32, f32)>,
    size: (f32, f32),
    shown: i64,
    grab: Option<Grab>,
    hovered: bool,
    lift: Spring,
    grow: Spring,
    lift_at: i64,
}

impl Panel {
    fn new(now: i64) -> Panel {
        Panel {
            x: Axis::default(),
            y: Axis { value: TOP, motion: None },
            home: None,
            room: None,
            size: (WIDTH, 0.0),
            shown: now,
            grab: None,
            hovered: false,
            lift: Spring::new(0.0, POP),
            grow: {
                let mut s = Spring::new(0.8, POP);
                s.set_target(SCALES[0]);
                s
            },
            lift_at: now,
        }
    }

    fn bounds(&self) -> ((f32, f32), (f32, f32)) {
        let (w, h) = self.room.unwrap_or((0.0, 0.0));
        ((0.0, (w - self.size.0).max(0.0)), (0.0, (h - self.size.1).max(0.0)))
    }

    fn lift_to(&mut self, now: i64) {
        let want = if self.grab.as_ref().is_some_and(|g| g.dragging) { 2.0 } else if self.hovered { 1.0 } else { 0.0 };
        if self.lift.target != want {
            let t = (now - self.lift_at) as f64 / 1000.0;
            (self.lift.value, self.lift.velocity) = self.lift.at(t);
            (self.grow.value, self.grow.velocity) = self.grow.at(t);
            self.lift.set_target(want);
            self.grow.set_target(SCALES[want as usize]);
            self.lift_at = now;
        }
    }

    fn moved(&mut self, pos: (f32, f32), now: i64) {
        let (bx, by) = self.bounds();
        let Some(g) = self.grab.as_mut() else { return };
        g.points.push((now, pos.0, pos.1));
        let (dx, dy) = (pos.0 - g.at.0, pos.1 - g.at.1);
        if !g.dragging && dx.hypot(dy) >= THRESHOLD {
            g.dragging = true;
            self.x.motion = None;
            self.y.motion = None;
        }
        if g.dragging {
            self.x.value = elastic(g.from.0 + dx, bx);
            self.y.value = elastic(g.from.1 + dy, by);
        }
        self.lift_to(now);
    }

    fn released(&mut self, now: i64) {
        let Some(g) = self.grab.take() else { return };
        let (bx, by) = self.bounds();
        if g.dragging {
            let (vx, vy) = velocity(&g.points);
            self.x.fling(vx, bx, now);
            self.y.fling(vy, by, now);
        } else {
            // A click that never became a drag lets a running glide carry on.
            self.x.shift(now - g.since);
            self.y.shift(now - g.since);
        }
        self.lift_to(now);
    }
}

thread_local! {
    static PANELS: RefCell<HashMap<&'static str, Panel>> = RefCell::new(HashMap::new());
}

fn with_panel<R>(key: &'static str, f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    PANELS.with_borrow_mut(|m| m.get_mut(key).map(f))
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

// Rest, hover and drag shadows from Gryt's panel, blended by the lift spring, which can overshoot.
fn shadow(lift: f32) -> gpui::BoxShadow {
    let stops = [(4.0, 12.0, 0xb3c8ff29u32), (6.0, 16.0, 0xbcd0ff37), (8.0, 24.0, 0xc9d9ff4c)];
    let lift = lift.clamp(0.0, 2.5);
    let i = (lift.floor() as usize).min(1);
    let k = lift - i as f32;
    let (a, b) = (stops[i], stops[i + 1]);
    let (ca, cb) = (t::rgba(a.2), t::rgba(b.2));
    let colour = gpui::Rgba { r: mix(ca.r, cb.r, k), g: mix(ca.g, cb.g, k), b: mix(ca.b, cb.b, k), a: mix(ca.a, cb.a, k).clamp(0.0, 1.0) };
    gpui::BoxShadow { color: colour.into(), offset: gpui::point(px(0.0), px(mix(a.0, b.0, k))), blur_radius: px(mix(a.1, b.1, k).max(0.0)), spread_radius: px(0.0), inset: false }
}

// Gryt unmounts a hidden panel, so showing it again starts it at home with a fresh entrance.
fn hidden(key: &'static str) {
    PANELS.with_borrow_mut(|m| m.remove(key));
}

fn float(key: &'static str, inset: f32, panel: gpui::Div, window: &mut Window) -> AnyElement {
    let now = crate::now_ms();
    let drawn = crate::probe::bounds(&format!("debug-{key}")).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    let (left, top, opacity, lift, grow, busy) = PANELS.with_borrow_mut(|m| {
        let p = m.entry(key).or_insert_with(|| Panel::new(now));
        if let Some(size) = drawn {
            p.size = size;
        }
        if let Some((w, _)) = p.room {
            let home = w - inset;
            match p.home {
                None => p.x.value = home,
                // A resize retargets Gryt's animate x, so x springs home and y stays put.
                Some(old) if old != home => p.x.spring_to(home, 0.0, POP, now),
                _ => {}
            }
            p.home = Some(home);
        }
        if p.grab.is_none() {
            let (bx, by) = p.bounds();
            p.x.step(bx, now);
            p.y.step(by, now);
        }
        let (lift, lv) = p.lift.at((now - p.lift_at) as f64 / 1000.0);
        let (grow, gv) = p.grow.at((now - p.lift_at) as f64 / 1000.0);
        let fade = ((now - p.shown) as f32 / FADE_MS).min(1.0);
        let opacity = if gryt_core::spring::reduced() { 1.0 } else { t::motion_ease_in_out(fade) };
        let busy = p.grab.is_some() || p.x.motion.is_some() || p.y.motion.is_some() || lv != 0.0 || gv != 0.0 || fade < 1.0;
        (p.x.value, p.y.value, opacity, lift as f32, grow as f32, busy)
    });
    if busy {
        window.request_animation_frame();
    }
    let room = gpui::canvas(
        move |bounds, window, _| {
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let first = with_panel(key, |p| p.room.replace(size).is_none()).unwrap_or(false);
            if first {
                window.refresh();
            }
        },
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, _| {
                if phase == gpui::DispatchPhase::Bubble && with_panel(key, |p| p.grab.is_some()) == Some(true) {
                    with_panel(key, |p| p.moved((f32::from(e.position.x), f32::from(e.position.y)), crate::now_ms()));
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, window, _| {
                if phase == gpui::DispatchPhase::Bubble && e.button == gpui::MouseButton::Left && with_panel(key, |p| p.grab.is_some()) == Some(true) {
                    with_panel(key, |p| p.released(crate::now_ms()));
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .inset_0();
    let panel = panel
        .id(key)
        .occlude()
        .cursor_grab()
        .absolute()
        .left(px(left))
        .top(px(top))
        .opacity(opacity)
        .shadow(vec![shadow(lift)])
        .child(crate::probe::probe(format!("debug-{key}")))
        .on_hover(move |hovered, window, _| {
            let hovered = *hovered;
            with_panel(key, |p| {
                p.hovered = hovered;
                p.lift_to(crate::now_ms());
            });
            window.refresh();
        })
        .on_mouse_down(gpui::MouseButton::Left, move |e, window, _| {
            let pos = (f32::from(e.position.x), f32::from(e.position.y));
            let now = crate::now_ms();
            with_panel(key, |p| {
                p.grab = Some(Grab { at: pos, from: (p.x.value, p.y.value), dragging: false, points: vec![(now, pos.0, pos.1)], since: now });
            });
            window.refresh();
        });
    div().absolute().inset_0().child(room).child(crate::ui::scaled(grow, panel)).into_any_element()
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    #[test]
    fn a_drag_past_the_edge_gives_a_fifth_of_the_overshoot() {
        assert_eq!(elastic(-50.0, (0.0, 100.0)), -10.0);
        assert_eq!(elastic(150.0, (0.0, 100.0)), 110.0);
        assert_eq!(elastic(40.0, (0.0, 100.0)), 40.0);
    }

    #[test]
    fn velocity_reads_the_last_100ms_and_skips_a_stale_press() {
        assert_eq!(velocity(&[(0, 0.0, 0.0), (50, 50.0, 0.0), (100, 100.0, 0.0)]), (1000.0, 0.0));
        let held = [(0, 0.0, 0.0), (1000, 0.0, 0.0), (1050, 50.0, 0.0)];
        assert_eq!(velocity(&held), (1000.0, 0.0));
    }

    #[test]
    fn a_fling_glides_eight_tenths_of_its_speed_and_bounces_off_an_edge() {
        let mut a = Axis { value: 100.0, motion: None };
        a.fling(500.0, (0.0, 1000.0), 0);
        for t in (16..=6000).step_by(16) {
            a.step((0.0, 1000.0), t);
        }
        assert!(a.motion.is_none() && (a.value - 500.0).abs() < 1.01, "{}", a.value);
        let mut b = Axis { value: 900.0, motion: None };
        b.fling(1000.0, (0.0, 1000.0), 0);
        let mut peak: f32 = 0.0;
        for t in (16..=6000).step_by(16) {
            b.step((0.0, 1000.0), t);
            peak = peak.max(b.value);
        }
        assert!(peak > 1000.0 && b.value == 1000.0 && b.motion.is_none());
    }
}
