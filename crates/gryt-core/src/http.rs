use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub retry_after: Option<String>,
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
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    Ok(Parts { secure, host, port, authority, path })
}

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
    let accept = if extra.iter().any(|(n, _)| n.eq_ignore_ascii_case("accept")) { "" } else { "Accept: */*\r\n" };
    let mut out = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: gryt-desktop\r\n{accept}{auth}{sent}Connection: close\r\n\r\n"
    )
    .into_bytes();
    if let Some(b) = body {
        out.extend_from_slice(b.bytes);
    }
    out
}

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
            Some(n) if n > body.len() => return Err(err(format!("response ended after {} of {n} bytes", body.len()))),
            Some(n) => body[..n].to_vec(),
            None => body.to_vec(),
        }
    };
    Ok(Response { status, content_type, retry_after, location, body })
}

pub async fn get(url: &str, cap: usize) -> Result<Response, Error> {
    get_with(url, cap, None).await
}

pub async fn get_following(url: &str, cap: usize) -> Result<Response, Error> {
    get_following_watched(url, cap, None).await
}

pub async fn get_following_watched(url: &str, cap: usize, reading: Option<Watcher<'_>>) -> Result<Response, Error> {
    follow(&mut url.to_string(), cap, &[], reading).await
}

// Part of a file, for a download that can go on where it stopped. `url` ends up past the redirects, so the next part skips them.
pub async fn get_range(url: &mut String, from: u64, len: u64, reading: Watcher<'_>) -> Result<Response, Error> {
    follow(url, len as usize + 64 * 1024, &[("Range", &format!("bytes={from}-{}", from + len - 1))], Some(reading)).await
}

async fn follow(url: &mut String, cap: usize, extra: &[(&str, &str)], reading: Option<Watcher<'_>>) -> Result<Response, Error> {
    for _ in 0..5 {
        let r = send_full("GET", url, cap, None, None, None, extra, reading).await?;
        match (r.status, &r.location) {
            (301 | 302 | 303 | 307 | 308, Some(next)) => {
                let next = resolve(url, next);
                if !next.starts_with("https://") && origin(&next) != origin(url) {
                    return Err(err("a redirect left https"));
                }
                *url = next;
            }
            _ => return Ok(r),
        }
    }
    Err(err("too many redirects"))
}

// A Location as a browser reads it: absolute, scheme-relative, root-relative, or relative to the current path.
fn resolve(base: &str, next: &str) -> String {
    if next.split(['/', '?', '#']).next().is_some_and(|s| s.ends_with(':')) {
        return next.to_string();
    }
    if let Some(rest) = next.strip_prefix("//") {
        return format!("{}//{rest}", &base[..base.find("://").map_or(0, |i| i + 1)]);
    }
    if next.starts_with('/') {
        return format!("{}{next}", origin(base));
    }
    let path = base.split(['?', '#']).next().unwrap_or(base);
    if next.starts_with('?') {
        return format!("{path}{next}");
    }
    let dir = if path.len() > origin(base).len() { &path[..path.rfind('/').map_or(path.len(), |i| i + 1)] } else { path };
    format!("{dir}{}{next}", if dir.ends_with('/') { "" } else { "/" })
}

fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |i| i + 3);
    url[after..].find('/').map_or(url, |i| &url[..after + i])
}

pub async fn get_with(url: &str, cap: usize, bearer: Option<&str>) -> Result<Response, Error> {
    send("GET", url, cap, bearer, None).await
}

pub async fn send(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
) -> Result<Response, Error> {
    send_watched(method, url, cap, bearer, body, None).await
}

pub type Watcher<'a> = &'a (dyn Fn(u64, u64) + Sync);

pub async fn send_watched(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
) -> Result<Response, Error> {
    send_full(method, url, cap, bearer, body, watch, &[], None).await
}

pub async fn get_downloading(url: &str, cap: usize, bearer: Option<&str>, watch: Watcher<'_>) -> Result<Response, Error> {
    send_full("GET", url, cap, bearer, None, None, &[], Some(watch)).await
}

pub async fn post_with_headers(
    url: &str,
    cap: usize,
    body: &Body<'_>,
    extra: &[(&str, &str)],
) -> Result<Response, Error> {
    send_full("POST", url, cap, None, Some(body), None, extra, None).await
}

pub async fn send_with_headers(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    extra: &[(&str, &str)],
) -> Result<Response, Error> {
    send_full(method, url, cap, bearer, body, None, extra, None).await
}

