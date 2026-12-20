use std::net::{ToSocketAddrs, UdpSocket};
use std::time::Duration;

pub const DEFAULT_STUN_SERVER: &str = "stun.l.google.com:19302";

pub fn lookup_disabled() -> bool {
    std::env::var("GRYT_NO_PUBLIC_LOOKUP").is_ok_and(|v| !v.trim().is_empty())
}

pub fn public_address(server: &str, limit: Duration) -> Result<String, String> {
    if let Some((ip, _)) = crate::create::local_addresses().into_iter().find(|(ip, _)| {
        ip.parse::<std::net::Ipv4Addr>().is_ok_and(|a| !a.is_private())
    }) {
        return Ok(ip);
    }
    if lookup_disabled() {
        return Err("public address lookup is turned off".into());
    }
    binding(server, true, limit).or_else(|_| binding(server, false, limit))
}

fn binding(server: &str, v4_only: bool, limit: Duration) -> Result<String, String> {
    const MAGIC: u32 = 0x2112_A442;
    let addr = server
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find(|a| !v4_only || a.is_ipv4())
        .ok_or("no address for the STUN server")?;
    let socket = UdpSocket::bind(if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).map_err(|e| e.to_string())?;
    socket.connect(addr).map_err(|e| e.to_string())?;
    socket.set_read_timeout(Some(limit)).map_err(|e| e.to_string())?;
    let mut request = [0u8; 20];
    request[0..2].copy_from_slice(&1u16.to_be_bytes());
    request[4..8].copy_from_slice(&MAGIC.to_be_bytes());
    getrandom::fill(&mut request[8..20]).map_err(|e| e.to_string())?;
    socket.send(&request).map_err(|e| e.to_string())?;
    let mut reply = [0u8; 1024];
    let n = socket.recv(&mut reply).map_err(|e| e.to_string())?;
    if n < 20 || reply[0..2] != [0x01, 0x01] {
        return Err("not a STUN binding response".into());
    }
    if reply[8..20] != request[8..20] {
        return Err("STUN response does not match the request".into());
    }
    let mut body = &reply[20..n];
    while body.len() >= 4 {
        let kind = u16::from_be_bytes([body[0], body[1]]);
        let len = u16::from_be_bytes([body[2], body[3]]) as usize;
        if 4 + len > body.len() {
            return Err("truncated STUN attribute".into());
        }
        let value = &body[4..4 + len];
        if kind == 0x0020 && value.len() >= 8 {
            match value[1] {
                1 => {
                    let raw = u32::from_be_bytes([value[4], value[5], value[6], value[7]]) ^ MAGIC;
                    return Ok(std::net::Ipv4Addr::from(raw).to_string());
                }
                2 if value.len() < 20 => return Err("truncated IPv6 mapped address".into()),
                2 => {
                    let mut ip = [0u8; 16];
                    for i in 0..16 {
                        ip[i] = value[4 + i] ^ request[4 + i];
                    }
                    return Ok(std::net::Ipv6Addr::from(ip).to_string());
                }
                _ => {}
            }
        }
        body = body.get((4 + len).div_ceil(4) * 4..).unwrap_or_default();
    }
    Err("STUN response carried no mapped address".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpadded_last_attribute_is_not_a_panic() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let mut req = [0u8; 20];
            let (_, from) = server.recv_from(&mut req).unwrap();
            let mut reply = vec![0x01, 0x01, 0, 9];
            reply.extend_from_slice(&req[4..20]);
            reply.extend_from_slice(&[0x80, 0x22, 0, 5, b'a', b'b', b'c', b'd', b'e']);
            server.send_to(&reply, from).unwrap();
        });
        assert_eq!(binding(&addr, true, Duration::from_secs(2)), Err("STUN response carried no mapped address".into()));
    }
}
