use crate::lang::{Msg, msg, tr};
use crate::trn;
use std::collections::HashMap;

pub const MDNS_ADDR: [u8; 4] = [224, 0, 0, 251];
pub const MDNS_ADDR_V6: [u16; 8] = [0xff02, 0, 0, 0, 0, 0, 0, 0xfb];
pub const MDNS_PORT: u16 = 5353;
pub const QUERY_INTERVAL_MS: u64 = 15_000;
pub const EMPTY_AFTER_MS: i64 = 4000;
pub const FORGET_AFTER: std::time::Duration = std::time::Duration::from_millis(2 * QUERY_INTERVAL_MS);

pub const CARD_MIN: f32 = 280.0;
pub const CARD_GAP: f32 = 12.0;

// `repeat(auto-fill, minmax(280px, 1fr))`: every card is one column wide, so a short last row keeps its width.
pub fn card_width(row: f32) -> f32 {
    let columns = ((row + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor().max(1.0);
    ((row - CARD_GAP * (columns - 1.0)) / columns).max(CARD_MIN.min(row))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanServer {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub version: Option<String>,
    pub server_id: Option<String>,
}

pub fn addr(s: &LanServer) -> String {
    if s.port == 443 { s.host.clone() } else { format!("{}:{}", s.host, s.port) }
}

pub fn key(s: &LanServer) -> String {
    format!("{}:{}", s.host, s.port)
}

pub fn ptr_query(unicast_reply: bool) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for l in ["_gryt", "_tcp", "local"] {
        b.push(l.len() as u8);
        b.extend_from_slice(l.as_bytes());
    }
    b.push(0);
    b.extend_from_slice(&[0, 12]);
    b.extend_from_slice(&if unicast_reply { [0x80, 0x01] } else { [0x00, 0x01] });
    b
}

fn u16_at(p: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]))
}

pub fn read_name(p: &[u8], start: usize) -> (String, usize) {
    let mut parts = Vec::new();
    let mut off = start;
    let mut jumped = false;
    let mut ret = 0;
    let mut safety = 0;
    while off < p.len() && safety < 128 {
        safety += 1;
        let len = p[off] as usize;
        if len == 0 {
            off += 1;
            break;
        }
        if len & 0xc0 == 0xc0 {
            let Some(ptr) = u16_at(p, off) else { break };
            if !jumped {
                ret = off + 2;
            }
            off = (ptr & 0x3fff) as usize;
            jumped = true;
            continue;
        }
        off += 1;
        if off + len > p.len() {
            break;
        }
        parts.push(String::from_utf8_lossy(&p[off..off + len]).into_owned());
        off += len;
    }
    (parts.join("."), if jumped { ret } else { off })
}

struct Record {
    name: String,
    kind: u16,
    rdata: std::ops::Range<usize>,
}

fn records(p: &[u8]) -> Vec<Record> {
    let (Some(qd), Some(an), Some(ns), Some(ar)) = (u16_at(p, 4), u16_at(p, 6), u16_at(p, 8), u16_at(p, 10)) else {
        return Vec::new();
    };
    let mut off = 12;
    for _ in 0..qd {
        if off >= p.len() {
            break;
        }
        off = read_name(p, off).1 + 4;
    }
    let mut out = Vec::new();
    for _ in 0..(an as usize + ns as usize + ar as usize) {
        if off >= p.len() {
            break;
        }
        let (name, next) = read_name(p, off);
        off = next;
        if off + 10 > p.len() {
            break;
        }
        let kind = u16_at(p, off).unwrap_or(0);
        let len = u16_at(p, off + 8).unwrap_or(0) as usize;
        off += 10;
        let end = (off + len).min(p.len());
        out.push(Record { name, kind, rdata: off..end });
        off += len;
    }
    out
}

const PTR: u16 = 12;
const SRV: u16 = 33;
const TXT: u16 = 16;
const A: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Discovered(LanServer),
    Removed { host: String, port: u16 },
}

