//! Video from the SFU's video hub: the session and reassembly run on the join's runtime, and a thread of
//! its own decodes each stream and presents it under its tile.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{Window, div, prelude::*, px};
use gryt_core::sfu::AudioUdp;
use gryt_core::video_assembly::{Assembler, Frame};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{Codec, Header};

use crate::h264::Decoder;
use crate::video_presenter::{Presenter, video_tile};

/// A stream with nothing new in this long loses its tile.
const QUIET: Duration = Duration::from_secs(3);

/// The streams being shown, as underlay ids: sender id in the high bits, track in the low byte.
static SHOWN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Our own encoded frames, waiting for the session to send them. None outside a call with video.
static OUTBOX: Mutex<Option<tokio::sync::mpsc::UnboundedSender<(Header, Vec<u8>)>>> = Mutex::new(None);

/// Sends one of our frames on the call's video session, or drops it if there's no session.
pub fn send(head: Header, data: Vec<u8>) {
    if let Some(tx) = OUTBOX.lock().unwrap().as_ref() {
        let _ = tx.send((head, data));
    }
}

fn id_of(f: &Frame) -> u64 {
    (f.sender as u64) << 8 | f.track as u64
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
    let mut poll = tokio::time::interval(Duration::from_millis(5));
    let mut hello = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            got = link.recv() => match got {
                Ok(Incoming::Piece { sender, bytes }) => {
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
            Some((head, data)) = outgoing.recv() => {
                if let Err(e) = link.send_frame(head, &data).await {
                    eprintln!("video    send: {e}");
                }
            }
        }
    }
}

fn decode_and_present(frames: mpsc::Receiver<Frame>) {
    let mut streams: HashMap<u64, (Decoder, Presenter, Instant)> = HashMap::new();
    loop {
        let frame = match frames.recv_timeout(Duration::from_millis(500)) {
            Ok(f) => Some(f),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(f) = frame.filter(|f| f.codec == Codec::H264 as u8) {
            let id = id_of(&f);
            if !streams.contains_key(&id) {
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

/// Received streams in a row along the bottom right, until the call view has a place for them.
pub fn strip(window: &Window) -> Option<impl IntoElement> {
    let ids = shown();
    (!ids.is_empty()).then(|| {
        div()
            .absolute()
            .right(px(24.))
            .bottom(px(96.))
            .flex()
            .gap_2()
            .children(ids.into_iter().map(|id| {
                div().w(px(480.)).h(px(270.)).rounded(px(8.)).overflow_hidden().bg(gpui::rgb(0x000000)).child(video_tile(id, window))
            }))
    })
}
