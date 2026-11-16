//! `MarkAsReadItem.tsx`: saying you are done with a server, a folder, a
//! channel or a DM.
//!
//! Four counts sit behind one badge, two of them this client's and two the
//! server's, so every scope clears both sides. Out here rather than in the
//! menu because the arithmetic is the part worth testing, and the menu row
//! is three lines of chrome around it.

use std::collections::HashMap;

/// What a mark-as-read covers. The same three the notification menu offers,
/// plus a direct message. A folder is its channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Server,
    Folder { channel_ids: Vec<String> },
    Conversation { id: String },
}

/// One thread's share of a conversation's unread. `useThreadUnread` keys its
/// map by thread and carries the conversation on the entry, so a per-channel
/// figure is a sum over the threads that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCount {
    pub conversation_id: String,
    pub count: usize,
}

/// The three trackers a badge is drawn from, as this client holds them.
///
/// `useUnreadTracker`, `useMentionTracker` and `useThreadUnread` each total
/// their whole map for the server figure, so there is no separate server
/// count to carry: it is the sum.
#[derive(Debug, Clone, Default)]
pub struct Tallies {
    /// Messages nobody has looked at, by conversation.
    pub unread: HashMap<String, usize>,
    /// Namings, by conversation.
    pub mentions: HashMap<String, usize>,
    /// Replies nobody has looked at, by thread.
    pub threads: HashMap<String, ThreadCount>,
}

impl Tallies {
    /// Thread mentions are not added in. A naming inside a thread counts on
    /// its channel too, by design, so the channel figure already has it.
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

/// How much is waiting in a scope. Zero disables the menu row.
pub fn waiting_in(scope: &Scope, tallies: &Tallies) -> usize {
    match scope {
        Scope::Server => tallies.server(),
        Scope::Folder { channel_ids } => {
            channel_ids.iter().map(|id| tallies.conversation(id)).sum()
        }
        Scope::Conversation { id } => tallies.conversation(id),
    }
}

/// One emit the click sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Emit {
    /// `read:set`. The server refuses one with no conversation, which is why
    /// the server scope sends one per unread conversation rather than one
    /// bare emit.
    ReadSet { conversation_id: String },
    /// `mentions:seen`. No conversation means all of them, and the server has
    /// always read it that way, so the server scope sends one rather than one
    /// per channel.
    MentionsSeen {
        conversation_id: Option<String>,
        /// Threads and all, which opening a channel deliberately does not do
        /// (GRYT-1014). This is somebody saying they are finished with it.
        include_threads: bool,
    },
}

/// What the click clears locally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clear {
    /// Every count on this server, all four trackers.
    Server,
    /// This conversation's four.
    Conversation { id: String },
}

/// Everything one click does, in the order the TypeScript does it: the local
/// clears, then the emits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Work {
    pub clears: Vec<Clear>,
    pub emits: Vec<Emit>,
}

/// `onClick`. `unread_ids` is this client's own unread snapshot, used only by
/// the server scope, where the TypeScript walks it for the `read:set` emits.
pub fn work_for(scope: &Scope, unread_ids: &[String]) -> Work {
    match scope {
        Scope::Server => Work {
            clears: vec![Clear::Server],
            emits: unread_ids
                .iter()
                .map(|id| Emit::ReadSet { conversation_id: id.clone() })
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

/// `readConversation`: the four local clears, then `mentions:seen` with the
/// threads and `read:set`, in that order.
fn conversation_emits(id: &str) -> Vec<Emit> {
    vec![
        Emit::MentionsSeen {
            conversation_id: Some(id.to_string()),
            include_threads: true,
        },
        Emit::ReadSet { conversation_id: id.to_string() },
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
                Emit::ReadSet { conversation_id: "general".into() },
                Emit::ReadSet { conversation_id: "voice-chat".into() },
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
                Emit::ReadSet { conversation_id: "general".into() },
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
        // `visibleServerMentionCount` leaves muted channels out for the rail.
        // `serverMentionCount`, which this uses, does not — deliberately, per
        // GRYT-1465, so a muted naming can still be marked read.
        let mut t = Tallies::default();
        t.mentions.insert("muted".into(), 1);
        assert_eq!(waiting_in(&Scope::Server, &t), 1);
    }
}
