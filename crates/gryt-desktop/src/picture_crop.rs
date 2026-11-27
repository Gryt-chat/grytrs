//! `PictureCropDialog`, for the server picture and the avatar: the whole picture shows, and the
//! box or circle on it is what's kept. Drag moves it, a corner resizes it, a double click starts it over.

use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Pixels, Point};
use gryt_core::picture_crop::{self as pc, Corner};

use crate::theme::{rgb, rgba};
use crate::{theme as t, toasts, ui, Client};

const FRAME: (f64, f64) = (300.0, 280.0);
/// Room around the picture, so a corner handle on its edge isn't cut off by the frame.
const PAD: f64 = 10.0;
const DIM: u32 = 0x0a0b0fad;

struct Cropping {
    shape: &'static pc::Shape,
    /// The profile tab an avatar goes to; None for the server picture.
    tab: Option<String>,
    picture: Arc<image::RgbaImage>,
    shown: Arc<gpui::RenderImage>,
    /// `smallCopy` and its scale, which the card preview is cut from.
    small: image::RgbaImage,
    small_scale: f64,
    preview: Option<Arc<gpui::Image>>,
    /// A card banner, which goes to the card page's pending banner and previews as a whole card.
    banner: bool,
    preview_key: Option<String>,
    focus: Option<gpui::FocusHandle>,
    bx: pc::Box,
    drag: Option<(Option<Corner>, Point<Pixels>)>,
}

/// The cropped PNG, and how the form draws it.
#[derive(Clone)]
pub struct Picked {
    pub png: Arc<Vec<u8>>,
    pub shown: Arc<gpui::RenderImage>,
}

static CROP: Mutex<Option<Cropping>> = Mutex::new(None);
static PICKED: Mutex<Option<Picked>> = Mutex::new(None);

pub fn picked() -> Option<Picked> {
    PICKED.lock().expect("picked").clone()
}

pub fn forget() {
    *PICKED.lock().expect("picked") = None;
    *CROP.lock().expect("crop") = None;
}

fn bgra(mut rgba: image::RgbaImage) -> Arc<gpui::RenderImage> {
    for p in rgba.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Arc::new(gpui::RenderImage::new(vec![image::Frame::new(rgba)]))
}

fn toast(c: &Client, text: &str) {
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("picture", text, toasts::Tone::Bad, crate::now_ms()));
}

/// The hidden file input: the platform picker, then the dialog.
pub fn choose(cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, cx| {
            open(this, &path);
            cx.notify();
        });
    })
    .detach();
}

/// The server picture's dialog.
pub fn open(c: &Client, path: &std::path::Path) {
    open_as(c, path, &pc::SERVER_ICON, None, false);
}

/// The card page's banner: a still picture is framed first.
pub fn open_banner(c: &Client, path: &std::path::Path, shape: &'static pc::Shape) {
    open_as(c, path, shape, None, true);
}

/// `handleFileChange`: a still PNG, JPEG or WebP is framed first; GIFs, animated WebP and video
/// go up as they are.
pub fn open_avatar(c: &Client, tab: String, path: std::path::PathBuf) {
    let Ok(bytes) = std::fs::read(&path) else { return toast(c, pc::CANT_OPEN) };
    let still = crate::avatar_change::mime_of(&bytes).is_some_and(|m| gryt_core::banner_crop::is_still_picture(m, &bytes[..bytes.len().min(21)]));
    if still {
        open_as(c, &path, &pc::AVATAR, Some(tab), false);
    } else {
        crate::avatar_change::upload_bytes(c, &tab, bytes);
    }
}

/// The checks the dialog makes before it shows a picture, with Gryt's words for each.
fn open_as(c: &Client, path: &std::path::Path, shape: &'static pc::Shape, tab: Option<String>, banner: bool) {
    let read = || -> Result<image::RgbaImage, &'static str> {
        if std::fs::metadata(path).map_err(|_| pc::CANT_OPEN)?.len() > pc::MAX_PICTURE_BYTES {
            return Err(pc::TOO_LARGE);
        }
        let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|_| pc::CANT_OPEN)?;
        if !matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP | image::ImageFormat::Gif | image::ImageFormat::Avif)) {
            return Err(pc::CANT_OPEN);
        }
        let (w, h) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).ok().and_then(|r| r.into_dimensions().ok()).ok_or(pc::CANT_OPEN)?;
        if w as u64 * h as u64 > pc::MAX_PICTURE_PIXELS {
            return Err(pc::TOO_MANY_PIXELS);
        }
        if pc::too_narrow(w as f64, h as f64, shape.aspect, FRAME, PAD) {
            return Err(pc::TOO_NARROW);
        }
        Ok(reader.decode().map_err(|_| pc::CANT_OPEN)?.into_rgba8())
    };
    match read() {
        Ok(picture) => {
            let bx = pc::initial_box(picture.width() as f64, picture.height() as f64, shape.aspect);
            // `smallCopy`: the frame never draws it bigger than 280px, so 1200 is plenty.
            let k = (1200.0 / picture.width().max(picture.height()) as f64).min(1.0);
            let small = image::imageops::thumbnail(&picture, ((picture.width() as f64 * k) as u32).max(1), ((picture.height() as f64 * k) as u32).max(1));
            let mut crop = Cropping { shape, tab, banner, preview_key: None, focus: None, shown: bgra(small.clone()), small, small_scale: k, preview: None, picture: Arc::new(picture), bx, drag: None };
            refresh_preview(&mut crop);
            *CROP.lock().expect("crop") = Some(crop);
        }
        Err(why) => toast(c, why),
    }
}

