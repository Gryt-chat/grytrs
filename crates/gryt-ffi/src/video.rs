use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CString};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use gryt_core::sfu::VideoOffer;
use gryt_core::video_assembly::{Assembler, Frame, KEYFRAME_EVERY};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{self, Codec, Header, AUDIO_TRACK, LAYERS_ALL, LAYERS_NONE};
use gryt_voice_engine::Engine;
use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

pub(crate) type FrameCallback = extern "C" fn(*mut c_void, *const c_char, u8, u8, i32, *const u8, usize);

struct Sink {
    callback: FrameCallback,
    user_data: *mut c_void,
}

// SAFETY: gryt.h asks for a callback any thread may call; the Mutex around State keeps calls to one at a time.
unsafe impl Send for Sink {}

#[derive(Default)]
pub(crate) struct State {
    sink: Option<Sink>,
    out: Option<UnboundedSender<Vec<u8>>>,
    senders: HashMap<u64, String>,
    watched: HashSet<(String, u8)>,
    started: HashSet<(u32, u8)>,
    sending: Option<UnboundedSender<(Header, Vec<u8>)>>,
    frame_no: HashMap<u8, u16>,
    wants_key: u64,
    unwatched: u64,
}

pub(crate) type Video = Arc<Mutex<State>>;

impl State {
    fn sender_of(&self, user: &str) -> Option<u32> {
        self.senders.iter().find(|(_, u)| u.as_str() == user).and_then(|(id, _)| u32::try_from(*id).ok())
    }

    fn user_of(&self, sender: u32) -> Option<&String> {
        self.senders.get(&u64::from(sender))
    }

    fn is_watched(&self, sender: u32, track: u8) -> bool {
        self.user_of(sender).is_some_and(|u| self.watched.contains(&(u.clone(), track & !AUDIO_TRACK)))
    }

    // A paused sender only resumes on a demand, and a viewer only demands what it receives.
    fn ask(&mut self, user: &str, track: u8, on: bool) {
        let (Some(sender), Some(out)) = (self.sender_of(user), self.out.as_ref()) else { return };
        let top = if on { LAYERS_ALL } else { LAYERS_NONE };
        let size = if on { 0xffff } else { 0 };
        let demand = video_wire::Demand { width: size, height: size, fps: size, loss: 0, delay: 0, rate: 0 };
        for req in [video_wire::layers_request(sender, track, top), video_wire::layers_request(sender, track | AUDIO_TRACK, top), video_wire::demand_request(sender, track, &demand)] {
            let _ = out.send(req);
        }
        if on {
            self.started.remove(&(sender, track));
            let _ = out.send(video_wire::keyframe_request(sender, track));
        }
    }

    fn deliver(&self, user: &str, f: &Frame) {
        let (Some(sink), Ok(user)) = (&self.sink, CString::new(user)) else { return };
        (sink.callback)(sink.user_data, user.as_ptr(), f.track, f.codec, i32::from(f.keyframe), f.data.as_ptr(), f.data.len());
    }
}

pub(crate) const KEYFRAME_WANTED: i32 = 1;

// Your own camera or window, already encoded; -1 outside a call, else KEYFRAME_WANTED when the next one should be a keyframe.
pub(crate) fn send(video: &Video, track: u8, keyframe: bool, data: &[u8]) -> i32 {
    let mut v = video.lock().expect("video");
    let Some(out) = v.sending.clone() else { return -1 };
    let bit = 1u64 << (track & 63);
    if keyframe {
        v.wants_key &= !bit;
    }
    if v.unwatched & bit == 0 {
        let no = v.frame_no.entry(track).or_default();
        let frame = std::mem::replace(no, no.wrapping_add(1));
        // shortcut: wall-clock microseconds without the server clock offset the desktop adds; viewers' delay numbers are off by the clock skew.
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u32);
        let head = Header { keyframe, track, codec: Codec::H264 as u8, frame, piece: 0, pieces: 1, layer: 0, timestamp };
        let _ = out.send((head, data.to_vec()));
    }
    if v.wants_key & bit != 0 { KEYFRAME_WANTED } else { 0 }
}

