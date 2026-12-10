use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::stream_quality::{self as sq, Capabilities, Mode};
use gryt_core::video_rate::{MIN_BITRATE, RateControl, STATS_EVERY};
use gryt_core::video_wire::{Codec, Header};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, Interface, PWSTR};

use crate::h264::{Encoder, Nv12, pack, video_type};

pub const CAMERA_TRACK: u8 = 0;

const FAILED: &str = "Failed to start camera. Please try again.";
const NONE: &str = "No camera detected. Make sure one is connected.";
const BUSY: &str = "Failed to start camera — is it in use by another application?";

static GENERATION: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SENDING: AtomicBool = AtomicBool::new(false);
static KEYFRAME: AtomicBool = AtomicBool::new(false);
static FRAME_NO: AtomicU64 = AtomicU64::new(0);
static SHOWN: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static KEYS: AtomicU64 = AtomicU64::new(0);
static PACED: AtomicU64 = AtomicU64::new(0);
static NATIVE_FPS: AtomicU64 = AtomicU64::new(0);
static STAMP: AtomicU64 = AtomicU64::new(u64::MAX);
const SMOOTH: Duration = Duration::from_millis(20);
static OVERWRITTEN: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static TARGET: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static READS: AtomicU64 = AtomicU64::new(0);
static READ_US: AtomicU64 = AtomicU64::new(0);
static PRESENT_US: AtomicU64 = AtomicU64::new(0);
static NATIVE: Mutex<String> = Mutex::new(String::new());
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static SIZE: Mutex<(u32, u32)> = Mutex::new((0, 0));
static CEILINGS: Mutex<Vec<(String, Mode)>> = Mutex::new(Vec::new());
static DEVICES: Mutex<Option<(Instant, Vec<(String, String)>)>> = Mutex::new(None);
static ERROR: Mutex<Option<&str>> = Mutex::new(None);
static LOST: Mutex<Option<&str>> = Mutex::new(None);
static LAST_FRAME: Mutex<Option<Instant>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
static LATEST: Mutex<Option<Nv12>> = Mutex::new(None);
static PRESENTER: Mutex<Option<crate::video_presenter::Presenter>> = Mutex::new(None);
static SOURCE: Mutex<Option<(u64, Source)>> = Mutex::new(None);
static HELD: (Mutex<u32>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());

struct Held;

struct Device(IMFMediaSource, IMFActivate);

struct Source(IMFMediaSource);

// SAFETY: Media Foundation sources are free-threaded, and Shutdown from another thread is what ends a ReadSample blocked on a taken camera.
unsafe impl Send for Source {}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: Media Foundation asks for both once a capture source is done with; an unshut one keeps the device.
        unsafe {
            let _ = self.0.Shutdown();
            let _ = self.1.ShutdownObject();
        }
    }
}

impl Held {
    fn take() -> Held {
        let (count, freed) = &HELD;
        let mut n = freed.wait_timeout_while(count.lock().unwrap(), Duration::from_secs(2), |n| *n > 0).unwrap().0;
        *n += 1;
        Held
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let (count, freed) = &HELD;
        *count.lock().unwrap() -= 1;
        freed.notify_all();
    }
}

fn text(a: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut s, mut len) = (PWSTR::null(), 0);
    // SAFETY: Media Foundation allocates the string, read once and freed here.
    unsafe {
        a.GetAllocatedString(key, &mut s, &mut len).ok()?;
        let t = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as _));
        t
    }
}

fn sources() -> Vec<(String, String, IMFActivate)> {
    if crate::h264::start().is_err() {
        return Vec::new();
    }
    // SAFETY: Media Foundation's device enumeration; the array is read once and freed here.
    unsafe {
        let mut attrs = None;
        if MFCreateAttributes(&mut attrs, 1).is_err() {
            return Vec::new();
        }
        let Some(attrs) = attrs else { return Vec::new() };
        if attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).is_err() {
            return Vec::new();
        }
        let (mut list, mut count) = (std::ptr::null_mut(), 0u32);
        if MFEnumDeviceSources(&attrs, &mut list, &mut count).is_err() || list.is_null() {
            return Vec::new();
        }
        let found: Vec<Option<IMFActivate>> = (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list as _));
        found
            .into_iter()
            .flatten()
            .filter_map(|a| Some((text(&a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?, text(&a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?, a)))
            .collect()
    }
}

