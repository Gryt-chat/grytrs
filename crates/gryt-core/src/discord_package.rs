//! `@gryt/core`'s `import/discordPackage.ts`: the DMs in Discord's own data
//! package. Its JSON isn't always valid, so every read is forgiving.

use std::collections::HashMap;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// A parsed JSON value that keeps a JS object's key order, which `field` depends on.
#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

/// A key JS orders first, ascending: a canonical array index.
fn index_key(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n != u32::MAX && n.to_string() == k).then_some(n)
}

/// An object as JS builds one: a repeated key keeps its place and takes the last value.
fn js_object(entries: Vec<(String, J)>) -> J {
    let mut out: Vec<(String, J)> = Vec::new();
    for (k, v) in entries {
        match out.iter_mut().find(|(o, _)| *o == k) {
            Some(slot) => slot.1 = v,
            None => out.push((k, v)),
        }
    }
    let (mut idx, named): (Vec<_>, Vec<_>) = out.into_iter().partition(|(k, _)| index_key(k).is_some());
    idx.sort_by_key(|(k, _)| index_key(k));
    idx.extend(named);
    J::Obj(idx)
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = J;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<J, E> {
                Ok(J::Null)
            }
            fn visit_bool<E>(self, b: bool) -> Result<J, E> {
                Ok(J::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<J, E> {
                Ok(J::Num(n as f64))
            }
            fn visit_u64<E>(self, n: u64) -> Result<J, E> {
                Ok(J::Num(n as f64))
            }
            fn visit_f64<E>(self, n: f64) -> Result<J, E> {
                Ok(J::Num(n))
            }
            fn visit_str<E>(self, s: &str) -> Result<J, E> {
                Ok(J::Str(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> Result<J, E> {
                Ok(J::Str(s))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = a.next_element()? {
                    out.push(v);
                }
                Ok(J::Arr(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = a.next_entry::<String, J>()? {
                    out.push((k, v));
                }
                Ok(js_object(out))
            }
        }
        d.deserialize_any(V)
    }
}

impl J {
    /// `value?.[key]`: an object's own key, or an array's or string's index.
    pub fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            J::Arr(a) => a.get(index_key(key)? as usize),
            _ => None,
        }
    }

    fn str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }

    fn truthy(&self) -> bool {
        match self {
            J::Null => false,
            J::Bool(b) => *b,
            J::Num(n) => *n != 0.0 && !n.is_nan(),
            J::Str(s) => !s.is_empty(),
            _ => true,
        }
    }

    /// `Object.entries`. A string's entries are its characters.
    fn entries(&self) -> Vec<(String, J)> {
        match self {
            J::Obj(o) => o.clone(),
            J::Arr(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
            J::Str(s) => s.chars().enumerate().map(|(i, c)| (i.to_string(), J::Str(c.to_string()))).collect(),
            _ => Vec::new(),
        }
    }
}

/// `===` between two parsed values: separate objects are never the same one.
fn strict_eq(a: &J, b: Option<&J>) -> bool {
    match (a, b) {
        (J::Null, Some(J::Null)) => true,
        (J::Bool(x), Some(J::Bool(y))) => x == y,
        (J::Num(x), Some(J::Num(y))) => x == y,
        (J::Str(x), Some(J::Str(y))) => x == y,
        _ => false,
    }
}

/// `JSON.stringify`, for comparing with what Gryt parsed.
pub fn stringify(j: &J) -> String {
    match j {
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) if n.is_finite() => crate::js::number_to_string(*n),
        J::Num(_) => "null".into(),
        J::Str(s) => serde_json::to_string(s).unwrap(),
        J::Arr(a) => format!("[{}]", a.iter().map(stringify).collect::<Vec<_>>().join(",")),
        J::Obj(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap(), stringify(v))).collect::<Vec<_>>().join(",")),
    }
}

