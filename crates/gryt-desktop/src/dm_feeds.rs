//! `DmFeeds.tsx`: every server's conversations, into one store.
//!
//! `useDirectMessages` answers for one socket and the messages space needs
//! all of them at once (GRYT-1134), so there is one directory for the
//! process rather than one per server. The Messages column is the only
//! column in Gryt that crosses servers, and this is what lets it.
//!
//! The per-server event loop writes its own host's slice. A connection going
//! away forgets it, so a server that is gone stops contributing rows — that
//! is `forgetHost` in the effect's cleanup there.
//!
//! One thing there is React's and not ours. The publish and the forget are
//! one effect, because split in two, StrictMode's cleanup ran the forget
//! while the publish saw unchanged deps and never re-fired. Nothing here
//! double-mounts, so they are two calls.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gryt_core::dm::{Conversation, Directory, Entry};

pub struct Feeds {
    held: Mutex<Directory>,
    /// `useConversationPreviews`, keyed by `preview_key`. Read from this
    /// device's archive there, so it crosses servers exactly as the
    /// directory does — one per server left the rows on every other one
    /// blank.
    previews: Mutex<HashMap<String, String>>,
    /// `servers[host].name`. The column names a server when two rows carry
    /// one name, and it has to be able to name any of them, not just the one
    /// being looked at.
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
    /// One server's answer, replacing whatever it said before.
    pub fn set_host(&self, host: &str, conversations: Vec<Conversation>) {
        self.held
            .lock()
            .expect("dm directory")
            .set_host(host, conversations);
    }

    /// Everything that server holds, for the arrive-one-at-a-time events.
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

    /// Newest first, across every server.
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

    /// The server's own name, or its host where it has not said one.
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
