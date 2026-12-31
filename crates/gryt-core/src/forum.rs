use crate::trn;
use crate::lang::tr;
use crate::trf;
use serde::Deserialize;

pub const BODY_MAX: usize = 4000;

pub const TITLE_MAX: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Unanswered,
    Solved,
    Closed,
    Mine,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => tr("All"),
            Filter::Unanswered => tr("Unanswered"),
            Filter::Solved => tr("Solved"),
            Filter::Closed => tr("Closed"),
            Filter::Mine => tr("Mine"),
        }
    }
}

pub const FILTERS: [Filter; 5] = [
    Filter::All,
    Filter::Unanswered,
    Filter::Solved,
    Filter::Closed,
    Filter::Mine,
];

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Topic {
    pub thread_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub root_message_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub answer_message_id: Option<String>,
    #[serde(default)]
    pub reply_count: usize,
    #[serde(default)]
    pub participant_count: usize,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub last_message_at: Option<String>,
    #[serde(default)]
    pub created_by: String,
    #[serde(default)]
    pub creator_server_id: String,
    #[serde(default)]
    pub creator_nickname: Option<String>,
    #[serde(default)]
    pub creator_avatar_file_id: Option<String>,
    #[serde(default)]
    pub preview: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Topic {
    pub fn author(&self) -> &str {
        if self.created_by.is_empty() {
            &self.creator_server_id
        } else {
            &self.created_by
        }
    }
}

pub fn matches(topic: &Topic, filter: Filter, me: &str) -> bool {
    match filter {
        Filter::Unanswered => topic.reply_count == 0 && topic.status == "open",
        Filter::Solved => topic.status == "solved",
        Filter::Closed => topic.status == "closed",
        Filter::Mine => !me.is_empty() && topic.author() == me,
        Filter::All => topic.status != "closed",
    }
}

pub fn count(topics: &[Topic], filter: Filter, me: &str) -> usize {
    topics.iter().filter(|t| matches(t, filter, me)).count()
}

pub fn shown<'a>(topics: &'a [Topic], filter: Filter, me: &str, tags: &[String]) -> Vec<&'a Topic> {
    topics
        .iter()
        .filter(|t| {
            matches(t, filter, me)
                && (tags.is_empty() || t.tags.iter().any(|id| tags.contains(id)))
        })
        .collect()
}

// The next page starts below the least recently active topic so far, whatever order the list is in now.
pub fn older_cursor(topics: &[Topic]) -> Option<(String, String)> {
    topics
        .iter()
        .filter_map(|t| {
            let at = t.last_message_at.as_deref()?;
            Some((crate::protocol::iso_to_ms(at)?, t.thread_id.as_str(), at))
        })
        .min_by_key(|(ms, id, _)| (*ms, *id))
        .map(|(_, id, at)| (at.to_string(), id.to_string()))
}

pub fn add_older(topics: &mut Vec<Topic>, page: Vec<Topic>) {
    for t in page {
        if !topics.iter().any(|have| have.thread_id == t.thread_id) {
            topics.push(t);
        }
    }
}

pub fn near_end(scrolled: f32, max: f32) -> bool {
    max - scrolled <= crate::chat_view::OLDER_PX
}

// A list too short to scroll never fires a scroll event, so it asks once it's laid out.
pub fn too_short(viewport: f32, max: f32) -> bool {
    viewport > 0.0 && max <= 0.0
}

pub fn row_title(topic: &Topic) -> String {
    let title = topic.title.clone().unwrap_or_default();
    if !title.is_empty() {
        return title;
    }
    let preview = topic.preview.clone().unwrap_or_default();
    if !preview.is_empty() {
        return preview;
    }
    tr("Untitled topic").to_string()
}

