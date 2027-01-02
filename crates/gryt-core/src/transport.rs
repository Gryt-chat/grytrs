use crate::lang::tr;
use std::collections::HashMap;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;

use crate::session::{Action, Command, Event, Session};
use crate::socketio;
use crate::token_refresh::{refresh_delay_ms, token_expiry_ms, RETRY_DELAY_MS};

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

pub struct Request {
    pub name: String,
    pub payload: Value,
    pub attachments: Vec<Vec<u8>>,
    pub reply: oneshot::Sender<Reply>,
}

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

pub struct MlsChannels<'a> {
    pub requests: &'a mut UnboundedReceiver<Request>,
    pub pushes: UnboundedSender<Push>,
}

const MAX_EARLY: usize = 256;
const MAX_EARLY_BYTES: usize = 8 << 20;

// What the server pushed before it had proved who it is.
#[derive(Default)]
struct Early {
    held: Vec<Push>,
    bytes: usize,
}

impl Early {
    fn take_in(&mut self, push: Push) {
        self.bytes += push.name.len() + push.data.iter().map(|v| v.to_string().len()).sum::<usize>() + push.binary.iter().map(Vec::len).sum::<usize>();
        // More than that isn't kept. The log is read again once it's in.
        if self.held.len() < MAX_EARLY && self.bytes <= MAX_EARLY_BYTES {
            self.held.push(push);
        }
    }

    // Those that can go on now, in the order they came.
    fn let_out(&mut self, trusted: Option<bool>) -> Vec<Push> {
        let all = if trusted.is_some() { std::mem::take(self).held } else { vec![] };
        if trusted == Some(true) { all } else { vec![] }
    }
}

fn offline() -> Reply {
    Reply { data: vec![json!({ "ok": false, "error": "offline", "message": tr("Not signed in to this server yet.") })], binary: vec![] }
}

pub async fn refuse_while_down(requests: &mut UnboundedReceiver<Request>) {
    while let Some(r) = requests.recv().await {
        let _ = r.reply.send(offline());
    }
    std::future::pending::<()>().await;
}

pub async fn run(
    host: &str,
    secure: bool,
    session: &mut Session,
    commands: &mut UnboundedReceiver<Command>,
    on_event: impl FnMut(&Session, Event) -> bool,
) -> Result<(), Error> {
    run_with_mls(host, secure, session, commands, None, on_event).await
}

