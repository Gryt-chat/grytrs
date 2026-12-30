use crate::lang::tr;
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct PublicPoll {
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub options: Vec<PollOption>,
    #[serde(default)]
    pub multi: bool,
    #[serde(default)]
    pub anonymous: bool,
    #[serde(rename = "ends_at", alias = "endsAt", default)]
    pub ends_at: Option<String>,
    #[serde(rename = "allowed_roles", alias = "allowedRoles", default)]
    pub allowed_roles: Option<Vec<String>>,
    #[serde(default)]
    pub closed: bool,
    #[serde(rename = "voter_count", alias = "voterCount", default)]
    pub voter_count: u32,
    #[serde(default)]
    pub mine: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct PollOption {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub voters: Option<Vec<String>>,
}

pub fn voter_line(voters: Option<&[String]>, me: &str, name_of: impl Fn(&str) -> Option<String>) -> String {
    voters
        .unwrap_or_default()
        .iter()
        .map(|id| if id == me { tr("You").to_string() } else { name_of(id).unwrap_or_else(|| "Someone".into()) })
        .collect::<Vec<_>>()
        .join(", ")
}

pub const POLL_OPTIONS_MAX: usize = 10;
pub const POLL_QUESTION_MAX: usize = 300;
pub const POLL_OPTION_MAX: usize = 100;

pub fn next_picks(multi: bool, mine: &[usize], index: usize) -> Vec<usize> {
    if !multi {
        return if mine.len() == 1 && mine[0] == index {
            mine.to_vec()
        } else {
            vec![index]
        };
    }
    if mine.contains(&index) {
        mine.iter().copied().filter(|i| *i != index).collect()
    } else {
        let mut next: Vec<usize> = mine.to_vec();
        next.push(index);
        next.sort_unstable();
        next
    }
}

pub fn poll_percent(count: u32, voters: u32) -> u32 {
    if voters == 0 {
        return 0;
    }
    ((100.0 * count as f64) / voters as f64).round() as u32
}

pub fn ends_in_text(ends_at: Option<&str>, now_ms: i64) -> Option<String> {
    let at = crate::protocol::iso_to_ms(ends_at?)?;
    let ms = at - now_ms;
    if ms <= 0 {
        return None;
    }
    let minutes = (ms as f64 / 60_000.0).ceil() as i64;
    if minutes < 60 {
        return Some(format!("ends in {minutes} minute{}", plural(minutes)));
    }
    let hours = (minutes as f64 / 60.0).round() as i64;
    if hours < 24 {
        return Some(format!("ends in {hours} hour{}", plural(hours)));
    }
    let days = (hours as f64 / 24.0).round() as i64;
    Some(format!("ends in {days} day{}", plural(days)))
}

fn plural(n: i64) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

pub fn list_of(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

// How a poll looks before it's posted.
pub fn preview(draft: &serde_json::Value) -> Option<PublicPoll> {
    let options: Vec<_> = draft["options"].as_array()?.iter().map(|o| serde_json::json!({ "text": o, "count": 0 })).collect();
    let mut poll: PublicPoll = serde_json::from_value(serde_json::json!({ "question": draft["question"], "options": options, "multi": draft["multi"], "anonymous": draft["anonymous"] })).ok()?;
    poll.mine = Some(Vec::new());
    Some(poll)
}

pub fn ended(poll: &PublicPoll, now_ms: i64) -> bool {
    if poll.closed {
        return true;
    }
    match poll.ends_at.as_deref().and_then(crate::protocol::iso_to_ms) {
        Some(at) => at <= now_ms,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_shows_as_a_poll_with_no_votes() {
        let p = preview(&serde_json::json!({ "question": "Next?", "options": ["CS", "Horror"], "multi": true, "anonymous": false })).unwrap();
        assert_eq!((p.question.as_str(), p.options.len(), p.options[1].text.as_str(), p.multi, p.voter_count), ("Next?", 2, "Horror", true, 0));
        assert_eq!(preview(&serde_json::Value::Null), None);
    }

    #[test]
    fn a_single_answer_poll_swaps_and_a_multi_toggles() {
        assert_eq!(next_picks(false, &[], 2), vec![2]);
        assert_eq!(next_picks(false, &[0], 2), vec![2]);
        assert_eq!(next_picks(false, &[2], 2), vec![2]);

        assert_eq!(next_picks(true, &[0], 2), vec![0, 2]);
        assert_eq!(next_picks(true, &[0, 2], 2), vec![0]);
        assert_eq!(next_picks(true, &[2], 0), vec![0, 2]);
    }

    #[test]
    fn the_voters_are_named() {
        let voters = vec!["me".to_string(), "kari".to_string(), "gone".to_string()];
        let name = |id: &str| (id == "kari").then(|| "Kari".to_string());
        assert_eq!(voter_line(Some(&voters), "me", name), "You, Kari, Someone");
        assert_eq!(voter_line(None, "me", |_| None), "");
    }

    #[test]
    fn the_percent_is_of_voters_not_of_votes() {
        assert_eq!(poll_percent(3, 4), 75);
        assert_eq!(poll_percent(4, 4), 100);
        assert_eq!(poll_percent(1, 3), 33);
        assert_eq!(poll_percent(0, 0), 0);
    }

    #[test]
    fn it_says_how_long_is_left_in_the_coarsest_unit_that_fits() {
        let now = 1_700_000_000_000;
        let at = |ms: i64| {
            chrono_iso(now + ms)
        };
        assert_eq!(
            ends_in_text(Some(&at(40 * 60_000)), now).as_deref(),
            Some("ends in 40 minutes")
        );
        assert_eq!(
            ends_in_text(Some(&at(3 * 3_600_000)), now).as_deref(),
            Some("ends in 3 hours")
        );
        assert_eq!(
            ends_in_text(Some(&at(2 * 86_400_000)), now).as_deref(),
            Some("ends in 2 days")
        );
        assert_eq!(ends_in_text(Some(&at(-1000)), now), None);
        assert_eq!(ends_in_text(None, now), None);
    }

    fn chrono_iso(ms: i64) -> String {
        let secs = ms / 1000;
        let rem = ms % 1000;
        let days = secs / 86_400;
        let time = secs % 86_400;
        let (h, m, s) = (time / 3600, (time % 3600) / 60, time % 60);
        let (y, mo, d) = civil(days);
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{rem:03}Z")
    }

    fn civil(z: i64) -> (i64, i64, i64) {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    #[test]
    fn a_poll_ends_when_it_is_closed_or_past_its_time() {
        let now = 1_700_000_000_000;
        let mut poll = PublicPoll::default();
        assert!(!ended(&poll, now), "no end and not closed");
        poll.closed = true;
        assert!(ended(&poll, now));
        poll.closed = false;
        poll.ends_at = Some(chrono_iso(now - 1000));
        assert!(ended(&poll, now));
        poll.ends_at = Some(chrono_iso(now + 60_000));
        assert!(!ended(&poll, now));
    }

    #[test]
    fn roles_read_as_a_list() {
        assert_eq!(list_of(&[]), "");
        assert_eq!(list_of(&["Mods".into()]), "Mods");
        assert_eq!(list_of(&["Mods".into(), "Admins".into()]), "Mods and Admins");
        assert_eq!(
            list_of(&["a".into(), "b".into(), "c".into()]),
            "a, b and c"
        );
    }
}
