//! DAVE's media frames as `@snazzah/davey` 0.1.12 has them (`cryptor/`): a hash ratchet per
//! sender, AES-128-GCM with an 8-byte tag, and the nonce, ranges and `0xFAFA` marker after it.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use aes_gcm::Aes128Gcm;
use aes_gcm::aead::{AeadInPlace, KeyInit};
use hmac::{Hmac, Mac};
use sha2::Sha256;

/// Sent and passed through as it is, encrypted or not.
pub(crate) const SILENCE: [u8; 3] = [0xF8, 0xFF, 0xFE];
const MARKER: [u8; 2] = [0xFA, 0xFA];
const TAG: usize = 8;
const MIN_SUPPLEMENTAL: usize = TAG + 1 + MARKER.len();
const GENERATION_SHIFT: u32 = 24;
const GENERATION_WRAP: u32 = 256;
const EXPIRY: Duration = Duration::from_secs(10);
const MAX_GENERATION_GAP: u32 = 250;
const MAX_MISSING_NONCES: u64 = 1000;
/// 50 audio frames and two 60 fps video streams a second.
const MAX_FRAMES_PER_SECOND: u64 = 50 + 2 * 60;

fn varint(n: usize, out: &mut Vec<u8>) {
    match n {
        0..64 => out.push(n as u8),
        64..16384 => out.extend((0x4000 | n as u16).to_be_bytes()),
        _ => out.extend((0x8000_0000 | n as u32).to_be_bytes()),
    }
}

/// MLS's `ExpandWithLabel` over HMAC-SHA256, with the generation as context.
pub(crate) fn derive_tree_secret(secret: &[u8], label: &str, generation: u32, length: usize) -> Vec<u8> {
    let mut info = (length as u16).to_be_bytes().to_vec();
    let label = format!("MLS 1.0 {label}");
    varint(label.len(), &mut info);
    info.extend(label.as_bytes());
    varint(4, &mut info);
    info.extend(generation.to_be_bytes());
    let (mut okm, mut t, mut i) = (vec![], vec![], 0u8);
    while okm.len() < length {
        i += 1;
        let mut h = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("HMAC takes any key");
        h.update(&t);
        h.update(&info);
        h.update(&[i]);
        t = h.finalize().into_bytes().to_vec();
        okm.extend(&t);
    }
    okm.truncate(length);
    okm
}

pub(crate) struct HashRatchet {
    next_secret: Vec<u8>,
    next_generation: u32,
    cache: HashMap<u32, [u8; 16]>,
}

impl HashRatchet {
    pub(crate) fn new(secret: Vec<u8>) -> Self {
        HashRatchet { next_secret: secret, next_generation: 0, cache: HashMap::new() }
    }

    /// A generation's key; one already erased, or passed without being kept, is gone.
    fn get(&mut self, generation: u32) -> Option<[u8; 16]> {
        if let Some(k) = self.cache.get(&generation) {
            return Some(*k);
        }
        if self.next_generation > generation {
            return None;
        }
        while self.next_generation <= generation {
            let g = self.next_generation;
            let key = derive_tree_secret(&self.next_secret, "key", g, 16);
            self.next_secret = derive_tree_secret(&self.next_secret, "secret", g, 32);
            self.next_generation = g.wrapping_add(1);
            self.cache.insert(g, key.try_into().unwrap());
        }
        self.cache.get(&generation).copied()
    }

    fn erase(&mut self, generation: u32) {
        self.cache.remove(&generation);
    }
}

fn nonce(truncated: u32) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[8..].copy_from_slice(&truncated.to_le_bytes());
    n
}

/// GCM is CTR underneath, so sealing the ciphertext gives the plaintext back, and sealing that
/// again gives the full tag, whose first 8 bytes are the truncated one.
fn open(cipher: &Aes128Gcm, truncated: u32, aad: &[u8], ciphertext: &[u8], tag: &[u8]) -> Option<Vec<u8>> {
    let n = nonce(truncated);
    let mut plain = ciphertext.to_vec();
    cipher.encrypt_in_place_detached((&n).into(), &[], &mut plain).ok()?;
    let mut again = plain.clone();
    let full = cipher.encrypt_in_place_detached((&n).into(), aad, &mut again).ok()?;
    (full[..TAG].iter().zip(tag).fold(0, |d, (a, b)| d | (a ^ b)) == 0 && tag.len() == TAG).then_some(plain)
}

fn wrapped_generation(oldest: u32, generation: u32) -> u32 {
    let extra = u32::from(generation < oldest % GENERATION_WRAP);
    (oldest / GENERATION_WRAP + extra) * GENERATION_WRAP + generation
}

