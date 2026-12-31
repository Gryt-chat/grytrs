use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::json;

use crate::conn::Conn;
use crate::hub::Withheld;
use crate::token::{self, Claims};

struct Peer {
    user_id: String,
    conn: Conn,
    claims: Claims,
}

struct Room {
    server_id: String,
    peers: Vec<(String, Peer)>,
    deafened: HashSet<String>,
    hidden: HashMap<String, HashSet<String>>,
    // Users the server hasn't admitted yet: they hear nothing and nobody hears or sees them.
    pending: HashSet<String>,
    last_activity: Instant,
}

impl Room {
    fn new(server_id: &str) -> Self {
        Room { server_id: server_id.into(), peers: Vec::new(), deafened: HashSet::new(), hidden: HashMap::new(), pending: HashSet::new(), last_activity: Instant::now() }
    }
}

#[derive(Default)]
struct State {
    rooms: HashMap<String, Room>,
    server_rooms: HashMap<String, Vec<String>>,
    servers: HashMap<String, String>,
    server_conns: HashMap<String, Conn>,
    admitting: HashSet<String>,
    alone_since: HashMap<String, Instant>,
}

pub struct Manager {
    state: Mutex<State>,
    require_client_token: bool,
    allowlist: Option<String>,
    pub on_withheld: OnceLock<Box<dyn Fn(&str, Withheld) + Send + Sync>>,
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn allowed(path: &str, server_id: &str, secret: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("the server allowlist can't be read: {e}"))?;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 2 || fields[0] != server_id {
            continue;
        }
        return if same(fields[1], secret) { Ok(()) } else { Err(format!("server {server_id} is listed with a different secret")) };
    }
    Err(format!("server {server_id} is not on this SFU's allowlist"))
}

fn withheld_of(room: &Room) -> Withheld {
    let clients = |users: &HashSet<String>| room.peers.iter().filter(|(_, p)| users.contains(&p.user_id)).map(|(c, _)| c.clone()).collect::<HashSet<_>>();
    let hidden = room.peers.iter().filter_map(|(c, p)| room.hidden.get(&p.user_id).map(|h| (c.clone(), clients(h)))).filter(|(_, h)| !h.is_empty()).collect();
    Withheld { deaf: clients(&room.deafened), hidden, pending: clients(&room.pending) }
}

fn named_for(room_id: &str, server_id: &str) -> bool {
    room_id.strip_prefix(server_id).and_then(|r| r.strip_prefix('_')).is_some_and(|r| !r.is_empty())
}

pub fn is_call_room(room_id: &str, server_id: &str) -> bool {
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new("^dm_g?[0-9a-f]{32}$").expect("a fixed pattern"));
    !server_id.is_empty() && room_id.strip_prefix(&format!("{server_id}_")).is_some_and(|c| CALL.is_match(c))
}

impl Manager {
    pub fn new(require_client_token: bool, allowlist: Option<String>) -> Self {
        Manager { state: Mutex::default(), require_client_token, allowlist, on_withheld: OnceLock::new() }
    }

    fn push_withheld(&self, room_id: &str) {
        let Some(f) = self.on_withheld.get() else { return };
        // Pushed under the lock so two changes can't land out of order.
        let s = self.state.lock().unwrap();
        f(room_id, s.rooms.get(room_id).map(withheld_of).unwrap_or_default());
    }

    fn notify(&self, server_id: &str, event: &str, room_id: &str, user_id: &str) {
        let conn = self.state.lock().unwrap().server_conns.get(server_id).cloned();
        if let Some(c) = conn {
            c.send_json(event, &json!({ "room_id": room_id, "user_id": user_id }));
        }
    }

    // Only servers that say they admit get new peers held, so an older server keeps working.
    pub fn set_admitting(&self, server_id: &str, on: bool) {
        let mut s = self.state.lock().unwrap();
        if on {
            s.admitting.insert(server_id.into());
        } else {
            s.admitting.remove(server_id);
        }
    }

