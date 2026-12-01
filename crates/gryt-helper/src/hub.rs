use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gryt_core::discord_ipc::ActivityEvent;
use serde_json::{Value, json};

use crate::duplex::{Duplex, Out};

pub const PROTOCOL_VERSION: u64 = 1;
const MAX_APPS: usize = 4;
const MAX_LINE: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SlotState {
    pub holding: bool,
    pub slot: usize,
}

fn with_state(mut msg: Value, state: SlotState) -> Value {
    let (word, slot) = if state.holding { ("holding", json!(state.slot)) } else { ("yielded", Value::Null) };
    msg["state"] = word.into();
    msg["slot"] = slot;
    msg
}

fn activity_message(e: &ActivityEvent) -> Value {
    let mut msg = json!({ "type": "activity", "connection": e.connection, "clientId": e.client_id, "activity": e.activity });
    if let Some(pid) = e.pid {
        msg["pid"] = json!(pid);
    }
    msg
}

struct Inner {
    activities: BTreeMap<u64, ActivityEvent>,
    state: SlotState,
    apps: Vec<(u64, Box<dyn Out>)>,
    next: u64,
}

pub struct Hub {
    inner: Mutex<Inner>,
    on_quit: Box<dyn Fn() + Send + Sync>,
}

impl Inner {
    fn send(out: &mut Box<dyn Out>, msg: &Value) -> bool {
        let ok = out.write_all(format!("{msg}\n").as_bytes()).and_then(|()| out.flush()).is_ok();
        if !ok {
            out.close();
        }
        ok
    }

    fn broadcast(&mut self, msg: &Value) {
        self.apps.retain_mut(|(_, out)| Self::send(out, msg));
    }
}

impl Hub {
    pub fn new(on_quit: impl Fn() + Send + Sync + 'static) -> Self {
        Self { inner: Mutex::new(Inner { activities: BTreeMap::new(), state: SlotState::default(), apps: Vec::new(), next: 0 }), on_quit: Box::new(on_quit) }
    }

    pub fn activity(&self, event: &ActivityEvent) {
        let mut inner = self.inner.lock().expect("hub");
        match &event.activity {
            None => inner.activities.remove(&event.connection),
            Some(_) => inner.activities.insert(event.connection, event.clone()),
        };
        inner.broadcast(&activity_message(event));
    }

    pub fn set_state(&self, state: SlotState) {
        let mut inner = self.inner.lock().expect("hub");
        if inner.state == state {
            return;
        }
        inner.state = state;
        inner.broadcast(&with_state(json!({ "type": "state" }), state));
    }

    pub fn state(&self) -> SlotState {
        self.inner.lock().expect("hub").state
    }

    pub fn serve_app(&self, mut stream: Box<dyn Duplex>, stop: &AtomicBool) {
        let Ok(out) = stream.writer() else { return };
        let id = {
            let mut inner = self.inner.lock().expect("hub");
            if inner.apps.len() >= MAX_APPS {
                stream.shutdown();
                return;
            }
            inner.next += 1;
            let id = inner.next;
            let hello = with_state(json!({ "type": "hello", "version": PROTOCOL_VERSION, "pid": std::process::id() }), inner.state);
            let mut out = out;
            let mut alive = Inner::send(&mut out, &hello);
            for e in inner.activities.values() {
                alive = alive && Inner::send(&mut out, &activity_message(e));
            }
            if !alive {
                return;
            }
            inner.apps.push((id, out));
            id
        };
        let mut line = Vec::new();
        let mut buf = [0u8; 512];
        'read: while !stop.load(Ordering::Relaxed) {
            let n = match stream.read_some(&mut buf, Duration::from_millis(500)) {
                Ok(Some(0)) | Err(_) => break,
                Ok(None) => continue,
                Ok(Some(n)) => n,
            };
            for &b in &buf[..n] {
                if b != b'\n' {
                    line.push(b);
                    if line.len() > MAX_LINE {
                        break 'read;
                    }
                    continue;
                }
                let quit = serde_json::from_slice::<Value>(&line).is_ok_and(|v| v["type"] == "quit");
                line.clear();
                if quit {
                    (self.on_quit)();
                    break 'read;
                }
            }
        }
        self.inner.lock().expect("hub").apps.retain(|(app, _)| *app != id);
        stream.shutdown();
    }
}
