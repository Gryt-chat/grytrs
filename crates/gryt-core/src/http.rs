//! A GET, for reading an upload off a Gryt server. Not a client library: one
//! method, no redirects, no keep-alive, no compression, no cookies.
//!
//! Written rather than pulled in because the WebSocket already brings rustls
//! and tokio, so this costs nothing new in the tree, and because an HTTP client
//! crate would also bring a connection pool, a middleware stack and a
//! redirect policy that avatars have no use for.

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err(what: impl std::fmt::Display) -> Error {
    Error(what.to_string())
}

struct Parts<'a> {
    secure: bool,
    host: &'a str,
    port: u16,
    /// Host and port as the URL wrote them, which is what goes in the Host
    /// header. Gryt signs a file URL against the host the client was pointed
    /// at, so dropping the port here makes the server derive a different key
    /// and answer 401 with nothing saying why.
    authority: &'a str,
    path: &'a str,
}

fn split(url: &str) -> Result<Parts<'_>, Error> {
    let (secure, rest) = match url.split_once("://") {
        Some(("http", rest)) => (false, rest),
        Some(("https", rest)) => (true, rest),
        _ => return Err(err(format!("not an http url: {url}"))),
    };
    let (authority, path) = match rest.find('/') {
        Some(ix) => (&rest[..ix], &rest[ix..]),
        None => (rest, "/"),
    };
    // An IPv6 literal is in brackets, and the colon inside it is not the port.
    let (host, port) = match authority.rfind(':') {
        Some(ix) if !authority[ix..].contains(']') => (
            &authority[..ix],
            authority[ix + 1..].parse().map_err(err)?,
        ),
        _ => (authority, if secure { 443 } else { 80 }),
    };
    Ok(Parts { secure, host, port, authority, path })
}

