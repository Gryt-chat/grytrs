//! Discord's voice connection as `@discordjs/voice`'s `Networking` and `VoiceReceiver` run it:
//! the voice gateway (v8), IP discovery, keep-alives, RTP in an `*_rtpsize` mode and DAVE.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::dave::{Dave, Out};

/// What `VOICE_STATE_UPDATE` and `VOICE_SERVER_UPDATE` hand over.
pub(crate) struct Join {
    pub endpoint: String,
    pub server_id: String,
    pub channel_id: String,
    pub user_id: String,
    pub session_id: String,
    pub token: String,
}

#[derive(Debug)]
pub(crate) enum Event {
    Ready,
    Audio { user_id: String, opus: Vec<u8> },
    /// One of this user's packets didn't decrypt, and none of theirs come after it (GRYT-2407, copied).
    Failed(String),
    Closed(#[allow(dead_code)] u16),
}

enum Cmd {
    Audio(Vec<u8>),
    Speaking(bool),
}

/// Dropping it leaves the voice connection.
pub(crate) struct Voice {
    tx: mpsc::UnboundedSender<Cmd>,
}

impl Voice {
    /// One Opus packet, sent now; nothing before the connection is ready.
    pub(crate) fn play(&self, opus: Vec<u8>) {
        let _ = self.tx.send(Cmd::Audio(opus));
    }

    pub(crate) fn set_speaking(&self, speaking: bool) {
        let _ = self.tx.send(Cmd::Speaking(speaking));
    }
}

const AES: &str = "aead_aes256_gcm_rtpsize";
const XCHACHA: &str = "aead_xchacha20_poly1305_rtpsize";
const OPUS_PT: u8 = 120;
const KEEP_ALIVE: Duration = Duration::from_secs(5);

struct Media {
    xchacha: bool,
    key: [u8; 32],
    seq: u16,
    ts: u32,
    nonce: u32,
    speaking: bool,
}

/// The nonce is a 4-byte counter, padded with zeros to the cipher's size and sent after the packet.
fn seal(xchacha: bool, key: &[u8; 32], counter: u32, header: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; 24];
    nonce[..4].copy_from_slice(&counter.to_be_bytes());
    let p = Payload { msg: payload, aad: header };
    let sealed = if xchacha {
        chacha20poly1305::XChaCha20Poly1305::new(key.into()).encrypt((&nonce).into(), p)
    } else {
        aes_gcm::Aes256Gcm::new(key.into()).encrypt((&<[u8; 12]>::try_from(&nonce[..12]).unwrap()).into(), p)
    };
    [header, &sealed.expect("in-memory AEAD"), &counter.to_be_bytes()].concat()
}

/// `VoiceReceiver.parsePacket` on an Opus packet: the clear header is 12 bytes, 16 with an
/// extension, whose body comes out of the payload; CSRCs aren't counted, as in TS.
fn open(xchacha: bool, key: &[u8; 32], b: &[u8]) -> Option<Vec<u8>> {
    let header = 12 + if b[0] >> 4 & 1 == 1 { 4 } else { 0 };
    if b.len() < header + 16 + 4 {
        return None;
    }
    let mut nonce = [0u8; 24];
    nonce[..4].copy_from_slice(&b[b.len() - 4..]);
    let p = Payload { msg: &b[header..b.len() - 4], aad: &b[..header] };
    let mut packet = if xchacha {
        chacha20poly1305::XChaCha20Poly1305::new(key.into()).decrypt((&nonce).into(), p)
    } else {
        aes_gcm::Aes256Gcm::new(key.into()).decrypt((&<[u8; 12]>::try_from(&nonce[..12]).unwrap()).into(), p)
    }
    .ok()?;
    if b[0] & 0x20 != 0
        && let Some(&pad) = packet.last()
        && (pad as usize) < packet.len()
    {
        packet.truncate(packet.len() - pad as usize);
    }
    if b[12..14] == [0xbe, 0xde] {
        let words = u16::from_be_bytes([b[14], b[15]]) as usize;
        packet.drain(..(4 * words).min(packet.len()));
    }
    Some(packet)
}

/// What the DAVE layer queued, in the order it did.
fn dave_out(d: &mut Dave) -> Vec<Message> {
    d.out
        .drain(..)
        .map(|o| match o {
            Out::KeyPackage(kp) => Message::binary([&[26u8][..], &kp].concat()),
            Out::Invalid(t) => Message::text(json!({ "op": 31, "d": { "transition_id": t } }).to_string()),
        })
        .collect()
}

