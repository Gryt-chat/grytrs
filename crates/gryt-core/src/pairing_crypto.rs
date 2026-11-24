//! `pairing.ts` from `@gryt/crypto`: the one-off X25519 keys of a device link, the commitment,
//! the key schedule, the sealed channel both ways, the four emoji, the QR and the short code.
//! docs/pairing-design.md in Gryt-chat/crypto is the protocol.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

pub const KEY_BYTES: usize = 32;
pub const SESSION_ID_BYTES: usize = 16;
const LABEL: &str = "gryt-pair-v1";
const N_TO_A: u8 = 1;
const A_TO_N: u8 = 2;
/// The counter sits in the nonce's last four bytes, so it stops rather than wraps.
const MAX_MESSAGES: u32 = u32::MAX;

/// Matrix's 64 SAS emoji with their English names. The index is what the bits pick: never reorder.
pub const EMOJI: [(&str, &str); 64] = [
    ("🐶", "Dog"),
    ("🐱", "Cat"),
    ("🦁", "Lion"),
    ("🐎", "Horse"),
    ("🦄", "Unicorn"),
    ("🐷", "Pig"),
    ("🐘", "Elephant"),
    ("🐰", "Rabbit"),
    ("🐼", "Panda"),
    ("🐓", "Rooster"),
    ("🐧", "Penguin"),
    ("🐢", "Turtle"),
    ("🐟", "Fish"),
    ("🐙", "Octopus"),
    ("🦋", "Butterfly"),
    ("🌷", "Flower"),
    ("🌳", "Tree"),
    ("🌵", "Cactus"),
    ("🍄", "Mushroom"),
    ("🌏", "Globe"),
    ("🌙", "Moon"),
    ("☁\u{fe0f}", "Cloud"),
    ("🔥", "Fire"),
    ("🍌", "Banana"),
    ("🍎", "Apple"),
    ("🍓", "Strawberry"),
    ("🌽", "Corn"),
    ("🍕", "Pizza"),
    ("🎂", "Cake"),
    ("❤\u{fe0f}", "Heart"),
    ("😀", "Smiley"),
    ("🤖", "Robot"),
    ("🎩", "Hat"),
    ("👓", "Glasses"),
    ("🔧", "Spanner"),
    ("🎅", "Santa"),
    ("👍", "Thumbs Up"),
    ("☂\u{fe0f}", "Umbrella"),
    ("⌛", "Hourglass"),
    ("⏰", "Clock"),
    ("🎁", "Gift"),
    ("💡", "Light Bulb"),
    ("📕", "Book"),
    ("✏\u{fe0f}", "Pencil"),
    ("📎", "Paperclip"),
    ("✂\u{fe0f}", "Scissors"),
    ("🔒", "Lock"),
    ("🔑", "Key"),
    ("🔨", "Hammer"),
    ("☎\u{fe0f}", "Telephone"),
    ("🏁", "Flag"),
    ("🚂", "Train"),
    ("🚲", "Bicycle"),
    ("✈\u{fe0f}", "Aeroplane"),
    ("🚀", "Rocket"),
    ("🏆", "Trophy"),
    ("⚽", "Ball"),
    ("🎸", "Guitar"),
    ("🎺", "Trumpet"),
    ("🔔", "Bell"),
    ("⚓", "Anchor"),
    ("🎧", "Headphones"),
    ("📁", "Folder"),
    ("📌", "Pin"),
];

/// One session's X25519 key. `take` hands the secret out once, so a key can't seed two sessions.
pub struct PairingKey {
    secret: Option<StaticSecret>,
    pub public: [u8; KEY_BYTES],
}

impl PairingKey {
    pub fn new() -> PairingKey {
        Self::from_secret(StaticSecret::random_from_rng(rand_core::OsRng))
    }

    /// Known-answer tests only: two sides reusing a secret with one session id reuse every nonce.
    pub fn from_bytes(secret: [u8; KEY_BYTES]) -> PairingKey {
        Self::from_secret(StaticSecret::from(secret))
    }

    fn from_secret(secret: StaticSecret) -> PairingKey {
        let public = PublicKey::from(&secret).to_bytes();
        PairingKey { secret: Some(secret), public }
    }

