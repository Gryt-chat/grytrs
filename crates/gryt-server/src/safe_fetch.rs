use std::io::Read;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX_REDIRECTS: usize = 5;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; GrytBot/1.0; +https://gryt.chat)";
const HEAD_MAX: usize = 64 * 1024;
const BLOCKED_HOSTS: [&str; 7] = ["localhost", "localhost.localdomain", "0.0.0.0", "[::]", "[::1]", "metadata.google.internal", "instance-data"];

#[derive(Debug, PartialEq)]
pub(crate) enum Failure {
    Blocked,
    TooLarge,
    Failed(String),
}

pub(crate) struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub final_url: String,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Limit {
    Refuse(usize),
    Cut(usize),
    Head(usize),
}

fn literal(host: &str) -> Option<&str> {
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    bare.parse::<std::net::IpAddr>().is_ok().then_some(bare)
}

pub(crate) fn blocked_host(hostname: &str) -> bool {
    let host = hostname.to_lowercase();
    if BLOCKED_HOSTS.contains(&host.as_str()) || host.ends_with(".localhost") || host.ends_with(".internal") {
        return true;
    }
    literal(&host).is_some_and(|ip| !crate::address::is_public(ip))
}

pub(crate) async fn check(raw: &str) -> Result<(), &'static str> {
    let url = url::Url::parse(raw).map_err(|_| "invalid_url")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("invalid_url");
    }
    resolve(&url).await.map(drop).map_err(|_| "blocked_host")
}

async fn resolve(url: &url::Url) -> Result<SocketAddr, Failure> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Failure::Blocked);
    }
    let host = url.host_str().ok_or(Failure::Blocked)?;
    if blocked_host(host) {
        return Err(Failure::Blocked);
    }
    let port = url.port_or_known_default().ok_or(Failure::Blocked)?;
    if let Some(ip) = literal(host) {
        return ip.parse().map(|ip| SocketAddr::new(ip, port)).map_err(|_| Failure::Blocked);
    }
    let found: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|_| Failure::Blocked)?.collect();
    if found.is_empty() || found.iter().any(|a| !crate::address::is_public(&a.ip().to_string())) {
        return Err(Failure::Blocked);
    }
    Ok(found[0])
}

struct Head {
    status: u16,
    headers: Vec<(String, String)>,
}

