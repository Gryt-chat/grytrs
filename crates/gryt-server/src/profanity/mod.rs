mod data;

use std::collections::HashMap;
use std::sync::LazyLock;

use rand_core::{OsRng, RngCore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start_index: usize,
    pub end_index: usize,
    pub match_length: usize,
    pub term_id: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start_index: usize,
    pub end_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Pass { text: String, matches: Option<Vec<Span>> },
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfanityMode {
    Off,
    Flag,
    Censor,
    Block,
}

impl ProfanityMode {
    pub fn from_setting(v: &str) -> Self {
        match v.to_lowercase().as_str() {
            "off" => Self::Off,
            "flag" => Self::Flag,
            "block" => Self::Block,
            _ => Self::Censor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CensorStyle {
    Grawlix,
    Emoji,
    Asterisks,
    Block,
    Hearts,
}

impl CensorStyle {
    pub fn from_setting(v: &str) -> Self {
        match v.to_lowercase().as_str() {
            "grawlix" => Self::Grawlix,
            "asterisks" => Self::Asterisks,
            "block" => Self::Block,
            "hearts" => Self::Hearts,
            _ => Self::Emoji,
        }
    }
}

enum Node {
    Literal(Vec<u16>),
    Optional(Box<Node>),
    Wildcard,
}

struct Pattern {
    boundary_start: bool,
    boundary_end: bool,
    nodes: Vec<Node>,
}

struct Matcher {
    patterns: Vec<Pattern>,
    whitelist: Vec<Vec<u16>>,
    confusables: HashMap<u32, u32>,
    leetspeak: HashMap<u32, u32>,
}

static MATCHER: LazyLock<Matcher> = LazyLock::new(|| Matcher {
    patterns: data::PATTERNS.iter().map(|p| parse_pattern(p)).collect(),
    whitelist: data::WHITELIST.iter().map(|w| w.encode_utf16().collect()).collect(),
    confusables: remap(data::CONFUSABLES),
    leetspeak: remap(data::LEETSPEAK),
});

fn remap(table: &[(char, &str)]) -> HashMap<u32, u32> {
    let mut m = HashMap::new();
    for (to, from) in table {
        for c in from.chars() {
            m.insert(c as u32, *to as u32);
        }
    }
    m
}

fn parse_pattern(src: &str) -> Pattern {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut p = Pattern { boundary_start: false, boundary_end: false, nodes: Vec::new() };
    if cs.first() == Some(&'|') {
        p.boundary_start = true;
        i = 1;
    }
    while i < cs.len() {
        if cs[i] == '|' {
            assert_eq!(i, cs.len() - 1, "boundary inside {src:?}");
            p.boundary_end = true;
            break;
        }
        p.nodes.push(parse_node(&cs, &mut i, src));
    }
    p
}

fn parse_node(cs: &[char], i: &mut usize, src: &str) -> Node {
    match cs[*i] {
        '?' => {
            *i += 1;
            Node::Wildcard
        }
        '[' => {
            *i += 1;
            assert!(!matches!(cs.get(*i), None | Some('[' | ']' | '|')), "bad optional in {src:?}");
            let child = parse_node(cs, i, src);
            assert_eq!(cs.get(*i), Some(&']'), "unclosed optional in {src:?}");
            *i += 1;
            Node::Optional(Box::new(child))
        }
        _ => {
            let mut lit = String::new();
            while *i < cs.len() && !matches!(cs[*i], '[' | ']' | '?' | '|') {
                if cs[*i] == '\\' {
                    *i += 1;
                    assert!(matches!(cs.get(*i), Some('\\' | '[' | ']' | '?' | '|')), "bad escape in {src:?}");
                }
                lit.push(cs[*i]);
                *i += 1;
            }
            Node::Literal(lit.encode_utf16().collect())
        }
    }
}

fn is_word(u: u16) -> bool {
    u < 0x80 && ((u as u8).is_ascii_alphanumeric() || u == b'_' as u16)
}

fn at_boundary(s: &[u16], i: usize) -> bool {
    let before = i > 0 && is_word(s[i - 1]);
    let after = i < s.len() && is_word(s[i]);
    before != after
}

fn match_from(p: &Pattern, s: &[u16], node: usize, pos: usize) -> Option<usize> {
    let Some(n) = p.nodes.get(node) else {
        return (!p.boundary_end || at_boundary(s, pos)).then_some(pos);
    };
    match n {
        Node::Optional(child) => step(child, s, pos)
            .and_then(|next| match_from(p, s, node + 1, next))
            .or_else(|| match_from(p, s, node + 1, pos)),
        n => step(n, s, pos).and_then(|next| match_from(p, s, node + 1, next)),
    }
}

fn step(n: &Node, s: &[u16], pos: usize) -> Option<usize> {
    match n {
        Node::Literal(l) => s[pos..].starts_with(l).then_some(pos + l.len()),
        Node::Wildcard => (pos < s.len()).then_some(pos + 1),
        Node::Optional(_) => unreachable!("optionals do not nest"),
    }
}

fn find_all(p: &Pattern, s: &[u16]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    'scan: while from <= s.len() {
        for start in from..=s.len() {
            if p.boundary_start && !at_boundary(s, start) {
                continue;
            }
            if let Some(end) = match_from(p, s, 0, start) {
                out.push((start, end));
                from = if end == start { end + 1 } else { end };
                continue 'scan;
            }
        }
        break;
    }
    out
}

struct Collapse {
    last: Option<u32>,
    remaining: Option<i64>,
    threshold: fn(u32) -> Option<i64>,
}

impl Collapse {
    fn apply(&mut self, c: u32) -> Option<u32> {
        if self.last == Some(c) {
            return match &mut self.remaining {
                None => Some(c),
                Some(r) => {
                    *r -= 1;
                    (*r >= 0).then_some(c)
                }
            };
        }
        let t = (self.threshold)(c);
        self.last = Some(c);
        self.remaining = t.map(|t| t - 1);
        (t != Some(0)).then_some(c)
    }
}

fn blacklist_threshold(c: u32) -> Option<i64> {
    Some(if matches!(char::from_u32(c), Some('b' | 'e' | 'o' | 'l' | 's' | 'g')) { 2 } else { 1 })
}

fn whitelist_threshold(c: u32) -> Option<i64> {
    (c == ' ' as u32).then_some(1)
}

fn ascii_lower(c: u32) -> u32 {
    if (b'A' as u32..=b'Z' as u32).contains(&c) { c ^ 0x20 } else { c }
}

impl Matcher {
    fn stateless(&self, c: u32) -> u32 {
        let c = self.confusables.get(&c).copied().unwrap_or(c);
        ascii_lower(self.leetspeak.get(&c).copied().unwrap_or(c))
    }

    fn transform(&self, input: &[u16], blacklist: bool) -> (Vec<usize>, Vec<u16>) {
        let mut collapse = Collapse {
            last: None,
            remaining: None,
            threshold: if blacklist { blacklist_threshold } else { whitelist_threshold },
        };
        let (mut map, mut out) = (Vec::new(), Vec::new());
        let mut pos = 0;
        for c in char::decode_utf16(input.iter().copied()) {
            let (cp, width) = match c {
                Ok(c) => (c as u32, c.len_utf16()),
                Err(e) => (e.unpaired_surrogate() as u32, 1),
            };
            let t = if blacklist { self.stateless(cp) } else { ascii_lower(cp) };
            if let Some(t) = collapse.apply(t) {
                match char::from_u32(t) {
                    Some(ch) => out.extend(ch.encode_utf16(&mut [0; 2]).iter()),
                    None => out.push(t as u16),
                }
                map.resize(out.len(), pos);
            }
            pos += width;
        }
        (map, out)
    }

    fn whitelisted(&self, input: &[u16]) -> Vec<(usize, usize)> {
        let (map, t) = self.transform(input, false);
        let mut spans = Vec::new();
        for term in &self.whitelist {
            let mut from = 0;
            while let Some(start) = index_of(&t, term, from) {
                spans.push((map[start], widen_end(input, map[start + term.len() - 1])));
                from = start + term.len();
            }
        }
        spans
    }

    fn get_all_matches(&self, input: &[u16], sorted: bool) -> Vec<Match> {
        let white = self.whitelisted(input);
        let (map, t) = self.transform(input, true);
        let mut out = Vec::new();
        for (term_id, p) in self.patterns.iter().enumerate() {
            for (s, e) in find_all(p, &t) {
                let start_index = map[s];
                let end_index = widen_end(input, map[e - 1]);
                if white.iter().any(|&(lo, hi)| lo <= start_index && end_index <= hi) {
                    continue;
                }
                let match_length = char::decode_utf16(t[s..e].iter().copied()).count();
                out.push(Match { start_index, end_index, match_length, term_id });
            }
        }
        if sorted {
            out.sort_by_key(|m| (m.start_index, m.end_index, m.term_id));
        }
        out
    }
}

fn widen_end(input: &[u16], end: usize) -> usize {
    let pair = end + 1 < input.len()
        && (0xD800..=0xDBFF).contains(&input[end])
        && (0xDC00..=0xDFFF).contains(&input[end + 1]);
    end + pair as usize
}

fn index_of(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if from > hay.len() || needle.len() > hay.len() - from {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..].starts_with(needle))
}

pub fn get_all_matches(text: &str, sorted: bool) -> Vec<Match> {
    MATCHER.get_all_matches(&text.encode_utf16().collect::<Vec<_>>(), sorted)
}

pub fn censor(text: &str, matches: &[Match], mut strategy: impl FnMut(&Match) -> String) -> String {
    if matches.is_empty() {
        return text.to_owned();
    }
    let input: Vec<u16> = text.encode_utf16().collect();
    let mut sorted = matches.to_vec();
    sorted.sort_by_key(|m| (m.start_index, m.end_index, m.term_id));
    let mut out: Vec<u16> = Vec::new();
    let mut last = 0;
    for m in &sorted {
        if last > m.end_index {
            continue;
        }
        if m.start_index >= last {
            out.extend(&input[last.min(input.len())..m.start_index.min(input.len())]);
        }
        let shown = Match { start_index: m.start_index.max(last), ..*m };
        out.extend(strategy(&shown).encode_utf16());
        last = m.end_index + 1;
    }
    out.extend(&input[last.min(input.len())..]);
    String::from_utf16_lossy(&out)
}

const GRAWLIX: [char; 7] = ['$', '#', '@', '!', '%', '&', '*'];

fn replacement(length: usize, style: CensorStyle, pick: &mut dyn FnMut(usize) -> usize) -> String {
    match style {
        CensorStyle::Emoji => "\u{1F92C}".repeat(length.div_ceil(2).max(1)),
        CensorStyle::Asterisks => "*".repeat(length),
        CensorStyle::Block => "\u{2588}".repeat(length),
        CensorStyle::Hearts => "\u{2665}".repeat(length),
        CensorStyle::Grawlix => (0..length).map(|_| GRAWLIX[pick(GRAWLIX.len())]).collect(),
    }
}

// Ids inside [](mention:...) are random and sometimes spell a listed word.
fn references(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("](").map(|i| from + i) {
        let rest = &text[i + 2..];
        let close = rest.find(|c: char| c == ')' || c.is_whitespace()).filter(|&n| rest.as_bytes()[n] == b')');
        match close {
            Some(n) if ["mention:", "role:", "channel:"].iter().any(|s| rest.starts_with(s)) => {
                let start = text[..i].encode_utf16().count();
                out.push((start, start + text[i..i + n + 3].encode_utf16().count() - 1));
                from = i + n + 3;
            }
            _ => from = i + 2,
        }
    }
    out
}

fn find_matches(text: &str) -> Vec<Match> {
    let refs = references(text);
    get_all_matches(text, true).into_iter().filter(|m| !refs.iter().any(|&(a, b)| m.start_index <= b && m.end_index >= a)).collect()
}

pub fn process(text: &str, mode: ProfanityMode, style: CensorStyle) -> Outcome {
    process_with(text, mode, style, &mut |n| OsRng.next_u32() as usize % n)
}

pub fn process_with(text: &str, mode: ProfanityMode, style: CensorStyle, pick: &mut dyn FnMut(usize) -> usize) -> Outcome {
    if mode == ProfanityMode::Off {
        return Outcome::Pass { text: text.to_owned(), matches: None };
    }
    let raw = find_matches(text);
    match mode {
        ProfanityMode::Off => unreachable!(),
        ProfanityMode::Flag => Outcome::Pass {
            text: text.to_owned(),
            matches: (!raw.is_empty())
                .then(|| raw.iter().map(|m| Span { start_index: m.start_index, end_index: m.end_index }).collect()),
        },
        ProfanityMode::Censor => Outcome::Pass {
            text: censor(text, &raw, |m| replacement(m.match_length, style, pick)),
            matches: None,
        },
        ProfanityMode::Block if raw.is_empty() => Outcome::Pass { text: text.to_owned(), matches: None },
        ProfanityMode::Block => Outcome::Reject,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_reference_ids_alone_and_filters_around_them() {
        let mention = "[](mention:user_09b61e42-2f0e-4ab0-9094-346882000cb3) can you check this?";
        assert!(!get_all_matches(mention, true).is_empty());
        let pass = |t: &str| Outcome::Pass { text: t.to_owned(), matches: None };
        assert_eq!(process(mention, ProfanityMode::Censor, CensorStyle::Asterisks), pass(mention));
        assert_eq!(process(mention, ProfanityMode::Block, CensorStyle::Asterisks), pass(mention));
        assert_eq!(process(&format!("ø {mention} shit"), ProfanityMode::Censor, CensorStyle::Asterisks), pass(&format!("ø {mention} ****")));
    }
    use serde_json::{Value, json};

    fn node_json(n: &Node) -> Value {
        match n {
            Node::Literal(l) => {
                let cps: Vec<u32> = char::decode_utf16(l.iter().copied()).map(|c| c.unwrap() as u32).collect();
                json!({"kind": 2, "chars": cps})
            }
            Node::Optional(c) => json!({"kind": 0, "childNode": node_json(c)}),
            Node::Wildcard => json!({"kind": 1}),
        }
    }

    fn span_json(m: &Match) -> Value {
        json!([m.start_index, m.end_index, m.match_length, m.term_id])
    }

    #[test]
    fn matches_and_censoring_match_ts() {
        let d: Value = serde_json::from_str(include_str!("../profanity_corpus.json")).unwrap();
        let m = &*MATCHER;

        let pats = d["dataset"]["patterns"].as_array().unwrap();
        assert_eq!(pats.len(), m.patterns.len(), "pattern count");
        for (want, p) in pats.iter().zip(&m.patterns) {
            let got = json!({
                "id": want["id"], "requireWordBoundaryAtStart": p.boundary_start,
                "requireWordBoundaryAtEnd": p.boundary_end, "nodes": p.nodes.iter().map(node_json).collect::<Vec<_>>(),
            });
            assert_eq!(&got, want, "pattern {}", want["id"]);
        }
        assert_eq!(d["dataset"]["whitelist"], json!(data::WHITELIST), "whitelist");

        for c in d["chars"].as_array().unwrap() {
            let (from, to) = (c[0].as_u64().unwrap() as u32, c[1].as_u64().unwrap() as u32);
            assert_eq!(m.stateless(from), to, "char U+{from:04X}");
        }

        for (s, want) in d["styles"].as_array().unwrap().iter().map(|s| (s[0].as_str().unwrap(), s[1].as_str().unwrap())) {
            assert_eq!(format!("{:?}", CensorStyle::from_setting(s)).to_lowercase(), want, "style {s:?}");
        }

        let cases = d["cases"].as_array().unwrap();
        for c in cases {
            let text = c["text"].as_str().unwrap();
            let got: Vec<Value> = get_all_matches(text, true).iter().map(span_json).collect();
            assert_eq!(Value::from(got), c["matches"], "sorted matches {text:?}");
            if let Some(want) = c.get("unsorted") {
                let got: Vec<Value> = get_all_matches(text, false).iter().map(span_json).collect();
                assert_eq!(&Value::from(got), want, "unsorted matches {text:?}");
            }
            let Some(procs) = c.get("process") else { continue };
            for (key, want) in procs.as_object().unwrap() {
                let (mode, style) = key.split_once(':').unwrap_or((key, "emoji"));
                let mut k = 0;
                let mut pick = |n: usize| {
                    k += 1;
                    ((k - 1) * 3) % n
                };
                let got = match process_with(text, ProfanityMode::from_setting(mode), CensorStyle::from_setting(style), &mut pick) {
                    Outcome::Reject => json!({"action": "reject"}),
                    Outcome::Pass { text, matches: None } => json!({"action": "pass", "text": text}),
                    Outcome::Pass { text, matches: Some(ms) } => json!({"action": "pass", "text": text,
                        "matches": ms.iter().map(|m| json!({"startIndex": m.start_index, "endIndex": m.end_index})).collect::<Vec<_>>()}),
                };
                assert_eq!(&got, want, "{key} {text:?}");
            }
        }
        assert!(cases.len() > 500, "corpus shrank to {}", cases.len());
    }

    #[test]
    fn mode_setting_reads_like_ts() {
        assert_eq!(ProfanityMode::from_setting("OFF"), ProfanityMode::Off);
        assert_eq!(ProfanityMode::from_setting("flag"), ProfanityMode::Flag);
        assert_eq!(ProfanityMode::from_setting("Block"), ProfanityMode::Block);
        assert_eq!(ProfanityMode::from_setting(""), ProfanityMode::Censor);
        assert_eq!(ProfanityMode::from_setting("nope"), ProfanityMode::Censor);
    }
}
