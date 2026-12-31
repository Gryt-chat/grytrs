use std::ops::Range;

use gpui::{FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, UnderlineStyle};

use crate::theme as t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Body,
    Quote,
    Bullet,
    Heading(u8),
    Code,
    Rule,
    Image,
    Table,
}

#[derive(Debug, Clone, Default)]
pub struct Line {
    pub text: String,
    pub highlights: Vec<(Range<usize>, HighlightStyle)>,
    pub links: Vec<(Range<usize>, String)>,
    pub faces: Vec<(Range<usize>, &'static str)>,
    pub weights: Vec<(Range<usize>, bool, bool)>,
    pub pills: Vec<(Range<usize>, gpui::Hsla)>,
    pub emoji: Vec<(Range<usize>, String)>,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub kind: Kind,
    pub line: Line,
    pub cells: Vec<Vec<Line>>,
    pub after_blank: bool,
}

// The space above a block in ems, so the composer can lay its lines out the way a sent message reads.
pub fn gap(prev: Kind, next: Kind, after_blank: bool) -> f32 {
    let margins = |k: Kind| match k {
        Kind::Heading(1) => (1.25, 0.25),
        Kind::Heading(2) => (1.0, 0.25),
        Kind::Heading(_) => (0.75, 0.25),
        Kind::Rule => (1.0, 1.0),
        _ => (0.5, 0.5),
    };
    match (prev, next) {
        (Kind::Body, Kind::Body) if after_blank => 1.5,
        (Kind::Body, Kind::Body) | (Kind::Quote, Kind::Quote) if !after_blank => 0.0,
        (Kind::Bullet, Kind::Bullet) => 0.25,
        (p, n) => f32::max(margins(p).1, margins(n).0),
    }
}

pub fn gaps(blocks: &[Block]) -> Vec<f32> {
    let mut out = Vec::with_capacity(blocks.len());
    for (i, b) in blocks.iter().enumerate() {
        out.push(i.checked_sub(1).map_or(0.0, |p| gap(blocks[p].kind, b.kind, b.after_blank)));
    }
    out
}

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
    role: Option<u32>,
    name_tag: bool,
    blurred: bool,
    revealed: bool,
}

pub struct Ctx<'a> {
    pub me: &'a str,
    pub host: &'a str,
    pub channels: &'a [(String, String)],
    pub suppress_everyone: bool,
    pub revealed: &'a [usize],
    pub server_base: &'a str,
    pub members: &'a [crate::Row],
    pub roles: &'a [(String, String, Option<u32>)],
    pub held: &'a [String],
    pub dm: bool,
    pub external: Option<&'a dyn Fn(&str) -> Option<String>>,
}

impl Default for Ctx<'_> {
    fn default() -> Self {
        Ctx { me: "", host: "", channels: &[], suppress_everyone: false, revealed: &[], server_base: "", members: &[], roles: &[], held: &[], dm: false, external: None }
    }
}

pub const BLUR_START: char = '\u{e000}';
pub const BLUR_END: char = '\u{e001}';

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
    Hsla::from(crate::theme::rgb(hex)).opacity(alpha)
}

