//! The block half of a message's Markdown: which lines are code, headings,
//! quotes, bullets, rules and tables, as `remark-gfm` and `remark-breaks` split
//! them in `MarkdownRenderer`. Inline marks are the desktop's business.
//!
//! One piece per source line outside a table, since `remark-breaks` makes every
//! newline a hard break. Lists, quotes and fences keep this port's simpler reading.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Body,
    Quote,
    Bullet,
    Heading(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// A fenced block's body, not parsed further.
    Code(String),
    Line(LineKind, String),
    /// `<hr />`.
    Rule,
    /// A blank line between two blocks, which starts a new paragraph.
    Blank,
    /// The header row first. Every row has the header's width, padded or cut,
    /// which is what the table's HTML ends up with. Cells keep their inline marks.
    Table(Vec<Vec<String>>),
}

/// Up to three spaces of indent, as CommonMark allows before a block.
fn dedent(line: &str) -> Option<&str> {
    let n = line.len() - line.trim_start_matches(' ').len();
    (n <= 3).then(|| &line[n..])
}

/// `***`, `- - -`, `___` and longer: three or more of one marker, spaces between.
pub fn is_rule(line: &str) -> bool {
    let Some(s) = dedent(line) else { return false };
    let Some(mark) = s.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else { return false };
    let mut count = 0;
    for c in s.chars() {
        if c == mark {
            count += 1;
        } else if c != ' ' && c != '\t' {
            return false;
        }
    }
    count >= 3
}

/// A setext underline: `=` for a first-level heading, `-` for a second, no gaps.
fn setext(line: &str) -> Option<u8> {
    let s = dedent(line)?.trim_end();
    let mark = s.chars().next()?;
    let level = match mark {
        '=' => 1,
        '-' => 2,
        _ => return None,
    };
    s.chars().all(|c| c == mark).then_some(level)
}

fn list_item(s: &str) -> bool {
    let marker = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    if let Some(rest) = s.strip_prefix(['-', '*', '+']) {
        return marker(rest);
    }
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    (1..=9).contains(&digits) && s[digits..].strip_prefix(['.', ')']).is_some_and(marker)
}

fn atx(s: &str) -> bool {
    let hashes = s.len() - s.trim_start_matches('#').len();
    (1..=6).contains(&hashes) && (s.len() == hashes || s[hashes..].starts_with([' ', '\t']))
}

/// What ends a table's body: a blank line, or a line that starts another block.
fn starts_block(line: &str) -> bool {
    let Some(s) = dedent(line) else { return false };
    s.trim().is_empty() || is_rule(line) || list_item(s) || atx(s) || s.starts_with('>') || s.starts_with("```") || s.starts_with("~~~")
}

/// A row's cells: an outer pipe on either side is dropped, `\|` is a pipe, and
/// each cell is trimmed. A pipe inside backticks still splits, as GFM has it.
fn cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    s = s.strip_prefix('|').unwrap_or(s);
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let mut out = vec![String::new()];
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                out.last_mut().expect("one cell").push('|');
                chars.next();
            }
            '|' => out.push(String::new()),
            c => out.last_mut().expect("one cell").push(c),
        }
    }
    out.into_iter().map(|c| c.trim().to_string()).collect()
}

/// The delimiter row's width, when the line is one: `:?-+:?` cells with a pipe
/// somewhere, since a lone `-` under a line is a heading.
fn delimiter(line: &str) -> Option<usize> {
    let s = dedent(line)?;
    if !s.contains('|') || list_item(s) {
        return None;
    }
    let row = cells(s);
    row.iter()
        .all(|c| {
            let inner = c.strip_prefix(':').unwrap_or(c);
            let inner = inner.strip_suffix(':').unwrap_or(inner);
            !inner.is_empty() && inner.chars().all(|ch| ch == '-')
        })
        .then_some(row.len())
}

fn fit(mut row: Vec<String>, width: usize) -> Vec<String> {
    row.resize(width, String::new());
    row
}

pub fn split(text: &str) -> Vec<Piece> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Piece> = Vec::new();
    // Where the paragraph a setext underline would turn into a heading starts.
    let mut paragraph: Option<usize> = None;
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        i += 1;
        if raw.trim_start().starts_with("```") {
            let mut body = String::new();
            while i < lines.len() {
                let l = lines[i];
                i += 1;
                if l.trim() == "```" {
                    break;
                }
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(l);
            }
            out.push(Piece::Code(body));
            paragraph = None;
            continue;
        }
        let line = raw.trim_end();
        if line.trim().is_empty() {
            paragraph = None;
            if out.last().is_some_and(|p| !matches!(p, Piece::Blank)) {
                out.push(Piece::Blank);
            }
            continue;
        }
        if let (Some(start), Some(level)) = (paragraph, setext(line)) {
            for piece in &mut out[start..] {
                if let Piece::Line(kind, _) = piece {
                    *kind = LineKind::Heading(level);
                }
            }
            paragraph = None;
            continue;
        }
        if is_rule(line) {
            out.push(Piece::Rule);
            paragraph = None;
            continue;
        }
        if dedent(line).is_some() {
            let header = cells(line);
            if let Some(width) = lines.get(i).and_then(|next| delimiter(next)).filter(|&w| w == header.len()) {
                i += 1;
                let mut rows = vec![header];
                while i < lines.len() && !starts_block(lines[i]) {
                    rows.push(fit(cells(lines[i]), width));
                    i += 1;
                }
                out.push(Piece::Table(rows));
                paragraph = None;
                continue;
            }
        }
        let (kind, body) = if let Some(r) = line.strip_prefix("### ") {
            (LineKind::Heading(3), r)
        } else if let Some(r) = line.strip_prefix("## ") {
            (LineKind::Heading(2), r)
        } else if let Some(r) = line.strip_prefix("# ") {
            (LineKind::Heading(1), r)
        } else if let Some(r) = line.strip_prefix("> ") {
            (LineKind::Quote, r)
        } else if let Some(r) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            (LineKind::Bullet, r)
        } else {
            (LineKind::Body, line)
        };
        if kind == LineKind::Body {
            paragraph.get_or_insert(out.len());
        } else {
            paragraph = None;
        }
        out.push(Piece::Line(kind, body.to_string()));
    }
    out
}
