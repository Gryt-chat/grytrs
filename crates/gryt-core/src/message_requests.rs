use crate::dm::Conversation;
use crate::dm_archive::Content;
use crate::lang::{msg, tr, Msg};
use crate::trf;

pub const MAX_CHARS: usize = 1_000;
pub const TITLE: Msg = msg("Message requests");
pub const EMPTY: Msg = msg("No message requests.");
pub const DELETE: Msg = msg("Delete");
pub const TOO_LONG: Msg = msg("That’s too long for a first message.");
pub const UNREADABLE: Msg = msg("This message can’t be shown.");

// What a chat with somebody who hasn't let you in yet says when more than one plain text is tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    First,
    Waiting,
}

pub fn standing(c: &Conversation) -> Option<Standing> {
    match c.request.as_deref()? {
        "first" => Some(Standing::First),
        "waiting" => Some(Standing::Waiting),
        _ => None,
    }
}

impl Standing {
    pub fn text_refusal(self, name: &str, text: &str) -> Option<String> {
        match self {
            Self::Waiting => Some(waiting(name)),
            Self::First => (text.encode_utf16().count() > MAX_CHARS).then(|| tr(TOO_LONG).into()),
        }
    }

    pub fn file_refusal(self, name: &str) -> String {
        match self {
            Self::Waiting => waiting(name),
            Self::First => trf!("You can send files once {name} accepts your message", name),
        }
    }
}

fn waiting(name: &str) -> String {
    trf!("You can write more once {name} accepts", name)
}

// What's kept from somebody who isn't let in. The rest would file many messages at once, or fetch something.
pub fn kept(content: &Content) -> bool {
    !matches!(content, Content::History { .. } | Content::Import { .. } | Content::ImportBundle { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stranger_cant_file_a_history_or_an_import() {
        assert!(kept(&Content::Message { id: "m".into(), text: "hi".into(), reply_to: None, attachments: None }));
        assert!(!kept(&Content::ImportBundle { id: "m".into(), attachments: Default::default() }));
        assert!(!kept(&Content::History { id: "m".into(), entries: vec![] }));
    }

    #[test]
    fn the_first_message_is_text_and_the_next_waits() {
        let chat = |request: serde_json::Value| standing(&serde_json::from_value(serde_json::json!({ "conversation_id": "dm_1", "request": request })).unwrap());
        assert_eq!((chat("first".into()), chat("waiting".into()), chat("later".into()), chat(serde_json::Value::Null)), (Some(Standing::First), Some(Standing::Waiting), None, None));
        assert_eq!(Standing::First.text_refusal("Mia", "hi"), None);
        assert!(Standing::First.text_refusal("Mia", &"x".repeat(1_001)).is_some());
        assert_eq!(Standing::Waiting.text_refusal("Mia", "hi").as_deref(), Some("You can write more once Mia accepts"));
    }
}
