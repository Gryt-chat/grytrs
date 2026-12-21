use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use serde_json::Value;

use crate::conn::Conn;
use crate::hub::{Member, Out};
use crate::signal::Sfu;

const TO_ROOM: u8 = 1;
const FROM_ROOM: u8 = 2;
const MAX_ID: usize = 128;

// Serialises a name's insert and hub join against another connection's leave check; users_in never takes it.
static NAMES: Mutex<()> = Mutex::new(());

pub fn peer_id(user_id: &str) -> String {
    format!("virtual:{user_id}")
}

#[derive(Default)]
pub struct Set(HashMap<String, Arc<Member>>);

fn frame(op: u8, peer_id: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + peer_id.len() + payload.len());
    out.extend_from_slice(&[op, peer_id.len() as u8]);
    out.extend_from_slice(peer_id.as_bytes());
    out.extend_from_slice(payload);
    out
}

struct Deaf;
impl Out for Deaf {
    fn send(&self, _: &[u8]) {}
}

struct Listener {
    sfu: Weak<Sfu>,
    conn: Conn,
    peer_id: String,
    room_id: String,
    users: Mutex<HashMap<u32, String>>,
}

impl Out for Listener {
    fn send(&self, b: &[u8]) {
        let Some(id) = b.get(..4).map(|x| u32::from_be_bytes(x.try_into().unwrap())) else { return };
        let user = {
            let mut users = self.users.lock().unwrap();
            if !users.contains_key(&id)
                && let Some(sfu) = self.sfu.upgrade()
            {
                let named = crate::signal::users_in(&sfu, &self.room_id);
                for (peer, n) in sfu.audio.senders(&self.room_id) {
                    if let Some(u) = named.get(&peer) {
                        users.insert(n, u.clone());
                    }
                }
            }
            users.get(&id).cloned()
        };
        let Some(user) = user.filter(|u| u.len() <= MAX_ID) else { return };
        let mut payload = Vec::with_capacity(1 + user.len() + b.len() - 4);
        payload.push(user.len() as u8);
        payload.extend_from_slice(user.as_bytes());
        payload.extend_from_slice(&b[4..]);
        self.conn.send_binary(frame(FROM_ROOM, &self.peer_id, &payload));
    }
}

pub fn join(sfu: &Arc<Sfu>, conn: &Conn, set: &mut Set, d: &Value) {
    let field = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or_default();
    let (room_id, user_id) = (field("room_id"), field("user_id"));
    let peer = peer_id(user_id);
    if (sfu.udp.is_none() && sfu.wt.is_none()) || user_id.is_empty() || peer.len() > MAX_ID || !sfu.rooms.server_owns_room(field("server_id"), field("server_password"), room_id) {
        return;
    }
    let out: Box<dyn Out> = if d["listen"] == true {
        Box::new(Listener { sfu: Arc::downgrade(sfu), conn: conn.clone(), peer_id: peer.clone(), room_id: room_id.into(), users: Mutex::default() })
    } else {
        Box::new(Deaf)
    };
    enter(sfu, set, room_id, &peer, user_id, out);
}

fn enter(sfu: &Sfu, set: &mut Set, room_id: &str, peer: &str, user_id: &str, out: Box<dyn Out>) {
    let _names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(old) = set.0.remove(peer) {
        sfu.audio.leave(&old);
    }
    sfu.virtual_users.lock().unwrap().insert(peer.into(), user_id.into());
    let m = sfu.audio.join_virtual(room_id, peer, out);
    set.0.insert(peer.into(), m);
}

pub fn leave(sfu: &Sfu, set: &mut Set, peer: &str) {
    if let Some(m) = set.0.remove(peer) {
        let _names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        sfu.audio.leave(&m);
        // Another server connection may have taken this peer over, and it still needs the name.
        if !sfu.audio.holds(peer) {
            sfu.virtual_users.lock().unwrap().remove(peer);
        }
    }
}

