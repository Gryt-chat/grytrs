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
    /// `<hr />`.
    Rule,
    /// `![alt](src)` on the message's own server. `line.text` is the address.
    Image,
    /// A GFM table, in `Block::cells`, header row first.
    Table,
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
    /// The bold and italic runs, for a theme's own face, which has one family for every weight.
    pub weights: Vec<(Range<usize>, bool, bool)>,
    /// Each mention pill's tint. A highlight's background can't be rounded,
    /// so `chat::Pills` paints these behind the text instead.
    pub pills: Vec<(Range<usize>, gpui::Hsla)>,
    /// A custom emoji's picture address, over a blank run of the same range. A text run takes no
    /// inline picture, so `chat::Pills` paints these over the gap.
    pub emoji: Vec<(Range<usize>, String)>,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub kind: Kind,
    pub line: Line,
    /// A table's rows, each the header's width. Empty for anything else.
    pub cells: Vec<Vec<Line>>,
    /// Whether a blank line came before it, which makes a body line a new paragraph.
    pub after_blank: bool,
}

/// The space above each block, in units of the chat font. Gryt's blocks carry CSS margins
/// that collapse into the larger of the two; GPUI collapses nothing, so it's worked out here.
pub fn gaps(blocks: &[Block]) -> Vec<f32> {
    let margins = |k: Kind| match k {
        Kind::Heading(1) => (1.25, 0.25),
        Kind::Heading(2) => (1.0, 0.25),
        Kind::Heading(_) => (0.75, 0.25),
        Kind::Rule => (1.0, 1.0),
        _ => (0.5, 0.5),
    };
    let mut out = Vec::with_capacity(blocks.len());
    for (i, b) in blocks.iter().enumerate() {
        let Some(prev) = i.checked_sub(1).map(|p| &blocks[p]) else {
            out.push(0.0);
            continue;
        };
        let gap = match (prev.kind, b.kind) {
            (Kind::Body, Kind::Body) if b.after_blank => 1.5,
            (Kind::Body, Kind::Body) | (Kind::Quote, Kind::Quote) if !b.after_blank => 0.0,
            (Kind::Bullet, Kind::Bullet) => 0.25,
            (p, n) => f32::max(margins(p).1, margins(n).0),
        };
        out.push(gap);
    }
    out
}

/// `MentionView`'s three pills: one that named this reader, one that named
/// somebody else, and a channel they cannot see.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Pill {
    #[default]
    No,
    Hit,
    Plain,
    Private,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Marks {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    spoiler: bool,
    link: bool,
    mention: Pill,
    /// `NameTag` inside a pill: mono, medium, neutral-10. Gryt also draws it at 0.85em, which a
    /// run can't.
    name_tag: bool,
    /// A word the server flagged. Covered until it is clicked.
    blurred: bool,
    revealed: bool,
}

/// What a mention needs to know about who is reading. `MentionViewer` in
/// `mentionViewerContext.ts`, minus the role registry: the server writes the
/// role's name into the link's label, so a port with no role list still draws
/// the right word.
pub struct Ctx<'a> {
    /// Our own id on this server. A user mention of it is a hit.
    pub me: &'a str,
    /// The channels this reader can see, as `(id, name)`. One that is not
    /// here draws as `#private-channel`, so its name never reaches them.
    pub channels: &'a [(String, String)],
    /// The per-server "Suppress @everyone and @here" setting.
    pub suppress_everyone: bool,
    /// Which blurred words have been clicked open, by their order in the
    /// message.
    pub revealed: &'a [usize],
    /// `getServerHttpBase` for the server the message came from, which images are checked against.
    pub server_base: &'a str,
    /// Who's here, for a user pill's current name and its `#1`, `#2` tag.
    pub members: &'a [crate::Row],
}

impl Default for Ctx<'_> {
    fn default() -> Self {
        Ctx { me: "", channels: &[], suppress_everyone: false, revealed: &[], server_base: "", members: &[] }
    }
}

/// `MarkdownRenderer`'s private-use markers. The server hands back byte ranges
/// and the renderer puts them into the text before parsing, so a flagged word
/// survives emphasis and links around it.
pub const BLUR_START: char = '\u{e000}';
pub const BLUR_END: char = '\u{e001}';

