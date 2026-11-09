//! `ServerInvitesTab.tsx`, and the address helpers it leans on:
//! `inviteLink`, `normalizeHost`, `normalizeCode` and `isPublicHost` from
//! `@gryt/core`'s `servers/address.ts`, and `pickShareableHost`,
//! `pickPublicHost` and `openServerLink` from the client's `common`.
//!
//! The shared checkout has no `core` submodule, so `address.ts` was read off
//! `Gryt-chat/core` on GitHub.

use serde::Deserialize;

// ── @gryt/core servers/address.ts ──────────────────────────────────────

/// `normalizeHost`: no scheme, nothing after the first slash, no spaces.
pub fn normalize_host(input: &str) -> String {
    let mut h = input.trim();
    for scheme in ["wss://", "ws://", "https://", "http://"] {
        if h.len() >= scheme.len() && h[..scheme.len()].eq_ignore_ascii_case(scheme) {
            h = &h[scheme.len()..];
            break;
        }
    }
    let h = h.split('/').next().unwrap_or_default();
    h.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `normalizeCode`: no spaces anywhere, lowercased.
pub fn normalize_code(input: &str) -> String {
    input.trim().chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

/// `encodeURIComponent`, exactly. The unreserved set plus `! * ' ( )`, which
/// RFC 3986 encodes and JavaScript does not, so the link matches the web
/// client's byte for byte.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `inviteLink`: the link that opens an invite in whichever app somebody has.
/// No code is a link to a server anyone can join.
pub fn invite_link(host: &str, code: Option<&str>) -> String {
    let clean = normalize_code(code.unwrap_or_default());
    let query = format!("host={}", encode_uri_component(&normalize_host(host)));
    if clean.is_empty() {
        format!("https://gryt.chat/invite?{query}")
    } else {
        format!("https://gryt.chat/invite?{query}&code={}", encode_uri_component(&clean))
    }
}

/// Names that only mean something on one network. A bare name with no dot
/// is one too.
const LOCAL_SUFFIXES: [&str; 7] =
    ["localhost", "local", "localdomain", "lan", "home", "internal", "home.arpa"];

/// Lowercased, with any port, brackets and trailing dot removed.
fn bare_hostname(host: &str) -> String {
    let trimmed = normalize_host(host).to_lowercase();
    if let Some(inner) = bracketed(&trimmed) {
        return inner.to_string();
    }
    let colons = trimmed.matches(':').count();
    let without_port = if colons == 1 {
        // `/:\d*$/`: the colon and any digits after it.
        match trimmed.rfind(':') {
            Some(at) if trimmed[at + 1..].bytes().all(|b| b.is_ascii_digit()) => &trimmed[..at],
            _ => trimmed.as_str(),
        }
    } else {
        trimmed.as_str()
    };
    without_port.strip_suffix('.').unwrap_or(without_port).to_string()
}

/// `^\[([^\]]+)\](?::\d+)?$`, giving the part inside the brackets.
fn bracketed(s: &str) -> Option<&str> {
    let rest = s.strip_prefix('[')?;
    let close = rest.find(']')?;
    let inner = &rest[..close];
    if inner.is_empty() {
        return None;
    }
    let after = &rest[close + 1..];
    let ok = after.is_empty()
        || after
            .strip_prefix(':')
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then_some(inner)
}

fn ipv4_octets(name: &str) -> Option<[u32; 4]> {
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u32; 4];
    for (slot, part) in out.iter_mut().zip(&parts) {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    out.iter().all(|n| *n <= 255).then_some(out)
}

fn is_public_ipv4(octets: [u32; 4]) -> bool {
    let [a, b, ..] = octets;
    if a == 0 || a == 10 || a == 127 || a >= 224 {
        return false;
    }
    // CGNAT, which is also where Tailscale lives.
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    if a == 169 && b == 254 {
        return false;
    }
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    !(a == 192 && b == 168)
}

/// `isPublicHost`: whether an address works for somebody on another network.
/// Loopback, private and link-local ranges, CGNAT, and names like `nas` or
/// `box.local` do not.
pub fn is_public_host(host: &str) -> bool {
    let name = bare_hostname(host);
    if name.is_empty() {
        return false;
    }
    if let Some(v4) = ipv4_octets(&name) {
        return is_public_ipv4(v4);
    }
    if name.contains(':') {
        if let Some(mapped) = name.strip_prefix("::ffff:") {
            return ipv4_octets(mapped).is_some_and(is_public_ipv4);
        }
        if name == "::" || name == "::1" {
            return false;
        }
        // fc00::/7 is private, fe80::/10 is link-local.
        let private = name.starts_with("fc") || name.starts_with("fd");
        let link_local = ["fe8", "fe9", "fea", "feb"].iter().any(|p| name.starts_with(p));
        return !private && !link_local;
    }
    // No top-level domain is all digits, so `999.1.1.1` is a broken address
    // rather than a name.
    let tld_digits = name
        .rsplit_once('.')
        .is_some_and(|(_, tld)| !tld.is_empty() && tld.bytes().all(|b| b.is_ascii_digit()));
    if !name.contains('.') || tld_digits {
        return false;
    }
    !LOCAL_SUFFIXES
        .iter()
        .any(|suffix| name == *suffix || name.ends_with(&format!(".{suffix}")))
}

// ── common/utils/shareableHost.ts ─────────────────────────────────────

/// The client's own `hostname`: any port removed, lowercased, brackets
/// stripped. The bracket form goes first, or `::1` loses its last colon.
fn client_hostname(host: &str) -> String {
    let trimmed = host.trim();
    if let Some(inner) = bracketed(trimmed) {
        return inner.to_lowercase();
    }
    let without_port = if trimmed.matches(':').count() == 1 {
        match trimmed.rfind(':') {
            Some(at)
                if !trimmed[at + 1..].is_empty()
                    && trimmed[at + 1..].bytes().all(|b| b.is_ascii_digit()) =>
            {
                &trimmed[..at]
            }
            _ => trimmed,
        }
    } else {
        trimmed
    };
    without_port.to_lowercase()
}

/// `isLoopbackHost`: the whole 127/8 block, not just 127.0.0.1.
pub fn is_loopback_host(host: &str) -> bool {
    let name = client_hostname(host);
    name == "localhost"
        || name == "::1"
        || name.ends_with(".localhost")
        || (name.starts_with("127.") && ipv4_octets(&name).is_some())
}

/// What a server this app runs knows about how it can be reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdvertisedServer {
    pub server_port: u16,
    /// Detected on this machine, so LAN addresses.
    pub advertised_addresses: Vec<String>,
    /// Typed in by whoever runs it, so a public IP or hostname they meant.
    pub custom_advertised_addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shareable {
    Ok(String),
    /// Loopback, and nothing better is known. The caller refuses rather than
    /// producing a link that points at whoever opens it (GRYT-135).
    LoopbackOnly,
}

fn with_port(address: &str, port: u16) -> String {
    let bare = address.trim();
    let needs_brackets = bare.contains(':') && !bare.starts_with('[');
    if needs_brackets {
        format!("[{bare}]:{port}")
    } else {
        format!("{bare}:{port}")
    }
}

/// `pickShareableHost`: the address to put in an invite. Anything not
/// loopback comes back unchanged. For loopback, typed-in addresses beat
/// detected LAN ones.
pub fn pick_shareable_host(host: &str, server: Option<&AdvertisedServer>) -> Shareable {
    if !is_loopback_host(host) {
        return Shareable::Ok(host.to_string());
    }
    let Some(server) = server else {
        return Shareable::LoopbackOnly;
    };
    let usable = |a: &&String| !a.trim().is_empty() && !is_loopback_host(a);
    let candidate = server
        .custom_advertised_addresses
        .iter()
        .find(usable)
        .or_else(|| server.advertised_addresses.iter().find(usable));
    match candidate {
        // The advertised list holds bare addresses, because the SFU adds its
        // own port. An invite needs the server's.
        Some(address) => Shareable::Ok(with_port(address, server.server_port)),
        None => Shareable::LoopbackOnly,
    }
}

/// `pickPublicHost`: for a link to an open server a LAN address won't do,
/// and the only addresses known to be public are typed-in ones.
pub fn pick_public_host(host: &str, server: Option<&AdvertisedServer>) -> Option<String> {
    if is_public_host(host) {
        return Some(host.to_string());
    }
    let server = server?;
    let typed = server
        .custom_advertised_addresses
        .iter()
        .map(|a| a.trim())
        .find(|a| is_public_host(a))?;
    Some(with_port(typed, server.server_port))
}

// ── common/utils/openServerLink.ts ────────────────────────────────────

pub const NO_PUBLIC_ADDRESS: &str =
    "This server has no public address, so there\u{2019}s no link to copy.";
pub const ADD_PUBLIC_ADDRESS: &str = "Add a public IP or hostname under Settings \u{2192} My servers.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenLink {
    Ok(String),
    /// `hosted` says whether this app runs the server, which is when adding
    /// an address is up to you.
    NoPublicAddress { hosted: bool },
}

/// `openServerLink`: the code-less link for a server anyone can join, named
/// by an address that works from outside.
pub fn open_server_link(host: &str, hosted: Option<&AdvertisedServer>) -> OpenLink {
    match pick_public_host(host, hosted) {
        Some(target) => OpenLink::Ok(invite_link(&target, None)),
        None => OpenLink::NoPublicAddress { hosted: hosted.is_some() },
    }
}

/// What the invite-link card says when there is no link.
pub fn no_link_text(hosted: bool) -> String {
    if hosted {
        format!("{NO_PUBLIC_ADDRESS} {ADD_PUBLIC_ADDRESS}")
    } else {
        NO_PUBLIC_ADDRESS.to_string()
    }
}

// ── ServerInvitesTab.tsx ──────────────────────────────────────────────

/// One invite, as `server:invites` and `server:invite:created` carry it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Invite {
    #[serde(default)]
    pub code: String,
    #[serde(rename = "createdAt", default)]
    pub created_at: Option<serde_json::Value>,
    #[serde(rename = "expiresAt", default)]
    pub expires_at: Option<serde_json::Value>,
    /// Below zero means no limit.
    #[serde(rename = "maxUses", default)]
    pub max_uses: Option<i64>,
    #[serde(rename = "usesRemaining", default)]
    pub uses_remaining: Option<i64>,
    #[serde(rename = "usesConsumed", default)]
    pub uses_consumed: Option<i64>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub note: Option<String>,
}

