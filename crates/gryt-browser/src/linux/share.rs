use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gryt_core::video_rate::{AutoSize, RateControl, STATS_EVERY, SenderDelay};
use gryt_core::video_wire::{Codec, Header};

use super::fd::Fd;
use super::server::{Drawn, Shared};
use super::{gpu, h264};
use crate::Stats;
use crate::compositor::{Memory, Picture};
use crate::control::{Control, Figures, LEAST_BITRATE, paced, quality, set_figures, worth_reopening};
use crate::nv12;

const STILL_FOR: Duration = Duration::from_millis(100);
// A page that stops moving is sent again a few times, so it sharpens up instead of staying as its last quick frame.
const STILL_FRAMES: u32 = 30;
const MAX_FAILURES: u32 = 30;

pub struct Job {
    pub track: u8,
    pub kbps: u32,
    pub size: (u32, u32),
    pub fps: u32,
    pub node: Option<PathBuf>,
    pub control: Arc<Control>,
    pub shared: Arc<Shared>,
}

#[derive(Default)]
struct Counters {
    sent: AtomicU64,
    bytes: AtomicU64,
    encode_us: AtomicU64,
    drawn_to_sent_us: AtomicU64,
}

pub struct Share {
    control: Arc<Control>,
    shared: Arc<Shared>,
    counters: Arc<Counters>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Share {
    pub fn start(job: Job, clock: impl Fn() -> u32 + Send + 'static, out: impl FnMut(Header, Vec<u8>) + Send + 'static) -> Share {
        let (control, shared, counters) = (job.control.clone(), job.shared.clone(), Arc::new(Counters::default()));
        let counts = counters.clone();
        let thread = std::thread::Builder::new().name("browser-share".into()).spawn(move || Sender::new(job, counts, clock, out).run()).ok();
        Share { control, shared, counters, thread }
    }

    pub fn stats(&self) -> Stats {
        stats(&self.counters, &self.shared)
    }

    pub fn running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

fn stats(c: &Counters, s: &Shared) -> Stats {
    Stats { drawn: s.drawn.load(Relaxed), skipped: s.skipped.load(Relaxed), sent: c.sent.load(Relaxed), bytes: c.bytes.load(Relaxed), encode_us: c.encode_us.load(Relaxed), drawn_to_sent_us: c.drawn_to_sent_us.load(Relaxed) }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

enum Encoder {
    Gpu(gpu::Encoder),
    Cpu(h264::Encoder, h264::Nv12),
}

struct Sender<C, O> {
    job: Job,
    counters: Arc<Counters>,
    clock: C,
    out: O,
    encoder: Option<Encoder>,
    kbps: u32,
    opened: Instant,
    frame: u16,
    threads: usize,
    own: SenderDelay,
    pace: u32,
    pixels: u32,
    shape: (u32, u32),
}

impl<C: Fn() -> u32, O: FnMut(Header, Vec<u8>)> Sender<C, O> {
    fn new(job: Job, counters: Arc<Counters>, clock: C, out: O) -> Self {
        let threads = std::thread::available_parallelism().map_or(1, usize::from).div_ceil(2).min(4);
        Sender { kbps: job.kbps, own: SenderDelay::default(), pace: job.fps, pixels: job.size.0 * job.size.1, shape: job.size, job, counters, clock, out, encoder: None, opened: Instant::now(), frame: 0, threads }
    }

    fn stats(&self) -> Stats {
        stats(&self.counters, &self.job.shared)
    }

    fn run(mut self) {
        let shared = self.job.shared.clone();
        let _turn = shared.turn.lock().unwrap_or_else(|e| e.into_inner());
        shared.offer_again();
        self.job.control.want_keyframe();
        let top = f64::from(self.job.kbps) * 1000.0;
        let mut rate = RateControl::new(top, LEAST_BITRATE.min(top), top);
        let mut auto = AutoSize::new(self.job.size.1, top);
        let mut sent_at = Instant::now();
        let (mut told, mut before) = (Instant::now(), self.stats());
        let (epoch, mut read, mut drawn_at, mut want, mut paused, mut failures, mut still) = (Instant::now(), Instant::now(), Instant::now(), self.kbps, false, 0, 0);
        while !self.job.control.stopped() && !shared.closing.load(Relaxed) {
            let due = Duration::from_secs(1) / self.pace.max(1);
            if self.pace < self.job.fps && sent_at.elapsed() < due {
                std::thread::sleep((due - sent_at.elapsed()).min(Duration::from_millis(20)));
                continue;
            }
            let drawn = shared.take(Duration::from_millis(20));
            if told.elapsed() >= Duration::from_secs(1) {
                let now = self.stats();
                let (width, height) = self.shape;
                set_figures(Figures { want, width, height, fps: self.pace, gpu: matches!(self.encoder, Some(Encoder::Gpu(_))), ..Figures::of(&before, &now, told.elapsed().as_secs_f64()) });
                (told, before) = (Instant::now(), now);
            }
            let control = self.job.control.clone();
            if read.elapsed() >= STATS_EVERY || control.heard() {
                read = Instant::now();
                let at = epoch.elapsed().as_secs_f64() * 1000.0;
                // What a viewer waits for includes the time spent encoding here, which says nothing about the connection.
                let own = self.own.take_ms();
                let viewer = control.report().map(|(loss, delay, rate)| (loss, (delay - own).max(0.0), rate));
                want = (rate.update(at, self.counters.bytes.load(Relaxed), viewer) / 1000.0) as u32;
                self.pace = paced(want, self.job.fps, self.pixels, quality());
                auto.update(at, f64::from(want) * 1000.0, rate.sent, self.job.fps);
            }
            if control.unwatched() {
                paused = true;
                if drawn.is_some() {
                    shared.offer_again();
                    std::thread::sleep(Duration::from_millis(20));
                }
                continue;
            }
            if std::mem::take(&mut paused) {
                control.want_keyframe();
            }
            if drawn.is_some() || control.keyframe_wanted() {
                still = STILL_FRAMES;
            }
            if drawn.is_some() {
                drawn_at = Instant::now();
            } else if still == 0 || self.encoder.is_none() || drawn_at.elapsed() < STILL_FOR {
                continue;
            } else {
                still -= 1;
            }
            let stamp = (self.clock)();
            let began = Instant::now();
            // The encoder shares its bits out over the full frame rate, so fewer frames each get more.
            let bits = want * self.job.fps / self.pace.max(1);
            let sent = self.one(drawn.as_ref(), bits, auto.height(), stamp);
            sent_at = began;
            self.own.frame(began.elapsed(), Instant::now());
            shared.done();
            self.counters.encode_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
            match sent {
                Ok(()) => failures = 0,
                Err(e) => {
                    failures += 1;
                    self.encoder = None;
                    control.want_keyframe();
                    if failures == 1 || failures == MAX_FAILURES {
                        eprintln!("screen   {e}");
                    }
                    if failures == MAX_FAILURES {
                        return;
                    }
                    shared.offer_again();
                    std::thread::sleep(STILL_FOR);
                }
            }
        }
    }

    fn one(&mut self, drawn: Option<&Drawn>, want: u32, height: u32, stamp: u32) -> Result<(), String> {
        if let Some(d) = drawn {
            self.pixels = d.picture.width * d.picture.height;
            self.shape = (d.picture.width, d.picture.height);
            match &*d.picture.memory {
                Memory::Dmabuf { .. } => self.on_gpu(&d.picture, want, height)?,
                Memory::Shared(fd) => self.on_cpu(&d.picture, fd, want)?,
            }
        }
        match self.encoder.as_mut() {
            Some(Encoder::Cpu(e, _)) if want != self.kbps => {
                e.set_kbps(want)?;
                self.kbps = want;
            }
            Some(Encoder::Gpu(e)) if worth_reopening(self.kbps, want, self.opened.elapsed()) => {
                e.reopen(want)?;
                self.opened_at(want);
            }
            _ => {}
        }
        let key = self.job.control.take_keyframe();
        let made = match self.encoder.as_mut() {
            Some(Encoder::Gpu(e)) => e.encode(key)?,
            Some(Encoder::Cpu(e, picture)) => e.encode(picture, key)?,
            None => return Ok(()),
        };
        if key && !made.iter().any(|e| e.keyframe) {
            self.job.control.want_keyframe();
        }
        for e in made {
            self.counters.sent.fetch_add(1, Relaxed);
            self.counters.bytes.fetch_add(e.data.len() as u64, Relaxed);
            let head = Header { keyframe: e.keyframe, track: self.job.track, codec: Codec::H264 as u8, frame: self.frame, piece: 0, pieces: 1, layer: 0, timestamp: stamp };
            self.frame = self.frame.wrapping_add(1);
            (self.out)(head, e.data);
        }
        if let Some(d) = drawn {
            self.counters.drawn_to_sent_us.fetch_add(d.at.elapsed().as_micros() as u64, Relaxed);
        }
        Ok(())
    }

    fn opened_at(&mut self, kbps: u32) {
        (self.kbps, self.opened) = (kbps, Instant::now());
        self.job.control.want_keyframe();
    }

    fn on_gpu(&mut self, p: &Picture<Fd>, want: u32, height: u32) -> Result<(), String> {
        let node = self.job.node.clone().ok_or("the page is on a GPU this isn't using")?;
        let height = height.min(p.height) & !1;
        let width = (u64::from(p.width) * u64::from(height) / u64::from(p.height)) as u32 & !1;
        let shape = gpu::Shape { from: (p.width, p.height), format: p.format, to: (width.max(2), height.max(2)) };
        if !matches!(&self.encoder, Some(Encoder::Gpu(e)) if e.shape() == shape) {
            println!("screen   encoding {}x{} on the GPU", shape.to.0, shape.to.1);
            self.encoder = Some(Encoder::Gpu(gpu::Encoder::open(&node, shape, self.job.fps, want)?));
            self.opened_at(want);
        }
        let Some(Encoder::Gpu(e)) = self.encoder.as_mut() else { return Ok(()) };
        e.show(p)
    }

    fn on_cpu(&mut self, p: &Picture<Fd>, fd: &Fd, want: u32) -> Result<(), String> {
        let bytes = fd.bytes().and_then(|b| b.get(p.offset as usize..)).ok_or("the page's memory can't be read")?;
        let data = nv12::from_bgrx(p.width as usize, p.height as usize, p.stride as usize, bytes, self.threads).ok_or("the page's picture is cut short")?;
        let picture = h264::Nv12 { width: p.width, height: p.height, data };
        match self.encoder.as_mut() {
            Some(Encoder::Cpu(e, old)) if e.size() == (p.width, p.height) => *old = picture,
            _ => {
                self.encoder = Some(Encoder::Cpu(h264::Encoder::new(p.width, p.height, self.job.fps, want)?, picture));
                self.opened_at(want);
            }
        }
        Ok(())
    }
}
