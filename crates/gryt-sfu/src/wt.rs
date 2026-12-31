use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::{Response, StatusCode};

use crate::cert::Certs;
use crate::hub::{Hub, Out};

const TICKET_TTL: Duration = Duration::from_secs(30);
const MAX_HANDSHAKES: usize = 256;
const SESSION_DEADLINE: Duration = Duration::from_secs(10);

struct Ticket {
    peer_id: String,
    room_id: String,
    expires: Instant,
}

#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, Ticket>>);

impl Tickets {
    pub fn issue(&self, peer_id: &str, room_id: &str) -> String {
        let mut raw = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut raw);
        let token = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, raw);
        let now = Instant::now();
        let mut m = self.0.lock().unwrap();
        m.retain(|_, t| now <= t.expires);
        m.insert(token.clone(), Ticket { peer_id: peer_id.into(), room_id: room_id.into(), expires: now + TICKET_TTL });
        token
    }

    pub fn redeem(&self, token: &str) -> Option<(String, String)> {
        let t = self.0.lock().unwrap().remove(token)?;
        (Instant::now() <= t.expires).then_some((t.peer_id, t.room_id))
    }
}

pub fn ticket_of(query: Option<&str>) -> &str {
    query.unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("ticket=")).unwrap_or("")
}

pub const WS_QUEUE: usize = 20;
pub const WS_READ_LIMIT: usize = 4 + 8 + 1275;
pub const VIDEO_WS_QUEUE: usize = 1024;
pub const VIDEO_WS_READ_LIMIT: usize = 4 + crate::video::HEADER + crate::video::MAX_PIECE;

type Queue = tokio::sync::mpsc::Sender<tokio_tungstenite::tungstenite::Message>;

// One connection carries everything, so sound and requests go ahead of pictures that wait for room.
struct QueueOut {
    first: Queue,
    pictures: Queue,
}

impl Out for QueueOut {
    fn send(&self, b: &[u8]) {
        let queue = if crate::video::is_picture(&b[4..]) { &self.pictures } else { &self.first };
        let _ = queue.try_send(tokio_tungstenite::tungstenite::Message::Binary(Bytes::copy_from_slice(b)));
    }
}

pub async fn websocket(hub: Arc<Hub>, peer_id: String, room_id: String, ws: crate::conn::Stream, queue: usize) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::{Error, Message};
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = tokio::sync::mpsc::channel(queue);
    let (pictures, mut behind) = tokio::sync::mpsc::channel(queue);
    let stop = Arc::new(tokio::sync::Notify::new());
    let s = stop.clone();
    let Some(m) = hub.join_checked(&room_id, &peer_id, Box::new(QueueOut { first: tx.clone(), pictures }), Some(Box::new(move || s.notify_one()))) else { return };
    let writer_stop = stop.clone();
    let mut writer = tokio::spawn(async move {
        loop {
            let next = tokio::select! {
                biased;
                m = rx.recv() => m,
                Some(m) = behind.recv() => Some(m),
            };
            let Some(msg) = next else { return };
            let close = matches!(msg, Message::Close(_));
            if !matches!(tokio::time::timeout(Duration::from_secs(2), sink.send(msg)).await, Ok(Ok(()))) || close {
                return writer_stop.notify_one();
            }
        }
    });
    loop {
        tokio::select! {
            _ = stop.notified() => break,
            msg = stream.next() => match msg {
                Some(Ok(Message::Binary(b))) => hub.forward(&m, &b, Instant::now()),
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    log!("[{}] websocket session {peer_id} ended: {e}", if hub.kind.controls { "VIDEO" } else { "AUDIO" });
                    // gorilla's read limit answers 1009 before it drops the connection.
                    if matches!(e, Error::Capacity(_)) && tx.send(Message::Close(Some(CloseFrame { code: 1009.into(), reason: "".into() }))).await.is_ok() {
                        let _ = tokio::time::timeout(Duration::from_secs(2), &mut writer).await;
                    }
                    break;
                }
                None => break,
            },
        }
    }
    writer.abort();
    hub.leave(&m);
}

struct DatagramOut(Mutex<h3_datagram::datagram_handler::DatagramSender<h3_quinn::datagram::SendDatagramHandler, Bytes>>);

impl Out for DatagramOut {
    fn send(&self, b: &[u8]) {
        let _ = self.0.lock().unwrap().send_datagram(Bytes::copy_from_slice(b));
    }
}

type Stream = h3::server::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>;
type Session = h3_webtransport::server::WebTransportSession<h3_quinn::Connection, Bytes>;

pub struct Wt {
    bind: String,
    port: u16,
    hosts: Vec<String>,
    pub certs: Arc<Certs>,
    pub tickets: Tickets,
    audio: Arc<Hub>,
    video: Option<Arc<Hub>>,
    pub video_tickets: Tickets,
    handshakes: Arc<tokio::sync::Semaphore>,
    session_deadline: Duration,
}

