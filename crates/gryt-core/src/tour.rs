use crate::lang::{Msg, msg};
use crate::guide_owl::Mood;

// What a step does to the app as it becomes current: half of what a first-run person needs is behind a modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enter {
    Reset,
    Settings(&'static str),
    CloseAddServer,
    ServerSettings(&'static str, &'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub id: &'static str,
    pub target: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub mood: Mood,
    pub point: bool,
    pub enter: Option<Enter>,
    pub via: &'static [&'static str],
    pub via_if_hidden: bool,
    pub points: &'static [(&'static str, &'static str)],
}

const fn step(id: &'static str, target: &'static str, title: &'static str, body: &'static str) -> Step {
    Step { id, target, title, body, mood: Mood::Open, point: true, enter: None, via: &[], via_if_hidden: false, points: &[] }
}

pub const STEPS: [Step; 6] = [
    Step {
        enter: Some(Enter::Reset),
        via: &["profile"],
        points: &[
            ("menu-settings", "Your settings"),
            ("menu-feedback", "Ideas and feedback go here"),
            ("menu-bug", "Report anything that breaks"),
            ("menu-sign-in", "Sign in whenever you want"),
        ],
        ..step(
            "menu",
            "profile-menu",
            "Everything about you is here",
            "Your profile, your settings, and signing in when you want to. If something breaks or you have an idea, you can tell us from here too.",
        )
    },
    Step {
        mood: Mood::Wink,
        via: &["profile", "menu-settings"],
        enter: Some(Enter::Settings("profile")),
        ..step("profile", "profile-editor", "Pick a name and a face", "A nickname, and a picture if you want one. Neither is permanent, and you can change them whenever.")
    },
    Step {
        via: &["settings-account"],
        enter: Some(Enter::Settings("account")),
        ..step(
            "account",
            "account-signin",
            "An account, if you want one",
            "Gryt works without one. An account gives you a way back in if you lose this device, and makes you the same person on every server. Some servers only let in people who have one.",
        )
    },
    Step {
        via: &["settings-close"],
        enter: Some(Enter::CloseAddServer),
        ..step("server", "add-server", "Your servers live here", "Every server you join shows up in this rail, and the + adds another, a friend's or your own.")
    },
    Step {
        via: &["add-server", "choose-join"],
        via_if_hidden: true,
        ..step(
            "join",
            "join-address",
            "Paste an invite to join",
            "A friend's invite link goes in here, and a plain address works too. Before you join, you'll see the server and whether it needs an account.",
        )
    },
    Step {
        mood: Mood::Happy,
        ..step("community", "official-server", "Or join our official server \u{1f44b}", "Gryt Chat is the server we host. Come say hi, ask anything, or tell us what's broken.")
    },
];

pub const OWNER_STEPS: [Step; 4] = [
    Step {
        enter: Some(Enter::ServerSettings("settings", "profile")),
        ..step("owner-name", "server-name", "This is your server", "Give it a name, an icon and a line about what it's for. It's the first thing people see when they join.")
    },
    Step {
        enter: Some(Enter::ServerSettings("settings", "joining")),
        ..step("owner-join", "server-join", "Decide who gets in", "With an invite, after you let them in, or anyone who has the address. You can change it whenever.")
    },
    Step {
        via: &["server-settings-roles"],
        enter: Some(Enter::ServerSettings("roles", "")),
        ..step("owner-roles", "server-settings-roles", "Roles decide who can do what", "Give your moderators what they need here, and keep the rest for yourself.")
    },
    Step {
        mood: Mood::Wink,
        enter: Some(Enter::ServerSettings("settings", "uploads")),
        ..step("owner-uploads", "server-uploads", "Pictures and videos", "How big uploads may be, and how videos in chat are stored. Higher quality fills your storage faster.")
    },
];

pub fn steps(owner: bool) -> &'static [Step] {
    if owner { &OWNER_STEPS } else { &STEPS }
}

pub const OWNER_HELLO: Msg = msg("Hey, you made it!");
pub const OWNER_ASK: Msg = msg("Want me to show you around your server?");
pub const OWNER_LATER: Msg = msg("Okay! The tour is in server settings if you want it later.");
pub const NOT_NOW: Msg = msg("Not now");
pub const OWNER_BYE: Msg = msg("That's the tour. Have fun with your server!");
// The server remembers this one, so the owner's other devices don't ask again.
pub const OWNER_TIP: &str = "owner_tour";
pub const OWNER_SEEN_KEY: &str = "gryt.hasSeenOwnerTour";
pub const OWNER_TOUR_FOR_KEY: &str = "gryt.ownerTourFor";
pub const SHOW_ME_AROUND: Msg = msg("Show me around");

// Once per client: the flag is set on "Not now", Escape and the end of the tour, whatever server it was for.
pub fn welcomes_owner(created_here: bool, seen: Option<&str>) -> bool {
    created_here && seen != Some("true")
}

