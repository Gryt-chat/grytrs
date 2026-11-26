//! Who a socket is from: `config/clientAddress.ts` and `utils/isPrivateIp.ts`.

/// The x-forwarded-for chain, oldest claim first.
fn chain(forwarded: &str) -> Vec<&str> {
    forwarded.split(',').map(crate::js::trim).filter(|s| !s.is_empty()).collect()
}

/// `resolveClientIp`: counted from the right, since `[0]` is whatever the client claimed.
pub fn client_ip(socket: &str, forwarded: &str, hops: usize) -> String {
    if hops == 0 {
        return socket.into();
    }
    let c = chain(forwarded);
    c.len().checked_sub(hops).map_or(socket.into(), |i| c[i].into())
}

/// `addressIsOwn`: with no trusted proxy, a forwarded header means the address is the proxy's.
pub fn is_own(forwarded: &str, hops: usize) -> bool {
    hops > 0 || chain(forwarded).is_empty()
}

fn private_v4(ip: &str) -> bool {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let mut n: u32 = 0;
    for p in parts {
        // `Number(p)`: "" is 0 and " 1" is 1, but "1.5" and "x" aren't octets.
        let t = crate::js::trim(p);
        let Some(o) = (if t.is_empty() { Some(0) } else { t.parse::<u32>().ok().filter(|_| t.bytes().all(|b| b.is_ascii_digit())) }).filter(|o| *o <= 255) else { return false };
        n = (n << 8) | o;
    }
    [(0x0a00_0000, 0xff00_0000), (0xac10_0000, 0xfff0_0000), (0xc0a8_0000, 0xffff_0000), (0x7f00_0000, 0xff00_0000), (0xa9fe_0000, 0xffff_0000)]
        .iter()
        .any(|(prefix, mask)| n & mask == *prefix)
}

/// `isPrivateIp`.
pub fn is_private(raw: &str) -> bool {
    let ip = crate::js::trim(raw);
    if ip.is_empty() || ip == "unknown" {
        return false;
    }
    let lower = ip.to_lowercase();
    if let Some(v4) = lower.strip_prefix("::ffff:").filter(|v| v.split('.').count() == 4 && v.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))) {
        return private_v4(v4);
    }
    if ip.contains(':') {
        return lower == "::1" || lower.starts_with("fe80") || lower.starts_with("fc") || lower.starts_with("fd");
    }
    private_v4(ip)
}

/// `isPublicAddress`, for outbound fetches. An address with a zone, or one that embeds an IPv4
/// address (mapped, compatible, NAT64, 6to4), is judged by that rule.
pub fn is_public(raw: &str) -> bool {
    if raw.contains('%') {
        return false;
    }
    match raw.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => public_v4(v4),
        Ok(std::net::IpAddr::V6(v6)) => {
            let g = v6.segments();
            let v4 = |hi: u16, lo: u16| std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
            if g[..5].iter().all(|x| *x == 0) && (g[5] == 0xffff || g[5] == 0) {
                return public_v4(v4(g[6], g[7]));
            }
            if g[0] == 0x64 && g[1] == 0xff9b && g[2..6].iter().all(|x| *x == 0) {
                return public_v4(v4(g[6], g[7]));
            }
            if g[0] == 0x2002 {
                return public_v4(v4(g[1], g[2]));
            }
            (g[0] & 0xe000) == 0x2000 && !(g[0] == 0x2001 && g[1] < 0x200) && !(g[0] == 0x2001 && g[1] == 0xdb8) && !(g[0] == 0x3fff && g[1] < 0x1000)
        }
        Err(_) => false,
    }
}

fn public_v4(ip: std::net::Ipv4Addr) -> bool {
    const BLOCKED: [(u32, u32); 15] = [
        (0x0000_0000, 8), (0x0a00_0000, 8), (0x6440_0000, 10), (0x7f00_0000, 8), (0xa9fe_0000, 16),
        (0xac10_0000, 12), (0xc000_0000, 24), (0xc000_0200, 24), (0xc058_6300, 24), (0xc0a8_0000, 16),
        (0xc612_0000, 15), (0xc633_6400, 24), (0xcb00_7100, 24), (0xe000_0000, 4), (0xf000_0000, 4),
    ];
    let n = u32::from(ip);
    !BLOCKED.iter().any(|(net, bits)| n >> (32 - bits) == net >> (32 - bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(client_ip("10.0.0.1", "1.1.1.1, 2.2.2.2", 0), "10.0.0.1");
        assert_eq!(client_ip("10.0.0.1", "1.1.1.1, 2.2.2.2", 1), "2.2.2.2");
        assert_eq!(client_ip("10.0.0.1", "1.1.1.1, 2.2.2.2", 2), "1.1.1.1");
        assert_eq!(client_ip("10.0.0.1", "1.1.1.1", 3), "10.0.0.1");
        assert!(is_own("", 0) && !is_own("1.1.1.1", 0) && is_own("1.1.1.1", 1));
        for ip in ["10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "127.0.0.1", "169.254.1.1", "::1", "fe80::1", "fd00::1", "::ffff:192.168.0.4", "::FFFF:10.0.0.1"] {
            assert!(is_private(ip), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "unknown", "", "::ffff:8.8.8.8", "2001:db8::1", "1.2.3", "300.1.1.1", "1.2.3.x"] {
            assert!(!is_private(ip), "{ip}");
        }
    }
}
