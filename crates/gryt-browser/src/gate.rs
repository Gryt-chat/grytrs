use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEAD: usize = 256 * 1024;
const CONNECT_WITHIN: Duration = Duration::from_secs(10);
const REFUSED: &[u8] = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const FAILED: &[u8] = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

// Everything the browser loads goes through here, so nobody in the call can reach this machine or its network from a page.
// Names are looked up here too: a name that moves to a private address between two lookups still ends up refused.
pub async fn run(listener: TcpListener, allowed: Arc<Vec<String>>) {
    loop {
        match listener.accept().await {
            Ok((client, _)) => {
                let allowed = allowed.clone();
                tokio::spawn(async move { drop(one(client, &allowed).await) });
            }
            Err(e) => {
                eprintln!("gate     {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn read_head(s: &mut TcpStream) -> io::Result<Option<(String, Vec<u8>)>> {
    let (mut got, mut buf) = (Vec::new(), [0; 8192]);
    loop {
        let n = s.read(&mut buf).await?;
        if n == 0 {
            return Ok(None);
        }
        let from = got.len().saturating_sub(3);
        got.extend_from_slice(&buf[..n]);
        if let Some(at) = got[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = got.split_off(from + at + 4);
            return Ok(String::from_utf8(got).ok().map(|head| (head, rest)));
        }
        if got.len() > MAX_HEAD {
            return Ok(None);
        }
    }
}

fn host_port(authority: &str, default: u16) -> Option<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, port) = rest.split_once(']')?;
        return Some((host.into(), if port.is_empty() { default } else { port.strip_prefix(':')?.parse().ok()? }));
    }
    match authority.split_once(':') {
        Some((host, port)) if !host.is_empty() => Some((host.into(), port.parse().ok()?)),
        None if !authority.is_empty() => Some((authority.into(), default)),
        _ => None,
    }
}

enum Asked {
    Tunnel(String, u16),
    Page { host: String, port: u16, line: String },
}

fn asked(line: &str) -> Option<Asked> {
    let mut words = line.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if method == "CONNECT" {
        return host_port(target, 443).map(|(host, port)| Asked::Tunnel(host, port));
    }
    let rest = target.strip_prefix("http://")?;
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, port) = host_port(rest[..cut].rsplit('@').next()?, 80)?;
    let path = &rest[cut..];
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(Asked::Page { host, port, line: format!("{method} {slash}{path} {version}") })
}

fn dial_error() -> io::Error {
    io::Error::from(io::ErrorKind::PermissionDenied)
}