fn big_nonce(generation: u32, nonce: u32) -> u64 {
    (u64::from(generation) << GENERATION_SHIFT) | (u64::from(nonce) & ((1 << GENERATION_SHIFT) - 1))
}

fn leb128(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(0x80 | (v & 0x7f) as u8);
        v >>= 7;
    }
    out.push(v as u8);
}

/// As davey's release build reads it: a shift past 63 wraps rather than panicking.
fn read_leb128(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, &x) in b.iter().enumerate() {
        v |= u64::from(x & 0x7f).wrapping_shl(7 * i as u32);
        if x & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

/// One sender's outgoing Opus frames.
#[derive(Default)]
pub(crate) struct Encryptor {
    ratchet: Option<HashRatchet>,
    cipher: Option<Aes128Gcm>,
    generation: u32,
    nonce: u32,
}

impl Encryptor {
    pub(crate) fn set_key_ratchet(&mut self, ratchet: HashRatchet) {
        *self = Encryptor { ratchet: Some(ratchet), ..Default::default() };
    }

    /// Opus is encrypted whole: no clear ranges and nothing authenticated beside it.
    pub(crate) fn encrypt(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let ratchet = self.ratchet.as_mut()?;
        self.nonce = self.nonce.wrapping_add(1);
        let generation = wrapped_generation(self.generation, self.nonce >> GENERATION_SHIFT);
        if generation != self.generation || self.cipher.is_none() {
            self.generation = generation;
            self.cipher = ratchet.get(generation).map(|k| Aes128Gcm::new((&k).into()));
        }
        let mut out = frame.to_vec();
        let tag = self.cipher.as_ref()?.encrypt_in_place_detached((&nonce(self.nonce)).into(), &[], &mut out).ok()?;
        out.extend(&tag[..TAG]);
        let at = out.len();
        leb128(u64::from(self.nonce), &mut out);
        out.push((MIN_SUPPLEMENTAL + out.len() - at) as u8);
        out.extend(MARKER);
        Some(out)
    }
}

/// `InboundFrameProcessor.parse_frame`: `None` is a frame that isn't DAVE-encrypted.
struct Parsed<'a> {
    nonce: u32,
    tag: &'a [u8],
    ranges: Vec<(usize, usize)>,
    authenticated: Vec<u8>,
    ciphertext: Vec<u8>,
}

fn parse(frame: &[u8]) -> Option<Parsed<'_>> {
    if frame.len() < MIN_SUPPLEMENTAL || frame[frame.len() - 2..] != MARKER {
        return None;
    }
    let size = frame[frame.len() - 3] as usize;
    if frame.len() < size || size < MIN_SUPPLEMENTAL {
        return None;
    }
    let sup = &frame[frame.len() - size..];
    let read = &sup[TAG..sup.len() - 3];
    let (nonce, mut at) = read_leb128(read)?;
    let mut ranges = vec![];
    while at < read.len() {
        let (offset, n) = read_leb128(&read[at..])?;
        at += n;
        let (len, n) = read_leb128(read.get(at..)?)?;
        at += n;
        ranges.push((offset as usize, len as usize));
    }
    for (i, &(offset, len)) in ranges.iter().enumerate() {
        let max_end = ranges.get(i + 1).map_or(frame.len(), |r| r.0);
        if offset.saturating_add(len) > max_end {
            return None;
        }
    }
    let (mut authenticated, mut ciphertext, mut index) = (vec![], vec![], 0);
    for &(offset, len) in &ranges {
        ciphertext.extend(frame.get(index..offset)?);
        authenticated.extend(&frame[offset..offset + len]);
        index = offset + len;
    }
    let end = frame.len() - size;
    if index < end {
        ciphertext.extend(&frame[index..end]);
    }
    Some(Parsed { nonce: nonce as u32, tag: &sup[..TAG], ranges, authenticated, ciphertext })
}

/// `do_reconstruct`: the clear ranges back in place between the decrypted bytes.
fn reconstruct(ranges: &[(usize, usize)], clear: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut c, mut p) = (vec![], 0, 0);
    for &(offset, len) in ranges {
        if offset > out.len() {
            let n = offset - out.len();
            out.extend(plain.get(p..p + n)?);
            p += n;
        }
        out.extend(clear.get(c..c + len)?);
        c += len;
    }
    out.extend(plain.get(p..)?);
    Some(out)
}

struct CipherManager {
    ratchet: HashRatchet,
    ciphers: HashMap<u32, (Aes128Gcm, Option<Duration>)>,
    created: Duration,
    expiry: Option<Duration>,
    oldest: u32,
    newest: u32,
    newest_nonce: Option<u64>,
    missing: VecDeque<u64>,
}

