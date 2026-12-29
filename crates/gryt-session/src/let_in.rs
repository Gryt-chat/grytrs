use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use gryt_core::contact_filter::{keys_now, Guard, LetIn};
use gryt_core::contact_prefs::Prefs;
use gryt_core::dm::Conversation;
use gryt_core::dm_archive::{Archive, Archived};
use gryt_core::member_keys::MemberKeyState;
use gryt_core::mls_store::{open_as, seal_as};
use gryt_core::peer_pins::Pins;
use gryt_core::seed::SEED_BYTES;
use gryt_core::session::Event;

use crate::mls_dm::key;
use crate::storage::Storage;

const LABEL: &str = "gryt let in";
const KIND: &str = "let-in";

// One server's guard, and where its list is kept. Without a place the list lasts as long as the app runs.
#[derive(Default)]
struct Here {
    guard: Guard,
    place: Option<Place>,
    open: bool,
    saved: LetIn,
}

#[derive(Clone)]
pub struct Place {
    pub store: Arc<dyn Storage>,
    pub seed: [u8; SEED_BYTES],
    pub scope: String,
}

fn read(store: &dyn Storage, seed: &[u8; SEED_BYTES], scope: &str) -> Option<LetIn> {
    let sealed = store.get(&key(scope, KIND)).ok()??;
    serde_json::from_slice(&open_as(LABEL, seed, scope, &sealed).ok()?).ok()
}

fn write(store: &dyn Storage, seed: &[u8; SEED_BYTES], scope: &str, list: &LetIn) {
    if let Ok(plain) = serde_json::to_vec(list) {
        let _ = store.put(&key(scope, KIND), &seal_as(LABEL, seed, scope, &plain));
    }
}

impl Place {
    // MLS state or a pinned member from before the list was kept.
    fn used_before(&self, pins: &Pins) -> bool {
        let prefix = format!("{} ", self.scope);
        pins.keys().any(|k| k.starts_with(&prefix)) || self.store.get(&key(&self.scope, "state")).is_ok_and(|s| s.is_some())
    }

    fn archive(&self) -> Archive {
        self.store.get(&key(&self.scope, "archive")).ok().flatten().and_then(|b| Archive::open(&self.seed, &self.scope, &b).ok()).unwrap_or_default()
    }
}

// Yours for sure: not a line somebody else's copy of the chat says you wrote.
fn own(m: &Archived, me: &str) -> bool {
    m.sender_id == me && m.shared_by.is_none() && m.imported_from.is_none()
}

pub struct Doors(Mutex<HashMap<String, Here>>);

pub fn store() -> &'static Doors {
    static DOORS: OnceLock<Doors> = OnceLock::new();
    DOORS.get_or_init(|| Doors(Mutex::new(HashMap::new())))
}

impl Doors {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Here>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Every change ends here: the list is saved and the two lists the apps draw are redone.
    fn with<R>(&self, host: &str, f: impl FnOnce(&mut Guard) -> R) -> R {
        let mut all = self.all();
        let here = all.entry(host.to_string()).or_default();
        let out = f(&mut here.guard);
        if here.open {
            if here.guard.list != here.saved {
                here.saved = here.guard.list.clone();
                if let Some(place) = &here.place {
                    write(&*place.store, &place.seed, &place.scope, &here.saved);
                }
            }
            let feeds = crate::dm_feeds::store();
            feeds.set_host(host, here.guard.chats());
            feeds.set_requests(host, here.guard.requests());
        }
        out
    }

