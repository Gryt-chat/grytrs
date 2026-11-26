//! The spam filter: `moderation/spamFilter.ts`. Per sender, in memory, from time-decayed
//! counts. DMs are judged on who, how many and how big, never on what was said.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

const HISTORY_MS: i64 = 15 * 60_000;
const HISTORY_MAX: usize = 60;
const TEXT_HALF_LIFE_MS: f64 = 2.0 * 60_000.0;
const ATTACHMENT_HALF_LIFE_MS: f64 = 60_000.0;
const DM_HALF_LIFE_MS: f64 = 5.0 * 60_000.0;
const MIN_FINGERPRINT_LEN: usize = 6;
const MIN_FUZZY_LEN: usize = 12;
const FUZZY_SIMILARITY: f64 = 0.8;
pub const STRIKE_MEMORY_MS: i64 = 7 * 24 * 60 * 60_000;
pub const TIMEOUT_LADDER_MINUTES: [i64; 4] = [1, 10, 60, 1440];

/// Unknown reads as normal, so a typo neither switches it off nor turns it up.
pub fn threshold(sensitivity: &str) -> f64 {
    match sensitivity {
        "low" => 15.0,
        "high" => 6.6,
        _ => 10.0,
    }
}

// JS's `\s`, spelled out: Rust's White_Space differs at U+0085, U+180E and U+FEFF.
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
static NOT_CONTENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\p{S}]").unwrap());
static PICTOGRAPH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Extended_Pictographic}").unwrap());
// No `u` flag in TS, so `\b` and `\w` are ASCII.
static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)(?:(?-u:\b)https?://|(?-u:\b)www\.|(?-u:\b)gryt://)[^{JS_SPACE}<>()\[\]]+")).unwrap());
static INVITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)(?:(?-u:\b)discord(?:app)?\.com/invite/|(?-u:\b)discord\.gg/|(?-u:\b)t\.me/|(?-u:\b)telegram\.me/|(?-u:\b)chat\.whatsapp\.com/|(?-u:\b)guilded\.gg/i/|(?-u:\b)gryt://invite|/invite/[A-Za-z0-9_-]+|/invite\?[^{JS_SPACE}]*code=)"
    ))
    .unwrap()
});

fn js_space(c: char) -> bool {
    crate::js::is_space(c)
}

