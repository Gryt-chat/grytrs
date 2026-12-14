use serde_json::Value;

pub const ACK_TIMEOUT_MS: f64 = 10_000.0;
pub const GIVE_UP_AFTER_MS: f64 = 5.0 * 60_000.0;
pub const RETRY_AFTER_MS: f64 = 3_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Wait {
    Turn,
    Echo(f64),
    Held(f64),
}

#[derive(Debug, Clone)]
struct Entry<T> {
    nonce: String,
    item: T,
    give_up_at: f64,
    wait: Wait,
    retried: bool,
    blocking: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step<T> {
    Send(String, T),
    Fail(String, T),
}

#[derive(Debug, Clone)]
pub struct SendQueue<T> {
    entries: Vec<Entry<T>>,
    ready: bool,
    flushing: bool,
}

impl<T> Default for SendQueue<T> {
    fn default() -> Self {
        Self { entries: Vec::new(), ready: false, flushing: false }
    }
}

impl<T: Clone> SendQueue<T> {
    pub fn add(&mut self, nonce: &str, item: T, now: f64) {
        if self.entries.iter().all(|e| e.nonce != nonce) {
            self.entries.push(Entry { nonce: nonce.into(), item, give_up_at: now + GIVE_UP_AFTER_MS, wait: Wait::Turn, retried: false, blocking: false });
        }
    }

    pub fn echoed(&mut self, nonce: &str) {
        self.entries.retain(|e| e.nonce != nonce);
    }

    pub fn lost(&mut self) {
        self.ready = false;
        self.flushing = false;
        for e in &mut self.entries {
            e.blocking = false;
            if matches!(e.wait, Wait::Echo(_)) {
                e.wait = Wait::Turn;
            }
        }
    }

    pub fn restored(&mut self) {
        self.flushing |= !self.ready;
        self.ready = true;
    }

    pub fn waiting(&self, nonce: &str) -> bool {
        !self.ready && self.entries.iter().any(|e| e.nonce == nonce && e.wait == Wait::Turn)
    }

    // An older server's chat:error names no nonce, and is then about the last send queued.
    pub fn refused(&mut self, nonce: Option<&str>, error: &Value, now: f64) -> Option<Step<T>> {
        let i = match nonce {
            Some(n) => self.entries.iter().position(|e| e.nonce == n)?,
            None => self.entries.len().checked_sub(1)?,
        };
        if self.entries[i].retried || crate::chat_error::is_non_retryable_error(error) {
            let e = self.entries.remove(i);
            return Some(Step::Fail(e.nonce, e.item));
        }
        let wait = match error.get("retryAfterMs").and_then(Value::as_f64) {
            Some(ms) if ms > 0.0 && error.get("error").and_then(Value::as_str) == Some("rate_limited") => ms,
            _ => RETRY_AFTER_MS,
        };
        let e = &mut self.entries[i];
        e.retried = true;
        e.blocking = false;
        e.wait = Wait::Held(now + wait);
        None
    }

    pub fn due(&mut self, now: f64) -> Vec<Step<T>> {
        let mut out = Vec::new();
        let ready = self.ready;
        let flushing = self.flushing;
        let mut blocked = self.entries.iter().any(|e| e.blocking && matches!(e.wait, Wait::Echo(_)));
        self.entries.retain_mut(|e| {
            if now >= e.give_up_at {
                if e.blocking {
                    blocked = false;
                }
                out.push(Step::Fail(e.nonce.clone(), e.item.clone()));
                return false;
            }
            if matches!(e.wait, Wait::Echo(at) | Wait::Held(at) if now >= at) {
                e.wait = Wait::Turn;
                if e.blocking {
                    e.blocking = false;
                    blocked = false;
                }
            }
            if ready && e.wait == Wait::Turn && !(flushing && blocked) {
                e.wait = Wait::Echo(now + ACK_TIMEOUT_MS);
                out.push(Step::Send(e.nonce.clone(), e.item.clone()));
                if flushing {
                    e.blocking = true;
                    blocked = true;
                }
            }
            true
        });
        if !self.entries.iter().any(|e| e.wait == Wait::Turn || e.blocking) {
            self.flushing = false;
        }
        out
    }

