pub trait Keyed {
    fn key(&self) -> u64;
}

// The newest picture stays held after it's sent: a still page draws nothing more, and a new viewer still needs one.
pub struct Shelf<P> {
    current: Option<P>,
    seq: u64,
    taken: u64,
    using: Option<u64>,
}

impl<P> Default for Shelf<P> {
    fn default() -> Self {
        Shelf { current: None, seq: 0, taken: 0, using: None }
    }
}

impl<P: Keyed + Clone> Shelf<P> {
    pub fn put(&mut self, p: P) -> (Option<u64>, bool) {
        let skipped = self.current.is_some() && self.taken != self.seq;
        let new = p.key();
        let old = self.current.replace(p).map(|o| o.key());
        self.seq += 1;
        (old.filter(|k| *k != new && self.using != Some(*k)), skipped)
    }

    pub fn clear(&mut self) -> Option<u64> {
        self.current.take().map(|o| o.key()).filter(|k| self.using != Some(*k))
    }

    pub fn fresh(&self) -> bool {
        self.current.is_some() && self.taken != self.seq
    }

    pub fn take(&mut self) -> Option<P> {
        if !self.fresh() {
            return None;
        }
        self.taken = self.seq;
        self.using = self.current.as_ref().map(Keyed::key);
        self.current.clone()
    }

    pub fn done(&mut self) -> Option<u64> {
        let key = self.using.take()?;
        (self.current.as_ref().map(Keyed::key) != Some(key)).then_some(key)
    }

    pub fn offer_again(&mut self) {
        self.taken = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Keyed for u64 {
        fn key(&self) -> u64 {
            *self
        }
    }

    #[test]
    fn a_picture_nobody_took_goes_back_at_once() {
        let mut s = Shelf::default();
        assert_eq!(s.put(1), (None, false));
        assert_eq!(s.put(2), (Some(1), true));
        assert_eq!(s.take(), Some(2));
        assert_eq!(s.take(), None);
    }

    #[test]
    fn a_picture_being_read_goes_back_when_its_done() {
        let mut s = Shelf::default();
        s.put(1);
        s.take();
        assert_eq!(s.put(2), (None, false));
        assert_eq!(s.done(), Some(1));
        s.take();
        assert_eq!(s.done(), None, "the newest one stays");
        assert_eq!(s.put(3), (Some(2), false));
    }

    #[test]
    fn a_cleared_shelf_gives_its_picture_back_once() {
        let mut s = Shelf::default();
        s.put(1);
        assert_eq!((s.clear(), s.clear(), s.take()), (Some(1), None, None));
        s.put(2);
        s.take();
        assert_eq!(s.clear(), None, "it's still being read");
        assert_eq!(s.done(), Some(2));
    }

    #[test]
    fn a_buffer_drawn_twice_in_a_row_is_not_given_back_while_shown() {
        let mut s = Shelf::default();
        s.put(1);
        s.take();
        assert_eq!(s.put(1), (None, false));
        assert_eq!(s.done(), None);
        assert_eq!(s.put(2), (Some(1), true));
    }

    #[test]
    fn the_next_share_starts_from_the_picture_that_is_up() {
        let mut s = Shelf::default();
        s.put(1);
        s.take();
        s.done();
        s.offer_again();
        assert_eq!(s.take(), Some(1));
    }
}
