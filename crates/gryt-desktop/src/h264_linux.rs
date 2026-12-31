use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::ptr;
use std::sync::OnceLock;

use gryt_core::video_wire::Codec;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nv12 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

const EAGAIN: c_int = -11;
const EOF: c_int = -0x2046_4f45;
const PADDING: usize = 64;

// AVFrame's leading fields, laid out the same from libavutil 56 to 60.
#[repr(C)]
struct FrameHead {
    data: [*mut u8; 8],
    linesize: [c_int; 8],
    extended_data: *mut *mut u8,
    width: c_int,
    height: c_int,
    nb_samples: c_int,
    format: c_int,
}

// offsetof(AVFrame, pts), the same in libavutil 56 to 60.
const PTS_AT: usize = 136;

type Ptr = *mut c_void;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) -> $ret:ty;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Api {
            unsafe fn from(lib: Ptr) -> std::result::Result<Api, &'static str> {
                Ok(Api { $($name: {
                    // SAFETY: dlsym on a handle also searches the libraries it pulled in, so libavutil's come from the same copy.
                    let p = unsafe { libc::dlsym(lib, concat!(stringify!($name), "\0").as_ptr().cast()) };
                    if p.is_null() {
                        return Err(stringify!($name));
                    }
                    // SAFETY: the signature is FFmpeg's public one, unchanged from libavcodec 58 to 62.
                    unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($arg),*) -> $ret>(p) }
                },)* })
            }
        }
    };
}

api! {
    avcodec_version: fn() -> c_uint;
    avutil_version: fn() -> c_uint;
    avcodec_find_decoder_by_name: fn(*const c_char) -> Ptr;
    avcodec_alloc_context3: fn(Ptr) -> Ptr;
    avcodec_open2: fn(Ptr, Ptr, *mut Ptr) -> c_int;
    avcodec_free_context: fn(*mut Ptr) -> ();
    avcodec_send_packet: fn(Ptr, Ptr) -> c_int;
    avcodec_receive_frame: fn(Ptr, Ptr) -> c_int;
    av_packet_alloc: fn() -> Ptr;
    av_packet_free: fn(*mut Ptr) -> ();
    av_packet_from_data: fn(Ptr, *mut u8, c_int) -> c_int;
    av_packet_unref: fn(Ptr) -> ();
    av_malloc: fn(usize) -> Ptr;
    av_free: fn(Ptr) -> ();
    av_frame_alloc: fn() -> Ptr;
    av_frame_free: fn(*mut Ptr) -> ();
    av_frame_unref: fn(Ptr) -> ();
    av_opt_set: fn(Ptr, *const c_char, *const c_char, c_int) -> c_int;
    av_get_pix_fmt: fn(*const c_char) -> c_int;
    av_hwdevice_find_type_by_name: fn(*const c_char) -> c_int;
    av_hwdevice_ctx_create: fn(*mut Ptr, c_int, *const c_char, Ptr, c_int) -> c_int;
    av_hwframe_transfer_data: fn(Ptr, Ptr, c_int) -> c_int;
    avcodec_find_encoder_by_name: fn(*const c_char) -> Ptr;
    avcodec_send_frame: fn(Ptr, Ptr) -> c_int;
    avcodec_receive_packet: fn(Ptr, Ptr) -> c_int;
    av_frame_get_buffer: fn(Ptr, c_int) -> c_int;
    av_frame_make_writable: fn(Ptr) -> c_int;
    av_hwframe_ctx_alloc: fn(Ptr) -> Ptr;
    av_hwframe_ctx_init: fn(Ptr) -> c_int;
    av_hwframe_get_buffer: fn(Ptr, Ptr, c_int) -> c_int;
    av_buffer_ref: fn(Ptr) -> Ptr;
    av_buffer_unref: fn(*mut Ptr) -> ();
}

#[repr(C)]
struct PacketHead {
    buf: Ptr,
    pts: i64,
    dts: i64,
    data: *mut u8,
    size: c_int,
    stream_index: c_int,
    flags: c_int,
}

struct Lib {
    api: Api,
    hw_at: Option<(usize, usize)>,
    pict_type_at: usize,
    pool_at: usize,
    codecs: Vec<(u8, usize)>,
    nv12: c_int,
    yuv420p: c_int,
    yuvj420p: c_int,
    yuv422p: c_int,
    yuvj422p: c_int,
    vaapi: c_int,
}

