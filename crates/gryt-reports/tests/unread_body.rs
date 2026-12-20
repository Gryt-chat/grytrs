use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Service(Child, std::path::PathBuf);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn start() -> (Service, u16) {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dir = std::env::temp_dir().join(format!("gryt-reports-unread-{}-{port}", std::process::id()));
    let child = Command::new(env!("CARGO_BIN_EXE_gryt-reports"))
        .env_clear()
        .envs([("REPORTS_APP_KEYS", "desktop:k1"), ("REPORTS_ADMIN_TOKEN", "t"), ("HOST", "127.0.0.1"), ("PORT", &port.to_string()), ("DATA_DIR", dir.to_str().unwrap_or("."))])
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let service = Service(child, dir);
    let started = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(started.elapsed() < Duration::from_secs(10), "service never listened");
        std::thread::sleep(Duration::from_millis(50));
    }
    (service, port)
}

fn status_after_big_post(port: u16, path: &str, extra: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = vec![b'a'; 3 << 20];
    let sent = s.write_all(format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n{extra}\r\n", body.len()).as_bytes()).and_then(|_| s.write_all(&body));
    if let Err(e) = sent {
        return format!("send failed: {e}");
    }
    let mut buf = [0u8; 64];
    match s.read(&mut buf) {
        Ok(n) => String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string(),
        Err(e) => format!("read failed: {e}"),
    }
}

#[test]
fn refusing_before_the_body_still_answers() {
    let (_service, port) = start();
    assert_eq!(status_after_big_post(port, "/v1/reports", "Origin: https://elsewhere.example\r\n"), "HTTP/1.1 403 Forbidden");
    assert_eq!(status_after_big_post(port, "/v1/unknown-apps", ""), "HTTP/1.1 401 Unauthorized");
    assert_eq!(status_after_big_post(port, "/admin/api/bans", ""), "HTTP/1.1 401 Unauthorized");
    assert_eq!(status_after_big_post(port, "/nowhere", ""), "HTTP/1.1 404 Not Found");
}
