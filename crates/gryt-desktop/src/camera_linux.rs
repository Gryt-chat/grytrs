use gryt_core::lang::{Msg, msg, tr};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::stream_quality::{self as sq, Capabilities, Mode};
use gryt_core::video_rate::{MIN_BITRATE, RateControl, STATS_EVERY};
use gryt_core::video_wire::{Codec, Header};

use crate::h264::{Decoder, Encoder, Nv12};
use crate::video_send::{UNWATCHED, viewer_report};

pub const CAMERA_TRACK: u8 = 0;

const FAILED: Msg = msg("Failed to start camera. Please try again.");
const NONE: Msg = msg("No camera detected. Make sure one is connected.");
const BUSY: Msg = msg("Failed to start camera — is it in use by another application?");
const UNAVAILABLE: Msg = msg("The camera isn't available on this machine.");

const fn fourcc(c: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*c)
}
const YUYV: u32 = fourcc(b"YUYV");
const NV12: u32 = fourcc(b"NV12");
const MJPG: u32 = fourcc(b"MJPG");

const CAPTURE: u32 = 1;
const MMAP: u32 = 1;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const DISCRETE: u32 = 1;
const BUFFERS: u32 = 4;

const fn ioc(dir: u64, nr: u64, size: usize) -> u64 {
    dir << 30 | (size as u64) << 16 | (b'V' as u64) << 8 | nr
}
const QUERYCAP: u64 = ioc(2, 0, size_of::<Capability>());
const ENUM_FMT: u64 = ioc(3, 2, size_of::<FmtDesc>());
const S_FMT: u64 = ioc(3, 5, size_of::<Format>());
const REQBUFS: u64 = ioc(3, 8, size_of::<RequestBuffers>());
const QUERYBUF: u64 = ioc(3, 9, size_of::<Buffer>());
const QBUF: u64 = ioc(3, 15, size_of::<Buffer>());
const DQBUF: u64 = ioc(3, 17, size_of::<Buffer>());
const STREAMON: u64 = ioc(1, 18, size_of::<u32>());
const STREAMOFF: u64 = ioc(1, 19, size_of::<u32>());
const S_PARM: u64 = ioc(3, 22, size_of::<StreamParm>());
const ENUM_FRAMESIZES: u64 = ioc(3, 74, size_of::<FrmSize>());
const ENUM_FRAMEINTERVALS: u64 = ioc(3, 75, size_of::<FrmIval>());