pub fn devices() -> Vec<(String, String)> {
    if crate::camera_synth::enabled() {
        return vec![(crate::camera_synth::ID.into(), crate::camera_synth::NAME.into())];
    }
    static LISTING: AtomicBool = AtomicBool::new(false);
    let cached = DEVICES.lock().unwrap().clone();
    let stale = cached.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(2));
    if stale && !LISTING.swap(true, Ordering::Relaxed) {
        std::thread::spawn(|| {
            let list = sources().into_iter().map(|(id, name, _)| (id, name)).collect();
            *DEVICES.lock().unwrap() = Some((Instant::now(), list));
            LISTING.store(false, Ordering::Relaxed);
            crate::ANIMATE_UNTIL.store(crate::now_ms() + 100, Ordering::Relaxed);
        });
    }
    cached.map(|(_, list)| list).unwrap_or_default()
}

pub fn capabilities(id: &str) -> Capabilities {
    let ceilings = CEILINGS.lock().unwrap();
    let ceiling = if crate::camera_synth::enabled() {
        let (width, height, fps) = crate::camera_synth::ceiling();
        Some(Mode { width, height, fps })
    } else {
        ceilings.iter().find(|(d, _)| d == id).or(if id.is_empty() { ceilings.first() } else { None }).map(|(_, m)| *m)
    };
    let (w, h) = *SIZE.lock().unwrap();
    let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
    let live = (RUNNING.load(Ordering::Relaxed) && w > 0).then(|| Mode { width: f64::from(w), height: f64::from(h), fps: SHOWN.load(Ordering::Relaxed) as f64 / secs });
    Capabilities { ceiling, live }
}

fn mode_of(t: &IMFMediaType) -> (u32, u32, f64) {
    // SAFETY: attribute reads on a media type the reader handed out.
    let (size, rate) = unsafe { (t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0), t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0)) };
    let (num, den) = ((rate >> 32) as u32, rate as u32);
    ((size >> 32) as u32, size as u32, if den == 0 { 0.0 } else { f64::from(num) / f64::from(den) })
}

fn inside(size: (u32, u32), fit: Option<(u32, u32)>) -> (u32, u32) {
    let Some((bw, bh)) = fit.filter(|(bw, bh)| size.0 > *bw || size.1 > *bh) else { return (size.0 & !1, size.1 & !1) };
    let k = (f64::from(bw) / f64::from(size.0.max(1))).min(f64::from(bh) / f64::from(size.1.max(1)));
    (((f64::from(size.0) * k) as u32 & !1).max(2), ((f64::from(size.1) * k) as u32 & !1).max(2))
}

