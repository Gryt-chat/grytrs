//! A bare HTTP/1.1 GET, for the outbound calls the TS server makes with `fetch`. By hand, since
//! hyper's client half would add crates; TLS is the rustls the SFU connection already uses.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
    /// Names lowercased, in the order they came.
    pub headers: Vec<(String, String)>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// `fetch(url, { signal: AbortSignal.timeout(..) })`: the whole exchange inside `timeout`.
pub(crate) async fn get(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<Reply, String> {
    request("GET", url, headers, None, timeout).await
}

/// A POST with a body, the same way.
pub(crate) async fn post(url: &str, headers: &[(&str, &str)], body: &str, timeout: Duration) -> Result<Reply, String> {
    request("POST", url, headers, Some(body.as_bytes()), timeout).await
}

/// Any method, any body.
pub(crate) async fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, timeout: Duration) -> Result<Reply, String> {
    tokio::time::timeout(timeout, fetch(method, url, headers, body, usize::MAX)).await.map_err(|_| "timed out".to_string())?
}

/// A GET that gives up once the reply, headers included, passes `max` bytes.
pub(crate) async fn get_capped(url: &str, headers: &[(&str, &str)], timeout: Duration, max: usize) -> Result<Reply, String> {
    tokio::time::timeout(timeout, fetch("GET", url, headers, None, max)).await.map_err(|_| "timed out".to_string())?
}

async fn fetch(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, max: usize) -> Result<Reply, String> {
    let u = url::Url::parse(url).map_err(|e| e.to_string())?;
    let host = u.host_str().ok_or("no host")?.trim_matches(['[', ']']).to_string();
    let port = u.port_or_known_default().ok_or("no port")?;
    let authority = u.port().map_or(host.clone(), |p| format!("{host}:{p}"));
    let path = u.query().map_or(u.path().to_string(), |q| format!("{}?{q}", u.path()));
    let mut head = format!("{method} {path} HTTP/1.1\r\nhost: {authority}\r\nconnection: close\r\n");
    for (k, v) in headers {
        head += &format!("{k}: {v}\r\n");
    }
    if let Some(b) = body {
        head += &format!("content-length: {}\r\n", b.len());
    }
    head += "\r\n";
    let mut head = head.into_bytes();
    head.extend_from_slice(body.unwrap_or_default());
    let tcp = tokio::net::TcpStream::connect((host.as_str(), port)).await.map_err(|e| e.to_string())?;
    match u.scheme() {
        "http" => exchange(tcp, &head, max).await,
        "https" => {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from(host).map_err(|e| e.to_string())?;
            let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg)).connect(name, tcp).await.map_err(|e| e.to_string())?;
            exchange(tls, &head, max).await
        }
        s => Err(format!("unsupported scheme {s}")),
    }
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, head: &[u8], max: usize) -> Result<Reply, String> {
    s.write_all(head).await.map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    // A peer that closes without TLS close_notify has still sent everything before it.
    if let Err(e) = (&mut s).take(max.saturating_add(1) as u64).read_to_end(&mut raw).await
        && (e.kind() != std::io::ErrorKind::UnexpectedEof || raw.is_empty())
    {
        return Err(e.to_string());
    }
    if raw.len() > max {
        return Err("reply too large".into());
    }
    parse(&raw)
}

/// Status, then the body: chunked, cut to `content-length`, or up to the close.
fn parse(raw: &[u8]) -> Result<Reply, String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no header end")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let mut body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or("bad status line")?;
    let original = String::from_utf8_lossy(&raw[..split]);
    let headers: Vec<(String, String)> = original.split("\r\n").skip(1).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    if header("transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        let mut out = Vec::new();
        loop {
            let end = body.windows(2).position(|w| w == b"\r\n").ok_or("bad chunk")?;
            let size_text = String::from_utf8_lossy(&body[..end]);
            let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| "bad chunk size")?;
            body = &body[end + 2..];
            if size == 0 {
                break;
            }
            out.extend_from_slice(body.get(..size).ok_or("short chunk")?);
            body = body.get(size + 2..).unwrap_or(&[]);
        }
        return Ok(Reply { status, body: String::from_utf8_lossy(&out).into_owned(), headers });
    }
    if let Some(n) = header("content-length").and_then(|n| n.parse::<usize>().ok()) {
        body = &body[..n.min(body.len())];
    }
    Ok(Reply { status, body: String::from_utf8_lossy(body).into_owned(), headers })
}

#[cfg(test)]
mod tests {
    #[test]
    fn replies_parse() {
        let r = super::parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n5;x=1\r\npedia\r\n0\r\n\r\n").unwrap();
        assert_eq!((r.status, r.body.as_str()), (200, "Wikipedia"));
        let r = super::parse(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nabcdef").unwrap();
        assert_eq!((r.status, r.body.as_str(), r.ok(), r.header("content-length")), (404, "abc", false, Some("3")));
        let r = super::parse(b"HTTP/1.0 200 OK\r\n\r\n{\"version\":\"1\"}").unwrap();
        assert_eq!(r.body, "{\"version\":\"1\"}");
        assert!(super::parse(b"HTTP/1.1 200 OK\r\n").is_err());
    }
}
