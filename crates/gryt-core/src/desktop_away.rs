pub const UNFOCUSED_MS: i64 = 5 * 60_000;
pub const IDLE_MS: i64 = 5 * 60_000;
pub const TICK_MS: i64 = 15_000;

pub const PUSH_PRESENCE: &str = "push:presence";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    pub focused: bool,
    pub blurred_at: Option<i64>,
    pub last_input: i64,
}

pub fn is_away(a: &Activity, now: i64) -> bool {
    if now - a.last_input >= IDLE_MS {
        return true;
    }
    !a.focused && a.blurred_at.is_some_and(|at| now - at >= UNFOCUSED_MS)
}

#[derive(Debug, Clone)]
pub struct AwayWatch {
    activity: Activity,
    away: bool,
    system_idle: Option<i64>,
}

impl AwayWatch {
    pub fn new(now: i64, focused: bool) -> Self {
        let activity = Activity { focused, blurred_at: if focused { None } else { Some(now) }, last_input: now };
        Self { away: is_away(&activity, now), activity, system_idle: None }
    }

    // Where the computer's idle time can be read, using another app counts as here.
    pub fn with_system_idle(now: i64, focused: bool) -> Self {
        Self { away: false, system_idle: Some(0), ..Self::new(now, focused) }
    }

    pub fn system_idle(&mut self, ms: i64) {
        self.system_idle = Some(ms);
    }

    pub fn idle_unavailable(&mut self) {
        self.system_idle = None;
    }

    pub fn away(&self) -> bool {
        self.away
    }

    fn check(&mut self, now: i64) -> Option<bool> {
        let next = match self.system_idle {
            Some(ms) => ms >= IDLE_MS,
            None => is_away(&self.activity, now),
        };
        (next != self.away).then(|| {
            self.away = next;
            next
        })
    }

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

#[test]
fn a_missing_idle_sample_uses_local_activity_instead_of_a_stale_value() {
    let mut watch = AwayWatch::new(0, true);
    watch.system_idle(10);
    assert_eq!(watch.tick(IDLE_MS + 5), None);
    watch.idle_unavailable();
    assert_eq!(watch.tick(IDLE_MS + 5), Some(true));
    watch.system_idle(0);
    assert_eq!(watch.tick(IDLE_MS + 6), Some(false));
}