    pub fn admit(&self, room_id: &str, user_id: &str) {
        if let Some(room) = self.state.lock().unwrap().rooms.get_mut(room_id) {
            room.pending.remove(user_id);
        }
        self.push_withheld(room_id);
    }

    pub fn set_server_connection(&self, server_id: &str, conn: Conn) {
        self.state.lock().unwrap().server_conns.insert(server_id.into(), conn);
    }

    pub fn total_peers(&self) -> usize {
        self.state.lock().unwrap().rooms.values().map(|r| r.peers.len()).sum()
    }

    pub fn peers_of_server(&self, server_id: &str) -> usize {
        self.state.lock().unwrap().rooms.values().filter(|r| r.server_id == server_id).map(|r| r.peers.len()).sum()
    }

    pub fn stats(&self) -> (usize, usize) {
        let s = self.state.lock().unwrap();
        (s.rooms.values().filter(|r| !r.peers.is_empty()).count(), s.rooms.values().map(|r| r.peers.len()).sum())
    }

    pub fn server_of_room(&self, room_id: &str) -> Option<String> {
        self.state.lock().unwrap().rooms.get(room_id).map(|r| r.server_id.clone())
    }

    pub fn connections(&self, room_id: &str) -> Vec<(String, String, Conn)> {
        let s = self.state.lock().unwrap();
        s.rooms.get(room_id).map(|r| r.peers.iter().map(|(c, p)| (c.clone(), p.user_id.clone(), p.conn.clone())).collect()).unwrap_or_default()
    }

    pub fn register_server(&self, server_id: &str, secret: &str, room_id: &str) -> Result<(), String> {
        if secret.is_empty() {
            log!("❌ Refusing to register server {server_id} with an empty secret. Upgrade the server; it generates one now");
            return Err(format!("server {server_id} registered with an empty secret"));
        }
        if let Some(path) = &self.allowlist {
            allowed(path, server_id, secret).inspect_err(|e| log!("❌ Refusing to register server {server_id}: {e}"))?;
        }
        if !named_for(room_id, server_id) {
            return Err(format!("room {room_id} is not named for server {server_id}"));
        }
        let mut s = self.state.lock().unwrap();
        match s.servers.get(server_id) {
            Some(existing) if !same(existing, secret) => {
                return Err(format!("server {server_id} is already registered with a different secret; if its key changed, restart this SFU so it forgets the old one"));
            }
            Some(_) => {}
            None => {
                s.servers.insert(server_id.into(), secret.into());
            }
        }
        if let Some(room) = s.rooms.get(room_id) {
            return if room.server_id == server_id { Ok(()) } else { Err(format!("room {room_id} already exists for different server")) };
        }
        s.rooms.insert(room_id.into(), Room::new(server_id));
        s.server_rooms.entry(server_id.into()).or_default().push(room_id.into());
        Ok(())
    }

    pub fn validate_join(&self, room_id: &str, server_id: &str, password: &str, user_token: &str, user_id: &str, now_ms: i64) -> Result<Claims, String> {
        let mut s = self.state.lock().unwrap();
        let Some(secret) = s.servers.get(server_id).cloned() else { return Err(format!("server {server_id} not registered")) };
        if secret.is_empty() {
            return Err(format!("server {server_id} has an empty secret"));
        }
        let claims = if !user_token.is_empty() {
            token::verify(&secret, user_token, room_id, user_id, now_ms).map_err(|e| format!("client token rejected: {e}"))?
        } else if self.require_client_token {
            return Err("a client token is required".into());
        } else if same(&secret, password) {
            log!("⚠️  Client joined room {room_id} on server {server_id} with a server password and no token; upgrade the server so it mints one, then set SFU_REQUIRE_CLIENT_TOKEN=true");
            Claims { capabilities: vec![token::CAP_SPEAK.into()] }
        } else {
            return Err("client presented neither a valid token nor a matching server password".into());
        };
        match s.rooms.get(room_id) {
            Some(room) if room.server_id != server_id => return Err(format!("room {room_id} does not belong to server {server_id}")),
            Some(_) => {}
            None if !named_for(room_id, server_id) => return Err(format!("room {room_id} is not named for server {server_id}")),
            None => {
                s.rooms.insert(room_id.into(), Room::new(server_id));
                s.server_rooms.entry(server_id.into()).or_default().push(room_id.into());
            }
        }
        Ok(claims)
    }

