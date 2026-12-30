use crate::trn;
use std::collections::HashMap;

use crate::notification_prefs::Level;

pub type Counts = HashMap<String, usize>;

pub fn set_server_unread(map: &mut Counts, counts: &Counts, marked: &[String]) {
    for id in marked {
        map.remove(id);
    }
    for (id, n) in counts {
        if *n > 0 {
            map.insert(id.clone(), *n);
        }
    }
}

pub fn set_mentions(map: &mut Counts, counts: &Counts) {
    map.clear();
    map.extend(counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k.clone(), *n)));
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionRow {
    pub conversation_id: String,
    pub kind: Option<String>,
    pub thread_id: Option<String>,
}

// Thread id to its channel and unseen mentions; the server's threadCounts carries no channel.
pub type ThreadCounts = HashMap<String, (String, usize)>;

pub fn thread_mention_counts(rows: &[MentionRow], suppress: bool) -> ThreadCounts {
    let mut out = ThreadCounts::new();
    for row in rows.iter().filter(|r| !suppressed(r.kind.as_deref(), suppress)) {
        if let Some(t) = row.thread_id.as_deref().filter(|t| !t.is_empty()) {
            out.entry(t.to_string()).or_insert((row.conversation_id.clone(), 0)).1 += 1;
        }
    }
    out
}

// The channel's own mention count includes these.
pub fn thread_mentions_in(map: &ThreadCounts, conversation_id: &str) -> usize {
    map.values().filter(|(c, _)| c == conversation_id).map(|(_, n)| n).sum()
}

pub fn suppressed(kind: Option<&str>, on: bool) -> bool {
    on && matches!(kind, Some("everyone" | "here"))
}

pub fn mention_counts(counts: &Counts, rows: &[MentionRow], suppress: bool) -> Counts {
    if !suppress {
        return counts.clone();
    }
    let mut out = Counts::new();
    for row in rows.iter().filter(|r| !suppressed(r.kind.as_deref(), true)) {
        *out.entry(row.conversation_id.clone()).or_default() += 1;
    }
    out
}

pub fn add_mention(map: &mut Counts, conversation_id: &str) {
    *map.entry(conversation_id.to_string()).or_insert(0) += 1;
}

pub fn clear_mentions(map: &mut Counts, conversation_id: &str, keep: usize) {
    if keep > 0 {
        if let Some(n) = map.get_mut(conversation_id) {
            *n = keep;
        }
    } else {
        map.remove(conversation_id);
    }
}

pub fn indicator(unread: usize, mentions: usize) -> Option<(usize, bool)> {
    let count = unread.max(mentions);
    (count > 0).then_some((count, mentions > 0))
}

pub fn rail_totals<'a>(
    unread: impl IntoIterator<Item = (&'a str, usize)>,
    mentions: &Counts,
    direct: impl Fn(&str) -> bool,
    setting: impl Fn(&str) -> Level,
) -> (usize, usize) {
    let waiting = unread.into_iter().filter(|(id, _)| !direct(id) && setting(id) == Level::All).map(|(_, n)| n).sum();
    let named = mentions.iter().filter(|(id, _)| setting(id) != Level::None).map(|(_, n)| *n).sum();
    (waiting, named)
}

pub fn row_waiting(selected: bool, silent: bool, unread: usize, threads: usize) -> usize {
    if silent {
        return 0;
    }
    (if selected { 0 } else { unread }) + threads
}

