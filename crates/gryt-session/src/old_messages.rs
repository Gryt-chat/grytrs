use std::collections::{BTreeMap, HashSet};

use gryt_core::dm_archive::{Archive, Archived};
use gryt_core::old_archive::{open_mls_device, open_row, unhex};
use gryt_core::old_mls::{open_mls_group, OldGroup};
use gryt_core::seed::{identity_scope_for, SEED_BYTES};
use serde_json::Value;

use crate::mls_dm::{key, PREDECESSOR};
use crate::storage::{try_load_pins, Storage};

// The React Native app's decrypted private messages, by its scope and conversation, until every row is read.
#[derive(Default)]
pub struct OldMessages {
    found: BTreeMap<String, BTreeMap<String, Vec<Archived>>>,
    devices: BTreeMap<String, [u8; 32]>,
    groups: BTreeMap<String, Vec<OldGroup>>,
    pub skipped: usize,
}

impl OldMessages {
    pub fn add(&mut self, old_key: &str, rows: &[Value]) {
        let old_key: Option<[u8; 32]> = unhex(old_key).and_then(|k| k.try_into().ok());
        for row in rows {
            let row = serde_json::from_value(row.clone()).ok();
            match old_key.zip(row).and_then(|(k, row)| Some((open_row(&k, &row)?, row))) {
                Some((m, [scope, conversation_id, ..])) => self.found.entry(scope).or_default().entry(conversation_id).or_default().push(m),
                None => self.skipped += 1,
            }
        }
    }

