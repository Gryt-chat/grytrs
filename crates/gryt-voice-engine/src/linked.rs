use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use base64::Engine as _;

#[repr(C)]
#[derive(Clone, Copy)]
struct Effects {
    volume: f64,
    gate_threshold: f64,
    gate_release_ms: f64,
    gate_smoothing: f64,
    auto_gain: c_int,
    auto_gain_target_db: f64,
    compressor: c_int,
    compressor_amount: f64,
    limiter: c_int,
}

#[repr(C)]
struct Voice {
    _opaque: [u8; 0],
}

type DeviceFn = extern "C" fn(*mut c_void, c_int, *const c_char);

unsafe extern "C" {
    fn gv_voice_start(addrs: *const *const c_char, n: c_int, session: u32, key: *const u8, effects: *const Effects, period: c_uint, ws_url: *const c_char) -> *mut Voice;
    fn gv_voice_stop(v: *mut Voice);
    fn gv_voice_monitor(effects: *const Effects, period: c_uint, hear: c_int) -> *mut Voice;
    fn gv_voice_mic_input(v: *mut Voice, raw_db: *mut f32, gate_level: *mut f32);
    fn gv_voice_use_devices(v: *mut Voice, capture: *const c_char, playback: *const c_char) -> c_int;
    fn gv_voice_set_sending(v: *mut Voice, on: c_int);
    fn gv_voice_set_output_gain(v: *mut Voice, gain: f32);
    fn gv_voice_set_effects(v: *mut Voice, effects: *const Effects);
    fn gv_voice_set_bitrate(v: *mut Voice, bitrate: c_int);
    fn gv_voice_route(v: *const Voice) -> c_int;
    fn gv_voice_speaking(v: *mut Voice, ids: *mut u32, max: c_int) -> c_int;
    fn gv_voice_set_gains(v: *mut Voice, ids: *const u32, gains: *const f32, n: c_int);
    fn gv_voice_film(v: *mut Voice, id: u32, opus: *const u8, len: usize) -> c_int;
    fn gv_voice_queue(v: *mut Voice, bytes: *const u8, len: usize) -> c_int;
    fn gv_voice_levels(v: *mut Voice, ids: *mut u32, db: *mut f32, max: c_int, mic_db: *mut f32, mic_speaking: *mut c_int) -> c_int;
    fn gv_voice_buffered(v: *mut Voice, ids: *mut u32, ms: *mut f32, max: c_int) -> c_int;
    fn gv_voice_rtt(v: *mut Voice, ids: *mut u32, ms: *mut f32, max: c_int) -> c_int;
    fn gv_voice_concealed(v: *mut Voice, ids: *mut u32, frames: *mut u32, max: c_int) -> c_int;
    fn gv_device_list(each: DeviceFn, user: *mut c_void) -> c_int;
}

#[cfg(gryt_voice_ios_session)]
unsafe extern "C" {
    fn gv_ios_session_managed(on: c_int);
}

const MAX_ADDRS: usize = 8;
const MAX_IDS: usize = 64;
const SENDER_AND_HEADER_BYTES: usize = 4 + 8;
const QUEUE_BYTES: usize = 4 + 8 + 1275;

struct State {
    voice: *mut Voice,
    monitor: *mut Voice,
    hearing: bool,
    effects: Effects,
    bitrate: i32,
    mic: String,
    speaker: String,
}

// SAFETY: the gv_voice handles are only touched with the State mutex held, as the helper does with its lock.
unsafe impl Send for State {}

type Emit = Box<dyn FnMut(&str) + Send>;

struct Output {
    emit: Option<Emit>,
    pending: std::collections::VecDeque<String>,
}

struct Inner {
    state: Mutex<State>,
    output: Mutex<Output>,
    quit: AtomicBool,
}

pub struct Engine {
    inner: Arc<Inner>,
    reporter: Option<(JoinHandle<()>, Mutex<Receiver<()>>)>,
}

const REPORTER_WAIT: Duration = Duration::from_secs(1);

fn int<T: std::str::FromStr + Default>(s: &str) -> T {
    s.trim().parse().unwrap_or_default()
}

fn finite_db(db: f32) -> f32 {
    if db.is_finite() { db } else { -120.0 }
}

fn joined(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let s: String = s.split('=').next()?.chars().map(|c| match c {
        '-' => '+',
        '_' => '/',
        c => c,
    }).collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(s).ok()
}

fn c_name(name: &str) -> Option<CString> {
    (!name.is_empty()).then(|| CString::new(name).ok()).flatten()
}

fn ptr(name: &Option<CString>) -> *const c_char {
    name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr())
}

extern "C" fn each_device(user: *mut c_void, capture: c_int, name: *const c_char) {
    let found = unsafe { &mut *(user as *mut Vec<(bool, String)>) };
    found.push((capture != 0, unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned()));
}

