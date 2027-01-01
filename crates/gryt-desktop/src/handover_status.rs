use gryt_core::handover::{self, Status};
use gryt_session::storage::Storage as _;

// A seed made on first launch and never used isn't anyone yet, so an import may replace it.
pub fn has_identity() -> bool {
    let seeded = crate::seed_store::Store.seed().ok().flatten().is_some();
    used(seeded, !crate::user_store_file::servers().is_empty(), crate::account::saved_here(), crate::seed_store::in_icloud())
}

// A seed in iCloud Keychain is the phone's, so it counts even unused, and even when it can't be read.
fn used(seeded: bool, joined: bool, signed_in: bool, in_icloud: bool) -> bool {
    in_icloud || seeded && (joined || signed_in)
}

pub fn own_fingerprint() -> Option<String> {
    crate::seed_store::Store.seed().ok().flatten().and_then(|s| handover::fingerprint(&s))
}

pub fn other_fingerprints() -> Vec<String> {
    let active = crate::accounts::active();
    crate::accounts::all().into_iter().filter(|e| e.id != active).filter_map(|e| crate::accounts::with(&e.id, own_fingerprint)).collect()
}

pub fn status() -> Status {
    Status {
        version: env!("CARGO_PKG_VERSION").into(),
        handover_protocol: handover::PROTOCOL,
        has_identity: has_identity(),
        person_key_fingerprint: own_fingerprint(),
        other_accounts: other_fingerprints(),
    }
}

pub fn print() -> ! {
    let line = serde_json::to_string(&status()).unwrap_or_default();
    println!("{line}");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_nobody_used_is_not_an_identity_and_its_fingerprint_still_shows() {
        let _ = std::fs::remove_file(crate::seed_store::dev_seed_file().unwrap());
        assert!(!has_identity());
        assert_eq!(status().person_key_fingerprint, None);
        let seed = gryt_core::seed::generate_seed();
        crate::seed_store::Store.put_seed(&seed).unwrap();
        assert!(!has_identity());
        assert_eq!(status().person_key_fingerprint, handover::fingerprint(&seed));
        crate::user_store_file::save_server("a.example", "A");
        assert!(has_identity());
        crate::user_store_file::forget_server("a.example");
    }

    #[test]
    fn a_different_seed_in_icloud_is_another_identity_and_the_same_one_is_same() {
        use handover::{decide, Case};
        let (phone, electron) = ("phone", "electron");
        assert_eq!(decide(used(true, false, false, true), Some(phone), &[], electron, false), Err("other_identity"));
        assert_eq!(decide(used(true, false, false, true), Some(phone), &[], electron, true), Ok(Case::Added));
        assert_eq!(decide(used(true, false, false, true), Some(electron), &[], electron, false), Ok(Case::Same));
        assert_eq!(decide(used(true, false, false, false), Some(phone), &[], electron, false), Ok(Case::Fresh));
        assert_eq!(decide(used(false, false, false, true), None, &[], electron, false), Err("other_identity"), "an iCloud item that can't be read");
    }
}