    fn take(&mut self) -> Result<StaticSecret, String> {
        self.secret.take().ok_or_else(|| "That pairing key has been used already. Make a new one for each session.".into())
    }
}

impl Default for PairingKey {
    fn default() -> Self {
        Self::new()
    }
}

/// What N sends the relay in place of its key: `SHA-256("gryt-pair-v1 commit" || pkN)`.
pub fn commitment(new_device_public: &[u8; KEY_BYTES]) -> [u8; 32] {
    Sha256::new().chain_update(format!("{LABEL} commit")).chain_update(new_device_public).finalize().into()
}

/// The sealed channel. Messages go out and are opened strictly in order; one bad open closes it.
pub struct Session {
    pub emoji: [(&'static str, &'static str); 4],
    /// `kc`, base64url: the device authorization's `nonce` and the extension's `binding`.
    pub keycloak_nonce: String,
    th: [u8; 32],
    send_key: [u8; 32],
    send_direction: u8,
    open_key: [u8; 32],
    open_direction: u8,
    sent: u32,
    opened: u32,
    closed: bool,
}

/// N's side, once the relay has passed on `pkA`. Uses up `key`.
pub fn start_new_device(key: &mut PairingKey, session_id: &[u8], approver_public: &[u8; KEY_BYTES]) -> Result<Session, String> {
    let sk = key.take()?;
    let pk_n = key.public;
    derive(sk, approver_public, Side::NewDevice, session_id, &commitment(&pk_n), &pk_n, approver_public)
}

/// A's side, once N has revealed. Uses up `key`, even when the checks fail.
pub fn start_approver(key: &mut PairingKey, session_id: &[u8], commit: &[u8], new_device_public: &[u8; KEY_BYTES], scanned_public: Option<&[u8]>) -> Result<Session, String> {
    let sk = key.take()?;
    if commitment(new_device_public)[..] != *commit {
        return Err("The new device's key doesn't match what it committed to.".into());
    }
    if scanned_public.is_some_and(|s| s != new_device_public) {
        return Err("The new device's key doesn't match its QR code.".into());
    }
    let pk_a = key.public;
    derive(sk, new_device_public, Side::Approver, session_id, commit, new_device_public, &pk_a)
}

#[derive(PartialEq)]
enum Side {
    NewDevice,
    Approver,
}

/// `lp`: a two-byte big-endian length, then the bytes.
fn lp(h: &mut Sha256, bytes: &[u8]) {
    h.update((bytes.len() as u16).to_be_bytes());
    h.update(bytes);
}

fn derive(sk: StaticSecret, theirs: &[u8; KEY_BYTES], side: Side, session_id: &[u8], commit: &[u8], pk_n: &[u8], pk_a: &[u8]) -> Result<Session, String> {
    if session_id.len() != SESSION_ID_BYTES {
        return Err("A pairing session id is 16 bytes.".into());
    }
    let mut h = Sha256::new();
    for part in [LABEL.as_bytes(), session_id, commit, pk_n, pk_a] {
        lp(&mut h, part);
    }
    let th: [u8; 32] = h.finalize().into();
    let shared = sk.diffie_hellman(&PublicKey::from(*theirs));
    // noble's x25519 refuses an all-zero result, which a low-order point gives.
    if !shared.was_contributory() {
        return Err("The other device's pairing key isn't usable.".into());
    }
    let hk = Hkdf::<Sha256>::new(Some(&th), shared.as_bytes());
    let expand = |info: &str, out: &mut [u8]| hk.expand(format!("{LABEL} {info}").as_bytes(), out).expect("short hkdf output");
    let (mut k_na, mut k_an, mut sas, mut kc) = ([0u8; 32], [0u8; 32], [0u8; 3], [0u8; 16]);
    expand("n to a", &mut k_na);
    expand("a to n", &mut k_an);
    expand("emoji", &mut sas);
    expand("keycloak", &mut kc);
    let bits = (sas[0] as u32) << 16 | (sas[1] as u32) << 8 | sas[2] as u32;
    let emoji = [18, 12, 6, 0].map(|shift| EMOJI[((bits >> shift) & 63) as usize]);
    let (send_key, send_direction, open_key, open_direction) = match side {
        Side::NewDevice => (k_na, N_TO_A, k_an, A_TO_N),
        Side::Approver => (k_an, A_TO_N, k_na, N_TO_A),
    };
    k_na.zeroize();
    k_an.zeroize();
    Ok(Session { emoji, keycloak_nonce: crate::identity::b64url(&kc), th, send_key, send_direction, open_key, open_direction, sent: 0, opened: 0, closed: false })
}