impl State {
    fn active(&self) -> *mut Voice {
        if self.voice.is_null() { self.monitor } else { self.voice }
    }

    fn use_devices(&self, v: *mut Voice) {
        let (mic, speaker) = (c_name(&self.mic), c_name(&self.speaker));
        unsafe { gv_voice_use_devices(v, ptr(&mic), ptr(&speaker)) };
    }

    fn stop(&mut self) {
        for v in [&mut self.voice, &mut self.monitor] {
            if !v.is_null() {
                unsafe { gv_voice_stop(*v) };
                *v = std::ptr::null_mut();
            }
        }
    }

    fn start(&mut self, rest: &str) -> String {
        let mut words = rest.split(' ').filter(|w| !w.is_empty());
        let (session, key, period) = (words.next(), words.next(), words.next());
        let (mut addrs, mut ws) = (Vec::new(), None);
        for w in words {
            if w.starts_with("ws://") || w.starts_with("wss://") {
                ws = CString::new(w).ok();
            } else if addrs.len() < MAX_ADDRS {
                addrs.extend(CString::new(w).ok());
            }
        }
        if !self.hearing {
            self.stop();
        } else if !self.voice.is_null() {
            unsafe { gv_voice_stop(self.voice) };
            self.voice = std::ptr::null_mut();
        }
        let key = key.and_then(unbase64).filter(|k| k.len() == 32);
        if let (Some(session), Some(key), Some(period), false) = (session, key, period, addrs.is_empty()) {
            let ptrs: Vec<*const c_char> = addrs.iter().map(|a| a.as_ptr()).collect();
            self.voice = unsafe { gv_voice_start(ptrs.as_ptr(), ptrs.len() as c_int, int(session), key.as_ptr(), &self.effects, int(period), ptr(&ws)) };
        }
        if !self.voice.is_null() && self.bitrate > 0 {
            unsafe { gv_voice_set_bitrate(self.voice, self.bitrate) };
        }
        if !self.voice.is_null() && !(self.mic.is_empty() && self.speaker.is_empty()) {
            self.use_devices(self.voice);
        }
        format!("started {}", u8::from(!self.voice.is_null()))
    }

    fn effects(&mut self, rest: &str) {
        let v: Vec<f64> = rest.split(' ').filter(|w| !w.is_empty()).take(9).map(|w| w.parse().unwrap_or(0.0)).collect();
        let [volume, gate_threshold, gate_release_ms, gate_smoothing, auto_gain, auto_gain_target_db, compressor, compressor_amount, limiter] = v[..] else { return };
        self.effects = Effects { volume, gate_threshold, gate_release_ms, gate_smoothing, auto_gain: auto_gain as c_int, auto_gain_target_db, compressor: compressor as c_int, compressor_amount, limiter: limiter as c_int };
        for v in [self.voice, self.monitor].into_iter().filter(|v| !v.is_null()) {
            unsafe { gv_voice_set_effects(v, &self.effects) };
        }
    }

    fn monitoring(&mut self, mode: i32) {
        if !self.monitor.is_null() {
            unsafe { gv_voice_stop(self.monitor) };
            self.monitor = std::ptr::null_mut();
        }
        self.hearing = false;
        // In a call only a test you hear runs; the client stops sending meanwhile.
        if mode <= 0 || (!self.voice.is_null() && mode != 2) {
            return;
        }
        self.monitor = unsafe { gv_voice_monitor(&self.effects, 120, c_int::from(mode == 2)) };
        self.hearing = !self.monitor.is_null() && mode == 2;
        if !self.monitor.is_null() && !(self.mic.is_empty() && self.speaker.is_empty()) {
            self.use_devices(self.monitor);
        }
    }

    fn gains(&self, rest: &str) {
        let (ids, gains): (Vec<u32>, Vec<f32>) =
            rest.split(' ').filter_map(|w| w.split_once('=')).map(|(id, g)| (int::<u32>(id), g.parse().unwrap_or(0.0))).take(MAX_IDS).unzip();
        if !self.voice.is_null() {
            unsafe { gv_voice_set_gains(self.voice, ids.as_ptr(), gains.as_ptr(), ids.len() as c_int) };
        }
    }

    fn choose(&mut self, speaker: bool, name: &str) {
        *if speaker { &mut self.speaker } else { &mut self.mic } = name.to_string();
        for v in [self.voice, self.monitor].into_iter().filter(|v| !v.is_null()) {
            self.use_devices(v);
        }
    }

