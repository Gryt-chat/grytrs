use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::http::{Client, State};

// A room's session starts with its first member and ends once it is empty; held reconnects still count as in it.
pub(crate) fn starts(state: &State, clients: &HashMap<String, Client>) -> HashMap<String, i64> {
    let mut busy: HashSet<String> = clients.values().filter(|c| c.voice.has_joined_channel).map(|c| c.voice.voice_channel_id.clone()).collect();
    busy.extend(state.stash.lock().unwrap().values().map(|s| s.voice_channel_id().to_string()));
    busy.extend(crate::discord::voice_participants::all().into_iter().map(|p| p.channel_id));
    busy.remove("");
    let now = crate::time::now_ms();
    let mut since = state.voice_since.lock().unwrap();
    since.retain(|room, _| busy.contains(room));
    for room in busy {
        since.entry(room).or_insert(now);
    }
    since.clone()
}

pub(crate) fn elapsed(starts: &HashMap<String, i64>, room: &str, now: i64) -> Option<i64> {
    starts.get(room).map(|t| (now - t).max(0))
}

pub(crate) fn stamp(list: &mut Map<String, Value>, starts: &HashMap<String, i64>) {
    let now = crate::time::now_ms();
    for record in list.values_mut() {
        if let Some(ms) = elapsed(starts, record["voiceChannelId"].as_str().unwrap_or(""), now) {
            record["voiceSessionMs"] = ms.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn only_members_of_a_running_room_get_its_time() {
        let starts = [("lounge".to_string(), 1_000)].into();
        let mut list = json!({ "a": { "voiceChannelId": "lounge" }, "b": { "voiceChannelId": "" }, "c": { "voiceChannelId": "other" } });
        super::stamp(list.as_object_mut().unwrap(), &starts);
        assert!(list["a"]["voiceSessionMs"].as_i64().unwrap() > 0);
        assert!(list["b"].get("voiceSessionMs").is_none());
        assert!(list["c"].get("voiceSessionMs").is_none());
    }

    #[test]
    fn a_start_in_the_future_reads_as_zero() {
        assert_eq!(super::elapsed(&[("r".to_string(), 5_000)].into(), "r", 4_000), Some(0));
        assert_eq!(super::elapsed(&[("r".to_string(), 5_000)].into(), "x", 4_000), None);
    }
}
