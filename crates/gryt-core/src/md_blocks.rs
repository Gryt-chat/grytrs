#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Body,
    Quote,
    Bullet,
    Heading(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Code(String),
    Line(LineKind, String),
    Rule,
    Blank,
    Table(Vec<Vec<String>>),
}

fn dedent(line: &str) -> Option<&str> {
    let n = line.len() - line.trim_start_matches(' ').len();
    (n <= 3).then(|| &line[n..])
}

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

fn starts_block(line: &str) -> bool {
    let Some(s) = dedent(line) else { return false };
    s.trim().is_empty() || is_rule(line) || list_item(s) || atx(s) || s.starts_with('>') || s.starts_with("```") || s.starts_with("~~~")
}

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

// Every cell is its own element on every frame, so one message must not be able to make thousands.
const MAX_COLUMNS: usize = 20;
const MAX_ROWS: usize = 100;

fn fit(mut row: Vec<String>, width: usize) -> Vec<String> {
    row.resize(width, String::new());
    row
}

pub fn split(text: &str) -> Vec<Piece> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Piece> = Vec::new();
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
            if let Some(width) = lines.get(i).and_then(|next| delimiter(next)).filter(|&w| w == header.len() && w <= MAX_COLUMNS) {
                i += 1;
                let mut rows = vec![header];
                while i < lines.len() && !starts_block(lines[i]) && rows.len() <= MAX_ROWS {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(text: &str) -> Vec<(usize, usize)> {
        split(text).into_iter().filter_map(|p| if let Piece::Table(rows) = p { Some((rows.len(), rows[0].len())) } else { None }).collect()
    }

    #[test]
    fn tables_are_capped() {
        assert_eq!(tables("a|b\n-|-\n1|2"), vec![(2, 2)]);
        let wide = format!("{}\n{}\nx", "a|".repeat(MAX_COLUMNS + 1), "-|".repeat(MAX_COLUMNS + 1));
        assert!(tables(&wide).is_empty());
        let long = format!("a|b\n-|-\n{}", "1|2\n".repeat(MAX_ROWS * 3));
        assert_eq!(tables(&long), vec![(MAX_ROWS + 1, 2)]);
    }
}
