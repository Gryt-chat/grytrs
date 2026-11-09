//! `lib/inviteDialog.ts` and what `InviteAcceptModal` and `LeaveServer` say.

/// `FetchInfo`: what `/info` says about a server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub description: Option<String>,
    pub members: Option<String>,
    pub lan_open: bool,
    pub identity_tiers: Option<Vec<String>>,
    pub join_policy: Option<String>,
}

impl Info {
    pub fn from_json(v: &serde_json::Value) -> Info {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        Info {
            name: s("name").unwrap_or_default(),
            description: s("description").filter(|d| !d.is_empty()),
            // A number on some servers and a string on others.
            members: v.get("members").and_then(|m| m.as_str().map(str::to_string).or_else(|| m.as_u64().map(|n| n.to_string()))),
            lan_open: v.get("lanOpen").and_then(|x| x.as_bool()).unwrap_or(false),
            identity_tiers: v.get("identityTiers").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
            join_policy: s("joinPolicy"),
        }
    }
}

/// How `/info` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Loading,
    Info(Info),
    /// A 404: public info is off. Joining may still work with a code.
    Private,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Member,
    Invited,
    NeedsCode,
    Request,
    Open,
    Private,
    None,
}

pub fn message_text(m: Message) -> &'static str {
    match m {
        Message::Member => "You're already a member of this server.",
        Message::Invited => "You've been invited to join this server. No password required.",
        Message::NeedsCode => "This server needs an invite code.",
        Message::Request => "Somebody who runs this server has to let you in.",
        Message::Open => "Anyone can join this server.",
        Message::Private => "This server doesn't share its details. You can still try to join.",
        Message::None => "",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    GoToServer,
    SignIn,
    Join { label: &'static str, disabled: bool },
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input<'a> {
    pub link_code: &'a str,
    pub typed_code: &'a str,
    pub lookup: &'a Lookup,
    /// `None` until the account check answers.
    pub signed_in: Option<bool>,
    pub already_member: bool,
    pub invite_required: bool,
    pub account_required: bool,
    pub awaiting_approval: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub message: Message,
    pub needs_account: bool,
    pub show_code_field: bool,
    pub code: String,
    pub show_note: bool,
    pub action: Action,
}

/// `inviteDialogView`.
pub fn view(input: &Input) -> View {
    let info = match input.lookup {
        Lookup::Info(i) => Some(i),
        _ => None,
    };
    let policy = info.and_then(|i| i.join_policy.as_deref());
    let needs_account = input.signed_in == Some(false)
        && (input.account_required || info.and_then(|i| i.identity_tiers.as_ref()).is_some_and(|t| !t.iter().any(|x| x == "local")));
    let refused = !input.link_code.is_empty() && input.invite_required;
    let code = if !input.link_code.is_empty() && !refused { input.link_code } else { input.typed_code }.to_string();
    let show_code_field = input.invite_required || (input.link_code.is_empty() && policy == Some("invite"));
    let lan_open = info.is_some_and(|i| i.lan_open);
    let code_required = show_code_field && policy != Some("open") && !(policy == Some("invite") && lan_open && !input.invite_required);
    let invited = !input.link_code.is_empty() && !refused;
    let message = if input.already_member {
        Message::Member
    } else if invited {
        Message::Invited
    } else if show_code_field && policy != Some("open") {
        Message::NeedsCode
    } else if policy == Some("request") {
        Message::Request
    } else if policy == Some("open") {
        Message::Open
    } else if *input.lookup == Lookup::Private {
        Message::Private
    } else {
        Message::None
    };
    let label = if invited {
        "Accept Invite"
    } else if policy == Some("request") {
        "Ask to join"
    } else {
        "Join"
    };
    let action = if input.already_member {
        Action::GoToServer
    } else if input.awaiting_approval {
        Action::None
    } else if needs_account {
        Action::SignIn
    } else {
        Action::Join { label, disabled: *input.lookup == Lookup::Loading || (code_required && code.is_empty()) }
    };
    View {
        message,
        needs_account,
        show_code_field: show_code_field && !input.already_member,
        code,
        show_note: !invited && policy == Some("request") && !input.awaiting_approval && !input.already_member,
        action,
    }
}

pub const TITLE: &str = "Server Invite";
pub const NEEDS_ACCOUNT: &str = "You need a Gryt account to join. Sign in and you\u{2019}ll come back to this invite.";
pub const CODE_PLACEHOLDER: &str = "Paste invite code";
pub const NOTE_PLACEHOLDER: &str = "Say who you are (optional)";
pub const NOTE_MAX: usize = 300;
pub const ASKED: &str = "Asked. Somebody who runs this server has to let you in. It\u{2019}s in your server list now, marked as waiting, and opens on its own once they do.";
pub const GO_TO: &str = "Go to Server";
pub const SIGN_IN: &str = "Sign in to join";
pub const NOTHING_ANSWERED: &str = "Nothing answered at this address.";

pub fn members_line(members: &str) -> String {
    format!("{members} members")
}

pub fn responded_with(status: u16) -> String {
    format!("Server responded with {status}")
}

/* ── LeaveServer ────────────────────────────────────────────────────── */

pub fn leave_title_verb(leaving: bool) -> &'static str {
    if leaving { "Leave" } else { "Remove" }
}

