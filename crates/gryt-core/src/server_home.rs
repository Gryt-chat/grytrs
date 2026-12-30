use crate::lang::{Msg, msg, tr};
use crate::trf;

pub const INVITE: Msg = msg("Invite a friend");
pub const MEMBERS: Msg = msg("Members");
pub const MESSAGES: Msg = msg("Messages");
pub const ONLINE: Msg = msg("Online now");
pub const STORAGE: Msg = msg("Storage");
pub const NOT_COUNTED: Msg = msg("Not counted yet");
pub const NEEDS_YOU: Msg = msg("Needs you");
pub const NOTHING: Msg = msg("Nothing needs you right now.");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub title: String,
    pub line: &'static str,
    pub tab: &'static str,
    pub action: &'static str,
}

pub fn needs(waiting: usize, reports: usize) -> Vec<Need> {
    let mut out = Vec::new();
    if waiting > 0 {
        out.push(Need { title: trf!("{waiting} waiting to join", waiting), line: tr("Let them in from Members"), tab: "members", action: tr("Review") });
    }
    if reports > 0 {
        let noun = if reports == 1 { "report" } else { "reports" };
        out.push(Need { title: format!("{reports} open {noun}"), line: tr("In Moderation"), tab: "moderation", action: tr("Open") });
    }
    out
}

pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_list_only_what_is_waiting() {
        assert!(needs(0, 0).is_empty());
        let n = needs(2, 1);
        assert_eq!((n[0].title.as_str(), n[0].tab), ("2 waiting to join", "members"));
        assert_eq!((n[1].title.as_str(), n[1].tab, n[1].action), ("1 open report", "moderation", "Open"));
        assert_eq!(needs(0, 3)[0].title, "3 open reports");
    }

    #[test]
    fn counts_group_by_thousands() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1 000");
        assert_eq!(count(1234567), "1 234 567");
    }
}
