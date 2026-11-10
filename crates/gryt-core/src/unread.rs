//! `useUnreadTracker` and `useMentionTracker`: how much is waiting in each
//! conversation on one server. Unread is something happening here; a mention
//! is it happening to you.

use std::collections::HashMap;

pub type Counts = HashMap<String, usize>;

/// `setServerUnread`, from `read:list` (GRYT-2047). A conversation the server
/// holds a marker for takes the server's count. One with no marker keeps what
/// this window counted, since the server has nothing to say about it.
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

/// `setMentionCounts`, from `mentions:list`. Replaced rather than merged:
/// anything it left out was read elsewhere.
pub fn set_mentions(map: &mut Counts, counts: &Counts) {
    map.clear();
    map.extend(counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k.clone(), *n)));
}

/// One of `mentions:list`'s rows: where it landed, and `everyone`, `here`, a role or a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionRow {
    pub conversation_id: String,
    pub kind: Option<String>,
}

/// `suppressed` in `registerServerSocketEvents`: an @everyone or @here, while the
/// server's "Suppress @everyone and @here" is on.
pub fn suppressed(kind: Option<&str>, on: bool) -> bool {
    on && matches!(kind, Some("everyone" | "here"))
}

/// `mentions:list`'s counts. With Suppress on they're counted again from the rows
/// that are left, since the server's own counts include the mass mentions.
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

/// `addMention`, from `mention:new`.
pub fn add_mention(map: &mut Counts, conversation_id: &str) {
    *map.entry(conversation_id.to_string()).or_insert(0) += 1;
}

/// `clearMentions`. `keep` is what the server won't have cleared: mentions
/// inside the conversation's threads (GRYT-1014).
pub fn clear_mentions(map: &mut Counts, conversation_id: &str, keep: usize) {
    if keep > 0 {
        if let Some(n) = map.get_mut(conversation_id) {
            *n = keep;
        }
    } else {
        map.remove(conversation_id);
    }
}

/// `UnreadIndicator`: the larger of the two, since neither contains the other,
/// and whether any of it named you. `None` when nothing is waiting.
pub fn indicator(unread: usize, mentions: usize) -> Option<(usize, bool)> {
    let count = unread.max(mentions);
    (count > 0).then_some((count, mentions > 0))
}

/// The badge's title.
pub fn indicator_title(count: usize, mentions: usize) -> String {
    if mentions > 0 { format!("{count} unread, {mentions} naming you") } else { format!("{count} unread") }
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
    fn the_badge_is_the_larger_count() {
        assert_eq!(indicator(1, 3), Some((3, true)));
        assert_eq!(indicator(4, 0), Some((4, false)));
        assert_eq!(indicator(0, 0), None);
        assert_eq!(indicator_title(3, 3), "3 unread, 3 naming you");
    }

    fn row(id: &str, kind: Option<&str>) -> MentionRow {
        MentionRow { conversation_id: id.into(), kind: kind.map(str::to_string) }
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
