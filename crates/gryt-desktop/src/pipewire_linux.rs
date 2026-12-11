use std::ffi::{CString, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

type Ptr = *mut c_void;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) -> $ret:ty;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Api {
            unsafe fn from(lib: Ptr) -> std::result::Result<Api, &'static str> {
                Ok(Api { $($name: {
                    // SAFETY: a symbol looked up on a handle that's never closed.
                    let p = unsafe { libc::dlsym(lib, concat!(stringify!($name), "\0").as_ptr().cast()) };
                    if p.is_null() {
                        return Err(stringify!($name));
                    }
                    // SAFETY: the signature is PipeWire's public one, unchanged across libpipewire-0.3.
                    unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($arg),*) -> $ret>(p) }
                },)* })
            }
        }
    };
}

api! {
    pw_init: fn(*mut c_int, *mut *mut *mut c_char) -> ();
    pw_thread_loop_new: fn(*const c_char, Ptr) -> Ptr;
    pw_thread_loop_get_loop: fn(Ptr) -> Ptr;
    pw_thread_loop_start: fn(Ptr) -> c_int;
    pw_thread_loop_stop: fn(Ptr) -> ();
    pw_thread_loop_destroy: fn(Ptr) -> ();
    pw_thread_loop_lock: fn(Ptr) -> ();
    pw_thread_loop_unlock: fn(Ptr) -> ();
    pw_context_new: fn(Ptr, Ptr, usize) -> Ptr;
    pw_context_destroy: fn(Ptr) -> ();
    pw_context_connect_fd: fn(Ptr, c_int, Ptr, usize) -> Ptr;
    pw_core_disconnect: fn(Ptr) -> c_int;
    pw_properties_new_string: fn(*const c_char) -> Ptr;
    pw_stream_new: fn(Ptr, *const c_char, Ptr) -> Ptr;
    pw_stream_add_listener: fn(Ptr, *mut Hook, *const Events, Ptr) -> ();
    pw_stream_connect: fn(Ptr, u32, u32, u32, *mut *const u8, u32) -> c_int;
    pw_stream_dequeue_buffer: fn(Ptr) -> *mut PwBuffer;
    pw_stream_queue_buffer: fn(Ptr, *mut PwBuffer) -> c_int;
    pw_stream_destroy: fn(Ptr) -> ();
}

#[repr(C)]
struct Hook {
    link: [Ptr; 2],
    funcs: Ptr,
    data: Ptr,
    removed: Ptr,
    private: Ptr,
}

#[repr(C)]
struct Events {
    version: u32,
    destroy: Option<unsafe extern "C" fn(Ptr)>,
    state_changed: Option<unsafe extern "C" fn(Ptr, c_int, c_int, *const c_char)>,
    control_info: Option<unsafe extern "C" fn(Ptr, u32, Ptr)>,
    io_changed: Option<unsafe extern "C" fn(Ptr, u32, Ptr, u32)>,
    param_changed: Option<unsafe extern "C" fn(Ptr, u32, *const u8)>,
    add_buffer: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    remove_buffer: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    process: Option<unsafe extern "C" fn(Ptr)>,
    drained: Option<unsafe extern "C" fn(Ptr)>,
    command: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    trigger_done: Option<unsafe extern "C" fn(Ptr)>,
}

#[repr(C)]
struct PwBuffer {
    buffer: *mut SpaBuffer,
}

#[repr(C)]
struct SpaBuffer {
    n_metas: u32,
    n_datas: u32,
    metas: Ptr,
    datas: *mut SpaData,
}

