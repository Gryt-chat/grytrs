//! `import/discord/content.ts`: Discord's text and embeds as Gryt shows them.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

use crate::js;

const MESSAGE_MAX: usize = 4000;

fn display_name(user: Option<&Value>) -> Option<String> {
    let nickname = user.and_then(|u| u.get("nickname"));
    let name = if js::truthy(nickname) { nickname } else { user.and_then(|u| u.get("name")) };
    name.and_then(Value::as_str).map(js::trim).filter(|n| !n.is_empty()).map(String::from)
}

/// `toISOString`, with the six-digit years JS writes outside 0 to 9999.
fn js_iso(ms: i64) -> String {
    let s = crate::time::iso(ms);
    let (year, rest) = s.split_at(s.len() - 20);
    let y: i64 = year.parse().unwrap_or(0);
    match y {
        0..=9999 => s,
        ..0 => format!("-{:06}{rest}", -y),
        _ => format!("+{y:06}{rest}"),
    }
}

/// DCE flattens mentions and emoji unless run with `--markdown false`, which keeps Discord's raw
/// forms. Those are turned into what the flattened export would say.
pub(crate) fn rewrite_markup(content: &str, mentions: Option<&Value>, channel_names: &HashMap<String, String>) -> String {
    static RES: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        ["<@!?([0-9]{1,20})>", "<@&([0-9]{1,20})>", "<#([0-9]{1,20})>", "<a?:([A-Za-z0-9_~-]{1,64}):[0-9]{1,20}>", "<t:(-?[0-9]{1,13})(?::[tTdDfFR])?>"].map(|r| Regex::new(r).expect("a fixed pattern"))
    });
    let mut by_id = HashMap::new();
    for m in mentions.and_then(Value::as_array).into_iter().flatten() {
        if let (Some(id), Some(name)) = (m.get("id").and_then(Value::as_str).filter(|i| !i.is_empty()), display_name(Some(m))) {
            by_id.insert(id.to_string(), name);
        }
    }
    let s = RES[0].replace_all(content, |c: &Captures| format!("@{}", by_id.get(&c[1]).map_or("unknown-user", String::as_str)));
    let s = RES[1].replace_all(&s, "@role");
    let s = RES[2].replace_all(&s, |c: &Captures| format!("#{}", channel_names.get(&c[1]).map_or("unknown-channel", String::as_str)));
    let s = RES[3].replace_all(&s, ":$1:");
    RES[4]
        .replace_all(&s, |c: &Captures| {
            let ms = c[1].parse::<i64>().unwrap_or(0) * 1000;
            if ms.abs() > 8_640_000_000_000_000 { c[1].to_string() } else { js_iso(ms).replace(".000Z", "Z") }
        })
        .into_owned()
}

/// The imported author's name as Gryt shows it. Never empty, since the row needs one.
pub(crate) fn author_name(user: Option<&Value>) -> String {
    js::slice(&display_name(user).unwrap_or_else(|| "Discord user".into()), 64).to_string()
}

/// Link previews come back as embeds. Gryt draws its own from the URL in the text, so those are skipped.
pub(crate) fn is_link_preview(embed: &Value, content: &str) -> bool {
    let canonical = |k: &str| embed.get(k).and_then(|i| i.get("canonicalUrl"));
    let url = [embed.get("url"), canonical("image"), canonical("video")].into_iter().flatten().find(|v| !v.is_null());
    url.is_some_and(|u| js::truthy(Some(u)) && content.contains(&js::string(u)))
}

pub(crate) fn has_card_content(embed: &Value) -> bool {
    let fields = embed.get("fields").map_or(0, |f| f.as_array().map(Vec::len).or_else(|| f.as_str().map(js::len)).unwrap_or(0));
    let t = |v: Option<&Value>| js::truthy(v);
    t(embed.get("title")) || t(embed.get("description")) || t(embed.get("author").and_then(|a| a.get("name"))) || fields > 0 || t(embed.get("footer").and_then(|f| f.get("text")))
}

pub(crate) fn hex_color(v: Option<&Value>) -> Option<String> {
    v?.as_str().filter(|s| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_lowercase)
}

pub(crate) fn http_url(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str().filter(|s| js::len(s) <= 2048)?;
    url::Url::parse(s).ok().filter(|u| u.scheme() == "https" || u.scheme() == "http").map(String::from)
}

/// `clip`: trimmed, cut to `max` UTF-16 units, and nothing when it's empty.
pub(crate) fn clip(v: Option<&Value>, max: usize) -> Option<String> {
    let t = js::trim(v?.as_str()?);
    (!t.is_empty()).then(|| js::slice(t, max).to_string())
}

/// The message text with notes about what didn't come across, within the cap.
pub(crate) fn compose_text(content: &str, notes: &[String]) -> Option<String> {
    let parts: Vec<&str> = std::iter::once(js::trim(content)).chain(notes.iter().map(String::as_str)).filter(|p| !p.is_empty()).collect();
    (!parts.is_empty()).then(|| js::slice(&parts.join("\n"), MESSAGE_MAX).to_string())
}

/// Only what Gryt's emoji names allow. The JS regex works on UTF-16 units, so a pair is two.
pub(crate) fn emoji_name(name: Option<&Value>) -> Option<String> {
    let clean: String = name?.as_str()?.chars().flat_map(|c| if c.is_ascii_alphanumeric() || c == '_' { vec![c] } else { vec!['_'; c.len_utf16()] }).take(32).collect();
    (clean.len() >= 2).then_some(clean)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    #[test]
    fn markup_reads_as_dce_flattens_it() {
        let names = HashMap::from([("9".to_string(), "general".to_string())]);
        let mentions = json!([{ "id": "1", "name": "kari", "nickname": " Kari " }, { "id": "2", "name": "" }]);
        let got = super::rewrite_markup("<@1> <@!2> <@&3> <#9> <#8> <a:wave:12> <t:0:R> <t:-62198755200> <t:253402300800> <t:9999999999999>", Some(&mentions), &names);
        assert_eq!(got, "@Kari @unknown-user @role #general #unknown-channel :wave: 1970-01-01T00:00:00Z -000001-01-01T00:00:00Z +010000-01-01T00:00:00Z 9999999999999");
    }

    #[test]
    fn small_helpers_match_ts() {
        assert_eq!(super::author_name(None), "Discord user");
        assert_eq!(super::emoji_name(Some(&json!("a😀b-c"))).as_deref(), Some("a__b_c"));
        assert_eq!(super::emoji_name(Some(&json!("é"))), None);
        assert_eq!(super::hex_color(Some(&json!("#ABCDEF"))).as_deref(), Some("#abcdef"));
        assert_eq!(super::http_url(Some(&json!("HTTPS://Example.com"))).as_deref(), Some("https://example.com/"));
        assert_eq!(super::http_url(Some(&json!("ftp://x"))), None);
        assert_eq!(super::compose_text("  ", &[]), None);
        assert_eq!(super::compose_text(" hi ", &["*(x)*".into()]).as_deref(), Some("hi\n*(x)*"));
        assert!(super::is_link_preview(&json!({ "url": null, "image": { "canonicalUrl": "https://a" } }), "see https://a"));
        assert!(!super::has_card_content(&json!({ "fields": [], "title": "" })));
    }
}
