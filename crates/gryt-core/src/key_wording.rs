use crate::trn;
use crate::lang::{dates::Moment, tr};
use crate::trf;

const DAY_MS: f64 = 86_400_000.0;

pub fn describe_pin(first_seen_at: f64, now: f64, local_offset_ms: i64) -> String {
    let days = ((now - first_seen_at) / DAY_MS).floor();
    if days < 1.0 {
        return tr("Same key since today").into();
    }
    if days == 1.0 {
        return tr("Same key since yesterday").into();
    }
    if days < 30.0 {
        return trn!(days, "Same key for {count} day", "Same key for {count} days");
    }
    let date = Moment::utc(first_seen_at as i64 + local_offset_ms).show(tr("{mon} {day}, {year}"));
    trf!("Same key since {date}", date)
}

pub fn describe_change(changed_identity: bool, changed_key: bool) -> &'static str {
    match (changed_identity, changed_key) {
        (true, true) => tr("Both their identity key and their message key are different from the ones seen before."),
        (true, false) => tr("A different identity key is vouching for their message key than the one seen before."),
        _ => tr("Their message key is different from the one seen before, though the same identity key vouches for it."),
    }
}