impl CipherManager {
    fn can_process(&self, generation: u32, nonce: u32) -> bool {
        let big = big_nonce(generation, nonce);
        self.newest_nonce.is_none_or(|n| big > n || self.missing.contains(&big))
    }

    fn cipher(&mut self, generation: u32, now: Duration) -> Option<&Aes128Gcm> {
        self.ciphers.retain(|_, (_, e)| e.is_none_or(|e| e >= now));
        while self.oldest < self.newest && !self.ciphers.contains_key(&self.oldest) {
            self.ratchet.erase(self.oldest);
            self.oldest += 1;
        }
        let lifetime = (now - self.created).as_secs();
        if generation < self.oldest || generation > self.newest + MAX_GENERATION_GAP || u64::from(generation) > (MAX_FRAMES_PER_SECOND * lifetime) >> GENERATION_SHIFT {
            return None;
        }
        if !self.ciphers.contains_key(&generation) {
            let key = self.ratchet.get(generation)?;
            let expiry = (generation < self.newest).then_some(now + EXPIRY);
            self.ciphers.insert(generation, (Aes128Gcm::new((&key).into()), expiry));
        }
        self.ciphers.get(&generation).map(|c| &c.0)
    }

    fn success(&mut self, generation: u32, nonce: u32, now: Duration) {
        let big = big_nonce(generation, nonce);
        match self.newest_nonce {
            None => self.newest_nonce = Some(big),
            Some(n) if big > n => {
                let oldest_missing = big.saturating_sub(MAX_MISSING_NONCES);
                while self.missing.front().is_some_and(|&m| m < oldest_missing) {
                    self.missing.pop_front();
                }
                self.missing.extend(oldest_missing.max(n + 1)..big);
                self.newest_nonce = Some(big);
            }
            Some(_) => {
                if let Some(i) = self.missing.iter().position(|&m| m == big) {
                    self.missing.remove(i);
                }
            }
        }
        if generation <= self.newest || !self.ciphers.contains_key(&generation) {
            return;
        }
        self.newest = generation;
        for (g, c) in self.ciphers.iter_mut() {
            if *g < generation {
                c.1 = Some(now + EXPIRY);
            }
        }
    }
}

/// One sender's incoming frames, across the ratchets of the last few epochs.
pub(crate) struct Decryptor {
    clock: Instant,
    managers: VecDeque<CipherManager>,
    /// `None` passes clear frames through for good; a time, until then.
    passthrough_until: Option<Duration>,
}

impl Decryptor {
    pub(crate) fn new() -> Self {
        Decryptor { clock: Instant::now(), managers: VecDeque::new(), passthrough_until: Some(Duration::ZERO) }
    }

    pub(crate) fn transition_to_key_ratchet(&mut self, ratchet: HashRatchet) {
        let now = self.clock.elapsed();
        for m in self.managers.iter_mut() {
            m.expiry = Some(now + EXPIRY);
        }
        let m = CipherManager { ratchet, ciphers: HashMap::new(), created: now, expiry: None, oldest: 0, newest: 0, newest_nonce: None, missing: VecDeque::new() };
        self.managers.push_back(m);
    }

    pub(crate) fn transition_to_passthrough_mode(&mut self, on: bool, expiry_secs: u64) {
        if on {
            self.passthrough_until = None;
        } else {
            let until = self.clock.elapsed() + Duration::from_secs(expiry_secs);
            self.passthrough_until = Some(self.passthrough_until.map_or(until, |p| p.min(until)));
        }
    }

    pub(crate) fn can_passthrough(&self) -> bool {
        self.passthrough_until.is_none_or(|t| t > self.clock.elapsed())
    }

