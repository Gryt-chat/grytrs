use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    H1,
    H2,
    H3,
    List,
    Olist,
    Quote,
}

impl Format {
    fn wraps(self) -> Option<&'static str> {
        match self {
            Format::Bold => Some("**"),
            Format::Italic => Some("*"),
            Format::Strike => Some("~~"),
            Format::Code => Some("`"),
            _ => None,
        }
    }

    fn prefix(self) -> Option<&'static str> {
        match self {
            Format::H1 => Some("# "),
            Format::H2 => Some("## "),
            Format::H3 => Some("### "),
            Format::List => Some("- "),
            Format::Olist => Some("1. "),
            Format::Quote => Some("> "),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Bold => "Bold (Ctrl+B)",
            Format::Italic => "Italic (Ctrl+I)",
            Format::Strike => "Strikethrough (Ctrl+Shift+X)",
            Format::Code => "Code",
            Format::Link => "Link",
            Format::H1 => "Heading 1",
            Format::H2 => "Heading 2",
            Format::H3 => "Heading 3",
            Format::List => "Bullet list",
            Format::Olist => "Numbered list",
            Format::Quote => "Quote",
        }
    }
}

pub const GROUPS: [&[Format]; 4] = [
    &[Format::Bold, Format::Italic, Format::Strike],
    &[Format::Code, Format::Link],
    &[Format::H1, Format::H2, Format::H3],
    &[Format::List, Format::Olist, Format::Quote],
];

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map(|n| n + 1).unwrap_or(0)
}

fn run(text: &str, at: usize, backwards: bool, c: char) -> usize {
    if backwards {
        text[..at].chars().rev().take_while(|x| *x == c).count()
    } else {
        text[at..].chars().take_while(|x| *x == c).count()
    }
}

pub fn active(text: &str, selection: Range<usize>, format: Format) -> bool {
    if let Some(marker) = format.wraps() {
        let c = marker.chars().next().expect("a marker has a character");
        let before = run(text, selection.start, true, c);
        let after = run(text, selection.end, false, c);
        let both = before.min(after);
        return match format {
            Format::Bold | Format::Strike => both >= 2,
            Format::Italic => both >= 1 && before % 2 == 1,
            _ => both >= 1,
        };
    }
    if let Some(prefix) = format.prefix() {
        let start = line_start(text, selection.start);
        let line = &text[start..];
        return line.starts_with(prefix)
            && !matches!(format, Format::H1 | Format::H2)
                | !line[prefix.len()..].starts_with('#');
    }
    link_at(text, selection).is_some()
}

pub const LINK_PLACEHOLDER: &str = "Paste or type a link";
pub const NEW_LINK: &str = "https://";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub bracket: usize,
    pub label: Range<usize>,
    pub url: Range<usize>,
}

pub fn link_from(text: &str, bracket: usize) -> Option<Link> {
    if text.as_bytes().get(bracket) != Some(&b'[') {
        return None;
    }
    let after = bracket + 1;
    let mid = after + text[after..].find("](")?;
    if text[after..mid].contains(['[', ']', '\n']) {
        return None;
    }
    let open = mid + 2;
    let close = open + link_end(&text[open..])?;
    Some(Link { bracket, label: after..mid, url: open..close })
}

/// The `)` that closes a link's address. Parentheses inside it nest, as CommonMark has them.
pub fn link_end(url: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in url.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            '\n' => return None,
            _ => {}
        }
    }
    None
}

pub fn link_at(text: &str, selection: Range<usize>) -> Option<Link> {
    let line = line_start(text, selection.start);
    let bracket = line + text[line..selection.start].rfind('[')?;
    link_from(text, bracket).filter(|l| l.label.start <= selection.start && selection.start < l.label.end)
}

pub fn is_placeholder(url: &str) -> bool {
    matches!(url.trim(), "" | NEW_LINK)
}

pub fn unlink(text: &str, link: &Link) -> String {
    format!("{}{}{}", &text[..link.bracket], &text[link.label.clone()], &text[link.url.end + 1..])
}

pub fn unlinked_at(link: &Link, at: usize) -> usize {
    if at <= link.bracket {
        at
    } else if at <= link.label.end {
        at - 1
    } else if at <= link.url.end + 1 {
        link.label.end - 1
    } else {
        at - (link.url.end + 1 - link.label.end) - 1
    }
}

