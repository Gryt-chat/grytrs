use gryt_core::protocol::{Role, ServerInfo};
use gryt_core::server_plugins::Announced;

/// What one server has told this client about itself, kept with no UI.
#[derive(Debug, Default, Clone)]
pub struct ServerState {
    pub role: String,
    /// What this role may do here, as the server spells it. Needed by name
    /// rather than counted, because `manage_messages` decides whether pin and
    /// delete show on somebody else's message.
    pub permissions: Vec<String>,
    /// `useServerPermissions().known`: false when the server sent no list at
    /// all, which a server older than permissions does. Not the same as empty.
    pub permissions_known: bool,
    /// `permission_catalogue`: empty from a server older than it.
    pub catalogue: Vec<String>,
    /// `server_info.roles`, which is where the matrix gets its columns.
    pub roles: Vec<Role>,
    pub is_owner: bool,
    /// What `server:details` says this server runs.
    pub plugins: Vec<Announced>,
}

impl ServerState {
    /// The join's `server:details`, and every update after it.
    pub fn apply_info(&mut self, info: &ServerInfo) {
        self.role = info.role.clone();
        self.permissions_known = info.permissions.is_some();
        self.permissions = info.permissions.clone().unwrap_or_default();
        self.catalogue = info.permission_catalogue.clone();
        self.roles = info.roles.clone();
        self.is_owner = info.is_owner;
        self.plugins = gryt_core::server_plugins::announced(&info.plugins);
    }

    /// `useServerPermissions().can`.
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
}