    pub(crate) fn decrypt(&mut self, frame: &[u8]) -> Result<Vec<u8>, ()> {
        if frame == SILENCE {
            return Ok(frame.to_vec());
        }
        let now = self.clock.elapsed();
        while self.managers.front().is_some_and(|m| m.expiry.is_some_and(|e| now > e)) {
            self.managers.pop_front();
        }
        let Some(p) = parse(frame) else {
            return if self.can_passthrough() { Ok(frame.to_vec()) } else { Err(()) };
        };
        for m in self.managers.iter_mut() {
            let generation = wrapped_generation(m.oldest, p.nonce >> GENERATION_SHIFT);
            if !m.can_process(generation, p.nonce) {
                continue;
            }
            let Some(cipher) = m.cipher(generation, now) else { continue };
            if let Some(plain) = open(cipher, p.nonce, &p.authenticated, &p.ciphertext, p.tag) {
                m.success(generation, p.nonce, now);
                // Too big for the frame it came in, davey hands back nothing.
                return Ok(if p.authenticated.len() + plain.len() > frame.len() { vec![] } else { reconstruct(&p.ranges, &p.authenticated, &plain).ok_or(())? });
            }
        }
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// davey's own `hash_ratchet` test.
    #[test]
    fn the_ratchet_matches_davey() {
        let mut r = HashRatchet::new(vec![206, 221, 97, 177, 184, 161, 202, 105, 4, 101, 84, 40, 44, 247, 11, 123]);
        assert_eq!(r.get(0).unwrap(), [117, 48, 249, 169, 148, 94, 45, 46, 6, 208, 101, 31, 123, 42, 134, 75]);
        let nonce = derive_tree_secret(&[206, 221, 97, 177, 184, 161, 202, 105, 4, 101, 84, 40, 44, 247, 11, 123], "nonce", 0, 12);
        assert_eq!(nonce, [48, 30, 95, 75, 116, 9, 15, 152, 94, 114, 107, 178]);
        r.get(3).unwrap();
        r.erase(1);
        assert!(r.get(1).is_none());
    }

    /// `dave-frame-vectors.cjs`: Node's AES-128-GCM with an 8-byte tag, on the key the ratchet above gives.
    #[test]
    fn frames_match_node_gcm() {
        let secret = vec![206, 221, 97, 177, 184, 161, 202, 105, 4, 101, 84, 40, 44, 247, 11, 123];
        let mut e = Encryptor::default();
        e.set_key_ratchet(HashRatchet::new(secret.clone()));
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let frames: Vec<String> = [&b"\x78\x01\x02"[..], &[0xaa; 200]].iter().map(|f| hex(&e.encrypt(f).unwrap())).collect();
        assert_eq!(frames[0], "a924a95f483a4d71e752ea010cfafa");
        assert_eq!(frames[1], "b42df92285c78e455a0705f907281cc76fd5541bd9f91e3ebde8dbeb4279d6b1e700edeb91f6e5138cbaafd1d955fdba233e24f4a150493209f4993b12a676f617ae1a23c9c964a5bcfdb7de2a1c6a25fcfd850380e2529208a0218ec00db577e031cc16c86c48fc22bb2b8ab4cbca7ada76e624ca5a1f9289b345ee3928df96be09328a5cf439cc1db832cd1df3d810795119b39d6dbb4a4fa15fa7a77ca5e88044daafd2755425b37f7077b5ca76300c8593fe89138765b4fcc68962a7a06f996fe894ab4470c413fe519a9359ca77020cfafa");
        let mut d = Decryptor::new();
        assert_eq!(d.decrypt(&e.encrypt(b"x").unwrap()), Err(()), "no ratchet yet");
        d.transition_to_key_ratchet(HashRatchet::new(secret));
        let (a, b, c) = (e.encrypt(b"a").unwrap(), e.encrypt(b"b").unwrap(), e.encrypt(b"c").unwrap());
        assert_eq!(d.decrypt(&a), Ok(b"a".to_vec()));
        assert_eq!(d.decrypt(&c), Ok(b"c".to_vec()));
        let mut forged = b.clone();
        forged[0] ^= 1;
        assert_eq!(d.decrypt(&forged), Err(()));
        assert_eq!(d.decrypt(&b), Ok(b"b".to_vec()), "an earlier nonce that went missing");
        assert_eq!(d.decrypt(&b), Err(()), "a replay");
        assert_eq!(d.decrypt(&SILENCE), Ok(SILENCE.to_vec()));
        assert_eq!(d.decrypt(b"clear"), Err(()));
        d.transition_to_passthrough_mode(true, 0);
        assert_eq!(d.decrypt(b"clear"), Ok(b"clear".to_vec()));
    }

    #[test]
    fn clear_ranges_come_back_in_place() {
        let key = HashRatchet::new(vec![1; 16]).get(0).unwrap();
        let cipher = Aes128Gcm::new((&key).into());
        let mut ct = b"BBDD".to_vec();
        let tag = cipher.encrypt_in_place_detached((&nonce(5)).into(), b"AC", &mut ct).unwrap();
        let mut frame = vec![b'A', ct[0], ct[1], b'C', ct[2], ct[3]];
        frame.extend(&tag[..8]);
        frame.extend([5, 0, 1, 3, 1, 16, 0xfa, 0xfa]);
        let mut d = Decryptor::new();
        d.transition_to_key_ratchet(HashRatchet::new(vec![1; 16]));
        assert_eq!(d.decrypt(&frame), Ok(b"ABBCDD".to_vec()));
    }
}