impl Marks {
    fn tint(self) -> Option<gpui::Hsla> {
        if self.blurred || self.spoiler {
            return None;
        }
        match self.mention {
            Pill::No => None,
            Pill::Hit => Some(rgba(t::ACCENT, 0.26)),
            Pill::Plain => Some(rgba(t::ACCENT, 0.14)),
            Pill::Private => Some(rgba(t::NEUTRAL_12, 0.07)),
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
            s.background_color = Some(rgba(t::NEUTRAL_4, 1.0));
        }
        if self.link {
            s.color = Some(rgba(t::ACCENT_11, 1.0));
            s.underline = Some(UnderlineStyle {
                thickness: gpui::px(1.0),
                color: None,
                wavy: false,
            });
        }
        match self.mention {
            Pill::No => {}
            Pill::Hit | Pill::Plain if self.name_tag => {
                s.color = Some(rgba(t::NEUTRAL_10, 1.0));
                s.font_weight = Some(FontWeight::MEDIUM);
                s.font_size = Some(gpui::px(crate::display::chat_font() * 0.85));
            }
            Pill::Hit | Pill::Plain => {
                s.color = Some(rgba(t::ACCENT_11, 1.0));
                s.font_weight = Some(FontWeight::SEMIBOLD);
            }
            Pill::Private => {
                s.color = Some(rgba(t::NEUTRAL_9, 1.0));
                s.font_weight = Some(FontWeight::SEMIBOLD);
            }
        }
        if let Some(c) = self.role {
            s.color = Some(rgba(c, 1.0));
        }
        if self.blurred {
            s.background_color = Some(rgba(t::NEUTRAL_5, 1.0));
            s.color = Some(rgba(t::NEUTRAL_5, 1.0));
        }
        if self.revealed {
            s.color = Some(rgba(t::DANGER_11, 1.0));
            s.underline = Some(UnderlineStyle {
                thickness: gpui::px(1.0),
                color: Some(rgba(t::DANGER_8, 1.0)),
                wavy: false,
            });
        }
        if self.spoiler {
            s.background_color = Some(rgba(t::NEUTRAL_7, 1.0));
            s.color = Some(rgba(t::NEUTRAL_7, 1.0));
        }
        Some(s)
    }
}

fn fenced<'a>(s: &'a str, d: &str) -> Option<(&'a str, &'a str)> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d)?;
    if end == 0 {
        return None;
    }
    Some((&body[..end], &body[end + d.len()..]))
}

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

fn is_shortcode(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
}

const PILL_SIDE: &str = "\u{2009}\u{2009}";

struct Out {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
    faces: Vec<(Range<usize>, &'static str)>,
    weights: Vec<(Range<usize>, bool, bool)>,
    pills: Vec<(Range<usize>, gpui::Hsla)>,
    emoji: Vec<(Range<usize>, String)>,
    images: Vec<String>,
}

impl Out {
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
                Some((last, t)) if last.end == range.start && *t == tint => last.end = range.end,
                _ => self.pills.push((range.clone(), tint)),
            }
        }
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

static ELSEWHERE: std::sync::Mutex<Option<std::collections::HashMap<String, Vec<(String, String)>>>> = std::sync::Mutex::new(None);

pub fn remember_channels(host: &str, channels: Vec<(String, String)>) {
    ELSEWHERE.lock().expect("channel names").get_or_insert_with(Default::default).insert(host.to_string(), channels);
}

