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

    pub fn icon(self) -> &'static str {
        use crate::icons;
        match self {
            Format::Bold => icons::TEXT_B_BOLD,
            Format::Italic => icons::TEXT_ITALIC_BOLD,
            Format::Strike => icons::TEXT_STRIKETHROUGH_BOLD,
            Format::Code => icons::CODE_REGULAR,
            Format::Link => icons::LINK_SIMPLE_BOLD,
            Format::H1 => icons::TEXT_HONE_BOLD,
            Format::H2 => icons::TEXT_HTWO_BOLD,
            Format::H3 => icons::TEXT_HTHREE_BOLD,
            Format::List => icons::LIST_BULLETS_BOLD,
            Format::Olist => icons::LIST_NUMBERS_BOLD,
            Format::Quote => icons::QUOTES_BOLD,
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
    text[..selection.start].ends_with('[') && text[selection.end..].starts_with("](")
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

    if on {
        let open = selection.start - 1;
        let close = text[selection.end..].find(')').map(|n| selection.end + n + 1);
        if let Some(close) = close {
            let mut out = String::new();
            out.push_str(&text[..open]);
            out.push_str(&text[selection.clone()]);
            out.push_str(&text[close..]);
            return (out, open..open + selection.len());
        }
    }
    let mut out = String::new();
    out.push_str(&text[..selection.start]);
    out.push('[');
    out.push_str(&text[selection.clone()]);
    out.push_str("](https://)");
    out.push_str(&text[selection.end..]);
    let at = selection.start + 1 + selection.len() + 2;
    (out, at..at + "https://".len())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_link_keeps_the_label_and_offers_the_address() {
        let (text, sel) = apply("read the docs", 9..13, Format::Link);
        assert_eq!(text, "read the [docs](https://)");
        assert_eq!(&text[sel], "https://", "the caret lands on the placeholder");
        assert!(active(&text, 10..14, Format::Link));
        let (out, sel) = apply(&text, 10..14, Format::Link);
        assert_eq!(out, "read the docs");
        assert_eq!(&out[sel], "docs");
    }
}
