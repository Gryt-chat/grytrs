//! `electron/lanDiscovery.ts`'s raw mDNS half, the one Gryt runs on Windows
//! and Linux, and what `Discovery` says. Servers announce `_gryt._tcp`.

use std::collections::HashMap;

pub const MDNS_ADDR: [u8; 4] = [224, 0, 0, 251];
pub const MDNS_PORT: u16 = 5353;
pub const QUERY_INTERVAL_MS: u64 = 15_000;
/// How long the pane looks before saying it found nothing.
pub const EMPTY_AFTER_MS: i64 = 4000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanServer {
    /// The mDNS instance name, which is unique by mDNS's own rules.
    pub name: String,
    pub host: String,
    pub port: u16,
    pub version: Option<String>,
    /// The TXT record's `server_id`. Not an identity: it's
    /// `SERVER_INSTANCE_ID || "default"`.
    pub server_id: Option<String>,
}

/// `lanServerAddr`: the port left off for 443.
pub fn addr(s: &LanServer) -> String {
    if s.port == 443 { s.host.clone() } else { format!("{}:{}", s.host, s.port) }
}

/// `lanServerKey`.
pub fn key(s: &LanServer) -> String {
    format!("{}:{}", s.host, s.port)
}

/// `buildPtrQuery`. The top bit of the class asks for a unicast reply.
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

/// `readName`: labels, following compression pointers, with the same 128-step
/// safety. Returns the name and where reading continues.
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

/// What one response changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Discovered(LanServer),
    Removed { host: String, port: u16 },
}

/// Everything found so far, by `host:port` and by instance name.
#[derive(Debug, Default)]
pub struct Found {
    pub by_key: HashMap<String, LanServer>,
    by_name: HashMap<String, String>,
}

impl Found {
    pub fn servers(&self) -> Vec<LanServer> {
        let mut list: Vec<LanServer> = self.by_key.values().cloned().collect();
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(key(a).cmp(&key(b))));
        list
    }
}

/// `handleMdnsResponse`. One instance seen on loopback and on the LAN keeps
/// the LAN address.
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
                txt.insert(k, kv);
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
        let t = txt.get(&lower);
        let instance = strip_service(&ptr);
        let k = format!("{ip}:{port}");
        let name_key = instance.to_lowercase();
        if let Some(existing_key) = found.by_name.get(&name_key).cloned() {
            if let Some(existing) = found.by_key.get(&existing_key).cloned() {
                let prefer_new = existing.host.starts_with("127.") && !ip.starts_with("127.");
                if !prefer_new {
                    continue;
                }
                found.by_key.remove(&existing_key);
                found.by_name.remove(&name_key);
                changes.push(Change::Removed { host: existing.host, port: existing.port });
            }
        }
        if !found.by_key.contains_key(&k) {
            let server = LanServer {
                name: instance,
                host: ip,
                port,
                version: t.and_then(|t| t.get("version").cloned()),
                server_id: t.and_then(|t| t.get("server_id").cloned()),
            };
            found.by_key.insert(k.clone(), server.clone());
            found.by_name.insert(name_key, k);
            changes.push(Change::Discovered(server));
        }
    }
    changes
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

/* ── Discovery ──────────────────────────────────────────────────────── */

pub const TITLE: &str = "Servers on your network";
pub const INTRO: &str = "Gryt servers announce themselves on the local network. Anything running on the same Wi-Fi or LAN turns up here on its own \u{2014} no invite needed for the ones that are open to it.";
pub const SEARCHING: &str = "Searching\u{2026}";
pub const STILL_LOOKING: &str = "Still looking \u{2014} one will appear here as soon as it starts. If you have an invite link, add it directly instead.";
pub const ADD_SERVER: &str = "Add a server";
pub const LOOK_AGAIN: &str = "Look again";
pub const JOIN: &str = "Join";
pub const JOINING: &str = "Joining";
pub const USE_INVITE: &str = "Use an invite";

/// The empty state's first line, counting what's left after the joined ones.
pub fn nothing_new(hidden: usize) -> String {
    if hidden > 0 {
        format!("Nothing new on your network. {hidden} {} already in your sidebar.", if hidden == 1 { "server is" } else { "servers are" })
    } else {
        "No servers found on your network.".into()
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

    /// A reply like bonjour-service's: PTR, SRV, TXT and A, with the instance
    /// name compressed after its first appearance.
    fn reply(instance: &str, ip: [u8; 4], port: u16) -> Vec<u8> {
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
        name(&mut srv, &["host", "local"]);
        rr(&mut b, at, SRV, &srv);
        rr(&mut b, at, TXT, b"\x11server_id=default\x0eversion=1.12.7");
        rr(&mut b, |b| name(b, &["host", "local"]), A, &ip);
        b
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
    fn the_lan_address_beats_loopback() {
        let mut found = Found::default();
        handle_response(&reply("Box", [127, 0, 0, 1], 5000), None, &mut found);
        let changes = handle_response(&reply("Box", [10, 0, 0, 2], 5000), None, &mut found);
        assert_eq!(changes.len(), 2);
        assert!(matches!(&changes[0], Change::Removed { host, .. } if host == "127.0.0.1"));
        assert_eq!(found.servers()[0].host, "10.0.0.2");
    }

    #[test]
    fn queries_and_strangers_are_ignored() {
        let mut found = Found::default();
        assert!(handle_response(&ptr_query(false), None, &mut found).is_empty());
        assert_eq!(nothing_new(1), "Nothing new on your network. 1 server is already in your sidebar.");
        assert_eq!(addr(&LanServer { name: String::new(), host: "a".into(), port: 443, version: None, server_id: None }), "a");
    }
}