// offsetof(AVCodecContext, hw_device_ctx) and (…, hw_frames_ctx), compiled against each major's own headers.
fn hw_offsets(lavc: u32) -> Option<(usize, usize)> {
    match lavc {
        58 => Some((1032, 1008)),
        59 => Some((872, 848)),
        60 => Some((864, 840)),
        61 | 62 => Some((560, 552)),
        _ => None,
    }
}

// offsetof(AVFrame, pict_type) and offsetof(AVHWFramesContext, initial_pool_size): key_frame went in libavutil 60, internal in 59.
fn frame_offsets(lavu: u32) -> (usize, usize) {
    (if lavu >= 60 { 120 } else { 124 }, if lavu >= 59 { 56 } else { 64 })
}

fn load() -> Result<Lib> {
    let lib = (58..=62)
        .rev()
        .map(|major| CString::new(format!("libavcodec.so.{major}")).unwrap())
        // SAFETY: a plain dlopen; the handle is kept for the life of the process.
        .map(|name| unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) })
        .find(|h| !h.is_null())
        .ok_or("no libavcodec.so.58 to .62")?;
    // SAFETY: lib is a live handle that's never closed.
    let api = unsafe { Api::from(lib) }.map_err(|name| format!("libavcodec has no {name}"))?;
    let (lavc, lavu) = unsafe { ((api.avcodec_version)() >> 16, (api.avutil_version)() >> 16) };
    if !(56..=60).contains(&lavu) {
        return Err(format!("libavutil {lavu} has an AVFrame layout this build hasn't checked"));
    }
    let pix = |name: &str| unsafe { (api.av_get_pix_fmt)(CString::new(name).unwrap().as_ptr()) };
    let (nv12, yuv420p, yuvj420p, vaapi) = (pix("nv12"), pix("yuv420p"), pix("yuvj420p"), pix("vaapi"));
    let (yuv422p, yuvj422p) = (pix("yuv422p"), pix("yuvj422p"));
    let (pict_type_at, pool_at) = frame_offsets(lavu);
    let codecs = [(Codec::H264, "h264"), (Codec::Hevc, "hevc"), (Codec::Av1, "libdav1d")]
        .into_iter()
        .filter_map(|(codec, name)| {
            let found = unsafe { (api.avcodec_find_decoder_by_name)(CString::new(name).unwrap().as_ptr()) };
            (!found.is_null()).then_some((codec as u8, found as usize))
        })
        .collect();
    Ok(Lib { api, hw_at: hw_offsets(lavc), pict_type_at, pool_at, codecs, nv12, yuv420p, yuvj420p, yuv422p, yuvj422p, vaapi })
}

fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| load().inspect_err(|e| eprintln!("video    no FFmpeg, so no video: {e}")).ok()).as_ref()
}

fn codec_of(lib: &Lib, codec: u8) -> Option<Ptr> {
    lib.codecs.iter().find(|(c, _)| *c == codec).map(|(_, p)| *p as Ptr)
}

pub fn decodes(codec: u8) -> bool {
    lib().is_some_and(|l| codec_of(l, codec).is_some())
}

pub struct Decoder {
    lib: &'static Lib,
    ctx: Ptr,
    packet: Ptr,
    frame: Ptr,
    soft: Ptr,
}

impl Decoder {
    pub fn for_codec(codec: u8) -> Result<Decoder> {
        let lib = lib().ok_or("no FFmpeg")?;
        let found = codec_of(lib, codec).ok_or_else(|| format!("FFmpeg has no decoder for codec {codec}"))?;
        Decoder::open(lib, found, true, codec, true)
    }

    // Films have pictures that need a later one, so they come out in the order they're shown.
    pub fn film(codec: u8) -> Result<Decoder> {
        let lib = lib().ok_or("no FFmpeg")?;
        let found = codec_of(lib, codec).ok_or_else(|| format!("FFmpeg has no decoder for codec {codec}"))?;
        Decoder::open(lib, found, true, codec, false)
    }