fn size(k: &Cropping) -> (f64, f64) {
    (k.picture.width() as f64, k.picture.height() as f64)
}

fn drag_by(k: &mut Cropping, corner: Option<Corner>, dx: f64, dy: f64) {
    let (w, h) = size(k);
    let a = k.shape.aspect;
    k.bx = match corner {
        Some(c) => pc::resize_box(k.bx, c, dx, dy, w, h, a, w.min(h * a) * 0.1),
        None => pc::move_box(k.bx, dx, dy, w, h, a),
    };
    refresh_preview(k);
}

/// `draw`: the kept part of `picture`, whose pixels are `scale` of the original's, at `out_w` wide.
fn cut(picture: &image::RgbaImage, b: pc::Box, scale: f64, aspect: f64, out_w: u32) -> image::RgbaImage {
    let (w, h) = (picture.width() as f64, picture.height() as f64);
    let (sx, sy) = ((b.x * scale).round().clamp(0.0, w - 1.0) as u32, (b.y * scale).round().clamp(0.0, h - 1.0) as u32);
    let (sw, sh) = ((b.w * scale).round().clamp(1.0, w - sx as f64) as u32, (b.w / aspect * scale).round().clamp(1.0, h - sy as f64) as u32);
    let part = image::imageops::crop_imm(picture, sx, sy, sw, sh).to_image();
    image::imageops::resize(&part, out_w, (out_w as f64 / aspect).round() as u32, image::imageops::FilterType::CatmullRom)
}

fn png(out: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png), out.as_raw(), out.width(), out.height(), image::ExtendedColorType::Rgba8).ok()?;
    Some(png)
}

/// `previewOf`: a 240px cut for the card beside an avatar's frame.
fn refresh_preview(k: &mut Cropping) {
    if k.banner {
        // Pictures are held by key for good, so it waits for the pointer to let go.
        if k.drag.is_none() {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let key = format!("crop-preview:{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            crate::banner::put(&key, cut(&k.small, k.bx, k.small_scale, k.shape.aspect, 480));
            k.preview_key = Some(key);
        }
    } else if k.tab.is_some() {
        k.preview = png(&cut(&k.small, k.bx, k.small_scale, k.shape.aspect, 240)).map(|b| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, b)));
    }
}

/// `renderCrop` at 256 square, as PNG: the encoder Gryt falls back to where there's no WebP.
fn use_crop(c: &mut Client) {
    let Some(k) = CROP.lock().expect("crop").take() else { return };
    let out = cut(&k.picture, k.bx, 1.0, k.shape.aspect, k.shape.out_w);
    let Some(png) = png(&out) else { return toast(c, pc::CANT_CROP) };
    match k.tab {
        Some(tab) => crate::avatar_change::upload_bytes(c, &tab, png),
        None if k.banner => crate::card_page::hold(c, png, "image/png", out),
        None => *PICKED.lock().expect("picked") = Some(Picked { png: Arc::new(png), shown: bgra(out) }),
    }
}

/// Debug: `use`, `cancel`, `reset`, `move dx dy`, or `resize nw|ne|sw|se dx dy`, in picture pixels.
pub fn verb(c: &mut Client, verb: &str) {
    let words: Vec<&str> = verb.split_whitespace().collect();
    let n = |i: usize| words.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    match words.first().copied() {
        Some("use") => use_crop(c),
        Some("cancel") => *CROP.lock().expect("crop") = None,
        _ => {
            let mut crop = CROP.lock().expect("crop");
            let Some(k) = crop.as_mut() else { return };
            match words.first().copied() {
                Some("reset") => k.bx = pc::initial_box(size(k).0, size(k).1, k.shape.aspect),
                Some("move") => drag_by(k, None, n(1), n(2)),
                Some("resize") => {
                    let corner = match words.get(1).copied() {
                        Some("nw") => Corner::Nw,
                        Some("ne") => Corner::Ne,
                        Some("sw") => Corner::Sw,
                        _ => Corner::Se,
                    };
                    drag_by(k, Some(corner), n(2), n(3));
                }
                _ => {}
            }
        }
    }
    if let Some(k) = CROP.lock().expect("crop").as_ref() {
        println!("picture  box {:.1},{:.1} {:.1} wide", k.bx.x, k.bx.y, k.bx.w);
    }
}

