use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Server,
    Folder { channel_ids: Vec<String> },
    Conversation { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCount {
    pub conversation_id: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Tallies {
    pub unread: HashMap<String, usize>,
    pub mentions: HashMap<String, usize>,
    pub threads: HashMap<String, ThreadCount>,
}

impl Tallies {
    pub fn conversation(&self, id: &str) -> usize {
        self.unread.get(id).copied().unwrap_or(0)
            + self.mentions.get(id).copied().unwrap_or(0)
            + self
                .threads
                .values()
                .filter(|t| t.conversation_id == id)
                .map(|t| t.count)
                .sum::<usize>()
    }

    pub fn server(&self) -> usize {
        self.unread.values().sum::<usize>()
            + self.mentions.values().sum::<usize>()
            + self.threads.values().map(|t| t.count).sum::<usize>()
    }
}

pub fn waiting_in(scope: &Scope, tallies: &Tallies) -> usize {
    match scope {
        Scope::Server => tallies.server(),
        Scope::Folder { channel_ids } => {
            channel_ids.iter().map(|id| tallies.conversation(id)).sum()
        }
        Scope::Conversation { id } => tallies.conversation(id),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Emit {
    ReadSet { conversation_id: String, message_id: Option<String> },
    MentionsSeen {
        conversation_id: Option<String>,
        include_threads: bool,
    },
    ThreadMentionsSeen { conversation_id: String, thread_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clear {
    Server,
    Conversation { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Work {
    pub clears: Vec<Clear>,
    pub emits: Vec<Emit>,
}

pub fn work_for(scope: &Scope, unread_ids: &[String]) -> Work {
    match scope {
        Scope::Server => Work {
            clears: vec![Clear::Server],
            emits: unread_ids
                .iter()
                .map(|id| Emit::ReadSet { conversation_id: id.clone(), message_id: None })
                .chain(std::iter::once(Emit::MentionsSeen {
                    conversation_id: None,
                    include_threads: false,
                }))
                .collect(),
        },
        Scope::Folder { channel_ids } => Work {
            clears: channel_ids
                .iter()
                .map(|id| Clear::Conversation { id: id.clone() })
                .collect(),
            emits: channel_ids.iter().flat_map(|id| conversation_emits(id)).collect(),
        },
        Scope::Conversation { id } => Work {
            clears: vec![Clear::Conversation { id: id.clone() }],
            emits: conversation_emits(id),
        },
    }
}

fn conversation_emits(id: &str) -> Vec<Emit> {
    vec![
        Emit::MentionsSeen {
            conversation_id: Some(id.to_string()),
            include_threads: true,
        },
        Emit::ReadSet { conversation_id: id.to_string(), message_id: None },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tallies() -> Tallies {
        let mut t = Tallies::default();
        t.unread.insert("general".into(), 3);
        t.mentions.insert("general".into(), 1);
        t.unread.insert("voice-chat".into(), 2);
        t.threads.insert(
            "t1".into(),
            ThreadCount { conversation_id: "general".into(), count: 4 },
        );
        t.threads.insert(
            "t2".into(),
            ThreadCount { conversation_id: "offtopic".into(), count: 5 },
        );
        t
    }

    #[test]
    fn a_conversation_is_its_own_three() {
        assert_eq!(tallies().conversation("general"), 3 + 1 + 4);
        assert_eq!(tallies().conversation("voice-chat"), 2);
        assert_eq!(tallies().conversation("nothing-here"), 0);
    }

    #[test]
    fn a_server_is_every_map_totalled() {
        assert_eq!(tallies().server(), 3 + 1 + 2 + 4 + 5);
    }

    #[test]
    fn a_folder_stands_for_its_channels() {
        let scope = Scope::Folder {
            channel_ids: vec!["general".into(), "voice-chat".into()],
        };
        assert_eq!(waiting_in(&scope, &tallies()), 8 + 2);
    }

    #[test]
    fn an_empty_folder_waits_on_nothing() {
        let scope = Scope::Folder { channel_ids: vec![] };
        assert_eq!(waiting_in(&scope, &tallies()), 0);
    }

    #[test]
    fn a_server_sends_one_mentions_seen_not_one_per_channel() {
        let work = work_for(&Scope::Server, &["general".into(), "voice-chat".into()]);
        assert_eq!(work.clears, vec![Clear::Server]);
        assert_eq!(
            work.emits,
            vec![
                Emit::ReadSet { conversation_id: "general".into(), message_id: None },
                Emit::ReadSet { conversation_id: "voice-chat".into(), message_id: None },
                Emit::MentionsSeen { conversation_id: None, include_threads: false },
            ]
        );
    }

    #[test]
    fn a_conversation_asks_for_its_threads_too() {
        let work = work_for(&Scope::Conversation { id: "general".into() }, &[]);
        assert_eq!(
            work.emits,
            vec![
                Emit::MentionsSeen {
                    conversation_id: Some("general".into()),
                    include_threads: true,
                },
                Emit::ReadSet { conversation_id: "general".into(), message_id: None },
            ]
        );
    }

    #[test]
    fn a_folder_reads_each_channel_in_turn() {
        let work = work_for(
            &Scope::Folder { channel_ids: vec!["a".into(), "b".into()] },
            &[],
        );
        assert_eq!(
            work.clears,
            vec![
                Clear::Conversation { id: "a".into() },
                Clear::Conversation { id: "b".into() },
            ]
        );
        assert_eq!(work.emits.len(), 4);
    }

    #[test]
    fn a_muted_mention_still_enables_the_row() {
        let mut t = Tallies::default();
        t.mentions.insert("muted".into(), 1);
        assert_eq!(waiting_in(&Scope::Server, &t), 1);
    }
}
