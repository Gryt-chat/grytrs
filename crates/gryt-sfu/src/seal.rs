//! `internal/audiotransport/seal.go`: session u32, counter u32, the clear part as associated data,
//! the payload under ChaCha20-Poly1305, a 16-byte tag. The client's half is gryt-core's video_seal.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};

pub const PREFIX: usize = 8;
pub const TAG: usize = 16;
pub const TO_SFU: u8 = 0;
pub const FROM_SFU: u8 = 1;

/// The direction, three zero bytes, then the counter as a u64; a counter never repeats under one key.
fn nonce(dir: u8, counter: u32) -> Nonce {
    let mut n = [0u8; 12];
    n[0] = dir;
    n[8..].copy_from_slice(&counter.to_be_bytes());
    Nonce::assume_unique_for_key(n)
}

pub fn key(raw: &[u8; 32]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, raw).expect("a 32-byte key"))
}

pub fn seal(key: &LessSafeKey, dir: u8, session: u32, counter: u32, clear: &[u8], secret: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(PREFIX + clear.len() + secret.len() + TAG);
    out.extend_from_slice(&session.to_be_bytes());
    out.extend_from_slice(&counter.to_be_bytes());
    out.extend_from_slice(clear);
    let mut body = secret.to_vec();
    let tag = key.seal_in_place_separate_tag(nonce(dir, counter), Aad::from(&out[..]), &mut body).expect("any datagram's length");
    out.extend_from_slice(&body);
    out.extend_from_slice(tag.as_ref());
    out
}

/// Refuses a counter it has seen, or one more than 64 behind the newest, as seal.c does.
#[derive(Default)]
pub struct Replay {
    top: u32,
    seen: u64,
    started: bool,
}

impl Replay {
    /// Above every counter seen so far: the only kind of packet that may move a session's address.
    pub fn newest(&self, c: u32) -> bool {
        !self.started || c > self.top
    }

    fn fresh(&self, c: u32) -> bool {
        if !self.started || c > self.top {
            return true;
        }
        let back = self.top - c;
        back < 64 && (self.seen >> back) & 1 == 0
    }

    fn mark(&mut self, c: u32) {
        if !self.started {
            (self.started, self.top, self.seen) = (true, c, 1);
        } else if c > self.top {
            let shift = c - self.top;
            self.seen = if shift >= 64 { 1 } else { (self.seen << shift) | 1 };
            self.top = c;
        } else {
            self.seen |= 1 << (self.top - c);
        }
    }
}

/// Checks the tag, then the replay window, which only a genuine packet may move: (clear, payload).
pub fn open(key: &LessSafeKey, dir: u8, b: &[u8], clear_len: usize, r: &mut Replay) -> Option<(Vec<u8>, Vec<u8>)> {
    let ad = PREFIX + clear_len;
    if b.len() < ad + TAG {
        return None;
    }
    let counter = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    if !r.fresh(counter) {
        return None;
    }
    let mut body = b[ad..].to_vec();
    let secret = key.open_in_place(nonce(dir, counter), Aad::from(&b[..ad]), &mut body).ok()?.to_vec();
    r.mark(counter);
    Some((b[PREFIX..ad].to_vec(), secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_its_own_and_refuses_replays_forgeries_and_old_counters() {
        let k = key(&[7; 32]);
        let mut r = Replay::default();
        let p = seal(&k, TO_SFU, 9, 100, b"hdr", b"opus");
        assert_eq!(open(&k, TO_SFU, &p, 3, &mut r), Some((b"hdr".to_vec(), b"opus".to_vec())));
        assert_eq!(open(&k, TO_SFU, &p, 3, &mut r), None);
        assert_eq!(open(&k, FROM_SFU, &seal(&k, TO_SFU, 9, 101, b"hdr", b"x"), 3, &mut r), None);
        let mut forged = seal(&k, TO_SFU, 9, 102, b"hdr", b"x");
        forged[8] ^= 1;
        assert_eq!(open(&k, TO_SFU, &forged, 3, &mut r), None);
        assert!(open(&k, TO_SFU, &seal(&k, TO_SFU, 9, 99, b"hdr", b"x"), 3, &mut r).is_some());
        assert!(open(&k, TO_SFU, &seal(&k, TO_SFU, 9, 200, b"hdr", b"x"), 3, &mut r).is_some());
        assert!(open(&k, TO_SFU, &seal(&k, TO_SFU, 9, 136, b"hdr", b"x"), 3, &mut r).is_none());
        assert!(open(&k, TO_SFU, &seal(&k, TO_SFU, 9, 137, b"hdr", b"x"), 3, &mut r).is_some());
    }
}
