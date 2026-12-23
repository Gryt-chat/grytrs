pub const PRIVATE_CHANNEL: &str = "#private-channel";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    User(String),
    Everyone,
    Here,
    Role(String),
    Channel {
        id: String,
        host: Option<String>,
    },
}

fn role_id(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return false;
    }
    s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn channel_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn host(s: &str) -> bool {
    let (name, port) = match s.split_once(':') {
        Some((n, p)) => (n, Some(p)),
        None => (s, None),
    };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return false;
    }
    match port {
        None => true,
        Some(p) => !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()),
    }
}

pub fn target(href: &str) -> Option<Target> {
    if let Some(id) = href.strip_prefix("mention:") {
        return match id {
            "everyone" => Some(Target::Everyone),
            "here" => Some(Target::Here),
            "" => None,
            _ => Some(Target::User(id.to_string())),
        };
    }
    if let Some(id) = href.strip_prefix("role:") {
        return role_id(id).then(|| Target::Role(id.to_string()));
    }
    if let Some(reference) = href.strip_prefix("channel:") {
        let (h, id) = match reference.rfind('/') {
            Some(at) => (Some(&reference[..at]), &reference[at + 1..]),
            None => (None, reference),
        };
        if !channel_id(id) {
            return None;
        }
        if h.is_some_and(|h| !host(h)) {
            return None;
        }
        return Some(Target::Channel {
            id: id.to_string(),
            host: h.map(str::to_string),
        });
    }
    None
}

// Where a member mention ends when it was stored without its `)`, which older messages can be.
pub fn unclosed(href: &str) -> Option<usize> {
    let id = href.strip_prefix("mention:user_")?.as_bytes().get(..36)?;
    let uuid = id.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() });
    let end = "mention:user_".len() + 36;
    (uuid && !href[end..].starts_with(')')).then_some(end)
}

pub fn channel_href(id: &str, host: Option<&str>) -> String {
    match host {
        Some(h) => format!("channel:{h}/{id}"),
        None => format!("channel:{id}"),
    }
}

fn links(text: &str) -> Vec<(std::ops::Range<usize>, &str, &str)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'[' {
            i += 1;
            continue;
        }
        let Some(close) = text[i + 1..].find("](").map(|n| i + 1 + n) else {
            i += 1;
            continue;
        };
        let label = &text[i + 1..close];
        if label.contains('\n') || label.contains(']') {
            i += 1;
            continue;
        }
        let from = close + 2;
        let Some(end) = text[from..]
            .find(|c: char| c == ')' || c.is_whitespace())
            .map(|n| from + n)
        else {
            i += 1;
            continue;
        };
        if bytes[end] != b')' {
            i += 1;
            continue;
        }
        out.push((i..end + 1, label, &text[from..end]));
        i = end + 1;
    }
    out
}

fn without_literals(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    for r in literal_ranges(text) {
        out.push_str(&text[kept..r.start]);
        out.push(' ');
        kept = r.end;
    }
    out.push_str(&text[kept..]);
    out
}