fn open(device: &str, quality: &str, fps: u32) -> Result<(IMFSourceReader, Device, u32, u32), &'static str> {
    let sources = sources();
    let (id, _, activate) = sources.iter().find(|(id, _, _)| id == device).or(sources.first()).ok_or(NONE)?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: Media Foundation source reader set-up on objects made here.
    unsafe {
        let source = Device(activate.ActivateObject().map_err(|_| BUSY)?, activate.clone());
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2).map_err(|_| FAILED)?;
        let attrs = attrs.ok_or(FAILED)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(|_| FAILED)?;
        attrs.SetUINT32(&MF_LOW_LATENCY, 1).map_err(|_| FAILED)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source.0, &attrs).map_err(|_| BUSY)?;
        let mut natives = Vec::new();
        while let Ok(t) = reader.GetNativeMediaType(stream, natives.len() as u32) {
            natives.push(t);
        }
        let raw: Vec<bool> = natives.iter().map(|t| !t.IsCompressedFormat().is_ok_and(|c| c.as_bool())).collect();
        let all: Vec<(u32, u32, f64)> = natives.iter().map(mode_of).collect();
        let shadowed = |i: usize| !raw[i] && (0..all.len()).any(|j| raw[j] && all[j].0 == all[i].0 && all[j].1 == all[i].1 && all[j].2 + 0.5 >= all[i].2);
        let natives: Vec<IMFMediaType> = natives.into_iter().enumerate().filter(|(i, _)| !shadowed(*i)).map(|(_, t)| t).collect();
        let modes: Vec<(u32, u32, f64)> = natives.iter().map(mode_of).collect();
        if let Some(top) = modes.iter().copied().reduce(|a, b| (a.0.max(b.0), a.1.max(b.1), a.2.max(b.2))) {
            let mut ceilings = CEILINGS.lock().unwrap();
            ceilings.retain(|(d, _)| d != id);
            ceilings.push((id.clone(), Mode { width: f64::from(top.0), height: f64::from(top.1), fps: top.2 }));
        }
        let fit = sq::quality_box(quality);
        let picked = sq::best_mode(&modes, fit, fps);
        NATIVE_FPS.store(0, Ordering::Relaxed);
        if let Some(i) = picked {
            reader.SetCurrentMediaType(stream, None, &natives[i]).map_err(|_| FAILED)?;
            let sub = natives[i].GetGUID(&MF_MT_SUBTYPE).map(|g| format!("{g:?}")).unwrap_or_default();
            *NATIVE.lock().unwrap() = format!("{sub} {:?}", modes[i]);
            NATIVE_FPS.store(modes[i].2.to_bits(), Ordering::Relaxed);
        }
        let native = picked.map_or((640, 480), |i| (modes[i].0, modes[i].1));
        let (w, h) = inside(native, fit);
        let out = video_type(&MFVideoFormat_NV12).map_err(|_| FAILED)?;
        out.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h)).map_err(|_| FAILED)?;
        reader.SetCurrentMediaType(stream, None, &out).map_err(|_| FAILED)?;
        let (w, h, _) = reader.GetCurrentMediaType(stream).map(|t| mode_of(&t)).unwrap_or((w, h, 0.0));
        Ok((reader, source, w, h))
    }
}

fn read(reader: &IMFSourceReader, size: &mut (u32, u32)) -> windows::core::Result<Option<Nv12>> {
    let (mut flags, mut sample) = (0u32, None);
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: a synchronous ReadSample, and the buffer is read inside its lock, every row checked against its length.
    unsafe {
        reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
            return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let (w, h, _) = mode_of(&reader.GetCurrentMediaType(stream)?);
            *size = (w, h);
        }
        let Some(sample) = sample else { return Ok(None) };
        STAMP.store(sample.GetSampleTime().map_or(u64::MAX, |t| t as u64 / 10), Ordering::Relaxed);
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut data = vec![0u8; w * h * 3 / 2];
        if let Ok(two_d) = buffer.cast::<IMF2DBuffer2>() {
            let (mut scan, mut pitch, mut start, mut len) = (std::ptr::null_mut(), 0i32, std::ptr::null_mut(), 0u32);
            two_d.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut scan, &mut pitch, &mut start, &mut len)?;
            let fits = |row: usize| {
                let at = scan as isize + row as isize * pitch as isize - start as isize;
                at >= 0 && at as usize + w <= len as usize
            };
            let whole = fits(0) && fits(h * 3 / 2 - 1);
            if whole {
                for (row, out) in data.chunks_exact_mut(w).enumerate() {
                    std::ptr::copy_nonoverlapping(scan.offset(row as isize * pitch as isize), out.as_mut_ptr(), w);
                }
            }
            two_d.Unlock2D()?;
            if !whole {
                return Ok(None);
            }
        } else {
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut at, None, Some(&mut len))?;
            let whole = len as usize >= data.len();
            if whole {
                std::ptr::copy_nonoverlapping(at, data.as_mut_ptr(), data.len());
            }
            buffer.Unlock()?;
            if !whole {
                return Ok(None);
            }
        }
        Ok(Some(Nv12 { width: size.0, height: size.1, data }))
    }
}

