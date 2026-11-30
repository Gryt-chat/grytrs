use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::server_pins::Pins;
use gryt_session::storage::{load_pins, save_pins};

static PINS: LazyLock<Arc<Mutex<Pins>>> = LazyLock::new(|| Arc::new(Mutex::new(load_pins(&crate::seed_store::Store))));

pub fn shared() -> Arc<Mutex<Pins>> {
    PINS.clone()
}

pub fn save(pins: &Pins) {
    save_pins(&crate::seed_store::Store, pins);
}
