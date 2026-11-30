use gryt_core::discord_ipc::{ActivityEvent, Connection, FrameReader};
use gryt_core::rich_presence::{Board, CardType, DetectedApp};
use serde_json::{Value, json};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn event_json(e: &ActivityEvent) -> Value {
    let pid = e.pid.map(|p| if p.fract() == 0.0 { json!(p as i64) } else { json!(p) });
    json!({ "connection": e.connection, "clientId": e.client_id, "pid": pid, "activity": e.activity })
}

fn fixture_event(v: &Value) -> Value {
    let mut v = v.clone();
    if v.get("pid").is_none() {
        v["pid"] = Value::Null;
    }
    v
}

fn written(buffers: &[Vec<u8>]) -> Value {
    let mut reader = FrameReader::default();
    let mut out = Vec::new();
    for b in buffers {
        out.extend(reader.push(b).unwrap().into_iter().map(|f| json!({ "op": f.op, "body": f.body })));
    }
    Value::Array(out)
}

fn event_from(v: &Value) -> ActivityEvent {
    ActivityEvent {
        connection: v["connection"].as_u64().unwrap(),
        client_id: v["clientId"].as_str().unwrap().to_string(),
        pid: v["pid"].as_f64(),
        activity: v["activity"].as_object().cloned(),
    }
}

fn kind_of(s: &str) -> CardType {
    match s {
        "using" => CardType::Using,
        "listening" => CardType::Listening,
        _ => CardType::Playing,
    }
}

fn nulls(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), nulls(v))).collect()),
        other => other.clone(),
    }
}

fn change(c: Option<Option<gryt_core::rich_presence::RichCard>>) -> Vec<Value> {
    c.map(|card| serde_json::to_value(card).unwrap()).into_iter().collect()
}

#[test]
fn connections_match_gryt() {
    let mut n = 0;
    for (case, line) in include_str!("rich_presence_fixtures.jsonl").lines().enumerate() {
        let f: Value = serde_json::from_str(line).unwrap();
        if f["kind"] != "conn" {
            continue;
        }
        let mut c = Connection::new(1);
        for (i, chunk) in f["chunks"].as_array().unwrap().iter().enumerate() {
            let want = &f["expect"][i];
            let step = c.feed(&unhex(chunk.as_str().unwrap()));
            assert_eq!(written(&step.writes), want["writes"], "writes, case {case} chunk {i}");
            assert_eq!(step.end, want["end"], "end, case {case} chunk {i}");
            let events: Vec<Value> = step.events.iter().map(event_json).collect();
            let wanted: Vec<Value> = want["events"].as_array().unwrap().iter().map(fixture_event).collect();
            assert_eq!(events, wanted, "events, case {case} chunk {i}");
            if i + 1 == f["expect"].as_array().unwrap().len() {
                break;
            }
        }
        let finish: Vec<Value> = c.finish().iter().map(event_json).collect();
        let wanted: Vec<Value> = f["finish"].as_array().unwrap().iter().map(fixture_event).collect();
        assert_eq!(finish, wanted, "finish, case {case}");
        n += 1;
    }
    assert_eq!(n, 100);
}

#[test]
fn boards_match_gryt() {
    let mut n = 0;
    for (case, line) in include_str!("rich_presence_fixtures.jsonl").lines().enumerate() {
        let f: Value = serde_json::from_str(line).unwrap();
        if f["kind"] != "board" {
            continue;
        }
        let mut now = 1_700_000_000_000i64;
        let mut board = Board::new(|id| match id {
            "111" => Some("Known Game".to_string()),
            "222" => Some("Other Game".to_string()),
            _ => None,
        });
        for (i, step) in f["steps"].as_array().unwrap().iter().enumerate() {
            let mut changes = Vec::new();
            match step["op"].as_str().unwrap() {
                "update" => changes.extend(change(board.update(&event_from(&step["event"]), now))),
                "advance" => {
                    let target = now + step["ms"].as_i64().unwrap();
                    while let Some(at) = board.deadline().filter(|at| *at <= target) {
                        now = at;
                        changes.extend(change(board.tick(now)));
                    }
                    now = target;
                }
                "hidden" => {
                    let ids: Vec<String> = step["ids"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
                    changes.extend(change(board.set_hidden(&ids, now)));
                }
                "detected" => {
                    let apps = step["apps"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|a| DetectedApp {
                            app_id: a["appId"].as_str().unwrap().to_string(),
                            since: a["since"].as_i64().unwrap(),
                            name: a["name"].as_str().map(String::from),
                            kind: a["type"].as_str().map(kind_of),
                            details: a["details"].as_str().map(String::from),
                            state: a["state"].as_str().map(String::from),
                        })
                        .collect();
                    changes.extend(change(board.set_detected(apps, now)));
                }
                _ => changes.extend(change(board.reset(now))),
            }
            assert_eq!(Value::Array(changes), step["changes"], "changes, case {case} step {i}");
            assert_eq!(serde_json::to_value(board.current()).unwrap(), step["current"], "current, case {case} step {i}");
        }
        let log: Vec<Value> = board
            .log()
            .iter()
            .map(|e| json!({ "at": e.at, "appId": e.app_id, "name": e.name, "text": e.text }))
            .collect();
        assert_eq!(Value::Array(log), nulls(&f["log"]), "log, case {case}");
        let seen: Vec<Value> = board.seen().iter().map(|s| json!({ "id": s.id, "name": s.name })).collect();
        assert_eq!(Value::Array(seen), f["seen"], "seen, case {case}");
        let mut live: Vec<String> = board.live_app_ids().into_iter().collect();
        live.sort();
        assert_eq!(json!(live), f["live"], "live, case {case}");
        n += 1;
    }
    assert_eq!(n, 100);
}
