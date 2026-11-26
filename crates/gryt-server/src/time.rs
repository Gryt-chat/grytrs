use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// `new Date().toISOString()`, milliseconds and all.
pub fn iso_now() -> String {
    iso(now_ms())
}

pub fn iso(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (h, min, s, milli) = (rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{milli:03}Z")
}

/// `new Date(s).getTime()` for ISO 8601 text, which V8 rolls over: 02-31 is 3 March: a date, or a date and time with optional
/// fraction and zone. shortcut: no zone reads as UTC where JS uses local time, and JS's
/// other formats read as invalid.
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse().ok()) };
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut ms = 0;
    if b.len() > 10 {
        if b[10] != b'T' || b.len() < 16 || b[13] != b':' {
            return None;
        }
        let (h, mi) = (num(11..13)?, num(14..16)?);
        let (mut sec, mut i) = (0, 16);
        if b.get(16) == Some(&b':') {
            sec = num(17..19)?;
            i = 19;
            if b.get(19) == Some(&b'.') {
                let end = (20..b.len()).find(|&j| !b[j].is_ascii_digit()).unwrap_or(b.len());
                let frac = s.get(20..end).filter(|f| !f.is_empty())?;
                ms = format!("{frac:0<3}")[..3].parse::<i64>().ok()?;
                i = end;
            }
        }
        if h > 24 || mi > 59 || sec > 59 || (h == 24 && (mi, sec, ms) != (0, 0, 0)) {
            return None;
        }
        ms += ((h * 60 + mi) * 60 + sec) * 1000;
        match &s[i..] {
            "" | "Z" => {}
            z if z.len() == 6 && (z.starts_with('+') || z.starts_with('-')) && &z[3..4] == ":" => {
                let off = (num(i + 1..i + 3)? * 60 + num(i + 4..i + 6)?) * 60_000;
                ms -= if z.starts_with('+') { off } else { -off };
            }
            _ => return None,
        }
    }
    Some(days_from_civil(y, mo, d) * 86_400_000 + ms)
}

/// Howard Hinnant's days_from_civil.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `fromIso(s).toISOString()`: stored text as TS sends it. Unparseable text stays as it was.
pub fn reiso(s: &str) -> String {
    parse_iso(s).map_or_else(|| s.to_string(), iso)
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_to_iso_string() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(super::iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(super::iso(1_795_651_200_123), "2026-11-26T00:00:00.123Z");
        assert_eq!(super::iso(-1), "1969-12-31T23:59:59.999Z");
        let p = |s| super::parse_iso(s).map(super::iso);
        assert_eq!(p("2026-11-26T00:00:00.123Z"), Some("2026-11-26T00:00:00.123Z".into()));
        assert_eq!(p("2026-11-26T01:30:00+01:30"), Some("2026-11-26T00:00:00.000Z".into()));
        assert_eq!(p("2026-11-26T00:00:00.1234567Z"), Some("2026-11-26T00:00:00.123Z".into()));
        assert_eq!(p("2000-02-29"), Some("2000-02-29T00:00:00.000Z".into()));
        assert_eq!(p("2001-02-29"), Some("2001-03-01T00:00:00.000Z".into()));
        assert_eq!(p("2026-11-26T24:00:00Z"), Some("2026-11-27T00:00:00.000Z".into()));
        assert_eq!([p("2001-02-32"), p("2026-13-01"), p("yesterday"), p("2026-11-26T25:00Z")], [None, None, None, None]);
    }
}
