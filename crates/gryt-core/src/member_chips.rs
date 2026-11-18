//! `MemberIdentityCard`'s chips: every role a member holds, then "No account" when that's what they are.

use crate::protocol::Role;

/// `rolePills`: each role but the two joiner defaults, by the name the server gives it, or its id.
/// `roles` absent is an older server, which sends only `role`.
pub fn role_pills(roles: Option<&[String]>, role: &str, summaries: &[Role]) -> Vec<(String, String)> {
    let held: Vec<&str> = match roles {
        Some(list) => list.iter().map(String::as_str).collect(),
        None if !role.is_empty() => vec![role],
        None => Vec::new(),
    };
    held.into_iter()
        .filter(|r| !r.is_empty() && *r != "member" && *r != "guest")
        .map(|r| {
            let name = summaries.iter().find(|s| s.id == r).map(|s| s.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| r.to_string());
            (r.to_string(), name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str, name: &str) -> Role {
        serde_json::from_value(serde_json::json!({ "id": id, "name": name })).expect("role")
    }

    #[test]
    fn roles_but_the_joiner_defaults_named_as_the_server_names_them() {
        let summaries = [role("admin", "Admin"), role("r1", "Moderators")];
        let roles = ["admin".to_string(), "r1".to_string(), "member".to_string(), "x9".to_string()];
        let pills: Vec<String> = role_pills(Some(&roles), "admin", &summaries).into_iter().map(|(_, n)| n).collect();
        assert_eq!(pills, ["Admin", "Moderators", "x9"]);
        assert!(role_pills(Some(&[]), "admin", &summaries).is_empty(), "an empty list is the answer");
        assert_eq!(role_pills(None, "admin", &summaries), [("admin".to_string(), "Admin".to_string())]);
        assert!(role_pills(None, "guest", &summaries).is_empty());
    }
}
