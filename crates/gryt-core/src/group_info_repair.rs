// ts-mls 1.6.4-gryt.1 wrote external_pub without its length (RFC 9420 12.4.3.2), and fixing that breaks the signature.

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

const RATCHET_TREE: u16 = 2;
const EXTERNAL_PUB: u16 = 4;
const GROUP_INFO_TBS: &[u8] = b"MLS 1.0 GroupInfoTBS";

struct Tls<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Tls<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(out)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn vec(&mut self) -> Option<&'a [u8]> {
        let first = self.u8()?;
        let mut n = usize::from(first & 0x3f);
        let extra = match first >> 6 {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => return None,
        };
        for _ in 0..extra {
            n = (n << 8) | usize::from(self.u8()?);
        }
        self.take(n)
    }

    fn done(&self) -> bool {
        self.at == self.b.len()
    }

    fn leaf_signature_key(&mut self) -> Option<&'a [u8]> {
        self.vec()?;
        let signature_key = self.vec()?;
        self.u16()?;
        self.vec()?;
        for _ in 0..5 {
            self.vec()?;
        }
        match self.u8()? {
            1 => {
                self.take(16)?;
            }
            2 => {}
            3 => {
                self.vec()?;
            }
            _ => return None,
        }
        self.vec()?;
        self.vec()?;
        Some(signature_key)
    }
}

fn put_vec(out: &mut Vec<u8>, data: &[u8]) {
    match data.len() {
        n if n < 1 << 6 => out.push(n as u8),
        n if n < 1 << 14 => out.extend_from_slice(&(0x4000 | n as u16).to_be_bytes()),
        n => out.extend_from_slice(&(0x8000_0000 | n as u32).to_be_bytes()),
    }
    out.extend_from_slice(data);
}

struct Parts<'a> {
    context: &'a [u8],
    extensions: Vec<(u16, &'a [u8])>,
    tag: &'a [u8],
    signer: u32,
    tbs: &'a [u8],
    signature: &'a [u8],
}

fn parts(bytes: &[u8]) -> Option<Parts<'_>> {
    let mut r = Tls { b: bytes, at: 0 };
    if r.take(4)? != [0, 1, 0, 4] {
        return None;
    }
    let start = r.at;
    r.take(4)?;
    r.vec()?;
    r.take(8)?;
    for _ in 0..3 {
        r.vec()?;
    }
    let context = &bytes[start..r.at];
    let list = r.vec()?;
    let mut e = Tls { b: list, at: 0 };
    let mut extensions = Vec::new();
    while !e.done() {
        extensions.push((e.u16()?, e.vec()?));
    }
    let tag_start = r.at;
    r.vec()?;
    let tag = &bytes[tag_start..r.at];
    let signer = r.u32()?;
    let tbs = &bytes[start..r.at];
    let signature = r.vec()?;
    r.done().then_some(Parts { context, extensions, tag, signer, tbs, signature })
}

fn extension<'a>(p: &Parts<'a>, kind: u16) -> Option<&'a [u8]> {
    p.extensions.iter().find(|(t, _)| *t == kind).map(|(_, d)| *d)
}

fn bare_external_pub(p: &Parts) -> bool {
    extension(p, EXTERNAL_PUB).is_some_and(|d| d.len() == 32)
}

fn sign_content(tbs: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(tbs.len() + 32);
    put_vec(&mut out, GROUP_INFO_TBS);
    put_vec(&mut out, tbs);
    out
}

fn leaf_keys(tree: &[u8]) -> Option<Vec<Option<&[u8]>>> {
    let mut t = Tls { b: tree, at: 0 };
    let nodes = t.vec()?;
    if !t.done() {
        return None;
    }
    let mut n = Tls { b: nodes, at: 0 };
    let mut leaves = Vec::new();
    let mut index = 0usize;
    while !n.done() {
        let key = match n.u8()? {
            0 => None,
            1 => match n.u8()? {
                1 => Some(n.leaf_signature_key()?),
                2 => {
                    for _ in 0..3 {
                        n.vec()?;
                    }
                    None
                }
                _ => return None,
            },
            _ => return None,
        };
        if index % 2 == 0 {
            leaves.push(key);
        }
        index += 1;
    }
    Some(leaves)
}

fn rebuilt(p: &Parts, signer: u32, key: Option<&SigningKey>) -> Vec<u8> {
    let mut list = Vec::new();
    for (kind, data) in &p.extensions {
        list.extend_from_slice(&kind.to_be_bytes());
        if *kind == EXTERNAL_PUB && data.len() == 32 {
            let mut fixed = Vec::with_capacity(33);
            put_vec(&mut fixed, data);
            put_vec(&mut list, &fixed);
        } else {
            put_vec(&mut list, data);
        }
    }
    let mut tbs = p.context.to_vec();
    put_vec(&mut tbs, &list);
    tbs.extend_from_slice(p.tag);
    tbs.extend_from_slice(&signer.to_be_bytes());
    let signature = key.map_or_else(|| p.signature.to_vec(), |k| k.sign(&sign_content(&tbs)).to_bytes().to_vec());
    let mut out = vec![0, 1, 0, 4];
    out.extend_from_slice(&tbs);
    put_vec(&mut out, &signature);
    out
}