// No 60 s deadline and a 15 min quiet limit, for a model that can take minutes to load; the caller sets the real limit.
pub async fn send_patient(method: &str, url: &str, cap: usize, body: &Body<'_>, extra: &[(&str, &str)]) -> Result<Response, Error> {
    send_once(method, url, cap, None, Some(body), None, extra, None, PATIENT).await
}

async fn send_full(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
    extra: &[(&str, &str)],
    reading: Option<Watcher<'_>>,
) -> Result<Response, Error> {
    let once = send_once(method, url, cap, bearer, body, watch, extra, reading, IDLE);
    if watch.is_none() && reading.is_none() { within(DEADLINE, once).await } else { once.await }
}

async fn send_once(
    method: &str,
    url: &str,
    cap: usize,
    bearer: Option<&str>,
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
    extra: &[(&str, &str)],
    reading: Option<Watcher<'_>>,
    idle: Duration,
) -> Result<Response, Error> {
    let parts = split(url)?;
    let head = request(method, parts.authority, parts.path, bearer, body, extra);
    let socket = within(CONNECT, TcpStream::connect((parts.host, parts.port))).await?;
    let mut raw = Vec::new();
    if parts.secure {
        let name = rustls::pki_types::ServerName::try_from(parts.host.to_string()).map_err(err)?;
        let mut stream = within(CONNECT, tokio_rustls::TlsConnector::from(crate::tls::client_config()).connect(name, socket)).await?;
        exchange(&mut stream, &head, body, watch, &mut raw, cap, reading, idle).await?;
    } else {
        let mut stream = socket;
        exchange(&mut stream, &head, body, watch, &mut raw, cap, reading, idle).await?;
    }
    parse(raw)
}

// Reads while it writes, as curl does: a server that answers early and closes resets the socket, and Windows then drops the answer unread.
async fn exchange<S>(
    stream: &mut S,
    head: &[u8],
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
    raw: &mut Vec<u8>,
    cap: usize,
    reading: Option<Watcher<'_>>,
    idle: Duration,
) -> Result<(), Error>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut rd, mut wr) = tokio::io::split(stream);
    let mut first = [0u8; 16 * 1024];
    let write = write_body(&mut wr, head, body, watch);
    tokio::pin!(write);
    let answered = tokio::select! {
        biased;
        wrote = &mut write => {
            wrote?;
            0
        }
        got = rd.read(&mut first) => match got {
            Ok(n) if n > 0 => n,
            _ => {
                write.await?;
                0
            }
        },
    };
    raw.extend_from_slice(&first[..answered]);
    read_capped(&mut rd, raw, cap, reading, idle).await
}

const CHUNK: usize = 64 * 1024;
const CONNECT: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(30);
const DEADLINE: Duration = Duration::from_secs(60);
const PATIENT: Duration = Duration::from_secs(15 * 60);
const MIN_PER_WINDOW: usize = 1024;

async fn within<T, E: std::fmt::Display>(limit: Duration, work: impl Future<Output = Result<T, E>>) -> Result<T, Error> {
    tokio::time::timeout(limit, work).await.map_err(|_| err("timed out"))?.map_err(err)
}

async fn write_body<S>(
    stream: &mut S,
    head: &[u8],
    body: Option<&Body<'_>>,
    watch: Option<Watcher<'_>>,
) -> Result<(), Error>
where
    S: tokio::io::AsyncWrite + Unpin,
{
    let bytes = body.map(|b| b.bytes).unwrap_or(&[]);
    let headers = head.len() - bytes.len();
    within(IDLE, stream.write_all(&head[..headers])).await.map_err(|e| err(format!("sending the request: {e}")))?;
    let total = bytes.len() as u64;
    watch.inspect(|w| w(0, total));
    let mut sent = 0u64;
    for chunk in bytes.chunks(CHUNK) {
        within(IDLE, stream.write_all(chunk)).await.map_err(|e| err(format!("sending the request ({sent} of {total} bytes sent): {e}")))?;
        sent += chunk.len() as u64;
        watch.inspect(|w| w(sent, total));
    }
    // rustls can hold the last records back until flushed, and the server then waits for a body that never ends.
    within(IDLE, stream.flush()).await.map_err(|e| err(format!("sending the request: {e}")))
}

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

