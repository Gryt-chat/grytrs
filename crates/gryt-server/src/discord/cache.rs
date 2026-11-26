//! What discord.js keeps in `client.guilds.cache`, from the gateway's events: each guild with
//! its channels, threads, roles, members, presences and voice states, keyed by id.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

#[derive(Default, Clone)]
pub(crate) struct Guild {
    /// The guild object itself, without the lists below.
    pub(crate) info: Map<String, Value>,
    pub(crate) channels: Map<String, Value>,
    pub(crate) threads: Map<String, Value>,
    pub(crate) roles: Map<String, Value>,
    /// In the order they arrived, as a discord.js Collection iterates.
    pub(crate) members: Map<String, Value>,
    pub(crate) presences: Map<String, Value>,
    pub(crate) voice_states: Map<String, Value>,
    pub(crate) emojis: Vec<Value>,
    /// Guilds come in order; discord.js's cache is a Map, so they're listed in that order.
    order: u64,
}

impl Guild {
    pub(crate) fn id(&self) -> &str {
        self.info.get("id").and_then(Value::as_str).unwrap_or_default()
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.info.get("name").and_then(Value::as_str)
    }

    pub(crate) fn member_count(&self) -> Option<i64> {
        self.info.get("member_count").and_then(Value::as_i64)
    }
}

/// discord.js keeps this many messages a channel.
const MESSAGES_PER_CHANNEL: usize = 200;

#[derive(Default)]
pub(crate) struct Cache {
    pub(crate) user: Option<Value>,
    messages: std::collections::HashMap<String, std::collections::VecDeque<Value>>,
    /// Who's in discord.js's `client.users`: it drops a reaction from anyone else.
    users: std::collections::HashSet<String>,
    guilds: BTreeMap<String, Guild>,
    next: u64,
}

fn by_id(list: Option<&Value>, key: impl Fn(&Value) -> Option<String>) -> Map<String, Value> {
    list.and_then(Value::as_array).into_iter().flatten().filter_map(|v| key(v).map(|k| (k, v.clone()))).collect()
}

fn id(v: &Value) -> Option<String> {
    v.get("id").and_then(Value::as_str).map(String::from)
}

fn user_id(v: &Value) -> Option<String> {
    v.get("user").and_then(|u| u.get("id")).and_then(Value::as_str).or_else(|| v.get("user_id").and_then(Value::as_str)).map(String::from)
}

fn guild_mut<'a>(guilds: &'a mut BTreeMap<String, Guild>, gid: Option<&str>) -> Option<&'a mut Guild> {
    guilds.get_mut(gid?)
}

impl Cache {
    /// In the order they arrived, as `guilds.cache.values()` gives them.
    pub(crate) fn guilds(&self) -> Vec<&Guild> {
        let mut g: Vec<&Guild> = self.guilds.values().collect();
        g.sort_by_key(|g| g.order);
        g
    }

    pub(crate) fn guild(&self, id: &str) -> Option<&Guild> {
        self.guilds.get(id)
    }

    pub(crate) fn knows_user(&self, id: &str) -> bool {
        self.users.contains(id)
    }

    fn note_users(&mut self, d: &Value) {
        let mut add = |u: &Value| {
            if let Some(id) = u["id"].as_str() {
                self.users.insert(id.to_string());
            }
        };
        add(&d["user"]);
        add(&d["author"]);
        add(&d["member"]["user"]);
        for list in ["members", "mentions"] {
            for m in d[list].as_array().into_iter().flatten() {
                add(&m["user"]);
                if list == "mentions" {
                    add(m);
                }
            }
        }
    }

    pub(crate) fn message(&self, channel_id: &str, id: &str) -> Option<&Value> {
        self.messages.get(channel_id)?.iter().find(|m| m["id"].as_str() == Some(id))
    }

    /// `client.channels.cache.get(id)`: a guild channel or thread.
    pub(crate) fn channel(&self, id: &str) -> Option<&Value> {
        self.guilds.values().find_map(|g| g.channels.get(id).or_else(|| g.threads.get(id)))
    }

