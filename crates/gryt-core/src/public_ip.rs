use std::net::{IpAddr, Ipv4Addr};

// Whether an address is out on the internet, rather than this machine, its network or a cloud's metadata service.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => {
            let g = v6.segments();
            let v4 = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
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
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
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
    #[test]
    fn private_networks_are_not_public_however_they_are_written() {
        let public = |s: &str| super::is_public(s.parse().unwrap());
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "::ffff:192.168.1.1", "64:ff9b::a00:1", "2002:c0a8:101::", "fe80::1", "fd00:ec2::254"] {
            assert!(!public(ip), "{ip}");
        }
        for ip in ["1.1.1.1", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(public(ip), "{ip}");
        }
    }
}
