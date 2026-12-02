use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::face_framing as ff;
use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::FaceAnalysis::FaceDetector;
use windows::Security::Cryptography::CryptographicBuffer;

use crate::h264::Nv12;

static LOCAL: Mutex<(f64, f64)> = Mutex::new(ff::CENTRED);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static DETECTING: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static LOOKING: AtomicU64 = AtomicU64::new(0);
const COST_SHARE: f64 = 3.0;
static WATCHED: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone)]
pub struct Seen {
    pub seq: u64,
    pub picture: std::sync::Arc<Nv12>,
    pub view: Option<std::sync::Arc<(u32, u32, Vec<u8>)>>,
    pub faces: Vec<(f64, f64, f64, f64)>,
    pub framing: (f64, f64),
    pub took_ms: f64,
    pub on: &'static str,
}

pub fn local() -> (f64, f64) {
    *LOCAL.lock().unwrap()
}

pub fn detecting() -> bool {
    DETECTING.load(Ordering::Relaxed)
}

pub fn seen() -> Option<Seen> {
    SEEN.lock().unwrap().clone()
}

pub fn enabled() -> bool {
    crate::user_store_file::read().get("faceFramingEnabled", serde_json::json!(true)).as_bool().unwrap_or(true)
}

pub(crate) fn half(frame: &Nv12) -> Nv12 {
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    let (w, h) = (fw / 4 * 2, fh / 4 * 2);
    let mut data = Vec::with_capacity(w * h * 3 / 2);
    for y in 0..h {
        let row = &frame.data[y * 2 * fw..];
        data.extend((0..w).map(|x| row[x * 2]));
    }
    let chroma = &frame.data[fw * fh..];
    for y in 0..h / 2 {
        let row = &chroma[y * 2 * fw..];
        for x in 0..w / 2 {
            data.extend_from_slice(&row[x * 4..x * 4 + 2]);
        }
    }
    Nv12 { width: w as u32, height: h as u32, data }
}

pub struct Detector {
    gpu: Option<crate::face_gpu::Gpu>,
    cpu: Option<FaceDetector>,
}

impl Detector {
    fn faces(&self, picture: &Nv12) -> (Vec<(f64, f64, f64, f64)>, &'static str) {
        let gpu = self.gpu.as_ref().map(|g| g.faces(picture).inspect_err(|e| eprintln!("face     {e}")).unwrap_or_default());
        match (gpu, &self.cpu) {
            (Some(found), _) if !found.is_empty() => (found, "GPU"),
            (gpu, Some(d)) => (faces(d, picture).inspect_err(|e| eprintln!("face     {e}")).unwrap_or_default(), if gpu.is_some() { "GPU, then CPU" } else { "CPU" }),
            (gpu, None) => (gpu.unwrap_or_default(), "GPU"),
        }
    }
}

fn faces(detector: &FaceDetector, picture: &Nv12) -> windows::core::Result<Vec<(f64, f64, f64, f64)>> {
    let (w, h) = (picture.width, picture.height);
    let bitmap = SoftwareBitmap::Create(BitmapPixelFormat::Gray8, w as i32, h as i32)?;
    bitmap.CopyFromBuffer(&CryptographicBuffer::CreateFromByteArray(&picture.data[..(w * h) as usize])?)?;
    let (fw, fh) = (f64::from(w), f64::from(h));
    let mut out = Vec::new();
    for face in detector.DetectFacesAsync(&bitmap)?.join()? {
        let b = face.FaceBox()?;
        out.push((f64::from(b.X) / fw, f64::from(b.Y) / fh, f64::from(b.Width) / fw, f64::from(b.Height) / fh));
    }
    Ok(out)
}

fn largest(faces: &[(f64, f64, f64, f64)]) -> Option<ff::Sample> {
    faces.iter().max_by(|a, b| (a.2 * a.3).total_cmp(&(b.2 * b.3))).map(|f| ff::Sample { x: f.0 + f.2 / 2.0, y: f.1 + f.3 / 2.0, score: 1.0 })
}

fn cpu_detector() -> Option<FaceDetector> {
    FaceDetector::CreateAsync().and_then(|a| a.join()).inspect_err(|e| eprintln!("face     {e}")).ok()
}

fn detector() -> Option<Detector> {
    let gpu = crate::face_gpu::Gpu::new().inspect_err(|e| eprintln!("face     no GPU detector: {e}")).ok();
    let found = Detector { gpu, cpu: cpu_detector() };
    (found.gpu.is_some() || found.cpu.is_some()).then_some(found)
}

fn look_once(detector: &Detector, seq: u64, framing: (f64, f64)) -> Option<ff::Sample> {
    let picture = crate::camera::latest_half()?;
    let began = Instant::now();
    let (found, on) = detector.faces(&picture);
    let took_ms = began.elapsed().as_secs_f64() * 1000.0;
    let best = largest(&found);
    *SEEN.lock().unwrap() = Some(Seen { seq, view: watched().then(|| std::sync::Arc::new(crate::face_debug::bgra(&picture, 2))), picture: std::sync::Arc::new(picture), faces: found, framing, took_ms, on });
    best
}

