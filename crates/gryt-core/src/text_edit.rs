use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Space,
    Break,
    Word,
    Punct,
}

fn class(c: char) -> Class {
    if c == '\n' {
        Class::Break
    } else if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

// Combining marks, joiners, variation selectors and skin tones take the class of the char before them.
fn extends(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F | 0x200C | 0x200D | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0xE0100..=0xE01EF)
}

fn classes(text: &str) -> Vec<(usize, Class)> {
    let mut out: Vec<(usize, Class)> = Vec::with_capacity(text.len());
    for (ix, c) in text.char_indices() {
        let class = match out.last() {
            Some(&(_, prev)) if extends(c) => prev,
            _ => class(c),
        };
        out.push((ix, class));
    }
    out
}

fn offset(text: &str, cs: &[(usize, Class)], i: usize) -> usize {
    cs.get(i).map_or(text.len(), |c| c.0)
}

pub fn prev_word(text: &str, at: usize) -> usize {
    let cs = classes(text);
    let mut i = cs.partition_point(|c| c.0 < at);
    while i > 0 && cs[i - 1].1 == Class::Space {
        i -= 1;
    }
    let Some(&(ix, class)) = i.checked_sub(1).map(|j| &cs[j]) else { return 0 };
    if class == Class::Break {
        return ix;
    }
    while i > 0 && cs[i - 1].1 == class {
        i -= 1;
    }
    offset(text, &cs, i)
}

// Chrome's word move on macOS and Linux.
pub fn next_word_end(text: &str, at: usize) -> usize {
    let cs = classes(text);
    let mut i = cs.partition_point(|c| c.0 < at);
    while i < cs.len() && cs[i].1 == Class::Space {
        i += 1;
    }
    let Some(&(_, class)) = cs.get(i) else { return text.len() };
    if class == Class::Break {
        return offset(text, &cs, i + 1);
    }
    while i < cs.len() && cs[i].1 == class {
        i += 1;
    }
    offset(text, &cs, i)
}

// Chrome's on Windows: past the word, then past the spaces after it.
pub fn word_around(text: &str, at: usize) -> Range<usize> {
    let cs = classes(text);
    let mut i = cs.partition_point(|c| c.0 < at);
    if i == cs.len() || (cs[i].1 == Class::Break && i > 0) {
        let Some(j) = i.checked_sub(1) else { return at..at };
        i = j;
    }
    let class = cs[i].1;
    if class == Class::Break {
        return at..at;
    }
    let (mut a, mut b) = (i, i + 1);
    while a > 0 && cs[a - 1].1 == class {
        a -= 1;
    }
    while b < cs.len() && cs[b].1 == class {
        b += 1;
    }
    offset(text, &cs, a)..offset(text, &cs, b)
}

pub fn line_around(text: &str, at: usize) -> Range<usize> {
    let at = at.min(text.len());
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    start..end
}

pub fn next_word_start(text: &str, at: usize) -> usize {
    let cs = classes(text);
    let mut i = cs.partition_point(|c| c.0 < at);
    let Some(&(_, class)) = cs.get(i) else { return text.len() };
    match class {
        Class::Break => return offset(text, &cs, i + 1),
        Class::Space => {}
        _ => {
            while i < cs.len() && cs[i].1 == class {
                i += 1;
            }
        }
    }
    while i < cs.len() && cs[i].1 == Class::Space {
        i += 1;
    }
    offset(text, &cs, i)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Typing,
    Erase,
    Own,
}

const HISTORY_LIMIT: usize = 100;

pub struct History<S> {
    undo: Vec<S>,
    redo: Vec<S>,
    open: Option<(Step, usize)>,
}

impl<S> Default for History<S> {
    fn default() -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), open: None }
    }
}

