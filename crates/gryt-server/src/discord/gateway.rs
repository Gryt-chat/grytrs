//! Discord's gateway as discord.js's `WebSocketShard` runs it for one shard: hello, heartbeats
//! with a missed ack read as a dead link, identify or resume, and reconnecting until a close
//! code says it never will work.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

pub(crate) enum Event {
    Dispatch(String, Value),
    /// A close code reconnecting won't fix; the connection has stopped.
    Fatal(u16),
}

/// Bad token, bad shard, bad version, bad or disallowed intents.
fn fatal(code: u16) -> bool {
    code == 4004 || (4010..=4014).contains(&code)
}

/// Sending ops after the connection is up; dropping it disconnects.
pub(crate) struct Gateway {
    out: mpsc::UnboundedSender<Value>,
}

impl Gateway {
    pub(crate) fn send(&self, op: Value) {
        let _ = self.out.send(op);
    }
}

#[derive(Default)]
struct Session {
    id: Option<String>,
    resume_url: Option<String>,
    seq: Option<i64>,
}

enum Ended {
    /// Reconnect, resuming when the session allows.
    Again,
    Fatal(u16),
    Stopped,
}

/// `url` is where to connect; the bridge reads it from `GET /gateway/bot`.
pub(crate) fn connect(token: &str, intents: u64, url: String) -> (Gateway, mpsc::UnboundedReceiver<Event>) {
    let (out, mut outgoing) = mpsc::unbounded_channel::<Value>();
    let (events, rx) = mpsc::unbounded_channel();
    let token = token.to_string();
    tokio::spawn(async move {
        let mut session = Session::default();
        let mut failures = 0u32;
        loop {
            let target = session.resume_url.clone().filter(|_| session.id.is_some()).unwrap_or_else(|| url.clone());
            match run(&token, intents, &target, &mut session, &mut outgoing, &events).await {
                Ended::Stopped => return,
                Ended::Fatal(code) => {
                    let _ = events.send(Event::Fatal(code));
                    return;
                }
                Ended::Again => {}
            }
            failures = (failures + 1).min(6);
            tokio::time::sleep(Duration::from_millis(500 * u64::from(failures))).await;
            if events.is_closed() {
                return;
            }
        }
    });
    (Gateway { out }, rx)
}

async fn run(token: &str, intents: u64, url: &str, s: &mut Session, outgoing: &mut mpsc::UnboundedReceiver<Value>, events: &mpsc::UnboundedSender<Event>) -> Ended {
    let Ok(Ok((ws, _))) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(format!("{url}/?v=10&encoding=json"))).await else { return Ended::Again };
    let (mut tx, mut rx) = ws.split();
    let hello = loop {
        match tokio::time::timeout(Duration::from_secs(15), rx.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<Value>(&t) {
                Ok(v) if v["op"] == 10 => break v,
                _ => continue,
            },
            Ok(Some(Ok(Message::Close(f)))) => return closed(f, s),
            Ok(Some(Ok(_))) => continue,
            _ => return Ended::Again,
        }
    };
    let every = Duration::from_millis(hello["d"]["heartbeat_interval"].as_u64().unwrap_or(41_250).max(1000));
    let first = if let (Some(id), Some(seq)) = (&s.id, s.seq) {
        json!({ "op": 6, "d": { "token": token, "session_id": id, "seq": seq } })
    } else {
        json!({ "op": 2, "d": { "token": token, "intents": intents, "properties": { "os": std::env::consts::OS, "browser": "gryt", "device": "gryt" } } })
    };
    if tx.send(Message::text(first.to_string())).await.is_err() {
        return Ended::Again;
    }
    // The first beat lands somewhere inside the interval, as Discord asks.
    let jitter = Duration::from_millis(crate::time::now_ms().unsigned_abs() % every.as_millis() as u64);
    let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + jitter, every);
    let mut acked = true;
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if !acked {
                    let _ = tx.send(Message::Close(None)).await;
                    return Ended::Again;
                }
                acked = false;
                if tx.send(Message::text(json!({ "op": 1, "d": s.seq }).to_string())).await.is_err() {
                    return Ended::Again;
                }
            }
            op = outgoing.recv() => match op {
                Some(op) => {
                    if tx.send(Message::text(op.to_string())).await.is_err() {
                        return Ended::Again;
                    }
                }
                None => {
                    let _ = tx.send(Message::Close(None)).await;
                    return Ended::Stopped;
                }
            },
            msg = rx.next() => {
                let v = match msg {
                    Some(Ok(Message::Text(t))) => match serde_json::from_str::<Value>(&t) {
                        Ok(v) => v,
                        Err(_) => continue,
                    },
                    Some(Ok(Message::Close(f))) => return closed(f, s),
                    Some(Ok(_)) => continue,
                    _ => return Ended::Again,
                };
                match v["op"].as_i64() {
                    Some(0) => {
                        if let Some(seq) = v["s"].as_i64() {
                            s.seq = Some(seq);
                        }
                        let t = v["t"].as_str().unwrap_or_default().to_string();
                        if t == "READY" {
                            s.id = v["d"]["session_id"].as_str().map(String::from);
                            s.resume_url = v["d"]["resume_gateway_url"].as_str().map(String::from);
                        }
                        if events.send(Event::Dispatch(t, v["d"].clone())).is_err() {
                            return Ended::Stopped;
                        }
                    }
                    Some(1) => {
                        if tx.send(Message::text(json!({ "op": 1, "d": s.seq }).to_string())).await.is_err() {
                            return Ended::Again;
                        }
                    }
                    Some(7) => return Ended::Again,
                    Some(9) => {
                        if v["d"] != true {
                            *s = Session::default();
                        }
                        tokio::time::sleep(Duration::from_millis(1000 + crate::time::now_ms().unsigned_abs() % 4000)).await;
                        return Ended::Again;
                    }
                    Some(11) => acked = true,
                    _ => {}
                }
            }
        }
    }
}

