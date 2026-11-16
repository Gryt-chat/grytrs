//! `packages/lib/mentionTokens.ts` and the plain-text pass out of
//! `packages/lib/desktopNotification.ts`.
//!
//! A mention is a Markdown link whose target is a scheme the server writes:
//! `[@sivert](mention:abc)`, `[@everyone](mention:everyone)`,
//! `[@mods](role:mods)`, `[#general](channel:general)`. Nothing in the text
//! says who was pinged — the server only writes the link when it pinged, so
//! the text is the answer.

/// Shown for a channel the reader cannot see, so its name never reaches them.
pub const PRIVATE_CHANNEL: &str = "#private-channel";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    User(String),
    Everyone,
    Here,
    Role(String),
    /// No host means this server.
    Channel {
        id: String,
        host: Option<String>,
    },
}

/// `^[a-z0-9][a-z0-9_-]{0,31}$`.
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

/// `^[A-Za-z0-9_-]{1,64}$`.
fn channel_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `^[A-Za-z0-9.-]+(:[0-9]{1,5})?$`.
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

/// The href a channel mention is written with.
pub fn channel_href(id: &str, host: Option<&str>) -> String {
    match host {
        Some(h) => format!("channel:{h}/{id}"),
        None => format!("channel:{id}"),
    }
}

/// `[label](href)` as `(whole_range, label, href)`, left to right. Code spans
/// are not skipped here; `plain_text` strips them afterwards, and
/// `markdown::inline` never reaches a link inside one.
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

/// `LITERAL`: a fence up to its own close or the end, or inline code, each swapped for a space.
fn without_literals(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut kept) = (0, 0);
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
                out.push_str(&text[kept..i]);
                out.push(' ');
                i = end;
                kept = end;
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push_str(&text[kept..]);
    out
}

/// `massMentionHits`: @everyone or @here the reader hasn't muted, or a role they hold.
/// Code doesn't count.
pub fn mass_mention_hits(text: &str, suppress_everyone: bool, role_ids: &[String]) -> bool {
    let prose = without_literals(text);
    links(&prose).into_iter().any(|(_, _, href)| match target(href) {
        Some(Target::Everyone | Target::Here) => !suppress_everyone,
        Some(Target::Role(id)) => role_ids.contains(&id),
        _ => false,
    })
}

/// `mentionsViewer`: whether a message names the reader, which tints its row. A mass mention
/// only counts from a person, not the system or a webhook. `mass` is `(suppressEveryone, roleIds)`.
pub fn mentions_viewer(text: &str, text_fallback: bool, sender: Option<&str>, viewer_id: Option<&str>, mass: Option<(bool, &[String])>) -> bool {
    let Some(viewer) = viewer_id.filter(|v| !v.is_empty()) else { return false };
    if text.is_empty() || text_fallback {
        return false;
    }
    if text.contains(&format!("mention:{viewer}")) {
        return true;
    }
    let person = sender.is_some_and(|s| !s.is_empty() && s != "system" && !s.starts_with("webhook:"));
    person && mass.is_some_and(|(suppress, roles)| mass_mention_hits(text, suppress, roles))
}

/// `plainMentionTokens`: mass, role and channel links become words. A user
/// link is left for the caller, which is what `toPlainNotificationText` wants.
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

/// An empty label (a stripped nickname) reads as `@someone` rather than
/// nothing.
fn mention_to_plain(label: &str) -> String {
    let name = label.trim().trim_start_matches('@');
    if name.is_empty() {
        "@someone".to_string()
    } else {
        format!("@{name}")
    }
}

/// Everything between `d` and the next `d`, with what follows.
fn fenced<'a>(s: &'a str, d: &str) -> Option<(&'a str, &'a str)> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d)?;
    Some((&body[..end], &body[end + d.len()..]))
}

/// Emphasis, strikethrough and code taken out, longest markers first so `**`
/// is not read as two `*`.
fn strip_inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut matched = false;
        for d in ["```", "***", "___", "**", "__", "~~", "`", "*", "_"] {
            if let Some((inner, tail)) = fenced(rest, d) {
                let inner = if d == "```" {
                    // A fenced block may open with a language word.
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

/// `^ {0,3}` then a heading, a quote marker or a list bullet.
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

/// `toPlainNotificationText`: the message text as words. Mentions resolve to a
/// name and Markdown syntax is gone. What the reply preview shows.
pub fn plain_text(raw: &str, channel_name: &dyn Fn(&str, Option<&str>) -> Option<String>) -> String {
    let text = plain_mention_tokens(raw, channel_name);

    // Mentions before generic links: both are `[...](...)`, and a mention must
    // not be read as a link whose "url" happens to be an id.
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
