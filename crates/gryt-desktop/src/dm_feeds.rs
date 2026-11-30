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
