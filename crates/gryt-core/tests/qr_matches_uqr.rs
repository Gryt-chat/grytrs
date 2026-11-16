//! Every code in `qr_fixtures.tsv` was drawn by uqr, the encoder Gryt uses,
//! and its SHA-256 written down by `scripts/qr-fixtures.ts`.

use gryt_core::qr::{encode, Ecc};
use sha2::{Digest, Sha256};

#[test]
fn every_fixture_code_matches_uqr() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for line in include_str!("qr_fixtures.tsv").lines().filter(|l| !l.is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let ecc = match cols[0] {
            "L" => Ecc::Low,
            "M" => Ecc::Medium,
            "Q" => Ecc::Quartile,
            _ => Ecc::High,
        };
        let text: String = serde_json::from_str(cols[1]).expect("a JSON string");
        let qr = encode(&text, ecc).expect("it fits");
        let bits: String = qr.modules.iter().map(|&d| if d { '1' } else { '0' }).collect();
        let hash: String = Sha256::digest(bits.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        let got = format!("{}\t{}\t{hash}", qr.version, qr.mask);
        checked += 1;
        if got != cols[2..].join("\t") {
            wrong.push(format!("{} {:.30} want {} {} got {} {}", cols[0], text, cols[2], cols[3], qr.version, qr.mask));
        }
    }
    assert!(wrong.is_empty(), "{} of {checked} codes differ, first: {:?}", wrong.len(), wrong.first());
}
