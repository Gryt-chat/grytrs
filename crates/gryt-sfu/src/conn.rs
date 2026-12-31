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
    Drop,
}

#[derive(Clone)]
pub struct Conn {
    pub id: String,
    tx: mpsc::UnboundedSender<Out>,
    binary_queued: Arc<AtomicUsize>,
}

const MAX_BINARY_QUEUED: usize = 256;
// A member that stops reading would otherwise hold its task, socket and queue forever.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

impl Conn {
    pub fn send(&self, event: &str, data: String) {
        let _ = self.tx.send(Out::Text(format!("{}\n", serde_json::json!({ "event": event, "data": data }))));
    }

    pub fn send_json(&self, event: &str, data: &Value) {
        self.send(event, data.to_string());
    }

    pub fn send_binary(&self, b: Vec<u8>) {
        if self.binary_queued.fetch_add(1, Relaxed) >= MAX_BINARY_QUEUED || self.tx.send(Out::Binary(b)).is_err() {
            self.binary_queued.fetch_sub(1, Relaxed);
        }
    }

    pub fn close(&self) {
        let _ = self.tx.send(Out::Drop);
    }

    pub fn close_with(&self, code: u16, reason: &str) {
        let _ = self.tx.send(Out::Close(code, reason.into()));
    }

    #[cfg(test)]
    pub(crate) fn detached(id: &str) -> Conn {
        Conn { id: id.into(), tx: mpsc::unbounded_channel().0, binary_queued: Arc::default() }
    }
}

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
    Closed,
    Failed,
    TimedOut,
}

pub struct Reader {
    rx: futures_util::stream::SplitStream<Stream>,
    deadline: Duration,
    dropped: Arc<Notify>,
    pub done: bool,
}

impl Reader {
    pub async fn next(&mut self) -> Read {
        let mut until = tokio::time::Instant::now() + self.deadline;
        loop {
            let read = async {
                if self.deadline.is_zero() { Ok(self.rx.next().await) } else { tokio::time::timeout_at(until, self.rx.next()).await }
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
                    self.done = true;
                    let _ = tokio::time::timeout(Duration::from_millis(500), self.rx.next()).await;
                    return if code == 1000 || code == 1001 { Read::Closed } else { Read::Failed };
                }
                // As gorilla does: messages and pongs show the peer is there, its own pings don't.
                Ok(Some(Ok(Message::Pong(_)))) => until = tokio::time::Instant::now() + self.deadline,
                Ok(Some(Ok(_))) => continue,
                _ => return Read::Failed,
            }
        }
    }
}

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
                        if !matches!(tokio::time::timeout(WRITE_TIMEOUT, sink.send(Message::text(t))).await, Ok(Ok(()))) {
                            told.notify_one();
                            return;
                        }
                    }
                    Some(Out::Binary(b)) => {
                        queued.fetch_sub(1, Relaxed);
                        if !matches!(tokio::time::timeout(WRITE_TIMEOUT, sink.send(Message::binary(b))).await, Ok(Ok(()))) {
                            told.notify_one();
                            return;
                        }
                    }
                    Some(Out::Close(code, reason)) => {
                        let reason: String = reason.chars().take(123).collect();
                        let _ = tokio::time::timeout(Duration::from_secs(2), sink.send(Message::Close(Some(CloseFrame { code: CloseCode::from(code), reason: reason.into() })))).await;
                        told.notify_one();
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

pub fn finish(conn: &Conn, reader: &Reader, ended: &Ended) {
    if reader.done {
        let _ = conn.tx.send(Out::Drop);
        return;
    }
    let (code, reason) = ended.frame();
    let _ = conn.tx.send(Out::Close(code, reason.into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_write_timeout_ends_the_read_side_too() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let svc = hyper::service::service_fn(move |req| {
                let tx = tx.clone();
                async move {
                    let res = crate::http::upgrade(req, None, move |ws| async move {
                        let _ = tx.lock().unwrap().take().map(|t| t.send(ws));
                    });
                    Ok::<_, std::convert::Infallible>(res.unwrap())
                }
            });
            let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), svc).with_upgrades().await;
        });
        // The client never reads, so the server's writes back up until one times out.
        let (_client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();
        let (conn, mut reader, _writer) = open(rx.await.unwrap(), "c".into(), Duration::ZERO, Duration::ZERO);
        for _ in 0..64 {
            conn.send_binary(vec![0; 1 << 20]);
        }
        let read = tokio::time::timeout(Duration::from_secs(600), reader.next()).await;
        assert!(matches!(read, Ok(Read::Failed)) && reader.done, "the reader outlived a writer that gave up");
    }

    #[tokio::test]
    async fn pongs_keep_a_quiet_peer_alive_and_its_own_pings_do_not() {
        for frame in [Message::Ping(Vec::new().into()), Message::Pong(Vec::new().into())] {
            let pong = matches!(frame, Message::Pong(_));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
            tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let svc = hyper::service::service_fn(move |req| {
                    let tx = tx.clone();
                    async move {
                        let res = crate::http::upgrade(req, None, move |ws| async move {
                            let _ = tx.lock().unwrap().take().map(|t| t.send(ws));
                        });
                        Ok::<_, std::convert::Infallible>(res.unwrap())
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), svc).with_upgrades().await;
            });
            let (mut client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();
            let (_conn, mut reader, _writer) = open(rx.await.unwrap(), "c".into(), Duration::from_millis(250), Duration::from_millis(500));
            let started = tokio::time::Instant::now();
            let sender = tokio::spawn(async move {
                for _ in 0..30 {
                    let _ = client.send(frame.clone()).await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                std::future::pending::<()>().await
            });
            let read = tokio::time::timeout(Duration::from_secs(5), reader.next()).await;
            let lasted = started.elapsed();
            sender.abort();
            assert!(matches!(read, Ok(Read::TimedOut)), "a peer that never answered our pings was still read after 5 s");
            if pong {
                assert!(lasted >= Duration::from_millis(1500), "pongs every 50 ms timed out after {lasted:?}");
            } else {
                assert!(lasted < Duration::from_millis(1200), "the peer's own pings kept it alive for {lasted:?}");
            }
        }
    }
}