#[repr(C)]
#[derive(Clone, Copy)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FmtDesc {
    index: u32,
    kind: u32,
    flags: u32,
    description: [u8; 32],
    pixelformat: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrmSize {
    index: u32,
    pixel_format: u32,
    kind: u32,
    size: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrmIval {
    index: u32,
    pixel_format: u32,
    width: u32,
    height: u32,
    kind: u32,
    interval: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    rest: [u32; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Format {
    kind: u32,
    pad: u32,
    pix: PixFormat,
    rest: [u8; 152],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct StreamParm {
    kind: u32,
    capability: u32,
    capturemode: u32,
    numerator: u32,
    denominator: u32,
    rest: [u8; 184],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RequestBuffers {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Buffer {
    index: u32,
    kind: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    timestamp: libc::timeval,
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    offset: u64,
    length: u32,
    reserved2: u32,
    request_fd: u32,
}

fn zeroed<T: Copy>() -> T {
    // SAFETY: only used on the integer-only V4L2 structs above, where all zeroes is the documented starting state.
    unsafe { std::mem::zeroed() }
}

fn ioctl<T>(fd: &File, request: u64, arg: &mut T) -> io::Result<()> {
    loop {
        // SAFETY: each request number is built from the size of the struct it's passed with.
        if unsafe { libc::ioctl(fd.as_raw_fd(), request as _, arg as *mut T) } != -1 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or_default()).trim().to_string()
}

fn open_node(path: &str) -> io::Result<File> {
    std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path)
}

fn fps_of(fd: &File, pixel_format: u32, width: u32, height: u32) -> f64 {
    let mut fastest = 0.0f64;
    for index in 0.. {
        let mut iv = FrmIval { index, pixel_format, width, height, ..zeroed() };
        if ioctl(fd, ENUM_FRAMEINTERVALS, &mut iv).is_err() {
            break;
        }
        let [num, den, ..] = iv.interval;
        if num > 0 {
            fastest = fastest.max(f64::from(den) / f64::from(num));
        }
        if iv.kind != DISCRETE {
            break;
        }
    }
    if fastest > 0.0 { fastest } else { 30.0 }
}

fn modes(fd: &File) -> Vec<(u32, u32, u32, f64)> {
    let mut out = Vec::new();
    for index in 0.. {
        let mut desc = FmtDesc { index, kind: CAPTURE, ..zeroed() };
        if ioctl(fd, ENUM_FMT, &mut desc).is_err() {
            break;
        }
        let pf = desc.pixelformat;
        if ![YUYV, NV12, MJPG].contains(&pf) {
            continue;
        }
        for index in 0.. {
            let mut size = FrmSize { index, pixel_format: pf, ..zeroed() };
            if ioctl(fd, ENUM_FRAMESIZES, &mut size).is_err() {
                break;
            }
            let (w, h) = if size.kind == DISCRETE { (size.size[0], size.size[1]) } else { (size.size[1], size.size[4]) };
            out.push((pf, w, h, fps_of(fd, pf, w, h)));
            if size.kind != DISCRETE {
                break;
            }
        }
    }
    out
}

fn pick(modes: &[(u32, u32, u32, f64)], fit: Option<(u32, u32)>, fps: u32) -> Option<usize> {
    let raw = |m: &(u32, u32, u32, f64)| m.0 != MJPG;
    let kept: Vec<usize> = (0..modes.len()).filter(|&i| raw(&modes[i]) || !modes.iter().any(|r| raw(r) && r.1 == modes[i].1 && r.2 == modes[i].2 && r.3 + 0.5 >= modes[i].3)).collect();
    let sizes: Vec<(u32, u32, f64)> = kept.iter().map(|&i| (modes[i].1, modes[i].2, modes[i].3)).collect();
    sq::best_mode(&sizes, fit, fps).map(|k| kept[k])
}

fn ceiling(modes: &[(u32, u32, u32, f64)]) -> Option<Mode> {
    modes.iter().fold(None, |m: Option<Mode>, &(_, w, h, fps)| {
        let m = m.unwrap_or(Mode { width: 0.0, height: 0.0, fps: 0.0 });
        Some(Mode { width: m.width.max(f64::from(w)), height: m.height.max(f64::from(h)), fps: m.fps.max(fps) })
    })
}

fn listed() -> Vec<(String, String, Mode)> {
    (0..64)
        .filter_map(|n| {
            let path = format!("/dev/video{n}");
            let fd = open_node(&path).ok()?;
            let mut cap: Capability = zeroed();
            ioctl(&fd, QUERYCAP, &mut cap).ok()?;
            let caps = if cap.capabilities & CAP_DEVICE_CAPS != 0 { cap.device_caps } else { cap.capabilities };
            if caps & CAPTURE == 0 || caps & CAP_STREAMING == 0 {
                return None;
            }
            Some((path, text(&cap.card), ceiling(&modes(&fd))?))
        })
        .collect()
}

pub fn yuyv_to_nv12(src: &[u8], width: usize, height: usize, stride: usize) -> Option<Nv12> {
    let (w, h) = (width & !1, height & !1);
    if w == 0 || h == 0 || stride < w * 2 || src.len() < stride * (h - 1) + w * 2 {
        return None;
    }
    let mut data = Vec::with_capacity(gryt_core::video_pixels::nv12_len(w, h));
    for y in 0..h {
        data.extend(src[y * stride..][..w * 2].iter().step_by(2));
    }
    for y in (0..h).step_by(2) {
        for px in src[y * stride..][..w * 2].chunks_exact(4) {
            data.extend_from_slice(&[px[1], px[3]]);
        }
    }
    Some(Nv12 { width: w as u32, height: h as u32, data })
}

pub fn nv12_rows(src: &[u8], width: usize, height: usize, stride: usize) -> Option<Nv12> {
    let (w, h) = (width & !1, height & !1);
    let rows = h + h / 2;
    if w == 0 || h == 0 || stride < w || src.len() < stride * (rows - 1) + w {
        return None;
    }
    let mut data = Vec::with_capacity(w * rows);
    for y in 0..rows {
        data.extend_from_slice(&src[y * stride..][..w]);
    }
    Some(Nv12 { width: w as u32, height: h as u32, data })
}

struct Stream {
    fd: File,
    maps: Vec<(*mut libc::c_void, usize)>,
    format: PixFormat,
    mjpeg: Option<Decoder>,
}

impl Stream {
    fn open(device: &str, quality: &str, fps: u32) -> Result<Stream, &'static str> {
        let known = listed();
        let path = known.iter().find(|(id, _, _)| id == device).or(known.first()).map(|(id, _, _)| id.clone()).ok_or(tr(NONE))?;
        let fd = open_node(&path).map_err(|e| if e.raw_os_error() == Some(libc::EBUSY) { tr(BUSY) } else { tr(NONE) })?;
        let modes = modes(&fd);
        let (pf, w, h, top) = pick(&modes, sq::quality_box(quality), fps).map(|i| modes[i]).ok_or(tr(NONE))?;
        let mut format = Format { kind: CAPTURE, pix: PixFormat { width: w, height: h, pixelformat: pf, ..zeroed() }, ..zeroed() };
        ioctl(&fd, S_FMT, &mut format).map_err(|_| tr(BUSY))?;
        if ![YUYV, NV12, MJPG].contains(&format.pix.pixelformat) {
            return Err(tr(FAILED));
        }
        let mut parm = StreamParm { kind: CAPTURE, numerator: 1, denominator: fps.clamp(1, top.round().max(1.0) as u32), ..zeroed() };
        let _ = ioctl(&fd, S_PARM, &mut parm);
        let mut req = RequestBuffers { count: BUFFERS, kind: CAPTURE, memory: MMAP, ..zeroed() };
        ioctl(&fd, REQBUFS, &mut req).map_err(|_| tr(BUSY))?;
        let mjpeg = if format.pix.pixelformat == MJPG { Some(Decoder::mjpeg().map_err(|_| tr(FAILED))?) } else { None };
        let mut stream = Stream { fd, maps: Vec::new(), format: format.pix, mjpeg };
        for index in 0..req.count {
            let mut buf = Buffer { index, kind: CAPTURE, memory: MMAP, ..zeroed() };
            ioctl(&stream.fd, QUERYBUF, &mut buf).map_err(|_| tr(FAILED))?;
            // SAFETY: the driver's own buffer at the offset QUERYBUF gave, mapped read-only and unmapped in Drop.
            let at = unsafe { libc::mmap(std::ptr::null_mut(), buf.length as usize, libc::PROT_READ, libc::MAP_SHARED, stream.fd.as_raw_fd(), buf.offset as u32 as libc::off_t) };
            if at == libc::MAP_FAILED {
                return Err(tr(FAILED));
            }
            stream.maps.push((at, buf.length as usize));
            ioctl(&stream.fd, QBUF, &mut buf).map_err(|_| tr(FAILED))?;
        }
        let mut kind = CAPTURE;
        ioctl(&stream.fd, STREAMON, &mut kind).map_err(|_| tr(BUSY))?;
        eprintln!("camera   {path} {}x{} {}", stream.format.width, stream.format.height, text(&stream.format.pixelformat.to_le_bytes()));
        Ok(stream)
    }

    fn read(&mut self) -> io::Result<Option<Nv12>> {
        let mut poll = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd for the stream's own descriptor.
        if unsafe { libc::poll(&mut poll, 1, 200) } <= 0 {
            return Ok(None);
        }
        let mut buf = Buffer { kind: CAPTURE, memory: MMAP, ..zeroed() };
        match ioctl(&self.fd, DQBUF, &mut buf) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            other => other?,
        }
        let frame = self.maps.get(buf.index as usize).map(|&(at, len)| {
            // SAFETY: a dequeued buffer belongs to us until it's queued again below.
            let bytes = unsafe { std::slice::from_raw_parts(at.cast::<u8>(), (buf.bytesused as usize).min(len)) };
            let (w, h, stride) = (self.format.width as usize, self.format.height as usize, self.format.bytesperline as usize);
            match self.format.pixelformat {
                YUYV => yuyv_to_nv12(bytes, w, h, stride.max(w * 2)),
                NV12 => nv12_rows(bytes, w, h, stride.max(w)),
                _ => self.mjpeg.as_mut().and_then(|d| d.decode(bytes).ok()).and_then(|mut p| p.pop()),
            }
        });
        ioctl(&self.fd, QBUF, &mut buf)?;
        Ok(frame.flatten())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut kind = CAPTURE;
        let _ = ioctl(&self.fd, STREAMOFF, &mut kind);
        for &(at, len) in &self.maps {
            // SAFETY: each mapping was made in open and is dropped once, after streaming stopped.
            unsafe { libc::munmap(at, len) };
        }
    }
}

static GENERATION: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SENDING: AtomicBool = AtomicBool::new(false);
static KEYFRAME: AtomicBool = AtomicBool::new(false);
static FRAME_NO: AtomicU64 = AtomicU64::new(0);
static SHOWN: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static SIZE: Mutex<(u32, u32)> = Mutex::new((0, 0));
static DEVICES: Mutex<Option<(Instant, Vec<(String, String, Mode)>)>> = Mutex::new(None);
static ERROR: Mutex<Option<&str>> = Mutex::new(None);
static LOST: Mutex<Option<&str>> = Mutex::new(None);
static LAST_FRAME: Mutex<Option<Instant>> = Mutex::new(None);
static DEVICE: Mutex<()> = Mutex::new(());

pub fn devices() -> Vec<(String, String)> {
    if crate::camera_synth::enabled() {
        return vec![(crate::camera_synth::ID.into(), crate::camera_synth::NAME.into())];
    }
    static LISTING: AtomicBool = AtomicBool::new(false);
    let cached = DEVICES.lock().unwrap().clone();
    if cached.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(2)) && !LISTING.swap(true, Ordering::Relaxed) {
        std::thread::spawn(|| {
            let list = if crate::h264::encodes() { listed() } else { Vec::new() };
            *DEVICES.lock().unwrap() = Some((Instant::now(), list));
            LISTING.store(false, Ordering::Relaxed);
            crate::ANIMATE_UNTIL.store(crate::now_ms() + 100, Ordering::Relaxed);
        });
    }
    cached.map(|(_, list)| list.into_iter().map(|(id, name, _)| (id, name)).collect()).unwrap_or_default()
}

pub fn capabilities(id: &str) -> Capabilities {
    let ceiling = if crate::camera_synth::enabled() {
        let (width, height, fps) = crate::camera_synth::ceiling();
        Some(Mode { width, height, fps })
    } else {
        let devices = DEVICES.lock().unwrap();
        let list = devices.as_ref().map(|(_, l)| l.as_slice()).unwrap_or_default();
        list.iter().find(|(d, _, _)| d == id).or(if id.is_empty() { list.first() } else { None }).map(|(_, _, m)| *m)
    };
    let (w, h) = *SIZE.lock().unwrap();
    let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
    let live = (RUNNING.load(Ordering::Relaxed) && w > 0).then(|| Mode { width: f64::from(w), height: f64::from(h), fps: SHOWN.load(Ordering::Relaxed) as f64 / secs });
    Capabilities { ceiling, live }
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

fn synthetic(w: u32, h: u32, fps: u32) -> impl FnMut() -> io::Result<Option<Nv12>> {
    let every = Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1, 60)));
    let (mut due, mut n) = (Instant::now(), 0u32);
    move || {
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        due = due.max(Instant::now() - every) + every;
        let (ws, hs) = (w as usize, h as usize);
        let mut data = vec![0u8; gryt_core::video_pixels::nv12_len(ws, hs)];
        let (luma, chroma) = data.split_at_mut(ws * hs);
        crate::camera_synth::draw(ws, hs, n, false, luma, ws, chroma, ws);
        n = n.wrapping_add(1);
        Ok(Some(Nv12 { width: w, height: h, data }))
    }
}

