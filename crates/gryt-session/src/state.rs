use std::collections::HashMap;

use gryt_core::held_presence::{HeldPresence, Roster};
use gryt_core::protocol::{MemberRoles, PublicClient, Role, ServerInfo};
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
    fn framing_lands_on_the_member_behind_the_connection() {
        let mut st = ServerState::default();
        st.roster = vec![("sock1".into(), serde_json::json!({ "serverUserId": "u1" }))];
        st.apply_framing("sock1", 0.25, 0.75);
        st.apply_framing("nobody", 0.1, 0.1);
        assert_eq!(st.framing.len(), 1);
        assert_eq!(st.framing["u1"], (0.25, 0.75));
    }
}
