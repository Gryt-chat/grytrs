use std::collections::BTreeSet;

use serde_json::Value;

use crate::lang::{Msg, msg};

// Said before someone first uses each browser that is opened, both to whoever opens it and whoever joins.
pub const WARNING_TITLE: Msg = msg("Only use this with people you trust");
pub const WARNING: [Msg; 3] = [
    msg("Don't sign in to private accounts here, and don't type in passwords, codes, or card or bank details."),
    msg("Whoever runs this server can see what you type, and so can the person who opened a private browser."),
    msg("They can keep using an account you sign in to, even after you've been shut out."),
];
pub const WARNING_GO_ON: Msg = msg("Continue");
pub const WARNING_LEAVE: Msg = msg("Not now");

// The browser a voice channel has open. A private one has an owner, whose data it shows; a public one is everyone's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelBrowser {
    pub available: bool,
    pub channel: Option<String>,
    // Tells one opening from the next.
    pub opened: i64,
    pub host: String,
    pub live: bool,
    pub here: Vec<String>,
    pub owner: Option<String>,
    // Who may use the page right now, its owner among them.
    pub users: Vec<String>,
    // People in the channel who may not join browsers. They get no picture of it.
    pub kept_out: Vec<String>,
    // The owner has let in everyone in the channel, and whoever comes later.
    pub everyone: bool,
}

// What the server tells the browser itself: where to be, whose data to load and who may use the page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRoom {
    pub channel: String,
    pub profile: Option<String>,
    pub owner: Option<String>,
    pub users: BTreeSet<String>,
}

fn list<T: FromIterator<String>>(v: &Value) -> T {
    v.as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect()
}

impl HostRoom {
    pub fn parse(v: &Value) -> Option<HostRoom> {
        let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        Some(HostRoom { channel: text("channelId")?, profile: text("profile"), owner: text("ownerId"), users: list(&v["users"]) })
    }
}

pub const TRACK: u8 = 1;

impl ChannelBrowser {
    pub fn parse(v: &Value) -> ChannelBrowser {
        let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        ChannelBrowser {
            available: v["available"] == true,
            channel: text("channelId"),
            opened: v["openedAt"].as_i64().unwrap_or(0),
            host: text("hostId").unwrap_or_default(),
            live: v["live"] == true,
            here: list(&v["here"]),
            owner: text("ownerId"),
            users: list(&v["users"]),
            kept_out: list(&v["keptOut"]),
            everyone: v["everyone"] == true,
        }
    }

    pub fn may_use(&self, me: &str) -> bool {
        self.users.iter().any(|u| u == me)
    }

    pub fn may_join(&self, me: &str) -> bool {
        !self.kept_out.iter().any(|p| p == me)
    }

    pub fn is_open_in(&self, channel: &str) -> bool {
        self.channel.as_deref() == Some(channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_reads_back_and_an_empty_one_is_closed() {
        let b = ChannelBrowser::parse(&serde_json::json!({ "available": true, "channelId": "v", "hostId": "h", "live": true, "here": ["mia"], "ownerId": "mia", "users": ["mia", "kim"], "keptOut": ["tor"], "everyone": false }));
        assert!(b.may_use("mia") && b.may_use("kim") && !b.may_use("leo") && b.may_join("leo") && !b.may_join("tor"));
        assert!(b.available && b.live && b.is_open_in("v") && b.host == "h" && b.here == ["mia"]);
        assert_eq!(ChannelBrowser::parse(&serde_json::json!({ "channelId": null })), ChannelBrowser::default());
    }
}