fn mirror(frame: &mut Nv12) {
    let w = frame.width as usize;
    let luma = w * frame.height as usize;
    let (y, uv) = frame.data.split_at_mut(luma);
    for row in y.chunks_exact_mut(w) {
        row.reverse();
    }
    for row in uv.chunks_exact_mut(w) {
        row.reverse();
        for pair in row.chunks_exact_mut(2) {
            pair.swap(0, 1);
        }
    }
}

pub fn start(device: &str, quality: &str, fps: u32, kbps: u32, send: bool) -> Result<(), &'static str> {
    stop();
    *ERROR.lock().unwrap() = None;
    SENDING.store(send, Ordering::Relaxed);
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let flipped = crate::user_store_file::read().get("cameraFlipped", serde_json::json!(false)).as_bool().unwrap_or(false);
    for counter in [&SHOWN, &SENT, &BYTES, &ENCODE_US, &READS, &READ_US, &PRESENT_US] {
        counter.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    *LAST_FRAME.lock().unwrap() = Some(Instant::now());
    KEYFRAME.store(true, Ordering::Relaxed);
    crate::video_send::UNWATCHED[CAMERA_TRACK as usize].store(false, Ordering::Relaxed);
    RUNNING.store(true, Ordering::Relaxed);
    let (device, quality) = (device.to_string(), quality.to_string());
    std::thread::Builder::new()
        .name("camera-capture".into())
        .spawn(move || {
            let _held = Held::take();
            if GENERATION.load(Ordering::Relaxed) != generation {
                return;
            }
            let _ = crate::h264::start();
            if crate::camera_synth::enabled() {
                let (w, h) = crate::camera_synth::size(&quality);
                let mut presenter = PRESENTER.lock().unwrap().take();
                capture(generation, synthetic(fps), &mut presenter, w, h, fps, kbps, flipped);
                *PRESENTER.lock().unwrap() = presenter;
                return;
            }
            match open(&device, &quality, fps) {
                Ok((reader, source, w, h)) => {
                    *SOURCE.lock().unwrap() = Some((generation, Source(source.0.clone())));
                    let mut presenter = PRESENTER.lock().unwrap().take();
                    capture(generation, |size| read(&reader, size), &mut presenter, w, h, fps, kbps, flipped);
                    *PRESENTER.lock().unwrap() = presenter;
                    SOURCE.lock().unwrap().take_if(|(g, _)| *g == generation);
                }
                Err(e) => failed(generation, e),
            }
        })
        .map_err(|_| {
            stop();
            FAILED
        })?;
    Ok(())
}

fn failed(generation: u64, e: &'static str) {
    if GENERATION.load(Ordering::Relaxed) == generation {
        *ERROR.lock().unwrap() = Some(e);
        if SENDING.load(Ordering::Relaxed) {
            *LOST.lock().unwrap() = Some(e);
        }
        RUNNING.store(false, Ordering::Relaxed);
    }
}

pub fn take_failure() -> Option<&'static str> {
    if RUNNING.load(Ordering::Relaxed) && LAST_FRAME.lock().unwrap().is_some_and(|t| t.elapsed() > Duration::from_secs(10)) {
        eprintln!("camera   no frame for 10 s");
        failed(GENERATION.load(Ordering::Relaxed), BUSY);
        stop();
    }
    LOST.lock().unwrap().take()
}

fn lost(e: &windows::core::Error) -> &'static str {
    match e.code() {
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => NONE,
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED => BUSY,
        _ => FAILED,
    }
}

pub fn error() -> Option<&'static str> {
    *ERROR.lock().unwrap()
}

fn synthetic(fps: u32) -> impl FnMut(&mut (u32, u32)) -> windows::core::Result<Option<Nv12>> {
    let every = Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1, 60)));
    let mut due = Instant::now();
    let mut n = 0u32;
    move |size| {
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        due = due.max(Instant::now() - every) + every;
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut data = vec![0u8; w * h * 3 / 2];
        let (luma, chroma) = data.split_at_mut(w * h);
        crate::camera_synth::draw(w, h, n, false, luma, w, chroma, w);
        n = n.wrapping_add(1);
        Ok(Some(Nv12 { width: size.0, height: size.1, data }))
    }
}