async fn dial(host: &str, port: u16, allowed: &[String]) -> io::Result<TcpStream> {
    let open = allowed.iter().any(|a| host_port(a, port).is_some_and(|(h, p)| h.eq_ignore_ascii_case(host) && p == port));
    let found: Vec<_> = tokio::time::timeout(CONNECT_WITHIN, tokio::net::lookup_host((host, port))).await??.filter(|a| open || gryt_core::public_ip::is_public(a.ip())).collect();
    let mut last = dial_error();
    for to in found {
        match tokio::time::timeout(CONNECT_WITHIN, TcpStream::connect(to)).await {
            Ok(Ok(s)) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Ok(Err(e)) => last = e,
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

// The browser would send its next request, for any site, down a connection it thinks is still open.
fn closing(head: &str, first: &str) -> String {
    let kept = head.split("\r\n").skip(1).filter(|l| {
        let name = l.split(':').next().unwrap_or_default().trim();
        !l.is_empty() && !["connection", "proxy-connection", "keep-alive", "proxy-authorization"].iter().any(|h| name.eq_ignore_ascii_case(h))
    });
    let mut out = format!("{first}\r\n");
    for l in kept {
        out.push_str(l);
        out.push_str("\r\n");
    }
    out + "Connection: close\r\n\r\n"
}

async fn one(mut client: TcpStream, allowed: &[String]) -> io::Result<()> {
    let _ = client.set_nodelay(true);
    let Some((head, rest)) = read_head(&mut client).await? else { return Ok(()) };
    let Some(asked) = asked(head.lines().next().unwrap_or_default()) else { return client.write_all(REFUSED).await };
    let (Asked::Tunnel(host, port) | Asked::Page { host, port, .. }) = &asked;
    let mut site = match dial(host, *port, allowed).await {
        Ok(s) => s,
        Err(e) => return client.write_all(if e.kind() == io::ErrorKind::PermissionDenied { REFUSED } else { FAILED }).await,
    };
    match asked {
        Asked::Tunnel(..) => client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await?,
        Asked::Page { line, .. } => {
            site.write_all(closing(&head, &line).as_bytes()).await?;
            site.write_all(&rest).await?;
            let (mut from_site, mut to_site) = site.split();
            let (mut from_client, mut to_client) = client.split();
            let answer = async {
                let mut head = vec![];
                let mut buf = [0; 8192];
                let end = loop {
                    let n = from_site.read(&mut buf).await?;
                    if n == 0 || head.len() > MAX_HEAD {
                        return Ok(());
                    }
                    head.extend_from_slice(&buf[..n]);
                    if let Some(at) = head.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at + 4;
                    }
                };
                let text: String = head[..end].iter().map(|b| char::from(*b)).collect();
                let first = text.split("\r\n").next().unwrap_or_default().to_string();
                let bytes: Vec<u8> = closing(&text, &first).chars().map(|c| c as u8).collect();
                to_client.write_all(&bytes).await?;
                to_client.write_all(&head[end..]).await?;
                tokio::io::copy(&mut from_site, &mut to_client).await.map(|_| ())
            };
            return tokio::select! {
                r = answer => r,
                r = async { tokio::io::copy(&mut from_client, &mut to_site).await?; std::future::pending().await } => r,
            };
        }
    }
    site.write_all(&rest).await?;
    tokio::io::copy_bidirectional(&mut client, &mut site).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn gate(allowed: Vec<String>) -> std::net::SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(run(l, Arc::new(allowed)));
        at
    }

    async fn ask(gate: std::net::SocketAddr, text: &str) -> String {
        let mut s = TcpStream::connect(gate).await.unwrap();
        s.write_all(text.as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out)).await;
        out
    }

    async fn site() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let (head, _) = read_head(&mut s).await.unwrap().unwrap();
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nConnection: keep-alive\r\nContent-Length: {}\r\n\r\n{head}", head.len()).as_bytes()).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn this_machine_and_its_network_are_out_of_reach() {
        let (port, at) = (site().await, gate(vec![]).await);
        for host in ["127.0.0.1", "localhost", "[::1]", "[::ffff:127.0.0.1]", "0.0.0.0", "169.254.169.254", "192.168.1.1", "2130706433", "0x7f.1"] {
            assert!(!ask(at, &format!("CONNECT {host}:{port} HTTP/1.1\r\n\r\n")).await.contains(" 200 "), "{host}");
            assert!(!ask(at, &format!("GET http://{host}:{port}/ HTTP/1.1\r\n\r\n")).await.contains(" 200 "), "{host}");
        }
        assert!(!ask(at, &format!("GET http://a.example@127.0.0.1:{port}/ HTTP/1.1\r\n\r\n")).await.contains(" 200 "));
    }

    #[tokio::test]
    async fn an_allowed_page_loads_once_per_connection() {
        let port = site().await;
        let at = gate(vec![format!("localhost:{port}")]).await;
        let got = ask(at, &format!("GET http://localhost:{port}/a?b HTTP/1.1\r\nHost: localhost\r\nProxy-Connection: keep-alive\r\n\r\n")).await;
        assert!(got.contains("GET /a?b HTTP/1.1\r\nHost: localhost\r\nConnection: close"), "{got}");
        assert!(!got.to_lowercase().contains("keep-alive"), "{got}");
        assert!(ask(at, &format!("CONNECT localhost:{port} HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\n\r\n")).await.contains("200 OK\r\n\r\nHTTP/1.1 200"));
        assert!(!ask(at, &format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n")).await.contains(" 200 "));
    }

    #[test]
    fn requests_are_read_as_a_proxy_gets_them() {
        assert_eq!(host_port("[::1]:8", 1), Some(("::1".into(), 8)));
        assert_eq!((host_port("a.example", 80), host_port(":1", 80), host_port("a:b", 80)), (Some(("a.example".into(), 80)), None, None));
        assert!(asked("GET /local HTTP/1.1").is_none() && asked("GET").is_none());
        assert!(matches!(asked("GET http://a.example?x HTTP/1.1"), Some(Asked::Page { line, .. }) if line == "GET /?x HTTP/1.1"));
    }
}