fn literal_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let end = if text[i..].starts_with("```") || text[i..].starts_with("~~~") {
            let fence = &text[i..i + 3];
            Some(text[i + 3..].find(fence).map_or(b.len(), |n| i + 3 + n + 3))
        } else if b[i] == b'`' {
            text[i + 1..].find(['`', '\n']).filter(|&n| b[i + 1 + n] == b'`').map(|n| i + 1 + n + 1)
        } else {
            None
        };
        match end {
            Some(end) => {
                out.push(i..end);
                i = end;
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

pub fn mass_mention_hits(text: &str, suppress_everyone: bool, role_ids: &[String]) -> bool {
    let prose = without_literals(text);
    links(&prose).into_iter().any(|(_, _, href)| match target(href) {
        Some(Target::Everyone | Target::Here) => !suppress_everyone,
        Some(Target::Role(id)) => role_ids.contains(&id),
        _ => false,
    })
}

pub fn mentions_viewer(text: &str, text_fallback: bool, sender: Option<&str>, viewer_id: Option<&str>, mass: Option<(bool, &[String])>) -> bool {
    let Some(viewer) = viewer_id.filter(|v| !v.is_empty()) else { return false };
    if text.is_empty() || text_fallback {
        return false;
    }
    if text.contains(&format!("(mention:{viewer})")) {
        return true;
    }
    let person = sender.is_some_and(|s| !s.is_empty() && s != "system" && !s.starts_with("webhook:"));
    person && mass.is_some_and(|(suppress, roles)| mass_mention_hits(text, suppress, roles))
}

// What a notification asks, as the server pings: the mention link, a mass or role mention, or a plain `@nickname`.
pub fn mentions_member(text: &str, sender: Option<&str>, me: Option<&str>, nickname: Option<&str>, suppress_everyone: bool, role_ids: &[String]) -> bool {
    let person = sender.is_some_and(|s| !s.is_empty() && s != "system" && !s.starts_with("webhook:"));
    if !text.contains('@') || !person {
        return false;
    }
    if me.is_some_and(|me| !me.is_empty() && text.contains(&format!("(mention:{me})"))) {
        return true;
    }
    if mass_mention_hits(text, suppress_everyone, role_ids) {
        return true;
    }
    let Some(nickname) = nickname.map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) else { return false };
    let lower = text.to_lowercase();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    let needle = format!("@{nickname}");
    let mut from = 0;
    while let Some(at) = lower[from..].find(&needle).map(|n| from + n) {
        if !word(lower[..at].chars().next_back()) && !word(lower[at + needle.len()..].chars().next()) {
            return true;
        }
        from = at + 1;
    }
    false
}

fn plain_mention_tokens(text: &str, channel_name: &dyn Fn(&str, Option<&str>) -> Option<String>) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    for (range, label, href) in links(text) {
        let Some(t) = target(href) else { continue };
        if matches!(t, Target::User(_)) {
            continue;
        }
        out.push_str(&text[cursor..range.start]);
        match t {
            Target::Everyone => out.push_str("@everyone"),
            Target::Here => out.push_str("@here"),
            Target::Role(_) => {
                let name = label.trim().trim_start_matches('@');
                if name.is_empty() {
                    out.push_str("@role");
                } else {
                    out.push('@');
                    out.push_str(name);
                }
            }
            Target::Channel { id, host } => match channel_name(&id, host.as_deref()) {
                Some(name) => out.push_str(&format!("#{name}")),
                None => out.push_str(PRIVATE_CHANNEL),
            },
            Target::User(_) => unreachable!("skipped above"),
        }
        cursor = range.end;
    }
    out.push_str(&text[cursor..]);
    out
}

pub fn mention_to_plain(label: &str) -> String {
    let name = label.trim().trim_start_matches('@');
    if name.is_empty() {
        "@someone".to_string()
    } else {
        format!("@{name}")
    }
}

fn fenced<'a>(s: &'a str, d: &str) -> Option<(&'a str, &'a str)> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d)?;
    Some((&body[..end], &body[end + d.len()..]))
}

