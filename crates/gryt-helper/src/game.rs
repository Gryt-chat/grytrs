use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::discord_ipc::{ActivityEvent, Connection};

use crate::duplex::Duplex;

const DRAIN: Duration = Duration::from_secs(1);
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);

pub fn serve_game(mut stream: Box<dyn Duplex>, stop: &AtomicBool, on_event: &dyn Fn(&ActivityEvent)) {
    let mut conn = Connection::new(CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1);
    let mut buf = [0u8; 4096];
    'read: while !stop.load(Ordering::Relaxed) {
        let n = match stream.read_some(&mut buf, Duration::from_millis(500)) {
            Ok(Some(0)) | Err(_) => break,
            Ok(None) => continue,
            Ok(Some(n)) => n,
        };
        let step = conn.feed(&buf[..n]);
        for w in &step.writes {
            if stream.write_all(w).is_err() {
                break 'read;
            }
        }
        step.events.iter().for_each(on_event);
        if step.end {
            let deadline = Instant::now() + DRAIN;
            while !stop.load(Ordering::Relaxed) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                if let Ok(Some(0)) | Err(_) = stream.read_some(&mut buf, left.min(Duration::from_millis(500))) {
                    break;
                }
            }
            break;
        }
    }
    stream.shutdown();
    if let Some(event) = conn.finish() {
        on_event(&event);
    }
}
