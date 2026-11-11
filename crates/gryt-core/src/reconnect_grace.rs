//! `utils/reconnectGrace.ts`: a drop that's back within the grace never shows, so
//! no grey server, no banner and no toast for socket.io's own quick retry (GRYT-1301).

/// socket.io's first retry is 0.5 to 1.5 seconds out, then a handshake.
pub const RECONNECT_GRACE_MS: i64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// Still gone after the grace, with a retry still coming.
    Reconnecting,
    /// Back. `was_shown` says whether `Reconnecting` went out for this drop.
    Reconnected { was_shown: bool },
    /// Closed for good, by the server or by this app, so nothing retries.
    Closed,
}

/// `watchReconnects`, with the timer as a deadline the caller ticks.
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

    /// `active` is socket.io's: false when the close was on purpose and no retry is coming.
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

    /// Back, by socket.io's own retry or by a fresh open.
    pub fn connected(&mut self) {
        self.due = None;
    }

    /// Runs for every `reconnect`, a replayed one included.
    pub fn reconnected(&mut self) -> Shown {
        self.due = None;
        let was_shown = std::mem::take(&mut self.shown);
        Shown::Reconnected { was_shown }
    }

    /// The grace running out. A socket put down meanwhile, by leaving or a refusal, shows nothing.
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

    /// When `tick` next has anything to do.
    pub fn due(&self) -> Option<i64> {
        self.due
    }
}
