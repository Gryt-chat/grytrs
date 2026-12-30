use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::path::Path;
use std::ptr;
use std::sync::{Arc, OnceLock};

use super::fd::Fd;
use super::h264::Encoded;
use crate::compositor::{ARGB, Memory, Picture};

type Ptr = *mut c_void;
type Result<T> = std::result::Result<T, String>;

const EAGAIN: c_int = -11;
const EOF: c_int = -0x2046_4f45;
const PTS_AT: usize = 136;

api! {
    avcodec_version: fn() -> c_uint;
    avutil_version: fn() -> c_uint;
    avcodec_find_encoder_by_name: fn(*const c_char) -> Ptr;
    avcodec_alloc_context3: fn(Ptr) -> Ptr;
    avcodec_open2: fn(Ptr, Ptr, *mut Ptr) -> c_int;
    avcodec_free_context: fn(*mut Ptr) -> ();
    avcodec_send_frame: fn(Ptr, Ptr) -> c_int;
    avcodec_receive_packet: fn(Ptr, Ptr) -> c_int;
    av_packet_alloc: fn() -> Ptr;
    av_packet_free: fn(*mut Ptr) -> ();
    av_packet_unref: fn(Ptr) -> ();
    av_frame_alloc: fn() -> Ptr;
    av_frame_free: fn(*mut Ptr) -> ();
    av_frame_unref: fn(Ptr) -> ();
    av_free: fn(Ptr) -> ();
    av_opt_set: fn(Ptr, *const c_char, *const c_char, c_int) -> c_int;
    av_get_pix_fmt: fn(*const c_char) -> c_int;
    av_hwdevice_find_type_by_name: fn(*const c_char) -> c_int;
    av_hwdevice_ctx_create: fn(*mut Ptr, c_int, *const c_char, Ptr, c_int) -> c_int;
    av_hwframe_ctx_alloc: fn(Ptr) -> Ptr;
    av_hwframe_ctx_init: fn(Ptr) -> c_int;
    av_buffer_create: fn(*mut u8, usize, unsafe extern "C" fn(Ptr, *mut u8), Ptr, c_int) -> Ptr;
    av_buffer_ref: fn(Ptr) -> Ptr;
    av_buffer_unref: fn(*mut Ptr) -> ();
}

mod filter {
    use super::*;
    api! {
        avfilter_graph_alloc: fn() -> Ptr;
        avfilter_graph_free: fn(*mut Ptr) -> ();
        avfilter_get_by_name: fn(*const c_char) -> Ptr;
        avfilter_graph_alloc_filter: fn(Ptr, Ptr, *const c_char) -> Ptr;
        avfilter_init_str: fn(Ptr, *const c_char) -> c_int;
        avfilter_link: fn(Ptr, c_uint, Ptr, c_uint) -> c_int;
        avfilter_graph_config: fn(Ptr, Ptr) -> c_int;
        av_buffersrc_parameters_alloc: fn() -> Ptr;
        av_buffersrc_parameters_set: fn(Ptr, Ptr) -> c_int;
        av_buffersrc_add_frame_flags: fn(Ptr, Ptr, c_int) -> c_int;
        av_buffersink_get_frame: fn(Ptr, Ptr) -> c_int;
        av_buffersink_get_hw_frames_ctx: fn(Ptr) -> Ptr;
    }

