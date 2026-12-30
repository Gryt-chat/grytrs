use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    Denied,
}

impl Status {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "pending" => Status::Pending,
            "approved" => Status::Approved,
            _ => Status::Denied,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::Denied => "denied",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Policy {
    Request,
    #[default]
    Disabled,
}

impl Policy {
    pub fn parse(raw: &str) -> Self {
        if raw == "request" { Policy::Request } else { Policy::Disabled }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Policy::Request => "request",
            Policy::Disabled => "disabled",
        }
    }

    pub fn is_on(self) -> bool {
        matches!(self, Policy::Request)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    Pending,
    WantsMore,
    Settled,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bot {
    pub registration_id: String,
    pub more: Vec<String>,
}

pub fn is_waiting(status: Status, more: &[String]) -> bool {
    status == Status::Pending || (status == Status::Approved && !more.is_empty())
}

pub fn places(status: Status, more: &[String]) -> Vec<Where> {
    let mut out = Vec::new();
    if status == Status::Pending {
        out.push(Where::Pending);
    }
    if status == Status::Approved && !more.is_empty() {
        out.push(Where::WantsMore);
    }
    if status != Status::Pending {
        out.push(Where::Settled);
    }
    out
}

pub fn seed(
    held: Option<&BTreeSet<String>>,
    status: Status,
    requested: &[String],
    more: &[String],
) -> Option<BTreeSet<String>> {
    if held.is_some() {
        return None;
    }
    match status {
        Status::Pending => Some(requested.iter().cloned().collect()),
        Status::Approved if !more.is_empty() => Some(more.iter().cloned().collect()),
        _ => None,
    }
}

pub fn approve_pending(chosen: &BTreeSet<String>) -> Vec<String> {
    chosen.iter().cloned().collect()
}

pub fn approve_more(granted: &[String], more: &[String], chosen: &BTreeSet<String>) -> Vec<String> {
    let mut out = granted.to_vec();
    out.extend(more.iter().filter(|p| chosen.contains(*p)).cloned());
    out
}

pub fn asking_for(count: usize) -> String {
    trn!(
        count,
        "It is asking for {count} permission. Untick anything you would rather it did not have \u{2014} you cannot add to this list.",
        "It is asking for {count} permissions. Untick anything you would rather it did not have \u{2014} you cannot add to this list."
    )
}

pub fn settled_state(status: Status, awaiting_claim: bool) -> String {
    let answer = if status == Status::Approved {
        tr("\u{b7} allowed")
    } else {
        tr("\u{b7} turned away")
    };
    if awaiting_claim {
        trf!("{answer} \u{b7} waiting to be deployed", answer)
    } else {
        answer.to_string()
    }
}

pub const ID_SHOWN: usize = 12;

pub fn short_id(bot_id: Option<&str>) -> Option<String> {
    let id = bot_id?;
    if id.is_empty() {
        return None;
    }
    let head: String = id.chars().take(ID_SHOWN).collect();
    Some(format!("{head}\u{2026} \u{b7} "))
}

pub fn settled_when(knocked: &str, status: Status, decided: Option<&str>) -> String {
    let mut out = format!("knocked {knocked}");
    if let Some(decided) = decided.filter(|d| !d.is_empty()) {
        let word = if status == Status::Approved { "allowed" } else { "turned away" };
        out.push_str(&format!(" \u{b7} {word} {decided}"));
    }
    out
}

pub fn granted_line(granted: &[String]) -> String {
    if granted.is_empty() {
        return tr(CAN_DO_NOTHING).to_string();
    }
    granted
        .iter()
        .map(|p| crate::permission_labels::label_for(p).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

pub const MAX_NICKNAME: usize = 32;

pub fn can_create(nickname: &str, busy: bool) -> bool {
    !busy && !nickname.trim().is_empty()
}

pub const LOADING: Msg = msg("Loading bots\u{2026}");
pub const INTRO: Msg = msg("A bot is a member like any other \u{2014} it holds only what you give it, and it can never give itself more. If it asks for more later, it keeps what it has and the new ask waits here for you, so a bot that has been tampered with can ask but can't take.");
pub const POLICY_TITLE: Msg = msg("Let bots ask to join");
pub const POLICY_BODY: Msg = msg("With this on, a bot that knows the address can leave a request here. It is admitted by nothing \u{2014} it waits until you answer. Turn it off and the only way in is a token you hand out yourself.");
pub const WAITING_TITLE: Msg = msg("Waiting for an answer");
pub const WAITING_BODY: Msg =
    msg("Bots that turned up and asked to join. They can do nothing until you say so.");
pub const NOTHING_WAITING: Msg = msg("Nothing waiting.");
pub const NOTHING_AT_ALL: Msg = msg("Nothing at all. It only wants to be here.");
pub const AHEAD_TITLE: Msg = msg("Set one up in advance");
pub const AHEAD_BODY: Msg = msg("For a bot that has to start on its own \u{2014} in a compose file, or from CI. Decide what it may do now, and hand the token to whoever deploys it.");
pub const NAME_LABEL: Msg = msg("What should it be called?");
pub const NAME_PLACEHOLDER: Msg = msg("Deploybot");
pub const CREATE: Msg = msg("Create token");
pub const ANSWERED: Msg = msg("Answered");
pub const NO_BOTS: Msg = msg("No bots yet.");
pub const CAN_DO_NOTHING: Msg = msg("Can do nothing");
pub const DECLINE: Msg = msg("Decline");
pub const APPROVE: Msg = msg("Approve");
pub const WANTS_MORE: &str = " wants new permissions";

pub const TOKEN_READY: Msg = msg(" is ready to be deployed");
pub const TOKEN_BODY_BEFORE: Msg =
    msg("This is the only time you will see this token. Put it in the container\u{2019}s environment as ");
pub const TOKEN_ENV: &str = "GRYT_BOT_TOKEN";
pub const TOKEN_BODY_AFTER: &str =
    ". The first bot to use it becomes this registration; after that it stops working.";
pub const TOKEN_DISMISS: Msg = msg("I have it");
pub const COPIED: Msg = msg("Copied");
pub const COPY_FAILED: Msg = msg("Could not copy");

pub fn token_body() -> String {
    format!("{}{TOKEN_ENV}{TOKEN_BODY_AFTER}", tr(TOKEN_BODY_BEFORE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_bot_is_waiting_when_pending_or_asking_for_more() {
        assert!(is_waiting(Status::Pending, &[]));
        assert!(is_waiting(Status::Approved, &strings(&["x"])));
        assert!(!is_waiting(Status::Approved, &[]));
        assert!(!is_waiting(Status::Denied, &strings(&["x"])));
    }

    #[test]
    fn anything_that_is_not_pending_or_approved_is_a_refusal() {
        assert_eq!(Status::parse("pending"), Status::Pending);
        assert_eq!(Status::parse("approved"), Status::Approved);
        assert_eq!(Status::parse("denied"), Status::Denied);
        assert_eq!(Status::parse(""), Status::Denied);
        assert_eq!(Status::parse("Approved"), Status::Denied);
    }

    #[test]
    fn only_the_exact_word_opens_the_door() {
        assert!(Policy::parse("request").is_on());
        assert!(!Policy::parse("disabled").is_on());
        assert!(!Policy::parse("").is_on());
        assert!(!Policy::parse("Request").is_on());
    }

    #[test]
    fn a_bot_asking_for_more_is_drawn_twice() {
        let more = strings(&["ban_members"]);
        assert_eq!(
            places(Status::Approved, &more),
            vec![Where::WantsMore, Where::Settled]
        );
        assert_eq!(places(Status::Approved, &[]), vec![Where::Settled]);
        assert_eq!(places(Status::Pending, &[]), vec![Where::Pending]);
        assert_eq!(places(Status::Denied, &[]), vec![Where::Settled]);
    }

    #[test]
    fn everything_a_pending_bot_asked_for_starts_ticked() {
        let requested = strings(&["send_messages", "attach_files"]);
        assert_eq!(
            seed(None, Status::Pending, &requested, &[]),
            Some(set(&["attach_files", "send_messages"]))
        );
    }

    #[test]
    fn an_approved_bot_seeds_only_what_it_is_newly_asking_for() {
        let granted = strings(&["send_messages"]);
        let more = strings(&["ban_members"]);
        assert_eq!(
            seed(None, Status::Approved, &granted, &more),
            Some(set(&["ban_members"]))
        );
        assert_eq!(seed(None, Status::Approved, &granted, &[]), None);
        assert_eq!(seed(None, Status::Denied, &granted, &[]), None);
    }

    #[test]
    fn a_registration_already_in_the_map_is_left_alone() {
        let held = set(&["send_messages"]);
        let requested = strings(&["send_messages", "ban_members"]);
        assert_eq!(seed(Some(&held), Status::Pending, &requested, &[]), None);
    }

    #[test]
    fn approving_a_pending_bot_sends_what_is_still_ticked() {
        assert_eq!(
            approve_pending(&set(&["send_messages"])),
            strings(&["send_messages"])
        );
        assert!(approve_pending(&BTreeSet::new()).is_empty());
    }

    #[test]
    fn approving_more_keeps_what_the_bot_already_holds() {
        let granted = strings(&["send_messages", "attach_files"]);
        let more = strings(&["ban_members", "kick_members"]);
        let chosen = set(&["ban_members"]);
        assert_eq!(
            approve_more(&granted, &more, &chosen),
            strings(&["send_messages", "attach_files", "ban_members"])
        );
        assert_eq!(
            approve_more(&granted, &more, &BTreeSet::new()),
            strings(&["send_messages", "attach_files"])
        );
    }

    #[test]
    fn approving_more_keeps_the_new_asks_own_order() {
        let granted = strings(&["send_messages"]);
        let more = strings(&["ban_members", "kick_members"]);
        let chosen = set(&["kick_members", "ban_members"]);
        assert_eq!(
            approve_more(&granted, &more, &chosen),
            strings(&["send_messages", "ban_members", "kick_members"])
        );
    }

    #[test]
    fn one_permission_is_singular() {
        assert!(asking_for(1).starts_with("It is asking for 1 permission."));
        assert!(asking_for(3).starts_with("It is asking for 3 permissions."));
        assert!(asking_for(0).starts_with("It is asking for 0 permissions."));
    }

    #[test]
    fn a_settled_bot_says_which_way_it_went() {
        assert_eq!(settled_state(Status::Approved, false), "\u{b7} allowed");
        assert_eq!(settled_state(Status::Denied, false), "\u{b7} turned away");
        assert_eq!(
            settled_state(Status::Approved, true),
            "\u{b7} allowed \u{b7} waiting to be deployed"
        );
    }

    #[test]
    fn a_bot_id_is_cut_to_twelve() {
        assert_eq!(
            short_id(Some("0123456789abcdefghij")).as_deref(),
            Some("0123456789ab\u{2026} \u{b7} ")
        );
        assert_eq!(short_id(None), None);
        assert_eq!(short_id(Some("")), None);
        assert_eq!(short_id(Some("abc")).as_deref(), Some("abc\u{2026} \u{b7} "));
    }

    #[test]
    fn the_settled_line_only_says_what_happened_once_it_has() {
        assert_eq!(
            settled_when("9 Nov 2026, 08:12", Status::Approved, None),
            "knocked 9 Nov 2026, 08:12"
        );
        assert_eq!(
            settled_when("9 Nov", Status::Approved, Some("10 Nov")),
            "knocked 9 Nov \u{b7} allowed 10 Nov"
        );
        assert_eq!(
            settled_when("9 Nov", Status::Denied, Some("10 Nov")),
            "knocked 9 Nov \u{b7} turned away 10 Nov"
        );
        assert_eq!(
            settled_when("9 Nov", Status::Denied, Some("")),
            "knocked 9 Nov"
        );
    }

    #[test]
    fn a_bot_with_nothing_says_so() {
        assert_eq!(granted_line(&[]), tr(CAN_DO_NOTHING));
        assert_eq!(
            granted_line(&strings(&["send_messages", "ban_members"])),
            "Send messages, Ban members"
        );
        assert_eq!(granted_line(&strings(&["from_the_future"])), "from_the_future");
    }

    #[test]
    fn a_blank_name_creates_nothing() {
        assert!(can_create("Deploybot", false));
        assert!(!can_create("Deploybot", true));
        assert!(!can_create("", false));
        assert!(!can_create("   ", false));
    }

    #[test]
    fn the_token_card_names_the_environment_variable() {
        let body = token_body();
        assert!(body.contains(TOKEN_ENV), "{body}");
        assert!(body.starts_with("This is the only time"), "{body}");
    }
}