    fn command(&mut self, line: &str, out: &mut Vec<String>) {
        let line = line.split(['\r', '\n']).next().unwrap_or("");
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (voice, active) = (self.voice, self.active());
        match cmd {
            "start" => out.push(self.start(rest)),
            "stop" if !voice.is_null() => {
                unsafe { gv_voice_stop(voice) };
                self.voice = std::ptr::null_mut();
            }
            "sending" if !voice.is_null() => unsafe { gv_voice_set_sending(voice, int(rest)) },
            "output" if !active.is_null() => unsafe { gv_voice_set_output_gain(active, rest.trim().parse().unwrap_or(0.0)) },
            "effects" => self.effects(rest),
            "monitor" => self.monitoring(int(rest)),
            "bitrate" => {
                self.bitrate = int(rest);
                if !voice.is_null() && self.bitrate > 0 {
                    unsafe { gv_voice_set_bitrate(voice, self.bitrate) };
                }
            }
            "gains" => self.gains(rest),
            "devices" => {
                let mut found: Vec<(bool, String)> = Vec::new();
                let n = unsafe { gv_device_list(each_device, &mut found as *mut _ as *mut c_void) };
                out.extend(found.iter().map(|(capture, name)| format!("device {} {name}", if *capture { "capture" } else { "playback" })));
                out.push(format!("devices {n}"));
            }
            #[cfg(gryt_voice_ios_session)]
            "session" => unsafe { gv_ios_session_managed(c_int::from(rest.trim() == "system")) },
            "mic" => self.choose(false, rest),
            "speaker" => self.choose(true, rest),
            "share" => out.push("share 0".into()),
            "film" if !active.is_null() => {
                let (id, packet) = rest.split_once(' ').unwrap_or((rest, ""));
                let packet = unbase64(packet).unwrap_or_default();
                unsafe { gv_voice_film(active, int(id), packet.as_ptr(), packet.len()) };
            }
            "play" => {
                if let Some(packet) = unbase64(rest).filter(|p| p.len() > SENDER_AND_HEADER_BYTES && p.len() <= QUEUE_BYTES)
                    && !active.is_null()
                {
                    unsafe { gv_voice_queue(active, packet.as_ptr(), packet.len()) };
                }
            }
            _ => {}
        }
    }

    fn report(&self) -> Option<String> {
        let v = self.active();
        if v.is_null() {
            return None;
        }
        let (mut ids, mut speaking, mut frames) = ([0u32; MAX_IDS], [0u32; MAX_IDS], [0u32; MAX_IDS]);
        let (mut db, mut ms) = ([0f32; MAX_IDS], [0f32; MAX_IDS]);
        let (mut mic, mut mic_speaking, mut raw_db, mut gate) = (0f32, 0 as c_int, 0f32, 0f32);
        let max = MAX_IDS as c_int;
        let mut r = String::new();
        let nl = unsafe { gv_voice_levels(v, ids.as_mut_ptr(), db.as_mut_ptr(), max, &mut mic, &mut mic_speaking) } as usize;
        let _ = write!(r, "r {} {:.1} {} l={}", unsafe { gv_voice_route(v) }, finite_db(mic), mic_speaking, joined((0..nl).map(|i| format!("{}:{:.1}", ids[i], finite_db(db[i])))));
        let nb = unsafe { gv_voice_buffered(v, ids.as_mut_ptr(), ms.as_mut_ptr(), max) } as usize;
        let _ = write!(r, " b={}", joined((0..nb).map(|i| format!("{}:{:.1}", ids[i], ms[i]))));
        let ns = unsafe { gv_voice_speaking(v, speaking.as_mut_ptr(), max) } as usize;
        let _ = write!(r, " s={}", joined((0..ns).map(|i| speaking[i].to_string())));
        let nt = unsafe { gv_voice_rtt(v, ids.as_mut_ptr(), ms.as_mut_ptr(), max) } as usize;
        let _ = write!(r, " t={}", joined((0..nt).map(|i| format!("{}:{:.1}", ids[i], ms[i]))));
        unsafe { gv_voice_mic_input(v, &mut raw_db, &mut gate) };
        let _ = write!(r, " w={:.1} g={:.1}", finite_db(raw_db), gate);
        let nc = unsafe { gv_voice_concealed(v, ids.as_mut_ptr(), frames.as_mut_ptr(), max) } as usize;
        let _ = write!(r, " c={}", joined((0..nc).map(|i| format!("{}:{}", ids[i], frames[i]))));
        Some(r)
    }
}

impl Inner {
    fn update(&self, work: impl FnOnce(&mut State, &mut Vec<String>)) {
        let mut state = self.state.lock().unwrap();
        let mut lines = Vec::new();
        work(&mut state, &mut lines);
        if lines.is_empty() {
            return;
        }
        let mut output = self.output.lock().unwrap();
        output.pending.extend(lines);
        drop(state);
        let Some(mut emit) = output.emit.take() else { return };
        while let Some(line) = output.pending.pop_front() {
            drop(output);
            emit(&line);
            output = self.output.lock().unwrap();
        }
        output.emit = Some(emit);
    }
}

