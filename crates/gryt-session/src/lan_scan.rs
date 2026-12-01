use gryt_core::lan_discovery::{self as ld, Change, Found, LanServer};
use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    found: Found,
    seen: HashSet<String>,
    fresh: HashSet<String>,
    rescan: bool,
}

pub struct LanScan {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(windows)]
fn mdns_socket() -> std::io::Result<UdpSocket> {
    use std::os::windows::io::FromRawSocket;
    #[repr(C)]
    struct SockAddrIn {
        family: u16,
        port: u16,
        addr: u32,
        zero: [u8; 8],
    }
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn socket(af: i32, kind: i32, protocol: i32) -> usize;
        fn setsockopt(s: usize, level: i32, name: i32, value: *const i32, len: i32) -> i32;
        fn bind(s: usize, addr: *const SockAddrIn, len: i32) -> i32;
        fn closesocket(s: usize) -> i32;
    }
    drop(UdpSocket::bind("127.0.0.1:0")?);
    let addr = SockAddrIn { family: 2, port: ld::MDNS_PORT.to_be(), addr: 0, zero: [0; 8] };
    let one: i32 = 1;
    // SAFETY: Winsock calls on a socket owned here until handed to std, and closed on every other path.
    unsafe {
        let s = socket(2, 2, 17);
        if s == usize::MAX {
            return Err(std::io::Error::last_os_error());
        }
        if setsockopt(s, 0xffff, 4, &one, 4) != 0 || bind(s, &addr, std::mem::size_of::<SockAddrIn>() as i32) != 0 {
            let e = std::io::Error::last_os_error();
            closesocket(s);
            return Err(e);
        }
        Ok(UdpSocket::from_raw_socket(s as u64))
    }
}

#[cfg(unix)]
fn mdns_socket() -> std::io::Result<UdpSocket> {
    use std::os::fd::FromRawFd;
    unsafe extern "C" {
        fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
        fn setsockopt(s: i32, level: i32, name: i32, value: *const i32, len: u32) -> i32;
        fn bind(s: i32, addr: *const u8, len: u32) -> i32;
        fn close(s: i32) -> i32;
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const OPTIONS: [(i32, i32); 2] = [(0xffff, 4), (0xffff, 0x200)];
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    const OPTIONS: [(i32, i32); 2] = [(1, 2), (1, 15)];
    let mut addr = [0u8; 16];
    addr[2..4].copy_from_slice(&ld::MDNS_PORT.to_be_bytes());
    // The BSD sockaddr_in starts with a length byte, Linux's with the family as a u16.
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        (addr[0], addr[1]) = (16, 2);
    } else {
        addr[0] = 2;
    }
    let one: i32 = 1;
    // SAFETY: libc calls on a descriptor owned here until handed to std, and closed on every other path.
    unsafe {
        let s = socket(2, 2, 0);
        if s < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if OPTIONS.iter().any(|&(level, name)| setsockopt(s, level, name, &one, 4) != 0) || bind(s, addr.as_ptr(), 16) != 0 {
            let e = std::io::Error::last_os_error();
            close(s);
            return Err(e);
        }
        Ok(UdpSocket::from_raw_fd(s))
    }
}

impl LanScan {
    pub fn start(seen: HashSet<String>, on_change: impl Fn(&[Change]) + Send + 'static) -> std::io::Result<Self> {
        let sock = mdns_socket().map_err(|e| std::io::Error::new(e.kind(), format!("couldn't listen on port {}: {e}", ld::MDNS_PORT)))?;
        let group = Ipv4Addr::from(ld::MDNS_ADDR);
        let _ = sock.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
        let _ = sock.set_multicast_ttl_v4(255);
        let _ = sock.set_multicast_loop_v4(true);
        Self::run(sock, SocketAddrV4::new(group, ld::MDNS_PORT), seen, on_change)
    }