async fn read_head<S: AsyncRead + Unpin>(s: &mut S, buf: &mut Vec<u8>) -> Result<Head, Failure> {
    let mut chunk = [0u8; 8192];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let text = String::from_utf8_lossy(&buf[..end]).into_owned();
            buf.drain(..end + 4);
            let mut lines = text.split("\r\n");
            let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or_else(|| Failure::Failed("bad status line".into()))?;
            let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
            return Ok(Head { status, headers });
        }
        if buf.len() > HEAD_MAX {
            return Err(Failure::Failed("headers too long".into()));
        }
        let n = s.read(&mut chunk).await.map_err(|e| Failure::Failed(e.to_string()))?;
        if n == 0 {
            return Err(Failure::Failed("closed before the headers ended".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Failure> {
    tokio::task::spawn_blocking(work).await.map_err(|e| Failure::Failed(e.to_string()))
}

async fn read_body<S: AsyncRead + Unpin>(s: &mut S, mut buf: Vec<u8>, head: &Head, cap: usize, cut: bool, until_head: Option<&[String]>) -> Result<Vec<u8>, Failure> {
    let header = |k: &str| head.headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let chunked = header("transfer-encoding").is_some_and(|t| t.to_lowercase().contains("chunked"));
    let length = header("content-length").and_then(|v| v.parse::<usize>().ok()).filter(|_| !chunked);
    let mut chunk = [0u8; 16384];
    let mut looked = None;
    loop {
        if length.is_some_and(|n| buf.len() >= n) {
            break;
        }
        if buf.len() > cap {
            if cut {
                break;
            }
            return Err(Failure::TooLarge);
        }
        // A look decodes everything so far: take one per 4 KiB, or when the peer pauses, never one per read.
        let unlooked = until_head.is_some() && looked != Some(buf.len());
        let read = match (unlooked, looked) {
            (true, Some(at)) if buf.len() < at + 4096 => tokio::time::timeout(std::time::Duration::from_millis(20), s.read(&mut chunk)).await.ok(),
            (true, _) => None,
            (false, _) => Some(s.read(&mut chunk).await),
        };
        let Some(read) = read else {
            looked = Some(buf.len());
            if let Some(codings) = until_head {
                let (so_far, codings) = (buf.clone(), codings.to_vec());
                if off_thread(move || head_ended(&so_far, chunked, &codings, cap)).await? {
                    break;
                }
            }
            continue;
        };
        match read {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            // A peer that closes without TLS close_notify has still sent what came before.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(Failure::Failed(e.to_string())),
        }
    }
    if let Some(n) = length {
        buf.truncate(n);
    }
    dechunk(&buf, chunked, cut)
}

fn head_ended(buf: &[u8], chunked: bool, codings: &[String], cap: usize) -> bool {
    dechunk(buf, chunked, true).and_then(|b| decode(b, codings, cap, true)).is_ok_and(|b| b.windows(7).any(|w| w.eq_ignore_ascii_case(b"</head>")))
}

fn dechunk(buf: &[u8], chunked: bool, cut: bool) -> Result<Vec<u8>, Failure> {
    if !chunked {
        return Ok(buf.to_vec());
    }
    let (mut out, mut rest) = (Vec::new(), buf);
    loop {
        let Some(end) = rest.windows(2).position(|w| w == b"\r\n") else {
            return if cut { Ok(out) } else { Err(Failure::Failed("bad chunk".into())) };
        };
        let size_text = String::from_utf8_lossy(&rest[..end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| Failure::Failed("bad chunk size".into()))?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        match rest.get(..size) {
            Some(data) => out.extend_from_slice(data),
            None if cut => return Ok([out, rest.to_vec()].concat()),
            None => return Err(Failure::Failed("short chunk".into())),
        }
        rest = rest.get(size + 2..).unwrap_or(&[]);
    }
}

// As many as undici takes.
const MAX_CODINGS: usize = 5;

fn codings(coding: Option<&str>) -> Result<Vec<String>, Failure> {
    let codings: Vec<String> = coding.unwrap_or("").to_lowercase().split(',').map(|c| c.trim().to_string()).collect();
    if codings.len() > MAX_CODINGS {
        return Err(Failure::Failed("too many content encodings".into()));
    }
    match codings.iter().find(|c| !matches!(c.as_str(), "" | "identity" | "gzip" | "x-gzip" | "deflate")) {
        Some(bad) => Err(Failure::Failed(format!("refused Content-Encoding {bad}"))),
        None => Ok(codings),
    }
}

fn decode(body: Vec<u8>, codings: &[String], max: usize, cut: bool) -> Result<Vec<u8>, Failure> {
    let mut data = body;
    for c in codings.iter().rev() {
        let mut out = Vec::new();
        let read = match c.as_str() {
            "gzip" | "x-gzip" => flate2::read::MultiGzDecoder::new(&data[..]).take(max as u64 + 1).read_to_end(&mut out),
            "deflate" if data.first().is_some_and(|b| b & 0x0f == 8) => flate2::read::ZlibDecoder::new(&data[..]).take(max as u64 + 1).read_to_end(&mut out),
            "deflate" => flate2::read::DeflateDecoder::new(&data[..]).take(max as u64 + 1).read_to_end(&mut out),
            _ => continue,
        };
        if let Err(e) = read
            && !cut
        {
            return Err(Failure::Failed(e.to_string()));
        }
        data = out;
    }
    Ok(data)
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, request: &str, limit: Limit) -> Result<(Head, Vec<u8>), Failure> {
    let (max, cut, until_head) = match limit {
        Limit::Refuse(n) => (n, false, false),
        Limit::Cut(n) => (n, true, false),
        Limit::Head(n) => (n, true, true),
    };
    s.write_all(request.as_bytes()).await.map_err(|e| Failure::Failed(e.to_string()))?;
    let mut buf = Vec::new();
    let head = read_head(&mut s, &mut buf).await?;
    let redirect = (300..400).contains(&head.status) && head.headers.iter().any(|(k, _)| k == "location");
    let coding = head.headers.iter().find(|(k, _)| k == "content-encoding").map(|(_, v)| v.clone());
    let codings = codings(coding.as_deref())?;
    let declared = head.headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse::<usize>().ok());
    if redirect || !(200..300).contains(&head.status) {
        return Ok((head, Vec::new()));
    }
    if !cut && declared.is_some_and(|n| n > max) {
        return Err(Failure::TooLarge);
    }
    let raw = read_body(&mut s, buf, &head, if cut { max } else { max + HEAD_MAX }, cut, until_head.then_some(&codings[..])).await?;
    let body = off_thread(move || decode(raw, &codings, max, cut)).await??;
    if !cut && body.len() > max {
        return Err(Failure::TooLarge);
    }
    Ok((head, body))
}

pub(crate) async fn get(start: &str, accept: &str, limit: Limit) -> Result<Reply, Failure> {
    get_as(start, accept, limit, USER_AGENT).await
}

const OVERALL: std::time::Duration = std::time::Duration::from_secs(60);

pub(crate) async fn get_as(start: &str, accept: &str, limit: Limit, agent: &str) -> Result<Reply, Failure> {
    tokio::time::timeout(OVERALL, fetch_as(start, accept, limit, agent, &[])).await.unwrap_or_else(|_| Err(Failure::Failed("timed out".into())))
}

// Extra headers go to the first host only, never to wherever it redirects.
pub(crate) async fn get_with(start: &str, accept: &str, limit: Limit, headers: &[(&str, &str)]) -> Result<Reply, Failure> {
    if headers.iter().any(|(k, v)| !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || v.bytes().any(|b| b < 0x20 || b == 0x7f)) {
        return Err(Failure::Blocked);
    }
    tokio::time::timeout(OVERALL, fetch_as(start, accept, limit, USER_AGENT, headers)).await.unwrap_or_else(|_| Err(Failure::Failed("timed out".into())))
}

async fn fetch_as(start: &str, accept: &str, limit: Limit, agent: &str, headers: &[(&str, &str)]) -> Result<Reply, Failure> {
    let mut current = url::Url::parse(start).map_err(|_| Failure::Blocked)?;
    let origin = current.origin();
    for _ in 0..=MAX_REDIRECTS {
        let addr = resolve(&current).await?;
        let host = current.host_str().unwrap_or("").to_string();
        let authority = current.port().map_or(host.clone(), |p| format!("{host}:{p}"));
        let path = current.query().map_or(current.path().to_string(), |q| format!("{}?{q}", current.path()));
        let extra: String = if current.origin() == origin { headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect() } else { String::new() };
        let request = format!(
            "GET {path} HTTP/1.1\r\nhost: {authority}\r\nuser-agent: {agent}\r\naccept: {accept}\r\naccept-encoding: gzip, deflate\r\naccept-language: en;q=0.9,*;q=0.5\r\n{extra}connection: close\r\n\r\n"
        );
        let tcp = tokio::net::TcpStream::connect(addr).await.map_err(|e| Failure::Failed(e.to_string()))?;
        let (head, body) = if current.scheme() == "https" {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| Failure::Failed(e.to_string()))?
                .with_root_certificates(roots)
                .with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from(host.trim_matches(['[', ']']).to_string()).map_err(|e| Failure::Failed(e.to_string()))?;
            let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg)).connect(name, tcp).await.map_err(|e| Failure::Failed(e.to_string()))?;
            exchange(tls, &request, limit).await?
        } else {
            exchange(tcp, &request, limit).await?
        };
        if (300..400).contains(&head.status)
            && let Some(location) = head.headers.iter().find(|(k, _)| k == "location").map(|(_, v)| v.clone())
        {
            current = current.join(&location).map_err(|_| Failure::Blocked)?;
            continue;
        }
        return Ok(Reply { status: head.status, headers: head.headers, body, final_url: current.to_string() });
    }
    Err(Failure::Blocked)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_body_is_encoded_at_most_five_times() {
        assert_eq!(super::codings(Some("gzip, deflate")).unwrap(), ["gzip", "deflate"]);
        assert!(super::codings(Some(&["gzip"; 5].join(","))).is_ok());
        assert!(super::codings(Some(&["gzip"; 6].join(","))).is_err());
    }

    #[test]
    fn hosts_and_addresses_read_as_ts_does() {
        for h in ["localhost", "LOCALHOST", "a.localhost", "x.internal", "127.0.0.1", "10.1.2.3", "[::1]", "[::ffff:10.0.0.1]", "[fe80::1]", "169.254.169.254", "0.0.0.0", "[::]", "metadata.google.internal"] {
            assert!(super::blocked_host(h), "{h}");
        }
        for h in ["example.com", "8.8.8.8", "[2606:4700::1111]", "[::ffff:8.8.8.8]"] {
            assert!(!super::blocked_host(h), "{h}");
        }
        assert!(!crate::address::is_public("2002:0a00:0001::1"));
        assert!(crate::address::is_public("2002:0808:0808::1"));
        assert!(!crate::address::is_public("64:ff9b::7f00:1"));
        assert!(!crate::address::is_public("2001:db8::1"));
        assert!(!crate::address::is_public("fe80::1%lo0"));
    }
}

