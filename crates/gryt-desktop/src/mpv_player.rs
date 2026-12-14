use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::{Duration, Instant};

type Handle = *mut c_void;
#[repr(C)]
struct Param(c_int, Handle);
#[repr(C)]
struct Event {
    kind: c_int,
    error: c_int,
    reply: u64,
    data: Handle,
}

struct Api {
    create: unsafe extern "C" fn() -> Handle,
    init: unsafe extern "C" fn(Handle) -> c_int,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    get: unsafe extern "C" fn(Handle, *const c_char, c_int, Handle) -> c_int,
    set: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    destroy: unsafe extern "C" fn(Handle),
    context: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int,
    render: unsafe extern "C" fn(Handle, *mut Param) -> c_int,
    free: unsafe extern "C" fn(Handle),
    _library: libloading::Library,
}

static API: LazyLock<Option<Api>> = LazyLock::new(|| unsafe {
    let lib = libloading::Library::new("libmpv.so.2").ok()?;
    Some(Api {
        create: *lib.get(b"mpv_create").ok()?,
        init: *lib.get(b"mpv_initialize").ok()?,
        option: *lib.get(b"mpv_set_option_string").ok()?,
        command: *lib.get(b"mpv_command").ok()?,
        get: *lib.get(b"mpv_get_property").ok()?,
        set: *lib.get(b"mpv_set_property_string").ok()?,
        wait: *lib.get(b"mpv_wait_event").ok()?,
        destroy: *lib.get(b"mpv_terminate_destroy").ok()?,
        context: *lib.get(b"mpv_render_context_create").ok()?,
        render: *lib.get(b"mpv_render_context_render").ok()?,
        free: *lib.get(b"mpv_render_context_free").ok()?,
        _library: lib,
    })
});

pub fn available() -> bool {
    API.is_some()
}

struct Engine {
    api: &'static Api,
    ctx: Handle,
    renderer: Option<Renderer>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            drop(self.renderer.take());
            (self.api.destroy)(self.ctx);
        }
    }
}

fn source_ok(source: &str) -> bool {
    source.starts_with("https://") || source.starts_with("http://") || source.starts_with('/')
}

impl Engine {
    fn open(source: &str, video: bool) -> Option<Self> {
        let api = API.as_ref()?;
        if !source_ok(source) {
            return None;
        }
        let path = CString::new(source).ok()?;
        unsafe {
            let ctx = (api.create)();
            if ctx.is_null() {
                return None;
            }
            let mut engine = Engine {
                api,
                ctx,
                renderer: None,
            };
            for (key, value) in [
                (c"config", c"no"),
                (c"load-scripts", c"no"),
                (c"ytdl", c"no"),
                (c"access-references", c"no"),
                (c"autoload-files", c"no"),
                (c"sub-auto", c"no"),
                (c"audio-file-auto", c"no"),
                (c"network-timeout", c"10"),
                (c"pause", c"yes"),
                (c"keep-open", c"yes"),
                (c"vo", c"libmpv"),
                (c"vid", if video { c"auto" } else { c"no" }),
            ] {
                if (api.option)(ctx, key.as_ptr(), value.as_ptr()) < 0 {
                    return None;
                }
            }
            if (api.init)(ctx) < 0 {
                return None;
            }
            if video {
                let mut params = [
                    Param(1, c"sw".as_ptr().cast_mut().cast()),
                    Param(0, null_mut()),
                ];
                let mut render = null_mut();
                if (api.context)(&mut render, ctx, params.as_mut_ptr()) < 0 {
                    return None;
                }
                let context = RenderContext { api, render };
                engine.renderer = Some(Renderer::spawn(context)?);
            }
            let args = [c"loadfile".as_ptr(), path.as_ptr(), std::ptr::null()];
            if (api.command)(ctx, args.as_ptr()) < 0 {
                return None;
            }
            Some(engine)
        }
    }

    fn number(&self, key: &CStr) -> f64 {
        let mut value = 0.0_f64;
        let rc = unsafe { (self.api.get)(self.ctx, key.as_ptr(), 5, (&raw mut value).cast()) };
        if rc >= 0 && value.is_finite() {
            value
        } else {
            0.0
        }
    }

