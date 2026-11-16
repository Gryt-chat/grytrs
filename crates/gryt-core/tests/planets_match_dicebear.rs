//! Every server icon in `planets_fixtures.tsv` was drawn by the real
//! `@dicebear/core`, and its SHA-256 written down by `scripts/planets-data.ts`.

use sha2::{Digest, Sha256};

#[test]
fn every_fixture_planet_matches_dicebear() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for line in include_str!("planets_fixtures.tsv").lines().filter(|l| !l.is_empty()) {
        let (seed, want) = line.split_once('\t').expect("seed<TAB>hash");
        let seed: String = serde_json::from_str(seed).expect("a JSON string");
        let svg = gryt_core::planets::svg(&seed);
        let got: String = Sha256::digest(svg.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        checked += 1;
        if got != want {
            wrong.push(seed);
        }
    }
    assert!(wrong.is_empty(), "{} of {checked} planets differ, first: {:?}", wrong.len(), wrong.first());
}
