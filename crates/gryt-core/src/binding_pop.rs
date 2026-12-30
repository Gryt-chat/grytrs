use crate::lang::tr;
use crate::trf;
use curve25519_dalek::edwards::EdwardsPoint;
use curve25519_dalek::montgomery::MontgomeryPoint;
use curve25519_dalek::scalar::Scalar;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha512};

use crate::server_pins::base64url_decode;

pub const PERSON_POP_CONTEXT: &str = "gryt-mls-person-pop-v1";
pub const DM_POP_CONTEXT: &str = "gryt-dm-key-pop-v1";

const HASH1_PREFIX: [u8; 32] = {
    let mut p = [0xff; 32];
    p[0] = 0xfe;
    p
};

const P_MINUS_ONE: [u8; 32] = {
    let mut p = [0xff; 32];
    p[0] = 0xec;
    p[31] = 0x7f;
    p
};

fn prefixed(out: &mut Vec<u8>, value: &str, width: usize, what: &str) -> Result<(), String> {
    let len = value.len();
    if len == 0 || len >= 1 << (8 * width) {
        return Err(trf!("A binding's {what} is empty or too long.", what));
    }
    out.extend_from_slice(&(len as u16).to_be_bytes()[2 - width..]);
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

pub fn message(context: &str, scope: &str, sub: &str, thumbprint: &str, iat: f64, prev: Option<&str>) -> Result<Vec<u8>, String> {
    if !(0.0..=9_007_199_254_740_991.0).contains(&iat) || iat.fract() != 0.0 {
        return Err(tr("A binding's time is a whole number of seconds.").into());
    }
    let mut out = context.as_bytes().to_vec();
    prefixed(&mut out, scope, 2, "scope")?;
    prefixed(&mut out, sub, 2, "member id")?;
    prefixed(&mut out, thumbprint, 1, "thumbprint")?;
    out.extend_from_slice(&(iat as u64).to_be_bytes());
    if let Some(prev) = prev {
        prefixed(&mut out, prev, 2, "previous member id")?;
    }
    Ok(out)
}

pub fn proof_json(sub: &str, prev: Option<&str>, pop: &[u8; 64]) -> String {
    let prev = prev.map(|p| format!(r#","prev":{}"#, Value::from(p))).unwrap_or_default();
    format!(r#","sub":{}{prev},"pop":"{}""#, Value::from(sub), crate::identity::b64url(pop))
}

pub fn proven_prev(payload: &Value, proven: bool) -> Option<String> {
    payload.get("prev").and_then(Value::as_str).filter(|_| proven).map(String::from)
}

fn wide(parts: &[&[u8]]) -> Scalar {
    let mut h = Sha512::new();
    parts.iter().for_each(|p| h.update(p));
    Scalar::from_bytes_mod_order_wide(&h.finalize().into())
}

pub fn xeddsa_sign(x25519_private_key: &[u8; 32], message: &[u8], random: &[u8; 64]) -> [u8; 64] {
    let mut clamped = *x25519_private_key;
    clamped[0] &= 248;
    clamped[31] &= 127;
    clamped[31] |= 64;
    let k = Scalar::from_bytes_mod_order(clamped);
    let mut public_key = EdwardsPoint::mul_base(&k).compress().to_bytes();
    let a = if public_key[31] & 0x80 != 0 { -k } else { k };
    public_key[31] &= 0x7f;
    let r = wide(&[&HASH1_PREFIX, a.as_bytes(), message, random]);
    let big_r = EdwardsPoint::mul_base(&r).compress().to_bytes();
    let s = r + wide(&[&big_r, &public_key, message]) * a;
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&big_r);
    out[32..].copy_from_slice(s.as_bytes());
    out
}

pub fn ed25519_verify(public_key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(signature)) = (VerifyingKey::from_bytes(public_key), Signature::from_slice(signature)) else { return false };
    key.verify_strict(message, &signature).is_ok()
}

pub fn xeddsa_verify(x25519_public_key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    if x25519_public_key.iter().rev().cmp(P_MINUS_ONE.iter().rev()).is_ge() {
        return false;
    }
    let Some(point) = MontgomeryPoint(*x25519_public_key).to_edwards(0) else { return false };
    ed25519_verify(&point.compress().to_bytes(), message, signature)
}

pub fn check(payload: &Value, context: &str, thumbprint: &str, member: Option<&str>, verify: impl Fn(&[u8], &[u8]) -> bool) -> Result<bool, String> {
    let (sub, pop) = (payload.get("sub"), payload.get("pop"));
    if sub.is_none() && pop.is_none() {
        return Ok(false);
    }
    let (Some(Value::String(sub)), Some(Value::String(pop))) = (sub, pop) else {
        return Err(tr("That binding names a member without a proof, or the other way round.").into());
    };
    if member.is_some_and(|m| m != sub) {
        return Err(tr("That binding was signed for a different member.").into());
    }
    let scope = payload.get("scope").and_then(Value::as_str).unwrap_or_default();
    let iat = payload.get("iat").and_then(Value::as_f64).unwrap_or(-1.0);
    let prev = match payload.get("prev") {
        None => None,
        Some(Value::String(p)) => Some(p.as_str()),
        Some(_) => return Err(tr("That binding's previous member id isn't text.").into()),
    };
    let message = message(context, scope, sub, thumbprint, iat, prev)?;
    let signature = base64url_decode(pop).ok_or(tr("Not base64url"))?;
    if !verify(&message, &signature) {
        return Err(tr("That binding's proof of possession does not check out.").into());
    }
    Ok(member.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use curve25519_dalek::traits::IsIdentity;
    use crate::identity::{Identity, SELF_ISSUER};
    use crate::{dm_binding, person_key, seed};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn arr<const N: usize>(s: &str) -> [u8; N] {
        hex(s).try_into().unwrap()
    }

    const SCOPE: &str = "srv:vectors";
    const SUB: &str = "user_bob";
    const IAT: i64 = 1_765_400_000;
    const THUMB: &str = "6UoWwDCkLjV0J-pQG8c0THxbVhBcpR0AZDift1Yl5DM";
    const PERSON_MESSAGE: &str = "677279742d6d6c732d706572736f6e2d706f702d7631000b7372763a766563746f72730008757365725f626f622b36556f577744436b4c6a56304a2d7051473863305448786256684263705230415a4469667431596c35444d000000006939ddc0";
    const PERSON_POP: &str = "abe6a17e22a57dfbd5bf793415d21a159200a54f3714eb1fe584658a071410a4720b359bac559a38371f85bdd0ea7c2ff12123cd05aae3a43430058f48463400";
    const DM_MESSAGE: &str = "677279742d646d2d6b65792d706f702d7631000b7372763a766563746f72730008757365725f626f622b36556f577744436b4c6a56304a2d7051473863305448786256684263705230415a4469667431596c35444d000000006939ddc0";
    const DM_POP: &str = "20b53ff9ea520e76669b0ae82147884a58e72ecb15086fffe84a31a874592edd0d995ffc28b64bade507715c0832a63d58c2260f91cce8304de21ab90b38f906";

    fn vector_seed() -> Vec<u8> {
        (0..32).map(|i| ((7 * i + 7) % 251) as u8).collect()
    }

    fn z() -> [u8; 64] {
        std::array::from_fn(|i| i as u8)
    }

    #[test]
    fn the_design_vectors_sign_and_verify_identically() {
        let seed = vector_seed();
        assert_eq!(seed, hex("070e151c232a31383f464d545b626970777e858c939aa1a8afb6bdc4cbd2d9e0"));
        let identity = Identity::from_secret(&(1..=32).collect::<Vec<u8>>(), SELF_ISSUER).unwrap();
        let jwk = identity.public_jwk();
        assert_eq!((jwk.x.as_str(), jwk.y.as_str()), ("UVw9brnjlrkE0_7Kf1T9zQzB6Ze_N13KUVrQpsO0A18", "RTa-OlDzGPv5pUdZAqIhUCvvDVfgjFOyzApW8X2fk1Q"));
        assert_eq!(jwk.thumbprint(), THUMB);

        let person = person_key::derive(&seed, SCOPE).unwrap();
        assert_eq!(person.private_key, arr::<32>("0f2cbe02075f40b0504dd5eae2c3c34f5b3d81d7a8b0deec9110ed11ca14dd85"));
        assert_eq!(person.public_key, arr::<32>("d8f5cef95460c0edbb61f083a18483c3cdb06635e79c934a2197d9207f323811"));
        let m = message(PERSON_POP_CONTEXT, SCOPE, SUB, THUMB, IAT as f64, None).unwrap();
        assert_eq!(m, hex(PERSON_MESSAGE));
        let pop = ed25519_dalek::Signer::sign(&ed25519_dalek::SigningKey::from_bytes(&person.private_key), &m).to_bytes();
        assert_eq!(pop, arr::<64>(PERSON_POP));
        assert!(ed25519_verify(&person.public_key, &m, &pop));

        let dm = seed::dm_key_pair(&seed, SCOPE).unwrap();
        assert_eq!(dm.private_key, arr::<32>("ca18f6080688a5c1ac3b83eae0962fe3fbf036cef360a2000cdae6c8c042a57d"));
        assert_eq!(dm.public_key, arr::<32>("87530ea4d52784a5f89991c3644d91aeb5c79304f7d15d0851f8e20395a96d75"));
        let m = message(DM_POP_CONTEXT, SCOPE, SUB, THUMB, IAT as f64, None).unwrap();
        assert_eq!(m, hex(DM_MESSAGE));
        assert_eq!(xeddsa_sign(&dm.private_key, &m, &z()), arr::<64>(DM_POP));
        assert!(xeddsa_verify(&dm.public_key, &m, &arr::<64>(DM_POP)));
        assert!(!xeddsa_verify(&dm.public_key, &hex(PERSON_MESSAGE), &arr::<64>(DM_POP)));

        let random = xeddsa_sign(&dm.private_key, &m, &[9; 64]);
        assert_ne!(random, arr::<64>(DM_POP));
        assert!(xeddsa_verify(&dm.public_key, &m, &random));
    }

    #[test]
    fn the_prev_vectors_sign_and_verify_identically() {
        const TAIL: &str = "000b7372763a766563746f72730008757365725f626f622b36556f577744436b4c6a56304a2d7051473863305448786256684263705230415a4469667431596c35444d000000006939ddc0000a757365725f6775657374";
        let seed = vector_seed();
        let person = person_key::derive(&seed, SCOPE).unwrap();
        let m = message(PERSON_POP_CONTEXT, SCOPE, SUB, THUMB, IAT as f64, Some("user_guest")).unwrap();
        assert_eq!(m, [PERSON_POP_CONTEXT.as_bytes(), &hex(TAIL)].concat());
        let pop = ed25519_dalek::Signer::sign(&ed25519_dalek::SigningKey::from_bytes(&person.private_key), &m).to_bytes();
        assert_eq!(pop, arr::<64>("490cef82a5db94ae9f615973e7a404df3bd41aa4fd2514ac44be46a5c6f6186deea421a264310fa0b99daa354215a0d37f123746a41ef76c50fb68f2cda22a0d"));

        let dm = seed::dm_key_pair(&seed, SCOPE).unwrap();
        let m = message(DM_POP_CONTEXT, SCOPE, SUB, THUMB, IAT as f64, Some("user_guest")).unwrap();
        assert_eq!(m, [DM_POP_CONTEXT.as_bytes(), &hex(TAIL)].concat());
        let pop = arr::<64>("45fc0925007d7a1d0cf1bccf26cec9f77090c6abb40995c62e1dc2780477fe104d5b0adbdf8ca8c8159fe5e82e8fd48d0e1d4bb469c93e7297705da285f09e00");
        assert_eq!(xeddsa_sign(&dm.private_key, &m, &z()), pop);
        assert!(xeddsa_verify(&dm.public_key, &m, &pop));

        let identity = Identity::from_secret(&(1..=32).collect::<Vec<u8>>(), SELF_ISSUER).unwrap();
        let binding = dm_binding::sign_proven(&identity, &dm, SCOPE, SUB, Some("user_guest"), IAT).unwrap();
        assert_eq!(dm_binding::verify(&binding, SCOPE, Some(SUB)).unwrap().prev.as_deref(), Some("user_guest"));
        assert_eq!(dm_binding::verify(&binding, SCOPE, None).unwrap().prev, None);
        let binding = person_key::sign_proven_binding(&identity, &person, SCOPE, SUB, Some("user_guest"), IAT).unwrap();
        assert_eq!(person_key::verify_binding(&binding, SCOPE, Some(SUB)).unwrap().prev.as_deref(), Some("user_guest"));

        let ok = |_: &[u8], _: &[u8]| true;
        let payload = serde_json::json!({ "scope": SCOPE, "iat": IAT, "sub": SUB, "pop": "AAAA", "prev": 7 });
        assert!(check(&payload, DM_POP_CONTEXT, THUMB, Some(SUB), ok).is_err());
        let signed_without = serde_json::json!({ "scope": SCOPE, "iat": IAT, "sub": SUB, "pop": crate::identity::b64url(&arr::<64>(DM_POP)), "prev": "user_guest" });
        assert!(check(&signed_without, DM_POP_CONTEXT, THUMB, Some(SUB), |m, s| xeddsa_verify(&dm.public_key, m, s)).is_err());
    }

    #[test]
    fn bindings_carry_a_pop_that_verifies_for_their_member_only() {
        let seed = vector_seed();
        let identity = Identity::from_secret(&(1..=32).collect::<Vec<u8>>(), SELF_ISSUER).unwrap();
        let person = person_key::derive(&seed, SCOPE).unwrap();
        let binding = person_key::sign_proven_binding(&identity, &person, SCOPE, SUB, None, IAT).unwrap();
        let payload: Value = serde_json::from_slice(&base64url_decode(binding.split('.').nth(1).unwrap()).unwrap()).unwrap();
        assert_eq!(payload["pop"], crate::identity::b64url(&arr::<64>(PERSON_POP)));
        assert!(person_key::verify_binding(&binding, SCOPE, Some(SUB)).unwrap().proven);
        assert!(!person_key::verify_binding(&binding, SCOPE, None).unwrap().proven);
        assert_eq!(person_key::verify_binding(&binding, SCOPE, Some("user_mallory")).unwrap_err(), "That binding was signed for a different member.");
        assert!(person_key::verify_binding(&binding, "srv:other", Some(SUB)).is_err());

        let dm = seed::dm_key_pair(&seed, SCOPE).unwrap();
        let binding = dm_binding::sign_proven(&identity, &dm, SCOPE, SUB, None, IAT).unwrap();
        assert!(dm_binding::verify(&binding, SCOPE, Some(SUB)).unwrap().proven);
        assert!(dm_binding::verify(&binding, SCOPE, Some("user_mallory")).is_err());
        assert!(dm_binding::verify(&binding, "srv:other", Some(SUB)).is_err());
        assert!(!dm_binding::verify(&dm_binding::sign(&identity, &dm.public_key, SCOPE, IAT), SCOPE, Some(SUB)).unwrap().proven);
    }

    #[test]
    fn a_pop_for_another_scope_or_member_or_half_a_pop_is_refused() {
        let ok = |_: &[u8], _: &[u8]| true;
        let payload = |extra: Value| {
            let mut p = serde_json::json!({ "scope": SCOPE, "iat": IAT });
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            p
        };
        assert_eq!(check(&payload(serde_json::json!({})), DM_POP_CONTEXT, THUMB, Some(SUB), ok), Ok(false));
        assert!(check(&payload(serde_json::json!({ "sub": SUB })), DM_POP_CONTEXT, THUMB, Some(SUB), ok).is_err());
        assert!(check(&payload(serde_json::json!({ "pop": "AAAA" })), DM_POP_CONTEXT, THUMB, Some(SUB), ok).is_err());
        assert!(check(&payload(serde_json::json!({ "sub": null, "pop": "AAAA" })), DM_POP_CONTEXT, THUMB, Some(SUB), ok).is_err());
        assert!(check(&payload(serde_json::json!({ "sub": "", "pop": "AAAA" })), DM_POP_CONTEXT, THUMB, Some(""), ok).is_err());

        let dm = seed::dm_key_pair(&vector_seed(), SCOPE).unwrap();
        let verify = |m: &[u8], s: &[u8]| xeddsa_verify(&dm.public_key, m, s);
        let proven = serde_json::json!({ "sub": SUB, "pop": crate::identity::b64url(&arr::<64>(DM_POP)) });
        assert_eq!(check(&payload(proven.clone()), DM_POP_CONTEXT, THUMB, Some(SUB), verify), Ok(true));
        let mut elsewhere = payload(proven);
        elsewhere["scope"] = "srv:other".into();
        assert!(check(&elsewhere, DM_POP_CONTEXT, THUMB, None, verify).is_err());
        assert!(check(&payload(serde_json::json!({ "sub": SUB, "pop": crate::identity::b64url(&arr::<64>(DM_POP)) })), PERSON_POP_CONTEXT, THUMB, None, verify).is_err());
        assert!(check(&payload(serde_json::json!({ "sub": SUB, "pop": crate::identity::b64url(&arr::<64>(DM_POP)) })), DM_POP_CONTEXT, "another-thumbprint", None, verify).is_err());
    }

    #[test]
    fn small_order_keys_and_out_of_range_u_are_refused() {
        let m = hex(DM_MESSAGE);
        let mut identity_sig = [0u8; 64];
        identity_sig[0] = 1;
        for u in [[0u8; 32], { let mut u = [0u8; 32]; u[0] = 1; u }, P_MINUS_ONE] {
            assert!(!xeddsa_verify(&u, &m, &identity_sig));
        }
        let dm = seed::dm_key_pair(&vector_seed(), SCOPE).unwrap();
        let sig = xeddsa_sign(&dm.private_key, &m, &z());
        let mut high = dm.public_key;
        high[31] |= 0x80;
        assert!(!xeddsa_verify(&high, &m, &sig));
        let mut p = P_MINUS_ONE;
        p[0] = 0xed;
        assert!(!xeddsa_verify(&p, &m, &sig));
        let identity_point = EdwardsPoint::mul_base(&Scalar::ZERO).compress().to_bytes();
        assert!(!ed25519_verify(&identity_point, &m, &identity_sig));
    }

    #[test]
    fn non_canonical_r_and_s_and_a_torsion_r_are_refused() {
        let m = hex(DM_MESSAGE);
        let dm = seed::dm_key_pair(&vector_seed(), SCOPE).unwrap();
        let good = arr::<64>(DM_POP);
        assert!(xeddsa_verify(&dm.public_key, &m, &good));

        let l = Scalar::from_bytes_mod_order([0; 32]) - Scalar::ONE;
        let s = Scalar::from_canonical_bytes(good[32..].try_into().unwrap()).unwrap();
        let (s_plus_l, carry) = add_le(s.as_bytes(), l.as_bytes(), 1);
        assert!(!carry);
        let mut bad_s = good;
        bad_s[32..].copy_from_slice(&s_plus_l);
        assert!(!xeddsa_verify(&dm.public_key, &m, &bad_s));

        let mut bad_r = good;
        bad_r[..32].copy_from_slice(&[0xee, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]);
        assert!(!xeddsa_verify(&dm.public_key, &m, &bad_r));

        let mut clamped = dm.private_key;
        clamped[0] &= 248;
        clamped[31] &= 127;
        clamped[31] |= 64;
        let k = Scalar::from_bytes_mod_order(clamped);
        let e = EdwardsPoint::mul_base(&k).compress().to_bytes();
        let a = if e[31] & 0x80 != 0 { -k } else { k };
        let mut public_key = e;
        public_key[31] &= 0x7f;
        let torsion = curve25519_dalek::edwards::CompressedEdwardsY([0; 32]).decompress().unwrap();
        assert!(torsion.is_small_order());
        let r = Scalar::from_bytes_mod_order([3; 32]);
        let big_r = (EdwardsPoint::mul_base(&r) + torsion).compress().to_bytes();
        let s = r + wide(&[&big_r, &public_key, &m]) * a;
        let mut torsion_sig = [0u8; 64];
        torsion_sig[..32].copy_from_slice(&big_r);
        torsion_sig[32..].copy_from_slice(s.as_bytes());
        let cofactored = (EdwardsPoint::mul_base(&s) - wide(&[&big_r, &public_key, &m]) * curve25519_dalek::edwards::CompressedEdwardsY(public_key).decompress().unwrap() - curve25519_dalek::edwards::CompressedEdwardsY(big_r).decompress().unwrap()).mul_by_cofactor();
        assert!(cofactored.is_identity());
        assert!(!xeddsa_verify(&dm.public_key, &m, &torsion_sig));
    }

    fn add_le(a: &[u8; 32], b: &[u8; 32], extra: u16) -> ([u8; 32], bool) {
        let mut out = [0u8; 32];
        let mut carry = extra;
        for i in 0..32 {
            let v = a[i] as u16 + b[i] as u16 + carry;
            out[i] = v as u8;
            carry = v >> 8;
        }
        (out, carry != 0)
    }
}
