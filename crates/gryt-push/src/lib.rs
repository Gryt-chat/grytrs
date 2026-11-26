//! The push relay in Rust: `packages/push`, slice by slice (PUSH.md).

pub mod apns;
pub mod apns_h2;
pub mod app;
pub mod caps;
pub mod config;
pub mod fcm;
pub mod fetch;
pub mod js;
pub mod json;
pub mod limits;
pub mod log;
pub mod metrics;
pub mod notification;
pub mod pem;
pub mod server;
pub mod store;

/// `Date.now()`.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
