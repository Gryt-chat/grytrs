use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};

use crate::video_send::Captured;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFDictionaryCreate(alloc: *const c_void, keys: *const *const c_void, values: *const *const c_void, n: isize, kcb: *const c_void, vcb: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferIOSurfacePropertiesKey: *const c_void;
    fn CVPixelBufferCreate(alloc: *const c_void, w: usize, h: usize, format: u32, attrs: *const c_void, out: *mut *mut c_void) -> i32;
}

#[repr(C)]
struct Usage {
    user: [i64; 2],
    system: [i64; 2],
    rest: [i64; 14],
}

unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Usage) -> i32;
}

fn cpu_secs() -> f64 {
    let mut u = Usage { user: [0; 2], system: [0; 2], rest: [0; 14] };
    // SAFETY: getrusage fills the struct it is handed.
    unsafe { getrusage(0, &mut u) };
    (u.user[0] + u.system[0]) as f64 + (u.user[1] + u.system[1]) as f64 / 1e6
}

fn env(name: &str, or: u32) -> u32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn picture(w: usize, h: usize, n: usize) -> CFRetained<CVPixelBuffer> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: an IOSurface-backed pixel buffer, as ScreenCaptureKit hands over, written inside its lock.
    unsafe {
        let empty = CFDictionaryCreate(std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        let keys = [kCVPixelBufferIOSurfacePropertiesKey];
        let attrs = CFDictionaryCreate(std::ptr::null(), keys.as_ptr(), [empty].as_ptr(), 1, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        assert_eq!(CVPixelBufferCreate(std::ptr::null(), w, h, u32::from_be_bytes(*b"420v"), attrs, &mut raw), 0);
        CFRelease(attrs);
        CFRelease(empty);
        let buffer: CFRetained<CVPixelBuffer> = CFRetained::from_raw(NonNull::new(raw.cast()).unwrap());
        CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        let (luma, stride) = (CVPixelBufferGetBaseAddressOfPlane(&buffer, 0).cast::<u8>(), CVPixelBufferGetBytesPerRowOfPlane(&buffer, 0));
        let mut seed = (n as u32).wrapping_mul(2654435761) | 1;
        for y in 0..h {
            let row = std::slice::from_raw_parts_mut(luma.add(y * stride), w);
            for (x, px) in row.iter_mut().enumerate() {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let bar = (x + n * 16) % w < w / 10 || (y + n * 9) % h < h / 12;
                let text = (x / 6 + y / 10) % 7 == 0 && (y / 40 + n) % 3 == 0;
                *px = if bar { 230 } else if text { 20 } else { (40 + (x * 150 / w) as u32 + (seed & 15)) as u8 };
            }
        }
        let (chroma, stride) = (CVPixelBufferGetBaseAddressOfPlane(&buffer, 1).cast::<u8>(), CVPixelBufferGetBytesPerRowOfPlane(&buffer, 1));
        for y in 0..h / 2 {
            let row = std::slice::from_raw_parts_mut(chroma.add(y * stride), w);
            for x in 0..w / 2 {
                row[x * 2] = (64 + (y + n * 4) % (h / 2) * 128 / (h / 2)) as u8;
                row[x * 2 + 1] = (64 + x * 128 / (w / 2)) as u8;
            }
        }
        CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        buffer
    }
}

async fn join(sfu: &str, user: &str) -> (gryt_core::sfu::AudioUdp, gryt_core::sfu::SfuLink) {
    let grant: gryt_core::protocol::VoiceGrant = serde_json::from_value(serde_json::json!({
        "sfu_url": sfu,
        "join_token": { "room_id": "bench_voice", "server_id": "bench", "server_password": "bench", "user_id": user },
    }))
    .unwrap();
    gryt_core::sfu::join(&grant).await.unwrap()
}

fn register(control: &str) {
    use tokio_tungstenite::tungstenite::{Message, connect};
    let (mut ws, _) = connect(format!("{control}/server")).unwrap();
    let data = serde_json::json!({ "server_id": "bench", "server_password": "bench", "room_id": "bench_voice" }).to_string();
    ws.send(Message::Text(serde_json::json!({ "event": "server_register", "data": data }).to_string().into())).unwrap();
    std::thread::spawn(move || while ws.read().is_ok() {});
    std::thread::sleep(Duration::from_millis(200));
}

struct Pictures(Vec<CFRetained<CVPixelBuffer>>);
// SAFETY: CoreVideo buffers are retained and read from any thread.
unsafe impl Send for Pictures {}

// Run the SFU with AUDIO_UDP_PORT and VIDEO_TRANSPORT=true, then this with BENCH_ROLE=recv and, once it has joined, BENCH_ROLE=send.
#[test]
#[ignore]
fn share_through_a_local_sfu() {
    let sfu = std::env::var("BENCH_SFU").unwrap_or_else(|_| "ws://127.0.0.1:6340".into());
    let control = std::env::var("BENCH_CONTROL").unwrap_or_else(|_| "ws://127.0.0.1:6341".into());
    let role = std::env::var("BENCH_ROLE").unwrap_or_default();
    let (w, h, fps, secs) = (env("BENCH_W", 3840), env("BENCH_H", 2160), env("BENCH_FPS", 240), env("BENCH_SECS", 10));
    let frames = Pictures(if role == "send" { (0..24).map(|n| picture(w as usize, h as usize, n)).collect() } else { Vec::new() });
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async move {
        if role == "recv" {
            register(&control);
        }
        let (_, link) = join(&sfu, &role).await;
        let offer = link.video.clone().expect("the SFU offers no video; set VIDEO_TRANSPORT=true");
        tokio::spawn(crate::video_receive::run(offer));
        tokio::spawn(link.keep_alive_with_video(|_| {}, crate::video_receive::set_senders));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (mut cpu, mut at) = (cpu_secs(), Instant::now());
        if role == "recv" {
            crate::share_ui::set_watched("send", crate::video_send::SCREEN_TRACK, true);
            for _ in 0..secs + 4 {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let id = crate::video_receive::sender_of("send").map(|s| crate::video_receive::underlay_of(s, crate::video_send::SCREEN_TRACK));
                let (c, t) = (cpu_secs(), Instant::now());
                if let Some(st) = id.and_then(crate::video_receive::stats_of) {
                    println!(
                        "recv {}x{} {:.1} fps {:.0} kbps decode {:.2} ms arrival {:?} ms freezes {} cpu {:.0}%",
                        st.width, st.height, st.fps, st.kbps, st.decode_ms, st.arrival_ms, st.freezes, (c - cpu) / t.duration_since(at).as_secs_f64() * 100.0
                    );
                }
                (cpu, at) = (c, t);
            }
            return;
        }
        let kbps = env("BENCH_KBPS", 0).max(gryt_core::stream_quality::share_kbps_floor(w, h, fps));
        let (tx, rx) = std::sync::mpsc::sync_channel::<Captured>(1);
        let (_stop, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
        crate::video_send::reset_stats();
        std::thread::spawn(move || crate::video_send::encode(crate::video_send::SCREEN_TRACK, w, h, fps, kbps, rx, stop_rx));
        static OFFERED: AtomicU64 = AtomicU64::new(0);
        static REFUSED: AtomicU64 = AtomicU64::new(0);
        std::thread::spawn(move || {
            let frames = frames;
            let every = Duration::from_secs_f64(1.0 / f64::from(fps));
            let mut next = Instant::now();
            for n in 0.. {
                // SAFETY: a CVPixelBuffer is a CVImageBuffer.
                let image = unsafe { CFRetained::from_raw(NonNull::new(CFRetained::into_raw(frames.0[n % frames.0.len()].clone()).as_ptr().cast()).unwrap()) };
                OFFERED.fetch_add(1, Ordering::Relaxed);
                if tx.try_send(Captured(image, crate::video_receive::server_now_us())).is_err() {
                    REFUSED.fetch_add(1, Ordering::Relaxed);
                }
                next += every;
                if let Some(wait) = next.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
            }
        });
        let (mut offered, mut refused) = (0, 0);
        for _ in 0..secs {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let (c, t) = (cpu_secs(), Instant::now());
            let (o, r) = (OFFERED.load(Ordering::Relaxed), REFUSED.load(Ordering::Relaxed));
            let s = crate::video_send::verb("stats");
            println!(
                "send {w}x{h}@{fps} {} offered {} refused {} | fps {:.1} kbps {:.0} target {} encode {:.2} ms dropped {} cpu {:.0}%",
                crate::video_send::codec_of(crate::video_send::SCREEN_TRACK), o - offered, r - refused, s["fps"].as_f64().unwrap_or(0.0), s["kbps"].as_f64().unwrap_or(0.0), s["targetKbps"], s["encodeMs"].as_f64().unwrap_or(0.0), s["dropped"], (c - cpu) / t.duration_since(at).as_secs_f64() * 100.0
            );
            (offered, refused, cpu, at) = (o, r, c, t);
        }
    });
}

#[test]
#[ignore]
fn encoder_alone() {
    let (w, h, fps) = (env("BENCH_W", 3840), env("BENCH_H", 2160), env("BENCH_FPS", 240));
    let kbps = env("BENCH_KBPS", 0).max(gryt_core::stream_quality::share_kbps_floor(w, h, fps));
    let frames: Vec<_> = (0..24).map(|n| picture(w as usize, h as usize, n)).collect();
    let hevc = std::env::var("BENCH_CODEC").is_ok_and(|c| c == "hevc");
    let mut enc = if hevc { crate::h264::Encoder::hevc(w, h, fps, kbps) } else { crate::h264::Encoder::new(w, h, fps, kbps) }.unwrap();
    let (n, mut none, mut bytes, cpu) = (env("BENCH_N", 960) as usize, 0, 0, cpu_secs());
    let began = Instant::now();
    let depth = env("BENCH_DEPTH", 1) as usize;
    let mut tally = |done: Vec<crate::h264::Done>| {
        for d in done {
            match d.out.unwrap() {
                Some(e) => bytes += e.data.len(),
                None => none += 1,
            }
        }
    };
    for i in 0..n {
        enc.submit(&frames[i % frames.len()], i == 0, 0).unwrap();
        let wait = (enc.in_flight() >= depth).then_some(Duration::from_millis(200));
        tally(enc.take(wait));
    }
    while enc.in_flight() > 0 {
        tally(enc.take(Some(Duration::from_millis(200))));
    }
    let took = began.elapsed().as_secs_f64();
    println!("encoder {} {w}x{h} {kbps} kbps depth {depth}: {n} frames in {took:.2} s = {:.1} fps, {:.2} ms each, {none} dropped, {:.0} kbps at {fps} fps, cpu {:.0}%", if hevc { "hevc" } else { "h264" }, n as f64 / took, took * 1000.0 / n as f64, bytes as f64 * 8.0 / n as f64 * fps as f64 / 1000.0, (cpu_secs() - cpu) / took * 100.0);
}

#[test]
#[ignore]
fn decoder_alone() {
    let (w, h, fps) = (env("BENCH_W", 3840), env("BENCH_H", 2160), env("BENCH_FPS", 240));
    let kbps = env("BENCH_KBPS", 0).max(gryt_core::stream_quality::share_kbps_floor(w, h, fps));
    let hevc = std::env::var("BENCH_CODEC").is_ok_and(|c| c == "hevc");
    let codec = if hevc { gryt_core::video_wire::Codec::Hevc } else { gryt_core::video_wire::Codec::H264 } as u8;
    let pictures: Vec<_> = (0..24).map(|n| picture(w as usize, h as usize, n)).collect();
    let mut enc = if hevc { crate::h264::Encoder::hevc(w, h, fps, kbps) } else { crate::h264::Encoder::new(w, h, fps, kbps) }.unwrap();
    let encoded: Vec<Vec<u8>> = (0..240).map(|i| enc.encode(&pictures[i % pictures.len()], i == 0).unwrap().unwrap().data).collect();
    let (n, cpu, began) = (env("BENCH_N", 960) as usize, cpu_secs(), Instant::now());
    let mut dec = crate::h264::Decoder::for_codec(codec).unwrap();
    for i in 0..n {
        if i % encoded.len() == 0 {
            dec = crate::h264::Decoder::for_codec(codec).unwrap();
        }
        assert_eq!(dec.decode(&encoded[i % encoded.len()]).unwrap().len(), 1);
    }
    let took = began.elapsed().as_secs_f64();
    println!("decoder {} {w}x{h}: {n} frames in {took:.2} s = {:.1} fps, {:.2} ms each, cpu {:.0}%", if hevc { "hevc" } else { "h264" }, n as f64 / took, took * 1000.0 / n as f64, (cpu_secs() - cpu) / took * 100.0);
}
