//! One device's MLS on one server as bytes: its leaf key, certificate, OpenMLS's storage and
//! whatever the app keeps beside them, sealed with AES-256-GCM under a key from the seed.
//! Written whole after every step, so a group's state and its cursor can't drift apart.

use ed25519_dalek::SigningKey;
use openmls::prelude::*;
use openmls_traits::OpenMlsProvider;
use rand_core::{OsRng, RngCore};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};

use crate::device_certificate::DeviceCertificate;
use crate::mls::{Mls, MlsDevice};
use crate::seed::hkdf_sha256;

const FORMAT: u8 = 1;
const LABEL: &str = "gryt-rs-mls-state-v1";
const NOT_OURS: &str = "That MLS state wasn't written by this seed for this server, or it's damaged.";

fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn take<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], String> {
    let damaged = || "That MLS state is damaged.".to_string();
    let len = u32::from_be_bytes(input.get(..4).ok_or_else(damaged)?.try_into().unwrap()) as usize;
    let bytes = input.get(4..4 + len).ok_or_else(damaged)?;
    *input = &input[4 + len..];
    Ok(bytes)
}

impl Mls {
    /// Everything needed to carry on after a restart, with `app` (cursors and the like) beside it.
    pub fn snapshot(&self, app: &[u8]) -> Vec<u8> {
        let mut out = vec![FORMAT];
        put(&mut out, &self.device.secret_key());
        put(&mut out, &self.device.certificate);
        put(&mut out, self.device.device_id.as_bytes());
        put(&mut out, app);
        let values = self.provider.storage().values.read().expect("MLS storage lock");
        let mut entries: Vec<_> = values.iter().collect();
        entries.sort();
        out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (k, v) in entries {
            put(&mut out, k);
            put(&mut out, v);
        }
        out
    }

    pub fn restore(
        snapshot: &[u8],
        scope: &str,
        trust: impl Fn(&DeviceCertificate) -> bool + Send + Sync + 'static,
    ) -> Result<(Self, Vec<u8>), String> {
        let (&format, mut rest) = snapshot.split_first().ok_or(NOT_OURS)?;
        if format != FORMAT {
            return Err("That MLS state is a format this version can't read.".into());
        }
        let key: [u8; 32] = take(&mut rest)?.try_into().map_err(|_| "That MLS state is damaged.")?;
        let certificate = take(&mut rest)?.to_vec();
        let device_id = String::from_utf8(take(&mut rest)?.to_vec()).map_err(|_| "That MLS state is damaged.")?;
        let app = take(&mut rest)?.to_vec();
        let device = MlsDevice::restore(SigningKey::from_bytes(&key), certificate, device_id, scope)?;
        let mls = Mls::new(device, scope, trust);
        let count = u32::from_be_bytes(rest.get(..4).ok_or("That MLS state is damaged.")?.try_into().unwrap());
        rest = &rest[4..];
        {
            let mut values = mls.provider.storage().values.write().expect("MLS storage lock");
            for _ in 0..count {
                let k = take(&mut rest)?.to_vec();
                values.insert(k, take(&mut rest)?.to_vec());
            }
        }
        if !rest.is_empty() {
            return Err("That MLS state is damaged.".into());
        }
        Ok((mls, app))
    }

    /// A group this device is in, as the storage last had it.
    pub fn load_group(&self, group_id: &[u8]) -> Result<Option<MlsGroup>, String> {
        MlsGroup::load(self.provider.storage(), &GroupId::from_slice(group_id)).map_err(|e| format!("{e:?}"))
    }
}

fn state_key(label: &str, seed: &[u8], scope: &str) -> LessSafeKey {
    let key = hkdf_sha256(seed, label.as_bytes(), scope.as_bytes(), 32);
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("a 32-byte key"))
}

/// A fresh nonce each time: the same state is written many times over.
pub fn seal(seed: &[u8], scope: &str, snapshot: &[u8]) -> Vec<u8> {
    seal_as(LABEL, seed, scope, snapshot)
}

pub fn open(seed: &[u8], scope: &str, sealed: &[u8]) -> Result<Vec<u8>, String> {
    open_as(LABEL, seed, scope, sealed)
}

