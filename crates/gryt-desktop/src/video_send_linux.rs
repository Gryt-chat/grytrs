use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::video_rate::{AutoSize, MIN_BITRATE, RateControl, STATS_EVERY};
use gryt_core::video_wire::{Codec, Header};

use crate::capture_sources::{Source, portal_of};
use crate::h264::{Encoder, Nv12};
use crate::pipewire::{Capture, Frame};

static KEYFRAMES: AtomicU64 = AtomicU64::new(0);
static FRAME_NOS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static TARGET_KBPS: Mutex<u32> = Mutex::new(0);
static VIEWER_LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_DELAY: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_HEARD: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static VIEWER_RATE: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
pub static UNWATCHED: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static RUNNING: Mutex<Vec<(u8, u64, std::sync::mpsc::SyncSender<()>)>> = Mutex::new(Vec::new());
static STARTS: AtomicU64 = AtomicU64::new(0);
// A still screen sends nothing new, so a viewer who asks for a keyframe gets the last picture again after this long.
const STILL_FOR: Duration = Duration::from_millis(250);

fn take_keyframe(track: u8) -> bool {
    KEYFRAMES.fetch_and(!(1 << track), Ordering::Relaxed) & (1 << track) != 0
}

pub fn tracks() -> Vec<u8> {
    RUNNING.lock().unwrap().iter().map(|(t, _, _)| *t).collect()
}

pub fn start_on(track: u8, source: &Source, fps: u32, height: u32, kbps: u32) {
    let track = track.clamp(1, 63);
    stop_track(track);
    let portal = portal_of(source);
    let x11 = source.x11();
    if portal.is_none() && x11.is_none() {
        return eprintln!("share    that screen's portal session is gone");
    }
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let id = STARTS.fetch_add(1, Ordering::Relaxed);
    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    UNWATCHED[track as usize].store(false, Ordering::Relaxed);
    {
        let mut running = RUNNING.lock().unwrap();
        if running.is_empty() {
            for counter in [&SENT, &BYTES, &ENCODE_US] {
                counter.store(0, Ordering::Relaxed);
            }
            *STARTED.lock().unwrap() = Some(Instant::now());
        }
        running.push((track, id, stop_tx));
    }
    *TARGET_KBPS.lock().unwrap() = kbps;
    let node = source.node();
    std::thread::Builder::new()
        .name("screen-share".into())
        .spawn(move || {
            let opened = match (&portal, x11) {
                (Some(p), _) => p.remote().and_then(|fd| Capture::open(fd, node)).map(|(c, l)| (Box::new(c) as Box<dyn std::any::Any>, l)),
                (None, Some(target)) => crate::x11_share::capture(target, fps).map(|(c, l)| (Box::new(c) as Box<dyn std::any::Any>, l)),
                (None, None) => Err("no capture".to_string()),
            };
            match opened {
                Ok((capture, latest)) => {
                    encode(track, fps, height, kbps, &latest, stop_rx);
                    drop(capture);
                }
                Err(e) => eprintln!("share    {e}"),
            }
            drop(portal);
            RUNNING.lock().unwrap().retain(|(t, i, _)| (*t, *i) != (track, id));
            crate::share_health::clear(track);
            crate::wake();
        })
        .ok();
}