fn viewers_changed(video: &Video, track: u8, watchers: Option<u8>) {
    let mut v = video.lock().expect("video");
    let bit = 1u64 << (track & 63);
    match watchers {
        Some(0) => v.unwatched |= bit,
        Some(_) if v.unwatched & bit == 0 => {}
        _ => {
            v.unwatched &= !bit;
            v.wants_key |= bit;
        }
    }
}

pub(crate) fn set_sink(video: &Video, callback: Option<FrameCallback>, user_data: *mut c_void) {
    video.lock().expect("video").sink = callback.map(|callback| Sink { callback, user_data });
}

pub(crate) fn set_senders(video: &Video, senders: HashMap<u64, String>) {
    let mut v = video.lock().expect("video");
    let old = std::mem::replace(&mut v.senders, senders);
    for (user, track) in v.watched.clone() {
        let was = old.iter().find(|(_, u)| **u == user).map(|(id, _)| *id);
        if v.sender_of(&user).is_some_and(|now| Some(u64::from(now)) != was) {
            v.ask(&user, track, true);
        }
    }
}

pub(crate) fn watch(video: &Video, command: &Value) -> Option<Value> {
    let (Some(user), Some(track)) = (command.get("user").and_then(Value::as_str), command.get("track").and_then(Value::as_u64).and_then(|t| u8::try_from(t).ok())) else {
        return Some(serde_json::json!({ "type": "error", "message": "video_watch needs a user and a track" }));
    };
    let on = command.get("on").and_then(Value::as_bool).unwrap_or(true);
    let mut v = video.lock().expect("video");
    if on { v.watched.insert((user.to_string(), track)) } else { v.watched.remove(&(user.to_string(), track)) };
    v.ask(user, track, on);
    None
}

// shortcut: answers H.264 only, so a sender that could send HEVC won't; add HEVC once both phones decode it.
const DECODES: u8 = 0;

