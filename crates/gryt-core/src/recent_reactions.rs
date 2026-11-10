//! `utils/recentReactions.ts`: the reactions somebody reaches for, per device and
//! per host. These take and give the stored string, so the caller owns where it lives.

use serde_json::Value;

const STORAGE_PREFIX: &str = "gryt:recentReactions";
const MAX_STORED: usize = 30;

/// `DEFAULT_REACTIONS`, what a short list is padded with.
pub const DEFAULT_REACTIONS: [&str; 6] = ["\u{1f44d}", "\u{2764}\u{fe0f}", "\u{1f602}", "\u{1f62e}", "\u{1f622}", "\u{1f44e}"];

#[derive(Debug, Clone, PartialEq)]
pub struct ReactionUse {
    pub src: String,
    pub count: f64,
    pub used_at: f64,
}

/// An empty host is no host, as it is to `serverHost ? … : …`.
pub fn storage_key(host: Option<&str>) -> String {
    match host.filter(|h| !h.is_empty()) {
        Some(h) => format!("{STORAGE_PREFIX}:{h}"),
        None => STORAGE_PREFIX.to_string(),
    }
}

/// `readStorage`. A plain list of strings is the older shape, most recent first,
/// and comes back as one use each a millisecond apart.
pub fn read_uses(raw: Option<&str>, now: f64) -> Vec<ReactionUse> {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else { return Vec::new() };
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    if list.iter().all(Value::is_string) {
        return list
            .iter()
            .enumerate()
            .map(|(i, v)| ReactionUse { src: v.as_str().unwrap().to_string(), count: 1.0, used_at: now - i as f64 })
            .collect();
    }
    list.iter()
        .filter_map(|v| {
            let o = v.as_object()?;
            Some(ReactionUse {
                src: o.get("src")?.as_str()?.to_string(),
                count: o.get("count")?.as_f64()?,
                used_at: o.get("usedAt")?.as_f64()?,
            })
        })
        .collect()
}

/// `writeStorage`'s `JSON.stringify`, numbers printed the way JS prints them.
pub fn write_uses(uses: &[ReactionUse]) -> String {
    let rows: Vec<String> = uses
        .iter()
        .map(|u| {
            format!(
                "{{\"src\":{},\"count\":{},\"usedAt\":{}}}",
                serde_json::to_string(&u.src).unwrap(),
                crate::js::number_to_string(u.count),
                crate::js::number_to_string(u.used_at)
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// A JS comparator's result as an ordering; a NaN difference counts as equal.
fn by_difference(d: f64) -> std::cmp::Ordering {
    if d > 0.0 {
        std::cmp::Ordering::Greater
    } else if d < 0.0 {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Equal
    }
}

fn by_use(a: &ReactionUse, b: &ReactionUse) -> std::cmp::Ordering {
    by_difference(b.count - a.count).then_with(|| by_difference(b.used_at - a.used_at))
}

fn pad_with_defaults(picked: Vec<String>, count: usize) -> Vec<String> {
    if picked.len() >= count {
        return picked.into_iter().take(count).collect();
    }
    let filler: Vec<String> = DEFAULT_REACTIONS.iter().filter(|d| !picked.iter().any(|p| p == *d)).map(|d| d.to_string()).collect();
    picked.into_iter().chain(filler).take(count).collect()
}

/// `getRecentReactions`: most recently used first, padded with the defaults.
pub fn recent_reactions(raw: Option<&str>, now: f64, count: usize) -> Vec<String> {
    let mut uses = read_uses(raw, now);
    uses.sort_by(|a, b| by_difference(b.used_at - a.used_at));
    pad_with_defaults(uses.into_iter().map(|u| u.src).collect(), count)
}

/// `getFrequentReactions`: most used first, the more recent winning a tie.
pub fn frequent_reactions(raw: Option<&str>, now: f64, count: usize) -> Vec<String> {
    let mut uses = read_uses(raw, now);
    uses.sort_by(by_use);
    pad_with_defaults(uses.into_iter().map(|u| u.src).collect(), count)
}

/// `recordReaction`: what to store after one more use of `src`. Trimmed by use, not age.
pub fn record_reaction(raw: Option<&str>, src: &str, now: f64) -> String {
    let mut uses = read_uses(raw, now);
    // `map` bumps every copy: an older list can hold one twice.
    if uses.iter().any(|u| u.src == src) {
        for u in uses.iter_mut().filter(|u| u.src == src) {
            u.count += 1.0;
            u.used_at = now;
        }
    } else {
        uses.insert(0, ReactionUse { src: src.to_string(), count: 1.0, used_at: now });
    }
    uses.sort_by(by_use);
    uses.truncate(MAX_STORED);
    write_uses(&uses)
}
