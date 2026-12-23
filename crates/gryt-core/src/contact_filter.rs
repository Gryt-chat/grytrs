use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sha2::{Digest, Sha256};

use crate::contact_prefs::{Prefs, Rule};

pub const FLOOD_LIMIT: usize = 5;
pub const FLOOD_WINDOW_MS: i64 = 10 * 60_000;

pub const MAX_IDS: usize = 2000;
pub const MAX_FILTERED: usize = 100;

pub fn direct_conversation_id(a: &str, b: &str) -> String {
    let mut pair = [a, b];
    pair.sort_unstable();
    let mut hasher = Sha256::new();
    hasher.update(pair.join("\0").as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("dm_{hex}")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Knowledge {
    pub wrote_to: BTreeSet<String>,
    pub known: BTreeSet<String>,
    pub baselined: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Message,
    Call,
    Conversation,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::Call => "call",
            Kind::Conversation => "conversation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Setting,
    Flood,
    Mismatch,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Setting => "setting",
            Reason::Flood => "flood",
            Reason::Mismatch => "mismatch",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub host: String,
    pub conversation_id: String,
    pub kind: Kind,
    pub reason: Reason,
    pub from_id: Option<String>,
    pub from_name: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    Pass,
    Fail(Reason),
}

impl Judgement {
    pub fn passed(self) -> bool {
        matches!(self, Judgement::Pass)
    }
}

#[derive(Debug, Clone)]
pub struct FloodLimiter {
    limit: usize,
    window_ms: i64,
    admitted: VecDeque<i64>,
}

impl Default for FloodLimiter {
    fn default() -> Self {
        Self::new(FLOOD_LIMIT, FLOOD_WINDOW_MS)
    }
}

impl FloodLimiter {
    pub fn new(limit: usize, window_ms: i64) -> Self {
        Self { limit, window_ms, admitted: VecDeque::new() }
    }

    pub fn admit(&mut self, now: i64) -> bool {
        while self
            .admitted
            .front()
            .is_some_and(|t| now - t >= self.window_ms)
        {
            self.admitted.pop_front();
        }
        if self.admitted.len() >= self.limit {
            return false;
        }
        self.admitted.push_back(now);
        true
    }
}

#[derive(Debug, Clone, Default)]
pub struct Friends {
    pub ids: BTreeSet<String>,
}

impl Friends {
    pub fn is_friend(&self, server_user_id: &str) -> bool {
        self.ids.contains(server_user_id)
    }

    pub fn has_any(&self) -> bool {
        !self.ids.is_empty()
    }
}

pub fn is_friend_of(sender: &str, k: &Knowledge, f: &Friends) -> bool {
    f.is_friend(sender) || (!f.has_any() && k.wrote_to.contains(sender))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Dm,
    Group,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub kind: ViewKind,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Guard {
    pub host: String,
    pub self_id: Option<String>,
    pub knowledge: Knowledge,
    pub friends: Friends,
    views: BTreeMap<String, View>,
    expected: BTreeSet<String>,
    expect_group_until: i64,
    limiter_state: Option<FloodLimiter>,
}

impl Guard {
    pub fn new(host: &str, self_id: Option<&str>) -> Self {
        Self {
            host: host.to_string(),
            self_id: self_id.map(str::to_string),
            limiter_state: Some(FloodLimiter::default()),
            ..Default::default()
        }
    }

    fn limiter(&mut self) -> &mut FloodLimiter {
        self.limiter_state.get_or_insert_with(FloodLimiter::default)
    }

    pub fn pair_with(&self, other: Option<&str>) -> Option<String> {
        let me = self.self_id.as_deref()?;
        let other = other?;
        (other != me).then(|| direct_conversation_id(me, other))
    }

    pub fn remember(&mut self, id: &str, kind: ViewKind, members: Vec<String>, other: Option<&str>) {
        if id.is_empty() {
            return;
        }
        let mut members = members;
        if let Some(other) = other
            && !other.is_empty()
            && !members.iter().any(|m| m == other)
        {
            members.push(other.to_string());
        }
        self.views.insert(id.to_string(), View { kind, members });
    }

    pub fn view(&self, id: &str) -> Option<&View> {
        self.views.get(id)
    }

    pub fn other_in(&self, id: &str) -> Option<&str> {
        self.views.get(id)?.members.first().map(String::as_str)
    }

    pub fn expect_open(&mut self, target_server_user_id: &str) {
        if let Some(pair) = self.pair_with(Some(target_server_user_id)) {
            self.expected.insert(pair);
        }
    }

    pub fn expect_group(&mut self, now: i64) {
        self.expect_group_until = now + 15_000;
    }

    pub fn wrote(&mut self, conversation_id: &str) {
        if !conversation_id.starts_with("dm_") {
            return;
        }
        let other = self
            .views
            .get(conversation_id)
            .filter(|v| v.kind == ViewKind::Dm)
            .and_then(|v| v.members.first())
            .cloned();
        if let Some(other) = other
            && self.pair_with(Some(&other)).as_deref() == Some(conversation_id)
        {
            self.knowledge.wrote_to.insert(other);
        }
        self.knowledge.known.insert(conversation_id.to_string());
    }

    fn passes(&self, rule: Rule, sender: Option<&str>) -> bool {
        match rule {
            Rule::Everyone => true,
            Rule::Nobody => false,
            Rule::Friends => sender.is_some_and(|s| is_friend_of(s, &self.knowledge, &self.friends)),
        }
    }

    fn admit_group(&self, id: &str, sender: Option<&str>, prefs: &Prefs) -> Judgement {
        if self.knowledge.known.contains(id) {
            return Judgement::Pass;
        }
        let members: &[String] = self.views.get(id).map(|v| &v.members[..]).unwrap_or(&[]);
        let by_friend = sender.is_some_and(|s| is_friend_of(s, &self.knowledge, &self.friends))
            || members
                .iter()
                .any(|m| is_friend_of(m, &self.knowledge, &self.friends));
        match prefs.messages {
            Rule::Nobody => Judgement::Fail(Reason::Setting),
            Rule::Friends if !by_friend => Judgement::Fail(Reason::Setting),
            _ => Judgement::Pass,
        }
    }

    fn admit_new(&mut self, id: &str, now: i64) -> Judgement {
        if self.knowledge.known.contains(id) {
            return Judgement::Pass;
        }
        if !self.limiter().admit(now) {
            return Judgement::Fail(Reason::Flood);
        }
        self.knowledge.known.insert(id.to_string());
        Judgement::Pass
    }

    pub fn judge_message(
        &mut self,
        conversation_id: &str,
        sender: Option<&str>,
        prefs: &Prefs,
        now: i64,
    ) -> Judgement {
        if !conversation_id.starts_with("dm_") {
            return Judgement::Pass;
        }
        if sender.is_some() && sender == self.self_id.as_deref() {
            return Judgement::Pass;
        }
        if self.pair_with(sender).as_deref() == Some(conversation_id) {
            if !self.passes(prefs.messages, sender) {
                return Judgement::Fail(Reason::Setting);
            }
        } else {
            let group = self.admit_group(conversation_id, sender, prefs);
            if !group.passed() {
                return group;
            }
        }
        self.admit_new(conversation_id, now)
    }

    pub fn judge_opened(
        &mut self,
        conversation_id: &str,
        kind: ViewKind,
        prefs: &Prefs,
        now: i64,
    ) -> Judgement {
        if conversation_id.is_empty() {
            return Judgement::Pass;
        }
        if self.knowledge.known.contains(conversation_id) {
            return Judgement::Pass;
        }
        let asked_for = self.expected.remove(conversation_id);
        if asked_for || (kind == ViewKind::Group && now < self.expect_group_until) {
            self.knowledge.known.insert(conversation_id.to_string());
            return Judgement::Pass;
        }
        if kind != ViewKind::Group {
            let other = self.other_in(conversation_id).map(str::to_string);
            if self.pair_with(other.as_deref()).as_deref() != Some(conversation_id) {
                return Judgement::Fail(Reason::Mismatch);
            }
            if !self.passes(prefs.messages, other.as_deref()) {
                return Judgement::Fail(Reason::Setting);
            }
        } else {
            let group = self.admit_group(conversation_id, None, prefs);
            if !group.passed() {
                return group;
            }
        }
        self.admit_new(conversation_id, now)
    }

    pub fn judge_ring(
        &mut self,
        conversation_id: Option<&str>,
        sender: Option<&str>,
        prefs: &Prefs,
        now: i64,
    ) -> Judgement {
        let Some(id) = conversation_id.filter(|s| !s.is_empty()) else {
            return Judgement::Fail(Reason::Mismatch);
        };
        if self.pair_with(sender).as_deref() == Some(id) {
            if !self.passes(prefs.messages, sender) || !self.passes(prefs.calls, sender) {
                return Judgement::Fail(Reason::Setting);
            }
        } else {
            let group = self.admit_group(id, sender, prefs);
            if !group.passed() {
                return group;
            }
            if !self.passes(prefs.calls, sender) {
                return Judgement::Fail(Reason::Setting);
            }
        }
        self.admit_new(id, now)
    }

    pub fn baseline(&mut self, ids: &[String]) -> bool {
        if self.knowledge.baselined {
            return false;
        }
        for id in ids {
            self.knowledge.known.insert(id.clone());
            let other = self
                .views
                .get(id)
                .filter(|v| v.kind == ViewKind::Dm)
                .and_then(|v| v.members.first())
                .cloned();
            if let Some(other) = other
                && self.pair_with(Some(&other)).as_deref() == Some(id.as_str())
            {
                self.knowledge.wrote_to.insert(other);
            }
        }
        self.knowledge.baselined = true;
        true
    }

    pub fn trim(&mut self) {
        trim_to(&mut self.knowledge.wrote_to, MAX_IDS);
        trim_to(&mut self.knowledge.known, MAX_IDS);
    }
}

fn trim_to(set: &mut BTreeSet<String>, cap: usize) {
    while set.len() > cap {
        let Some(first) = set.iter().next().cloned() else {
            return;
        };
        set.remove(&first);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub host: String,
    pub conversation_id: String,
    pub kind: Kind,
    pub reason: Reason,
    pub from_id: Option<String>,
    pub from_name: Option<String>,
    pub count: usize,
    pub last_at: i64,
}

fn row_kind(kind: Kind) -> Kind {
    match kind {
        Kind::Call => Kind::Call,
        _ => Kind::Message,
    }
}

pub fn summary(item: &Item) -> String {
    let times = if item.count == 1 {
        String::new()
    } else {
        format!(" {} times", item.count)
    };
    let what = action(item, &times);
    if item.reason == Reason::Flood {
        format!("{what}, in a burst")
    } else {
        what
    }
}

fn action(item: &Item, times: &str) -> String {
    match item.kind {
        Kind::Call => format!("Called you{times}"),
        Kind::Conversation => "Started a conversation".into(),
        Kind::Message if item.count == 1 => "Sent a message".into(),
        Kind::Message => format!("Sent {} messages", item.count),
    }
}

pub const SOMEBODY: &str = "Somebody";

pub const FILTERED_NOTE: &str =
    "Held back by your privacy settings. Nothing here made a sound or a badge.";

pub fn record(items: &[Item], event: &Event) -> Vec<Item> {
    let same = |f: &Item| {
        f.host == event.host
            && f.conversation_id == event.conversation_id
            && row_kind(f.kind) == row_kind(event.kind)
    };
    let prev = items.iter().find(|f| same(f));
    let opened = event.kind == Kind::Conversation;
    let kind = if opened {
        prev.map(|p| p.kind).unwrap_or(Kind::Conversation)
    } else {
        event.kind
    };
    let next_count = if prev.map(|p| p.kind) == Some(Kind::Conversation) {
        1
    } else {
        prev.map(|p| p.count).unwrap_or(0) + 1
    };
    let count = if opened {
        prev.map(|p| p.count).unwrap_or(1)
    } else {
        next_count
    };
    let item = Item {
        host: event.host.clone(),
        conversation_id: event.conversation_id.clone(),
        kind,
        reason: event.reason,
        from_id: event.from_id.clone().or_else(|| prev.and_then(|p| p.from_id.clone())),
        from_name: event
            .from_name
            .clone()
            .or_else(|| prev.and_then(|p| p.from_name.clone())),
        count,
        last_at: event.at,
    };
    let mut out = vec![item];
    out.extend(items.iter().filter(|f| !same(f)).cloned());
    out.truncate(MAX_FILTERED);
    out
}

pub fn dismiss(items: &[Item], host: &str, conversation_id: &str) -> Vec<Item> {
    items
        .iter()
        .filter(|f| !(f.host == host && f.conversation_id == conversation_id))
        .cloned()
        .collect()
}

pub fn befriended(items: &[Item], host: &str, friends: &Friends) -> Vec<String> {
    let ids: BTreeSet<String> = items
        .iter()
        .filter(|i| i.host == host && i.reason == Reason::Setting)
        .filter(|i| i.from_id.as_deref().is_some_and(|f| friends.is_friend(f)))
        .map(|i| i.conversation_id.clone())
        .collect();
    ids.into_iter().collect()
}

pub const KNOWLEDGE_KEY: &str = "gryt_contact_knowledge";
pub const FILTERED_KEY: &str = "gryt_contact_filtered";

fn strings(v: &serde_json::Value) -> BTreeSet<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

impl Knowledge {
    pub fn from_stored(v: &serde_json::Value) -> Self {
        let wrote_to = if v["wroteTo"].is_null() { &v["friends"] } else { &v["wroteTo"] };
        Self { wrote_to: strings(wrote_to), known: strings(&v["known"]), baselined: v["baselined"] == true }
    }

    pub fn to_stored(&self) -> serde_json::Value {
        serde_json::json!({ "wroteTo": self.wrote_to, "known": self.known, "baselined": self.baselined })
    }
}

impl Item {
    pub fn from_stored(v: &serde_json::Value) -> Option<Self> {
        let kind = [Kind::Message, Kind::Call, Kind::Conversation].into_iter().find(|k| v["kind"] == k.as_str())?;
        let reason = [Reason::Setting, Reason::Flood, Reason::Mismatch].into_iter().find(|r| v["reason"] == r.as_str())?;
        Some(Self {
            host: v["host"].as_str()?.to_string(),
            conversation_id: v["conversationId"].as_str()?.to_string(),
            kind,
            reason,
            from_id: v["fromId"].as_str().map(str::to_string),
            from_name: v["fromName"].as_str().map(str::to_string),
            count: v["count"].as_f64()? as usize,
            last_at: v["lastAt"].as_f64().unwrap_or(0.0) as i64,
        })
    }

    pub fn to_stored(&self) -> serde_json::Value {
        serde_json::json!({
            "host": self.host,
            "conversationId": self.conversation_id,
            "kind": self.kind.as_str(),
            "reason": self.reason.as_str(),
            "fromId": self.from_id,
            "fromName": self.from_name,
            "count": self.count,
            "lastAt": self.last_at,
        })
    }
}

pub fn store_filtered(stored: &serde_json::Value, host: &str, here: &[Item]) -> serde_json::Value {
    let mut all: Vec<Item> = stored.as_array().into_iter().flatten().filter_map(Item::from_stored).filter(|f| f.host != host).collect();
    all.extend(here.iter().cloned());
    all.sort_by_key(|f| std::cmp::Reverse(f.last_at));
    all.truncate(MAX_FILTERED);
    serde_json::Value::Array(all.iter().map(Item::to_stored).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_and_held_items_keep_the_web_clients_shape() {
        use serde_json::json;
        let k = Knowledge::from_stored(&json!({ "friends": ["a", 1], "known": ["dm_x"], "baselined": true }));
        assert_eq!(k.wrote_to, BTreeSet::from(["a".to_string()]));
        assert!(k.baselined && k.known.contains("dm_x"));
        assert_eq!(Knowledge::from_stored(&k.to_stored()), k);
        assert_eq!(Knowledge::from_stored(&json!(null)), Knowledge::default());

        let item = |host: &str, at: i64| Item { host: host.into(), conversation_id: format!("dm_{at}"), kind: Kind::Call, reason: Reason::Flood, from_id: Some("u".into()), from_name: None, count: 2, last_at: at };
        assert_eq!(item("h", 1).to_stored()["conversationId"], "dm_1");
        assert_eq!(Item::from_stored(&item("h", 1).to_stored()), Some(item("h", 1)));
        assert_eq!(Item::from_stored(&json!({ "host": "h", "count": 1 })), None);
        let stored = json!([item("h", 5).to_stored(), item("other", 3).to_stored(), "junk"]);
        let merged = store_filtered(&stored, "h", &[item("h", 9)]);
        let kept: Vec<Item> = merged.as_array().unwrap().iter().filter_map(Item::from_stored).collect();
        assert_eq!(kept, [item("h", 9), item("other", 3)]);
    }

    fn prefs(messages: Rule, calls: Rule) -> Prefs {
        Prefs { messages, calls }
    }

    fn event(kind: Kind, reason: Reason, at: i64) -> Event {
        Event {
            host: "h".into(),
            conversation_id: "dm_1".into(),
            kind,
            reason,
            from_id: Some("them".into()),
            from_name: Some("Kari".into()),
            at,
        }
    }

    #[test]
    fn a_direct_id_is_the_same_whichever_way_round_the_pair_goes() {
        let a = direct_conversation_id("alice", "bob");
        assert_eq!(a, direct_conversation_id("bob", "alice"));
        assert!(a.starts_with("dm_"));
        assert_eq!(a.len(), 35);
        assert!(a[3..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(a, direct_conversation_id("alice", "carol"));
    }

    #[test]
    fn a_direct_id_matches_the_servers_own_derivation() {
        assert_eq!(
            direct_conversation_id("alice", "bob"),
            "dm_141a4cd242b67e82edf4a78bb418d40a"
        );
        assert_eq!(
            direct_conversation_id(
                "user_61ec6dd2-105f-4940-a5ca-f35cc203e7dc",
                "user_2a7dde95-0a7c-4c1f-9782-ffe200fe412b",
            ),
            "dm_4c09d6ffad172e0566fda374d219eb4a"
        );
    }

    #[test]
    fn the_flood_window_slides_rather_than_resetting() {
        let mut limiter = FloodLimiter::new(2, 1000);
        assert!(limiter.admit(0));
        assert!(limiter.admit(100));
        assert!(!limiter.admit(200));
        assert!(limiter.admit(1001));
        assert!(!limiter.admit(1002));
    }

    #[test]
    fn somebody_you_wrote_to_counts_as_a_friend_until_you_have_one() {
        let mut k = Knowledge::default();
        k.wrote_to.insert("them".into());
        let none = Friends::default();
        assert!(is_friend_of("them", &k, &none));

        let some = Friends { ids: ["other".to_string()].into_iter().collect() };
        assert!(!is_friend_of("them", &k, &some));
        assert!(is_friend_of("other", &k, &some));
    }

    #[test]
    fn a_message_in_a_channel_is_never_judged() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Nobody, Rule::Nobody);
        assert_eq!(g.judge_message("general", Some("them"), &p, 0), Judgement::Pass);
    }

    #[test]
    fn your_own_message_passes_whatever_the_setting_is() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Nobody, Rule::Nobody);
        let id = direct_conversation_id("me", "them");
        assert_eq!(g.judge_message(&id, Some("me"), &p, 0), Judgement::Pass);
    }

    #[test]
    fn a_stranger_is_held_back_and_a_friend_is_not() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Friends, Rule::Friends);
        let id = direct_conversation_id("me", "them");
        assert_eq!(
            g.judge_message(&id, Some("them"), &p, 0),
            Judgement::Fail(Reason::Setting)
        );
        g.friends.ids.insert("them".into());
        assert_eq!(g.judge_message(&id, Some("them"), &p, 0), Judgement::Pass);
    }

    #[test]
    fn a_new_friend_lets_only_their_setting_held_conversations_in() {
        let item = |host: &str, id: &str, from: &str, reason| Item {
            host: host.into(),
            conversation_id: id.into(),
            kind: Kind::Conversation,
            reason,
            from_id: Some(from.into()),
            from_name: None,
            count: 1,
            last_at: 0,
        };
        let items = [
            item("h", "dm_a", "them", Reason::Setting),
            item("h", "dm_a", "them", Reason::Setting),
            item("h", "dm_b", "stranger", Reason::Setting),
            item("h", "dm_c", "them", Reason::Mismatch),
            item("other", "dm_d", "them", Reason::Setting),
        ];
        let friends = Friends { ids: ["them".to_string()].into() };
        assert_eq!(befriended(&items, "h", &friends), vec!["dm_a".to_string()]);
    }

    #[test]
    fn a_stricter_setting_covers_a_conversation_already_open() {
        let mut g = Guard::new("h", Some("me"));
        let id = direct_conversation_id("me", "them");
        g.friends.ids.insert("them".into());
        assert_eq!(
            g.judge_message(&id, Some("them"), &prefs(Rule::Friends, Rule::Friends), 0),
            Judgement::Pass
        );
        g.friends.ids.clear();
        assert_eq!(
            g.judge_message(&id, Some("them"), &prefs(Rule::Nobody, Rule::Nobody), 0),
            Judgement::Fail(Reason::Setting)
        );
    }

    #[test]
    fn the_sixth_new_conversation_in_the_window_is_a_flood() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Everyone, Rule::Everyone);
        for i in 0..FLOOD_LIMIT {
            let id = direct_conversation_id("me", &format!("p{i}"));
            g.remember(&id, ViewKind::Dm, vec![format!("p{i}")], None);
            assert_eq!(g.judge_opened(&id, ViewKind::Dm, &p, 0), Judgement::Pass);
        }
        let id = direct_conversation_id("me", "one-too-many");
        g.remember(&id, ViewKind::Dm, vec!["one-too-many".into()], None);
        assert_eq!(
            g.judge_opened(&id, ViewKind::Dm, &p, 0),
            Judgement::Fail(Reason::Flood)
        );
    }

    #[test]
    fn a_one_to_one_whose_id_is_not_the_pair_is_a_mismatch() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Everyone, Rule::Everyone);
        g.remember("dm_madeup", ViewKind::Dm, vec!["them".into()], None);
        assert_eq!(
            g.judge_opened("dm_madeup", ViewKind::Dm, &p, 0),
            Judgement::Fail(Reason::Mismatch)
        );
    }

    #[test]
    fn a_conversation_this_device_asked_for_comes_straight_back_in() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Nobody, Rule::Nobody);
        g.expect_open("them");
        let id = direct_conversation_id("me", "them");
        assert_eq!(g.judge_opened(&id, ViewKind::Dm, &p, 0), Judgement::Pass);
    }

    #[test]
    fn a_group_this_device_made_is_admitted_for_fifteen_seconds() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Nobody, Rule::Nobody);
        g.expect_group(1000);
        assert_eq!(g.judge_opened("g1", ViewKind::Group, &p, 5000), Judgement::Pass);
        assert_eq!(
            g.judge_opened("g2", ViewKind::Group, &p, 20_000),
            Judgement::Fail(Reason::Setting)
        );
    }

    #[test]
    fn a_group_comes_in_on_any_member_being_a_friend() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Friends, Rule::Friends);
        g.remember("g1", ViewKind::Group, vec!["a".into(), "b".into()], None);
        assert_eq!(
            g.judge_opened("g1", ViewKind::Group, &p, 0),
            Judgement::Fail(Reason::Setting)
        );
        g.friends.ids.insert("b".into());
        assert_eq!(g.judge_opened("g1", ViewKind::Group, &p, 0), Judgement::Pass);
    }

    #[test]
    fn a_ring_with_no_conversation_is_a_mismatch_rather_than_a_pass() {
        let mut g = Guard::new("h", Some("me"));
        let p = prefs(Rule::Everyone, Rule::Everyone);
        assert_eq!(g.judge_ring(None, Some("them"), &p, 0), Judgement::Fail(Reason::Mismatch));
        assert_eq!(g.judge_ring(Some(""), Some("them"), &p, 0), Judgement::Fail(Reason::Mismatch));
    }

    #[test]
    fn a_ring_from_somebody_who_may_not_message_you_cannot_ring_either() {
        let mut g = Guard::new("h", Some("me"));
        let id = direct_conversation_id("me", "them");
        assert_eq!(
            g.judge_ring(Some(&id), Some("them"), &prefs(Rule::Nobody, Rule::Everyone), 0),
            Judgement::Fail(Reason::Setting)
        );
    }

    #[test]
    fn the_first_list_is_the_starting_point_and_later_ones_are_not() {
        let mut g = Guard::new("h", Some("me"));
        let id = direct_conversation_id("me", "them");
        g.remember(&id, ViewKind::Dm, vec!["them".into()], None);
        assert!(g.baseline(&[id.clone()]));
        assert!(g.knowledge.known.contains(&id));
        assert!(g.knowledge.wrote_to.contains("them"));
        assert!(!g.baseline(&["dm_whatever".to_string()]));
        assert!(!g.knowledge.known.contains("dm_whatever"));
    }

    #[test]
    fn writing_to_somebody_remembers_them_and_the_conversation() {
        let mut g = Guard::new("h", Some("me"));
        let id = direct_conversation_id("me", "them");
        g.remember(&id, ViewKind::Dm, vec!["them".into()], None);
        g.wrote(&id);
        assert!(g.knowledge.wrote_to.contains("them"));
        assert!(g.knowledge.known.contains(&id));
        g.wrote("general");
        assert!(!g.knowledge.known.contains("general"));
    }

    #[test]
    fn remember_folds_other_in_without_duplicating_it() {
        let mut g = Guard::new("h", Some("me"));
        g.remember("c", ViewKind::Dm, vec!["them".into()], Some("them"));
        assert_eq!(g.view("c").unwrap().members, vec!["them".to_string()]);
        g.remember("d", ViewKind::Dm, vec![], Some("them"));
        assert_eq!(g.view("d").unwrap().members, vec!["them".to_string()]);
    }

    #[test]
    fn a_flood_reads_as_one_line_and_a_number() {
        let mut item = Item {
            host: "h".into(),
            conversation_id: "dm_1".into(),
            kind: Kind::Message,
            reason: Reason::Setting,
            from_id: None,
            from_name: None,
            count: 1,
            last_at: 0,
        };
        assert_eq!(summary(&item), "Sent a message");
        item.count = 9;
        assert_eq!(summary(&item), "Sent 9 messages");
        item.reason = Reason::Flood;
        assert_eq!(summary(&item), "Sent 9 messages, in a burst");
        item.kind = Kind::Call;
        assert_eq!(summary(&item), "Called you 9 times, in a burst");
        item.count = 1;
        assert_eq!(summary(&item), "Called you, in a burst");
        item.kind = Kind::Conversation;
        assert_eq!(summary(&item), "Started a conversation, in a burst");
    }

    #[test]
    fn a_conversation_and_its_messages_are_one_row() {
        let items = record(&[], &event(Kind::Conversation, Reason::Setting, 1));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].count, 1);
        assert_eq!(items[0].kind, Kind::Conversation);

        let items = record(&items, &event(Kind::Message, Reason::Setting, 2));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, Kind::Message);
        assert_eq!(items[0].count, 1);

        let items = record(&items, &event(Kind::Message, Reason::Setting, 3));
        assert_eq!(items[0].count, 2);
        assert_eq!(items[0].last_at, 3);
    }

    #[test]
    fn a_call_gets_its_own_row_beside_the_messages() {
        let items = record(&[], &event(Kind::Message, Reason::Setting, 1));
        let items = record(&items, &event(Kind::Call, Reason::Setting, 2));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].kind, Kind::Call);
        assert_eq!(items[1].kind, Kind::Message);
    }

    #[test]
    fn a_row_keeps_the_name_it_had_when_a_later_event_carries_none() {
        let items = record(&[], &event(Kind::Message, Reason::Setting, 1));
        let mut nameless = event(Kind::Message, Reason::Setting, 2);
        nameless.from_name = None;
        nameless.from_id = None;
        let items = record(&items, &nameless);
        assert_eq!(items[0].from_name.as_deref(), Some("Kari"));
        assert_eq!(items[0].from_id.as_deref(), Some("them"));
    }

    #[test]
    fn the_list_is_capped_and_the_newest_rows_are_the_ones_kept() {
        let mut items: Vec<Item> = Vec::new();
        for i in 0..(MAX_FILTERED + 10) {
            let mut e = event(Kind::Message, Reason::Setting, i as i64);
            e.conversation_id = format!("dm_{i}");
            items = record(&items, &e);
        }
        assert_eq!(items.len(), MAX_FILTERED);
        assert_eq!(items[0].conversation_id, format!("dm_{}", MAX_FILTERED + 9));
    }

    #[test]
    fn dismissing_takes_every_row_for_that_conversation() {
        let items = record(&[], &event(Kind::Message, Reason::Setting, 1));
        let items = record(&items, &event(Kind::Call, Reason::Setting, 2));
        assert_eq!(dismiss(&items, "h", "dm_1").len(), 0);
        assert_eq!(dismiss(&items, "other", "dm_1").len(), 2);
    }
}