pub fn apply(text: &str, selection: Range<usize>, format: Format) -> (String, Range<usize>) {
    let on = active(text, selection.clone(), format);

    if let Some(marker) = format.wraps() {
        let n = marker.len();
        if on {
            let mut out = String::new();
            out.push_str(&text[..selection.start - n]);
            out.push_str(&text[selection.clone()]);
            out.push_str(&text[selection.end + n..]);
            let start = selection.start - n;
            return (out, start..start + selection.len());
        }
        let mut out = String::new();
        out.push_str(&text[..selection.start]);
        out.push_str(marker);
        out.push_str(&text[selection.clone()]);
        out.push_str(marker);
        out.push_str(&text[selection.end..]);
        let start = selection.start + n;
        return (out, start..start + selection.len());
    }

    if let Some(prefix) = format.prefix() {
        let start = line_start(text, selection.start);
        let mut out = String::new();
        out.push_str(&text[..start]);
        if on {
            out.push_str(&text[start + prefix.len()..]);
            let shift = prefix.len();
            return (
                out,
                selection.start.saturating_sub(shift)..selection.end.saturating_sub(shift),
            );
        }
        let rest = &text[start..];
        let existing = GROUPS[2]
            .iter()
            .chain(GROUPS[3].iter())
            .filter_map(|f| f.prefix())
            .find(|p| rest.starts_with(p))
            .map(str::len)
            .unwrap_or(0);
        out.push_str(prefix);
        out.push_str(&text[start + existing..]);
        let shift = prefix.len() as isize - existing as isize;
        let move_by = |n: usize| (n as isize + shift).max(start as isize) as usize;
        return (out, move_by(selection.start)..move_by(selection.end));
    }

    if let Some(link) = link_at(text, selection.clone()) {
        return (unlink(text, &link), unlinked_at(&link, selection.start)..unlinked_at(&link, selection.end));
    }
    let out = format!("{}[{}]({NEW_LINK}){}", &text[..selection.start], &text[selection.clone()], &text[selection.end..]);
    (out, selection.start + 1..selection.end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_address_may_hold_balanced_parentheses() {
        let text = "see [Rust](https://en.wikipedia.org/wiki/Rust_(language)) now";
        let link = link_from(text, 4).expect("a link");
        assert_eq!(&text[link.url], "https://en.wikipedia.org/wiki/Rust_(language)");
        assert_eq!(link_end("a)b)"), Some(1));
        assert_eq!(link_end("a(b"), None);
        assert_eq!(link_end("a(\n)"), None);
    }

    #[test]
    fn a_text_format_wraps_the_selection_and_keeps_it() {
        let (text, sel) = apply("hey there", 4..9, Format::Bold);
        assert_eq!(text, "hey **there**");
        assert_eq!(&text[sel.clone()], "there");
    }

    #[test]
    fn pressing_it_again_takes_the_markers_off() {
        let text = "hey **there**";
        let sel = 6..11;
        assert_eq!(&text[sel.clone()], "there");
        assert!(active(text, sel.clone(), Format::Bold));
        let (out, sel) = apply(text, sel, Format::Bold);
        assert_eq!(out, "hey there");
        assert_eq!(&out[sel], "there");
    }

    #[test]
    fn bold_and_italic_stack() {
        let (text, sel) = apply("word", 0..4, Format::Bold);
        let (text, sel) = apply(&text, sel, Format::Italic);
        assert_eq!(text, "***word***");
        assert_eq!(&text[sel], "word");
    }

    #[test]
    fn a_block_format_goes_at_the_start_of_the_line() {
        let (text, sel) = apply("one\ntwo", 4..7, Format::Quote);
        assert_eq!(text, "one\n> two");
        assert_eq!(&text[sel], "two");
    }

    #[test]
    fn one_block_marker_at_a_time() {
        let (text, _) = apply("title", 0..5, Format::H1);
        assert_eq!(text, "# title");
        let (text, sel) = apply(&text, 2..7, Format::Quote);
        assert_eq!(text, "> title");
        assert_eq!(&text[sel], "title");
    }

    #[test]
    fn a_heading_is_not_read_as_a_shorter_one() {
        assert!(active("## two", 3..6, Format::H2));
        assert!(!active("## two", 3..6, Format::H1));
    }

    #[test]
    fn a_link_keeps_the_label_selected() {
        let (text, sel) = apply("read the docs", 9..13, Format::Link);
        assert_eq!(text, "read the [docs](https://)");
        assert_eq!(&text[sel.clone()], "docs");
        let link = link_at(&text, sel.clone()).expect("the selection is in the link");
        assert_eq!(&text[link.url.clone()], "https://");
        assert!(is_placeholder(&text[link.url]));
        let (out, sel) = apply(&text, sel, Format::Link);
        assert_eq!(out, "read the docs");
        assert_eq!(&out[sel], "docs");
    }

    #[test]
    fn a_selection_anywhere_in_the_label_is_in_the_link() {
        let text = "see [the docs](https://a.b) now";
        assert!(link_at(text, 9..13).is_some());
        assert!(link_at(text, 5..8).is_some());
        assert!(link_at(text, 0..3).is_none());
        assert!(link_at(text, 28..31).is_none());
        assert!(link_at("[a] (b)", 1..2).is_none());
        assert!(link_at("[a\nb](c)", 1..2).is_none());
    }

    #[test]
    fn unlinking_keeps_positions_on_the_label() {
        let text = "x [ab](https://q) y";
        let link = link_from(text, 2).expect("a link");
        let out = unlink(text, &link);
        assert_eq!(out, "x ab y");
        assert_eq!(unlinked_at(&link, 3), 2);
        assert_eq!(unlinked_at(&link, 5), 4);
        assert_eq!(&out[unlinked_at(&link, 18)..], "y");
        assert_eq!(unlinked_at(&link, 1), 1);
    }

    #[test]
    fn only_an_empty_or_untouched_address_is_a_placeholder() {
        assert!(is_placeholder(""));
        assert!(is_placeholder(" https:// "));
        assert!(!is_placeholder("https://gryt.chat"));
    }
}