    pub fn mjpeg() -> Result<Decoder> {
        let lib = lib().ok_or("no FFmpeg")?;
        // SAFETY: a lookup by name in a live library.
        let found = unsafe { (lib.api.avcodec_find_decoder_by_name)(c"mjpeg".as_ptr()) };
        if found.is_null() {
            return Err("FFmpeg has no MJPEG decoder".into());
        }
        Decoder::open(lib, found, false, 0, true)
    }

    fn open(lib: &'static Lib, found: Ptr, hardware: bool, codec: u8, at_once: bool) -> Result<Decoder> {
        let a = &lib.api;
        // SAFETY: each pointer is checked before use and Drop frees whatever was made.
        unsafe {
            let d = Decoder { lib, ctx: (a.avcodec_alloc_context3)(found), packet: (a.av_packet_alloc)(), frame: (a.av_frame_alloc)(), soft: (a.av_frame_alloc)() };
            if d.ctx.is_null() || d.packet.is_null() || d.frame.is_null() || d.soft.is_null() {
                return Err("FFmpeg ran out of memory".into());
            }
            for (k, v) in [("flags", if at_once { "+low_delay" } else { "-low_delay" }), ("threads", "auto"), ("thread_type", "slice")] {
                (a.av_opt_set)(d.ctx, CString::new(k).unwrap().as_ptr(), CString::new(v).unwrap().as_ptr(), 0);
            }
            let hardware = hardware && d.attach_vaapi();
            let r = (a.avcodec_open2)(d.ctx, found, ptr::null_mut());
            if r < 0 {
                return Err(format!("avcodec_open2: {r}"));
            }
            if hardware {
                eprintln!("video    decoding codec {codec} through VA-API");
            }
            Ok(d)
        }
    }

