use std::collections::BTreeMap;

use serde_json::Value;

use crate::identity::Identity;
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
    // Those of them who hear it without taking its picture.
    pub listening: Vec<String>,
    pub owner: Option<String>,
    // Who may do anything in it right now, its owner among them.
    pub users: Vec<String>,
    // What each of them may do. None from a server that doesn't say.
    pub can: Option<BTreeMap<String, Can>>,
    // What the owner of a private one lets the people who use it do.
    pub guests: Can,
    // People in the channel who may not join browsers. They get no picture of it.
    pub kept_out: Vec<String>,
    // Those the owner of a private one hasn't shown it to. They get no picture of it either.
    pub hidden_from: Vec<String>,
    // Those of them who have asked to see it.
    pub asking: Vec<String>,
    pub opener: String,
    // Nothing in it is there next time.
    pub incognito: bool,
    // Another one can be opened beside it.
    pub free: bool,
    // Every one that's open, this one too. Empty from a server that only has one.
    pub all: Vec<ChannelBrowser>,
}

// Seals what a private browser keeps on the server. The owner's app makes it from their identity there, so their other devices get the same one.
#[derive(Clone, PartialEq, Eq)]
pub struct DataKey([u8; 32]);

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("DataKey")
    }
}

impl From<[u8; 32]> for DataKey {
    fn from(b: [u8; 32]) -> Self {
        DataKey(b)
    }
}

impl DataKey {
    pub fn of(identity: &Identity) -> DataKey {
        let secret = zeroize::Zeroizing::new(identity.secret_bytes());
        let key = crate::seed::hkdf_sha256(&secret[..], b"gryt-browser-v1", identity.subject().as_bytes(), 32);
        DataKey(key.try_into().expect("32 bytes"))
    }

    pub fn parse(v: &Value) -> Option<DataKey> {
        crate::server_pins::base64url_decode(v.as_str()?)?.try_into().ok().map(DataKey)
    }

    pub fn text(&self) -> String {
        crate::identity::b64url(&self.0)
    }

    // Tells one key's file from another's, and gives nothing of the key away.
    pub fn id(&self) -> String {
        crate::seed::hkdf_sha256(&self.0, b"gryt-browser-v1", b"file", 8).iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

// What the owner of a private browser lets somebody do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    #[default]
    No,
    Watch,
    Use,
}

impl Access {
    pub const ALL: [Access; 3] = [Access::No, Access::Watch, Access::Use];

    pub fn parse(v: &Value) -> Option<Access> {
        Self::ALL.get(usize::try_from(v.as_u64()?).ok()?).copied()
    }
}

// What somebody may do in a browser, one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can(pub u8);

impl Can {
    // Click and type in pages.
    pub const USE: Can = Can(1);
    // The address, back, forward and reload.
    pub const GO: Can = Can(2);
    // Open, close, move and group tabs.
    pub const TABS: Can = Can(4);
    pub const FAVORITES: Can = Can(8);
    // History, cookies and site data.
    pub const CLEAR: Can = Can(16);
    pub const ALL: Can = Can(31);
    // What people who are let into a private browser start out with.
    pub const GUEST: Can = Can(3);
    // The role permission for each in a public one.
    pub const ROLES: [(Can, &str); 5] =
        [(Can::USE, "use_browser"), (Can::GO, "navigate_browser"), (Can::TABS, "manage_browser_tabs"), (Can::FAVORITES, "edit_browser_favorites"), (Can::CLEAR, "clear_browser_data")];

    pub fn has(self, all: Can) -> bool {
        self.0 & all.0 == all.0
    }

    pub fn and(self, other: Can) -> Can {
        Can(self.0 | other.0)
    }

    pub fn parse(v: &Value) -> Option<Can> {
        Some(Can(v.as_u64()? as u8 & Can::ALL.0))
    }

