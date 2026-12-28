use std::convert::Infallible;
use std::sync::{MutexGuard, PoisonError};

// A panic while one of these is held leaves it usable: an event that fails mustn't stop every one after it.
#[derive(Default)]
pub(crate) struct Mutex<T>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub fn new(value: T) -> Self {
        Self(std::sync::Mutex::new(value))
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, T>, Infallible> {
        Ok(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn still_opens_after_a_panic_inside() {
        let m = std::sync::Arc::new(super::Mutex::new(1));
        let held = m.clone();
        std::thread::spawn(move || {
            let _held = held.lock();
            panic!("on purpose");
        })
        .join()
        .unwrap_err();
        assert_eq!(*m.lock().unwrap(), 1);
    }
}