/// `isInviteItem`: a row with no code, or a blank one, is dropped.
pub fn parse_list(raw: &serde_json::Value) -> Vec<Invite> {
    raw.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(parse_one)
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_one(raw: &serde_json::Value) -> Option<Invite> {
    let code = raw.get("code")?.as_str()?;
    if code.trim().is_empty() {
        return None;
    }
    serde_json::from_value(raw.clone()).ok()
}

/// `server:invite:created`: on the front, with any older row for the same
/// code taken out first.
pub fn add_created(list: &mut Vec<Invite>, created: Invite) {
    list.retain(|i| i.code != created.code);
    list.insert(0, created);
}

/// `server:invite:revoked`: the flag on that row, and nothing else.
pub fn mark_revoked(list: &mut [Invite], code: &str, revoked: bool) {
    for invite in list.iter_mut().filter(|i| i.code == code) {
        invite.revoked = revoked;
    }
}

/// `formatExpiry`: never, expired, or what is left as `1d 2h 3m`. Minutes
/// show when they are not zero, or when nothing else would.
pub fn format_expiry(expires_at_ms: Option<i64>, now_ms: i64) -> String {
    let Some(at) = expires_at_ms else {
        return "Never".into();
    };
    let diff = at - now_ms;
    if diff <= 0 {
        return "Expired".into();
    }
    let days = diff / 86_400_000;
    let hours = (diff % 86_400_000) / 3_600_000;
    let minutes = (diff % 3_600_000) / 60_000;
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days}d"));
    }
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 || parts.is_empty() {
        parts.push(format!("{minutes}m"));
    }
    parts.join(" ")
}

