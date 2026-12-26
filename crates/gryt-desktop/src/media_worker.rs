use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::process::{ChildStdout, Command};
use std::time::{Duration, Instant};

use crate::picture_worker::{own_command, Worker};

pub const FLAG: &str = "--play-media";
const MAX_SOURCE: usize = 64 * 1024;
const MAX_PIXELS: u32 = 1920 * 1088;
const FRAME_GAP: Duration = Duration::from_millis(33);
const STATE_GAP: Duration = Duration::from_millis(100);
const LOOP_GAP: Duration = Duration::from_millis(500);
const HANG: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct State {
    status: Status,
    playing: bool,
    time: f64,
    duration: f64,
    buffered: f64,
}

const LOADING: State = State { status: Status::Loading, playing: false, time: 0.0, duration: 0.0, buffered: 0.0 };

#[derive(Debug, PartialEq)]
enum Up {
    State(State),
    Frame(u32, u32, Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Down {
    Play,
    Pause,
    Seek(f64),
    Rate(f64),
    Volume(f64),
    Muted(bool),
    Loop(bool),
}

fn f64_at(b: &[u8]) -> f64 {
    f64::from_le_bytes(b[..8].try_into().expect("8 bytes"))
}

fn write_open(out: &mut impl Write, source: &str, video: bool) -> std::io::Result<()> {
    out.write_all(&(source.len() as u32).to_le_bytes())?;
    out.write_all(&[video as u8])?;
    out.write_all(source.as_bytes())?;
    out.flush()
}

fn read_open(input: &mut impl Read) -> Option<(String, bool)> {
    let mut head = [0u8; 5];
    input.read_exact(&mut head).ok()?;
    let len = u32::from_le_bytes(head[..4].try_into().expect("4 bytes")) as usize;
    if len > MAX_SOURCE {
        return None;
    }
    let mut source = vec![0; len];
    input.read_exact(&mut source).ok()?;
    Some((String::from_utf8(source).ok()?, head[4] == 1))
}

fn write_down(out: &mut impl Write, d: Down) -> std::io::Result<()> {
    let (op, v) = match d {
        Down::Play => (1, 0.0),
        Down::Pause => (2, 0.0),
        Down::Seek(t) => (3, t),
        Down::Rate(r) => (4, r),
        Down::Volume(v) => (5, v),
        Down::Muted(m) => (6, m as u8 as f64),
        Down::Loop(on) => (7, on as u8 as f64),
    };
    let mut b = [0u8; 9];
    b[0] = op;
    b[1..].copy_from_slice(&v.to_le_bytes());
    out.write_all(&b)?;
    out.flush()
}

fn read_down(input: &mut impl Read) -> std::io::Result<Down> {
    let mut b = [0u8; 9];
    input.read_exact(&mut b)?;
    let v = f64_at(&b[1..]);
    let v = if v.is_finite() { v } else { 0.0 };
    Ok(match b[0] {
        1 => Down::Play,
        2 => Down::Pause,
        3 => Down::Seek(v.max(0.0)),
        4 => Down::Rate(v.clamp(0.25, 4.0)),
        5 => Down::Volume(v.clamp(0.0, 1.0)),
        6 => Down::Muted(v != 0.0),
        7 => Down::Loop(v != 0.0),
        _ => return Err(std::io::ErrorKind::InvalidData.into()),
    })
}

fn write_up(out: &mut impl Write, up: &Up) -> std::io::Result<()> {
    match up {
        Up::State(s) => {
            let status = match s.status {
                Status::Loading => 0,
                Status::Ready => 1,
                Status::Failed => 2,
            };
            out.write_all(&[0, status, s.playing as u8])?;
            for v in [s.time, s.duration, s.buffered] {
                out.write_all(&v.to_le_bytes())?;
            }
        }
        Up::Frame(w, h, bgra) => {
            out.write_all(&[1])?;
            out.write_all(&w.to_le_bytes())?;
            out.write_all(&h.to_le_bytes())?;
            out.write_all(bgra)?;
        }
    }
    out.flush()
}

fn read_up(input: &mut impl Read) -> std::io::Result<Up> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut tag = [0u8; 1];
    input.read_exact(&mut tag)?;
    match tag[0] {
        0 => {
            let mut b = [0u8; 26];
            input.read_exact(&mut b)?;
            let status = match b[0] {
                0 => Status::Loading,
                1 => Status::Ready,
                _ => Status::Failed,
            };
            let finite = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
            Ok(Up::State(State { status, playing: b[1] == 1, time: finite(f64_at(&b[2..])), duration: finite(f64_at(&b[10..])), buffered: finite(f64_at(&b[18..])) }))
        }
        1 => {
            let mut b = [0u8; 8];
            input.read_exact(&mut b)?;
            let (w, h) = (u32::from_le_bytes(b[..4].try_into().expect("4")), u32::from_le_bytes(b[4..].try_into().expect("4")));
            if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS as u64 {
                return Err(bad());
            }
            let mut bgra = vec![0; w as usize * h as usize * 4];
            input.read_exact(&mut bgra)?;
            Ok(Up::Frame(w, h, bgra))
        }
        _ => Err(bad()),
    }
}

// Every k-th pixel of every k-th row, with the smallest k that fits MAX_PIXELS.
fn shrink(w: u32, h: u32, bgra: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let k = (1..).find(|k| (w / k) as u64 * (h / k) as u64 <= MAX_PIXELS as u64).expect("some k fits");
    if k == 1 {
        return (w, h, bgra);
    }
    let (nw, nh) = (w / k, h / k);
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        let row = (y * k * w * 4) as usize;
        for x in 0..nw {
            let at = row + (x * k * 4) as usize;
            out.extend_from_slice(&bgra[at..at + 4]);
        }
    }
    (nw, nh, out)
}