    unsafe fn attach_vaapi(&self) -> bool {
        let Some((at, _)) = self.lib.hw_at else { return false };
        let a = &self.lib.api;
        let mut device = ptr::null_mut();
        unsafe {
            let kind = (a.av_hwdevice_find_type_by_name)(c"vaapi".as_ptr());
            if kind <= 0 || (a.av_hwdevice_ctx_create)(&mut device, kind, ptr::null(), ptr::null_mut(), 0) < 0 {
                return false;
            }
            // SAFETY: `at` is offsetof(AVCodecContext, hw_device_ctx) for the loaded major; the context takes the reference and frees it.
            *(self.ctx as *mut u8).add(at).cast::<Ptr>() = device;
        }
        true
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<Nv12>> {
        let a = &self.lib.api;
        let len = c_int::try_from(data.len()).map_err(|_| "frame too large")?;
        // SAFETY: the buffer has FFmpeg's padding zeroed, and av_packet_from_data owns it from then on.
        unsafe {
            let buf = (a.av_malloc)(data.len() + PADDING) as *mut u8;
            if buf.is_null() {
                return Err("FFmpeg ran out of memory".into());
            }
            ptr::copy_nonoverlapping(data.as_ptr(), buf, data.len());
            ptr::write_bytes(buf.add(data.len()), 0, PADDING);
            if (a.av_packet_from_data)(self.packet, buf, len) < 0 {
                (a.av_free)(buf.cast());
                return Err("av_packet_from_data failed".into());
            }
            let r = (a.avcodec_send_packet)(self.ctx, self.packet);
            (a.av_packet_unref)(self.packet);
            if r < 0 && r != EAGAIN {
                return Err(format!("avcodec_send_packet: {r}"));
            }
        }
        self.take()
    }

    // The pictures it still holds. After this it takes no more.
    pub fn finish(&mut self) -> Result<Vec<Nv12>> {
        // SAFETY: a null packet is FFmpeg's way to say that was all.
        unsafe { (self.lib.api.avcodec_send_packet)(self.ctx, ptr::null_mut()) };
        self.take()
    }

    fn take(&mut self) -> Result<Vec<Nv12>> {
        let a = &self.lib.api;
        let mut out = Vec::new();
        // SAFETY: the context and both frames live as long as this decoder, and each frame is let go before the next.
        unsafe {
            loop {
                match (a.avcodec_receive_frame)(self.ctx, self.frame) {
                    EAGAIN | EOF => return Ok(out),
                    r if r < 0 => return Err(format!("avcodec_receive_frame: {r}")),
                    _ => {
                        let picture = self.picture();
                        (a.av_frame_unref)(self.frame);
                        (a.av_frame_unref)(self.soft);
                        out.push(picture?);
                    }
                }
            }
        }
    }

    unsafe fn picture(&self) -> Result<Nv12> {
        let (a, lib) = (&self.lib.api, self.lib);
        unsafe {
            let mut f = &*(self.frame as *const FrameHead);
            if f.format == lib.vaapi {
                let r = (a.av_hwframe_transfer_data)(self.soft, self.frame, 0);
                if r < 0 {
                    return Err(format!("av_hwframe_transfer_data: {r}"));
                }
                f = &*(self.soft as *const FrameHead);
            }
            let (w, h) = (f.width.max(0) as usize, f.height.max(0) as usize);
            let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
            let row = |plane: usize, y: usize, n: usize| std::slice::from_raw_parts(f.data[plane].offset(y as isize * f.linesize[plane] as isize), n);
            let mut data = Vec::with_capacity(gryt_core::video_pixels::nv12_len(w, h));
            for y in 0..h {
                data.extend_from_slice(row(0, y, w));
            }
            if f.format == lib.nv12 {
                for y in 0..ch {
                    data.extend_from_slice(row(1, y, cw * 2));
                }
            } else if [lib.yuv420p, lib.yuvj420p, lib.yuv422p, lib.yuvj422p].contains(&f.format) {
                let tall = f.format == lib.yuv422p || f.format == lib.yuvj422p;
                for y in 0..ch {
                    let cy = if tall { y * 2 } else { y };
                    for (u, v) in row(1, cy, cw).iter().zip(row(2, cy, cw)) {
                        data.extend_from_slice(&[*u, *v]);
                    }
                }
            } else {
                return Err(format!("pixel format {} isn't 8-bit 4:2:0 or 4:2:2", f.format));
            }
            Ok(Nv12 { width: w as u32, height: h as u32, data })
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let a = &self.lib.api;
        // SAFETY: each free function takes null, and each pointer was made by its matching alloc.
        unsafe {
            (a.avcodec_free_context)(&mut self.ctx);
            (a.av_packet_free)(&mut self.packet);
            (a.av_frame_free)(&mut self.frame);
            (a.av_frame_free)(&mut self.soft);
        }
    }
}

pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

const ENCODERS: [&str; 3] = ["h264_vaapi", "libopenh264", "libx264"];

pub fn encodes() -> bool {
    static OPENS: OnceLock<bool> = OnceLock::new();
    *OPENS.get_or_init(|| Encoder::new(320, 240, 30, 500).inspect_err(|e| eprintln!("camera   no H.264 encoder, so no camera: {e}")).is_ok())
}

pub struct Encoder {
    lib: &'static Lib,
    ctx: Ptr,
    frame: Ptr,
    hw: Ptr,
    frames: Ptr,
    packet: Ptr,
    planar: bool,
    size: (u32, u32),
    n: i64,
}

fn set(a: &Api, obj: Ptr, key: &str, value: &str) -> c_int {
    let (k, v) = (CString::new(key).unwrap(), CString::new(value).unwrap());
    // SAFETY: av_opt_set on a live AVCodecContext; 1 is AV_OPT_SEARCH_CHILDREN, which reaches the encoder's private options.
    unsafe { (a.av_opt_set)(obj, k.as_ptr(), v.as_ptr(), 1) }
}

impl Encoder {
    pub fn new(width: u32, height: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        let lib = lib().ok_or("no FFmpeg")?;
        let mut tried = Vec::new();
        for name in ENCODERS {
            match Encoder::open(lib, name, width, height, fps, kbps) {
                Ok(e) => {
                    eprintln!("camera   encoding {width}x{height} with {name}");
                    return Ok(e);
                }
                Err(e) => tried.push(format!("{name}: {e}")),
            }
        }
        Err(tried.join(", "))
    }

    fn open(lib: &'static Lib, name: &str, width: u32, height: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        let a = &lib.api;
        let cname = CString::new(name).unwrap();
        // SAFETY: each pointer is checked before use and Drop frees whatever was made.
        unsafe {
            let found = (a.avcodec_find_encoder_by_name)(cname.as_ptr());
            if found.is_null() {
                return Err("not in this FFmpeg".into());
            }
            let vaapi = name == "h264_vaapi";
            let planar = name == "libopenh264";
            let mut e = Encoder {
                lib,
                ctx: (a.avcodec_alloc_context3)(found),
                frame: (a.av_frame_alloc)(),
                hw: if vaapi { (a.av_frame_alloc)() } else { ptr::null_mut() },
                frames: ptr::null_mut(),
                packet: (a.av_packet_alloc)(),
                planar,
                size: (width, height),
                n: 0,
            };
            if e.ctx.is_null() || e.frame.is_null() || e.packet.is_null() || (vaapi && e.hw.is_null()) {
                return Err("FFmpeg ran out of memory".into());
            }
            let bits = (u64::from(kbps) * 1000).to_string();
            let pixels = if vaapi { "vaapi" } else if planar { "yuv420p" } else { "nv12" };
            let common = [("video_size", format!("{width}x{height}")), ("pixel_format", pixels.into()), ("time_base", format!("1/{}", fps.max(1))), ("b", bits.clone()), ("maxrate", bits.clone()), ("bufsize", bits), ("g", (fps.max(1) * 10).to_string()), ("bf", "0".into())];
            for (k, v) in &common {
                if set(a, e.ctx, k, v) < 0 {
                    return Err(format!("{k} wasn't accepted"));
                }
            }
            let own: &[(&str, &str)] = match name {
                "libx264" => &[("preset", "veryfast"), ("tune", "zerolatency"), ("profile", "baseline"), ("forced-idr", "1")],
                "libopenh264" => &[("rc_mode", "bitrate")],
                _ => &[],
            };
            for (k, v) in own {
                set(a, e.ctx, k, v);
            }
            if vaapi {
                e.attach_frames(width, height)?;
            }
            let r = (a.avcodec_open2)(e.ctx, found, ptr::null_mut());
            if r < 0 {
                return Err(format!("avcodec_open2: {r}"));
            }
            let f = &mut *(e.frame as *mut FrameHead);
            (f.width, f.height, f.format) = (width as c_int, height as c_int, if planar { lib.yuv420p } else { lib.nv12 });
            if (a.av_frame_get_buffer)(e.frame, 0) < 0 {
                return Err("av_frame_get_buffer failed".into());
            }
            Ok(e)
        }
    }

    unsafe fn attach_frames(&mut self, width: u32, height: u32) -> Result<()> {
        let (a, lib) = (&self.lib.api, self.lib);
        let (_, at) = lib.hw_at.ok_or("no VA-API layout for this libavcodec")?;
        let mut device = ptr::null_mut();
        unsafe {
            let kind = (a.av_hwdevice_find_type_by_name)(c"vaapi".as_ptr());
            if kind <= 0 || (a.av_hwdevice_ctx_create)(&mut device, kind, ptr::null(), ptr::null_mut(), 0) < 0 {
                return Err("no VA-API device".into());
            }
            self.frames = (a.av_hwframe_ctx_alloc)(device);
            (a.av_buffer_unref)(&mut device);
            if self.frames.is_null() {
                return Err("av_hwframe_ctx_alloc failed".into());
            }
            // SAFETY: AVBufferRef.data is its second pointer, and points at the AVHWFramesContext whose fields from initial_pool_size on are five ints at pool_at.
            let fields = (*(self.frames as *const *mut u8).add(1)).add(lib.pool_at).cast::<c_int>();
            for (i, v) in [8, lib.vaapi, lib.nv12, width as c_int, height as c_int].into_iter().enumerate() {
                *fields.add(i) = v;
            }
            if (a.av_hwframe_ctx_init)(self.frames) < 0 {
                return Err("av_hwframe_ctx_init failed".into());
            }
            // SAFETY: `at` is offsetof(AVCodecContext, hw_frames_ctx) for the loaded major; the context frees its own reference.
            *(self.ctx as *mut u8).add(at).cast::<Ptr>() = (a.av_buffer_ref)(self.frames);
        }
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    // shortcut: only libx264 rereads the rate after it's open; VA-API and OpenH264 keep their first one until a restart.
    pub fn set_kbps(&mut self, kbps: u32) -> Result<()> {
        let bits = (u64::from(kbps) * 1000).to_string();
        for k in ["b", "maxrate", "bufsize"] {
            if set(&self.lib.api, self.ctx, k, &bits) < 0 {
                return Err(format!("{k} wasn't accepted"));
            }
        }
        Ok(())
    }

    pub fn encode(&mut self, picture: &Nv12, keyframe: bool) -> Result<Vec<Encoded>> {
        let (w, h) = (picture.width as usize, picture.height as usize);
        if (picture.width, picture.height) != self.size || picture.data.len() < gryt_core::video_pixels::nv12_len(w, h) {
            return Err("picture doesn't match the encoder".into());
        }
        let a = &self.lib.api;
        let mut out = Vec::new();
        // SAFETY: the frame's planes are av_frame_get_buffer's, sized for this width and height, and written through their own linesizes.
        unsafe {
            if (a.av_frame_make_writable)(self.frame) < 0 {
                return Err("av_frame_make_writable failed".into());
            }
            let f = &*(self.frame as *const FrameHead);
            let rows = |plane: usize, y: usize, n: usize| std::slice::from_raw_parts_mut(f.data[plane].offset(y as isize * f.linesize[plane] as isize), n);
            for y in 0..h {
                rows(0, y, w).copy_from_slice(&picture.data[y * w..][..w]);
            }
            let uv = &picture.data[w * h..];
            for y in 0..h / 2 {
                let src = &uv[y * w..][..w / 2 * 2];
                if self.planar {
                    let (u, v) = (rows(1, y, w / 2), rows(2, y, w / 2));
                    for (x, pair) in src.chunks_exact(2).enumerate() {
                        (u[x], v[x]) = (pair[0], pair[1]);
                    }
                } else {
                    rows(1, y, src.len()).copy_from_slice(src);
                }
            }
            let target = if self.hw.is_null() {
                self.frame
            } else {
                (a.av_frame_unref)(self.hw);
                if (a.av_hwframe_get_buffer)(self.frames, self.hw, 0) < 0 || (a.av_hwframe_transfer_data)(self.hw, self.frame, 0) < 0 {
                    return Err("couldn't upload the picture to VA-API".into());
                }
                self.hw
            };
            *(target as *mut u8).add(self.lib.pict_type_at).cast::<c_int>() = c_int::from(keyframe);
            *(target as *mut u8).add(PTS_AT).cast::<i64>() = self.n;
            self.n += 1;
            let r = (a.avcodec_send_frame)(self.ctx, target);
            if r < 0 {
                return Err(format!("avcodec_send_frame: {r}"));
            }
            loop {
                match (a.avcodec_receive_packet)(self.ctx, self.packet) {
                    EAGAIN | EOF => return Ok(out),
                    r if r < 0 => return Err(format!("avcodec_receive_packet: {r}")),
                    _ => {
                        let p = &*(self.packet as *const PacketHead);
                        out.push(Encoded { data: std::slice::from_raw_parts(p.data, p.size.max(0) as usize).to_vec(), keyframe: p.flags & 1 != 0 });
                        (a.av_packet_unref)(self.packet);
                    }
                }
            }
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        let a = &self.lib.api;
        // SAFETY: each free function takes null, and each pointer was made by its matching alloc.
        unsafe {
            (a.avcodec_free_context)(&mut self.ctx);
            (a.av_frame_free)(&mut self.frame);
            (a.av_frame_free)(&mut self.hw);
            (a.av_packet_free)(&mut self.packet);
            (a.av_buffer_unref)(&mut self.frames);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access_units(stream: &[u8], aud: u8) -> Vec<&[u8]> {
        let starts: Vec<usize> = (0..stream.len().saturating_sub(4)).filter(|&i| stream[i..].starts_with(&[0, 0, 0, 1, aud])).collect();
        starts.iter().enumerate().map(|(n, &s)| &stream[s..*starts.get(n + 1).unwrap_or(&stream.len())]).collect()
    }

    fn decode_clip(codec: Codec, clip: &[u8]) -> Vec<Nv12> {
        let aud = if codec == Codec::Hevc { 0x46 } else { 0x09 };
        let mut d = Decoder::for_codec(codec as u8).unwrap();
        access_units(clip, aud).into_iter().flat_map(|au| d.decode(au).unwrap()).collect()
    }

    fn luma_at(p: &Nv12, x: usize, y: usize) -> u8 {
        p.data[y * p.width as usize + x]
    }

    #[test]
    fn the_frame_head_matches_ffmpeg() {
        assert_eq!(
            [std::mem::offset_of!(FrameHead, linesize), std::mem::offset_of!(FrameHead, width), std::mem::offset_of!(FrameHead, height), std::mem::offset_of!(FrameHead, format)],
            [64, 104, 108, 116]
        );
    }

    #[test]
    fn an_h264_clip_decodes_one_picture_per_frame() {
        assert!(decodes(Codec::H264 as u8));
        let pictures = decode_clip(Codec::H264, include_bytes!("../testdata/moving-160x90.h264"));
        assert_eq!(pictures.len(), 10);
        for p in &pictures {
            assert_eq!((p.width, p.height, p.data.len()), (160, 90, gryt_core::video_pixels::nv12_len(160, 90)));
        }
        assert_ne!(pictures[0].data, pictures[9].data);
        assert!(luma_at(&pictures[0], 2, 2) < 40 && luma_at(&pictures[0], 80, 45) > 200);
    }

    #[test]
    fn an_hevc_clip_decodes_when_ffmpeg_has_hevc() {
        if !decodes(Codec::Hevc as u8) {
            return;
        }
        let pictures = decode_clip(Codec::Hevc, include_bytes!("../testdata/moving-160x90.hevc"));
        assert_eq!(pictures.len(), 10);
        assert_eq!((pictures[0].width, pictures[0].height), (160, 90));
    }

    #[test]
    fn the_packet_head_matches_ffmpeg() {
        assert_eq!([std::mem::offset_of!(PacketHead, data), std::mem::offset_of!(PacketHead, size), std::mem::offset_of!(PacketHead, flags)], [24, 32, 40]);
        assert_eq!(frame_offsets(58), (124, 64));
        assert_eq!(frame_offsets(60), (120, 56));
    }

    #[test]
    fn encoded_frames_decode_and_a_keyframe_comes_when_asked() {
        assert!(encodes());
        let (w, h) = (160usize, 96usize);
        let mut e = Encoder::new(w as u32, h as u32, 30, 800).unwrap();
        let mut d = Decoder::for_codec(Codec::H264 as u8).unwrap();
        let mut decoded = Vec::new();
        let mut keys = Vec::new();
        for n in 0..12 {
            let mut data = vec![0u8; gryt_core::video_pixels::nv12_len(w, h)];
            let (luma, chroma) = data.split_at_mut(w * h);
            crate::camera_synth::draw(w, h, n, false, luma, w, chroma, w);
            for out in e.encode(&Nv12 { width: w as u32, height: h as u32, data }, n == 0 || n == 8).unwrap() {
                keys.push(out.keyframe);
                decoded.extend(d.decode(&out.data).unwrap());
            }
        }
        assert_eq!(decoded.len(), 12);
        assert!(keys[0] && keys[8] && !keys[1]);
        assert_eq!((decoded[0].width, decoded[0].height), (160, 96));
        assert!(luma_at(&decoded[0], 2, 2) > 200, "the synthetic camera's white corner survives");
        assert_ne!(decoded[1].data, decoded[6].data);
        assert!(e.set_kbps(400).is_ok());
        assert!(e.encode(&Nv12 { width: 8, height: 8, data: vec![0; 96] }, false).is_err());
    }

    #[test]
    fn a_422_mjpeg_decodes_to_nv12() {
        let mut d = Decoder::mjpeg().unwrap();
        let p = d.decode(include_bytes!("../testdata/half-64x48-422.jpg")).unwrap().remove(0);
        assert_eq!((p.width, p.height, p.data.len()), (64, 48, gryt_core::video_pixels::nv12_len(64, 48)));
        assert!(luma_at(&p, 8, 24) < 40 && luma_at(&p, 56, 24) > 200);
    }

    #[test]
    fn garbage_is_an_error_not_a_crash() {
        let mut d = Decoder::for_codec(Codec::H264 as u8).unwrap();
        let _ = d.decode(&[0, 0, 0, 1, 0x65, 0xff, 0xff, 0xff, 0xff]);
        assert!(!decodes(Codec::Vp8 as u8));
    }
}