fn encode(track: u8, fps: u32, height: u32, kbps: u32, latest: &crate::pipewire::Latest, stop_rx: std::sync::mpsc::Receiver<()>) {
    let mut rate = RateControl::new(kbps as f64 * 1000.0, MIN_BITRATE, kbps as f64 * 1000.0);
    let mut auto = AutoSize::new(height, kbps as f64 * 1000.0);
    let (mut set_kbps, mut sent, epoch, mut read, mut paused) = (kbps, 0u64, Instant::now(), Instant::now(), false);
    let (mut encoder, mut last, mut last_at) = (None::<Encoder>, None::<Nv12>, Instant::now());
    let every = Duration::from_secs_f64(0.9 / f64::from(fps.max(1)));
    while stop_rx.try_recv().is_err() && !latest.ended.load(Ordering::Relaxed) {
        let picture = match latest.take(Duration::from_millis(50)) {
            Some(frame) if last_at.elapsed() >= every => {
                let want = auto.height().min(frame.height) & !1;
                let width = ((u64::from(frame.width) * u64::from(want) / u64::from(frame.height.max(1))) as u32 & !1).max(2);
                let nv12 = scaled(&frame, width, want.max(2));
                latest.give_back(frame.data);
                nv12
            }
            Some(frame) => {
                latest.give_back(frame.data);
                continue;
            }
            None if KEYFRAMES.load(Ordering::Relaxed) & 1 << track != 0 && last_at.elapsed() >= STILL_FOR => match last.take() {
                Some(p) => p,
                None => continue,
            },
            None => continue,
        };
        last_at = Instant::now();
        if UNWATCHED[track as usize].load(Ordering::Relaxed) {
            paused = true;
            last = Some(picture);
            continue;
        }
        if std::mem::take(&mut paused) {
            KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
        }
        let began = Instant::now();
        if began.duration_since(read) >= STATS_EVERY || VIEWER_HEARD[track as usize].load(Ordering::Relaxed) {
            let viewer = viewer_report(track);
            let at = began.duration_since(epoch).as_secs_f64() * 1000.0;
            let want = (rate.update(at, sent, viewer) / 1000.0) as u32;
            if let Some(h) = auto.update(at, f64::from(want) * 1000.0, rate.sent, fps) {
                println!("share    track {track}: now {h}p");
            }
            crate::share_health::lowered(track, if auto.lowered() { auto.height() } else { 0 });
            crate::share_health::note(track, want, kbps, viewer.map_or(0.0, |v| v.0));
            if want != set_kbps && encoder.as_mut().is_some_and(|e| e.set_kbps(want).is_ok()) {
                set_kbps = want;
                *TARGET_KBPS.lock().unwrap() = want;
            }
            read = began;
        }
        let size = (picture.width, picture.height);
        if encoder.as_ref().is_none_or(|e| e.size() != size) {
            match Encoder::new(size.0, size.1, fps, set_kbps) {
                Ok(e) => encoder = Some(e),
                Err(e) => return eprintln!("share    {e}"),
            }
            KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
        }
        let Some(enc) = encoder.as_mut() else { return };
        let key = take_keyframe(track);
        let stamp = crate::video_receive::server_now_us();
        match enc.encode(&picture, key) {
            Ok(out) => {
                if key && !out.iter().any(|e| e.keyframe) {
                    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                }
                for e in out {
                    let head = Header { keyframe: e.keyframe, track, codec: Codec::H264 as u8, frame: FRAME_NOS[track as usize].fetch_add(1, Ordering::Relaxed) as u16, piece: 0, pieces: 1, layer: 0, timestamp: stamp };
                    BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    SENT.fetch_add(1, Ordering::Relaxed);
                    sent += e.data.len() as u64;
                    crate::video_receive::send(head, e.data);
                }
            }
            Err(e) => eprintln!("share    {e}"),
        }
        ENCODE_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
        last = Some(picture);
    }
}

fn scaled(frame: &Frame, width: u32, height: u32) -> Nv12 {
    let (sw, sh, dw, dh) = (frame.width as usize, frame.height as usize, width as usize, height as usize);
    let (r, b) = if frame.rgb_order { (0, 2) } else { (2, 0) };
    let mut bgra = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y * sh + sh / 2) / dh).min(sh - 1));
        for x in 0..dw {
            let (x0, x1) = (x * sw / dw, ((x * sw + sw / 2) / dw).min(sw - 1));
            let mut sum = [0u32; 3];
            for (sx, sy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                let p = &frame.data[sy * frame.stride + sx * 4..];
                sum = [sum[0] + u32::from(p[b]), sum[1] + u32::from(p[1]), sum[2] + u32::from(p[r])];
            }
            bgra[(y * dw + x) * 4..][..3].copy_from_slice(&sum.map(|s| (s / 4) as u8));
        }
    }
    Nv12 { width, height, data: gryt_core::video_pixels::bgra_to_nv12(dw, dh, &bgra) }
}

pub fn stop() {
    for (_, _, stop) in RUNNING.lock().unwrap().drain(..) {
        let _ = stop.try_send(());
    }
}

pub fn stop_track(track: u8) {
    let mut running = RUNNING.lock().unwrap();
    if let Some(at) = running.iter().position(|(t, _, _)| *t == track) {
        let _ = running.remove(at).2.try_send(());
    }
}

pub fn codecs(_: u8, _: u8) {}

pub fn sound_tracks(_: Option<u8>, _: Vec<(u32, u8)>) {}

