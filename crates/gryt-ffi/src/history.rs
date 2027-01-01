use gryt_core::protocol::PageOf;
use gryt_core::session::Command;
use gryt_session::state::ServerState;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

pub const PAGE: u32 = 50;
const OPEN_TIMEOUT_MS: i64 = 8_000;

// A new channel starts with no window and nothing held, so its first page is the newest.
pub fn opened(st: &mut ServerState) {
    st.messages.clear();
    st.present = None;
    (st.exhausted, st.loading_older, st.loading_newer, st.opening_at) = (false, false, false, None);
}

// What a jump to an old message came to, as TS openAt answers it.
pub fn open_at(st: &ServerState, asked: Option<String>, page: &PageOf, gone: bool) -> Option<Value> {
    let id = asked?;
    let result = match &page.around {
        Some(around) if *around == id => if gone { "missing" } else { "window" },
        None if page.before.is_none() && page.after.is_none() && st.opening_at.is_none() => "unsupported",
        _ => return None,
    };
    Some(json!({ "message_id": id, "result": result }))
}

pub fn expire(st: &mut ServerState, now: i64) -> Option<Value> {
    let (id, until) = st.opening_at.clone()?;
    if now < until {
        return None;
    }
    st.opening_at = None;
    Some(json!({ "type": "open_at", "message_id": id, "result": "unsupported" }))
}

pub fn command(st: &mut ServerState, commands: &UnboundedSender<Command>, command: &Value, now: i64) -> Option<Value> {
    let kind = command["type"].as_str().unwrap_or_default();
    let Some(conversation_id) = command["conversation_id"].as_str().filter(|id| st.open.as_deref() == Some(*id)).map(str::to_string) else {
        return Some(json!({ "type": "error", "message": format!("{kind} needs the open conversation_id") }));
    };
    let send = match kind {
        "history_older" if !st.loading_older && !st.exhausted => gryt_core::chat_view::older_cursor(&st.messages, false, false).map(|(before, before_id)| {
            st.loading_older = true;
            Command::FetchBefore { conversation_id, limit: PAGE, before, before_id: Some(before_id) }
        }),
        "history_newer" if !st.loading_newer && st.present.is_some() => st.messages.last().and_then(|m| m.fetch_cursor()).map(|after| {
            st.loading_newer = true;
            Command::FetchAfter { conversation_id, limit: PAGE, after }
        }),
        "history_around" => command["message_id"].as_str().map(|around| {
            st.opening_at = Some((around.to_string(), now + OPEN_TIMEOUT_MS));
            Command::FetchAround { conversation_id, limit: PAGE, around: around.to_string() }
        }),
        "history_present" => st.present.take().map(|(run, exhausted)| {
            (st.messages, st.exhausted, st.loading_older, st.loading_newer) = (run, exhausted, false, false);
            Command::FetchHistory { conversation_id, limit: PAGE }
        }),
        _ => None,
    };
    if let Some(c) = send {
        let _ = commands.send(c);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::protocol::Message;

    fn msg(id: &str, at: i64) -> Message {
        serde_json::from_value(json!({ "message_id": id, "conversation_id": "c", "created_at": at, "text": id })).expect("message")
    }

    #[test]
    fn a_jump_opens_a_window_and_present_closes_it() {
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        st.messages = (90..100).map(|i| msg(&format!("m{i}"), i)).collect();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        command(&mut st, &tx, &json!({ "type": "history_around", "conversation_id": "c", "message_id": "m10" }), 0);
        assert!(matches!(rx.try_recv(), Ok(Command::FetchAround { .. })));
        let page = PageOf { around: Some("m10".into()), anchor_found: true, has_newer: true, has_more: Some(true), ..Default::default() };
        let asked = st.opening_at.as_ref().map(|(id, _)| id.clone());
        let gone = st.apply_history((5..15).map(|i| msg(&format!("m{i}"), i)).collect(), &page, PAGE as usize);
        assert_eq!(open_at(&st, asked, &page, gone).unwrap()["result"], "window");
        assert!(st.present.is_some() && st.messages[0].message_id == "m5");
        command(&mut st, &tx, &json!({ "type": "history_newer", "conversation_id": "c" }), 0);
        assert!(matches!(rx.try_recv(), Ok(Command::FetchAfter { .. })));
        command(&mut st, &tx, &json!({ "type": "history_present", "conversation_id": "c" }), 0);
        assert!(st.present.is_none() && st.messages[0].message_id == "m90");
        assert!(matches!(rx.try_recv(), Ok(Command::FetchHistory { .. })));
    }

    #[test]
    fn a_jump_nobody_answers_gives_up() {
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        command(&mut st, &tx, &json!({ "type": "history_around", "conversation_id": "c", "message_id": "m1" }), 0);
        assert!(expire(&mut st, 7_999).is_none());
        assert_eq!(expire(&mut st, 8_000).unwrap()["result"], "unsupported");
    }
}
