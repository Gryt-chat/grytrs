//! `components/emojiQuery.ts`. The same rule as mobile's `queryAt`: the
//! shortcode being typed just behind the caret, or nothing.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// What has been typed after the colon.
    pub name: String,
    /// Where the colon is, so a pick knows what to replace.
    pub start: usize,
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-'
}

/// `/(^|[\s(]):([a-zA-Z0-9_+-]*)$/` behind the caret, with nothing of the name
/// in front of it.
///
/// The colon has to start a word, so `host:3000` and `12:30` are not
/// shortcodes. Fewer than two characters is nothing yet, which is why typing
/// a bare `:` opens nothing.
pub fn query_at(text: &str, caret: usize) -> Option<Query> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];

    // More of the name after the caret means an edit in the middle of it.
    if text[caret..].starts_with(name_char) {
        return None;
    }

    let name_start = before.len() - before.chars().rev().take_while(|c| name_char(*c)).map(char::len_utf8).sum::<usize>();
    let name = &before[name_start..];
    let colon = before[..name_start].chars().next_back()?;
    if colon != ':' {
        return None;
    }
    let before_colon = &before[..name_start - 1];
    match before_colon.chars().next_back() {
        None => {}
        Some(c) if c.is_whitespace() || c == '(' => {}
        Some(_) => return None,
    }
    if name.chars().count() < 2 {
        return None;
    }
    Some(Query {
        name: name.to_string(),
        start: name_start - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(text: &str) -> Option<Query> {
        query_at(text, text.len())
    }

    #[test]
    fn two_characters_after_a_colon_is_a_query() {
        assert_eq!(
            q("hey :ta"),
            Some(Query { name: "ta".into(), start: 4 })
        );
        assert_eq!(q(":tada"), Some(Query { name: "tada".into(), start: 0 }));
        assert_eq!(q("(:ta"), Some(Query { name: "ta".into(), start: 1 }));
    }

    #[test]
    fn one_character_is_nothing_yet() {
        assert_eq!(q(":t"), None);
        assert_eq!(q(":"), None);
    }

    #[test]
    fn a_colon_in_the_middle_of_a_word_is_not_one() {
        assert_eq!(q("host:3000"), None);
        assert_eq!(q("12:30"), None);
        assert_eq!(q("https://gryt.chat"), None);
    }

    #[test]
    fn an_edit_in_the_middle_of_a_name_opens_nothing() {
        // The caret sits inside ":tada", with "da" still after it.
        assert_eq!(query_at(":tada", 3), None);
    }

    #[test]
    fn the_name_takes_the_characters_a_shortcode_takes() {
        assert_eq!(q(":+1"), Some(Query { name: "+1".into(), start: 0 }));
        assert_eq!(
            q(":flag_no"),
            Some(Query { name: "flag_no".into(), start: 0 })
        );
    }

    #[test]
    fn a_finished_shortcode_is_not_a_query() {
        assert_eq!(q(":tada:"), None);
    }
}