fn start(corner: Option<Corner>) -> impl Fn(&mut Client, &gpui::MouseDownEvent, &mut gpui::Window, &mut Context<Client>) {
    move |_, e, _, cx| {
        cx.stop_propagation();
        if let Some(k) = CROP.lock().expect("crop").as_mut() {
            if corner.is_none() && e.click_count == 2 {
                k.bx = pc::initial_box(size(k).0, size(k).1, k.shape.aspect);
                refresh_preview(k);
            } else {
                k.drag = Some((corner, e.position));
            }
        }
        cx.notify();
    }
}

fn handle(corner: Corner, cx: &mut Context<Client>) -> AnyElement {
    let (west, north) = (matches!(corner, Corner::Nw | Corner::Sw), matches!(corner, Corner::Nw | Corner::Ne));
    let e = div()
        .id(match corner {
            Corner::Nw => "picture-crop-nw",
            Corner::Ne => "picture-crop-ne",
            Corner::Sw => "picture-crop-sw",
            Corner::Se => "picture-crop-se",
        })
        .absolute()
        .size(px(14.0))
        .rounded(px(3.0))
        .bg(rgb(0xffffff))
        .cursor(if west == north { gpui::CursorStyle::ResizeUpLeftDownRight } else { gpui::CursorStyle::ResizeUpRightDownLeft })
        .tooltip(ui::tip(format!(
            "Resize from the {}",
            match corner {
                Corner::Nw => "top left",
                Corner::Ne => "top right",
                Corner::Sw => "bottom left",
                Corner::Se => "bottom right",
            }
        )))
        .on_mouse_down(MouseButton::Left, cx.listener(start(Some(corner))));
    let e = if west { e.left(px(-7.0)) } else { e.right(px(-7.0)) };
    (if north { e.top(px(-7.0)) } else { e.bottom(px(-7.0)) }).into_any_element()
}

/// The dimming with the circle cut out of it, since GPUI has no radial gradient.
fn hole(fw: f32, fh: f32, cx: f32, cy: f32, r: f32) -> Arc<gpui::Image> {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{fw}' height='{fh}'><path fill-rule='evenodd' fill='#0a0b0f' fill-opacity='0.68' d='M0 0H{fw}V{fh}H0Z M{} {cy} a{r} {r} 0 1 0 {} 0 a{r} {r} 0 1 0 {} 0Z'/></svg>",
        cx - r,
        2.0 * r,
        -2.0 * r
    );
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()))
}

/// `preview`: your card wearing the cut, drawn from your row on the server on screen.
fn card(c: &Client, picture: Arc<gpui::Image>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shared = c.shared.clone();
    let mut view = shared.lock().expect("ui state");
    let key = "crop-preview".to_string();
    crate::images::cache().put(&view.file_url(&key, true)?, picture);
    let at = view.members.iter().position(|m| m.id == view.me)?;
    // The card reads the avatar off the member list, so your row wears the cut while it's drawn.
    let held = std::mem::replace(&mut view.members[at].avatar, Some(key));
    let mut row = view.members[at].clone();
    (row.worn, row.tag, row.fingerprint) = (None, None, None);
    let drawn = crate::member_card::draw(&view, &row, 1.0, None, cx);
    view.members[at].avatar = held;
    drawn
}

