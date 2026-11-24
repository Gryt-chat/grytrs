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
    /// `Retry-After`, as sent. The reports service puts it on a 429.
    pub retry_after: Option<String>,
    /// Where a redirect points.
    pub location: Option<String>,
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

/// A request body: what it is, and the bytes.
pub struct Body<'a> {
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

impl<'a> Body<'a> {
    pub fn json(bytes: &'a [u8]) -> Self {
        Self { content_type: "application/json", bytes }
    }
}

fn request(
    method: &str,
    host: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    extra: &[(&str, &str)],
) -> Vec<u8> {
    let mut auth = match bearer {
        Some(token) => format!("Authorization: Bearer {token}\r\n"),
        None => String::new(),
    };
    for (name, value) in extra {
        auth.push_str(&format!("{name}: {value}\r\n"));
    }
    let sent = match body {
        Some(b) => format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n",
            b.content_type,
            b.bytes.len()
        ),
        None => String::new(),
    };
    // Connection: close, so the body ends at EOF and there is no pool to keep.
    let mut out = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: gryt-desktop\r\nAccept: */*\r\n{auth}{sent}Connection: close\r\n\r\n"
    )
    .into_bytes();
    if let Some(b) = body {
        out.extend_from_slice(b.bytes);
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
    let mut retry_after = None;
    let mut location = None;
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-type" => content_type = value.to_string(),
            "retry-after" => retry_after = Some(value.to_string()),
            "location" => location = Some(value.to_string()),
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
    Ok(Response { status, content_type, retry_after, location, body })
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

/// A GET that follows up to five redirects, for GitHub's release downloads, which send you to
/// another host. Every hop is https, or http on the same host for a local stand-in.
pub async fn get_following(url: &str, cap: usize) -> Result<Response, Error> {
    let mut url = url.to_string();
    for _ in 0..5 {
        let r = get(&url, cap).await?;
        match (r.status, &r.location) {
            (301 | 302 | 303 | 307 | 308, Some(next)) => {
                let next = if next.starts_with('/') { format!("{}{next}", origin(&url)) } else { next.clone() };
                if !next.starts_with("https://") && origin(&next) != origin(&url) {
                    return Err(err("a redirect left https"));
                }
                url = next;
            }
            _ => return Ok(r),
        }
    }
    Err(err("too many redirects"))
}

/// `scheme://host:port` of a URL.
fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |i| i + 3);
    url[after..].find('/').map_or(url, |i| &url[..after + i])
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
    body: Option<&Body<'_>>,
) -> Result<Response, Error> {
    send_watched(method, url, cap, bearer, body, None).await
}

/// How far a body has gone out, in bytes sent and bytes in all. An upload is
/// the only place this is worth anything, and it is what fills the bar over
/// the picture while it goes.
pub type Watcher<'a> = &'a (dyn Fn(u64, u64) + Sync);

pub async fn send_watched(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
) -> Result<Response, Error> {
    send_full(method, url, cap, bearer, body, watch, &[]).await
}

/// A POST with headers of its own and no token: the reports service wants
/// `X-Gryt-App`, and the token there is a different thing entirely.
pub async fn post_with_headers(
    url: &str,
    cap: usize,
    body: &Body<'_>,
    extra: &[(&str, &str)],
) -> Result<Response, Error> {
    send_full("POST", url, cap, None, Some(body), None, extra).await
}

async fn send_full(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
    extra: &[(&str, &str)],
) -> Result<Response, Error> {
    let parts = split(url)?;
    let head = request(method, parts.authority, parts.path, bearer, body, extra);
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
        write_body(&mut stream, &head, body, watch).await?;
        read_capped(&mut stream, &mut raw, cap).await?;
    } else {
        let mut stream = socket;
        write_body(&mut stream, &head, body, watch).await?;
        read_capped(&mut stream, &mut raw, cap).await?;
    }
    parse(raw)
}

/// 64 KiB at a time, so a watched upload hears about it more than once. With
/// no watcher it is one write, which is what every other call wants.
const CHUNK: usize = 64 * 1024;

async fn write_body<S>(
    stream: &mut S,
    head: &[u8],
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
) -> Result<(), Error>
where
    S: tokio::io::AsyncWrite + Unpin,
{
    let Some(watch) = watch else {
        return stream.write_all(head).await.map_err(err);
    };
    let bytes = body.map(|b| b.bytes).unwrap_or(&[]);
    // The head already carries the body, so only its own part goes first.
    let headers = head.len() - bytes.len();
    stream.write_all(&head[..headers]).await.map_err(err)?;
    let total = bytes.len() as u64;
    watch(0, total);
    let mut sent = 0u64;
    for chunk in bytes.chunks(CHUNK) {
        stream.write_all(chunk).await.map_err(err)?;
        sent += chunk.len() as u64;
        watch(sent, total);
    }
    Ok(())
}

/// One `multipart/form-data` body: the text fields, then one file. Written
/// out rather than pulled in, since this is the only place that posts a file
/// and the shape is four lines of it.
///
/// The boundary is caller-supplied so it can be checked, and it must not
/// appear in the bytes. A random one from the clock is what `FormData` does
/// in effect; sixteen hex digits is enough that a collision is not a thing
/// that happens.
pub fn multipart(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
    boundary: &str,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 512);
    for (name, value) in fields {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(bytes);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

/// A boundary nothing in a picture will match: a fixed marker and the clock.
pub fn boundary() -> String {
    // macOS's clock moves in microseconds, so two calls in a row read the same time: the count keeps them apart.
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("----grytdesktop{now:016x}{n:04x}")
}

async fn read_capped<S>(stream: &mut S, into: &mut Vec<u8>, cap: usize) -> Result<(), Error>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = match stream.read(&mut buf).await {
            Ok(n) => n,
            // Some servers (Google's font CDN) close TLS without close_notify. That's fine once
            // the response is all there, and still an error when it was cut off.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && complete(into) => 0,
            Err(e) => return Err(err(e)),
        };
        if n == 0 {
            return Ok(());
        }
        if into.len() + n > cap {
            return Err(err(format!("response is larger than {cap} bytes")));
        }
        into.extend_from_slice(&buf[..n]);
    }
}

/// Whether a raw response has all its body: its `Content-Length` met, or a chunked one ended.
fn complete(raw: &[u8]) -> bool {
    let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&raw[..at]).to_ascii_lowercase();
    let body = &raw[at + 4..];
    let header = |name: &str| head.lines().find_map(|l| l.strip_prefix(name).map(|v| v.trim().to_string()));
    if let Some(len) = header("content-length:").and_then(|v| v.parse::<usize>().ok()) {
        return body.len() >= len;
    }
    header("transfer-encoding:").is_some_and(|v| v.contains("chunked")) && body.ends_with(b"0\r\n\r\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn origin_is_scheme_host_and_port() {
        assert_eq!(super::origin("https://github.com/Gryt-chat/gryt/releases"), "https://github.com");
        assert_eq!(super::origin("http://127.0.0.1:8765/a/b"), "http://127.0.0.1:8765");
        assert_eq!(super::origin("https://example.com"), "https://example.com");
    }

    use super::*;

    #[test]
    fn a_response_is_complete_only_when_its_body_is() {
        assert!(complete(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc"));
        assert!(!complete(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc"));
        assert!(complete(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n"));
        assert!(!complete(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nab"));
        assert!(!complete(b"HTTP/1.1 200 OK\r\n\r\nno length"));
    }

    #[test]
    fn urls_split_into_their_parts() {
        let p = split("http://127.0.0.1:5099/api/uploads/files/x?t=1").unwrap();
        assert!(!p.secure);
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 5099);
        // The header keeps the port: a signed Gryt file URL is bound to it.
        assert_eq!(p.authority, "127.0.0.1:5099");
        assert!(String::from_utf8_lossy(&request("GET", p.authority, p.path, None, None, &[]))
            .contains("Host: 127.0.0.1:5099\r\n"));
        // The token goes in a header, which is what the link-preview route
        // wants; a signed upload URL carries its access in the query instead.
        let signed = String::from_utf8_lossy(&request("GET", p.authority, p.path, Some("tok"), None, &[])).to_string();
        assert!(signed.contains("Authorization: Bearer tok\r\n"));
        assert_eq!(p.path, "/api/uploads/files/x?t=1");

        // A body brings its own two headers and goes after the blank line,
        // which is what the emoji rename sends.
        let written =
            String::from_utf8_lossy(&request("PATCH", p.authority, p.path, None, Some(&Body::json(b"{}")), &[]))
                .to_string();
        assert!(written.starts_with("PATCH /api/uploads"));
        assert!(written.contains("Content-Type: application/json\r\n"));
        assert!(written.contains("Content-Length: 2\r\n"));
        assert!(written.ends_with("\r\n\r\n{}"));

        // One multipart body: the fields, then the file with its own type,
        // then the closing boundary. The picture's bytes go through as they
        // are.
        let b = "----test";
        let form = multipart(&[("name", "parrot")], "file", "a.png", "image/png", b"\x89PNG", b);
        let text = String::from_utf8_lossy(&form).to_string();
        assert!(text.starts_with(
            "------test\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nparrot\r\n"
        ));
        assert!(text.contains(
            "name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
        ));
        // The bytes themselves are not text, so they are checked as bytes.
        assert!(form.windows(5).any(|w| w == b"\x89PNG\r"));
        assert!(form.ends_with(b"\r\n------test--\r\n"));
        assert_ne!(boundary(), boundary(), "a fresh one each time");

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