#[cfg(target_os = "macos")]
use crate::avplayer::{Player as Engine, Status as EngineStatus};
#[cfg(target_os = "linux")]
use crate::mpv_player::{Player as Engine, Status as EngineStatus};
#[cfg(windows)]
use crate::mf_player::{Player as Engine, Status as EngineStatus};

#[cfg(target_os = "macos")]
fn open_engine(source: &str, video: bool) -> Option<Engine> {
    if video { Engine::open_bgra(source) } else { Engine::open(source, false) }
}

#[cfg(not(target_os = "macos"))]
fn open_engine(source: &str, video: bool) -> Option<Engine> {
    Engine::open(source, video)
}

#[cfg(not(target_os = "macos"))]
fn pump(wait: Duration) {
    std::thread::sleep(wait);
}

#[cfg(target_os = "macos")]
fn pump(wait: Duration) {
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const std::ffi::c_void;
        fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, seconds: f64, return_after_source: u8) -> i32;
    }
    // SAFETY: runs this thread's run loop for a moment; it returns 1 at once when the loop has nothing to wait on.
    let ran = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, wait.as_secs_f64(), 1) };
    if ran == 1 {
        std::thread::sleep(wait);
    }
}

fn ended(s: &State) -> bool {
    !s.playing && s.duration > 0.0 && s.time >= s.duration - 0.05
}

fn state_of(p: &Engine) -> State {
    let status = match p.status() {
        EngineStatus::Loading => Status::Loading,
        EngineStatus::Ready => Status::Ready,
        EngineStatus::Failed => Status::Failed,
    };
    State { status, playing: p.playing(), time: p.time(), duration: p.duration(), buffered: p.buffered_end() }
}

