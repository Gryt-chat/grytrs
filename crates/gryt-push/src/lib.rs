//! The push relay in Rust: `packages/push`, slice by slice (PUSH.md).

pub mod caps;
pub mod config;
pub mod js;
pub mod limits;
pub mod log;
pub mod notification;
pub mod store;

/// `Date.now()`.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