pub fn indicator_title(count: usize, mentions: usize) -> String {
    if mentions > 0 { trn!(count, "{count} unread, {mentions} naming you", "{count} unread, {mentions} naming you", mentions) } else { trn!(count, "{count} unread", "{count} unread") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(xs: &[(&str, usize)]) -> Counts {
        xs.iter().map(|(k, n)| (k.to_string(), *n)).collect()
    }

    #[test]
    fn a_marker_overrides_what_was_counted_and_no_marker_keeps_it() {
        let mut map = counts(&[("a", 4), ("b", 2)]);
        set_server_unread(&mut map, &counts(&[("c", 1)]), &["a".into()]);
        assert_eq!(map, counts(&[("b", 2), ("c", 1)]));
    }

    #[test]
    fn mention_counts_replace_and_drop_zeros() {
        let mut map = counts(&[("old", 3)]);
        set_mentions(&mut map, &counts(&[("a", 2), ("b", 0)]));
        assert_eq!(map, counts(&[("a", 2)]));
        add_mention(&mut map, "a");
        add_mention(&mut map, "c");
        assert_eq!(map, counts(&[("a", 3), ("c", 1)]));
    }

    #[test]
    fn clearing_keeps_thread_mentions() {
        let mut map = counts(&[("a", 5)]);
        clear_mentions(&mut map, "a", 2);
        assert_eq!(map, counts(&[("a", 2)]));
        clear_mentions(&mut map, "a", 0);
        assert!(map.is_empty());
    }

    #[test]
    fn a_row_adds_thread_replies_even_in_the_open_channel_and_none_when_muted() {
        assert_eq!(row_waiting(false, false, 3, 2), 5);
        assert_eq!(row_waiting(true, false, 3, 2), 2);
        assert_eq!(row_waiting(false, true, 3, 2), 0);
    }

    #[test]
    fn the_badge_is_the_larger_count() {
        assert_eq!(indicator(1, 3), Some((3, true)));
        assert_eq!(indicator(4, 0), Some((4, false)));
        assert_eq!(indicator(0, 0), None);
        assert_eq!(indicator_title(3, 3), "3 unread, 3 naming you");
    }

    #[test]
    fn the_rail_counts_everything_channels_and_leaves_mentions_to_the_unmuted() {
        let unread = counts(&[("all", 2), ("quiet", 5), ("off", 7), ("dm_x", 3)]);
        let threads = [("all", 1), ("quiet", 4)];
        let mentions = counts(&[("all", 1), ("quiet", 2), ("off", 9), ("dm_x", 1)]);
        let setting = |id: &str| match id {
            "quiet" => Level::Mentions,
            "off" => Level::None,
            _ => Level::All,
        };
        let pairs = unread.iter().map(|(k, n)| (k.as_str(), *n)).chain(threads);
        assert_eq!(rail_totals(pairs, &mentions, |id| id == "dm_x", setting), (3, 4));
    }

    fn row(id: &str, kind: Option<&str>) -> MentionRow {
        MentionRow { conversation_id: id.into(), kind: kind.map(str::to_string), thread_id: None }
    }

    #[test]
    fn thread_mentions_count_per_thread_with_their_channel() {
        let mut rows = vec![row("a", None), row("a", Some("everyone")), row("b", None)];
        rows[0].thread_id = Some("t".into());
        rows[1].thread_id = Some("t".into());
        let all = thread_mention_counts(&rows, false);
        assert_eq!(all.get("t"), Some(&("a".to_string(), 2)));
        assert_eq!((all.len(), thread_mentions_in(&all, "a"), thread_mentions_in(&all, "b")), (1, 2, 0));
        assert_eq!(thread_mention_counts(&rows, true).get("t"), Some(&("a".to_string(), 1)));
    }

    #[test]
    fn suppress_drops_everyone_and_here_only() {
        assert!(suppressed(Some("everyone"), true));
        assert!(suppressed(Some("here"), true));
        assert!(!suppressed(Some("role"), true));
        assert!(!suppressed(Some("user"), true));
        assert!(!suppressed(None, true));
        assert!(!suppressed(Some("everyone"), false));
    }

    #[test]
    fn suppress_recounts_from_the_rows_left() {
        let server = counts(&[("a", 3), ("b", 1)]);
        let rows = [row("a", Some("everyone")), row("a", Some("user")), row("a", Some("here")), row("b", Some("here"))];
        assert_eq!(mention_counts(&server, &rows, false), server);
        assert_eq!(mention_counts(&server, &rows, true), counts(&[("a", 1)]));
    }
}