    // Before the first list of chats from the server. `seen` is what an older version kept: people written to, and chats.
    pub fn open(&self, host: &str, me: &str, place: Option<Place>, pins: &Pins, seen: Option<(Vec<String>, Vec<String>)>) {
        let mut first = None;
        {
            let mut all = self.all();
            let here = all.entry(host.to_string()).or_default();
            let same = here.open && here.guard.me == me && here.place.as_ref().map(|p| (&p.seed, &p.scope)) == place.as_ref().map(|p| (&p.seed, &p.scope));
            if !same {
                here.guard.me = me.into();
                let kept = place.as_ref().and_then(|p| read(&*p.store, &p.seed, &p.scope));
                // Only once: later on, somebody you wrote to may have been shut out again.
                first = place.as_ref().filter(|_| kept.is_none()).map(Place::archive);
                here.guard.list = kept.unwrap_or_else(|| LetIn { seeded: !place.as_ref().is_some_and(|p| p.used_before(pins)), ..Default::default() });
                let scope = place.as_ref().map(|p| format!("{} ", p.scope)).unwrap_or_default();
                here.guard.set_keys(pins.iter().filter_map(|(k, pin)| Some((k.strip_prefix(&scope)?, pin.thumbprint.clone()))));
                if !here.guard.list.seeded {
                    let (people, chats) = seen.unwrap_or_default();
                    here.guard.let_in_all(people, chats);
                }
                here.guard.restore_friends();
                here.saved = LetIn::default();
            }
            here.place = place;
            here.open = true;
        }
        self.wrote_all(host, &first.unwrap_or_default());
    }

    pub fn wrote_all(&self, host: &str, archive: &Archive) {
        self.with(host, |g| {
            let mine = archive.conversations.iter().filter(|(_, ms)| ms.iter().any(|m| own(m, &g.me))).map(|(id, _)| id);
            mine.collect::<Vec<_>>().into_iter().for_each(|id| g.wrote(id));
        });
    }

    pub fn forget_host(&self, host: &str) {
        self.all().remove(host);
    }

    pub fn set_prefs(&self, host: &str, prefs: Prefs) {
        self.with(host, |g| g.prefs = prefs);
    }

    pub fn set_keys(&self, host: &str, states: &BTreeMap<String, MemberKeyState>) {
        self.with(host, |g| g.set_keys(keys_now(states)));
    }

    pub fn set_friends(&self, host: &str, ids: Vec<String>) {
        self.with(host, |g| g.set_friends(ids.into_iter().collect()));
    }

    pub fn shut_out(&self, host: &str, id: &str) {
        self.with(host, |g| g.shut_out(id));
    }

    pub fn list(&self, host: &str, chats: Vec<Conversation>, allow_dms: Option<bool>) {
        self.with(host, |g| g.set_list(chats));
        if let Some(allow) = allow_dms {
            crate::dm_feeds::store().set_dms_off(host, !allow);
        }
    }

    pub fn asked(&self, host: &str, list: Vec<Conversation>) {
        self.with(host, |g| g.set_asked(list));
    }

    pub fn opened(&self, host: &str, c: Conversation, now: i64) {
        if !c.conversation_id.is_empty() {
            self.with(host, |g| g.opened(c, now));
        }
    }

    pub fn left(&self, host: &str, id: &str) {
        self.with(host, |g| g.left(id));
    }

    pub fn written(&self, host: &str, id: &str, at: &str) {
        self.with(host, |g| g.written(id, at));
    }

    pub fn expect_open(&self, host: &str, id: &str) {
        self.with(host, |g| g.expect_open(id));
    }

    pub fn expect_group(&self, host: &str, now: i64) {
        self.with(host, |g| g.expect_group(now));
    }

    pub fn message(&self, host: &str, conversation_id: &str, sender: &str, now: i64) -> bool {
        !conversation_id.starts_with("dm_") || self.with(host, |g| g.message(conversation_id, sender, now))
    }

    pub fn ring(&self, host: &str, conversation_id: &str, from: &str) -> bool {
        self.with(host, |g| g.ring(conversation_id, from))
    }

    // False for a message, a mention or a call from somebody who isn't let in. What they wrote is kept as the request's text.
    pub fn comes_in(&self, host: &str, event: &Event, now: i64) -> bool {
        match event {
            Event::Message(m) => {
                let sender = m.sender_id.as_deref().unwrap_or("system");
                let ok = self.message(host, &m.conversation_id, sender, now);
                if !ok && sender != "system" {
                    let line = gryt_core::dm_rows::one_to_one_preview(sender, m.body(), !m.files().is_empty(), None);
                    crate::dm_feeds::store().set_preview(gryt_core::dm_rows::preview_key(host, &m.conversation_id), line);
                }
                ok
            }
            Event::MentionNew(id, ..) => self.message(host, id, "system", now),
            Event::CallIncoming(r) => self.ring(host, &r.conversation_id, &r.from_id),
            _ => true,
        }
    }

    pub fn wrote(&self, host: &str, conversation_id: &str) {
        self.with(host, |g| g.wrote(conversation_id));
    }

