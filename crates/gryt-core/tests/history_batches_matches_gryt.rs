use gryt_core::dm_archive::{history_batches, Content, HistoryEntry};
use serde_json::{json, Map, Value};

fn expand(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(expand).collect()),
        Value::Object(o) => match (o.get("$repeat").and_then(Value::as_str), o.get("times").and_then(Value::as_u64)) {
            (Some(s), Some(n)) => json!(s.repeat(n as usize)),
            _ => Value::Object(o.iter().map(|(k, x)| (k.clone(), expand(x))).collect::<Map<_, _>>()),
        },
        other => other.clone(),
    }
}

fn entry(v: &Value) -> HistoryEntry {
    let text = |k: &str| v[k].as_str().unwrap().to_string();
    HistoryEntry {
        id: text("id"),
        sender_id: text("senderId"),
        sent_at: v["sentAt"].as_i64().unwrap(),
        text: text("text"),
        reply_to: v.get("replyTo").map(|r| r.as_str().unwrap().to_string()),
        attachments: v.get("attachments").map(|a| a.as_object().unwrap().clone()),
        reactions: v.get("reactions").map_or_else(Vec::new, |rs| {
            rs.as_array().unwrap().iter().map(|r| (r["emoji"].as_str().unwrap().to_string(), r["users"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect())).collect()
        }),
    }
}

#[test]
fn drops_and_splits_the_way_gryt_does() {
    let fixtures: Value = serde_json::from_str(include_str!("history_batches_fixtures.json")).unwrap();
    for (name, case) in fixtures.as_object().unwrap() {
        let entries: Vec<HistoryEntry> = expand(&case["entries"]).as_array().unwrap().iter().map(entry).collect();
        let mut n = 0;
        let got: Vec<Value> = history_batches(entries, || {
            n += 1;
            format!("b{n}")
        })
        .into_iter()
        .map(|c| {
            let Content::History { id, entries } = c else { panic!("not history") };
            json!({ "id": id, "entries": entries.iter().map(|e| e.id.clone()).collect::<Vec<_>>() })
        })
        .collect();
        assert_eq!(Value::Array(got), case["batches"], "{name}");
    }
}