fn publish(commands: &UnboundedSender<Command>, framing: (f64, f64)) {
    *LOCAL.lock().unwrap() = framing;
    let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK);
    crate::video_presenter::set_framing(own, framing.0, framing.1);
    let _ = commands.send(Command::Framing { x: framing.0, y: framing.1 });
}

pub fn recentre_once(commands: UnboundedSender<Command>) {
    if detecting() {
        return;
    }
    std::thread::spawn(move || {
        DETECTING.store(true, Ordering::Relaxed);
        if let Some(d) = detector() {
            let (mut follow, tuning) = (ff::Follow::default(), crate::camera_settings::face_tuning());
            for n in 0..ff::LIVE_WINDOW as u64 {
                if let Some(at) = follow.seen(look_once(&d, n, local()), tuning.deadzone) {
                    publish(&commands, tuning.aim(at));
                }
                std::thread::sleep(Duration::from_millis(ff::LIVE_EVERY_MS));
            }
        }
        DETECTING.store(false, Ordering::Relaxed);
    });
}

pub fn follow(commands: UnboundedSender<Command>) {
    look(Some(commands));
}

pub fn watch() {
    *WATCHED.lock().unwrap() = Some(Instant::now());
    if LOOKING.load(Ordering::Relaxed) == 0 {
        look(None);
    }
}

pub fn watching() -> bool {
    watched()
}

fn watched() -> bool {
    WATCHED.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(500))
}

fn look(commands: Option<UnboundedSender<Command>>) {
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    LOOKING.store(generation, Ordering::Relaxed);
    let current = move || GENERATION.load(Ordering::Relaxed) == generation && (crate::camera::running() || crate::camera::previewing());
    let spawned = std::thread::Builder::new().name("face".into()).spawn(move || {
        if let Some(detector) = detector() {
            let mut follow = ff::Follow::default();
            let (mut sent, mut seq) = (Instant::now(), 0u64);
            let mut tuning = (crate::camera_settings::face_tuning(), Instant::now());
            while current() {
                let began = Instant::now();
                if tuning.1.elapsed() >= Duration::from_secs(1) {
                    tuning = (crate::camera_settings::face_tuning(), began);
                }
                let tuning = tuning.0;
                let live = commands.as_ref().filter(|_| enabled() && crate::camera::running());
                if live.is_some() || watched() {
                    seq += 1;
                    let at = follow.seen(look_once(&detector, seq, tuning.aim(follow.current().unwrap_or(ff::CENTRED))), tuning.deadzone);
                    if let (Some(c), Some(at)) = (live, at) {
                        publish(c, tuning.aim(at));
                        sent = Instant::now();
                    }
                }
                if let Some(c) = &commands {
                    if sent.elapsed() >= Duration::from_millis(ff::REPUBLISH_MS) {
                        sent = Instant::now();
                        publish(c, local());
                    }
                }
                let cost = SEEN.lock().unwrap().as_ref().map_or(0.0, |s| s.took_ms);
                let every = Duration::from_millis(ff::LIVE_EVERY_MS).max(Duration::from_secs_f64(cost * COST_SHARE / 1000.0));
                std::thread::sleep(every.saturating_sub(began.elapsed()));
            }
        }
        let _ = LOOKING.compare_exchange(generation, 0, Ordering::Relaxed, Ordering::Relaxed);
    });
    if spawned.is_err() {
        LOOKING.store(0, Ordering::Relaxed);
    }
}

pub fn compare() -> serde_json::Value {
    let Some(picture) = seen().map(|s| s.picture) else { return serde_json::json!({"seen": null}) };
    let gpu = crate::face_gpu::Gpu::new().and_then(|g| g.faces(&picture)).map_err(|e| e.to_string());
    let cpu = cpu_detector().map(|d| faces(&d, &picture).map_err(|e| e.to_string()));
    let (w, h, bgra) = crate::face_debug::bgra(&picture, 1);
    let rgba: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let path = std::env::temp_dir().join("gryt-face-input.png");
    let saved = image::RgbaImage::from_raw(w, h, rgba).map(|i| i.save(&path).map_err(|e| e.to_string()));
    serde_json::json!({"gpu": format!("{gpu:?}"), "cpu": format!("{cpu:?}"), "saved": format!("{saved:?} {}", path.display())})
}

pub fn stop(commands: &UnboundedSender<Command>) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    *SEEN.lock().unwrap() = None;
    publish(commands, ff::CENTRED);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_keeps_every_other_pixel_and_every_other_chroma_pair() {
        let mut data: Vec<u8> = (0..16).collect();
        data.extend(100..108);
        let half = half(&Nv12 { width: 4, height: 4, data });
        assert_eq!((half.width, half.height, half.data), (2, 2, vec![0, 2, 8, 10, 100, 101]));
    }

    #[test]
    fn a_blank_frame_has_no_face() {
        let Some(detector) = cpu_detector() else { return };
        assert!(faces(&detector, &Nv12 { width: 320, height: 180, data: vec![128; 320 * 180 * 3 / 2] }).unwrap().is_empty());
    }

    #[test]
    fn the_largest_face_wins_and_its_middle_is_the_sample() {
        let s = largest(&[(0.1, 0.1, 0.1, 0.1), (0.5, 0.2, 0.2, 0.4)]).unwrap();
        assert_eq!((s.x, s.y), (0.6, 0.4));
    }
}