pub fn relative_time(then_ms: i64, now_ms: i64) -> Option<String> {
    let secs = ((now_ms - then_ms) / 1000).max(0);
    if secs < 60 {
        return Some(tr("just now").into());
    }
    let mins = secs / 60;
    if mins < 60 {
        return Some(trf!("{count}m", count = mins));
    }
    let hours = mins / 60;
    if hours < 24 {
        return Some(trf!("{count}h", count = hours));
    }
    let days = hours / 24;
    if days == 1 {
        return Some(tr("yesterday").into());
    }
    if days < 7 {
        return Some(trf!("{count}d", count = days));
    }
    None
}

pub fn row_line(topic: &Topic) -> String {
    let who = topic
        .creator_nickname
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tr("Someone").to_string());
    let replies = topic.reply_count;
    let people = topic.participant_count;
    format!(
        "{who} \u{b7} {} \u{b7} {}",
        trn!(replies, "{count} reply", "{count} replies"),
        trn!(people, "{count} participant", "{count} participants")
    )
}

pub fn too_long(body: &str) -> Option<String> {
    let over = body.chars().count().saturating_sub(BODY_MAX);
    (over > 0).then(|| {
        trn!(over, "That message is {count} character over the {max} limit.", "That message is {count} characters over the {max} limit.", max = BODY_MAX)
    })
}

