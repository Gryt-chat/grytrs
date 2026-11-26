//! The SFU in Rust: the Go SFU's own transports and signalling, slice by slice (SFU.md).

pub mod config;
pub mod http;
pub mod readiness;
pub mod token;

/// Set at build time for a release; "dev" otherwise, as the Go SFU reports.
pub const VERSION: &str = match option_env!("GRYT_SFU_VERSION") {
    Some(v) => v,
    None => "dev",
};
