//! The plain UDP session's seal, as the SFU's seal.go and @gryt/voice's seal.c have it: session u32,
//! counter u32, the clear header as associated data, the payload under ChaCha20-Poly1305, a 16-byte tag.

use base64::Engine;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};

pub const PREFIX: usize = 8;
pub const TAG: usize = 16;
pub const TO_SFU: u8 = 0;
pub const FROM_SFU: u8 = 1;

/// The direction, three zero bytes, then the counter as a u64.
fn nonce(dir: u8, counter: u32) -> Nonce {
    let mut n = [0u8; 12];
    n[0] = dir;
    n[8..].copy_from_slice(&counter.to_be_bytes());
    Nonce::assume_unique_for_key(n)
}

pub struct Session {
    key: LessSafeKey,
    session: u32,
    counter: u32,
    replay: Replay,
}

impl Session {
    /// The offer's session id and base64 key.
    pub fn new(session: u32, key_b64: &str) -> Option<Session> {
        let raw = base64::engine::general_purpose::STANDARD.decode(key_b64).ok()?;
        let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &raw).ok()?);
        Some(Session { key, session, counter: 0, replay: Replay::default() })
    }

    /// One datagram to the SFU. None once the counter runs out, when the session needs a new offer.
    pub fn seal(&mut self, clear: &[u8], secret: &[u8]) -> Option<Vec<u8>> {
        self.counter = self.counter.checked_add(1)?;
        Some(seal_with(&self.key, TO_SFU, self.session, self.counter, clear, secret))
    }

    /// One datagram from the SFU: (clear, payload), or None for a forgery, a replay or garbage.
    pub fn open(&mut self, b: &[u8], clear_len: usize) -> Option<(Vec<u8>, Vec<u8>)> {
        open_with(&self.key, FROM_SFU, b, clear_len, &mut self.replay)
    }
}

/// What the SFU sends, for tests standing in for it.
#[cfg(test)]
pub(crate) fn seal_from_sfu(key_b64: &str, session: u32, counter: u32, clear: &[u8]) -> Vec<u8> {
    let raw = base64::engine::general_purpose::STANDARD.decode(key_b64).unwrap();
    seal_with(&LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &raw).unwrap()), FROM_SFU, session, counter, clear, &[])
}

fn seal_with(key: &LessSafeKey, dir: u8, session: u32, counter: u32, clear: &[u8], secret: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(PREFIX + clear.len() + secret.len() + TAG);
    out.extend_from_slice(&session.to_be_bytes());
    out.extend_from_slice(&counter.to_be_bytes());
    out.extend_from_slice(clear);
    let mut body = secret.to_vec();
    let tag = key
        .seal_in_place_separate_tag(nonce(dir, counter), Aad::from(&out[..]), &mut body)
        .expect("ChaCha20-Poly1305 takes any length a datagram has");
    out.extend_from_slice(&body);
    out.extend_from_slice(tag.as_ref());
    out
}

fn open_with(key: &LessSafeKey, dir: u8, b: &[u8], clear_len: usize, replay: &mut Replay) -> Option<(Vec<u8>, Vec<u8>)> {
    let ad = PREFIX + clear_len;
    if b.len() < ad + TAG {
        return None;
    }
    let counter = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    if !replay.fresh(counter) {
        return None;
    }
    let mut body = b[ad..].to_vec();
    let secret = key.open_in_place(nonce(dir, counter), Aad::from(&b[..ad]), &mut body).ok()?.to_vec();
    replay.mark(counter);
    Some((b[PREFIX..ad].to_vec(), secret))
}

/// Refuses a counter it has seen, or one more than 64 behind the newest. Only a genuine packet moves it.
#[derive(Default)]
struct Replay {
    top: u32,
    seen: u64,
    started: bool,
}

impl Replay {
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
            self.seen = if shift >= 64 { 1 } else { self.seen << shift | 1 };
            self.top = c;
        } else {
            self.seen |= 1 << (self.top - c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn sfu_side() -> LessSafeKey {
        LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &[0; 32]).unwrap())
    }

    /// Sealed by Go's chacha20poly1305 with a zero key: seal(aead, dirToSFU, 7, 1, [1 2 3], [4 5]).
    #[test]
    fn a_datagram_seals_as_the_sfu_opens_it() {
        let mut s = Session::new(7, KEY).unwrap();
        let b = s.seal(&[1, 2, 3], &[4, 5]).unwrap();
        assert_eq!(&b[..PREFIX + 3], &[0, 0, 0, 7, 0, 0, 0, 1, 1, 2, 3]);
        assert_eq!(b.len(), PREFIX + 3 + 2 + TAG);
        assert_eq!(&b[PREFIX + 3..], &GO_SEALED[PREFIX + 3..]);
        let mut r = Replay::default();
        assert!(open_with(&sfu_side(), TO_SFU, &b, 3, &mut r).is_some());
        assert!(open_with(&sfu_side(), FROM_SFU, &b, 3, &mut Replay::default()).is_none(), "the direction isn't in the nonce");
    }

    const GO_SEALED: [u8; 29] = [
        0x0, 0x0, 0x0, 0x7, 0x0, 0x0, 0x0, 0x1, 0x1, 0x2, 0x3, 0x2c, 0x30, 0xf2, 0x5e, 0xc0, 0x54, 0xb0, 0xce, 0x2, 0x56,
        0x5c, 0xe1, 0xff, 0xa6, 0xb4, 0x1c, 0x2, 0xfe,
    ];

    #[test]
    fn what_the_sfu_sends_opens_once() {
        let mut s = Session::new(7, KEY).unwrap();
        let b = seal_with(&sfu_side(), FROM_SFU, 7, 1, &[9; 20], &[1, 2, 3]);
        let (clear, secret) = s.open(&b, 20).unwrap();
        assert_eq!((clear, secret), (vec![9; 20], vec![1, 2, 3]));
        assert!(s.open(&b, 20).is_none(), "a replay opened");
        let mut forged = seal_with(&sfu_side(), FROM_SFU, 7, 2, &[9; 20], &[1, 2, 3]);
        forged[PREFIX] ^= 1;
        assert!(s.open(&forged, 20).is_none(), "the clear header isn't covered by the tag");
        assert!(s.open(&seal_with(&sfu_side(), FROM_SFU, 7, 2, &[9; 20], &[]), 20).is_some(), "an empty payload");
    }

    #[test]
    fn the_replay_window_is_64_wide() {
        let mut r = Replay::default();
        r.mark(100);
        assert!(r.fresh(99) && r.fresh(37) && !r.fresh(36) && !r.fresh(100));
        r.mark(99);
        assert!(!r.fresh(99));
        r.mark(300);
        assert!(!r.fresh(100) && r.fresh(299));
    }

    #[test]
    fn a_bad_key_is_refused() {
        assert!(Session::new(1, "not base64").is_none());
        assert!(Session::new(1, "AAAA").is_none());
    }
}
