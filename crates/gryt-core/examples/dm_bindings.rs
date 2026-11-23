//! DM key bindings signed here, one JSON line each, for `scripts/crypto-fixtures.ts`
//! to check with `@gryt/crypto`:
//!   cargo run -q -p gryt-core --example dm_bindings > /tmp/rust.jsonl

use gryt_core::identity::b64url;
use gryt_core::{dm_binding, seed};
use sha2::{Digest, Sha256};

fn main() {
    for i in 0..12u32 {
        let s: [u8; 32] = Sha256::digest(format!("rust-binding-{i}")).into();
        let scope = ["srv:abc123", "localhost:5001", "srv:æøå-ünï"][i as usize % 3];
        let id = seed::local_identity(&s, scope).unwrap();
        let dm = seed::dm_key_pair(&s, scope).unwrap().public_key;
        let iat = 1_790_000_000 + i64::from(i);
        let binding = dm_binding::sign(&id, &dm, scope, iat);
        assert_eq!(dm_binding::verify(&binding, scope).unwrap().dm_public_key, dm);
        let row = serde_json::json!({ "binding": binding, "scope": scope, "dm": b64url(&dm), "thumbprint": id.public_jwk().thumbprint(), "iat": iat });
        println!("{row}");
    }
}
