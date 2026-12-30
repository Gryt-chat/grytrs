use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gryt_core::sfu::VideoOffer;
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{Header, LAYERS_NONE, layers_request};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::control::Control;

pub enum Out {
    Frame(Header, Vec<u8>),
    Request(Vec<u8>),
}

pub async fn carry(offer: VideoOffer, track: u8, control: Arc<Control>, mut outgoing: UnboundedReceiver<Out>, mut input: impl FnMut(u32, &[u8]), mut poll: impl FnMut() -> Vec<Vec<u8>>) -> std::io::Result<()> {
    let link = VideoLink::connect(&offer).await?;
    let mut muted: HashSet<(u32, u8)> = HashSet::new();
    let mut every = tokio::time::interval(Duration::from_millis(5));
    let mut hello = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            got = link.recv() => match got? {
                Incoming::Piece { sender, bytes } => {
                    if muted.insert((sender, bytes[2])) {
                        let _ = link.request(&layers_request(sender, bytes[2], LAYERS_NONE)).await;
                    }
                }
                Incoming::KeyframeAsked { track: t } if t == track => control.want_keyframe(),
                Incoming::Demanded { track: t, watchers, demand } if t == track => control.demanded(watchers, &demand),
                Incoming::Input { sender, bytes } => input(sender, &bytes),
                _ => {}
            },
            _ = every.tick() => for b in poll() {
                let _ = link.request(&b).await;
            },
            _ = hello.tick() => drop(link.keep_alive().await),
            out = outgoing.recv() => match out {
                Some(Out::Frame(head, data)) => if let Err(e) = link.send_frame(head, &data).await {
                    eprintln!("screen   send: {e}");
                },
                Some(Out::Request(b)) => drop(link.request(&b).await),
                None => return Ok(()),
            },
        }
    }
}