pub fn leave_body(name: &str, leaving: bool) -> String {
    if leaving {
        format!("You stop being a member of {name}. Your messages stay and keep your name on them, but your picture there is deleted, and if the server is invite-only you will need a new invite to come back.")
    } else {
        format!("{name} goes from your sidebar. You are still a member, so you keep your roles and anything you own there. You just will not be connected: nobody sees you online, and changing your picture will not change it there.")
    }
}

pub fn leave_confirm(leaving: bool) -> &'static str {
    if leaving { "Leave server" } else { "Remove from sidebar" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(policy: &str, tiers: &[&str], lan_open: bool) -> Lookup {
        Lookup::Info(Info {
            join_policy: Some(policy.into()),
            identity_tiers: Some(tiers.iter().map(|t| t.to_string()).collect()),
            lan_open,
            ..Default::default()
        })
    }

    fn input<'a>(link: &'a str, typed: &'a str, lookup: &'a Lookup) -> Input<'a> {
        Input { link_code: link, typed_code: typed, lookup, signed_in: Some(false), already_member: false, invite_required: false, account_required: false, awaiting_approval: false }
    }

    #[test]
    fn a_link_code_is_an_invite() {
        let l = info("invite", &["local"], false);
        let v = view(&input("abc", "", &l));
        assert_eq!((v.message, v.code.as_str(), v.show_code_field), (Message::Invited, "abc", false));
        assert_eq!(v.action, Action::Join { label: "Accept Invite", disabled: false });
    }

    #[test]
    fn an_invite_server_without_a_code_asks_for_one() {
        let l = info("invite", &["local"], false);
        let v = view(&input("", "", &l));
        assert_eq!((v.message, v.show_code_field), (Message::NeedsCode, true));
        assert_eq!(v.action, Action::Join { label: "Join", disabled: true });
        let lan = info("invite", &["local"], true);
        assert_eq!(view(&input("", "", &lan)).action, Action::Join { label: "Join", disabled: false });
    }

    #[test]
    fn accounts_only_needs_sign_in_and_request_takes_a_note() {
        let l = info("open", &["account"], false);
        let v = view(&input("", "", &l));
        assert!(v.needs_account);
        assert_eq!(v.action, Action::SignIn);
        let r = info("request", &["local"], false);
        let v = view(&input("", "", &r));
        assert_eq!((v.message, v.show_note), (Message::Request, true));
        assert_eq!(v.action, Action::Join { label: "Ask to join", disabled: false });
    }

    #[test]
    fn members_and_private() {
        let l = Lookup::Private;
        let mut i = input("", "", &l);
        assert_eq!(view(&i).message, Message::Private);
        i.already_member = true;
        let v = view(&i);
        assert_eq!((v.message, v.action), (Message::Member, Action::GoToServer));
    }

    #[test]
    fn members_read_as_a_number_or_a_string() {
        let a = Info::from_json(&serde_json::json!({ "name": "A", "members": 12 }));
        let b = Info::from_json(&serde_json::json!({ "name": "B", "members": "7" }));
        assert_eq!((a.members.as_deref(), b.members.as_deref()), (Some("12"), Some("7")));
    }
}
