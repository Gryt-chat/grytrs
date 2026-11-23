//! OpenMLS against ts-mls as `@gryt/crypto` drives it, live: `scripts/mls-peer.ts` is the
//! other member. Needs bun and the crypto source; the script's header says how to set it up.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use gryt_core::mls::{Mls, MlsDevice, Processed};
use gryt_core::person_key;
use serde_json::{json, Value};

const SCOPE: &str = "srv:mls-interop";

struct Peer {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Peer {
    fn start(seed: &[u8; 32]) -> Self {
        let src = std::env::var("GRYT_CRYPTO_SRC").expect("GRYT_CRYPTO_SRC=<dir>/src");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/mls-peer.ts");
        let mut child = Command::new("bun")
            .args(["run", script, &src])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("bun");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut peer = Self { _child: child, stdin, stdout };
        peer.ok(json!({"op": "device", "seed": hex(seed), "scope": SCOPE, "name": "TS peer"}));
        peer
    }

    fn call(&mut self, request: Value) -> Result<Value, String> {
        writeln!(self.stdin, "{request}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        match reply.get("error") {
            Some(e) => Err(e.as_str().unwrap().to_string()),
            None => Ok(reply["ok"].clone()),
        }
    }

    fn ok(&mut self, request: Value) -> Value {
        let op = request["op"].clone();
        self.call(request).unwrap_or_else(|e| panic!("{op}: {e}"))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn seed(n: u8) -> [u8; 32] {
    std::array::from_fn(|i| n.wrapping_mul(31).wrapping_add(i as u8))
}

fn person(seed: &[u8; 32]) -> [u8; 32] {
    person_key::derive(seed, SCOPE).unwrap().public_key
}

fn rust(seed: &[u8; 32], trusted: Vec<[u8; 32]>) -> Mls {
    let device = MlsDevice::create(seed, SCOPE, "Rust", now()).unwrap();
    Mls::new(device, SCOPE, move |c| trusted.contains(&c.person_public_key))
}

fn application(p: Processed) -> String {
    match p {
        Processed::Application(b) => String::from_utf8(b).unwrap(),
        _ => panic!("not an application message"),
    }
}

#[test]
#[ignore = "needs bun and GRYT_CRYPTO_SRC; see scripts/mls-peer.ts"]
fn rust_joins_a_group_made_in_ts_and_messages_go_both_ways() {
    let (a, b) = (seed(1), seed(2));
    let mut ts = Peer::start(&a);
    let me = rust(&b, vec![person(&a), person(&b)]);

    let (kp, _) = me.key_package(now()).unwrap();
    let read = ts.ok(json!({"op": "read_key_package", "keyPackage": hex(&kp)}));
    assert_eq!(read["deviceId"], me.device.device_id.as_str());

    ts.ok(json!({"op": "create"}));
    let added = ts.ok(json!({"op": "add", "keyPackages": [hex(&kp)]}));
    ts.ok(json!({"op": "merge"}));
    let mut group = me.join(&unhex(&added["welcome"])).unwrap();
    assert_eq!(me.members(&group).unwrap().len(), 2);

    let sent = me.encrypt(&mut group, "hei fra rust".as_bytes()).unwrap();
    assert_eq!(ts.ok(json!({"op": "process", "message": hex(&sent)}))["text"], "hei fra rust");
    let back = ts.ok(json!({"op": "encrypt", "text": "og tilbake fra ts"}));
    assert_eq!(application(me.process(&mut group, &unhex(&back["message"])).unwrap()), "og tilbake fra ts");
    // A second round, so the sender ratchets have moved on both sides.
    let sent = me.encrypt(&mut group, &[0xf0, 0x9f, 0xa6, 0x89]).unwrap();
    assert_eq!(ts.ok(json!({"op": "process", "message": hex(&sent)}))["text"], "🦉");
}

#[test]
#[ignore = "needs bun and GRYT_CRYPTO_SRC; see scripts/mls-peer.ts"]
fn ts_joins_a_group_made_in_rust_and_messages_go_both_ways() {
    let (a, b) = (seed(3), seed(4));
    let mut ts = Peer::start(&a);
    let me = rust(&b, vec![person(&a), person(&b)]);

    let kp = unhex(&ts.ok(json!({"op": "key_package"}))["keyPackage"]);
    let info = me.read_key_package(&kp, now()).unwrap();
    assert_eq!(info.certificate.person_public_key, person(&a));

    let mut group = me.create_group(None).unwrap();
    let added = me.add(&mut group, &[kp], now()).unwrap();
    me.merge(&mut group).unwrap();
    let joined = ts.ok(json!({"op": "join", "welcome": hex(added.welcome.as_ref().unwrap())}));
    assert_eq!(joined["epoch"], 1);
    assert_eq!(ts.ok(json!({"op": "members"}))["deviceIds"].as_array().unwrap().len(), 2);

    let back = ts.ok(json!({"op": "encrypt", "text": "hallo"}));
    assert_eq!(application(me.process(&mut group, &unhex(&back["message"])).unwrap()), "hallo");
    let long = "x".repeat(5000);
    let sent = me.encrypt(&mut group, long.as_bytes()).unwrap();
    assert_eq!(ts.ok(json!({"op": "process", "message": hex(&sent)}))["text"], long.as_str());
}

#[test]
#[ignore = "needs bun and GRYT_CRYPTO_SRC; see scripts/mls-peer.ts"]
fn each_side_refuses_a_device_whose_person_it_does_not_trust() {
    let (a, b) = (seed(5), seed(6));
    let mut ts = Peer::start(&a);
    ts.ok(json!({"op": "trust", "personKeys": [hex(&person(&a))]}));
    let me = rust(&b, vec![person(&b)]);

    let (kp, _) = me.key_package(now()).unwrap();
    ts.ok(json!({"op": "create"}));
    assert!(ts.call(json!({"op": "add", "keyPackages": [hex(&kp)]})).is_err(), "ts added an untrusted device");

    let ts_kp = unhex(&ts.ok(json!({"op": "key_package"}))["keyPackage"]);
    let mut group = me.create_group(None).unwrap();
    assert_eq!(me.add(&mut group, &[ts_kp], now()).err().unwrap(), "A device in that group has no certificate we trust.");

    // TS trusts Rust again and adds it to a group it shares with nobody Rust trusts.
    ts.ok(json!({"op": "trust"}));
    ts.ok(json!({"op": "create"}));
    let added = ts.ok(json!({"op": "add", "keyPackages": [hex(&kp)]}));
    assert_eq!(me.join(&unhex(&added["welcome"])).err().unwrap(), "A device in that group has no certificate we trust.");
}

#[test]
#[ignore = "needs bun and GRYT_CRYPTO_SRC; see scripts/mls-peer.ts"]
fn key_packages_are_read_the_same_way_on_both_sides() {
    let (a, b) = (seed(7), seed(8));
    let mut ts = Peer::start(&a);
    let me = rust(&b, vec![]);
    let (rust_kp, expires) = me.key_package(now()).unwrap();
    let ts_kp = unhex(&ts.ok(json!({"op": "key_package"}))["keyPackage"]);

    let read = ts.ok(json!({"op": "read_key_package", "keyPackage": hex(&rust_kp)}));
    assert_eq!(read["expiresAt"], expires);
    assert_eq!(read["ref"], me.read_key_package(&rust_kp, now()).unwrap().reference.as_str());

    for (when, error) in [(now() + 31 * 86400, "That KeyPackage has expired."), (now() - 2 * 3600, "That KeyPackage isn't valid yet, so one of the two clocks is off.")] {
        for kp in [&rust_kp, &ts_kp] {
            assert_eq!(ts.call(json!({"op": "read_key_package", "keyPackage": hex(kp), "now": when})).err().unwrap(), error);
            assert_eq!(me.read_key_package(kp, when).err().unwrap(), error);
        }
    }
    let mut broken = rust_kp.clone();
    let last = broken.len() - 1;
    broken[last] ^= 1;
    assert_eq!(ts.call(json!({"op": "read_key_package", "keyPackage": hex(&broken)})).err().unwrap(), "That KeyPackage's signature does not check out.");
    assert_eq!(me.read_key_package(&broken, now()).err().unwrap(), "That KeyPackage's signature does not check out.");
}
