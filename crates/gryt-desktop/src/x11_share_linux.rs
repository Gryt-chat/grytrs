use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat};
use x11rb::rust_connection::RustConnection;

use crate::pipewire::{Frame, Latest};

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Window(u32),
    Monitor(usize),
}

pub struct Item {
    pub target: Target,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

const MONITORS_EVERY: Duration = Duration::from_secs(3);

pub fn active() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some()
}

pub struct Conn {
    c: RustConnection,
    root: u32,
}

impl Conn {
    pub fn open() -> Option<Conn> {
        if !active() {
            return None;
        }
        let (c, n) = x11rb::connect(None).ok()?;
        let root = c.setup().roots.get(n)?.root;
        Some(Conn { c, root })
    }

    fn shm_ok(&self) -> bool {
        self.c.shm_query_version().ok().and_then(|c| c.reply().ok()).is_some()
    }

    fn atom(&self, name: &str) -> Option<u32> {
        Some(self.c.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    fn title(&self, window: u32) -> String {
        let read = |name: u32, kind: u32| {
            let r = self.c.get_property(false, window, name, kind, 0, 512).ok()?.reply().ok()?;
            String::from_utf8(r.value).ok().filter(|s| !s.is_empty())
        };
        let net = self.atom("_NET_WM_NAME").zip(self.atom("UTF8_STRING")).and_then(|(n, u)| read(n, u));
        net.or_else(|| read(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into())).unwrap_or_default()
    }

    fn own(&self, window: u32) -> bool {
        let Some(pid) = self.atom("_NET_WM_PID") else { return false };
        let Some(r) = self.c.get_property(false, window, pid, AtomEnum::CARDINAL, 0, 1).ok().and_then(|c| c.reply().ok()) else { return false };
        r.value32().and_then(|mut v| v.next()) == Some(std::process::id())
    }

    fn monitors(&self) -> Vec<(i16, i16, u32, u32)> {
        let Some(reply) = self.c.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok()) else { return Vec::new() };
        reply.monitors.iter().map(|m| (m.x, m.y, u32::from(m.width), u32::from(m.height))).collect()
    }

    pub fn list(&self) -> Vec<Item> {
        let mut out = Vec::new();
        if let Some(list) = self.atom("_NET_CLIENT_LIST") {
            let windows: Vec<u32> = self
                .c
                .get_property(false, self.root, list, AtomEnum::WINDOW, 0, 4096)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().map(|v| v.collect()))
                .unwrap_or_default();
            for w in windows.into_iter().rev() {
                let title = self.title(w);
                let Some(g) = self.c.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { continue };
                if title.is_empty() || self.own(w) || g.width < 2 || g.height < 2 {
                    continue;
                }
                out.push(Item { target: Target::Window(w), title, width: u32::from(g.width), height: u32::from(g.height) });
            }
        }
        for (i, (_, _, width, height)) in self.monitors().into_iter().enumerate() {
            out.push(Item { target: Target::Monitor(i), title: String::new(), width, height });
        }
        out
    }

    fn rect(&self, target: Target, monitors: &[(i16, i16, u32, u32)]) -> Option<(u32, i16, i16, u32, u32)> {
        let (drawable, x, y, w, h) = match target {
            Target::Window(id) => {
                let g = self.c.get_geometry(id).ok()?.reply().ok()?;
                (id, 0, 0, u32::from(g.width), u32::from(g.height))
            }
            Target::Monitor(i) => {
                let (x, y, w, h) = *monitors.get(i)?;
                (self.root, x, y, w, h)
            }
        };
        (w >= 2 && h >= 2).then_some((drawable, x, y, w, h))
    }

    // BGRX, packed. None when the window is gone, minimised, or the server's 24-bit depth isn't 32 bits a pixel.
    pub fn grab(&self, target: Target) -> Option<(u32, u32, Vec<u8>)> {
        let (drawable, x, y, w, h) = self.rect(target, &self.monitors())?;
        let image = self.c.get_image(ImageFormat::Z_PIXMAP, drawable, x, y, w as u16, h as u16, !0).ok()?.reply().ok()?;
        (image.data.len() == (w * h * 4) as usize).then_some((w, h, image.data))
    }

    // MIT-SHM GetImage into a segment shared with the server, grown as the picture does.
    fn grab_shm(&self, shm: &mut Option<Shm>, drawable: u32, x: i16, y: i16, w: u32, h: u32) -> Option<Vec<u8>> {
        let size = (w * h * 4) as usize;
        if shm.as_ref().is_none_or(|s| s.size < size) {
            *shm = None;
            *shm = Some(Shm::new(&self.c, size)?);
        }
        let seg = shm.as_ref()?;
        let reply = self.c.shm_get_image(drawable, x, y, w as u16, h as u16, !0, ImageFormat::Z_PIXMAP.into(), seg.seg, 0).ok()?.reply().ok()?;
        // SAFETY: the segment is `seg.size` bytes, attached for as long as `seg` lives, and the server has finished writing once the reply is in.
        (reply.size as usize == size).then(|| unsafe { std::slice::from_raw_parts(seg.ptr, size) }.to_vec())
    }

