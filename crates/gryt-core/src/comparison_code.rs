use sha2::{Digest, Sha256};

use crate::peer_pins::Decision;

const GROUPS: usize = 12;
const DIGITS_PER_GROUP: usize = 5;
pub const DIGITS: usize = GROUPS * DIGITS_PER_GROUP;

pub struct Side<'a> {
    pub thumbprint: &'a str,
    pub dm_public_key: &'a str,
    pub person_public_key: Option<&'a str>,
}

pub fn code_with(own: (&str, &str), decision: &Decision) -> Option<(String, Option<i64>)> {
    let (thumbprint, dm_public_key) = decision.shown_key()?;
    let at = if let Decision::Known { pin, .. } = decision { pin.compared_at } else { None };
    let mine = Side { thumbprint: own.0, dm_public_key: own.1, person_public_key: None };
    let them = Side { thumbprint: &thumbprint, dm_public_key: &dm_public_key, person_public_key: None };
    Some((comparison_code(&mine, &them), at))
}

pub fn comparison_code(a: &Side, b: &Side) -> String {
    let mut halves: Vec<String> = [a, b]
        .iter()
        .map(|s| {
            let half: Vec<&str> = [Some(s.thumbprint), Some(s.dm_public_key), s.person_public_key].into_iter().flatten().collect();
            serde_json::to_string(&half).expect("strings serialise")
        })
        .collect();
    halves.sort();
    let digest = Sha256::digest(serde_json::to_string(&halves).expect("strings serialise"));
    let mut bytes = Vec::with_capacity(DIGITS);
    for block in 0u8.. {
        if bytes.len() >= DIGITS {
            break;
        }
        bytes.extend_from_slice(&Sha256::new().chain_update(digest).chain_update([block]).finalize());
    }
    let digits: String = bytes[..DIGITS].iter().map(|b| char::from(b'0' + b % 10)).collect();
    digits.as_bytes().chunks(DIGITS_PER_GROUP).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ")
}
