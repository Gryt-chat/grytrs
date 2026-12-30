use gryt_core::lang::{msg, tr};
use gryt_core::trf;
use gpui::{div, prelude::*, px, relative, AnyElement, Bounds, Context, MouseButton, Pixels};
use crate::ui::Release;
use crate::theme::{rgb};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use gryt_core::spring::{Preset, Spring, SLIDER};

use crate::{theme as t, Client};

static CHAT_FONT: AtomicU32 = AtomicU32::new(16);
static EMOJI_SIZE: AtomicU32 = AtomicU32::new(64);
static UI_SCALE: AtomicU32 = AtomicU32::new(100);

pub fn ui_scale() -> f32 {
    UI_SCALE.load(Ordering::Relaxed) as f32 / 100.0
}

fn save_scale(write: impl FnOnce(&mut gryt_core::theme::settings::ThemeSettings) -> (&'static str, String)) {
    let mut t = crate::local_store::theme();
    let (key, value) = write(&mut t);
    crate::local_store::set_item(key, value);
    UI_SCALE.store((t.ui_scale * 100.0).round() as u32, Ordering::Relaxed);
}

pub fn zoom_key(e: &gpui::KeyDownEvent) -> bool {
    let m = &e.keystroke.modifiers;
    if !(m.control || m.platform) {
        return false;
    }
    match e.keystroke.key.as_str() {
        "=" | "+" => save_scale(|t| t.zoom_in()),
        "-" => save_scale(|t| t.zoom_out()),
        "0" => save_scale(|t| t.reset_zoom()),
        _ => return false,
    }
    true
}

// A picture behind the whole window, kept on this device only and never in the theme.
static BACKGROUND: Mutex<Option<(Option<String>, u32)>> = Mutex::new(None);

fn with_background<R>(f: impl FnOnce(&mut (Option<String>, u32)) -> R) -> R {
    let mut held = BACKGROUND.lock().expect("background picture");
    let b = held.get_or_insert_with(|| {
        let store = crate::user_store_file::read();
        let path = store.get("backgroundPicture", serde_json::Value::Null).as_str().map(str::to_string);
        (path, store.get("backgroundPictureOpacity", 10.into()).as_u64().unwrap_or(10).min(100) as u32)
    });
    f(b)
}

pub fn background_picture() -> Option<(std::path::PathBuf, f32)> {
    with_background(|(path, opacity)| path.clone().map(|p| (p.into(), *opacity as f32 / 100.0)))
}

fn set_background(path: Option<String>) {
    crate::user_store_file::set("backgroundPicture", path.clone().map_or(serde_json::Value::Null, Into::into));
    with_background(|b| b.0 = path);
}

// A 5K picture takes seconds to load on every start, and the glass blurs it anyway.
fn shrink_picture(path: &std::path::Path) -> Option<std::path::PathBuf> {
    const LONG_SIDE: u32 = 2560;
    let picture = crate::images::decode(&std::fs::read(path).ok()?)?;
    if picture.width().max(picture.height()) <= LONG_SIDE {
        return None;
    }
    let dir = std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("background");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(path.file_stem()?).with_extension("jpg");
    let small = picture.resize(LONG_SIDE, LONG_SIDE, image::imageops::FilterType::Lanczos3).to_rgb8();
    small.save_with_format(&out, image::ImageFormat::Jpeg).ok()?;
    Some(out)
}

fn set_background_opacity(v: u32) {
    crate::user_store_file::set("backgroundPictureOpacity", v.into());
    with_background(|b| b.1 = v);
}

fn background_setting(cx: &mut Context<Client>) -> gpui::Div {
    let (path, opacity) = with_background(|b| b.clone());
    let name = path.as_deref().and_then(|p| std::path::Path::new(p).file_name()).map(|n| n.to_string_lossy().to_string());
    let choose = crate::ui::button("background-picture-choose", crate::ui::Tone::Neutral, crate::ui::Size::Small)
        .child(if path.is_some() { tr("Change picture") } else { tr("Choose picture") })
        .on_release(cx.listener(|_, _, _, cx| {
            let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(paths))) = picked.await else { return };
                let Some(path) = paths.into_iter().next() else { return };
                let shrunk = cx.background_executor().spawn(async move { shrink_picture(&path).unwrap_or(path) }).await;
                set_background(Some(shrunk.to_string_lossy().to_string()));
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }));
    let row = div().flex().items_center().gap_2().child(choose).children(path.is_some().then(|| {
        crate::ui::button("background-picture-remove", crate::ui::Tone::Danger, crate::ui::Size::Small).child(tr("Remove")).on_release(cx.listener(|_, _, _, cx| {
            set_background(None);
            cx.notify();
        }))
    }));
    setting(msg("Background picture").english(), name.unwrap_or_else(|| "None".into()), row.into_any_element())
        .children(path.is_some().then(|| setting(msg("Picture opacity").english(), format!("{opacity}%"), slider("background-picture-opacity", opacity, 5, 100, 5, |_, v| set_background_opacity(v), cx))))
}

pub fn chat_font() -> f32 {
    CHAT_FONT.load(Ordering::Relaxed) as f32
}

