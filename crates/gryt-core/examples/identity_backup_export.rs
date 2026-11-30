use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::identity_backup::{export, Key};
use serde_json::json;
use sha2::{Digest, Sha256};

fn main() {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let secret = |i: usize| Sha256::digest(format!("gryt-backup-export-{i}")).to_vec();
    let cases: [(Option<[u8; 32]>, &[(&str, Option<&str>)]); 4] = [
        (Some(Sha256::digest("gryt-backup-export-seed").into()), &[("srv:abc123", Some("chat.example.org")), ("srv:9f2c41d0", None)]),
        (None, &[("srv:x", None)]),
        (Some([7; 32]), &[]),
        (Some([0xff; 32]), &[("srv:æøå-ünï \"quoted\"", Some("localhost:5001")), ("chat.example.org", Some("chat.example.org")), ("srv:z", None)]),
    ];
    let mut n = 0;
    for (seed, keys) in cases {
        let keys: Vec<Key> = keys
            .iter()
            .map(|(scope, host)| {
                n += 1;
                Key { scope: scope.to_string(), host: host.map(str::to_string), identity: Identity::from_secret(&secret(n), SELF_ISSUER).unwrap() }
            })
            .collect();
        let at = 1_764_496_800_123 + n as i64;
        let inputs = json!({
            "seed": seed.map(|s| hex(&s)),
            "exportedAtMs": at,
            "keys": keys.iter().map(|k| json!({ "scope": k.scope, "host": k.host, "d": hex(&k.identity.secret_bytes()) })).collect::<Vec<_>>(),
        });
        println!("{}", json!({ "inputs": inputs, "file": export(seed.as_ref(), &keys, at) }));
    }
}