fn strip_inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut matched = false;
        for d in ["```", "***", "___", "**", "__", "~~", "`", "*", "_"] {
            if let Some((inner, tail)) = fenced(rest, d) {
                let inner = if d == "```" {
                    match inner.split_once('\n') {
                        Some((first, body)) if !first.contains(' ') => body.trim(),
                        _ => inner.trim(),
                    }
                } else {
                    inner
                };
                out.push_str(&strip_inline(inner));
                rest = tail;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        let c = rest.chars().next().expect("not empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn strip_leader(line: &str) -> &str {
    let body = line.trim_start_matches(' ');
    if line.len() - body.len() > 3 {
        return line;
    }
    let after_hashes = body.trim_start_matches('#');
    if !std::ptr::eq(after_hashes, body) && body.len() - after_hashes.len() <= 6 {
        if let Some(rest) = after_hashes.strip_prefix(|c: char| c == ' ' || c == '\t') {
            return rest.trim_start();
        }
    }
    if let Some(rest) = body.strip_prefix('>') {
        return rest.strip_prefix(' ').unwrap_or(rest);
    }
    for b in ['-', '*', '+'] {
        if let Some(rest) = body.strip_prefix(b) {
            if rest.starts_with(' ') || rest.starts_with('\t') {
                return rest.trim_start();
            }
        }
    }
    let digits: String = body.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() {
        let after = &body[digits.len()..];
        if let Some(rest) = after.strip_prefix(['.', ')']) {
            if rest.starts_with(' ') || rest.starts_with('\t') {
                return rest.trim_start();
            }
        }
    }
    line
}

pub fn plain_text(raw: &str, channel_name: &dyn Fn(&str, Option<&str>) -> Option<String>) -> String {
    let text = plain_mention_tokens(raw, channel_name);

    let mut out = String::new();
    let mut cursor = 0;
    for (range, label, href) in links(&text) {
        out.push_str(&text[cursor..range.start]);
        let image = text[..range.start].ends_with('!');
        if href.starts_with("mention:") {
            out.push_str(&mention_to_plain(label));
        } else if image {
            out.truncate(out.len() - 1);
            out.push_str(label.trim());
        } else {
            out.push_str(label.trim());
        }
        cursor = range.end;
    }
    out.push_str(&text[cursor..]);

    let out = strip_inline(&out);
    let out: Vec<&str> = out.lines().map(strip_leader).collect();
    out.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_mention_without_its_end_still_ends() {
        let id = "mention:user_00000000-0000-4000-8000-00000000000a";
        assert_eq!(unclosed(id), Some(id.len()));
        assert_eq!(unclosed(&format!("{id} hi (there)")), Some(id.len()));
        for whole in [format!("{id})"), "mention:user_1".into(), "mention:everyone".into(), "https://gryt.chat".into(), format!("mention:user_{}", "é".repeat(30))] {
            assert_eq!(unclosed(&whole), None, "{whole}");
        }
    }

    #[test]
    fn a_plain_at_nickname_names_a_member_as_the_server_pings() {
        let me = |text: &str| mentions_member(text, Some("kari"), Some("u1"), Some(" Sivert "), false, &[]);
        assert!(me("hey @sivert, look"));
        assert!(me("@SIVERT"));
        assert!(!me("mail sivert@example.com"));
        assert!(!me("@sivertsen is someone else"));
        assert!(!me("a@sivert"));
        assert!(me("[@Sivert](mention:u1)"));
        assert!(!me("[Sivert](mention:u1)"), "no @, as the web client");
        assert!(me("[@all](mention:everyone)"));
        assert!(!mentions_member("@sivert", Some("system"), Some("u1"), Some("sivert"), false, &[]));
        assert!(!mentions_member("@sivert", Some("kari"), Some("u1"), None, false, &[]));
    }

    #[test]
    fn a_longer_id_is_not_the_viewer() {
        let me = |text: &str| mentions_viewer(text, false, Some("kari"), Some("u1"), None);
        assert!(me("hi [@Sivert](mention:u1)"));
        assert!(!me("hi [@Kari](mention:u12)"));
    }

    fn none(_: &str, _: Option<&str>) -> Option<String> {
        None
    }

    #[test]
    fn mention_schemes() {
        assert_eq!(target("mention:abc"), Some(Target::User("abc".into())));
        assert_eq!(target("mention:everyone"), Some(Target::Everyone));
        assert_eq!(target("mention:here"), Some(Target::Here));
        assert_eq!(target("mention:"), None);
        assert_eq!(target("role:mods"), Some(Target::Role("mods".into())));
        assert_eq!(target("role:Mods"), None, "role ids are lower case");
        assert_eq!(
            target("channel:general"),
            Some(Target::Channel { id: "general".into(), host: None })
        );
        assert_eq!(
            target("channel:gryt.chat:5099/general"),
            Some(Target::Channel {
                id: "general".into(),
                host: Some("gryt.chat:5099".into())
            })
        );
        assert_eq!(target("https://gryt.chat"), None);
    }

    #[test]
    fn channel_href_round_trips() {
        assert_eq!(
            target(&channel_href("general", Some("gryt.chat"))),
            Some(Target::Channel {
                id: "general".into(),
                host: Some("gryt.chat".into())
            })
        );
    }

    #[test]
    fn a_user_mention_reads_as_its_label() {
        assert_eq!(plain_text("hey [@sivert](mention:abc)", &none), "hey @sivert");
        assert_eq!(plain_text("[](mention:abc)", &none), "@someone");
    }

    #[test]
    fn mass_and_role_mentions_read_as_words() {
        assert_eq!(
            plain_text("[@everyone](mention:everyone) up?", &none),
            "@everyone up?"
        );
        assert_eq!(plain_text("[@mods](role:mods)", &none), "@mods");
    }

    #[test]
    fn an_unseen_channel_keeps_its_name_back() {
        assert_eq!(plain_text("see [#x](channel:secret)", &none), "see #private-channel");
        let known = |id: &str, _: Option<&str>| (id == "secret").then(|| "general".to_string());
        assert_eq!(plain_text("see [#x](channel:secret)", &known), "see #general");
    }

    #[test]
    fn markdown_syntax_goes() {
        assert_eq!(plain_text("**bold** and `code`", &none), "bold and code");
        assert_eq!(plain_text("## Heading", &none), "Heading");
        assert_eq!(plain_text("> quoted", &none), "quoted");
        assert_eq!(plain_text("- one\n- two", &none), "one\ntwo");
        assert_eq!(plain_text("[docs](https://docs.gryt.chat)", &none), "docs");
        assert_eq!(plain_text("![alt](https://x/y.png)", &none), "alt");
    }
}
