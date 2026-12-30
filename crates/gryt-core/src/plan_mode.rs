use crate::trn;
use crate::lang::{Msg, msg};
use crate::trf;
use crate::lang::{dates::Moment, tr};

const DAY: i64 = 86_400_000;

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
    Moment::utc(at).show(tr("{day} {mon}"))
}

fn day_year(at: i64) -> String {
    Moment::utc(at).show(tr("{day} {mon} {year}"))
}

pub fn banner(mode: Option<&str>, owner: bool, d: &Dates, now: i64) -> Option<(&'static str, String)> {
    match mode {
        Some("read_only") if owner => Some((
            tr("Server is read-only"),
            d.paused_at.map_or_else(|| tr("Renew to turn posting back on").into(), |at| trn!(in_days(at, now), "Server pauses in {count} day", "Server pauses in {count} days")),
        )),
        Some("read_only") => Some((tr("Read-only"), tr("You can read and listen. Posting is off.").into())),
        Some("active") if owner => d
            .read_only_at
            .filter(|at| *at > now)
            .map(|at| (tr("Card declined"), trn!(in_days(at, now), "Server becomes read-only in {count} day", "Server becomes read-only in {count} days"))),
        _ => None,
    }
}

pub fn paused_text(owner: bool, d: &Dates) -> String {
    if !owner {
        return tr("The owner needs to renew it.").into();
    }
    d.deleted_at.map_or_else(|| tr("Renew it to open it again.").into(), |at| trf!("Deleted on {date} unless you renew.", date = day(at)))
}

pub fn plan_line(mode: Option<&str>, owner: bool, server: &str) -> Option<String> {
    (mode == Some("read_only")).then(|| if owner { "Read-only".into() } else { trf!("{server} is read-only for now", server) })
}

pub fn refusal_text(mode: &str) -> &'static str {
    if mode == "paused" {
        tr("This server is paused, so that didn't go through.")
    } else {
        tr("This server is read-only right now, so that didn't go through.")
    }
}

pub fn paused_title(server: &str) -> String {
    trf!("{server} is paused", server)
}

pub fn renew_label(amount: Option<f64>) -> String {
    match amount.filter(|a| *a > 0.0) {
        Some(a) => trf!("Renew \u{b7} \u{20ac}{amount}", amount = fmt_amount(a)),
        None => tr("Renew").into(),
    }
}

fn fmt_amount(a: f64) -> String {
    if a.fract() == 0.0 { format!("{}", a as i64) } else { a.to_string() }
}

pub const TRY_AGAIN: Msg = msg("Try again");
pub const DOWNLOAD: Msg = msg("Download");
pub const LEAVE: Msg = msg("Leave server");
pub const WHY_TITLE: Msg = msg("Your card was declined");
pub const WHAT_HAPPENED: Msg = msg("What happened");
pub const WHAT_NEXT: Msg = msg("What happens next");
pub const CAUSES_TITLE: Msg = msg("Common causes");
pub const CAUSES: [Msg; 3] = [msg("The card has expired"), msg("Your bank blocked an online payment"), msg("Not enough money on the card")];

pub fn what_happened(server: &str, amount: Option<f64>, failed_on: Option<i64>) -> String {
    match (amount.filter(|a| *a > 0.0), failed_on.filter(|f| *f > 0)) {
        (Some(a), Some(at)) => trf!("\u{20ac}{amount} for {server} didn\u{2019}t go through on {date}", amount = fmt_amount(a), server, date = day_year(at)),
        _ => trf!("The payment for {server} didn\u{2019}t go through.", server),
    }
}

pub fn steps(d: &Dates) -> Vec<(String, &'static str, u8)> {
    let mut out = Vec::new();
    if let Some(at) = d.read_only_at {
        out.push((trf!("Until {date}", date = day(at)), tr("Works as normal"), 0));
        out.push((day(at), tr("Read-only"), 1));
    }
    if let Some(at) = d.paused_at {
        out.push((day(at), tr("Paused, deleted after 30 days"), 2));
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
