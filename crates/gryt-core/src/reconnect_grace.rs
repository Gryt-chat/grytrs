pub const RECONNECT_GRACE_MS: i64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Reconnecting,
    Reconnected { was_shown: bool },
    Closed,
}

#[derive(Debug, Clone)]
pub struct ReconnectWatch {
    grace_ms: i64,
    due: Option<i64>,
    shown: bool,
}

impl Default for ReconnectWatch {
    fn default() -> Self {
        Self::new(RECONNECT_GRACE_MS)
    }
}

impl ReconnectWatch {
    pub fn new(grace_ms: i64) -> Self {
        Self { grace_ms, due: None, shown: false }
    }

    pub fn disconnected(&mut self, active: bool, now: i64) -> Option<Shown> {
        if !active {
            self.due = None;
            return Some(Shown::Closed);
        }
        if self.due.is_none() {
            self.due = Some(now + self.grace_ms);
        }
        None
    }

    pub fn connected(&mut self) {
        self.due = None;
    }

    pub fn reconnected(&mut self) -> Shown {
        self.due = None;
        let was_shown = std::mem::take(&mut self.shown);
        Shown::Reconnected { was_shown }
    }

    pub fn tick(&mut self, now: i64, active: bool) -> Option<Shown> {
        if self.due.is_some_and(|due| now >= due) {
            self.due = None;
            if active {
                self.shown = true;
                return Some(Shown::Reconnecting);
            }
        }
        None
    }

    pub fn due(&self) -> Option<i64> {
        self.due
    }
}