pub const INFINITE: &str = "\u{221e}";

/// The uses half of a row. An unlimited invite counts what it has used; a
/// limited one counts what it has left, out of the limit.
pub fn uses(invite: &Invite) -> String {
    if invite.max_uses.is_some_and(|m| m < 0) {
        return format!("{} / {INFINITE}", invite.uses_consumed.unwrap_or(0));
    }
    match (invite.uses_remaining, invite.max_uses) {
        (None, _) => "?".into(),
        (Some(left), Some(max)) => format!("{left} / {max}"),
        (Some(left), None) => left.to_string(),
    }
}

/// "Uses: 3 / 5 · Expires: 2d 4h", with " · Revoked" on the end of a dead one.
pub fn uses_line(invite: &Invite, expires_at_ms: Option<i64>, now_ms: i64) -> String {
    format!(
        "Uses: {} \u{b7} Expires: {}{}",
        uses(invite),
        format_expiry(expires_at_ms, now_ms),
        if invite.revoked { " \u{b7} Revoked" } else { "" }
    )
}

/// The expiry text counts down, so it is redrawn once a minute while any
/// live invite has one.
pub const TICK_MS: i64 = 60_000;

pub fn needs_tick(list: &[Invite]) -> bool {
    list.iter().any(|i| !i.revoked && i.expires_at.is_some())
}

