//! The subset of Markdown Gryt's messages actually carry, turned into one
//! string plus highlight ranges. One text element per line rather than a row of
//! styled spans, because GPUI only wraps inside a single text element: a row of
//! spans breaks lines at span boundaries and nowhere else.
//!
//! Hand-written rather than pulled in. A Markdown crate brings HTML output, a
//! CommonMark AST and a reference-link resolver, and Gryt sends none of that.

use std::ops::Range;

use gpui::{FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, UnderlineStyle};

use crate::theme as t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Body,
    /// `> quoted`, drawn with a rule down the left.
    Quote,
    /// `- item`, drawn with a bullet.
    Bullet,
    /// `#`, `##`, `###`, carrying the level.
    Heading(u8),
    /// A fenced block. Monospace, on its own background, not re-parsed.
    Code,
}

/// One rendered line: its text with the markers taken out, the highlights to
/// apply to it, and the links in it with their targets.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub text: String,
    pub highlights: Vec<(Range<usize>, HighlightStyle)>,
    pub links: Vec<(Range<usize>, String)>,
    /// The face each run needs, because the shipped TTFs are one family per
    /// weight and a `font_weight` on its own picks nothing. Sorted and
    /// non-overlapping, which is what `with_font_family_overrides` wants.
    pub faces: Vec<(Range<usize>, &'static str)>,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub kind: Kind,
    pub line: Line,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Marks {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    spoiler: bool,
    link: bool,
}

fn rgba(hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = gpui::rgb(hex).into();
    c.a = alpha;
    c
}

impl Marks {
    fn style(self) -> Option<HighlightStyle> {
        if self == Marks::default() {
            return None;
        }
        let mut s = HighlightStyle::default();
        if self.bold {
            s.font_weight = Some(FontWeight::BOLD);
        }
        if self.italic {
            s.font_style = Some(FontStyle::Italic);
        }
        if self.strike {
            s.strikethrough = Some(StrikethroughStyle {
                thickness: gpui::px(1.0),
                color: None,
            });
        }
        if self.code {
            // `--gryt-neutral-4` behind the text it inherits, which is what
            // `MarkdownRenderer`'s inline `code` draws.
            s.background_color = Some(rgba(t::NEUTRAL_4, 1.0));
        }
        if self.link {
            // `--gryt-accent-11`, underlined. The underline is at rest, not on
            // hover: that is the interface rule for links in prose.
            s.color = Some(rgba(t::ACCENT_11, 1.0));
            // Underlined at rest, which is the interface rule for prose links.
            s.underline = Some(UnderlineStyle {
                thickness: gpui::px(1.0),
                color: None,
                wavy: false,
            });
        }
        if self.spoiler {
            // Not a real spoiler: there is nothing to click yet, so it reads as
            // covered rather than hidden.
            s.background_color = Some(rgba(t::NEUTRAL_7, 1.0));
            s.color = Some(rgba(t::NEUTRAL_7, 1.0));
        }
        Some(s)
    }
}

/// Everything between `d` and the next `d`, with what follows. None without a
/// closing one, so a lone `**` stays literal rather than swallowing the line.
fn fenced<'a>(s: &'a str, d: &str) -> Option<(&'a str, &'a str)> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d)?;
    if end == 0 {
        return None;
    }
    Some((&body[..end], &body[end + d.len()..]))
}

