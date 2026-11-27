//! `guard.ts`: counts each plugin's failures, events and messages together, and turns it off at ten.

/// `FAILURES_BEFORE_DISABLE`.
pub const FAILURES_BEFORE_DISABLE: u32 = 10;

#[derive(Default)]
pub struct Guard {
    failures: Vec<u32>,
    disabled: Vec<bool>,
}

impl Guard {
    pub fn is_disabled(&self, i: usize) -> bool {
        self.disabled.get(i).copied().unwrap_or(false)
    }

    /// `recordFailure`. True when this one turned the plugin off.
    pub fn failed(&mut self, i: usize, id: &str, what: &str, message: &str) -> bool {
        if self.failures.len() <= i {
            self.failures.resize(i + 1, 0);
            self.disabled.resize(i + 1, false);
        }
        self.failures[i] += 1;
        if self.failures[i] < FAILURES_BEFORE_DISABLE {
            eprintln!("plugin {id} threw handling {what}: {message}");
            return false;
        }
        if std::mem::replace(&mut self.disabled[i], true) {
            return false;
        }
        eprintln!("plugin {id} failed {FAILURES_BEFORE_DISABLE} times and will not be called again: {message}");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tenth_failure_turns_it_off_once() {
        let mut g = Guard::default();
        for _ in 1..FAILURES_BEFORE_DISABLE {
            assert!(!g.failed(1, "p", "member:left", "boom"));
        }
        assert!(!g.is_disabled(1) && !g.is_disabled(0));
        assert!(g.failed(1, "p", "message roster", "boom"));
        assert!(g.is_disabled(1));
        assert!(!g.failed(1, "p", "member:left", "boom"));
    }
}
