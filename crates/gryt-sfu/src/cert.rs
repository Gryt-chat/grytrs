//! `cert.go`: browsers trust a self-signed certificate by its hash (`serverCertificateHashes`)
//! only if it is ECDSA and valid for at most 14 days. Its hash reaches the client in `room_joined`.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use sha2::{Digest, Sha256};

const VALIDITY: Duration = Duration::from_secs(13 * 24 * 3600);
const ROTATE: Duration = Duration::from_secs(6 * 24 * 3600);

const ECDSA_SHA256: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];

fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let n = body.len();
    let mut out = vec![tag];
    match n {
        0..0x80 => out.push(n as u8),
        0x80..0x100 => out.extend([0x81, n as u8]),
        _ => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend_from_slice(body);
    out
}

fn seq(parts: &[&[u8]]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}

/// UTCTime, `YYMMDDHHMMSSZ`.
fn utc_time(t: SystemTime) -> Vec<u8> {
    let s = crate::http::rfc3339(t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64));
    let digits: String = s[2..19].chars().filter(char::is_ascii_digit).collect();
    tlv(0x17, format!("{digits}Z").as_bytes())
}

/// The certificate's DER and its PKCS#8 key: Go's template, with a random serial under 2^62.
fn make(ips: &[IpAddr], now: SystemTime) -> Result<(Vec<u8>, Vec<u8>), ring::error::Unspecified> {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)?;
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).map_err(|_| ring::error::Unspecified)?;
    let mut serial = [0u8; 8];
    rng.fill(&mut serial)?;
    serial[0] &= 0x3f;
    let start = serial.iter().take(7).take_while(|&&b| b == 0).count();
    let serial = if serial[start] & 0x80 != 0 { [&[0][..], &serial[start..]].concat() } else { serial[start..].to_vec() };
    let name = seq(&[&tlv(0x31, &seq(&[&[0x06, 0x03, 0x55, 0x04, 0x03], &tlv(0x13, b"gryt-sfu-audio")]))]);
    let validity = seq(&[&utc_time(now - Duration::from_secs(3600)), &utc_time(now + VALIDITY)]);
    let spki_alg = seq(&[&[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01], &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]]);
    let spki = seq(&[&spki_alg, &tlv(0x03, &[&[0][..], key.public_key().as_ref()].concat())]);
    let key_usage = seq(&[&[0x06, 0x03, 0x55, 0x1d, 0x0f], &[0x01, 0x01, 0xff], &tlv(0x04, &[0x03, 0x02, 0x07, 0x80])]);
    let server_auth = seq(&[&[0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]]);
    let ext_key_usage = seq(&[&[0x06, 0x03, 0x55, 0x1d, 0x25], &tlv(0x04, &server_auth)]);
    let mut exts = vec![key_usage, ext_key_usage];
    if !ips.is_empty() {
        let sans: Vec<Vec<u8>> = ips.iter().map(|ip| tlv(0x87, &match ip { IpAddr::V4(a) => a.octets().to_vec(), IpAddr::V6(a) => a.octets().to_vec() })).collect();
        exts.push(seq(&[&[0x06, 0x03, 0x55, 0x1d, 0x11], &tlv(0x04, &tlv(0x30, &sans.concat()))]));
    }
    let exts: Vec<&[u8]> = exts.iter().map(Vec::as_slice).collect();
    let tbs = seq(&[&[0xa0, 0x03, 0x02, 0x01, 0x02], &tlv(0x02, &serial), &seq(&[ECDSA_SHA256]), &name, &validity, &name, &spki, &tlv(0xa3, &seq(&exts))]);
    let sig = key.sign(&rng, &tbs)?;
    let der = seq(&[&tbs, &seq(&[ECDSA_SHA256]), &tlv(0x03, &[&[0][..], sig.as_ref()].concat())]);
    Ok((der, pkcs8.as_ref().to_vec()))
}

struct Current {
    key: Arc<CertifiedKey>,
    hash: String,
    made: Instant,
}

pub struct Certs {
    ips: Vec<IpAddr>,
    cur: Mutex<Option<Current>>,
}

impl std::fmt::Debug for Certs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Certs")
    }
}

impl Certs {
    pub fn new(ips: Vec<IpAddr>) -> Certs {
        Certs { ips, cur: Mutex::default() }
    }

    /// The certificate and its base64 SHA-256, made anew when the old one is due.
    pub fn current(&self) -> Option<(Arc<CertifiedKey>, String)> {
        let mut cur = self.cur.lock().unwrap();
        if let Some(c) = cur.as_ref().filter(|c| c.made.elapsed() < ROTATE) {
            return Some((c.key.clone(), c.hash.clone()));
        }
        let (der, pkcs8) = make(&self.ips, SystemTime::now()).ok()?;
        let signer = rustls::crypto::ring::sign::any_ecdsa_type(&PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8))).ok()?;
        let hash = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(&der));
        let key = Arc::new(CertifiedKey::new(vec![CertificateDer::from(der)], signer));
        *cur = Some(Current { key: key.clone(), hash: hash.clone(), made: Instant::now() });
        Some((key, hash))
    }
}

impl ResolvesServerCert for Certs {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        self.current().map(|c| c.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::client::danger::ServerCertVerifier;

    #[test]
    fn a_verifier_takes_it_for_its_ip_and_the_hash_is_its_sha256() {
        let certs = Certs::new(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]);
        let (key, hash) = certs.current().unwrap();
        assert_eq!(certs.current().unwrap().1, hash);
        let der = &key.cert[0];
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(&hash).unwrap(), Sha256::digest(der).to_vec());
        let mut roots = rustls::RootCertStore::empty();
        roots.add(der.clone()).unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider).build().unwrap();
        let now = rustls::pki_types::UnixTime::now();
        for ip in ["127.0.0.1", "::1"] {
            let name = rustls::pki_types::ServerName::try_from(ip).unwrap();
            verifier.verify_server_cert(der, &[], &name, &[], now).unwrap();
        }
        let other = rustls::pki_types::ServerName::try_from("10.0.0.1").unwrap();
        assert!(verifier.verify_server_cert(der, &[], &other, &[], now).is_err());
    }
}
