use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::hub::Hub;
use crate::platform;
use crate::slots::{Platform, Slots};

pub enum RunError {
    AlreadyRunning,
    Io(std::io::Error),
}

pub fn run(private: &Path, platform: Box<dyn Platform>, every: Duration, stop: Arc<AtomicBool>) -> Result<(), RunError> {
    let listener = platform::listen_private(private).map_err(|e| match e {
        platform::PrivateError::AlreadyRunning => RunError::AlreadyRunning,
        platform::PrivateError::Io(e) => RunError::Io(e),
    })?;
    let hub = Arc::new(Hub::new({
        let stop = stop.clone();
        move || stop.store(true, Ordering::Relaxed)
    }));
    let slots = Slots::new(platform, hub.clone(), stop.clone());
    let ticker = std::thread::spawn({
        let slots = slots.clone();
        move || slots.run(every)
    });
    let acceptor = std::thread::spawn({
        let (listener, hub, stop) = (listener.clone(), hub.clone(), stop.clone());
        move || {
            while let Ok(Some(stream)) = listener.accept() {
                let (hub, stop) = (hub.clone(), stop.clone());
                std::thread::spawn(move || hub.serve_app(stream, &stop));
            }
        }
    });
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = ticker.join();
    slots.release();
    listener.release();
    let _ = acceptor.join();
    Ok(())
}
