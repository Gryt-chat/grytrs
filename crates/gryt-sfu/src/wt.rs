//! `server.go`: WebTransport over HTTP/3 on `AUDIO_TRANSPORT_PORT`, for browsers, into the same
//! hubs as the UDP sessions.

use std::net::IpAddr;
use std::sync::Arc;

use bytes::Bytes;
use hyper::{Response, StatusCode};

use crate::cert::Certs;

type Stream = h3::server::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>;

pub struct Wt {
    port: u16,
    hosts: Vec<String>,
    pub certs: Arc<Certs>,
}

impl Wt {
    pub fn new(port: u16, hosts: Vec<String>) -> Arc<Wt> {
        let ips: Vec<IpAddr> = hosts.iter().filter_map(|h| h.parse().ok()).collect();
        Arc::new(Wt { port, hosts, certs: Arc::new(Certs::new(ips)) })
    }

    /// `https://<host>:<port>/<path>` for each public address.
    pub fn urls(&self, path: &str) -> Vec<String> {
        self.hosts.iter().map(|h| format!("https://{}/{path}", crate::udp::join_host_port(h, self.port))).collect()
    }

    fn endpoint(&self) -> Result<quinn::Endpoint, Box<dyn std::error::Error>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut tls = rustls::ServerConfig::builder_with_provider(provider).with_protocol_versions(&[&rustls::version::TLS13])?.with_no_client_auth().with_cert_resolver(self.certs.clone());
        tls.alpn_protocols = vec![b"h3".to_vec()];
        let cfg = quinn::ServerConfig::with_crypto(Arc::new(quinn::crypto::rustls::QuicServerConfig::try_from(tls)?));
        let runtime = quinn::default_runtime().ok_or("no async runtime")?;
        Ok(quinn::Endpoint::new(quinn::EndpointConfig::default(), Some(cfg), crate::udp::bind(self.port)?, runtime)?)
    }

    pub async fn serve(self: Arc<Self>) {
        let ep = match self.endpoint() {
            Ok(e) => e,
            Err(e) => return eprintln!("❌ Audio transport stopped: {e}"),
        };
        while let Some(incoming) = ep.accept().await {
            let wt = self.clone();
            tokio::spawn(async move {
                if let Ok(conn) = incoming.await {
                    wt.connection(conn).await;
                }
            });
        }
    }

    /// Only `h3` is offered today; a native client's own ALPN would branch here (SFU.md 6.5).
    async fn connection(&self, conn: quinn::Connection) {
        let built = h3::server::builder().enable_webtransport(true).enable_extended_connect(true).enable_datagram(true).max_webtransport_sessions(1).send_grease(true).build(h3_quinn::Connection::new(conn)).await;
        let Ok(mut h3c) = built else { return };
        while let Ok(Some(resolver)) = h3c.accept().await {
            let Ok((req, mut stream)) = resolver.resolve_request().await else { return };
            match req.uri().path() {
                "/audio" | "/video" => refuse(&mut stream, StatusCode::UNAUTHORIZED, "no such ticket\n").await,
                _ => refuse(&mut stream, StatusCode::NOT_FOUND, "404 page not found\n").await,
            }
        }
    }
}

/// `http.Error`.
async fn refuse(stream: &mut Stream, status: StatusCode, body: &'static str) {
    let res = Response::builder().status(status).header("content-type", "text/plain; charset=utf-8").header("x-content-type-options", "nosniff").body(()).expect("static headers");
    if stream.send_response(res).await.is_ok() && stream.send_data(Bytes::from_static(body.as_bytes())).await.is_ok() {
        let _ = stream.finish().await;
    }
}