#[cfg(test)]
mod head_tests {
    use std::io::Write;

    use tokio::io::AsyncWriteExt;

    async fn served(response: Vec<u8>, limit: super::Limit) -> Vec<u8> {
        let (client, mut server) = tokio::io::duplex(1 << 20);
        tokio::spawn(async move {
            server.write_all(&response).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        });
        let read = super::exchange(client, "GET / HTTP/1.1\r\n\r\n", limit);
        tokio::time::timeout(std::time::Duration::from_secs(5), read).await.expect("stopped at </head>").unwrap().1
    }

    #[tokio::test]
    async fn a_head_read_stops_once_the_head_is_in() {
        let page = b"<html><head><title>x</title></head>";
        let mut chunked = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n".to_vec();
        for part in page.chunks(9) {
            chunked.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
            chunked.extend_from_slice(part);
            chunked.extend_from_slice(b"\r\n");
        }
        assert_eq!(served(chunked, super::Limit::Head(1 << 20)).await, page);

        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(page).unwrap();
        gz.flush().unwrap();
        let body = gz.get_ref().clone();
        let mut zipped = format!("HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\n\r\n", body.len() + 5000).into_bytes();
        zipped.extend_from_slice(&body);
        assert_eq!(served(zipped, super::Limit::Head(1 << 20)).await, page);
    }

    #[tokio::test]
    async fn a_head_that_arrives_in_pieces_still_stops() {
        let (client, mut server) = tokio::io::duplex(1 << 20);
        tokio::spawn(async move {
            server.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\n<html><HEAD><title>x").await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            server.write_all(b"</title></HEAD><body>").await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        });
        let read = super::exchange(client, "GET / HTTP/1.1\r\n\r\n", super::Limit::Head(1 << 20));
        let body = tokio::time::timeout(std::time::Duration::from_secs(5), read).await.expect("stopped at </head>").unwrap().1;
        assert_eq!(body, b"<html><HEAD><title>x</title></HEAD><body>");
    }
}
