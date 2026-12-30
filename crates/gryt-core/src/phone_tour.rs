use crate::lang::{Msg, msg, tr};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// The phone app's tours (mobile onboarding/steps.ts): four stops after the first join, and four for a first owner.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub id: &'static str,
    pub target: &'static str,
    pub title: Msg,
    pub body: Msg,
    pub mood: &'static str,
    pub point: bool,
    pub enter: Option<&'static str>,
}

const fn step(id: &'static str, target: &'static str, title: Msg, body: Msg, mood: &'static str, enter: Option<&'static str>) -> Step {
    Step { id, target, title, body, mood, point: true, enter }
}

pub const STEPS: [Step; 4] = [
    step("menu", "you-tab", msg("Everything about you is here"), msg("Your profile, your settings, and signing in when you want to. The rightmost tab, always."), "open", None),
    step("profile", "profile-card", msg("Pick a name and a face"), msg("A nickname, and a picture if you want one. Neither is permanent, and you can change them whenever."), "wink", Some("tab:you")),
    step("account", "account-row", msg("An account, if you ever want one"), msg("Gryt works without one. An account gives you a way back in if you lose this device, and makes you the same person on every server. Some servers only let in people who have one."), "open", None),
    step("server", "server-switcher", msg("Switch servers, or add another"), msg("Tap here to jump between servers you have joined, or add one — a friend's, or your own."), "open", Some("tab:server")),
];

pub const OWNER_STEPS: [Step; 4] = [
    step("owner-menu", "server-menu", msg("Your server's settings are here"), msg("Tap the server's name for its menu. Server settings is in there."), "open", Some("tab:server")),
    step("owner-invites", "server-settings-invites", msg("Invites let people in"), msg("Make a code to share with friends, and see who has used it."), "open", Some("server-settings")),
    step("owner-emojis", "server-settings-emoji", msg("Your server's own emoji"), msg("Add pictures everyone here can use in messages and reactions."), "open", None),
    step("owner-roles", "server-settings-roles", msg("Roles decide who can do what"), msg("Give your moderators what they need here, and keep the rest for yourself."), "wink", None),
];

pub const HALO: f64 = 6.0;
pub const SETTLE_MS: u64 = 320;
pub const POLL_MS: u64 = 200;
pub const TARGET_WAIT_MS: u64 = 2000;
pub const PROMPT_GRACE_MS: u64 = 1500;
pub const HELLO_MS: u64 = 3600;
pub const BYE_MS: u64 = 2600;
pub const FLY_MS: u64 = 1300;
pub const FORCE_MS: u64 = 500;
pub const SIZE: f64 = 80.0;
const GAP: f64 = 12.0;
const EDGE: f64 = 12.0;
const COLUMN_WIDTH: f64 = 300.0;

fn shown(steps: &[Step]) -> Vec<Value> {
    steps.iter().map(|s| json!({ "id": s.id, "target": s.target, "title": tr(s.title), "body": tr(s.body), "mood": s.mood, "point": s.point, "enter": s.enter })).collect()
}