#[derive(Debug, Default)]
pub struct Found {
    pub by_key: HashMap<String, LanServer>,
    by_name: HashMap<String, String>,
    heard: HashMap<String, std::time::Instant>,
}

impl Found {
    pub fn servers(&self) -> Vec<LanServer> {
        let mut list: Vec<LanServer> = self.by_key.values().cloned().collect();
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(key(a).cmp(&key(b))));
        list
    }
}

// mDNS over IPv6 has to name the interface it asks on: each one with a link-local address, loopback aside.
pub fn ipv6_interfaces(found: &[(u32, std::net::Ipv6Addr, bool)]) -> Vec<u32> {
    let mut out = Vec::new();
    for &(index, ip, loopback) in found {
        if !loopback && index != 0 && ip.segments()[0] & 0xffc0 == 0xfe80 && !out.contains(&index) {
            out.push(index);
        }
    }
    out
}

#[cfg(unix)]
pub fn link_local_interfaces() -> Vec<u32> {
    let mut found: Vec<(u32, std::net::Ipv6Addr, bool)> = Vec::new();
    let mut list = std::ptr::null_mut();
    // SAFETY: the list is read only until freeifaddrs; sa_family says which sockaddr it is.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return Vec::new();
        }
        let mut cur = list;
        while !cur.is_null() {
            let i = &*cur;
            cur = i.ifa_next;
            if i.ifa_addr.is_null() || (*i.ifa_addr).sa_family as i32 != libc::AF_INET6 {
                continue;
            }
            let ip = std::net::Ipv6Addr::from((*(i.ifa_addr as *const libc::sockaddr_in6)).sin6_addr.s6_addr);
            found.push((libc::if_nametoindex(i.ifa_name), ip, i.ifa_flags & libc::IFF_LOOPBACK as libc::c_uint != 0));
        }
        libc::freeifaddrs(list);
    }
    ipv6_interfaces(&found)
}

pub fn handle_response(p: &[u8], sender_ip: Option<&str>, found: &mut Found) -> Vec<Change> {
    let mut changes = Vec::new();
    if p.len() < 12 || u16_at(p, 2).unwrap_or(0) & 0x8000 == 0 {
        return changes;
    }
    let recs = records(p);
    let ptrs: Vec<String> = recs
        .iter()
        .filter(|r| r.kind == PTR && r.name.eq_ignore_ascii_case("_gryt._tcp.local"))
        .map(|r| read_name(p, r.rdata.start).0)
        .filter(|n| !n.is_empty())
        .collect();
    if ptrs.is_empty() {
        return changes;
    }
    let mut srv: HashMap<String, (String, u16)> = HashMap::new();
    let mut txt: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut a: HashMap<String, String> = HashMap::new();
    for r in &recs {
        let k = r.name.to_lowercase();
        let data = &p[r.rdata.clone()];
        match r.kind {
            SRV if data.len() >= 6 => {
                let port = u16::from_be_bytes([data[4], data[5]]);
                srv.insert(k, (read_name(p, r.rdata.start + 6).0, port));
            }
            TXT => {
                txt.insert(k, txt_pairs(data));
            }
            A if data.len() == 4 => {
                a.insert(k, format!("{}.{}.{}.{}", data[0], data[1], data[2], data[3]));
            }
            _ => {}
        }
    }
    for ptr in ptrs {
        let lower = ptr.to_lowercase();
        let Some((target, port)) = srv.get(&lower).cloned() else { continue };
        let ip = a.get(&target.to_lowercase()).cloned().or_else(|| sender_ip.map(str::to_string)).unwrap_or(target);
        if !trusted_host(&ip, sender_ip.is_some_and(crate::invites::reaches_loopback)) {
            continue;
        }
        let t = txt.get(&lower);
        let server = LanServer {
            name: strip_service(&ptr),
            host: ip,
            port,
            version: t.and_then(|t| t.get("version").cloned()),
            server_id: t.and_then(|t| t.get("server_id").cloned()),
        };
        let k = key(&server);
        changes.extend(add(found, server));
        if found.by_key.contains_key(&k) {
            found.heard.insert(k, std::time::Instant::now());
        }
    }
    changes
}

