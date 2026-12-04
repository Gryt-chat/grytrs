use gryt_core::forum::{self, Filter, FILTERS};
use gryt_core::protocol::iso_to_ms;
use gryt_core::session::Command;
use gryt_session::state::{Forum, ServerState};
use serde_json::{json, Value};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn is_forum(st: &ServerState, id: &str) -> bool {
    st.channels.iter().any(|c| c.id == id && c.layout.as_deref() == Some("forum"))
}

// A forum's topics come instead of its history; a new forum starts with the filters cleared.
pub fn joined(st: &mut ServerState, before: Option<&str>, id: &str, commands: &UnboundedSender<Command>) {
    if !is_forum(st, id) {
        return;
    }
    if before != Some(id) {
        st.forum = Forum::default();
    }
    st.forum.loading = st.forum.topics.is_empty();
    let _ = commands.send(Command::FetchTopics { conversation_id: id.to_string() });
}

fn key(f: Filter) -> String {
    f.label().to_lowercase()
}

// Older than a week shows the day, as the phone app's relativeTime does.
fn when(iso: Option<&str>, now: i64) -> Option<String> {
    let iso = iso?;
    forum::relative_time(iso_to_ms(iso)?, now).or_else(|| {
        let (m, d) = (iso.get(5..7)?.parse::<usize>().ok()?, iso.get(8..10)?.parse::<u32>().ok()?);
        Some(format!("{} {d}", MONTHS.get(m.checked_sub(1)?)?))
    })
}

pub fn view(st: &ServerState) -> Value {
    let f = &st.forum;
    let me = st.me.as_str();
    let now = crate::now_ms();
    let filters: Vec<Value> = FILTERS.iter().map(|&k| json!({ "key": key(k), "label": k.label(), "count": forum::count(&f.topics, k, me), "on": k == f.filter })).collect();
    let topics: Vec<Value> = forum::shown(&f.topics, f.filter, me, &f.picked).into_iter().map(|t| {
        let titled = t.title.as_deref().is_some_and(|s| !s.is_empty());
        let by = t.creator_nickname.as_deref().filter(|n| !n.is_empty()).unwrap_or("Someone");
        json!({
            "thread_id": t.thread_id, "root_message_id": t.root_message_id, "conversation_id": t.conversation_id, "created_by": t.author(),
            "title": forum::row_title(t), "preview": t.preview.as_deref().filter(|p| titled && !p.is_empty()),
            "status": t.status, "tags": t.tags, "answer_message_id": t.answer_message_id, "reply_count": t.reply_count, "by": by, "line": forum::row_line(t), "when": when(t.last_message_at.as_deref(), now),
        })
    }).collect();
    json!({ "type": "forum", "conversation_id": st.open, "loading": f.loading, "empty": f.topics.is_empty(), "filters": filters, "picked": f.picked, "topics": topics, "creating": f.creating, "error": f.error })
}

pub fn handle(commands: &UnboundedSender<Command>, state: &Mutex<ServerState>, command: &Value) -> Option<Value> {
    let mut st = state.lock().expect("state");
    let strings = |v: &Value| v.as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
    match command["type"].as_str() {
        Some("forum_filter") => {
            if let Some(f) = command["filter"].as_str().and_then(|k| FILTERS.into_iter().find(|f| key(*f) == k)) {
                st.forum.filter = f;
            }
            if let Some(tags) = strings(&command["tags"]) {
                st.forum.picked = tags;
            }
        }
        _ => {
            let (Some(id), title, text) = (st.open.clone(), command["title"].as_str().unwrap_or_default().trim(), command["text"].as_str().unwrap_or_default().trim()) else {
                return Some(json!({ "type": "error", "message": "forum_create needs an open forum" }));
            };
            st.forum.error = forum::too_long(text).or_else(|| (title.is_empty() || text.is_empty()).then(|| "Add a title and a first message.".to_string()));
            if st.forum.error.is_none() && !st.forum.creating {
                st.forum.creating = true;
                let tag_ids = strings(&command["tag_ids"]).unwrap_or_default();
                let _ = commands.send(Command::CreateTopic { conversation_id: id, title: title.to_string(), text: text.to_string(), tag_ids });
            }
        }
    }
    Some(view(&st))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_filters_and_counts_and_dates_old_topics() {
        let topic = |id: &str, status: &str, replies: usize, at: &str| serde_json::from_value::<forum::Topic>(json!({ "thread_id": id, "status": status, "reply_count": replies, "created_by": "me", "title": "T", "preview": "P", "last_message_at": at })).unwrap();
        let mut st = ServerState { me: "me".into(), ..Default::default() };
        st.forum.topics = vec![topic("a", "open", 0, "2020-03-05T10:00:00Z"), topic("b", "closed", 2, "2020-03-05T10:00:00Z")];
        let v = view(&st);
        assert_eq!(v["filters"][0], json!({ "key": "all", "label": "All", "count": 1, "on": true }));
        assert_eq!(v["filters"][3]["count"], 1);
        assert_eq!(v["topics"][0]["when"], "Mar 5");
        assert_eq!(v["topics"][0]["preview"], "P");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let state = Mutex::new(st);
        let closed = handle(&tx, &state, &json!({ "type": "forum_filter", "filter": "closed" })).unwrap();
        assert_eq!(closed["topics"][0]["thread_id"], "b");
        let refused = handle(&tx, &state, &json!({ "type": "forum_create", "title": " ", "text": "hi" })).unwrap();
        assert_eq!(refused["type"], "error");
        state.lock().unwrap().open = Some("f".into());
        assert_eq!(handle(&tx, &state, &json!({ "type": "forum_create", "title": " ", "text": "hi" })).unwrap()["error"], "Add a title and a first message.");
        assert_eq!(handle(&tx, &state, &json!({ "type": "forum_create", "title": "Q", "text": "hi" })).unwrap()["creating"], true);
    }
}
