use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::invite_dialog::Lookup;
use crate::invites::{normalize_code, normalize_host};

pub const TITLE: Msg = msg("Join a server");
pub const DESCRIPTION: Msg = msg("Paste the invite a friend sent you, or the address of a server you already know.");
pub const ADDRESS_LABEL: Msg = msg("Invite or server address");
pub const EXAMPLES: [&str; 4] = ["gryt.chat/invite?host=\u{2026}", "chat.example.com", "localhost:5001", "192.168.1.42:5001"];
pub const LOOKUP_DEBOUNCE_MS: u64 = 450;
pub const PLACEHOLDER_ROTATE_MS: u64 = 3000;
pub const PRIVATE_INFO: Msg = msg("Public info is off. An invite code can still get you in.");
pub const CODE_LABEL: Msg = msg("Invite code");
pub const CODE_PLACEHOLDER: Msg = msg("Paste invite code");
pub const NOTE_LABEL: Msg = msg("Say who you are");
pub const NOTE_PLACEHOLDER: Msg = msg("Optional");
pub const JOINED: Msg = msg("Joined");
pub const NO_ACCOUNT: Msg = msg("No account needed");
pub const JOINING: Msg = msg("Joining\u{2026}");
pub const REJOIN_EVERY_MS: u64 = 60_000;

pub fn let_in(name: &str) -> String {
    trf!("You were let in to {name}", name)
}
pub const ASKED: Msg = msg("Asked. Somebody who runs this server has to let you in. It is in your server list now, marked as waiting, and opens on its own once they do. You can close this.");
pub const ACCOUNT_REQUIRED: Msg = msg("Account required");

const DEFAULT_LEGACY_HOST: &str = "app.gryt.chat";

pub const OFFICIAL_SERVER_HOST: &str = "community.gryt.chat";
pub const WELCOME_TITLE: Msg = msg("Welcome to Gryt");
pub const WELCOME_BODY: Msg = msg("Glad you’re here. Got an invite from a friend? Paste it below. Or start a server of your own.");
pub const WELCOME_JOIN: Msg = msg("Join with an invite");
pub const WELCOME_OR: Msg = msg("or start your own");
pub const WELCOME_NO_HOST: Msg = msg("Or run one on your own computer with the {app}.");
pub const DESKTOP_APP: Msg = msg("desktop app");
pub const CLOUD_HINT: Msg = msg("Your own server, always online. We run it for you.");
pub const SOON: Msg = msg("Soon");
pub const DOWNLOAD_URL: &str = "https://gryt.chat/download";
pub const OFFICIAL_FALLBACK_NAME: Msg = msg("The Gryt server");
pub const HIDE_FOREVER: Msg = msg("Hide forever");
pub const PREFS_TITLE: Msg = msg("Adding servers");
pub const PREFS_GROUP: Msg = msg("The server we run");
pub const PREFS_TEXT: Msg = msg("Gryt runs one server itself, and the dialog for adding a server offers it when you have nothing to paste. Turning this off hides that row for good on this device.");
pub const PREFS_SWITCH: Msg = msg("Offer it when adding a server");

pub fn official_line(host: &str, members: Option<&str>, answered_with_info: bool) -> String {
    match (answered_with_info, members) {
        (true, Some(m)) => if m == "1" { trf!("Run by us. {members} member.", members = m) } else { trf!("Run by us. {members} members.", members = m) },
        _ => trf!("Run by us. {host}", host),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerInput {
    pub host: String,
    pub code: String,
}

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

// Only gryt.chat's own page counts.
pub fn posted_invite(url: &str) -> Option<ServerInput> {
    let rest = url.strip_prefix("https://gryt.chat/invite").filter(|r| r.starts_with('?'))?;
    parse_link(url).filter(|i| !rest.is_empty() && !i.host.is_empty())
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
            return Some(ServerInput { host: DEFAULT_LEGACY_HOST.into(), code: normalize_code(code) });
        }
    }
    (!host.is_empty()).then_some(ServerInput { host, code: String::new() })
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    ApprovalPending,
    InviteRequired,
    AccountRequired,
    Error,
}

pub fn describe_join_error(error: &str, message: Option<&str>) -> (Refused, String) {
    let or = |fallback: &str| message.filter(|m| !m.is_empty()).unwrap_or(fallback).to_string();
    match error {
        "approval_pending" => (Refused::ApprovalPending, tr("Asked. Somebody who runs this server has to let you in. It is in your server list now and will open on its own once they do.").into()),
        "invite_required" => (Refused::InviteRequired, or(tr("This server is invite-only. Paste an invite code to join."))),
        "invalid_invite" => (Refused::InviteRequired, or(tr("Invalid invite code."))),
        "identity_tier_refused" => (Refused::AccountRequired, tr("This server requires a Gryt account. Sign in from the menu at the bottom left, then try again.").into()),
        "invite_rate_limited" | "rate_limited" => (Refused::Error, or(tr("Too many attempts. Please wait and try again."))),
        "connect_error" => (Refused::Error, or(tr("Could not connect to the server. Check the address and your network."))),
        "timeout" => (Refused::Error, or(tr("Connection timed out. The server may be down or unreachable."))),
        other => (Refused::Error, message.filter(|m| !m.is_empty()).map(str::to_string).unwrap_or_else(|| trf!("Failed to join server: {why}", why = other))),
    }
}

pub fn wrong_host_message(claimed: Option<&str>, dialled: &str) -> String {
    let claimed = claimed.unwrap_or("undefined");
    trf!("This server identified itself as \"{identity}\" but you connected to \"{address}\". Not signing in.", identity = claimed, address = dialled)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    AlreadyJoined,
    SignIn,
    Join { label: &'static str, disabled: bool },
}

pub fn join_label(j: Join) -> &'static str {
    match j {
        Join::AlreadyJoined => tr("Already joined"),
        Join::SignIn => tr("Sign in to join"),
        Join::Join { label, .. } => label,
    }
}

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
    let label = if info.and_then(|i| i.join_policy.as_deref()) == Some("request") { tr("Ask to join") } else { tr("Join") };
    Join::Join { label, disabled: !can_join }
}

pub fn account_chip(lookup: Option<&Lookup>) -> Option<(&'static str, bool)> {
    let Some(Lookup::Info(i)) = lookup else { return None };
    let tiers = i.identity_tiers.as_ref()?;
    let local = tiers.iter().any(|t| t == "local");
    Some(if local { (tr(NO_ACCOUNT), true) } else { (tr(ACCOUNT_REQUIRED), false) })
}

pub fn members_line(members: &str) -> String {
    if members == "1" { trf!("{members} member", members) } else { trf!("{members} members", members) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legacy_invite_path_is_not_percent_decoded() {
        assert_eq!(parse_link("https://gryt.chat/invite/ab%63").map(|i| i.code), Some("ab%63".into()));
    }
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
        assert_eq!(account_chip(Some(&open)), Some((tr(NO_ACCOUNT), true)));
        assert_eq!(account_chip(Some(&asks)), None);
    }
}