    pub fn next_at(&self) -> Option<f64> {
        self.entries
            .iter()
            .map(|e| match e.wait {
                Wait::Echo(at) | Wait::Held(at) => at.min(e.give_up_at),
                Wait::Turn => e.give_up_at,
            })
            .reduce(f64::min)
    }
}

pub fn take_returned(returned: &mut Vec<(String, String)>, open: Option<&str>) -> Option<String> {
    let open = open?;
    let mut texts = Vec::new();
    returned.retain(|(c, t)| {
        let mine = c == open;
        if mine && !t.is_empty() {
            texts.push(t.clone());
        }
        !mine
    });
    (!texts.is_empty()).then(|| texts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sends(steps: &[Step<&'static str>]) -> Vec<&'static str> {
        steps.iter().filter_map(|s| if let Step::Send(_, t) = s { Some(*t) } else { None }).collect()
    }

    #[test]
    fn waits_offline_then_goes_and_goes_again_without_an_echo() {
        let mut q = SendQueue::default();
        q.add("n1", "hi", 0.0);
        assert!(q.due(0.0).is_empty());
        assert!(q.waiting("n1"));
        q.restored();
        assert_eq!(sends(&q.due(1.0)), vec!["hi"]);
        assert!(!q.waiting("n1"));
        assert!(q.due(5_000.0).is_empty());
        assert_eq!(sends(&q.due(1.0 + ACK_TIMEOUT_MS)), vec!["hi"]);
        q.echoed("n1");
        assert!(q.due(60_000.0).is_empty());
        assert_eq!(q.next_at(), None);
    }

    #[test]
    fn a_lost_socket_sends_again_on_the_next_ready() {
        let mut q = SendQueue::default();
        q.restored();
        q.add("n1", "hi", 0.0);
        assert_eq!(sends(&q.due(0.0)), vec!["hi"]);
        q.lost();
        assert!(q.waiting("n1"));
        assert!(q.due(1.0).is_empty());
        q.restored();
        assert_eq!(sends(&q.due(2.0)), vec!["hi"]);
    }

    #[test]
    fn a_failed_text_waits_for_its_own_channel() {
        let mut r = vec![("a".to_string(), "one".to_string()), ("b".to_string(), "two".to_string()), ("a".to_string(), "three".to_string())];
        assert_eq!(take_returned(&mut r, None), None);
        assert_eq!(take_returned(&mut r, Some("a")), Some("one\nthree".into()));
        assert_eq!(take_returned(&mut r, Some("a")), None);
        assert_eq!(take_returned(&mut r, Some("b")), Some("two".into()));
    }

    #[test]
    fn a_reconnect_sends_one_at_a_time_in_order() {
        let mut q = SendQueue::default();
        q.add("n1", "a", 0.0);
        q.add("n2", "b", 0.0);
        q.add("n3", "c", 0.0);
        q.restored();
        assert_eq!(sends(&q.due(1.0)), vec!["a"]);
        assert!(q.due(2.0).is_empty());
        q.echoed("n1");
        assert_eq!(sends(&q.due(3.0)), vec!["b"]);
        assert_eq!(sends(&q.due(3.0 + ACK_TIMEOUT_MS)), vec!["b"]);
        q.echoed("n2");
        assert_eq!(sends(&q.due(4.0 + ACK_TIMEOUT_MS)), vec!["c"]);
        q.echoed("n3");
        assert!(q.due(60_000.0).is_empty());
        q.add("n4", "d", 61_000.0);
        q.add("n5", "e", 61_000.0);
        assert_eq!(sends(&q.due(61_000.0)), vec!["d", "e"]);
    }

    #[test]
    fn expiry_of_the_head_does_not_block_a_younger_message() {
        let mut q = SendQueue::default();
        q.add("a", "first", 0.0);
        q.add("b", "second", 1000.0);
        q.restored();
        assert_eq!(sends(&q.due(GIVE_UP_AFTER_MS - 1.0)), vec!["first"]);
        let steps = q.due(GIVE_UP_AFTER_MS);
        assert!(matches!(steps.first(), Some(Step::Fail(_, "first"))));
        assert_eq!(sends(&steps), vec!["second"]);
    }

    #[test]
    fn gives_up_after_five_minutes() {
        let mut q = SendQueue::default();
        q.add("n1", "hi", 0.0);
        assert_eq!(q.next_at(), Some(GIVE_UP_AFTER_MS));
        assert_eq!(q.due(GIVE_UP_AFTER_MS), vec![Step::Fail("n1".into(), "hi")]);
        assert_eq!(q.next_at(), None);
    }

    #[test]
    fn a_refusal_retries_once_then_fails() {
        let mut q = SendQueue::default();
        q.restored();
        q.add("n1", "hi", 0.0);
        q.due(0.0);
        assert_eq!(q.refused(Some("n1"), &json!({ "message": "Something" }), 10.0), None);
        assert!(q.due(10.0 + RETRY_AFTER_MS - 1.0).is_empty());
        assert_eq!(sends(&q.due(10.0 + RETRY_AFTER_MS)), vec!["hi"]);
        assert_eq!(q.refused(Some("n1"), &json!({ "message": "Something" }), 4_000.0), Some(Step::Fail("n1".into(), "hi")));
    }

    #[test]
    fn a_rate_limit_waits_as_long_as_the_server_says() {
        let mut q = SendQueue::default();
        q.restored();
        q.add("n1", "hi", 0.0);
        q.due(0.0);
        q.refused(None, &json!({ "error": "rate_limited", "retryAfterMs": 7_000 }), 0.0);
        assert_eq!(q.next_at(), Some(7_000.0));
        assert_eq!(sends(&q.due(7_000.0)), vec!["hi"]);
    }

    #[test]
    fn a_mute_fails_at_once_and_an_unknown_nonce_is_left_alone() {
        let mut q = SendQueue::default();
        q.restored();
        q.add("n1", "a", 0.0);
        q.add("n2", "b", 0.0);
        q.due(0.0);
        assert_eq!(q.refused(Some("other"), &json!({ "error": "muted" }), 0.0), None);
        assert_eq!(q.refused(None, &json!({ "error": "muted" }), 0.0), Some(Step::Fail("n2".into(), "b")));
        assert_eq!(q.refused(Some("n1"), &json!("Message is empty"), 0.0), Some(Step::Fail("n1".into(), "a")));
    }
}