fn nonce_for(counter: u32) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[8..].copy_from_slice(&counter.to_be_bytes());
    nonce
}

impl Session {
    fn usable(&self, counter: u32) -> Result<(), String> {
        if self.closed {
            return Err("This pairing session is closed.".into());
        }
        if counter >= MAX_MESSAGES {
            return Err("This pairing session has sent all it can.".into());
        }
        Ok(())
    }

    fn aad(&self, direction: u8, nonce: &[u8; 12]) -> Vec<u8> {
        [&self.th[..], &[direction], nonce].concat()
    }

    /// Seals the next message to the other side. There's no nonce to pass, on purpose.
    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        self.usable(self.sent)?;
        // Counted before sealing, so no failure path can hand the same nonce out twice.
        let nonce = nonce_for(self.sent);
        self.sent += 1;
        let aad = self.aad(self.send_direction, &nonce);
        Aes256Gcm::new(&self.send_key.into()).encrypt(&nonce.into(), Payload { msg: plaintext, aad: &aad }).map_err(|_| "A pairing message didn't seal.".into())
    }

    /// Opens the other side's next message, in order.
    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.usable(self.opened)?;
        let nonce = nonce_for(self.opened);
        let aad = self.aad(self.open_direction, &nonce);
        match Aes256Gcm::new(&self.open_key.into()).decrypt(&nonce.into(), Payload { msg: sealed, aad: &aad }) {
            Ok(plain) => {
                self.opened += 1;
                Ok(plain)
            }
            Err(_) => {
                self.close();
                Err("A pairing message didn't open. It was changed, replayed or from another session.".into())
            }
        }
    }

    /// Wipes the keys. Every later call fails.
    pub fn close(&mut self) {
        self.closed = true;
        self.send_key.zeroize();
        self.open_key.zeroize();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

/* ── Crockford base32, the QR and the short code ───────────────────── */

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Upper case, no spaces or dashes, and Crockford's forgiving reads for typed text.
pub fn normalize_crockford(text: &str) -> String {
    text.to_uppercase().chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| match c {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    }).collect()
}

