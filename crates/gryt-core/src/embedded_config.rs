use std::collections::HashMap;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};

pub const SERVERS_DIR: &str = "gryt-servers";
pub const DEFAULT_MEDIA_PORT: u16 = 3478;
const DEFAULT_SFU_CONTROL_PORT: u16 = 9092;
const DEFAULT_SFU_METRICS_PORT: u16 = 9091;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Config {
    pub id: String,
    pub server_name: String,
    pub server_port: u16,
    pub sfu_port: u16,
    pub media_port: u16,
    pub control_port: u16,
    pub metrics_port: u16,
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    #[serde(skip)]
    pub jwt_secret: String,
    pub lan_discoverable: bool,
    pub external_host: String,
    pub advertised_addresses: Vec<String>,
    pub custom_advertised_addresses: Vec<String>,
}

pub fn server_dir(root: &Path, id: &str) -> PathBuf {
    root.join(id)
}

fn config_path(root: &Path, id: &str) -> PathBuf {
    server_dir(root, id).join("config.env")
}

pub fn parse_env(raw: &str) -> HashMap<String, String> {
    let mut env = HashMap::new();
    for line in raw.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            env.insert(k.to_string(), v.to_string());
        }
    }
    env
}

pub fn set_env_value(raw: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let line = format!("{key}={value}");
    let mut lines: Vec<String> = raw.split('\n').map(String::from).collect();
    if let Some(l) = lines.iter_mut().find(|l| l.starts_with(&prefix)) {
        let cr = if l.ends_with('\r') { "\r" } else { "" };
        *l = format!("{line}{cr}");
        return lines.join("\n");
    }
    format!("{}\n{line}\n", raw.trim_end())
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn make_server_id(name: &str, suffix: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(24).collect();
    format!("{}-{suffix}", if slug.is_empty() { "server" } else { &slug })
}

pub fn list_server_ids(root: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| config_path(root, id).exists())
        .collect();
    ids.sort();
    ids
}

fn port_is_free(port: u16) -> bool {
    TcpListener::bind(("0.0.0.0", port)).is_ok() && TcpListener::bind(("127.0.0.1", port)).is_ok()
}

fn udp_port_is_free(port: u16) -> bool {
    UdpSocket::bind(("0.0.0.0", port)).is_ok()
}

pub fn is_port_available(port: i64) -> bool {
    (1..=65535).contains(&port) && port_is_free(port as u16)
}

pub fn find_free_port() -> std::io::Result<u16> {
    for _ in 0..10 {
        let port = TcpListener::bind(("0.0.0.0", 0))?.local_addr()?.port();
        if port_is_free(port) {
            return Ok(port);
        }
    }
    Err(std::io::Error::other("No free port"))
}

fn find_friendly_port_from(preferred: u16, avoid: &[u16]) -> std::io::Result<u16> {
    for port in (preferred as u32..preferred as u32 + 50).take_while(|p| *p <= 65535) {
        let port = port as u16;
        if !avoid.contains(&port) && port_is_free(port) {
            return Ok(port);
        }
    }
    for _ in 0..10 {
        let port = find_free_port()?;
        if !avoid.contains(&port) {
            return Ok(port);
        }
    }
    Err(std::io::Error::other("No free port"))
}

fn find_free_media_port_from(preferred: u16) -> u16 {
    let start = if preferred > 0 { preferred } else { DEFAULT_MEDIA_PORT };
    (start as u32..start as u32 + 50).take_while(|p| *p <= 65535).map(|p| p as u16).find(|p| udp_port_is_free(*p)).unwrap_or(start)
}

pub fn suggest_server_port() -> Option<u16> {
    find_friendly_port_from(5000, &[]).ok()
}