    fn of_all(v: &Value) -> Option<BTreeMap<String, Can>> {
        Some(v.as_object()?.iter().filter_map(|(who, c)| Some((who.clone(), Can::parse(c)?))).collect())
    }
}

// What the server tells the browser itself: where to be, whose data to load and who may do what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRoom {
    pub channel: String,
    pub profile: Option<String>,
    pub key: Option<DataKey>,
    pub owner: Option<String>,
    pub users: BTreeMap<String, Can>,
    // What was in it last time is loaded, and what's in it now is saved.
    pub kept: bool,
}

// What a channel's public browser is kept under.
pub fn channel_file(channel: &str) -> String {
    crate::seed::hkdf_sha256(channel.as_bytes(), b"gryt-browser-v1", b"channel", 16).iter().map(|b| format!("{b:02x}")).collect()
}

fn list<T: FromIterator<String>>(v: &Value) -> T {
    v.as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect()
}

impl HostRoom {
    pub fn parse(v: &Value) -> Option<HostRoom> {
        let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        Some(HostRoom { channel: text("channelId")?, profile: text("profile"), key: DataKey::parse(&v["key"]), owner: text("ownerId"), users: Can::of_all(&v["can"]).unwrap_or_default(), kept: v["kept"] == true })
    }
}

pub const TRACK: u8 = 1;

