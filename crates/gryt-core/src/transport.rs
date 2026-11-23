//! The WebSocket underneath the session. Thin on purpose: it writes what the
//! session says to write and hands back what it read.
//!
//! No heartbeat timer. In Engine.IO v4 the server pings and the client answers,
//! so replying to a `2` is the whole of it.

use std::collections::HashMap;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;

use crate::session::{Action, Command, Event, Session};
use crate::socketio;
use crate::token_refresh::{refresh_delay_ms, token_expiry_ms, RETRY_DELAY_MS};

/// When to refresh this server's token next, from its expiry. NaN, from a token
/// with no `exp`, is now, as a browser timer reads it.
fn refresh_at(host: &str, token: Option<&str>) -> tokio::time::Instant {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let delay = refresh_delay_ms(host, token.and_then(token_expiry_ms), now_ms);
    let delay = if delay.is_finite() { delay.max(0.0) } else { 0.0 };
    tokio::time::Instant::now() + std::time::Duration::from_millis(delay as u64)
}

#[derive(Debug)]
pub enum Error {
    Connect(String),
    Socket(String),
    Closed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "could not connect: {e}"),
            Self::Socket(e) => write!(f, "socket: {e}"),
            Self::Closed => write!(f, "server closed the connection"),
        }
    }
}

impl std::error::Error for Error {}

/// One `mls:*` request. The access token is added on the way out, and `reply` gets the ack.
pub struct Request {
    pub name: String,
    pub payload: Value,
    /// What the payload's placeholders stand for, in order.
    pub attachments: Vec<Vec<u8>>,
    pub reply: oneshot::Sender<Reply>,
}

/// An ack, or an `mls:*` push. Placeholders in `data` name `binary`.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub data: Vec<Value>,
    pub binary: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Push {
    pub name: String,
    pub data: Vec<Value>,
    pub binary: Vec<Vec<u8>>,
}

/// The MLS driver's side of the connection: its requests in, the server's `mls:*` pushes out.
pub struct MlsChannels<'a> {
    pub requests: &'a mut UnboundedReceiver<Request>,
    pub pushes: UnboundedSender<Push>,
}

fn offline() -> Reply {
    Reply { data: vec![json!({ "ok": false, "error": "offline", "message": "Not signed in to this server yet." })], binary: vec![] }
}

/// Between connections: every MLS request is answered `offline` at once, not left to time out.
pub async fn refuse_while_down(requests: &mut UnboundedReceiver<Request>) {
    while let Some(r) = requests.recv().await {
        let _ = r.reply.send(offline());
    }
    std::future::pending::<()>().await;
}

/// Connects, runs the handshake, then carries frames both ways until the socket
/// closes or `on_event` returns false. `commands` lets another thread drive it.
pub async fn run(
    host: &str,
    secure: bool,
    session: &mut Session,
    commands: &mut UnboundedReceiver<Command>,
    on_event: impl FnMut(&Session, Event) -> bool,
) -> Result<(), Error> {
    run_with_mls(host, secure, session, commands, None, on_event).await
}