/// `parseLooseJson`: raw newlines and tabs in strings, and trailing commas, survive.
pub fn parse_loose_json(text: &str) -> Result<J, String> {
    if let Ok(j) = serde_json::from_str::<J>(text) {
        return Ok(j);
    }
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if in_string {
            if c == '\\' {
                out.push(c);
                out.extend(chars.next());
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            match c {
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
        } else {
            if c == '"' {
                in_string = true;
            }
            out.push(c);
        }
    }
    // `/,\s*([}\]])/g`, which reaches inside strings too.
    let chars: Vec<char> = out.chars().collect();
    let mut fixed = String::with_capacity(out.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ',' {
            let mut j = i + 1;
            while j < chars.len() && crate::js::is_space(chars[j]) {
                j += 1;
            }
            if matches!(chars.get(j), Some('}' | ']')) {
                fixed.push(chars[j]);
                i = j + 1;
                continue;
            }
        }
        fixed.push(chars[i]);
        i += 1;
    }
    serde_json::from_str::<J>(&fixed).map_err(|e| e.to_string())
}

/// `parseCsv`, RFC 4180. The first row is the header, and a row of empty fields is skipped.
pub fn parse_csv(text: &str) -> Vec<J> {
    let chars: Vec<char> = text.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut row, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if quoted {
            if c == '"' && chars.get(i + 1) == Some(&'"') {
                field.push('"');
                i += 1;
            } else if c == '"' {
                quoted = false;
            } else {
                field.push(c);
            }
        } else if c == '"' {
            quoted = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.get(i + 1) == Some(&'\n') {
                i += 1;
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f: &String| !f.is_empty()) {
                rows.push(std::mem::take(&mut row));
            }
            row.clear();
        } else {
            field.push(c);
        }
        i += 1;
    }
    row.push(field);
    if row.iter().any(|f| !f.is_empty()) {
        rows.push(row);
    }
    let mut rows = rows.into_iter();
    let Some(head) = rows.next() else { return Vec::new() };
    rows.map(|r| js_object(head.iter().enumerate().map(|(i, h)| (crate::js::trim(h).to_string(), J::Str(r.get(i).cloned().unwrap_or_default()))).collect()))
        .collect()
}

/// `(Z|[+-]\d\d:?\d\d)$`.
fn has_offset(s: &str) -> bool {
    if s.ends_with('Z') {
        return true;
    }
    let b = s.as_bytes();
    let tail = |n: usize| b.len().checked_sub(n).map(|at| &b[at..]);
    let digit = u8::is_ascii_digit;
    let plain = tail(5).is_some_and(|t| matches!(t[0], b'+' | b'-') && t[1..].iter().all(digit));
    let colon = tail(6).is_some_and(|t| matches!(t[0], b'+' | b'-') && digit(&t[1]) && digit(&t[2]) && t[3] == b':' && digit(&t[4]) && digit(&t[5]));
    plain || colon
}

/// V8's fallback also reads an offset with no colon and a bare date with `Z`.
/// A bare number, which it reads as a month of 2001, stays NaN here.
fn date_parse(s: &str) -> f64 {
    let t = crate::js::date_parse(s);
    if !t.is_nan() {
        return t;
    }
    let b = s.as_bytes();
    if b.len() > 5 && matches!(b[b.len() - 5], b'+' | b'-') && b[b.len() - 4..].iter().all(u8::is_ascii_digit) {
        let (head, tail) = s.split_at(s.len() - 2);
        return crate::js::date_parse(&format!("{head}:{tail}"));
    }
    match s.strip_suffix('Z') {
        Some(date) if date.len() == 10 => crate::js::date_parse(date),
        _ => f64::NAN,
    }
}

/// `parseDiscordTime`: "2023-04-12 21:14:05" in UTC, sometimes with fractions and an offset.
pub fn parse_discord_time(v: &J) -> Option<f64> {
    let s = crate::js::trim(v.str()?);
    if s.is_empty() {
        return None;
    }
    let mut s = s.replacen(' ', "T", 1);
    if !has_offset(&s) {
        s.push('Z');
    }
    Some(date_parse(&s)).filter(|t| t.is_finite())
}

/// `field`: the first key, in JS order, that matches ignoring case.
fn field<'a>(row: &'a J, name: &str) -> Option<&'a J> {
    match row {
        J::Obj(o) => o.iter().find(|(k, _)| k.to_lowercase() == name).map(|(_, v)| v),
        _ => None,
    }
}

fn attachments_of(v: Option<&J>) -> Vec<String> {
    let list: Vec<String> = match v {
        Some(J::Arr(a)) => a.iter().filter_map(J::str).map(str::to_string).collect(),
        Some(J::Str(s)) => s.split(crate::js::is_space).map(str::to_string).collect(),
        _ => Vec::new(),
    };
    list.into_iter().filter(|u| u.starts_with("https://")).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub discord_id: String,
    pub sent_at: f64,
    pub text: String,
    pub attachments: Vec<String>,
}

