use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

const HOLD_MS: u64 = 5000;

static SENDING: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
static CHOSEN: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
static LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static UNTIL: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static LOWERED: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];

pub struct Strain {
    pub kbps: u32,
    pub chosen: u32,
    pub loss: u8,
    pub lowered: Option<u32>,
}

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn note(track: u8, kbps: u32, chosen: u32, viewer_loss: f64) {
    let t = track as usize;
    if t >= 64 {
        return;
    }
    SENDING[t].store(kbps, Ordering::Relaxed);
    CHOSEN[t].store(chosen, Ordering::Relaxed);
    if gryt_core::video_rate::strained(kbps as f64, chosen as f64, viewer_loss) || LOWERED[t].load(Ordering::Relaxed) != 0 {
        let now = now_ms();
        let pct = (viewer_loss * 100.0).round().min(100.0) as u8;
        if now < UNTIL[t].load(Ordering::Relaxed) {
            LOSS[t].fetch_max(pct, Ordering::Relaxed);
        } else {
            LOSS[t].store(pct, Ordering::Relaxed);
        }
        UNTIL[t].store(now + HOLD_MS, Ordering::Relaxed);
    }
}

pub fn lowered(track: u8, height: u32) {
    if let Some(l) = LOWERED.get(track as usize) {
        l.store(height, Ordering::Relaxed);
    }
}

pub fn clear(track: u8) {
    if let (Some(until), Some(l)) = (UNTIL.get(track as usize), LOWERED.get(track as usize)) {
        until.store(0, Ordering::Relaxed);
        l.store(0, Ordering::Relaxed);
    }
}

pub fn strain(track: u8) -> Option<Strain> {
    let t = track as usize;
    (t < 64 && now_ms() < UNTIL[t].load(Ordering::Relaxed)).then(|| Strain {
        kbps: SENDING[t].load(Ordering::Relaxed),
        chosen: CHOSEN[t].load(Ordering::Relaxed),
        loss: LOSS[t].load(Ordering::Relaxed),
        lowered: Some(LOWERED[t].load(Ordering::Relaxed)).filter(|h| *h > 0),
    })
}

#[cfg(windows)]
pub fn sending(track: u8) -> u32 {
    SENDING.get(track as usize).map_or(0, |s| s.load(Ordering::Relaxed))
}
