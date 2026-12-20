use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn iso_now() -> String {
    iso(now_ms())
}

pub fn iso(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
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

// Like Date.parse on RFC 3339: optional fraction, and Z or a ±HH:MM offset.
pub fn parse_iso(s: &str) -> Option<i64> {
    let (s, offset) = match s.as_bytes() {
        [.., b'Z'] => (&s[..s.len() - 1], 0),
        [.., sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] if [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()) => {
            let n = |a: u8, b: u8| i64::from(a - b'0') * 10 + i64::from(b - b'0');
            (&s[..s.len() - 6], if *sign == b'+' { 1 } else { -1 } * (n(*h1, *h2) * 60 + n(*m1, *m2)) * 60_000)
        }
        _ => return None,
    };
    let b = s.as_bytes();
    let n = |a: usize, z: usize| s.get(a..z).filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?.parse::<i64>().ok();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (y, m, d, h, min, sec) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let milli = match b.len() {
        19 => 0,
        20..=29 if b[19] == b'.' => n(20, b.len())? * 1000 / 10_i64.pow(b.len() as u32 - 20),
        _ => return None,
    };
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400_000 + h * 3_600_000 + min * 60_000 + sec * 1000 + milli - offset)
}

pub struct Local {
    pub year: i64,
    pub month: usize,
    pub day: i64,
    pub weekday: i64,
    pub hour: i64,
}

pub fn local(ms: i64) -> Local {
    let t = ms.div_euclid(1000) as libc::time_t;
    // SAFETY: localtime_r writes only to the tm they are given.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&t, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &t);
        tm
    };
    Local { year: i64::from(tm.tm_year) + 1900, month: tm.tm_mon as usize, day: i64::from(tm.tm_mday), weekday: i64::from(tm.tm_wday), hour: i64::from(tm.tm_hour) }
}

#[test]
fn parses_the_dates_app_store_connect_and_node_write() {
    let at = parse_iso("2025-01-03T00:00:00.000Z");
    assert!(at.is_some());
    for same in ["2025-01-03T00:00:00Z", "2025-01-03T00:00:00.0Z", "2025-01-02T16:00:00-08:00", "2025-01-03T01:00:00.000000+01:00"] {
        assert_eq!(parse_iso(same), at, "{same}");
    }
    assert_eq!(parse_iso("2025-01-03T00:00:00.5Z"), at.map(|t| t + 500));
    for bad in ["2025-01-03", "2025-01-03T00:00:00", "2025-01-03T00:00:00+0100", "2025-01-03T0a:00:00Z", ""] {
        assert_eq!(parse_iso(bad), None, "{bad}");
    }
}