fn request(
    method: &str,
    host: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<&[u8]>,
) -> Vec<u8> {
    let auth = match bearer {
        Some(token) => format!("Authorization: Bearer {token}\r\n"),
        None => String::new(),
    };
    let sent = match body {
        Some(b) => format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len()),
        None => String::new(),
    };
    // Connection: close, so the body ends at EOF and there is no pool to keep.
    let mut out = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: gryt-desktop\r\nAccept: */*\r\n{auth}{sent}Connection: close\r\n\r\n"
    )
    .into_bytes();
    if let Some(b) = body {
        out.extend_from_slice(b);
    }
    out
}

/// A chunked body, joined. Only reached when the server says chunked, which the
/// uploads route does for a streamed file.
fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    loop {
        let end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| err("chunked body ended mid-header"))?;
        let header = std::str::from_utf8(&rest[..end]).map_err(err)?;
        let size = usize::from_str_radix(header.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| err(format!("bad chunk size {header:?}")))?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err(err("chunked body is shorter than it claims"));
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        if rest.starts_with(b"\r\n") {
            rest = &rest[2..];
        }
    }
}

fn parse(raw: Vec<u8>) -> Result<Response, Error> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| err("no end of headers"))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = &raw[split + 4..];

    let mut lines = head.lines();
    let status_line = lines.next().ok_or_else(|| err("empty response"))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| err(format!("bad status line {status_line:?}")))?;

    let mut content_type = String::new();
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-type" => content_type = value.to_string(),
            "content-length" => length = value.parse::<usize>().ok(),
            "transfer-encoding" if value.eq_ignore_ascii_case("chunked") => chunked = true,
            _ => {}
        }
    }

    let body = if chunked {
        dechunk(body)?
    } else {
        match length {
            Some(n) if n <= body.len() => body[..n].to_vec(),
            _ => body.to_vec(),
        }
    };
    Ok(Response { status, content_type, body })
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

/// The whole body in memory. Avatars and thumbnails are small; this is not for
/// a video, and `cap` is the ceiling that keeps it honest.
pub async fn get(url: &str, cap: usize) -> Result<Response, Error> {
    get_with(url, cap, None).await
}

/// The same, with an access token. `GET /api/link-preview` wants one, and
/// unlike a signed upload URL it takes it in the header rather than the query.
pub async fn get_with(url: &str, cap: usize, bearer: Option<&str>) -> Result<Response, Error> {
    send("GET", url, cap, bearer, None).await
}

/// A method other than GET, with an optional JSON body. The emoji page deletes
/// and renames through this; nothing else writes over HTTP, since the rest of
/// what the client does goes over the socket.
pub async fn send(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&[u8]>,
) -> Result<Response, Error> {
    let parts = split(url)?;
    let socket = TcpStream::connect((parts.host, parts.port))
        .await
        .map_err(err)?;
    let mut raw = Vec::new();
    if parts.secure {
        let name = rustls::pki_types::ServerName::try_from(parts.host.to_string()).map_err(err)?;
        let mut stream = tokio_rustls::TlsConnector::from(tls_config())
            .connect(name, socket)
            .await
            .map_err(err)?;
        stream
            .write_all(&request(method, parts.authority, parts.path, bearer, body))
            .await
            .map_err(err)?;
        read_capped(&mut stream, &mut raw, cap).await?;
    } else {
        let mut stream = socket;
        stream
            .write_all(&request(method, parts.authority, parts.path, bearer, body))
            .await
            .map_err(err)?;
        read_capped(&mut stream, &mut raw, cap).await?;
    }
    parse(raw)
}

async fn read_capped<S>(stream: &mut S, into: &mut Vec<u8>, cap: usize) -> Result<(), Error>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = stream.read(&mut buf).await.map_err(err)?;
        if n == 0 {
            return Ok(());
        }
        if into.len() + n > cap {
            return Err(err(format!("response is larger than {cap} bytes")));
        }
        into.extend_from_slice(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_split_into_their_parts() {
        let p = split("http://127.0.0.1:5099/api/uploads/files/x?t=1").unwrap();
        assert!(!p.secure);
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 5099);
        // The header keeps the port: a signed Gryt file URL is bound to it.
        assert_eq!(p.authority, "127.0.0.1:5099");
        assert!(String::from_utf8_lossy(&request("GET", p.authority, p.path, None, None))
            .contains("Host: 127.0.0.1:5099\r\n"));
        // The token goes in a header, which is what the link-preview route
        // wants; a signed upload URL carries its access in the query instead.
        let signed = String::from_utf8_lossy(&request("GET", p.authority, p.path, Some("tok"), None)).to_string();
        assert!(signed.contains("Authorization: Bearer tok\r\n"));
        assert_eq!(p.path, "/api/uploads/files/x?t=1");

        // A body brings its own two headers and goes after the blank line,
        // which is what the emoji rename sends.
        let written =
            String::from_utf8_lossy(&request("PATCH", p.authority, p.path, None, Some(b"{}")))
                .to_string();
        assert!(written.starts_with("PATCH /api/uploads"));
        assert!(written.contains("Content-Type: application/json\r\n"));
        assert!(written.contains("Content-Length: 2\r\n"));
        assert!(written.ends_with("\r\n\r\n{}"));

        let p = split("https://chat.example.com/a").unwrap();
        assert!(p.secure);
        assert_eq!(p.port, 443);

        let p = split("http://example.com").unwrap();
        assert_eq!(p.port, 80);
        assert_eq!(p.path, "/");
        assert_eq!(p.authority, "example.com");

        assert!(split("ws://example.com").is_err());
    }

    #[test]
    fn a_plain_response_is_read() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 4\r\n\r\nabcd".to_vec();
        let r = parse(raw).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.content_type, "image/png");
        assert_eq!(r.body, b"abcd");
    }

    #[test]
    fn content_length_cuts_a_longer_read() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nabcd".to_vec();
        assert_eq!(parse(raw).unwrap().body, b"ab");
    }

    #[test]
    fn a_chunked_response_is_joined() {
        let raw =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"
                .to_vec();
        assert_eq!(parse(raw).unwrap().body, b"abcde");
    }

    #[test]
    fn a_status_is_read_even_without_a_body() {
        let raw = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_vec();
        let r = parse(raw).unwrap();
        assert_eq!(r.status, 401);
        assert!(r.body.is_empty());
    }
}