// The smallest value seen in the last two windows, so one slow start or a clock step ages out.
#[derive(Default)]
struct MinWindow {
    now: Option<i64>,
    last: Option<i64>,
    since: Option<Instant>,
}

impl MinWindow {
    fn push(&mut self, v: i64, at: Instant) -> i64 {
        if self.since.is_none_or(|s| at.duration_since(s) >= Duration::from_secs(2)) {
            (self.last, self.now, self.since) = (self.now, None, Some(at));
        }
        self.now = Some(self.now.map_or(v, |n| n.min(v)));
        self.last.map_or(self.now.unwrap(), |l| l.min(self.now.unwrap()))
    }
}

fn capture(generation: u64, mut next: impl FnMut(&mut (u32, u32)) -> windows::core::Result<Option<Nv12>>, presenter: &mut Option<crate::video_presenter::Presenter>, w: u32, h: u32, fps: u32, kbps: u32, flipped: bool) {
    if GENERATION.load(Ordering::Relaxed) != generation {
        return;
    }
    *SIZE.lock().unwrap() = (w, h);
    if presenter.is_none() {
        // One presenter per run: GPUI keeps the first swap chain an on-screen tile drew.
        *presenter = crate::video_presenter::Presenter::new(crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, CAMERA_TRACK)).ok();
    }
    // Reading and encoding on one thread falls behind the camera, and the reader then hands out a queued, stale frame.
    let newest: (Mutex<(Option<Nv12>, bool)>, std::sync::Condvar) = (Mutex::new((None, false)), std::sync::Condvar::new());
    std::thread::scope(|s| {
        s.spawn(|| work(generation, &newest, presenter, fps, kbps, flipped));
        let mut size = (w, h);
        // Only a camera faster than the chosen rate needs thinning; at its own rate a late frame then an early one is jitter.
        let mut pace = (f64::from_bits(NATIVE_FPS.load(Ordering::Relaxed)) > f64::from(fps) + 1.0).then(|| gryt_core::video_rate::FramePace::new(fps));
        STAMP.store(u64::MAX, Ordering::Relaxed);
        let epoch = Instant::now();
        let mut lead = MinWindow::default();
        while GENERATION.load(Ordering::Relaxed) == generation {
            let was = size;
            let asked = Instant::now();
            let read = next(&mut size);
            READS.fetch_add(1, Ordering::Relaxed);
            READ_US.fetch_add(asked.elapsed().as_micros() as u64, Ordering::Relaxed);
            if size != was && GENERATION.load(Ordering::Relaxed) == generation {
                *SIZE.lock().unwrap() = size;
            }
            let frame = match read {
                Ok(Some(f)) => f,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("camera   {e}");
                    failed(generation, lost(&e));
                    break;
                }
            };
            // Media Foundation hands frames over late and then in pairs; release them on the camera's own clock instead.
            let stamp = STAMP.load(Ordering::Relaxed);
            if stamp != u64::MAX {
                let now = Instant::now();
                let ahead = now.duration_since(epoch).as_micros() as i64 - stamp as i64;
                let base = lead.push(ahead, now);
                let release = epoch + Duration::from_micros((stamp as i64 + base).max(0) as u64) + SMOOTH;
                std::thread::sleep(release.saturating_duration_since(now));
            }
            if pace.as_mut().is_some_and(|p| !p.take(Instant::now())) {
                PACED.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if newest.0.lock().unwrap().0.replace(frame).is_some() {
                OVERWRITTEN.fetch_add(1, Ordering::Relaxed);
            }
            newest.1.notify_one();
        }
        newest.0.lock().unwrap().1 = true;
        newest.1.notify_one();
    });
    if GENERATION.load(Ordering::Relaxed) == generation {
        RUNNING.store(false, Ordering::Relaxed);
    }
}

