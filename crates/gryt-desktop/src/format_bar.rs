//! `ComposerFormatBar.tsx` and `composerButtons.ts`: the bar that shows while
//! text is selected in the composer.
//!
//! The real one drives Lexical — it toggles formats on a node tree and
//! `composerLexical` turns that tree into the Markdown the server receives.
//! This composer holds the Markdown itself, so the bar puts the markers in
//! directly. Same input, same wire format, no node tree in between.
//!
//! `.chat-editor-format-bar` is `--gryt-neutral-4` behind a
//! `--gryt-neutral-7` border at the pill radius, 4px of padding, gap 2, with
//! a drop shadow. A button is 30px square at the same radius, its glyph
//! `--gryt-neutral-11`, and `--gryt-accent-a4` under `--gryt-accent-11` when
//! the selection already carries that format. Groups sit 4px apart behind a
//! `--gryt-neutral-6` rule.

use std::ops::Range;

/// `ComposerFormat`, in `FORMAT_GROUPS` order.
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
    /// The markers a text format wraps a selection in. None for the block
    /// formats, which prefix a line instead.
    fn wraps(self) -> Option<&'static str> {
        match self {
            Format::Bold => Some("**"),
            Format::Italic => Some("*"),
            Format::Strike => Some("~~"),
            Format::Code => Some("`"),
            _ => None,
        }
    }

    /// The marker a block format puts at the start of the line.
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

/// `FORMAT_GROUPS`: text styles, then code and links, then headings, then
/// blocks, with a rule between so they read apart.
pub const GROUPS: [&[Format]; 4] = [
    &[Format::Bold, Format::Italic, Format::Strike],
    &[Format::Code, Format::Link],
    &[Format::H1, Format::H2, Format::H3],
    &[Format::List, Format::Olist, Format::Quote],
];

/// Where the line holding `at` begins.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map(|n| n + 1).unwrap_or(0)
}

/// How many of `c` sit immediately before `at`, and immediately after `at`.
fn run(text: &str, at: usize, backwards: bool, c: char) -> usize {
    if backwards {
        text[..at].chars().rev().take_while(|x| *x == c).count()
    } else {
        text[at..].chars().take_while(|x| *x == c).count()
    }
}

/// Whether the selection already carries this format, which is what decides
/// between adding the markers and taking them off.
///
/// Counted as a run rather than matched as a string, because `*` is both
/// markers: `***word***` is bold **and** italic, `**word**` is bold only, and
/// a plain string match reads the second star of a bold pair as an italic
/// one. Lexical has no such problem, since a format there is an attribute on
/// a node rather than two characters.
pub fn active(text: &str, selection: Range<usize>, format: Format) -> bool {
    if let Some(marker) = format.wraps() {
        let c = marker.chars().next().expect("a marker has a character");
        let before = run(text, selection.start, true, c);
        let after = run(text, selection.end, false, c);
        let both = before.min(after);
        return match format {
            // Two of them either side.
            Format::Bold | Format::Strike => both >= 2,
            // One, and an odd run so it is not the inner pair of a bold.
            Format::Italic => both >= 1 && before % 2 == 1,
            _ => both >= 1,
        };
    }
    if let Some(prefix) = format.prefix() {
        let start = line_start(text, selection.start);
        // A heading's own prefix, not a longer one: `## ` starts with `# `.
        let line = &text[start..];
        return line.starts_with(prefix)
            && !matches!(format, Format::H1 | Format::H2)
                | !line[prefix.len()..].starts_with('#');
    }
    // A link is on when the selection is already a link's label.
    text[..selection.start].ends_with('[') && text[selection.end..].starts_with("](")
}

/// The text and the new selection after pressing `format`. Toggling: a
/// selection that already carries it loses it.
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
        // One block marker at a time: a line is a heading or a quote, not both.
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

    // `TOGGLE_LINK_COMMAND` with "https://": the label keeps the selection and
    // the address is there to type over. The real one opens a field for it;
    // this puts the caret in the parentheses instead.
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
    // Inside the parentheses, over the placeholder.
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
        // A line is a heading or a quote, not both.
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
        // And off again.
        assert!(active(&text, 10..14, Format::Link));
        let (out, sel) = apply(&text, 10..14, Format::Link);
        assert_eq!(out, "read the docs");
        assert_eq!(&out[sel], "docs");
    }
}
