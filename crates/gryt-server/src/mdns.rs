//! `mdns.ts`: announces `_gryt._tcp` on the LAN and follows `discoverable`. Records, TTLs and the
//! probe/announce timing are what bonjour-service sends; the avahi service file is tried first.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::Connection;
use tokio::net::UdpSocket;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::config::Config;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;
const SERVICE: &str = "_gryt._tcp.local";
const AVAHI_DIR: &str = "/etc/avahi/services";
const PTR: u16 = 12;
const TXT: u16 = 16;
const A: u16 = 1;
const SRV: u16 = 33;
const AAAA: u16 = 28;
const ANY: u16 = 255;

#[derive(Clone)]
struct Params {
    name: String,
    port: u16,
    server_id: String,
    interface: Option<Ipv4Addr>,
}

static PARAMS: OnceLock<Params> = OnceLock::new();

enum Running {
    Avahi(String),
    Own(oneshot::Sender<()>, JoinHandle<()>),
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

#[derive(Clone, PartialEq, Debug)]
struct Rr {
    name: String,
    kind: u16,
    ttl: u32,
    data: Vec<u8>,
}

fn name_bytes(out: &mut Vec<u8>, name: &str) {
    for l in name.split('.').filter(|l| !l.is_empty()) {
        out.push(l.len().min(255) as u8);
        out.extend_from_slice(&l.as_bytes()[..l.len().min(255)]);
    }
    out.push(0);
}

fn rr(name: &str, kind: u16, ttl: u32, data: Vec<u8>) -> Rr {
    Rr { name: name.to_string(), kind, ttl, data }
}

fn ptr_data(target: &str) -> Vec<u8> {
    let mut d = Vec::new();
    name_bytes(&mut d, target);
    d
}

/// `Service.records()`, with the host's addresses passed in.
fn records(p: &Params, host: &str, addrs: &[IpAddr]) -> Vec<Rr> {
    let instance = p.name.replace('.', "-");
    let fqdn = format!("{instance}.{SERVICE}");
    let mut srv = vec![0, 0, 0, 0];
    srv.extend_from_slice(&p.port.to_be_bytes());
    name_bytes(&mut srv, host);
    let txt = format!("server_id={}", p.server_id);
    let mut txt_data = vec![txt.len().min(255) as u8];
    txt_data.extend_from_slice(&txt.as_bytes()[..txt.len().min(255)]);
    let mut out = vec![
        rr(SERVICE, PTR, 28800, ptr_data(&fqdn)),
        rr(&fqdn, SRV, 120, srv),
        rr(&fqdn, TXT, 4500, txt_data),
        rr("_services._dns-sd._udp.local", PTR, 120, ptr_data(SERVICE)),
    ];
    for a in addrs {
        out.push(match a {
            IpAddr::V4(a) => rr(host, A, 120, a.octets().to_vec()),
            IpAddr::V6(a) => rr(host, AAAA, 120, a.octets().to_vec()),
        });
    }
    out
}

fn packet(flags: u16, questions: &[(&str, u16)], answers: &[Rr], extra: &[Rr]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend_from_slice(&flags.to_be_bytes());
    for n in [questions.len(), answers.len(), 0, extra.len()] {
        b.extend_from_slice(&(n as u16).to_be_bytes());
    }
    for (n, kind) in questions {
        name_bytes(&mut b, n);
        b.extend_from_slice(&kind.to_be_bytes());
        b.extend_from_slice(&[0, 1]);
    }
    for r in answers.iter().chain(extra) {
        name_bytes(&mut b, &r.name);
        b.extend_from_slice(&r.kind.to_be_bytes());
        b.extend_from_slice(&[0, 1]);
        b.extend_from_slice(&r.ttl.to_be_bytes());
        b.extend_from_slice(&(r.data.len() as u16).to_be_bytes());
        b.extend_from_slice(&r.data);
    }
    b
}

/// `recordsFor`: a name with no dot matches the record's first label only.
fn records_for<'a>(all: &'a [Rr], name: &str, kind: u16) -> Vec<&'a Rr> {
    let mut out: Vec<&Rr> = Vec::new();
    for r in all.iter().filter(|r| (kind == ANY || r.kind == kind) && {
        let own = if name.contains('.') { r.name.as_str() } else { r.name.split('.').next().unwrap_or("") };
        own.eq_ignore_ascii_case(name)
    }) {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

fn target_of(r: &Rr) -> String {
    gryt_core::lan_discovery::read_name(&r.data, if r.kind == SRV { 6 } else { 0 }).0
}

/// `respondToQuery`: one response per question, with the SRV, TXT and addresses a PTR points at.
fn answer(all: &[Rr], query: &[u8]) -> Vec<Vec<u8>> {
    let u = |at: usize| query.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if query.len() < 12 || u(2).unwrap_or(0) & 0x8000 != 0 {
        return Vec::new();
    }
    let mut off = 12;
    let mut out = Vec::new();
    for _ in 0..u(4).unwrap_or(0) {
        let (name, next) = gryt_core::lan_discovery::read_name(query, off);
        let Some(kind) = u(next) else { break };
        off = next + 4;
        let answers = records_for(all, &name, kind);
        if answers.is_empty() {
            continue;
        }
        let mut extra: Vec<&Rr> = Vec::new();
        if kind != ANY {
            for a in answers.iter().filter(|a| a.kind == PTR) {
                let inst = target_of(a);
                extra.extend(records_for(all, &inst, SRV));
                extra.extend(records_for(all, &inst, TXT));
            }
            let mut hosts: Vec<String> = Vec::new();
            for s in extra.iter().filter(|r| r.kind == SRV) {
                let h = target_of(s);
                if !hosts.contains(&h) {
                    hosts.push(h);
                }
            }
            for h in hosts {
                extra.extend(records_for(all, &h, A));
                extra.extend(records_for(all, &h, AAAA));
            }
        }
        let own: Vec<Rr> = answers.into_iter().cloned().collect();
        let extra: Vec<Rr> = extra.into_iter().cloned().collect();
        out.push(packet(0x8400, &[], &own, &extra));
    }
    out
}

/// Whether a response carries a record owned by `fqdn`, which is what makes the probe give up.
fn names_owner(p: &[u8], fqdn: &str) -> bool {
    let u = |at: usize| p.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if p.len() < 12 || u(2).unwrap_or(0) & 0x8000 == 0 {
        return false;
    }
    let mut off = 12;
    for _ in 0..u(4).unwrap_or(0) {
        off = gryt_core::lan_discovery::read_name(p, off).1 + 4;
    }
    for _ in 0..u(6).unwrap_or(0) as usize + u(8).unwrap_or(0) as usize + u(10).unwrap_or(0) as usize {
        let (name, next) = gryt_core::lan_discovery::read_name(p, off);
        if name.eq_ignore_ascii_case(fqdn) {
            return true;
        }
        let Some(len) = u(next + 8) else { return false };
        off = next + 10 + len as usize;
    }
    false
}

/// The first IPv4 of each interface, and the addresses worth announcing: not loopback, and on an
/// interface with a hardware address (as Node's `networkInterfaces()` does).
struct Ifaces {
    first_v4: Vec<(String, Ipv4Addr, bool)>,
    addrs: Vec<IpAddr>,
}

#[cfg(unix)]
fn ifaces() -> Ifaces {
    let mut out = Ifaces { first_v4: Vec::new(), addrs: Vec::new() };
    let mut list = std::ptr::null_mut();
    let mut all: Vec<(String, IpAddr)> = Vec::new();
    let mut macs: Vec<String> = Vec::new();
    // SAFETY: the list is read only until freeifaddrs; sa_family says which sockaddr it is.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut cur = list;
        while !cur.is_null() {
            let i = &*cur;
            cur = i.ifa_next;
            if i.ifa_addr.is_null() {
                continue;
            }
            let up = (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_uint;
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned();
            let internal = i.ifa_flags & libc::IFF_LOOPBACK as libc::c_uint != 0;
            if i.ifa_flags & up != up {
                continue;
            }
            if let Some(m) = mac(i.ifa_addr) {
                if m {
                    macs.push(name.clone());
                }
                continue;
            }
            let ip = match (*i.ifa_addr).sa_family as i32 {
                libc::AF_INET => IpAddr::V4(Ipv4Addr::from((*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr.to_ne_bytes())),
                libc::AF_INET6 => IpAddr::V6(Ipv6Addr::from((*(i.ifa_addr as *const libc::sockaddr_in6)).sin6_addr.s6_addr)),
                _ => continue,
            };
            if let IpAddr::V4(v4) = ip {
                if !out.first_v4.iter().any(|(n, ..)| *n == name) {
                    out.first_v4.push((name.clone(), v4, internal));
                }
            }
            if !internal {
                all.push((name, ip));
            }
        }
        libc::freeifaddrs(list);
    }
    out.addrs = all.into_iter().filter(|(n, _)| macs.contains(n)).map(|(_, ip)| ip).collect();
    out
}

/// Whether a link-layer entry has a non-zero address; None for any other kind of entry.
#[cfg(unix)]
unsafe fn mac(a: *const libc::sockaddr) -> Option<bool> {
    unsafe {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        if (*a).sa_family as i32 == libc::AF_LINK {
            let dl = a as *const libc::sockaddr_dl;
            let at = (*dl).sdl_data.as_ptr().add((*dl).sdl_nlen as usize) as *const u8;
            return Some((*dl).sdl_alen >= 6 && std::slice::from_raw_parts(at, 6).iter().any(|b| *b != 0));
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if (*a).sa_family as i32 == libc::AF_PACKET {
            return Some((&(*(a as *const libc::sockaddr_ll)).sll_addr)[..6].iter().any(|b| *b != 0));
        }
        let _ = a;
        None
    }
}

// shortcut: Windows announces the default-route IPv4 only, no per-interface list or IPv6.
#[cfg(not(unix))]
fn ifaces() -> Ifaces {
    let mut out = Ifaces { first_v4: Vec::new(), addrs: Vec::new() };
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect((GROUP, PORT)).map(|_| s)) {
        if let Ok(SocketAddr::V4(a)) = s.local_addr() {
            out.first_v4.push(("default".into(), *a.ip(), false));
            out.addrs.push(IpAddr::V4(*a.ip()));
        }
    }
    out
}

fn hostname() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0 as libc::c_char; 256];
        // SAFETY: the buffer is 256 bytes and gethostname terminates what it writes.
        if unsafe { libc::gethostname(buf.as_mut_ptr(), buf.len()) } == 0 {
            return unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
        }
    }
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into())
}

