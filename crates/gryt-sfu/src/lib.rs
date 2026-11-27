//! The SFU in Rust: the Go SFU's own transports and signalling, slice by slice (SFU.md).

pub mod cert;
pub mod config;
pub mod conn;
pub mod http;
pub mod hub;
pub mod metrics;
pub mod readiness;
pub mod rooms;
pub mod seal;
pub mod signal;
pub mod token;
pub mod udp;
pub mod video;
pub mod virtual_voice;
pub mod wt;

/// Set at build time for a release; "dev" otherwise, as the Go SFU reports.
pub const VERSION: &str = match option_env!("GRYT_SFU_VERSION") {
    Some(v) => v,
    None => "dev",
};
