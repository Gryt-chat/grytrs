use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use h2::client::SendRequest;
use tokio::time::{Instant, timeout, timeout_at};

use crate::apns::{ApnsRequest, ApnsTransport, Reply};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REPLY: usize = 64 * 1024;

#[derive(Clone)]
pub struct H2 {
    inner: Arc<Inner>,
}

struct Inner {
    conns: tokio::sync::Mutex<HashMap<String, SendRequest<Bytes>>>,
    tls: Arc<rustls::ClientConfig>,
    origin: Option<String>,
}

fn tls() -> Result<rustls::ClientConfig, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    Ok(cfg)
}

impl H2 {
    pub fn new(origin: Option<String>) -> Result<H2, String> {
        let inner = Inner { conns: Default::default(), tls: Arc::new(tls()?), origin };
        Ok(H2 { inner: Arc::new(inner) })
    }

    async fn connect(&self, origin: &str) -> Result<SendRequest<Bytes>, String> {
        let u = url::Url::parse(origin).map_err(|e| e.to_string())?;
        let host = u.host_str().ok_or("no host")?.trim_matches(['[', ']']).to_string();
        let port = u.port_or_known_default().ok_or("no port")?;
        let tcp = tokio::net::TcpStream::connect((host.as_str(), port)).await.map_err(|e| e.to_string())?;
        let e = |e: h2::Error| e.to_string();
        let send = match u.scheme() {
            "https" => {
                let name = rustls::pki_types::ServerName::try_from(host).map_err(|e| e.to_string())?;
                let tls = tokio_rustls::TlsConnector::from(self.inner.tls.clone()).connect(name, tcp).await.map_err(|e| e.to_string())?;
                if tls.get_ref().1.alpn_protocol() != Some(b"h2") {
                    return Err("the server didn't agree to HTTP/2".into());
                }
                let (send, conn) = h2::client::handshake(tls).await.map_err(e)?;
                tokio::spawn(conn);
                send
            }
            "http" => {
                let (send, conn) = h2::client::handshake(tcp).await.map_err(e)?;
                tokio::spawn(conn);
                send
            }
            s => return Err(format!("unsupported scheme {s}")),
        };
        Ok(send)
    }

    async fn ready(&self, origin: &str) -> Result<SendRequest<Bytes>, String> {
        let mut conns = self.inner.conns.lock().await;
        if let Some(open) = conns.get(origin).cloned() {
            if let Ok(ready) = open.ready().await {
                return Ok(ready);
            }
            conns.remove(origin);
        }
        let send = self.connect(origin).await?.ready().await.map_err(|e| e.to_string())?;
        conns.insert(origin.to_string(), send.clone());
        Ok(send)
    }

    async fn forget(&self, origin: &str) {
        self.inner.conns.lock().await.remove(origin);
    }

    // The error's flag says whether the connection itself may be broken; a stream reset says no.
    async fn exchange(&self, origin: &str, req: ApnsRequest) -> Result<(Option<u16>, String), (String, bool)> {
        let h2 = |e: h2::Error| (e.to_string(), !e.is_reset());
        let mut b = http::Request::builder().method("POST").uri(format!("{origin}{}", req.path));
        for (k, v) in &req.headers {
            b = b.header(*k, v);
        }
        let request = b.body(()).map_err(|e| (e.to_string(), false))?;
        let ready = timeout(TIMEOUT, self.ready(origin)).await.map_err(|_| ("connect timed out".to_string(), true))?;
        let mut send = ready.map_err(|e| (e, true))?;
        let (answer, mut stream) = send.send_request(request, false).map_err(h2)?;
        stream.send_data(Bytes::from(req.body), true).map_err(h2)?;
        let deadline = Instant::now() + TIMEOUT;
        let answer = match timeout_at(deadline, answer).await {
            Err(_) => return Ok((None, String::new())),
            Ok(a) => a.map_err(h2)?,
        };
        let status = answer.status().as_u16();
        let mut body = answer.into_body();
        let mut text = Vec::new();
        while let Ok(Some(chunk)) = timeout_at(deadline, body.data()).await {
            let chunk = chunk.map_err(h2)?;
            let _ = body.flow_control().release_capacity(chunk.len());
            if text.len() + chunk.len() > MAX_REPLY {
                return Err(("reply too large".into(), false));
            }
            text.extend_from_slice(&chunk);
        }
        Ok((Some(status), String::from_utf8_lossy(&text).into_owned()))
    }
}

impl ApnsTransport for H2 {
    fn post(&self, req: ApnsRequest) -> Reply {
        let this = self.clone();
        Box::pin(async move {
            let origin = this.inner.origin.clone().unwrap_or_else(|| req.origin.to_string());
            match this.exchange(&origin, req).await {
                Err((e, broken)) => {
                    if broken {
                        this.forget(&origin).await;
                    }
                    Err(e)
                }
                Ok(r) => Ok(r),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn a_reset_stream_keeps_the_connection() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let accepted = Arc::new(AtomicUsize::new(0));
        let count = accepted.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut conn = h2::server::handshake(tcp).await.unwrap();
                    let mut first = true;
                    while let Some(Ok((_, mut respond))) = conn.accept().await {
                        if std::mem::take(&mut first) {
                            respond.send_reset(h2::Reason::REFUSED_STREAM);
                        } else {
                            let _ = respond.send_response(http::Response::new(()), true);
                        }
                    }
                });
            }
        });
        let h2 = H2::new(Some(origin)).unwrap();
        let req = || ApnsRequest { origin: "", path: "/3/device/x".into(), headers: vec![], body: "{}".into() };
        assert!(h2.post(req()).await.is_err());
        assert_eq!(h2.post(req()).await.unwrap().0, Some(200));
        assert_eq!(accepted.load(Ordering::SeqCst), 1, "a reset on one stream opened a new connection");
    }
}