pub fn leave_all(sfu: &Sfu, set: &mut Set) {
    for peer in set.0.keys().cloned().collect::<Vec<_>>() {
        leave(sfu, set, &peer);
    }
}

pub fn forward(sfu: &Sfu, set: &Set, b: &[u8]) {
    if b.len() < 2 || b[0] != TO_ROOM || b.len() < 2 + b[1] as usize {
        return;
    }
    let (peer, datagram) = b[2..].split_at(b[1] as usize);
    if let Some(m) = std::str::from_utf8(peer).ok().and_then(|p| set.0.get(p)) {
        sfu.audio.forward(m, datagram, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_connection_leaving_keeps_the_name_its_successor_uses() {
        let cfg = crate::config::Config::from(&[("SFU_REQUIRE_CLIENT_TOKEN".to_string(), "false".to_string())].into()).unwrap();
        let sfu = Sfu { rooms: crate::rooms::Manager::new(false, None), cfg, audio: Arc::new(crate::hub::Hub::new(crate::hub::AUDIO)), video: None, udp: None, wt: None, virtual_users: Default::default() };
        let peer = peer_id("u");
        sfu.virtual_users.lock().unwrap().insert(peer.clone(), "u".into());
        let mut old = Set::default();
        old.0.insert(peer.clone(), sfu.audio.join_virtual("s_r", &peer, Box::new(Deaf)));
        let mut new = Set::default();
        new.0.insert(peer.clone(), sfu.audio.join_virtual("s_r", &peer, Box::new(Deaf)));
        leave(&sfu, &mut old, &peer);
        assert_eq!(crate::signal::users_in(&sfu, "s_r").get(&peer).map(String::as_str), Some("u"), "the old connection took the new one's name");
        leave(&sfu, &mut new, &peer);
        assert!(sfu.virtual_users.lock().unwrap().is_empty());
    }

    #[test]
    fn a_join_on_another_connection_waits_for_a_leave_to_finish() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let cfg = crate::config::Config::from(&[("SFU_REQUIRE_CLIENT_TOKEN".to_string(), "false".to_string())].into()).unwrap();
        let sfu = Arc::new(Sfu { rooms: crate::rooms::Manager::new(false, None), cfg, audio: Arc::new(crate::hub::Hub::new(crate::hub::AUDIO)), video: None, udp: None, wt: None, virtual_users: Default::default() });
        let peer = peer_id("u");
        let (armed, early) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (tx, rx) = std::sync::mpsc::channel::<Set>();
        let rx = Arc::new(Mutex::new(rx));
        let (w, a, e, r, p) = (Arc::downgrade(&sfu), armed.clone(), early.clone(), rx.clone(), peer.clone());
        let tx = Mutex::new(tx);
        let _ = sfu.audio.changed.set(Box::new(move |_| {
            let Some(sfu) = w.upgrade().filter(|_| a.swap(false, SeqCst)) else { return };
            let (tx, p) = (tx.lock().unwrap().clone(), p.clone());
            // The other connection's join starts between this leave's hub leave and its name check.
            std::thread::spawn(move || {
                let mut new = Set::default();
                enter(&sfu, &mut new, "s_r", &p, "u", Box::new(Deaf));
                let _ = tx.send(new);
            });
            std::thread::sleep(std::time::Duration::from_millis(300));
            e.store(r.lock().unwrap().try_recv().is_ok(), SeqCst);
        }));
        let mut old = Set::default();
        enter(&sfu, &mut old, "s_r", &peer, "u", Box::new(Deaf));
        armed.store(true, SeqCst);
        leave(&sfu, &mut old, &peer);
        assert!(!early.load(SeqCst), "the join ran inside the leave's check");
        let new = rx.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).expect("the join finished");
        assert!(sfu.audio.holds(&peer) && new.0.contains_key(&peer));
        assert_eq!(crate::signal::users_in(&sfu, "s_r").get(&peer).map(String::as_str), Some("u"), "the leave took the joining connection's name");
    }
}
