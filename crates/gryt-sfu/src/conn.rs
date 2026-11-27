//! `internal/websocket/connection.go` and `keepalive.go`: one WebSocket with a writer task, pings
//! every interval, a read deadline the pongs push back, and the close codes Go sends. One
//! difference: a peer's close is echoed with its reason, where gorilla echoes the code alone.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;

use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

pub type Stream = WebSocketStream<TokioIo<Upgraded>>;

enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16, String),
    /// A bare close: the peer sees 1006, as Go's `Conn.Close` gives it.
    Drop,
}

/// What other tasks hold to write to a connection.
#[derive(Clone)]
pub struct Conn {
    pub id: String,
    tx: mpsc::UnboundedSender<Out>,
    binary_queued: Arc<AtomicUsize>,
}

/// Virtual voice frames waiting to be written; past this a slow server connection loses them.
const MAX_BINARY_QUEUED: usize = 256;

impl Conn {
    /// `WriteJSON` of the envelope, with Go's trailing newline.
    pub fn send(&self, event: &str, data: String) {
        let _ = self.tx.send(Out::Text(format!("{}\n", serde_json::json!({ "event": event, "data": data }))));
    }

    pub fn send_json(&self, event: &str, data: &Value) {
        self.send(event, data.to_string());
    }

    /// Dropped rather than queued when the connection is behind, so a room never waits on it.
    pub fn send_binary(&self, b: Vec<u8>) {
        if self.binary_queued.fetch_add(1, Relaxed) >= MAX_BINARY_QUEUED || self.tx.send(Out::Binary(b)).is_err() {
            self.binary_queued.fetch_sub(1, Relaxed);
        }
    }

    pub fn close(&self) {
        let _ = self.tx.send(Out::Drop);
    }
}

/// Why a handler ended, for the close frame.
pub enum Ended {
    Normal,
    Full,
    Unresponsive,
    Error,
}

impl Ended {
    fn frame(&self) -> (u16, &'static str) {
        match self {
            Ended::Normal => (1000, ""),
            Ended::Full => (1013, "server full"),
            Ended::Unresponsive => (4000, "ping timeout"),
            Ended::Error => (1011, "sfu error"),
        }
    }
}

pub enum Read {
    Text(String),
    Binary(Vec<u8>),
    /// A close frame with 1000 or 1001.
    Closed,
    Failed,
    TimedOut,
}

pub struct Reader {
    rx: futures_util::stream::SplitStream<Stream>,
    deadline: Duration,
    dropped: Arc<Notify>,
    /// The peer sent a close frame, or the socket was dropped: no close frame goes back.
    pub done: bool,
}

impl Reader {
    /// The next data frame; a pong or ping only pushes the deadline back.
    pub async fn next(&mut self) -> Read {
        loop {
            let read = async {
                if self.deadline.is_zero() { Ok(self.rx.next().await) } else { tokio::time::timeout(self.deadline, self.rx.next()).await }
            };
            let got = tokio::select! {
                g = read => g,
                () = self.dropped.notified() => {
                    self.done = true;
                    return Read::Failed;
                }
            };
            match got {
                Err(_) => return Read::TimedOut,
                Ok(Some(Ok(Message::Text(t)))) => return Read::Text(t.to_string()),
                Ok(Some(Ok(Message::Binary(b)))) => return Read::Binary(b.to_vec()),
                Ok(Some(Ok(Message::Close(f)))) => {
                    let code = f.map_or(1005, |f| u16::from(f.code));
                    // One more poll writes tungstenite's echo of the close, as gorilla's handler does.
                    self.done = true;
                    let _ = tokio::time::timeout(Duration::from_millis(500), self.rx.next()).await;
                    return if code == 1000 || code == 1001 { Read::Closed } else { Read::Failed };
                }
                Ok(Some(Ok(_))) => continue,
                _ => return Read::Failed,
            }
        }
    }
}

/// Splits the socket: a writer task that also pings, and the reader for the handler.
pub fn open(ws: Stream, id: String, ping: Duration, pong_timeout: Duration) -> (Conn, Reader, tokio::task::JoinHandle<()>) {
    let (mut sink, rx) = ws.split();
    let (tx, mut out) = mpsc::unbounded_channel::<Out>();
    let dropped = Arc::new(Notify::new());
    let told = dropped.clone();
    let binary_queued = Arc::new(AtomicUsize::new(0));
    let queued = binary_queued.clone();
    let writer = tokio::spawn(async move {
        let mut ticker = (!ping.is_zero() && !pong_timeout.is_zero()).then(|| tokio::time::interval_at(tokio::time::Instant::now() + ping, ping));
        loop {
            let next = async {
                match &mut ticker {
                    Some(t) => {
                        t.tick().await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                msg = out.recv() => match msg {
                    Some(Out::Text(t)) => {
                        if sink.send(Message::text(t)).await.is_err() {
                            return;
                        }
                    }
                    Some(Out::Binary(b)) => {
                        queued.fetch_sub(1, Relaxed);
                        if sink.send(Message::binary(b)).await.is_err() {
                            return;
                        }
                    }
                    Some(Out::Close(code, reason)) => {
                        let reason: String = reason.chars().take(123).collect();
                        let _ = tokio::time::timeout(Duration::from_secs(2), sink.send(Message::Close(Some(CloseFrame { code: CloseCode::from(code), reason: reason.into() })))).await;
                        return;
                    }
                    Some(Out::Drop) => {
                        told.notify_one();
                        return;
                    }
                    None => return,
                },
                () = next => {
                    let _ = tokio::time::timeout(Duration::from_secs(10), sink.send(Message::Ping(Vec::new().into()))).await;
                }
            }
        }
    });
    let deadline = if ping.is_zero() || pong_timeout.is_zero() { Duration::ZERO } else { pong_timeout };
    (Conn { id, tx, binary_queued }, Reader { rx, deadline, dropped, done: false }, writer)
}

/// `CloseWithReason`, once the handler is done; nothing when the socket is already closing.
pub fn finish(conn: &Conn, reader: &Reader, ended: &Ended) {
    if reader.done {
        let _ = conn.tx.send(Out::Drop);
        return;
    }
    let (code, reason) = ended.frame();
    let _ = conn.tx.send(Out::Close(code, reason.into()));
}
