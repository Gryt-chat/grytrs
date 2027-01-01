use gryt_core::mls::{Mls, MlsDevice};

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("tsmls_groupinfo_fixture.json")).unwrap()
}

fn gryt1_fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("tsmls_groupinfo_gryt1_fixture.json")).unwrap()
}

fn bytes(f: &serde_json::Value, key: &str) -> Vec<u8> {
    let s = f[key].as_str().unwrap();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn device(f: &serde_json::Value, seed: &str, name: &str) -> Mls {
    let scope = f["scope"].as_str().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    Mls::new(MlsDevice::create(&bytes(f, seed), scope, name, now).unwrap(), scope, |_| true)
}

#[test]
fn the_devices_in_a_typescript_groupinfo_can_be_read() {
    let f = fixture();
    let mut ids = device(&f, "phoneSeed", "New phone").group_info_device_ids(&bytes(&f, "groupInfo")).unwrap();
    ids.sort();
    let mut want: Vec<String> = f["devices"].as_array().unwrap().iter().map(|d| d.as_str().unwrap().to_string()).collect();
    want.sort();
    assert_eq!(ids, want);
}

#[test]
fn a_new_phone_joins_the_group_its_typescript_app_published() {
    let f = fixture();
    let (group, commit) = device(&f, "phoneSeed", "New phone").join_external(&bytes(&f, "groupInfo")).unwrap();
    assert_eq!(group.epoch().as_u64(), f["epoch"].as_u64().unwrap() + 1);
    assert!(!commit.is_empty());
}

#[test]
fn a_friends_new_device_joins_it_too() {
    let f = fixture();
    let (group, _) = device(&f, "friendSeed", "Friend's new device").join_external(&bytes(&f, "groupInfo")).unwrap();
    assert_eq!(group.epoch().as_u64(), f["epoch"].as_u64().unwrap() + 1);
}

// ts-mls 1.6.4-gryt.1 wrote external_pub as the bare key, without the HPKEPublicKey length. Flip these when that's read.
#[test]
fn a_gryt1_groupinfo_is_not_read_yet() {
    let f = gryt1_fixture();
    let bytes = bytes(&f, "groupInfo");
    let mls = device(&f, "phoneSeed", "New phone");
    assert_eq!(mls.group_info_device_ids(&bytes).unwrap_err(), "That isn't one whole MLS message.");
    assert_eq!(mls.join_external(&bytes).unwrap_err(), "That isn't one whole MLS message.");
}