pub(crate) async fn run(offer: VideoOffer, video: Video, engine: Arc<Engine>) {
    let Ok(link) = VideoLink::connect(&offer).await else { return };
    let (out, mut outgoing) = unbounded_channel();
    let (frames, mut sending) = unbounded_channel();
    let watched = {
        let mut v = video.lock().expect("video");
        v.out = Some(out);
        v.sending = Some(frames);
        (v.wants_key, v.unwatched) = (u64::MAX, 0);
        v.started.clear();
        v.watched.clone()
    };
    for (user, track) in watched {
        let mut v = video.lock().expect("video");
        v.ask(&user, track, true);
    }
    let mut asm = Assembler::default();
    let (mut muted, mut asked) = (HashSet::<(u32, u8)>::new(), HashMap::<(u32, u8), Instant>::new());
    let mut share_seq = HashMap::new();
    let (mut poll, mut hello) = (tokio::time::interval(Duration::from_millis(5)), tokio::time::interval(Duration::from_millis(250)));
    loop {
        tokio::select! {
            got = link.recv() => {
                let (sender, bytes) = match got {
                    Ok(Incoming::Piece { sender, bytes }) => (sender, bytes),
                    Ok(Incoming::KeyframeAsked { track }) => { viewers_changed(&video, track, None); continue }
                    Ok(Incoming::Demanded { track, watchers, .. }) => { viewers_changed(&video, track, Some(watchers)); continue }
                    Ok(Incoming::Codecs { .. } | Incoming::Input { .. }) => continue,
                    Err(_) => break,
                };
                let track = bytes[2];
                let watched = video.lock().expect("video").is_watched(sender, track);
                if !watched {
                    if muted.insert((sender, track)) {
                        let _ = link.request(&video_wire::layers_request(sender, track, LAYERS_NONE)).await;
                    }
                    continue;
                }
                muted.remove(&(sender, track));
                if bytes[3] == Codec::Opus as u8 {
                    let seq = u16::from_be_bytes([bytes[4], bytes[5]]);
                    let packet = video_wire::share_audio_packet(&mut share_seq, sender, track, seq, &bytes[video_wire::HEADER..]);
                    engine.command(&format!("play {}", base64::engine::general_purpose::STANDARD.encode(packet)));
                    continue;
                }
                for f in asm.push(sender, &bytes, Instant::now()) {
                    let key = (f.sender, f.track);
                    // The apps' decoders need a keyframe first, so a stream joined mid-way waits for one.
                    let waiting = {
                        let mut v = video.lock().expect("video");
                        let Some(user) = v.user_of(f.sender).cloned() else { continue };
                        let waiting = !f.keyframe && !v.started.contains(&key);
                        if !waiting {
                            v.started.insert(key);
                            v.deliver(&user, &f);
                        }
                        waiting
                    };
                    if waiting && asked.get(&key).is_none_or(|at| at.elapsed() >= KEYFRAME_EVERY) {
                        asked.insert(key, Instant::now());
                        let _ = link.request(&video_wire::keyframe_request(f.sender, f.track)).await;
                    }
                }
            }
            _ = poll.tick() => {
                for req in asm.poll(Instant::now()) {
                    if req[1] == video_wire::CONTROL_DEMAND {
                        let sender = u32::from_be_bytes([req[4], req[5], req[6], req[7]]);
                        let watched = video.lock().expect("video").is_watched(sender, req[2]);
                        if !watched {
                            continue;
                        }
                        let _ = link.request(&video_wire::codecs_request(sender, req[2], DECODES)).await;
                    }
                    let _ = link.request(&req).await;
                }
            }
            _ = hello.tick() => { let _ = link.keep_alive().await; }
            Some(req) = outgoing.recv() => { let _ = link.request(&req).await; }
            Some((head, data)) = sending.recv() => { let _ = link.send_frame(head, &data).await; }
        }
    }
    let mut v = video.lock().expect("video");
    (v.out, v.sending) = (None, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watching_asks_for_layers_a_keyframe_and_a_demand_and_unwatching_stops_them() {
        let video = Video::default();
        let (tx, mut rx) = unbounded_channel();
        video.lock().unwrap().out = Some(tx);
        watch(&video, &serde_json::json!({ "user": "kari", "track": 1 }));
        assert!(rx.try_recv().is_err(), "nothing is asked before kari has a sender id");
        set_senders(&video, HashMap::from([(7, "kari".to_string())]));
        let asked: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(asked[0], video_wire::layers_request(7, 1, LAYERS_ALL));
        assert_eq!(asked[1], video_wire::layers_request(7, 1 | AUDIO_TRACK, LAYERS_ALL));
        assert_eq!(asked[3], video_wire::keyframe_request(7, 1));
        assert!(video.lock().unwrap().is_watched(7, 1 | AUDIO_TRACK));
        watch(&video, &serde_json::json!({ "user": "kari", "track": 1, "on": false }));
        assert_eq!(rx.try_recv().unwrap(), video_wire::layers_request(7, 1, LAYERS_NONE));
        assert!(!video.lock().unwrap().is_watched(7, 1));
    }

    #[test]
    fn sending_numbers_frames_drops_them_while_nobody_watches_and_asks_for_a_keyframe_on_return() {
        let video = Video::default();
        assert_eq!(send(&video, 0, true, b"x"), -1, "outside a call");
        let (tx, mut rx) = unbounded_channel();
        video.lock().unwrap().sending = Some(tx);
        video.lock().unwrap().wants_key = 1;
        assert_eq!(send(&video, 0, false, b"a"), KEYFRAME_WANTED);
        assert_eq!(send(&video, 0, true, b"b"), 0);
        let (first, second) = (rx.try_recv().unwrap().0, rx.try_recv().unwrap().0);
        assert_eq!((first.frame, second.frame, second.keyframe), (0, 1, true));
        viewers_changed(&video, 0, Some(0));
        assert_eq!(send(&video, 0, false, b"c"), 0);
        assert!(rx.try_recv().is_err(), "nobody is watching");
        viewers_changed(&video, 0, Some(2));
        assert_eq!(send(&video, 0, false, b"d"), KEYFRAME_WANTED);
    }
}
