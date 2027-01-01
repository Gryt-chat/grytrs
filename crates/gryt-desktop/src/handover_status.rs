use gryt_core::handover::{self, Status};
use gryt_session::storage::Storage as _;

// A seed made on first launch and never used isn't anyone yet, so an import may replace it.
pub fn has_identity() -> bool {
    let seeded = crate::seed_store::Store.seed().ok().flatten().is_some();
    seeded && (!crate::user_store_file::servers().is_empty() || crate::account::saved_here())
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
}
