//! `useCallBubbles.ts`: the call chat's live layer, which is who is typing in
//! it and what each person just said (GRYT-1911).
//!
//! A bubble pops from that person's tile, lasts ten seconds and goes. Nothing
//! here is history — the channel's own messages are that, and this is the two
//! most recent lines per person, drawn over their face.

use std::collections::{HashMap, HashSet};

/// How long a bubble stays up.
pub const BUBBLE_MS: i64 = 10_000;
/// How long a typing dot stays up with nothing further said.
pub const TYPING_MS: i64 = 8_000;
/// Bubbles kept per person, newest last.
pub const KEEP: usize = 2;
/// How many messages back a reply can quote.
pub const QUOTABLE: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Reaction {
    pub src: String,
    pub amount: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bubble {
    pub id: String,
    pub text: String,
    /// "Name: text" of the message this one answers, when it was said
    /// recently.
    pub quote: Option<String>,
    pub reactions: Vec<Reaction>,
    /// The first link in it, drawn as a small card.
    pub url: Option<String>,
    /// When it goes. Epoch milliseconds.
    pub until: i64,
}

/// The first `https?://` run in the text, as `/https?:\/\/[^\s<>)\]]+/` finds
/// it. Written out rather than with a regex crate: one pattern is not worth a
/// dependency, and this one is three characters of class.
pub fn first_url(text: &str) -> Option<String> {
    let stop = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')' | ']');
    for scheme in ["https://", "http://"] {
        if let Some(at) = text.find(scheme) {
            let rest = &text[at..];
            let end = rest.find(stop).unwrap_or(rest.len());
            // A bare scheme with nothing after it is not a link.
            if end > scheme.len() {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

/// What `recent` holds, so a reply can say what it answers. Insertion
/// ordered and capped: the oldest goes when the cap is passed, which is
/// `recent.delete(recent.keys().next().value)`.
#[derive(Debug, Clone, Default)]
pub struct Recent {
    order: Vec<String>,
    lines: HashMap<String, String>,
}

impl Recent {
    pub fn remember(&mut self, message_id: &str, nickname: Option<&str>, text: &str) {
        let line = format!("{}: {text}", nickname.unwrap_or("Someone"));
        if self.lines.insert(message_id.to_string(), line).is_none() {
            self.order.push(message_id.to_string());
        }
        if self.order.len() > QUOTABLE {
            let oldest = self.order.remove(0);
            self.lines.remove(&oldest);
        }
    }

    pub fn quote(&self, message_id: &str) -> Option<String> {
        self.lines.get(message_id).cloned()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// A message as far as this cares.
#[derive(Debug, Clone, Default)]
pub struct Said<'a> {
    pub message_id: &'a str,
    pub conversation_id: &'a str,
    pub sender_id: &'a str,
    pub nickname: Option<&'a str>,
    pub thread_id: Option<&'a str>,
    pub reply_to: Option<&'a str>,
    /// Already through `plain_text`.
    pub text: &'a str,
    /// The original, for the link scan: `plain_text` eats a Markdown link's
    /// href and keeps only its label.
    pub raw: &'a str,
    /// A placeholder the server sends when it could not read the real thing.
    pub text_fallback: bool,
}

/// `onMessage`'s guard. A thread reply belongs to the thread panel, an empty
/// message has nothing to draw, and a fallback is the server saying it does
/// not know what was said.
pub fn accepts(msg: &Said, conversation_id: &str) -> bool {
    msg.conversation_id == conversation_id
        && msg.thread_id.is_none_or(str::is_empty)
        && !msg.text.is_empty()
        && !msg.text_fallback
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Newest last; only the last two per person are kept.
    pub bubbles: HashMap<String, Vec<Bubble>>,
    pub typing: HashSet<String>,
    /// Messages seen since the call started, for "n new" while the view is
    /// hidden.
    pub total: usize,
    /// When each person's typing dot goes.
    typing_until: HashMap<String, i64>,
    recent: Recent,
}

impl State {
    /// `onMessage`. Returns false when the guard turned it away.
    pub fn said(&mut self, msg: &Said, conversation_id: &str, now_ms: i64) -> bool {
        if !accepts(msg, conversation_id) {
            return false;
        }
        let bubble = Bubble {
            id: msg.message_id.to_string(),
            text: msg.text.to_string(),
            quote: msg.reply_to.and_then(|id| self.recent.quote(id)),
            reactions: Vec::new(),
            url: first_url(msg.raw),
            until: now_ms + BUBBLE_MS,
        };
        self.recent.remember(msg.message_id, msg.nickname, msg.text);
        // Saying something is the end of typing it.
        self.set_typing(msg.sender_id, false, now_ms);
        self.total += 1;
        let list = self.bubbles.entry(msg.sender_id.to_string()).or_default();
        list.push(bubble);
        if list.len() > KEEP {
            list.drain(..list.len() - KEEP);
        }
        true
    }

    /// `onReaction`. Only a bubble still up takes one: a reaction on an older
    /// message has nowhere to go.
    pub fn reacted(&mut self, sender_id: &str, message_id: &str, reactions: Vec<Reaction>) -> bool {
        let Some(list) = self.bubbles.get_mut(sender_id) else {
            return false;
        };
        let Some(b) = list.iter_mut().find(|b| b.id == message_id) else {
            return false;
        };
        b.reactions = reactions;
        true
    }

    pub fn set_typing(&mut self, user_id: &str, on: bool, now_ms: i64) {
        self.typing_until.remove(user_id);
        if on {
            self.typing.insert(user_id.to_string());
            self.typing_until
                .insert(user_id.to_string(), now_ms + TYPING_MS);
        } else {
            self.typing.remove(user_id);
        }
    }

    /// The timers, run off the frame clock rather than one `setTimeout` each.
    pub fn expire(&mut self, now_ms: i64) {
        for list in self.bubbles.values_mut() {
            list.retain(|b| b.until > now_ms);
        }
        self.bubbles.retain(|_, list| !list.is_empty());
        self.typing_until.retain(|user, until| {
            let alive = *until > now_ms;
            if !alive {
                self.typing.remove(user);
            }
            alive
        });
    }

    pub fn for_person(&self, user_id: &str) -> &[Bubble] {
        self.bubbles.get(user_id).map_or(&[], Vec::as_slice)
    }

    pub fn is_typing(&self, user_id: &str) -> bool {
        self.typing.contains(user_id)
    }
}

/// The three rows under a hovered bubble, in order.
pub const ACTIONS: [(&str, &str); 3] = [
    ("reply", "Reply"),
    ("react", "React"),
    ("open", "Open in chat"),
];

/// The link card's second line.
pub fn card_line(host: &str) -> String {
    format!("{host} \u{b7} opens in the chat")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_700_000_000_000;

    fn said<'a>(id: &'a str, who: &'a str, text: &'a str) -> Said<'a> {
        Said {
            message_id: id,
            conversation_id: "voice",
            sender_id: who,
            nickname: Some("Kari"),
            text,
            raw: text,
            ..Default::default()
        }
    }

    #[test]
    fn a_link_is_found_and_stops_at_the_bracket_that_wrapped_it() {
        assert_eq!(
            first_url("see https://gryt.chat/docs now").as_deref(),
            Some("https://gryt.chat/docs")
        );
        assert_eq!(
            first_url("(https://gryt.chat/a)").as_deref(),
            Some("https://gryt.chat/a")
        );
        assert_eq!(
            first_url("<https://gryt.chat/b>").as_deref(),
            Some("https://gryt.chat/b")
        );
        assert_eq!(first_url("nothing here").as_deref(), None);
        assert_eq!(first_url("https:// ").as_deref(), None);
    }

    #[test]
    fn https_is_preferred_over_http_wherever_it_sits() {
        // The original alternation tries `https?`, so the earliest match in
        // the string wins. Both spellings resolve to the same first run here.
        assert_eq!(
            first_url("http://a.example https://b.example").as_deref(),
            Some("https://b.example")
        );
    }

    #[test]
    fn only_the_two_newest_are_kept() {
        let mut s = State::default();
        for n in 0..4 {
            let id = format!("m{n}");
            assert!(s.said(&said(&id, "kari", "hei"), "voice", NOW));
        }
        let kept: Vec<&str> = s.for_person("kari").iter().map(|b| b.id.as_str()).collect();
        assert_eq!(kept, vec!["m2", "m3"]);
        assert_eq!(s.total, 4);
    }

    #[test]
    fn a_thread_reply_and_an_empty_message_are_turned_away() {
        let mut s = State::default();
        let mut in_thread = said("m1", "kari", "hei");
        in_thread.thread_id = Some("t1");
        assert!(!s.said(&in_thread, "voice", NOW));

        let empty = said("m2", "kari", "");
        assert!(!s.said(&empty, "voice", NOW));

        let mut fallback = said("m3", "kari", "a message");
        fallback.text_fallback = true;
        assert!(!s.said(&fallback, "voice", NOW));

        let elsewhere = said("m4", "kari", "hei");
        assert!(!s.said(&elsewhere, "another-channel", NOW));
        assert!(s.bubbles.is_empty());
    }

    #[test]
    fn a_reply_quotes_what_it_answers_with_who_said_it() {
        let mut s = State::default();
        s.said(&said("m1", "kari", "where are we on this"), "voice", NOW);
        let mut reply = said("m2", "jon", "nearly done");
        reply.reply_to = Some("m1");
        s.said(&reply, "voice", NOW);
        assert_eq!(
            s.for_person("jon")[0].quote.as_deref(),
            Some("Kari: where are we on this")
        );
    }

    #[test]
    fn a_reply_to_something_older_than_thirty_quotes_nothing() {
        let mut recent = Recent::default();
        for n in 0..QUOTABLE + 1 {
            recent.remember(&format!("m{n}"), Some("Kari"), "hei");
        }
        assert_eq!(recent.len(), QUOTABLE);
        assert_eq!(recent.quote("m0"), None);
        assert!(recent.quote("m1").is_some());
    }

    #[test]
    fn an_unnamed_sender_is_someone() {
        let mut recent = Recent::default();
        recent.remember("m1", None, "hei");
        assert_eq!(recent.quote("m1").as_deref(), Some("Someone: hei"));
    }

    #[test]
    fn a_bubble_goes_after_ten_seconds() {
        let mut s = State::default();
        s.said(&said("m1", "kari", "hei"), "voice", NOW);
        s.expire(NOW + BUBBLE_MS - 1);
        assert_eq!(s.for_person("kari").len(), 1);
        s.expire(NOW + BUBBLE_MS);
        assert!(s.for_person("kari").is_empty());
        // The map does not keep an empty list behind.
        assert!(s.bubbles.is_empty());
    }

    #[test]
    fn a_typing_dot_goes_after_eight_seconds_of_nothing() {
        let mut s = State::default();
        s.set_typing("kari", true, NOW);
        assert!(s.is_typing("kari"));
        s.expire(NOW + TYPING_MS - 1);
        assert!(s.is_typing("kari"));
        s.expire(NOW + TYPING_MS);
        assert!(!s.is_typing("kari"));
    }

    #[test]
    fn saying_something_is_the_end_of_typing_it() {
        let mut s = State::default();
        s.set_typing("kari", true, NOW);
        s.said(&said("m1", "kari", "hei"), "voice", NOW);
        assert!(!s.is_typing("kari"));
    }

    #[test]
    fn a_reaction_lands_only_on_a_bubble_still_up() {
        let mut s = State::default();
        s.said(&said("m1", "kari", "hei"), "voice", NOW);
        let hearts = vec![Reaction { src: ":heart:".into(), amount: 2 }];
        assert!(s.reacted("kari", "m1", hearts.clone()));
        assert_eq!(s.for_person("kari")[0].reactions, hearts);
        assert!(!s.reacted("kari", "gone", hearts.clone()));
        assert!(!s.reacted("nobody", "m1", hearts));
    }
}