/// Where a bare URL stops. Trailing punctuation is left out so "see https://x.com."
/// does not link the full stop.
fn url_end(s: &str) -> usize {
    let mut end = s
        .find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"')
        .unwrap_or(s.len());
    while end > 0 {
        let last = s[..end].chars().next_back().unwrap_or(' ');
        if matches!(last, '.' | ',' | ')' | ']' | '!' | '?' | ':' | ';' | '\'') {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    end
}

struct Out {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
    faces: Vec<(Range<usize>, &'static str)>,
}

impl Out {
    fn push(&mut self, s: &str, marks: Marks, href: Option<&str>) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        let range = start..self.text.len();
        if let Some(style) = marks.style() {
            self.highlights.push((range.clone(), style));
        }
        // Inline code is the mono face; everything else picks by weight and
        // slant. A plain run takes the body face, which it would inherit
        // anyway — naming it keeps the overrides contiguous.
        let face = if marks.code {
            t::FONT_MONO
        } else {
            t::face(marks.bold, marks.italic)
        };
        self.faces.push((range.clone(), face));
        if let Some(href) = href {
            self.links.push((range, href.to_string()));
        }
    }
}

fn inline(mut rest: &str, marks: Marks, out: &mut Out) {
    let mut plain = String::new();
    macro_rules! flush {
        () => {
            if !plain.is_empty() {
                out.push(&plain, marks, None);
                plain.clear();
            }
        };
    }
    while !rest.is_empty() {
        // Code takes no nesting, which is the whole point of it.
        if let Some((inner, tail)) = fenced(rest, "`") {
            flush!();
            out.push(inner, Marks { code: true, ..marks }, None);
            rest = tail;
            continue;
        }
        let pairs: [(&str, fn(Marks) -> Marks); 5] = [
            ("**", |m| Marks { bold: true, ..m }),
            ("~~", |m| Marks { strike: true, ..m }),
            ("||", |m| Marks { spoiler: true, ..m }),
            ("*", |m| Marks { italic: true, ..m }),
            ("_", |m| Marks { italic: true, ..m }),
        ];
        let mut matched = false;
        for (delim, add) in pairs {
            if let Some((inner, tail)) = fenced(rest, delim) {
                flush!();
                inline(inner, add(marks), out);
                rest = tail;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        // [label](target)
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](") {
                let label = &after[..close];
                let tail = &after[close + 2..];
                if let Some(end) = tail.find(')') {
                    flush!();
                    let href = &tail[..end];
                    out.push(label, Marks { link: true, ..marks }, Some(href));
                    rest = &tail[end + 1..];
                    continue;
                }
            }
        }
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end = url_end(rest);
            if end > 8 {
                flush!();
                let url = &rest[..end];
                out.push(url, Marks { link: true, ..marks }, Some(url));
                rest = &rest[end..];
                continue;
            }
        }
        let c = rest.chars().next().expect("not empty");
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush!();
}

/// One block per source line, so a newline is a hard break. That is what Gryt's
/// composer sends and what the web client draws.
///
/// `remarkEmoji` runs first, as it does in `MarkdownRenderer`'s plugin list,
/// so `:tada:` is a glyph before anything is marked up.
pub fn parse(text: &str) -> Vec<Block> {
    let text: &str = &crate::emoji::shortcodes(text);
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(raw) = lines.next() {
        if let Some(_lang) = raw.trim_start().strip_prefix("```") {
            let mut body = String::new();
            for l in lines.by_ref() {
                if l.trim() == "```" {
                    break;
                }
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(l);
            }
            out.push(Block {
                kind: Kind::Code,
                line: Line { text: body, ..Default::default() },
            });
            continue;
        }
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        let (kind, body) = if let Some(r) = line.strip_prefix("### ") {
            (Kind::Heading(3), r)
        } else if let Some(r) = line.strip_prefix("## ") {
            (Kind::Heading(2), r)
        } else if let Some(r) = line.strip_prefix("# ") {
            (Kind::Heading(1), r)
        } else if let Some(r) = line.strip_prefix("> ") {
            (Kind::Quote, r)
        } else if let Some(r) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            (Kind::Bullet, r)
        } else {
            (Kind::Body, line)
        };
        let mut o = Out {
            text: String::new(),
            highlights: Vec::new(),
            links: Vec::new(),
            faces: Vec::new(),
        };
        inline(body, Marks::default(), &mut o);
        out.push(Block {
            kind,
            line: Line {
                text: o.text,
                highlights: o.highlights,
                links: o.links,
                faces: o.faces,
            },
        });
    }
    out
}

/// Whether anything in the text would render differently from plain text. A
/// message with no markers skips the parse and goes straight to a string.
///
/// The line prefixes are checked per line rather than by looking for their
/// characters anywhere: `-` and `#` are ordinary in prose, and treating every
/// message with a hyphen in it as Markdown would parse most of them.
pub fn is_plain(text: &str) -> bool {
    // A shortcode is not plain either: it has to go through the parser to
    // come out as a glyph.
    if text.contains(':') && crate::emoji::shortcodes(text) != text {
        return false;
    }
    if text.contains(['*', '_', '~', '`', '|', '['])
        || text.contains("http://")
        || text.contains("https://")
    {
        return false;
    }
    !text.lines().any(|line| {
        let line = line.trim_end();
        line.starts_with("- ")
            || line.starts_with("> ")
            || line.starts_with("# ")
            || line.starts_with("## ")
            || line.starts_with("### ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(src: &str) -> Line {
        let blocks = parse(src);
        assert_eq!(blocks.len(), 1, "{src:?} -> {} blocks", blocks.len());
        blocks.into_iter().next().unwrap().line
    }

    #[test]
    fn every_run_names_a_face() {
        // A weight on its own picks nothing, so every run has to say which
        // file it wants. The ranges have to be sorted and not overlap.
        let l = one("plain **bold** `code`");
        assert!(!l.faces.is_empty());
        let mut last = 0;
        for (range, _) in &l.faces {
            assert!(range.start >= last, "{:?} out of order", l.faces);
            last = range.end;
        }
        assert_eq!(l.faces.last().map(|(_, f)| *f), Some(t::FONT_MONO));
    }

    #[test]
    fn markers_come_out_of_the_text() {
        let l = one("**bold** and *thin*");
        assert_eq!(l.text, "bold and thin");
        assert_eq!(l.highlights.len(), 2);
        assert_eq!(l.highlights[0].0, 0..4);
        assert_eq!(l.highlights[1].0, 9..13);
    }

    #[test]
    fn an_unclosed_marker_stays_literal() {
        assert_eq!(one("2 ** 3").text, "2 ** 3");
        assert_eq!(one("a_b").text, "a_b");
    }

    #[test]
    fn code_does_not_nest() {
        let l = one("`**raw**`");
        assert_eq!(l.text, "**raw**");
        assert_eq!(l.highlights.len(), 1);
    }

    #[test]
    fn links_carry_their_target() {
        let l = one("see [docs](https://docs.gryt.chat) now");
        assert_eq!(l.text, "see docs now");
        assert_eq!(l.links, vec![(4..8, "https://docs.gryt.chat".to_string())]);
    }

    #[test]
    fn a_bare_url_links_without_its_full_stop() {
        let l = one("at https://gryt.chat.");
        assert_eq!(l.text, "at https://gryt.chat.");
        assert_eq!(l.links.len(), 1);
        assert_eq!(&l.text[l.links[0].0.clone()], "https://gryt.chat");
    }

    #[test]
    fn a_fence_is_one_block_and_is_not_parsed() {
        let blocks = parse("before\n```rs\nlet x = **1**;\n```\nafter");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1].kind, Kind::Code);
        assert_eq!(blocks[1].line.text, "let x = **1**;");
    }

    #[test]
    fn prefixes_pick_the_kind() {
        assert_eq!(parse("> hi")[0].kind, Kind::Quote);
        assert_eq!(parse("- hi")[0].kind, Kind::Bullet);
        assert_eq!(parse("## hi")[0].kind, Kind::Heading(2));
        assert_eq!(parse("plain")[0].kind, Kind::Body);
    }

    #[test]
    fn nesting_keeps_both_marks() {
        let l = one("**bold _and thin_**");
        assert_eq!(l.text, "bold and thin");
        // The outer run, then the inner one on top of it.
        assert_eq!(l.highlights.len(), 2);
    }

    #[test]
    fn a_shortcode_goes_through_the_parser() {
        assert!(!is_plain("nice :tada:"));
        assert_eq!(one("nice :tada:").text, "nice \u{1f389}");
    }

    #[test]
    fn plain_text_is_recognised() {
        assert!(is_plain("hello there"));
        assert!(!is_plain("hello **there**"));
        assert!(!is_plain("https://gryt.chat"));
    }

    #[test]
    fn a_line_prefix_is_not_plain_but_a_hyphen_in_prose_is() {
        assert!(!is_plain("- one bullet"));
        assert!(!is_plain("> quoted"));
        assert!(!is_plain("## heading"));
        assert!(!is_plain("first line
- then a bullet"));
        // The common case: a hyphen or a hash in the middle of a sentence.
        assert!(is_plain("the well-known case, issue #4, a - b"));
    }
}
