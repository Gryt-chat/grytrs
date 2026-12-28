pub struct Rights {
    pub everyone: bool,
    pub roles: Vec<(String, String, bool)>,
    pub channels: Vec<(String, String)>,
}

#[derive(Debug, PartialEq)]
pub struct Canonical {
    pub text: String,
    pub everyone: bool,
    pub here: bool,
    pub role_ids: Vec<String>,
    pub for_nicknames: String,
}

pub const CHANNEL_LABEL: &str = "#channel";

use std::collections::{HashMap, HashSet};

use crate::js::is_space as js_space;

fn word(u: u16) -> bool {
    u < 128 && ((u as u8).is_ascii_alphanumeric() || u == b'_' as u16)
}

// Lower case with every unit in its old place, so an index into this is an index into the text.
fn folded(s: &str) -> Vec<u16> {
    let one = |c: char| {
        let mut l = c.to_lowercase();
        match (l.next(), l.next()) {
            (Some('ς'), None) => 'σ',
            (Some(l), None) if l.len_utf16() == c.len_utf16() => l,
            _ => c,
        }
    };
    s.chars().map(one).collect::<String>().encode_utf16().collect()
}

fn role_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty() && b.len() <= 32 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

fn channel_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn host_ok(h: &str) -> bool {
    let (name, port) = match h.split_once(':') {
        Some((n, p)) => (n, Some(p)),
        None => (h, None),
    };
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
        && port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_digit()))
}

#[derive(Debug, PartialEq)]
pub enum Target {
    User(String),
    Everyone,
    Here,
    Role(String),
    Channel { id: String, host: Option<String> },
}

pub fn mention_target(href: &str) -> Option<Target> {
    if let Some(id) = href.strip_prefix("mention:") {
        return match id {
            "everyone" => Some(Target::Everyone),
            "here" => Some(Target::Here),
            "" => None,
            id => Some(Target::User(id.into())),
        };
    }
    if let Some(id) = href.strip_prefix("role:") {
        return role_id_ok(id).then(|| Target::Role(id.into()));
    }
    let r = href.strip_prefix("channel:")?;
    let (host, id) = match r.rfind('/') {
        Some(i) => (Some(&r[..i]), &r[i + 1..]),
        None => (None, r),
    };
    (channel_id_ok(id) && host.is_none_or(host_ok)).then(|| Target::Channel { id: id.into(), host: host.map(String::from) })
}

fn safe_label(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '[' | ']' | '\n')).collect()
}

fn next_link(s: &str, from: usize) -> Option<(usize, usize, &str, &str)> {
    let mut i = from;
    while let Some(off) = s[i..].find('[') {
        let start = i + off;
        let rest = &s[start + 1..];
        let label_end = rest.find(|c| c == ']' || c == '\n');
        if let Some(le) = label_end.filter(|&le| rest[le..].starts_with("](")) {
            let href_start = start + 1 + le + 2;
            let tail = &s[href_start..];
            let he = tail.find(|c: char| c == ')' || js_space(c)).unwrap_or(tail.len());
            if tail[he..].starts_with(')') {
                return Some((start, href_start + he + 1, &rest[..le], &tail[..he]));
            }
        }
        i = start + 1;
    }
    None
}

fn next_literal(s: &str, from: usize) -> Option<(usize, usize)> {
    let mut idx = s[from..].char_indices().map(|(i, _)| from + i);
    idx.find_map(|i| {
        let rest = &s[i..];
        for fence in ["```", "~~~"] {
            if rest.starts_with(fence) {
                let end = rest[3..].find(fence).map_or(s.len(), |e| i + 3 + e + 3);
                return Some((i, end));
            }
        }
        if let Some(body) = rest.strip_prefix('`') {
            if let Some(e) = body.find(|c| c == '`' || c == '\n').filter(|&e| body[e..].starts_with('`')) {
                return Some((i, i + 1 + e + 1));
            }
        }
        for scheme in ["http://", "https://"] {
            if let Some(body) = rest.strip_prefix(scheme) {
                let e = body.find(js_space).unwrap_or(body.len());
                if e > 0 {
                    return Some((i, i + scheme.len() + e));
                }
            }
        }
        None
    })
}

enum Candidate {
    Everyone,
    Here,
    Role(String, String),
    Channel(String),
}

