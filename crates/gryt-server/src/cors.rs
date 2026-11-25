//! The TS server's `config/cors.ts`, for REST and for the socket upgrade.

use hyper::header::{HeaderMap, HeaderValue};

/// Whether `origin` is http(s) at exactly `host`, port included.
fn origin_is_host(origin: &str, host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    let Some(rest) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else {
        return false;
    };
    // An origin has no path, but URL() would accept one, so compare up to it.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let default_port = if origin.starts_with("https") { ":443" } else { ":80" };
    let authority = authority.strip_suffix(default_port).unwrap_or(authority);
    authority.eq_ignore_ascii_case(host)
}

/// `host` is what lets a native app in: the phone's WebSocket sets `Origin` to
/// the server itself. The exact host, never a suffix match.
pub fn origin_allowed(origin: &str, allowed: &[String], host: Option<&str>) -> bool {
    allowed.iter().any(|a| a == "*" || a == origin) || origin == "null" || host.is_some_and(|h| origin_is_host(origin, h))
}

/// Vary goes on every response, allowed origin or not, because a cached
/// response to an `<img>` carries no Origin.
pub fn apply(headers: &mut HeaderMap, origin: Option<&str>, allowed: &[String], host: Option<&str>) {
    headers.insert("vary", HeaderValue::from_static("Origin"));
    let Some(origin) = origin.filter(|o| origin_allowed(o, allowed, host)) else { return };
    let Ok(value) = HeaderValue::from_str(origin) else { return };
    headers.insert("access-control-allow-origin", value);
    headers.insert("access-control-allow-methods", HeaderValue::from_static("GET,POST,PUT,PATCH,DELETE,OPTIONS"));
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static("Authorization,Content-Type,Accept,Origin,X-Requested-With"),
    );
    headers.insert("access-control-expose-headers", HeaderValue::from_static("Retry-After"));
    headers.insert("access-control-max-age", HeaderValue::from_static("600"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn listed_null_and_star_are_allowed() {
        let allowed = list(&["https://app.gryt.chat"]);
        assert!(origin_allowed("https://app.gryt.chat", &allowed, None));
        assert!(origin_allowed("null", &allowed, None));
        assert!(!origin_allowed("https://evil.test", &allowed, None));
        assert!(origin_allowed("https://evil.test", &list(&["*"]), None));
    }

    #[test]
    fn own_host_needs_the_exact_port() {
        let none: Vec<String> = Vec::new();
        assert!(origin_allowed("http://10.0.0.2:5001", &none, Some("10.0.0.2:5001")));
        assert!(!origin_allowed("http://10.0.0.2:5002", &none, Some("10.0.0.2:5001")));
        assert!(origin_allowed("https://Chat.Example", &none, Some("chat.example")));
        assert!(origin_allowed("https://chat.example:443", &none, Some("chat.example")));
        assert!(!origin_allowed("https://chat.example.evil", &none, Some("chat.example")));
        assert!(!origin_allowed("ws://chat.example", &none, Some("chat.example")));
        assert!(!origin_allowed("http://x", &none, Some("")));
    }

    #[test]
    fn vary_is_always_set_and_cors_only_when_allowed() {
        let allowed = list(&["https://app.gryt.chat"]);
        let mut h = HeaderMap::new();
        apply(&mut h, Some("https://evil.test"), &allowed, None);
        assert_eq!(h.get("vary").unwrap(), "Origin");
        assert!(h.get("access-control-allow-origin").is_none());
        apply(&mut h, Some("https://app.gryt.chat"), &allowed, None);
        assert_eq!(h.get("access-control-allow-origin").unwrap(), "https://app.gryt.chat");
    }
}