/// Big-endian, padded with zero bits at the end.
pub fn crockford_encode(bytes: &[u8]) -> String {
    let (mut out, mut buffer, mut bits) = (String::new(), 0u32, 0u32);
    for &byte in bytes {
        buffer = (buffer << 8) | byte as u32;
        bits += 8;
        while bits >= 5 {
            out.push(CROCKFORD[((buffer >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(CROCKFORD[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// Exactly `len` bytes from canonical text, or None. Padding bits must be zero: one spelling each.
pub fn crockford_decode(text: &str, len: usize) -> Option<Vec<u8>> {
    if text.len() != (len * 8).div_ceil(5) {
        return None;
    }
    let (mut out, mut buffer, mut bits) = (Vec::with_capacity(len), 0u32, 0u32);
    for c in text.bytes() {
        let value = CROCKFORD.iter().position(|&a| a == c)? as u32;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            out.push(((buffer >> (bits - 8)) & 0xff) as u8);
            bits -= 8;
            buffer &= (1 << bits) - 1;
        }
    }
    (buffer == 0).then_some(out)
}

const QR_PREFIX: &str = "GRYT";
const QR_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Qr {
    pub session_id: Vec<u8>,
    pub public_key: Vec<u8>,
    /// Only for a server with its own auth server. The caller checks it against A's own.
    pub relay_origin: Option<String>,
}

/// `https` anywhere, `http` only on this machine, lower case, no path.
fn relay_origin(value: &str) -> Option<String> {
    let origin = value.to_lowercase();
    let (host_port, local) = match (origin.strip_prefix("https://"), origin.strip_prefix("http://")) {
        (Some(rest), _) => (rest, false),
        (None, Some(rest)) => (rest, true),
        _ => return None,
    };
    let (host, port) = host_port.split_once(':').map_or((host_port, None), |(h, p)| (h, Some(p)));
    if port.is_some_and(|p| p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let label = |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let ok = if local { host == "localhost" || host == "127.0.0.1" } else { host.split('.').all(label) };
    ok.then_some(origin)
}

/// Why a QR wasn't taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrRefusal {
    NotPairing,
    NewerVersion,
    Malformed,
}

/// `*GRYT*1*<session>*<pkN>[*<relay origin>]`, all upper case for QR's alphanumeric mode.
pub fn format_qr(qr: &Qr) -> Result<String, String> {
    let mut parts = vec![QR_PREFIX.to_string(), QR_VERSION.to_string(), crockford_encode(&qr.session_id), crockford_encode(&qr.public_key)];
    if let Some(origin) = &qr.relay_origin {
        parts.push(relay_origin(origin).ok_or("A relay origin is https://host, with an optional port.")?.to_uppercase());
    }
    Ok(format!("*{}", parts.join("*")))
}

/// Strict: a scanner reads exactly what was drawn, so nothing is forgiven.
pub fn parse_qr(text: &str) -> Result<Qr, QrRefusal> {
    let Some(rest) = text.strip_prefix('*') else { return Err(QrRefusal::NotPairing) };
    let parts: Vec<&str> = rest.split('*').collect();
    if parts.len() < 2 || parts[0] != QR_PREFIX {
        return Err(QrRefusal::NotPairing);
    }
    let v = parts[1];
    if v.is_empty() || v.len() > 6 || !v.bytes().all(|b| b.is_ascii_digit()) || v.starts_with('0') {
        return Err(QrRefusal::Malformed);
    }
    if v.parse::<u32>().map_or(true, |n| n > QR_VERSION) {
        return Err(QrRefusal::NewerVersion);
    }
    if parts.len() < 4 {
        return Err(QrRefusal::Malformed);
    }
    let session_id = crockford_decode(parts[2], SESSION_ID_BYTES).ok_or(QrRefusal::Malformed)?;
    let public_key = crockford_decode(parts[3], KEY_BYTES).ok_or(QrRefusal::Malformed)?;
    let relay_origin = match parts.len() {
        4 => None,
        5 => Some(relay_origin(parts[4]).ok_or(QrRefusal::Malformed)?),
        _ => return Err(QrRefusal::Malformed),
    };
    Ok(Qr { session_id, public_key, relay_origin })
}

const CODE_BYTES: usize = 5;

/// Typed text to the canonical eight-character code, or None. Case, dashes, O, I and L are forgiven.
pub fn parse_code(text: &str) -> Option<String> {
    let clean = normalize_crockford(text);
    crockford_decode(&clean, CODE_BYTES).map(|_| clean)
}

/// `XXXX-XXXX`, for the screen.
pub fn format_code(code: &str) -> Option<String> {
    parse_code(code).map(|c| format!("{}-{}", &c[..4], &c[4..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn hex(s: &Value) -> Vec<u8> {
        let s = s.as_str().unwrap();
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn key32(v: &Value) -> [u8; 32] {
        hex(v).try_into().unwrap()
    }

    /// Written by Gryt's own `pairing.ts` under bun with fixed keys.
    fn fixtures() -> Value {
        serde_json::from_str(include_str!("../tests/pairing_fixtures.json")).unwrap()
    }

    #[test]
    fn sessions_match_grytss_bytes() {
        for f in fixtures()["sessions"].as_array().unwrap() {
            let (mut n, mut a) = (PairingKey::from_bytes(key32(&f["skN"])), PairingKey::from_bytes(key32(&f["skA"])));
            assert_eq!(n.public, key32(&f["pkN"]));
            assert_eq!(a.public, key32(&f["pkA"]));
            assert_eq!(commitment(&n.public).to_vec(), hex(&f["commit"]));
            let sid = hex(&f["sid"]);
            let pk_a = a.public;
            let mut ns = start_new_device(&mut n, &sid, &pk_a).unwrap();
            let pk_n = n.public;
            let mut as_ = start_approver(&mut a, &sid, &commitment(&pk_n), &pk_n, None).unwrap();
            let names = |s: &Session| s.emoji.iter().map(|e| e.1).collect::<Vec<_>>();
            assert_eq!(names(&ns), f["emoji"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>());
            assert_eq!(names(&as_), names(&ns));
            assert_eq!(ns.keycloak_nonce, f["kc"].as_str().unwrap());
            assert_eq!(as_.keycloak_nonce, ns.keycloak_nonce);
            for (i, m) in f["msgs"].as_array().unwrap().iter().enumerate() {
                let m = hex(m);
                assert_eq!(ns.seal(&m).unwrap(), hex(&f["nSeals"][i]));
                assert_eq!(as_.seal(&m).unwrap(), hex(&f["aSeals"][i]));
                assert_eq!(as_.open(&hex(&f["nSeals"][i])).unwrap(), m);
                assert_eq!(ns.open(&hex(&f["aSeals"][i])).unwrap(), m);
            }
            assert_eq!(crockford_encode(&sid), f["sidText"].as_str().unwrap());
            let qr = Qr { session_id: sid.clone(), public_key: pk_n.to_vec(), relay_origin: None };
            assert_eq!(format_qr(&qr).unwrap(), f["qr"].as_str().unwrap());
            let with = Qr { relay_origin: Some("https://id.example.com:8443".into()), ..qr };
            assert_eq!(format_qr(&with).unwrap(), f["qrRelay"].as_str().unwrap());
            assert!(n.take().is_err(), "a key seeds one session");
        }
    }

    #[test]
    fn a_replayed_or_changed_message_closes_the_session() {
        let f = &fixtures()["sessions"][0];
        let mut a = PairingKey::from_bytes(key32(&f["skA"]));
        let pk_n = key32(&f["pkN"]);
        let mut s = start_approver(&mut a, &hex(&f["sid"]), &hex(&f["commit"]), &pk_n, None).unwrap();
        let mut first = hex(&f["nSeals"][0]);
        first[0] ^= 1;
        assert!(s.open(&first).is_err());
        assert!(s.open(&hex(&f["nSeals"][0])).is_err(), "closed after one failure");
        let mut b = PairingKey::from_bytes(key32(&f["skA"]));
        assert!(start_approver(&mut b, &hex(&f["sid"]), &[0; 32], &pk_n, None).is_err());
        let mut c = PairingKey::from_bytes(key32(&f["skA"]));
        assert!(start_approver(&mut c, &hex(&f["sid"]), &hex(&f["commit"]), &pk_n, Some(&[1; 32])).is_err());
    }

    #[test]
    fn qrs_and_codes_read_as_grytss_do() {
        let f = fixtures();
        for q in f["qrs"].as_array().unwrap() {
            let got = parse_qr(q["text"].as_str().unwrap());
            match got {
                Ok(qr) => {
                    assert!(q["ok"].as_bool().unwrap(), "{q}");
                    assert_eq!(qr.session_id, hex(&q["sid"]));
                    assert_eq!(qr.public_key, hex(&q["pk"]));
                    assert_eq!(qr.relay_origin.as_deref(), q["relay"].as_str());
                }
                Err(r) => {
                    assert!(!q["ok"].as_bool().unwrap(), "{q}");
                    let want = match r {
                        QrRefusal::NotPairing => "not-pairing",
                        QrRefusal::NewerVersion => "newer-version",
                        QrRefusal::Malformed => "malformed",
                    };
                    assert_eq!(want, q["reason"].as_str().unwrap(), "{q}");
                }
            }
        }
        for c in f["codes"].as_array().unwrap() {
            let text = c["text"].as_str().unwrap();
            assert_eq!(parse_code(text).as_deref(), c["code"].as_str(), "{text}");
            assert_eq!(format_code(text).as_deref(), c["shown"].as_str(), "{text}");
        }
    }
}