fn work(generation: u64, newest: &(Mutex<(Option<Nv12>, bool)>, std::sync::Condvar), presenter: &mut Option<crate::video_presenter::Presenter>, fps: u32, kbps: u32, flipped: bool) {
    // The pacer needs 1 ms timer ticks; at 15.6 ms the viewer reads the gaps as loss and the rate drops to the floor.
    let _fine = crate::video_send::FineTimer::new();
    let (mut encoder, mut broken): (Option<(Encoder, (u32, u32))>, bool) = (None, false);
    let (mut rate, mut set, mut sent, mut paused) = (None::<RateControl>, 0u32, 0u64, false);
    let (started, mut checked) = (Instant::now(), Instant::now());
    loop {
        let mut frame = {
            let mut slot = newest.0.lock().unwrap();
            while slot.0.is_none() && !slot.1 {
                slot = newest.1.wait(slot).unwrap();
            }
            match slot.0.take() {
                Some(f) => f,
                None => return,
            }
        };
        if GENERATION.load(Ordering::Relaxed) != generation {
            return;
        }
        let began = Instant::now();
        if flipped {
            mirror(&mut frame);
        }
        SHOWN.fetch_add(1, Ordering::Relaxed);
        if WANTED.swap(false, Ordering::Relaxed) {
            *LATEST.lock().unwrap() = Some(crate::face::half(&frame));
        }
        *LAST_FRAME.lock().unwrap() = Some(began);
        if let Some(p) = presenter.as_mut() {
            let shown = Instant::now();
            let _ = p.present(&frame);
            PRESENT_US.fetch_add(shown.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
        if broken || !SENDING.load(Ordering::Relaxed) {
            continue;
        }
        let size = (frame.width, frame.height);
        if encoder.as_ref().is_none_or(|(_, s)| *s != size) {
            let bitrate = kbps.max(sq::share_kbps_floor(size.0, size.1, fps)).saturating_mul(1000);
            match Encoder::new(size.0, size.1, fps, bitrate) {
                Ok(e) => {
                    encoder = Some((e, size));
                    (rate, set) = (Some(RateControl::new(f64::from(bitrate), MIN_BITRATE, f64::from(bitrate))), bitrate);
                    TARGET.store(u64::from(bitrate), Ordering::Relaxed);
                }
                Err(e) => {
                    eprintln!("camera   {e}");
                    broken = true;
                    continue;
                }
            }
        }
        let Some((enc, _)) = encoder.as_mut() else { continue };
        if crate::video_send::UNWATCHED[CAMERA_TRACK as usize].load(Ordering::Relaxed) {
            paused = true;
            continue;
        }
        if std::mem::take(&mut paused) {
            KEYFRAME.store(true, Ordering::Relaxed);
        }
        if let Some(rate) = rate.as_mut().filter(|_| began.duration_since(checked) >= STATS_EVERY) {
            let report = crate::video_send::viewer_report(CAMERA_TRACK);
            let want = rate.update(started.elapsed().as_secs_f64() * 1000.0, sent, report) as u32;
            if want * 10 < set * 9 {
                println!("camera   cut to {} kbps, sent {:.0} kbps, viewer {report:?}", want / 1000, rate.sent / 1000.0);
            }
            if want != set && enc.set_bitrate(want).is_ok() {
                set = want;
                TARGET.store(u64::from(want), Ordering::Relaxed);
            }
            checked = began;
        }
        let key = KEYFRAME.swap(false, Ordering::Relaxed);
        match enc.encode(&frame, key) {
            Ok(out) => {
                if key && !out.iter().any(|e| e.keyframe) {
                    KEYFRAME.store(true, Ordering::Relaxed);
                }
                for e in out {
                    let head = Header {
                        keyframe: e.keyframe,
                        track: CAMERA_TRACK,
                        codec: Codec::H264 as u8,
                        frame: FRAME_NO.fetch_add(1, Ordering::Relaxed) as u16,
                        piece: 0,
                        pieces: 1,
                        layer: 0,
                        timestamp: crate::video_receive::server_now_us(),
                    };
                    BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    SENT.fetch_add(1, Ordering::Relaxed);
                    KEYS.fetch_add(u64::from(e.keyframe), Ordering::Relaxed);
                    sent += e.data.len() as u64;
                    crate::video_receive::send(head, e.data);
                }
            }
            Err(e) => eprintln!("camera   {e}"),
        }
        ENCODE_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

pub fn stop() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    RUNNING.store(false, Ordering::Relaxed);
    if let Some((_, source)) = SOURCE.lock().unwrap().take() {
        // SAFETY: shutting down a source the capture thread may be blocked reading; off the UI thread in case the driver stalls.
        std::thread::spawn(move || {
            let source = source;
            unsafe { let _ = source.0.Shutdown(); }
        });
    }
}

pub fn latest_half() -> Option<Nv12> {
    LATEST.lock().unwrap().take();
    WANTED.store(true, Ordering::Relaxed);
    for _ in 0..200 {
        if let Some(half) = LATEST.lock().unwrap().take() {
            return Some(half);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    WANTED.store(false, Ordering::Relaxed);
    None
}

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed) && SENDING.load(Ordering::Relaxed)
}

pub fn previewing() -> bool {
    RUNNING.load(Ordering::Relaxed) && !SENDING.load(Ordering::Relaxed)
}

pub fn go_live() {
    KEYFRAME.store(true, Ordering::Relaxed);
    SENDING.store(true, Ordering::Relaxed);
}

pub fn keyframe_wanted() {
    KEYFRAME.store(true, Ordering::Relaxed);
}

pub fn frames() -> u64 {
    SHOWN.load(Ordering::Relaxed)
}

pub fn stats() -> serde_json::Value {
    let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
    let sent = SENT.load(Ordering::Relaxed);
    serde_json::json!({
        "camera": running(),
        "preview": previewing(),
        "size": *SIZE.lock().unwrap(),
        "ceiling": capabilities("").ceiling.map(|m| (m.width, m.height, m.fps)),
        "sent": sent,
        "keys": KEYS.load(Ordering::Relaxed),
        "paced": PACED.load(Ordering::Relaxed),
        "overwritten": OVERWRITTEN.load(Ordering::Relaxed),
        "fps": sent as f64 / secs,
        "kbps": BYTES.load(Ordering::Relaxed) as f64 * 8.0 / 1000.0 / secs,
        "targetKbps": TARGET.load(Ordering::Relaxed) / 1000,
        "encodeMs": ENCODE_US.load(Ordering::Relaxed) as f64 / sent.max(1) as f64 / 1000.0,
        "reads": READS.load(Ordering::Relaxed) as f64 / secs,
        "readMs": READ_US.load(Ordering::Relaxed) as f64 / READS.load(Ordering::Relaxed).max(1) as f64 / 1000.0,
        "presentMs": PRESENT_US.load(Ordering::Relaxed) as f64 / SHOWN.load(Ordering::Relaxed).max(1) as f64 / 1000.0,
        "native": NATIVE.lock().unwrap().clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_start_ages_out_after_two_windows() {
        let (t, mut w) = (Instant::now(), MinWindow::default());
        assert_eq!(w.push(50, t), 50);
        assert_eq!(w.push(10, t + Duration::from_millis(500)), 10);
        assert_eq!(w.push(30, t + Duration::from_secs(2)), 10);
        assert_eq!(w.push(40, t + Duration::from_secs(4)), 30);
    }

    #[test]
    fn a_flip_mirrors_both_planes_and_keeps_chroma_pairs() {
        let mut f = Nv12 { width: 4, height: 2, data: vec![1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 20, 21] };
        mirror(&mut f);
        assert_eq!(f.data, [4, 3, 2, 1, 8, 7, 6, 5, 20, 21, 10, 11]);
    }

    #[test]
    fn a_size_past_the_box_shrinks_into_it_evenly() {
        assert_eq!(inside((1920, 1080), Some((1280, 720))), (1280, 720));
        assert_eq!(inside((1440, 1080), Some((1280, 720))), (960, 720));
        assert_eq!(inside((640, 480), Some((1280, 720))), (640, 480));
        assert_eq!(inside((1921, 1081), None), (1920, 1080));
    }
}
