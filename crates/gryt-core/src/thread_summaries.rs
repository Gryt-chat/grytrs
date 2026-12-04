use std::collections::HashMap;

use serde_json::{Map, Value};

#[derive(Debug, Clone, Default)]
pub struct Summaries {
    by_root: HashMap<String, Map<String, Value>>,
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

impl Summaries {
    fn merge(&mut self, root: &str, t: &Map<String, Value>) {
        let entry = self.by_root.entry(root.to_string()).or_default();
        for (k, v) in t {
            entry.insert(k.clone(), v.clone());
        }
    }

    pub fn on_channel_history(&mut self, threads: &Value) {
        for t in threads.as_array().into_iter().flatten() {
            let (Some(root), Some(obj)) = (str_field(t, "root_message_id").filter(|r| !r.is_empty()), t.as_object()) else { continue };
            self.merge(root, obj);
        }
    }

    pub fn on_created(&mut self, t: &Value, open: &str) {
        if str_field(t, "conversation_id") != Some(open) {
            return;
        }
        if let (Some(root), Some(obj)) = (str_field(t, "root_message_id"), t.as_object()) {
            self.by_root.insert(root.to_string(), obj.clone());
        }
    }

    pub fn on_updated(&mut self, t: &Value, open: &str) {
        if str_field(t, "conversation_id") != Some(open) {
            return;
        }
        if let (Some(root), Some(obj)) = (str_field(t, "root_message_id"), t.as_object()) {
            self.merge(root, obj);
        }
    }

    pub fn on_deleted(&mut self, p: &Value, open: &str) {
        if str_field(p, "conversation_id") != Some(open) {
            return;
        }
        if let Some(root) = str_field(p, "root_message_id") {
            self.by_root.remove(root);
        }
    }

    pub fn reply_count(&self, root: &str) -> Option<u64> {
        self.by_root.get(root).map(|t| t.get("reply_count").and_then(Value::as_f64).map_or(0, |n| n.max(0.0) as u64))
    }

    pub fn get(&self, root: &str) -> Option<&Map<String, Value>> {
        self.by_root.get(root)
    }

    pub fn thread_id(&self, root: &str) -> Option<&str> {
        self.by_root.get(root).and_then(|t| t.get("thread_id")).and_then(Value::as_str)
    }
}

pub fn replies_label(n: u64) -> String {
    format!("{n} {}", if n == 1 { "reply" } else { "replies" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_fills_any_channel_and_updates_merge() {
        let mut s = Summaries::default();
        s.on_channel_history(&json!([{ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "other", "reply_count": 2, "title": "Poll" }, { "thread_id": "x" }]));
        assert_eq!(s.reply_count("m1"), Some(2));
        s.on_updated(&json!({ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "other", "reply_count": 3 }), "other");
        assert_eq!(s.reply_count("m1"), Some(3));
        assert_eq!(s.by_root["m1"]["title"], json!("Poll"));
        s.on_updated(&json!({ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "other", "reply_count": 9 }), "general");
        assert_eq!(s.reply_count("m1"), Some(3));
    }

    #[test]
    fn created_replaces_and_deleted_removes() {
        let mut s = Summaries::default();
        s.on_channel_history(&json!([{ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "c", "reply_count": 4, "title": "Old" }]));
        s.on_created(&json!({ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "c", "reply_count": 0 }), "c");
        assert_eq!(s.reply_count("m1"), Some(0));
        assert!(s.by_root["m1"].get("title").is_none());
        s.on_deleted(&json!({ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "elsewhere" }), "c");
        assert!(s.reply_count("m1").is_some());
        s.on_deleted(&json!({ "thread_id": "t1", "root_message_id": "m1", "conversation_id": "c" }), "c");
        assert_eq!(s.reply_count("m1"), None);
        assert_eq!(replies_label(1), "1 reply");
        assert_eq!(replies_label(2), "2 replies");
    }
}
