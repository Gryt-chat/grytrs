//! `AddNewServer`'s join step: what it says, and what the Join button does.
//! `parseServerInput` is `@gryt/core`'s `servers/address.ts`.

use crate::invite_dialog::Lookup;
use crate::invites::{normalize_code, normalize_host};

pub const TITLE: &str = "Join a server";
pub const DESCRIPTION: &str = "Paste the invite a friend sent you, or the address of a server you already know.";
pub const ADDRESS_LABEL: &str = "Invite or server address";
pub const EXAMPLES: [&str; 4] = ["gryt.chat/invite?host=\u{2026}", "chat.example.com", "localhost:5001", "192.168.1.42:5001"];
pub const LOOKUP_DEBOUNCE_MS: u64 = 450;
pub const PLACEHOLDER_ROTATE_MS: u64 = 3000;
pub const PRIVATE_INFO: &str = "Public info is off. An invite code can still get you in.";
pub const CODE_LABEL: &str = "Invite code";
pub const CODE_PLACEHOLDER: &str = "Paste invite code";
pub const NOTE_LABEL: &str = "Say who you are";
pub const NOTE_PLACEHOLDER: &str = "Optional";
pub const JOINED: &str = "Joined";
pub const NO_ACCOUNT: &str = "No account needed";
pub const JOINING: &str = "Joining\u{2026}";
/// How often a waiting server asks again. A minute, because approval is a
/// human action.
pub const REJOIN_EVERY_MS: u64 = 60_000;

pub fn let_in(name: &str) -> String {
    format!("You were let in to {name}")
}
pub const ASKED: &str = "Asked. Somebody who runs this server has to let you in. It is in your server list now, marked as waiting, and opens on its own once they do. You can close this.";
pub const ACCOUNT_REQUIRED: &str = "Account required";

const DEFAULT_LEGACY_HOST: &str = "app.gryt.chat";

/// `OFFICIAL_SERVER_HOST`, the one Gryt runs. The Terms name it too.
pub const OFFICIAL_SERVER_HOST: &str = "community.gryt.chat";
pub const OFFICIAL_FALLBACK_NAME: &str = "The Gryt server";
pub const HIDE_FOREVER: &str = "Hide forever";
pub const PREFS_TITLE: &str = "Adding servers";
pub const PREFS_GROUP: &str = "The server we run";
pub const PREFS_TEXT: &str = "Gryt runs one server itself, and the dialog for adding a server offers it when you have nothing to paste. Turning this off hides that row for good on this device.";
pub const PREFS_SWITCH: &str = "Offer it when adding a server";

/// `OfficialServerCard`'s second line: the member count when the server gave
/// one, its address when it keeps public info off.
pub fn official_line(host: &str, members: Option<&str>, answered_with_info: bool) -> String {
    match (answered_with_info, members) {
        (true, Some(m)) => format!("Run by us. {}.", members_line(m)),
        _ => format!("Run by us. {host}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerInput {
    pub host: String,
    pub code: String,
}

/// `parseServerInput`: an invite link gives its host and code, anything else
/// is read as an address.
pub fn parse_server_input(input: &str) -> ServerInput {
    let raw = input.trim();
    if raw.is_empty() {
        return ServerInput::default();
    }
    if let Some(found) = parse_link(raw) {
        return found;
    }
    ServerInput { host: normalize_host(raw), code: String::new() }
}

fn parse_link(raw: &str) -> Option<ServerInput> {
    let (scheme, rest) = raw.split_once("://")?;
    let mut chars = scheme.chars();
    if !chars.next()?.is_ascii_alphabetic() || !chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let (before_query, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = match before_query.find('/') {
        Some(i) => (&before_query[..i], &before_query[i..]),
        None => (before_query, "/"),
    };
    let hostname = authority.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default().to_ascii_lowercase();
    // gryt://invite?… puts "invite" where the hostname goes.
    if !path.starts_with("/invite") && hostname != "invite" {
        return None;
    }
    let param = |key: &str| {
        query.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(k) == key).then(|| decode(v))
        })
    };
    let host = normalize_host(&param("host").unwrap_or_default());
    let code = normalize_code(&param("code").unwrap_or_default());
    if !host.is_empty() && !code.is_empty() {
        return Some(ServerInput { host, code });
    }
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.first() == Some(&"invite") {
        if let Some(code) = parts.get(1) {
            return Some(ServerInput { host: DEFAULT_LEGACY_HOST.into(), code: normalize_code(&decode(code)) });
        }
    }
    (!host.is_empty()).then_some(ServerInput { host, code: String::new() })
}

