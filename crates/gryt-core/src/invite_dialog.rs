use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub description: Option<String>,
    pub members: Option<String>,
    pub lan_open: bool,
    pub identity_tiers: Option<Vec<String>>,
    pub join_policy: Option<String>,
    pub banner: Option<String>,
    pub banner_colour: Option<u32>,
    pub secure: bool,
}

impl Info {
    pub fn from_json(v: &serde_json::Value) -> Info {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        Info {
            name: s("name").unwrap_or_default(),
            description: s("description").filter(|d| !d.is_empty()),
            members: v.get("members").and_then(|m| m.as_str().map(str::to_string).or_else(|| m.as_u64().map(|n| n.to_string()))),
            lan_open: v.get("lanOpen").and_then(|x| x.as_bool()).unwrap_or(false),
            identity_tiers: v.get("identityTiers").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
            join_policy: s("joinPolicy"),
            banner: s("banner").filter(|b| !b.is_empty()),
            banner_colour: s("bannerColour").and_then(|c| crate::links::parse_hex(&c)),
            secure: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Loading,
    Info(Info),
    Private,
    Error(String),
}

const NO_RESPONSE: Msg = msg("No response from this server. It may be advertising an address it is not reachable on.");

pub async fn fetch_info(host: &str) -> Lookup {
    fetch_info_from(host, None).await.0
}

pub async fn fetch_info_from(host: &str, remembered_secure: Option<bool>) -> (Lookup, Option<bool>) {
    fetch_info_as(host, remembered_secure, crate::server_scheme::plain(host)).await
}

async fn fetch_info_as(host: &str, remembered_secure: Option<bool>, plain: crate::server_scheme::Plain) -> (Lookup, Option<bool>) {
    use crate::server_scheme::Plain;
    let get = |secure: bool| {
        let url = format!("{}://{host}/info", if secure { "https" } else { "http" });
        async move { tokio::time::timeout(std::time::Duration::from_secs(8), crate::http::get(&url, 64 * 1024)).await }
    };
    let first = plain == Plain::Never || remembered_secure.unwrap_or(plain != Plain::Direct);
    let plain_ok = crate::server_scheme::plain_usable(plain, remembered_secure);
    let (answer, secure) = match get(first).await {
        Ok(Ok(r)) if !first && (300..400).contains(&r.status) => (get(true).await, true),
        Ok(Ok(r)) => (Ok(Ok(r)), first),
        Ok(Err(e)) if first && !plain_ok => (Ok(Err(e)), first),
        Ok(Err(_)) => (get(!first).await, !first),
        Err(_) => return (Lookup::Error(tr(NO_RESPONSE).into()), None),
    };
    let r = match answer {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return (Lookup::Error(crate::cloud::status_line_for(host).await.unwrap_or_else(|| tr(NOTHING_ANSWERED).into())), None),
        Err(_) => return (Lookup::Error(tr(NO_RESPONSE).into()), None),
    };
    let lookup = match r.status {
        404 => Lookup::Private,
        410 => Lookup::Error(crate::cloud::status_line_for(host).await.unwrap_or_else(|| responded_with(410))),
        s if s >= 400 => Lookup::Error(responded_with(s)),
        _ => match serde_json::from_slice::<serde_json::Value>(&r.body) {
            Ok(v) => Lookup::Info(Info { secure, ..Info::from_json(&v) }),
            Err(_) => Lookup::Error(tr("Server is not responding").into()),
        },
    };
    (lookup, Some(secure))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sent {
    #[default]
    Unknown,
    Valid { server_name: Option<String>, inviter: Option<String>, expires_at_ms: Option<i64> },
    Gone(Gone),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    NotFound,
    Expired,
    UsedUp,
    Revoked,
}

pub fn sent_from(status: u16, body: &[u8]) -> Sent {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return Sent::Unknown };
    let text = |k: &str| v.get(k).and_then(|i| i.as_str()).map(str::trim).filter(|i| !i.is_empty()).map(str::to_string);
    match (status, v.get("error").and_then(|e| e.as_str())) {
        (200, _) => Sent::Valid {
            server_name: text("serverName"),
            inviter: text("inviter"),
            expires_at_ms: crate::protocol::stamp_ms(v.get("expiresAt")),
        },
        (404, Some("not_found")) => Sent::Gone(Gone::NotFound),
        (410, Some("expired")) => Sent::Gone(Gone::Expired),
        (410, Some("used_up")) => Sent::Gone(Gone::UsedUp),
        (410, Some("revoked")) => Sent::Gone(Gone::Revoked),
        _ => Sent::Unknown,
    }
}

pub async fn fetch_sent(host: &str, code: &str, secure: bool) -> Sent {
    let url = format!("{}://{host}/api/invites/{}", if secure { "https" } else { "http" }, crate::invites::encode_uri_component(code));
    match tokio::time::timeout(std::time::Duration::from_secs(8), crate::http::get(&url, 16 * 1024)).await {
        Ok(Ok(r)) => sent_from(r.status, &r.body),
        _ => Sent::Unknown,
    }
}

pub fn invited_by(server: &str, inviter: Option<&str>) -> String {
    match inviter {
        Some(who) => trf!("You\u{2019}ve been invited to {server} by {who}.", server, who),
        None => trf!("You\u{2019}ve been invited to {server}.", server),
    }
}

pub fn expires_line(expires_at_ms: Option<i64>, now_ms: i64) -> String {
    let Some(at) = expires_at_ms else { return tr("Never expires").into() };
    let left = at - now_ms;
    match left {
        ..=0 => tr("Expired").into(),
        1..60_000 => tr("Expires in under a minute").into(),
        60_000..3_600_000 => trn!(left / 60_000, "Expires in {count} minute", "Expires in {count} minutes"),
        3_600_000..172_800_000 => trn!(left / 3_600_000, "Expires in {count} hour", "Expires in {count} hours"),
        _ => trn!(left / 86_400_000, "Expires in {count} day", "Expires in {count} days"),
    }
}

pub fn gone_text(gone: Gone) -> &'static str {
    match gone {
        Gone::NotFound => tr("This invite doesn\u{2019}t exist."),
        Gone::Expired => tr("This invite has expired."),
        Gone::UsedUp => tr("This invite has been used up."),
        Gone::Revoked => tr("This invite was revoked."),
    }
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
        Message::Member => tr("You're already a member of this server."),
        Message::Invited => tr("You've been invited to join this server. No password required."),
        Message::NeedsCode => tr("This server needs an invite code."),
        Message::Request => tr("Somebody who runs this server has to let you in."),
        Message::Open => tr("Anyone can join this server."),
        Message::Private => tr("This server doesn't share its details. You can still try to join."),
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
        tr("Accept Invite")
    } else if policy == Some("request") {
        tr("Ask to join")
    } else {
        tr("Join")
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

pub const TITLE: Msg = msg("Server Invite");
pub const NEEDS_ACCOUNT: Msg = msg("You need a Gryt account to join. Sign in and you\u{2019}ll come back to this invite.");
pub const CODE_PLACEHOLDER: Msg = msg("Paste invite code");
pub const NOTE_PLACEHOLDER: Msg = msg("Say who you are (optional)");
pub const NOTE_MAX: usize = 300;
pub const ASKED: Msg = msg("Asked. Somebody who runs this server has to let you in. It\u{2019}s in your server list now, marked as waiting, and opens on its own once they do.");
pub const GO_TO: Msg = msg("Go to Server");
pub const ACCEPT: Msg = msg("Accept Invite");
pub const OPEN_INVITE: Msg = msg("Open Invite");
pub const INVITED: Msg = msg("You\u{2019}re invited");
pub const YOUR_INVITE: Msg = msg("Your invite");
pub const ALREADY_IN: Msg = msg("You\u{2019}re already a member");
pub const NEVER_SEEN: Msg = msg("You haven\u{2019}t been on this server");

pub fn who_invited(who: &str) -> String {
    trf!("{who} invited you", who)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub line: String,
    pub loading: bool,
    pub gone: Option<Gone>,
    pub description: Option<String>,
    pub members: Option<String>,
    pub expires: Option<String>,
    // None leaves only Copy link.
    pub main: Option<&'static str>,
}

// What an invite in chat says. `held` is None for a server that may not be asked.
pub fn card(host: &str, held: Option<(&Lookup, &Sent)>, member: bool, mine: bool, now_ms: i64) -> Card {
    let info = held.and_then(|(l, _)| if let Lookup::Info(i) = l { Some(i) } else { None });
    let sent = held.map(|(_, s)| s);
    let (sent_name, inviter, expires_at) = match sent {
        Some(Sent::Valid { server_name, inviter, expires_at_ms }) => (server_name.clone(), inviter.as_deref(), *expires_at_ms),
        _ => (None, None, None),
    };
    let gone = if let Some(Sent::Gone(g)) = sent { Some(*g).filter(|_| !member) } else { None };
    Card {
        name: info.map(|i| i.name.clone()).filter(|n| !n.is_empty()).or(sent_name).unwrap_or_else(|| host.to_string()),
        line: match (held, inviter) {
            _ if member => tr(ALREADY_IN).into(),
            _ if mine => tr(YOUR_INVITE).into(),
            (_, Some(who)) => who_invited(who),
            (Some((Lookup::Error(why), _)), _) => why.clone(),
            (Some(_), _) => tr(INVITED).into(),
            (None, _) => tr(NEVER_SEEN).into(),
        },
        loading: matches!(held, Some((Lookup::Loading, _))),
        gone,
        description: info.filter(|_| gone.is_none()).and_then(|i| i.description.clone()),
        members: info.filter(|_| gone.is_none() && !member).and_then(|i| i.members.as_deref()).map(members_line),
        expires: expires_at.filter(|_| !member).map(|at| expires_line(Some(at), now_ms)),
        main: if member { Some(tr(GO_TO)) } else if gone.is_some() || mine { None } else if info.is_none() { Some(tr(OPEN_INVITE)) } else { Some(tr(ACCEPT)) },
    }
}

pub const SIGN_IN: Msg = msg("Sign in to join");
pub const NOTHING_ANSWERED: Msg = msg("Nothing answered at this address.");

pub fn members_line(members: &str) -> String {
    format!("{members} member{}", if members == "1" { "" } else { "s" })
}

pub fn responded_with(status: u16) -> String {
    trf!("Server responded with {status}", status)
}

pub fn leave_title(server: &str, leaving: bool) -> (String, Vec<std::ops::Range<usize>>) {
    if leaving { crate::spans!("Leave {server}", server) } else { crate::spans!("Remove {server}", server) }
}

pub fn leave_body(name: &str, leaving: bool) -> String {
    if leaving {
        trf!("You stop being a member of {name}. Your messages stay and keep your name on them, but your picture there is deleted, and if the server is invite-only you will need a new invite to come back.", name)
    } else {
        trf!("{name} goes from your sidebar. You are still a member, so you keep your roles and anything you own there. You just will not be connected: nobody sees you online, and changing your picture will not change it there.", name)
    }
}

pub fn leave_dms(conversations: &[crate::dm::Conversation]) -> Option<String> {
    let names: Vec<String> = conversations.iter().filter(|c| c.last_message_at.is_some()).map(crate::dm::conversation_title).collect();
    let who = match names.as_slice() {
        [] => return None,
        [one] => one.clone(),
        _ if names.len() <= 3 => crate::lang::list(&names),
        [a, b, rest @ ..] => trn!(rest.len(), "{names} and {count} other", "{names} and {count} others", names = format!("{a}, {b}")),
        [_] => unreachable!("one name is above"),
    };
    Some(trf!("You won\u{2019}t see your messages with {who} until you join again. If everyone in a conversation leaves, its messages are deleted.", who))
}

pub fn leave_confirm(leaving: bool) -> &'static str {
    if leaving { tr("Leave server") } else { tr("Remove from sidebar") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_says_who_asked_and_offers_the_one_thing_to_do() {
        let info = Lookup::Info(Info { name: "Finches".into(), members: Some("1".into()), ..Default::default() });
        let valid = Sent::Valid { server_name: None, inviter: Some("Heron".into()), expires_at_ms: Some(3_600_000) };
        let theirs = card("a.example", Some((&info, &valid)), false, false, 0);
        assert_eq!((theirs.name.as_str(), theirs.line.as_str(), theirs.main), ("Finches", "Heron invited you", Some(tr(ACCEPT))));
        assert_eq!((theirs.members.as_deref(), theirs.expires.as_deref()), (Some("1 member"), Some("Expires in 1 hour")));
        assert_eq!(card("a.example", Some((&info, &valid)), false, true, 0).main, None);
        let member = card("a.example", Some((&info, &Sent::Gone(Gone::Expired))), true, false, 0);
        assert_eq!((member.line.as_str(), member.main, member.gone, member.members), (tr(ALREADY_IN), Some(tr(GO_TO)), None, None));
        let unseen = card("a.example", None, false, false, 0);
        assert_eq!((unseen.name.as_str(), unseen.line.as_str(), unseen.main), ("a.example", tr(NEVER_SEEN), Some(tr(OPEN_INVITE))));
        assert_eq!(card("a.example", Some((&info, &Sent::Gone(Gone::Expired))), false, false, 0).main, None);
    }

    fn plain_server(answers: &'static [(u16, &'static str)]) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 || buf[0] == 0x16 {
                    continue;
                }
                let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        host
    }

    #[test]
    fn leaving_names_the_conversations_with_messages() {
        let dm = |name: &str, last: Option<&str>| crate::dm::Conversation {
            other: Some(crate::dm::Participant { nickname: name.into(), ..Default::default() }),
            last_message_at: last.map(Into::into),
            ..Default::default()
        };
        let said = |names: &[&str]| leave_dms(&names.iter().map(|n| dm(n, Some("2026-12-26"))).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(leave_dms(&[dm("Rabbit", None)]), None);
        assert!(said(&["Rabbit"]).contains("with Rabbit until"));
        assert!(said(&["Rabbit", "Orchid"]).contains("with Rabbit and Orchid until"));
        assert!(said(&["Rabbit", "Orchid", "Fern"]).contains("with Rabbit, Orchid and Fern until"));
        assert!(said(&["Rabbit", "Orchid", "Fern", "Moss"]).contains("with Rabbit, Orchid and 2 others until"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_lookup_tries_the_remembered_scheme_first_and_says_which_answered() {
        let host = plain_server(&[(200, r#"{"name":"Home"}"#)]);
        let (lookup, served) = fetch_info_from(&host, None).await;
        assert_eq!(served, Some(false));
        assert!(matches!(lookup, Lookup::Info(i) if i.name == "Home" && !i.secure));

        let host = plain_server(&[(0, ""), (200, r#"{"name":"Home"}"#)]);
        let (lookup, served) = fetch_info_from(&host, Some(true)).await;
        assert_eq!(served, Some(false), "https failed, so plain is what answered");
        assert!(matches!(lookup, Lookup::Info(i) if !i.secure));

        let host = plain_server(&[(410, "{}")]);
        assert_eq!(fetch_info_from(&host, None).await, (Lookup::Error(responded_with(410)), Some(false)), "not a cloud host: nothing to ask");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_public_address_is_asked_over_https_first_and_a_pinned_one_never_over_plain() {
        use crate::server_scheme::Plain;
        let host = plain_server(&[(0, ""), (200, r#"{"name":"Home"}"#)]);
        let (lookup, served) = fetch_info_as(&host, None, Plain::Fallback).await;
        assert_eq!(served, Some(false), "https was tried first and failed");
        assert!(matches!(lookup, Lookup::Info(i) if !i.secure));

        let host = plain_server(&[(0, ""), (200, r#"{"name":"Fake"}"#)]);
        let (lookup, served) = fetch_info_as(&host, Some(true), Plain::Fallback).await;
        assert_eq!(served, None);
        assert!(matches!(lookup, Lookup::Error(_)));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_hostname_is_never_asked_over_plain() {
        let host = plain_server(&[(0, ""), (200, r#"{"name":"Fake"}"#)]);
        let (lookup, served) = fetch_info_as(&host, None, crate::server_scheme::Plain::Never).await;
        assert_eq!(served, None);
        assert!(matches!(lookup, Lookup::Error(_)));
    }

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
    fn an_invite_reads_its_sender_and_expiry() {
        let ok = br#"{"code":"abc","serverName":"Den","inviter":"Kari","expiresAt":"2026-12-20T00:00:00.000Z","usesRemaining":3}"#;
        assert_eq!(sent_from(200, ok), Sent::Valid { server_name: Some("Den".into()), inviter: Some("Kari".into()), expires_at_ms: crate::protocol::stamp_ms(Some(&serde_json::json!("2026-12-20T00:00:00.000Z"))) });
        assert_eq!(sent_from(200, br#"{"inviter":null,"expiresAt":null}"#), Sent::Valid { server_name: None, inviter: None, expires_at_ms: None });
        assert_eq!(sent_from(410, br#"{"error":"used_up"}"#), Sent::Gone(Gone::UsedUp));
        assert_eq!(sent_from(404, br#"{"error":"not_found"}"#), Sent::Gone(Gone::NotFound));
        assert_eq!(sent_from(404, b"<pre>Cannot GET /api/invites/abc</pre>"), Sent::Unknown, "an older server has no such route");
        assert_eq!(invited_by("Den", Some("Kari")), "You\u{2019}ve been invited to Den by Kari.");
        assert_eq!(invited_by("Den", None), "You\u{2019}ve been invited to Den.");
    }

    #[test]
    fn expiry_reads_in_the_largest_whole_unit() {
        let (m, h, d) = (60_000, 3_600_000, 86_400_000);
        assert_eq!(expires_line(None, 0), "Never expires");
        assert_eq!(expires_line(Some(0), 0), "Expired");
        assert_eq!(expires_line(Some(30_000), 0), "Expires in under a minute");
        assert_eq!(expires_line(Some(m), 0), "Expires in 1 minute");
        assert_eq!(expires_line(Some(59 * m), 0), "Expires in 59 minutes");
        assert_eq!(expires_line(Some(47 * h), 0), "Expires in 47 hours");
        assert_eq!(expires_line(Some(3 * d + 5 * h), 0), "Expires in 3 days");
    }

    #[test]
    fn members_read_as_a_number_or_a_string() {
        let a = Info::from_json(&serde_json::json!({ "name": "A", "members": 12 }));
        let b = Info::from_json(&serde_json::json!({ "name": "B", "members": "7" }));
        assert_eq!((a.members.as_deref(), b.members.as_deref()), (Some("12"), Some("7")));
    }
}
