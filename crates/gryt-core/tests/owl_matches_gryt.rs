//! Every owl in `owl_fixtures.tsv` was drawn by the real `@gryt/owl`, and its
//! SHA-256 written down by `scripts/owl-data.ts`. The Rust has to match each.

use sha2::{Digest, Sha256};

#[test]
fn every_fixture_owl_matches_the_js() {
    let fixtures = include_str!("owl_fixtures.tsv");
    let mut wrong = Vec::new();
    let mut checked = 0;
    for line in fixtures.lines().filter(|l| !l.is_empty()) {
        let (name, want) = line.split_once('\t').expect("name<TAB>hash");
        let name: String = serde_json::from_str(name).expect("a JSON string");
        let seed = gryt_core::owl::avatar_seed(&name).expect("fixtures have seeds");
        let svg = gryt_core::owl::svg(&seed, 256);
        let got: String = Sha256::digest(svg.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        checked += 1;
        if got != want {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "{} of {checked} owls differ, first: {:?}", wrong.len(), wrong.first());
}