pub fn dialog(c: &Client, window: &mut gpui::Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    let mut crop = CROP.lock().expect("crop");
    let k = crop.as_mut()?;
    let focus = k.focus.get_or_insert_with(|| cx.focus_handle()).clone();
    if !focus.is_focused(window) {
        window.focus(&focus, cx);
    }
    let (banner, preview_key) = (k.banner, k.preview_key.clone());
    let shape = k.shape;
    let preview = k.preview.clone();
    let (w, h) = size(k);
    let s = pc::fit(w, h, FRAME, PAD);
    let (left, top) = ((FRAME.0 - w * s) / 2.0, (FRAME.1 - h * s) / 2.0);
    let (bx, by, bw, bh) = ((left + k.bx.x * s) as f32, (top + k.bx.y * s) as f32, (k.bx.w * s) as f32, (k.bx.w / shape.aspect * s) as f32);
    let (fw, fh) = (FRAME.0 as f32, FRAME.1 as f32);
    let shade = |l: f32, t: f32, w: f32, h: f32| div().absolute().left(px(l)).top(px(t)).w(px(w.max(0.0))).h(px(h.max(0.0))).bg(rgba(DIM));
    let frame = div()
        .id("picture-crop-frame")
        .relative()
        .flex_none()
        .w(px(fw))
        .h(px(fh))
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::SURFACE))
        .child(gpui::img(gpui::ImageSource::Render(k.shown.clone())).absolute().left(px(left as f32)).top(px(top as f32)).w(px((w * s) as f32)).h(px((h * s) as f32)))
        // The box dims what's outside it, as the TSX's 9999px shadow does; the circle cuts a round hole.
        .when(shape.round, |f| f.child(gpui::img(hole(fw, fh, bx + bw / 2.0, by + bh / 2.0, bw / 2.0)).absolute().inset_0().size_full()))
        .when(!shape.round, |f| {
            f.child(shade(0.0, 0.0, fw, by))
                .child(shade(0.0, by + bh, fw, fh - by - bh))
                .child(shade(0.0, by, bx, bh))
                .child(shade(bx + bw, by, fw - bx - bw, bh))
        })
        .child(
            div()
                .id("picture-crop-box")
                .absolute()
                .left(px(bx))
                .top(px(by))
                .w(px(bw))
                .h(px(bh))
                .when(!shape.round, |d| d.border_2().border_color(rgba(0xfffffff2)))
                .when(shape.round, |d| d.border_1().border_color(rgba(0xffffff8c)).child(div().absolute().inset_0().rounded_full().border_2().border_color(rgba(0xfffffff2))))
                .cursor(gpui::CursorStyle::ClosedHand)
                .on_mouse_down(MouseButton::Left, cx.listener(start(None)))
                .children([Corner::Nw, Corner::Ne, Corner::Sw, Corner::Se].map(|c| handle(c, cx))),
        )
        .on_mouse_move(cx.listener(move |_, e: &gpui::MouseMoveEvent, _, cx| {
            let mut crop = CROP.lock().expect("crop");
            let Some(k) = crop.as_mut() else { return };
            let Some((corner, at)) = k.drag else { return };
            if e.pressed_button != Some(MouseButton::Left) {
                k.drag = None;
                return cx.notify();
            }
            let (dx, dy) = (f32::from(e.position.x - at.x) as f64 / s, f32::from(e.position.y - at.y) as f64 / s);
            drag_by(k, corner, dx, dy);
            k.drag = Some((corner, e.position));
            cx.notify();
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(|_, _, _, cx| {
            if let Some(k) = CROP.lock().expect("crop").as_mut() {
                k.drag = None;
                refresh_preview(k);
            }
            cx.notify();
        }));
    drop(crop);
    let side = if banner { preview_key.and_then(|key| crate::card_page::crop_preview(c, &key, cx)) } else { preview.and_then(|p| card(c, p, cx)) }.map(|card| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(div().text_size(px(11.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child("YOUR CARD"))
            .child(card)
    });
    let popup = div()
        .id("picture-crop")
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        // Gryt's 40rem, and 32px more beside a card, which stays 320 wide here where Gryt's shrinks.
        .w(px(if side.is_some() { 672.0 } else { 640.0 }))
        .max_w_full()
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().text_size(px(t::TEXT_LG)).child(shape.title))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{} {}", shape.hint, pc::best_size(shape))))
        .child(div().flex().flex_wrap().items_start().gap_4().child(frame).children(side))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_2()
                .child(ui::button("picture-crop-cancel", ui::Tone::Neutral, ui::Size::Small).child("Cancel").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        *CROP.lock().expect("crop") = None;
                        cx.notify();
                    }),
                ))
                .child(ui::button("picture-crop-use", ui::Tone::Primary, ui::Size::Small).child("Use this").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        use_crop(this);
                        cx.notify();
                    }),
                )),
        );
    Some(
        div()
            .id("picture-crop-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&focus)
            .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, _, cx| {
                let mut crop = CROP.lock().expect("crop");
                let Some(k) = crop.as_mut() else { return };
                let (w, h) = size(k);
                let a = k.shape.aspect;
                let step = if e.keystroke.modifiers.shift { 0.05 } else { 0.01 } * w.min(h * a);
                let min = w.min(h * a) * 0.1;
                k.bx = match e.keystroke.key.as_str() {
                    "left" => pc::move_box(k.bx, -step, 0.0, w, h, a),
                    "right" => pc::move_box(k.bx, step, 0.0, w, h, a),
                    "up" => pc::move_box(k.bx, 0.0, -step, w, h, a),
                    "down" => pc::move_box(k.bx, 0.0, step, w, h, a),
                    "+" | "=" => pc::scale_box(k.bx, step * 2.0, w, h, a, min),
                    "-" => pc::scale_box(k.bx, -step * 2.0, w, h, a, min),
                    _ => return,
                };
                refresh_preview(k);
                cx.stop_propagation();
                cx.notify();
            }))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                *CROP.lock().expect("crop") = None;
                cx.notify();
            }))
            .child(popup)
            .into_any_element(),
    )
}
