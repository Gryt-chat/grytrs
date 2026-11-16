//! `actorName.ts`: who did this, in words.
//!
//! The server writes `plugin:<id>` when no member acted. Left alone the
//! "by …" clause goes missing, which reads as nobody (GRYT-938).

const PLUGIN_PREFIX: &str = "plugin:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Member,
    Plugin,
    /// Nobody is named. The server does some things itself and writes no
    /// actor, so "the server" is the honest reading.
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub kind: Kind,
    pub label: String,
    /// Set for a plugin only.
    pub plugin_id: Option<String>,
}

pub const THE_SERVER: &str = "the server";

/// `describeActor`. `actor_id` is the raw id as the server sends it, and
/// `nickname` is the name it resolved, when it resolved one.
pub fn describe(actor_id: Option<&str>, nickname: Option<&str>) -> Actor {
    let id = actor_id.unwrap_or_default().trim();

    if let Some(rest) = id.strip_prefix(PLUGIN_PREFIX) {
        let plugin_id = rest.trim();
        // A bare `plugin:` is not a plugin anybody can name. Reading it as
        // one would print "the  plugin", which looks like a rendering bug.
        if plugin_id.is_empty() {
            return server();
        }
        return Actor {
            kind: Kind::Plugin,
            label: format!("the {plugin_id} plugin"),
            plugin_id: Some(plugin_id.to_string()),
        };
    }

    // A nickname wins over an id, and a member with neither is still named
    // as one. Only an actor the server left empty is the server.
    let name = nickname.unwrap_or_default().trim();
    if !name.is_empty() {
        return member(name);
    }
    if !id.is_empty() {
        return member(id);
    }
    server()
}

fn member(label: &str) -> Actor {
    Actor { kind: Kind::Member, label: label.to_string(), plugin_id: None }
}

fn server() -> Actor {
    Actor { kind: Kind::Server, label: THE_SERVER.to_string(), plugin_id: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nickname_wins_over_an_id() {
        let a = describe(Some("u-1"), Some("Sivert"));
        assert_eq!(a.kind, Kind::Member);
        assert_eq!(a.label, "Sivert");
    }

    #[test]
    fn a_member_with_no_nickname_is_named_by_id() {
        let a = describe(Some("u-1"), None);
        assert_eq!(a.kind, Kind::Member);
        assert_eq!(a.label, "u-1");
        // Whitespace is not a name.
        assert_eq!(describe(Some("u-1"), Some("   ")).label, "u-1");
    }

    #[test]
    fn a_plugin_is_named_as_one() {
        let a = describe(Some("plugin:welcome"), None);
        assert_eq!(a.kind, Kind::Plugin);
        assert_eq!(a.label, "the welcome plugin");
        assert_eq!(a.plugin_id.as_deref(), Some("welcome"));
    }

    #[test]
    fn a_bare_plugin_prefix_is_the_server() {
        // Reading it as a plugin prints "the  plugin", which looks broken.
        for id in ["plugin:", "plugin:   "] {
            let a = describe(Some(id), None);
            assert_eq!(a.kind, Kind::Server, "{id}");
            assert_eq!(a.label, THE_SERVER);
            assert!(a.plugin_id.is_none());
        }
    }

    #[test]
    fn a_plugin_keeps_its_name_over_a_nickname() {
        // The prefix is checked first, so a resolved nickname does not
        // turn a plugin into a member.
        let a = describe(Some("plugin:welcome"), Some("Sivert"));
        assert_eq!(a.kind, Kind::Plugin);
        assert_eq!(a.label, "the welcome plugin");
    }

    #[test]
    fn nothing_at_all_is_the_server() {
        for id in [None, Some(""), Some("   ")] {
            let a = describe(id, None);
            assert_eq!(a.kind, Kind::Server);
            assert_eq!(a.label, THE_SERVER);
        }
    }
}