pub async fn run_with_mls(
    host: &str,
    secure: bool,
    session: &mut Session,
    commands: &mut UnboundedReceiver<Command>,
    mut mls: Option<MlsChannels<'_>>,
    mut on_event: impl FnMut(&Session, Event) -> bool,
) -> Result<(), Error> {
    let url = socketio::url(host, secure);
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(10), crate::tls::ws_connect(&url, false))
        .await
        .map_err(|_| Error::Connect("timed out".into()))?
        .map_err(|e| Error::Connect(e.to_string()))?;
    let (mut write, mut read) = stream.split();

    let mut beat = tokio::time::interval(std::time::Duration::from_secs(25));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut token_seen: Option<String> = session.access_token().map(String::from);
    let refresh = tokio::time::sleep_until(refresh_at(host, token_seen.as_deref()));
    tokio::pin!(refresh);

    let later = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(later);
    let mut later_frame: Option<String> = None;
    let timer = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(timer);
    let mut timer_set = false;

    // socket.io-client's ping timeout: a server that stops talking, without closing, counts as gone.
    let silence = tokio::time::sleep(std::time::Duration::from_millis(session.silence_ms()));
    tokio::pin!(silence);

    let mut reassembler = socketio::Reassembler::default();
    let mut early = Early::default();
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

        for push in early.let_out(session.trusts_server()) {
            if let Some(m) = &mls {
                let _ = m.pushes.send(push);
            }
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
                        early.take_in(Push { name, data, binary });
                    }
                    Some(Ok(Some(socketio::Packet::Event { name, data }))) if mls.is_some() && (name.starts_with("mls:") || name == "dm:history:asked") => {
                        early.take_in(Push { name, data, binary: vec![] });
                    }
                    Some(Ok(Some(p))) => pending = session.on_packet(p),
                    Some(Ok(None)) | None => {}
                    Some(Err(e)) => pending = vec![Action::Event(Event::Undecodable(e.to_string()))],
                }
                silence.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(session.silence_ms()));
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
            command = commands.recv() => match command {
                Some(c) => pending = session.apply(c).into_iter().collect(),
                None => {
                    let _ = write.close().await;
                    return Ok(());
                }
            },
            _ = &mut timer, if timer_set => {
                timer_set = false;
                pending = session.on_timer();
            }
            _ = &mut later, if later_frame.is_some() => {
                pending = later_frame.take().map(Action::Send).into_iter().collect();
            }
            _ = &mut refresh => {
                refresh.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(RETRY_DELAY_MS as u64));
                pending = session.apply(Command::RefreshToken).into_iter().collect();
            }
            _ = &mut silence => return Err(Error::Socket("ping timeout".into())),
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

    #[test]
    fn what_comes_early_waits_in_order_and_goes_when_the_server_is_refused() {
        let push = |n: usize, bytes: usize| Push { name: n.to_string(), data: vec![], binary: vec![vec![0; bytes]] };
        let mut e = Early::default();
        (0..3).for_each(|n| e.take_in(push(n, 1)));
        assert!(e.let_out(None).is_empty());
        assert_eq!(e.let_out(Some(true)).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["0", "1", "2"]);
        e.take_in(push(3, 1));
        assert!(e.let_out(Some(false)).is_empty() && e.let_out(Some(true)).is_empty());
        e.take_in(push(4, 9));
        e.take_in(push(5, MAX_EARLY_BYTES));
        assert_eq!(e.let_out(Some(true)).len(), 1, "too much at once isn't kept");
    }

    #[tokio::test]
    async fn a_pushed_message_waits_until_the_server_is_let_in() {
        use crate::identity::{Identity, SELF_ISSUER};
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = tcp.local_addr().unwrap().to_string();
        let (go, wait) = oneshot::channel::<()>();
        let _server = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            for frame in [r#"0{"sid":"a","upgrades":[],"pingInterval":9000,"pingTimeout":9000}"#, r#"40{"sid":"b"}"#, r#"42["mls:message",{"seq":1}]"#, r#"42["mls:message",{"seq":2}]"#] {
                ws.send(Message::Text(frame.into())).await.unwrap();
            }
            wait.await.unwrap();
            // An older server has no proof, and one that never had any is let in.
            ws.send(Message::Text(r#"42["server:identity",{"error":"identity_unavailable"}]"#.into())).await.unwrap();
            while ws.next().await.is_some() {}
        });
        let mut session = Session::new(Identity::from_secret(&[7u8; 32], SELF_ISSUER).unwrap(), "t", &host).with_pins(Default::default());
        let (_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let (_ask, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let (pushes, mut got) = tokio::sync::mpsc::unbounded_channel();
        let running = run_with_mls(&host, false, &mut session, &mut commands, Some(MlsChannels { requests: &mut requests, pushes }), |_, _| true);
        let check = async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            assert!(got.try_recv().is_err(), "nothing before that");
            go.send(()).unwrap();
            [got.recv().await.unwrap(), got.recv().await.unwrap()].map(|p| p.data[0]["seq"].as_u64())
        };
        tokio::select! {
            r = running => panic!("{r:?}"),
            seqs = tokio::time::timeout(std::time::Duration::from_secs(5), check) => assert_eq!(seqs.unwrap(), [Some(1), Some(2)]),
        }
    }

    #[tokio::test]
    async fn dropping_every_command_sender_closes_the_socket() {
        use crate::identity::{Identity, SELF_ISSUER};
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = tcp.local_addr().unwrap().to_string();
        let server = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            while let Some(Ok(m)) = ws.next().await {
                if m.is_close() {
                    return;
                }
            }
        });
        let mut session = Session::new(Identity::from_secret(&[7u8; 32], SELF_ISSUER).unwrap(), "t", &host);
        let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        drop(tx);
        let ran = tokio::time::timeout(std::time::Duration::from_secs(5), run(&host, false, &mut session, &mut commands, |_, _| true)).await;
        assert!(matches!(ran, Ok(Ok(()))), "{ran:?}");
        tokio::time::timeout(std::time::Duration::from_secs(5), server).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_server_that_goes_quiet_times_out() {
        use crate::identity::{Identity, SELF_ISSUER};
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = tcp.local_addr().unwrap().to_string();
        let _server = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            ws.send(Message::Text(r#"0{"sid":"a","upgrades":[],"pingInterval":200,"pingTimeout":100}"#.into())).await.unwrap();
            while ws.next().await.is_some() {}
        });
        let mut session = Session::new(Identity::from_secret(&[7u8; 32], SELF_ISSUER).unwrap(), "t", &host);
        let (_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let ran = tokio::time::timeout(std::time::Duration::from_secs(5), run(&host, false, &mut session, &mut commands, |_, _| true)).await;
        assert!(matches!(&ran, Ok(Err(Error::Socket(e))) if e == "ping timeout"), "{ran:?}");
    }
}