impl Wt {
    pub fn new(bind: String, port: u16, hosts: Vec<String>, audio: Arc<Hub>, video: Option<Arc<Hub>>) -> Arc<Wt> {
        let ips: Vec<IpAddr> = hosts.iter().filter_map(|h| h.parse().ok()).collect();
        Arc::new(Wt { bind, port, hosts, certs: Arc::new(Certs::new(ips)), tickets: Tickets::default(), audio, video, video_tickets: Tickets::default(), handshakes: Arc::new(tokio::sync::Semaphore::new(MAX_HANDSHAKES)), session_deadline: SESSION_DEADLINE })
    }

    pub fn urls(&self, path: &str) -> Vec<String> {
        self.hosts.iter().map(|h| format!("https://{}/{path}", crate::udp::join_host_port(h, self.port))).collect()
    }

    fn endpoint(&self) -> Result<quinn::Endpoint, Box<dyn std::error::Error>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut tls = rustls::ServerConfig::builder_with_provider(provider).with_protocol_versions(&[&rustls::version::TLS13])?.with_no_client_auth().with_cert_resolver(self.certs.clone());
        tls.alpn_protocols = vec![b"h3".to_vec()];
        let cfg = quinn::ServerConfig::with_crypto(Arc::new(quinn::crypto::rustls::QuicServerConfig::try_from(tls)?));
        let runtime = quinn::default_runtime().ok_or("no async runtime")?;
        Ok(quinn::Endpoint::new(quinn::EndpointConfig::default(), Some(cfg), crate::udp::bind(&self.bind, self.port)?, runtime)?)
    }

    pub async fn serve(self: Arc<Self>) {
        let ep = match self.endpoint() {
            Ok(e) => e,
            Err(e) => return log!("❌ Audio transport stopped: {e}"),
        };
        while let Some(incoming) = ep.accept().await {
            let Ok(slot) = self.handshakes.clone().try_acquire_owned() else {
                incoming.refuse();
                continue;
            };
            let wt = self.clone();
            tokio::spawn(async move {
                let conn = incoming.await;
                drop(slot);
                if let Ok(conn) = conn {
                    wt.connection(conn).await;
                }
            });
        }
    }

    async fn connection(&self, conn: quinn::Connection) {
        let quic = conn.clone();
        match tokio::time::timeout(self.session_deadline, self.open_session(conn)).await {
            Ok(Some((hub, peer_id, room_id, session))) => session_loop(hub, &peer_id, &room_id, session).await,
            Ok(None) => {}
            // 0x100 is H3_NO_ERROR.
            Err(_) => quic.close(quinn::VarInt::from_u32(0x100), b""),
        }
    }

    async fn open_session(&self, conn: quinn::Connection) -> Option<(&Arc<Hub>, String, String, Session)> {
        let built = h3::server::builder().enable_webtransport(true).enable_extended_connect(true).enable_datagram(true).max_webtransport_sessions(1).send_grease(true).build(h3_quinn::Connection::new(conn)).await;
        let Ok(mut h3c) = built else { return None };
        while let Ok(Some(resolver)) = h3c.accept().await {
            let Ok((req, mut stream)) = resolver.resolve_request().await else { return None };
            let (hub, tickets) = match req.uri().path() {
                "/audio" => (&self.audio, &self.tickets),
                "/video" if self.video.is_some() => (self.video.as_ref().unwrap(), &self.video_tickets),
                _ => {
                    refuse(&mut stream, StatusCode::NOT_FOUND, "404 page not found\n").await;
                    continue;
                }
            };
            let protocol = req.extensions().get::<h3::ext::Protocol>();
            if req.method() != hyper::Method::CONNECT || protocol != Some(&h3::ext::Protocol::WEB_TRANSPORT) {
                refuse(&mut stream, StatusCode::BAD_REQUEST, "webtransport only\n").await;
                continue;
            }
            let Some((peer_id, room_id)) = tickets.redeem(ticket_of(req.uri().query())).filter(|(p, r)| hub.admitted(r, p)) else {
                refuse(&mut stream, StatusCode::UNAUTHORIZED, "no such ticket\n").await;
                continue;
            };
            let session = h3_webtransport::server::WebTransportSession::accept(req, stream, h3c).await.ok()?;
            return Some((hub, peer_id, room_id, session));
        }
        None
    }
}

async fn session_loop(hub: &Arc<Hub>, peer_id: &str, room_id: &str, session: h3_webtransport::server::WebTransportSession<h3_quinn::Connection, Bytes>) {
    let stop = Arc::new(tokio::sync::Notify::new());
    let s = stop.clone();
    let Some(m) = hub.join_checked(room_id, peer_id, Box::new(DatagramOut(Mutex::new(session.datagram_sender()))), Some(Box::new(move || s.notify_one()))) else { return };
    let mut reader = session.datagram_reader();
    loop {
        tokio::select! {
            _ = stop.notified() => break,
            d = reader.read_datagram() => match d {
                Ok(d) => hub.forward(&m, d.payload(), Instant::now()),
                Err(e) => {
                    log!("[AUDIO] session {peer_id} ended: {e}");
                    break;
                }
            },
        }
    }
    hub.leave(&m);
}

