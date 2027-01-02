use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::Value;

fn body(answer: &str) -> Option<Value> {
    serde_json::from_str(answer[answer.find("\r\n\r\n")? + 4..].trim()).ok()
}

fn page_in(answer: &str) -> Option<String> {
    let Value::Array(pages) = body(answer)? else { return None };
    pages.iter().find(|p| p["type"] == "page").and_then(|p| p["webSocketDebuggerUrl"].as_str()).map(String::from)
}

fn ask(port: u16, path: &str, end: &[u8]) -> std::io::Result<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    // In one piece: `write!` sends each part by itself, and whoever answers the first one may hang up.
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes())?;
    let (mut out, mut buf) = (Vec::new(), [0; 4096]);
    while let Ok(n) = s.read(&mut buf) {
        out.extend_from_slice(&buf[..n]);
        if n == 0 || out.trim_ascii_end().ends_with(end) {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

// None until the browser is up.
pub fn browser_socket(port: u16) -> Option<String> {
    body(&ask(port, "/json/version", b"}").ok()?)?["webSocketDebuggerUrl"].as_str().map(String::from)
}

pub fn page_socket(port: u16) -> Result<String, String> {
    for _ in 0..50 {
        if let Some(url) = ask(port, "/json/list", b"]").ok().as_deref().and_then(page_in) {
            return Ok(url);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("the browser has no page to control".into())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    #[test]
    fn the_browser_is_found_once_it_answers() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0; 512];
            let n = s.read(&mut buf).unwrap();
            assert!(buf[..n].ends_with(b"\r\n\r\n"), "the whole question comes at once");
            s.write_all(b"HTTP/1.1 200 OK\r\n\r\n{\"webSocketDebuggerUrl\":\"ws://c\"}").unwrap();
        });
        assert_eq!(super::browser_socket(port).as_deref(), Some("ws://c"));
        t.join().unwrap();
        assert_eq!(super::browser_socket(port), None, "nobody is there now");
    }

    #[test]
    fn the_page_is_picked_over_workers() {
        let body = r#"[{"type":"worker","webSocketDebuggerUrl":"ws://a"},{"type":"page","webSocketDebuggerUrl":"ws://b"}]"#;
        assert_eq!(super::page_in(&format!("HTTP/1.1 200 OK\r\nA: b\r\n\r\n{body}")).as_deref(), Some("ws://b"));
        assert_eq!(super::page_in("HTTP/1.1 200 OK\r\n\r\n[]"), None);
    }
}
