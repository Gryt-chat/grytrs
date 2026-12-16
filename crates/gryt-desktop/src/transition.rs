use std::cell::RefCell;
use std::collections::HashMap;

// `cubic-bezier(0.4, 0, 0.2, 1)` over 0.36s: the composer, its previews and the thread panel.
pub const STANDARD: (f32, f32, f32, f32) = (0.4, 0.0, 0.2, 1.0);
pub const EASE_OUT: (f32, f32, f32, f32) = (0.0, 0.0, 0.58, 1.0);
// Not a bezier: marks Gryt's `ease-spring`, which overshoots, so `progress` uses the sampled curve.
pub const SPRING: (f32, f32, f32, f32) = (-1.0, -1.0, -1.0, -1.0);

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    from: f32,
    to: f32,
    start: i64,
    ms: f32,
    adjusted_start: f32,
    factor: f32,
    ease: (f32, f32, f32, f32),
}

impl Transition {
    pub fn at(value: f32) -> Self {
        Transition { from: value, to: value, start: 0, ms: 0.0, adjusted_start: value, factor: 1.0, ease: STANDARD }
    }

    fn progress(&self, now: i64) -> f32 {
        let ease = self.ease;
        if self.ms <= 0.0 {
            return 1.0;
        }
        match (now - self.start) as f32 / self.ms {
            p if p <= 0.0 => 0.0,
            p if p >= 1.0 => 1.0,
            p if ease == SPRING => crate::theme::ease_spring(p),
            p => crate::theme::cubic_bezier(ease.0, ease.1, ease.2, ease.3, p),
        }
    }

    fn value_at(&self, now: i64) -> f32 {
        self.from + (self.to - self.from) * self.progress(now)
    }

    fn running(&self, now: i64) -> bool {
        self.ms > 0.0 && ((now - self.start) as f32) < self.ms
    }

    pub fn now(&self) -> f32 {
        self.value_at(crate::now_ms())
    }

    pub fn moving(&self) -> bool {
        self.running(crate::now_ms())
    }

    // css-transitions 3.4.4: a running transition sent back to where it began takes only as long as it has come.
    pub fn value(&mut self, target: f32, now: i64, ms: f32, ease: (f32, f32, f32, f32)) -> f32 {
        if target != self.to {
            let current = self.value_at(now);
            let running = self.running(now);
            let (adjusted_start, factor) = if running && target == self.adjusted_start {
                let factor = (self.progress(now) * self.factor + (1.0 - self.factor)).abs().clamp(0.0, 1.0);
                (self.to, factor)
            } else {
                (current, 1.0)
            };
            *self = Transition { from: current, to: target, start: now, ms: ms * factor, adjusted_start, factor, ease };
        }
        self.value_at(now)
    }

    // Reduced motion jumps, as Gryt's `transition: none`.
    pub fn follow(&mut self, target: f32, ms: f32, ease: (f32, f32, f32, f32)) -> f32 {
        let now = crate::now_ms();
        let v = self.value(target, now, if gryt_core::spring::reduced() { 0.0 } else { ms }, ease);
        if self.running(now) {
            crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
        }
        v
    }
}

thread_local! {
    static ALL: RefCell<HashMap<String, Transition>> = RefCell::new(HashMap::new());
}

// Keyed and never pruned, since GPUI draws nothing while idle.
pub fn css(key: &str, target: f32, ms: f32, ease: (f32, f32, f32, f32)) -> f32 {
    ALL.with(|all| all.borrow_mut().entry(key.to_string()).or_insert_with(|| Transition::at(target)).follow(target, ms, ease))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINEAR: (f32, f32, f32, f32) = (0.0, 0.0, 1.0, 1.0);

    #[test]
    fn a_change_runs_its_full_duration_from_where_it_is() {
        let mut t = Transition::at(0.0);
        assert_eq!(t.value(100.0, 0, 300.0, LINEAR), 0.0);
        assert!((t.value(100.0, 150, 300.0, LINEAR) - 50.0).abs() < 0.5);
        assert!((t.value(200.0, 150, 300.0, LINEAR) - 50.0).abs() < 0.5);
        assert!((t.value(200.0, 300, 300.0, LINEAR) - 125.0).abs() < 0.5);
        assert_eq!(t.value(200.0, 450, 300.0, LINEAR), 200.0);
    }

    #[test]
    fn sent_back_halfway_it_takes_half_as_long() {
        let mut t = Transition::at(0.0);
        t.value(1.0, 0, 180.0, LINEAR);
        assert!((t.value(0.0, 90, 180.0, LINEAR) - 0.5).abs() < 0.01);
        assert!((t.value(0.0, 135, 180.0, LINEAR) - 0.25).abs() < 0.01);
        assert_eq!(t.value(0.0, 180, 180.0, LINEAR), 0.0);
    }

    #[test]
    fn a_finished_transition_reversed_takes_the_full_time() {
        let mut t = Transition::at(0.0);
        t.value(1.0, 0, 180.0, LINEAR);
        assert_eq!(t.value(1.0, 500, 180.0, LINEAR), 1.0);
        assert!((t.value(0.0, 590, 180.0, LINEAR) - 1.0).abs() < 0.01);
        assert!((t.value(0.0, 680, 180.0, LINEAR) - 0.5).abs() < 0.01);
    }
}