    pub fn answer(&self, host: &str, conversation_id: &str, accept: bool) -> bool {
        self.with(host, |g| g.answer(conversation_id, accept))
    }
}

const MARK: &str = "letIn";

type PinsByScope = BTreeMap<String, BTreeMap<String, serde_json::Value>>;

// Linking carries the list in the pins, which are already sealed from one of your devices to the other.
pub fn mark_for_link(store: &dyn Storage, seed: &[u8; SEED_BYTES], pins: &mut PinsByScope) {
    for (scope, members) in pins {
        let Some(list) = read(store, seed, scope) else { continue };
        for (member, pin) in members {
            if list.people.get(member).is_some_and(|key| key.as_deref().is_none_or(|key| pin["thumbprint"] == key)) {
                pin[MARK] = true.into();
            }
        }
    }
}

// Before the first connect, so a device that was just linked starts from this and not from the server's list.
pub fn from_link<'a>(store: &dyn Storage, seed: &[u8; SEED_BYTES], scopes: impl Iterator<Item = &'a str>, pins: &PinsByScope) {
    for scope in scopes {
        let mut list = read(store, seed, scope).unwrap_or(LetIn { seeded: true, ..Default::default() });
        for (member, pin) in pins.get(scope).into_iter().flatten().filter(|(_, pin)| pin[MARK] == true) {
            list.people.entry(member.clone()).or_insert_with(|| pin["thumbprint"].as_str().map(String::from));
        }
        write(store, seed, scope, &list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::contact_filter::direct_conversation_id;
    use gryt_core::dm_archive::{Content, HistoryEntry};

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);
    impl Storage for Memory {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(key.into(), value.to_vec());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            Ok(None)
        }
        fn put_seed(&self, _: &[u8; SEED_BYTES]) -> Result<(), String> {
            Ok(())
        }
    }

    const SEED: [u8; 32] = [7; 32];

    fn place(store: &Arc<Memory>) -> Option<Place> {
        Some(Place { store: store.clone(), seed: SEED, scope: "srv:x".into() })
    }

    fn dm(id: &str) -> Conversation {
        serde_json::from_value(serde_json::json!({ "conversation_id": direct_conversation_id("me", id), "kind": "dm", "other": { "server_user_id": id, "nickname": id }, "last_message_at": "2026-12-01T00:00:00.000Z" })).unwrap()
    }

    fn shown(host: &str) -> (usize, usize) {
        let feeds = crate::dm_feeds::store();
        (feeds.for_host(host).len(), feeds.requests().iter().filter(|e| e.host == host).count())
    }

    fn pin(thumbprint: &str) -> gryt_core::peer_pins::PeerPin {
        serde_json::from_value(serde_json::json!({ "thumbprint": thumbprint, "dmPublicKey": "k", "firstSeenAt": 1, "lastSeenAt": 1 })).unwrap()
    }

    #[test]
    fn an_answer_outlives_the_app_and_is_never_in_the_clear() {
        let (host, store) = ("kept.test", Arc::new(Memory::default()));
        super::store().open(host, "me", place(&store), &Pins::new(), None);
        super::store().list(host, vec![dm("wren")], None);
        assert_eq!(shown(host), (0, 1));
        super::store().answer(host, &direct_conversation_id("me", "wren"), true);
        assert_eq!(shown(host), (1, 0));
        let sealed = store.get("mls/srv_x.let-in").unwrap().unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("wren"));
        super::store().forget_host(host);
        super::store().open(host, "me", place(&store), &Pins::new(), None);
        super::store().list(host, vec![dm("wren"), dm("finch")], None);
        assert_eq!(shown(host), (1, 1));
    }

    #[test]
    fn an_update_keeps_the_chats_and_a_new_install_asks() {
        let (old, new) = (Arc::new(Memory::default()), Arc::new(Memory::default()));
        old.put("mls/srv_x.state", b"x").unwrap();
        for (host, store, want) in [("update.test", &old, (2, 0)), ("fresh.test", &new, (0, 2))] {
            super::store().open(host, "me", place(store), &Pins::new(), None);
            super::store().list(host, vec![dm("wren"), dm("finch")], None);
            assert_eq!(shown(host), want, "{host}");
        }
        super::store().list("update.test", vec![dm("wren"), dm("finch"), dm("new")], None);
        assert_eq!(shown("update.test"), (2, 1));
    }

    #[test]
    fn only_a_line_you_wrote_yourself_counts_from_the_archive() {
        let store = Arc::new(Memory::default());
        let mut a = Archive::default();
        let said = |id: &str| Content::Message { id: id.into(), text: "hi".into(), reply_to: None, attachments: None };
        a.apply(&direct_conversation_id("me", "wren"), "me", Some("d"), said("1"), 1);
        a.apply(&direct_conversation_id("me", "finch"), "finch", Some("d"), said("2"), 1);
        let forged = HistoryEntry { id: "3".into(), sender_id: "me".into(), sent_at: 1, text: "hi".into(), reply_to: None, attachments: None, reactions: Vec::new() };
        a.apply(&direct_conversation_id("me", "gull"), "gull", Some("d"), Content::History { id: "h".into(), entries: vec![forged] }, 5);
        store.put("mls/srv_x.archive", &a.seal(&SEED, "srv:x")).unwrap();
        super::store().open("archive.test", "me", place(&store), &Pins::new(), None);
        super::store().list("archive.test", vec![dm("wren"), dm("finch"), dm("gull")], None);
        let chats: Vec<_> = crate::dm_feeds::store().for_host("archive.test").into_iter().map(|c| c.other.unwrap().server_user_id).collect();
        assert_eq!(chats, ["wren"]);
        super::store().opened("archive.test", dm("wren"), 0);
        assert!(super::store().message("archive.test", &direct_conversation_id("me", "wren"), "wren", 0));
    }

    #[test]
    fn somebody_shut_out_stays_out_after_a_restart() {
        let (host, store) = ("out.test", Arc::new(Memory::default()));
        super::store().open(host, "me", place(&store), &Pins::new(), None);
        super::store().list(host, vec![dm("wren")], None);
        super::store().wrote(host, &direct_conversation_id("me", "wren"));
        let mut a = Archive::default();
        a.apply(&direct_conversation_id("me", "wren"), "me", Some("d"), Content::Message { id: "1".into(), text: "hi".into(), reply_to: None, attachments: None }, 1);
        store.put("mls/srv_x.archive", &a.seal(&SEED, "srv:x")).unwrap();
        super::store().shut_out(host, "wren");
        super::store().forget_host(host);
        super::store().open(host, "me", place(&store), &Pins::new(), None);
        assert!(!super::store().message(host, &direct_conversation_id("me", "wren"), "wren", 0));
    }

    #[test]
    fn a_linked_device_starts_with_who_was_let_in_and_not_with_the_servers_list() {
        let (a, b) = (Arc::new(Memory::default()), Arc::new(Memory::default()));
        let pins = Pins::from([("srv:x wren".to_string(), pin("w")), ("srv:x finch".to_string(), pin("f"))]);
        super::store().open("first.test", "me", place(&a), &pins, None);
        super::store().list("first.test", vec![], None);
        super::store().opened("first.test", dm("wren"), 0);
        super::store().answer("first.test", &direct_conversation_id("me", "wren"), true);
        let mut envelope = PinsByScope::from([("srv:x".to_string(), pins.iter().map(|(k, p)| (k[6..].to_string(), serde_json::to_value(p).unwrap())).collect())]);
        mark_for_link(&*a, &SEED, &mut envelope);
        assert_eq!((&envelope["srv:x"]["wren"][MARK], &envelope["srv:x"]["finch"][MARK]), (&true.into(), &serde_json::Value::Null));
        from_link(&*b, &SEED, ["srv:x"].into_iter(), &envelope);
        super::store().open("second.test", "me", place(&b), &pins, None);
        super::store().list("second.test", vec![dm("wren"), dm("finch")], None);
        assert_eq!(shown("second.test"), (1, 1));
    }

    #[test]
    fn a_dm_list_without_allow_dms_keeps_the_last_answer() {
        let (host, feeds) = ("allow.test", crate::dm_feeds::store());
        super::store().list(host, vec![], Some(false));
        assert!(feeds.dms_off(host));
        super::store().list(host, vec![], None);
        assert!(feeds.dms_off(host));
        super::store().list(host, vec![], Some(true));
        assert!(!feeds.dms_off(host));
    }
}