/// `seal` under another label, so each kind of file has its own key.
pub fn seal_as(label: &str, seed: &[u8], scope: &str, plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let mut buf = plain.to_vec();
    let aad = format!("{label}/{scope}");
    state_key(label, seed, scope)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad.as_bytes()), &mut buf)
        .expect("AES-GCM seals");
    let mut out = vec![FORMAT];
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&buf);
    out
}

pub fn open_as(label: &str, seed: &[u8], scope: &str, sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 1 + 12 + 16 || sealed[0] != FORMAT {
        return Err(NOT_OURS.into());
    }
    let nonce: [u8; 12] = sealed[1..13].try_into().unwrap();
    let mut buf = sealed[13..].to_vec();
    let aad = format!("{label}/{scope}");
    let plain = state_key(label, seed, scope)
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad.as_bytes()), &mut buf)
        .map_err(|_| NOT_OURS.to_string())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mls::Processed;

    const SCOPE: &str = "srv:store";

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    }

    fn seed(n: u8) -> [u8; 32] {
        std::array::from_fn(|i| n ^ i as u8)
    }

    fn trust_all(_: &DeviceCertificate) -> bool {
        true
    }

    #[test]
    fn a_restored_device_carries_on_in_its_group() {
        let (sa, sb) = (seed(1), seed(2));
        let a = Mls::new(MlsDevice::create(&sa, SCOPE, "A", now()).unwrap(), SCOPE, trust_all);
        let b = Mls::new(MlsDevice::create(&sb, SCOPE, "B", now()).unwrap(), SCOPE, trust_all);
        let (kp, _) = b.key_package(now()).unwrap();
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[kp], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let gb = b.join(&welcome).unwrap();
        let group_id = gb.group_id().as_slice().to_vec();
        let (device_id, certificate) = (b.device.device_id.clone(), b.device.certificate.clone());

        let sealed = seal(&sb, SCOPE, &b.snapshot(b"cursor 7"));
        drop((b, gb));
        assert_eq!(open(&sa, SCOPE, &sealed).err().unwrap(), NOT_OURS);
        assert_eq!(open(&sb, "srv:elsewhere", &sealed).err().unwrap(), NOT_OURS);
        let mut tampered = sealed.clone();
        tampered[20] ^= 1;
        assert_eq!(open(&sb, SCOPE, &tampered).err().unwrap(), NOT_OURS);

        let (b, app) = Mls::restore(&open(&sb, SCOPE, &sealed).unwrap(), SCOPE, trust_all).unwrap();
        assert_eq!(app, b"cursor 7");
        assert_eq!((b.device.device_id.clone(), b.device.certificate.clone()), (device_id, certificate));
        let mut gb = b.load_group(&group_id).unwrap().unwrap();
        let m = a.encrypt(&mut ga, b"after a restart").unwrap();
        assert!(matches!(b.process(&mut gb, &m).unwrap(), Processed::Application(t) if t == b"after a restart"));
        let m = b.encrypt(&mut gb, b"and back").unwrap();
        assert!(matches!(a.process(&mut ga, &m).unwrap(), Processed::Application(t) if t == b"and back"));
        assert!(Mls::restore(&[2], SCOPE, trust_all).is_err());
    }

    #[test]
    fn a_key_package_published_before_a_restart_still_opens_its_welcome() {
        let (sa, sc) = (seed(3), seed(4));
        let a = Mls::new(MlsDevice::create(&sa, SCOPE, "A", now()).unwrap(), SCOPE, trust_all);
        let c = Mls::new(MlsDevice::create(&sc, SCOPE, "C", now()).unwrap(), SCOPE, trust_all);
        let (kp, _) = c.key_package(now()).unwrap();
        let sealed = seal(&sc, SCOPE, &c.snapshot(&[]));
        drop(c);
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[kp], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let (c, _) = Mls::restore(&open(&sc, SCOPE, &sealed).unwrap(), SCOPE, trust_all).unwrap();
        let mut gc = c.join(&welcome).unwrap();
        let m = a.encrypt(&mut ga, b"hei").unwrap();
        assert!(matches!(c.process(&mut gc, &m).unwrap(), Processed::Application(t) if t == b"hei"));
    }
}