/// `insertProfanityMarkers`: the ranges are inclusive at both ends, and one
/// that starts inside an earlier one is dropped rather than nested.
pub fn with_profanity(text: &str, matches: &[(usize, usize)]) -> String {
    if matches.is_empty() {
        return text.to_string();
    }
    let mut sorted: Vec<(usize, usize)> = matches.to_vec();
    sorted.sort_by_key(|(start, _)| *start);
    let mut out = String::new();
    let mut cursor = 0;
    for (start, end) in sorted {
        let start = start.min(text.len());
        let end = (end + 1).min(text.len());
        if start < cursor || end <= start || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            continue;
        }
        out.push_str(&text[cursor..start]);
        out.push(BLUR_START);
        out.push_str(&text[start..end]);
        out.push(BLUR_END);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

fn rgba(hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = crate::theme::rgb(hex).into();
    c.a = alpha;
    c
}

impl Marks {
    /// `--gryt-accent-a5` when the pill named this reader, `--gryt-accent-a3`
    /// when it named somebody else, `--gryt-neutral-a3` for a hidden channel.
    /// A blurred or spoilered pill keeps its cover instead.
    fn tint(self) -> Option<gpui::Hsla> {
        if self.blurred || self.spoiler {
            return None;
        }
        match self.mention {
            Pill::No => None,
            Pill::Hit => Some(rgba(0x9083ff, 0.260)),
            Pill::Plain => Some(rgba(0x968aff, 0.143)),
            Pill::Private => Some(rgba(0xcdcfff, 0.069)),
        }
    }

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
        match self.mention {
            // `pillStyle`'s text, at weight 600. Its background is `tint`.
            Pill::No => {}
            Pill::Hit | Pill::Plain if self.name_tag => {
                s.color = Some(rgba(t::NEUTRAL_10, 1.0));
                s.font_weight = Some(FontWeight::MEDIUM);
                // `.gryt-name-tag` is 0.85em of the message text.
                s.font_size = Some(gpui::px(crate::display::chat_font() * 0.85));
            }
            Pill::Hit | Pill::Plain => {
                s.color = Some(rgba(t::ACCENT_11, 1.0));
                s.font_weight = Some(FontWeight::SEMIBOLD);
            }
            // `--gryt-neutral-9` on `--gryt-neutral-a3`.
            Pill::Private => {
                s.color = Some(rgba(t::NEUTRAL_9, 1.0));
                s.font_weight = Some(FontWeight::SEMIBOLD);
            }
        }
        if self.blurred {
            // `BlurredWord`: `blur(4px)` over `--gryt-neutral-5`. GPUI has no
            // filter on a text run, so the word is covered in its own
            // background colour rather than smeared. Still unreadable, still
            // the same shape, and it reveals on click the way the real one
            // does.
            s.background_color = Some(rgba(t::NEUTRAL_5, 1.0));
            s.color = Some(rgba(t::NEUTRAL_5, 1.0));
        }
        if self.revealed {
            // `--gryt-danger-11` under a dotted `--gryt-danger-8` rule. The
            // dots are not available, so the rule is solid.
            s.color = Some(rgba(t::DANGER_11, 1.0));
            s.underline = Some(UnderlineStyle {
                thickness: gpui::px(1.0),
                color: Some(rgba(t::DANGER_8, 1.0)),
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

/// `[a-zA-Z0-9_+-]+`, what `remarkEmoji` reads between two colons.
fn is_shortcode(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
}

const PILL_SIDE: &str = "\u{2009}";

struct Out {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
    faces: Vec<(Range<usize>, &'static str)>,
    weights: Vec<(Range<usize>, bool, bool)>,
    pills: Vec<(Range<usize>, gpui::Hsla)>,
    emoji: Vec<(Range<usize>, String)>,
    /// Pictures on the message's own server, drawn under the line.
    images: Vec<String>,
}

impl Out {
    /// A blank run the picture is painted over: `.inline-emoji` is 1.4em tall, and the
    /// face has no em space, so it is five no-break spaces (about 1.4em in Atkinson).
    fn emoji(&mut self, url: String, marks: Marks) {
        let start = self.text.len();
        self.push("\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}", marks, None);
        self.emoji.push((start..self.text.len(), url));
    }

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
        if let Some(tint) = marks.tint() {
            match self.pills.last_mut() {
                // A pill's name and its tag are one span in Gryt, so one rounded box here.
                Some((last, t)) if last.end == range.start && *t == tint => last.end = range.end,
                _ => self.pills.push((range.clone(), tint)),
            }
        }
        // Inline code is the mono face; everything else picks by weight and
        // slant. A plain run takes the body face, which it would inherit
        // anyway — naming it keeps the overrides contiguous.
        let face = if marks.code || marks.name_tag {
            t::font_mono()
        } else {
            t::face(marks.bold, marks.italic)
        };
        self.faces.push((range.clone(), face));
        if !(marks.code || marks.name_tag) && (marks.bold || marks.italic) {
            self.weights.push((range.clone(), marks.bold, marks.italic));
        }
        if let Some(href) = href {
            self.links.push((range, href.to_string()));
        }
    }
}

/// Which pill a mention draws as, the word it shows, and a user's name tag. A user pill
/// says their name as it is now, the way `MarkdownRenderer` reads it from `membersById`.
fn pill_for<'a>(
    target: &gryt_core::mentions::Target,
    label: &'a str,
    ctx: &Ctx,
) -> (Pill, std::borrow::Cow<'a, str>, Option<String>) {
    use gryt_core::mentions::Target;
    let (pill, word) = match target {
        Target::User(id) => {
            let pill = if !ctx.me.is_empty() && ctx.me == id { Pill::Hit } else { Pill::Plain };
            return match ctx.members.iter().find(|m| &m.id == id) {
                Some(m) => (pill, format!("@{}", m.name).into(), m.tag.clone()),
                None => (pill, label.into(), None),
            };
        }
        // Mass mentions are allowed everywhere here: `massAllowed` is false
        // only in a DM, and this client has none yet.
        Target::Everyone | Target::Here => (
            if ctx.suppress_everyone { Pill::Plain } else { Pill::Hit },
            label.into(),
        ),
        // A role mention hits whoever holds the role. There is no role list
        // on this client, so it draws as somebody else's.
        Target::Role(_) => (Pill::Plain, label.into()),
        Target::Channel { id, host } => {
            // Another server's channel is never in this list, which is right:
            // its name is not ours to show.
            let name = host
                .is_none()
                .then(|| ctx.channels.iter().find(|(c, _)| c == id))
                .flatten();
            match name {
                Some((_, name)) => (Pill::Plain, format!("#{name}").into()),
                None => (Pill::Private, gryt_core::mentions::PRIVATE_CHANNEL.into()),
            }
        }
    };
    (pill, word, None)
}

fn inline(mut rest: &str, marks: Marks, out: &mut Out, ctx: &Ctx, blurs: &mut usize) {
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
        if let Some(after) = rest.strip_prefix(BLUR_START) {
            if let Some(end) = after.find(BLUR_END) {
                flush!();
                let n = *blurs;
                *blurs += 1;
                let revealed = ctx.revealed.contains(&n);
                let word = Marks { blurred: !revealed, revealed, ..marks };
                // A click target either way: revealing is a toggle.
                out.push(&after[..end], word, Some(&format!("blur:{n}")));
                rest = &after[end + BLUR_END.len_utf8()..];
                continue;
            }
        }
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
                inline(inner, add(marks), out, ctx, blurs);
                rest = tail;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        // ![alt](src), as `MarkdownRenderer`'s `img` decides it.
        if let Some(after) = rest.strip_prefix("![") {
            if let Some((alt, tail)) = after.split_once("](") {
                if let Some(end) = tail.find(')') {
                    flush!();
                    let src = tail[..end].trim();
                    use gryt_core::md_image::{is_emoji_alt, is_local};
                    let local = !src.is_empty() && is_local(src, ctx.server_base);
                    if is_emoji_alt(alt) {
                        // One that isn't ours reads as its name, so no stranger's address is fetched.
                        if local {
                            out.emoji(src.to_string(), marks);
                        } else {
                            out.push(alt, marks, None);
                        }
                    } else if src.is_empty() {
                    } else if !local {
                        out.push(if alt.is_empty() { src } else { alt }, Marks { link: true, ..marks }, Some(src));
                    } else {
                        out.images.push(src.to_string());
                    }
                    rest = &tail[end + 1..];
                    continue;
                }
            }
        }
        // [label](target)
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](") {
                let label = &after[..close];
                let tail = &after[close + 2..];
                if let Some(end) = tail.find(')') {
                    flush!();
                    let href = &tail[..end];
                    match gryt_core::mentions::target(href) {
                        // A user or role pill has `cursor: default` and goes
                        // nowhere. A channel pill is a link, and `channel:`
                        // is what the click handler routes on.
                        Some(target) => {
                            let (pill, word, tag) = pill_for(&target, label, ctx);
                            let click = matches!(pill, Pill::Plain)
                                && matches!(target, gryt_core::mentions::Target::Channel { .. });
                            // `pillStyle`'s 2px side padding is in the flow there; a thin space
                            // (2.2px in Atkinson at 16px) on each side, outside the tint, does that here.
                            out.push(PILL_SIDE, marks, None);
                            out.push(
                                &word,
                                Marks { mention: pill, ..marks },
                                click.then_some(href),
                            );
                            if let Some(tag) = tag {
                                out.push(" ", Marks { mention: pill, ..marks }, None);
                                out.push(&tag, Marks { mention: pill, name_tag: true, ..marks }, None);
                            }
                            out.push(PILL_SIDE, marks, None);
                        }
                        None => out.push(label, Marks { link: true, ..marks }, Some(href)),
                    }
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
        if let Some((name, tail)) = rest.strip_prefix(':').and_then(|r| r.split_once(':')) {
            let url = (!ctx.server_base.is_empty() && is_shortcode(name))
                .then(|| crate::custom_emoji::cache().get(ctx.server_base).into_iter().find(|c| c.name == name))
                .flatten();
            if let Some(custom) = url {
                flush!();
                out.emoji(custom.url, marks);
                rest = tail;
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
    parse_with(text, &Ctx::default())
}

pub fn parse_with(text: &str, ctx: &Ctx) -> Vec<Block> {
    let text: &str = &crate::emoji::shortcodes(text);
    let mut out = Vec::new();
    // Counted across the whole message, so the second flagged word keeps its
    // number when the first one is revealed.
    let mut blurs = 0usize;
    let mut styled = |body: &str, blurs: &mut usize| {
        let mut o = Out { text: String::new(), highlights: Vec::new(), links: Vec::new(), faces: Vec::new(), weights: Vec::new(), pills: Vec::new(), emoji: Vec::new(), images: Vec::new() };
        inline(body, Marks::default(), &mut o, ctx, blurs);
        (Line { text: o.text, highlights: o.highlights, links: o.links, faces: o.faces, weights: o.weights, pills: o.pills, emoji: o.emoji }, o.images)
    };
    let image = |src: String| Block { kind: Kind::Image, line: Line { text: src, ..Default::default() }, cells: Vec::new(), after_blank: false };
    use gryt_core::md_blocks::{LineKind, Piece};
    let mut blank = false;
    for piece in gryt_core::md_blocks::split(text) {
        let from = out.len();
        match piece {
            Piece::Code(body) => out.push(Block { kind: Kind::Code, line: Line { text: body, ..Default::default() }, cells: Vec::new(), after_blank: false }),
            Piece::Rule => out.push(Block { kind: Kind::Rule, line: Line::default(), cells: Vec::new(), after_blank: false }),
            Piece::Blank => {
                blank = true;
                continue;
            }
            Piece::Table(rows) => out.push(Block {
                kind: Kind::Table,
                line: Line::default(),
                cells: rows.iter().map(|row| row.iter().map(|cell| styled(cell, &mut blurs).0).collect()).collect(),
                after_blank: false,
            }),
            Piece::Line(kind, body) => {
                let (line, images) = styled(&body, &mut blurs);
                // A line that was only a picture leaves nothing to draw above it.
                if !(images.len() > 0 && line.text.trim().is_empty()) {
                    out.push(Block {
                        kind: match kind {
                            LineKind::Body => Kind::Body,
                            LineKind::Quote => Kind::Quote,
                            LineKind::Bullet => Kind::Bullet,
                            LineKind::Heading(n) => Kind::Heading(n),
                        },
                        line,
                        cells: Vec::new(),
                        after_blank: false,
                    });
                }
                out.extend(images.into_iter().map(image));
            }
        }
        if let Some(b) = out.get_mut(from) {
            b.after_blank = std::mem::take(&mut blank);
        }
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
    if text.contains(':') && (crate::emoji::shortcodes(text) != text || text.split(':').skip(1).any(is_shortcode)) {
        return false;
    }
    if text.contains([BLUR_START, BLUR_END]) {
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
        // A rule, or the `===` and `---` under a line that make it a heading.
        let underline = !line.trim().is_empty() && line.trim().chars().all(|c| c == '=' || c == '-');
        underline
            || gryt_core::md_blocks::is_rule(line)
            || line.starts_with("- ")
            || line.starts_with("> ")
            || line.starts_with("# ")
            || line.starts_with("## ")
            || line.starts_with("### ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_margins_collapse_as_gryt_measures_them() {
        assert_eq!(gaps(&parse("## Table test
| a | b |
|---|---|
| 1 | 2 |

---
after the rule")), [0.0, 0.5, 1.0, 1.0]);
        assert_eq!(gaps(&parse("one
two

three")), [0.0, 0.0, 1.5]);
        assert_eq!(gaps(&parse("- a
- b
> q
> r")), [0.0, 0.25, 0.5, 0.0]);
    }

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
        assert_eq!(l.faces.last().map(|(_, f)| *f), Some(t::font_mono()));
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

    #[test]
    fn a_mention_of_me_is_drawn_apart_from_one_of_somebody_else() {
        let ctx = Ctx { me: "abc", ..Ctx::default() };
        let mine = parse_with("[@me](mention:abc)", &ctx)[0].line.clone();
        let theirs = parse_with("[@you](mention:xyz)", &ctx)[0].line.clone();
        // A thin space either side stands in for the pill's padding, outside the tint.
        assert_eq!(mine.text, "\u{2009}@me\u{2009}");
        assert_eq!(theirs.text, "\u{2009}@you\u{2009}");
        assert_ne!(mine.pills[0].1, theirs.pills[0].1, "accent-a5 when it named you, accent-a3 when it did not");
        assert_eq!(mine.pills[0].0, 3..6);
        assert_eq!(mine.highlights[0].1.background_color, None, "the tint is painted round, behind the text");
        assert!(mine.links.is_empty(), "a user pill goes nowhere");
    }

    #[test]
    fn a_channel_this_reader_cannot_see_keeps_its_name_back() {
        let channels = vec![("general".to_string(), "general".to_string())];
        let ctx = Ctx { channels: &channels, ..Ctx::default() };
        let seen = parse_with("[#x](channel:general)", &ctx)[0].line.clone();
        assert_eq!(seen.text.trim_matches('\u{2009}'), "#general");
        assert_eq!(seen.links.len(), 1, "a channel pill is a link");
        let hidden = parse_with("[#x](channel:secret)", &ctx)[0].line.clone();
        assert_eq!(hidden.text.trim_matches('\u{2009}'), "#private-channel");
        assert!(hidden.links.is_empty());
    }

    #[test]
    fn a_link_that_is_not_a_mention_is_still_a_link() {
        let l = parse("[docs](https://docs.gryt.chat)")[0].line.clone();
        assert_eq!(l.links.len(), 1);
        assert_eq!(l.links[0].1, "https://docs.gryt.chat");
    }

    #[test]
    fn flagged_ranges_become_markers_and_the_words_cover() {
        let marked = with_profanity("damn it", &[(0, 3)]);
        assert_eq!(marked, format!("{BLUR_START}damn{BLUR_END} it"));
        assert!(!is_plain(&marked));
        let line = parse(&marked)[0].line.clone();
        assert_eq!(line.text, "damn it");
        assert_eq!(line.links, vec![(0..4, "blur:0".to_string())]);
        let covered = line.highlights[0].1;
        assert_eq!(
            covered.color, covered.background_color,
            "a covered word is drawn in its own background"
        );
    }

    #[test]
    fn a_revealed_word_is_drawn_rather_than_covered() {
        let open = [0usize];
        let ctx = Ctx { revealed: &open, ..Ctx::default() };
        let line = parse_with(&with_profanity("damn it", &[(0, 3)]), &ctx)[0].line.clone();
        let shown = line.highlights[0].1;
        assert_ne!(shown.color, shown.background_color);
        assert!(shown.underline.is_some());
        assert_eq!(
            line.links,
            vec![(0..4, "blur:0".to_string())],
            "clicking again covers it"
        );
    }

    #[test]
    fn the_second_flagged_word_keeps_its_number_across_lines() {
        let marked = with_profanity("damn\nhell", &[(0, 3), (5, 8)]);
        let blocks = parse(&marked);
        assert_eq!(blocks[0].line.links[0].1, "blur:0");
        assert_eq!(blocks[1].line.links[0].1, "blur:1");
    }

    #[test]
    fn an_overlapping_range_is_dropped_rather_than_nested() {
        assert_eq!(
            with_profanity("damn", &[(0, 3), (1, 2)]),
            format!("{BLUR_START}damn{BLUR_END}")
        );
    }

    #[test]
    fn a_local_custom_emoji_is_a_gap_with_a_picture() {
        let ctx = Ctx { server_base: "https://chat.example", ..Ctx::default() };
        let url = "https://chat.example/api/emojis/img/zork";
        let b = parse_with(&format!("hi ![:zork:]({url}) there"), &ctx);
        let line = &b[0].line;
        assert_eq!(line.emoji, vec![(3..13, url.to_string())]);
        assert_eq!(line.text, "hi \u{a0}\u{a0}\u{a0}\u{a0}\u{a0} there");
        // Somebody else's address stays as the name.
        let b = parse_with("![:zork:](https://other.example/a.png)", &ctx);
        assert!(b[0].line.emoji.is_empty());
        assert_eq!(b[0].line.text, ":zork:");
        assert!(!is_plain("a :zork: b"));
    }
}
