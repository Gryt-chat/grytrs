pub const SECURITY_DOC_PLAINTEXT: &str =
    "https://docs.gryt.chat/docs/about/security#direct-messages-are-not-private-from-the-server";
pub const SECURITY_DOC_SEALED: &str = "https://docs.gryt.chat/docs/about/security";

pub const READ_MORE: &str = "Read more";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Decision {
    Seal,
    Plaintext,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    Changed,
    Unusable,
    NoKey,
}

pub fn plaintext_reason(decision: Decision, blocked_by: &[Blocked]) -> Option<&'static str> {
    if decision != Decision::Plaintext {
        return None;
    }
    for (kind, line) in [
        (Blocked::Changed, "Somebody here changed their key."),
        (Blocked::Unusable, "Somebody here has a key this app can\u{2019}t use."),
        (Blocked::NoKey, "Somebody here hasn\u{2019}t set up a key yet."),
    ] {
        if blocked_by.contains(&kind) {
            return Some(line);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    OneWay,
    Sealed,
    Plaintext,
}

pub fn shape(decision: Decision, peer_in_clear: Option<&str>) -> Shape {
    let sealed = decision == Decision::Seal;
    match (sealed, peer_in_clear.map(str::trim).filter(|p| !p.is_empty())) {
        (true, Some(_)) => Shape::OneWay,
        (true, None) => Shape::Sealed,
        (false, _) => Shape::Plaintext,
    }
}

pub fn notice(shape: Shape, peer_in_clear: Option<&str>, reason: Option<&str>) -> String {
    match shape {
        Shape::OneWay => format!(
            "You are encrypting, {} isn\u{2019}t. Whoever runs this server can\u{2019}t read what you send, and can read what they send.",
            peer_in_clear.unwrap_or_default()
        ),
        Shape::Sealed => {
            "This conversation is encrypted. Whoever runs this server can\u{2019}t read it.".into()
        }
        Shape::Plaintext => {
            let base = "This conversation isn\u{2019}t encrypted. Whoever runs this server can read it.";
            match reason {
                Some(r) => format!("{base} {r}"),
                None => base.into(),
            }
        }
    }
}

pub fn shield_is_checked(shape: Shape) -> bool {
    shape == Shape::Sealed
}

pub fn doc_link(shape: Shape) -> &'static str {
    if shape == Shape::Sealed {
        SECURITY_DOC_SEALED
    } else {
        SECURITY_DOC_PLAINTEXT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    SetUp,
    None,
}

pub fn servers_have(names: &[String]) -> String {
    match names.len() {
        0 => "This server has".into(),
        1 => format!("{} has", names[0]),
        2 => format!("{} and {} have", names[0], names[1]),
        n => format!(
            "{}, {} and {} more server{} have",
            names[0],
            names[1],
            n - 2,
            if n > 3 { "s" } else { "" }
        ),
    }
}

pub fn warning_body(fix: Fix, server_names: &[String]) -> String {
    let who = servers_have(server_names);
    match fix {
        Fix::SetUp => format!(
            "{who} a different key for you than this device has. Approve this device from one that has your key, and they\u{2019}ll match."
        ),
        Fix::None => format!(
            "{who} a message key this device didn\u{2019}t publish. If you haven\u{2019}t signed in on another device, treat direct messages there as readable by the server."
        ),
    }
}

pub const DISMISS: &str = "Dismiss";
pub const NEVER_AGAIN: &str = "Don\u{2019}t warn me again";

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn keys_still_being_fetched_read_as_unencrypted() {
        assert_eq!(shape(Decision::Unknown, None), Shape::Plaintext);
        assert!(!shield_is_checked(shape(Decision::Unknown, None)));
        assert_eq!(doc_link(shape(Decision::Unknown, None)), SECURITY_DOC_PLAINTEXT);
    }

    #[test]
    fn one_way_is_sealed_with_somebody_sending_in_the_clear() {
        assert_eq!(shape(Decision::Seal, Some("Kari")), Shape::OneWay);
        assert_eq!(shape(Decision::Seal, None), Shape::Sealed);
        assert_eq!(shape(Decision::Seal, Some("")), Shape::Sealed);
        assert_eq!(shape(Decision::Plaintext, Some("Kari")), Shape::Plaintext);
    }

    #[test]
    fn only_a_fully_sealed_conversation_gets_the_checked_shield() {
        assert!(shield_is_checked(Shape::Sealed));
        assert!(!shield_is_checked(Shape::OneWay));
        assert!(!shield_is_checked(Shape::Plaintext));
    }

    #[test]
    fn one_way_links_to_the_plaintext_anchor_despite_being_sealed() {
        assert_eq!(doc_link(Shape::OneWay), SECURITY_DOC_PLAINTEXT);
        assert_eq!(doc_link(Shape::Sealed), SECURITY_DOC_SEALED);
    }

    #[test]
    fn the_one_way_sentence_says_which_way_round_it_is() {
        assert_eq!(
            notice(Shape::OneWay, Some("Kari"), None),
            "You are encrypting, Kari isn\u{2019}t. Whoever runs this server can\u{2019}t read what you send, and can read what they send."
        );
    }

    #[test]
    fn a_reason_is_appended_only_to_the_plaintext_sentence() {
        let reason = Some("Somebody here changed their key.");
        assert!(notice(Shape::Plaintext, None, reason).ends_with("changed their key."));
        assert_eq!(notice(Shape::Sealed, None, reason), notice(Shape::Sealed, None, None));
    }

    #[test]
    fn a_changed_key_is_named_ahead_of_a_missing_one() {
        let all = [Blocked::NoKey, Blocked::Unusable, Blocked::Changed];
        assert_eq!(
            plaintext_reason(Decision::Plaintext, &all),
            Some("Somebody here changed their key.")
        );
        assert_eq!(
            plaintext_reason(Decision::Plaintext, &[Blocked::NoKey, Blocked::Unusable]),
            Some("Somebody here has a key this app can\u{2019}t use.")
        );
        assert_eq!(
            plaintext_reason(Decision::Plaintext, &[Blocked::NoKey]),
            Some("Somebody here hasn\u{2019}t set up a key yet.")
        );
    }

    #[test]
    fn a_sealed_conversation_has_no_reason_to_give() {
        assert_eq!(plaintext_reason(Decision::Seal, &[Blocked::Changed]), None);
        assert_eq!(plaintext_reason(Decision::Unknown, &[Blocked::Changed]), None);
        assert_eq!(plaintext_reason(Decision::Plaintext, &[]), None);
    }

    #[test]
    fn the_server_list_counts_and_pluralises() {
        assert_eq!(servers_have(&names(&[])), "This server has");
        assert_eq!(servers_have(&names(&["Gryt Chat"])), "Gryt Chat has");
        assert_eq!(
            servers_have(&names(&["Gryt Chat", "Home"])),
            "Gryt Chat and Home have"
        );
        assert_eq!(
            servers_have(&names(&["Gryt Chat", "Home", "Work"])),
            "Gryt Chat, Home and 1 more server have"
        );
        assert_eq!(
            servers_have(&names(&["Gryt Chat", "Home", "Work", "Lab"])),
            "Gryt Chat, Home and 2 more servers have"
        );
    }

    #[test]
    fn the_two_warnings_say_different_things_to_do() {
        let one = names(&["Gryt Chat"]);
        assert!(warning_body(Fix::SetUp, &one).contains("Approve this device"));
        assert!(warning_body(Fix::None, &one).contains("treat direct messages there as readable"));
        assert!(warning_body(Fix::SetUp, &one).starts_with("Gryt Chat has"));
        assert!(warning_body(Fix::None, &one).starts_with("Gryt Chat has"));
    }
}