impl Engine {
    pub fn new(on_line: impl FnMut(&str) + Send + 'static) -> Option<Self> {
        let state = State {
            voice: std::ptr::null_mut(),
            monitor: std::ptr::null_mut(),
            hearing: false,
            effects: Effects { volume: 100.0, gate_threshold: 0.0, gate_release_ms: 200.0, gate_smoothing: 0.8, auto_gain: 0, auto_gain_target_db: -20.0, compressor: 0, compressor_amount: 50.0, limiter: 0 },
            bitrate: 0,
            mic: String::new(),
            speaker: String::new(),
        };
        let inner = Arc::new(Inner { state: Mutex::new(state), output: Mutex::new(Output { emit: Some(Box::new(on_line)), pending: Default::default() }), quit: AtomicBool::new(false) });
        let looping = inner.clone();
        let (gone, gone_rx) = std::sync::mpsc::channel::<()>();
        let reporter = std::thread::spawn(move || {
            let _gone = gone;
            while !looping.quit.load(Ordering::Relaxed) {
                looping.update(|state, out| out.extend(state.report()));
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        Some(Self { inner, reporter: Some((reporter, Mutex::new(gone_rx))) })
    }

    pub fn command(&self, line: &str) {
        self.inner.update(|state, out| state.command(line, out));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.inner.quit.store(true, Ordering::Relaxed);
        // A callback that never returns would hold the join forever, so the reporter is left to finish on its own.
        if let Some((r, gone)) = self.reporter.take().filter(|(r, _)| r.thread().id() != std::thread::current().id())
            && gone.into_inner().unwrap().recv_timeout(REPORTER_WAIT) == Err(RecvTimeoutError::Disconnected)
        {
            let _ = r.join();
        }
        self.inner.state.lock().unwrap().stop();
    }
}

#[cfg(all(test, feature = "tone"))]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn only_a_test_you_hear_runs_in_a_call_and_it_outlives_a_start() {
        let engine = Engine::new(|_| {}).unwrap();
        engine.command("mic tone:440");
        let start = format!("start 1 {} 960 127.0.0.1:9", base64::engine::general_purpose::STANDARD.encode([7u8; 32]));
        let monitor = || engine.inner.state.lock().unwrap().monitor;
        engine.command(&start);
        assert!(!engine.inner.state.lock().unwrap().voice.is_null());
        engine.command("monitor 1");
        assert!(monitor().is_null());
        engine.command("monitor 2");
        let test = monitor();
        assert!(!test.is_null());
        engine.command(&start);
        assert_eq!(monitor(), test);
        engine.command("monitor 0");
        assert!(monitor().is_null());
    }

    #[test]
    fn callbacks_can_issue_commands_without_reordering_the_batch() {
        let weak = Arc::new(std::sync::OnceLock::<std::sync::Weak<Engine>>::new());
        let link = weak.clone();
        let (tx, rx) = channel();
        let engine = Arc::new(Engine::new(move |line| {
            tx.send(line.to_string()).unwrap();
            if line.starts_with("device capture") {
                link.get().unwrap().upgrade().unwrap().command("share include 1");
            }
        }).unwrap());
        weak.set(Arc::downgrade(&engine)).unwrap();
        engine.command("devices");
        let lines: Vec<_> = rx.try_iter().collect();
        assert_eq!(lines, ["device capture Test tone", "device playback Test sink", "devices 2", "share 0"]);
    }

    #[test]
    fn a_callback_that_never_returns_does_not_hold_up_drop() {
        let (tx, rx) = channel::<()>();
        let engine = Engine::new(move |_| {
            let _ = tx.send(());
            std::thread::sleep(Duration::from_secs(30));
        })
        .unwrap();
        engine.command("mic tone:440");
        engine.command("monitor 1");
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let t = std::time::Instant::now();
        drop(engine);
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    }

    #[test]
    fn answers_like_the_helper() {
        let (tx, rx) = channel::<String>();
        let engine = Engine::new(move |l| {
            let _ = tx.send(l.to_string());
        })
        .unwrap();
        engine.command("devices");
        engine.command("start 1 not-a-key 960 127.0.0.1:1");
        engine.command("share include 1");
        let lines: Vec<String> = rx.try_iter().collect();
        assert_eq!(lines, ["device capture Test tone", "device playback Test sink", "devices 2", "started 0", "share 0"]);

        engine.command("mic tone:440");
        engine.command("monitor 1");
        let report = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(report.starts_with("r -1 "), "{report}");
        for part in [" l=", " b=", " s=", " t=", " w=", " g=", " c="] {
            assert!(report.contains(part), "{report}");
        }
        engine.command("monitor 0");
    }
}