async fn refuse(stream: &mut Stream, status: StatusCode, body: &'static str) {
    let res = Response::builder().status(status).header("content-type", "text/plain; charset=utf-8").header("x-content-type-options", "nosniff").body(()).expect("static headers");
    if stream.send_response(res).await.is_ok() && stream.send_data(Bytes::from_static(body.as_bytes())).await.is_ok() {
        let _ = stream.finish().await;
    }
}

#[cfg(test)]
mod tests {
    use super::Out;

    #[test]
    fn sound_and_requests_do_not_queue_with_pictures() {
        let (first, mut ahead) = tokio::sync::mpsc::channel(1);
        let (pictures, mut behind) = tokio::sync::mpsc::channel(1);
        let out = super::QueueOut { first, pictures };
        let sent = |head: [u8; 3]| [&[0, 0, 0, 7], &head[..], &[0; 17]].concat();
        let (picture, sound, request) = (sent([2, 0, 1]), sent([2, 0, 0x81]), sent([3, 1, 1]));
        for b in [&picture, &picture, &sound] {
            out.send(b);
        }
        assert_eq!(ahead.try_recv().unwrap().into_data(), sound, "a full picture queue dropped the sound");
        assert_eq!(behind.try_recv().unwrap().into_data(), picture);
        out.send(&request);
        assert_eq!(ahead.try_recv().unwrap().into_data(), request);
        let voice = [&[0, 0, 0, 7, 1][..], &[0; 9]].concat();
        out.send(&voice);
        assert_eq!(ahead.try_recv().unwrap().into_data(), voice);
    }

    #[tokio::test]
    async fn a_handshake_past_the_cap_is_refused() {
        use std::sync::Arc;
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let wt = super::Wt::new("127.0.0.1".into(), port, vec!["127.0.0.1".into()], Arc::new(crate::hub::Hub::new(crate::hub::AUDIO)), None);
        let busy = wt.handshakes.clone().acquire_many_owned(super::MAX_HANDSHAKES as u32).await.unwrap();
        tokio::spawn(wt.clone().serve());
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_protocol_versions(&[&rustls::version::TLS13]).unwrap().with_root_certificates(rustls::RootCertStore::empty()).with_no_client_auth();
        tls.alpn_protocols = vec![b"h3".to_vec()];
        let mut client = quinn::Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap();
        client.set_default_client_config(quinn::ClientConfig::new(Arc::new(quinn::crypto::rustls::QuicClientConfig::try_from(tls).unwrap())));
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let refused = |e: &quinn::ConnectionError| matches!(e, quinn::ConnectionError::ConnectionClosed(c) if c.error_code == quinn::TransportErrorCode::CONNECTION_REFUSED);
        let full = client.connect(addr, "localhost").unwrap().await.unwrap_err();
        assert!(refused(&full), "{full}");
        drop(busy);
        let free = client.connect(addr, "localhost").unwrap().await.unwrap_err();
        assert!(!refused(&free), "refused with free slots: {free}");
    }

    #[tokio::test]
    async fn a_connection_that_never_opens_a_session_is_closed_at_the_deadline() {
        use std::sync::Arc;
        use std::time::Duration;
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut wt = super::Wt::new("127.0.0.1".into(), port, vec!["127.0.0.1".into()], Arc::new(crate::hub::Hub::new(crate::hub::AUDIO)), None);
        Arc::get_mut(&mut wt).unwrap().session_deadline = Duration::from_millis(300);
        let mut roots = rustls::RootCertStore::empty();
        roots.add(wt.certs.current().unwrap().0.cert[0].clone()).unwrap();
        tokio::spawn(wt.clone().serve());
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_protocol_versions(&[&rustls::version::TLS13]).unwrap().with_root_certificates(roots).with_no_client_auth();
        tls.alpn_protocols = vec![b"h3".to_vec()];
        let mut client = quinn::Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap();
        client.set_default_client_config(quinn::ClientConfig::new(Arc::new(quinn::crypto::rustls::QuicClientConfig::try_from(tls).unwrap())));
        let conn = client.connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)), "127.0.0.1").unwrap().await.unwrap();
        let start = std::time::Instant::now();
        let closed = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await.expect("still open after the deadline");
        assert!(matches!(closed, quinn::ConnectionError::ApplicationClosed(_)), "{closed}");
        assert!(start.elapsed() >= Duration::from_millis(200), "closed before the deadline");
    }

    #[test]
    fn a_ticket_redeems_once() {
        let t = super::Tickets::default();
        let token = t.issue("p", "r");
        assert_eq!(token.len(), 43);
        assert_eq!(t.redeem(&token), Some(("p".into(), "r".into())));
        assert_eq!(t.redeem(&token), None);
        assert_eq!(t.redeem(""), None);
    }
}