/// `run`, also carrying the MLS driver's requests and the server's `mls:*` pushes.
pub async fn run_with_mls(
    host: &str,
    secure: bool,
    session: &mut Session,
    commands: &mut UnboundedReceiver<Command>,
    mut mls: Option<MlsChannels<'_>>,
    mut on_event: impl FnMut(&Session, Event) -> bool,
) -> Result<(), Error> {
    let url = socketio::url(host, secure);
    let (stream, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|e| Error::Connect(e.to_string()))?;
    let (mut write, mut read) = stream.split();

    // Asking for a member-list broadcast is what keeps presence current, and
    // the round trip gives the status line something true to say. The first
    // tick fires immediately, which is harmless before the tokens arrive
    // because `emit` answers None until then.
    let mut beat = tokio::time::interval(std::time::Duration::from_secs(25));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    // Planned from the token's expiry and planned again whenever it changes,
    // as Gryt's `useSockets` does per server.
    let mut token_seen: Option<String> = session.access_token().map(String::from);
    let refresh = tokio::time::sleep_until(refresh_at(host, token_seen.as_deref()));
    tokio::pin!(refresh);

    let later = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(later);
    let mut later_frame: Option<String> = None;
    let timer = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(timer);
    let mut timer_set = false;

    let mut reassembler = socketio::Reassembler::default();
    let mut acks: HashMap<u64, oneshot::Sender<Reply>> = HashMap::new();
    let mut next_id: u64 = 0;
    let mut binary_out: Vec<Vec<u8>> = Vec::new();

    let mut pending = session.start();
    loop {
        for action in pending.drain(..) {
            match action {
                Action::Send(frame) => write
                    .send(Message::Text(frame.into()))
                    .await
                    .map_err(|e| Error::Socket(e.to_string()))?,
                Action::Event(e) => {
                    if !on_event(session, e) {
                        let _ = write.close().await;
                        return Ok(());
                    }
                }
                Action::SendLater { delay_ms, frame } => {
                    later.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(delay_ms));
                    later_frame = Some(frame);
                }
                Action::CancelLater => later_frame = None,
                Action::Timer { delay_ms } => {
                    timer.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(delay_ms));
                    timer_set = true;
                }
            }
        }

        // A request's attachments follow its header, before any other frame.
        for bytes in binary_out.drain(..) {
            write.send(Message::Binary(bytes.into())).await.map_err(|e| Error::Socket(e.to_string()))?;
        }

        if session.access_token() != token_seen.as_deref() {
            token_seen = session.access_token().map(String::from);
            refresh.as_mut().reset(refresh_at(host, token_seen.as_deref()));
        }

        tokio::select! {
            incoming = read.next() => {
                let msg = match incoming {
                    Some(Ok(m)) => m,
                    Some(Err(e)) => return Err(Error::Socket(e.to_string())),
                    None => return Err(Error::Closed),
                };
                let packet = match msg {
                    Message::Text(t) => Some(reassembler.text(&t)),
                    Message::Binary(b) => Some(reassembler.binary(&b)),
                    Message::Close(_) => return Err(Error::Closed),
                    Message::Ping(p) => {
                        write.send(Message::Pong(p)).await.map_err(|e| Error::Socket(e.to_string()))?;
                        None
                    }
                    Message::Pong(_) | Message::Frame(_) => None,
                };
                match packet {
                    Some(Ok(Some(socketio::Packet::Ack { id, data, binary }))) => {
                        if let Some(reply) = acks.remove(&id) {
                            let _ = reply.send(Reply { data, binary });
                        }
                    }
                    Some(Ok(Some(socketio::Packet::BinaryEvent { name, data, binary }))) if mls.is_some() => {
                        let _ = mls.as_ref().unwrap().pushes.send(Push { name, data, binary });
                    }
                    Some(Ok(Some(socketio::Packet::Event { name, data }))) if mls.is_some() && (name.starts_with("mls:") || name == "dm:history:asked") => {
                        let _ = mls.as_ref().unwrap().pushes.send(Push { name, data, binary: vec![] });
                    }
                    Some(Ok(Some(p))) => pending = session.on_packet(p),
                    Some(Ok(None)) | None => {}
                    Some(Err(e)) => pending = vec![Action::Event(Event::Undecodable(e.to_string()))],
                }
            }
            request = async { mls.as_mut().unwrap().requests.recv().await }, if mls.is_some() => {
                let Some(r) = request else {
                    mls = None;
                    continue;
                };
                let Some(token) = session.access_token() else {
                    let _ = r.reply.send(offline());
                    continue;
                };
                let mut payload = r.payload;
                if let Value::Object(map) = &mut payload {
                    map.insert("accessToken".into(), json!(token));
                }
                next_id += 1;
                acks.insert(next_id, r.reply);
                pending = vec![Action::Send(socketio::encode_request(&r.name, &[payload], next_id, r.attachments.len()))];
                binary_out = r.attachments;
                continue;
            }
            command = commands.recv() => {
                // The sender going away is not a reason to drop the connection.
                if let Some(c) = command {
                    pending = session.apply(c).into_iter().collect();
                }
            }
            _ = &mut timer, if timer_set => {
                timer_set = false;
                pending = session.on_timer();
            }
            _ = &mut later, if later_frame.is_some() => {
                pending = later_frame.take().map(Action::Send).into_iter().collect();
            }
            _ = &mut refresh => {
                // Answered or not, look again later. An answer re-plans before this is due.
                refresh.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(RETRY_DELAY_MS as u64));
                pending = session.apply(Command::RefreshToken).into_iter().collect();
            }
            _ = beat.tick() => {
                pending = [Command::Heartbeat, Command::Ping]
                    .into_iter()
                    .filter_map(|c| session.apply(c))
                    .collect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_request_between_connections_is_answered_offline() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (reply, answer) = oneshot::channel();
        tx.send(Request { name: "mls:send".into(), payload: Value::Null, attachments: vec![], reply }).unwrap();
        tokio::select! {
            _ = refuse_while_down(&mut rx) => unreachable!(),
            r = answer => assert_eq!(r.unwrap().data[0]["error"], "offline"),
        }
    }
}
