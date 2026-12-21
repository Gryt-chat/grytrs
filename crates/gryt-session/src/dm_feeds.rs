use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gryt_core::dm::{Conversation, Directory, Entry};

pub struct Feeds {
    held: Mutex<Directory>,
    previews: Mutex<HashMap<String, String>>,
    names: Mutex<HashMap<String, String>>,
}

pub fn store() -> &'static Feeds {
    static FEEDS: OnceLock<Feeds> = OnceLock::new();
    FEEDS.get_or_init(|| Feeds {
        held: Mutex::new(Directory::default()),
        previews: Mutex::new(HashMap::new()),
        names: Mutex::new(HashMap::new()),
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
        self.clear_previews(host);
        self.names.lock().expect("dm names").remove(host);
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

    pub fn apply_list(&self, host: &str, conversations: Vec<Conversation>, allow_dms: Option<bool>) {
        self.set_host(host, conversations);
        if let Some(allow) = allow_dms {
            self.set_dms_off(host, !allow);
        }
    }

    pub fn apply_opened(&self, host: &str, c: Conversation) {
        if c.conversation_id.is_empty() {
            return;
        }
        let mut held = self.for_host(host);
        match held
            .iter()
            .position(|h| h.conversation_id == c.conversation_id)
        {
            Some(at) => held[at] = c,
            None => held.push(c),
        }
        self.set_host(host, held);
    }

    pub fn apply_left(&self, host: &str, id: &str) {
        let held: Vec<Conversation> = self
            .for_host(host)
            .into_iter()
            .filter(|c| c.conversation_id != id)
            .collect();
        self.set_host(host, held);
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
    fn opened_replaces_or_appends_and_left_removes() {
        let host = "opened.test";
        store().apply_list(host, vec![dm("a", "one")], None);
        store().apply_opened(host, dm("a", "two"));
        store().apply_opened(host, dm("b", "three"));
        assert_eq!(ids(host), vec!["a", "b"]);
        assert_eq!(store().for_host(host)[0].name.as_deref(), Some("two"));
        store().apply_left(host, "a");
        assert_eq!(ids(host), vec!["b"]);
        store().apply_opened(host, dm("", "nameless"));
        assert_eq!(ids(host), vec!["b"]);
    }

    #[test]
    fn forgetting_a_host_drops_its_previews_and_name() {
        let host = "forget.test";
        store().apply_list(host, vec![dm("a", "one")], None);
        store().set_preview(format!("{host}/a"), "hi".into());
        store().set_name(host, "Forget");
        store().forget_host(host);
        assert!(ids(host).is_empty());
        assert_eq!(store().preview(&format!("{host}/a")), None);
        assert_eq!(store().name(host), host);
    }

    #[test]
    fn a_list_without_allow_dms_keeps_the_last_answer() {
        let host = "allow.test";
        store().apply_list(host, vec![], Some(false));
        assert!(store().dms_off(host));
        store().apply_list(host, vec![], None);
        assert!(store().dms_off(host));
        store().apply_list(host, vec![], Some(true));
        assert!(!store().dms_off(host));
    }
}
