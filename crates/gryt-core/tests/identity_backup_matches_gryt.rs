use gryt_core::identity::b64url;
use gryt_core::identity_backup::{export, parse, restore, Key};
use serde_json::{json, Value};

fn rows() -> Vec<Value> {
    serde_json::from_str(include_str!("identity_backup_fixtures.json")).unwrap()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn parse_matches() {
    for r in rows() {
        let got = parse(r["raw"].as_str().unwrap()).map(|p| {
            let mut v = json!({ "identities": p.identities });
            if let Some(s) = p.seed {
                v["seed"] = json!(s);
            }
            v
        });
        match r["parse"].get("ok") {
            Some(ok) => assert_eq!(got.as_ref().ok(), Some(ok), "{}", r["name"]),
            None => assert_eq!(got.err().as_ref(), r["parse"]["error"].as_str().map(str::to_string).as_ref(), "{}", r["name"]),
        }
    }
}

#[test]
fn restore_matches() {
    for r in rows() {
        let want = &r["restore"];
        let name = &r["name"];
        let got = restore(r["raw"].as_str().unwrap());
        if want["webcrypto"] == true {
            assert!(got.is_err(), "{name}");
            continue;
        }
        let restored = match got {
            Err(e) => {
                assert_eq!(Some(e.as_str()), want["error"].as_str(), "{name}");
                assert!(want["seed"].is_null() && want["keys"].as_array().unwrap().is_empty(), "{name}");
                continue;
            }
            Ok(r) => r,
        };
        assert_eq!(restored.seed.map(|s| hex(&s)), want["seed"].as_str().map(str::to_string), "{name}");
        let keys: Vec<Value> = restored
            .keys
            .iter()
            .map(|k| {
                let p = k.identity.public_jwk();
                json!({ "scope": k.scope, "host": k.host, "d": b64url(&k.identity.secret_bytes()), "x": p.x, "y": p.y })
            })
            .collect();
        assert_eq!(&Value::Array(keys), &want["keys"], "{name}");
        match restored.restored_names() {
            Ok(names) => assert_eq!(json!(names), want["restored"], "{name}"),
            Err(e) => assert_eq!(Some(e.as_str()), want["error"].as_str(), "{name}"),
        }
    }
}

#[test]
fn export_restores_to_the_same_keys() {
    let r = restore(rows()[0]["raw"].as_str().unwrap()).unwrap();
    let file = export(r.seed.as_ref(), &r.keys, 1_764_496_800_000);
    let back = restore(&file).unwrap();
    assert_eq!(back.seed, r.seed);
    let flat = |ks: &[Key]| ks.iter().map(|k| (k.scope.clone(), k.host.clone(), k.identity.secret_bytes())).collect::<Vec<_>>();
    assert_eq!(flat(&back.keys), flat(&r.keys));
    assert_eq!(serde_json::from_str::<Value>(&file).unwrap()["exportedAt"], "2025-11-30T10:00:00.000Z");
}

#[test]
fn locked_files_from_gryt_unlock() {
    use gryt_core::identity_backup::{is_locked, unlock};
    let f: Value = serde_json::from_str(include_str!("identity_backup_locked_fixtures.json")).unwrap();
    for r in f["rows"].as_array().unwrap() {
        let (locked, password) = (r["locked"].as_str().unwrap(), r["password"].as_str().unwrap());
        assert!(is_locked(locked), "{}", r["name"]);
        assert_eq!(unlock(locked, password).as_deref(), Ok(r["plain"].as_str().unwrap()), "{}", r["name"]);
        assert_eq!(unlock(locked, &format!("{password}!")).err().as_deref(), r["wrong"].as_str(), "{}", r["name"]);
    }
    let plain = rows()[0]["raw"].as_str().unwrap().to_string();
    assert_eq!(f["isLocked"], json!({ "plain": is_locked(&plain), "junk": is_locked("{") }));
    assert_eq!(unlock("nope", "x").err().as_deref(), f["errors"]["notJson"].as_str());
    assert_eq!(unlock(&plain, "x").err().as_deref(), f["errors"]["unlockedBackup"].as_str());
}
