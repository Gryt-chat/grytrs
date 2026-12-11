use std::collections::HashSet;

use gryt_core::session::Event;
use gryt_core::sidebar::{flatten, folder_rollup, Item, Kind, Row};
use gryt_core::voice_seats::seats;
use gryt_session::state::ServerState;
use serde_json::{json, Value};

pub fn changes(event: &Event) -> bool {
    matches!(
        event,
        Event::Sidebar(_) | Event::Channels(_) | Event::Members(_) | Event::Roster(_) | Event::Message(_) | Event::ReadList { .. } | Event::MentionCounts(..) | Event::MentionNew(..)
    )
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Channel => "channel",
        Kind::Separator => "separator",
        Kind::Spacer => "spacer",
        Kind::Folder => "folder",
    }
}

pub fn json(st: &ServerState) -> Value {
    let count = |counts: &std::collections::HashMap<String, usize>, id: &str| counts.get(id).copied().unwrap_or(0);
    let (unread, mentions) = (|c: &str| count(&st.unread, c), |c: &str| count(&st.mentions, c));
    let from_channels = st.sidebar.is_empty();
    let items: Vec<Item> = if from_channels {
        st.channels.iter().map(|c| Item { id: c.id.clone(), kind: Kind::Channel, position: None, channel_id: Some(c.id.clone()), spacer_height: None, label: None, parent_item_id: None }).collect()
    } else {
        st.sidebar.clone()
    };
    let rollup = folder_rollup(&items, st.open.as_deref(), &unread, &|_| 0, &mentions, &|_| false);
    let rows: Vec<Row> = if from_channels { items.into_iter().map(|item| Row { item, depth: 0 }).collect() } else { flatten(&items, &[], !st.can("manage_channels")) };
    let rows: Vec<Value> = rows
        .iter()
        .filter_map(|Row { item, depth }| {
            let mut row = json!({ "id": item.id, "kind": kind(item.kind), "depth": depth, "label": item.label, "spacer_height": item.spacer_height });
            match item.kind {
                Kind::Channel => {
                    let id = item.channel_id.as_deref().unwrap_or(&item.id);
                    let channel = st.channels.iter().find(|c| c.id == id)?;
                    let voice: Vec<Value> = seats(&st.roster, id)
                        .into_iter()
                        .map(|s| json!({ "user": s.user, "name": s.name, "muted": s.muted, "deafened": s.deafened, "afk": s.afk, "camera": s.camera, "shares": s.shares, "connecting": s.connecting }))
                        .collect();
                    row["channel"] = json!({ "id": id, "name": channel.name, "kind": channel.kind, "unread": unread(id), "mentions": mentions(id), "voice": voice });
                }
                Kind::Folder => {
                    let inside = rollup.iter().find(|(f, _)| *f == item.id).map(|(_, r)| r.clone()).unwrap_or_default();
                    row["folder"] = json!({ "children": inside.children, "unread": inside.unread, "mentions": inside.mentions, "holds_selected": inside.holds_selected });
                }
                Kind::Separator | Kind::Spacer => {}
            }
            Some(row)
        })
        .collect();
    let in_voice: HashSet<&str> = st
        .roster
        .iter()
        .filter(|(_, c)| c.get("voiceChannelId").and_then(Value::as_str).is_some_and(|v| !v.is_empty()))
        .map(|(id, c)| c.get("serverUserId").and_then(Value::as_str).filter(|u| !u.is_empty()).unwrap_or(id))
        .collect();
    json!({
        "type": "sidebar",
        "rows": rows,
        "unread": st.unread.values().sum::<usize>(),
        "mentions": st.mentions.values().sum::<usize>(),
        "online": st.members.iter().filter(|m| m.presence != "offline").count(),
        "in_voice": in_voice.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_channels(list: &[(&str, &str)]) -> ServerState {
        let mut st = ServerState::default();
        st.apply_channels(list.iter().map(|(id, kind)| serde_json::from_value(json!({ "id": id, "name": id.to_uppercase(), "type": kind })).unwrap()).collect());
        st
    }

    fn item(id: &str, kind: Kind, parent: Option<&str>, position: i64) -> Item {
        let channel_id = (kind == Kind::Channel).then(|| id.to_string());
        Item { id: id.into(), kind, position: Some(position), channel_id, spacer_height: None, label: None, parent_item_id: parent.map(String::from) }
    }

    #[test]
    fn folders_carry_what_they_hold_and_voice_channels_who_is_in_them() {
        let mut st = with_channels(&[("general", "text"), ("lounge", "voice"), ("news", "text")]);
        st.sidebar = vec![item("general", Kind::Channel, None, 0), item("f", Kind::Folder, None, 1), item("lounge", Kind::Channel, Some("f"), 0), item("news", Kind::Channel, Some("f"), 1), item("gone", Kind::Channel, None, 2)];
        st.unread.insert("news".into(), 3);
        st.mentions.insert("news".into(), 1);
        st.unread.insert("general".into(), 2);
        st.roster = vec![
            ("c1".into(), json!({ "serverUserId": "a", "nickname": "Kari", "voiceChannelId": "lounge", "isMuted": true })),
            ("c2".into(), json!({ "serverUserId": "a", "nickname": "Kari", "voiceChannelId": "lounge" })),
            ("c3".into(), json!({ "serverUserId": "b", "nickname": "Per" })),
        ];
        let out = json(&st);
        let rows = out["rows"].as_array().unwrap();
        assert_eq!(rows.iter().map(|r| r["id"].as_str().unwrap()).collect::<Vec<_>>(), ["general", "f", "lounge", "news"]);
        assert_eq!(rows[1]["folder"], json!({ "children": 2, "unread": 3, "mentions": 1, "holds_selected": false }));
        assert_eq!(rows[2]["depth"], 1);
        assert_eq!(rows[2]["channel"]["voice"][0]["muted"], true);
        assert_eq!(rows[2]["channel"]["voice"].as_array().unwrap().len(), 2);
        assert_eq!(rows[3]["channel"]["unread"], 3);
        assert_eq!((out["unread"].as_u64(), out["mentions"].as_u64(), out["in_voice"].as_u64()), (Some(5), Some(1), Some(1)));
    }

    #[test]
    fn without_a_sidebar_the_channels_are_the_rows() {
        let st = with_channels(&[("general", "text"), ("lounge", "voice")]);
        let out = json(&st);
        assert_eq!(out["rows"].as_array().unwrap().iter().map(|r| r["channel"]["name"].as_str().unwrap()).collect::<Vec<_>>(), ["GENERAL", "LOUNGE"]);
    }
}