    pub fn add_peer(&self, room_id: &str, client_id: &str, user_id: &str, conn: Conn, claims: Claims) -> Result<(), String> {
        let (server_id, evicted, mut moved_from) = {
            let mut s = self.state.lock().unwrap();
            let s = &mut *s;
            let Some(server) = s.rooms.get(room_id).map(|r| r.server_id.clone()) else { return Err(format!("room {room_id} does not exist")) };
            // One seat per user per server: a join anywhere on the server moves them out of every other seat.
            let (mut evicted, mut moved_from) = (Vec::new(), Vec::new());
            for (id, other) in s.rooms.iter_mut().filter(|(_, r)| !user_id.is_empty() && r.server_id == server) {
                while let Some(i) = other.peers.iter().position(|(c, p)| p.user_id == user_id && (id != room_id || c != client_id)) {
                    evicted.push(other.peers.remove(i).1.conn);
                    other.deafened.remove(user_id);
                    if id != room_id {
                        other.pending.remove(user_id);
                        moved_from.push(id.clone());
                    }
                }
            }
            let Some(room) = s.rooms.get_mut(room_id) else { return Err(format!("room {room_id} does not exist")) };
            if !user_id.is_empty() && s.admitting.contains(&room.server_id) {
                room.pending.insert(user_id.into());
            }
            room.peers.push((client_id.into(), Peer { user_id: user_id.into(), conn, claims }));
            room.last_activity = Instant::now();
            (room.server_id.clone(), evicted, moved_from)
        };
        evicted.iter().for_each(Conn::close);
        moved_from.dedup();
        for old in &moved_from {
            self.notify(&server_id, "peer_left", old, user_id);
            self.push_withheld(old);
        }
        if !user_id.is_empty() {
            self.notify(&server_id, "peer_joined", room_id, user_id);
        }
        self.push_withheld(room_id);
        Ok(())
    }

    pub fn remove_peer(&self, room_id: &str, client_id: &str) {
        let left = {
            let mut s = self.state.lock().unwrap();
            let Some(room) = s.rooms.get_mut(room_id) else { return };
            let user = room.peers.iter().position(|(c, _)| c == client_id).map(|i| room.peers.remove(i).1.user_id);
            if let Some(u) = user.as_ref().filter(|u| !u.is_empty()) {
                room.deafened.remove(u);
                room.pending.remove(u);
            }
            room.last_activity = Instant::now();
            user.filter(|u| !u.is_empty()).map(|u| (room.server_id.clone(), u))
        };
        if let Some((server_id, user_id)) = left {
            self.notify(&server_id, "peer_left", room_id, &user_id);
        }
        self.push_withheld(room_id);
    }

    pub fn credentials_ok(&self, server_id: &str, password: &str) -> bool {
        self.state.lock().unwrap().servers.get(server_id).is_some_and(|p| !p.is_empty() && same(p, password))
    }

    pub fn server_owns_room(&self, server_id: &str, password: &str, room_id: &str) -> bool {
        let s = self.state.lock().unwrap();
        let ok = s.servers.get(server_id).is_some_and(|p| !p.is_empty() && same(p, password));
        ok && s.rooms.get(room_id).is_some_and(|r| r.server_id == server_id)
    }

    pub fn disconnect_user(&self, room_id: &str, user_id: &str) {
        let conn = self.state.lock().unwrap().rooms.get(room_id).and_then(|r| r.peers.iter().find(|(_, p)| p.user_id == user_id).map(|(_, p)| p.conn.clone()));
        if let Some(c) = conn {
            c.close();
        }
    }