/// `parseInt`: leading whitespace, an optional sign, then as many digits as
/// there are. "12abc" is 12 and "abc" is nothing.
fn parse_int_prefix(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (sign, rest) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|n| sign * n)
}

/// `parseFloat`: the same idea with a decimal point. ".5" is 0.5.
fn parse_float_prefix(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let mut end = 0;
    let mut seen_digit = false;
    let mut seen_dot = false;
    for (i, c) in t.char_indices() {
        let ok = match c {
            '+' | '-' if i == 0 => true,
            '.' if !seen_dot => {
                seen_dot = true;
                true
            }
            d if d.is_ascii_digit() => {
                seen_digit = true;
                true
            }
            _ => false,
        };
        if !ok {
            break;
        }
        end = i + c.len_utf8();
    }
    if !seen_digit {
        return None;
    }
    t[..end].parse().ok()
}

/// `Math.max(1, Math.min(1000, parseInt(maxUses || "1", 10) || 1))`. Zero
/// is falsy in that expression, so "0" comes out as 1 as well.
pub fn max_uses(typed: &str) -> i64 {
    let raw = if typed.is_empty() { "1" } else { typed };
    let n = parse_int_prefix(raw).filter(|n| *n != 0).unwrap_or(1);
    n.clamp(1, 1000)
}

/// Hours until it expires, or none. Blank, nonsense and anything not above
/// zero all mean it never does.
pub fn expires_in_hours(typed: &str) -> Option<f64> {
    let raw = typed.trim();
    if raw.is_empty() {
        return None;
    }
    let n = parse_float_prefix(raw).unwrap_or(0.0);
    (n > 0.0).then_some(n)
}

/// What the custom code field keeps as it is typed into.
pub fn filter_code_input(typed: &str) -> String {
    typed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// Stands in for "no role" in the picker. An option whose value is the
/// empty string draws as the placeholder, so the choice would look unmade.
pub const NO_ROLE: &str = "__none__";

/// What `server:invites:create` is sent.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub infinite: bool,
    pub max_uses: String,
    pub expires_in_hours: String,
    pub custom_code: String,
    pub note: String,
    /// Empty for no role.
    pub grants_role: String,
}

pub fn create_payload(draft: &Draft) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if draft.infinite {
        out.insert("infinite".into(), true.into());
    } else {
        out.insert("maxUses".into(), max_uses(&draft.max_uses).into());
    }
    // `undefined` there, so the key is left out rather than sent as null.
    if let Some(hours) = expires_in_hours(&draft.expires_in_hours) {
        out.insert("expiresInHours".into(), hours.into());
    }
    let note = draft.note.trim();
    out.insert(
        "note".into(),
        if note.is_empty() { serde_json::Value::Null } else { note.into() },
    );
    let code = draft.custom_code.trim().to_lowercase();
    out.insert(
        "customCode".into(),
        if code.is_empty() { serde_json::Value::Null } else { code.into() },
    );
    out.insert(
        "grantsRole".into(),
        if draft.grants_role.is_empty() {
            serde_json::Value::Null
        } else {
            draft.grants_role.clone().into()
        },
    );
    serde_json::Value::Object(out)
}

