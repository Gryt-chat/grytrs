use std::path::PathBuf;

use crate::config::{self, Profile, Store, go_quote};
use crate::env::SFU_PORT;

#[derive(Default)]
pub struct Options {
    pub name: String,
    pub host: String,
    pub port: i64,
    pub security: String,
    pub voice_seats: i64,
    pub proxy_hops: i64,
    pub domains: Vec<String>,
    pub lan: bool,
    pub yes: bool,
}

const USAGE: &str = "usage: gryt create --name <name> [flags] --yes
  --host <address>       Bind address (default 0.0.0.0)
  --port <n>             Port exposed by Docker (default: the first free one)
  --security <level>     strict, balanced (default) or community
  --voice-seats <n>      0 means no limit (default)
  --proxy-hops <n>       Trusted reverse-proxy hops (default 0)
  --domain <ws(s)://...> An address people connect through, beyond this machine's own; repeatable
  --lan                  Also advertise this machine's LAN addresses
  --yes                  Write it. Without this flag, create only previews what it would do";

pub fn run_cli(store: &Store, args: &[String]) -> i32 {
    let mut opts = Options { host: "0.0.0.0".into(), ..Default::default() };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().unwrap_or_default();
        match arg.as_str() {
            "--help" | "-h" => {
                eprintln!("{USAGE}");
                return 0;
            }
            "--yes" | "-y" => opts.yes = true,
            "--name" => opts.name = value(),
            "--host" => opts.host = value(),
            "--port" => opts.port = atoi_or_usage(&value()),
            "--security" => opts.security = value(),
            "--voice-seats" => opts.voice_seats = atoi_or_usage(&value()),
            "--proxy-hops" => opts.proxy_hops = atoi_or_usage(&value()),
            "--domain" => opts.domains.extend(value().split(',').map(String::from)),
            "--lan" => opts.lan = true,
            _ => {
                eprintln!("{USAGE}");
                return 1;
            }
        }
    }
    match run(store, &opts) {
        Ok(_) => 0,
        Err(None) => 1,
        Err(Some(e)) => {
            eprintln!("gryt: {e}");
            1
        }
    }
}

/// fmt.Sscanf("%d"): leading spaces, a sign and digits, with anything after them ignored.
fn atoi_or_usage(value: &str) -> i64 {
    let s = value.trim_start();
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.parse::<i64>() {
        Ok(n) => sign * n,
        Err(_) => crate::fatal(format!("{} is not a number", go_quote(value))),
    }
}

/// Err(None) is the preview: printed, nothing written, exit 1 with nothing on stderr.
pub fn run(store: &Store, opts: &Options) -> Result<Profile, Option<String>> {
    let profiles = store.list().map_err(Some)?;
    if let Some(existing) = profiles.iter().find(|p| p.id == config::slug(&opts.name)) {
        let id = &existing.id;
        return Err(Some(format!(
            "server {} already exists. Run gryt remove {id} first, or choose a different name",
            go_quote(id)
        )));
    }
    let mut profile = build(&profiles, opts).map_err(Some)?;

    println!("{} ({})", profile.name, profile.id);
    println!("  listening on {}", profile.address());
    let seats = if profile.voice_max_users == 0 { "unlimited".into() } else { profile.voice_max_users.to_string() };
    println!("  security: {}, voice seats: {seats}, proxy hops: {}", profile.security, profile.trusted_proxy_hops);
    println!("  reachable at: {}", profile.sfu_web_socket_url);
    if !opts.yes {
        println!("\nNothing created. Re-run with --yes to write it.");
        return Err(None);
    }

    store.save(&mut profile).map_err(Some)?;
    store.write_env(&profile).map_err(Some)?;
    store.write_compose(&profile).map_err(Some)?;
    println!("\nCreated {}. gryt start {} brings it up.", profile.name, profile.id);
    Ok(profile)
}

