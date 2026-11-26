//! Gryt's server in Rust. See SERVER.md for the plan and what has to match the TS one.

pub mod auth;
pub mod card;
mod chat;
pub mod config;
mod cors;
pub mod db;
mod dm;
mod edits;
mod files;
mod forum;
mod friends;
mod details;
mod events;
mod http;
mod js;
pub mod permissions;
mod polls;
mod presence;
pub mod profanity;
mod join;
mod keys;
mod members;
mod moderation;
pub mod mentions;
mod reports;
mod search;
mod send;
mod session;
pub mod spam;
mod threads;
pub mod socket;
mod time;
mod typing;
mod unread;

pub use config::Config;
pub use http::serve;
