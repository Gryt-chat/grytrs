//! `chatEditorMentions.ts` and `findMentionLinks`: a stored message split into
//! the plain runs and mention pills the editor shows while it's being edited,
//! and the text those pills send back (GRYT-1461).

use std::collections::BTreeMap;

use crate::mentions::{channel_href, target, Target, PRIVATE_CHANNEL};

/// One mention link found in a message, by byte range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionLink {
    pub range: std::ops::Range<usize>,
    pub label: String,
    pub target: Target,
}

/// `LITERAL`: fenced blocks, closed or running to the end, then inline code.
fn literal_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| rest.starts_with(f)) {
            let end = rest[3..].find(fence).map_or(text.len(), |n| i + 3 + n + 3);
            out.push(i..end);
            i = end;
            continue;
        }
        if rest.starts_with('`') {
            if let Some(n) = rest[1..].find(['`', '\n']).filter(|n| rest.as_bytes()[1 + n] == b'`') {
                out.push(i..i + n + 2);
                i += n + 2;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// `LINK`, `/\[([^\]\n]*)\]\(([^)\s]*)\)/g`, at `i`: the match's end, label and href.
fn link_at(text: &str, i: usize) -> Option<(usize, &str, &str)> {
    let rest = text[i..].strip_prefix('[')?;
    let label_len = rest.find([']', '\n']).unwrap_or(rest.len());
    let after = rest[label_len..].strip_prefix("](")?;
    let href_len = after.find(|c: char| c == ')' || crate::js::is_space(c)).unwrap_or(after.len());
    after[href_len..].strip_prefix(')')?;
    let end = i + 1 + label_len + 2 + href_len + 1;
    Some((end, &rest[..label_len], &after[..href_len]))
}

/// `findMentionLinks`: every `[label](href)` naming someone, outside code.
/// A link that starts inside code still takes its text, so nothing inside it is read again.
pub fn find_mention_links(text: &str) -> Vec<MentionLink> {
    let literal = literal_ranges(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let Some((end, label, href)) = link_at(text, i) else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if !literal.iter().any(|r| r.contains(&i)) {
            if let Some(target) = target(href) {
                out.push(MentionLink { range: i..end, label: label.to_string(), target });
            }
        }
        i = end;
    }
    out
}

/// What the composer's mention node holds: its `dataset` and the text it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorPill {
    pub dataset: BTreeMap<String, String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Pill(EditorPill),
}

fn pill_for(target: &Target, label: &str, channel_name: &dyn Fn(&str) -> Option<String>) -> EditorPill {
    let set = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    match target {
        Target::Channel { id, host } => {
            let mut dataset: BTreeMap<String, String> = set(&[("channelId", id)]);
            if let Some(h) = host.as_deref().filter(|h| !h.is_empty()) {
                dataset.insert("channelHost".into(), h.into());
            }
            // Another server's channel is private here, so its name is never asked for.
            let name = if host.as_deref().is_some_and(|h| !h.is_empty()) { None } else { channel_name(id) };
            EditorPill { dataset, text: name.map_or_else(|| PRIVATE_CHANNEL.to_string(), |n| format!("#{n}")) }
        }
        Target::Role(id) => EditorPill { dataset: set(&[("roleId", id), ("mentionName", label)]), text: label.into() },
        Target::User(id) => EditorPill { dataset: set(&[("mentionId", id), ("mentionName", label)]), text: label.into() },
        Target::Everyone => EditorPill { dataset: set(&[("mentionId", "everyone"), ("mentionName", label)]), text: label.into() },
        Target::Here => EditorPill { dataset: set(&[("mentionId", "here"), ("mentionName", label)]), text: label.into() },
    }
}

/// `parseEditSegments`. `channel_name` only picks the name a pill shows; the pill keeps the real link.
pub fn parse_edit_segments(text: &str, channel_name: &dyn Fn(&str) -> Option<String>) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut cursor = 0;
    for link in find_mention_links(text) {
        if link.range.start > cursor {
            out.push(Segment::Text(text[cursor..link.range.start].to_string()));
        }
        out.push(Segment::Pill(pill_for(&link.target, &link.label, channel_name)));
        cursor = link.range.end;
    }
    if cursor < text.len() || out.is_empty() {
        out.push(Segment::Text(text[cursor..].to_string()));
    }
    out
}

/// `reserializeEditSegments`: what the pills send, so an edit keeps its mentions.
pub fn reserialize_edit_segments(segments: &[Segment]) -> String {
    let mut out = String::new();
    for segment in segments {
        let pill = match segment {
            Segment::Text(t) => {
                out.push_str(t);
                continue;
            }
            Segment::Pill(p) => p,
        };
        let get = |k: &str| pill.dataset.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let name = get("mentionName").unwrap_or(&pill.text);
        if let Some(role) = get("roleId") {
            out.push_str(&format!("[{name}](role:{role})"));
        } else if let Some(id) = get("channelId") {
            out.push_str(&format!("[#channel]({})", channel_href(id, get("channelHost"))));
        } else if let Some(id) = get("mentionId") {
            out.push_str(&format!("[{name}](mention:{id})"));
        }
    }
    out
}