struct Needle {
    lower: Vec<u16>,
    len: usize,
    what: Candidate,
}

impl Needle {
    fn new(text: &str, what: Candidate) -> Self {
        Self { lower: text.to_lowercase().encode_utf16().collect(), len: crate::js::len(text), what }
    }
}

struct Rewrite<'a> {
    rights: &'a Rights,
    everyone: bool,
    here: bool,
    role_ids: Vec<String>,
    blanked: Vec<String>,
}

impl Rewrite<'_> {
    fn mass(&mut self, here: bool) -> String {
        let kind = if here { "here" } else { "everyone" };
        if !self.rights.everyone {
            return format!("@{kind}");
        }
        if here { self.here = true } else { self.everyone = true }
        let link = format!("[@{kind}](mention:{kind})");
        self.blanked.push(link.clone());
        link
    }

    fn role(&mut self, id: &str, fallback: &str) -> String {
        let Some((_, name, mentionable)) = self.rights.roles.iter().find(|r| r.0 == id) else { return fallback.into() };
        let name = safe_label(name);
        if !self.rights.everyone && !mentionable {
            return format!("@{name}");
        }
        if !self.role_ids.iter().any(|r| r == id) {
            self.role_ids.push(id.into());
        }
        let link = format!("[@{name}](role:{id})");
        self.blanked.push(link.clone());
        link
    }

    fn apply(&mut self, c: &Candidate) -> String {
        match c {
            Candidate::Everyone => self.mass(false),
            Candidate::Here => self.mass(true),
            Candidate::Role(id, needle) => self.role(id, needle),
            Candidate::Channel(id) => format!("[{CHANNEL_LABEL}](channel:{id})"),
        }
    }

    fn plain(&mut self, text: &str, candidates: &[Needle]) -> String {
        let t: Vec<u16> = text.encode_utf16().collect();
        let lower: Vec<u16> = text.to_lowercase().encode_utf16().collect();
        let mut out: Vec<u16> = Vec::new();
        let (mut from, mut i) = (0, 0);
        while i < lower.len() && from < t.len() {
            let before = if i > 0 { t.get(i - 1).copied() } else { None };
            let joined = before.is_some_and(|u| word(u) || [b'@', b'#', b'&', b'/'].iter().any(|&b| u == b as u16));
            let marked = lower[i] == b'@' as u16 || lower[i] == b'#' as u16;
            let hit = candidates.iter().filter(|_| marked && !joined).find(|n| lower[i..].starts_with(&n.lower) && !t.get(i + n.len).copied().is_some_and(word));
            let Some(n) = hit else {
                i += 1;
                continue;
            };
            out.extend_from_slice(&t[from..i.min(t.len())]);
            out.extend(self.apply(&n.what).encode_utf16());
            i += n.len;
            from = i;
        }
        out.extend_from_slice(t.get(from..).unwrap_or_default());
        String::from_utf16_lossy(&out)
    }

    fn prose(&mut self, segment: &str, candidates: &[Needle]) -> String {
        let mut out = String::new();
        let mut last = 0;
        while let Some((start, end, label, href)) = next_link(segment, last) {
            out += &self.plain(&segment[last..start], candidates);
            last = end;
            match mention_target(href) {
                None | Some(Target::User(_)) => out += &segment[start..end],
                Some(Target::Everyone) => out += &self.mass(false),
                Some(Target::Here) => out += &self.mass(true),
                Some(Target::Role(id)) => out += &self.role(&id, label),
                Some(Target::Channel { .. }) => out += &format!("[{CHANNEL_LABEL}]({href})"),
            }
        }
        out + &self.plain(&segment[last..], candidates)
    }
}