    pub fn load(lib: Ptr) -> std::result::Result<Loaded, &'static str> {
        // SAFETY: lib is a live handle to libavfilter that's never closed.
        unsafe { Api::from(lib) }.map(Loaded)
    }

    pub struct Loaded(Api);

    impl Loaded {
        // SAFETY for all of these: graph and filter pointers come from this same library and are live.
        pub unsafe fn graph(&self) -> Ptr {
            unsafe { (self.0.avfilter_graph_alloc)() }
        }

        pub unsafe fn free(&self, graph: &mut Ptr) {
            unsafe { (self.0.avfilter_graph_free)(graph) }
        }

        pub unsafe fn add(&self, graph: Ptr, name: &str, args: Option<&str>, source: Option<Ptr>) -> Result<Ptr> {
            let cname = CString::new(name).unwrap();
            let args = args.map(|a| CString::new(a).unwrap());
            unsafe {
                let found = (self.0.avfilter_get_by_name)(cname.as_ptr());
                if found.is_null() {
                    return Err(format!("this FFmpeg has no {name} filter"));
                }
                let f = (self.0.avfilter_graph_alloc_filter)(graph, found, cname.as_ptr());
                if f.is_null() {
                    return Err("FFmpeg ran out of memory".into());
                }
                if let Some(p) = source {
                    check("av_buffersrc_parameters_set", (self.0.av_buffersrc_parameters_set)(f, p))?;
                }
                check(name, (self.0.avfilter_init_str)(f, args.as_ref().map_or(ptr::null(), |a| a.as_ptr())))?;
                Ok(f)
            }
        }

        pub unsafe fn chain(&self, graph: Ptr, filters: &[Ptr]) -> Result<()> {
            unsafe {
                for pair in filters.windows(2) {
                    check("avfilter_link", (self.0.avfilter_link)(pair[0], 0, pair[1], 0))?;
                }
                check("avfilter_graph_config", (self.0.avfilter_graph_config)(graph, ptr::null_mut()))
            }
        }

        pub unsafe fn parameters(&self) -> Ptr {
            unsafe { (self.0.av_buffersrc_parameters_alloc)() }
        }

        pub unsafe fn convert(&self, source: Ptr, sink: Ptr, from: Ptr, to: Ptr) -> Result<()> {
            unsafe {
                check("av_buffersrc_add_frame_flags", (self.0.av_buffersrc_add_frame_flags)(source, from, 0))?;
                check("av_buffersink_get_frame", (self.0.av_buffersink_get_frame)(sink, to))
            }
        }

        pub unsafe fn frames(&self, sink: Ptr) -> Ptr {
            unsafe { (self.0.av_buffersink_get_hw_frames_ctx)(sink) }
        }
    }
}

fn check(what: &str, r: c_int) -> Result<()> {
    if r < 0 { Err(format!("{what}: {r}")) } else { Ok(()) }
}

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

