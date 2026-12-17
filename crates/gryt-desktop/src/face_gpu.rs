#[cfg(windows)]
use windows::AI::MachineLearning::{LearningModel, LearningModelBinding, LearningModelDevice, LearningModelDeviceKind, LearningModelSession, TensorFloat};
#[cfg(windows)]
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
#[cfg(windows)]
use windows::core::{HSTRING, Interface};

use crate::h264::Nv12;

const MODEL: &[u8] = include_bytes!("../assets/face/ultraface-rfb-320.onnx");
const W: usize = 320;
const H: usize = 240;
const MIN_SCORE: f32 = 0.5;
const MAX_GAIN: f32 = 6.0;
const OVERLAP: f64 = 0.3;
#[cfg(any(windows, test))]
const NEAR: f64 = 2.0;

#[cfg(windows)]
pub struct Gpu {
    session: LearningModelSession,
    last: std::sync::Mutex<Option<(f64, f64, f64, f64)>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Letterbox {
    scale: f64,
    width: f64,
    height: f64,
    left: f64,
    top: f64,
}

fn letterbox(picture: (u32, u32)) -> Letterbox {
    let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
    let scale = (W as f64 / pw).min(H as f64 / ph);
    let (width, height) = ((pw * scale).round(), (ph * scale).round());
    Letterbox { scale, width, height, left: ((W as f64 - width) / 2.0).floor(), top: ((H as f64 - height) / 2.0).floor() }
}

#[cfg(windows)]
pub(crate) fn rgb_at(picture: &Nv12, x: usize, y: usize) -> [u8; 3] {
    levelled(picture, x, y, (16.0, 1.164))
}

fn levelled(picture: &Nv12, x: usize, y: usize, (floor, gain): (f32, f32)) -> [u8; 3] {
    let w = picture.width as usize;
    let c = picture.width as usize * picture.height as usize + (y / 2) * w + (x / 2) * 2;
    let (l, u, v) = ((f32::from(picture.data[y * w + x]) - floor) * gain, f32::from(picture.data[c]) - 128.0, f32::from(picture.data[c + 1]) - 128.0);
    let px = |f: f32| f.round().clamp(0.0, 255.0) as u8;
    [px(l + 1.793 * v), px(l - 0.213 * u - 0.533 * v), px(l + 2.112 * u)]
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Region {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

fn whole(picture: &Nv12) -> Region {
    Region { left: 0, top: 0, width: picture.width as usize, height: picture.height as usize }
}

#[cfg(any(windows, test))]
fn around(face: (f64, f64, f64, f64), picture: (u32, u32)) -> Region {
    let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
    let side = (face.2 * pw).max(face.3 * ph).max(1.0) * NEAR;
    let (w, h) = ((side * W as f64 / H as f64).min(pw), side.min(ph));
    let (cx, cy) = ((face.0 + face.2 / 2.0) * pw, (face.1 + face.3 / 2.0) * ph);
    let (left, top) = ((cx - w / 2.0).clamp(0.0, pw - w), (cy - h / 2.0).clamp(0.0, ph - h));
    Region { left: left as usize, top: top as usize, width: (w as usize).max(1), height: (h as usize).max(1) }
}

#[cfg(any(windows, test))]
fn in_frame(b: (f64, f64, f64, f64), r: Region, picture: (u32, u32)) -> (f64, f64, f64, f64) {
    let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
    let (rw, rh) = (r.width as f64, r.height as f64);
    ((r.left as f64 + b.0 * rw) / pw, (r.top as f64 + b.1 * rh) / ph, b.2 * rw / pw, b.3 * rh / ph)
}

fn levels(picture: &Nv12, r: Region) -> (f32, f32) {
    let pw = picture.width as usize;
    let mut counts = [0usize; 256];
    for y in (r.top..r.top + r.height).step_by(3) {
        for x in (r.left..r.left + r.width).step_by(3) {
            counts[picture.data[y * pw + x] as usize] += 1;
        }
    }
    let total: usize = counts.iter().sum();
    let at = |share: usize| {
        let mut seen = 0;
        counts.iter().position(|n| {
            seen += n;
            seen * 100 >= total * share
        }).unwrap_or(255) as f32
    };
    let (lo, hi) = (at(1), at(95));
    (lo, (255.0 / (hi - lo).max(1.0)).clamp(1.0, MAX_GAIN))
}

fn input(picture: &Nv12, r: Region) -> (Vec<f32>, Letterbox) {
    let fit = letterbox((r.width as u32, r.height as u32));
    let levels = levels(picture, r);
    let mut data = vec![0.0f32; 3 * W * H];
    for y in 0..fit.height as usize {
        let sy = r.top + (((y as f64 + 0.5) / fit.scale) as usize).min(r.height - 1);
        for x in 0..fit.width as usize {
            let sx = r.left + (((x as f64 + 0.5) / fit.scale) as usize).min(r.width - 1);
            let at = (y + fit.top as usize) * W + x + fit.left as usize;
            for (c, v) in levelled(picture, sx, sy, levels).into_iter().enumerate() {
                data[c * W * H + at] = (f32::from(v) - 127.0) / 128.0;
            }
        }
    }
    (data, fit)
}

fn overlap(a: &(f64, f64, f64, f64), b: &(f64, f64, f64, f64)) -> f64 {
    let w = ((a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0)).max(0.0);
    let h = ((a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1)).max(0.0);
    let both = w * h;
    both / (a.2 * a.3 + b.2 * b.3 - both).max(1e-9)
}

fn decode(scores: &[f32], boxes: &[f32], fit: Letterbox) -> Vec<(f64, f64, f64, f64)> {
    let mut found: Vec<(f32, (f64, f64, f64, f64))> = scores
        .chunks_exact(2)
        .zip(boxes.chunks_exact(4))
        .filter(|(s, _)| s[1] >= MIN_SCORE)
        .map(|(s, b)| {
            let x = |v: f32| ((f64::from(v) * W as f64 - fit.left) / fit.width).clamp(0.0, 1.0);
            let y = |v: f32| ((f64::from(v) * H as f64 - fit.top) / fit.height).clamp(0.0, 1.0);
            let (x1, y1, x2, y2) = (x(b[0]), y(b[1]), x(b[2]), y(b[3]));
            (s[1], (x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0)))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (_, b) in found {
        if kept.iter().all(|k| overlap(k, &b) < OVERLAP) {
            kept.push(b);
        }
    }
    kept
}

#[cfg(windows)]
fn values(result: &windows::AI::MachineLearning::LearningModelEvaluationResult, name: &str, len: usize) -> windows::core::Result<Vec<f32>> {
    let tensor: TensorFloat = result.Outputs()?.Lookup(&HSTRING::from(name))?.cast()?;
    let mut out = vec![0.0f32; len];
    tensor.GetAsVectorView()?.GetMany(0, &mut out)?;
    Ok(out)
}

#[cfg(windows)]
impl Gpu {
    pub fn new() -> windows::core::Result<Gpu> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(MODEL)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let model = LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        let device = LearningModelDevice::Create(LearningModelDeviceKind::DirectXHighPerformance)?;
        Ok(Gpu { session: LearningModelSession::CreateFromModelOnDevice(&model, &device)?, last: Default::default() })
    }

    pub fn faces(&self, picture: &Nv12) -> windows::core::Result<Vec<(f64, f64, f64, f64)>> {
        let mut found = self.look(picture, whole(picture))?;
        let last = *self.last.lock().unwrap();
        if let (true, Some(face)) = (found.is_empty(), last) {
            found = self.look(picture, around(face, (picture.width, picture.height)))?;
        }
        if let Some(best) = found.iter().max_by(|a, b| (a.2 * a.3).total_cmp(&(b.2 * b.3))) {
            *self.last.lock().unwrap() = Some(*best);
        }
        Ok(found)
    }

    fn look(&self, picture: &Nv12, r: Region) -> windows::core::Result<Vec<(f64, f64, f64, f64)>> {
        let (data, fit) = input(picture, r);
        let binding = LearningModelBinding::CreateFromSession(&self.session)?;
        binding.Bind(&HSTRING::from("input"), &TensorFloat::CreateFromShapeArrayAndDataArray(&[1, 3, H as i64, W as i64], &data)?)?;
        let result = self.session.Evaluate(&binding, &HSTRING::new())?;
        let (scores, boxes) = (values(&result, "scores", 4420 * 2)?, values(&result, "boxes", 4420 * 4)?);
        Ok(decode(&scores, &boxes, fit).into_iter().map(|b| in_frame(b, r, (picture.width, picture.height))).collect())
    }
}

#[cfg(target_os = "linux")]
pub fn cpu() -> tract_onnx::prelude::TractResult<impl Fn(&Nv12) -> Option<(f64, f64)>> {
    use tract_onnx::prelude::*;
    let mut model = tract_onnx::onnx().model_for_read(&mut &MODEL[..])?;
    model.set_input_fact(0, f32::fact([1, 3, H, W]).into())?;
    let plan = model.into_optimized()?.into_runnable()?;
    Ok(move |picture: &Nv12| {
        let (data, fit) = input(picture, whole(picture));
        let tensor = Tensor::from_shape(&[1, 3, H, W], &data).ok()?;
        let output = plan.run(tvec![tensor.into()]).ok()?;
        let scores = output.first()?.as_slice::<f32>().ok()?;
        let boxes = output.get(1)?.as_slice::<f32>().ok()?;
        let best = decode(scores, boxes, fit).into_iter()
            .filter(|b| b.2 > 0.0 && b.3 > 0.0)
            .max_by(|a, b| (a.2 * a.3).total_cmp(&(b.2 * b.3)))?;
        Some((best.0 + best.2 / 2.0, best.1 + best.3 / 2.0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_letterboxes_with_bars_above_and_below() {
        let fit = letterbox((960, 540));
        assert_eq!((fit.width, fit.height, fit.left, fit.top), (320.0, 180.0, 0.0, 30.0));
    }

    #[test]
    fn a_box_maps_back_through_the_bars_and_duplicates_collapse() {
        let fit = letterbox((960, 540));
        let scores = [0.1, 0.9, 0.2, 0.8, 0.9, 0.1];
        let (top, bottom) = (30.0 / 240.0, 210.0 / 240.0);
        let boxes = [0.25, top, 0.5, bottom, 0.26, top, 0.5, bottom, 0.0, 0.0, 1.0, 1.0];
        let found = decode(&scores, &boxes, fit);
        assert_eq!(found.len(), 1);
        let (x, y, w, h) = found[0];
        assert!((x - 0.25).abs() < 1e-6 && y.abs() < 1e-6 && (w - 0.25).abs() < 1e-6 && (h - 1.0).abs() < 1e-6, "{found:?}");
    }

    #[test]
    fn a_dark_frame_is_stretched_and_a_bright_one_left_alone() {
        let mut dark: Vec<u8> = (0..64 * 64).map(|i| 16 + (i % 40) as u8).collect();
        dark.extend(vec![128; 64 * 32]);
        let dark = Nv12 { width: 64, height: 64, data: dark };
        let (lo, gain) = levels(&dark, whole(&dark));
        assert!(lo >= 16.0 && gain > 5.0, "{lo} {gain}");
        let mut full: Vec<u8> = (0..64 * 64).map(|i| (i % 256) as u8).collect();
        full.extend(vec![128; 64 * 32]);
        let full = Nv12 { width: 64, height: 64, data: full };
        assert!(levels(&full, whole(&full)).1 < 1.2);
    }

    #[test]
    fn the_second_look_stays_inside_the_frame_and_maps_back() {
        let r = around((0.9, 0.4, 0.1, 0.2), (960, 540));
        assert_eq!((r.left + r.width, r.height), (960, 216));
        let b = in_frame((0.5, 0.5, 0.25, 0.25), r, (960, 540));
        let back = ((r.left as f64 + 0.5 * r.width as f64) / 960.0, (r.top as f64 + 0.5 * r.height as f64) / 540.0);
        assert!((b.0 - back.0).abs() < 1e-9 && (b.1 - back.1).abs() < 1e-9 && (b.2 - 0.25 * r.width as f64 / 960.0).abs() < 1e-9);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_blank_frame_has_no_face_on_the_cpu() {
        let detect = cpu().unwrap();
        assert_eq!(detect(&Nv12 { width: 320, height: 240, data: vec![128; 320 * 240 * 3 / 2] }), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_blank_frame_has_no_face_on_the_gpu() {
        let Ok(gpu) = Gpu::new() else { return };
        assert!(gpu.faces(&Nv12 { width: 640, height: 360, data: vec![128; 640 * 360 * 3 / 2] }).unwrap().is_empty());
    }
}
