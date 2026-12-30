use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::shelf::Keyed;
use crate::wire::{Args, Message, event};

pub const LINEAR: u64 = 0;
pub const IMPLICIT: u64 = 0x00ff_ffff_ffff_ffff;
pub const ARGB: u32 = u32::from_le_bytes(*b"AR24");
pub const XRGB: u32 = u32::from_le_bytes(*b"XR24");

const DISPLAY: u32 = 1;
const SERVER_IDS: u32 = 0xff00_0000;
const MAX_SIDE: i32 = 16_384;
const FULLSCREEN: u32 = 2;
const ACTIVATED: u32 = 4;
const SERVER_SIDE: u32 = 2;
const CLOCK_MONOTONIC: u32 = 1;
const VSYNC: u32 = 1;

const GLOBALS: [(&str, u32); 9] = [
    ("wl_compositor", 4),
    ("wl_subcompositor", 1),
    ("wl_shm", 1),
    ("wl_output", 2),
    ("xdg_wm_base", 3),
    ("wp_viewporter", 1),
    ("wp_presentation", 1),
    ("zxdg_decoration_manager_v1", 1),
    ("zwp_linux_dmabuf_v1", 3),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub gpu: bool,
}

#[derive(Debug)]
pub struct Plane<F> {
    pub fd: F,
    pub offset: u32,
    pub stride: u32,
}

#[derive(Debug)]
pub enum Memory<F> {
    Shared(Arc<F>),
    Dmabuf { planes: Vec<Plane<F>>, modifier: u64 },
}

#[derive(Debug)]
struct Buffer<F> {
    key: u64,
    width: u32,
    height: u32,
    offset: u32,
    stride: u32,
    format: u32,
    memory: Arc<Memory<F>>,
}

#[derive(Debug)]
pub struct Picture<F> {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub offset: u32,
    pub stride: u32,
    pub format: u32,
    pub memory: Arc<Memory<F>>,
}

impl<F> Clone for Picture<F> {
    fn clone(&self) -> Self {
        Picture { memory: self.memory.clone(), ..*self }
    }
}

