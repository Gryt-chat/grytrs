#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub name: String,
    pub start: usize,
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-'
}

pub fn query_at(text: &str, caret: usize) -> Option<Query> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];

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

pub fn closed_at(text: &str, caret: usize) -> Option<Query> {
    if caret > text.len() || !text.is_char_boundary(caret) || text[caret..].starts_with(name_char) {
        return None;
    }
    let before = text[..caret].strip_suffix(':')?;
    let name_start = before.len() - before.chars().rev().take_while(|c| name_char(*c)).count();
    let rest = before[..name_start].strip_suffix(':')?;
    let word = rest.chars().next_back().is_none_or(|c| c.is_whitespace() || c == '(');
    if name_start == before.len() || !word {
        return None;
    }
    Some(Query { name: before[name_start..].to_string(), start: rest.len() })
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

    #[test]
    fn a_closing_colon_closes_the_name_behind_it() {
        let c = |t: &str| closed_at(t, t.len());
        assert_eq!(c("hi :smile:"), Some(Query { name: "smile".into(), start: 3 }));
        assert_eq!(c(":o:"), Some(Query { name: "o".into(), start: 0 }));
        assert_eq!(c("(:+1:"), Some(Query { name: "+1".into(), start: 1 }));
    }

    #[test]
    fn a_colon_that_closes_nothing_is_left_alone() {
        let c = |t: &str| closed_at(t, t.len());
        assert_eq!(c("smile:"), None);
        assert_eq!(c("::"), None);
        assert_eq!(c("12:30:"), None);
        assert_eq!(c("a:smile:"), None);
        assert_eq!(closed_at(":smile:x", 7), None);
    }
}
