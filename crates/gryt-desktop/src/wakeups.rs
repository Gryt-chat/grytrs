use std::sync::atomic::{AtomicU8, Ordering};

#[allow(dead_code)]
pub mod topic {
    pub const RAIL: u8 = 1;
    pub const CHANNELS: u8 = 2;
    pub const MEMBERS: u8 = 4;
    pub const CHAT: u8 = 8;
    pub const VOICE: u8 = 16;
    pub const ALL: u8 = u8::MAX;
}

#[derive(Default)]
pub struct Woken(AtomicU8);

impl Woken {
    pub const fn new() -> Self {
        Woken(AtomicU8::new(0))
    }

    pub fn raise(&self, topics: u8) {
        self.0.fetch_or(topics, Ordering::Relaxed);
    }

    pub fn take(&self) -> u8 {
        self.0.swap(0, Ordering::Relaxed)
    }
}

static WOKEN: Woken = Woken::new();

pub fn wake() {
    WOKEN.raise(topic::ALL);
}

#[allow(dead_code)]
pub fn wake_topics(topics: u8) {
    WOKEN.raise(topics);
}

pub fn take() -> u8 {
    WOKEN.take()
}

#[cfg(test)]
mod tests {
    use super::{topic, Woken};

    #[test]
    fn topics_add_up_and_a_take_clears_them() {
        let woken = Woken::new();
        woken.raise(topic::RAIL);
        woken.raise(topic::VOICE);
        assert_eq!(woken.take(), topic::RAIL | topic::VOICE);
        assert_eq!(woken.take(), 0);
    }

    #[test]
    fn waking_everything_covers_each_topic() {
        let woken = Woken::new();
        woken.raise(topic::ALL);
        let taken = woken.take();
        for t in [topic::RAIL, topic::CHANNELS, topic::MEMBERS, topic::CHAT, topic::VOICE] {
            assert_eq!(taken & t, t);
        }
    }
}
