const MARK_START: char = '\u{2}';
const MARK_END: char = '\u{3}';

pub const SEARCH_FILTER_KEYS: [&str; 5] = ["from", "in", "has", "before", "after"];

pub fn snippet_parts(snippet: &str) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    let mut rest = snippet;
    while !rest.is_empty() {
        let start = rest.find(MARK_START);
        let end = start.and_then(|s| rest[s + 1..].find(MARK_END).map(|e| s + 1 + e));
        let (Some(start), Some(end)) = (start, end) else {
            parts.push((rest.replace([MARK_START, MARK_END], ""), false));
            break;
        };
        if start > 0 {
            parts.push((rest[..start].to_string(), false));
        }
        parts.push((rest[start + 1..end].to_string(), true));
        rest = &rest[end + 1..];
    }
    parts.retain(|(t, _)| !t.is_empty());
    parts
}

pub fn active_filter_token(text: &str) -> Option<(&'static str, &str, usize)> {
    let tail_start = text.rfind(crate::js::is_space).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let token = &text[tail_start..];
    let (key, partial) = token.split_once(':')?;
    let key = SEARCH_FILTER_KEYS.iter().find(|k| k.eq_ignore_ascii_case(key))?;
    Some((key, partial, tail_start))
}

pub type Day = (i32, u32, u32);

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn parse_search_date(input: &str, today: Day) -> Option<Day> {
    let s = crate::js::trim(input).to_lowercase();
    match s.as_str() {
        "today" => return Some(today),
        "yesterday" => {
            let (y, m, d) = today;
            return Some(match (d, m) {
                (2.., _) => (y, m, d - 1),
                (_, 2..) => (y, m - 1, days_in_month(y, m - 1)),
                _ => (y - 1, 12, 31),
            });
        }
        _ => {}
    }
    let mut parts = s.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |t: &str, n: usize| !t.is_empty() && t.len() <= n && t.bytes().all(|b| b.is_ascii_digit());
    if parts.next().is_some() || y.len() != 4 || !digits(y, 4) || !digits(m, 2) || !digits(d, 2) {
        return None;
    }
    let y: i32 = y.parse().ok()?;
    let (y, m, d): (i32, u32, u32) = (if y < 100 { y + 1900 } else { y }, m.parse().ok()?, d.parse().ok()?);
    ((1..=12).contains(&m) && (1..=days_in_month(y, m)).contains(&d)).then_some((y, m, d))
}

#[cfg(test)]
mod tests {
    use super::parse_search_date;

    #[test]
    fn dates_read_as_gryt_reads_them() {
        let today = (2026, 3, 1);
        let p = |s: &str| parse_search_date(s, today);
        assert_eq!(p(" Today "), Some(today));
        assert_eq!(p("YESTERDAY"), Some((2026, 2, 28)));
        assert_eq!(parse_search_date("yesterday", (2024, 3, 1)), Some((2024, 2, 29)));
        assert_eq!(parse_search_date("yesterday", (2026, 1, 1)), Some((2025, 12, 31)));
        assert_eq!(p("2026-1-5"), Some((2026, 1, 5)));
        assert_eq!(p("0050-02-03"), Some((1950, 2, 3)));
        assert_eq!(p("1900-02-29"), None);
        assert_eq!(p("2024-02-29"), Some((2024, 2, 29)));
        for bad in ["2026-02-30", "2026-0-5", "2026-13-1", "2026-3-0", "2026-003-1", "26-3-1", "2026-3-1-1", "2026/3/1", "+026-3-1", "next week", ""] {
            assert_eq!(p(bad), None, "{bad:?}");
        }
    }
}