/// `parseLocalPacket`: the address up to the first zero, which has to be IPv4, and the port last.
fn discovered(b: &[u8]) -> Option<(String, u16)> {
    if b.len() < 10 || u16::from_be_bytes([b[0], b[1]]) != 2 {
        return None;
    }
    let end = b[8..].iter().position(|&x| x == 0).map_or(b.len(), |i| 8 + i);
    let ip = std::str::from_utf8(&b[8..end]).ok()?;
    ip.parse::<std::net::Ipv4Addr>().ok()?;
    Some((ip.to_string(), u16::from_be_bytes([b[b.len() - 2], b[b.len() - 1]])))
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b
}

pub(crate) fn connect(join: Join) -> (Voice, mpsc::UnboundedReceiver<Event>) {
    let (tx, cmds) = mpsc::unbounded_channel();
    let (events, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(join, cmds, events));
    (Voice { tx }, rx)
}

async fn run(join: Join, mut cmds: mpsc::UnboundedReceiver<Cmd>, events: mpsc::UnboundedSender<Event>) {
    let url = if join.endpoint.contains("://") { join.endpoint.clone() } else { format!("wss://{}", join.endpoint) };
    let mut seq_ack: i64 = -1;
    let mut udp: Option<(UdpSocket, SocketAddr, u32)> = None;
    let mut media: Option<Media> = None;
    let mut ssrcs: HashMap<u32, String> = HashMap::new();
    let mut failed: HashSet<String> = HashSet::new();
    let mut connected: HashSet<String> = HashSet::new();
    let mut dave: Option<Dave> = None;
    let mut keep_alive = 0u32;
    let mut alive = tokio::time::interval(KEEP_ALIVE);
    let mut resuming = false;
    let mut buf = vec![0u8; 2048];
    loop {
        let Ok(Ok((ws, _))) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(format!("{}/?v=8", url.trim_end_matches('/')))).await else {
            if media.is_some() && !cmds.is_closed() {
                resuming = true;
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let _ = events.send(Event::Closed(1006));
            return;
        };
        let (mut tx, mut rx) = ws.split();
        let first = if resuming {
            json!({ "op": 7, "d": { "server_id": join.server_id, "session_id": join.session_id, "token": join.token, "seq_ack": seq_ack } })
        } else {
            json!({ "op": 0, "d": { "server_id": join.server_id, "user_id": join.user_id, "session_id": join.session_id, "token": join.token, "max_dave_protocol_version": 1 } })
        };
        let _ = tx.send(Message::text(first.to_string())).await;
        let mut beat: Option<tokio::time::Interval> = None;
        let (mut sent_beat, mut missed) = (false, 0u32);
        let code: u16 = loop {
            let tick = async {
                match beat.as_mut() {
                    Some(b) => {
                        b.tick().await;
                    }
                    None => std::future::pending().await,
                }
            };
            let recv = async {
                match &udp {
                    Some((s, ..)) => s.recv(&mut buf).await.ok(),
                    None => std::future::pending().await,
                }
            };
            let alive_tick = async {
                if udp.is_some() { alive.tick().await } else { std::future::pending().await }
            };
            tokio::select! {
                msg = rx.next() => {
                    let v: Value = match msg {
                        Some(Ok(Message::Text(t))) => match serde_json::from_str(&t) {
                            Ok(v) => v,
                            Err(_) => continue,
                        },
                        Some(Ok(Message::Binary(b))) => {
                            if b.len() < 3 {
                                continue;
                            }
                            seq_ack = i64::from(u16::from_be_bytes([b[0], b[1]]));
                            let (Some(d), Some(_), false) = (dave.as_mut(), &media, resuming) else { continue };
                            let payload = &b[3..];
                            let reply = match b[2] {
                                25 => {
                                    d.set_external_sender(payload);
                                    None
                                }
                                27 => {
                                    let ids: Vec<u64> = connected.iter().filter_map(|u| u.parse().ok()).collect();
                                    d.process_proposals(payload, &ids).map(|p| Message::binary([&[28u8][..], &p].concat()))
                                }
                                op @ (29 | 30) => match d.process_commit_or_welcome(payload, op == 30) {
                                    Some((tid, true)) if tid != 0 => Some(Message::text(json!({ "op": 23, "d": { "transition_id": tid } }).to_string())),
                                    _ => None,
                                },
                                _ => None,
                            };
                            for m in reply.into_iter().chain(dave_out(d)) {
                                let _ = tx.send(m).await;
                            }
                            continue;
                        }
                        Some(Ok(Message::Close(f))) => {
                            // Sends the echo tungstenite queued, as ws does.
                            let _ = tx.flush().await;
                            break f.map_or(1005, |f| u16::from(f.code));
                        }
                        Some(Ok(_)) => continue,
                        _ => break 1006,
                    };
                    if let Some(s) = v["seq"].as_i64().filter(|&s| s != 0) {
                        seq_ack = s;
                    }
                    let d = &v["d"];
                    match v["op"].as_i64() {
                        Some(8) => {
                            let every = Duration::from_millis(d["heartbeat_interval"].as_u64().unwrap_or(0).max(1));
                            beat = Some(tokio::time::interval_at(tokio::time::Instant::now() + every, every));
                        }
                        Some(6) => missed = 0,
                        Some(2) if udp.is_none() => {
                            let (Some(ip), Some(port), Some(ssrc)) = (d["ip"].as_str(), d["port"].as_u64(), d["ssrc"].as_u64()) else { continue };
                            let Ok(remote) = format!("{ip}:{port}").parse::<SocketAddr>() else { continue };
                            let Ok(s) = UdpSocket::bind("0.0.0.0:0").await else { continue };
                            let mut probe = [0u8; 74];
                            probe[..2].copy_from_slice(&1u16.to_be_bytes());
                            probe[2..4].copy_from_slice(&70u16.to_be_bytes());
                            probe[4..8].copy_from_slice(&(ssrc as u32).to_be_bytes());
                            let _ = s.send_to(&probe, remote).await;
                            let _ = s.send_to(&[0u8; 8], remote).await;
                            keep_alive = 1;
                            alive = tokio::time::interval_at(tokio::time::Instant::now() + KEEP_ALIVE, KEEP_ALIVE);
                            // Discord lists the modes; the first one this side has is taken, as `chooseEncryptionMode` does.
                            let modes: Vec<String> = d["modes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                            let mode = modes.into_iter().find(|m| m == AES || m == XCHACHA);
                            udp = Some((s, remote, ssrc as u32));
                            let discovered = loop {
                                let Some((s, ..)) = &udp else { unreachable!() };
                                match tokio::time::timeout(Duration::from_secs(10), s.recv(&mut buf)).await {
                                    Ok(Ok(n)) => if let Some(found) = discovered(&buf[..n]) { break Some(found) },
                                    _ => break None,
                                }
                            };
                            if let (Some((address, port)), Some(mode)) = (discovered, mode) {
                                let select = json!({ "op": 1, "d": { "protocol": "udp", "data": { "address": address, "port": port, "mode": mode } } });
                                let _ = tx.send(Message::text(select.to_string())).await;
                            }
                        }
                        Some(4) if media.is_none() && udp.is_some() => {
                            let key: Vec<u8> = d["secret_key"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|b| b as u8).collect();
                            let Ok(key) = <[u8; 32]>::try_from(key) else { continue };
                            media = Some(Media { xchacha: d["mode"] == XCHACHA, key, seq: u16::from_be_bytes(random()), ts: u32::from_be_bytes(random()), nonce: 0, speaking: false });
                            let mut session = Dave::new(d["dave_protocol_version"].as_u64().unwrap_or(0) as u16, join.user_id.parse().unwrap_or(0), join.channel_id.parse().unwrap_or(0));
                            for m in dave_out(&mut session) {
                                let _ = tx.send(m).await;
                            }
                            dave = Some(session);
                            let _ = events.send(Event::Ready);
                        }
                        Some(9) if resuming => {
                            resuming = false;
                            if let Some(m) = media.as_mut() {
                                m.speaking = false;
                            }
                        }
                        Some(11) => connected.extend(d["user_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from)),
                        Some(op @ (21 | 22 | 24)) if dave.is_some() && media.is_some() => {
                            let Some(dv) = dave.as_mut() else { continue };
                            let tid = d["transition_id"].as_u64().unwrap_or(0) as u16;
                            let version = d["protocol_version"].as_u64().unwrap_or(0) as u16;
                            if op == 21 && dv.prepare_transition(tid, version) {
                                let _ = tx.send(Message::text(json!({ "op": 23, "d": { "transition_id": tid } }).to_string())).await;
                            } else if op == 22 {
                                dv.execute_transition(tid);
                            } else if op == 24 {
                                dv.prepare_epoch(d["epoch"].as_u64().unwrap_or(0), version);
                            }
                            for m in dave_out(dv) {
                                let _ = tx.send(m).await;
                            }
                        }
                        Some(5) => {
                            if let (Some(user), Some(ssrc)) = (d["user_id"].as_str(), d["ssrc"].as_u64()) {
                                ssrcs.retain(|_, u| u != user);
                                ssrcs.insert(ssrc as u32, user.to_string());
                            }
                        }
                        Some(13) => {
                            let user = d["user_id"].as_str().unwrap_or_default();
                            connected.remove(user);
                            ssrcs.retain(|_, u| u != user);
                        }
                        _ => {}
                    }
                }
                () = tick => {
                    if sent_beat && missed >= 3 {
                        let _ = tx.send(Message::Close(None)).await;
                        break 1005;
                    }
                    sent_beat = true;
                    missed += 1;
                    let _ = tx.send(Message::text(json!({ "op": 3, "d": { "t": crate::time::now_ms(), "seq_ack": seq_ack } }).to_string())).await;
                }
                _ = alive_tick => {
                    if let Some((s, remote, _)) = &udp {
                        let mut b = [0u8; 8];
                        b[..4].copy_from_slice(&keep_alive.to_le_bytes());
                        let _ = s.send_to(&b, *remote).await;
                        keep_alive = keep_alive.wrapping_add(1);
                    }
                }
                got = recv => {
                    let (Some(n), Some(m)) = (got, media.as_ref()) else { continue };
                    let b = &buf[..n];
                    if n <= 8 {
                        continue;
                    }
                    let Some(user) = ssrcs.get(&u32::from_be_bytes([b[8], b[9], b[10], b[11]])) else { continue };
                    if failed.contains(user) || b[1] & 0x7f != OPUS_PT || b[0] >> 6 != 2 {
                        continue;
                    }
                    let opened = open(m.xchacha, &m.key, b).ok_or(()).and_then(|p| match dave.as_mut() {
                        Some(d) => d.decrypt(p, user),
                        None => Ok(Some(p)),
                    });
                    let _ = match opened {
                        Ok(Some(opus)) => events.send(Event::Audio { user_id: user.clone(), opus }),
                        Ok(None) => Ok(()),
                        Err(()) => {
                            failed.insert(user.clone());
                            events.send(Event::Failed(user.clone()))
                        }
                    };
                    if let Some(d) = dave.as_mut() {
                        for m in dave_out(d) {
                            let _ = tx.send(m).await;
                        }
                    }
                }
                cmd = cmds.recv() => {
                    let Some(cmd) = cmd else {
                        let _ = tx.send(Message::Close(None)).await;
                        return;
                    };
                    // As `prepareAudioPacket` and `setSpeaking`: nothing until ready, or while resuming.
                    let (Some(m), Some((s, remote, ssrc)), false) = (media.as_mut(), &udp, resuming) else { continue };
                    let speaking = match &cmd {
                        Cmd::Audio(_) => true,
                        Cmd::Speaking(on) => *on,
                    };
                    if m.speaking != speaking {
                        m.speaking = speaking;
                        let op = json!({ "op": 5, "d": { "speaking": u8::from(speaking), "delay": 0, "ssrc": ssrc } });
                        let _ = tx.send(Message::text(op.to_string())).await;
                    }
                    if let Cmd::Audio(opus) = cmd
                        && let Some(opus) = match dave.as_mut() {
                            Some(d) => d.encrypt(opus),
                            None => Some(opus),
                        }
                    {
                        let mut header = [0u8; 12];
                        header[0] = 0x80;
                        header[1] = OPUS_PT;
                        header[2..4].copy_from_slice(&m.seq.to_be_bytes());
                        header[4..8].copy_from_slice(&m.ts.to_be_bytes());
                        header[8..].copy_from_slice(&ssrc.to_be_bytes());
                        m.nonce = m.nonce.wrapping_add(1);
                        let _ = s.send_to(&seal(m.xchacha, &m.key, m.nonce, &header, &opus), *remote).await;
                        m.seq = m.seq.wrapping_add(1);
                        m.ts = m.ts.wrapping_add(960);
                    }
                }
            }
        };
        // `onWsClose`: a code under 4000, or 4015, resumes once the connection was ready.
        if media.is_some() && (code < 4000 || code == 4015) {
            resuming = true;
            continue;
        }
        let _ = events.send(Event::Closed(code));
        return;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn opens_what_it_seals_in_both_modes() {
        let key = [7u8; 32];
        for xchacha in [false, true] {
            let header = [0x80, 120, 0, 1, 0, 0, 0, 2, 0, 0, 8, 174];
            let sealed = super::seal(xchacha, &key, 5, &header, &[1, 2, 3]);
            assert_eq!(&sealed[sealed.len() - 4..], [0, 0, 0, 5]);
            assert_eq!(super::open(xchacha, &key, &sealed), Some(vec![1, 2, 3]));
            let mut ext = header.to_vec();
            ext[0] |= 0x30;
            ext.extend([0xbe, 0xde, 0, 1]);
            let sealed = super::seal(xchacha, &key, 6, &ext, &[9, 9, 9, 9, 1, 2, 0, 2]);
            assert_eq!(super::open(xchacha, &key, &sealed), Some(vec![1, 2]));
            let mut forged = sealed.clone();
            forged[17] ^= 1;
            assert_eq!(super::open(xchacha, &key, &forged), None);
        }
        let mut reply = [0u8; 74];
        reply[1] = 2;
        reply[8..17].copy_from_slice(b"127.0.0.1");
        reply[72..].copy_from_slice(&5000u16.to_be_bytes());
        assert_eq!(super::discovered(&reply), Some(("127.0.0.1".into(), 5000)));
    }

    /// Against `fake-voice.cjs`: `GRYT_FAKE_VOICE=ws://127.0.0.1:<port> cargo test -p gryt-server fake_voice -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs the fake Discord voice endpoint"]
    async fn fake_voice() {
        let join = super::Join { endpoint: std::env::var("GRYT_FAKE_VOICE").unwrap(), server_id: "g1".into(), channel_id: "c1".into(), user_id: "111".into(), session_id: "sess".into(), token: "tok".into() };
        let (voice, mut events) = super::connect(join);
        let mut out: Vec<serde_json::Value> = vec![];
        let _ = tokio::time::timeout(std::time::Duration::from_secs(6), async {
            while let Some(e) = events.recv().await {
                match e {
                    super::Event::Ready => {
                        out.push(serde_json::json!(["ready"]));
                        for p in ["bb01", "bb02", "bb03"] {
                            voice.play(hex(p));
                        }
                        voice.set_speaking(false);
                    }
                    super::Event::Audio { user_id, opus } => {
                        let h: String = opus.iter().map(|b| format!("{b:02x}")).collect();
                        if h == "ff" {
                            voice.play(hex("bb04"));
                        }
                        out.push(serde_json::json!(["audio", user_id, h]));
                    }
                    super::Event::Failed(_) => out.push(serde_json::json!(["stream error", "Unsupported state or unable to authenticate data"])),
                    super::Event::Closed(code) => out.push(serde_json::json!(["closed", code])),
                }
            }
        })
        .await;
        println!("{}", serde_json::Value::from(out));
    }

    /// `ts-dave.cjs` against `fake-dave.cjs`: `GRYT_FAKE_VOICE=ws://127.0.0.1:<port> cargo test -p gryt-server fake_dave -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs the fake Discord voice endpoint"]
    async fn fake_dave() {
        let join = super::Join { endpoint: std::env::var("GRYT_FAKE_VOICE").unwrap(), server_id: "2002".into(), channel_id: "1001".into(), user_id: "111".into(), session_id: "sess".into(), token: "tok".into() };
        let (voice, mut events) = super::connect(join);
        let mut out: Vec<serde_json::Value> = vec![];
        let _ = tokio::time::timeout(std::time::Duration::from_secs(12), async {
            while let Some(e) = events.recv().await {
                match e {
                    super::Event::Ready => {
                        out.push(serde_json::json!(["ready"]));
                        voice.play(hex("bb00"));
                    }
                    super::Event::Audio { user_id, opus } => {
                        let h: String = opus.iter().map(|b| format!("{b:02x}")).collect();
                        if opus.len() == 2 {
                            voice.play(hex(&format!("cc{}", &h[2..])));
                        }
                        out.push(serde_json::json!(["audio", user_id, h]));
                    }
                    super::Event::Failed(user) => out.push(serde_json::json!(["stream error", user])),
                    super::Event::Closed(code) => out.push(serde_json::json!(["closed", code])),
                }
            }
        })
        .await;
        println!("{}", serde_json::Value::from(out));
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
}