fn socket() -> std::io::Result<UdpSocket> {
    let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
    s.set_reuse_address(true)?;
    #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos", target_os = "cygwin"))))]
    s.set_reuse_port(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    s.set_multicast_ttl_v4(255)?;
    s.set_multicast_loop_v4(true)?;
    s.set_nonblocking(true)?;
    UdpSocket::from_std(s.into())
}

/// `update()` in multicast-dns: join on every interface, and send out of the default one.
fn join(s: &UdpSocket, p: &Params, joined: &mut Vec<Ipv4Addr>) {
    let ifs = ifaces();
    let all: Vec<Ipv4Addr> = match p.interface {
        Some(i) => vec![i],
        None => ifs.first_v4.iter().map(|(_, a, _)| *a).collect(),
    };
    let mut changed = false;
    for a in all {
        if !joined.contains(&a) && s.join_multicast_v4(GROUP, a).is_ok() {
            joined.push(a);
            changed = true;
        }
    }
    if changed {
        let out = p.interface.unwrap_or_else(|| match ifs.first_v4.iter().find(|(_, _, internal)| !internal) {
            Some((n, a, _)) if cfg!(target_os = "macos") && n == "en0" => *a,
            Some(_) => Ipv4Addr::UNSPECIFIED,
            None => Ipv4Addr::LOCALHOST,
        });
        let _ = socket2::SockRef::from(s).set_multicast_if_v4(&out);
    }
}

async fn run(p: Params, mut stop: oneshot::Receiver<()>) {
    let s = match socket() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("mDNS: LAN discovery may not work on this network {e}");
            return;
        }
    };
    let mut joined = Vec::new();
    join(&s, &p, &mut joined);
    let dest = SocketAddr::from((GROUP, PORT));
    let host = hostname();
    let all = records(&p, &host, &ifaces().addrs);
    let fqdn = format!("{}.{SERVICE}", p.name.replace('.', "-"));

    // Probe: three ANY queries 250 ms apart, and a response naming us means the name is taken.
    let query = packet(0, &[(&fqdn, ANY)], &[], &[]);
    let mut buf = vec![0u8; 9000];
    let mut tries = 0;
    let mut next = tokio::time::Instant::now() + Duration::from_millis(rand_below(250));
    let mut sent = false;
    loop {
        tokio::select! {
            _ = &mut stop => return,
            _ = tokio::time::sleep_until(next) => {
                if sent && tries >= 3 { break; }
                let _ = s.send_to(&query, dest).await;
                sent = true;
                tries += 1;
                next = tokio::time::Instant::now() + Duration::from_millis(250);
            }
            Ok((n, _)) = s.recv_from(&mut buf) => {
                if sent && names_owner(&buf[..n], &fqdn) {
                    eprintln!("mDNS: service name is already in use on the network");
                    let _ = (&mut stop).await;
                    return;
                }
            }
        }
    }

    let announcement = packet(0x8400, &[], &all, &[]);
    let _ = s.send_to(&announcement, dest).await;
    let mut delay = 3000u64;
    let mut at = Some(tokio::time::Instant::now() + Duration::from_millis(delay));
    let mut refresh = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            _ = &mut stop => break,
            _ = refresh.tick() => join(&s, &p, &mut joined),
            _ = async { tokio::time::sleep_until(at.unwrap()).await }, if at.is_some() => {
                let _ = s.send_to(&announcement, dest).await;
                delay *= 3;
                at = (delay < 3_600_000).then(|| tokio::time::Instant::now() + Duration::from_millis(delay));
            }
            Ok((n, _)) = s.recv_from(&mut buf) => {
                for reply in answer(&all, &buf[..n]) {
                    let _ = s.send_to(&reply, dest).await;
                }
            }
        }
    }
    let gone: Vec<Rr> = all.iter().map(|r| Rr { ttl: 0, ..r.clone() }).collect();
    let _ = s.send_to(&packet(0x8400, &[], &gone, &[]), dest).await;
}