    fn run(sock: UdpSocket, target: SocketAddrV4, seen: HashSet<String>, on_change: impl Fn(&[Change]) + Send + 'static) -> std::io::Result<Self> {
        sock.set_read_timeout(Some(Duration::from_millis(500)))?;
        let state = Arc::new(Mutex::new(State { seen, ..State::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (state, stop) = (state.clone(), stop.clone());
            std::thread::spawn(move || {
                let query = ld::ptr_query(false);
                let mut last = Instant::now() - Duration::from_secs(60);
                let mut buf = [0u8; 9000];
                while !stop.load(Ordering::SeqCst) {
                    let rescan = std::mem::take(&mut state.lock().expect("scan").rescan);
                    if rescan || last.elapsed().as_millis() as u64 >= ld::QUERY_INTERVAL_MS {
                        let _ = sock.send_to(&query, target);
                        last = Instant::now();
                    }
                    if let Ok((n, from)) = sock.recv_from(&mut buf) {
                        let ip = from.ip().to_string();
                        let changes = ld::handle_response(&buf[..n], Some(&ip), &mut state.lock().expect("scan").found);
                        if !changes.is_empty() {
                            on_change(&changes);
                        }
                    }
                }
            })
        };
        Ok(Self { state, stop, thread: Some(thread) })
    }

    pub fn servers(&self) -> Vec<LanServer> {
        self.state.lock().expect("scan").found.servers()
    }

    pub fn rescan(&self) {
        let mut st = self.state.lock().expect("scan");
        st.found = Found::default();
        st.rescan = true;
    }

    pub fn is_seen(&self, key: &str) -> bool {
        self.state.lock().expect("scan").seen.contains(key)
    }

    pub fn fresh(&self) -> HashSet<String> {
        self.state.lock().expect("scan").fresh.clone()
    }

    pub fn new_visit(&self) {
        self.state.lock().expect("scan").fresh.clear();
    }

    pub fn show(&self, servers: &[LanServer]) -> Option<HashSet<String>> {
        let mut st = self.state.lock().expect("scan");
        let mut grew = false;
        for s in servers {
            if st.seen.insert(ld::key(s)) {
                st.fresh.insert(ld::key(s));
                grew = true;
            }
        }
        grew.then(|| st.seen.clone())
    }
}

impl Drop for LanScan {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take().filter(|t| t.thread().id() != std::thread::current().id()) {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn labels(b: &mut Vec<u8>, parts: &[&str]) {
        for l in parts {
            b.push(l.len() as u8);
            b.extend_from_slice(l.as_bytes());
        }
        b.push(0);
    }

    fn record(b: &mut Vec<u8>, owner: &[&str], kind: u16, data: &[u8]) {
        labels(b, owner);
        b.extend_from_slice(&kind.to_be_bytes());
        b.extend_from_slice(&[0x80, 0x01, 0, 0, 0x11, 0x94]);
        b.extend_from_slice(&(data.len() as u16).to_be_bytes());
        b.extend_from_slice(data);
    }

    fn reply(instance: &str, port: u16) -> Vec<u8> {
        let mut b = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
        let full = [instance, "_gryt", "_tcp", "local"];
        let mut ptr = Vec::new();
        labels(&mut ptr, &full);
        record(&mut b, &["_gryt", "_tcp", "local"], 12, &ptr);
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&port.to_be_bytes());
        labels(&mut srv, &["box", "local"]);
        record(&mut b, &full, 33, &srv);
        record(&mut b, &full, 16, b"\x0eversion=1.12.7");
        record(&mut b, &["box", "local"], 1, &[10, 0, 0, 7]);
        b
    }

    fn responder(answer: Vec<u8>) -> SocketAddrV4 {
        let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let std::net::SocketAddr::V4(addr) = sock.local_addr().expect("addr") else { unreachable!() };
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            while let Ok((_, from)) = sock.recv_from(&mut buf) {
                let _ = sock.send_to(&answer, from);
            }
        });
        addr
    }

    fn scan(target: SocketAddrV4, seen: HashSet<String>) -> (LanScan, mpsc::Receiver<Vec<Change>>) {
        let (tx, rx) = mpsc::channel();
        let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let scan = LanScan::run(sock, target, seen, move |c| drop(tx.send(c.to_vec()))).expect("scan");
        (scan, rx)
    }

    #[test]
    fn a_responder_on_the_network_is_found_and_found_again_after_a_rescan() {
        let (scan, rx) = scan(responder(reply("Bokhylla", 5098)), HashSet::new());
        let changes = rx.recv_timeout(Duration::from_secs(5)).expect("found");
        let Change::Discovered(s) = &changes[0] else { panic!("{changes:?}") };
        assert_eq!((s.name.as_str(), s.host.as_str(), s.port, s.version.as_deref()), ("Bokhylla", "10.0.0.7", 5098, Some("1.12.7")));
        assert_eq!(scan.servers(), [s.clone()]);
        scan.rescan();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn showing_a_server_remembers_it_and_marks_it_fresh_once() {
        let (scan, rx) = scan(responder(reply("Bokhylla", 5098)), HashSet::new());
        rx.recv_timeout(Duration::from_secs(5)).expect("found");
        let servers = scan.servers();
        let key = ld::key(&servers[0]);
        assert!(!scan.is_seen(&key));
        assert_eq!(scan.show(&servers), Some(HashSet::from([key.clone()])));
        assert!(scan.is_seen(&key) && scan.fresh().contains(&key));
        assert_eq!(scan.show(&servers), None);
        scan.new_visit();
        assert!(scan.fresh().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn the_mdns_port_is_shared_with_other_responders() {
        let _first = mdns_socket().expect("first");
        mdns_socket().expect("second");
    }

    #[test]
    fn a_server_seen_before_is_not_fresh() {
        let (scan, rx) = scan(responder(reply("Bokhylla", 5098)), HashSet::from(["10.0.0.7:5098".to_string()]));
        rx.recv_timeout(Duration::from_secs(5)).expect("found");
        assert_eq!(scan.show(&scan.servers()), None);
        assert!(scan.fresh().is_empty());
    }
}