pub const HELLO: Msg = msg("Hi! Let me show you around.");
pub const BYE: Msg = msg("Goodbye! Enjoy Gryt!");
pub const HALO: f32 = 8.0;
pub const TARGET_WAIT_MS: i64 = 2500;
pub const FADE_MS: i64 = 260;
pub const BYE_MS: i64 = 2600;
pub const HELLO_MS: i64 = 3600;
pub const FLY_MS: i64 = 1300;
pub const HOP_MS: i64 = 420;
pub const SETTLE_MS: i64 = 650;
pub const FORCE_MS: i64 = 500;
// Reading time for each of a step's points, so reduced motion keeps it.
pub const POINT_MS: i64 = 1200;

pub const SKIP: Msg = msg("Skip");
pub const BACK: Msg = msg("Back");
pub const NEXT: Msg = msg("Next");
pub const DONE: Msg = msg("Done");

pub fn step_label(index: usize, of: usize) -> String {
    format!("{}/{}", index + 1, of)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn centre(&self) -> (f32, f32) {
        (self.left + self.width / 2.0, self.top + self.height / 2.0)
    }
}

pub fn cut(target: Rect) -> Rect {
    Rect { left: target.left - HALO, top: target.top - HALO, width: target.width + HALO * 2.0, height: target.height + HALO * 2.0 }
}

pub const OWL_SIZE: f32 = 96.0;
pub const OWL_K: f32 = OWL_SIZE / 130.0;
pub const OWL_GAP: f32 = 14.0;
pub const OWL_EDGE: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Home {
    pub x: f32,
    pub y: f32,
    pub mirrored: bool,
}

// Left of the target and level with it, as in the video. Right of it only when the left would cover it.
pub fn home_for(target: Option<Rect>, vw: f32, vh: f32) -> Home {
    let Some(t) = target else { return Home { x: vw / 2.0, y: vh / 2.0, mirrored: false } };
    let y = (t.top + t.height / 2.0).max(OWL_SIZE / 2.0 + OWL_EDGE).min(vh - OWL_SIZE / 2.0 - OWL_EDGE);
    let left = (t.left - 140.0 * OWL_K).min(vw / 2.0).max(110.0 * OWL_K);
    if left + OWL_SIZE / 2.0 + OWL_GAP <= t.left {
        return Home { x: left, y, mirrored: false };
    }
    Home { x: (t.left + t.width + OWL_GAP + OWL_SIZE / 2.0).min(vw - OWL_SIZE / 2.0 - OWL_EDGE), y, mirrored: true }
}

// How far away something has to be before the eyes turn all the way to it.
const REACH: f32 = 360.0;

pub fn gaze(dx: f32, dy: f32) -> (f32, f32) {
    let d = dx.hypot(dy);
    if d == 0.0 {
        return (0.0, 0.0);
    }
    let m = (d / REACH).min(1.0);
    (dx / d * m, dy / d * m)
}

// The film's read-aloud pace: 260ms a word.
pub fn talking_ms(title: &str, body: Option<&str>) -> i64 {
    format!("{title} {}", body.unwrap_or("")).split_whitespace().count() as i64 * 260
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owl_sits_left_of_its_target_and_flips_when_that_would_cover_it() {
        let rail = Rect { left: 12.0, top: 300.0, width: 40.0, height: 40.0 };
        let h = home_for(Some(rail), 1280.0, 800.0);
        assert!(h.mirrored && (h.x - (52.0 + OWL_GAP + OWL_SIZE / 2.0)).abs() < 0.01 && h.y == 320.0);
        let field = Rect { left: 600.0, top: 790.0, width: 300.0, height: 36.0 };
        let h = home_for(Some(field), 1280.0, 800.0);
        assert!(!h.mirrored && (h.x - (600.0 - 140.0 * OWL_K)).abs() < 0.01 && h.y == 800.0 - OWL_SIZE / 2.0 - OWL_EDGE);
        assert_eq!(home_for(None, 1280.0, 800.0), Home { x: 640.0, y: 400.0, mirrored: false });
    }

    #[test]
    fn the_owner_tour_has_four_steps_and_the_first_tour_six() {
        assert_eq!((steps(true).len(), steps(false).len()), (4, 6));
        assert_eq!(step_label(1, steps(true).len()), "2/4");
        assert!(OWNER_STEPS.iter().all(|s| !s.target.is_empty()));
    }

    #[test]
    fn only_the_first_server_you_create_gets_the_welcome() {
        assert!(welcomes_owner(true, None));
        assert!(!welcomes_owner(true, Some("true")), "a second server, after the first was answered");
        assert!(!welcomes_owner(false, None), "joined, not created here");
    }

    #[test]
    fn its_eyes_turn_further_the_further_away_it_is() {
        assert_eq!(gaze(0.0, 0.0), (0.0, 0.0));
        assert_eq!(gaze(180.0, 0.0), (0.5, 0.0));
        assert_eq!(gaze(0.0, -900.0), (0.0, -1.0));
    }

    #[test]
    fn a_line_takes_260ms_a_word() {
        assert_eq!(talking_ms("Hi! Let me show you around.", None), 6 * 260);
        assert_eq!(talking_ms("Two words", Some("and three more")), 5 * 260);
    }
}
