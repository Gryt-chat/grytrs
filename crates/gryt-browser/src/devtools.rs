use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::Value;

fn page_in(answer: &str) -> Option<String> {
    let body = &answer[answer.find("\r\n\r\n")? + 4..];
    let Value::Array(pages) = serde_json::from_str(body.trim()).ok()? else { return None };
    pages.iter().find(|p| p["type"] == "page").and_then(|p| p["webSocketDebuggerUrl"].as_str()).map(String::from)
}

pub fn page_socket(port: u16) -> Result<String, String> {
    let ask = || -> std::io::Result<String> {
        let mut s = TcpStream::connect(("127.0.0.1", port))?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(s, "GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
        let (mut out, mut buf) = (Vec::new(), [0; 4096]);
        while let Ok(n) = s.read(&mut buf) {
            out.extend_from_slice(&buf[..n]);
            if n == 0 || out.trim_ascii_end().ends_with(b"]") {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    };
    for _ in 0..50 {
        if let Some(url) = ask().ok().as_deref().and_then(page_in) {
            return Ok(url);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("the browser has no page to control".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_is_picked_over_workers() {
        let body = r#"[{"type":"worker","webSocketDebuggerUrl":"ws://a"},{"type":"page","webSocketDebuggerUrl":"ws://b"}]"#;
        assert_eq!(super::page_in(&format!("HTTP/1.1 200 OK\r\nA: b\r\n\r\n{body}")).as_deref(), Some("ws://b"));
        assert_eq!(super::page_in("HTTP/1.1 200 OK\r\n\r\n[]"), None);
    }
}