fn closed(frame: Option<CloseFrame>, s: &mut Session) -> Ended {
    let code = frame.map_or(1000, |f| u16::from(f.code));
    if fatal(code) {
        return Ended::Fatal(code);
    }
    // A bad sequence or a timed-out session can't be resumed.
    if code == 4007 || code == 4009 {
        *s = Session::default();
    }
    Ended::Again
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;

    async fn next_op(ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> Value {
        loop {
            if let Some(Ok(Message::Text(t))) = ws.next().await {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["op"] != 1 {
                    return v;
                }
            }
        }
    }

    #[tokio::test]
    async fn identifies_resumes_and_stops_on_a_bad_token() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let resume = url.clone();
        let fake = tokio::spawn(async move {
            let hello = Message::text(json!({ "op": 10, "d": { "heartbeat_interval": 45000 } }).to_string());
            let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
            ws.send(hello.clone()).await.unwrap();
            let identify = next_op(&mut ws).await;
            ws.send(Message::text(json!({ "op": 0, "s": 1, "t": "READY", "d": { "session_id": "abc", "resume_gateway_url": resume } }).to_string())).await.unwrap();
            ws.send(Message::text(json!({ "op": 7, "d": null }).to_string())).await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
            ws.send(hello).await.unwrap();
            let resumed = next_op(&mut ws).await;
            ws.close(Some(CloseFrame { code: 4004.into(), reason: "".into() })).await.unwrap();
            (identify, resumed)
        });
        let (_gw, mut events) = super::connect("tok", 34691, url);
        let Some(super::Event::Dispatch(t, d)) = events.recv().await else { panic!("no dispatch") };
        assert_eq!((t.as_str(), d["session_id"].as_str()), ("READY", Some("abc")));
        assert!(matches!(events.recv().await, Some(super::Event::Fatal(4004))));
        let (identify, resumed) = fake.await.unwrap();
        assert_eq!((identify["op"].as_i64(), identify["d"]["token"].as_str(), identify["d"]["intents"].as_u64()), (Some(2), Some("tok"), Some(34691)));
        assert_eq!(resumed, json!({ "op": 6, "d": { "token": "tok", "session_id": "abc", "seq": 1 } }));
    }

    /// Against Discord itself: hello, then identify with a made-up token, which it closes with 4004.
    #[tokio::test]
    #[ignore = "reaches discord.com"]
    async fn discord_refuses_a_made_up_token() {
        let (_gw, mut events) = super::connect("not-a-token", super::super::INTENTS, "wss://gateway.discord.gg".into());
        let got = tokio::time::timeout(std::time::Duration::from_secs(20), events.recv()).await.unwrap();
        assert!(matches!(got, Some(super::Event::Fatal(4004))));
    }
}
