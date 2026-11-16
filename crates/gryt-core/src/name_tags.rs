//! `packages/lib/nameTags.ts`, byte for byte the same in the client and in
//! mobile. GRYT-1674: two members called Gold, and nothing on screen to tell
//! them apart.

use std::collections::HashMap;

pub struct Taggable {
    pub server_user_id: String,
    pub nickname: String,
    /// When they first joined this server. Who was here first is `#1`. An
    /// older server sends no date, and those go last in a stable order.
    pub joined_ms: Option<i64>,
}

/// Names compared the way a reader compares them: case and edge spaces do not
/// count.
fn key(nickname: &str) -> String {
    nickname.trim().to_lowercase()
}

/// `#1`, `#2`… in join order for every member whose name somebody else here
/// also uses, by server user id. A member with a name of their own gets none.
pub fn name_tags(members: &[Taggable]) -> HashMap<String, String> {
    let mut by_name: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, member) in members.iter().enumerate() {
        let k = key(&member.nickname);
        if k.is_empty() {
            continue;
        }
        match by_name.iter_mut().find(|(name, _)| *name == k) {
            Some((_, list)) => list.push(i),
            None => by_name.push((k, vec![i])),
        }
    }

    let mut tags = HashMap::new();
    for (_, mut list) in by_name {
        if list.len() < 2 {
            continue;
        }
        list.sort_by(|a, b| {
            let (a, b) = (&members[*a], &members[*b]);
            // No date sorts after one, which `Infinity` does in the original.
            let at = a.joined_ms.unwrap_or(i64::MAX);
            let bt = b.joined_ms.unwrap_or(i64::MAX);
            at.cmp(&bt).then_with(|| a.server_user_id.cmp(&b.server_user_id))
        });
        for (n, i) in list.into_iter().enumerate() {
            tags.insert(members[i].server_user_id.clone(), format!("#{}", n + 1));
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, name: &str, joined: Option<i64>) -> Taggable {
        Taggable {
            server_user_id: id.into(),
            nickname: name.into(),
            joined_ms: joined,
        }
    }

    #[test]
    fn a_name_of_your_own_gets_no_tag() {
        let tags = name_tags(&[m("a", "Sivert", None), m("b", "Gold", None)]);
        assert!(tags.is_empty());
    }

    #[test]
    fn whoever_joined_first_is_one() {
        let tags = name_tags(&[m("b", "Gold", Some(200)), m("a", "Gold", Some(100))]);
        assert_eq!(tags["a"], "#1");
        assert_eq!(tags["b"], "#2");
    }

    #[test]
    fn case_and_edge_spaces_do_not_count() {
        let tags = name_tags(&[m("a", "gold", Some(1)), m("b", "  Gold ", Some(2))]);
        assert_eq!(tags.len(), 2);
    }

    #[test]
    fn a_member_with_no_date_goes_last_in_a_stable_order() {
        let tags = name_tags(&[
            m("z", "Gold", None),
            m("a", "Gold", None),
            m("dated", "Gold", Some(5)),
        ]);
        assert_eq!(tags["dated"], "#1");
        assert_eq!(tags["a"], "#2");
        assert_eq!(tags["z"], "#3");
    }

    #[test]
    fn an_empty_name_is_skipped() {
        let tags = name_tags(&[m("a", "", None), m("b", "   ", None)]);
        assert!(tags.is_empty());
    }
}

/// What the number after a name means, as `NameTag`'s tooltip says.
pub const TAG_TIP: &str = "Someone else here uses this name too. #1 joined first, #2 after them, and so on.";
