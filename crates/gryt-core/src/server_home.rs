//! `ServerHomeTab.tsx`: the first screen of server settings. What the server
//! is, how full, and what needs the owner.

pub const INVITE: &str = "Invite a friend";
pub const MEMBERS: &str = "Members";
pub const MESSAGES: &str = "Messages";
pub const ONLINE: &str = "Online now";
pub const STORAGE: &str = "Storage";
pub const NOT_COUNTED: &str = "Not counted yet";
pub const NEEDS_YOU: &str = "Needs you";
pub const NOTHING: &str = "Nothing needs you right now.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub title: String,
    pub line: &'static str,
    pub tab: &'static str,
    pub action: &'static str,
}

/// People waiting to join, then open reports. Neither shows at zero.
pub fn needs(waiting: usize, reports: usize) -> Vec<Need> {
    let mut out = Vec::new();
    if waiting > 0 {
        out.push(Need { title: format!("{waiting} waiting to join"), line: "Let them in from Members", tab: "members", action: "Review" });
    }
    if reports > 0 {
        let noun = if reports == 1 { "report" } else { "reports" };
        out.push(Need { title: format!("{reports} open {noun}"), line: "In Moderation", tab: "moderation", action: "Open" });
    }
    out
}

/// `toLocaleString("en-GB")` with the commas as spaces: `12 345`.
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