/// `normalizeForSpam`: case, spacing, punctuation, invisible characters and repeats folded away.
pub fn normalize(text: &str) -> String {
    let nfkc = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc().normalize(text);
    let folded: String = nfkc.to_lowercase().chars().filter(|c| !matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')).collect();
    let folded = NOT_CONTENT.replace_all(&folded, "");
    let mut out = String::new();
    let mut previous = None;
    for c in folded.chars() {
        if Some(c) != previous {
            out.push(c);
        }
        previous = Some(c);
    }
    out
}

/// `countLinks`: invites count as links too.
pub fn count_links(text: &str) -> (usize, usize) {
    let invites = INVITE.find_iter(text).count();
    (URL.find_iter(text).count().max(invites), invites)
}

/// `wallWeight`: 1 for a wall of one character or of emoji, 2 for a huge one.
pub fn wall_weight(text: &str) -> u32 {
    let chars: Vec<char> = text.chars().filter(|c| !js_space(*c)).collect();
    if chars.len() < 30 {
        return 0;
    }
    let mut counts: HashMap<char, usize> = HashMap::new();
    let (mut top, mut run, mut longest, mut previous) = (0, 0, 0, None);
    for &c in &chars {
        let n = counts.entry(c).or_default();
        *n += 1;
        top = top.max(*n);
        run = if Some(c) == previous { run + 1 } else { 1 };
        longest = longest.max(run);
        previous = Some(c);
    }
    let pictographs = PICTOGRAPH.find_iter(text).count();
    let wall = top as f64 / chars.len() as f64 >= 0.6 || longest >= 40 || pictographs >= 30;
    match (wall, chars.len() >= 500) {
        (false, _) => 0,
        (true, true) => 2,
        (true, false) => 1,
    }
}

/// Somebody who joined minutes ago and starts messaging strangers is the classic shape.
pub fn new_member_weight(member_since_ms: Option<i64>, now: i64, dm: bool) -> f64 {
    let Some(since) = member_since_ms else { return 1.0 };
    let age = now - since;
    let (first, hour, day) = if dm { (2.0, 1.5, 1.25) } else { (1.5, 1.25, 1.1) };
    if age < 10 * 60_000 {
        first
    } else if age < 60 * 60_000 {
        hour
    } else if age < 24 * 60 * 60_000 {
        day
    } else {
        1.0
    }
}

pub enum Send {
    Channel { conversation_id: String, text: String, user_mentions: f64, mass_mentions: f64, role_mentions: f64, may_mention_everyone: bool, attachments: f64 },
    Dm { conversation_id: String, recipients: Vec<String>, size: f64, new_conversation: bool, attachments: f64 },
}

#[derive(Clone)]
struct Event {
    at: i64,
    dm: bool,
    conversation_id: String,
    fingerprint: String,
    bigrams: Option<HashMap<(char, char), f64>>,
    links: f64,
    invites: f64,
    mention_units: f64,
    wall: f64,
    attachments: f64,
    recipients: Vec<String>,
    size: f64,
    new_conversation: bool,
}

fn bigrams(fp: &str) -> HashMap<(char, char), f64> {
    let chars: Vec<char> = fp.chars().collect();
    let mut out = HashMap::new();
    for w in chars.windows(2) {
        *out.entry((w[0], w[1])).or_default() += 1.0;
    }
    out
}

fn dice(a: &HashMap<(char, char), f64>, b: &HashMap<(char, char), f64>) -> f64 {
    let (sa, sb): (f64, f64) = (a.values().sum(), b.values().sum());
    if sa == 0.0 || sb == 0.0 {
        return 0.0;
    }
    let shared: f64 = a.iter().map(|(k, n)| n.min(*b.get(k).unwrap_or(&0.0))).sum();
    2.0 * shared / (sa + sb)
}

fn same_text(a: &Event, b: &Event) -> bool {
    let (la, lb) = (a.fingerprint.chars().count(), b.fingerprint.chars().count());
    if la < MIN_FINGERPRINT_LEN || lb < MIN_FINGERPRINT_LEN {
        return false;
    }
    if a.fingerprint == b.fingerprint {
        return true;
    }
    let (Some(x), Some(y)) = (&a.bigrams, &b.bigrams) else { return false };
    if la.min(lb) as f64 / la.max(lb) as f64 >= 0.7 { dice(x, y) >= FUZZY_SIMILARITY } else { false }
}

/// `clampCount`.
fn clamp(n: f64, max: f64) -> f64 {
    if n.is_finite() { n.floor().clamp(0.0, max) } else { 0.0 }
}

fn to_event(send: &Send, at: i64) -> Event {
    match send {
        Send::Dm { conversation_id, recipients, size, new_conversation, attachments } => Event {
            at, dm: true, conversation_id: conversation_id.clone(), fingerprint: String::new(), bigrams: None, links: 0.0, invites: 0.0,
            mention_units: 0.0, wall: 0.0, attachments: clamp(*attachments, 3.0), recipients: recipients.clone(), size: clamp(*size, 9007199254740991.0),
            new_conversation: *new_conversation,
        },
        Send::Channel { conversation_id, text, user_mentions, mass_mentions, role_mentions, may_mention_everyone, attachments } => {
            let fingerprint = normalize(text);
            let (links, invites) = count_links(text);
            let (mass_w, role_w) = if *may_mention_everyone { (2.0, 1.0) } else { (5.0, 2.0) };
            Event {
                at, dm: false, conversation_id: conversation_id.clone(),
                bigrams: (fingerprint.chars().count() >= MIN_FUZZY_LEN).then(|| bigrams(&fingerprint)),
                fingerprint, links: (links as f64).min(3.0), invites: (invites as f64).min(2.0),
                mention_units: clamp(*user_mentions, 1000.0) + mass_w * clamp(*mass_mentions, 2.0) + role_w * clamp(*role_mentions, 3.0),
                wall: wall_weight(text) as f64, attachments: clamp(*attachments, 3.0), recipients: Vec::new(), size: 0.0, new_conversation: false,
            }
        }
    }
}

fn decay(age_ms: i64, half_life: f64) -> f64 {
    0.5f64.powf((age_ms.max(0) as f64) / half_life)
}

fn above(total: f64, free: f64, per: f64) -> f64 {
    (total - free).max(0.0) * per
}

/// A group counts as two people however big it is.
fn share(recipients: &[String]) -> f64 {
    if recipients.is_empty() { 0.0 } else { (2.0 / recipients.len() as f64).min(1.0) }
}

fn score(cur: &Event, past: &[Event], now: i64) -> Vec<(&'static str, f64)> {
    let mut signals = Vec::new();
    let mut add = |name, points: f64| {
        if points > 0.0 {
            signals.push((name, points));
        }
    };
    let attachments = cur.attachments + past.iter().map(|p| decay(now - p.at, ATTACHMENT_HALF_LIFE_MS) * p.attachments).sum::<f64>();
    add("attachments", above(attachments, 8.0, 1.5));
    if !cur.dm {
        let (mut dup, mut links, mut invites, mut mentions, mut walls) = (0.0, cur.links, cur.invites, cur.mention_units, cur.wall);
        let mut other: Vec<(String, f64)> = Vec::new();
        for p in past.iter().filter(|p| !p.dm) {
            let w = decay(now - p.at, TEXT_HALF_LIFE_MS);
            if same_text(cur, p) {
                dup += w;
                if p.conversation_id != cur.conversation_id {
                    match other.iter_mut().find(|(c, _)| *c == p.conversation_id) {
                        Some(slot) => slot.1 = slot.1.max(w),
                        None => other.push((p.conversation_id.clone(), w)),
                    }
                }
            }
            links += w * p.links;
            invites += w * p.invites;
            mentions += w * p.mention_units;
            walls += w * p.wall;
        }
        add("duplicate", 3.5 * dup);
        add("cross_channel", 3.0 * other.iter().map(|o| o.1).sum::<f64>());
        add("links", above(links, 2.0, 2.5));
        add("invites", above(invites, 1.0, 4.0));
        add("mentions", above(mentions, 6.0, 1.5));
        add("wall", 3.0 * walls);
        return signals;
    }
    let mut people: Vec<(String, f64)> = cur.recipients.iter().map(|r| (r.clone(), share(&cur.recipients))).collect();
    let mut fresh = if cur.new_conversation { 1.0 } else { 0.0 };
    let mut same_size: Vec<(String, f64)> = Vec::new();
    for p in past.iter().filter(|p| p.dm) {
        let w = decay(now - p.at, DM_HALF_LIFE_MS);
        let s = w * share(&p.recipients);
        for r in &p.recipients {
            match people.iter_mut().find(|(x, _)| x == r) {
                Some(slot) => slot.1 = slot.1.max(s),
                None => people.push((r.clone(), s)),
            }
        }
        if p.new_conversation {
            fresh += w;
        }
        if cur.size > 0.0 && p.size == cur.size && p.conversation_id != cur.conversation_id {
            match same_size.iter_mut().find(|(c, _)| *c == p.conversation_id) {
                Some(slot) => slot.1 = slot.1.max(w),
                None => same_size.push((p.conversation_id.clone(), w)),
            }
        }
    }
    add("dm_fanout", above(people.iter().map(|p| p.1).sum(), 5.0, 1.25));
    add("dm_new_conversations", above(fresh, 3.0, 2.0));
    add("dm_same_size", above(same_size.iter().map(|s| s.1).sum(), 2.0, 1.5));
    signals
}

#[derive(Debug)]
pub struct Verdict {
    pub spam: bool,
    pub score: f64,
    pub threshold: f64,
    pub weight: f64,
    pub signals: Vec<(&'static str, f64)>,
}

#[derive(Default)]
pub struct Filter {
    history: HashMap<String, Vec<Event>>,
}

impl Filter {
    /// Remembers the send unless it tripped. A trip clears the history, so one burst earns one timeout.
    pub fn evaluate(&mut self, sender: &str, member_since_ms: Option<i64>, send: &Send, sensitivity: &str, now: i64) -> Verdict {
        // TS sweeps idle senders every minute; this does it as it goes.
        self.history.retain(|_, events| events.last().is_some_and(|e| now - e.at <= HISTORY_MS));
        let mut past: Vec<Event> = self.history.get(sender).map(|h| h.iter().filter(|e| now - e.at <= HISTORY_MS).cloned().collect()).unwrap_or_default();
        let cur = to_event(send, now);
        let signals = score(&cur, &past, now);
        let weight = new_member_weight(member_since_ms, now, cur.dm);
        let score = signals.iter().map(|s| s.1).sum::<f64>() * weight;
        let threshold = threshold(sensitivity);
        let spam = score >= threshold;
        if spam {
            self.history.remove(sender);
        } else {
            past.push(cur);
            let keep = past.len().saturating_sub(HISTORY_MAX);
            self.history.insert(sender.into(), past.split_off(keep));
        }
        Verdict { spam, score, threshold, weight, signals }
    }
}

/// The timeout for this many strikes in the past week; past the end it stays at the last step.
pub fn timeout_minutes(prior_strikes: i64) -> i64 {
    TIMEOUT_LADDER_MINUTES[prior_strikes.clamp(0, TIMEOUT_LADDER_MINUTES.len() as i64 - 1) as usize]
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// Made by `scripts/server-parity/spam-corpus.cjs` from the TS filter.
    #[test]
    fn text_features_and_verdicts_match_ts() {
        let d: Value = serde_json::from_str(include_str!("spam_corpus.json")).unwrap();
        for h in d["helpers"].as_array().unwrap() {
            let t = h["text"].as_str().unwrap();
            assert_eq!(super::normalize(t), h["norm"].as_str().unwrap(), "normalize {t:?}");
            let (links, invites) = super::count_links(t);
            assert_eq!((links as i64, invites as i64), (h["links"]["links"].as_i64().unwrap(), h["links"]["invites"].as_i64().unwrap()), "links {t:?}");
            assert_eq!(super::wall_weight(t) as i64, h["wall"].as_i64().unwrap(), "wall {t:?}");
        }
        for run in d["runs"].as_array().unwrap() {
            let mut f = super::Filter::default();
            let since = run["sender"]["memberSince"].as_i64();
            for (step, want) in run["sends"].as_array().unwrap().iter().zip(run["verdicts"].as_array().unwrap()) {
                let (at, s) = (step[0].as_i64().unwrap(), &step[1]);
                let n = |k: &str| s[k].as_f64().unwrap_or(0.0);
                let send = if s["kind"] == "dm" {
                    super::Send::Dm {
                        conversation_id: s["conversationId"].as_str().unwrap().into(),
                        recipients: s["recipients"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().into()).collect(),
                        size: n("size"), new_conversation: s["newConversation"].as_bool().unwrap(), attachments: n("attachments"),
                    }
                } else {
                    super::Send::Channel {
                        conversation_id: s["conversationId"].as_str().unwrap().into(), text: s["text"].as_str().unwrap().into(),
                        user_mentions: n("userMentions"), mass_mentions: n("massMentions"), role_mentions: n("roleMentions"),
                        may_mention_everyone: s["mayMentionEveryone"].as_bool().unwrap(), attachments: n("attachments"),
                    }
                };
                let got = f.evaluate(run["sender"]["id"].as_str().unwrap(), since, &send, run["sensitivity"].as_str().unwrap(), at);
                let name = format!("{} at {at}", run["name"]);
                assert_eq!(got.spam, want["spam"].as_bool().unwrap(), "{name}");
                assert!((got.score - want["score"].as_f64().unwrap()).abs() < 1e-9, "{name}: {} vs {}", got.score, want["score"]);
                let names: Vec<&str> = want["signals"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
                assert_eq!(got.signals.iter().map(|s| s.0).collect::<Vec<_>>(), names, "{name}");
            }
        }
    }
}
