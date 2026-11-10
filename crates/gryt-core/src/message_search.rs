//! `messageSearch.ts`: the server snippet's match marks, and the filter being
//! typed at the end of the box. The date helpers there read local time, so
//! they wait for a caller that knows the zone.

const MARK_START: char = '\u{2}';
const MARK_END: char = '\u{3}';

/// `SEARCH_FILTER_KEYS`.
pub const SEARCH_FILTER_KEYS: [&str; 5] = ["from", "in", "has", "before", "after"];

/// `snippetParts`: the snippet split on its `\u{2}`…`\u{3}` marks, each run
/// flagged as the match or not. A start with no end after it is dropped, and the
/// rest reads plain. Empty runs go.
pub fn snippet_parts(snippet: &str) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    let mut rest = snippet;
    while !rest.is_empty() {
        let start = rest.find(MARK_START);
        let end = start.and_then(|s| rest[s + 1..].find(MARK_END).map(|e| s + 1 + e));
        let (Some(start), Some(end)) = (start, end) else {
            parts.push((rest.replace([MARK_START, MARK_END], ""), false));
            break;
        };
        if start > 0 {
            parts.push((rest[..start].to_string(), false));
        }
        parts.push((rest[start + 1..end].to_string(), true));
        rest = &rest[end + 1..];
    }
    parts.retain(|(t, _)| !t.is_empty());
    parts
}

/// `activeFilterToken`: the `from:al` being typed at the very end, as its key,
/// what's typed so far, and the byte where `from` starts.
pub fn active_filter_token(text: &str) -> Option<(&'static str, &str, usize)> {
    // `(^|\s)(from|in|has|before|after):(\S*)$`, case-blind on the key.
    let tail_start = text.rfind(crate::js::is_space).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let token = &text[tail_start..];
    let (key, partial) = token.split_once(':')?;
    let key = SEARCH_FILTER_KEYS.iter().find(|k| k.eq_ignore_ascii_case(key))?;
    Some((key, partial, tail_start))
}