fn to_message(row: &J) -> Option<Message> {
    let discord_id = match field(row, "id")? {
        J::Str(s) => s.clone(),
        J::Num(n) => crate::js::number_to_string(*n),
        _ => return None,
    };
    let sent_at = parse_discord_time(field(row, "timestamp")?)?;
    let text = field(row, "contents").and_then(J::str).unwrap_or("").to_string();
    Some(Message { discord_id, sent_at, text, attachments: attachments_of(field(row, "attachments")) })
}

/// The files in a package, however it was opened.
pub trait PackageFiles {
    fn names(&self) -> Vec<String>;
    fn read(&self, name: &str) -> Result<String, String>;
}

impl<S: crate::zip::Source + ?Sized> PackageFiles for crate::zip::Zip<S> {
    fn names(&self) -> Vec<String> {
        crate::zip::Zip::names(self).into_iter().map(str::to_string).collect()
    }
    fn read(&self, name: &str) -> Result<String, String> {
        crate::zip::Zip::read(self, name).map_err(|e| e.to_string())
    }
}

/// Lowercased, forward-slashed names, with a hand-made zip's one wrapping folder taken off.
fn index_names(names: &[String]) -> HashMap<String, String> {
    let lower: Vec<String> = names.iter().map(|n| n.replace('\\', "/").to_lowercase()).collect();
    let roots: std::collections::HashSet<&str> = lower.iter().map(|n| n.split('/').next().unwrap_or("")).collect();
    let strip = if roots.len() == 1 && !lower.iter().any(|n| n == "readme.txt") { format!("{}/", roots.iter().next().unwrap()) } else { String::new() };
    lower
        .iter()
        .zip(names)
        .map(|(n, real)| {
            let key = if !strip.is_empty() && n.starts_with(&strip) { n[strip.len()..].to_string() } else { n.clone() };
            (key, real.clone())
        })
        .collect()
}

pub fn is_discord_package(names: &[String]) -> bool {
    let idx = index_names(names);
    idx.contains_key("messages/index.json") && idx.contains_key("account/user.json")
}

fn read_json(files: &dyn PackageFiles, idx: &HashMap<String, String>, path: &str) -> Result<Option<J>, String> {
    match idx.get(path) {
        None => Ok(None),
        Some(real) => parse_loose_json(&files.read(real)?).map(Some),
    }
}

/// Newer packages name folders `c<id>`, older ones just `<id>`.
fn channel_folder(idx: &HashMap<String, String>, channel_id: &str) -> Option<String> {
    [format!("messages/c{channel_id}/"), format!("messages/{channel_id}/")].into_iter().find(|dir| idx.contains_key(&format!("{dir}channel.json")))
}

