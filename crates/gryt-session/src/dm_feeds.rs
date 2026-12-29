use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gryt_core::dm::{Conversation, Directory, Entry};

pub struct Feeds {
    held: Mutex<Directory>,
    previews: Mutex<HashMap<String, String>>,
    names: Mutex<HashMap<String, String>>,
    requests: Mutex<Vec<Entry>>,
}

pub fn store() -> &'static Feeds {
    static FEEDS: OnceLock<Feeds> = OnceLock::new();
    FEEDS.get_or_init(|| Feeds {
        held: Mutex::new(Directory::default()),
        previews: Mutex::new(HashMap::new()),
        names: Mutex::new(HashMap::new()),
        requests: Mutex::new(Vec::new()),
    })
}

impl Feeds {
    pub fn set_host(&self, host: &str, conversations: Vec<Conversation>) {
        self.held
            .lock()
            .expect("dm directory")
            .set_host(host, conversations);
    }

    pub fn for_host(&self, host: &str) -> Vec<Conversation> {
        self.held
            .lock()
            .expect("dm directory")
            .all()
            .iter()
            .filter(|e| e.host == host)
            .map(|e| e.conversation.clone())
            .collect()
    }

    pub fn forget_host(&self, host: &str) {
        self.held.lock().expect("dm directory").forget_host(host);
        self.set_requests(host, Vec::new());
        self.clear_previews(host);
        self.names.lock().expect("dm names").remove(host);
    }

    // Message requests waiting for an answer, newest first. Never in the list of chats.
    pub fn set_requests(&self, host: &str, list: Vec<Conversation>) {
        let mut all = self.requests.lock().expect("message requests");
        all.retain(|e| e.host != host);
        all.extend(list.into_iter().map(|conversation| Entry { host: host.into(), conversation }));
        all.sort_by(gryt_core::dm::newest_first);
    }

    pub fn requests(&self) -> Vec<Entry> {
        self.requests.lock().expect("message requests").clone()
    }

    pub fn set_dms_off(&self, host: &str, off: bool) {
        self.held
            .lock()
            .expect("dm directory")
            .set_dms_off(host, off);
    }

    pub fn dms_off(&self, host: &str) -> bool {
        self.held.lock().expect("dm directory").dms_off(host)
    }

    pub fn all(&self) -> Vec<Entry> {
        self.held.lock().expect("dm directory").all().to_vec()
    }

    pub fn set_preview(&self, key: String, line: String) {
        self.previews.lock().expect("dm previews").insert(key, line);
    }

    pub fn preview(&self, key: &str) -> Option<String> {
        self.previews.lock().expect("dm previews").get(key).cloned()
    }

    pub fn clear_previews(&self, host: &str) {
        let prefix = format!("{host}/");
        self.previews
            .lock()
            .expect("dm previews")
            .retain(|k, _| !k.starts_with(&prefix));
    }

    pub fn set_name(&self, host: &str, name: &str) {
        if name.is_empty() {
            return;
        }
        self.names
            .lock()
            .expect("dm names")
            .insert(host.to_string(), name.to_string());
    }

    pub fn name(&self, host: &str) -> String {
        self.names
            .lock()
            .expect("dm names")
            .get(host)
            .cloned()
            .unwrap_or_else(|| host.to_string())
    }

    pub fn host_count(&self) -> usize {
        self.held.lock().expect("dm directory").host_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dm(id: &str, name: &str) -> Conversation {
        serde_json::from_value(serde_json::json!({ "conversation_id": id, "kind": "direct", "name": name })).unwrap()
    }

    fn ids(host: &str) -> Vec<String> {
        store().for_host(host).into_iter().map(|c| c.conversation_id).collect()
    }

    #[test]
    fn requests_are_kept_apart_from_the_chats() {
        let (a, b) = ("requests-a.test", "requests-b.test");
        let at = |id: &str, last: &str| Conversation { last_message_at: Some(last.into()), ..dm(id, "x") };
        let mine = || store().requests().into_iter().filter(|e| e.host == a || e.host == b).map(|e| e.conversation.conversation_id).collect::<Vec<_>>();
        store().set_requests(a, vec![at("one", "2026-12-01T00:00:00.000Z")]);
        store().set_requests(b, vec![at("two", "2026-12-02T00:00:00.000Z")]);
        assert_eq!(mine(), ["two", "one"]);
        assert!(ids(a).is_empty());
        store().set_requests(b, vec![]);
        store().forget_host(a);
        assert!(mine().is_empty());
    }

    #[test]
    fn forgetting_a_host_drops_its_previews_and_name() {
        let host = "forget.test";
        store().set_host(host, vec![dm("a", "one")]);
        store().set_preview(format!("{host}/a"), "hi".into());
        store().set_name(host, "Forget");
        store().forget_host(host);
        assert!(ids(host).is_empty());
        assert_eq!(store().preview(&format!("{host}/a")), None);
        assert_eq!(store().name(host), host);
    }
}