impl<F> Keyed for Picture<F> {
    fn key(&self) -> u64 {
        self.key
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Role {
    #[default]
    None,
    Toplevel(u32),
    Popup,
    Child(u32),
}

#[derive(Debug, Default)]
struct Surface {
    role: Role,
    xdg: u32,
    configured: bool,
    attached: Option<u32>,
    crop: Option<(f64, f64, f64, f64)>,
    callbacks: Vec<u32>,
    feedbacks: Vec<u32>,
}

enum Object<F> {
    Registry,
    Compositor,
    Subcompositor,
    Subsurface,
    Shm,
    Pool(Arc<Memory<F>>),
    Buffer(Buffer<F>),
    Surface(Surface),
    Region,
    Output,
    WmBase,
    Positioner,
    XdgSurface(u32),
    Toplevel(u32),
    Popup,
    Viewporter,
    Viewport(u32),
    Presentation,
    Dmabuf,
    Params(Vec<Plane<F>>, u64),
    DecorationManager,
    Decoration,
}

pub struct Compositor<F> {
    output: Output,
    objects: HashMap<u32, Object<F>>,
    outputs: Vec<(u32, u32)>,
    keys: HashMap<u64, u32>,
    next_key: Arc<AtomicU64>,
    next_id: u32,
    serial: u32,
    callbacks: Vec<u32>,
    feedbacks: Vec<u32>,
    odd_sizes: HashSet<(u32, u32)>,
    front: Option<u32>,
    showing: Option<u32>,
    pub replaced: bool,
    pub out: Vec<u8>,
    pub pictures: VecDeque<Picture<F>>,
}

fn fail<T>(why: impl Into<String>) -> Result<T, String> {
    Err(why.into())
}

impl<F> Compositor<F> {
    pub fn new(output: Output, next_key: Arc<AtomicU64>) -> Self {
        Compositor {
            output,
            objects: HashMap::new(),
            outputs: vec![],
            keys: HashMap::new(),
            next_key,
            next_id: SERVER_IDS,
            serial: 0,
            callbacks: vec![],
            feedbacks: vec![],
            odd_sizes: HashSet::new(),
            front: None,
            showing: None,
            replaced: false,
            out: vec![],
            pictures: VecDeque::new(),
        }
    }

    pub fn waiting(&self) -> bool {
        !self.callbacks.is_empty() || !self.feedbacks.is_empty()
    }

    pub fn tick(&mut self, now: Duration) {
        for id in std::mem::take(&mut self.callbacks) {
            event(&mut self.out, id, 0).u32(now.as_millis() as u32);
            self.gone(id);
        }
        let refresh = 1_000_000_000 / self.output.fps.max(1);
        for id in std::mem::take(&mut self.feedbacks) {
            event(&mut self.out, id, 1).u32((now.as_secs() >> 32) as u32).u32(now.as_secs() as u32).u32(now.subsec_nanos()).u32(refresh).u32(0).u32(0).u32(VSYNC);
            self.gone(id);
        }
    }

    pub fn release(&mut self, key: u64) {
        if let Some(id) = self.keys.get(&key) {
            event(&mut self.out, *id, 0);
        }
    }

    pub fn refuse(&mut self, object: u32, why: &str) {
        event(&mut self.out, DISPLAY, 0).u32(object).u32(1).string(why);
    }

    fn gone(&mut self, id: u32) {
        if id < SERVER_IDS {
            event(&mut self.out, DISPLAY, 1).u32(id);
        }
    }

    fn remove(&mut self, id: u32) {
        match self.objects.remove(&id) {
            Some(Object::Buffer(b)) => drop(self.keys.remove(&b.key)),
            Some(Object::Surface(s)) => {
                self.callbacks.extend(s.callbacks);
                self.feedbacks.extend(s.feedbacks);
            }
            Some(Object::Toplevel(surface)) => {
                if let Some(s) = self.surface(surface) {
                    (s.role, s.configured) = (Role::None, false);
                }
            }
            Some(Object::Output) => self.outputs.retain(|(o, _)| *o != id),
            _ => {}
        }
        self.gone(id);
    }

    fn add(&mut self, id: u32, o: Object<F>) -> Result<(), String> {
        if id <= DISPLAY || id >= SERVER_IDS || self.objects.contains_key(&id) {
            return fail(format!("id {id} is taken"));
        }
        self.objects.insert(id, o);
        Ok(())
    }

    fn add_buffer(&mut self, id: Option<u32>, mut b: Buffer<F>) -> Result<u32, String> {
        b.key = self.next_key.fetch_add(1, Ordering::Relaxed);
        let key = b.key;
        let id = match id {
            Some(id) => {
                self.add(id, Object::Buffer(b))?;
                id
            }
            None => {
                self.next_id += 1;
                self.objects.insert(self.next_id, Object::Buffer(b));
                self.next_id
            }
        };
        self.keys.insert(key, id);
        Ok(id)
    }

    fn surface(&mut self, id: u32) -> Option<&mut Surface> {
        match self.objects.get_mut(&id) {
            Some(Object::Surface(s)) => Some(s),
            _ => None,
        }
    }

    fn configure(&mut self, surface: u32) {
        let Some(s) = self.surface(surface) else { return };
        let (Role::Toplevel(top), xdg) = (s.role, s.xdg) else { return };
        let first = !std::mem::replace(&mut s.configured, true);
        self.serial += 1;
        event(&mut self.out, top, 0).i32(self.output.width as i32).i32(self.output.height as i32).words(&[FULLSCREEN, ACTIVATED]);
        event(&mut self.out, xdg, 0).u32(self.serial);
        eprintln!("wl  configure {surface} {}x{} serial {}", self.output.width, self.output.height, self.serial);
        if first {
            for (o, _) in &self.outputs {
                event(&mut self.out, surface, 0).u32(*o);
            }
        }
    }

    fn describe(&mut self, id: u32, version: u32) {
        let (o, out) = (self.output, &mut self.out);
        event(out, id, 0).i32(0).i32(0).i32((o.width * 254 / 960) as i32).i32((o.height * 254 / 960) as i32).i32(0).string("Gryt").string("browser").i32(0);
        event(out, id, 1).u32(3).i32(o.width as i32).i32(o.height as i32).i32((o.fps * 1000) as i32);
        if version >= 2 {
            event(out, id, 3).i32(1);
            event(out, id, 2);
        }
    }

    // The screen changes size, and every window on it with it.
    pub fn resize(&mut self, output: Output) {
        self.output = output;
        for (id, version) in self.outputs.clone() {
            self.describe(id, version);
        }
        let mut windows: Vec<u32> = self.objects.iter().filter(|(_, o)| matches!(o, Object::Surface(s) if s.configured && matches!(s.role, Role::Toplevel(_)))).map(|(id, _)| *id).collect();
        windows.sort_unstable();
        for w in windows {
            self.configure(w);
        }
    }

    // The window a surface is part of. Only the first one is streamed: a second would flicker over it.
    fn window(&self, mut id: u32) -> Option<u32> {
        for _ in 0..16 {
            match self.objects.get(&id) {
                Some(Object::Surface(Surface { role: Role::Toplevel(_), .. })) => return Some(id),
                Some(Object::Surface(Surface { role: Role::Child(parent), .. })) => id = *parent,
                _ => return None,
            }
        }
        None
    }

    fn picture(&self, b: &Buffer<F>, crop: Option<(f64, f64, f64, f64)>) -> Option<Picture<F>> {
        let (x, y, w, h) = crop.map_or((0, 0, b.width, b.height), |(x, y, w, h)| (x.round() as u32, y.round() as u32, w.round() as u32, h.round() as u32));
        let tiled = matches!(&*b.memory, Memory::Dmabuf { modifier, .. } if *modifier != LINEAR);
        if x.checked_add(w)? > b.width || y.checked_add(h)? > b.height || tiled && (x, y) != (0, 0) {
            return None;
        }
        let offset = u64::from(b.offset) + u64::from(y) * u64::from(b.stride) + u64::from(x) * 4;
        Some(Picture { key: b.key, width: w, height: h, offset: offset.try_into().ok()?, stride: b.stride, format: b.format, memory: b.memory.clone() })
    }

    fn commit(&mut self, id: u32) {
        let window = self.window(id);
        if self.front.is_none_or(|f| self.window(f) != Some(f)) {
            self.front = window;
        }
        let shown = window.is_some() && window == self.front;
        let Some(s) = self.surface(id) else { return };
        let (callbacks, feedbacks) = (std::mem::take(&mut s.callbacks), std::mem::take(&mut s.feedbacks));
        let (attached, crop, role, configured) = (s.attached.take(), s.crop, s.role, s.configured);
        self.callbacks.extend(callbacks);
        self.feedbacks.extend(feedbacks);
        if matches!(role, Role::Toplevel(_)) && !configured {
            return self.configure(id);
        }
        let Some(buffer) = attached else { return };
        let Some(Object::Buffer(b)) = self.objects.get(&buffer) else { return };
        let picture = self.picture(b, crop);
        eprintln!("wl  commit {id} role {role:?} buffer {}x{} crop {crop:?} want {}x{}", b.width, b.height, self.output.width, self.output.height);
        let whole = picture.filter(|p| shown && (p.width, p.height) == (self.output.width, self.output.height));
        match whole {
            Some(p) => {
                self.pictures.push_back(p);
                (self.showing, self.replaced) = (Some(id), false);
            }
            None => {
                // Chromium waits for its last buffer back before it draws again, even when this one isn't shown.
                self.replaced |= self.showing == Some(id);
                let size = (b.width, b.height);
                if shown && size > (1, 1) && self.odd_sizes.len() < 8 && self.odd_sizes.insert(size) {
                    eprintln!("screen   left out a {}x{} surface, only {}x{} ones are shown", size.0, size.1, self.output.width, self.output.height);
                }
                event(&mut self.out, buffer, 0);
            }
        }
    }

    fn bind(&mut self, a: &mut Args) -> Result<(), String> {
        let (name, interface, version, id) = (a.u32()?, a.string()?, a.u32()?, a.u32()?);
        let known = GLOBALS.get((name as usize).wrapping_sub(1)).filter(|(i, v)| *i == interface && (1..=*v).contains(&version));
        if known.is_none() || interface == "zwp_linux_dmabuf_v1" && !self.output.gpu {
            return fail(format!("there is no {interface} {version}"));
        }
        let object = match interface.as_str() {
            "wl_compositor" => Object::Compositor,
            "wl_subcompositor" => Object::Subcompositor,
            "wl_shm" => Object::Shm,
            "wl_output" => Object::Output,
            "xdg_wm_base" => Object::WmBase,
            "wp_viewporter" => Object::Viewporter,
            "wp_presentation" => Object::Presentation,
            "zxdg_decoration_manager_v1" => Object::DecorationManager,
            _ => Object::Dmabuf,
        };
        self.add(id, object)?;
        let out = &mut self.out;
        match interface.as_str() {
            "wl_shm" => {
                event(out, id, 0).u32(0);
                event(out, id, 0).u32(1);
            }
            "wl_output" => {
                self.outputs.push((id, version));
                self.describe(id, version);
            }
            "wp_presentation" => drop(event(out, id, 0).u32(CLOCK_MONOTONIC)),
            "zwp_linux_dmabuf_v1" => {
                // Some AMD chips only render to tiled buffers, so linear alone leaves Chromium with nothing to draw to.
                for (format, modifier) in [(XRGB, LINEAR), (ARGB, LINEAR), (XRGB, IMPLICIT), (ARGB, IMPLICIT)] {
                    if version >= 3 {
                        event(out, id, 1).u32(format).u32((modifier >> 32) as u32).u32(modifier as u32);
                    } else {
                        event(out, id, 0).u32(format);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn handle(&mut self, m: Message, fds: &mut VecDeque<F>) -> Result<(), String> {
        let mut a = Args(m.body);
        if m.object == DISPLAY {
            let id = a.u32()?;
            match m.opcode {
                0 => {
                    self.serial += 1;
                    event(&mut self.out, id, 0).u32(self.serial);
                    self.gone(id);
                }
                _ => {
                    self.add(id, Object::Registry)?;
                    for (i, (interface, version)) in GLOBALS.iter().enumerate().filter(|(_, g)| self.output.gpu || g.0 != "zwp_linux_dmabuf_v1") {
                        event(&mut self.out, id, 0).u32(i as u32 + 1).string(interface).u32(*version);
                    }
                }
            }
            return Ok(());
        }
        let size = |a: &mut Args| -> Result<(u32, u32), String> {
            let (w, h) = (a.i32()?, a.i32()?);
            if (1..=MAX_SIDE).contains(&w) && (1..=MAX_SIDE).contains(&h) { Ok((w as u32, h as u32)) } else { fail(format!("a buffer of {w}x{h}")) }
        };
        match (self.objects.get_mut(&m.object).ok_or_else(|| format!("no object {}", m.object))?, m.opcode) {
            (Object::Registry, _) => self.bind(&mut a)?,
            (Object::Compositor, 0) => self.add(a.u32()?, Object::Surface(Surface::default()))?,
            (Object::Compositor, _) => self.add(a.u32()?, Object::Region)?,
            (Object::Region, 1 | 2) => {}
            (Object::Subcompositor, 1) => {
                let (id, surface, parent) = (a.u32()?, a.u32()?, a.u32()?);
                self.surface(surface).ok_or("a subsurface of nothing")?.role = Role::Child(parent);
                self.add(id, Object::Subsurface)?;
            }
            (Object::Subsurface, 1..) => {}
            (Object::Shm, _) => {
                let (id, fd) = (a.u32()?, fds.pop_front().ok_or("a pool without its memory")?);
                self.add(id, Object::Pool(Arc::new(Memory::Shared(Arc::new(fd)))))?;
            }
            (Object::Pool(memory), 0) => {
                let memory = memory.clone();
                let (id, offset) = (a.u32()?, a.u32()?);
                let ((width, height), stride, format) = (size(&mut a)?, a.u32()?, a.u32()?);
                if stride < width * 4 || stride > MAX_SIDE as u32 * 8 || format > 1 {
                    return fail(format!("a stride of {stride} for {width} pixels in format {format:#x}"));
                }
                let format = if format == 0 { ARGB } else { XRGB };
                self.add_buffer(Some(id), Buffer { key: 0, width, height, offset, stride, format, memory })?;
            }
            (Object::Pool(_), 2) => {}
            (Object::Surface(s), 1) => s.attached = Some(a.u32()?).filter(|b| *b != 0),
            (Object::Surface(s), 3) => s.callbacks.push(a.u32()?),
            (Object::Surface(_), 6) => self.commit(m.object),
            (Object::Surface(_), 2..) => {}
            (Object::WmBase, 1) => self.add(a.u32()?, Object::Positioner)?,
            (Object::WmBase, 2) => {
                let (id, surface) = (a.u32()?, a.u32()?);
                self.surface(surface).ok_or("a window of nothing")?.xdg = id;
                self.add(id, Object::XdgSurface(surface))?;
            }
            (Object::WmBase, 3) => {}
            (Object::Positioner, 1..) => {}
            (Object::XdgSurface(surface), 1) => {
                let (id, surface) = (a.u32()?, *surface);
                self.surface(surface).ok_or("a window of nothing")?.role = Role::Toplevel(id);
                self.add(id, Object::Toplevel(surface))?;
            }
            (Object::XdgSurface(surface), 2) => {
                let (id, surface) = (a.u32()?, *surface);
                self.surface(surface).ok_or("a popup of nothing")?.role = Role::Popup;
                self.add(id, Object::Popup)?;
                // DevTools can't click in a popup window, so one that stayed open would only be in the way.
                event(&mut self.out, id, 1);
            }
            (Object::XdgSurface(_), op @ (3 | 4)) => eprintln!("wl  {} {:?}", if op == 4 { "ack" } else { "geometry" }, m.body.chunks_exact(4).map(|w| u32::from_ne_bytes(w.try_into().unwrap())).collect::<Vec<_>>()),
            (Object::Toplevel(surface), 9..=12) => {
                let surface = *surface;
                if self.surface(surface).is_some_and(|s| s.configured) {
                    self.configure(surface);
                }
            }
            (Object::Toplevel(_), 1..) => {}
            (Object::Popup, 1..) => {}
            (Object::Viewporter, 1) => {
                let (id, surface) = (a.u32()?, a.u32()?);
                self.add(id, Object::Viewport(surface))?;
            }
            (Object::Viewport(surface), 1) => {
                let (surface, crop) = (*surface, (a.fixed()?, a.fixed()?, a.fixed()?, a.fixed()?));
                if let Some(s) = self.surface(surface) {
                    s.crop = Some(crop).filter(|c| c.0 >= 0.0 && c.1 >= 0.0 && c.2 > 0.0 && c.3 > 0.0);
                }
            }
            (Object::Viewport(_), 2) => {}
            (Object::Presentation, 1) => {
                let (surface, id) = (a.u32()?, a.u32()?);
                match self.surface(surface) {
                    Some(s) => s.feedbacks.push(id),
                    None => self.feedbacks.push(id),
                }
            }
            (Object::Dmabuf, 1) => self.add(a.u32()?, Object::Params(vec![], LINEAR))?,
            (Object::Params(planes, modifier), 1) => {
                let fd = fds.pop_front().ok_or("a plane without its memory")?;
                let (_, offset, stride, high, low) = (a.u32()?, a.u32()?, a.u32()?, a.u32()?, a.u32()?);
                *modifier = u64::from(high) << 32 | u64::from(low);
                planes.push(Plane { fd, offset, stride });
            }
            (Object::Params(planes, modifier), op @ (2 | 3)) => {
                let (planes, modifier) = (std::mem::take(planes), *modifier);
                let id = if op == 3 { Some(a.u32()?) } else { None };
                let ((width, height), format) = (size(&mut a)?, a.u32()?);
                let Some(first) = planes.first() else { return fail("a buffer without planes") };
                if ![XRGB, ARGB].contains(&format) || first.stride < width * 4 {
                    return fail(format!("format {format:#x} with a stride of {} for {width} pixels", first.stride));
                }
                let (offset, stride) = (first.offset, first.stride);
                let made = self.add_buffer(id, Buffer { key: 0, width, height, offset, stride, format, memory: Arc::new(Memory::Dmabuf { planes, modifier }) })?;
                if id.is_none() {
                    event(&mut self.out, m.object, 0).u32(made);
                }
            }
            (Object::DecorationManager, 1) => {
                let id = a.u32()?;
                self.add(id, Object::Decoration)?;
                event(&mut self.out, id, 0).u32(SERVER_SIDE);
            }
            (Object::Decoration, 1 | 2) => drop(event(&mut self.out, m.object, 0).u32(SERVER_SIDE)),
            (Object::Pool(_), 1) => self.remove(m.object),
            (_, 0) => self.remove(m.object),
            (_, op) => return fail(format!("object {} has no request {op}", m.object)),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::split;

    struct Client {
        c: Compositor<u32>,
        fds: VecDeque<u32>,
    }

    type Sent = Vec<(u32, u16, Vec<u8>)>;

    impl Client {
        fn new(gpu: bool) -> Client {
            Client { c: Compositor::new(Output { width: 64, height: 32, fps: 120, gpu }, Arc::new(AtomicU64::new(1))), fds: VecDeque::new() }
        }

        fn ask(&mut self, object: u32, opcode: u16, body: &[u32]) -> Result<(), String> {
            let body: Vec<u8> = body.iter().flat_map(|w| w.to_ne_bytes()).collect();
            self.c.handle(Message { object, opcode, body: &body }, &mut self.fds)
        }

        fn say(&mut self, object: u32, opcode: u16, body: &[u32]) {
            self.ask(object, opcode, body).unwrap();
        }

        fn bind(&mut self, interface: &str, version: u32, id: u32) -> Result<(), String> {
            let name = GLOBALS.iter().position(|g| g.0 == interface).unwrap() as u32 + 1;
            let mut raw = Vec::new();
            event(&mut raw, 2, 0).u32(name).string(interface).u32(version).u32(id);
            let (m, _) = split(&raw).unwrap().unwrap();
            self.c.handle(m, &mut self.fds)
        }

        fn sent(&mut self) -> Sent {
            let all = std::mem::take(&mut self.c.out);
            let (mut b, mut list) = (&all[..], vec![]);
            while let Some((m, n)) = split(b).unwrap() {
                list.push((m.object, m.opcode, m.body.to_vec()));
                b = &b[n..];
            }
            list
        }

        // 2 registry, 3 compositor, 4 shm, 5 wm_base, 6 output, 7 viewporter, 8 presentation, 10 surface, 11 xdg_surface, 12 toplevel.
        fn window(gpu: bool) -> Client {
            let mut c = Client::new(gpu);
            c.say(1, 1, &[2]);
            for (i, id) in [("wl_compositor", 3), ("wl_shm", 4), ("xdg_wm_base", 5), ("wl_output", 6), ("wp_viewporter", 7), ("wp_presentation", 8)] {
                let version = GLOBALS.iter().find(|g| g.0 == i).unwrap().1;
                c.bind(i, version, id).unwrap();
            }
            c.say(3, 0, &[10]);
            c.say(5, 2, &[11, 10]);
            c.say(11, 1, &[12]);
            c.say(10, 6, &[]);
            c
        }

        fn shm_buffer(&mut self, pool: u32, id: u32, (w, h): (u32, u32)) {
            self.fds.push_back(pool);
            self.say(4, 0, &[pool, w * h * 4]);
            self.say(pool, 0, &[id, 0, w, h, w * 4, 1]);
            self.say(pool, 1, &[]);
        }

        fn draw(&mut self, buffer: u32, frame: u32) {
            self.say(10, 1, &[buffer, 0, 0]);
            self.say(10, 3, &[frame]);
            self.say(8, 1, &[10, frame + 1]);
            self.say(10, 6, &[]);
        }
    }

    fn words(b: &[u8]) -> Vec<u32> {
        b.chunks_exact(4).map(|w| u32::from_ne_bytes(w.try_into().unwrap())).collect()
    }

    fn is(list: &Sent, object: u32, opcode: u16) -> bool {
        list.iter().any(|m| (m.0, m.1) == (object, opcode))
    }

    #[test]
    fn dmabufs_are_only_offered_with_a_gpu() {
        for gpu in [false, true] {
            let mut c = Client::new(gpu);
            c.say(1, 1, &[2]);
            assert_eq!(c.sent().len(), GLOBALS.len() - usize::from(!gpu));
            assert_eq!(c.bind("zwp_linux_dmabuf_v1", 3, 9).is_ok(), gpu);
            let modifiers: Vec<Vec<u32>> = c.sent().iter().filter(|m| m.1 == 1).map(|m| words(&m.2)).collect();
            assert_eq!(modifiers.len(), if gpu { 4 } else { 0 });
            assert!(!gpu || modifiers[0] == [XRGB, 0, 0] && modifiers[2] == [XRGB, 0x00ff_ffff, 0xffff_ffff]);
        }
    }

    #[test]
    fn a_window_is_told_to_fill_the_output_and_what_rate_it_runs_at() {
        let mut c = Client::window(false);
        let sent = c.sent();
        let top = sent.iter().find(|m| (m.0, m.1) == (12, 0)).unwrap();
        assert_eq!(words(&top.2), [64, 32, 8, FULLSCREEN, ACTIVATED]);
        let mode = sent.iter().find(|m| (m.0, m.1) == (6, 1)).unwrap();
        assert_eq!(words(&mode.2), [3, 64, 32, 120_000]);
        assert!(is(&sent, 11, 0) && is(&sent, 10, 0));
        c.say(12, 11, &[0]);
        assert!(is(&c.sent(), 12, 0), "asking for fullscreen gets an answer");
    }

    #[test]
    fn a_drawn_page_becomes_a_picture_and_the_tick_answers_it() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (64, 32));
        c.sent();
        c.draw(21, 30);
        let p = c.c.pictures.pop_front().unwrap();
        assert_eq!((p.width, p.height, p.stride, p.format), (64, 32, 256, XRGB));
        assert!(matches!(&*p.memory, Memory::Shared(fd) if **fd == 20));
        assert!(c.c.waiting() && c.sent().is_empty(), "nothing before the tick, and the buffer is still held");
        c.c.tick(Duration::new(5, 7));
        assert!(!c.c.waiting());
        let sent = c.sent();
        assert_eq!(sent[0], (30, 0, 5000u32.to_ne_bytes().to_vec()));
        assert_eq!((sent[1].0, words(&sent[1].2)), (1, vec![30]), "the callback's id is free again");
        assert_eq!((sent[2].0, words(&sent[2].2)), (31, vec![0, 5, 7, 8_333_333, 0, 0, VSYNC]));
        c.c.release(p.key);
        assert_eq!(c.sent(), [(21, 0, vec![])]);
    }

    #[test]
    fn a_buffer_thats_gone_is_never_released() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (64, 32));
        c.draw(21, 30);
        let p = c.c.pictures.pop_front().unwrap();
        c.say(21, 0, &[]);
        c.sent();
        c.c.release(p.key);
        assert!(c.sent().is_empty());
    }

    #[test]
    fn a_larger_buffer_is_shown_through_its_crop() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (80, 40));
        c.say(7, 1, &[40, 10]);
        c.say(40, 1, &[0, 2 * 256, 64 * 256, 32 * 256]);
        c.draw(21, 30);
        let p = c.c.pictures.pop_front().unwrap();
        assert_eq!((p.width, p.height, p.offset, p.stride), (64, 32, 640, 320));
        c.say(40, 1, &[0, 20 * 256, 64 * 256, 32 * 256]);
        c.draw(21, 34);
        assert!(c.c.pictures.is_empty(), "a crop past the end is not read");
    }

    #[test]
    fn a_second_window_is_not_streamed_until_the_first_is_gone() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (64, 32));
        c.draw(21, 30);
        for (object, opcode, body) in [(3, 0, &[50][..]), (5, 2, &[51, 50]), (51, 1, &[52]), (50, 6, &[]), (50, 1, &[21, 0, 0]), (50, 6, &[])] {
            c.say(object, opcode, body);
        }
        assert_eq!(c.c.pictures.len(), 1);
        c.say(12, 0, &[]);
        c.say(50, 1, &[21, 0, 0]);
        c.say(50, 6, &[]);
        assert_eq!(c.c.pictures.len(), 2);
    }

    #[test]
    fn small_surfaces_are_given_back_and_left_out() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (1, 1));
        c.sent();
        c.draw(21, 30);
        assert!(c.c.pictures.is_empty());
        assert_eq!(c.sent(), [(21, 0, vec![])]);
    }

    #[test]
    fn a_window_made_again_on_the_same_surface_is_configured_again() {
        let mut c = Client::window(false);
        c.say(12, 0, &[]);
        c.say(11, 1, &[13]);
        c.sent();
        c.say(10, 6, &[]);
        assert!(is(&c.sent(), 13, 0));
    }

    #[test]
    fn a_new_size_reaches_the_window_and_only_pictures_of_it_are_shown() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (64, 32));
        c.sent();
        c.c.resize(Output { width: 48, height: 40, ..c.c.output });
        let sent = c.sent();
        let words_of = |object, opcode| words(&sent.iter().find(|m| (m.0, m.1) == (object, opcode)).unwrap().2);
        assert_eq!((&words_of(12, 0)[..2], &words_of(6, 1)[1..3]), (&[48, 40][..], &[48, 40][..]));
        assert!(is(&sent, 11, 0) && is(&sent, 6, 2) && !is(&sent, 10, 0), "it's on that screen already");
        c.draw(21, 30);
        assert!(c.c.pictures.is_empty());
        assert!(!c.c.replaced, "nothing was up yet");
        c.shm_buffer(22, 23, (48, 40));
        c.draw(23, 34);
        assert_eq!(c.c.pictures.pop_front().map(|p| (p.width, p.height)), Some((48, 40)));
    }

    #[test]
    fn a_picture_left_out_still_takes_the_place_of_the_last_one() {
        let mut c = Client::window(false);
        c.shm_buffer(20, 21, (64, 32));
        c.draw(21, 30);
        c.c.resize(Output { width: 48, height: 40, ..c.c.output });
        c.shm_buffer(22, 23, (64, 32));
        c.draw(23, 34);
        assert!(c.c.replaced && c.c.pictures.len() == 1);
        c.shm_buffer(24, 25, (48, 40));
        c.draw(25, 38);
        assert!(!c.c.replaced, "the new picture sends the old one back itself");
    }

    #[test]
    fn a_popup_is_sent_away() {
        let mut c = Client::window(false);
        c.say(3, 0, &[50]);
        c.say(5, 1, &[51]);
        c.say(5, 2, &[52, 50]);
        c.sent();
        c.say(52, 2, &[53, 11, 51]);
        assert_eq!(c.sent(), [(53, 1, vec![])]);
        c.say(50, 6, &[]);
        c.say(53, 0, &[]);
        c.say(52, 0, &[]);
        c.say(50, 0, &[]);
    }

    #[test]
    fn a_dmabuf_keeps_its_layout() {
        let mut c = Client::window(true);
        c.bind("zwp_linux_dmabuf_v1", 3, 9).unwrap();
        c.say(9, 1, &[60]);
        c.fds.push_back(77);
        c.say(60, 1, &[0, 0, 256, (IMPLICIT >> 32) as u32, IMPLICIT as u32]);
        c.say(60, 3, &[61, 64, 32, ARGB, 0]);
        c.say(60, 0, &[]);
        c.draw(61, 30);
        let p = c.c.pictures.pop_front().unwrap();
        assert!(matches!(&*p.memory, Memory::Dmabuf { planes, modifier: IMPLICIT } if planes[0].fd == 77));
        assert_eq!((p.format, p.stride), (ARGB, 256));
    }

    #[test]
    fn a_broken_client_is_refused_without_a_panic() {
        let mut c = Client::window(true);
        assert!(c.ask(99, 0, &[]).is_err());
        assert!(c.ask(3, 0, &[10]).is_err(), "an id twice");
        assert!(c.ask(4, 0, &[70, 100]).is_err(), "a pool without its fd");
        c.fds.push_back(1);
        c.say(4, 0, &[71, 100]);
        assert!(c.ask(71, 0, &[72, 0, u32::MAX, 32, 256, 1]).is_err());
        assert!(c.ask(71, 0, &[72, 0, 64, 32, 4, 1]).is_err());
        assert!(c.ask(10, 1, &[]).is_err());
        c.c.refuse(10, "no");
        assert!(is(&c.sent(), 1, 0));
    }
}