    pub fn sync_rooms(&self, server_id: &str) -> serde_json::Value {
        let s = self.state.lock().unwrap();
        let rooms: Vec<_> = s
            .server_rooms
            .get(server_id)
            .into_iter()
            .flatten()
            .filter_map(|id| s.rooms.get(id).map(|r| (id, r)))
            .map(|(id, r)| (id, r.peers.iter().map(|(_, p)| p.user_id.clone()).filter(|u| !u.is_empty()).collect::<Vec<_>>(), r))
            .filter(|(_, users, _)| !users.is_empty())
            .map(|(id, users, r)| {
                let mut room = json!({ "room_id": id, "user_ids": users });
                if !r.pending.is_empty() {
                    let mut held: Vec<&String> = r.pending.iter().collect();
                    held.sort();
                    room["held_user_ids"] = json!(held);
                }
                room
            })
            .collect();
        json!({ "rooms": rooms })
    }

    pub fn set_deafened(&self, room_id: &str, user_id: &str, deafened: bool) {
        if let Some(room) = self.state.lock().unwrap().rooms.get_mut(room_id) {
            if deafened {
                room.deafened.insert(user_id.into());
            } else {
                room.deafened.remove(user_id);
            }
        }
        self.push_withheld(room_id);
    }

    pub fn set_hidden(&self, room_id: &str, user_id: &str, hidden: Vec<String>) {
        if let Some(room) = self.state.lock().unwrap().rooms.get_mut(room_id) {
            if hidden.is_empty() {
                room.hidden.remove(user_id);
            } else {
                room.hidden.insert(user_id.into(), hidden.into_iter().collect());
            }
        }
        self.push_withheld(room_id);
    }

    pub fn set_capabilities(&self, room_id: &str, user_id: &str, caps: Vec<String>) -> usize {
        let mut s = self.state.lock().unwrap();
        let Some(room) = s.rooms.get_mut(room_id) else { return 0 };
        let mut n = 0;
        for (_, p) in room.peers.iter_mut().filter(|(_, p)| p.user_id == user_id) {
            p.claims = Claims { capabilities: caps.clone() };
            n += 1;
        }
        n
    }

    pub fn conn_of(&self, client_id: &str) -> Option<Conn> {
        self.state.lock().unwrap().rooms.values().flat_map(|r| &r.peers).find(|(c, _)| c == client_id).map(|(_, p)| p.conn.clone())
    }

    pub fn has_peer(&self, room_id: &str, client_id: &str) -> bool {
        self.state.lock().unwrap().rooms.get(room_id).is_some_and(|r| r.peers.iter().any(|(c, _)| c == client_id))
    }

    // A deafened member's mic goes nowhere, but probes pass so their round trip still measures.
    pub fn may_speak(&self, room_id: &str, client_id: &str, probe: bool) -> bool {
        let s = self.state.lock().unwrap();
        s.rooms.get(room_id).is_some_and(|r| r.peers.iter().any(|(c, p)| c == client_id && p.claims.can(token::CAP_SPEAK) && (probe || !r.deafened.contains(&p.user_id))))
    }

    pub fn video_max_bps(&self, room_id: &str, client_id: &str) -> i64 {
        self.state.lock().unwrap().rooms.get(room_id).and_then(|r| r.peers.iter().find(|(c, _)| c == client_id)).map_or(0, |(_, p)| p.claims.video_max_kbps().saturating_mul(1000))
    }

    pub fn may_share(&self, room_id: &str, client_id: &str, capability: &str) -> bool {
        self.state.lock().unwrap().rooms.get(room_id).and_then(|r| r.peers.iter().find(|(c, _)| c == client_id)).is_some_and(|(_, p)| p.claims.may_share(capability))
    }


    pub fn still_here(&self, room_id: &str) -> bool {
        let mut s = self.state.lock().unwrap();
        let is_call = s.rooms.get(room_id).is_some_and(|r| is_call_room(room_id, &r.server_id));
        if is_call {
            s.alone_since.insert(room_id.into(), Instant::now());
        }
        is_call
    }