/// One role from `server:roles:definitions`. The invite form reads the flag,
/// and the template matrix reads the rank and what the role already holds.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Definition {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rank: i64,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(rename = "autoGrantAfterDays", default)]
    pub auto_grant_after_days: Option<i64>,
    #[serde(rename = "autoGrantAfterMessages", default)]
    pub auto_grant_after_messages: Option<i64>,
    /// Absent from an older server, and then left out of a save too.
    #[serde(default)]
    pub mentionable: Option<bool>,
    #[serde(rename = "grantableByInvite", default)]
    pub grantable_by_invite: bool,
}

pub fn grantable(definitions: &[Definition]) -> Vec<(String, String)> {
    definitions
        .iter()
        .filter(|d| d.grantable_by_invite)
        .map(|d| (d.id.clone(), d.name.clone()))
        .collect()
}

/// What copying a code does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copy {
    /// The link, and the toast to show.
    Link { url: String, toast: String },
    /// No address anyone else can reach. Two toasts: what is wrong, and what
    /// fixes it.
    Refused,
}

pub fn copy(host: &str, hosted: Option<&AdvertisedServer>, code: &str) -> Copy {
    match pick_shareable_host(host, hosted) {
        Shareable::LoopbackOnly => Copy::Refused,
        Shareable::Ok(shareable) => {
            let toast = if shareable == host {
                COPIED.to_string()
            } else {
                format!("{COPIED} for {shareable}")
            };
            Copy::Link { url: invite_link(&shareable, Some(code)), toast }
        }
    }
}

pub const INTRO_OPEN: &str = "Anyone can join this server without a code. Make an invite code when you want to limit uses or time, or give people a role.";
pub const INTRO_INVITE_ONLY: &str =
    "This server is invite-only. Create invite codes to share with people you want to join.";
pub const LINK_TITLE: &str = "Invite link";
pub const LINK_NOTE: &str = "Anyone who can join this server can use this link.";
pub const COPY: &str = "Copy";
pub const INFINITE_USES: &str = "Infinite uses";
pub const MAX_USES: &str = "Max uses";
pub const EXPIRES: &str = "Expires (hours)";
pub const EXPIRES_PLACEHOLDER: &str = "e.g. 24";
pub const CUSTOM_CODE: &str = "Custom code";
pub const CUSTOM_CODE_PLACEHOLDER: &str = "Leave blank for random";
pub const NOTE: &str = "Note";
pub const NOTE_PLACEHOLDER: &str = "Optional";
pub const GIVES_ROLE: &str = "Gives the role";
pub const NO_GRANTABLE_ROLE: &str = "No role can be handed out by an invite yet, so there\u{2019}s nothing to pick here. Turn on \u{201c}Can be given out by an invite\u{201d} for a role in the Role editor and it\u{2019}ll show up. Owner, admin, and any role that can hand out permissions are never eligible.";
pub const NO_ROLE_LABEL: &str = "No role, they join as normal";
pub const ROLE_NOTE: &str = "Anybody joining on this link arrives holding that role, so the link is worth as much as the role is. Set the uses or an expiry unless you mean to hand it out forever. Only roles you have marked as invite-grantable appear here, and only ones below your own.";
pub const REFRESH: &str = "Refresh";
pub const CREATE: &str = "Create invite";
pub const LIST_TITLE: &str = "Active & past invites";
pub const NO_INVITES: &str = "No invites yet.";
pub const REVOKE: &str = "Revoke";
pub const CREATED: &str = "Invite created";
pub const COPIED: &str = "Copied invite link";
pub const COPY_FAILED: &str = "Failed to copy";
pub const UNREACHABLE: &str = "This server has no address anyone else can reach.";
pub const UNREACHABLE_FIX: &str =
    "Add a public IP or hostname under Settings \u{2192} My servers, then copy the invite again.";