fn channel_elsewhere(host: &str, id: &str) -> Option<String> {
    let held = ELSEWHERE.lock().expect("channel names");
    held.as_ref()?.get(host)?.iter().find(|(c, _)| c == id).map(|(_, n)| n.clone())
}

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
                None if label.trim().is_empty() => (pill, gryt_core::mentions::mention_to_plain(label).into(), None),
                None => (pill, label.into(), None),
            };
        }
        Target::Everyone | Target::Here => (
            if ctx.suppress_everyone || ctx.dm { Pill::Plain } else { Pill::Hit },
            label.into(),
        ),
        Target::Role(id) => {
            let pill = if !ctx.suppress_everyone && ctx.held.contains(id) { Pill::Hit } else { Pill::Plain };
            match ctx.roles.iter().find(|(r, _, _)| r == id) {
                Some((_, name, _)) => (pill, format!("@{name}").into()),
                None => (pill, label.into()),
            }
        }
        Target::Channel { id, host } => {
            let name = match host.as_deref().filter(|h| *h != ctx.host) {
                None => ctx.channels.iter().find(|(c, _)| c == id).map(|(_, n)| n.clone()),
                Some(h) => channel_elsewhere(h, id),
            };
            match name {
                Some(name) => (Pill::Plain, format!("#{name}").into()),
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
        if let Some(c) = rest.strip_prefix('\\').and_then(|r| r.chars().next()).filter(char::is_ascii_punctuation) {
            plain.push(c);
            rest = &rest[1 + c.len_utf8()..];
            continue;
        }
        if let Some(after) = rest.strip_prefix(BLUR_START) {
            if let Some(end) = after.find(BLUR_END) {
                flush!();
                let n = *blurs;
                *blurs += 1;
                let revealed = ctx.revealed.contains(&n);
                let word = Marks { blurred: !revealed, revealed, ..marks };
                out.push(&after[..end], word, Some(&format!("blur:{n}")));
                rest = &after[end + BLUR_END.len_utf8()..];
                continue;
            }
        }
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
        if let Some(after) = rest.strip_prefix("![") {
            if let Some((alt, tail)) = after.split_once("](") {
                if let Some(end) = tail.find(')') {
                    flush!();
                    let src = tail[..end].trim();
                    use gryt_core::md_image::{is_emoji_alt, is_local};
                    let local = !src.is_empty() && is_local(src, ctx.server_base);
                    if is_emoji_alt(alt) {
                        let proxied = ctx.external.filter(|_| !local && gryt_core::md_image::is_gryt_emoji_url(src)).and_then(|f| f(src));
                        if local {
                            out.emoji(src.to_string(), marks);
                        } else if let Some(url) = proxied {
                            out.emoji(url, marks);
                        } else if gryt_core::md_image::is_gryt_emoji_url(src) {
                            out.emoji(format!("{}\u{274c}", crate::emoji_pack::PREFIX), marks);
                        } else {
                            out.push(alt, marks, None);
                        }
                    } else if src.is_empty() {
                    } else if !local {
                        let shown = if alt.is_empty() { src } else { alt };
                        if gryt_core::links::safe_href(src) {
                            out.push(shown, Marks { link: true, ..marks }, Some(src));
                        } else {
                            out.push(shown, marks, None);
                        }
                    } else {
                        out.images.push(src.to_string());
                    }
                    rest = &tail[end + 1..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](") {
                let label = &after[..close];
                let tail = &after[close + 2..];
                let unclosed = gryt_core::mentions::unclosed(tail);
                if let Some(end) = unclosed.or_else(|| gryt_core::format_bar::link_end(tail)) {
                    flush!();
                    let href = &tail[..end];
                    match gryt_core::mentions::target(href) {
                        Some(target) => {
                            let (pill, word, tag) = pill_for(&target, label, ctx);
                            let click = match &target {
                                gryt_core::mentions::Target::Channel { .. } => matches!(pill, Pill::Plain),
                                gryt_core::mentions::Target::User(id) => ctx.members.iter().any(|m| &m.id == id),
                                _ => false,
                            };
                            out.push(PILL_SIDE, marks, None);
                            let role = match &target {
                                gryt_core::mentions::Target::Role(id) => ctx.roles.iter().find(|(r, _, _)| r == id).and_then(|r| r.2),
                                _ => None,
                            };
                            out.push(
                                &word,
                                Marks { mention: pill, role, ..marks },
                                click.then_some(href),
                            );
                            if let Some(tag) = tag {
                                out.push(" ", Marks { mention: pill, ..marks }, None);
                                out.push(&tag, Marks { mention: pill, name_tag: true, ..marks }, None);
                            }
                            out.push(PILL_SIDE, marks, None);
                        }
                        None if gryt_core::links::safe_href(href) => out.push(label, Marks { link: true, ..marks }, Some(href)),
                        None => out.push(label, marks, None),
                    }
                    rest = &tail[end + usize::from(unclosed.is_none())..];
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
        if let Some((n, url)) = crate::emoji_pack::at_start(rest) {
            flush!();
            out.emoji(url, marks);
            rest = &rest[n..];
            continue;
        }
        let c = rest.chars().next().expect("not empty");
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush!();
}

#[cfg(test)]
pub fn parse(text: &str) -> Vec<Block> {
    parse_with(text, &Ctx::default())
}

pub fn parse_with(text: &str, ctx: &Ctx) -> Vec<Block> {
    let text: &str = &crate::emoji::shortcodes(text);
    let mut out = Vec::new();
    let mut blurs = 0usize;
    let styled = |body: &str, blurs: &mut usize| {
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

pub fn is_plain(text: &str) -> bool {
    if text.contains(':') && (crate::emoji::shortcodes(text) != text || text.split(':').skip(1).any(is_shortcode)) {
        return false;
    }
    if text.contains([BLUR_START, BLUR_END]) {
        return false;
    }
    if text.char_indices().any(|(i, _)| crate::emoji_pack::at_start(&text[i..]).is_some()) {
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
        // Every run names its file, and the ranges must be sorted and not overlap.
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
    fn a_backslash_escapes_punctuation() {
        assert_eq!(one(r"and \*\*bold\*\* \_x\_ C:\dir").text, r"and **bold** _x_ C:\dir");
        assert!(one(r"\*\*bold\*\*").highlights.is_empty());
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
    fn a_mention_with_no_name_or_end_is_still_a_pill() {
        let shown = |src: &str| one(src).text.replace(PILL_SIDE, "");
        let id = "user_00000000-0000-4000-8000-00000000000a";
        assert_eq!(shown(&format!("[](mention:{id}) hi")), "@someone hi");
        assert_eq!(shown(&format!("[](mention:{id}")), "@someone");
        assert_eq!(shown(&format!("[@Kari](mention:{id} hi")), "@Kari hi");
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
        assert_eq!(l.highlights.len(), 2);
    }

    #[test]
    fn a_shortcode_goes_through_the_parser() {
        assert!(!is_plain("nice :tada:"));
        let line = one("nice :tada:");
        assert!(line.text.starts_with("nice "));
        assert_eq!(line.emoji.iter().map(|(_, url)| url.as_str()).collect::<Vec<_>>(), ["gryt-emoji:\u{1f389}"]);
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
        assert!(is_plain("the well-known case, issue #4, a - b"));
    }

    #[test]
    fn a_mention_of_me_is_drawn_apart_from_one_of_somebody_else() {
        let ctx = Ctx { me: "abc", ..Ctx::default() };
        let mine = parse_with("[@me](mention:abc)", &ctx)[0].line.clone();
        let theirs = parse_with("[@you](mention:xyz)", &ctx)[0].line.clone();
        assert_eq!(mine.text, format!("{PILL_SIDE}@me{PILL_SIDE}"));
        assert_eq!(theirs.text, format!("{PILL_SIDE}@you{PILL_SIDE}"));
        assert_ne!(mine.pills[0].1, theirs.pills[0].1, "accent-a5 when it named you, accent-a3 when it did not");
        assert_eq!(mine.pills[0].0, PILL_SIDE.len()..PILL_SIDE.len() + 3);
        assert_eq!(mine.highlights[0].1.background_color, None, "the tint is painted round, behind the text");
        assert!(mine.links.is_empty(), "a user pill goes nowhere");
    }

    #[test]
    fn a_role_mention_takes_the_roles_name_and_colour() {
        let roles = vec![("mods".to_string(), "Mods".to_string(), Some(0x336699))];
        let ctx = Ctx { roles: &roles, ..Ctx::default() };
        let l = parse_with("[@old](role:mods)", &ctx)[0].line.clone();
        assert_eq!(l.text.trim_matches('\u{2009}'), "@Mods");
        assert!(l.highlights.iter().any(|(_, h)| h.color == Some(rgba(0x336699, 1.0))));
    }

    #[test]
    fn a_role_mention_of_a_role_i_hold_is_tinted_like_one_of_me() {
        let held = vec!["mods".to_string()];
        let ctx = Ctx { held: &held, ..Ctx::default() };
        let mine = parse_with("[@a](role:mods)", &ctx)[0].line.clone();
        let other = parse_with("[@a](role:devs)", &ctx)[0].line.clone();
        assert_ne!(mine.pills[0].1, other.pills[0].1);
    }

    #[test]
    fn everyone_does_not_hit_in_a_dm() {
        let here = parse_with("[@everyone](mention:everyone)", &Ctx::default())[0].line.clone();
        let dm = parse_with("[@everyone](mention:everyone)", &Ctx { dm: true, ..Ctx::default() })[0].line.clone();
        assert_ne!(here.pills[0].1, dm.pills[0].1);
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
    fn a_channel_on_another_server_this_client_is_in_is_a_link() {
        let channels = vec![("general".to_string(), "general".to_string())];
        let ctx = Ctx { host: "here.example", channels: &channels, ..Ctx::default() };
        let local = parse_with("[#x](channel:here.example/general)", &ctx)[0].line.clone();
        assert_eq!(local.text.trim_matches('\u{2009}'), "#general");
        remember_channels("there.example", vec![("general".into(), "lobby".into())]);
        let there = parse_with("[#x](channel:there.example/general)", &ctx)[0].line.clone();
        assert_eq!(there.text.trim_matches('\u{2009}'), "#lobby");
        assert_eq!(there.links.len(), 1);
        let unknown = parse_with("[#x](channel:there.example/secret)", &ctx)[0].line.clone();
        assert!(unknown.links.is_empty());
    }

    #[test]
    fn a_link_that_is_not_a_mention_is_still_a_link() {
        let l = parse("[docs](https://docs.gryt.chat)")[0].line.clone();
        assert_eq!(l.links.len(), 1);
        assert_eq!(l.links[0].1, "https://docs.gryt.chat");
        let l = parse("[Rust](https://en.wikipedia.org/wiki/Rust_(language)) here")[0].line.clone();
        assert_eq!(l.links[0].1, "https://en.wikipedia.org/wiki/Rust_(language)");
        assert!(l.text.ends_with("Rust here"), "{:?}", l.text);
    }

    #[test]
    fn a_written_link_to_another_scheme_is_plain_text() {
        for md in ["[x](blur:0)", "[x](file:///etc/passwd)", "[x](smb://host/s)", "![x](gryt://join/a)", "[x](channel-ish:1)"] {
            let l = parse(md)[0].line.clone();
            assert!(l.links.is_empty(), "{md}");
            assert_eq!(l.text, "x", "{md}");
        }
        assert_eq!(parse("[mail](mailto:a@b.c)")[0].line.links[0].1, "mailto:a@b.c");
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
        let b = parse_with("![:zork:](https://other.example/a.png)", &ctx);
        assert!(b[0].line.emoji.is_empty());
        assert_eq!(b[0].line.text, ":zork:");
        assert!(!is_plain("a :zork: b"));
    }

    #[test]
    fn another_servers_emoji_draws_through_the_proxy_when_this_server_allows_it() {
        let proxy = |src: &str| Some(format!("https://chat.example/api/emojis/external?src={src}"));
        let ctx = Ctx { server_base: "https://chat.example", external: Some(&proxy), ..Ctx::default() };
        let src = "https://other.example/api/emojis/img/kek";
        let b = parse_with(&format!("![:kek:]({src})"), &ctx);
        assert_eq!(b[0].line.emoji, vec![(0..10, format!("https://chat.example/api/emojis/external?src={src}"))]);
        let b = parse_with("![:kek:](https://other.example/a.png)", &ctx);
        assert_eq!(b[0].line.text, ":kek:");
    }

    #[test]
    fn another_servers_emoji_is_a_red_cross_when_this_server_does_not_proxy_it() {
        let ctx = Ctx { server_base: "https://chat.example", ..Ctx::default() };
        let b = parse_with("hi ![:kek:](https://other.example/api/emojis/img/kek)", &ctx);
        assert_eq!(b[0].line.emoji.iter().map(|(_, url)| url.as_str()).collect::<Vec<_>>(), ["gryt-emoji:\u{274c}"]);
        assert!(!b[0].line.text.contains(":kek:"));
    }
}