#[repr(C)]
struct SourceHead {
    format: c_int,
    time_base: [c_int; 2],
    width: c_int,
    height: c_int,
    aspect: [c_int; 2],
    rate: [c_int; 2],
    hw_frames_ctx: Ptr,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DrmObject {
    fd: c_int,
    size: usize,
    modifier: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DrmPlane {
    object: c_int,
    offset: isize,
    pitch: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DrmLayer {
    format: u32,
    planes: c_int,
    plane: [DrmPlane; 4],
}

#[repr(C)]
#[derive(Default)]
struct DrmFrame {
    objects: c_int,
    object: [DrmObject; 4],
    layers: c_int,
    layer: [DrmLayer; 4],
}

struct Held {
    frame: DrmFrame,
    _memory: Arc<Memory<Fd>>,
}

unsafe extern "C" fn let_go(held: Ptr, _: *mut u8) {
    // SAFETY: the box av_buffer_create was given, handed back once.
    drop(unsafe { Box::from_raw(held.cast::<Held>()) });
}

// offsetof, compiled against each release's own headers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    codec_frames: usize,
    pict_type: usize,
    buf: usize,
    frames: usize,
    pool: usize,
}

fn layout(lavc: u32, lavu: u32) -> Option<Layout> {
    Some(match (lavc, lavu) {
        (58, 56) => Layout { codec_frames: 1008, pict_type: 124, buf: 288, frames: 480, pool: 64 },
        (59, 57) => Layout { codec_frames: 848, pict_type: 124, buf: 224, frames: 392, pool: 64 },
        (60, 58) => Layout { codec_frames: 840, pict_type: 124, buf: 224, frames: 392, pool: 64 },
        (61, 59) => Layout { codec_frames: 552, pict_type: 124, buf: 200, frames: 352, pool: 56 },
        (62, 60) => Layout { codec_frames: 552, pict_type: 120, buf: 184, frames: 328, pool: 56 },
        _ => return None,
    })
}

struct Lib {
    a: Api,
    f: filter::Loaded,
    at: Layout,
    vaapi: c_int,
    prime: c_int,
    nv12: c_int,
    bgra: c_int,
    bgrx: c_int,
}

fn load() -> Result<Lib> {
    // SAFETY: plain dlopens; the handles are kept for the life of the process.
    let open = |name: String| Some(unsafe { libc::dlopen(CString::new(name).unwrap().as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) }).filter(|h| !h.is_null());
    let (codec, filters) = (58..=62).rev().find_map(|n| Some((open(format!("libavcodec.so.{n}"))?, open(format!("libavfilter.so.{}", n - 51))?))).ok_or("no libavcodec with its libavfilter")?;
    // SAFETY: codec is a live handle that's never closed.
    let a = unsafe { Api::from(codec) }.map_err(|n| format!("libavcodec has no {n}"))?;
    let f = filter::load(filters).map_err(|n| format!("libavfilter has no {n}"))?;
    let (lavc, lavu) = unsafe { ((a.avcodec_version)() >> 16, (a.avutil_version)() >> 16) };
    let at = layout(lavc, lavu).ok_or_else(|| format!("libavcodec {lavc} with libavutil {lavu} has a layout this build hasn't checked"))?;
    let pix = |name: &str| unsafe { (a.av_get_pix_fmt)(CString::new(name).unwrap().as_ptr()) };
    let (vaapi, prime, nv12, bgra, bgrx) = (pix("vaapi"), pix("drm_prime"), pix("nv12"), pix("bgra"), pix("bgr0"));
    Ok(Lib { a, f, at, vaapi, prime, nv12, bgra, bgrx })
}

fn lib() -> Result<&'static Lib> {
    static LIB: OnceLock<Result<Lib>> = OnceLock::new();
    LIB.get_or_init(load).as_ref().map_err(Clone::clone)
}

struct Buf(&'static Lib, Ptr);

impl Drop for Buf {
    fn drop(&mut self) {
        // SAFETY: one reference of our own.
        unsafe { (self.0.a.av_buffer_unref)(&mut self.1) };
    }
}

fn device(lib: &'static Lib, kind: &str, node: &Path) -> Result<Buf> {
    let (kind_c, node_c) = (CString::new(kind).unwrap(), CString::new(node.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?);
    let mut d = ptr::null_mut();
    // SAFETY: d is a live out pointer.
    unsafe {
        let kind = (lib.a.av_hwdevice_find_type_by_name)(kind_c.as_ptr());
        if kind <= 0 {
            return Err(format!("this FFmpeg has no {}", kind_c.to_string_lossy()));
        }
        check(&format!("{} on {}", kind_c.to_string_lossy(), node.display()), (lib.a.av_hwdevice_ctx_create)(&mut d, kind, node_c.as_ptr(), ptr::null_mut(), 0))?;
    }
    Ok(Buf(lib, d))
}

fn frames(lib: &'static Lib, device: &Buf, pool: c_int, format: c_int, soft: c_int, size: (u32, u32)) -> Result<Buf> {
    // SAFETY: AVBufferRef.data is its second pointer, and points at an AVHWFramesContext whose five ints from initial_pool_size on sit at at.pool.
    unsafe {
        let f = Buf(lib, (lib.a.av_hwframe_ctx_alloc)(device.1));
        if f.1.is_null() {
            return Err("av_hwframe_ctx_alloc failed".into());
        }
        let fields = (*(f.1 as *const *mut u8).add(1)).add(lib.at.pool).cast::<c_int>();
        for (i, v) in [pool, format, soft, size.0 as c_int, size.1 as c_int].into_iter().enumerate() {
            *fields.add(i) = v;
        }
        check("av_hwframe_ctx_init", (lib.a.av_hwframe_ctx_init)(f.1))?;
        Ok(f)
    }
}

struct Codec {
    lib: &'static Lib,
    ctx: Ptr,
    packet: Ptr,
}

impl Codec {
    fn open(lib: &'static Lib, frames: Ptr, size: (u32, u32), fps: u32, kbps: u32) -> Result<Codec> {
        let a = &lib.a;
        // SAFETY: each pointer is checked before use and Drop frees whatever was made.
        unsafe {
            let found = (a.avcodec_find_encoder_by_name)(c"h264_vaapi".as_ptr());
            if found.is_null() {
                return Err("this FFmpeg has no h264_vaapi".into());
            }
            let c = Codec { lib, ctx: (a.avcodec_alloc_context3)(found), packet: (a.av_packet_alloc)() };
            if c.ctx.is_null() || c.packet.is_null() {
                return Err("FFmpeg ran out of memory".into());
            }
            let bits = (u64::from(kbps) * 1000).to_string();
            let set = |k: &str, v: &str| {
                let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                (a.av_opt_set)(c.ctx, k.as_ptr(), v.as_ptr(), 1)
            };
            for (k, v) in [("video_size", format!("{}x{}", size.0, size.1)), ("pixel_format", "vaapi".into()), ("time_base", format!("1/{fps}")), ("b", bits.clone()), ("maxrate", bits.clone()), ("bufsize", bits), ("g", (fps * 10).to_string()), ("bf", "0".into())] {
                check(k, set(k, &v))?;
            }
            // The default keeps one picture back, which is a whole frame of delay.
            set("async_depth", "1");
            *(c.ctx as *mut u8).add(lib.at.codec_frames).cast::<Ptr>() = (a.av_buffer_ref)(frames);
            check("avcodec_open2", (a.avcodec_open2)(c.ctx, found, ptr::null_mut()))?;
            Ok(c)
        }
    }

    unsafe fn encode(&mut self, frame: Ptr, n: i64, keyframe: bool) -> Result<Vec<Encoded>> {
        let (a, at) = (&self.lib.a, self.lib.at);
        let mut out = Vec::new();
        // SAFETY: the caller's frame is a live VA-API one, and the offsets are the loaded version's own.
        unsafe {
            *(frame as *mut u8).add(at.pict_type).cast::<c_int>() = c_int::from(keyframe);
            *(frame as *mut u8).add(PTS_AT).cast::<i64>() = n;
            check("avcodec_send_frame", (a.avcodec_send_frame)(self.ctx, frame))?;
            loop {
                match (a.avcodec_receive_packet)(self.ctx, self.packet) {
                    EAGAIN | EOF => return Ok(out),
                    r => check("avcodec_receive_packet", r)?,
                }
                let p = &*(self.packet as *const PacketHead);
                out.push(Encoded { data: std::slice::from_raw_parts(p.data, p.size.max(0) as usize).to_vec(), keyframe: p.flags & 1 != 0 });
                (a.av_packet_unref)(self.packet);
            }
        }
    }
}

impl Drop for Codec {
    fn drop(&mut self) {
        // SAFETY: each free function takes null, and each pointer was made by its matching alloc.
        unsafe {
            (self.lib.a.avcodec_free_context)(&mut self.ctx);
            (self.lib.a.av_packet_free)(&mut self.packet);
        }
    }
}

pub fn encodes_on(node: &Path) -> Result<()> {
    let lib = lib()?;
    let va = device(lib, "vaapi", node)?;
    let pool = frames(lib, &va, 4, lib.vaapi, lib.nv12, (1280, 720))?;
    Codec::open(lib, pool.1, (1280, 720), 60, 4000).map(drop)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shape {
    pub from: (u32, u32),
    pub format: u32,
    pub to: (u32, u32),
}

pub struct Encoder {
    lib: &'static Lib,
    codec: Codec,
    source: Ptr,
    sink: Ptr,
    drawn: Ptr,
    shown: Ptr,
    graph: Ptr,
    drm: Buf,
    shape: Shape,
    fps: u32,
    n: i64,
    ready: bool,
}

struct Graph(&'static Lib, Ptr);

impl Drop for Graph {
    fn drop(&mut self) {
        // SAFETY: avfilter_graph_free takes null.
        unsafe { self.0.f.free(&mut self.1) };
    }
}

impl Encoder {
    pub fn open(node: &Path, shape: Shape, fps: u32, kbps: u32) -> Result<Encoder> {
        let lib = lib()?;
        let soft = if shape.format == ARGB { lib.bgra } else { lib.bgrx };
        let drm = frames(lib, &device(lib, "drm", node)?, 0, lib.prime, soft, shape.from)?;
        // SAFETY: each pointer is checked before use; the graph frees its filters and the parameters are copied out of p.
        unsafe {
            let mut graph = Graph(lib, lib.f.graph());
            let p = lib.f.parameters();
            if graph.1.is_null() || p.is_null() {
                return Err("FFmpeg ran out of memory".into());
            }
            let head = &mut *p.cast::<SourceHead>();
            (head.format, head.time_base, head.width, head.height) = (lib.prime, [1, fps as c_int], shape.from.0 as c_int, shape.from.1 as c_int);
            head.hw_frames_ctx = drm.1;
            let source = lib.f.add(graph.1, "buffer", None, Some(p));
            (lib.a.av_free)(p);
            let source = source?;
            let map = lib.f.add(graph.1, "hwmap", Some("derive_device=vaapi"), None)?;
            let scale = lib.f.add(graph.1, "scale_vaapi", Some(&format!("w={}:h={}:format=nv12:out_color_matrix=bt709:out_range=tv", shape.to.0, shape.to.1)), None)?;
            let sink = lib.f.add(graph.1, "buffersink", None, None)?;
            lib.f.chain(graph.1, &[source, map, scale, sink])?;
            let codec = Codec::open(lib, lib.f.frames(sink), shape.to, fps, kbps)?;
            let (drawn, shown) = ((lib.a.av_frame_alloc)(), (lib.a.av_frame_alloc)());
            let graph = std::mem::replace(&mut graph.1, ptr::null_mut());
            let e = Encoder { lib, codec, source, sink, drawn, shown, graph, drm, shape, fps, n: 0, ready: false };
            if e.drawn.is_null() || e.shown.is_null() { Err("FFmpeg ran out of memory".into()) } else { Ok(e) }
        }
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn reopen(&mut self, kbps: u32) -> Result<()> {
        // SAFETY: the sink is live for as long as the graph.
        self.codec = Codec::open(self.lib, unsafe { self.lib.f.frames(self.sink) }, self.shape.to, self.fps, kbps)?;
        self.n = 0;
        Ok(())
    }

    pub fn show(&mut self, picture: &Picture<Fd>) -> Result<()> {
        let Memory::Dmabuf { planes, modifier } = &*picture.memory else { return Err("the page was drawn without the GPU".into()) };
        let [plane] = &planes[..] else { return Err(format!("a picture in {} planes", planes.len())) };
        let mut frame = DrmFrame { objects: 1, layers: 1, ..Default::default() };
        frame.object[0] = DrmObject { fd: plane.fd.raw(), size: plane.fd.len(), modifier: *modifier };
        frame.layer[0].format = picture.format;
        frame.layer[0].planes = 1;
        frame.layer[0].plane[0] = DrmPlane { object: 0, offset: picture.offset as isize, pitch: picture.stride as isize };
        let held = Box::into_raw(Box::new(Held { frame, _memory: picture.memory.clone() }));
        let (a, at) = (&self.lib.a, self.lib.at);
        self.ready = false;
        // SAFETY: held is freed by let_go when FFmpeg drops the last reference to the buffer, or here when there never was one.
        unsafe {
            let data = (&raw mut (*held).frame).cast::<u8>();
            let buf = (a.av_buffer_create)(data, size_of::<DrmFrame>(), let_go, held.cast(), 0);
            if buf.is_null() {
                let_go(held.cast(), data);
                return Err("FFmpeg ran out of memory".into());
            }
            (a.av_frame_unref)(self.drawn);
            (a.av_frame_unref)(self.shown);
            let raw = self.drawn as *mut u8;
            let f = &mut *(self.drawn as *mut FrameHead);
            (f.data[0], f.width, f.height, f.format) = (data, self.shape.from.0 as c_int, self.shape.from.1 as c_int, self.lib.prime);
            *raw.add(at.buf).cast::<Ptr>() = buf;
            *raw.add(at.frames).cast::<Ptr>() = (a.av_buffer_ref)(self.drm.1);
            *raw.add(PTS_AT).cast::<i64>() = self.n;
            self.lib.f.convert(self.source, self.sink, self.drawn, self.shown)?;
        }
        self.ready = true;
        Ok(())
    }

    pub fn encode(&mut self, keyframe: bool) -> Result<Vec<Encoded>> {
        if !self.ready {
            return Err("nothing to encode yet".into());
        }
        let n = self.n;
        self.n += 1;
        // SAFETY: shown holds the converted picture.
        unsafe { self.codec.encode(self.shown, n, keyframe || n == 0) }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: each free function takes null, and each pointer was made by its matching alloc.
        unsafe {
            (self.lib.a.av_frame_free)(&mut self.drawn);
            (self.lib.a.av_frame_free)(&mut self.shown);
            self.lib.f.free(&mut self.graph);
        }
    }
}

const _: () = {
    assert!(size_of::<DrmFrame>() == 528 && std::mem::offset_of!(DrmFrame, layer) == 112);
    assert!(std::mem::offset_of!(SourceHead, hw_frames_ctx) == 40 && std::mem::offset_of!(SourceHead, width) == 12);
    assert!(std::mem::offset_of!(FrameHead, format) == 116 && std::mem::offset_of!(PacketHead, flags) == 40);
};
