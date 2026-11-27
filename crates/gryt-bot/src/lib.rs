//! Write bots for Gryt in Rust, as `@gryt/bot` does in TypeScript. The identity file is the
//! same bytes, so a bot can move between the two SDKs and stay the same member.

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

/// A permission id. The server owns the list.
pub type Permission = String;

/// Something refused, by the server or by this SDK on its behalf. `code` is the
/// machine-readable half when the server sent one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    pub code: Option<String>,
}

impl Error {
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
