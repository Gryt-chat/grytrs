//! `utils/memberKeyWording.ts`: a key's history and a key's change in words,
//! where "same key for 0 days" is wrong without looking wrong (GRYT-728).

const DAY_MS: f64 = 86_400_000.0;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `describePin`. Past a month it's the date, in en-US short form, on the local day:
/// `local_offset_ms` is the UTC offset where `first_seen_at` falls.
pub fn describe_pin(first_seen_at: f64, now: f64, local_offset_ms: i64) -> String {
    let days = ((now - first_seen_at) / DAY_MS).floor();
    if days < 1.0 {
        return "Same key since today".into();
    }
    if days == 1.0 {
        return "Same key since yesterday".into();
    }
    if days < 30.0 {
        return format!("Same key for {days} days");
    }
    let local = first_seen_at as i64 + local_offset_ms;
    let (y, m, d) = civil(local.div_euclid(86_400_000));
    format!("Same key since {} {d}, {y}", MONTHS[m - 1])
}

/// Days since 1970 to year, month and day. Howard Hinnant's algorithm.
fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m as usize, d)
}

/// `describeChange`, without guessing why: a restored seed and a swapped key look the same.
pub fn describe_change(changed_identity: bool, changed_key: bool) -> &'static str {
    match (changed_identity, changed_key) {
        (true, true) => "Both their identity key and their message key are different from the ones seen before.",
        (true, false) => "A different identity key is vouching for their message key than the one seen before.",
        _ => "Their message key is different from the one seen before, though the same identity key vouches for it.",
    }
}
