//! The Discord bridge (`discord/`), on a Discord client of our own: `rest` for the HTTP API and
//! `gateway` for the event stream, in place of discord.js.

pub(crate) mod adapter;
pub(crate) mod avatar;
pub(crate) mod bridge;
pub(crate) mod cache;
pub(crate) mod commands;
pub(crate) mod copy;
pub(crate) mod db;
// shortcut: unused until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod dave;
// shortcut: unused until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod dave_frame;
// shortcut: unused until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod gain;
pub(crate) mod gateway;
pub(crate) mod live;
pub(crate) mod matching;
// shortcut: unused until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod opus;
pub(crate) mod outbound;
pub(crate) mod presence;
pub(crate) mod rest;
pub(crate) mod roles;
pub(crate) mod route;
// shortcut: unused until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod voice_gateway;
// shortcut: nobody is added until the voice bridge lands (BRIDGE-VOICE.md).
#[allow(dead_code)]
pub(crate) mod voice_participants;

/// Guilds, members, presences, voice states, messages, message content and reactions, as the
/// bridge's `new Client({ intents })` asks for.
pub(crate) const INTENTS: u64 = 1 | 1 << 1 | 1 << 7 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 15;

/// Where to open the gateway, from `GET /gateway/bot`.
pub(crate) async fn gateway_url(rest: &rest::Rest) -> Result<String, rest::RestError> {
    let v = rest.get("/gateway/bot").await?;
    v["url"].as_str().map(String::from).ok_or(rest::RestError { status: 0, code: None, message: "no gateway url".into() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn intents_match_discord_js() {
        assert_eq!(super::INTENTS, 34691);
    }
}