fn rand_below(n: u64) -> u64 {
    use rand_core::RngCore;
    rand_core::OsRng.next_u64() % n
}

fn avahi_path(p: &Params) -> String {
    let slug: String = format!("{}-{}", p.server_id, p.port).chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    format!("{AVAHI_DIR}/gryt-{slug}.service")
}

fn avahi_xml(p: &Params) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" standalone=\"no\"?>\n<!DOCTYPE service-group SYSTEM \"avahi-service.dtd\">\n<service-group>\n  <name>{}</name>\n  <service>\n    <type>_gryt._tcp</type>\n    <port>{}</port>\n    <txt-record>server_id={}</txt-record>\n  </service>\n</service-group>\n",
        esc(&p.name),
        p.port,
        esc(&p.server_id)
    )
}

fn advertise(p: &Params) {
    let mut running = RUNNING.lock().unwrap();
    if running.is_some() {
        return;
    }
    let path = avahi_path(p);
    if std::fs::write(&path, avahi_xml(p)).is_ok() {
        let _ = std::fs::remove_file(format!("{AVAHI_DIR}/gryt.service"));
        eprintln!("mDNS: advertising \"{}\" as _gryt._tcp on port {} (avahi service file)", p.name, p.port);
        *running = Some(Running::Avahi(path));
        return;
    }
    let (tx, rx) = oneshot::channel();
    eprintln!("mDNS: advertising \"{}\" as _gryt._tcp on port {}", p.name, p.port);
    *running = Some(Running::Own(tx, tokio::spawn(run(p.clone(), rx))));
}