    pub fn add_devices(&mut self, old_key: &str, rows: &[Value]) {
        let Some(old_key) = unhex(old_key).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return };
        for row in rows.iter().filter_map(|r| serde_json::from_value::<[String; 3]>(r.clone()).ok()) {
            if let Some(k) = open_mls_device(&old_key, &row) {
                self.devices.insert(row[0].clone(), k);
            }
        }
    }

    pub fn add_groups(&mut self, old_key: &str, rows: &[Value]) {
        let Some(old_key) = unhex(old_key).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return };
        for row in rows.iter().filter_map(|r| serde_json::from_value::<[String; 4]>(r.clone()).ok()) {
            if let Some(g) = open_mls_group(&old_key, &row) {
                self.groups.entry(row[0].clone()).or_default().push(g);
            }
        }
    }

    // trap: an open MLS driver saves its own copy over this, so it runs before anything connects, and after the pins came over.
    pub fn keep(self, store: &dyn Storage, seed: &[u8; SEED_BYTES]) -> Result<usize, String> {
        let pins = try_load_pins(store)?;
        for (host, leaf) in &self.devices {
            let scope = identity_scope_for(host, pins.origin_key_id(host).as_deref());
            store.put(&key(&scope, "predecessor"), &gryt_core::mls_store::seal_as(PREDECESSOR, seed, &scope, leaf))?;
            store.delete(&key(&scope, "old_devices_gone"))?;
        }
        let mut unfiled = 0;
        for (host, groups) in &self.groups {
            let scope = identity_scope_for(host, pins.origin_key_id(host).as_deref());
            if store.get(&key(&scope, "removed"))?.is_some() {
                continue;
            }
            let Ok(mine) = gryt_core::person_key::derive(seed, &scope).map(|k| k.public_key) else {
                unfiled += groups.len();
                continue;
            };
            if crate::old_pending::stash(store, seed, &scope, groups).is_err() {
                unfiled += groups.len();
                continue;
            }
            let leaves: Vec<[u8; 32]> = self.devices.get(host).into_iter().copied().collect();
            let mut old: Vec<String> = groups.iter().flat_map(|g| g.own_devices_signing_with(&scope, &mine, &leaves)).collect();
            old.sort();
            old.dedup();
            let _ = crate::old_pending::keep_old_devices(store, &scope, &old);
        }
        for (host, conversations) in self.found {
            // The old app filed messages under the address; here it's the server's key.
            let scope = identity_scope_for(&host, pins.origin_key_id(&host).as_deref());
            if store.get(&key(&scope, "removed"))?.is_some() {
                continue;
            }
            let mut archive = match store.get(&key(&scope, "archive"))? {
                None => Archive::default(),
                Some(sealed) => match Archive::open(seed, &scope, &sealed) {
                    Ok(archive) => archive,
                    Err(_) => {
                        unfiled += conversations.values().map(Vec::len).sum::<usize>();
                        continue;
                    }
                },
            };
            let mut changed = false;
            for (id, messages) in conversations {
                let list = archive.conversations.entry(id).or_default();
                let held: HashSet<String> = list.iter().map(|m| m.message_id.clone()).collect();
                let before = list.len();
                list.extend(messages.into_iter().filter(|m| !held.contains(&m.message_id)));
                list.sort_by_key(|m| m.sent_at);
                changed |= list.len() > before;
            }
            if changed {
                store.put(&key(&scope, "archive"), &archive.seal(seed, &scope))?;
            }
        }
        Ok(unfiled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::Memory;
    use gryt_core::dm_archive::Content;
    use gryt_core::server_pins::Pins;
    use serde_json::json;

    const SEED: [u8; SEED_BYTES] = *b"a seed only ever used in a test.";
    const AT: i64 = 1_760_000_000_000;

    // Written by the React Native app's own MessageArchive and loadArchiveKey, run in node over node:sqlite.
    fn fixture() -> (String, Vec<Value>) {
        let v: Value = serde_json::from_str(include_str!("old_messages_fixture.json")).unwrap();
        (v["key"].as_str().unwrap().into(), v["rows"].as_array().unwrap().clone())
    }

    fn store() -> Memory {
        let store = Memory::default();
        let mut pins = Pins { withdrawn_cleared: true, ..Default::default() };
        pins.save_pin("k1", json!({}), "a.example", None, 1);
        crate::storage::save_pins(&store, &pins);
        store
    }

    fn take(store: &Memory, old_key: &str, rows: &[Value]) -> usize {
        let mut old = OldMessages::default();
        rows.chunks(2).for_each(|page| old.add(old_key, page));
        let skipped = old.skipped;
        skipped + old.keep(store, &SEED).unwrap()
    }

    fn sealed(store: &Memory, scope: &str) -> Option<Vec<u8>> {
        store.get(&key(scope, "archive")).unwrap()
    }

    fn archive(store: &Memory, scope: &str) -> Archive {
        Archive::open(&SEED, scope, &sealed(store, scope).unwrap()).unwrap()
    }

    #[test]
    fn the_old_apps_device_key_is_kept_sealed_for_its_server() {
        use aes_gcm::aead::{Aead, KeyInit, Payload};
        let (old_key, iv) = ([3u8; 32], [4u8; 12]);
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let aad = format!("gryt-archive-v1:mls:{}", json!(["a.example", "device", ""]));
        let record = json!({ "deviceId": "d1", "signKey": { "$bytes": gryt_core::identity::b64url(&[5; 32]) } });
        let ct = aes_gcm::Aes256Gcm::new(&old_key.into()).encrypt(&iv.into(), Payload { msg: record.to_string().as_bytes(), aad: aad.as_bytes() }).unwrap();
        let store = store();
        let mut old = OldMessages::default();
        old.add_devices(&hex(&old_key), &[json!(["a.example", hex(&iv), hex(&ct)]), json!(["b.example", hex(&iv), hex(&ct)])]);
        crate::old_pending::keep_gone_devices(&store, "srv:k1", &["from an earlier import".into()]).unwrap();
        old.keep(&store, &SEED).unwrap();
        assert!(crate::old_pending::gone_devices(&store, "srv:k1").is_empty(), "a new key starts with no device known to be gone");
        assert_eq!(crate::mls_dm::predecessors(&store, &SEED, "srv:k1"), vec![[5; 32]]);
        assert!(store.get(&key("srv:k1", "predecessor")).unwrap().unwrap() != [5; 32]);
        assert!(store.get(&key("b.example", "predecessor")).unwrap().is_none());
    }

    #[test]
    fn the_old_apps_messages_are_filed_under_the_servers_key() {
        let (store, (old_key, rows)) = (store(), fixture());
        assert_eq!(take(&store, &old_key, &rows), 0);
        let got = archive(&store, "srv:k1");
        let [first, second] = got.messages("dm_1") else { panic!("two messages") };
        assert_eq!((first.message_id.as_str(), first.text.as_str(), first.sent_at, &first.attachments), ("m1", "first", AT + 1, &None));
        assert_eq!((second.text.as_str(), second.sender_id.as_str(), second.sender_device_id.as_deref()), ("Blåbær \"og\" \u{2028} 🦉\n", "u2", Some("d9")));
        assert_eq!((second.reply_to.as_deref(), second.edited_at, second.reactions[0].users.as_slice()), (Some("m1"), Some(AT + 9), &["u1".to_string()][..]));
        assert_eq!(second.attachments.as_ref().unwrap()["up1"]["name"], "a.png");
        assert_eq!(got.messages("dm \"2\"/å")[0].shared_by.as_deref(), Some("u3"));
        assert_eq!(archive(&store, "srv:k2").messages("dm_1")[0].imported_from.as_deref(), Some("discord"));
        assert!(sealed(&store, "a.example").is_none());
    }

    #[test]
    fn a_second_run_writes_nothing_and_what_this_app_has_stays() {
        let (store, (old_key, rows)) = (store(), fixture());
        let mut here = Archive::default();
        let message = |id: &str, text: &str| Content::Message { id: id.into(), text: text.into(), reply_to: None, attachments: None };
        here.apply("dm_1", "u1", None, message("m1", "changed here"), AT + 1);
        here.apply("dm_1", "u1", None, message("m9", "new here"), AT + 50);
        store.put(&key("srv:k1", "archive"), &here.seal(&SEED, "srv:k1")).unwrap();
        take(&store, &old_key, &rows);
        let texts: Vec<_> = archive(&store, "srv:k1").messages("dm_1").iter().map(|m| (m.message_id.clone(), m.text.clone())).collect();
        assert_eq!((texts.len(), &texts[0].1, &texts[1].0, &texts[2].0), (3, &"changed here".into(), &"m2".into(), &"m9".into()));
        let before = sealed(&store, "srv:k1");
        take(&store, &old_key, &rows);
        assert_eq!(sealed(&store, "srv:k1"), before);
    }

    #[test]
    fn a_row_that_doesnt_open_is_skipped_and_the_rest_come() {
        let (store, (old_key, mut rows)) = (store(), fixture());
        rows[1][2] = json!("moved");
        rows[2][5] = json!("not hex å");
        rows.push(json!([null, "dm_1"]));
        assert_eq!(take(&store, &old_key, &rows), 3);
        assert_eq!(archive(&store, "srv:k1").messages("dm_1").len(), 1);
    }

    #[test]
    fn another_key_a_damaged_archive_and_a_removed_phone_change_nothing() {
        let (old_key, rows) = fixture();
        let other = self::store();
        assert_eq!((take(&other, &"0".repeat(64), &rows), take(&other, "nonsense", &rows)), (4, 4));
        assert!(sealed(&other, "srv:k1").is_none());
        other.put(&key("srv:k1", "archive"), b"damaged").unwrap();
        other.put(&key("srv:k2", "removed"), b"1").unwrap();
        assert_eq!(take(&other, &old_key, &rows), 3, "the damaged archive's rows count as skipped, the removed phone's don't");
        assert_eq!((sealed(&other, "srv:k1").as_deref(), sealed(&other, "srv:k2")), (Some(&b"damaged"[..]), None));
    }
}
