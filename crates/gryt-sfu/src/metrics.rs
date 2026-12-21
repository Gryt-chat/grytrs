use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub static ROOMS: AtomicI64 = AtomicI64::new(0);
pub static PEERS: AtomicI64 = AtomicI64::new(0);
pub static WEBSOCKETS: AtomicI64 = AtomicI64::new(0);
pub static PING_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
pub static IN_FLIGHT: AtomicI64 = AtomicI64::new(0);
pub static SCRAPES: AtomicU64 = AtomicU64::new(0);
pub static TRACKS: AtomicI64 = AtomicI64::new(0);
pub static TRACKS_REFUSED: AtomicU64 = AtomicU64::new(0);
pub static UDP_SEND_DROPPED: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub struct Bytes {
    pub ingress: AtomicU64,
    pub egress: AtomicU64,
}

static BY_SERVER: Mutex<BTreeMap<String, Arc<Bytes>>> = Mutex::new(BTreeMap::new());

pub fn for_server(server_id: &str) -> Arc<Bytes> {
    BY_SERVER.lock().unwrap().entry(server_id.into()).or_default().clone()
}

fn go_g(n: u64) -> String {
    let digits = n.to_string();
    let exp = digits.len() - 1;
    if exp < 6 {
        return digits;
    }
    let rest = digits[1..].trim_end_matches('0');
    let dot = if rest.is_empty() { "" } else { "." };
    format!("{}{dot}{rest}e+{exp:02}", &digits[..1])
}

fn quoted(v: &str) -> String {
    v.replace('\\', "\\\\").replace('\n', "\\n").replace('"', "\\\"")
}

fn family(out: &mut String, name: &str, help: &str, kind: &str, lines: &[(String, u64)]) {
    out.push_str(&format!("# HELP {name} {help}\n# TYPE {name} {kind}\n"));
    for (labels, v) in lines {
        out.push_str(&format!("{name}{labels} {}\n", go_g(*v)));
    }
}

pub fn render() -> String {
    let gauge = |a: &AtomicI64| u64::try_from(a.load(Relaxed)).unwrap_or(0);
    let mut out = String::new();
    let servers: Vec<(String, Arc<Bytes>)> = BY_SERVER.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (name, help, pick) in [
        ("gryt_sfu_egress_bytes_total", "Media bytes sent, by the server the room belongs to", (|b: &Bytes| b.egress.load(Relaxed)) as fn(&Bytes) -> u64),
        ("gryt_sfu_ingress_bytes_total", "Media bytes received, by the server the room belongs to", |b| b.ingress.load(Relaxed)),
    ] {
        if !servers.is_empty() {
            let lines: Vec<_> = servers.iter().map(|(s, b)| (format!("{{server_id=\"{}\"}}", quoted(s)), pick(b))).collect();
            family(&mut out, name, help, "counter", &lines);
        }
    }
    family(&mut out, "gryt_sfu_peers_active", "Total number of connected peers across all rooms", "gauge", &[(String::new(), gauge(&PEERS))]);
    family(&mut out, "gryt_sfu_rooms_active", "Number of active rooms", "gauge", &[(String::new(), gauge(&ROOMS))]);
    family(&mut out, "gryt_sfu_tracks_active", "Number of active media tracks being forwarded", "gauge", &[(String::new(), gauge(&TRACKS))]);
    family(&mut out, "gryt_sfu_tracks_refused_total", "Media tracks refused because the client token did not grant the capability", "counter", &[(String::new(), TRACKS_REFUSED.load(Relaxed))]);
    family(&mut out, "gryt_sfu_udp_send_dropped_total", "Sealed UDP datagrams the socket refused, most often with its send buffer full", "counter", &[(String::new(), UDP_SEND_DROPPED.load(Relaxed))]);
    family(&mut out, "gryt_sfu_websocket_connections_active", "Number of active WebSocket connections", "gauge", &[(String::new(), gauge(&WEBSOCKETS))]);
    family(&mut out, "gryt_sfu_websocket_ping_timeouts_total", "WebSocket connections closed because the peer stopped answering pings", "counter", &[(String::new(), PING_TIMEOUTS.load(Relaxed))]);
    family(&mut out, "promhttp_metric_handler_requests_in_flight", "Current number of scrapes being served.", "gauge", &[(String::new(), gauge(&IN_FLIGHT))]);
    let scrapes = [("200".to_string(), SCRAPES.load(Relaxed)), ("500".into(), 0), ("503".into(), 0)];
    let lines: Vec<_> = scrapes.into_iter().map(|(c, v)| (format!("{{code=\"{c}\"}}"), v)).collect();
    family(&mut out, "promhttp_metric_handler_requests_total", "Total number of scrapes by HTTP status code.", "counter", &lines);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn track_families_are_always_there_with_go_names_and_help() {
        let out = super::render();
        for line in ["# HELP gryt_sfu_tracks_active Number of active media tracks being forwarded", "# TYPE gryt_sfu_tracks_active gauge", "# HELP gryt_sfu_tracks_refused_total Media tracks refused because the client token did not grant the capability", "# TYPE gryt_sfu_tracks_refused_total counter"] {
            assert!(out.lines().any(|l| l == line), "{line}");
        }
    }

    #[test]
    fn writes_numbers_as_go_does() {
        let g = super::go_g;
        assert_eq!([g(0), g(999_999), g(1_000_000), g(1_234_567), g(4_194_304), g(1_795_725_433)], ["0", "999999", "1e+06", "1.234567e+06", "4.194304e+06", "1.795725433e+09"]);
    }
}
