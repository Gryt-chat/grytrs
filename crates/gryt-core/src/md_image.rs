//! What `MarkdownRenderer`'s `img` does with `![alt](src)`: `imageIsLocal`,
//! `isGrytEmojiUrl` and the custom-emoji test on the alt text.
//!
//! Both helpers lean on `new URL(...)`, so this reads a URL the way the WHATWG
//! parser does for what they look at: the host with its default port dropped,
//! IPv4 shorthand spelled out, and the path with dot segments resolved.

const SPECIAL: [(&str, Option<u16>); 6] =
    [("http", Some(80)), ("https", Some(443)), ("ws", Some(80)), ("wss", Some(443)), ("ftp", Some(21)), ("file", None)];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub scheme: String,
    /// `URL.host`: the host, then `:port` unless it's the scheme's default.
    pub host: String,
    pub path: String,
}

fn ipv4_part(s: &str) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let (digits, radix) = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (h, 16)
    } else if s.len() > 1 && s.starts_with('0') {
        (&s[1..], 8)
    } else {
        (s, 10)
    };
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(digits, radix).ok().or_else(|| {
        // Too big for u64 but all valid digits still fails the range check below.
        digits.chars().all(|c| c.is_digit(radix)).then_some(u64::MAX)
    })
}

fn ends_in_number(host: &str) -> bool {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    !last.is_empty() && (last.chars().all(|c| c.is_ascii_digit()) || ipv4_part(last).is_some())
}

/// The IPv4 parser: `127.1` is `127.0.0.1`, `0x7f.1` too. `None` when it fails.
fn ipv4(host: &str) -> Option<String> {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return None;
    }
    let nums: Vec<u64> = parts.iter().map(|p| ipv4_part(p)).collect::<Option<_>>()?;
    let (last, rest) = nums.split_last()?;
    if rest.iter().any(|&n| n > 255) || *last >= 256u64.pow(5 - nums.len() as u32) {
        return None;
    }
    let mut value = *last;
    for (i, n) in rest.iter().enumerate() {
        value += n * 256u64.pow(3 - i as u32);
    }
    Some(format!("{}.{}.{}.{}", value >> 24, (value >> 16) & 255, (value >> 8) & 255, value & 255))
}

/// A special host is percent-decoded before anything else looks at it.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn resolve_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    for (i, seg) in segments.iter().enumerate() {
        let lower = seg.to_ascii_lowercase();
        let last = i + 1 == segments.len();
        match lower.as_str() {
            "." | "%2e" => {
                if last {
                    out.push("");
                }
            }
            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                out.pop();
                if last {
                    out.push("");
                }
            }
            _ => out.push(seg),
        }
    }
    format!("/{}", out.join("/"))
}

/// Enough of `new URL(s)` to read `host` and `pathname`. `None` where it throws.
pub fn parse(s: &str) -> Option<Parsed> {
    let s = s.trim_matches(|c: char| c <= ' ');
    let s: String = s.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let colon = s.find(':')?;
    let scheme = &s[..colon];
    let mut chars = scheme.chars();
    if !chars.next()?.is_ascii_alphabetic() || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let rest = &s[colon + 1..];
    let special = SPECIAL.iter().find(|(name, _)| *name == scheme);
    let slash = |c: char| c == '/' || (special.is_some() && c == '\\');
    let after = match special {
        Some(_) => rest.trim_start_matches(slash),
        None => match rest.strip_prefix("//") {
            Some(r) => r,
            None => return Some(Parsed { scheme, host: String::new(), path: rest.to_string() }),
        },
    };
    let end = after.find(|c: char| slash(c) || c == '?' || c == '#').unwrap_or(after.len());
    let authority = &after[..end];
    let tail = &after[end..];
    let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
    let raw_path: String = tail[..path_end].chars().map(|c| if special.is_some() && c == '\\' { '/' } else { c }).collect();
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (name, port) = if hostport.starts_with('[') {
        let close = hostport.find(']')?;
        let after = &hostport[close + 1..];
        (&hostport[..=close], if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (hostport, None),
        }
    };
    let port = match port {
        None | Some("") => None,
        Some(p) => {
            if !p.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let n: u32 = p.trim_start_matches('0').parse().unwrap_or(0);
            if n > 65535 {
                return None;
            }
            Some(n as u16)
        }
    };
    let mut host = name.to_string();
    if special.is_some() && scheme != "file" {
        host = percent_decode(&host)?.to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        if host.contains(|c: char| " #%/:<>?@[\\]^|".contains(c)) && !host.starts_with('[') {
            return None;
        }
        if !host.starts_with('[') && ends_in_number(&host) {
            host = ipv4(&host)?;
        }
    }
    let default = special.and_then(|(_, d)| *d);
    if let Some(p) = port.filter(|&p| Some(p) != default) {
        host = format!("{host}:{p}");
    }
    let path = if special.is_some() { resolve_path(if raw_path.is_empty() { "/" } else { &raw_path }) } else { raw_path };
    Some(Parsed { scheme, host, path })
}

/// `imageIsLocal`: on the same host as the server the message came from.
/// By host, since the scheme a server answers on is learned later.
pub fn is_local(src: &str, server_base: &str) -> bool {
    match (parse(src), parse(server_base)) {
        (Some(a), Some(b)) => a.host == b.host,
        _ => false,
    }
}

/// `isGrytEmojiUrl`: another Gryt server's custom emoji.
pub fn is_gryt_emoji_url(src: &str) -> bool {
    parse(src).is_some_and(|u| {
        matches!(u.scheme.as_str(), "http" | "https")
            && u.path.strip_prefix("/api/emojis/img/").is_some_and(|id| !id.is_empty() && !id.contains('/'))
    })
}

/// The alt text `remarkEmoji` and the composer give a custom emoji: `:name:`.
pub fn is_emoji_alt(alt: &str) -> bool {
    alt.len() > 2
        && alt.starts_with(':')
        && alt.ends_with(':')
        && alt[1..alt.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
}
