//! `dev/fakeParticipants.ts`: fake voice participants, for looking at the
//! grid at counts we cannot reach. Dev only there and here.
//!
//! The grid's row search changes shape at counts a two-person test server
//! never reaches, so this is how `VoiceView` gets checked at nine and at
//! twenty.

const FAKE_PREFIX: &str = "fake-";

/// **Ordered so the first eighteen owls are eighteen different colours**,
/// which `check-fake-participants` asserts. Do not tidy this alphabetically.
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
    // From here on, each shares a colour with somebody above.
    "Fr\u{f8}ya",
    "Magnus",
    "Sigrid",
    "Marit",
    "Tuva",
    "Leif",
];

/// The most of each the name list can cover, given they do not share names.
/// The split is deliberate rather than even: a call is small, a member list
/// is not.
pub const MAX_PARTICIPANTS: usize = 12;
pub const MAX_MEMBERS: usize = NAMES.len() - MAX_PARTICIPANTS;

/// The id a fake participant is known by, everywhere.
pub fn participant_id(index: usize) -> String {
    format!("{FAKE_PREFIX}{index}")
}

/// Their audio stream, which is what a stream source is keyed by.
pub fn audio_stream_id(id: &str) -> String {
    format!("{id}-audio")
}

pub fn participant_name(index: usize) -> &'static str {
    NAMES[index % NAMES.len()]
}

/// A member in the server but not in the call. Named from the back of the
/// list and given ids in their own range, so the two cannot be confused.
pub fn member_id(index: usize) -> String {
    format!("{FAKE_PREFIX}member-{index}")
}

/// Whether an id belongs to the call and member fakes rather than to the
/// conversation ones, which share the prefix and are cleared separately.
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

/// How a member who is not in voice is doing. Fixed by index rather than
/// random, so the list does not reshuffle on every render, and weighted to
/// look real.
pub fn member_status(index: usize) -> &'static str {
    match index % 5 {
        3 => "afk",
        4 | 1 => "offline",
        _ => "online",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// People in the voice channel with you.
    pub count: usize,
    /// People in the server who are not in voice. A real server is mostly
    /// this.
    pub members: usize,
    pub muted: usize,
    pub share: bool,
    /// The last participant is deafened, which also mutes them.
    pub deafened: bool,
    /// Everyone who is not muted or deafened talks on and off.
    pub speak: bool,
}

/// The options as the Developer panel builds them, with the same caps. Either
/// count alone is a reasonable thing to ask for: a call with nobody else in
/// the server, or a full server with an empty call.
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

#[cfg(test)]
mod tests {
    use super::*;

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

/// `dev/fakeDms.ts`: fake conversations for looking at the messages space
/// without nine real accounts (GRYT-1741). Dev only there and here.
///
/// A fresh server refuses every `dm:open` — contact preferences default to
/// friends — so this is how the list gets rows at all on a dev box.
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
        iso(now_ms - minutes * 60_000)
    }

    /// A plain UTC stamp, which is what the server sends.
    fn iso(ms: i64) -> String {
        let (secs, rem) = (ms.div_euclid(1000), ms.rem_euclid(1000));
        let (days, time) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        let (h, m, s) = (time / 3600, (time % 3600) / 60, time % 60);
        let (y, mo, d) = civil(days);
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{rem:03}Z")
    }

    /// Civil-from-days, Howard Hinnant's algorithm.
    fn civil(days: i64) -> (i64, i64, i64) {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let mo = if mp < 10 { mp + 3 } else { mp - 9 };
        (if mo <= 2 { y + 1 } else { y }, mo, d)
    }

    fn dm(name: &str, minutes: i64, now_ms: i64) -> Conversation {
        Conversation {
            conversation_id: format!("fake-dm-{}", name.to_lowercase()),
            kind: "dm".into(),
            name: None,
            icon_file_id: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 30),
            last_message_at: Some(minutes_ago(now_ms, minutes)),
            members: vec![participant(name)],
            other: Some(participant(name)),
        }
    }

    /// The people on the boards, in the order and the ages the boards draw.
    pub fn conversations(now_ms: i64) -> Vec<Conversation> {
        let group = Conversation {
            conversation_id: "fake-group-saturday-raid".into(),
            kind: "group".into(),
            name: Some("Saturday raid".into()),
            icon_file_id: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 10),
            last_message_at: Some(minutes_ago(now_ms, 47)),
            members: vec![participant("Al"), participant("Justin"), participant("Carlo")],
            other: Some(participant("Al")),
        };
        // Two others and you, which is the layout `GroupFace` does not
        // split evenly: two on top and one across the bottom.
        let pair = Conversation {
            conversation_id: "fake-group-lunch".into(),
            kind: "group".into(),
            name: Some("Lunch".into()),
            icon_file_id: None,
            created_at: minutes_ago(now_ms, 60 * 24 * 3),
            last_message_at: Some(minutes_ago(now_ms, 95)),
            members: vec![participant("Mira"), participant("Ole")],
            other: Some(participant("Mira")),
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

    /// The people the fake conversations are with, as member rows. A DM on
    /// a server means the other side is a member of it, and the info panel
    /// looks them up there; without this they read as somebody who has
    /// never been seen here.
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

    /// What each fake conversation's last line was.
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