pub fn start(device: &str, quality: &str, fps: u32, kbps: u32, send: bool) -> Result<(), &'static str> {
    stop();
    *ERROR.lock().unwrap() = None;
    SENDING.store(send, Ordering::Relaxed);
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let flipped = crate::user_store_file::read().get("cameraFlipped", serde_json::json!(false)).as_bool().unwrap_or(false);
    for counter in [&SHOWN, &SENT, &BYTES, &ENCODE_US] {
        counter.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    *LAST_FRAME.lock().unwrap() = Some(Instant::now());
    KEYFRAME.store(true, Ordering::Relaxed);
    UNWATCHED[CAMERA_TRACK as usize].store(false, Ordering::Relaxed);
    RUNNING.store(true, Ordering::Relaxed);
    let (device, quality) = (device.to_string(), quality.to_string());
    std::thread::Builder::new()
        .name("camera-capture".into())
        .spawn(move || {
            let _held = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
            if GENERATION.load(Ordering::Relaxed) != generation {
                return;
            }
            if !crate::h264::encodes() {
                return failed(generation, tr(UNAVAILABLE));
            }
            let mut presenter = crate::video_presenter::Presenter::new(crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, CAMERA_TRACK)).ok();
            if crate::camera_synth::enabled() {
                let (w, h) = crate::camera_synth::size(&quality);
                return capture(generation, synthetic(w, h, fps), &mut presenter, fps, kbps, flipped);
            }
            match Stream::open(&device, &quality, fps) {
                Ok(mut stream) => capture(generation, || stream.read(), &mut presenter, fps, kbps, flipped),
                Err(e) => failed(generation, e),
            }
        })
        .map_err(|_| {
            stop();
            tr(FAILED)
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

fn capture(generation: u64, mut next: impl FnMut() -> io::Result<Option<Nv12>>, presenter: &mut Option<crate::video_presenter::Presenter>, fps: u32, kbps: u32, flipped: bool) {
    let every = Duration::from_secs_f64(0.9 / f64::from(fps.max(1)));
    let (mut encoder, mut rate) = (None::<Encoder>, None::<RateControl>);
    let (mut last, mut set_kbps, mut sent, mut paused) = (None::<Instant>, 0, 0u64, false);
    let (started, mut read) = (Instant::now(), Instant::now());
    while GENERATION.load(Ordering::Relaxed) == generation {
        let mut frame = match next() {
            Ok(Some(f)) => f,
            Ok(None) => continue,
            Err(e) => {
                eprintln!("camera   {e}");
                return failed(generation, if e.raw_os_error() == Some(libc::ENODEV) { tr(NONE) } else { tr(FAILED) });
            }
        };
        let (stamp, began) = (crate::video_receive::server_now_us(), Instant::now());
        if last.is_some_and(|l| began - l < every) {
            continue;
        }
        last = Some(began);
        if flipped {
            mirror(&mut frame);
        }
        crate::face::offer(&frame);
        let size = (frame.width, frame.height);
        *SIZE.lock().unwrap() = size;
        SHOWN.fetch_add(1, Ordering::Relaxed);
        *LAST_FRAME.lock().unwrap() = Some(began);
        if let Some(p) = presenter.as_mut() {
            let _ = p.present(&frame);
        }
        if !SENDING.load(Ordering::Relaxed) {
            continue;
        }
        if UNWATCHED[CAMERA_TRACK as usize].load(Ordering::Relaxed) {
            paused = true;
            continue;
        }
        if std::mem::take(&mut paused) {
            KEYFRAME.store(true, Ordering::Relaxed);
        }
        if encoder.as_ref().is_none_or(|e| e.size() != size) {
            set_kbps = crate::screen_share_settings::send_kbps(kbps, size.0, size.1, fps);
            rate = Some(RateControl::new(set_kbps as f64 * 1000.0, MIN_BITRATE, set_kbps as f64 * 1000.0));
            match Encoder::new(size.0, size.1, fps, set_kbps) {
                Ok(e) => encoder = Some(e),
                Err(e) => {
                    eprintln!("camera   {e}");
                    return failed(generation, tr(UNAVAILABLE));
                }
            }
            KEYFRAME.store(true, Ordering::Relaxed);
        }
        let (Some(enc), Some(rate)) = (encoder.as_mut(), rate.as_mut()) else { return };
        if began.duration_since(read) >= STATS_EVERY {
            let want = (rate.update(began.duration_since(started).as_secs_f64() * 1000.0, sent, viewer_report(CAMERA_TRACK)) / 1000.0) as u32;
            if want != set_kbps && enc.set_kbps(want).is_ok() {
                set_kbps = want;
            }
            read = began;
        }
        let key = KEYFRAME.swap(false, Ordering::Relaxed);
        match enc.encode(&frame, key) {
            Ok(out) => {
                if key && !out.iter().any(|e| e.keyframe) {
                    KEYFRAME.store(true, Ordering::Relaxed);
                }
                for e in out {
                    let head = Header { keyframe: e.keyframe, track: CAMERA_TRACK, codec: Codec::H264 as u8, frame: FRAME_NO.fetch_add(1, Ordering::Relaxed) as u16, piece: 0, pieces: 1, layer: 0, timestamp: stamp };
                    BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    SENT.fetch_add(1, Ordering::Relaxed);
                    sent += e.data.len() as u64;
                    crate::video_receive::send(head, e.data);
                }
            }
            Err(e) => eprintln!("camera   {e}"),
        }
        ENCODE_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
    if GENERATION.load(Ordering::Relaxed) == generation {
        RUNNING.store(false, Ordering::Relaxed);
    }
}

pub fn take_failure() -> Option<&'static str> {
    if RUNNING.load(Ordering::Relaxed) && LAST_FRAME.lock().unwrap().is_some_and(|t| t.elapsed() > Duration::from_secs(10)) {
        eprintln!("camera   no frame for 10 s");
        failed(GENERATION.load(Ordering::Relaxed), tr(BUSY));
        stop();
    }
    LOST.lock().unwrap().take()
}

pub fn error() -> Option<&'static str> {
    *ERROR.lock().unwrap()
}

pub fn stop() {
    crate::face::cancel();
    GENERATION.fetch_add(1, Ordering::Relaxed);
    RUNNING.store(false, Ordering::Relaxed);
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
        "fps": sent as f64 / secs,
        "kbps": BYTES.load(Ordering::Relaxed) as f64 * 8.0 / 1000.0 / secs,
        "encodeMs": ENCODE_US.load(Ordering::Relaxed) as f64 / sent.max(1) as f64 / 1000.0,
        "unwatched": UNWATCHED[CAMERA_TRACK as usize].load(Ordering::Relaxed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_structs_and_requests_match_videodev2() {
        assert_eq!([size_of::<Capability>(), size_of::<FmtDesc>(), size_of::<Format>(), size_of::<RequestBuffers>(), size_of::<Buffer>(), size_of::<StreamParm>()], [104, 64, 208, 20, 88, 204]);
        assert_eq!([std::mem::offset_of!(Format, pix), std::mem::offset_of!(Buffer, offset), std::mem::offset_of!(Buffer, length)], [8, 64, 72]);
        assert_eq!([QUERYCAP, ENUM_FMT, S_FMT, REQBUFS, QUERYBUF, QBUF, DQBUF, STREAMON, S_PARM, ENUM_FRAMESIZES, ENUM_FRAMEINTERVALS], [0x8068_5600, 0xc040_5602, 0xc0d0_5605, 0xc014_5608, 0xc058_5609, 0xc058_560f, 0xc058_5611, 0x4004_5612, 0xc0cc_5616, 0xc02c_564a, 0xc034_564b]);
    }

    #[test]
    fn raw_wins_unless_mjpeg_is_faster_at_that_size() {
        let modes = [(YUYV, 640, 480, 30.0), (YUYV, 1280, 720, 10.0), (YUYV, 1920, 1080, 5.0), (MJPG, 640, 480, 30.0), (MJPG, 1280, 720, 30.0), (MJPG, 1920, 1080, 30.0)];
        assert_eq!(pick(&modes, Some((640, 480)), 30), Some(0));
        assert_eq!(pick(&modes, Some((1280, 720)), 30), Some(4));
        assert_eq!(pick(&modes, None, 30), Some(5));
        assert_eq!(pick(&[(NV12, 1280, 720, 30.0), (MJPG, 1280, 720, 30.0)], Some((1280, 720)), 30), Some(0));
        assert_eq!(pick(&[], None, 30), None);
        let top = ceiling(&modes).unwrap();
        assert_eq!((top.width, top.height, top.fps), (1920.0, 1080.0, 30.0));
    }

    #[test]
    fn yuyv_and_nv12_rows_become_packed_nv12() {
        let row0 = [10, 100, 11, 200, 12, 101, 13, 201, 0, 0];
        let row1 = [20, 102, 21, 202, 22, 103, 23, 203, 0, 0];
        let src: Vec<u8> = row0.iter().chain(&row1).copied().collect();
        let p = yuyv_to_nv12(&src, 4, 2, 10).unwrap();
        assert_eq!(p.data, [10, 11, 12, 13, 20, 21, 22, 23, 100, 200, 101, 201]);
        assert!(yuyv_to_nv12(&src[..12], 4, 2, 10).is_none());
        let nv: Vec<u8> = [[1, 2, 9], [3, 4, 9], [5, 6, 9]].concat();
        assert_eq!(nv12_rows(&nv, 2, 2, 3).unwrap().data, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn a_flip_mirrors_both_planes_and_keeps_chroma_pairs() {
        let mut f = Nv12 { width: 4, height: 2, data: vec![1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 20, 21] };
        mirror(&mut f);
        assert_eq!(f.data, [4, 3, 2, 1, 8, 7, 6, 5, 20, 21, 10, 11]);
    }
}