/// `URLSearchParams`' decoding: `+` is a space, `%XX` a byte.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `JoinOutcome`'s kinds for a join that didn't get in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Somebody has to let you in by hand. Not worth retrying.
    ApprovalPending,
    /// The server wants a code, or the one given was wrong.
    InviteRequired,
    AccountRequired,
    Error,
}

/// `describeJoinError`. `connect_error` and `timeout` are this side's own.
pub fn describe_join_error(error: &str, message: Option<&str>) -> (Refused, String) {
    let or = |fallback: &str| message.filter(|m| !m.is_empty()).unwrap_or(fallback).to_string();
    match error {
        "approval_pending" => (Refused::ApprovalPending, "Asked. Somebody who runs this server has to let you in. It is in your server list now and will open on its own once they do.".into()),
        "invite_required" => (Refused::InviteRequired, or("This server is invite-only. Paste an invite code to join.")),
        "invalid_invite" => (Refused::InviteRequired, or("Invalid invite code.")),
        "identity_tier_refused" => (Refused::AccountRequired, "This server requires a Gryt account. Sign in from the menu at the bottom left, then try again.".into()),
        "invite_rate_limited" | "rate_limited" => (Refused::Error, or("Too many attempts. Please wait and try again.")),
        "connect_error" => (Refused::Error, or("Could not connect to the server. Check the address and your network.")),
        "timeout" => (Refused::Error, or("Connection timed out. The server may be down or unreachable.")),
        other => (Refused::Error, message.filter(|m| !m.is_empty()).map(str::to_string).unwrap_or_else(|| format!("Failed to join server: {other}"))),
    }
}

/// `joinServerOnce` refusing a challenge for another host. `None` is JS's `undefined`.
pub fn wrong_host_message(claimed: Option<&str>, dialled: &str) -> String {
    let claimed = claimed.unwrap_or("undefined");
    format!("This server identified itself as \"{claimed}\" but you connected to \"{dialled}\". Not signing in.")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Greyed, on the secondary tone.
    AlreadyJoined,
    SignIn,
    Join { label: &'static str, disabled: bool },
}

pub fn join_label(j: Join) -> &'static str {
    match j {
        Join::AlreadyJoined => "Already joined",
        Join::SignIn => "Sign in to join",
        Join::Join { label, .. } => label,
    }
}

/// `joinAction`. `signed_in` is `Some(false)` here: the port has no accounts.
pub fn join_action(host: &str, lookup: Option<&Lookup>, already_member: bool, invite_required: bool, code: &str, signed_in: Option<bool>) -> Join {
    if already_member {
        return Join::AlreadyJoined;
    }
    let info = match lookup {
        Some(Lookup::Info(i)) => Some(i),
        _ => None,
    };
    let needs_account = signed_in == Some(false)
        && info.and_then(|i| i.identity_tiers.as_ref()).is_some_and(|t| !t.iter().any(|x| x == "local"));
    if needs_account {
        return Join::SignIn;
    }
    let can_join = !host.is_empty()
        && !matches!(lookup, Some(Lookup::Loading) | None)
        && matches!(lookup, Some(Lookup::Info(_)) | Some(Lookup::Private))
        && (!invite_required || !normalize_code(code).is_empty());
    let label = if info.and_then(|i| i.join_policy.as_deref()) == Some("request") { "Ask to join" } else { "Join" };
    Join::Join { label, disabled: !can_join }
}

/// The account chip: only claimed when the server said which tiers it takes.
pub fn account_chip(lookup: Option<&Lookup>) -> Option<(&'static str, bool)> {
    let Some(Lookup::Info(i)) = lookup else { return None };
    let tiers = i.identity_tiers.as_ref()?;
    let local = tiers.iter().any(|t| t == "local");
    Some(if local { (NO_ACCOUNT, true) } else { (ACCOUNT_REQUIRED, false) })
}

