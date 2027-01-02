use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gryt_core::sfu::VideoOffer;
use gryt_core::video_assembly::{Assembler, Frame};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{Codec, Header};

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use crate::h264::Decoder;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use crate::video_presenter::Presenter;

const QUIET: Duration = Duration::from_secs(3);

static SHOWN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

enum Out {
    Frame(Header, Vec<u8>),
    Request(Vec<u8>),
    Forget(u32),
    Ways,
}

static OUTBOX: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Out>>> = Mutex::new(None);
static LINKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// One call's outbox. It opens before the link is up, so an ask made meanwhile waits, and it closes with the call.
struct Outbox(tokio::sync::mpsc::UnboundedSender<Out>);

impl Outbox {
    fn open() -> (Outbox, tokio::sync::mpsc::UnboundedReceiver<Out>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut held = OUTBOX.lock().unwrap();
        *held = Some(tx.clone());
        LINKED.store(false, std::sync::atomic::Ordering::Relaxed);
        (Outbox(tx), rx)
    }

    fn linked(&self) {
        let held = OUTBOX.lock().unwrap();
        if held.as_ref().is_some_and(|tx| tx.same_channel(&self.0)) {
            LINKED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let mut held = OUTBOX.lock().unwrap();
        if held.as_ref().is_some_and(|tx| tx.same_channel(&self.0)) {
            *held = None;
            LINKED.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

pub static THROUGH_WEB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Writes the addresses for pictures to the log. False with no call to ask about.
pub fn log_ways() -> bool {
    OUTBOX.lock().unwrap().as_ref().is_some_and(|tx| tx.send(Out::Ways).is_ok())
}

async fn write_ways(link: VideoLink, offered: Vec<String>) {
    let _ = link.ask_all().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let Some(ways) = link.ways() else {
        return eprintln!("console  pictures: through the web server, because none of these answered: {}", offered.join(", "));
    };
    for (addr, took, used) in ways {
        let took = took.map_or("no answer".to_string(), |t| format!("{:.1} ms", t.as_secs_f64() * 1000.0));
        eprintln!("console  pictures: {addr}  {took}{}", if used { "  in use" } else { "" });
    }
}

pub const OWN_SENDER: u32 = 0;

static DROP_PERMILLE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
pub fn set_drop(pct: f64) {
    DROP_PERMILLE.store((pct * 10.0).clamp(0.0, 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
}

fn dropping() -> bool {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = DROP_PERMILLE.load(std::sync::atomic::Ordering::Relaxed);
    p > 0 && (N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).wrapping_mul(2_654_435_761) >> 16) % 1000 < p
}

pub static SHARE_AUDIO_IN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static SERVER_CLOCK_US: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub fn set_server_clock(us: i64) {
    SERVER_CLOCK_US.store(us, std::sync::atomic::Ordering::Relaxed);
}

pub fn server_now_us() -> u32 {
    let ours = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as i64);
    (ours + SERVER_CLOCK_US.load(std::sync::atomic::Ordering::Relaxed)) as u32
}

#[derive(Clone, Default)]
pub struct StreamStats {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub kbps: f32,
    pub arrival_ms: Option<f32>,
    pub decode_ms: f32,
    pub present_ms: f32,
    pub shown_ms: Option<f32>,
    pub freezes: u32,
    pub max_gap_ms: f32,
    pub max_shown_gap_ms: f32,
    pub hitches: u32,
    pub keys: u32,
}

#[derive(Default)]
struct Tally {
    frames: u32,
    bytes: u64,
    arrival_us: i64,
    arrival_n: u32,
    decode_us: u64,
    present_us: u64,
    shown_us: i64,
    shown_n: u32,
    max_gap_us: u64,
    max_shown_gap_us: u64,
    hitches: u32,
    keys: u32,
}

static STATS: Mutex<Option<HashMap<u64, StreamStats>>> = Mutex::new(None);

pub fn stats_of(id: u64) -> Option<StreamStats> {
    STATS.lock().unwrap().as_ref()?.get(&id).cloned()
}

#[cfg(any(windows, target_os = "macos"))]
pub fn inbound() -> serde_json::Value {
    let stats = STATS.lock().unwrap();
    let streams = stats.iter().flatten().map(|(id, st)| (format!("{}/{}", id >> 8, id & 0xff), serde_json::json!({ "height": st.height, "fps": st.fps, "kbps": st.kbps, "arrivalMs": st.arrival_ms, "shownMs": st.shown_ms, "freezes": st.freezes, "maxGapMs": st.max_gap_ms, "maxShownGapMs": st.max_shown_gap_ms, "hitches": st.hitches, "keys": st.keys, "decodeMs": st.decode_ms, "presentMs": st.present_ms })));
    serde_json::Value::Object(streams.collect())
}

// Half a frame late at the rate the stream ran last second; 25 ms until a second has been seen.
fn hitch_after(interval_us: u64) -> u64 {
    if interval_us == 0 { 25_000 } else { interval_us * 3 / 2 }
}

fn age_us(stamp: u32) -> Option<i64> {
    let age = server_now_us().wrapping_sub(stamp) as i32 as i64;
    (0..5_000_000).contains(&age).then_some(age)
}

#[cfg(target_os = "linux")]
fn picture_size(p: &crate::h264::Nv12) -> (u32, u32) {
    (p.width, p.height)
}

#[cfg(windows)]
fn picture_size(p: &crate::h264::Picture) -> (u32, u32) {
    p.size()
}

#[cfg(windows)]
fn decoder_for(codec: u8) -> crate::h264::Result<Decoder> {
    crate::video_presenter::device().and_then(|d| Decoder::on_gpu(codec, &d)).or_else(|e| {
        eprintln!("video    no GPU decoder ({e}), decoding on the CPU");
        Decoder::for_codec(codec)
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn decoder_for(codec: u8) -> crate::h264::Result<Decoder> {
    Decoder::for_codec(codec)
}

#[cfg(target_os = "macos")]
fn picture_size(p: &crate::h264::Picture) -> (u32, u32) {
    (objc2_core_video::CVPixelBufferGetWidth(p) as u32, objc2_core_video::CVPixelBufferGetHeight(p) as u32)
}

static SENDERS: Mutex<Option<HashMap<u64, String>>> = Mutex::new(None);

pub fn send(head: Header, data: Vec<u8>) {
    let held = OUTBOX.lock().unwrap();
    if LINKED.load(std::sync::atomic::Ordering::Relaxed) && let Some(tx) = held.as_ref() {
        let _ = tx.send(Out::Frame(head, data));
    }
}

pub fn request(b: Vec<u8>) {
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let _ = tx.send(Out::Request(b));
    }
}

pub fn set_senders(senders: HashMap<u64, String>) {
    let old = SENDERS.lock().unwrap().replace(senders.clone()).unwrap_or_default();
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        for id in old.keys().filter(|id| !senders.contains_key(id)) {
            let _ = tx.send(Out::Forget(*id as u32));
        }
    }
    for (user, track) in crate::share_ui::watched() {
        let was = old.iter().find(|(_, u)| **u == user).map(|(id, _)| *id);
        let now = senders.iter().find(|(_, u)| **u == user).map(|(id, _)| *id);
        if now.is_some() && now != was {
            watch(&user, track, true);
        }
    }
}

pub fn sender_of(user: &str) -> Option<u32> {
    SENDERS.lock().unwrap().as_ref()?.iter().find(|(_, u)| u.as_str() == user).and_then(|(id, _)| u32::try_from(*id).ok())
}

pub fn user_of(sender: u32) -> Option<String> {
    SENDERS.lock().unwrap().as_ref()?.get(&(sender as u64)).cloned()
}

pub fn underlay_of(sender: u32, track: u8) -> u64 {
    (sender as u64) << 8 | track as u64
}

// Shares that are heard while their picture is out of sight.
static HEARD_ONLY: Mutex<Vec<(String, u8)>> = Mutex::new(Vec::new());

pub fn heard_only(user: &str, track: u8) -> bool {
    HEARD_ONLY.lock().unwrap().iter().any(|(u, t)| u == user && *t == track)
}

// Returns whether that changed anything.
pub fn set_heard_only(user: &str, track: u8, on: bool) -> bool {
    if heard_only(user, track) == on {
        return false;
    }
    let mut heard = HEARD_ONLY.lock().unwrap();
    if on { heard.push((user.into(), track)) } else { heard.retain(|(u, t)| u != user || *t != track) }
    true
}

// The browser whose page Gryt draws itself, without anything in it that needs the video.
static DRAWN: Mutex<Option<String>> = Mutex::new(None);

pub fn is_drawn(user: &str, track: u8) -> bool {
    track == gryt_core::channel_browser::TRACK && DRAWN.lock().unwrap().as_deref() == Some(user)
}

pub fn set_drawn(user: &str, on: bool) {
    let was = std::mem::replace(&mut *DRAWN.lock().unwrap(), on.then(|| user.to_string()));
    if was.is_some() != on {
        let track = gryt_core::channel_browser::TRACK;
        watch(user, track, crate::share_ui::is_watched(user, track));
    }
}

fn takes(user: &str, track: u8) -> bool {
    let screen = track & !gryt_core::video_wire::AUDIO_TRACK;
    // The shared browser has a sound for each tab, and one with all of them.
    if screen != track && crate::share_ui::is_watched(user, gryt_core::channel_browser::TRACK) && let Some(heard) = crate::shared_browser::sounds_from(user) {
        return heard.contains(&screen);
    }
    crate::share_ui::is_watched(user, screen) && (screen != track || !heard_only(user, screen) && !is_drawn(user, screen))
}

pub fn watch(user: &str, track: u8, on: bool) {
    let Some(sender) = sender_of(user) else { return };
    let layers = |on: bool| if on { gryt_core::video_wire::LAYERS_ALL } else { gryt_core::video_wire::LAYERS_NONE };
    let (sound, on) = (on, on && !heard_only(user, track) && !is_drawn(user, track));
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let _ = tx.send(Out::Request(gryt_core::video_wire::layers_request(sender, track, layers(on))));
        let _ = tx.send(Out::Request(gryt_core::video_wire::layers_request(sender, track | gryt_core::video_wire::AUDIO_TRACK, layers(sound))));
        if on {
            let _ = tx.send(Out::Request(gryt_core::video_wire::keyframe_request(sender, track)));
        }
        // A paused sender only resumes on a demand, and a viewer only demands what it receives.
        let size = if on { 0xffff } else { 0 };
        let demand = gryt_core::video_wire::Demand { width: size, height: size, fps: size, loss: 0, delay: 0, rate: 0 };
        let _ = tx.send(Out::Request(gryt_core::video_wire::demand_request(sender, track, &demand)));
    }
}

// Asks for one of a sender's sounds, or to be spared it.
pub fn hear(sender: u32, track: u8, on: bool) {
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let layers = if on { gryt_core::video_wire::LAYERS_ALL } else { gryt_core::video_wire::LAYERS_NONE };
        let _ = tx.send(Out::Request(gryt_core::video_wire::layers_request(sender, track | gryt_core::video_wire::AUDIO_TRACK, layers)));
    }
}

static HEVC_WITHDRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const HEVC_GIVE_UP: u32 = 10;

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn decodes() -> u8 {
    let ok = !HEVC_WITHDRAWN.load(std::sync::atomic::Ordering::Relaxed) && crate::h264::decodes(Codec::Hevc as u8);
    if ok { gryt_core::video_wire::DECODES_HEVC } else { 0 }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn decodes() -> u8 {
    0
}

fn id_of(f: &Frame) -> u64 {
    underlay_of(f.sender, f.track)
}

// What's watched and hasn't shown a whole picture yet. Asking for it can get lost, and a still screen sends nothing by itself.
#[derive(Default)]
struct Missing {
    came: std::collections::HashSet<(String, u8)>,
    checks: HashMap<(String, u8), u32>,
}

impl Missing {
    // Called four times a second. What to ask for again: soon at first, then every other second, and not for ever.
    fn due(&mut self, watched: Vec<(String, u8)>) -> Vec<(String, u8)> {
        self.came.retain(|w| watched.contains(w));
        self.checks.retain(|w, _| watched.contains(w) && !self.came.contains(w));
        let again = |n: u32| matches!(n, 2 | 4) || n % 8 == 0 && n <= 240;
        watched.into_iter().filter(|w| !self.came.contains(w)).filter(|w| {
            let n = self.checks.entry(w.clone()).or_default();
            *n += 1;
            again(*n)
        }).collect()
    }
}

pub async fn run(offer: VideoOffer) {
    let (outbox, mut outgoing) = Outbox::open();
    let link = match VideoLink::connect(&offer).await {
        Ok(l) => l,
        Err(e) => return eprintln!("video    {e}"),
    };
    outbox.linked();
    THROUGH_WEB.store(link.is_websocket(), std::sync::atomic::Ordering::Relaxed);
    match (&offer.udp, link.is_websocket()) {
        (Some(u), false) => eprintln!("video    session {} to {}", u.session, u.addrs.join(", ")),
        _ => eprintln!("video    over /video-ws"),
    }
    let (frames, decode) = mpsc::channel::<(Frame, Instant)>();
    std::thread::Builder::new().name("video-decode".into()).spawn(move || decode_and_present(decode)).ok();
    crate::shared_browser::reset();
    for (user, track) in crate::share_ui::watched() {
        watch(&user, track, true);
    }
    *STATS.lock().unwrap() = None;
    let mut missing = Missing::default();
    let mut asm = Assembler::default();
    let mut muted: std::collections::HashSet<(u32, u8)> = Default::default();
    let mut share_seq: HashMap<(u32, u8), u32> = HashMap::new();
    let mut poll = tokio::time::interval(Duration::from_millis(5));
    let mut hello = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            got = link.recv() => match got {
                Ok(Incoming::Piece { sender, bytes }) => {
                    let track = bytes[2];
                    if !user_of(sender).is_some_and(|u| takes(&u, track)) {
                        if muted.insert((sender, track)) {
                            let _ = link.request(&gryt_core::video_wire::layers_request(sender, track, gryt_core::video_wire::LAYERS_NONE)).await;
                        }
                        continue;
                    }
                    muted.remove(&(sender, track));
                    if bytes[3] == Codec::Opus as u8 {
                        let seq = u16::from_be_bytes([bytes[4], bytes[5]]);
                        SHARE_AUDIO_IN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let packet = gryt_core::video_wire::share_audio_packet(&mut share_seq, sender, track, seq, &bytes[gryt_core::video_wire::HEADER..]);
                        use base64::Engine as _;
                        crate::voice::command(format!("play {}", base64::engine::general_purpose::STANDARD.encode(packet)));
                        continue;
                    }
                    if dropping() {
                        continue;
                    }
                    for f in asm.push(sender, &bytes, Instant::now()) {
                        if f.keyframe && let Some(user) = user_of(f.sender) {
                            missing.came.insert((user, f.track));
                        }
                        if frames.send((f, Instant::now())).is_err() {
                            return;
                        }
                    }
                }
                Ok(Incoming::KeyframeAsked { track }) => {
                    if track > 0 {
                        crate::video_send::keyframe_wanted_on(track);
                    }
                    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                    if track == crate::camera::CAMERA_TRACK {
                        crate::camera::keyframe_wanted();
                    }
                }
                Ok(Incoming::Demanded { track, watchers, demand }) => crate::video_send::demanded(track, watchers, &demand),
                Ok(Incoming::Codecs { track, decodes }) => crate::video_send::codecs(track, decodes),
                Ok(Incoming::Input { sender, bytes }) => crate::shared_browser::incoming(sender, &bytes),
                Err(e) => return eprintln!("video    {e}"),
            },
            _ = poll.tick() => {
                for b in crate::shared_browser::poll() {
                    let _ = link.request(&b).await;
                }
                for req in asm.poll(Instant::now()) {
                    if req[1] == gryt_core::video_wire::CONTROL_DEMAND {
                        let sender = u32::from_be_bytes([req[4], req[5], req[6], req[7]]);
                        // The tally outlives an unwatch, and its next demand would tell the sender somebody still watches.
                        if !user_of(sender).is_some_and(|u| takes(&u, req[2])) {
                            continue;
                        }
                        let _ = link.request(&gryt_core::video_wire::codecs_request(sender, req[2], decodes())).await;
                    }
                    let _ = link.request(&req).await;
                }
            }
            _ = hello.tick() => {
                let _ = link.keep_alive().await;
                let seen = crate::share_ui::watched().into_iter().filter(|(user, track)| sender_of(user).is_some() && !heard_only(user, *track) && !is_drawn(user, *track)).collect();
                for (user, track) in missing.due(seen) {
                    watch(&user, track, true);
                }
            }
            Some(out) = outgoing.recv() => match out {
                Out::Frame(head, data) => {
                    if let Err(e) = link.send_frame(head, &data).await {
                        eprintln!("video    send: {e}");
                    }
                }
                Out::Request(req) => {
                    let _ = link.request(&req).await;
                }
                Out::Ways => {
                    let offered = offer.udp.as_ref().map(|u| u.addrs.clone()).unwrap_or_default();
                    tokio::spawn(write_ways(link.clone(), offered));
                }
                Out::Forget(sender) => {
                    asm.forget(sender);
                    crate::shared_browser::forget(sender);
                    muted.retain(|(s, _)| *s != sender);
                }
            },
        }
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn decode_and_present(frames: mpsc::Receiver<(Frame, Instant)>) {
    for _ in frames {}
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn decode_and_present(frames: mpsc::Receiver<(Frame, Instant)>) {
    let mut streams: HashMap<u64, (Decoder, Presenter, Instant, u8)> = HashMap::new();
    let mut asked: HashMap<u64, Instant> = HashMap::new();
    let mut tallies: HashMap<u64, (Instant, Tally, Option<Instant>, u32)> = HashMap::new();
    let mut playout: HashMap<u64, (gryt_core::video_rate::Playout, Option<Instant>, u64)> = HashMap::new();
    let mut hevc_errors = 0u32;
    loop {
        let frame = match frames.recv_timeout(Duration::from_millis(500)) {
            Ok(f) => Some(f),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some((f, arrived)) = frame.filter(|(f, _)| crate::h264::decodes(f.codec)) {
            let id = id_of(&f);
            let fresh = streams.get(&id).is_none_or(|s| s.3 != f.codec);
            if fresh && !f.keyframe {
                if asked.get(&id).is_none_or(|a| a.elapsed() >= gryt_core::video_assembly::KEYFRAME_EVERY) {
                    asked.insert(id, Instant::now());
                    if f.sender == OWN_SENDER {
                        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                        if f.track == crate::camera::CAMERA_TRACK {
                            crate::camera::keyframe_wanted();
                        }
                        if f.track > 0 {
                            crate::video_send::keyframe_wanted_on(f.track);
                        }
                    } else if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
                        let _ = tx.send(Out::Request(gryt_core::video_wire::keyframe_request(f.sender, f.track)));
                    }
                }
                continue;
            }
            if let Some(s) = streams.get_mut(&id).filter(|s| s.3 != f.codec) {
                match decoder_for(f.codec) {
                    Ok(d) => (s.0, s.3) = (d, f.codec),
                    Err(e) => {
                        eprintln!("video    stream {id:x}: {e}");
                        continue;
                    }
                }
            }
            if !streams.contains_key(&id) {
                asked.remove(&id);
                match decoder_for(f.codec).and_then(|d| Ok((d, Presenter::new(id)?))) {
                    Ok((d, p)) => {
                        streams.insert(id, (d, p, Instant::now(), f.codec));
                        shown_changed(&streams);
                    }
                    Err(e) => {
                        eprintln!("video    stream {id:x}: {e}");
                        continue;
                    }
                }
            }
            let (decoder, presenter, seen, _) = streams.get_mut(&id).unwrap();
            let came = Instant::now();
            *seen = came;
            let (since, tally, last, freezes) = tallies.entry(id).or_insert_with(|| (came, Tally::default(), None, 0));
            if last.is_some_and(|l| came.duration_since(l) > Duration::from_millis(500)) {
                *freezes += 1;
            }
            if let Some(l) = *last {
                tally.max_gap_us = tally.max_gap_us.max(came.duration_since(l).as_micros() as u64);
            }
            tally.keys += u32::from(f.keyframe);
            *last = Some(came);
            tally.frames += 1;
            tally.bytes += f.data.len() as u64;
            let landed = age_us(f.timestamp).map(|a| a - arrived.elapsed().as_micros() as i64);
            if let Some(a) = landed {
                tally.arrival_us += a;
                tally.arrival_n += 1;
            }
            let mut size = None;
            let hevc = f.codec == Codec::Hevc as u8;
            #[cfg(windows)]
            let decoded = decoder.pictures(&f.data);
            #[cfg(not(windows))]
            let decoded = decoder.decode(&f.data);
            match decoded {
                Ok(pictures) => {
                    hevc_errors = if hevc { 0 } else { hevc_errors };
                    tally.decode_us += came.elapsed().as_micros() as u64;
                    if let Some(p) = pictures.last() {
                        size = Some(picture_size(p));
                        #[cfg_attr(target_os = "macos", allow(unused_variables))]
                        let (play, shown_at, interval_us) = playout.entry(id).or_default();
                        #[cfg(not(target_os = "macos"))]
                        if let Some(a) = landed {
                            std::thread::sleep(play.hold(a, arrived.elapsed().as_micros() as i64, Instant::now()));
                        }
                        let at = Instant::now();
                        if let Some(prev) = shown_at.replace(at) {
                            let gap = at.duration_since(prev).as_micros() as u64;
                            tally.max_shown_gap_us = tally.max_shown_gap_us.max(gap);
                            tally.hitches += u32::from(gap > hitch_after(*interval_us));
                        }
                        #[cfg(windows)]
                        let shown = presenter.show(p);
                        #[cfg(not(windows))]
                        let shown = presenter.present(p);
                        tally.present_us += at.elapsed().as_micros() as u64;
                        if let Err(e) = shown {
                            eprintln!("video    present {id:x}: {e}");
                        } else if let Some(a) = age_us(f.timestamp) {
                            #[cfg(target_os = "macos")]
                            let a = a + presenter.ahead_us();
                            tally.shown_us += a;
                            tally.shown_n += 1;
                        }
                    }
                }
                Err(e) => {
                    eprintln!("video    decode {id:x}: {e}");
                    hevc_errors += u32::from(hevc);
                    if hevc_errors == HEVC_GIVE_UP {
                        eprintln!("video    HEVC keeps failing, asking for H.264 from now on");
                        HEVC_WITHDRAWN.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
            let secs = since.elapsed().as_secs_f32();
            let mut stats = STATS.lock().unwrap();
            let entry = stats.get_or_insert_with(Default::default).entry(id).or_default();
            if let Some((w, h)) = size {
                (entry.width, entry.height) = (w, h);
            }
            if secs >= 1.0 {
                let n = tally.frames.max(1) as f32;
                entry.fps = tally.frames as f32 / secs;
                if let Some(p) = playout.get_mut(&id) {
                    p.2 = if entry.fps >= 1.0 { (1_000_000.0 / entry.fps) as u64 } else { 0 };
                }
                entry.kbps = tally.bytes as f32 * 8.0 / 1000.0 / secs;
                entry.arrival_ms = (tally.arrival_n > 0).then(|| tally.arrival_us as f32 / tally.arrival_n as f32 / 1000.0);
                entry.decode_ms = tally.decode_us as f32 / n / 1000.0;
                entry.present_ms = tally.present_us as f32 / n / 1000.0;
                entry.shown_ms = (tally.shown_n > 0).then(|| tally.shown_us as f32 / tally.shown_n as f32 / 1000.0);
                entry.freezes = *freezes;
                (entry.max_gap_ms, entry.max_shown_gap_ms, entry.hitches, entry.keys) = (tally.max_gap_us as f32 / 1000.0, tally.max_shown_gap_us as f32 / 1000.0, tally.hitches, tally.keys);
                (*since, *tally) = (came, Tally::default());
            }
        }
        let before = streams.len();
        streams.retain(|_, (_, _, seen, _)| seen.elapsed() < QUIET);
        if streams.len() != before {
            tallies.retain(|id, _| streams.contains_key(id));
            playout.retain(|id, _| streams.contains_key(id));
            if let Some(stats) = STATS.lock().unwrap().as_mut() {
                stats.retain(|id, _| streams.contains_key(id));
            }
            shown_changed(&streams);
        }
    }
    streams.clear();
    shown_changed(&streams);
}

fn shown_changed<T>(streams: &HashMap<u64, T>) {
    let mut ids: Vec<u64> = streams.keys().copied().collect();
    ids.sort();
    *SHOWN.lock().unwrap() = ids;
    crate::ANIMATE_UNTIL.store(crate::now_ms() + 300, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(any(windows, target_os = "macos"))]
pub fn shown() -> Vec<u64> {
    SHOWN.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_share_is_asked_for_again_until_its_first_picture() {
        let (mut m, w) = (super::Missing::default(), vec![("mia".to_string(), 1u8)]);
        let asked = |m: &mut super::Missing, n: u32| (0..n).filter(|_| !m.due(w.clone()).is_empty()).count();
        assert_eq!((asked(&mut m, 1), asked(&mut m, 1)), (0, 1), "half a second after the first time");
        assert_eq!(asked(&mut m, 6), 2);
        m.came.insert(w[0].clone());
        assert_eq!(asked(&mut m, 400), 0);
        assert!(m.due(vec![]).is_empty());
        assert_eq!(asked(&mut m, 2), 1, "stopped, and watched once more");
        assert!(asked(&mut m, 1000) < 32, "nobody is asked for ever");
    }

    #[test]
    fn an_ask_waits_for_the_link_and_the_outbox_closes_with_its_call() {
        let head = super::Header { keyframe: false, track: 1, codec: 0, frame: 0, piece: 0, pieces: 1, layer: 0, timestamp: 0 };
        let (first, mut rx) = super::Outbox::open();
        super::request(vec![1]);
        super::send(head, vec![2]);
        assert!(matches!(rx.try_recv(), Ok(super::Out::Request(r)) if r == [1]), "an ask made before the link was thrown away");
        assert!(rx.try_recv().is_err(), "a frame from before the link waits to go out late");
        first.linked();
        super::send(head, vec![3]);
        assert!(matches!(rx.try_recv(), Ok(super::Out::Frame(_, d)) if d == [3]), "a frame was held back once the link was up");
        let (second, mut second_rx) = super::Outbox::open();
        first.linked();
        super::send(head, vec![4]);
        assert!(second_rx.try_recv().is_err(), "the last call's link let frames into the next one before its own link was up");
        drop(first);
        assert!(super::OUTBOX.lock().unwrap().as_ref().is_some_and(|tx| tx.same_channel(&second.0)), "the call that ended closed the next one's outbox");
        drop(second);
        assert!(super::OUTBOX.lock().unwrap().is_none(), "asks still go to a call that has ended");
    }

    #[test]
    fn a_hitch_is_a_frame_and_a_half_at_the_rate_seen_last() {
        assert_eq!(super::hitch_after(0), 25_000);
        assert_eq!(super::hitch_after(16_666), 24_999);
        assert_eq!(super::hitch_after(40_000), 60_000);
    }
}
