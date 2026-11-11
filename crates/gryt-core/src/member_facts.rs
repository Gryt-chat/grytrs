//! `lib/memberFacts.ts`: the few things every surface showing a member has
//! to answer the same way.
//!
//! Each had two or three copies before, which is how the hover card and the
//! list drift.

/// The ranks the built-in roles ship with, for a server that has not told
/// us otherwise — one predating editable roles, or a menu with no known
/// host.
pub fn built_in_rank(role_id: &str) -> Option<i64> {
    match role_id {
        "owner" => Some(100),
        "admin" => Some(80),
        "mod" => Some(60),
        "member" => Some(40),
        "guest" => Some(10),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleSummary {
    pub id: String,
    pub name: String,
    pub rank: i64,
}

/// Who may act on whom. Rank decides that; permissions decide what the
/// action is. They used to be one question asked of a four-rung ladder.
///
/// A role nobody has heard of ranks below everything, so an unknown role
/// cannot act on anybody.
pub fn rank_of(roles: &[RoleSummary], role_id: Option<&str>) -> i64 {
    let Some(id) = role_id else {
        return -1;
    };
    roles
        .iter()
        .find(|r| r.id == id)
        .map(|r| r.rank)
        .or_else(|| built_in_rank(id))
        .unwrap_or(-1)
}

pub fn outranks(roles: &[RoleSummary], mine: Option<&str>, theirs: Option<&str>) -> bool {
    match (mine, theirs) {
        (Some(mine), Some(theirs)) => rank_of(roles, Some(mine)) > rank_of(roles, Some(theirs)),
        _ => false,
    }
}

/// What is behind a member: an account, a key on one device, or a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Account,
    Local,
    Bot,
}

impl Tier {
    pub fn parse(v: &str) -> Option<Tier> {
        match v {
            "account" => Some(Tier::Account),
            "local" => Some(Tier::Local),
            "bot" => Some(Tier::Bot),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tier::Account => "Gryt account",
            Tier::Local => "No account",
            Tier::Bot => "Bot",
        }
    }

    /// Amber marks "no account" and nothing else, so it stays worth
    /// noticing. An account and a bot are both ordinary.
    pub fn amber(self) -> bool {
        self == Tier::Local
    }
}

/// `describeRenames` in `MemberIdentityCard`: how often and when, never what the name was.
/// `date` is the card's `toLocaleDateString` for a time over 30 days back.
pub fn describe_renames(count: Option<i64>, at: Option<&str>, now_ms: i64, date: &dyn Fn(i64) -> String) -> Option<String> {
    let count = count.filter(|c| *c >= 1)?;
    let times = if count == 1 { "Renamed once".to_string() } else { format!("Renamed {count} times") };
    let Some(when) = at.and_then(crate::protocol::iso_to_ms) else { return Some(times) };
    let minutes = (now_ms - when).div_euclid(60_000);
    if minutes < 60 {
        return Some(format!("{times}, last just now"));
    }
    let hours = minutes / 60;
    if hours < 24 {
        return Some(format!("{times}, last {hours} hour{} ago", if hours == 1 { "" } else { "s" }));
    }
    let days = hours / 24;
    if days < 30 {
        return Some(format!("{times}, last {days} day{} ago", if days == 1 { "" } else { "s" }));
    }
    Some(format!("{times}, last {}", date(when)))
}

/// Ban lengths, as minutes. `None` is permanent, which is what the server
/// stores as a null expiry, so the two agree without the client knowing the
/// encoding.
pub const BAN_DURATIONS: &[(&str, &str, Option<i64>)] = &[
    ("1h", "1 hour", Some(60)),
    ("1d", "1 day", Some(1440)),
    ("7d", "7 days", Some(10080)),
    ("30d", "30 days", Some(43200)),
    ("permanent", "Permanent", None),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str, name: &str, rank: i64) -> RoleSummary {
        RoleSummary { id: id.into(), name: name.into(), rank }
    }

    #[test]
    fn a_server_that_defined_its_own_rank_overrides_the_built_in_one() {
        let roles = vec![role("mod", "Moderator", 95)];
        assert_eq!(rank_of(&roles, Some("mod")), 95);
        // Not the built-in 60.
        assert_eq!(built_in_rank("mod"), Some(60));
    }

    #[test]
    fn a_server_that_said_nothing_falls_back_to_the_built_in_ladder() {
        assert_eq!(rank_of(&[], Some("owner")), 100);
        assert_eq!(rank_of(&[], Some("admin")), 80);
        assert_eq!(rank_of(&[], Some("mod")), 60);
        assert_eq!(rank_of(&[], Some("member")), 40);
        assert_eq!(rank_of(&[], Some("guest")), 10);
    }

    #[test]
    fn a_role_nobody_has_heard_of_ranks_below_everything() {
        assert_eq!(rank_of(&[], Some("custom")), -1);
        assert_eq!(rank_of(&[], None), -1);
        // So it cannot act on even a guest.
        assert!(!outranks(&[], Some("custom"), Some("guest")));
    }

    #[test]
    fn equal_rank_does_not_outrank() {
        assert!(outranks(&[], Some("admin"), Some("mod")));
        assert!(!outranks(&[], Some("mod"), Some("admin")));
        // Two moderators cannot act on each other.
        assert!(!outranks(&[], Some("mod"), Some("mod")));
    }

    #[test]
    fn nobody_outranks_somebody_whose_role_is_unknown_either_way() {
        assert!(!outranks(&[], None, Some("guest")));
        assert!(!outranks(&[], Some("owner"), None));
        assert!(!outranks(&[], None, None));
    }

    #[test]
    fn amber_marks_no_account_and_nothing_else() {
        assert!(Tier::Local.amber());
        assert!(!Tier::Account.amber());
        assert!(!Tier::Bot.amber());
        assert_eq!(Tier::Local.label(), "No account");
    }

    #[test]
    fn an_unknown_tier_has_no_chip_rather_than_a_wrong_one() {
        assert_eq!(Tier::parse("account"), Some(Tier::Account));
        assert_eq!(Tier::parse("local"), Some(Tier::Local));
        assert_eq!(Tier::parse("bot"), Some(Tier::Bot));
        assert_eq!(Tier::parse("something-new"), None);
        assert_eq!(Tier::parse(""), None);
    }

    #[test]
    fn permanent_is_the_one_ban_with_no_minutes() {
        let permanent: Vec<_> =
            BAN_DURATIONS.iter().filter(|(_, _, m)| m.is_none()).collect();
        assert_eq!(permanent.len(), 1);
        assert_eq!(permanent[0].0, "permanent");
        // The rest run shortest first.
        let minutes: Vec<i64> =
            BAN_DURATIONS.iter().filter_map(|(_, _, m)| *m).collect();
        let mut sorted = minutes.clone();
        sorted.sort_unstable();
        assert_eq!(minutes, sorted);
    }
}
