use crate::lang::{Msg, msg, tr};
use std::io::{BufRead, BufReader, Read as _, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::embedded_config::{Config, LogLevel};

// What the client and `gryt-server host` say to each other: one JSON line each way per connection.
pub const LINE_MAX: u64 = 64 * 1024;
const ANSWER_MAX: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Stopped,
    Starting,
    Running,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Server,
    Sfu,
    Worker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub n: u64,
    pub server_id: Option<String>,
    pub source: Source,
    pub level: LogLevel,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub id: String,
    pub status: Status,
    pub config: Config,
    pub error: Option<String>,
}

impl State {
    pub fn server_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.config.server_port)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub rev: u64,
    pub version: Option<String>,
    pub servers: Vec<State>,
    pub progress: Option<String>,
    pub updating: bool,
    // The servers are new already. The part that carries calls waits until nobody is in one.
    pub waits_for_calls: bool,
    pub in_calls: u64,
    pub update_error: Option<String>,
    // A version that didn't stay up and was taken out again.
    pub skip: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Door {
    pub port: u16,
    pub token: String,
}

fn door_path(root: &Path) -> PathBuf {
    root.join("host.json")
}

// `root` is the gryt-servers folder. Only the user can read the file, so only their programs know the token.
pub fn write_door(root: &Path, door: &Door) -> std::io::Result<()> {
    let path = door_path(root);
    let temp = path.with_extension("new");
    let _ = std::fs::remove_file(&temp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&temp)?.write_all(serde_json::to_string(door)?.as_bytes())?;
    std::fs::rename(temp, path)
}

pub fn remove_door(root: &Path) {
    let _ = std::fs::remove_file(door_path(root));
}

pub const AWAY: Msg = msg("The server program isn't running");

pub fn ask<T: DeserializeOwned>(root: &Path, cmd: &str, mut with: Value, wait: Duration) -> Result<T, String> {
    let away = |_: std::io::Error| tr(AWAY).to_string();
    let door: Door = serde_json::from_slice(&std::fs::read(door_path(root)).map_err(away)?).map_err(|_| tr(AWAY))?;
    let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, door.port)), Duration::from_secs(1)).map_err(away)?;
    let _ = s.set_read_timeout(Some(wait));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    if !with.is_object() {
        with = json!({});
    }
    with["token"] = door.token.into();
    with["cmd"] = cmd.into();
    s.write_all(format!("{with}\n").as_bytes()).map_err(away)?;
    let mut line = String::new();
    BufReader::new(s.take(ANSWER_MAX)).read_line(&mut line).map_err(|_| tr("The server program didn't answer"))?;
    let mut answer: Value = serde_json::from_str(&line).map_err(|_| tr("The server program didn't answer"))?;
    match answer["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => serde_json::from_value(answer["ok"].take()).map_err(|_| tr("The server program answered something else").into()),
    }
}

// A browser can reach loopback, and what it sends starts with a request line. Only our own first line gets in.
pub fn admit(line: &str, token: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    let given = v["token"].as_str()?.as_bytes();
    let same = given.len() == token.len() && given.iter().zip(token.as_bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    (same && !token.is_empty() && v.get("origin").is_none()).then_some(v)
}

// How long until a crashed program is started again, or None to leave it and say so.
pub fn restart_after(crashes: usize) -> Option<Duration> {
    [1, 5, 30].get(crashes.checked_sub(1)?).map(|s| Duration::from_secs(*s))
}

pub const STEADY: Duration = Duration::from_secs(60);

pub fn crashes_now(before: usize, up: Duration) -> usize {
    if up >= STEADY { 1 } else { before + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_waits_1_5_and_30_seconds_and_then_it_stops() {
        let mut crashes = 0;
        let mut waits = Vec::new();
        loop {
            crashes = crashes_now(crashes, Duration::from_secs(2));
            let Some(w) = restart_after(crashes) else { break };
            waits.push(w.as_secs());
        }
        assert_eq!(waits, [1, 5, 30]);
        assert_eq!(crashes_now(3, STEADY), 1, "a program that stayed up starts over");
    }

    #[test]
    fn only_our_own_line_with_the_token_gets_in() {
        assert_eq!(admit(r#"{"token":"abc","cmd":"watch"}"#, "abc").unwrap()["cmd"], "watch");
        for bad in ["", "{}", r#"{"token":"abd"}"#, r#"{"token":""}"#, r#"{"token":"abcd"}"#, r#"{"cmd":"watch"}"#, "POST / HTTP/1.1", "GET /?token=abc HTTP/1.1", r#"{"token":"abc","origin":"https://example.com"}"#] {
            assert!(admit(bad, "abc").is_none(), "{bad}");
        }
        assert!(admit(r#"{"token":""}"#, "").is_none());
    }
}
