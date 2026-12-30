use crate::lang::{Msg, msg};

pub const TEXT: Msg = msg("You are marked AFK after this many minutes of silence, and only while you are connected to voice.");
pub const RANGE: (u32, u32) = (1, 30);
pub const DEFAULT_MINUTES: u32 = 5;
pub const CHECK_MS: i64 = 5000;

pub fn title(minutes: u32) -> String {
    crate::trn!(minutes, "AFK timeout: {count} minute", "AFK timeout: {count} minutes")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceAfk {
    last_activity: i64,
    afk: bool,
}

impl VoiceAfk {
    pub fn joined(now: i64) -> Self {
        Self { last_activity: now, afk: false }
    }

    pub fn afk(&self) -> bool {
        self.afk
    }

    pub fn silent_for(&self, now: i64) -> i64 {
        now - self.last_activity
    }

    pub fn activity(&mut self, now: i64) -> Option<bool> {
        self.last_activity = now;
        if self.afk {
            self.afk = false;
            return Some(false);
        }
        None
    }

    pub fn check(&mut self, now: i64, timeout_minutes: u32) -> Option<bool> {
        if !self.afk && now - self.last_activity >= i64::from(timeout_minutes) * 60_000 {
            self.afk = true;
            return Some(true);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn afk_after_the_timeout_and_back_on_any_activity() {
        let mut w = VoiceAfk::joined(0);
        assert_eq!(w.check(4 * 60_000, 5), None);
        assert_eq!(w.check(5 * 60_000, 5), Some(true));
        assert_eq!(w.check(6 * 60_000, 5), None);
        assert!(w.afk());
        assert_eq!(w.activity(6 * 60_000 + 1), Some(false));
        assert_eq!(w.activity(6 * 60_000 + 2), None);
        assert_eq!(w.check(6 * 60_000 + 59_999, 1), None);
        assert_eq!(w.check(7 * 60_000 + 2, 1), Some(true));
        assert_eq!(title(5), "AFK timeout: 5 minutes");
    }
}
