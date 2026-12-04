use std::collections::BTreeMap;

use crate::edit_mentions::{find_mention_links, literal_ranges};
use crate::mentions::{Target, PRIVATE_CHANNEL};

// The phone's plain-text edit: `[@Ada](mention:user_1)` shows as `@Ada`, and each shown word
// remembers its link in order, so saving unchanged stores the same bytes (TS editMentions.ts).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditDraft {
    pub text: String,
    links: BTreeMap<String, Vec<Option<String>>>,
}

fn shown_for(target: &Target, label: &str, channel_name: &dyn Fn(&str, Option<&str>) -> Option<String>) -> String {
    match target {
        Target::Everyone => "@everyone".into(),
        Target::Here => "@here".into(),
        Target::Channel { id, host } => channel_name(id, host.as_deref()).map_or(PRIVATE_CHANNEL.into(), |n| format!("#{n}")),
        Target::User(_) | Target::Role(_) => {
            let name = label.trim();
            let name = name.strip_prefix('@').unwrap_or(name);
            if name.is_empty() { label.into() } else { format!("@{name}") }
        }
    }
}

// Where each word stands outside code, on the server's word boundaries; longest first at a tie.
fn occurrences(text: &str, words: &[&str]) -> Vec<(usize, String)> {
    let mut sorted = words.to_vec();
    sorted.sort_by(|a, b| b.encode_utf16().count().cmp(&a.encode_utf16().count()));
    let literal = literal_ranges(text);
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (mut found, mut from, mut glued) = (Vec::new(), 0, usize::MAX);
    while from < text.len() {
        let mut best: Option<(usize, &str)> = None;
        for w in &sorted {
            let mut index = text[from..].find(w).map(|n| n + from);
            while let Some(i) = index {
                let before = if i > 0 && i != glued { text[..i].chars().next_back() } else { None };
                let after = text[i + w.len()..].chars().next();
                if !literal.iter().any(|r| r.contains(&i)) && !before.is_some_and(|c| word(c) || "@#&/".contains(c)) && !after.is_some_and(word) {
                    break;
                }
                let next = i + text[i..].chars().next().map_or(1, char::len_utf8);
                index = text[next..].find(w).map(|n| n + next);
            }
            if let Some(i) = index.filter(|i| best.is_none_or(|(b, _)| *i < b)) {
                best = Some((i, w));
            }
        }
        let Some((i, w)) = best else { break };
        found.push((i, w.to_string()));
        from = i + w.len();
        glued = from;
    }
    found
}

pub fn draft(stored: &str, channel_name: &dyn Fn(&str, Option<&str>) -> Option<String>) -> EditDraft {
    let (mut text, mut cursor, mut spans) = (String::new(), 0, BTreeMap::new());
    for link in find_mention_links(stored) {
        text.push_str(&stored[cursor..link.range.start]);
        let shown = shown_for(&link.target, &link.label, channel_name);
        if shown.is_empty() {
            text.push_str(&stored[link.range.clone()]);
        } else {
            spans.insert(text.len(), (shown.clone(), stored[link.range.clone()].to_string()));
            text.push_str(&shown);
        }
        cursor = link.range.end;
    }
    text.push_str(&stored[cursor..]);
    let mut words: Vec<&str> = spans.values().map(|(w, _)| w.as_str()).collect();
    words.sort_unstable();
    words.dedup();
    let mut links: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
    for (i, w) in occurrences(&text, &words) {
        let link = spans.get(&i).filter(|(sw, _)| *sw == w).map(|(_, l)| l.clone());
        links.entry(w).or_default().push(link);
    }
    EditDraft { text, links }
}

pub fn restore(edited: &str, draft: &EditDraft) -> String {
    let words: Vec<&str> = draft.links.keys().map(String::as_str).collect();
    let (mut out, mut cursor, mut seen) = (String::new(), 0, BTreeMap::<String, usize>::new());
    for (i, w) in occurrences(edited, &words) {
        let k = seen.entry(w.clone()).or_default();
        let link = draft.links.get(&w).and_then(|l| l.get(*k)).cloned().flatten();
        *k += 1;
        out.push_str(&edited[cursor..i]);
        out.push_str(link.as_deref().unwrap_or(&w));
        cursor = i + w.len();
    }
    out + &edited[cursor..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(id: &str, host: Option<&str>) -> Option<String> {
        (host.is_none() && id == "chan_a").then(|| "general".into())
    }
    fn round_trip(text: &str) -> String {
        let d = draft(text, &name);
        restore(&d.text, &d)
    }

    #[test]
    fn shows_names_not_links() {
        let shown = |t: &str| draft(t, &name).text;
        assert_eq!(shown("Hey [@Willow](mention:user_7c48), got a sec?"), "Hey @Willow, got a sec?");
        assert_eq!(shown("[@Crew](role:crew) standup now"), "@Crew standup now");
        assert_eq!(shown("[@everyone](mention:everyone) and [@here](mention:here)"), "@everyone and @here");
        assert_eq!(shown("go to [#channel](channel:chan_a) now"), "go to #general now");
        assert_eq!(shown("see [#channel](channel:chan_z)"), "see #private-channel");
        assert_eq!(shown("see [#channel](channel:gryt.example.com/chan_ab12)"), "see #private-channel");
        assert_eq!(shown("code keeps `[@Willow](mention:user_7c48)` as text"), "code keeps `[@Willow](mention:user_7c48)` as text");
    }

    #[test]
    fn stores_the_same_bytes_when_saved_unchanged() {
        for text in [
            "Hey [@Willow](mention:user_7c48), got a sec?",
            "[@Crew](role:crew) standup now",
            "[@everyone](mention:everyone) standup in 5",
            "[@here](mention:here) anyone around?",
            "go to [#channel](channel:chan_a) now",
            "see [#channel](channel:chan_z) instead",
            "see [#channel](channel:gryt.example.com/chan_ab12)",
            "[@Ada](mention:user_1) and [@everyone](mention:everyone) in [#channel](channel:chan_a)",
            "[@Ada](mention:user_1)[@Bob](mention:user_2)",
            "@Ada typed plainly, then [@Ada](mention:user_1) linked",
            "[#channel](channel:chan_y) and [#channel](channel:chan_z) are both private",
            "no mentions here at all",
            "a code span keeps `[@Willow](mention:user_7c48)` as text",
            "an empty label [](mention:user_1) stays as it is",
            "æøå [@Åse](mention:user_9) 👋",
        ] {
            assert_eq!(round_trip(text), text);
        }
    }

    #[test]
    fn keeps_each_link_through_an_edit_and_drops_or_plains_the_rest() {
        let d = draft("ping [@Willow](mention:user_7c48) in [#channel](channel:chan_z)", &name);
        assert_eq!(restore(&format!("please {} today", d.text), &d), "please ping [@Willow](mention:user_7c48) in [#channel](channel:chan_z) today");
        let d = draft("[@Ada](mention:user_1)", &name);
        assert_eq!(restore(&format!("{} and @Ada", d.text), &d), "[@Ada](mention:user_1) and @Ada");
        let d = draft("hi [@Ada](mention:user_1)", &name);
        assert_eq!(restore("hi there", &d), "hi there");
    }
}