pub fn members_line(members: &str) -> String {
    format!("{members} {}", if members == "1" { "member" } else { "members" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invite_dialog::Info;

    fn p(s: &str) -> (String, String) {
        let r = parse_server_input(s);
        (r.host, r.code)
    }

    #[test]
    fn reads_links_and_addresses() {
        assert_eq!(p(""), ("".into(), "".into()));
        assert_eq!(p("  chat.example.com  "), ("chat.example.com".into(), "".into()));
        assert_eq!(p("https://chat.example.com/x"), ("chat.example.com".into(), "".into()));
        assert_eq!(p("https://gryt.chat/invite?host=chat.example.com%3A5000&code=Friends"), ("chat.example.com:5000".into(), "friends".into()));
        assert_eq!(p("gryt://invite?host=localhost:5001&code=abc"), ("localhost:5001".into(), "abc".into()));
        assert_eq!(p("https://gryt.chat/invite?host=chat.example.com"), ("chat.example.com".into(), "".into()));
        assert_eq!(p("https://app.gryt.chat/invite/OLD"), ("app.gryt.chat".into(), "old".into()));
        // No scheme, so not a link, and the address is what's before the slash.
        assert_eq!(p("gryt.chat/invite?host=x"), ("gryt.chat".into(), "".into()));
        assert_eq!(p("192.168.1.42:5001"), ("192.168.1.42:5001".into(), "".into()));
    }

    #[test]
    fn join_errors() {
        assert_eq!(describe_join_error("invite_required", Some("Invite required to join this server.")), (Refused::InviteRequired, "Invite required to join this server.".into()));
        assert_eq!(describe_join_error("invalid_invite", None).0, Refused::InviteRequired);
        assert_eq!(describe_join_error("approval_pending", Some("ignored")).0, Refused::ApprovalPending);
        assert_eq!(describe_join_error("nope", None), (Refused::Error, "Failed to join server: nope".into()));
        assert_eq!(describe_join_error("rate_limited", Some("")).1, "Too many attempts. Please wait and try again.");
    }

    #[test]
    fn official_line_reads() {
        assert_eq!(official_line("community.gryt.chat", Some("1"), true), "Run by us. 1 member.");
        assert_eq!(official_line("community.gryt.chat", Some("40"), true), "Run by us. 40 members.");
        assert_eq!(official_line("community.gryt.chat", None, false), "Run by us. community.gryt.chat");
    }

    #[test]
    fn join_button() {
        let info = |tiers: Option<Vec<&str>>, policy: Option<&str>| {
            Lookup::Info(Info {
                identity_tiers: tiers.map(|t| t.into_iter().map(String::from).collect()),
                join_policy: policy.map(String::from),
                ..Default::default()
            })
        };
        let open = info(Some(vec!["local"]), None);
        assert_eq!(join_action("h", Some(&open), true, false, "", Some(false)), Join::AlreadyJoined);
        assert_eq!(join_action("h", Some(&open), false, false, "", Some(false)), Join::Join { label: "Join", disabled: false });
        assert_eq!(join_action("h", Some(&Lookup::Loading), false, false, "", Some(false)), Join::Join { label: "Join", disabled: true });
        assert_eq!(join_action("h", Some(&Lookup::Error("x".into())), false, false, "", Some(false)), Join::Join { label: "Join", disabled: true });
        assert_eq!(join_action("h", Some(&Lookup::Private), false, true, " ", Some(false)), Join::Join { label: "Join", disabled: true });
        assert_eq!(join_action("h", Some(&Lookup::Private), false, true, "abc", Some(false)), Join::Join { label: "Join", disabled: false });
        let asks = info(None, Some("request"));
        assert_eq!(join_action("h", Some(&asks), false, false, "", Some(false)), Join::Join { label: "Ask to join", disabled: false });
        let accounts = info(Some(vec!["account"]), None);
        assert_eq!(join_action("h", Some(&accounts), false, false, "", Some(false)), Join::SignIn);
        assert_eq!(join_action("h", Some(&accounts), false, false, "", None), Join::Join { label: "Join", disabled: false });
        assert_eq!(account_chip(Some(&open)), Some((NO_ACCOUNT, true)));
        assert_eq!(account_chip(Some(&asks)), None);
    }
}