fn messages_in(files: &dyn PackageFiles, idx: &HashMap<String, String>, dir: &str) -> Result<Vec<Message>, String> {
    let rows = if let Some(json) = idx.get(&format!("{dir}messages.json")) {
        match parse_loose_json(&files.read(json)?)? {
            J::Arr(a) => a,
            _ => Vec::new(),
        }
    } else if let Some(csv) = idx.get(&format!("{dir}messages.csv")) {
        parse_csv(&files.read(csv)?)
    } else {
        Vec::new()
    };
    let mut out: Vec<Message> = rows.iter().filter_map(to_message).collect();
    out.sort_by(|a, b| a.sent_at.partial_cmp(&b.sent_at).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

/// "Direct Message with Ana#1234" is Ana.
fn display_name(raw: &str) -> String {
    const LEAD: &str = "direct message with";
    let mut s = raw;
    if s.len() >= LEAD.len() && s.is_char_boundary(LEAD.len()) && s[..LEAD.len()].eq_ignore_ascii_case(LEAD) {
        s = s[LEAD.len()..].trim_start_matches(crate::js::is_space);
    }
    let digits = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && s[..s.len() - digits].ends_with('#') {
        s = &s[..s.len() - digits - 1];
    }
    crate::js::trim(s).to_string()
}

/// `DiscordPackageDm`.
#[derive(Debug, Clone, PartialEq)]
pub struct PackageDm {
    pub channel_id: String,
    pub name: String,
    pub user_id: Option<String>,
    /// Discord serves avatars by hash without a token. Only friends carry one.
    pub avatar_url: Option<String>,
    pub messages: usize,
    pub files: usize,
    pub first_at: f64,
    pub last_at: f64,
}

fn is_avatar_hash(h: &str) -> bool {
    let h = h.strip_prefix("a_").unwrap_or(h);
    h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `listDiscordDms`: every one-to-one DM with a message in it, most messages first.
pub fn list_discord_dms(files: &dyn PackageFiles) -> Result<Vec<PackageDm>, String> {
    let idx = index_names(&files.names());
    let user = read_json(files, &idx, "account/user.json")?;
    let self_id = user.as_ref().and_then(|u| u.get("id")).and_then(J::str).map(str::to_string);
    let mut avatars: HashMap<String, String> = HashMap::new();
    if let Some(J::Arr(rels)) = user.as_ref().and_then(|u| u.get("relationships")) {
        for rel in rels {
            let Some(u) = rel.get("user") else { continue };
            if let (Some(id), Some(avatar)) = (u.get("id").and_then(J::str), u.get("avatar").and_then(J::str).filter(|a| is_avatar_hash(a))) {
                avatars.insert(id.to_string(), avatar.to_string());
            }
        }
    }
    let index = match read_json(files, &idx, "messages/index.json")? {
        None | Some(J::Null) => J::Obj(Vec::new()),
        Some(j) => j,
    };
    let mut out = Vec::new();
    for (channel_id, label) in index.entries() {
        let Some(dir) = channel_folder(&idx, &channel_id) else { continue };
        let channel = read_json(files, &idx, &format!("{dir}channel.json"))?.unwrap_or(J::Null);
        let recipients: Vec<String> = match channel.get("recipients") {
            Some(J::Arr(a)) => a.iter().filter_map(J::str).map(str::to_string).collect(),
            _ => Vec::new(),
        };
        let kind = channel.get("type");
        let is_dm = kind == Some(&J::Num(1.0)) || kind == Some(&J::Str("DM".into())) || (!channel.get("guild").is_some_and(J::truthy) && recipients.len() == 2);
        if !is_dm {
            continue;
        }
        let messages = messages_in(files, &idx, &dir)?;
        let (Some(first), Some(last)) = (messages.first(), messages.last()) else { continue };
        let user_id = recipients.iter().find(|r| self_id.as_ref() != Some(*r)).cloned();
        let hash = user_id.as_ref().and_then(|u| avatars.get(u));
        out.push(PackageDm {
            name: match label.str() {
                Some(l) if !l.is_empty() => display_name(l),
                _ => user_id.clone().unwrap_or_else(|| channel_id.clone()),
            },
            avatar_url: user_id.as_ref().zip(hash).map(|(u, h)| format!("https://cdn.discordapp.com/avatars/{u}/{h}.png?size=64")),
            files: messages.iter().map(|m| m.attachments.len()).sum(),
            first_at: first.sent_at,
            last_at: last.sent_at,
            messages: messages.len(),
            user_id,
            channel_id,
        });
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.messages));
    Ok(out)
}

fn people_in(files: &dyn PackageFiles, idx: &HashMap<String, String>, channel_id: &str) -> Result<HashMap<String, String>, String> {
    let mut names = HashMap::new();
    let user = read_json(files, idx, "account/user.json")?;
    let mut add = |u: Option<&J>| {
        let Some(u) = u else { return };
        let name = match u.get("global_name") {
            Some(g) if g.truthy() => Some(g),
            _ => u.get("username"),
        };
        if let (Some(id), Some(name)) = (u.get("id").and_then(J::str), name.and_then(J::str)) {
            names.insert(id.to_string(), name.to_string());
        }
    };
    add(user.as_ref());
    if let Some(J::Arr(rels)) = user.as_ref().and_then(|u| u.get("relationships")) {
        for rel in rels {
            add(rel.get("user"));
        }
    }
    let channel = read_json(files, idx, &format!("messages/c{channel_id}/channel.json"))?;
    let index = read_json(files, idx, "messages/index.json")?;
    let label = index.as_ref().and_then(|i| i.get(channel_id)).and_then(J::str);
    let self_id = user.as_ref().and_then(|u| u.get("id"));
    let peer = match channel.as_ref().and_then(|c| c.get("recipients")) {
        Some(J::Arr(a)) => a.iter().find(|id| !strict_eq(id, self_id)),
        _ => None,
    };
    if let (Some(J::Str(peer)), Some(label)) = (peer, label) {
        names.entry(peer.clone()).or_insert_with(|| display_name(label));
    }
    Ok(names)
}

/// `readDiscordDm`: one DM's messages, oldest first, with Discord's markup made readable.
pub fn read_discord_dm(files: &dyn PackageFiles, channel_id: &str) -> Result<Vec<Message>, String> {
    let idx = index_names(&files.names());
    let Some(dir) = channel_folder(&idx, channel_id) else { return Ok(Vec::new()) };
    let names = people_in(files, &idx, channel_id)?;
    let channels = match read_json(files, &idx, "messages/index.json")? {
        None | Some(J::Null) => J::Obj(Vec::new()),
        Some(j) => j,
    };
    Ok(messages_in(files, &idx, &dir)?.into_iter().map(|m| Message { text: readable_discord_text(&m.text, &names, &channels), ..m }).collect())
}

/// Replaces each `<` + `body` + `>` that `matches` reads; the pattern is `<…>` with no nesting.
fn replace_tags(text: &str, mut with: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        match tail.find('>').and_then(|end| with(&tail[..end]).map(|r| (end, r))) {
            Some((end, r)) => {
                out.push_str(&r);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('<');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `readableDiscordText`. A custom emoji can't come over, so it keeps its name.
pub fn readable_discord_text(text: &str, people: &HashMap<String, String>, channels: &J) -> String {
    let t = replace_tags(text, |body| {
        let body = body.strip_prefix("a:").or_else(|| body.strip_prefix(':'))?;
        let (name, id) = body.split_once(':')?;
        (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && digits(id)).then(|| format!(":{name}:"))
    });
    let t = replace_tags(&t, |body| {
        let id = body.strip_prefix('@')?;
        let id = id.strip_prefix('!').unwrap_or(id);
        digits(id).then(|| format!("@{}", people.get(id).map_or("someone", String::as_str)))
    });
    let t = replace_tags(&t, |body| digits(body.strip_prefix("@&")?).then(|| "@role".to_string()));
    replace_tags(&t, |body| {
        let id = body.strip_prefix('#')?;
        digits(id).then(|| {
            let name = match channels.get(id).and_then(J::str) {
                Some(l) if !l.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("unknown")) => crate::js::trim(l.split(',').next().unwrap_or("")).to_string(),
                _ => "channel".to_string(),
            };
            format!("#{name}")
        })
    })
}

/// `parseInt(hex, 16)`, rounded to the nearest double the way V8 does for a power-of-two radix.
fn hex_value(hex: &str) -> f64 {
    let hex = hex.trim_start_matches('0');
    let digit = |c: char| u128::from(c.to_digit(16).unwrap());
    if hex.len() <= 32 {
        return hex.chars().fold(0u128, |a, c| a << 4 | digit(c)) as f64;
    }
    let (top, rest) = hex.split_at(31);
    let sticky = u128::from(rest.chars().any(|c| c != '0'));
    let v = (top.chars().fold(0u128, |a, c| a << 4 | digit(c)) << 4 | sticky) as f64;
    v * 16f64.powi(rest.len() as i32 - 1)
}

/// `linksExpireAt`: the earliest `ex` among signed CDN links, as ms.
pub fn links_expire_at(urls: &[String]) -> Option<f64> {
    let mut soonest: Option<f64> = None;
    for u in urls {
        let b = u.as_bytes();
        let found = (0..b.len()).find_map(|i| {
            if !matches!(b[i], b'?' | b'&') || !b.get(i + 1..i + 4).is_some_and(|p| p.eq_ignore_ascii_case(b"ex=")) {
                return None;
            }
            let run = b[i + 4..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            (run > 0).then(|| &u[i + 4..i + 4 + run])
        });
        let Some(ex) = found else { continue };
        let at = hex_value(ex) * 1000.0;
        if soonest.is_none_or(|s| at < s) {
            soonest = Some(at);
        }
    }
    soonest
}