// For reading who's in the tree only: the signature is left as it was, so it no longer checks out.
pub fn readable(bytes: &[u8]) -> Option<Vec<u8>> {
    let p = parts(bytes)?;
    bare_external_pub(&p).then(|| rebuilt(&p, p.signer, None))
}

pub fn needs_repair(bytes: &[u8]) -> bool {
    parts(bytes).is_some_and(|p| bare_external_pub(&p))
}

pub fn signature_checks_out(bytes: &[u8]) -> bool {
    let Some(p) = parts(bytes) else { return false };
    let Some(leaves) = extension(&p, RATCHET_TREE).and_then(leaf_keys) else { return false };
    let Some(Some(key)) = leaves.get(p.signer as usize) else { return false };
    let (Ok(key), Ok(signature)) = (<[u8; 32]>::try_from(*key), Signature::from_slice(p.signature)) else { return false };
    VerifyingKey::from_bytes(&key).is_ok_and(|k| k.verify_strict(&sign_content(p.tbs), &signature).is_ok())
}

pub fn has_leaf_of(bytes: &[u8], keys: &[SigningKey]) -> bool {
    let Some(p) = parts(bytes) else { return false };
    let Some(leaves) = extension(&p, RATCHET_TREE).and_then(leaf_keys) else { return false };
    leaves.iter().flatten().any(|leaf| keys.iter().any(|k| *leaf == &k.verifying_key().to_bytes()[..]))
}

pub fn resign(bytes: &[u8], keys: &[SigningKey]) -> Result<Vec<u8>, String> {
    let p = parts(bytes).filter(bare_external_pub).ok_or("That isn't one whole MLS message.")?;
    if !signature_checks_out(bytes) {
        return Err("That GroupInfo's signature doesn't check out.".into());
    }
    let leaves = extension(&p, RATCHET_TREE).and_then(leaf_keys).ok_or("That GroupInfo has no tree.")?;
    let (index, key) = leaves
        .iter()
        .enumerate()
        .find_map(|(i, leaf)| keys.iter().find(|k| *leaf == Some(&k.verifying_key().to_bytes()[..])).map(|k| (i, k)))
        .ok_or("That GroupInfo was written by an older app, and no device whose key this one holds is in it.")?;
    Ok(rebuilt(&p, index as u32, Some(key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<u8>, SigningKey) {
        let f: serde_json::Value = serde_json::from_str(include_str!("../tests/tsmls_groupinfo_gryt1_fixture.json")).unwrap();
        let hex = |k: &str| -> Vec<u8> {
            let s = f[k].as_str().unwrap();
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
        };
        (hex("groupInfo"), SigningKey::from_bytes(&hex("phoneSignKey").try_into().unwrap()))
    }

    // As ts-mls gryt.1 writes it, external_pub left bare, signed by `key` as leaf `signer`.
    fn signed(p: &Parts, extensions: &[(u16, Vec<u8>)], key: &SigningKey) -> Vec<u8> {
        let mut list = Vec::new();
        for (kind, data) in extensions {
            list.extend_from_slice(&kind.to_be_bytes());
            put_vec(&mut list, data);
        }
        let mut tbs = p.context.to_vec();
        put_vec(&mut tbs, &list);
        tbs.extend_from_slice(p.tag);
        tbs.extend_from_slice(&p.signer.to_be_bytes());
        let mut out = vec![0, 1, 0, 4];
        out.extend_from_slice(&tbs);
        put_vec(&mut out, &key.sign(&sign_content(&tbs)).to_bytes());
        out
    }

    #[test]
    fn a_tree_with_bytes_after_it_is_refused_even_when_the_signature_covers_them() {
        let (info, phone) = fixture();
        let p = parts(&info).unwrap();
        assert_eq!(p.signer, 0);
        let same: Vec<(u16, Vec<u8>)> = p.extensions.iter().map(|(k, d)| (*k, d.to_vec())).collect();
        let again = signed(&p, &same, &phone);
        assert!(signature_checks_out(&again));
        assert!(resign(&again, std::slice::from_ref(&phone)).is_ok());

        let tree = extension(&p, RATCHET_TREE).unwrap();
        assert!(leaf_keys(tree).is_some());
        assert!(leaf_keys(&[tree, &[0]].concat()).is_none());
        let longer: Vec<(u16, Vec<u8>)> = same.iter().map(|(k, d)| (*k, if *k == RATCHET_TREE { [d.as_slice(), &[0]].concat() } else { d.clone() })).collect();
        let padded = signed(&p, &longer, &phone);
        assert!(needs_repair(&padded));
        assert!(!signature_checks_out(&padded));
        assert!(resign(&padded, &[phone]).is_err());
    }
}