fn build(existing: &[Profile], opts: &Options) -> Result<Profile, String> {
    if opts.name.trim().is_empty() {
        return Err("enter a server name (--name)".into());
    }
    let mut profile = Profile::new(&opts.name);
    if !opts.host.is_empty() {
        profile.host = opts.host.clone();
    }
    let mut taken = config::ports_in_use(existing);
    profile.port = config::free_port(&taken) as i64;
    if opts.port != 0 {
        profile.port = opts.port;
    }
    taken.push(profile.port);
    profile.admin_port = config::free_admin_port(&taken) as i64;
    if !opts.security.is_empty() {
        profile.security = opts.security.clone();
    }
    if opts.voice_seats != 0 {
        profile.voice_max_users = opts.voice_seats;
    }
    profile.trusted_proxy_hops = opts.proxy_hops;

    let mut endpoints = vec![format!("ws://localhost:{SFU_PORT}")];
    if opts.lan {
        endpoints.extend(local_ipv4().iter().map(|ip| format!("ws://{ip}:{SFU_PORT}")));
    }
    for domain in &opts.domains {
        let domain = domain.trim();
        if domain.is_empty() {
            continue;
        }
        if !domain.starts_with("ws://") && !domain.starts_with("wss://") {
            return Err(format!("--domain {} must start with ws:// or wss://", go_quote(domain)));
        }
        endpoints.push(domain.into());
    }
    profile.sfu_web_socket_url = endpoints.join(",");
    profile.validate()?;
    Ok(profile)
}

fn quote_env(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".into();
    }
    if !value.contains([' ', '#', '"', '\'', '\\', '\n', '\r']) {
        return value.into();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r");
    format!("\"{escaped}\"")
}