    pub fn thumbnail(&self, target: Target, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        let (sw, sh, data) = self.grab(target)?;
        let width = max.min(sw).max(2);
        let height = (u64::from(width) * u64::from(sh) / u64::from(sw)).max(2) as u32;
        let (sw, sh, dw, dh) = (sw as usize, sh as usize, width as usize, height as usize);
        let mut out = vec![255u8; dw * dh * 4];
        for y in 0..dh {
            let (y0, y1) = (y * sh / dh, ((y * sh + sh / 2) / dh).min(sh - 1));
            for x in 0..dw {
                let (x0, x1) = (x * sw / dw, ((x * sw + sw / 2) / dw).min(sw - 1));
                let mut sum = [0u32; 3];
                for (sx, sy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                    let p = &data[(sy * sw + sx) * 4..];
                    sum = [sum[0] + u32::from(p[0]), sum[1] + u32::from(p[1]), sum[2] + u32::from(p[2])];
                }
                out[(y * dw + x) * 4..][..3].copy_from_slice(&sum.map(|s| (s / 4) as u8));
            }
        }
        Some((width, height, out))
    }
}

struct Shm {
    conn: *const RustConnection,
    seg: u32,
    ptr: *mut u8,
    size: usize,
}

// SAFETY: the pointer is a System V segment owned by this value; it is only used from the capture thread that owns the connection.
unsafe impl Send for Shm {}

impl Shm {
    fn new(c: &RustConnection, size: usize) -> Option<Shm> {
        // SAFETY: plain System V calls; every failure path undoes what came before it.
        unsafe {
            let id = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600);
            if id < 0 {
                return None;
            }
            let ptr = libc::shmat(id, std::ptr::null(), 0);
            if ptr as isize == -1 {
                libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
                return None;
            }
            let seg = c.generate_id().ok()?;
            let attached = c.shm_attach(seg, id as u32, false).ok().is_some_and(|cookie| cookie.check().is_ok());
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            if !attached {
                libc::shmdt(ptr);
                return None;
            }
            Some(Shm { conn: c, seg, ptr: ptr as *mut u8, size })
        }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        // SAFETY: `conn` outlives this value, which is dropped before the connection in the capture thread.
        unsafe {
            let _ = (*self.conn).shm_detach(self.seg);
            libc::shmdt(self.ptr as *const libc::c_void);
        }
    }
}

pub struct Capture {
    stop: Arc<AtomicBool>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// Polls GetImage at the share's rate; the portal path gets pictures pushed, this one asks for them.
pub fn capture(target: Target, fps: u32) -> Result<(Capture, Arc<Latest>), String> {
    let conn = Conn::open().ok_or("no X11 display to capture")?;
    let latest = Arc::new(Latest::default());
    let stop = Arc::new(AtomicBool::new(false));
    let (l, s) = (latest.clone(), stop.clone());
    let every = Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1, 60)));
    std::thread::Builder::new()
        .name("x11-capture".into())
        .spawn(move || {
            let (mut misses, mut shm, mut use_shm) = (0, None::<Shm>, conn.shm_ok());
            let (mut monitors, mut read_at) = (conn.monitors(), Instant::now());
            while !s.load(Ordering::Relaxed) {
                let began = Instant::now();
                if matches!(target, Target::Monitor(_)) && read_at.elapsed() > MONITORS_EVERY {
                    monitors = conn.monitors();
                    read_at = began;
                }
                let got = conn.rect(target, &monitors).and_then(|(drawable, x, y, w, h)| {
                    let data = if use_shm {
                        let d = conn.grab_shm(&mut shm, drawable, x, y, w, h);
                        use_shm = shm.is_some();
                        d
                    } else {
                        None
                    };
                    let data = data.or_else(|| {
                        let image = conn.c.get_image(ImageFormat::Z_PIXMAP, drawable, x, y, w as u16, h as u16, !0).ok()?.reply().ok()?;
                        (image.data.len() == (w * h * 4) as usize).then_some(image.data)
                    })?;
                    Some((w, h, data))
                });
                match got {
                    Some((width, height, data)) => {
                        misses = 0;
                        l.put(Frame { width, height, stride: width as usize * 4, rgb_order: false, data });
                    }
                    None => {
                        misses += 1;
                        monitors = conn.monitors();
                        read_at = Instant::now();
                        if misses > 40 {
                            break;
                        }
                    }
                }
                std::thread::sleep(every.saturating_sub(began.elapsed()));
            }
            drop(shm);
            l.end();
        })
        .map_err(|e| e.to_string())?;
    Ok((Capture { stop }, latest))
}
