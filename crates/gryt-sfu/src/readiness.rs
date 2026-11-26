//! `internal/readiness/udp.go`: `/health` says starting until a STUN binding has come back, or
//! at once when STUN is off. After eight tries it says ready anyway.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static READY: AtomicBool = AtomicBool::new(false);

pub fn is_ready() -> bool {
    READY.load(Ordering::Relaxed)
}

async fn binding(server: &str) -> bool {
    let probe = async {
        let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
        sock.connect(server).await.ok()?;
        let mut req = [0u8; 20];
        req[1] = 0x01;
        req[4..8].copy_from_slice(&[0x21, 0x12, 0xa4, 0x42]);
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut req[8..20]);
        sock.send(&req).await.ok()?;
        let mut buf = [0u8; 1500];
        let n = sock.recv(&mut buf).await.ok()?;
        // A binding success response, for the same transaction.
        (n >= 20 && buf[0] == 0x01 && buf[1] == 0x01 && buf[8..20] == req[8..20]).then_some(())
    };
    matches!(tokio::time::timeout(Duration::from_secs(3), probe).await, Ok(Some(())))
}

pub fn verify(stun_servers: &[String], disable_stun: bool) {
    if disable_stun || stun_servers.is_empty() {
        eprintln!("🧊 UDP readiness: STUN disabled or no servers configured — ready immediately");
        READY.store(true, Ordering::Relaxed);
        return;
    }
    let servers = stun_servers.to_vec();
    tokio::spawn(async move {
        let mut delay = Duration::from_secs(1);
        for attempt in 1..=8 {
            for raw in &servers {
                if binding(raw.strip_prefix("stun:").unwrap_or(raw)).await {
                    eprintln!("✅ UDP readiness verified via STUN ({raw}) on attempt {attempt}");
                    READY.store(true, Ordering::Relaxed);
                    return;
                }
            }
            if attempt < 8 {
                eprintln!("⚠️  UDP readiness: STUN probe failed (attempt {attempt}/8), retrying in {}s", delay.as_secs());
                tokio::time::sleep(delay).await;
                if delay < Duration::from_secs(5) {
                    delay *= 2;
                }
            }
        }
        eprintln!("⚠️  UDP readiness: could not verify after 8 attempts — proceeding anyway");
        READY.store(true, Ordering::Relaxed);
    });
}