#[repr(C)]
struct SpaData {
    kind: u32,
    flags: u32,
    fd: i64,
    mapoffset: u32,
    maxsize: u32,
    data: *mut u8,
    chunk: *const Chunk,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

const ID: u32 = 3;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;
const OBJECT_FORMAT: u32 = 0x40003;
const PARAM_ENUM_FORMAT: u32 = 3;
const PARAM_FORMAT: u32 = 4;
const MEDIA_TYPE: u32 = 1;
const MEDIA_SUBTYPE: u32 = 2;
const VIDEO_FORMAT: u32 = 0x20001;
const VIDEO_SIZE: u32 = 0x20003;
const VIDEO_FRAMERATE: u32 = 0x20004;
const CHOICE_RANGE: u32 = 1;
const CHOICE_ENUM: u32 = 3;
const RGBX: u32 = 7;
const BGRX: u32 = 8;
const RGBA: u32 = 11;
const BGRA: u32 = 12;
const STREAM_STATE_ERROR: c_int = -1;
const STREAM_STATE_UNCONNECTED: c_int = 0;
const AUTOCONNECT_AND_MAP: u32 = 1 | 1 << 2;
const CHUNK_CORRUPTED: i32 = 1;

fn lib() -> Option<&'static Api> {
    static LIB: OnceLock<Option<Api>> = OnceLock::new();
    LIB.get_or_init(|| {
        // SAFETY: a plain dlopen; the handle is kept for the life of the process.
        let handle = unsafe { libc::dlopen(c"libpipewire-0.3.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            eprintln!("share    no libpipewire-0.3.so.0, so no screen share");
            return None;
        }
        // SAFETY: handle is live and never closed; pw_init takes null arguments.
        let api = unsafe { Api::from(handle) }.inspect_err(|name| eprintln!("share    libpipewire has no {name}")).ok()?;
        unsafe { (api.pw_init)(std::ptr::null_mut(), std::ptr::null_mut()) };
        Some(api)
    })
    .as_ref()
}

#[derive(Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub rgb_order: bool,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Latest {
    slot: Mutex<Option<Frame>>,
    spare: Mutex<Vec<u8>>,
    ready: Condvar,
    pub ended: AtomicBool,
}

impl Latest {
    pub fn take(&self, wait: Duration) -> Option<Frame> {
        let slot = self.slot.lock().unwrap();
        let (mut slot, _) = self.ready.wait_timeout_while(slot, wait, |s| s.is_none() && !self.ended.load(Ordering::Relaxed)).unwrap();
        slot.take()
    }

    pub fn give_back(&self, data: Vec<u8>) {
        *self.spare.lock().unwrap() = data;
    }

    pub fn put(&self, frame: Frame) {
        *self.slot.lock().unwrap() = Some(frame);
        self.ready.notify_all();
    }

    pub fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
        self.ready.notify_all();
    }
}

struct Shared {
    stream: Ptr,
    format: Mutex<(u32, u32, u32)>,
    latest: Arc<Latest>,
}

pub struct Capture {
    api: &'static Api,
    looper: Ptr,
    context: Ptr,
    core: Ptr,
    stream: Ptr,
    shared: *mut Shared,
    hook: *mut Hook,
}

// SAFETY: every PipeWire object here is touched only under the thread loop's lock, or after it stopped.
unsafe impl Send for Capture {}

static EVENTS: Events = Events {
    version: 2,
    destroy: None,
    state_changed: Some(on_state),
    control_info: None,
    io_changed: None,
    param_changed: Some(on_param),
    add_buffer: None,
    remove_buffer: None,
    process: Some(on_process),
    drained: None,
    command: None,
    trigger_done: None,
};

unsafe extern "C" fn on_state(data: Ptr, _old: c_int, state: c_int, error: *const c_char) {
    // SAFETY: data is the Shared this stream was given, alive until the loop stops.
    let shared = unsafe { &*(data as *const Shared) };
    if state == STREAM_STATE_ERROR || state == STREAM_STATE_UNCONNECTED {
        if !error.is_null() {
            eprintln!("share    the screen stream stopped: {}", unsafe { std::ffi::CStr::from_ptr(error) }.to_string_lossy());
        }
        shared.latest.end();
    }
}

unsafe extern "C" fn on_param(data: Ptr, id: u32, pod: *const u8) {
    if id != PARAM_FORMAT || pod.is_null() {
        return;
    }
    // SAFETY: as on_state; the pod is PipeWire's and readable for its header's size.
    let (shared, bytes) = unsafe {
        let size = u32::from_ne_bytes(*(pod as *const [u8; 4])) as usize;
        (&*(data as *const Shared), std::slice::from_raw_parts(pod, size + 8))
    };
    if let Some(format) = parse_format(bytes) {
        *shared.format.lock().unwrap() = format;
    }
}

