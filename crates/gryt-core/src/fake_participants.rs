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