pub fn script() -> Value {
    json!({
        "type": "tour_script",
        "steps": shown(&STEPS), "hello": tr("Hi! Let me show you around."), "bye": tr("Goodbye! Enjoy Gryt!"),
        "owner_steps": shown(&OWNER_STEPS), "owner_hello": tr(crate::tour::OWNER_ASK), "owner_bye": tr("That's the tour. Have fun with your server!"),
        "not_now": tr(crate::tour::NOT_NOW), "show": tr(crate::tour::SHOW_ME_AROUND), "later": tr(crate::tour::OWNER_LATER), "first_ask": tr("Want me to show you around?"), "first_later": tr("Okay! You'll find the tour under You if you want it later."),
        "halo": HALO, "settle_ms": SETTLE_MS, "poll_ms": POLL_MS, "target_wait_ms": TARGET_WAIT_MS, "prompt_grace_ms": PROMPT_GRACE_MS,
        "hello_ms": HELLO_MS, "bye_ms": BYE_MS, "fly_ms": FLY_MS, "force_ms": FORCE_MS, "size": SIZE,
        "owl": crate::guide_owl::paths(), "viewbox": crate::guide_owl::VIEWBOX,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// Moves the bubble off a fold: across a sideways one it stays in its target's half, across an upright one above if that leaves the target showing.
pub fn clear_fold(top: f64, left: f64, width: f64, height: f64, target: Rect, fold: Option<Rect>, gap: f64) -> (f64, f64) {
    let Some(fold) = fold else { return (top, left) };
    if fold.height > fold.width {
        if left >= fold.x + fold.width || left + width <= fold.x {
            return (top, left);
        }
        let target_left = target.x + target.width / 2.0 < fold.x;
        return (top, if target_left { gap.max(fold.x - width - gap) } else { fold.x + fold.width + gap });
    }
    if top >= fold.y + fold.height || top + height <= fold.y {
        return (top, left);
    }
    let above = fold.y - height - gap;
    (if above + height <= target.y { above } else { fold.y + fold.height + gap }, left)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub mirrored: bool,
    pub stack: Option<&'static str>,
    pub column_left: f64,
    pub column_width: f64,
    pub above: bool,
}

// Mobile homeFor plus where the bubble column goes, worked out from where the owl is going rather than where it is.
pub fn place(target: Option<Rect>, vw: f64, vh: f64, fold: Option<Rect>, column_height: f64) -> Place {
    let upright = fold.filter(|f| f.height > f.width);
    let mid = upright.map_or(vw / 2.0, |f| (f.x + f.width + vw) / 2.0);
    let (x, y, mirrored, stack) = match target {
        None => (mid, vh / 2.0, false, None),
        Some(t) => {
            let cy = t.y + t.height / 2.0;
            if t.x - GAP - SIZE >= EDGE {
                ((EDGE + SIZE / 2.0).max(t.x - GAP - SIZE / 2.0 - 24.0), cy, false, None)
            } else if t.x + t.width + GAP + SIZE <= vw - EDGE {
                (t.x + t.width + GAP + SIZE / 2.0, cy, true, None)
            } else if t.y + t.height + GAP + SIZE + 200.0 < vh {
                (EDGE + SIZE / 2.0 + 8.0, t.y + t.height + GAP + SIZE / 2.0, false, Some("below"))
            } else {
                (EDGE + SIZE / 2.0 + 8.0, t.y - GAP - SIZE / 2.0, false, Some("above"))
            }
        }
    };
    let width = COLUMN_WIDTH.min(vw - EDGE * 2.0);
    let above = stack.map_or(y - SIZE / 2.0 - GAP - column_height >= EDGE + 40.0, |s| s == "above");
    let left = (x - SIZE / 2.0).max(EDGE).min(vw - width - EDGE);
    let left = target.map_or(left, |t| clear_fold(0.0, left, width, 0.0, t, fold, EDGE).1);
    Place { x, y, mirrored, stack, column_left: left, column_width: width, above }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn a_full_width_target_puts_the_owl_under_it_or_over_it_near_the_bottom() {
        let p = place(Some(r(0.0, 100.0, 400.0, 60.0)), 400.0, 800.0, None, 140.0);
        assert_eq!((p.x, p.y, p.stack), (60.0, 212.0, Some("below")));
        assert_eq!(place(Some(r(0.0, 700.0, 400.0, 60.0)), 400.0, 800.0, None, 140.0).stack, Some("above"));
    }

    #[test]
    fn a_narrow_target_gets_the_owl_beside_it() {
        let p = place(Some(r(300.0, 780.0, 60.0, 40.0)), 400.0, 860.0, None, 140.0);
        assert_eq!((p.x, p.y, p.mirrored, p.above), (224.0, 800.0, false, true));
        assert!(place(Some(r(10.0, 100.0, 40.0, 40.0)), 400.0, 860.0, None, 140.0).mirrored);
    }

    #[test]
    fn the_hello_happens_in_the_right_screen_of_a_duo() {
        assert_eq!(place(None, 1200.0, 800.0, Some(r(580.0, 0.0, 40.0, 800.0)), 140.0).x, 910.0);
        assert_eq!(clear_fold(0.0, 500.0, 300.0, 0.0, r(800.0, 0.0, 40.0, 40.0), Some(r(580.0, 0.0, 40.0, 800.0)), 12.0).1, 632.0);
    }
}