impl<S> History<S> {
    pub fn record(&mut self, step: Step, range: Range<usize>, caret: usize, before: S) {
        let merges = step != Step::Own && self.open.is_some_and(|(s, at)| s == step && (range.start == at || range.end == at));
        if !merges {
            self.undo.push(before);
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.open = (step != Step::Own).then_some((step, caret));
    }

    pub fn undo(&mut self, now: S) -> Option<S> {
        let back = self.undo.pop()?;
        self.redo.push(now);
        self.open = None;
        Some(back)
    }

    pub fn redo(&mut self, now: S) -> Option<S> {
        let forward = self.redo.pop()?;
        self.undo.push(now);
        self.open = None;
        Some(forward)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_takes_the_run_under_it_and_a_triple_click_the_line() {
        let t = "hi there, you\nnext line";
        assert_eq!(word_around(t, 4), 3..8);
        assert_eq!(word_around(t, 8), 8..9);
        assert_eq!(word_around(t, 13), 10..13);
        assert_eq!(word_around(t, t.len()), 19..23);
        assert_eq!(word_around("", 0), 0..0);
        assert_eq!(word_around("\n", 0), 0..0);
        assert_eq!(line_around(t, 4), 0..13);
        assert_eq!(line_around(t, 13), 0..13);
        assert_eq!(line_around(t, 14), 14..23);
        assert_eq!(line_around(t, t.len()), 14..23);
        assert_eq!(line_around("a\n\nb", 2), 2..2);
    }

    #[test]
    fn prev_word_skips_spaces_then_one_run() {
        let t = "hello world";
        assert_eq!(prev_word(t, 11), 6);
        assert_eq!(prev_word(t, 6), 0);
        assert_eq!(prev_word(t, 3), 0);
        assert_eq!(prev_word(t, 0), 0);
        assert_eq!(prev_word("a   ", 4), 0);
        assert_eq!(prev_word("   ", 3), 0);
    }

    #[test]
    fn punctuation_is_its_own_run() {
        let t = "foo.bar...baz";
        assert_eq!(prev_word(t, 13), 10);
        assert_eq!(prev_word(t, 10), 7);
        assert_eq!(prev_word(t, 7), 4);
        assert_eq!(next_word_end(t, 0), 3);
        assert_eq!(next_word_end(t, 3), 4);
        assert_eq!(next_word_end(t, 7), 10);
        assert_eq!(next_word_end("it's", 0), 2);
    }

    #[test]
    fn underscore_and_digits_are_word_chars() {
        assert_eq!(prev_word("x snake_case_2", 14), 2);
        assert_eq!(next_word_end("snake_case_2 x", 0), 12);
    }

    #[test]
    fn unicode_letters_are_word_chars() {
        let t = "hei blåbær";
        assert_eq!(prev_word(t, t.len()), 4);
        assert_eq!(next_word_end(t, 3), t.len());
        let t = "дом и сад";
        assert_eq!(prev_word(t, t.len()), "дом и ".len());
    }

    #[test]
    fn combining_marks_stay_in_their_word() {
        let t = "cafe\u{301} ok";
        assert_eq!(next_word_end(t, 0), "cafe\u{301}".len());
        assert_eq!(prev_word(t, "cafe\u{301}".len()), 0);
    }

    #[test]
    fn emoji_sequences_are_not_split() {
        let t = "hi 👍🏽";
        assert_eq!(prev_word(t, t.len()), 3);
        let family = "a 👨\u{200d}👩\u{200d}👧";
        assert_eq!(prev_word(family, family.len()), 2);
        assert_eq!(next_word_end(family, 1), family.len());
    }

    #[test]
    fn line_breaks_stop_a_word_move() {
        let t = "foo\nbar";
        assert_eq!(prev_word(t, 4), 3);
        assert_eq!(prev_word(t, 3), 0);
        assert_eq!(next_word_end(t, 3), 4);
        assert_eq!(next_word_end("foo  \nbar", 3), 6);
        assert_eq!(prev_word("foo\n   ", 7), 3);
    }

    #[test]
    fn next_word_end_skips_leading_spaces() {
        let t = "hello   world";
        assert_eq!(next_word_end(t, 0), 5);
        assert_eq!(next_word_end(t, 5), 13);
        assert_eq!(next_word_end(t, 13), 13);
    }

    #[test]
    fn next_word_start_takes_trailing_spaces() {
        let t = "hello   world";
        assert_eq!(next_word_start(t, 0), 8);
        assert_eq!(next_word_start(t, 2), 8);
        assert_eq!(next_word_start(t, 5), 8);
        assert_eq!(next_word_start(t, 8), 13);
        assert_eq!(next_word_start("a.b c", 1), 2);
        assert_eq!(next_word_start("foo \nbar", 0), 4);
        assert_eq!(next_word_start("foo \nbar", 4), 5);
    }

    #[test]
    fn typing_merges_into_one_step() {
        let mut h = History::default();
        h.record(Step::Typing, 0..0, 1, "");
        h.record(Step::Typing, 1..1, 2, "a");
        h.record(Step::Typing, 2..2, 3, "ab");
        assert_eq!(h.undo("abc"), Some(""));
        assert_eq!(h.undo(""), None);
        assert_eq!(h.redo(""), Some("abc"));
        assert_eq!(h.redo("abc"), None);
    }

    #[test]
    fn a_jump_or_another_kind_starts_a_step() {
        let mut h = History::default();
        h.record(Step::Typing, 0..0, 1, "");
        h.record(Step::Typing, 0..0, 1, "a");
        h.record(Step::Erase, 0..1, 0, "ba");
        h.record(Step::Erase, 0..1, 0, "a");
        h.record(Step::Typing, 0..0, 1, "");
        assert_eq!(h.undo("x"), Some(""));
        assert_eq!(h.undo(""), Some("ba"));
        assert_eq!(h.undo("ba"), Some("a"));
        assert_eq!(h.undo("a"), Some(""));
    }

    #[test]
    fn erases_merge_both_ways() {
        let mut h = History::default();
        h.record(Step::Erase, 2..3, 2, "abcd");
        h.record(Step::Erase, 1..2, 1, "abd");
        h.record(Step::Erase, 1..2, 1, "ad");
        assert_eq!(h.undo("a"), Some("abcd"));
    }

    #[test]
    fn own_steps_never_merge() {
        let mut h = History::default();
        h.record(Step::Own, 0..0, 3, "");
        h.record(Step::Own, 3..3, 6, "abc");
        h.record(Step::Typing, 6..6, 7, "abcdef");
        h.record(Step::Typing, 7..7, 8, "abcdefg");
        assert_eq!(h.undo("abcdefgh"), Some("abcdef"));
        assert_eq!(h.undo("abcdef"), Some("abc"));
        assert_eq!(h.undo("abc"), Some(""));
    }

    #[test]
    fn a_new_edit_drops_redo() {
        let mut h = History::default();
        h.record(Step::Own, 0..0, 1, "");
        assert_eq!(h.undo("a"), Some(""));
        h.record(Step::Own, 0..0, 1, "");
        assert_eq!(h.redo("b"), None);
    }

    #[test]
    fn typing_after_undo_starts_fresh() {
        let mut h = History::default();
        h.record(Step::Typing, 0..0, 1, "");
        h.record(Step::Typing, 1..1, 2, "a");
        assert_eq!(h.undo("ab"), Some(""));
        h.record(Step::Typing, 0..0, 1, "");
        h.record(Step::Typing, 1..1, 2, "x");
        assert_eq!(h.undo("xy"), Some(""));
    }

    #[test]
    fn history_is_capped() {
        let mut h = History::default();
        for i in 0..HISTORY_LIMIT + 10 {
            h.record(Step::Own, 0..0, 0, i);
        }
        let mut n = 0;
        while h.undo(0).is_some() {
            n += 1;
        }
        assert_eq!(n, HISTORY_LIMIT);
    }
}
