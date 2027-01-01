use gryt_core::group_info_repair::{needs_repair, resign, signature_checks_out};
use gryt_core::mls::{Mls, MlsDevice};

fn gryt2() -> serde_json::Value {
    serde_json::from_str(include_str!("tsmls_groupinfo_fixture.json")).unwrap()
}

// ts-mls 1.6.4-gryt.1, which every released React Native build carries, wrote external_pub as the bare key.
fn gryt1() -> serde_json::Value {
    serde_json::from_str(include_str!("tsmls_groupinfo_gryt1_fixture.json")).unwrap()
}

// The phone made the group and signed, the friend made it (phone at leaf 1), and the friend updated (signer at leaf 1).
fn every_gryt1() -> [serde_json::Value; 3] {
    [
        gryt1(),
        serde_json::from_str(include_str!("tsmls_groupinfo_gryt1_phone_at_leaf1_fixture.json")).unwrap(),
        serde_json::from_str(include_str!("tsmls_groupinfo_gryt1_signer_at_leaf1_fixture.json")).unwrap(),
    ]
}

fn phone_key(f: &serde_json::Value) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&bytes(f, "phoneSignKey").try_into().unwrap())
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

fn new_phone(f: &serde_json::Value) -> Mls {
    let mut phone = device(f, "phoneSeed", "New phone");
    phone.set_predecessors(&[bytes(f, "phoneSignKey").try_into().unwrap()]);
    phone
}

fn epoch(f: &serde_json::Value) -> u64 {
    f["epoch"].as_u64().unwrap()
}

#[test]
fn the_devices_in_either_kind_of_groupinfo_can_be_read() {
    for f in std::iter::once(gryt2()).chain(every_gryt1()) {
        let mut ids = device(&f, "phoneSeed", "New phone").group_info_device_ids(&bytes(&f, "groupInfo")).unwrap();
        ids.sort();
        let mut want: Vec<String> = f["devices"].as_array().unwrap().iter().map(|d| d.as_str().unwrap().to_string()).collect();
        want.sort();
        assert_eq!(ids, want, "{}", f["tsMls"]);
    }
}

#[test]
fn the_typescript_signature_checks_out_over_the_bytes_as_they_came() {
    for f in std::iter::once(gryt2()).chain(every_gryt1()) {
        assert!(signature_checks_out(&bytes(&f, "groupInfo")), "{}", f["tsMls"]);
    }
    assert!(!needs_repair(&bytes(&gryt2(), "groupInfo")));
    for f in every_gryt1() {
        assert!(needs_repair(&bytes(&f, "groupInfo")));
    }
}

#[test]
fn signing_again_names_the_phones_own_leaf_as_the_signer() {
    for (i, f) in every_gryt1().iter().enumerate() {
        let fixed = resign(&bytes(f, "groupInfo"), &[phone_key(f)]).unwrap();
        assert!(!needs_repair(&fixed), "fixture {i}");
        assert!(signature_checks_out(&fixed), "fixture {i}");
    }
}

#[test]
fn a_groupinfo_with_bytes_after_it_is_refused() {
    for f in every_gryt1() {
        let mut info = bytes(&f, "groupInfo");
        info.push(0);
        assert!(!signature_checks_out(&info));
        assert!(!needs_repair(&info));
        assert_eq!(resign(&info, &[phone_key(&f)]).unwrap_err(), "That isn't one whole MLS message.");
        assert!(new_phone(&f).join_external(&info).is_err());
    }
}

#[test]
fn a_gryt2_groupinfo_is_joined_as_it_is_by_either_person() {
    let f = gryt2();
    let (group, commit) = device(&f, "phoneSeed", "New phone").join_external(&bytes(&f, "groupInfo")).unwrap();
    assert_eq!(group.epoch().as_u64(), epoch(&f) + 1);
    assert!(!commit.is_empty());
    let (group, _) = device(&f, "friendSeed", "Friend's new device").join_external(&bytes(&f, "groupInfo")).unwrap();
    assert_eq!(group.epoch().as_u64(), epoch(&f) + 1);
}

#[test]
fn a_gryt1_groupinfo_is_signed_again_with_the_old_phones_key_and_joined() {
    for f in every_gryt1() {
        let phone = new_phone(&f);
        let (group, commit) = phone.join_external(&bytes(&f, "groupInfo")).unwrap();
        assert_eq!(group.epoch().as_u64(), epoch(&f) + 1);
        assert!(!commit.is_empty());
        assert_eq!(phone.predecessors_in(&group), vec![f["devices"][0].as_str().unwrap().to_string()]);
    }
}

#[test]
fn a_gryt1_groupinfo_isnt_joined_without_a_key_to_sign_it_again() {
    for f in every_gryt1() {
        let e = device(&f, "friendSeed", "Friend's new device").join_external(&bytes(&f, "groupInfo")).unwrap_err();
        assert_eq!(e, "That GroupInfo was written by an older app, and no device whose key this one holds is in it.");
    }
}

#[test]
fn a_gryt1_groupinfo_changed_on_the_way_is_never_signed_again() {
    for f in every_gryt1() {
        let mut info = bytes(&f, "groupInfo");
        let at = info.windows(3).position(|w| w == [0, 4, 32]).unwrap() + 3;
        info[at] ^= 1;
        assert!(!signature_checks_out(&info));
        assert_eq!(new_phone(&f).join_external(&info).unwrap_err(), "That GroupInfo's signature doesn't check out.");
    }
}

#[test]
fn once_the_phone_is_in_the_friend_without_a_key_joins_from_the_groupinfo_it_left() {
    for f in every_gryt1() {
        let friend = device(&f, "friendSeed", "Friend's new device");
        assert!(friend.join_external(&bytes(&f, "groupInfo")).is_err());
        let phone = new_phone(&f);
        let (group, _) = phone.join_external(&bytes(&f, "groupInfo")).unwrap();
        let fixed = phone.group_info_for_joining(&group).unwrap();
        assert!(!needs_repair(&fixed));
        let (group, _) = friend.join_external(&fixed).unwrap();
        assert_eq!(group.epoch().as_u64(), epoch(&f) + 2);
    }
}
