use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::face_framing as ff;
use gryt_core::spring::Spring;

use crate::h264::Nv12;
use crate::theme::{rgb, rgba};
use crate::theme as t;

const HEIGHT: f32 = 240.0;
const TILE: f64 = 1.0;
const SCALE: f64 = 1000.0;
const STALE: Duration = Duration::from_secs(1);

thread_local!(static IMAGE: RefCell<Option<(u64, Arc<gpui::RenderImage>)>> = Default::default());
thread_local!(static RETIRED: RefCell<Vec<Arc<gpui::RenderImage>>> = Default::default());
thread_local!(static SMOOTH: RefCell<Option<Smooth>> = Default::default());

struct Smooth {
    seq: u64,
    face: Option<([Spring; 4], Instant)>,
    aim: [Spring; 2],
    at: Instant,
}

fn springs<const N: usize>(values: [f64; N]) -> [Spring; N] {
    values.map(|v| Spring::new(v * SCALE, crate::video_presenter::glide()))
}

fn aim(springs: &mut [Spring], values: &[f64]) {
    for (s, v) in springs.iter_mut().zip(values) {
        s.preset = crate::video_presenter::glide();
        s.set_target(v * SCALE);
    }
}

fn now(springs: &[Spring]) -> Vec<f64> {
    springs.iter().map(|s| s.value / SCALE).collect()
}

fn smoothed(seen: &crate::face::Seen) -> (Option<((f64, f64, f64, f64), bool)>, (f64, f64)) {
    SMOOTH.with_borrow_mut(|held| {
        let s = held.get_or_insert_with(|| Smooth { seq: 0, face: None, aim: springs([seen.framing.0, seen.framing.1]), at: Instant::now() });
        let dt = s.at.elapsed().as_secs_f64();
        s.at = Instant::now();
        if s.seq != seen.seq {
            s.seq = seen.seq;
            aim(&mut s.aim, &[seen.framing.0, seen.framing.1]);
            if let Some(f) = seen.faces.iter().max_by(|a, b| (a.2 * a.3).total_cmp(&(b.2 * b.3))) {
                let values = [f.0, f.1, f.2, f.3];
                match s.face.as_mut() {
                    Some((box_, seen_at)) => {
                        aim(box_, &values);
                        *seen_at = Instant::now();
                    }
                    None => s.face = Some((springs(values), Instant::now())),
                }
            }
        }
        for spring in s.aim.iter_mut().chain(s.face.iter_mut().flat_map(|(b, _)| b.iter_mut())) {
            spring.step(dt);
        }
        let face = s.face.as_ref().map(|(b, at)| {
            let v = now(b);
            ((v[0], v[1], v[2], v[3]), at.elapsed() > STALE)
        });
        let a = now(&s.aim);
        (face, (a[0], a[1]))
    })
}

pub fn sweep(window: &mut gpui::Window) {
    for image in RETIRED.with_borrow_mut(std::mem::take) {
        let _ = window.drop_image(image);
    }
}

pub fn shown() -> bool {
    crate::user_store_file::read().get("faceDebugShown", serde_json::json!(false)).as_bool().unwrap_or(false)
}

pub(crate) fn bgra(picture: &Nv12, step: usize) -> (u32, u32, Vec<u8>) {
    let (w, h) = (picture.width as usize / step, picture.height as usize / step);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in (0..h).map(|y| y * step) {
        for x in (0..w).map(|x| x * step) {
            let [r, g, b] = crate::face_gpu::rgb_at(picture, x, y);
            out.extend_from_slice(&[b, g, r, 255]);
        }
    }
    (w as u32, h as u32, out)
}