/// `stopMdns`: the goodbye goes out before this returns, for up to two seconds.
pub async fn stop() {
    let running = RUNNING.lock().unwrap().take();
    match running {
        Some(Running::Avahi(path)) => {
            let _ = std::fs::remove_file(path);
        }
        Some(Running::Own(tx, task)) => {
            let _ = tx.send(());
            let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        }
        None => {}
    }
}

/// `syncMdnsAdvertising`: a missing config row still advertises, so first-run setup works over the LAN.
pub fn sync(db: &Connection) {
    let Some(p) = PARAMS.get() else { return };
    match crate::db::members::server_config(db) {
        Ok(cfg) if cfg.as_ref().is_some_and(|c| !c.discoverable) => {
            if RUNNING.lock().unwrap().is_some() {
                eprintln!("mDNS: discoverable is off, withdrawing the advertisement");
                tokio::spawn(stop());
            }
        }
        Ok(_) => advertise(p),
        Err(e) => eprintln!("mDNS: could not read the discoverable flag, leaving advertising unchanged {e}"),
    }
}

/// Once at startup, after the config row exists.
pub fn start(cfg: &Config, db: &Connection) {
    let interface = std::env::var("MDNS_INTERFACE").ok().and_then(|v| v.parse().ok());
    let _ = PARAMS.set(Params {
        name: cfg.server_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Gryt Server".into()),
        port: cfg.port,
        server_id: cfg.instance_id.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "default".into()),
        interface,
    });
    sync(db);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::lan_discovery::{Change, Found, LanServer, handle_response, ptr_query};

    fn params() -> Params {
        Params { name: "Bok.hylla".into(), port: 5098, server_id: "default".into(), interface: None }
    }

    fn set() -> Vec<Rr> {
        records(&params(), "host.local", &[IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5)), IpAddr::V6(Ipv6Addr::LOCALHOST)])
    }

    #[test]
    fn the_announcement_is_read_by_the_client() {
        let mut found = Found::default();
        let changes = handle_response(&packet(0x8400, &[], &set(), &[]), Some("10.0.0.9"), &mut found);
        assert_eq!(
            changes,
            [Change::Discovered(LanServer { name: "Bok-hylla".into(), host: "192.168.1.5".into(), port: 5098, version: None, server_id: Some("default".into()) })]
        );
    }

    #[test]
    fn a_ptr_query_gets_the_pointer_with_its_srv_txt_and_addresses() {
        let replies = answer(&set(), &ptr_query(true));
        assert_eq!(replies.len(), 1);
        let mut found = Found::default();
        assert_eq!(handle_response(&replies[0], None, &mut found).len(), 1);
        assert_eq!(&replies[0][2..4], &[0x84, 0x00]);
        assert_eq!(&replies[0][6..8], &[0, 1]);
        assert_eq!(&replies[0][10..12], &[0, 4]);
    }

    #[test]
    fn other_names_and_responses_get_no_answer() {
        assert!(answer(&set(), &packet(0, &[("_other._tcp.local", PTR)], &[], &[])).is_empty());
        assert!(answer(&set(), &packet(0x8400, &[], &set(), &[])).is_empty());
    }

    #[test]
    fn a_response_naming_our_instance_is_a_conflict() {
        let fqdn = "Bok-hylla._gryt._tcp.local";
        assert!(names_owner(&packet(0x8400, &[], &set(), &[]), fqdn));
        assert!(!names_owner(&packet(0x8400, &[], &set(), &[]), "Other._gryt._tcp.local"));
    }
}