pub const UNREACHABLE_MS: i64 = 7_000;
pub const UNREACHABLE_FIX_MS: i64 = 10_000;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn server(port: u16, detected: &[&str], typed: &[&str]) -> AdvertisedServer {
        AdvertisedServer {
            server_port: port,
            advertised_addresses: detected.iter().map(|s| (*s).to_string()).collect(),
            custom_advertised_addresses: typed.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn a_host_loses_its_scheme_and_path() {
        assert_eq!(normalize_host("https://chat.example.com/x/y"), "chat.example.com");
        assert_eq!(normalize_host("WSS://chat.example.com:5000"), "chat.example.com:5000");
        assert_eq!(normalize_host("  chat .example.com "), "chat.example.com");
    }

    #[test]
    fn a_code_loses_its_spaces_and_case() {
        assert_eq!(normalize_code("  AbC 12 "), "abc12");
    }

    #[test]
    fn an_invite_link_names_the_host_and_the_code() {
        assert_eq!(
            invite_link("chat.example.com:5000", Some("Friends")),
            "https://gryt.chat/invite?host=chat.example.com%3A5000&code=friends"
        );
        // No code is the link to a server anyone can join.
        assert_eq!(
            invite_link("chat.example.com", None),
            "https://gryt.chat/invite?host=chat.example.com"
        );
        assert_eq!(
            invite_link("chat.example.com", Some("   ")),
            "https://gryt.chat/invite?host=chat.example.com"
        );
    }

    #[test]
    fn encoding_matches_javascript() {
        // RFC 3986 would encode these and encodeURIComponent does not.
        assert_eq!(encode_uri_component("a!*'()b"), "a!*'()b");
        assert_eq!(encode_uri_component("[::1]:5099"), "%5B%3A%3A1%5D%3A5099");
        assert_eq!(encode_uri_component("\u{e6}"), "%C3%A6");
    }

    #[test]
    fn public_and_private_addresses() {
        for public in ["chat.example.com", "8.8.8.8", "chat.example.com:5000", "[2001:db8::1]:443"] {
            assert!(is_public_host(public), "{public}");
        }
        for private in [
            "localhost",
            "127.0.0.1",
            "10.0.0.4",
            "192.168.1.20",
            "172.20.0.1",
            "100.64.0.1",
            "169.254.1.1",
            "nas",
            "box.local",
            "router.lan",
            "999.1.1.1",
            "[::1]",
            "[fd00::1]",
            "[fe80::1]",
            "",
        ] {
            assert!(!is_public_host(private), "{private}");
        }
    }

    #[test]
    fn a_mapped_ipv4_is_judged_as_ipv4() {
        assert!(is_public_host("[::ffff:8.8.8.8]"));
        assert!(!is_public_host("[::ffff:192.168.1.1]"));
    }

    #[test]
    fn the_whole_loopback_block_is_loopback() {
        for host in ["127.0.0.1:5099", "127.4.5.6", "localhost:3000", "app.localhost", "[::1]:5099", "::1"] {
            assert!(is_loopback_host(host), "{host}");
        }
        for host in ["192.168.1.2", "chat.example.com", "128.0.0.1"] {
            assert!(!is_loopback_host(host), "{host}");
        }
    }

    #[test]
    fn a_reachable_host_is_shared_as_it_is() {
        assert_eq!(
            pick_shareable_host("chat.example.com:5000", None),
            Shareable::Ok("chat.example.com:5000".into())
        );
    }

    #[test]
    fn loopback_with_nothing_better_is_refused() {
        // GRYT-135: a link naming 127.0.0.1 points at whoever opens it.
        assert_eq!(pick_shareable_host("127.0.0.1:5099", None), Shareable::LoopbackOnly);
        let only_loopback = server(5099, &["127.0.0.1"], &[""]);
        assert_eq!(
            pick_shareable_host("127.0.0.1:5099", Some(&only_loopback)),
            Shareable::LoopbackOnly
        );
    }

    #[test]
    fn a_typed_address_beats_a_detected_one_and_takes_the_server_port() {
        let s = server(5099, &["192.168.1.20"], &["chat.example.com"]);
        assert_eq!(
            pick_shareable_host("127.0.0.1:5099", Some(&s)),
            Shareable::Ok("chat.example.com:5099".into())
        );
        let lan_only = server(5099, &["192.168.1.20"], &[]);
        assert_eq!(
            pick_shareable_host("127.0.0.1:5099", Some(&lan_only)),
            Shareable::Ok("192.168.1.20:5099".into())
        );
        let v6 = server(5099, &["fd00::5"], &[]);
        assert_eq!(
            pick_shareable_host("127.0.0.1:5099", Some(&v6)),
            Shareable::Ok("[fd00::5]:5099".into())
        );
    }

    #[test]
    fn an_open_link_never_names_a_lan_address() {
        let lan_only = server(5099, &["192.168.1.20"], &[]);
        assert_eq!(
            open_server_link("127.0.0.1:5099", Some(&lan_only)),
            OpenLink::NoPublicAddress { hosted: true }
        );
        assert_eq!(
            open_server_link("127.0.0.1:5099", None),
            OpenLink::NoPublicAddress { hosted: false }
        );
        let typed = server(5099, &[], &["chat.example.com"]);
        assert_eq!(
            open_server_link("127.0.0.1:5099", Some(&typed)),
            OpenLink::Ok("https://gryt.chat/invite?host=chat.example.com%3A5099".into())
        );
    }

    #[test]
    fn no_link_says_how_to_fix_it_only_when_it_is_yours() {
        assert_eq!(no_link_text(false), NO_PUBLIC_ADDRESS);
        assert!(no_link_text(true).ends_with(ADD_PUBLIC_ADDRESS));
    }

    #[test]
    fn a_row_without_a_code_is_dropped() {
        let list = parse_list(&json!([
            { "code": "abc", "maxUses": 5, "usesRemaining": 3 },
            { "code": "   " },
            { "maxUses": 1 },
            "nonsense",
        ]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].code, "abc");
    }

    #[test]
    fn a_created_invite_goes_on_the_front_once() {
        let mut list = parse_list(&json!([{ "code": "a" }, { "code": "b" }]));
        add_created(&mut list, parse_one(&json!({ "code": "b", "note": "again" })).unwrap());
        assert_eq!(list.iter().map(|i| i.code.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(list[0].note.as_deref(), Some("again"));
    }

    #[test]
    fn revoking_only_touches_the_flag() {
        let mut list = parse_list(&json!([{ "code": "a", "note": "n" }, { "code": "b" }]));
        mark_revoked(&mut list, "a", true);
        assert!(list[0].revoked);
        assert_eq!(list[0].note.as_deref(), Some("n"));
        assert!(!list[1].revoked);
    }

    #[test]
    fn expiry_reads_as_days_hours_minutes() {
        let now = 1_000_000_000_000;
        assert_eq!(format_expiry(None, now), "Never");
        assert_eq!(format_expiry(Some(now), now), "Expired");
        assert_eq!(format_expiry(Some(now - 1), now), "Expired");
        let d = 86_400_000;
        let h = 3_600_000;
        let m = 60_000;
        assert_eq!(format_expiry(Some(now + 2 * d + 3 * h + 4 * m), now), "2d 3h 4m");
        // Whole days and hours drop the minutes.
        assert_eq!(format_expiry(Some(now + d), now), "1d");
        assert_eq!(format_expiry(Some(now + d + h), now), "1d 1h");
        // Under a minute still says something.
        assert_eq!(format_expiry(Some(now + 30_000), now), "0m");
    }

    #[test]
    fn uses_read_three_ways() {
        let limited = parse_one(&json!({ "code": "a", "maxUses": 5, "usesRemaining": 3 })).unwrap();
        assert_eq!(uses(&limited), "3 / 5");
        let unlimited =
            parse_one(&json!({ "code": "a", "maxUses": -1, "usesConsumed": 12 })).unwrap();
        assert_eq!(uses(&unlimited), "12 / \u{221e}");
        let unknown = parse_one(&json!({ "code": "a" })).unwrap();
        assert_eq!(uses(&unknown), "?");
        let no_max = parse_one(&json!({ "code": "a", "usesRemaining": 2 })).unwrap();
        assert_eq!(uses(&no_max), "2");
    }

    #[test]
    fn the_row_line_says_revoked_last() {
        let i = parse_one(&json!({ "code": "a", "maxUses": 1, "usesRemaining": 0, "revoked": true }))
            .unwrap();
        assert_eq!(uses_line(&i, None, 0), "Uses: 0 / 1 \u{b7} Expires: Never \u{b7} Revoked");
    }

    #[test]
    fn the_clock_only_runs_for_a_live_invite_that_expires() {
        let expiring = parse_one(&json!({ "code": "a", "expiresAt": "2026-12-01T00:00:00Z" })).unwrap();
        let revoked =
            parse_one(&json!({ "code": "b", "expiresAt": "2026-12-01T00:00:00Z", "revoked": true }))
                .unwrap();
        let forever = parse_one(&json!({ "code": "c" })).unwrap();
        assert!(needs_tick(&[expiring, forever.clone()]));
        assert!(!needs_tick(&[revoked, forever]));
    }

    #[test]
    fn max_uses_parses_like_parse_int_and_clamps() {
        assert_eq!(max_uses(""), 1);
        assert_eq!(max_uses("5"), 5);
        assert_eq!(max_uses("12abc"), 12);
        assert_eq!(max_uses("abc"), 1);
        // Zero is falsy there, so it falls back to 1 before the clamp.
        assert_eq!(max_uses("0"), 1);
        assert_eq!(max_uses("-5"), 1);
        assert_eq!(max_uses("5000"), 1000);
        assert_eq!(max_uses("  7"), 7);
    }

    #[test]
    fn expiry_hours_only_count_above_zero() {
        assert_eq!(expires_in_hours(""), None);
        assert_eq!(expires_in_hours("24"), Some(24.0));
        assert_eq!(expires_in_hours("1.5"), Some(1.5));
        assert_eq!(expires_in_hours(".5"), Some(0.5));
        assert_eq!(expires_in_hours("24h"), Some(24.0));
        assert_eq!(expires_in_hours("0"), None);
        assert_eq!(expires_in_hours("-3"), None);
        assert_eq!(expires_in_hours("soon"), None);
    }

    #[test]
    fn the_code_field_keeps_only_what_a_code_can_hold() {
        assert_eq!(filter_code_input("My Code!_2-x"), "MyCode_2-x");
    }

    #[test]
    fn a_create_payload_with_limits() {
        let p = create_payload(&Draft {
            max_uses: "5".into(),
            expires_in_hours: "24".into(),
            custom_code: " Friends ".into(),
            note: " for the band ".into(),
            grants_role: "member".into(),
            ..Draft::default()
        });
        assert_eq!(p["maxUses"], 5);
        assert!(p.get("infinite").is_none());
        assert_eq!(p["expiresInHours"], 24.0);
        assert_eq!(p["customCode"], "friends");
        assert_eq!(p["note"], "for the band");
        assert_eq!(p["grantsRole"], "member");
    }

    #[test]
    fn a_create_payload_left_blank() {
        let p = create_payload(&Draft { infinite: true, ..Draft::default() });
        assert_eq!(p["infinite"], true);
        assert!(p.get("maxUses").is_none());
        // Left out rather than null, the way `undefined` serialises.
        assert!(p.get("expiresInHours").is_none());
        assert!(p["note"].is_null());
        assert!(p["customCode"].is_null());
        assert!(p["grantsRole"].is_null());
    }

    #[test]
    fn only_invite_grantable_roles_are_offered() {
        let defs: Vec<Definition> = serde_json::from_value(json!([
            { "id": "member", "name": "Member", "grantableByInvite": true },
            { "id": "admin", "name": "Admin" },
            { "id": "guest", "name": "Guest", "grantableByInvite": false },
        ]))
        .unwrap();
        assert_eq!(grantable(&defs), vec![("member".to_string(), "Member".to_string())]);
    }

    #[test]
    fn copying_on_loopback_with_nothing_better_is_refused() {
        assert_eq!(copy("127.0.0.1:5099", None, "abc"), Copy::Refused);
    }

    #[test]
    fn copying_names_the_other_host_when_it_had_to_pick_one() {
        assert_eq!(
            copy("chat.example.com", None, "abc"),
            Copy::Link {
                url: "https://gryt.chat/invite?host=chat.example.com&code=abc".into(),
                toast: COPIED.into(),
            }
        );
        let s = server(5099, &[], &["chat.example.com"]);
        match copy("127.0.0.1:5099", Some(&s), "abc") {
            Copy::Link { toast, .. } => {
                assert_eq!(toast, "Copied invite link for chat.example.com:5099")
            }
            other => panic!("{other:?}"),
        }
    }
}
