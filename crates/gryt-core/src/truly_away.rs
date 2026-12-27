pub const IDLE_MS: i64 = 30 * 60_000;
pub const BACK_MS: i64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Deafen,
    Undeafen,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TrulyAway {
    locked: bool,
    asleep: bool,
    idle: bool,
    ours: bool,
    held: bool,
}

impl TrulyAway {
    pub fn away(&self) -> bool {
        self.locked || self.asleep || self.idle
    }

    pub fn ours(&self) -> bool {
        self.ours
    }

    pub fn lock(&mut self, locked: bool) {
        self.locked = locked;
    }

    // A wake can be a timer or the network with nobody there, so only input ends it.
    pub fn suspended(&mut self) {
        self.asleep = true;
    }

    pub fn input(&mut self) {
        self.asleep = false;
        self.idle = false;
    }

    // Voice counts toward going idle but never toward coming back: a muted mic still hears the room.
    pub fn idle(&mut self, input_ms: i64, silent_ms: i64, watching: bool) {
        if input_ms < BACK_MS {
            self.input();
        } else if input_ms.min(silent_ms) >= IDLE_MS && !watching {
            self.idle = true;
        }
    }

    pub fn settle(&mut self, in_call: bool, deafened: bool) -> Option<Act> {
        if self.ours && in_call && !deafened {
            self.ours = false;
            self.held = true;
            return None;
        }
        if !self.away() {
            self.held = false;
            return std::mem::take(&mut self.ours).then_some(Act::Undeafen);
        }
        if in_call && !deafened && !self.ours && !self.held {
            self.ours = true;
            return Some(Act::Deafen);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locking_deafens_and_unlocking_undoes_it() {
        let mut t = TrulyAway::default();
        assert_eq!(t.settle(true, false), None);
        t.lock(true);
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
        assert_eq!(t.settle(true, true), None);
        t.lock(false);
        assert_eq!(t.settle(true, true), Some(Act::Undeafen));
        assert_eq!(t.settle(true, false), None);
    }

    #[test]
    fn a_wake_without_input_stays_away() {
        let mut t = TrulyAway::default();
        t.suspended();
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
        t.idle(3 * 60 * 60_000, 3 * 60 * 60_000, false);
        assert_eq!(t.settle(true, true), None);
        assert!(t.away());
        t.idle(500, 3 * 60 * 60_000, false);
        assert_eq!(t.settle(true, true), Some(Act::Undeafen));
    }

    #[test]
    fn idle_needs_both_quiet_input_and_a_silent_mic() {
        let mut t = TrulyAway::default();
        t.idle(IDLE_MS, IDLE_MS - 1, false);
        assert!(!t.away());
        t.idle(IDLE_MS, IDLE_MS, true);
        assert!(!t.away(), "watching a share is not away");
        t.idle(IDLE_MS, IDLE_MS, false);
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
        t.idle(IDLE_MS + 5_000, 0, false);
        assert!(t.away(), "a sound on the mic brought them back");
        t.input();
        assert_eq!(t.settle(true, true), Some(Act::Undeafen));
    }

    #[test]
    fn an_own_deafen_is_left_alone() {
        let mut t = TrulyAway::default();
        t.lock(true);
        assert_eq!(t.settle(true, true), None);
        t.lock(false);
        assert_eq!(t.settle(true, true), None);
    }

    #[test]
    fn undeafening_by_hand_while_away_holds_until_back() {
        let mut t = TrulyAway::default();
        t.lock(true);
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
        assert_eq!(t.settle(true, false), None);
        assert_eq!(t.settle(true, false), None, "deafened them again");
        t.lock(false);
        assert_eq!(t.settle(true, false), None);
        t.lock(true);
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
    }

    #[test]
    fn away_outside_a_call_deafens_on_joining_and_undoes_it_after_leaving() {
        let mut t = TrulyAway::default();
        t.suspended();
        assert_eq!(t.settle(false, false), None);
        assert_eq!(t.settle(true, false), Some(Act::Deafen));
        assert_eq!(t.settle(false, false), None, "leaving the call is not undeafening by hand");
        t.input();
        assert_eq!(t.settle(false, false), Some(Act::Undeafen));
    }
}
