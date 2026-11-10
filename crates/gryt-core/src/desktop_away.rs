//! `utils/desktopAway.ts`: whether you're at this desktop, which Gryt sends each
//! server as `push:presence { background }` so a message you're reading doesn't
//! also buzz your phone. The caller feeds in focus, input and a tick.

/// Out of focus or hidden this long counts as away.
pub const UNFOCUSED_MS: i64 = 60_000;
/// No mouse or keyboard this long counts as away, even in front.
pub const IDLE_MS: i64 = 5 * 60_000;
/// How often `tick` wants calling.
pub const TICK_MS: i64 = 15_000;

/// The event the flag goes out on.
pub const PUSH_PRESENCE: &str = "push:presence";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    pub focused: bool,
    /// When focus was lost, `None` while focused.
    pub blurred_at: Option<i64>,
    pub last_input: i64,
}

pub fn is_away(a: &Activity, now: i64) -> bool {
    if now - a.last_input >= IDLE_MS {
        return true;
    }
    !a.focused && a.blurred_at.is_some_and(|at| now - at >= UNFOCUSED_MS)
}

/// `watchAway`. Each call returns the new state when it flipped.
#[derive(Debug, Clone)]
pub struct AwayWatch {
    activity: Activity,
    away: bool,
}

impl AwayWatch {
    pub fn new(now: i64, focused: bool) -> Self {
        let activity = Activity { focused, blurred_at: if focused { None } else { Some(now) }, last_input: now };
        Self { away: is_away(&activity, now), activity }
    }

    pub fn away(&self) -> bool {
        self.away
    }

    fn check(&mut self, now: i64) -> Option<bool> {
        let next = is_away(&self.activity, now);
        (next != self.away).then(|| {
            self.away = next;
            next
        })
    }

    /// Coming back to the window counts as input on its own.
    pub fn focus_changed(&mut self, focused: bool, now: i64) -> Option<bool> {
        if focused == self.activity.focused {
            return None;
        }
        self.activity.focused = focused;
        self.activity.blurred_at = if focused { None } else { Some(now) };
        if focused {
            self.activity.last_input = now;
        }
        self.check(now)
    }

    pub fn input(&mut self, now: i64) -> Option<bool> {
        self.activity.last_input = now;
        if self.away {
            self.check(now)
        } else {
            None
        }
    }

    pub fn tick(&mut self, now: i64) -> Option<bool> {
        self.check(now)
    }
}