pub fn as_text(text: &str, nickname: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut names: Vec<(String, Option<String>)> = Vec::new();
    let mut at = 0;
    while let Some((_, end, _, href)) = next_link(text, at) {
        if let Some(Target::User(id)) = mention_target(href)
            && !names.iter().any(|(k, _)| *k == id)
        {
            let n = nickname(&id);
            names.push((id, n));
        }
        at = end;
    }
    let words = |segment: &str| -> String {
        let mut out = String::new();
        let mut last = 0;
        while let Some((start, end, label, href)) = next_link(segment, last) {
            out += &segment[last..start];
            last = end;
            let Some(target) = mention_target(href) else {
                out += &segment[start..end];
                continue;
            };
            let bare = crate::js::trim(label);
            let bare = bare.strip_prefix(['@', '#']).unwrap_or(bare);
            out += &match target {
                Target::User(id) => match names.iter().find(|(k, _)| *k == id).and_then(|(_, n)| n.clone()).unwrap_or(bare.to_string()) {
                    n if n.is_empty() => "@someone".to_string(),
                    n => format!("@{n}"),
                },
                Target::Everyone => "@everyone".into(),
                Target::Here => "@here".into(),
                Target::Role(_) if bare.is_empty() => "@role".into(),
                Target::Role(_) => format!("@{bare}"),
                Target::Channel { .. } => CHANNEL_LABEL.into(),
            };
        }
        out + &segment[last..]
    };
    let mut out = String::new();
    let mut last = 0;
    while let Some((start, end)) = next_literal(text, last) {
        out += &words(&text[last..start]);
        out += &text[start..end];
        last = end;
    }
    out += &words(&text[last..]);
    cut_tail(&cut_head(&out))
}

const LINK_KINDS: [&str; 3] = ["mention:", "role:", "channel:"];

fn cut_head(s: &str) -> String {
    let label_end = s.find(['[', ']', '\n']).unwrap_or(s.len());
    let rest = &s[label_end..];
    let Some(after) = rest.strip_prefix("](") else { return s.into() };
    let Some(kind) = LINK_KINDS.iter().find(|k| after.starts_with(**k)) else { return s.into() };
    let href = &after[kind.len()..];
    let mut end = href.find(|c: char| c == ')' || js_space(c)).unwrap_or(href.len());
    if href[end..].starts_with(')') {
        end += 1;
    }
    format!("{}{}", &s[..label_end], &href[end..])
}

fn cut_tail(s: &str) -> String {
    for (i, _) in s.match_indices('[') {
        let rest = &s[i + 1..];
        let le = rest.find([']', '\n']).unwrap_or(rest.len());
        let tail = &rest[le..];
        if tail.is_empty() {
            return s.into();
        }
        if let Some(after) = tail.strip_prefix("](")
            && let Some(kind) = LINK_KINDS.iter().find(|k| after.starts_with(**k))
            && !after[kind.len()..].contains(|c: char| c == ')' || js_space(c))
        {
            return format!("{}{}", &s[..i], &rest[..le]);
        }
    }
    s.into()
}

pub fn canonicalize(text: &str, rights: &Rights) -> Canonical {
    let mut candidates = vec![Needle::new("@everyone", Candidate::Everyone), Needle::new("@here", Candidate::Here)];
    for (id, name, mentionable) in &rights.roles {
        let name = crate::js::trim(&safe_label(name)).to_string();
        let low = name.to_lowercase();
        if name.is_empty() || low == "everyone" || low == "here" || (!rights.everyone && !mentionable) {
            continue;
        }
        let needle = format!("@{name}");
        candidates.push(Needle::new(&needle, Candidate::Role(id.clone(), needle.clone())));
    }
    for (id, name) in &rights.channels {
        let name = crate::js::trim(name);
        if !name.is_empty() && channel_id_ok(id) {
            candidates.push(Needle::new(&format!("#{name}"), Candidate::Channel(id.clone())));
        }
    }
    candidates.sort_by_key(|c| std::cmp::Reverse(c.len));

    let mut r = Rewrite { rights, everyone: false, here: false, role_ids: Vec::new(), blanked: Vec::new() };
    let mut result = String::new();
    let mut last = 0;
    while let Some((start, end)) = next_literal(text, last) {
        result += &r.prose(&text[last..start], &candidates);
        result += &text[start..end];
        last = end;
    }
    result += &r.prose(&text[last..], &candidates);
    let mut for_nicknames = result.clone();
    for link in &r.blanked {
        for_nicknames = for_nicknames.replace(link.as_str(), " ");
    }
    Canonical { text: result, everyone: r.everyone, here: r.here, role_ids: r.role_ids, for_nicknames }
}