    /// `reaction.me` on a cached message, keyed by the emoji's id or else its name, as discord.js keys it.
    pub(crate) fn set_me(&mut self, channel_id: &str, id: &str, emoji: &Value, me: bool) {
        let Some(m) = self.messages.get_mut(channel_id).and_then(|l| l.iter_mut().find(|m| m["id"].as_str() == Some(id))) else { return };
        let key = |e: &Value| e["id"].as_str().or(e["name"].as_str()).map(String::from);
        if !m["reactions"].is_array() {
            m["reactions"] = Value::Array(Vec::new());
        }
        let list = m["reactions"].as_array_mut().unwrap();
        match list.iter_mut().find(|r| key(&r["emoji"]) == key(emoji)) {
            Some(r) => r["me"] = me.into(),
            None if me => list.push(serde_json::json!({ "emoji": emoji, "me": true })),
            None => {}
        }
    }

    /// The bot's own reactions on a cached message: each emoji's name, and the emoji.
    pub(crate) fn mine(&self, channel_id: &str, id: &str) -> Vec<(String, Value)> {
        let list = self.message(channel_id, id).and_then(|m| m["reactions"].as_array());
        list.into_iter().flatten().filter(|r| r["me"] == true).filter_map(|r| Some((r["emoji"]["name"].as_str()?.to_string(), r["emoji"].clone()))).collect()
    }

