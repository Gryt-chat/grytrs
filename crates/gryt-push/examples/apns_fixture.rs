//! For `scripts/push-parity.mjs`: reads `{key_pem, key_id, team_id, topic, now_ms, sends: [{token,
//! env, alert, status, reply}]}` on stdin and prints what the Rust sender would send and conclude.

use std::io::Read;

use gryt_push::apns::{ApnsSender, read_reply};
use gryt_push::config::ApnsConfig;
use gryt_push::notification::{Alert, SendResult};
use serde_json::{Value, json};

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let v: Value = serde_json::from_str(&input).expect("json");
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let cfg = ApnsConfig { key_pem: s(&v, "key_pem"), key_id: s(&v, "key_id"), team_id: s(&v, "team_id"), topic: s(&v, "topic") };
    let sender = ApnsSender::new(cfg).expect("key");
    let now = v["now_ms"].as_i64().unwrap_or(0);
    for send in v["sends"].as_array().into_iter().flatten() {
        let a = &send["alert"];
        let alert = Alert { title: s(a, "title"), body: s(a, "body"), tag: s(a, "tag"), preview: a["preview"].as_str().map(String::from) };
        let req = sender.request(&s(send, "token"), &s(send, "env"), &alert, now).expect("signed");
        let status = send["status"].as_u64().map(|n| n as u16);
        let result = match read_reply(status, &s(send, "reply")) {
            SendResult::Ok => json!({ "ok": true }),
            SendResult::Failed { gone, reason } => json!({ "ok": false, "gone": gone, "reason": reason }),
        };
        let headers: serde_json::Map<String, Value> = req.headers.into_iter().map(|(k, v)| (k.to_string(), v.into())).collect();
        println!("{}", json!({ "origin": req.origin, "path": req.path, "headers": headers, "body": req.body, "result": result }));
    }
}