// The child: one open message, then commands until stdin closes; frames and state go up at a capped rate.
fn run(mut input: impl Read + Send + 'static, out: &mut impl Write) {
    let Some((source, video)) = read_open(&mut input) else { return };
    let Some(engine) = open_engine(&source, video) else {
        let _ = write_up(out, &Up::State(State { status: Status::Failed, ..LOADING }));
        return;
    };
    let (tx, commands) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(d) = read_down(&mut input) {
            if tx.send(d).is_err() {
                break;
            }
        }
    });
    let (mut volume, mut muted, mut looping) = (1.0, false, false);
    let mut looped = Instant::now() - LOOP_GAP;
    let (mut framed, mut told) = (Instant::now() - FRAME_GAP, Instant::now() - STATE_GAP);
    loop {
        pump(Duration::from_millis(5));
        loop {
            match commands.try_recv() {
                Ok(Down::Play) => engine.play(),
                Ok(Down::Pause) => engine.pause(),
                Ok(Down::Seek(t)) => engine.seek(t),
                Ok(Down::Rate(r)) => engine.set_rate(r),
                Ok(Down::Volume(v)) => volume = v,
                Ok(Down::Muted(m)) => muted = m,
                Ok(Down::Loop(on)) => {
                    looping = on;
                    #[cfg(windows)]
                    engine.set_loop(on);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
            engine.set_volume(volume as f32, muted);
        }
        let now = Instant::now();
        // An engine can say it ended until a seek lands, so a second seek waits.
        if looping && now - looped >= LOOP_GAP && ended(&state_of(&engine)) {
            engine.seek(0.0);
            engine.play();
            looped = now;
        }
        if now - framed >= FRAME_GAP {
            if let Some((w, h, bgra)) = engine.frame_bgra() {
                let (w, h, bgra) = shrink(w, h, bgra);
                if write_up(out, &Up::Frame(w, h, bgra)).is_err() {
                    return;
                }
                framed = now;
            }
        }
        if now - told >= STATE_GAP {
            let s = state_of(&engine);
            if write_up(out, &Up::State(State { playing: s.playing || (looping && ended(&s)), ..s })).is_err() {
                return;
            }
            told = now;
        }
    }
}

pub fn serve() -> ! {
    run(std::io::stdin(), &mut std::io::BufWriter::new(std::io::stdout().lock()));
    std::process::exit(0);
}

// Plays an attachment in a child process, so a hostile file can crash or hang only that process.
pub struct Player {
    worker: RefCell<Worker<Up>>,
    state: Cell<State>,
    frame: RefCell<Option<(u32, u32, Vec<u8>)>>,
    heard: Cell<Instant>,
    dead: Cell<bool>,
}

impl Player {
    pub fn open(source: &str, video: bool) -> Option<Player> {
        Self::spawn(own_command(FLAG)?, source, video)
    }

    pub fn open_bgra(source: &str) -> Option<Player> {
        Self::open(source, true)
    }

    fn spawn(cmd: Command, source: &str, video: bool) -> Option<Player> {
        if source.len() > MAX_SOURCE {
            return None;
        }
        let mut worker = Worker::spawn(cmd, read_up as fn(&mut ChildStdout) -> _).map_err(|e| eprintln!("media    player: {e}")).ok()?;
        write_open(&mut worker.stdin, source, video).ok()?;
        Some(Player { worker: RefCell::new(worker), state: Cell::new(LOADING), frame: RefCell::new(None), heard: Cell::new(Instant::now()), dead: Cell::new(false) })
    }

    // Takes what the child sent since the last call; a closed pipe, a bad message or HANG of silence ends it.
    fn drain(&self) {
        if self.dead.get() {
            return;
        }
        loop {
            let got = self.worker.borrow().answers.try_recv();
            match got {
                Ok(Ok(Up::State(s))) => {
                    self.state.set(s);
                    if s.status == Status::Failed {
                        return self.stop();
                    }
                }
                Ok(Ok(Up::Frame(w, h, bgra))) => *self.frame.borrow_mut() = Some((w, h, bgra)),
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => return self.die(),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
            self.heard.set(Instant::now());
        }
        if self.heard.get().elapsed() > HANG {
            self.die();
        }
    }

    fn die(&self) {
        if !self.dead.get() {
            eprintln!("media    player crashed or stopped answering");
        }
        self.stop();
    }

    // A child whose engine failed has nothing left to do, so it goes rather than idling until the row unmounts.
    fn stop(&self) {
        if !self.dead.replace(true) {
            let _ = self.worker.borrow_mut().child.kill();
        }
    }

    // Draining first unblocks a child stuck writing to a full channel, so the command reaches it.
    fn send(&self, d: Down) {
        self.drain();
        if !self.dead.get() && write_down(&mut self.worker.borrow_mut().stdin, d).is_err() {
            self.die();
        }
    }

    pub fn status(&self) -> Status {
        self.drain();
        if self.dead.get() { Status::Failed } else { self.state.get().status }
    }

    pub fn play(&self) {
        self.send(Down::Play);
        self.state.set(State { playing: true, ..self.state.get() });
    }

    pub fn pause(&self) {
        self.send(Down::Pause);
        self.state.set(State { playing: false, ..self.state.get() });
    }

    pub fn playing(&self) -> bool {
        self.drain();
        !self.dead.get() && self.state.get().playing
    }

    pub fn seek(&self, to: f64) {
        self.send(Down::Seek(to));
        self.state.set(State { time: to.max(0.0), ..self.state.get() });
    }

    pub fn set_loop(&self, on: bool) {
        self.send(Down::Loop(on));
    }

    pub fn set_rate(&self, rate: f64) {
        self.send(Down::Rate(rate));
    }

    pub fn set_volume(&self, volume: f32, muted: bool) {
        self.send(Down::Volume(volume.into()));
        self.send(Down::Muted(muted));
    }

    pub fn time(&self) -> f64 {
        self.drain();
        self.state.get().time
    }

    pub fn duration(&self) -> f64 {
        self.drain();
        self.state.get().duration
    }

    pub fn buffered_end(&self) -> f64 {
        self.drain();
        self.state.get().buffered
    }

    pub fn frame_bgra(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.drain();
        self.frame.borrow_mut().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_out_of_range_values_are_clamped() {
        let mut wire = Vec::new();
        write_open(&mut wire, "/tmp/clip.mp4", true).unwrap();
        for d in [Down::Play, Down::Seek(12.5), Down::Seek(-3.0), Down::Rate(100.0), Down::Volume(f64::NAN), Down::Muted(true), Down::Loop(true), Down::Pause] {
            write_down(&mut wire, d).unwrap();
        }
        let mut r = std::io::Cursor::new(wire);
        assert_eq!(read_open(&mut r), Some(("/tmp/clip.mp4".to_string(), true)));
        let got: Vec<Down> = std::iter::from_fn(|| read_down(&mut r).ok()).collect();
        assert_eq!(got, [Down::Play, Down::Seek(12.5), Down::Seek(0.0), Down::Rate(4.0), Down::Volume(0.0), Down::Muted(true), Down::Loop(true), Down::Pause]);

        let state = State { status: Status::Ready, playing: true, time: 1.5, duration: 9.0, buffered: 4.0 };
        let mut wire = Vec::new();
        write_up(&mut wire, &Up::State(state)).unwrap();
        write_up(&mut wire, &Up::Frame(2, 1, vec![7; 8])).unwrap();
        let mut r = std::io::Cursor::new(wire);
        assert_eq!(read_up(&mut r).unwrap(), Up::State(state));
        assert_eq!(read_up(&mut r).unwrap(), Up::Frame(2, 1, vec![7; 8]));
        assert!(read_up(&mut r).is_err());
    }

    #[test]
    fn an_oversized_frame_or_source_is_refused_before_allocating() {
        let mut wire = vec![1];
        wire.extend_from_slice(&3840u32.to_le_bytes());
        wire.extend_from_slice(&2160u32.to_le_bytes());
        assert!(read_up(&mut std::io::Cursor::new(wire)).is_err());

        let mut wire = (MAX_SOURCE as u32 + 1).to_le_bytes().to_vec();
        wire.push(1);
        assert_eq!(read_open(&mut std::io::Cursor::new(wire)), None);
    }

    #[test]
    fn a_big_frame_is_shrunk_to_fit() {
        let (w, h, px) = shrink(3840, 2160, vec![1; 3840 * 2160 * 4]);
        assert_eq!((w, h, px.len()), (1920, 1080, 1920 * 1080 * 4));
        assert_eq!(shrink(640, 360, vec![0; 640 * 360 * 4]).0, 640);
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_crashes_or_hangs_fails_the_player() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        };
        let crashing = Player::spawn(sh("head -c 5 >/dev/null; kill -9 $$"), "x", true).unwrap();
        let started = Instant::now();
        while crashing.status() != Status::Failed && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(crashing.status(), Status::Failed);

        let hanging = Player::spawn(sh("exec sleep 30"), "x", true).unwrap();
        assert_eq!(hanging.status(), Status::Loading);
        hanging.heard.set(Instant::now() - HANG - Duration::from_secs(1));
        assert_eq!(hanging.status(), Status::Failed);
        let pid = hanging.worker.borrow().child.id();
        drop(hanging);
        assert!(!Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap().success(), "the hung child was killed");
    }

    #[cfg(unix)]
    #[test]
    fn a_child_whose_engine_failed_is_stopped() {
        let mut c = Command::new("sh");
        c.args(["-c", r"printf '\000\002\000'; head -c 24 /dev/zero; exec sleep 30"]);
        let failed = Player::spawn(c, "x", true).unwrap();
        let started = Instant::now();
        while failed.status() != Status::Failed && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(failed.worker.borrow_mut().child.try_wait().unwrap().is_some(), "the child was killed");
    }
}
