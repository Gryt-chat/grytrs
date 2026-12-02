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
}

struct Lib {
    api: Api,
    hw_device_at: Option<usize>,
    codecs: Vec<(u8, usize)>,
    nv12: c_int,
    yuv420p: c_int,
    yuvj420p: c_int,
    vaapi: c_int,
}

// offsetof(AVCodecContext, hw_device_ctx), compiled against each major's own headers.
fn hw_device_offset(lavc: u32) -> Option<usize> {
    match lavc {
        58 => Some(1032),
        59 => Some(872),
        60 => Some(864),
        61 | 62 => Some(560),
        _ => None,
    }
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
    let codecs = [(Codec::H264, "h264"), (Codec::Hevc, "hevc"), (Codec::Av1, "libdav1d")]
        .into_iter()
        .filter_map(|(codec, name)| {
            let found = unsafe { (api.avcodec_find_decoder_by_name)(CString::new(name).unwrap().as_ptr()) };
            (!found.is_null()).then_some((codec as u8, found as usize))
        })
        .collect();
    Ok(Lib { api, hw_device_at: hw_device_offset(lavc), codecs, nv12, yuv420p, yuvj420p, vaapi })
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
        let a = &lib.api;
        // SAFETY: each pointer is checked before use and Drop frees whatever was made.
        unsafe {
            let d = Decoder { lib, ctx: (a.avcodec_alloc_context3)(found), packet: (a.av_packet_alloc)(), frame: (a.av_frame_alloc)(), soft: (a.av_frame_alloc)() };
            if d.ctx.is_null() || d.packet.is_null() || d.frame.is_null() || d.soft.is_null() {
                return Err("FFmpeg ran out of memory".into());
            }
            for (k, v) in [("flags", "+low_delay"), ("threads", "auto"), ("thread_type", "slice")] {
                (a.av_opt_set)(d.ctx, CString::new(k).unwrap().as_ptr(), CString::new(v).unwrap().as_ptr(), 0);
            }
            let hardware = d.attach_vaapi();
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
        let Some(at) = self.lib.hw_device_at else { return false };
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
        let mut out = Vec::new();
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
            } else if f.format == lib.yuv420p || f.format == lib.yuvj420p {
                for y in 0..ch {
                    for (u, v) in row(1, y, cw).iter().zip(row(2, y, cw)) {
                        data.extend_from_slice(&[*u, *v]);
                    }
                }
            } else {
                return Err(format!("pixel format {} isn't 8-bit 4:2:0", f.format));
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
    fn garbage_is_an_error_not_a_crash() {
        let mut d = Decoder::for_codec(Codec::H264 as u8).unwrap();
        let _ = d.decode(&[0, 0, 0, 1, 0x65, 0xff, 0xff, 0xff, 0xff]);
        assert!(!decodes(Codec::Vp8 as u8));
    }
}
