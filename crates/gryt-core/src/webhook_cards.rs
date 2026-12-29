pub fn from_webhook(sender: Option<&str>) -> bool {
    sender.is_some_and(|id| id.starts_with("webhook:"))
}

pub fn colour(colour: Option<&str>) -> Option<u32> {
    let hex = colour?.strip_prefix('#')?;
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
}

// A card's links come from whoever holds the webhook's address, so only plain web links open.
pub fn openable(url: Option<&str>) -> Option<String> {
    let url = url?.trim();
    let rest = ["http://", "https://"].iter().find_map(|p| url.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &url[p.len()..]))?;
    (!rest.is_empty() && !rest.chars().any(char::is_whitespace)).then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_open() {
        assert_eq!(openable(Some(" HTTPS://example.com/a ")).as_deref(), Some("HTTPS://example.com/a"));
        for bad in ["javascript:alert(1)", "https://", "https://a b", "file:///etc/passwd"] {
            assert!(openable(Some(bad)).is_none(), "{bad}");
        }
        assert_eq!((colour(Some("#ff8800")), colour(Some("#f80")), colour(Some("red"))), (Some(0xff8800), None, None));
        assert!(from_webhook(Some("webhook:1")) && !from_webhook(Some("user_1")) && !from_webhook(None));
    }
}