async fn read_capped<S>(stream: &mut S, into: &mut Vec<u8>, cap: usize, reading: Option<Watcher<'_>>, idle: Duration) -> Result<(), Error>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 16 * 1024];
    let mut sized: Option<(usize, u64)> = None;
    let mut window: Option<(tokio::time::Instant, usize)> = None;
    let mut in_body = false;
    loop {
        if let Some((_, had)) = window.filter(|(since, _)| since.elapsed() >= idle) {
            if complete(into) {
                return Ok(());
            }
            if into.len() - had < MIN_PER_WINDOW {
                return Err(err("too slow"));
            }
            window = Some((tokio::time::Instant::now(), into.len()));
        }
        let Ok(read) = tokio::time::timeout(idle, stream.read(&mut buf)).await else {
            return if complete(into) { Ok(()) } else { Err(err("timed out")) };
        };
        let n = match read {
            Ok(n) => n,
            Err(_) if complete(into) => 0,
            Err(e) => return Err(err(e)),
        };
        if n == 0 {
            return Ok(());
        }
        if into.len() + n > cap {
            return Err(err(format!("response is larger than {cap} bytes")));
        }
        into.extend_from_slice(&buf[..n]);
        let body_at = body_start(into).filter(|&at| into.len() > at);
        if window.is_none() || (!in_body && body_at.is_some()) {
            in_body = body_at.is_some();
            window = Some((tokio::time::Instant::now(), body_at.unwrap_or(0)));
        }
        if let Some(reading) = reading {
            sized = sized.or_else(|| body_size(into));
            if let Some((start, total)) = sized {
                reading((into.len() - start) as u64, total);
            }
        }
    }
}

fn body_start(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4)
}