impl Store {
    pub fn write_env(&self, profile: &Profile) -> Result<PathBuf, String> {
        profile.validate()?;
        let settings = self.settings(profile)?;
        let dir = self.server_dir(&profile.id);
        config::mkdir_private(&dir).map_err(|e| e.to_string())?;
        let mut out = String::from("# Managed by gryt. Edit through the TUI to preserve validation.\n");
        for s in settings {
            out += &format!("{}={}\n", s.key, quote_env(&s.value));
        }
        let path = dir.join(".env");
        config::write_private(&path, out.as_bytes()).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn write_compose(&self, profile: &Profile) -> Result<PathBuf, String> {
        let dir = self.server_dir(&profile.id);
        config::mkdir_private(&dir).map_err(|e| e.to_string())?;
        let mut worker_env = String::new();
        for s in self.settings(profile)? {
            if s.key == "DATA_DIR" || s.key == "STORAGE_BACKEND" || s.key.starts_with("S3_") {
                worker_env += &format!("      {}: {}\n", s.key, go_quote(&s.value.replace('$', "$$")));
            }
        }
        let mut admin = String::from("# Managed by gryt. The management API token, kept out of .env on purpose.\n");
        if !profile.admin_token.is_empty() {
            admin += &format!("GRYT_ADMIN_TOKEN={}\n", quote_env(&profile.admin_token));
        }
        let admin_path = dir.join("admin.env");
        config::write_private(&admin_path, admin.as_bytes()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::fs::set_permissions(&admin_path, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .map_err(|e| e.to_string())?;

        let content = include_str!("compose.yaml")
            .replace("{tag}", self.preferences().image_tag())
            .replace("{id}", &profile.id)
            .replace("{host}", &profile.host)
            .replace("{admin_port}", &profile.admin_port.to_string())
            .replace("{port}", &profile.port.to_string())
            .replace("{worker_env}", &worker_env);
        let path = dir.join("compose.yaml");
        config::write_private(&path, content.as_bytes()).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

pub fn local_ipv4() -> Vec<String> {
    local_addresses().into_iter().map(|(ip, _)| ip).collect()
}

const VIRTUAL: [&str; 14] =
    ["bridge", "vmnet", "utun", "awdl", "llw", "ap", "anpi", "docker", "br-", "veth", "virbr", "tun", "tap", "cni"];

/// config.LocalAddresses: IPv4 on up, non-loopback, non-virtual interfaces, sorted as strings,
/// each with Go's label.
#[cfg(unix)]
pub fn local_addresses() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills a list we only read and then free once.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return found;
        }
        let mut cur = head;
        while !cur.is_null() {
            let ifa = &*cur;
            cur = ifa.ifa_next;
            let flags = ifa.ifa_flags as libc::c_int;
            if ifa.ifa_addr.is_null() || flags & libc::IFF_UP == 0 || flags & libc::IFF_LOOPBACK != 0 {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy();
            if (*ifa.ifa_addr).sa_family as libc::c_int != libc::AF_INET {
                continue;
            }
            let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
            push_address(&mut found, &name, "", std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)));
        }
        libc::freeifaddrs(head);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

const WINDOWS_VIRTUAL: [&str; 3] = ["vethernet", "tailscale", "hyper-v"];

fn push_address(found: &mut Vec<(String, String)>, name: &str, description: &str, ip: std::net::Ipv4Addr) {
    let lower = format!("{name}\n{description}").to_lowercase();
    let cgnat = ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64;
    if VIRTUAL.iter().any(|p| name.starts_with(p)) || WINDOWS_VIRTUAL.iter().any(|p| lower.contains(p)) || cgnat || ip.is_loopback() || ip.is_link_local() {
        return;
    }
    let reach = if ip.is_private() { "local network" } else { "reachable from the internet" };
    found.push((ip.to_string(), format!("{name}, {reach}")));
}

/// The same list through GetAdaptersAddresses. Untested on a real machine: needs the Windows PC.
#[cfg(windows)]
pub fn local_addresses() -> Vec<(String, String)> {
    use windows_sys::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let mut found = Vec::new();
    // u64 words keep the buffer aligned for the adapter structs.
    let mut size = 16384u32;
    let mut buf = vec![0u64; size as usize / 8];
    for _ in 0..4 {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        // SAFETY: buf is at least `size` bytes, and the list it receives is only read while buf lives.
        let rc = unsafe { GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null(), buf.as_mut_ptr().cast(), &mut size) };
        if rc == ERROR_BUFFER_OVERFLOW {
            buf = vec![0u64; size as usize / 8 + 1];
            continue;
        }
        if rc != 0 {
            break;
        }
        // SAFETY: GetAdaptersAddresses linked these structs inside buf; every pointer is null or points into it.
        unsafe {
            let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            while !cur.is_null() {
                let ad = &*cur;
                cur = ad.Next;
                if ad.OperStatus != IfOperStatusUp || ad.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                    continue;
                }
                let name = if ad.FriendlyName.is_null() {
                    String::new()
                } else {
                    let len = (0..).take_while(|&i| *ad.FriendlyName.add(i) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(ad.FriendlyName, len))
                };
                let description = if ad.Description.is_null() {
                    String::new()
                } else {
                    let len = (0..).take_while(|&i| *ad.Description.add(i) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(ad.Description, len))
                };
                let mut u = ad.FirstUnicastAddress;
                while !u.is_null() {
                    let ua = &*u;
                    u = ua.Next;
                    let sa = ua.Address.lpSockaddr;
                    if sa.is_null() || (*sa).sa_family != AF_INET {
                        continue;
                    }
                    let sin = &*sa.cast::<SOCKADDR_IN>();
                    push_address(&mut found, &name, &description, std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr)));
                }
            }
        }
        break;
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[cfg(not(any(unix, windows)))]
pub fn local_addresses() -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_env_matches_go() {
        assert_eq!(quote_env(""), "\"\"");
        assert_eq!(quote_env("abc+/="), "abc+/=");
        assert_eq!(quote_env("a b\"c\\\n"), "\"a b\\\"c\\\\\\n\"");
    }

    #[test]
    fn windows_virtual_adapters_are_skipped() {
        let ip = |s: &str| s.parse().unwrap();
        let mut found = Vec::new();
        push_address(&mut found, "Tailscale", "Tailscale Tunnel", ip("100.96.1.2"));
        push_address(&mut found, "Ethernet 2", "Tailscale Tunnel", ip("192.168.1.9"));
        push_address(&mut found, "vEthernet (WSL (Hyper-V firewall))", "Hyper-V Virtual Ethernet Adapter", ip("172.31.0.1"));
        push_address(&mut found, "Ethernet 3", "Hyper-V Virtual Ethernet Adapter #2", ip("172.20.0.1"));
        push_address(&mut found, "Ethernet", "Intel(R) Ethernet", ip("100.64.0.5"));
        assert!(found.is_empty());
        push_address(&mut found, "Ethernet", "Intel(R) Ethernet", ip("192.168.1.20"));
        push_address(&mut found, "Wi-Fi", "Intel(R) Wi-Fi", ip("100.128.0.1"));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn sscanf_numbers() {
        assert_eq!(atoi_or_usage(" 12abc"), 12);
        assert_eq!(atoi_or_usage("-3"), -3);
        assert_eq!(atoi_or_usage("+7"), 7);
    }
}