pub fn can_post(title: &str, body: &str, creating: bool) -> bool {
    !title.trim().is_empty()
        && !body.trim().is_empty()
        && too_long(body).is_none()
        && !creating
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topic(id: &str, status: &str, replies: usize, by: &str) -> Topic {
        Topic {
            thread_id: id.into(),
            status: status.into(),
            reply_count: replies,
            created_by: by.into(),
            ..Default::default()
        }
    }

    fn sample() -> Vec<Topic> {
        vec![
            topic("a", "open", 0, "me"),
            topic("b", "open", 3, "you"),
            topic("c", "solved", 0, "you"),
            topic("d", "closed", 9, "me"),
        ]
    }

    #[test]
    fn all_leaves_the_closed_ones_out() {
        let topics = sample();
        let rows = shown(&topics, Filter::All, "me", &[]);
        let ids: Vec<&str> = rows.iter().map(|t| t.thread_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(count(&sample(), Filter::Closed, "me"), 1);
    }

    #[test]
    fn a_solved_topic_with_no_replies_is_answered() {
        let topics = sample();
        let ids: Vec<&str> = shown(&topics, Filter::Unanswered, "me", &[])
            .iter()
            .map(|t| t.thread_id.as_str())
            .collect();
        assert_eq!(ids, ["a"], "only the open one with nothing on it");
    }

    #[test]
    fn an_older_server_only_sends_the_other_name() {
        let raw = serde_json::json!({
            "thread_id": "a", "creator_server_id": "me"
        });
        let t: Topic = serde_json::from_value(raw).expect("a topic");
        assert_eq!(t.author(), "me");
        let raw = serde_json::json!({
            "thread_id": "a", "created_by": "me", "creator_server_id": "me"
        });
        let t: Topic = serde_json::from_value(raw).expect("both at once");
        assert_eq!(t.author(), "me");
    }

    #[test]
    fn mine_needs_somebody_to_be() {
        assert_eq!(count(&sample(), Filter::Mine, "me"), 2);
        assert_eq!(count(&sample(), Filter::Mine, ""), 0, "nobody signed in");
    }

    #[test]
    fn tags_narrow_whatever_the_filter_left() {
        let mut topics = sample();
        topics[0].tags = vec!["linux".into()];
        topics[1].tags = vec!["macos".into()];
        let picked = vec!["linux".to_string()];
        let ids: Vec<&str> = shown(&topics, Filter::All, "me", &picked)
            .iter()
            .map(|t| t.thread_id.as_str())
            .collect();
        assert_eq!(ids, ["a"]);
        assert_eq!(shown(&topics, Filter::All, "me", &[]).len(), 3, "none picked is all");
    }

    #[test]
    fn a_row_falls_back_to_the_post_and_then_to_a_stand_in() {
        let mut t = topic("a", "open", 0, "me");
        assert_eq!(row_title(&t), "Untitled topic");
        t.preview = Some("the first line".into());
        assert_eq!(row_title(&t), "the first line");
        t.title = Some("A title".into());
        assert_eq!(row_title(&t), "A title");
    }

    #[test]
    fn the_line_pluralises_both_counts() {
        let mut t = topic("a", "open", 1, "me");
        t.participant_count = 1;
        t.creator_nickname = Some("Kari".into());
        assert_eq!(row_line(&t), "Kari \u{b7} 1 reply \u{b7} 1 participant");
        t.reply_count = 2;
        t.participant_count = 0;
        t.creator_nickname = None;
        assert_eq!(row_line(&t), "Someone \u{b7} 2 replies \u{b7} 0 participants");
    }

    #[test]
    fn time_reads_in_the_largest_unit_that_fits() {
        let now = 1_000_000_000i64;
        assert_eq!(relative_time(now, now).as_deref(), Some("just now"));
        assert_eq!(relative_time(now - 59_000, now).as_deref(), Some("just now"));
        assert_eq!(relative_time(now - 60_000, now).as_deref(), Some("1m"));
        assert_eq!(relative_time(now - 3_600_000, now).as_deref(), Some("1h"));
        assert_eq!(relative_time(now - 86_400_000, now).as_deref(), Some("yesterday"));
        assert_eq!(relative_time(now - 3 * 86_400_000, now).as_deref(), Some("3d"));
        assert_eq!(relative_time(now - 7 * 86_400_000, now), None, "a date by then");
        assert_eq!(relative_time(now + 5_000, now).as_deref(), Some("just now"));
    }

    #[test]
    fn posting_wants_both_fields_and_a_body_within_the_cap() {
        assert!(!can_post("", "body", false));
        assert!(!can_post("title", "  ", false));
        assert!(!can_post("title", "body", true), "one is already going");
        assert!(can_post("title", "body", false));
        let long = "x".repeat(BODY_MAX + 7);
        assert!(!can_post("title", &long, false));
        assert_eq!(
            too_long(&long).as_deref(),
            Some("That message is 7 characters over the 4000 limit.")
        );
        assert_eq!(too_long("short"), None);
    }

    #[test]
    fn the_next_page_starts_below_the_least_recently_active_topic() {
        let at = |id: &str, when: Option<&str>| Topic { last_message_at: when.map(Into::into), ..topic(id, "open", 0, "") };
        let topics = vec![
            at("bumped", Some("2026-01-01T00:00:01.000Z")),
            at("same", Some("2026-01-01T00:00:01.000Z")),
            at("new", Some("2026-01-03T00:00:00.000Z")),
            at("odd", Some("not a date")),
            at("none", None),
        ];
        assert_eq!(older_cursor(&topics), Some(("2026-01-01T00:00:01.000Z".into(), "bumped".into())));
        assert_eq!(older_cursor(&[]), None);
    }

    #[test]
    fn an_older_page_adds_only_topics_not_already_listed_and_keeps_the_order() {
        let mut topics = vec![topic("a", "open", 0, ""), topic("b", "open", 0, "")];
        add_older(&mut topics, vec![topic("b", "solved", 4, ""), topic("c", "open", 0, "")]);
        let ids: Vec<&str> = topics.iter().map(|t| t.thread_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(topics[1].status, "open", "the copy already shown wins");
    }

    #[test]
    fn the_next_page_is_asked_for_within_the_chat_distance_of_the_end() {
        assert!(!near_end(0.0, 1000.0));
        assert!(near_end(1000.0 - crate::chat_view::OLDER_PX, 1000.0));
        assert!(near_end(1000.0, 1000.0));
    }

    #[test]
    fn a_list_that_fits_its_view_counts_as_too_short_once_it_has_been_laid_out() {
        assert!(too_short(400.0, 0.0));
        assert!(!too_short(400.0, 1.0));
        assert!(!too_short(0.0, 0.0), "not laid out yet");
    }
}
