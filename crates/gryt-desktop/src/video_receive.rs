//! Video from the SFU's video hub: the session and reassembly run on the join's runtime, and a thread of
//! its own decodes each stream and presents it under its tile.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gryt_core::sfu::AudioUdp;
use gryt_core::video_assembly::{Assembler, Frame};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{Codec, Header};

#[cfg(any(windows, target_os = "macos"))]
use crate::h264::Decoder;
#[cfg(any(windows, target_os = "macos"))]
use crate::video_presenter::Presenter;

/// A stream with nothing new in this long loses its tile.
const QUIET: Duration = Duration::from_secs(3);

/// The streams being shown, as underlay ids: sender id in the high bits, track in the low byte.
static SHOWN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

enum Out {
    Frame(Header, Vec<u8>),
    Request(Vec<u8>),
    /// A sender that left the hub: its streams are dropped, or they'd ask it for keyframes forever.
    Forget(u32),
}

/// What waits for the call's video session to send it. None outside a call with video.
static OUTBOX: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Out>>> = Mutex::new(None);

/// The SFU's `video_senders`: each member's id on the video hub, by user.
static SENDERS: Mutex<Option<HashMap<u64, String>>> = Mutex::new(None);

/// Sends one of our frames on the call's video session, or drops it if there's no session.
pub fn send(head: Header, data: Vec<u8>) {
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let _ = tx.send(Out::Frame(head, data));
    }
}

/// A member back under a new sender id (a restart, a rejoin) is asked again for what's watched of them.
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

/// A member's sender id on the video hub, once the SFU has said it.
pub fn sender_of(user: &str) -> Option<u32> {
    SENDERS.lock().unwrap().as_ref()?.iter().find(|(_, u)| u.as_str() == user).and_then(|(id, _)| u32::try_from(*id).ok())
}

fn user_of(sender: u32) -> Option<String> {
    SENDERS.lock().unwrap().as_ref()?.get(&(sender as u64)).cloned()
}

/// The underlay id a stream presents under: sender id in the high bits, track in the low byte.
pub fn underlay_of(sender: u32, track: u8) -> u64 {
    (sender as u64) << 8 | track as u64
}

/// Asks the SFU for every layer of a share being watched, with a keyframe to start on, or none of one that isn't.
pub fn watch(user: &str, track: u8, on: bool) {
    let Some(sender) = sender_of(user) else { return };
    let top = if on { gryt_core::video_wire::LAYERS_ALL } else { gryt_core::video_wire::LAYERS_NONE };
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let _ = tx.send(Out::Request(gryt_core::video_wire::layers_request(sender, track, top)));
        if on {
            let _ = tx.send(Out::Request(gryt_core::video_wire::keyframe_request(sender, track)));
        }
    }
}

fn id_of(f: &Frame) -> u64 {
    underlay_of(f.sender, f.track)
}

/// Runs for as long as the call: the caller's runtime drives it and drops it when the call ends.
pub async fn run(offer: AudioUdp) {
    let link = match VideoLink::open(&offer).await {
        Ok(l) => l,
        Err(e) => return eprintln!("video    {e}"),
    };
    eprintln!("video    session {} to {}", offer.session, offer.addrs.join(", "));
    let (frames, decode) = mpsc::channel::<Frame>();
    std::thread::Builder::new().name("video-decode".into()).spawn(move || decode_and_present(decode)).ok();
    let (outbox, mut outgoing) = tokio::sync::mpsc::unbounded_channel();
    *OUTBOX.lock().unwrap() = Some(outbox);
    let mut asm = Assembler::default();
    let mut muted: std::collections::HashSet<(u32, u8)> = Default::default();
    let mut poll = tokio::time::interval(Duration::from_millis(5));
    let mut hello = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            got = link.recv() => match got {
                Ok(Incoming::Piece { sender, bytes }) => {
                    let track = bytes[2];
                    let watched = user_of(sender).is_some_and(|u| crate::share_ui::is_watched(&u, track));
                    if !watched {
                        if muted.insert((sender, track)) {
                            let _ = link.request(&gryt_core::video_wire::layers_request(sender, track, gryt_core::video_wire::LAYERS_NONE)).await;
                        }
                        continue;
                    }
                    muted.remove(&(sender, track));
                    for f in asm.push(sender, &bytes, Instant::now()) {
                        if frames.send(f).is_err() {
                            return;
                        }
                    }
                }
                Ok(Incoming::KeyframeAsked { track }) => {
                    if track == crate::video_send::SCREEN_TRACK {
                        crate::video_send::keyframe_wanted();
                    }
                }
                Err(e) => return eprintln!("video    {e}"),
            },
            _ = poll.tick() => {
                for req in asm.poll(Instant::now()) {
                    let _ = link.request(&req).await;
                }
            }
            _ = hello.tick() => { let _ = link.hello().await; }
            Some(out) = outgoing.recv() => match out {
                Out::Frame(head, data) => {
                    if let Err(e) = link.send_frame(head, &data).await {
                        eprintln!("video    send: {e}");
                    }
                }
                Out::Request(req) => {
                    let _ = link.request(&req).await;
                }
                Out::Forget(sender) => {
                    asm.forget(sender);
                    muted.retain(|(s, _)| *s != sender);
                }
            },
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn decode_and_present(frames: mpsc::Receiver<Frame>) {
    for _ in frames {}
}

#[cfg(any(windows, target_os = "macos"))]
fn decode_and_present(frames: mpsc::Receiver<Frame>) {
    let mut streams: HashMap<u64, (Decoder, Presenter, Instant)> = HashMap::new();
    let mut asked: HashMap<u64, Instant> = HashMap::new();
    loop {
        let frame = match frames.recv_timeout(Duration::from_millis(500)) {
            Ok(f) => Some(f),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(f) = frame.filter(|f| f.codec == Codec::H264 as u8) {
            let id = id_of(&f);
            // A stream that went quiet lost its decoder while the assembler still holds it whole, so nothing else asks.
            if !streams.contains_key(&id) && !f.keyframe {
                if asked.get(&id).is_none_or(|a| a.elapsed() >= gryt_core::video_assembly::KEYFRAME_EVERY) {
                    asked.insert(id, Instant::now());
                    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
                        let _ = tx.send(Out::Request(gryt_core::video_wire::keyframe_request(f.sender, f.track)));
                    }
                }
                continue;
            }
            if !streams.contains_key(&id) {
                asked.remove(&id);
                match Decoder::new().and_then(|d| Ok((d, Presenter::new(id)?))) {
                    Ok((d, p)) => {
                        streams.insert(id, (d, p, Instant::now()));
                        shown_changed(&streams);
                    }
                    Err(e) => {
                        eprintln!("video    stream {id:x}: {e}");
                        continue;
                    }
                }
            }
            let (decoder, presenter, seen) = streams.get_mut(&id).unwrap();
            *seen = Instant::now();
            match decoder.decode(&f.data) {
                Ok(pictures) => {
                    if let Some(p) = pictures.last() {
                        if let Err(e) = presenter.present(p) {
                            eprintln!("video    present {id:x}: {e}");
                        }
                    }
                }
                Err(e) => eprintln!("video    decode {id:x}: {e}"),
            }
        }
        let before = streams.len();
        streams.retain(|_, (_, _, seen)| seen.elapsed() < QUIET);
        if streams.len() != before {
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

pub fn shown() -> Vec<u64> {
    SHOWN.lock().unwrap().clone()
}