unsafe extern "C" fn on_process(data: Ptr) {
    // SAFETY: as on_state.
    let shared = unsafe { &*(data as *const Shared) };
    let Some(api) = lib() else { return };
    let mut newest: *mut PwBuffer = std::ptr::null_mut();
    loop {
        // SAFETY: the stream is alive inside its own process callback.
        let next = unsafe { (api.pw_stream_dequeue_buffer)(shared.stream) };
        if next.is_null() {
            break;
        }
        if !newest.is_null() {
            unsafe { (api.pw_stream_queue_buffer)(shared.stream, newest) };
        }
        newest = next;
    }
    if newest.is_null() {
        return;
    }
    // SAFETY: a dequeued buffer stays ours until it's queued back below; MAP_BUFFERS mapped its memory.
    unsafe {
        let buffer = &*(*newest).buffer;
        if buffer.n_datas > 0 {
            let d = &*buffer.datas;
            let (format, width, height) = *shared.format.lock().unwrap();
            if !d.data.is_null() && !d.chunk.is_null() && width > 0 && height > 0 {
                let chunk = &*d.chunk;
                let stride = if chunk.stride > 0 { chunk.stride as usize } else { width as usize * 4 };
                let start = (chunk.offset % d.maxsize.max(1)) as usize;
                let need = stride * (height as usize - 1) + width as usize * 4;
                if chunk.size > 0 && chunk.flags & CHUNK_CORRUPTED == 0 && start + need <= d.maxsize as usize {
                    let mut pixels = std::mem::take(&mut *shared.latest.spare.lock().unwrap());
                    pixels.clear();
                    pixels.extend_from_slice(std::slice::from_raw_parts(d.data.add(start), need));
                    let frame = Frame { width, height, stride, rgb_order: format == RGBX || format == RGBA, data: pixels };
                    *shared.latest.slot.lock().unwrap() = Some(frame);
                    shared.latest.ready.notify_all();
                }
            }
        }
        (api.pw_stream_queue_buffer)(shared.stream, newest);
    }
}

impl Capture {
    pub fn open(remote: OwnedFd, node: u32) -> Result<(Capture, Arc<Latest>), String> {
        let api = lib().ok_or("PipeWire isn't installed")?;
        let latest = Arc::new(Latest::default());
        let shared = Box::into_raw(Box::new(Shared { stream: std::ptr::null_mut(), format: Mutex::new((0, 0, 0)), latest: latest.clone() }));
        let hook = Box::into_raw(Box::new(Hook { link: [std::ptr::null_mut(); 2], funcs: std::ptr::null_mut(), data: std::ptr::null_mut(), removed: std::ptr::null_mut(), private: std::ptr::null_mut() }));
        let params = enum_format();
        // SAFETY: PipeWire's own setup order, everything after the loop starts done under its lock; the fd is handed over.
        unsafe {
            let looper = (api.pw_thread_loop_new)(c"gryt-share".as_ptr(), std::ptr::null_mut());
            if looper.is_null() {
                drop(Box::from_raw(shared));
                drop(Box::from_raw(hook));
                return Err("PipeWire made no loop".into());
            }
            let context = (api.pw_context_new)((api.pw_thread_loop_get_loop)(looper), std::ptr::null_mut(), 0);
            let mut capture = Capture { api, looper, context, core: std::ptr::null_mut(), stream: std::ptr::null_mut(), shared, hook };
            if context.is_null() || (api.pw_thread_loop_start)(looper) < 0 {
                return Err("PipeWire didn't start".into());
            }
            (api.pw_thread_loop_lock)(looper);
            let made = (|| {
                capture.core = (api.pw_context_connect_fd)(context, remote.into_raw_fd(), std::ptr::null_mut(), 0);
                if capture.core.is_null() {
                    return Err("PipeWire refused the portal's connection".to_string());
                }
                let props = CString::new("media.type=Video media.category=Capture media.role=Screen").unwrap();
                capture.stream = (api.pw_stream_new)(capture.core, c"gryt-screen".as_ptr(), (api.pw_properties_new_string)(props.as_ptr()));
                if capture.stream.is_null() {
                    return Err("PipeWire made no stream".to_string());
                }
                (*shared).stream = capture.stream;
                (api.pw_stream_add_listener)(capture.stream, hook, &EVENTS, shared.cast());
                let mut list = [params.as_ptr().cast::<u8>()];
                let at = (api.pw_stream_connect)(capture.stream, 0, node, AUTOCONNECT_AND_MAP, list.as_mut_ptr(), 1);
                if at < 0 {
                    return Err(format!("PipeWire couldn't connect to the screen ({at})"));
                }
                Ok(())
            })();
            (api.pw_thread_loop_unlock)(looper);
            made.map(|()| (capture, latest))
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let api = self.api;
        // SAFETY: objects made in open, torn down under the lock and then after the loop stopped, so no callback runs after.
        unsafe {
            (api.pw_thread_loop_lock)(self.looper);
            if !self.stream.is_null() {
                (api.pw_stream_destroy)(self.stream);
            }
            if !self.core.is_null() {
                (api.pw_core_disconnect)(self.core);
            }
            (api.pw_thread_loop_unlock)(self.looper);
            (api.pw_thread_loop_stop)(self.looper);
            if !self.context.is_null() {
                (api.pw_context_destroy)(self.context);
            }
            (api.pw_thread_loop_destroy)(self.looper);
            let shared = Box::from_raw(self.shared);
            shared.latest.end();
            drop(Box::from_raw(self.hook));
        }
    }
}

struct Pod(Vec<u32>);

impl Pod {
    fn pad(&mut self) {
        if self.0.len() % 2 == 1 {
            self.0.push(0);
        }
    }

