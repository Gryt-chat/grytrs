// What's held in memory for the account in use. A phone app switches accounts without starting again, so each switch is a new turn.
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

static NOW: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static MINE: Cell<Option<u64>> = const { Cell::new(None) };
}

pub fn current() -> u64 {
    MINE.get().unwrap_or_else(|| NOW.load(Ordering::SeqCst))
}

// Another account is in use from here on, and starts with nothing.
pub fn next() {
    NOW.fetch_add(1, Ordering::SeqCst);
}

// Runs `f` for the account of that turn, however late it runs.
pub fn during<T>(turn: u64, f: impl FnOnce() -> T) -> T {
    struct Back(Option<u64>);
    impl Drop for Back {
        fn drop(&mut self) {
            MINE.set(self.0);
        }
    }
    let _back = Back(MINE.replace(Some(turn)));
    f()
}

// A thread of its own for the account that asks, so one that finishes after a switch can't tell the next account anything.
pub fn spawn(f: impl FnOnce() + Send + 'static) {
    let turn = current();
    std::thread::spawn(move || during(turn, f));
}

pub struct PerAccount<T>(Mutex<Option<(u64, Arc<T>)>>);

impl<T: Default> PerAccount<T> {
    pub const fn new() -> Self {
        PerAccount(Mutex::new(None))
    }

    pub fn get(&self) -> Arc<T> {
        let turn = current();
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match &*held {
            Some((of, value)) if *of == turn => value.clone(),
            Some((of, _)) if *of > turn => Arc::default(),
            _ => held.insert((turn, Arc::default())).1.clone(),
        }
    }
}
