use std::path::PathBuf;
use std::time::{Duration, Instant};

use gryt_core::discord_ipc::ActivityEvent;
use serde_json::Value;

use crate::duplex::Duplex;
use crate::hub::PROTOCOL_VERSION;

pub const PRIVATE_ENV: &str = "GRYT_RS_HELPER_PRIVATE";
const MAX_LINE: usize = 96 * 1024;

pub fn private_path() -> PathBuf {
    if let Some(path) = std::env::var_os(PRIVATE_ENV).filter(|p| !p.is_empty()) {
        return path.into();
    }
    crate::platform::default_private_path()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub slot: Option<usize>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Hello(Status),
    State(Status),
    Activity(ActivityEvent),
}

pub fn parse_line(line: &str) -> Option<Message> {
    let msg: Value = serde_json::from_str(line).ok()?;
    let obj = msg.as_object()?;
    let kind = obj.get("type")?.as_str()?;
    let status = || {
        let slot = obj.get("slot").and_then(Value::as_u64).filter(|_| obj.get("state").and_then(Value::as_str) == Some("holding"));
        Status { slot: slot.map(|s| s as usize), pid: obj.get("pid").and_then(Value::as_u64).map(|p| p as u32) }
    };
    match kind {
        "hello" if obj.get("version").and_then(Value::as_u64) == Some(PROTOCOL_VERSION) => Some(Message::Hello(status())),
        "state" => Some(Message::State(status())),
        "activity" => {
            let client_id = obj.get("clientId")?.as_str()?;
            if !(1..=32).contains(&client_id.len()) || !client_id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(Message::Activity(ActivityEvent {
                connection: obj.get("connection")?.as_u64()?,
                client_id: client_id.into(),
                pid: obj.get("pid").and_then(Value::as_f64),
                activity: obj.get("activity").and_then(Value::as_object).cloned(),
            }))
        }
        _ => None,
    }
}

pub struct Link {
    stream: Box<dyn Duplex>,
    buffered: Vec<u8>,
    queued: Vec<Message>,
    pub status: Status,
}

pub struct Closed;

impl Link {
    pub fn connect(path: &std::path::Path, hello_wait: Duration) -> Option<Link> {
        let stream = crate::platform::connect_private(path)?;
        let mut link = Link { stream, buffered: Vec::new(), queued: Vec::new(), status: Status { slot: None, pid: None } };
        let until = Instant::now() + hello_wait;
        while Instant::now() < until {
            let mut batch = link.read(Duration::from_millis(50)).ok()?.into_iter();
            if let Some(Message::Hello(status)) = batch.by_ref().find(|m| matches!(m, Message::Hello(_))) {
                link.status = status;
                link.queued = batch.collect();
                return Some(link);
            }
        }
        None
    }

    pub fn poll(&mut self, wait: Duration) -> Result<Vec<Message>, Closed> {
        if !self.queued.is_empty() {
            return Ok(std::mem::take(&mut self.queued));
        }
        self.read(wait)
    }

    fn read(&mut self, wait: Duration) -> Result<Vec<Message>, Closed> {
        let mut buf = [0u8; 4096];
        let n = match self.stream.read_some(&mut buf, wait) {
            Ok(Some(0)) | Err(_) => return Err(Closed),
            Ok(None) => return Ok(Vec::new()),
            Ok(Some(n)) => n,
        };
        self.buffered.extend_from_slice(&buf[..n]);
        let mut out = Vec::new();
        while let Some(end) = self.buffered.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buffered.drain(..=end).collect();
            if let Some(msg) = std::str::from_utf8(&line[..end]).ok().and_then(parse_line) {
                if let Message::State(status) = msg {
                    self.status = Status { pid: self.status.pid, ..status };
                }
                out.push(msg);
            }
        }
        if self.buffered.len() > MAX_LINE {
            return Err(Closed);
        }
        Ok(out)
    }

    pub fn served_by(&self, binary: &std::path::Path) -> bool {
        let same = |a: &std::path::Path, b: &std::path::Path| std::fs::canonicalize(a).ok().is_some_and(|a| std::fs::canonicalize(b).ok() == Some(a));
        self.status.pid.and_then(crate::platform::process_path).is_some_and(|p| same(&p, binary))
    }

    pub fn quit(&mut self) {
        let _ = self.stream.write_all(b"{\"type\":\"quit\"}\n");
        self.stream.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_own_binary() {
        let own = crate::platform::process_path(std::process::id()).unwrap();
        assert_eq!(std::fs::canonicalize(own).unwrap(), std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap());
    }

    #[test]
    fn lines_parse_as_the_helper_writes_them() {
        assert_eq!(parse_line(r#"{"type":"hello","version":1,"pid":3,"state":"holding","slot":2}"#), Some(Message::Hello(Status { slot: Some(2), pid: Some(3) })));
        assert_eq!(parse_line(r#"{"type":"state","state":"yielded","slot":null}"#), Some(Message::State(Status { slot: None, pid: None })));
        assert_eq!(parse_line(r#"{"type":"hello","version":2,"state":"holding","slot":0}"#), None);
        let Some(Message::Activity(e)) = parse_line(r#"{"type":"activity","connection":4,"clientId":"1234","pid":42,"activity":{"details":"Ranked"}}"#) else { panic!() };
        assert_eq!((e.connection, e.pid, e.activity.is_some()), (4, Some(42.0), true));
        assert_eq!(parse_line(r#"{"type":"activity","connection":4,"clientId":"x1","activity":null}"#), None);
        assert_eq!(parse_line("nope"), None);
    }
}