    pub fn end_abandoned_calls(&self, timeout: Duration) {
        if timeout.is_zero() {
            return;
        }
        let now = Instant::now();
        let mut victims = Vec::new();
        {
            let mut s = self.state.lock().unwrap();
            let mut seen = HashSet::new();
            let calls: Vec<(String, Option<Conn>)> = s.rooms.iter().filter(|(id, r)| r.peers.len() == 1 && is_call_room(id, &r.server_id)).map(|(id, r)| (id.clone(), r.peers.first().map(|(_, p)| p.conn.clone()))).collect();
            for (id, conn) in calls {
                seen.insert(id.clone());
                match s.alone_since.get(&id) {
                    None => {
                        s.alone_since.insert(id, now);
                    }
                    Some(since) if now.duration_since(*since) > timeout => victims.extend(conn),
                    Some(_) => {}
                }
            }
            s.alone_since.retain(|id, _| seen.contains(id));
        }
        for c in victims {
            c.close();
        }
    }

    pub fn cleanup_empty(&self, idle: Duration) {
        let mut s = self.state.lock().unwrap();
        let gone: Vec<(String, String)> = s.rooms.iter().filter(|(_, r)| r.peers.is_empty() && r.last_activity.elapsed() > idle).map(|(id, r)| (id.clone(), r.server_id.clone())).collect();
        for (id, server) in gone {
            s.rooms.remove(&id);
            if let Some(list) = s.server_rooms.get_mut(&server) {
                list.retain(|r| *r != id);
                if list.is_empty() {
                    s.server_rooms.remove(&server);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_server_that_admits_gets_new_peers_held_until_it_does() {
        use std::sync::{Arc, Mutex};
        let m = super::Manager::new(false, None);
        let got = Arc::new(Mutex::new(vec![]));
        let g = got.clone();
        let _ = m.on_withheld.set(Box::new(move |_, w: crate::hub::Withheld| g.lock().unwrap().push(w.pending)));
        m.register_server("s", "secret", "s_r").unwrap();
        m.register_server("old", "secret", "old_r").unwrap();
        m.set_admitting("s", true);
        m.add_peer("s_r", "ca", "ua", crate::conn::Conn::detached("ca"), Default::default()).unwrap();
        m.add_peer("old_r", "co", "uo", crate::conn::Conn::detached("co"), Default::default()).unwrap();
        assert_eq!(got.lock().unwrap().clone(), [["ca".to_string()].into(), Default::default()]);
        assert_eq!(m.sync_rooms("s")["rooms"][0]["held_user_ids"], serde_json::json!(["ua"]));
        m.admit("s_r", "ua");
        assert!(got.lock().unwrap().last().unwrap().is_empty());
        assert!(m.sync_rooms("s")["rooms"][0].get("held_user_ids").is_none());
        m.add_peer("s_r", "cb", "ub", crate::conn::Conn::detached("cb"), Default::default()).unwrap();
        m.remove_peer("s_r", "cb");
        assert!(m.sync_rooms("s")["rooms"][0].get("held_user_ids").is_none(), "a peer who left is still held");
    }

    #[test]
    fn withheld_follows_deafen_and_hidden_peers() {
        use std::sync::{Arc, Mutex};
        let m = super::Manager::new(false, None);
        let got = Arc::new(Mutex::new(vec![]));
        let g = got.clone();
        let _ = m.on_withheld.set(Box::new(move |room, w| g.lock().unwrap().push((room.to_string(), w))));
        m.register_server("s", "secret", "s_r").unwrap();
        for (client, user) in [("ca", "ua"), ("cb", "ub")] {
            m.add_peer("s_r", client, user, crate::conn::Conn::detached(client), Default::default()).unwrap();
        }
        m.set_deafened("s_r", "ua", true);
        m.set_hidden("s_r", "ub", vec!["ua".into(), "gone".into()]);
        let last = || got.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last(), ("s_r".into(), crate::hub::Withheld { deaf: ["ca".into()].into(), hidden: [("cb".into(), ["ca".into()].into())].into(), ..Default::default() }));
        m.remove_peer("s_r", "ca");
        assert_eq!(last().1, Default::default(), "a member who left is still withheld from");
    }


    #[test]
    fn sync_leaves_out_peers_with_no_user_id() {
        let m = super::Manager::new(false, None);
        m.register_server("s", "secret", "s_r").unwrap();
        m.register_server("s", "secret", "s_q").unwrap();
        for (room, client, user) in [("s_r", "ca", "ua"), ("s_r", "cb", ""), ("s_q", "cc", "")] {
            m.add_peer(room, client, user, crate::conn::Conn::detached(client), Default::default()).unwrap();
        }
        assert_eq!(m.sync_rooms("s"), serde_json::json!({ "rooms": [{ "room_id": "s_r", "user_ids": ["ua"] }] }));
    }

    #[test]
    fn a_user_holds_one_seat_per_server_and_a_new_join_moves_it() {
        let m = super::Manager::new(false, None);
        for room in ["s_a", "s_b"] {
            m.register_server("s", "secret", room).unwrap();
        }
        m.register_server("t", "secret", "t_a").unwrap();
        let join = |room: &str, client: &str, user: &str| m.add_peer(room, client, user, crate::conn::Conn::detached(client), Default::default());
        join("s_a", "c1", "u").unwrap();
        join("s_a", "c2", "other").unwrap();
        join("t_a", "c3", "u").unwrap();
        join("s_b", "c4", "u").unwrap();
        let seats = |room: &str| m.state.lock().unwrap().rooms[room].peers.iter().map(|(c, _)| c.clone()).collect::<Vec<_>>();
        assert_eq!((seats("s_a"), seats("s_b"), seats("t_a")), (vec!["c2".to_string()], vec!["c4".to_string()], vec!["c3".to_string()]));
        join("s_b", "c5", "u").unwrap();
        assert_eq!(seats("s_b"), vec!["c5".to_string()]);
    }

    #[test]
    fn call_rooms_are_dm_calls() {
        let id = "a".repeat(32);
        assert!(super::is_call_room(&format!("srv_dm_{id}"), "srv") && super::is_call_room(&format!("srv_dm_g{id}"), "srv"));
        assert!(!super::is_call_room("srv_voice", "srv") && !super::is_call_room(&format!("dm_{id}"), "srv") && !super::is_call_room(&format!("srv_dm_{id}"), ""));
    }

    #[test]
    fn joins_are_checked_as_go_checks_them() {
        let m = super::Manager::new(true, None);
        assert_eq!(m.register_server("s", "", "s_r"), Err("server s registered with an empty secret".into()));
        m.register_server("s", "secret", "s_r").unwrap();
        assert!(m.register_server("s", "other", "s_r").unwrap_err().contains("different secret"));
        assert_eq!(m.validate_join("s_r", "s", "secret", "", "u", 0), Err("a client token is required".into()));
        let t = crate::token::sign_v2("secret", "u", "s_r", "n", 10_000, &["speak"]);
        assert!(m.validate_join("s_r", "s", "", &t, "u", 0).unwrap().can("speak"));
        assert_eq!(m.validate_join("s_r", "x", "", &t, "u", 0), Err("server x not registered".into()));
        let open = super::Manager::new(false, None);
        open.register_server("s", "secret", "s_r").unwrap();
        assert!(open.validate_join("s_r2", "s", "secret", "", "u", 0).is_ok());
    }

    #[test]
    fn a_server_reaches_only_rooms_named_for_it() {
        let m = super::Manager::new(false, None);
        m.register_server("a", "secret-a", "a_voice").unwrap();
        for room in ["b_voice", "a_", "a", "voice", ""] {
            assert!(m.register_server("a", "secret-a", room).unwrap_err().contains("not named for server a"), "{room}");
        }
        assert!(m.validate_join("b_voice", "a", "secret-a", "", "u", 0).unwrap_err().contains("not named"));
        m.register_server("b", "secret-b", "b_voice").unwrap();
        assert!(m.server_owns_room("b", "secret-b", "b_voice") && !m.server_owns_room("a", "secret-a", "b_voice"));
        assert!(!m.server_owns_room("b", "secret-a", "b_voice") && !m.server_owns_room("b", "", "b_voice"));
        assert!(m.credentials_ok("a", "secret-a") && !m.credentials_ok("a", "secret-b") && !m.credentials_ok("a", ""));
    }
}
