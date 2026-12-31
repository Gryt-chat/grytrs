#![doc = include_str!("../README.md")]

pub mod client;
pub mod commands;
pub mod identity;
pub mod permissions;
pub mod types;

pub use client::{CommandContext, Event, GrytBot, GrytBotOptions, History, Page, SearchOptions, SearchResults, SendOptions, ThreadPage};
pub use commands::{build_help_text, parse_command, split_args, CommandOptions, ParsedCommand};
pub use identity::{create_identity, load_identity, BotIdentity, PrivateJwk};
pub use permissions::PERMISSIONS_BEFORE_CATALOGUE;
pub use types::{Attachment, Channel, Member, Message, SearchHit, ServerInfo, ThreadSummary};

/// A permission id such as `send_messages`. The server owns the list.
pub type Permission = String;

/// Why something failed: a missing permission, a refusal from the server, a timeout, or no connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    /// The server's error code, or None when the error came from the bot itself.
    pub code: Option<String>,
}

impl Error {
    /// An error with this message and no code.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: None }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
