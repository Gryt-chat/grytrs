use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Body,
    Heading(u8),
    Quote,
    Bullet,
    Fence,
    Code,
    Rule,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub spoiler: bool,
}

// One source line of a page as the live editor draws it. Every range is a byte range of the whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub range: Range<usize>,
    pub block: Block,
    pub marks: Vec<Range<usize>>,
    // Per mark, the markup it belongs to. The editor shows a mark only while the caret is in that range.
    pub owners: Vec<Range<usize>>,
    // Later spans win where they overlap.
    pub spans: Vec<(Range<usize>, Style)>,
}

impl Line {
    fn mark(&mut self, r: Range<usize>, owner: Range<usize>) {
        self.marks.push(r);
        self.owners.push(owner);
    }
}

fn fenced<'a>(s: &'a str, d: &str) -> Option<&'a str> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d).filter(|&e| e > 0)?;
    Some(&body[..end])
}

fn url_end(s: &str) -> usize {
    let mut end = s.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(s.len());
    while let Some(last) = s[..end].chars().next_back().filter(|c| matches!(c, '.' | ',' | ')' | ']' | '!' | '?' | ':' | ';' | '\'')) {
        end -= last.len_utf8();
    }
    end
}

// Follows the chat renderer's dialect, so what the editor shows is what the page shows.
fn inline(s: &str, base: usize, style: Style, line: &mut Line) {
    if style != Style::default() && !s.is_empty() {
        line.spans.push((base..base + s.len(), style));
    }
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let at = base + i;
        if let Some(c) = rest.strip_prefix('\\').and_then(|r| r.chars().next()).filter(char::is_ascii_punctuation) {
            line.mark(at..at + 1, at..at + 1 + c.len_utf8());
            i += 1 + c.len_utf8();
            continue;
        }
        if let Some(inner) = fenced(rest, "`") {
            let all = at..at + 2 + inner.len();
            line.mark(at..at + 1, all.clone());
            line.spans.push((at + 1..at + 1 + inner.len(), Style { code: true, ..style }));
            line.mark(at + 1 + inner.len()..at + 2 + inner.len(), all);
            i += 2 + inner.len();
            continue;
        }
        let pairs: [(&str, fn(Style) -> Style); 5] = [
            ("**", |s| Style { bold: true, ..s }),
            ("~~", |s| Style { strike: true, ..s }),
            ("||", |s| Style { spoiler: true, ..s }),
            ("*", |s| Style { italic: true, ..s }),
            ("_", |s| Style { italic: true, ..s }),
        ];
        if let Some((d, inner, add)) = pairs.iter().find_map(|(d, add)| fenced(rest, d).map(|inner| (*d, inner, add))) {
            let n = d.len();
            let all = at..at + 2 * n + inner.len();
            line.mark(at..at + n, all.clone());
            inline(inner, at + n, add(style), line);
            line.mark(at + n + inner.len()..at + 2 * n + inner.len(), all);
            i += 2 * n + inner.len();
            continue;
        }
        let image = rest.starts_with("![");
        if let Some((label, href, len)) = rest.strip_prefix(if image { "![" } else { "[" }).and_then(|a| {
            let (label, t) = a.split_once("](")?;
            let end = t.find(')')?;
            Some((label, &t[..end], (if image { 2 } else { 1 }) + label.len() + 2 + end + 1))
        }) {
            if !image && !label.is_empty() && crate::links::safe_href(href.trim()) {
                line.mark(at..at + 1, at..at + len);
                inline(label, at + 1, Style { link: true, ..style }, line);
                line.mark(at + 1 + label.len()..at + len, at..at + len);
            }
            i += len;
            continue;
        }
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end = url_end(rest);
            if end > 8 {
                line.spans.push((at..at + end, Style { link: true, ..style }));
                i += end;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
}

pub fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut code = false;
    let mut start = 0;
    for raw in text.split('\n') {
        let range = start..start + raw.len();
        start = range.end + 1;
        let mut line = Line { range: range.clone(), block: Block::Body, marks: Vec::new(), owners: Vec::new(), spans: Vec::new() };
        if raw.trim_start().starts_with("```") {
            line.block = Block::Fence;
            code = !code;
        } else if code {
            line.block = Block::Code;
        } else if crate::md_blocks::is_rule(raw) {
            line.block = Block::Rule;
            line.mark(range.clone(), range.clone());
        } else {
            let prefixes: [(&str, Block); 6] = [
                ("### ", Block::Heading(3)),
                ("## ", Block::Heading(2)),
                ("# ", Block::Heading(1)),
                ("> ", Block::Quote),
                ("- ", Block::Bullet),
                ("* ", Block::Bullet),
            ];
            let (block, skip) = prefixes.iter().find(|(p, _)| raw.starts_with(p)).map_or((Block::Body, 0), |(p, b)| (*b, p.len()));
            line.block = block;
            if skip > 0 {
                line.mark(range.start..range.start + skip, range.start..range.start + skip);
            }
            inline(&raw[skip..], range.start + skip, Style::default(), &mut line);
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Vec<String> {
        lines(text)
            .iter()
            .map(|l| {
                let mut s = String::new();
                for (i, c) in text[l.range.clone()].char_indices() {
                    if !l.marks.iter().any(|m| m.contains(&(l.range.start + i))) {
                        s.push(c);
                    }
                }
                s
            })
            .collect()
    }

    #[test]
    fn marks_hide_and_spans_cover_the_words() {
        assert_eq!(shown("# Hi **there**\n- a `b` [c](https://x.y)"), ["Hi there", "a b c"]);
        let l = &lines("x **b _i_** y")[0];
        assert_eq!(l.spans[0], (4..9, Style { bold: true, ..Default::default() }));
        assert_eq!(l.spans[1], (7..8, Style { bold: true, italic: true, ..Default::default() }));
    }

    #[test]
    fn each_mark_knows_the_markup_it_belongs_to() {
        let l = &lines("# a **b** [c](https://x.y)")[0];
        assert_eq!(l.marks.len(), l.owners.len());
        let owner = |at: usize| l.marks.iter().position(|m| m.contains(&at)).map(|i| l.owners[i].clone());
        assert_eq!(owner(0), Some(0..2));
        assert_eq!((owner(4), owner(8)), (Some(4..9), Some(4..9)));
        assert_eq!((owner(10), owner(12)), (Some(10..26), Some(10..26)));
    }

    #[test]
    fn blocks_and_fences() {
        let kinds: Vec<Block> = lines("## a\n> q\n```\n# not\n```\n---\nplain").iter().map(|l| l.block).collect();
        assert_eq!(kinds, [Block::Heading(2), Block::Quote, Block::Fence, Block::Code, Block::Fence, Block::Rule, Block::Body]);
        assert_eq!(shown("```\n**x**\n```"), ["```", "**x**", "```"]);
    }

    #[test]
    fn unsafe_links_images_and_escapes_stay_as_typed() {
        assert_eq!(shown("[x](javascript:alert(1)) ![a](b.png) \\*no\\*"), ["[x](javascript:alert(1)) ![a](b.png) *no*"]);
        let l = &lines("see https://a.com/x.")[0];
        assert_eq!(l.spans, [(4..19, Style { link: true, ..Default::default() })]);
    }
}
