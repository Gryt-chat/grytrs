//! `OnboardingTour`'s steps, its clock and where its card goes. The drawing
//! and the cursor are the desktop crate's.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right,
    Top,
}

#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub id: &'static str,
    /// The `data-tour` name of the control it points at.
    pub target: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub side: Side,
    /// Controls the cursor presses on the way, in order.
    pub via: &'static [&'static str],
}

pub const STEPS: [Step; 6] = [
    Step {
        id: "menu",
        target: "profile",
        title: "Everything about you is here",
        body: "Your profile, your settings, and signing in when you want to. Bottom left, always.",
        side: Side::Right,
        via: &[],
    },
    Step {
        id: "profile",
        target: "profile-editor",
        title: "Pick a name and a face",
        body: "A nickname, and a picture if you want one. Neither is permanent, and you can change them whenever.",
        side: Side::Right,
        via: &["profile", "menu-settings"],
    },
    Step {
        id: "account",
        target: "account-signin",
        title: "An account, if you ever want one",
        body: "You do not need one. It carries your servers and settings between machines, and that is the only thing it is for.",
        side: Side::Right,
        via: &["settings-account"],
    },
    Step {
        id: "server",
        target: "add-server",
        title: "Gryt is empty until you join a server",
        body: "This is where you add one, whether it is a friend's or your own.",
        side: Side::Right,
        via: &["settings-close"],
    },
    Step {
        id: "join",
        target: "join-address",
        title: "Paste an invite to join",
        body: "A friend's invite link goes straight in here, and a plain address works too. No account needed, and you can leave again whenever you like.",
        side: Side::Top,
        via: &["add-server", "choose-join"],
    },
    Step {
        id: "community",
        target: "official-server",
        title: "Or join our official server \u{1f44b}",
        body: "Gryt Chat is the server we host. Come say hi, ask anything, or tell us what's broken.",
        side: Side::Top,
        via: &[],
    },
];

pub const HALO: f32 = 8.0;
pub const OFFSET: f32 = 16.0;
pub const CARD_WIDTH: f32 = 320.0;
pub const TARGET_WAIT_MS: i64 = 2500;
pub const FADE_MS: i64 = 260;
pub const TRAVEL_MS: i64 = 675;
pub const SETTLE_MS: i64 = 650;
/// `--gryt-dur-spring`, which the card and the spotlight fade on.
pub const SPRING_MS: i64 = 500;
/// After the focus comes in, before the cursor withdraws.
pub const WITHDRAW_MS: i64 = 200;

pub const SKIP: &str = "Skip";
pub const NEXT: &str = "Next";
pub const DONE: &str = "Done";

pub fn step_label(index: usize) -> String {
    format!("Step {} of {}", index + 1, STEPS.len())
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

/// The spotlight: the target with `HALO` all round.
pub fn cut(target: Rect) -> Rect {
    Rect { left: target.left - HALO, top: target.top - HALO, width: target.width + HALO * 2.0, height: target.height + HALO * 2.0 }
}

/// Where the card's top-left corner goes. Right of the target flips to the
/// left when it won't fit; above is clamped into the window.
pub fn card_at(cut: Rect, side: Side, window_w: f32, window_h: f32) -> (f32, f32) {
    match side {
        Side::Right => {
            let right = cut.left + cut.width + OFFSET;
            let top = (cut.top + cut.height / 2.0 - 90.0).max(16.0).min(window_h - 220.0);
            let left = if right + CARD_WIDTH + 16.0 <= window_w { right } else { (cut.left - CARD_WIDTH - OFFSET).max(16.0) };
            (left, top)
        }
        Side::Top => {
            let top = (cut.top - 200.0).max(16.0);
            let left = (cut.left + cut.width / 2.0 - CARD_WIDTH / 2.0).max(16.0).min(window_w - CARD_WIDTH - 16.0);
            (left, top)
        }
    }
}

/// When a step starts looking for its target. The route's presses aren't
/// walked here, so it's the fade and the settle.
pub const LOOK_AT_MS: i64 = FADE_MS + SETTLE_MS;

/// What a step shows `elapsed` ms after it began, given when its target turned
/// up. `focus` is the card and spotlight's opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub focus: f32,
    pub cursor_shown: bool,
    /// How far the cursor is along its trip to the target, 0 to 1.
    pub travel: f32,
    /// The target never came: move on.
    pub give_up: bool,
}

pub fn frame(elapsed: i64, found_at: Option<i64>) -> Frame {
    match found_at {
        None => Frame {
            focus: 0.0,
            cursor_shown: elapsed >= FADE_MS,
            travel: 0.0,
            give_up: elapsed >= LOOK_AT_MS + TARGET_WAIT_MS,
        },
        Some(found) => {
            let since = elapsed - found;
            let focus_since = since - TRAVEL_MS;
            Frame {
                focus: (focus_since as f32 / SPRING_MS as f32).clamp(0.0, 1.0),
                cursor_shown: focus_since < WITHDRAW_MS,
                travel: (since as f32 / TRAVEL_MS as f32).clamp(0.0, 1.0),
                give_up: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_waits_then_gives_up() {
        assert!(!frame(100, None).cursor_shown);
        assert!(frame(300, None).cursor_shown);
        assert!(!frame(LOOK_AT_MS + TARGET_WAIT_MS - 1, None).give_up);
        assert!(frame(LOOK_AT_MS + TARGET_WAIT_MS, None).give_up);
    }

    #[test]
    fn found_travels_then_focuses_then_withdraws() {
        let f = frame(1000 + TRAVEL_MS / 2, Some(1000));
        assert!((f.travel - 0.5).abs() < 0.01 && f.focus == 0.0 && f.cursor_shown);
        let f = frame(1000 + TRAVEL_MS + SPRING_MS, Some(1000));
        assert_eq!((f.travel, f.focus, f.cursor_shown), (1.0, 1.0, false));
    }

    #[test]
    fn the_card_flips_when_the_right_is_full() {
        let c = cut(Rect { left: 20.0, top: 700.0, width: 40.0, height: 40.0 });
        assert_eq!(card_at(c, Side::Right, 1280.0, 800.0), (84.0, 580.0));
        let c = cut(Rect { left: 1100.0, top: 100.0, width: 40.0, height: 40.0 });
        assert_eq!(card_at(c, Side::Right, 1280.0, 800.0).0, 1092.0 - CARD_WIDTH - OFFSET);
        assert_eq!(card_at(c, Side::Top, 1280.0, 800.0), (1280.0 - CARD_WIDTH - 16.0, 16.0));
    }
}