pub fn find_mentions(text: &str, members: &[(String, String)]) -> Vec<String> {
    let mut named: HashMap<Vec<u16>, &str> = HashMap::new();
    for (id, nick) in members.iter().filter(|m| !m.1.is_empty()) {
        named.entry(folded(nick)).or_insert(id);
    }
    let mut lengths: Vec<usize> = named.keys().map(Vec::len).collect();
    lengths.sort_unstable_by(|a, b| b.cmp(a));
    lengths.dedup();
    let lower = folded(text);
    let mut found: Vec<String> = Vec::new();
    // A name whose first use since the last mention is inside another word is passed over until the next mention.
    let mut passed: HashSet<&[u16]> = HashSet::new();
    let (mut from, mut i) = (0, 0);
    while i < lower.len() {
        let mut next = i + 1;
        if lower[i] == b'@' as u16 {
            let joined = i > from && word(lower[i - 1]);
            for len in &lengths {
                let end = i + 1 + len;
                let Some((name, id)) = lower.get(i + 1..end).and_then(|n| named.get_key_value(n)) else { continue };
                if passed.contains(name.as_slice()) {
                    continue;
                }
                if joined || lower.get(end).copied().is_some_and(word) {
                    passed.insert(name);
                    continue;
                }
                if !found.iter().any(|f| f == id) {
                    found.push(id.to_string());
                }
                passed.clear();
                (from, next) = (end, end);
                break;
            }
        }
        i = next;
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    #[test]
    fn canonical_text_matches_ts() {
        let d: Value = serde_json::from_str(include_str!("mentions_corpus.json")).unwrap();
        for c in d["cases"].as_array().unwrap() {
            let r = &c["rights"];
            let rights = super::Rights {
                everyone: r["everyone"].as_bool().unwrap(),
                roles: r["roles"].as_object().unwrap().iter().map(|(id, v)| (id.clone(), v["name"].as_str().unwrap().into(), v["mentionable"].as_bool().unwrap())).collect(),
                channels: r["channels"].as_array().unwrap().iter().map(|v| (v["id"].as_str().unwrap().into(), v["name"].as_str().unwrap().into())).collect(),
            };
            let got = super::canonicalize(c["text"].as_str().unwrap(), &rights);
            let got = json!({ "text": got.text, "everyone": got.everyone, "here": got.here, "roleIds": got.role_ids, "forNicknames": got.for_nicknames });
            assert_eq!(got, c["out"], "{:?} everyone={}", c["text"], r["everyone"]);
        }
        let mut nick = |id: &str| (id == "user_1").then(|| "Ada".to_string());
        for c in d["as_text"].as_array().unwrap() {
            assert_eq!(super::as_text(c["text"].as_str().unwrap(), &mut nick), c["out"].as_str().unwrap(), "{:?}", c["text"]);
        }
        let members: Vec<(String, String)> = d["members"].as_array().unwrap().iter().map(|m| (m["serverUserId"].as_str().unwrap().into(), m["nickname"].as_str().unwrap().into())).collect();
        for f in d["finds"].as_array().unwrap() {
            assert_eq!(json!(super::find_mentions(f["text"].as_str().unwrap(), &members)), f["out"], "{:?}", f["text"]);
        }
    }

    #[test]
    fn a_long_list_of_mentions_is_read_in_one_go() {
        let members: Vec<(String, String)> = (0..2_000).map(|i| (format!("user_{i}"), if i == 0 { "a".into() } else { format!("Kari {i}") })).collect();
        let began = std::time::Instant::now();
        assert_eq!(super::find_mentions(&"@a ".repeat(1_333), &members), ["user_0"]);
        let channels = (0..500).map(|i| (format!("c{i}"), format!("general {i}"))).collect();
        let rights = super::Rights { everyone: true, roles: Vec::new(), channels };
        let got = super::canonicalize(&"#general 7 ".repeat(363), &rights);
        assert_eq!(got.text.matches("(channel:c7)").count(), 363);
        assert!(began.elapsed().as_secs() < 2, "{:?}", began.elapsed());
    }

    #[test]
    fn names_match_in_any_case() {
        let members = [("u1".to_string(), "ΟΔΥΣΣΕΥΣ".to_string()), ("u2".into(), "İda".into()), ("u3".into(), "Ada 😀".into()), ("u4".into(), "Ada".into())];
        assert_eq!(super::find_mentions("@Οδυσσευς @İda, @ada 😀 @ADA", &members), ["u1", "u2", "u3", "u4"]);
        assert_eq!(super::find_mentions("x@ada @ada", &members), Vec::<String>::new());
    }
}
