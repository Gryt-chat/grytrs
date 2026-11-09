//! `useForum` and the pure half of `ForumView`: a forum channel's topic
//! index, what each filter means, and the words beside a row.

use serde::Deserialize;

/// Mirrors the server's cap, so an over-long post is caught before a round
/// trip.
pub const BODY_MAX: usize = 4000;

/// A title is cut at two hundred, which is what the field allows.
pub const TITLE_MAX: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Unanswered,
    Solved,
    /// All leaves closed topics out, so without this one there is no way back
    /// to them.
    Closed,
    Mine,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Unanswered => "Unanswered",
            Filter::Solved => "Solved",
            Filter::Closed => "Closed",
            Filter::Mine => "Mine",
        }
    }
}

/// `FILTERS`, in its order.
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
    pub reply_count: usize,
    #[serde(default)]
    pub participant_count: usize,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub last_message_at: Option<String>,
    /// A server older than 1.10.22 sends only `creator_server_id`. Two
    /// fields rather than a serde alias: a current server sends **both**, and
    /// an alias makes that a duplicate-field error rather than a fallback.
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
    /// `fromWire`: `created_by ?? creator_server_id ?? ""`.
    pub fn author(&self) -> &str {
        if self.created_by.is_empty() {
            &self.creator_server_id
        } else {
            &self.created_by
        }
    }
}

/// `matchesFilter`. A solved topic is answered even with no replies: the
/// author settled it.
pub fn matches(topic: &Topic, filter: Filter, me: &str) -> bool {
    match filter {
        Filter::Unanswered => topic.reply_count == 0 && topic.status == "open",
        Filter::Solved => topic.status == "solved",
        Filter::Closed => topic.status == "closed",
        Filter::Mine => !me.is_empty() && topic.author() == me,
        Filter::All => topic.status != "closed",
    }
}

/// The number beside each filter, counted over every topic rather than over
/// what is shown.
pub fn count(topics: &[Topic], filter: Filter, me: &str) -> usize {
    topics.iter().filter(|t| matches(t, filter, me)).count()
}

/// The rows a filter and a set of picked tags leave. A topic matches the
/// tags when it carries any of them; none picked is everything.
pub fn shown<'a>(topics: &'a [Topic], filter: Filter, me: &str, tags: &[String]) -> Vec<&'a Topic> {
    topics
        .iter()
        .filter(|t| {
            matches(t, filter, me)
                && (tags.is_empty() || t.tags.iter().any(|id| tags.contains(id)))
        })
        .collect()
}

/// The title a row draws: its own, then the first line of the post, then a
/// stand-in.
pub fn row_title(topic: &Topic) -> String {
    let title = topic.title.clone().unwrap_or_default();
    if !title.is_empty() {
        return title;
    }
    let preview = topic.preview.clone().unwrap_or_default();
    if !preview.is_empty() {
        return preview;
    }
    "Untitled topic".to_string()
}

/// `relativeTime`. Under a minute is "just now"; a week or more is a date,
/// which this answers as None so the caller formats it.
pub fn relative_time(then_ms: i64, now_ms: i64) -> Option<String> {
    let secs = ((now_ms - then_ms) / 1000).max(0);
    if secs < 60 {
        return Some("just now".into());
    }
    let mins = secs / 60;
    if mins < 60 {
        return Some(format!("{mins}m"));
    }
    let hours = mins / 60;
    if hours < 24 {
        return Some(format!("{hours}h"));
    }
    let days = hours / 24;
    if days == 1 {
        return Some("yesterday".into());
    }
    if days < 7 {
        return Some(format!("{days}d"));
    }
    None
}

/// The line under a row's title: who, how many replies, how many people.
pub fn row_line(topic: &Topic) -> String {
    let who = topic
        .creator_nickname
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Someone".to_string());
    let replies = topic.reply_count;
    let people = topic.participant_count;
    format!(
        "{who} \u{b7} {replies} {} \u{b7} {people} {}",
        if replies == 1 { "reply" } else { "replies" },
        if people == 1 { "participant" } else { "participants" }
    )
}

/// `canSubmit`, and the sentence for a body over the cap.
pub fn too_long(body: &str) -> Option<String> {
    let over = body.chars().count().saturating_sub(BODY_MAX);
    (over > 0).then(|| {
        format!("That message is {over} characters over the {BODY_MAX} limit.")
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
        // c has no replies and is solved: the author settled it.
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
        // A current one sends both, which an alias would refuse.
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
        // A clock behind the server does not read as the future.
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
}
