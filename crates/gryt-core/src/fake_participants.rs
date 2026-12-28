const FAKE_PREFIX: &str = "fake-";

pub const NAMES: [&str; 24] = [
    "Astrid",
    "Bj\u{f8}rn",
    "Dagny",
    "Eirik",
    "Guro",
    "H\u{e5}kon",
    "Ingrid",
    "Jostein",
    "Kari",
    "Liv",
    "Nils",
    "Odd",
    "Ragnhild",
    "Torbj\u{f8}rn",
    "Solveig",
    "Vidar",
    "\u{d8}ystein",
    "Sindre",
    "Fr\u{f8}ya",
    "Magnus",
    "Sigrid",
    "Marit",
    "Tuva",
    "Leif",
];

pub const MAX_PARTICIPANTS: usize = 12;
pub const MAX_MEMBERS: usize = NAMES.len() - MAX_PARTICIPANTS;

pub fn participant_id(index: usize) -> String {
    format!("{FAKE_PREFIX}{index}")
}

pub fn audio_stream_id(id: &str) -> String {
    format!("{id}-audio")
}

pub fn participant_name(index: usize) -> &'static str {
    NAMES[index % NAMES.len()]
}

pub fn member_id(index: usize) -> String {
    format!("{FAKE_PREFIX}member-{index}")
}

pub fn is_participant_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix(FAKE_PREFIX) else {
        return false;
    };
    let rest = rest.strip_prefix("member-").unwrap_or(rest);
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

pub fn member_name(index: usize) -> &'static str {
    NAMES[NAMES.len() - 1 - (index % NAMES.len())]
}

pub fn member_status(index: usize) -> &'static str {
    match index % 5 {
        3 => "afk",
        4 | 1 => "offline",
        _ => "online",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    pub count: usize,
    pub members: usize,
    pub muted: usize,
    pub share: bool,
    pub deafened: bool,
    pub speak: bool,
}

pub fn options(count: usize, members: usize, muted: usize, share: bool, deafened: bool, speak: bool) -> Option<Options> {
    if count < 1 && members < 1 {
        return None;
    }
    let capped = count.min(MAX_PARTICIPANTS);
    Some(Options {
        count: capped,
        members: members.min(MAX_MEMBERS),
        muted: muted.min(capped),
        share,
        deafened,
        speak,
    })
}

pub const SHARE_WINDOW: &str = "Counter-Strike 2";

pub fn share_stream_id(id: &str) -> String {
    format!("{id}-screen")
}

