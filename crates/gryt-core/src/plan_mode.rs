const DAY: i64 = 86_400_000;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dates {
    pub read_only_at: Option<i64>,
    pub paused_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

pub const BILLING_URL: &str = "https://cloud.gryt.chat/billing";

fn in_days(at: i64, now: i64) -> i64 {
    ((at - now) as f64 / DAY as f64).ceil().max(1.0) as i64
}

pub fn day(at: i64) -> String {
    let (_, m, d) = crate::discord_import::ymd(at);
    format!("{d} {}", MONTHS[m - 1])
}

fn day_year(at: i64) -> String {
    let (y, m, d) = crate::discord_import::ymd(at);
    format!("{d} {} {y}", MONTHS[m - 1])
}

pub fn banner(mode: Option<&str>, owner: bool, d: &Dates, now: i64) -> Option<(&'static str, String)> {
    match mode {
        Some("read_only") if owner => Some((
            "Server is read-only",
            d.paused_at.map_or_else(|| "Renew to turn posting back on".into(), |at| format!("Server pauses in {} days", in_days(at, now))),
        )),
        Some("read_only") => Some(("Read-only", "You can read and listen. Posting is off.".into())),
        Some("active") if owner => d
            .read_only_at
            .filter(|at| *at > now)
            .map(|at| ("Card declined", format!("Server becomes read-only in {} days", in_days(at, now)))),
        _ => None,
    }
}

pub fn paused_text(owner: bool, d: &Dates) -> String {
    if !owner {
        return "The owner needs to renew it.".into();
    }
    d.deleted_at.map_or_else(|| "Renew it to open it again.".into(), |at| format!("Deleted on {} unless you renew.", day(at)))
}

pub fn plan_line(mode: Option<&str>, owner: bool, server: &str) -> Option<String> {
    (mode == Some("read_only")).then(|| if owner { "Read-only".into() } else { format!("{server} is read-only for now") })
}

pub fn refusal_text(mode: &str) -> &'static str {
    if mode == "paused" {
        "This server is paused, so that didn't go through."
    } else {
        "This server is read-only right now, so that didn't go through."
    }
}

pub fn paused_title(server: &str) -> String {
    format!("{server} is paused")
}

pub fn renew_label(amount: Option<f64>) -> String {
    match amount.filter(|a| *a > 0.0) {
        Some(a) => format!("Renew \u{b7} \u{20ac}{}", fmt_amount(a)),
        None => "Renew".into(),
    }
}

fn fmt_amount(a: f64) -> String {
    if a.fract() == 0.0 { format!("{}", a as i64) } else { a.to_string() }
}

pub const TRY_AGAIN: &str = "Try again";
pub const DOWNLOAD: &str = "Download";
pub const LEAVE: &str = "Leave server";
pub const WHY_TITLE: &str = "Your card was declined";
pub const WHAT_HAPPENED: &str = "What happened";
pub const WHAT_NEXT: &str = "What happens next";
pub const CAUSES_TITLE: &str = "Common causes";
pub const CAUSES: [&str; 3] = ["The card has expired", "Your bank blocked an online payment", "Not enough money on the card"];

pub fn what_happened(server: &str, amount: Option<f64>, failed_on: Option<i64>) -> String {
    match (amount.filter(|a| *a > 0.0), failed_on.filter(|f| *f > 0)) {
        (Some(a), Some(at)) => format!("\u{20ac}{} for {server} didn\u{2019}t go through on {}", fmt_amount(a), day_year(at)),
        _ => format!("The payment for {server} didn\u{2019}t go through."),
    }
}

pub fn steps(d: &Dates) -> Vec<(String, &'static str, u8)> {
    let mut out = Vec::new();
    if let Some(at) = d.read_only_at {
        out.push((format!("Until {}", day(at)), "Works as normal", 0));
        out.push((day(at), "Read-only", 1));
    }
    if let Some(at) = d.paused_at {
        out.push((day(at), "Paused, deleted after 30 days", 2));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banners_and_lines() {
        let now = crate::protocol::iso_to_ms("2026-11-27T12:00:00.000Z").unwrap();
        let d = Dates { read_only_at: Some(now + 3 * DAY), paused_at: Some(now + 10 * DAY - 1), deleted_at: None };
        assert_eq!(banner(Some("active"), true, &d, now), Some(("Card declined", "Server becomes read-only in 3 days".into())));
        assert_eq!(banner(Some("active"), false, &d, now), None);
        assert_eq!(banner(Some("read_only"), true, &d, now).unwrap().1, "Server pauses in 10 days");
        assert_eq!(banner(Some("read_only"), false, &d, now).unwrap().0, "Read-only");
        assert_eq!(plan_line(Some("read_only"), true, "Bokhylla").as_deref(), Some("Read-only"));
        assert_eq!(plan_line(Some("read_only"), false, "Bokhylla").as_deref(), Some("Bokhylla is read-only for now"));
        assert_eq!(plan_line(Some("active"), false, "Bokhylla"), None);
        assert_eq!(banner(Some("paused"), true, &d, now), None);
        assert_eq!(paused_text(false, &d), "The owner needs to renew it.");
        assert_eq!(paused_text(true, &Dates { deleted_at: Some(now), ..Default::default() }), "Deleted on 27 Nov unless you renew.");
        assert_eq!(renew_label(Some(4.0)), "Renew \u{b7} \u{20ac}4");
        assert_eq!(renew_label(None), "Renew");
        assert_eq!(what_happened("Home", Some(4.5), Some(now)), "\u{20ac}4.5 for Home didn\u{2019}t go through on 27 Nov 2026");
        assert_eq!(steps(&d).len(), 3);
    }
}
