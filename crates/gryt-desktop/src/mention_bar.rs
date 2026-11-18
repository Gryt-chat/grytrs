//! `MentionAutocomplete.tsx`: the `@` and `#` lists over the composer.
//!
//! The query rule is `ChatEditor`'s `QUERY`, which is two regexes rather than
//! anything shared, so it is here rather than in `gryt-core`. What a pick
//! writes is shared though: `[@name](mention:id)` and `[#name](channel:id)`,
//! which is `mentionTokens.ts` and already in core.

/// What a row is, which decides its glyph and what picking it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Member,
    Everyone,
    Here,
    Channel,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub name: String,
    /// A server user id, a channel id, or the word for a mass mention.
    pub id: String,
    pub kind: Kind,
    /// A second line saying what picking it does.
    pub hint: Option<String>,
    /// `#1`, `#2`… when somebody else here uses this name too.
    pub tag: Option<String>,
}

impl Candidate {
    /// `glyph`: `#` for a channel, `@` for the mass mentions, and the first
    /// letter of a member's name.
    pub fn glyph(&self) -> String {
        match self.kind {
            Kind::Channel => "#".to_string(),
            Kind::Everyone | Kind::Here => "@".to_string(),
            Kind::Member => self
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default(),
        }
    }

    /// What the row shows: a mass mention wears its `@`, a member and a
    /// channel do not.
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Everyone | Kind::Here => format!("@{}", self.name),
            _ => self.name.clone(),
        }
    }

    /// What replaces the query. A mass mention is plain text, because the
    /// server decides whether it pinged and writes the link itself.
    pub fn insert(&self) -> String {
        match self.kind {
            Kind::Everyone => "@everyone ".to_string(),
            Kind::Here => "@here ".to_string(),
            Kind::Member => format!("[@{}](mention:{}) ", self.name, self.id),
            Kind::Channel => format!(
                "[#{}]({}) ",
                self.name,
                gryt_core::mentions::channel_href(&self.id, None)
            ),
        }
    }
}

/// `QUERY["@"]` is `(^|[\s])@([a-zA-Z0-9_ ]*)$` and `QUERY["#"]` is
/// `(^|[\s])#([a-zA-Z0-9_-]*)$`, both on the text behind the caret, and
/// neither fires when a name character follows it.
///
/// `#` is checked first, which is what `cq === null && mq` does there.
pub fn query_at(text: &str, caret: usize) -> Option<(char, String, usize)> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    // `word = at && !/^[a-zA-Z0-9_]/.test(at.after)`.
    if text[caret..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let before = &text[..caret];
    for (sigil, allowed) in [('#', "_-"), ('@', "_ ")] {
        let name_start = before.len()
            - before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || allowed.contains(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        // Checked on what's before the name, so a multi-byte character there can't be sliced.
        if !before[..name_start].ends_with(sigil) {
            continue;
        }
        let at = name_start - sigil.len_utf8();
        // `(^|[\s])`: the sigil starts a word.
        match before[..at].chars().next_back() {
            None => {}
            Some(c) if c.is_whitespace() => {}
            Some(_) => continue,
        }
        return Some((sigil, before[name_start..].to_string(), at));
    }
    None
}

/// `filterMembers`: names that start with the query first, then names that
/// merely contain it, fifteen in all. An empty query is the first fifteen as
/// they came.
pub fn filter<'a>(list: &'a [Candidate], query: &str) -> Vec<&'a Candidate> {
    if query.is_empty() {
        return list.iter().take(15).collect();
    }
    let q = query.to_lowercase();
    let mut prefix: Vec<&Candidate> = Vec::new();
    let mut substring: Vec<&Candidate> = Vec::new();
    for c in list {
        let name = c.name.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(c);
        } else if name.contains(&q) {
            substring.push(c);
        }
    }
    prefix.extend(substring);
    prefix.truncate(15);
    prefix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str) -> Candidate {
        Candidate {
            name: name.into(),
            id: format!("id-{name}"),
            kind: Kind::Member,
            hint: None,
            tag: None,
        }
    }

    #[test]
    fn the_sigil_has_to_start_a_word() {
        assert_eq!(
            query_at("hey @si", 7),
            Some(('@', "si".to_string(), 4))
        );
        assert_eq!(query_at("@si", 3), Some(('@', "si".to_string(), 0)));
        // An email is not a mention.
        assert_eq!(query_at("someone@example", 15), None);
    }

    #[test]
    fn a_channel_query_takes_a_hyphen_and_a_mention_takes_a_space() {
        assert_eq!(
            query_at("see #voice-dev", 14),
            Some(('#', "voice-dev".to_string(), 4))
        );
        // `[a-zA-Z0-9_ ]` for a mention: names have spaces in them.
        assert_eq!(
            query_at("@Sivert G", 9),
            Some(('@', "Sivert G".to_string(), 0))
        );
    }

    #[test]
    fn an_emoji_before_the_caret_is_not_sliced() {
        assert_eq!(query_at("\u{1f44d} ", 5), None);
        assert_eq!(query_at("\u{1f44d} @a", 7), Some(('@', "a".to_string(), 5)));
    }

    #[test]
    fn nothing_opens_in_the_middle_of_a_word() {
        // The caret sits inside "@sivert", with "ert" still after it.
        assert_eq!(query_at("@sivert", 4), None);
    }

    #[test]
    fn a_bare_sigil_opens_the_whole_list() {
        assert_eq!(query_at("@", 1), Some(('@', String::new(), 0)));
        assert_eq!(query_at("hey #", 5), Some(('#', String::new(), 4)));
    }

    #[test]
    fn a_name_that_starts_with_the_query_beats_one_that_contains_it() {
        let list = vec![member("Kari"), member("Sivert"), member("Oskar")];
        let hits = filter(&list, "ar");
        assert_eq!(hits[0].name, "Kari", "starts with it");
        assert_eq!(hits[1].name, "Oskar", "only contains it");
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn an_empty_query_is_the_list_as_it_came() {
        let list: Vec<Candidate> = (0..20).map(|i| member(&format!("m{i}"))).collect();
        assert_eq!(filter(&list, "").len(), 15);
        assert_eq!(filter(&list, "")[0].name, "m0");
    }

    #[test]
    fn what_a_pick_writes() {
        let mut c = member("Sivert");
        c.id = "user_abc".into();
        assert_eq!(c.insert(), "[@Sivert](mention:user_abc) ");

        c.kind = Kind::Channel;
        c.name = "general".into();
        c.id = "general".into();
        assert_eq!(c.insert(), "[#general](channel:general) ");

        c.kind = Kind::Everyone;
        assert_eq!(c.insert(), "@everyone ", "the server writes the link");
    }
}
