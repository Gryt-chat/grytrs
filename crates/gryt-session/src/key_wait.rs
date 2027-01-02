use std::time::{Duration, Instant};

use gryt_core::mls_driver::Refusal;

use crate::mls_dm::{backed_off, publish_again_after};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyWait {
    pub at: Instant,
    pub scope: String,
    pub me: String,
    wait: Duration,
}

impl KeyWait {
    pub fn after(result: &Result<(), Refusal>, scope: &str, me: &str, last: Option<&KeyWait>) -> Option<KeyWait> {
        let wait = publish_again_after(result.as_ref().err()?)?;
        let last = last.filter(|l| l.scope == scope && l.me == me).map(|l| l.wait);
        let wait = backed_off(wait, last);
        Some(KeyWait { at: Instant::now() + wait, scope: scope.into(), me: me.into(), wait })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn refused(error: &str) -> Result<(), Refusal> {
        Err(Refusal { error: error.into(), message: String::new(), body: json!({ "retryAfterMs": 1_000 }) })
    }

    fn wait(w: Option<KeyWait>) -> Duration {
        w.expect("a wait").wait
    }

    #[test]
    fn only_a_dropped_or_limited_publish_waits() {
        assert_eq!(KeyWait::after(&Ok(()), "s", "me", None), None);
        assert_eq!(KeyWait::after(&refused("other_identity"), "s", "me", None), None);
        assert_eq!(wait(KeyWait::after(&refused("rate_limited"), "s", "me", None)), Duration::from_secs(1));
        assert_eq!(wait(KeyWait::after(&refused("timeout"), "s", "me", None)), Duration::from_secs(30));
    }

    #[test]
    fn each_wait_for_the_same_member_doubles_up_to_five_minutes_and_another_starts_over() {
        let mut last = KeyWait::after(&refused("timeout"), "s", "me", None);
        for _ in 0..5 {
            last = KeyWait::after(&refused("timeout"), "s", "me", last.as_ref());
        }
        assert_eq!(wait(last.clone()), Duration::from_secs(300));
        assert_eq!(wait(KeyWait::after(&refused("timeout"), "other", "me", last.as_ref())), Duration::from_secs(30));
        assert_eq!(wait(KeyWait::after(&refused("timeout"), "s", "someone", last.as_ref())), Duration::from_secs(30));
    }
}
