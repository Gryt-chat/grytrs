//! `discord/match.ts`: suggested matches between Discord channels and the ones here, by name.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

pub(crate) struct Side {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: &'static str,
}

const FILLER: [&str; 6] = ["chat", "channel", "text", "voice", "general-chat", "the"];

/// Lowercase, emoji and separators gone, filler words dropped: "💬・general-chat" and "General" meet.
fn normalize(name: &str) -> String {
    static SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("a fixed pattern"));
    let nfkd: String = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd().normalize(&name.to_lowercase()).into_owned();
    let spaced = SEP.replace_all(&nfkd, " ");
    crate::js::trim(&spaced).split(' ').filter(|w| !w.is_empty() && !FILLER.contains(w)).collect::<Vec<_>>().join(" ")
}

/// Pairs of UTF-16 units, as `slice(i, i + 2)` takes them.
fn bigrams(s: &str) -> HashMap<(u16, u16), usize> {
    let t: Vec<u16> = s.encode_utf16().filter(|u| *u != u16::from(b' ')).collect();
    let mut m = HashMap::new();
    for w in t.windows(2) {
        *m.entry((w[0], w[1])).or_insert(0) += 1;
    }
    m
}

/// Dice similarity of the normalised names, 0 to 1; a short name inside a longer one is close.
fn similarity(a: &str, b: &str) -> f64 {
    let (x, y) = (normalize(a), normalize(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    if x == y {
        return 1.0;
    }
    if crate::js::len(&x) >= 3 && crate::js::len(&y) >= 3 && (x.contains(&y) || y.contains(&x)) {
        return 0.85;
    }
    let (bx, by) = (bigrams(&x), bigrams(&y));
    let overlap: usize = bx.iter().map(|(g, n)| (*n).min(by.get(g).copied().unwrap_or(0))).sum();
    let total: usize = bx.values().sum::<usize>() + by.values().sum::<usize>();
    if total == 0 { 0.0 } else { 2.0 * overlap as f64 / total as f64 }
}

/// Best pairs first, one channel here per Discord one, same kind only. The owner confirms.
pub(crate) fn suggest(discord: &[Side], gryt: &[Side]) -> HashMap<String, String> {
    let mut pairs = Vec::new();
    for d in discord {
        for g in gryt {
            if d.kind != g.kind {
                continue;
            }
            let score = similarity(&d.name, &g.name);
            if score >= 0.6 {
                pairs.push((&d.id, &g.id, score));
            }
        }
    }
    // A stable sort, as `Array.prototype.sort` is.
    pairs.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let (mut out, mut taken) = (HashMap::new(), Vec::new());
    for (d, g, _) in pairs {
        if out.contains_key(d) || taken.contains(&g) {
            continue;
        }
        out.insert(d.clone(), g.clone());
        taken.push(g);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_meet_as_in_ts() {
        assert_eq!(super::normalize("💬・General-Chat"), "general");
        assert_eq!(super::normalize("Café talk"), "cafe talk");
        assert_eq!(super::similarity("💬・general-chat", "General"), 1.0);
        assert_eq!(super::similarity("memes", "dank-memes"), 0.85);
        assert!((super::similarity("night", "nacht") - 0.25).abs() < 1e-9);
    }
}