fn body_size(raw: &[u8]) -> Option<(usize, u64)> {
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..at]).to_ascii_lowercase();
    let total = head.lines().find_map(|l| l.strip_prefix("content-length:"))?.trim().parse().ok()?;
    Some((at + 4, total))
}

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
    fn locations_resolve_as_a_browser_would() {
        let base = "https://a.example/dl/v1/file?x=1";
        assert_eq!(super::resolve(base, "https://b.example/f"), "https://b.example/f");
        assert_eq!(super::resolve(base, "//cdn.example/f"), "https://cdn.example/f");
        assert_eq!(super::resolve(base, "/root"), "https://a.example/root");
        assert_eq!(super::resolve(base, "/login?next=https://b.example/"), "https://a.example/login?next=https://b.example/");
        assert_eq!(super::resolve(base, "other"), "https://a.example/dl/v1/other");
        assert_eq!(super::resolve("https://a.example", "f"), "https://a.example/f");
        assert_eq!(super::resolve(base, "?y=2"), "https://a.example/dl/v1/file?y=2");
    }

    #[test]
    fn an_ipv6_literal_connects_without_its_brackets() {
        let p = super::split("http://[::1]:5000/x").unwrap();
        assert_eq!((p.host, p.port, p.authority), ("::1", 5000, "[::1]:5000"));
        assert_eq!(super::split("https://[::1]/").unwrap().port, 443);
    }

    #[test]
    fn origin_is_scheme_host_and_port() {
        assert_eq!(super::origin("https://github.com/Gryt-chat/gryt/releases"), "https://github.com");
        assert_eq!(super::origin("http://127.0.0.1:8765/a/b"), "http://127.0.0.1:8765");
        assert_eq!(super::origin("https://example.com"), "https://example.com");
    }

    use super::*;

    #[test]
    fn the_download_size_is_the_content_length_and_where_the_body_starts() {
        assert_eq!(body_size(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nab"), Some((38, 7)));
        assert_eq!(body_size(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n"), None, "headers still arriving");
        assert_eq!(body_size(b"HTTP/1.1 200 OK\r\n\r\nab"), None, "no length to go by");
    }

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
        assert_eq!(p.authority, "127.0.0.1:5099");
        assert!(String::from_utf8_lossy(&request("GET", p.authority, p.path, None, None, &[]))
            .contains("Host: 127.0.0.1:5099\r\n"));
        let signed = String::from_utf8_lossy(&request("GET", p.authority, p.path, Some("tok"), None, &[])).to_string();
        assert!(signed.contains("Authorization: Bearer tok\r\n"));
        assert!(signed.contains("Accept: */*\r\n"));
        let json = String::from_utf8_lossy(&request("GET", p.authority, p.path, None, None, &[("Accept", "application/json")])).to_string();
        assert_eq!(json.matches("Accept:").count(), 1);
        assert!(json.contains("Accept: application/json\r\n"));
        assert_eq!(p.path, "/api/uploads/files/x?t=1");

        let written =
            String::from_utf8_lossy(&request("PATCH", p.authority, p.path, None, Some(&Body::json(b"{}")), &[]))
                .to_string();
        assert!(written.starts_with("PATCH /api/uploads"));
        assert!(written.contains("Content-Type: application/json\r\n"));
        assert!(written.contains("Content-Length: 2\r\n"));
        assert!(written.ends_with("\r\n\r\n{}"));

        let b = "----test";
        let form = multipart(&[("name", "parrot")], "file", "a.png", "image/png", b"\x89PNG", b);
        let text = String::from_utf8_lossy(&form).to_string();
        assert!(text.starts_with(
            "------test\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nparrot\r\n"
        ));
        assert!(text.contains(
            "name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
        ));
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
    fn a_body_shorter_than_its_content_length_is_an_error() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nab".to_vec();
        assert_eq!(parse(raw).unwrap_err().to_string(), "response ended after 2 of 5 bytes");
    }

    #[test]
    fn a_chunked_response_is_joined() {
        let raw =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"
                .to_vec();
        assert_eq!(parse(raw).unwrap().body, b"abcde");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_silent_server_times_out_and_a_large_one_is_cut_off() {
        let bounded = Duration::from_secs(5);
        let (mut near, mut far) = tokio::io::duplex(64);
        let mut raw = Vec::new();
        let silent = tokio::time::timeout(bounded, read_capped(&mut near, &mut raw, 1024, None, Duration::from_millis(20))).await.expect("bounded");
        assert_eq!(silent.unwrap_err().to_string(), "timed out");
        tokio::io::AsyncWriteExt::write_all(&mut far, &[b'x'; 40]).await.unwrap();
        let large = tokio::time::timeout(bounded, read_capped(&mut near, &mut raw, 16, None, Duration::from_secs(1))).await.expect("bounded");
        assert!(large.unwrap_err().to_string().contains("larger than 16"));

        let (mut near, mut far) = tokio::io::duplex(256);
        tokio::io::AsyncWriteExt::write_all(&mut far, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await.unwrap();
        let mut raw = Vec::new();
        let kept_open = tokio::time::timeout(bounded, read_capped(&mut near, &mut raw, 1024, None, Duration::from_millis(20))).await.expect("bounded");
        assert!(kept_open.is_ok() && parse(raw).unwrap().body == b"ok");

        let (mut near, mut far) = tokio::io::duplex(64);
        tokio::spawn(async move {
            while tokio::io::AsyncWriteExt::write_all(&mut far, b"x").await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        let mut raw = Vec::new();
        let trickle = tokio::time::timeout(bounded, read_capped(&mut near, &mut raw, 1 << 20, None, Duration::from_millis(50))).await.expect("bounded");
        assert_eq!(trickle.unwrap_err().to_string(), "too slow");

        let (mut near, mut far) = tokio::io::duplex(256);
        tokio::spawn(async move {
            for part in [&b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n"[..], b"o", b"k"] {
                tokio::io::AsyncWriteExt::write_all(&mut far, part).await.unwrap();
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let mut raw = Vec::new();
        let small = tokio::time::timeout(bounded, read_capped(&mut near, &mut raw, 1024, None, Duration::from_millis(100))).await.expect("bounded");
        assert!(small.is_ok(), "a short reply that finished slowly is still a reply: {small:?}");
        assert_eq!(parse(raw).unwrap().body, b"ok");
    }

    #[test]
    fn a_status_is_read_even_without_a_body() {
        let raw = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_vec();
        let r = parse(raw).unwrap();
        assert_eq!(r.status, 401);
        assert!(r.body.is_empty());
    }

    #[tokio::test]
    async fn an_answer_sent_before_the_body_is_read_still_arrives() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut s, &mut buf).await;
            let _ = tokio::io::AsyncWriteExt::write_all(&mut s, b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbig").await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        });
        let bytes = vec![b'x'; 8 * 1024 * 1024];
        let body = Body { content_type: "application/octet-stream", bytes: &bytes };
        let r = send_watched("POST", &format!("http://127.0.0.1:{port}/up"), 1024, None, Some(&body), None).await.expect("the 413, not a reset");
        assert_eq!(r.status, 413);
        assert_eq!(r.body, b"big");
    }
}
