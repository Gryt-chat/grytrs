//! `handleDeepLink` and `parseLookLink` from Gryt's `electron/main.ts`: what a `gryt://` link
//! asks for. An invite opens the join dialog, a card or an owl opens the page that shows it,
//! and anything else is the sign-in coming back.

pub const PROTOCOL: &str = "gryt";
pub const NO_CARD: &str = "That link had no card in it.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLink {
    /// `welcome=1` from the Cloud console's Open in Gryt: the owner's first open.
    Invite { host: String, code: String, welcome: bool },
    /// A card style as the card builder writes its query string.
    Card(String),
    /// An owl as a worn code.
    Owl(String),
    Auth(String),
}

/// `new URL(url).hostname` for a `gryt:` link: what follows `//`, up to a path, query or hash.
fn hostname(url: &str) -> String {
    let rest = url.splitn(2, "://").nth(1).unwrap_or_default();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[..end].to_ascii_lowercase()
}

/// `URL.search` without its `?`, before any hash.
fn query(url: &str) -> &str {
    let before_hash = url.split('#').next().unwrap_or_default();
    before_hash.split_once('?').map_or("", |(_, q)| q)
}

fn param(url: &str, key: &str) -> Option<String> {
    crate::js::search_params(query(url)).into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// `parseLookLink`: only plain, short values pass.
fn look(url: &str) -> Option<DeepLink> {
    if hostname(url) == "card" {
        let q = query(url);
        let plain = q.bytes().all(|b| b.is_ascii_alphanumeric() || b"=&%._-".contains(&b));
        return (!q.is_empty() && q.len() <= 600 && plain).then(|| DeepLink::Card(q.to_string()));
    }
    let worn = param(url, "worn").unwrap_or_default();
    let plain = worn.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (!worn.is_empty() && worn.len() <= 200 && plain).then_some(DeepLink::Owl(worn))
}

/// `handleDeepLink`: None for anything that isn't a `gryt://` link or that carries nothing.
pub fn parse(url: &str) -> Option<DeepLink> {
    let prefix = format!("{PROTOCOL}://");
    if !url.starts_with(&prefix) {
        return None;
    }
    let after = &url[prefix.len()..];
    if after.starts_with("invite") {
        let host = param(url, "host").unwrap_or_default();
        // No code is still an invite: a server anyone can join is shared by its address alone.
        return (!host.is_empty()).then(|| DeepLink::Invite { host, code: param(url, "code").unwrap_or_default(), welcome: param(url, "welcome").as_deref() == Some("1") });
    }
    if after.starts_with("card") || after.starts_with("owl") {
        return look(url);
    }
    Some(DeepLink::Auth(url.to_string()))
}

/// The link in a launch's arguments, as a cold start on Windows delivers it.
pub fn in_args<'a>(args: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let prefix = format!("{PROTOCOL}://");
    args.into_iter().find(|a| a.starts_with(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_need_a_host_and_take_a_code() {
        assert_eq!(
            parse("gryt://invite?host=127.0.0.1:5099&code=abc"),
            Some(DeepLink::Invite { host: "127.0.0.1:5099".into(), code: "abc".into(), welcome: false })
        );
        assert_eq!(parse("gryt://invite?host=chat.example.com"), Some(DeepLink::Invite { host: "chat.example.com".into(), code: String::new(), welcome: false }));
        assert_eq!(parse("gryt://invite?host=a.gryt.host&welcome=1"), Some(DeepLink::Invite { host: "a.gryt.host".into(), code: String::new(), welcome: true }));
        assert_eq!(parse("gryt://invite?code=abc"), None);
        assert_eq!(parse("https://gryt.chat/invite?host=x"), None);
    }

    #[test]
    fn looks_pass_only_plain_short_values() {
        assert_eq!(parse("gryt://owl?worn=----aw----acabab"), Some(DeepLink::Owl("----aw----acabab".into())));
        assert_eq!(parse("gryt://owl?worn=<script>"), None);
        assert_eq!(parse(&format!("gryt://owl?worn={}", "a".repeat(201))), None);
        assert_eq!(parse("gryt://card?f=owl&c1=%23968ff8"), Some(DeepLink::Card("f=owl&c1=%23968ff8".into())));
        assert_eq!(parse("gryt://card?f=<b>"), None);
        assert_eq!(parse("gryt://card"), None);
        assert_eq!(parse(&format!("gryt://card?{}", "a".repeat(601))), None);
        // `parseLookLink` reads anything that isn't the card host as an owl.
        assert_eq!(parse("gryt://cards?worn=ab"), Some(DeepLink::Owl("ab".into())));
    }

    #[test]
    fn the_rest_is_the_sign_in_coming_back() {
        assert_eq!(parse("gryt://auth/callback?code=x"), Some(DeepLink::Auth("gryt://auth/callback?code=x".into())));
        assert_eq!(in_args(["--debug-port", "7777", "gryt://owl?worn=ab"]), Some("gryt://owl?worn=ab"));
        assert_eq!(in_args(["127.0.0.1:5099"]), None);
    }
}
