pub mod channel;
pub mod duplex;
pub mod game;
pub mod hub;
#[cfg(unix)]
pub mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
pub mod platform;
mod runner;
pub mod slots;
#[cfg(unix)]
pub mod startup;
#[cfg(windows)]
#[path = "startup_windows.rs"]
pub mod startup;

pub use runner::{RunError, run};