fn image(seen: &crate::face::Seen) -> Option<Arc<gpui::RenderImage>> {
    IMAGE.with_borrow_mut(|held| {
        if held.as_ref().is_none_or(|(seq, _)| *seq != seen.seq) {
            let (w, h, pixels) = seen.view.as_deref()?.clone();
            let fresh = image::RgbaImage::from_raw(w, h, pixels).map(|b| Arc::new(gpui::RenderImage::new(vec![image::Frame::new(b)])))?;
            if let Some((_, old)) = held.replace((seen.seq, fresh)) {
                RETIRED.with_borrow_mut(|r| r.push(old));
            }
        }
        held.as_ref().map(|(_, i)| i.clone())
    })
}

pub(crate) fn crop(aspect: f64, tile: f64, (fx, fy): (f64, f64)) -> (f64, f64, f64, f64) {
    let (w, h) = if tile < aspect { (tile / aspect, 1.0) } else { (1.0, aspect / tile) };
    (ff::crop_start(fx, w), ff::crop_start(fy, h), w, h)
}

fn outline((x, y, w, h): (f64, f64, f64, f64), size: (f32, f32), colour: u32) -> gpui::Div {
    div()
        .absolute()
        .left(px(x as f32 * size.0))
        .top(px(y as f32 * size.1))
        .w(px(w as f32 * size.0))
        .h(px(h as f32 * size.1))
        .border_2()
        .border_color(rgb(colour))
}

pub fn view() -> AnyElement {
    crate::face::watch();
    let Some(seen) = crate::face::seen() else {
        return div().h(px(HEIGHT)).flex().items_center().justify_center().text_color(rgb(t::MUTED)).child("Waiting for the camera").into_any_element();
    };
    let (w, h) = (seen.picture.width, seen.picture.height);
    let size = (HEIGHT * w as f32 / h.max(1) as f32, HEIGHT);
    let (face, (fx, fy)) = smoothed(&seen);
    let label = format!("{} {:.1} ms \u{b7} {} face{} \u{b7} {}\u{d7}{}", seen.on, seen.took_ms, seen.faces.len(), if seen.faces.len() == 1 { "" } else { "s" }, w, h);
    let frame = div()
        .relative()
        .w(px(size.0))
        .h(px(size.1))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .children(image(&seen).map(|i| gpui::img(gpui::ImageSource::Render(i)).size_full().rounded(px(t::radius_md()))))
        .child(outline(crop(f64::from(w) / f64::from(h.max(1)), TILE, (fx, fy)), size, t::ACCENT))
        .children(face.map(|(b, stale)| outline(b, size, t::SUCCESS).opacity(if stale { 0.35 } else { 1.0 })))
        .child(div().absolute().left(px(fx as f32 * size.0 - 4.0)).top(px(fy as f32 * size.1 - 4.0)).size(px(8.0)).rounded_full().bg(rgb(t::ACCENT)))
        .child(
            div()
                .absolute()
                .top(px(8.0))
                .left(px(8.0))
                .px_2()
                .py_1()
                .rounded(px(t::radius_control()))
                .bg(rgba(0x000000a6))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(0xffffff))
                .child(label),
        );
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().flex().justify_center().child(frame))
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child("Green is the face being followed, the dot is where the crop is aimed, and the purple box is what a square tile shows. This is the frame as sent, so it isn't mirrored."),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_crop_of_a_wide_frame_slides_sideways_only() {
        let (x, y, w, h) = crop(16.0 / 9.0, 1.0, (1.0, 0.5));
        assert!((w - 0.5625).abs() < 1e-9 && h == 1.0 && y == 0.0);
        assert!((x - 0.4375).abs() < 1e-9);
    }

    #[test]
    fn mid_grey_stays_grey_and_pure_red_comes_out_red() {
        let (_, _, grey) = bgra(&Nv12 { width: 2, height: 2, data: vec![126, 126, 126, 126, 128, 128] }, 1);
        assert!(grey.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255));
        let (_, _, red) = bgra(&Nv12 { width: 2, height: 2, data: vec![63, 63, 63, 63, 102, 240] }, 1);
        assert!(red[2] > 240 && red[1] < 20 && red[0] < 20, "{:?}", &red[..4]);
    }
}
