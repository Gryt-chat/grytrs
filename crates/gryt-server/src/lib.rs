//! Gryt's server in Rust. See SERVER.md for the plan and what has to match the TS one.

pub mod config;
mod cors;
mod http;
pub mod socket;
mod time;

pub use config::Config;
pub use http::serve;
