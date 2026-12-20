use std::collections::HashMap;

// Channels only: DM history on disk is sealed, and a plain-text draft next to it would undo that.
pub fn key(host: &str, conversation: &str, thread: Option<&str>) -> String {
    match thread {
        Some(thread) => format!("gryt_draft::{host}::{conversation}::{thread}"),
        None => format!("gryt_draft::{host}::{conversation}"),
    }
}

#[derive(Default)]
pub struct Disk {
    saved: HashMap<String, String>,
}

impl Disk {
    pub fn first_load(&mut self, key: &str, occupied: bool) -> Option<String> {
        if self.saved.contains_key(key) {
            return None;
        }
        // Text already in the box wins, and is what gets saved for this key from now on.
        let text = if occupied { String::new() } else { crate::local_store::get_item(key).unwrap_or_default() };
        self.saved.insert(key.to_string(), text.clone());
        (!text.trim().is_empty()).then_some(text)
    }

    pub fn keep(&mut self, key: &str, text: &str) {
        let Some(saved) = self.saved.get_mut(key) else { return };
        if saved == text {
            return;
        }
        *saved = text.to_string();
        if text.trim().is_empty() {
            crate::local_store::remove_item(key);
        } else {
            crate::local_store::set_item(key, text.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_keyed_by_server_conversation_and_thread() {
        assert_eq!(key("a.example", "general", None), "gryt_draft::a.example::general");
        assert_eq!(key("a.example", "general", Some("t1")), "gryt_draft::a.example::general::t1");
        assert_ne!(key("a.example", "general", None), key("b.example", "general", None));
    }

    #[test]
    fn nothing_is_written_for_a_box_never_loaded() {
        let mut disk = Disk::default();
        disk.keep("gryt_draft::never.example::x", "hello");
        assert!(disk.saved.is_empty());
    }
}