fn parse_ipv4(ip: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() != 4 || parts.iter().any(|p| p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let mut out = [0u8; 4];
    for (o, p) in out.iter_mut().zip(parts) {
        *o = p.parse().ok()?;
    }
    Some(out)
}

fn is_private_lan_ip(ip: &str) -> bool {
    matches!(parse_ipv4(ip), Some([10, ..]) | Some([192, 168, ..])) || matches!(parse_ipv4(ip), Some([172, b, ..]) if (16..=31).contains(&b))
}

fn is_cgnat_or_tailscale_ip(ip: &str) -> bool {
    matches!(parse_ipv4(ip), Some([100, b, ..]) if (64..=127).contains(&b))
}

fn is_dialable_ipv4(ip: &str) -> bool {
    match parse_ipv4(ip) {
        Some([a, b, ..]) => a != 0 && a != 127 && !(a == 169 && b == 254) && a < 224,
        None => false,
    }
}

fn is_hostname(v: &str) -> bool {
    let label = |l: &str| {
        let b = l.as_bytes();
        !b.is_empty() && b.len() <= 63 && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-') && b[0] != b'-' && b[b.len() - 1] != b'-'
    };
    v.len() <= 253 && v.contains('.') && v.bytes().any(|c| c.is_ascii_alphabetic()) && v.split('.').all(label)
}

fn is_virtual_interface(name: &str) -> bool {
    let n = name.to_lowercase();
    ["docker", "br-", "bridge", "veth", "virbr", "vmnet", "vmware", "virtualbox", "hyper-v", "utun", "tun", "tap", "tailscale", "zt", "wg", "vboxnet", "vethernet"].iter().any(|p| n.starts_with(p))
}

fn pick_addresses(found: &[(String, String)]) -> Vec<String> {
    let all = dedupe(found.iter().filter(|(n, ip)| !is_virtual_interface(n) && is_dialable_ipv4(ip) && !is_cgnat_or_tailscale_ip(ip)).map(|(_, ip)| ip.clone()));
    let (lan, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|ip| is_private_lan_ip(ip));
    lan.into_iter().chain(rest).collect()
}

#[cfg(unix)]
fn interface_addresses() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut list = std::ptr::null_mut();
    // SAFETY: the list is read only until freeifaddrs; sa_family says which sockaddr it is.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut cur = list;
        while !cur.is_null() {
            let i = &*cur;
            cur = i.ifa_next;
            let up = (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_uint;
            if i.ifa_addr.is_null() || i.ifa_flags & up != up || i.ifa_flags & libc::IFF_LOOPBACK as libc::c_uint != 0 || (*i.ifa_addr).sa_family as i32 != libc::AF_INET {
                continue;
            }
            let ip = std::net::Ipv4Addr::from((*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr.to_ne_bytes());
            out.push((std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned(), ip.to_string()));
        }
        libc::freeifaddrs(list);
    }
    out
}

#[cfg(any(windows, test))]
fn adapter_addresses(name: &str, up: bool, if_type: u32, ips: &[std::net::Ipv4Addr]) -> Vec<(String, String)> {
    // IF_TYPE_SOFTWARE_LOOPBACK from ipifcons.h; named here so the filter builds and tests off Windows.
    const SOFTWARE_LOOPBACK: u32 = 24;
    if !up || if_type == SOFTWARE_LOOPBACK {
        return Vec::new();
    }
    ips.iter().map(|ip| (name.to_string(), ip.to_string())).collect()
}

#[cfg(windows)]
fn interface_addresses() -> Vec<(String, String)> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    const BUFFER_OVERFLOW: u32 = 111;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..3 {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer is u64-aligned and `size` bytes long; the call writes the list into it.
        let ret = unsafe { GetAdaptersAddresses(u32::from(AF_INET.0), flags, None, Some(buf.as_mut_ptr().cast()), &mut size) };
        match ret {
            0 => break,
            BUFFER_OVERFLOW => buf.clear(),
            _ => return Vec::new(),
        }
    }
    let mut out = Vec::new();
    let mut cur = if buf.is_empty() { std::ptr::null() } else { buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>() };
    // SAFETY: every pointer walked is inside `buf`, which outlives the loop; sa_family says which sockaddr it is.
    unsafe {
        while let Some(a) = cur.as_ref() {
            cur = a.Next;
            let mut ips = Vec::new();
            let mut u = a.FirstUnicastAddress;
            while let Some(one) = u.as_ref() {
                u = one.Next;
                let sa = one.Address.lpSockaddr;
                if !sa.is_null() && (*sa).sa_family == AF_INET {
                    ips.push(std::net::Ipv4Addr::from((*sa.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr.to_ne_bytes()));
                }
            }
            let name = if a.FriendlyName.is_null() { String::new() } else { a.FriendlyName.to_string().unwrap_or_default() };
            out.extend(adapter_addresses(&name, a.OperStatus == IfOperStatusUp, a.IfType, &ips));
        }
    }
    out
}

pub fn advertised_addresses() -> Vec<String> {
    pick_addresses(&interface_addresses())
}

pub fn lan_ip() -> String {
    let all = advertised_addresses();
    all.iter().find(|ip| is_private_lan_ip(ip)).or(all.first()).cloned().unwrap_or_else(|| "127.0.0.1".into())
}

fn split_addresses(v: Option<&String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in v.map(String::as_str).unwrap_or("").split(',').map(str::trim).filter(|a| !a.is_empty()) {
        if !out.iter().any(|o| o == a) {
            out.push(a.to_string());
        }
    }
    out
}

fn host_of(host_port: &str) -> String {
    let t = host_port.trim();
    let t = ["http://", "https://", "ws://", "wss://"].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(t);
    t.split(['/', ':']).next().unwrap_or("").to_lowercase()
}

fn custom_addresses_from(env: &HashMap<String, String>) -> Vec<String> {
    if env.contains_key("EMBEDDED_SERVER_CUSTOM_ADDRESSES") {
        return split_addresses(env.get("EMBEDDED_SERVER_CUSTOM_ADDRESSES"));
    }
    split_addresses(env.get("SFU_PUBLIC_HOST"))
        .iter()
        .map(|h| host_of(h))
        .filter(|h| is_hostname(h) || (is_dialable_ipv4(h) && !is_private_lan_ip(h) && !is_cgnat_or_tailscale_ip(h)))
        .collect()
}

fn dedupe(v: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in v {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

pub fn with_advertised_addresses(raw: &str, sfu_port: u16, detected: &[String]) -> String {
    let env = parse_env(raw);
    let custom: Vec<String> = custom_addresses_from(&env).into_iter().filter(|a| is_hostname(a) || is_dialable_ipv4(a)).collect();
    let effective = dedupe(detected.iter().cloned().chain(custom.iter().cloned()));
    let fallback = if effective.is_empty() { vec!["127.0.0.1".to_string()] } else { effective.clone() };
    let next = set_env_value(raw, "EMBEDDED_SERVER_CUSTOM_ADDRESSES", &custom.join(","));
    let next = set_env_value(&next, "SFU_PUBLIC_HOST", &fallback.iter().map(|a| format!("{a}:{sfu_port}")).collect::<Vec<_>>().join(","));
    set_env_value(&next, "ICE_ADVERTISE_IP", &effective.iter().filter(|a| is_dialable_ipv4(a)).cloned().collect::<Vec<_>>().join(","))
}

fn parse_int(v: &str) -> Option<i64> {
    let t = v.trim();
    let (sign, digits) = t.strip_prefix('-').map_or((1, t), |d| (-1, d));
    let end = digits.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse::<i64>().ok().map(|n| sign * n)
}

fn port_in(env: &HashMap<String, String>, key: &str) -> Option<u16> {
    env.get(key).and_then(|v| parse_int(v)).filter(|p| (1..=65535).contains(p)).map(|p| p as u16)
}

pub fn load_config(root: &Path, id: &str) -> Option<Config> {
    let path = config_path(root, id);
    let original = std::fs::read_to_string(&path).ok()?;
    let sfu_port = port_in(&parse_env(&original), "SFU_PORT").unwrap_or(5005);
    let detected = advertised_addresses();
    let raw = with_advertised_addresses(&original, sfu_port, &detected);
    if raw != original {
        let _ = std::fs::write(&path, &raw);
    }
    let env = parse_env(&raw);
    let custom = custom_addresses_from(&env);
    let server_port = port_in(&env, "PORT").unwrap_or(5000);
    let get = |k: &str| env.get(k).filter(|v| !v.is_empty()).cloned();
    Some(Config {
        id: id.to_string(),
        server_name: get("SERVER_NAME").unwrap_or_else(|| "My Server".into()),
        server_port,
        sfu_port,
        media_port: port_in(&env, "ICE_UDP_MUX_PORT").unwrap_or(DEFAULT_MEDIA_PORT),
        control_port: port_in(&env, "SFU_CONTROL_PORT").unwrap_or(DEFAULT_SFU_CONTROL_PORT),
        metrics_port: port_in(&env, "SFU_METRICS_PORT").unwrap_or(DEFAULT_SFU_METRICS_PORT),
        data_dir: get("DATA_DIR").map(PathBuf::from).unwrap_or_else(|| root.join(id).join("data")),
        config_path: path,
        jwt_secret: get("JWT_SECRET").unwrap_or_default(),
        lan_discoverable: env.get("SERVER_DISCOVERABLE").is_none_or(|v| v.to_lowercase() != "false"),
        external_host: get("EXTERNAL_HOST").unwrap_or_else(|| format!("http://127.0.0.1:{server_port}")),
        advertised_addresses: dedupe(detected.into_iter().chain(custom.iter().cloned())),
        custom_advertised_addresses: custom,
    })
}

fn is_custom_address(v: &str) -> bool {
    is_dialable_ipv4(v) || is_hostname(v)
}

pub const ADDRESS_ERROR: &str = "Use IPv4 addresses or fully qualified hostnames without ports, and an address other machines can reach \u{2014} not 0.0.0.0 or a loopback address";

pub fn update_custom_advertised_addresses(root: &Path, id: &str, addresses: &[String]) -> Result<Option<Config>, String> {
    let path = config_path(root, id);
    let Ok(raw) = std::fs::read_to_string(&path) else { return Ok(None) };
    let custom = dedupe(addresses.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
    if custom.iter().any(|a| !is_custom_address(a)) {
        return Err(ADDRESS_ERROR.into());
    }
    let sfu_port = port_in(&parse_env(&raw), "SFU_PORT").unwrap_or(5005);
    let raw = set_env_value(&raw, "EMBEDDED_SERVER_CUSTOM_ADDRESSES", &custom.join(","));
    std::fs::write(&path, with_advertised_addresses(&raw, sfu_port, &advertised_addresses())).map_err(|e| e.to_string())?;
    Ok(load_config(root, id))
}

pub fn update_ports(root: &Path, id: &str, server: i64, sfu: i64, media: i64) -> Result<Option<Config>, String> {
    let path = config_path(root, id);
    let Some(current) = path.exists().then(|| load_config(root, id)).flatten() else { return Ok(None) };
    if [server, sfu, media].iter().any(|p| !(1..=65535).contains(p)) {
        return Err("Ports must be whole numbers between 1 and 65535".into());
    }
    if server == sfu {
        return Err("The server and voice signalling cannot share a TCP port".into());
    }
    let (server, sfu, media) = (server as u16, sfu as u16, media as u16);
    if server != current.server_port && !port_is_free(server) {
        return Err(format!("TCP {server} is already in use"));
    }
    if sfu != current.sfu_port && !port_is_free(sfu) {
        return Err(format!("TCP {sfu} is already in use"));
    }
    if media != current.media_port && !udp_port_is_free(media) {
        return Err(format!("UDP {media} is already in use"));
    }
    let mut raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    for (key, value) in [
        ("PORT", server.to_string()),
        ("EXTERNAL_HOST", format!("http://127.0.0.1:{server}")),
        ("SFU_PORT", sfu.to_string()),
        ("SFU_WS_HOST", format!("ws://127.0.0.1:{sfu}")),
        ("ICE_UDP_MUX_PORT", media.to_string()),
    ] {
        raw = set_env_value(&raw, key, &value);
    }
    std::fs::write(&path, with_advertised_addresses(&raw, sfu, &advertised_addresses())).map_err(|e| e.to_string())?;
    Ok(load_config(root, id))
}

fn auto_start_path(root: &Path) -> PathBuf {
    root.join("auto-start.json")
}

// None when nothing has been saved here yet, so the app can bring along what it kept itself before.
pub fn auto_start_ids(root: &Path) -> Option<Vec<String>> {
    serde_json::from_slice(&std::fs::read(auto_start_path(root)).ok()?).ok()
}

pub fn save_auto_start(root: &Path, ids: &[String]) {
    let path = auto_start_path(root);
    let temp = path.with_extension("new");
    let _ = std::fs::create_dir_all(root).and_then(|_| std::fs::write(&temp, serde_json::json!(ids).to_string())).and_then(|_| std::fs::rename(&temp, &path));
}

pub fn set_auto_start(root: &Path, id: &str, on: bool) {
    let mut ids = auto_start_ids(root).unwrap_or_default();
    ids.retain(|x| x != id);
    if on {
        ids.push(id.to_string());
    }
    save_auto_start(root, &ids);
}

pub fn delete_server_files(root: &Path, id: &str) {
    let dir = server_dir(root, id);
    if id.is_empty() || id.contains(['/', '\\']) || id == ".." || id == "." || !dir.join("config.env").exists() {
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
}

pub fn list_server_configs(root: &Path) -> Vec<Config> {
    list_server_ids(root).iter().filter_map(|id| load_config(root, id)).collect()
}

fn existing(root: &Path) -> Option<Config> {
    list_server_configs(root).into_iter().next()
}

pub fn generate_config(root: &Path, server_name: &str, lan_discoverable: bool, requested_port: Option<u16>) -> std::io::Result<Config> {
    let first = existing(root);
    let id = make_server_id(server_name, &random_hex(3));
    let data_dir = root.join(&id).join("data");
    std::fs::create_dir_all(&data_dir)?;
    let server_port = match requested_port.filter(|p| is_port_available(*p as i64)) {
        Some(p) => p,
        None => find_friendly_port_from(5000, &[])?,
    };
    let sfu_port = match &first {
        Some(c) => c.sfu_port,
        None => find_friendly_port_from(5005, &[])?,
    };
    let media_port = first.as_ref().map_or_else(|| find_free_media_port_from(DEFAULT_MEDIA_PORT), |c| c.media_port);
    let (control_port, metrics_port) = first.as_ref().map_or((DEFAULT_SFU_CONTROL_PORT, DEFAULT_SFU_METRICS_PORT), |c| (c.control_port, c.metrics_port));
    let advertised = advertised_addresses();
    let lan = advertised.first().cloned().unwrap_or_else(|| "127.0.0.1".into());
    let public = if advertised.is_empty() { format!("{lan}:{sfu_port}") } else { advertised.iter().map(|a| format!("{a}:{sfu_port}")).collect::<Vec<_>>().join(",") };
    let lines = [
        "# Gryt Embedded Server Configuration (auto-generated)".to_string(),
        format!("SERVER_NAME={server_name}"),
        format!("SERVER_INSTANCE_ID={id}"),
        "HOST=0.0.0.0".into(),
        format!("PORT={server_port}"),
        format!("DATA_DIR={}", data_dir.display()),
        "STORAGE_BACKEND=filesystem".into(),
        "S3_BUCKET=uploads".into(),
        format!("JWT_SECRET={}", random_hex(32)),
        format!("SFU_PORT={sfu_port}"),
        format!("SFU_WS_HOST=ws://127.0.0.1:{sfu_port}"),
        format!("ICE_UDP_MUX_PORT={media_port}"),
        format!("SFU_CONTROL_PORT={control_port}"),
        format!("SFU_METRICS_PORT={metrics_port}"),
        "EMBEDDED_SERVER_CUSTOM_ADDRESSES=".into(),
        format!("SFU_PUBLIC_HOST={public}"),
        format!("ICE_ADVERTISE_IP={}", advertised.join(",")),
        "STUN_SERVERS=stun:stun.l.google.com:19302,stun:stun1.l.google.com:19302".into(),
        "CORS_ORIGIN=*".into(),
        format!("EXTERNAL_HOST=http://127.0.0.1:{server_port}"),
        "GRYT_IDENTITY_TIERS=account,local".into(),
        format!("SERVER_DISCOVERABLE={lan_discoverable}"),
        "VOICE_MAX_USERS=20".into(),
    ];
    std::fs::write(config_path(root, &id), lines.join("\n") + "\n")?;
    load_config(root, &id).ok_or_else(|| std::io::Error::other("config.env vanished"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PortRole {
    Server,
    Sfu,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortConflict {
    pub role: PortRole,
    pub port: u16,
    pub udp: bool,
}

pub fn check_ports_available(root: &Path, id: &str, pinned_sfu: Option<u16>, pinned_media: Option<u16>) -> Vec<PortConflict> {
    let path = config_path(root, id);
    let Ok(original) = std::fs::read_to_string(&path) else { return Vec::new() };
    let env = parse_env(&original);
    let server_port = port_in(&env, "PORT").unwrap_or(5000);
    let sfu_port = port_in(&env, "SFU_PORT").unwrap_or(5005);
    let raw_media = port_in(&env, "ICE_UDP_MUX_PORT");
    let (next_sfu, next_media) = (pinned_sfu.unwrap_or(sfu_port), pinned_media.unwrap_or(raw_media.unwrap_or(DEFAULT_MEDIA_PORT)));
    let mut raw = original.clone();
    if next_sfu != sfu_port {
        raw = set_env_value(&raw, "SFU_PORT", &next_sfu.to_string());
        raw = set_env_value(&raw, "SFU_WS_HOST", &format!("ws://127.0.0.1:{next_sfu}"));
    }
    if raw_media != Some(next_media) {
        raw = set_env_value(&raw, "ICE_UDP_MUX_PORT", &next_media.to_string());
    }
    raw = with_advertised_addresses(&raw, next_sfu, &advertised_addresses());
    if raw != original {
        let _ = std::fs::write(&path, &raw);
    }
    let mut out = Vec::new();
    if !port_is_free(server_port) {
        out.push(PortConflict { role: PortRole::Server, port: server_port, udp: false });
    }
    if pinned_sfu.is_none() && !port_is_free(next_sfu) {
        out.push(PortConflict { role: PortRole::Sfu, port: next_sfu, udp: false });
    }
    if pinned_media.is_none() && !udp_port_is_free(next_media) {
        out.push(PortConflict { role: PortRole::Media, port: next_media, udp: true });
    }
    out
}

pub fn describe_port_conflicts(conflicts: &[PortConflict]) -> String {
    let parts: Vec<String> = conflicts
        .iter()
        .map(|c| {
            let label = match c.role {
                PortRole::Server => "the server",
                PortRole::Sfu => "voice signalling",
                PortRole::Media => "voice and video",
            };
            format!("{} {} ({label})", if c.udp { "UDP" } else { "TCP" }, c.port)
        })
        .collect();
    let list = match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    format!("Something else on this machine is using {list}. Close it, or change the port under Open these ports in My servers.")
}

pub fn claim_sfu_local_ports(root: &Path, id: &str, running: Option<(u16, u16)>) -> Option<Config> {
    let current = load_config(root, id)?;
    let (control, metrics) = match running {
        Some(r) => r,
        None => {
            let avoid = [current.server_port, current.sfu_port];
            let control = find_friendly_port_from(current.control_port, &[avoid[0], avoid[1], current.metrics_port]).ok()?;
            (control, find_friendly_port_from(current.metrics_port, &[avoid[0], avoid[1], control]).ok()?)
        }
    };
    let raw = std::fs::read_to_string(&current.config_path).ok()?;
    let next = set_env_value(&set_env_value(&raw, "SFU_CONTROL_PORT", &control.to_string()), "SFU_METRICS_PORT", &metrics.to_string());
    if next == raw {
        return Some(current);
    }
    std::fs::write(&current.config_path, next).ok()?;
    load_config(root, id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

pub fn level_of(text: &str) -> LogLevel {
    let t = text.trim();
    let lower = t.to_lowercase();
    if t.starts_with(['✖', '✗', '✕']) || word_at(&lower, &["error"]) {
        return LogLevel::Error;
    }
    if t.starts_with('⚠') || word_at(&lower, &["warning", "warn"]) {
        return LogLevel::Warn;
    }
    if t.starts_with(['✔', '✓', 'ℹ']) || word_at(&lower, &["info"]) {
        return LogLevel::Info;
    }
    let has = |words: &[&str]| words.iter().any(|w| has_word(&lower, w));
    let eaddr = lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w.starts_with("eaddr"));
    if has(&["panic", "fatal", "error", "failed", "refused", "denied", "enoent"]) || eaddr || lower.contains("address already in use") || lower.contains("bind:") {
        return LogLevel::Error;
    }
    if has(&["warn", "warning", "deprecated", "retrying"]) {
        return LogLevel::Warn;
    }
    if has(&["debug", "trace", "verbose"]) {
        return LogLevel::Debug;
    }
    LogLevel::Info
}

fn word_at(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.starts_with(w) && !s[w.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

fn has_word(s: &str, word: &str) -> bool {
    let is_w = |c: char| c.is_ascii_alphanumeric() || c == '_';
    s.match_indices(word).any(|(i, _)| !s[..i].ends_with(is_w) && !s[i + word.len()..].starts_with(is_w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_slug_the_name() {
        assert_eq!(make_server_id("My Server", "a1b2c3"), "my-server-a1b2c3");
        assert_eq!(make_server_id("  ÆØÅ!!  ", "000000"), "server-000000");
        assert_eq!(make_server_id("The quick brown fox jumps over", "ffffff"), "the-quick-brown-fox-jump-ffffff");
    }

    #[test]
    fn env_values_replace_or_append() {
        assert_eq!(set_env_value("A=1\nB=2\n", "B", "3"), "A=1\nB=3\n");
        assert_eq!(set_env_value("A=1\n", "C", "x"), "A=1\nC=x\n");
        assert_eq!(set_env_value("AB=1\n", "A", "2"), "AB=1\nA=2\n");
        assert_eq!(parse_env("# c\nX=a=b\n  Y = 1 \n").get("X").map(String::as_str), Some("a=b"));
    }

    #[test]
    fn advertised_addresses_keep_the_deliberate_ones() {
        let raw = "SFU_PORT=5005\nSFU_PUBLIC_HOST=192.168.1.4:5005,voice.example.com:5005,203.0.113.9:5005\n";
        let out = parse_env(&with_advertised_addresses(raw, 5005, &["10.0.0.2".into()]));
        assert_eq!(out["EMBEDDED_SERVER_CUSTOM_ADDRESSES"], "voice.example.com,203.0.113.9");
        assert_eq!(out["SFU_PUBLIC_HOST"], "10.0.0.2:5005,voice.example.com:5005,203.0.113.9:5005");
        assert_eq!(out["ICE_ADVERTISE_IP"], "10.0.0.2,203.0.113.9");
        let none = parse_env(&with_advertised_addresses("EMBEDDED_SERVER_CUSTOM_ADDRESSES=0.0.0.0\n", 5005, &[]));
        assert_eq!((none["SFU_PUBLIC_HOST"].as_str(), none["ICE_ADVERTISE_IP"].as_str()), ("127.0.0.1:5005", ""));
    }

    #[test]
    fn ports_addresses_and_delete_edit_one_folder() {
        let root = std::env::temp_dir().join(format!("gryt-embedded-{}", random_hex(4)));
        let c = generate_config(&root, "Edit Me", false, None).unwrap();
        let other = generate_config(&root, "Keep Me", false, None).unwrap();
        let err = |r: Result<Option<Config>, String>| r.unwrap_err();
        assert_eq!(err(update_ports(&root, &c.id, 0, 5005, 3478)), "Ports must be whole numbers between 1 and 65535");
        assert_eq!(err(update_ports(&root, &c.id, 6000, 6000, 3478)), "The server and voice signalling cannot share a TCP port");
        assert_eq!(err(update_custom_advertised_addresses(&root, &c.id, &["0.0.0.0".into()])), ADDRESS_ERROR);
        assert_eq!(err(update_custom_advertised_addresses(&root, &c.id, &["voice.example.com:5005".into()])), ADDRESS_ERROR);
        let free = find_friendly_port_from(40000, &[]).unwrap();
        let moved = update_ports(&root, &c.id, free as i64, c.sfu_port as i64, c.media_port as i64).unwrap().unwrap();
        assert_eq!(moved.server_port, free);
        assert_eq!(parse_env(&std::fs::read_to_string(&c.config_path).unwrap())["EXTERNAL_HOST"], format!("http://127.0.0.1:{free}"));
        let said = update_custom_advertised_addresses(&root, &c.id, &[" voice.example.com ".into(), "voice.example.com".into(), "203.0.113.9".into()]).unwrap().unwrap();
        assert_eq!(said.custom_advertised_addresses, ["voice.example.com", "203.0.113.9"]);
        delete_server_files(&root, "..");
        delete_server_files(&root, "");
        assert_eq!(list_server_ids(&root).len(), 2);
        delete_server_files(&root, &c.id);
        assert_eq!(list_server_ids(&root), [other.id.clone()]);
        assert!(!c.config_path.exists() && other.config_path.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn every_real_interface_is_advertised_private_first() {
        let f = |n: &str, ip: &str| (n.to_string(), ip.to_string());
        let found = [f("utun4", "10.9.0.2"), f("en0", "203.0.113.5"), f("en1", "192.168.1.4"), f("docker0", "172.17.0.1"), f("tailscale0", "100.64.0.3"), f("en2", "169.254.1.1"), f("en3", "192.168.1.4"), f("eth0", "10.0.0.7")];
        assert_eq!(pick_addresses(&found), ["192.168.1.4", "10.0.0.7", "203.0.113.5"]);
        assert!(interface_addresses().iter().all(|(_, ip)| ip != "127.0.0.1"));
    }

    #[test]
    fn an_adapter_counts_only_when_up_and_not_loopback() {
        let ips = ["192.168.1.4".parse().unwrap(), "10.0.0.7".parse().unwrap()];
        assert_eq!(adapter_addresses("Wi-Fi", true, 71, &ips), [("Wi-Fi".to_string(), "192.168.1.4".to_string()), ("Wi-Fi".to_string(), "10.0.0.7".to_string())]);
        assert!(adapter_addresses("Ethernet", false, 6, &ips).is_empty());
        assert!(adapter_addresses("Loopback Pseudo-Interface 1", true, 24, &["127.0.0.1".parse().unwrap()]).is_empty());
    }

    #[test]
    fn conflicts_read_as_one_sentence() {
        let c = |role, port, udp| PortConflict { role, port, udp };
        assert_eq!(
            describe_port_conflicts(&[c(PortRole::Server, 5000, false), c(PortRole::Sfu, 5005, false), c(PortRole::Media, 3478, true)]),
            "Something else on this machine is using TCP 5000 (the server), TCP 5005 (voice signalling) and UDP 3478 (voice and video). Close it, or change the port under Open these ports in My servers."
        );
    }

    #[test]
    fn levels_from_the_text() {
        assert_eq!(level_of("✖ boom"), LogLevel::Error);
        assert_eq!(level_of("Error: listen EADDRINUSE"), LogLevel::Error);
        assert_eq!(level_of("bind: address already in use"), LogLevel::Error);
        assert_eq!(level_of("WARN slow"), LogLevel::Warn);
        assert_eq!(level_of("retrying in 5s"), LogLevel::Warn);
        assert_eq!(level_of("gryt-server listening on 0.0.0.0:5000"), LogLevel::Info);
        assert_eq!(level_of("errors=0"), LogLevel::Info);
        assert_eq!(level_of("debug: x"), LogLevel::Debug);
    }

    #[test]
    fn a_generated_config_loads_back() {
        let root = std::env::temp_dir().join(format!("gryt-embedded-{}", random_hex(4)));
        let c = generate_config(&root, "Test Server", false, None).unwrap();
        assert!(c.id.starts_with("test-server-") && c.data_dir.is_dir());
        let env = parse_env(&std::fs::read_to_string(&c.config_path).unwrap());
        assert_eq!((env["SERVER_NAME"].as_str(), env["SERVER_DISCOVERABLE"].as_str(), env["JWT_SECRET"].len()), ("Test Server", "false", 64));
        assert_eq!(list_server_ids(&root), [c.id.clone()]);
        let second = generate_config(&root, "Two", true, None).unwrap();
        assert_eq!((second.sfu_port, second.media_port), (c.sfu_port, c.media_port));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