    fn id(&mut self, key: u32, value: u32) {
        self.0.extend([key, 0, 4, ID, value]);
        self.pad();
    }

    fn choice(&mut self, key: u32, kind: u32, child_type: u32, child_size: u32, values: &[u32]) {
        self.0.extend([key, 0, 16 + values.len() as u32 * 4, CHOICE, kind, 0, child_size, child_type]);
        self.0.extend_from_slice(values);
        self.pad();
    }
}

fn enum_format() -> Vec<u64> {
    let mut p = Pod(vec![0, OBJECT, OBJECT_FORMAT, PARAM_ENUM_FORMAT]);
    p.id(MEDIA_TYPE, 2);
    p.id(MEDIA_SUBTYPE, 1);
    p.choice(VIDEO_FORMAT, CHOICE_ENUM, ID, 4, &[BGRX, BGRX, RGBX, BGRA, RGBA]);
    p.choice(VIDEO_SIZE, CHOICE_RANGE, RECTANGLE, 8, &[1920, 1080, 1, 1, 8192, 8192]);
    p.choice(VIDEO_FRAMERATE, CHOICE_RANGE, FRACTION, 8, &[60, 1, 0, 1, 360, 1]);
    p.0[0] = (p.0.len() as u32 - 2) * 4;
    let mut out = vec![0u64; p.0.len() / 2];
    // SAFETY: the same native-endian words, in a buffer aligned to 8 as a pod must be; every part is padded, so the length is even.
    unsafe { std::ptr::copy_nonoverlapping(p.0.as_ptr(), out.as_mut_ptr().cast::<u32>(), out.len() * 2) };
    out
}

fn parse_format(pod: &[u8]) -> Option<(u32, u32, u32)> {
    let word = |at: usize| pod.get(at..at + 4).map(|b| u32::from_ne_bytes(b.try_into().unwrap()));
    if word(4)? != OBJECT {
        return None;
    }
    let end = 8 + word(0)? as usize;
    let (mut at, mut found) = (16, (0, 0, 0));
    while at + 16 <= end {
        let (key, size, kind) = (word(at)?, word(at + 8)? as usize, word(at + 12)?);
        let mut value = at + 16;
        let mut value_kind = kind;
        if kind == CHOICE {
            value_kind = word(value + 12)?;
            value += 16;
        }
        match (key, value_kind) {
            (VIDEO_FORMAT, ID) => found.0 = word(value)?,
            (VIDEO_SIZE, RECTANGLE) => (found.1, found.2) = (word(value)?, word(value + 4)?),
            _ => {}
        }
        at += 16 + size.div_ceil(8) * 8;
    }
    (found.1 > 0 && found.2 > 0).then_some(found)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_offer_reads_back_as_its_defaults() {
        let words = super::enum_format();
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        assert_eq!(u32::from_ne_bytes(bytes[0..4].try_into().unwrap()) as usize + 8, bytes.len());
        assert_eq!(super::parse_format(&bytes), Some((super::BGRX, 1920, 1080)));
    }
}