pub fn pid_of(_: &Source) -> Option<u32> {
    None
}

pub fn is_own(_: &Source) -> bool {
    false
}

pub fn demanded(track: u8, watchers: u8, demand: &gryt_core::video_wire::Demand) {
    let t = track as usize;
    if t >= 64 {
        return;
    }
    VIEWER_LOSS[t].fetch_max(demand.loss, Ordering::Relaxed);
    VIEWER_DELAY[t].fetch_max(demand.delay, Ordering::Relaxed);
    if demand.rate > 0 {
        let _ = VIEWER_RATE[t].fetch_update(Ordering::Relaxed, Ordering::Relaxed, |r| Some(if r == 0 { demand.rate } else { r.min(demand.rate) }));
    }
    VIEWER_HEARD[t].store(true, Ordering::Relaxed);
    UNWATCHED[t].store(watchers == 0, Ordering::Relaxed);
}

pub fn viewer_report(track: u8) -> Option<(f64, f64, f64)> {
    let t = track as usize;
    let loss = VIEWER_LOSS[t].swap(0, Ordering::Relaxed) as f64 / 255.0;
    let delay = VIEWER_DELAY[t].swap(0, Ordering::Relaxed) as f64 * 4.0;
    let rate = VIEWER_RATE[t].swap(0, Ordering::Relaxed) as f64 * 1000.0;
    VIEWER_HEARD[t].swap(false, Ordering::Relaxed).then_some((loss, delay, rate))
}

pub fn keyframe_wanted_on(track: u8) {
    if track < 64 {
        KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    }
}

pub fn verb(line: &str) -> serde_json::Value {
    match line.split_whitespace().next() {
        Some("stop") => {
            stop();
            serde_json::json!({ "ok": true })
        }
        Some("stats") => {
            let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
            let sent = SENT.load(Ordering::Relaxed);
            serde_json::json!({
                "sharing": !RUNNING.lock().unwrap().is_empty(),
                "tracks": tracks(),
                "fps": sent as f64 / secs,
                "kbps": BYTES.load(Ordering::Relaxed) as f64 * 8.0 / 1000.0 / secs,
                "targetKbps": *TARGET_KBPS.lock().unwrap(),
                "encodeMs": ENCODE_US.load(Ordering::Relaxed) as f64 / sent.max(1) as f64 / 1000.0,
            })
        }
        _ => serde_json::json!({ "error": "share stop | stats" }),
    }
}

#[cfg(test)]
mod tests {
    // GRYT_PW_NODE=<id of a video node, e.g. PipeWire's videotestsrc> with PipeWire running.
    #[test]
    #[ignore]
    fn a_pipewire_node_captures_and_encodes() {
        let node = std::env::var("GRYT_PW_NODE").unwrap().parse().unwrap();
        let socket = std::os::unix::net::UnixStream::connect(format!("{}/pipewire-0", std::env::var("XDG_RUNTIME_DIR").unwrap())).unwrap();
        let (_capture, latest) = crate::pipewire::Capture::open(socket.into(), node).unwrap();
        let frame = (0..100).find_map(|_| latest.take(std::time::Duration::from_millis(100))).expect("a frame within 10 s");
        let (w, h) = ((frame.width / 2) & !1, (frame.height / 2) & !1);
        let picture = super::scaled(&frame, w, h);
        let mut encoder = crate::h264::Encoder::new(w, h, 30, 2000).unwrap();
        let out = encoder.encode(&picture, true).unwrap();
        println!("captured {}x{}, encoded {}x{} to {} bytes", frame.width, frame.height, w, h, out.iter().map(|e| e.data.len()).sum::<usize>());
        assert!(out.iter().any(|e| e.keyframe));
    }

    #[test]
    fn a_frame_scales_to_half_with_its_colours() {
        let (w, h) = (8u32, 4u32);
        let data: Vec<u8> = (0..w * h).flat_map(|_| [255, 0, 0, 255]).collect();
        let frame = super::Frame { width: w, height: h, stride: w as usize * 4, rgb_order: true, data };
        let nv12 = super::scaled(&frame, 4, 2);
        assert_eq!((nv12.width, nv12.height, nv12.data.len()), (4, 2, 12));
        assert!(nv12.data[0] < 90 && nv12.data[8] < 128 && nv12.data[9] > 200, "red stays red: {:?}", nv12.data);
    }
}