// A tab's own sound, for those who look at it. The one above has every tab in it.
pub fn sound_track(tab: u32) -> u8 {
    2 + (tab % 100) as u8
}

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
            listening: list(&v["listening"]),
            owner: text("ownerId"),
            users: list(&v["users"]),
            can: Can::of_all(&v["can"]),
            guests: Can::parse(&v["guests"]).unwrap_or(Can::GUEST),
            kept_out: list(&v["keptOut"]),
            hidden_from: list(&v["hiddenFrom"]),
            asking: list(&v["asking"]),
            opener: text("openerId").unwrap_or_default(),
            incognito: v["incognito"] == true,
            free: v["free"] == true,
            all: v["all"].as_array().into_iter().flatten().map(ChannelBrowser::parse).collect(),
        }
    }

    // The one to show: the one that was picked, or the one this person is in, or one in their channel.
    pub fn pick(&self, picked: Option<&str>, me: &str, channel: Option<&str>) -> ChannelBrowser {
        let near = |b: &&ChannelBrowser| channel.is_some_and(|c| b.is_open_in(c));
        let one = |f: &dyn Fn(&ChannelBrowser) -> bool| self.all.iter().filter(near).find(|b| f(b));
        let best = one(&|b| picked == Some(b.host.as_str())).or_else(|| one(&|b| b.here.iter().any(|p| p == me))).or_else(|| one(&|_| true)).or(self.all.first());
        let Some(best) = best else { return self.clone() };
        ChannelBrowser { available: self.available, free: self.free, all: self.all.clone(), ..best.clone() }
    }

    pub fn may_use(&self, me: &str) -> bool {
        self.users.iter().any(|u| u == me)
    }

    pub fn may(&self, me: &str, what: Can) -> bool {
        match &self.can {
            Some(all) => all.get(me).is_some_and(|c| c.has(what)),
            // Older servers let everybody do everything, except in somebody else's private browser.
            None => self.may_use(me) && (Can::GUEST.has(what) || self.owner.as_deref().is_none_or(|o| o == me)),
        }
    }

    pub fn may_join(&self, me: &str) -> bool {
        !self.kept_out.iter().any(|p| p == me) && !self.is_hidden_from(me)
    }

    pub fn is_hidden_from(&self, me: &str) -> bool {
        self.hidden_from.iter().any(|p| p == me)
    }

    pub fn access(&self, who: &str) -> Access {
        if self.is_hidden_from(who) { Access::No } else if self.may_use(who) { Access::Use } else { Access::Watch }
    }

    pub fn is_open_in(&self, channel: &str) -> bool {
        self.channel.as_deref() == Some(channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_follows_the_identity_and_is_never_printed() {
        let mia = Identity::generate();
        let again = Identity::from_secret(&mia.secret_bytes(), crate::identity::SELF_ISSUER).unwrap();
        let key = DataKey::of(&mia);
        assert!(key == DataKey::of(&again) && key != DataKey::of(&Identity::generate()) && key.bytes() != mia.secret_bytes());
        assert!(key.id() == DataKey::of(&again).id() && key.id().len() == 16 && !key.bytes().iter().map(|b| format!("{b:02x}")).collect::<String>().contains(&key.id()));
        assert_eq!(DataKey::parse(&key.text().into()), Some(key.clone()));
        assert_eq!((DataKey::parse(&"c2hvcnQ".into()), DataKey::parse(&Value::Null)), (None, None));
        let room = HostRoom::parse(&serde_json::json!({ "channelId": "v", "key": key.text() })).unwrap();
        assert!(room.key == Some(key.clone()) && !format!("{room:?}").contains(&key.text()));
    }

    #[test]
    fn the_one_somebody_is_in_is_picked_out_of_several() {
        let one = |host: &str, channel: &str, here: &[&str]| serde_json::json!({ "channelId": channel, "hostId": host, "here": here, "openerId": "leo" });
        let b = ChannelBrowser::parse(&serde_json::json!({ "available": true, "free": true, "hostId": "a", "channelId": "v", "all": [one("a", "v", &[]), one("b", "v", &["mia"]), one("c", "w", &["tor"])] }));
        let host = |picked: Option<&str>, me: &str, channel: Option<&str>| b.pick(picked, me, channel).host;
        assert_eq!([host(None, "mia", Some("v")), host(Some("a"), "mia", Some("v")), host(Some("c"), "mia", Some("v")), host(None, "kim", Some("w")), host(None, "kim", None)], ["b", "a", "b", "c", "a"]);
        let p = b.pick(None, "mia", Some("v"));
        assert!(p.available && p.free && p.all.len() == 3 && p.opener == "leo" && p.pick(Some("a"), "mia", Some("v")).host == "a");
        let old = ChannelBrowser { host: "x".into(), ..Default::default() };
        assert_eq!(old.pick(None, "mia", Some("v")), old);
    }

    #[test]
    fn a_state_reads_back_and_an_empty_one_is_closed() {
        let b = ChannelBrowser::parse(&serde_json::json!({ "available": true, "channelId": "v", "hostId": "h", "live": true, "here": ["mia", "kim"], "listening": ["kim"], "ownerId": "mia", "users": ["mia", "kim"], "keptOut": ["tor"], "hiddenFrom": ["pip"], "asking": ["pip"] }));
        assert!(b.may_use("mia") && b.may_use("kim") && !b.may_use("leo") && b.may_join("leo") && !b.may_join("tor") && !b.may_join("pip"));
        assert_eq!(["mia", "leo", "pip"].map(|p| b.access(p)), [Access::Use, Access::Watch, Access::No]);
        assert!(b.available && b.live && b.is_open_in("v") && b.host == "h" && b.here == ["mia", "kim"] && b.listening == ["kim"]);
        assert_eq!(ChannelBrowser::parse(&serde_json::json!({ "channelId": null })), ChannelBrowser { guests: Can::GUEST, ..Default::default() });
    }

    #[test]
    fn each_person_may_do_what_the_server_says() {
        let of = |v: Value| ChannelBrowser::parse(&v);
        let b = of(serde_json::json!({ "users": ["mia", "leo"], "can": { "mia": 31, "leo": 2 } }));
        assert!(b.may("mia", Can::CLEAR) && b.may("leo", Can::GO) && !b.may("leo", Can::USE) && !b.may("kim", Can::GO));
        let old = of(serde_json::json!({ "users": ["mia", "leo"], "ownerId": "mia" }));
        assert!(old.may("mia", Can::CLEAR) && old.may("leo", Can::USE) && !old.may("leo", Can::TABS) && !old.may("kim", Can::USE));
        assert_eq!((Can::parse(&255.into()), Can::parse(&Value::Null), Can::ROLES.iter().fold(Can(0), |a, r| a.and(r.0))), (Some(Can::ALL), None, Can::ALL));
    }
}