    /// One gateway dispatch. Answers what it replaced, for the events that hand discord.js a `before`.
    pub(crate) fn apply(&mut self, t: &str, d: &Value) -> Option<Value> {
        let gid = d.get("guild_id").and_then(Value::as_str).map(String::from);
        if matches!(t, "READY" | "GUILD_CREATE" | "GUILD_MEMBERS_CHUNK" | "GUILD_MEMBER_ADD" | "GUILD_MEMBER_UPDATE" | "MESSAGE_CREATE" | "MESSAGE_UPDATE" | "INTERACTION_CREATE" | "MESSAGE_REACTION_ADD") {
            self.note_users(d);
        }
        let channel = d.get("channel_id").and_then(Value::as_str).unwrap_or_default().to_string();
        let by_bot = d["user_id"].as_str().is_some_and(|u| Some(u) == self.user.as_ref().and_then(|b| b["id"].as_str()));
        if by_bot && matches!(t, "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE") {
            self.set_me(&channel, d["message_id"].as_str().unwrap_or_default(), &d["emoji"], t == "MESSAGE_REACTION_ADD");
        }
        match t {
            "READY" => self.user = d.get("user").cloned(),
            "MESSAGE_CREATE" => {
                let list = self.messages.entry(channel).or_default();
                list.push_back(d.clone());
                if list.len() > MESSAGES_PER_CHANNEL {
                    list.pop_front();
                }
            }
            // An update to a message not seen yet is kept from then on, as discord.js keeps it.
            "MESSAGE_UPDATE" => {
                let list = self.messages.entry(channel).or_default();
                return match list.iter_mut().find(|m| m["id"] == d["id"]) {
                    Some(m) => {
                        let before = m.clone();
                        for (k, v) in d.as_object().into_iter().flatten() {
                            m[k] = v.clone();
                        }
                        Some(before)
                    }
                    None => {
                        list.push_back(d.clone());
                        None
                    }
                };
            }
            "MESSAGE_DELETE" => {
                let list = self.messages.entry(channel).or_default();
                let at = list.iter().position(|m| m["id"] == d["id"])?;
                return list.remove(at);
            }
            "USER_UPDATE" => return self.user.replace(d.clone()),
            "GUILD_CREATE" if d.get("unavailable") != Some(&Value::Bool(true)) => {
                let mut info = d.as_object().cloned().unwrap_or_default();
                for k in ["channels", "threads", "roles", "members", "presences", "voice_states", "emojis"] {
                    info.remove(k);
                }
                let order = self.guilds.get(&id(d).unwrap_or_default()).map_or_else(|| self.next, |g| g.order);
                self.next += 1;
                let g = Guild {
                    info,
                    channels: by_id(d.get("channels"), id),
                    threads: by_id(d.get("threads"), id),
                    roles: by_id(d.get("roles"), id),
                    members: by_id(d.get("members"), user_id),
                    presences: by_id(d.get("presences"), user_id),
                    voice_states: by_id(d.get("voice_states"), user_id),
                    emojis: d.get("emojis").and_then(Value::as_array).cloned().unwrap_or_default(),
                    order,
                };
                self.guilds.insert(g.id().to_string(), g);
            }
            "GUILD_UPDATE" => {
                if let Some(g) = id(d).and_then(|i| self.guilds.get_mut(&i)) {
                    let before = Value::Object(g.info.clone());
                    for (k, v) in d.as_object().into_iter().flatten() {
                        if !matches!(k.as_str(), "channels" | "roles" | "emojis" | "members") {
                            g.info.insert(k.clone(), v.clone());
                        }
                    }
                    return Some(before);
                }
            }
            "GUILD_DELETE" => return self.guilds.remove(&id(d).unwrap_or_default()).map(|g| Value::Object(g.info)),
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" => return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.channels.insert(id(d)?, d.clone())),
            "CHANNEL_DELETE" => return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.channels.shift_remove(&id(d)?)),
            "THREAD_CREATE" | "THREAD_UPDATE" => return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.threads.insert(id(d)?, d.clone())),
            "THREAD_DELETE" => return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.threads.shift_remove(&id(d)?)),
            "THREAD_LIST_SYNC" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    g.threads.extend(by_id(d.get("threads"), id));
                }
            }
            "GUILD_MEMBER_ADD" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    let n = g.member_count().unwrap_or(0) + 1;
                    g.info.insert("member_count".into(), n.into());
                    return g.members.insert(user_id(d)?, d.clone());
                }
            }
            // An interaction carries the member as they are now, and discord.js caches it.
            "INTERACTION_CREATE" if d.get("member").is_some_and(Value::is_object) => {
                let mut member = d["member"].clone();
                member["guild_id"] = gid.into();
                self.apply("GUILD_MEMBER_UPDATE", &member);
            }
            "GUILD_MEMBER_UPDATE" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    let key = user_id(d)?;
                    let mut merged = g.members.get(&key).cloned().unwrap_or_else(|| Value::Object(Map::new()));
                    for (k, v) in d.as_object().into_iter().flatten() {
                        merged[k] = v.clone();
                    }
                    return g.members.insert(key, merged);
                }
            }
            "GUILD_MEMBER_REMOVE" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    let n = (g.member_count().unwrap_or(1) - 1).max(0);
                    g.info.insert("member_count".into(), n.into());
                    return g.members.shift_remove(&user_id(d)?);
                }
            }
            "GUILD_MEMBERS_CHUNK" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    g.members.extend(by_id(d.get("members"), user_id));
                    g.presences.extend(by_id(d.get("presences"), user_id));
                }
            }
            "PRESENCE_UPDATE" => return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.presences.insert(user_id(d)?, d.clone())),
            "VOICE_STATE_UPDATE" => {
                let g = guild_mut(&mut self.guilds, gid.as_deref())?;
                let key = user_id(d)?;
                return if d.get("channel_id").is_none_or(Value::is_null) { g.voice_states.shift_remove(&key) } else { g.voice_states.insert(key, d.clone()) };
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                let role = d.get("role")?;
                return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.roles.insert(id(role)?, role.clone()));
            }
            "GUILD_ROLE_DELETE" => {
                let role = d.get("role_id").and_then(Value::as_str)?.to_string();
                return guild_mut(&mut self.guilds, gid.as_deref()).and_then(|g| g.roles.shift_remove(&role));
            }
            "GUILD_EMOJIS_UPDATE" => {
                if let Some(g) = guild_mut(&mut self.guilds, gid.as_deref()) {
                    let before = std::mem::replace(&mut g.emojis, d.get("emojis").and_then(Value::as_array).cloned().unwrap_or_default());
                    return Some(Value::Array(before));
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn follows_the_events() {
        let mut c = super::Cache::default();
        c.apply("GUILD_CREATE", &json!({ "id": "9", "name": "B", "member_count": 1, "channels": [{ "id": "1", "type": 0 }], "members": [{ "user": { "id": "u" } }] }));
        c.apply("GUILD_CREATE", &json!({ "id": "3", "name": "A", "member_count": 0 }));
        c.apply("GUILD_MEMBER_ADD", &json!({ "guild_id": "9", "user": { "id": "v" } }));
        let before = c.apply("CHANNEL_UPDATE", &json!({ "id": "1", "guild_id": "9", "type": 5 }));
        assert_eq!(before.unwrap()["type"], 0);
        c.apply("VOICE_STATE_UPDATE", &json!({ "guild_id": "9", "user_id": "u", "channel_id": "2" }));
        c.apply("VOICE_STATE_UPDATE", &json!({ "guild_id": "9", "user_id": "u", "channel_id": null }));
        let g = c.guild("9").unwrap();
        assert_eq!((g.member_count(), g.members.len(), g.voice_states.len()), (Some(2), 2, 0));
        assert_eq!(c.guilds().iter().map(|g| g.id()).collect::<Vec<_>>(), ["9", "3"]);
        c.apply("GUILD_DELETE", &json!({ "id": "9" }));
        assert!(c.guild("9").is_none());
    }
}
