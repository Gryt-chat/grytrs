use std::collections::HashMap;

use gryt_core::held_presence::{HeldPresence, Roster};
use gryt_core::protocol::{Channel, MemberRoles, PublicClient, Role, ServerInfo};
use gryt_core::server_plugins::Announced;

#[derive(Debug, Default, Clone)]
pub struct ServerState {
    pub role: String,
    pub permissions: Vec<String>,
    pub permissions_known: bool,
    pub catalogue: Vec<String>,
    pub roles: Vec<Role>,
    pub is_owner: bool,
    pub plugins: Vec<Announced>,
    pub clients: Vec<PublicClient>,
    pub roster: Roster,
    pub held_voice: HeldPresence,
    pub framing: HashMap<String, (f64, f64)>,
    pub member_roles: HashMap<String, Vec<String>>,
    pub channels: Vec<ChannelRow>,
    pub sidebar: Vec<gryt_core::sidebar::Item>,
}

#[derive(Debug, Clone)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub description: String,
    // None from an older server, which means off rather than unknown.
    pub layout: Option<String>,
    pub automated: bool,
    pub level: Option<String>,
    pub require_ptt: bool,
    pub disable_rnnoise: bool,
    pub esports: bool,
    pub text_in_voice: bool,
    pub max_bitrate: Option<i64>,
    pub forum_tags: Vec<gryt_core::forum_tags::Tag>,
    pub answers: gryt_core::permissions::ChannelAnswers,
}

impl ServerState {
    pub fn apply_info(&mut self, info: &ServerInfo) {
        self.role = info.role.clone();
        self.permissions_known = info.permissions.is_some();
        self.permissions = info.permissions.clone().unwrap_or_default();
        self.catalogue = info.permission_catalogue.clone();
        self.roles = info.roles.clone();
        self.is_owner = info.is_owner;
        self.plugins = gryt_core::server_plugins::announced(&info.plugins);
    }

    pub fn apply_member_roles(&mut self, list: &[MemberRoles]) {
        if list.len() == 1 {
            let one = &list[0];
            self.member_roles.insert(one.server_user_id.clone(), one.held());
        } else {
            self.member_roles = list.iter().map(|r| (r.server_user_id.clone(), r.held())).collect();
        }
    }

    pub fn apply_roster(&mut self, roster: &Roster, live: &dyn Fn(&serde_json::Value) -> bool) {
        let (shown, held) = gryt_core::held_presence::hold_voice_presence(roster, &self.held_voice, live);
        self.roster = shown;
        self.held_voice = held;
    }

    pub fn apply_framing(&mut self, client_id: &str, x: f64, y: f64) {
        let user = self.roster.iter().find(|(id, _)| id == client_id).and_then(|(_, c)| c.get("serverUserId")?.as_str().map(str::to_string));
        if let Some(user) = user {
            self.framing.insert(user, (x, y));
        }
    }

    pub fn apply_channels(&mut self, cs: Vec<Channel>) {
        self.channels = cs
            .into_iter()
            .map(|c| ChannelRow {
                id: c.id,
                name: c.name,
                kind: c.kind,
                description: c.description.unwrap_or_default(),
                layout: c.layout,
                automated: c.automated,
                level: c.default_level,
                require_ptt: c.require_ptt,
                disable_rnnoise: c.disable_rnnoise,
                esports: c.esports,
                text_in_voice: c.text_in_voice,
                max_bitrate: c.max_bitrate,
                forum_tags: c.forum_tags,
                answers: gryt_core::permissions::ChannelAnswers { my_permissions: c.my_permissions, can_send: c.can_send, can_join: c.can_join },
            })
            .collect();
    }

    pub fn can(&self, permission: &str) -> bool {
        let held = self.permissions_known.then_some(self.permissions.as_slice());
        gryt_core::permissions::can(held, &self.catalogue, permission)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_without_a_list_allows_everything_and_an_empty_one_nothing() {
        let mut st = ServerState::default();
        let mut info = ServerInfo { role: "member".into(), ..Default::default() };
        st.apply_info(&info);
        assert!(!st.permissions_known);
        assert!(st.can("manage_messages"));
        info.permissions = Some(vec![]);
        info.permission_catalogue = vec!["manage_messages".into()];
        st.apply_info(&info);
        assert_eq!(st.role, "member");
        assert!(!st.can("manage_messages"));
    }

    #[test]
    fn one_member_patches_the_roles_and_a_list_replaces_them() {
        let roles = |id: &str, r: &[&str]| MemberRoles { server_user_id: id.into(), roles: Some(r.iter().map(|s| s.to_string()).collect()), ..Default::default() };
        let mut st = ServerState::default();
        st.apply_member_roles(&[roles("a", &["x"]), roles("b", &["y"])]);
        st.apply_member_roles(&[roles("a", &["z"])]);
        assert_eq!(st.member_roles["a"], vec!["z".to_string()]);
        assert_eq!(st.member_roles["b"], vec!["y".to_string()]);
        st.apply_member_roles(&[roles("c", &[]), roles("d", &[])]);
        assert!(!st.member_roles.contains_key("a"));
    }

    #[test]
    fn a_channel_list_replaces_the_last_and_keeps_its_answers() {
        let ch = |id: &str| -> Channel { serde_json::from_value(serde_json::json!({ "id": id, "name": id, "type": "text", "canSend": false })).unwrap() };
        let mut st = ServerState::default();
        st.apply_channels(vec![ch("a"), ch("b")]);
        st.apply_channels(vec![ch("c")]);
        assert_eq!(st.channels.len(), 1);
        assert_eq!(st.channels[0].id, "c");
        assert_eq!(st.channels[0].description, "");
        assert_eq!(st.channels[0].answers.can_send, Some(false));
    }

    #[test]
    fn framing_lands_on_the_member_behind_the_connection() {
        let mut st = ServerState::default();
        st.roster = vec![("sock1".into(), serde_json::json!({ "serverUserId": "u1" }))];
        st.apply_framing("sock1", 0.25, 0.75);
        st.apply_framing("nobody", 0.1, 0.1);
        assert_eq!(st.framing.len(), 1);
        assert_eq!(st.framing["u1"], (0.25, 0.75));
    }
}