pub fn roster_entries(o: &Options, channel: &str) -> Vec<(String, serde_json::Value)> {
    (0..o.count)
        .map(|ix| {
            let id = participant_id(ix);
            let deafened = o.deafened && ix + 1 == o.count;
            let sharing = o.share && ix == 0;
            let client = serde_json::json!({
                "serverUserId": id,
                "nickname": participant_name(ix),
                "isMuted": ix < o.muted || deafened,
                "isDeafened": deafened,
                "streamID": audio_stream_id(&id),
                "hasJoinedChannel": true,
                "voiceChannelId": channel,
                "isConnectedToVoice": true,
                "isAFK": false,
                "screenShareEnabled": sharing,
                "screenShareVideoStreamID": if sharing { share_stream_id(&id) } else { String::new() },
                "screenShares": if sharing { serde_json::json!([{ "videoStreamID": share_stream_id(&id), "audioStreamID": "", "name": SHARE_WINDOW }]) } else { serde_json::json!([]) },
            });
            (id, client)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fakes_sit_in_the_call_with_the_first_sharing_and_the_last_deafened() {
        let o = options(3, 0, 1, true, true, true).unwrap();
        let entries = roster_entries(&o, "voice");
        let clients: Vec<crate::protocol::PublicClient> = entries.iter().map(|(_, c)| serde_json::from_value(c.clone()).unwrap()).collect();
        assert_eq!(clients.iter().map(|c| (c.is_muted, c.is_deafened)).collect::<Vec<_>>(), [(true, false), (false, false), (true, true)]);
        assert!(clients.iter().all(|c| c.has_joined_channel && c.voice_channel_id == "voice"));
        assert_eq!(crate::screen_items::share_count(&clients[0]), 1);
        assert_eq!(crate::screen_items::share_of(&clients[0], 0).name.as_deref(), Some(SHARE_WINDOW));
        assert_eq!(crate::screen_items::share_count(&clients[1]), 0);
    }

    #[test]
    fn a_conversation_person_is_not_a_call_fake() {
        assert!(is_participant_id(&participant_id(0)));
        assert!(is_participant_id(&member_id(3)));
        assert!(!is_participant_id("fake-carlo"));
        assert!(!is_participant_id("fake-"));
        assert!(!is_participant_id("user_123"));
    }

    #[test]
    fn every_conversation_person_is_a_member_row() {
        let people = dms::people();
        for c in dms::conversations(1_700_000_000_000) {
            for p in c.members.iter().chain(c.other.iter()) {
                assert!(
                    people.iter().any(|(id, _, _)| *id == p.server_user_id),
                    "{} has no member row",
                    p.nickname
                );
            }
        }
    }


    #[test]
    fn the_first_eighteen_names_are_distinct() {
        let mut seen: Vec<&str> = Vec::new();
        for name in NAMES.iter().take(18) {
            assert!(!seen.contains(name), "{name} twice");
            seen.push(name);
        }
    }

    #[test]
    fn members_are_named_from_the_back() {
        assert_eq!(participant_name(0), "Astrid");
        assert_eq!(member_name(0), "Leif");
        assert_eq!(member_name(1), "Tuva");
    }

    #[test]
    fn ids_cannot_be_confused() {
        assert_eq!(participant_id(3), "fake-3");
        assert_eq!(member_id(3), "fake-member-3");
        assert_eq!(audio_stream_id("fake-3"), "fake-3-audio");
    }

    #[test]
    fn a_status_is_fixed_by_index_and_weighted_to_look_real() {
        let statuses: Vec<&str> = (0..5).map(member_status).collect();
        assert_eq!(statuses, vec!["online", "offline", "online", "afk", "offline"]);
        assert_eq!(member_status(5), member_status(0));
    }

    #[test]
    fn nothing_asked_for_is_nothing_built() {
        assert_eq!(options(0, 0, 0, false, false, true), None);
        assert!(options(0, 3, 0, false, false, true).is_some());
        assert!(options(3, 0, 0, false, false, true).is_some());
    }

    #[test]
    fn the_caps_hold_and_muted_cannot_exceed_the_call() {
        let o = options(40, 40, 40, false, false, true).expect("options");
        assert_eq!(o.count, MAX_PARTICIPANTS);
        assert_eq!(o.members, MAX_MEMBERS);
        assert_eq!(o.muted, MAX_PARTICIPANTS);
    }
}

pub mod dms {
    use crate::dm::{Conversation, Participant};

    fn id(name: &str) -> String {
        format!("fake-{}", name.to_lowercase())
    }

    fn participant(name: &str) -> Participant {
        Participant {
            server_user_id: id(name),
            nickname: name.to_string(),
            avatar_file_id: None,
            avatar_worn: None,
        }
    }

    fn minutes_ago(now_ms: i64, minutes: i64) -> String {
        crate::js::iso_string(now_ms - minutes * 60_000)
    }

    fn dm(name: &str, minutes: i64, now_ms: i64) -> Conversation {
        Conversation {
            conversation_id: format!("fake-dm-{}", name.to_lowercase()),
            kind: "dm".into(),
            name: None,
            icon_file_id: None,
            theme: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 30),
            last_message_at: Some(minutes_ago(now_ms, minutes)),
            members: vec![participant(name)],
            other: Some(participant(name)),
            request: None,
        }
    }

    pub fn conversations(now_ms: i64) -> Vec<Conversation> {
        let group = Conversation {
            conversation_id: "fake-group-saturday-raid".into(),
            kind: "group".into(),
            name: Some("Saturday raid".into()),
            icon_file_id: None,
            theme: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 10),
            last_message_at: Some(minutes_ago(now_ms, 47)),
            members: vec![participant("Al"), participant("Justin"), participant("Carlo")],
            other: Some(participant("Al")),
            request: None,
        };
        let pair = Conversation {
            conversation_id: "fake-group-lunch".into(),
            kind: "group".into(),
            name: Some("Lunch".into()),
            icon_file_id: None,
            theme: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 3),
            last_message_at: Some(minutes_ago(now_ms, 95)),
            members: vec![participant("Mira"), participant("Ole")],
            other: Some(participant("Mira")),
            request: None,
        };
        vec![
            dm("Al", 3, now_ms),
            dm("Carlo", 2, now_ms),
            group,
            pair,
            dm("Mira", 60 * 24 * 2, now_ms),
            dm("Ole", 60 * 24 * 7, now_ms),
        ]
    }

    pub fn people() -> Vec<(String, &'static str, &'static str)> {
        [
            ("Al", "online"),
            ("Carlo", "in_voice"),
            ("Mira", "afk"),
            ("Ole", "offline"),
            ("Justin", "online"),
        ]
        .into_iter()
        .map(|(name, status)| (id(name), name, status))
        .collect()
    }

    pub fn preview(conversation_id: &str) -> Option<&'static str> {
        Some(match conversation_id {
            "fake-group-lunch" => "Ole: tomorrow instead?",
            "fake-dm-al" => "You: deal, Haz 5 at 20:00 then",
            "fake-dm-carlo" => {
                "Did you see the Flathub reply? I think we just need the metainfo fix"
            }
            "fake-group-saturday-raid" => "Justin: tomorrow at 20? I can bring the second mic",
            "fake-dm-mira" => "Thanks for the invite!",
            "fake-dm-ole" => "the server icon looks great now",
            _ => return None,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_board_order_is_newest_first_once_sorted() {
            let now = crate::protocol::iso_to_ms("2026-11-09T12:00:00.000Z").expect("now");
            let mut rows: Vec<crate::dm::Entry> = conversations(now)
                .into_iter()
                .map(|c| crate::dm::Entry { host: "a.chat".into(), conversation: c })
                .collect();
            rows.sort_by(crate::dm::newest_first);
            let ids: Vec<&str> = rows
                .iter()
                .map(|e| e.conversation.conversation_id.as_str())
                .collect();
            assert_eq!(ids[0], "fake-dm-carlo");
            assert_eq!(ids[1], "fake-dm-al");
            assert_eq!(ids[2], "fake-group-saturday-raid");
        }

        #[test]
        fn every_fake_conversation_has_a_line() {
            let now = crate::protocol::iso_to_ms("2026-11-09T12:00:00.000Z").expect("now");
            for c in conversations(now) {
                assert!(preview(&c.conversation_id).is_some(), "{}", c.conversation_id);
            }
        }

        #[test]
        fn the_stamps_round_trip_through_the_parser() {
            let now = crate::protocol::iso_to_ms("2026-11-09T12:00:00.000Z").expect("now");
            for c in conversations(now) {
                let at = c.last_message_at.expect("a stamp");
                assert!(crate::protocol::iso_to_ms(&at).is_some(), "{at}");
            }
        }
    }
}