    fn flag(&self, key: &CStr) -> bool {
        let mut value = 0_i32;
        let rc = unsafe { (self.api.get)(self.ctx, key.as_ptr(), 3, (&raw mut value).cast()) };
        rc >= 0 && value != 0
    }

    fn set(&self, key: &CStr, value: &str) {
        if let Ok(value) = CString::new(value) {
            unsafe {
                (self.api.set)(self.ctx, key.as_ptr(), value.as_ptr());
            }
        }
    }

    fn poll(&self, loaded: &mut bool) -> bool {
        loop {
            let kind = unsafe { (*(self.api.wait)(self.ctx, 0.0)).kind };
            match kind {
                0 => return true,
                1 | 7 => return false,
                8 => *loaded = true,
                _ => {}
            }
        }
    }
}

struct RenderContext {
    api: &'static Api,
    render: Handle,
}

unsafe impl Send for RenderContext {}

impl Drop for RenderContext {
    fn drop(&mut self) {
        unsafe {
            (self.api.free)(self.render);
        }
    }
}

struct Renderer {
    tx: Option<mpsc::SyncSender<(usize, usize)>>,
    frames: mpsc::Receiver<Frame>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Renderer {
    fn spawn(context: RenderContext) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let (frames_tx, frames) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("inline-render".into())
            .spawn(move || {
                while let Ok((w, h)) = rx.recv() {
                    if let Some(frame) = context.frame(w, h) {
                        let _ = frames_tx.try_send(frame);
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx: Some(tx),
            frames,
            worker: Some(worker),
        })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl RenderContext {
    fn frame(&self, w: usize, h: usize) -> Option<Frame> {
        let mut pixels = vec![0_u32; w * h];
        let mut size = [w as i32, h as i32];
        let mut stride = w * 4;
        let mut block = 0_i32;
        let mut params = [
            Param(17, size.as_mut_ptr().cast()),
            Param(18, c"bgr0".as_ptr().cast_mut().cast()),
            Param(19, (&raw mut stride).cast()),
            Param(20, pixels.as_mut_ptr().cast()),
            Param(12, (&raw mut block).cast()),
            Param(0, null_mut()),
        ];
        if unsafe { (self.api.render)(self.render, params.as_mut_ptr()) } < 0 {
            return None;
        }
        let mut out = Vec::with_capacity(w * h * 4);
        for pixel in pixels {
            let [b, g, r, _] = pixel.to_ne_bytes();
            out.extend_from_slice(&[b, g, r, 255]);
        }
        Some((w as u32, h as u32, out))
    }
}

fn dimensions(w: f64, h: f64) -> Option<(usize, usize)> {
    if !w.is_finite() || !h.is_finite() || w < 1.0 || h < 1.0 {
        return None;
    }
    let scale = (1280.0 / w).min(720.0 / h).min(1.0);
    Some((
        (w * scale).round().max(1.0) as usize,
        (h * scale).round().max(1.0) as usize,
    ))
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    Failed,
}

type Frame = (u32, u32, Vec<u8>);

#[derive(Default)]
struct Snapshot {
    status: Status,
    time: f64,
    duration: f64,
    buffered: f64,
    playing: bool,
    frame: Option<Frame>,
}

enum Control {
    Pause(bool),
    Seek(f64),
    Volume(f32, bool),
    Rate(f64),
}

pub struct Player {
    state: Arc<Mutex<Snapshot>>,
    tx: mpsc::Sender<Control>,
}

fn run(
    source: String,
    video: bool,
    rx: mpsc::Receiver<Control>,
    state: &Mutex<Snapshot>,
) -> Option<()> {
    let engine = Engine::open(&source, video)?;
    let mut loaded = false;
    let mut paused = true;
    let mut seek = None;
    let start = Instant::now();
    let mut refresh = true;
    loop {
        match rx.recv_timeout(Duration::from_millis(if paused && loaded && !refresh {
            125
        } else {
            32
        })) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Control::Pause(value)) => {
                paused = value;
                engine.set(c"pause", if value { "yes" } else { "no" });
            }
            Ok(Control::Seek(at)) => seek = Some(at),
            Ok(Control::Volume(level, muted)) => {
                engine.set(c"volume", &(level * 100.0).to_string());
                engine.set(c"mute", if muted { "yes" } else { "no" });
            }
            Ok(Control::Rate(rate)) => engine.set(c"speed", &rate.to_string()),
        }
        if !engine.poll(&mut loaded) {
            return None;
        }
        if !loaded {
            if start.elapsed().as_secs() > 20 {
                return None;
            }
            continue;
        }
        if let Some(at) = seek.take() {
            engine.set(c"time-pos", &at.to_string());
            refresh = true;
        }
        let ended = engine.flag(c"eof-reached");
        let duration = engine.number(c"duration");
        let time = if ended {
            duration
        } else {
            engine.number(c"time-pos")
        };
        let buffered = time + engine.number(c"demuxer-cache-duration");
        let frame = engine.renderer.as_ref().and_then(|renderer| {
            if refresh || (!paused && !ended) {
                if let Some(size) = dimensions(engine.number(c"dwidth"), engine.number(c"dheight"))
                {
                    let _ = renderer.tx.as_ref()?.try_send(size);
                }
            }
            renderer.frames.try_recv().ok()
        });
        refresh = engine.flag(c"seeking") || (video && refresh && frame.is_none());
        let mut s = state.lock().ok()?;
        s.time = time;
        s.duration = duration;
        s.buffered = buffered.min(duration);
        let redraw =
            s.status == Status::Loading || s.playing != (!paused && !ended) || frame.is_some();
        s.playing = !paused && !ended;
        s.status = Status::Ready;
        if frame.is_some() {
            s.frame = frame;
        }
        drop(s);
        if redraw {
            crate::wake();
        }
        if ended {
            paused = true;
        }
    }
}

impl Player {
    pub fn open(source: &str, video: bool) -> Option<Self> {
        if !available() || !source_ok(source) {
            return None;
        }
        let source = source.to_owned();
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let shared = state.clone();
        std::thread::Builder::new()
            .name("inline-media".into())
            .spawn(move || {
                if run(source, video, rx, &shared).is_none() {
                    let mut s = shared.lock().expect("player");
                    s.status = Status::Failed;
                    s.playing = false;
                    drop(s);
                    crate::wake();
                }
            })
            .ok()?;
        Some(Self { state, tx })
    }

    pub fn open_bgra(source: &str) -> Option<Self> {
        Self::open(source, true)
    }
    pub fn duration_of(source: &str) -> Option<f64> {
        let player = Self::open(source, false)?;
        let start = Instant::now();
        while start.elapsed().as_secs() < 5 {
            if player.status() == Status::Failed {
                break;
            }
            let duration = player.duration();
            if duration > 0.0 {
                return Some(duration);
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        None
    }
    pub fn status(&self) -> Status {
        self.state.lock().expect("player").status
    }
    pub fn time(&self) -> f64 {
        self.state.lock().expect("player").time
    }
    pub fn duration(&self) -> f64 {
        self.state.lock().expect("player").duration
    }
    pub fn buffered_end(&self) -> f64 {
        self.state.lock().expect("player").buffered
    }
    pub fn playing(&self) -> bool {
        let s = self.state.lock().expect("player");
        s.playing || s.status == Status::Loading
    }
    pub fn frame_bgra(&self) -> Option<Frame> {
        self.state.lock().expect("player").frame.take()
    }
    pub fn play(&self) {
        let _ = self.tx.send(Control::Pause(false));
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Control::Pause(true));
    }
    pub fn seek(&self, at: f64) {
        let _ = self.tx.send(Control::Seek(at));
    }
    pub fn set_volume(&self, level: f32, muted: bool) {
        let _ = self.tx.send(Control::Volume(level, muted));
    }
    pub fn set_rate(&self, rate: f64) {
        let _ = self.tx.send(Control::Rate(rate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_video_buffer() {
        assert_eq!(dimensions(3840.0, 2160.0), Some((1280, 720)));
        assert_eq!(dimensions(1080.0, 1920.0), Some((405, 720)));
        assert_eq!(dimensions(0.0, 100.0), None);
        assert_eq!(dimensions(320.0, 240.0), Some((320, 240)));
    }

    #[test]
    fn only_web_and_local_attachment_paths() {
        assert!(source_ok("https://example.org/file"));
        assert!(source_ok("/tmp/video"));
        assert!(!source_ok("playlist://example"));
        assert!(!source_ok("relative.mp4"));
    }
}