pub fn emoji_size() -> f32 {
    EMOJI_SIZE.load(Ordering::Relaxed) as f32
}

pub fn set_chat_font(px: u32) {
    CHAT_FONT.store(px.clamp(10, 24), Ordering::Relaxed);
    crate::local_store::save(|t| t.set_chat_font_size(f64::from(px)));
}

pub fn set_emoji_size(px: u32) {
    EMOJI_SIZE.store(px.clamp(12, 96), Ordering::Relaxed);
    crate::local_store::save(|t| t.set_emoji_size(f64::from(px)));
}

pub fn load(t: &gryt_core::theme::settings::ThemeSettings) {
    CHAT_FONT.store(t.chat_font_size.clamp(10.0, 24.0) as u32, Ordering::Relaxed);
    EMOJI_SIZE.store(t.emoji_size.clamp(12.0, 96.0) as u32, Ordering::Relaxed);
    UI_SCALE.store((t.ui_scale.clamp(0.5, 2.0) * 100.0).round() as u32, Ordering::Relaxed);
}

static TRACKS: Mutex<Option<HashMap<&'static str, Bounds<Pixels>>>> = Mutex::new(None);

thread_local! {
    static DRAGGING: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    static WISH: std::cell::RefCell<HashMap<&'static str, (u32, u32)>> = std::cell::RefCell::new(HashMap::new());
    static FOLLOW: std::cell::RefCell<HashMap<(&'static str, usize), (Spring, Instant, u64)>> = std::cell::RefCell::new(HashMap::new());
}

pub fn follow(key: &'static str, ix: usize, target: f64, preset: Preset) -> (f64, bool) {
    let (now, frame) = (Instant::now(), crate::FRAMES.load(Ordering::Relaxed));
    FOLLOW.with(|all| {
        let mut all = all.borrow_mut();
        let (s, at, drawn) = all.entry((key, ix)).or_insert((Spring::new(target, preset), now, frame));
        // Not drawn last frame, so it opens where it is rather than sliding in from an old value.
        if *drawn + 1 < frame {
            *s = Spring::new(target, preset);
        }
        if s.is_settled() {
            *at = now;
        }
        s.preset = crate::theme::timed(preset);
        s.set_target(target);
        s.step(now.duration_since(*at).as_secs_f64());
        (*at, *drawn) = (now, frame);
        (s.value, !s.is_settled())
    })
}

pub fn keep_drawing(moving: bool) -> gpui::Canvas<()> {
    gpui::canvas(move |_, window, _| if moving { window.request_animation_frame() }, |_, _, _, _| {})
}

fn wish(id: &'static str, value: u32) -> u32 {
    WISH.with(|w| {
        let mut w = w.borrow_mut();
        let (wish, seen) = w.entry(id).or_insert((value, value));
        if *seen != value && DRAGGING.get() != Some(id) {
            *wish = value;
        }
        *seen = value;
        *wish
    })
}

fn point(id: &'static str, v: u32) -> bool {
    WISH.with(|w| {
        let mut w = w.borrow_mut();
        let (wish, _) = w.entry(id).or_insert((u32::MAX, u32::MAX));
        std::mem::replace(wish, v) != v
    })
}

fn value_at(id: &'static str, x: Pixels, min: u32, max: u32, step: u32) -> Option<u32> {
    let held = TRACKS.lock().expect("slider tracks");
    let b = held.as_ref()?.get(id)?;
    let w = (f32::from(b.size.width) - THUMB).max(1.0);
    let f = ((f32::from(x) - f32::from(b.origin.x) - THUMB / 2.0) / w).clamp(0.0, 1.0);
    let raw = min as f32 + f * (max - min) as f32;
    let stepped = ((raw - min as f32) / step as f32).round() as u32 * step + min;
    Some(stepped.clamp(min, max))
}

const THUMB: f32 = 16.0;

// AppKit's macOS 26 slider thumb is a 20x16 lozenge rather than a dot.
fn thumb(f: f32, held: bool) -> gpui::Div {
    let knob = div().absolute().left(relative(f)).rounded_full();
    if t::cupertino() {
        knob.top(px(-5.5)).ml(px(-10.0)).w(px(20.0)).h(px(16.0)).map(|d| crate::ui::knob_glass(d, if t::is_light() { 0xffffff } else { 0xd9d9d9 }, held))
    } else {
        knob.top(px(-5.0)).ml(px(-THUMB / 2.0)).size(px(THUMB)).bg(rgb(t::TEXT))
    }
}

pub fn dragging() -> bool {
    DRAGGING.get().is_some()
}

pub fn slider(
    id: &'static str,
    value: u32,
    min: u32,
    max: u32,
    step: u32,
    on_change: impl Fn(&mut Client, u32) + Clone + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let frac = |v: u32| if max > min { (v.clamp(min, max) - min) as f64 / (max - min) as f64 } else { 0.0 };
    let (f, moving) = follow(id, 0, frac(wish(id, value)), SLIDER);
    let f = f as f32;
    let (down, moved) = (on_change.clone(), on_change);
    let me = cx.entity().downgrade();
    let key = gpui::SharedString::from(format!("slider:{id}"));
    let k = crate::press_scale::now(&key, crate::press_scale::Scales { rest: 1.0, hover: 1.12, press: 0.94 });
    crate::press_scale::listen(key, div().id(id))
        .w_full()
        .py_2()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(if t::cupertino() { 5.0 } else { 6.0 }))
                .rounded_full()
                .bg(if t::cupertino() { crate::ui::system_fill(false) } else { rgb(t::SURFACE_RAISED).into() })
                .child(
                    gpui::canvas(
                        move |bounds, window, _| {
                            TRACKS.lock().expect("slider tracks").get_or_insert_with(HashMap::new).insert(id, bounds);
                            if moving {
                                window.request_animation_frame();
                            }
                        },
                        // A drag keeps going past the track's edges, as a pointer capture does.
                        move |_, _, window, _| {
                            if DRAGGING.get() != Some(id) {
                                return;
                            }
                            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _, cx| {
                                if phase != gpui::DispatchPhase::Capture {
                                    return;
                                }
                                if e.pressed_button != Some(MouseButton::Left) {
                                    DRAGGING.set(None);
                                    return;
                                }
                                if let Some(v) = value_at(id, e.position.x, min, max, step).filter(|&v| point(id, v)) {
                                    let _ = me.update(cx, |this, cx| {
                                        moved(this, v);
                                        cx.notify();
                                    });
                                }
                            });
                            window.on_mouse_event(|_: &gpui::MouseUpEvent, _, _, _| DRAGGING.set(None));
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(f > 0.0, |d| d.child(div().absolute().left_0().top_0().h_full().w(px(THUMB)).rounded_full().bg(rgb(t::ACCENT))))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(THUMB / 2.0))
                        .right(px(THUMB / 2.0))
                        .child(div().absolute().left_0().top_0().h_full().w(relative(f)).bg(rgb(t::ACCENT)))
                        .child(crate::ui::scaled(k, thumb(f, DRAGGING.get() == Some(id)))),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                DRAGGING.set(Some(id));
                if let Some(v) = value_at(id, e.position.x, min, max, step) {
                    point(id, v);
                    down(this, v);
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

// Takes the English: the search finds the row by it, and it's translated here.
fn setting(title: &'static str, readout: String, control: AnyElement) -> gpui::Div {
    crate::user_settings::anchored(title, div().flex().flex_col().gap_2())
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(gryt_core::lang::tr(title)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(readout)),
        )
        .child(control)
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let font = CHAT_FONT.load(Ordering::Relaxed);
    let emoji = EMOJI_SIZE.load(Ordering::Relaxed);
    let scale = UI_SCALE.load(Ordering::Relaxed);
    let muted = |text: &'static str| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(text);
    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(crate::user_settings::heading(msg("Display").english()))
        .children(crate::language::section(cx))
        .child(
            setting(msg("UI scale").english(), format!("{scale}%"), slider("ui-scale", scale, 50, 200, 10, |_, v| save_scale(|t| t.set_ui_scale(f64::from(v) / 100.0)), cx))
                .child(muted(tr("Ctrl+Plus / Ctrl+Minus to zoom, Ctrl+0 to reset")))
                .children((scale != 100).then(|| {
                    div()
                        .id("ui-scale-reset")
                        .w_auto()
                        .text_size(px(t::TEXT_XS)).line_height(px(16.0))
                        .text_color(rgb(t::ACCENT_11))
                        .cursor_pointer()
                        .child(tr("Reset to 100%"))
                        .on_release(cx.listener(|_, _, _, cx| {
                            save_scale(|t| t.reset_zoom());
                            cx.notify();
                        }))
                })),
        )
        .child(
            setting(msg("Chat font size").english(), format!("{font}px"), slider("chat-font-size", font, 10, 24, 1, |_, v| set_chat_font(v), cx)).child(
                div()
                    .text_size(px(font as f32))
                    .line_height(px(font as f32 * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(trf!("Preview text at {font}px", font)),
            ),
        )
        .child(
            setting(msg("Standalone emoji size").english(), format!("{emoji}px"), slider("standalone-emoji-size", emoji, 12, 96, 4, |_, v| set_emoji_size(v), cx)).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_1()
                    .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr("Preview:")))
                    .child(div().text_size(px(emoji as f32)).line_height(px(emoji as f32 * 1.25)).child("\u{1f600}")),
            ),
        )
        .children(crate::ui::glassy().then(|| background_setting(cx)))
        .children(crate::app_icon::section(cx))
        .into_any_element()
}

#[cfg(test)]
mod shrink_tests {
    #[test]
    fn big_pictures_are_shrunk_and_small_ones_kept() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.png");
        image::RgbImage::new(4000, 1000).save(&big).unwrap();
        let out = super::shrink_picture(&big).expect("shrunk copy");
        assert_eq!(image::image_dimensions(&out).unwrap(), (2560, 640));
        let small = dir.path().join("small.png");
        image::RgbImage::new(800, 600).save(&small).unwrap();
        assert!(super::shrink_picture(&small).is_none());
    }
}
