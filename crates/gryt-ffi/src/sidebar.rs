use std::collections::{BTreeSet, HashSet};

use gryt_core::session::Event;
use gryt_core::sidebar::{flatten, folder_rollup, Item, Kind, Row};
use gryt_core::voice_seats::{seats, still_connecting};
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

// A server without a sidebar of its own lists its channels.
pub fn items(st: &ServerState) -> Vec<Item> {
    if !st.sidebar.is_empty() {
        return st.sidebar.clone();
    }
    st.channels.iter().map(|c| Item { id: c.id.clone(), kind: Kind::Channel, position: None, channel_id: Some(c.id.clone()), spacer_height: None, label: None, parent_item_id: None }).collect()
}

pub fn json(st: &ServerState, hidden: Option<&BTreeSet<String>>, carried: &dyn Fn(&str) -> bool) -> Value {
    let count = |counts: &std::collections::HashMap<String, usize>, id: &str| counts.get(id).copied().unwrap_or(0);
    let (unread, mentions) = (|c: &str| count(&st.unread, c), |c: &str| count(&st.mentions, c));
    let from_channels = st.sidebar.is_empty();
    let items = items(st);
    let rollup = folder_rollup(&items, st.open.as_deref(), &unread, &|_| 0, &mentions, &|_| false);
    let rows: Vec<Row> = if from_channels { items.into_iter().map(|item| Row { item, depth: 0 }).collect() } else { flatten(&items, &[], !st.can("manage_channels")) };
    let rows: Vec<Row> = rows.into_iter().filter(|r| hidden.is_none_or(|h| !h.contains(&r.item.id))).collect();
    let rows: Vec<Value> = rows
        .iter()
        .enumerate()
        .filter_map(|(at, Row { item, depth })| {
            let mut row = json!({ "id": item.id, "kind": kind(item.kind), "depth": depth, "parent": item.parent_item_id, "label": item.label, "spacer_height": item.spacer_height });
            if !from_channels && can_move(st) {
                let beside = |r: &Row| r.depth == *depth && r.item.parent_item_id == item.parent_item_id;
                (row["up"], row["down"]) = (json!(rows[..at].iter().any(beside)), json!(rows[at + 1..].iter().any(beside)));
            }
            match item.kind {
                Kind::Channel => {
                    let id = item.channel_id.as_deref().unwrap_or(&item.id);
                    let channel = st.channels.iter().find(|c| c.id == id)?;
                    let voice: Vec<Value> = seats(&st.roster, id)
                        .into_iter()
                        .map(|s| json!({ "user": s.user, "name": s.name, "muted": s.muted, "deafened": s.deafened, "afk": s.afk, "camera": s.camera, "shares": s.shares, "connecting": still_connecting(&s, carried) }))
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
        "hide_muted": hidden.is_some(),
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
    fn hidden_rows_are_left_out_and_a_mention_brings_one_back() {
        let store = crate::test_store::Memory::default();
        let mut st = with_channels(&[("a", "text"), ("b", "text")]);
        let shown = |st: &ServerState| {
            let out = json(st, crate::notify::hidden_rows(Some(&store), "h", st).as_ref(), &|_| false);
            (out["hide_muted"].clone(), out["rows"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect::<Vec<_>>())
        };
        crate::notify::set(Some(&store), &json!({ "host": "h", "conversation_id": "b", "level": "none" }));
        assert_eq!(shown(&st), (json!(false), vec!["a".into(), "b".into()]));
        crate::notify::set_hide_muted(Some(&store), "h", true);
        assert_eq!(shown(&st), (json!(true), vec!["a".into()]));
        st.mentions.insert("b".into(), 1);
        assert_eq!(shown(&st).1, ["a", "b"]);
        st.mentions.clear();
        crate::notify::set(Some(&store), &json!({ "host": "h", "level": "none" }));
        assert!(shown(&st).1.is_empty());
        st.sidebar = vec![item("a", Kind::Channel, None, 0), item("f", Kind::Folder, None, 1), item("b", Kind::Channel, Some("f"), 2)];
        assert!(shown(&st).1.is_empty(), "a folder with nothing left goes too");
    }
    #[test]
    fn moving_requires_permission_and_keeps_other_children() {
        let mut st = ServerState::default();
        st.sidebar = vec![item("a", Kind::Channel, None, 0), item("f", Kind::Folder, None, 1), item("b", Kind::Channel, Some("f"), 2)];
        let command = json!({"type":"folder_move", "id":"a", "parent":"f"});
        assert!(edit(&st, &command).is_none());
        st.is_owner = true;
        assert!(edit(&st, &json!({"type":"folder_move", "id":"a", "parent":"b"})).is_none());
        let Some(gryt_core::session::Command::SidebarReorder(order)) = edit(&st, &command) else { panic!() };
        assert_eq!(order.len(), 3);
        assert_eq!(order[1], json!({"itemId":"b", "parentItemId":"f"}));
        assert_eq!(order[2], json!({"itemId":"a", "parentItemId":"f"}));
    }

    #[test]
    fn a_row_moves_past_a_whole_folder_and_only_where_it_can() {
        let mut st = with_channels(&[("a", "text"), ("b", "text"), ("c", "text")]);
        st.sidebar = vec![item("a", Kind::Channel, None, 0), item("f", Kind::Folder, None, 1), item("b", Kind::Channel, Some("f"), 2), item("c", Kind::Channel, None, 3)];
        assert_eq!(json(&st, None, &|_| false)["rows"][0]["down"], Value::Null);
        st.is_owner = true;
        let moves: Vec<_> = json(&st, None, &|_| false)["rows"].as_array().unwrap().iter().map(|r| (r["up"] == true, r["down"] == true)).collect();
        assert_eq!(moves, [(false, true), (true, true), (false, false), (true, false)]);
        let moved = |id: &str, up: bool| edit(&st, &json!({"type":"sidebar_move", "id":id, "up":up})).map(|c| match c {
            gryt_core::session::Command::SidebarReorder(order) => order.iter().map(|e| e["itemId"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" "),
            _ => panic!(),
        });
        assert_eq!((moved("a", false).as_deref(), moved("c", true).as_deref()), (Some("f b a c"), Some("a c f b")));
        assert_eq!((moved("a", true), moved("b", false)), (None, None));
    }

    #[test]
    fn folders_carry_what_they_hold_and_voice_channels_who_is_in_them() {
        let mut st = with_channels(&[("general", "text"), ("lounge", "voice"), ("news", "text")]);
        st.sidebar = vec![item("general", Kind::Channel, None, 0), item("f", Kind::Folder, None, 1), item("lounge", Kind::Channel, Some("f"), 0), item("news", Kind::Channel, Some("f"), 1), item("gone", Kind::Channel, None, 2)];
        st.unread.insert("news".into(), 3);
        st.mentions.insert("news".into(), 1);
        st.unread.insert("general".into(), 2);
        st.roster = vec![
            ("c1".into(), json!({ "serverUserId": "a", "nickname": "Kari", "voiceChannelId": "lounge", "hasJoinedChannel": true, "isMuted": true })),
            ("c2".into(), json!({ "serverUserId": "a", "nickname": "Kari", "voiceChannelId": "lounge", "hasJoinedChannel": true })),
            ("c3".into(), json!({ "serverUserId": "b", "nickname": "Per" })),
        ];
        let out = json(&st, None, &|_| false);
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
        let out = json(&st, None, &|_| false);
        assert_eq!(out["rows"].as_array().unwrap().iter().map(|r| r["channel"]["name"].as_str().unwrap()).collect::<Vec<_>>(), ["GENERAL", "LOUNGE"]);
    }

    #[test]
    fn a_seat_stops_connecting_once_its_audio_arrives() {
        let mut st = with_channels(&[("lounge", "voice")]);
        st.roster = vec![
            ("c1".into(), json!({ "serverUserId": "a", "nickname": "Kari", "voiceChannelId": "lounge", "hasJoinedChannel": true, "isConnectedToVoice": false })),
            ("c2".into(), json!({ "serverUserId": "b", "nickname": "Per", "voiceChannelId": "lounge", "hasJoinedChannel": true, "isConnectedToVoice": false })),
        ];
        let connecting = |out: Value| out["rows"][0]["channel"]["voice"].as_array().unwrap().iter().map(|s| s["connecting"] == true).collect::<Vec<_>>();
        assert_eq!(connecting(json(&st, None, &|_| false)), [true, true]);
        assert_eq!(connecting(json(&st, None, &|u| u == "a")), [false, true]);
    }
}

pub fn can_move(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && st.can("manage_sidebar"))
}

pub fn can_manage(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && st.can("manage_channels"))
}

pub fn edit(st: &ServerState, command: &Value) -> Option<gryt_core::session::Command> {
    use gryt_core::{session::Command, sidebar};
    if !can_move(st) { return None; }
    let items = &st.sidebar;
    let folder = |id: &str| items.iter().find(|i| i.id == id && i.kind == Kind::Folder);
    match command["type"].as_str()? {
        "folder_save" => {
            let id = command["id"].as_str()?;
            let label = command["label"].as_str()?.trim();
            if label.is_empty() || label.chars().count() > 80 { return None; }
            let position = if command["new"] == true {
                if !id.starts_with("sb_fold_") || items.iter().any(|i| i.id == id) { return None; }
                sidebar::place_new_channel(items, &Default::default()).position
            } else {
                folder(id)?.position?
            };
            Some(Command::SaveSidebarItem { item_id: id.into(), kind: "folder".into(), position, label: Some(label.into()), spacer_height: None })
        }
        "folder_move" => {
            let id = command["id"].as_str()?;
            let parent = command.get("parent")?;
            let parent = if parent.is_null() { None } else { Some(folder(parent.as_str()?)?.id.as_str()) };
            let mut order: Vec<_> = flatten(items, &[], false).into_iter().map(|r| r.item).collect();
            let index = order.iter().position(|i| i.kind == Kind::Channel && i.id == id)?;
            let moved = order.remove(index);
            let target = match parent {
                None => order.len(),
                Some(p) => order.iter().rposition(|i| i.id == p || i.parent_item_id.as_deref() == Some(p))? + 1,
            };
            order.insert(target, moved);
            let payload = sidebar::reorder_payload(&order, items, id, parent).into_iter()
                .map(|e| json!({"itemId": e.item_id, "parentItemId": e.parent_item_id})).collect();
            Some(Command::SidebarReorder(payload))
        }
        "sidebar_move" => {
            let id = command["id"].as_str()?;
            let order = sidebar::move_among_drawn(&flatten(items, &[], false), id, command["up"].as_bool()?)?;
            let payload = sidebar::reorder_payload(&order, items, id, sidebar::folder_of(items, id).as_deref()).into_iter()
                .map(|e| json!({"itemId": e.item_id, "parentItemId": e.parent_item_id})).collect();
            Some(Command::SidebarReorder(payload))
        }
        _ => None,
    }
}
