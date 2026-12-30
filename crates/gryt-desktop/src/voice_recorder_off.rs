use super::Permission;

pub const AVAILABLE: bool = false;

pub struct Engine;

impl Engine {
    pub fn start(_: &std::path::Path, _: &str) -> Result<Engine, String> {
        Err(gryt_core::lang::tr("not on this system yet").into())
    }

    pub fn db(&self) -> f64 {
        f64::NEG_INFINITY
    }

    pub fn recording(&self) -> bool {
        false
    }

    pub fn stop(self) {}
}

pub fn ask() {}

pub fn permission() -> Permission {
    Permission::Denied
}

pub fn written() -> bool {
    true
}