pub fn expire(found: &mut Found, now: std::time::Instant) -> Vec<Change> {
    let old: Vec<String> = found.heard.iter().filter(|(_, at)| now.saturating_duration_since(**at) >= FORGET_AFTER).map(|(k, _)| k.clone()).collect();
    let mut changes = Vec::new();
    for k in old {
        found.heard.remove(&k);
        if let Some(s) = found.by_key.remove(&k) {
            found.by_name.remove(&s.name.to_lowercase());
            changes.push(Change::Removed { host: s.host, port: s.port });
        }
    }
    changes
}

pub fn trusted_host(host: &str, from_this_machine: bool) -> bool {
    from_this_machine || !crate::invites::reaches_loopback(host)
}

pub fn txt_pairs(data: &[u8]) -> HashMap<String, String> {
    let mut kv = HashMap::new();
    let mut i = 0;
    while i < data.len() {
        let len = data[i] as usize;
        i += 1;
        if len == 0 || i + len > data.len() {
            break;
        }
        let pair = String::from_utf8_lossy(&data[i..i + len]).into_owned();
        i += len;
        if let Some(eq) = pair.find('=').filter(|&e| e > 0) {
            kv.insert(pair[..eq].to_string(), pair[eq + 1..].to_string());
        }
    }
    kv
}

pub const MAX_FOUND: usize = 64;

// Merged on the instance name; anyone on the network can answer, so only this machine may take a name over.
pub fn add(found: &mut Found, server: LanServer) -> Vec<Change> {
    let mut changes = Vec::new();
    let k = key(&server);
    let name_key = server.name.to_lowercase();
    if let Some(existing_key) = found.by_name.get(&name_key).cloned() {
        if let Some(existing) = found.by_key.get(&existing_key).cloned() {
            if crate::invites::reaches_loopback(&existing.host) || !crate::invites::reaches_loopback(&server.host) {
                return changes;
            }
            found.by_key.remove(&existing_key);
            found.by_name.remove(&name_key);
            changes.push(Change::Removed { host: existing.host, port: existing.port });
        }
    }
    if !found.by_key.contains_key(&k) && found.by_key.len() < MAX_FOUND {
        found.by_key.insert(k.clone(), server.clone());
        found.by_name.insert(name_key, k);
        changes.push(Change::Discovered(server));
    }
    changes
}

pub fn remove_named(found: &mut Found, name: &str) -> Vec<Change> {
    let Some(k) = found.by_name.remove(&name.to_lowercase()) else { return Vec::new() };
    found.by_key.remove(&k).map(|s| Change::Removed { host: s.host, port: s.port }).into_iter().collect()
}

fn strip_service(ptr: &str) -> String {
    let lower = ptr.to_lowercase();
    for suffix in ["._gryt._tcp.local.", "._gryt._tcp.local"] {
        if lower.ends_with(suffix) {
            return ptr[..ptr.len() - suffix.len()].to_string();
        }
    }
    ptr.to_string()
}

pub const TITLE: Msg = msg("Servers on your network");
pub const INTRO: Msg = msg("Gryt servers announce themselves on the local network. Anything running on the same Wi-Fi or LAN turns up here on its own \u{2014} no invite needed for the ones that are open to it.");
pub const SEARCHING: Msg = msg("Searching\u{2026}");
pub const STILL_LOOKING: Msg = msg("Still looking \u{2014} one will appear here as soon as it starts. If you have an invite link, add it directly instead.");
pub const ADD_SERVER: Msg = msg("Add a server");
pub const LOOK_AGAIN: Msg = msg("Look again");
pub const JOIN: Msg = msg("Join");
pub const JOINING: Msg = msg("Joining");
pub const USE_INVITE: Msg = msg("Use an invite");

