//! `useLocalDmSearch`: search over this device's own copy of its DMs, in the same shape as
//! the server's search so one panel draws both. Nothing leaves the device.

use crate::protocol::{Message, SearchFile, SearchHit};

const SNIPPET: usize = 90;
/// Enough to page through by scrolling; past this the box wants narrowing.
const MAX_HITS: usize = 1000;

/// `localSnippet`: the match wrapped in U+0002 … U+0003, the way the server marks it.
pub fn snippet(text: &str, needle: &str) -> String {
    let flat: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let lower: Vec<char> = flat.iter().flat_map(|c| c.to_lowercase()).collect();
    let n: Vec<char> = needle.chars().collect();
    let cut = |a: usize, b: usize| flat[a.min(flat.len())..b.min(flat.len())].iter().collect::<String>();
    // Lowercasing that changes length (rare) falls back to the start, as a miss does.
    let at = (!n.is_empty() && lower.len() == flat.len()).then(|| lower.windows(n.len()).position(|w| w == n.as_slice())).flatten();
    let Some(at) = at else { return cut(0, SNIPPET) };
    let start = at.saturating_sub(30);
    let end = (at + n.len() + SNIPPET - 30).min(flat.len());
    format!(
        "{}{}\u{2}{}\u{3}{}{}",
        if start > 0 { "\u{2026}" } else { "" },
        cut(start, at),
        cut(at, at + n.len()),
        cut(at + n.len(), end),
        if end < flat.len() { "\u{2026}" } else { "" }
    )
}

fn passes(m: &Message, filters: &[(&str, &str)]) -> bool {
    let at = m.created_at_ms().unwrap_or(0);
    filters.iter().all(|&(key, value)| match key {
        "from" => m.sender_id.as_deref() == Some(value),
        "before" => crate::protocol::iso_to_ms(value).is_none_or(|t| at < t),
        "after" => crate::protocol::iso_to_ms(value).is_none_or(|t| at > t),
        "has" => match value {
            "link" => m.body().contains("http://") || m.body().contains("https://"),
            "file" => !m.files().is_empty(),
            "image" => m.files().iter().any(|f| f.mime.as_deref().is_some_and(|t| t.starts_with("image/"))),
            _ => true,
        },
        _ => true,
    })
}

/// Messages and files that match, newest first, from each `(conversation, its messages)`.
pub fn search(conversations: &[(&str, &[Message])], query: &str, filters: &[(&str, &str)]) -> (Vec<SearchHit>, Vec<SearchHit>) {
    let needle = query.trim().to_lowercase();
    let only = filters.iter().find(|(k, _)| *k == "in").map(|(_, v)| *v);
    let (mut messages, mut files) = (Vec::new(), Vec::new());
    for &(conversation_id, list) in conversations {
        if only.is_some_and(|c| c != conversation_id) {
            continue;
        }
        for m in list.iter().filter(|m| !m.waiting && passes(m, filters)) {
            let hit = SearchHit {
                conversation_id: conversation_id.into(),
                message_id: m.message_id.clone(),
                sender_server_id: m.sender_id.clone().unwrap_or_default(),
                created_at: m.created_at.as_ref().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default(),
                ..Default::default()
            };
            if !m.body().is_empty() && (needle.is_empty() || m.body().to_lowercase().contains(&needle)) {
                messages.push(SearchHit { snippet: snippet(m.body(), &needle), ..hit.clone() });
            }
            for f in m.files().iter().filter(|f| needle.is_empty() || f.original_name.as_deref().unwrap_or_default().to_lowercase().contains(&needle)) {
                files.push(SearchHit { file: Some(SearchFile { file_id: f.file_id.clone(), name: f.original_name.clone(), mime: f.mime.clone(), size: f.size }), ..hit.clone() });
            }
        }
    }
    let newest = |v: &mut Vec<SearchHit>| {
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        v.truncate(MAX_HITS);
    };
    newest(&mut messages);
    newest(&mut files);
    (messages, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_mark_the_match_as_the_server_does() {
        assert_eq!(snippet("hello  there   world", "there"), "hello \u{2}there\u{3} world");
        assert_eq!(snippet("no match here", "zzz"), "no match here");
        let long = format!("{} needle {}", "a ".repeat(40), "b ".repeat(80));
        let s = snippet(&long, "needle");
        assert!(s.starts_with('\u{2026}') && s.ends_with('\u{2026}') && s.contains("\u{2}needle\u{3}"));
    }

    #[test]
    fn finds_words_files_and_respects_filters() {
        let m = |id: &str, from: &str, text: &str, at: &str| -> Message {
            serde_json::from_value(serde_json::json!({ "messageId": id, "senderServerUserId": from, "text": text, "createdAt": at })).unwrap()
        };
        let mut pic = m("p", "b", "", "2026-11-23T12:00:00.000Z");
        pic.enriched_attachments = Some(vec![serde_json::from_value(serde_json::json!({ "file_id": "f1", "original_name": "Holiday.png", "mime": "image/png" })).unwrap()]);
        let list = vec![m("1", "a", "Hello there", "2026-11-23T10:00:00.000Z"), m("2", "b", "hello again", "2026-11-23T11:00:00.000Z"), pic];
        let (msgs, files) = search(&[("dm1", &list)], "HELLO", &[]);
        assert_eq!(msgs.iter().map(|h| h.message_id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert!(files.is_empty());
        let (msgs, _) = search(&[("dm1", &list)], "hello", &[("from", "a")]);
        assert_eq!(msgs.len(), 1);
        let (_, files) = search(&[("dm1", &list)], "holiday", &[("has", "image")]);
        assert_eq!(files[0].file.as_ref().map(|f| f.file_id.as_str()), Some("f1"));
        assert!(search(&[("dm1", &list)], "hello", &[("in", "dm2")]).0.is_empty());
    }
}
