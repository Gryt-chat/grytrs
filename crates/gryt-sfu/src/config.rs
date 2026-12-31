use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;

use crate::token::go_atoi;

#[derive(Debug, Clone)]
pub struct Config {
    pub port: String,
    pub stun_servers: Vec<String>,
    pub disable_stun: bool,
    pub debug: bool,
    pub verbose_log: bool,
    pub ice_advertise_ips: Vec<String>,
    pub require_client_token: bool,
    pub servers_file: Option<String>,
    pub metrics_port: u16,
    pub metrics_host: String,
    pub control_port: u16,
    pub control_host: String,
    // Not read from the environment, since Go has no such setting; tests set it to stay on loopback.
    pub public_host: String,
    pub max_peers: usize,
    pub max_peers_per_server: usize,
    pub trusted_proxy_hops: usize,
    pub ping_interval: Duration,
    pub pong_timeout: Duration,
    pub call_alone_timeout: Duration,
    pub max_ingest_kbps: i64,
    pub audio_transport_port: u16,
    pub audio_udp_port: u16,
    pub video_transport: bool,
}

fn go_bool(s: &str) -> Option<bool> {
    match s {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Some(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Some(false),
        _ => None,
    }
}

fn private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let mut env = std::env::vars().collect();
        if let Err(e) = crate::envfile::load(std::path::Path::new(""), &mut env) {
            log!("Warning: No config.env or .env file found: {e}");
        }
        Self::from(&env)
    }

    pub fn from(env: &HashMap<String, String>) -> Result<Self, String> {
        let get = |k: &str| env.get(k).map(String::as_str).unwrap_or("");
        let trim = |k: &str| get(k).trim();
        let port_of = |k: &str, msg: &str| -> Result<Option<u16>, String> {
            let raw = trim(k);
            if raw.is_empty() {
                return Ok(None);
            }
            go_atoi(raw).filter(|p| (0..=65535).contains(p)).map(|p| Some(p as u16)).ok_or_else(|| format!("{k}={raw:?} {msg}"))
        };
        let port = [get("SFU_PORT"), get("PORT")].into_iter().find(|p| !p.is_empty()).unwrap_or("5005").to_string();
        let audio_transport_port = port_of("AUDIO_TRANSPORT_PORT", "is not a UDP port (0 turns it off)")?.unwrap_or(4433);
        let audio_udp_port = port_of("AUDIO_UDP_PORT", "is not a UDP port (0 turns it off)")?.unwrap_or(0);
        let video_transport = match trim("VIDEO_TRANSPORT") {
            "" => false,
            raw => go_bool(raw).ok_or_else(|| format!("VIDEO_TRANSPORT={raw:?} is not true or false"))?,
        };
        let mut ice_advertise_ips = Vec::new();
        let mut routable = false;
        for entry in get("ICE_ADVERTISE_IP").split(',').map(str::trim).filter(|e| !e.is_empty()) {
            match entry.parse::<IpAddr>() {
                Ok(ip) => {
                    routable |= !private(&ip);
                    ice_advertise_ips.push(entry.to_string());
                }
                Err(_) => log!("Warning: ICE_ADVERTISE_IP entry {entry:?} is not an IP address; ignoring it"),
            }
        }
        if !ice_advertise_ips.is_empty() && !routable {
            log!("Warning: no ICE_ADVERTISE_IP entry is routable from outside this network ({}); peers elsewhere will not be able to connect", ice_advertise_ips.join(", "));
        }
        let mut stun_servers: Vec<String> = get("STUN_SERVERS").split(',').map(String::from).collect();
        if stun_servers == [""] {
            stun_servers = vec!["stun:stun.l.google.com:19302".into()];
        }
        let mut disable_stun = !ice_advertise_ips.is_empty();
        match trim("DISABLE_STUN") {
            "" if disable_stun => log!("ICE_ADVERTISE_IP is set, so STUN discovery is off; set DISABLE_STUN=false to gather server-reflexive candidates as well"),
            "" => {}
            raw => match go_bool(raw) {
                Some(b) => disable_stun = b,
                None => log!("Warning: DISABLE_STUN={raw:?} is not a boolean; using {disable_stun}"),
            },
        }
        let max_peers = go_atoi(get("MAX_PEERS")).filter(|n| *n > 0).unwrap_or(200) as usize;
        let seconds = |k: &str, fallback: u64| -> Duration {
            let raw = get(k);
            if raw.is_empty() {
                return Duration::from_secs(fallback);
            }
            match go_atoi(raw.trim()).filter(|s| *s >= 0) {
                Some(s) => Duration::from_secs(s as u64),
                None => {
                    log!("Warning: ignoring {k}={raw:?} — want a whole number of seconds; using {fallback}s");
                    Duration::from_secs(fallback)
                }
            }
        };
        let ping_interval = seconds("SFU_PING_INTERVAL", 30);
        let mut pong_timeout = seconds("SFU_PONG_TIMEOUT", 90);
        if !ping_interval.is_zero() && pong_timeout < 2 * ping_interval {
            log!("Warning: SFU_PONG_TIMEOUT ({}s) is under two ping intervals ({}s); using {}s, the least that survives a single lost pong", pong_timeout.as_secs(), ping_interval.as_secs(), 2 * ping_interval.as_secs());
            pong_timeout = 2 * ping_interval;
        }
        let require_client_token = match trim("SFU_REQUIRE_CLIENT_TOKEN") {
            "" => true,
            raw => go_bool(raw).unwrap_or_else(|| {
                log!("Warning: SFU_REQUIRE_CLIENT_TOKEN={raw:?} is not a boolean; requiring client tokens");
                true
            }),
        };
        let lenient_port = |k: &str, fallback: u16, min: i64| -> u16 {
            let raw = trim(k);
            if raw.is_empty() {
                return fallback;
            }
            go_atoi(raw).filter(|p| (min..=65535).contains(p)).map_or_else(
                || {
                    log!("Warning: {k}={raw:?} is not a port; using {fallback}");
                    fallback
                },
                |p| p as u16,
            )
        };
        let host = |k: &str, what: &str| -> Result<String, String> {
            let h = trim(k);
            if !h.is_empty() && h.parse::<IpAddr>().is_err() {
                return Err(format!("{k}={h:?} is not an IP address. Use 127.0.0.1 to {what} this machine only, or leave it unset for every interface"));
            }
            Ok(h.to_string())
        };
        Ok(Config {
            port,
            stun_servers,
            disable_stun,
            debug: if get("DEBUG").is_empty() { true } else { go_bool(get("DEBUG")).unwrap_or(false) },
            verbose_log: go_bool(get("VERBOSE_LOG")).unwrap_or(false),
            ice_advertise_ips,
            require_client_token,
            servers_file: Some(trim("SFU_SERVERS_FILE").to_string()).filter(|s| !s.is_empty()),
            metrics_port: lenient_port("SFU_METRICS_PORT", 9091, 0),
            metrics_host: host("SFU_METRICS_HOST", "serve metrics to")?,
            control_port: lenient_port("SFU_CONTROL_PORT", 9092, 1),
            control_host: host("SFU_CONTROL_HOST", "take registration from")?,
            public_host: String::new(),
            max_peers,
            max_peers_per_server: match go_atoi(get("SFU_MAX_PEERS_PER_SERVER")) {
                Some(n) if n >= 0 => n as usize,
                _ => max_peers / 2,
            },
            trusted_proxy_hops: go_atoi(get("SFU_TRUSTED_PROXY_HOPS")).filter(|n| *n > 0).unwrap_or(0) as usize,
            ping_interval,
            pong_timeout,
            call_alone_timeout: seconds("SFU_CALL_ALONE_TIMEOUT", 120),
            max_ingest_kbps: go_atoi(get("SFU_MAX_INGEST_KBPS")).unwrap_or(0).max(0),
            audio_transport_port,
            audio_udp_port,
            video_transport,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<super::Config, String> {
        super::Config::from(&pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>())
    }

    #[test]
    fn reads_the_environment_as_go_does() {
        let c = cfg(&[]).unwrap();
        assert_eq!((c.port.as_str(), c.control_port, c.metrics_port, c.audio_transport_port, c.audio_udp_port, c.max_peers), ("5005", 9092, 9091, 4433, 0, 200));
        assert!(c.debug && !c.verbose_log && c.require_client_token && !c.video_transport);
        assert!(cfg(&[("VERBOSE_LOG", "1")]).unwrap().verbose_log && !cfg(&[("VERBOSE_LOG", "on")]).unwrap().verbose_log);
        let c = cfg(&[("PORT", "6000"), ("SFU_PORT", "7000"), ("SFU_PING_INTERVAL", "30"), ("SFU_PONG_TIMEOUT", "40"), ("DEBUG", "nope"), ("VIDEO_TRANSPORT", "T"), ("SFU_CONTROL_PORT", "0")]).unwrap();
        assert_eq!((c.port.as_str(), c.pong_timeout.as_secs(), c.debug, c.video_transport, c.control_port), ("7000", 60, false, true, 9092));
        assert!(cfg(&[("AUDIO_UDP_PORT", "70000")]).is_err() && cfg(&[("VIDEO_TRANSPORT", "yes")]).is_err() && cfg(&[("SFU_CONTROL_HOST", "localhost")]).is_err());
        assert_eq!(cfg(&[("ICE_ADVERTISE_IP", " 127.0.0.1, nope ,10.0.0.2")]).unwrap().ice_advertise_ips, ["127.0.0.1", "10.0.0.2"]);
    }

    #[test]
    fn one_server_gets_half_the_seats_unless_told_otherwise() {
        let seats = |pairs: &[(&str, &str)]| cfg(pairs).unwrap().max_peers_per_server;
        assert_eq!((seats(&[]), seats(&[("MAX_PEERS", "50")]), seats(&[("SFU_MAX_PEERS_PER_SERVER", "nope")])), (100, 25, 100));
        assert_eq!((seats(&[("SFU_MAX_PEERS_PER_SERVER", "0")]), seats(&[("SFU_MAX_PEERS_PER_SERVER", "180")])), (0, 180));
    }
}