pub fn nothing_new(hidden: usize) -> String {
    if hidden > 0 {
        trn!(hidden, "Nothing new on your network. {count} server is already in your sidebar.", "Nothing new on your network. {count} servers are already in your sidebar.")
    } else {
        tr("No servers found on your network.").into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(b: &mut Vec<u8>, labels: &[&str]) {
        for l in labels {
            b.push(l.len() as u8);
            b.extend_from_slice(l.as_bytes());
        }
        b.push(0);
    }

    fn rr(b: &mut Vec<u8>, owner: impl Fn(&mut Vec<u8>), kind: u16, data: &[u8]) {
        owner(b);
        b.extend_from_slice(&kind.to_be_bytes());
        b.extend_from_slice(&[0x80, 0x01, 0, 0, 0x11, 0x94]);
        b.extend_from_slice(&(data.len() as u16).to_be_bytes());
        b.extend_from_slice(data);
    }

    fn reply(instance: &str, ip: [u8; 4], port: u16) -> Vec<u8> {
        reply_to(instance, &["host", "local"], ip, port)
    }

    fn reply_to(instance: &str, target: &[&str], ip: [u8; 4], port: u16) -> Vec<u8> {
        let mut b = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
        let service_at = b.len();
        let mut ptr_data = Vec::new();
        ptr_data.push(instance.len() as u8);
        ptr_data.extend_from_slice(instance.as_bytes());
        ptr_data.extend_from_slice(&[0xc0, service_at as u8]);
        rr(&mut b, |b| name(b, &["_gryt", "_tcp", "local"]), PTR, &ptr_data);
        let instance_at = b.len() - ptr_data.len();
        let at = |b: &mut Vec<u8>| b.extend_from_slice(&[0xc0, instance_at as u8]);
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&port.to_be_bytes());
        name(&mut srv, target);
        rr(&mut b, at, SRV, &srv);
        rr(&mut b, at, TXT, b"\x11server_id=default\x0eversion=1.12.7");
        rr(&mut b, |b| name(b, target), A, &ip);
        b
    }

    #[test]
    fn a_resolved_server_is_added_once_and_removed_by_name() {
        let s = LanServer { name: "Bokhylla".into(), host: "box.local".into(), port: 5098, version: None, server_id: None };
        let mut found = Found::default();
        assert_eq!(add(&mut found, s.clone()), [Change::Discovered(s.clone())]);
        assert!(add(&mut found, s.clone()).is_empty());
        assert_eq!(remove_named(&mut found, "bokhylla"), [Change::Removed { host: "box.local".into(), port: 5098 }]);
        assert!(found.servers().is_empty() && remove_named(&mut found, "Bokhylla").is_empty());
        assert_eq!(txt_pairs(b"\x0eversion=1.12.7\x0cserver_id=ab"), HashMap::from([("version".into(), "1.12.7".into()), ("server_id".into(), "ab".into())]));
    }

    #[test]
    fn ipv6_asks_on_each_link_local_interface_once() {
        let ip = |s: &str| s.parse::<std::net::Ipv6Addr>().unwrap();
        let found = [(1, ip("::1"), true), (1, ip("fe80::1"), true), (4, ip("fe80::1c2:3"), false), (4, ip("fe80:4::9"), false), (5, ip("2001:db8::5"), false), (6, ip("fe80::6"), false), (0, ip("fe80::7"), false)];
        assert_eq!(ipv6_interfaces(&found), [4, 6]);
    }

    #[test]
    fn the_query_asks_for_gryt_pointers() {
        let q = ptr_query(true);
        assert_eq!(read_name(&q, 12).0, "_gryt._tcp.local");
        assert_eq!(&q[q.len() - 4..], &[0, 12, 0x80, 0x01]);
    }

    #[test]
    fn a_reply_becomes_a_server() {
        let mut found = Found::default();
        let changes = handle_response(&reply("Bokhylla", [192, 168, 1, 5], 5098), Some("192.168.1.5"), &mut found);
        assert_eq!(
            changes,
            [Change::Discovered(LanServer {
                name: "Bokhylla".into(),
                host: "192.168.1.5".into(),
                port: 5098,
                version: Some("1.12.7".into()),
                server_id: Some("default".into()),
            })]
        );
        assert!(handle_response(&reply("Bokhylla", [192, 168, 1, 5], 5098), None, &mut found).is_empty());
    }

    #[test]
    fn loopback_keeps_its_name_against_the_network() {
        let mut found = Found::default();
        handle_response(&reply("Box", [127, 0, 0, 1], 5000), Some("127.0.0.1"), &mut found);
        assert!(handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found).is_empty());
        assert_eq!(found.servers()[0].host, "127.0.0.1");

        let mut found = Found::default();
        handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found);
        let changes = handle_response(&reply("Box", [127, 0, 0, 1], 5000), Some("127.0.0.1"), &mut found);
        assert!(matches!(&changes[0], Change::Removed { host, .. } if host == "10.0.0.2"));
        assert_eq!(found.servers()[0].host, "127.0.0.1");
    }

    #[test]
    fn only_this_machine_may_answer_with_loopback() {
        let mut found = Found::default();
        handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found);
        assert!(handle_response(&reply("Box", [127, 0, 0, 1], 5000), Some("10.0.0.66"), &mut found).is_empty());
        assert!(handle_response(&reply("Box", [127, 0, 0, 1], 5000), None, &mut found).is_empty());
        assert!(handle_response(&reply("Other", [127, 0, 0, 1], 5001), Some("10.0.0.66"), &mut found).is_empty());
        let mut no_a = reply_to("Box", &["127", "0", "0", "1"], [0; 4], 5000);
        no_a[11] = 2;
        assert!(handle_response(&no_a, None, &mut found).is_empty(), "the IPv6 path has no sender to vouch for it");
        let mut no_a = reply_to("Box", &["localhost"], [0; 4], 5000);
        no_a[11] = 2;
        assert!(handle_response(&no_a, None, &mut found).is_empty());
        assert_eq!(found.servers().len(), 1);
        assert_eq!(found.servers()[0].host, "10.0.0.2");
        assert!(trusted_host("127.0.0.1", true) && trusted_host("box.local", false) && !trusted_host("::1", false));
    }

    #[test]
    fn answers_not_heard_again_are_forgotten() {
        let mut found = Found::default();
        let start = std::time::Instant::now();
        handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found);
        add(&mut found, LanServer { name: "Browsed".into(), host: "b.local".into(), port: 1, version: None, server_id: None });
        assert!(expire(&mut found, start).is_empty());
        let changes = expire(&mut found, start + FORGET_AFTER + std::time::Duration::from_secs(1));
        assert_eq!(changes, [Change::Removed { host: "10.0.0.2".into(), port: 5000 }]);
        assert_eq!(found.servers().len(), 1, "a browsed entry leaves when its browser says so");
        assert!(handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found).len() == 1);
    }

    #[test]
    fn the_list_stops_growing_at_its_cap() {
        let mut found = Found::default();
        for i in 0..MAX_FOUND + 10 {
            add(&mut found, LanServer { name: format!("s{i}"), host: format!("10.0.0.{}", i % 250), port: 5000 + i as u16, version: None, server_id: None });
        }
        assert_eq!(found.servers().len(), MAX_FOUND);
    }

    #[test]
    fn cards_are_one_column_wide() {
        assert_eq!(card_width(280.0), 280.0);
        assert_eq!(card_width(500.0), 500.0);
        assert_eq!(card_width(584.0), 286.0);
        assert_eq!(card_width(100.0), 100.0);
    }

    #[test]
    fn queries_and_strangers_are_ignored() {
        let mut found = Found::default();
        assert!(handle_response(&ptr_query(false), None, &mut found).is_empty());
        assert_eq!(nothing_new(1), "Nothing new on your network. 1 server is already in your sidebar.");
        assert_eq!(addr(&LanServer { name: String::new(), host: "a".into(), port: 443, version: None, server_id: None }), "a");
    }
}
