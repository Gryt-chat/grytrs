//! `groupMembersByRole` from `@gryt/core` (`src/members/groups.ts`): the
//! member list's headings. Online people by role, highest rank first, then
//! anyone whose role isn't known, then everyone offline.

pub const UNGROUPED: &str = "__ungrouped__";
pub const OFFLINE: &str = "__offline__";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<M> {
    pub key: String,
    pub title: String,
    pub color: Option<String>,
    pub members: Vec<M>,
}

pub struct RoleInfo<'a> {
    pub id: &'a str,
    pub rank: i64,
    pub name: &'a str,
    pub color: Option<&'a str>,
}

/// `localeCompare` at base sensitivity, as near as plain Rust gets: by the
/// lower-cased name.
fn by_name<M>(name: &impl Fn(&M) -> String) -> impl Fn(&M, &M) -> std::cmp::Ordering + '_ {
    move |a, b| name(a).to_lowercase().cmp(&name(b).to_lowercase())
}

pub fn group_by_role<M: Clone>(
    members: &[M],
    roles: &[RoleInfo],
    name: impl Fn(&M) -> String,
    role: impl Fn(&M) -> String,
    offline: impl Fn(&M) -> bool,
) -> Vec<Group<M>> {
    let mut by_rank: Vec<&RoleInfo> = roles.iter().collect();
    by_rank.sort_by(|a, b| b.rank.cmp(&a.rank));
    let mut gone = Vec::new();
    let mut present: Vec<(String, Vec<M>)> = Vec::new();
    for m in members {
        if offline(m) {
            gone.push(m.clone());
            continue;
        }
        let r = role(m);
        let key = if roles.iter().any(|x| x.id == r) { r } else { UNGROUPED.to_string() };
        match present.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(m.clone()),
            None => present.push((key, vec![m.clone()])),
        }
    }
    let take = |present: &mut Vec<(String, Vec<M>)>, key: &str| {
        present.iter().position(|(k, _)| k == key).map(|i| present.remove(i).1)
    };
    let mut out = Vec::new();
    for r in by_rank {
        if let Some(mut held) = take(&mut present, r.id) {
            held.sort_by(by_name(&name));
            let title = if r.name.is_empty() { r.id } else { r.name };
            out.push(Group { key: r.id.into(), title: title.into(), color: r.color.map(str::to_string), members: held });
        }
    }
    if let Some(mut rest) = take(&mut present, UNGROUPED) {
        rest.sort_by(by_name(&name));
        let title = if out.is_empty() { "Members" } else { "Everyone else" };
        out.push(Group { key: UNGROUPED.into(), title: title.into(), color: None, members: rest });
    }
    if !gone.is_empty() {
        gone.sort_by(by_name(&name));
        out.push(Group { key: OFFLINE.into(), title: "Offline".into(), color: None, members: gone });
    }
    out
}

/// `statusConfig` and `showStatusLine`: only In Voice and AFK get a line.
pub fn status_line(presence: &str) -> Option<&'static str> {
    match presence {
        "in_voice" => Some("In Voice"),
        "afk" => Some("AFK"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type M = (&'static str, &'static str, &'static str);

    fn group(members: &[M], roles: &[RoleInfo]) -> Vec<(String, Vec<&'static str>)> {
        group_by_role(members, roles, |m| m.0.to_string(), |m| m.1.to_string(), |m| m.2 == "offline")
            .into_iter()
            .map(|g| (g.title, g.members.iter().map(|m| m.0).collect()))
            .collect()
    }

    #[test]
    fn online_by_rank_then_the_rest_then_offline() {
        let roles = [
            RoleInfo { id: "member", rank: 1, name: "Member", color: None },
            RoleInfo { id: "owner", rank: 100, name: "Owner", color: Some("#f472b6") },
        ];
        let members: [M; 5] = [
            ("zed", "member", "online"),
            ("Sivert", "owner", "online"),
            ("anise", "member", "afk"),
            ("Kari", "ghost", "online"),
            ("bluebell", "member", "offline"),
        ];
        assert_eq!(
            group(&members, &roles),
            [
                ("Owner".to_string(), vec!["Sivert"]),
                ("Member".to_string(), vec!["anise", "zed"]),
                ("Everyone else".to_string(), vec!["Kari"]),
                ("Offline".to_string(), vec!["bluebell"]),
            ]
        );
    }

    #[test]
    fn with_no_role_groups_the_rest_are_members() {
        let members: [M; 2] = [("b", "", "online"), ("A", "", "online")];
        assert_eq!(group(&members, &[]), [("Members".to_string(), vec!["A", "b"])]);
        assert_eq!(status_line("in_voice"), Some("In Voice"));
        assert_eq!(status_line("online"), None);
    }
}
