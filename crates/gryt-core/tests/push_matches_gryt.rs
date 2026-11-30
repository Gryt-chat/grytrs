use gryt_core::dm_preview;
use gryt_core::notification_prefs::{parse_stored, Level};
use gryt_core::push_client::{self, new_install_id, Registration, Relay};
use gryt_core::push_rules::*;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn rows(kind: &str) -> Vec<Value> {
    include_str!("push_fixtures.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["kind"] == kind)
        .collect()
}

struct XorShift(u32);

impl rand_core::RngCore for XorShift {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for d in dest {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            *d = self.0 as u8;
        }
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn key32(v: &Value) -> [u8; 32] {
    let s = v.as_str().unwrap();
    std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
}

fn level(v: &Value) -> Level {
    Level::parse(v.as_str().unwrap()).unwrap()
}

fn preview_json(p: Option<Preview>) -> Value {
    let Some(p) = p else { return Value::Null };
    let mut v = json!({ "t": p.t, "b": p.b });
    for (k, x) in [("s", p.s), ("o", p.o), ("m", p.m)] {
        if let Some(x) = x {
            v[k] = x.into();
        }
    }
    if p.dm {
        v["d"] = 1.into();
    }
    v
}

fn state_of(v: &Value) -> PushState {
    PushState::parse(Some(&v.to_string()))
}

#[test]
fn parse_and_freshness_match_gryt() {
    for r in rows("parse") {
        assert_eq!(PushState::parse(r["raw"].as_str()).to_json(), r["out"], "{}", r["raw"]);
    }
    for r in rows("fresh") {
        let got = state_of(&r["state"]).capability_is_fresh(r["host"].as_str().unwrap(), r["now"].as_i64().unwrap());
        assert_eq!(json!(got), r["out"], "{r}");
    }
}

#[test]
fn levels_and_conversations_match_gryt() {
    let channels = |r: &Value| -> Vec<(String, Option<Level>)> {
        r["channels"].as_array().unwrap().iter().map(|c| (c["id"].as_str().unwrap().to_string(), c["defaultNotificationLevel"].as_str().and_then(Level::parse))).collect()
    };
    for kind in ["level", "muted", "loud"] {
        for r in rows(kind) {
            let prefs = parse_stored(&r["prefs"].to_string());
            let host = r["host"].as_str().unwrap();
            let got = match kind {
                "level" => json!(push_level(&prefs, host).as_str()),
                _ => {
                    let owned = channels(&r);
                    let list: Vec<(&str, Option<Level>)> = owned.iter().map(|(id, l)| (id.as_str(), *l)).collect();
                    json!(if kind == "muted" { muted_conversations(&prefs, host, &list) } else { loud_conversations(&prefs, host, &list) })
                }
            };
            assert_eq!(got, r["out"], "{kind} {r}");
        }
    }
    for r in rows("background") {
        assert_eq!(json!(is_background(r["state"].as_str().unwrap())), r["out"]);
    }
    for r in rows("step") {
        let choice = match r["choice"].as_str() {
            Some("yes") => Some(PushChoice::Yes),
            Some("no") => Some(PushChoice::No),
            _ => None,
        };
        let got = match push_step(level(&r["level"]), choice, r["osAllows"] == true, r["onScreen"] == true) {
            PushStep::Ask => "ask",
            PushStep::Register => "register",
            PushStep::Unregister => "unregister",
            PushStep::Wait => "wait",
        };
        assert_eq!(json!(got), r["out"], "{r}");
    }
}

#[test]
fn responses_taps_and_fields_match_gryt() {
    for r in rows("response") {
        assert_eq!(json!(tag_from_response(&r["response"])), r["tag"], "{r}");
        assert_eq!(json!(preview_from_response(&r["response"])), r["preview"], "{r}");
    }
    for r in rows("tap") {
        let p = &r["preview"];
        let preview = p.is_object().then(|| Preview {
            t: p["t"].as_str().unwrap().into(),
            b: p["b"].as_str().unwrap().into(),
            o: p["o"].as_str().map(String::from),
            m: p["m"].as_str().map(String::from),
            dm: p["d"].as_f64().is_some_and(|d| d != 0.0),
            ..Default::default()
        });
        let got = match tap_target(preview.as_ref()) {
            None => Value::Null,
            Some(Tap::Friends) => json!({ "pathname": "/messages", "params": { "tab": "friends" } }),
            Some(Tap::You) => json!({ "pathname": "/you" }),
            Some(Tap::Conversation { id, at }) | Some(Tap::Channel { id, at }) => {
                let path = if p["d"].as_f64().is_some_and(|d| d != 0.0) { "/messages/conversation/[id]" } else { "/channel/[id]" };
                let mut params = json!({ "id": id });
                if let Some(at) = at {
                    params["at"] = at.into();
                }
                json!({ "pathname": path, "params": params })
            }
        };
        assert_eq!(got, r["out"], "{r}");
    }
    for r in rows("fields") {
        let got = push_fields(&r["payload"]).map(|f| {
            let mut v = json!({});
            for (k, x) in [("c", f.c), ("p", f.p), ("t", f.t), ("b", f.b)] {
                if let Some(x) = x {
                    v[k] = x.into();
                }
            }
            v
        });
        assert_eq!(json!(got), r["out"], "{r}");
    }
}

#[test]
fn previews_open_as_gryt_opens_them() {
    for r in rows("open1") {
        let got = open_preview(r["blob"].as_str().unwrap(), r["tag"].as_str().unwrap(), r["key"].as_str().unwrap());
        assert_eq!(preview_json(got), r["out"], "{r}");
    }
    for r in rows("dmkey") {
        let mut rng = XorShift(r["seed"].as_u64().unwrap() as u32);
        let pair = dm_preview::generate_key_pair(&mut rng);
        assert_eq!(hex(&pair.private_key), r["privateKey"]);
        assert_eq!(hex(&pair.public_key), r["publicKey"]);
        assert_eq!(dm_preview::sign_key(&key32(&r["signKey"]), r["deviceId"].as_str().unwrap(), &pair.public_key), r["sig"]);
    }
    for r in rows("open2") {
        let got = dm_preview::open(&key32(&r["privateKey"]), r["deviceId"].as_str().unwrap(), r["blob"].as_str().unwrap());
        assert_eq!(preview_json(got.map(Into::into)), r["out"], "{r}");
    }
    for r in rows("openPush") {
        let got = state_of(&r["state"]).open_push_preview(r["tag"].as_str().unwrap(), r["blob"].as_str().unwrap());
        assert_eq!(preview_json(got), r["out"], "{r}");
    }
}

async fn fake_relay(mut stopped: tokio::sync::oneshot::Receiver<()>, replies: Vec<Value>) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut seen = Vec::new();
        let mut replies = replies.into_iter();
        loop {
            let mut socket = tokio::select! {
                accepted = listener.accept() => accepted.unwrap().0,
                _ = &mut stopped => break,
            };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let (head, body) = loop {
                let n = socket.read(&mut buf).await.unwrap();
                raw.extend_from_slice(&buf[..n]);
                let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&raw[..end]).to_string();
                let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                if raw.len() >= end + 4 + length {
                    break (head, raw[end + 4..end + 4 + length].to_vec());
                }
            };
            let mut words = head.split_whitespace();
            let (method, path) = (words.next().unwrap().to_string(), words.next().unwrap().to_string());
            let auth = head.lines().find_map(|l| l.strip_prefix("Authorization: ").map(String::from));
            let body: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
            seen.push(json!({ "method": method, "path": path, "auth": auth, "body": body }));
            match replies.next() {
                Some(Value::Object(r)) => {
                    let text = r["body"].as_str().unwrap();
                    let reply = format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", r["status"], text.len());
                    socket.write_all(reply.as_bytes()).await.unwrap();
                }
                Some(_) => {}
                None => socket.write_all(b"HTTP/1.1 500 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap(),
            }
        }
        seen
    });
    (url, task)
}

#[tokio::test]
async fn the_registration_client_matches_gryt() {
    let mut steps_checked = 0;
    for f in rows("flow") {
        let fixture_relay = f["relay"].as_str().unwrap();
        let mut rng = XorShift(f["seed"].as_u64().unwrap() as u32);
        let mut state = PushState::parse(f["initial"].as_str());
        let mut install_id: Option<String> = None;
        for s in f["steps"].as_array().unwrap() {
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let (url, server) = fake_relay(stopped, s["replies"].as_array().unwrap().clone()).await;
            let relay = Relay { url: &url, android: s["platform"] == "android", sandbox: s["dev"] == true };
            let host = s["host"].as_str().unwrap_or("");
            let device = |v: &Value| (v["deviceId"].as_str().unwrap().to_string(), key32(&v["signKey"]));
            let list = |v: &Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
            let result = match s["op"].as_str().unwrap() {
                "capabilityFor" => json!(push_client::capability_for(&mut state, &relay, host, s["token"].as_str().unwrap(), s["now"].as_i64().unwrap(), &mut rng).await),
                "previewKeyFor" => json!(state.preview_key_for(host, &mut rng)),
                "dmPreviewRegistration" => {
                    let (id, key) = device(s);
                    json!(state.dm_preview_registration(host, &id, &key, &mut rng).map(|d| json!({ "mlsDeviceId": d.mls_device_id, "dmPreviewKey": d.dm_preview_key, "dmPreviewSig": d.dm_preview_sig })))
                }
                "forgetDmPreview" => {
                    state.forget_dm_preview(host);
                    Value::Null
                }
                "forgetCapability" => json!(push_client::forget_capability(&mut state, &url, host).await),
                "hasCapability" => json!(state.has_capability(host)),
                "keyForTag" => json!(state.key_for_tag(s["tag"].as_str().unwrap())),
                "hostForTag" => json!(state.host_for_tag(s["tag"].as_str().unwrap())),
                "installId" => json!(install_id.get_or_insert_with(|| new_install_id(&mut rng))),
                "register" => {
                    let owned = s["device"].is_object().then(|| device(&s["device"]));
                    let (muted, loud) = (list(&s["muted"]), list(&s["loud"]));
                    let r = Registration {
                        access_token: s["accessToken"].as_str().unwrap(),
                        install_id: s["installId"].as_str().unwrap(),
                        muted: &muted,
                        loud: &loud,
                        everyone: s["everyone"] == true,
                        dm_text: s["dmText"] == true,
                        device: owned.as_ref().map(|(id, key)| (id.as_str(), key)),
                    };
                    json!(push_client::register(&mut state, &relay, host, s["token"].as_str().unwrap(), s["now"].as_i64().unwrap(), &r, &mut rng).await)
                }
                "unregister" => json!(push_client::unregister(&mut state, &url, host, s["accessToken"].as_str().unwrap(), s["installId"].as_str().unwrap()).await),
                op => panic!("unknown op {op}"),
            };
            drop(stop);
            let seen = server.await.unwrap();
            let want: Vec<Value> = s["requests"]
                .as_array()
                .unwrap()
                .iter()
                .map(|q| json!({ "method": q["method"], "path": q["url"].as_str().unwrap().strip_prefix(fixture_relay).unwrap(), "auth": q["auth"], "body": q["body"] }))
                .collect();
            let want_result = if s["result"] == "threw" { Value::Null } else { s["result"].clone() };
            assert_eq!(result, want_result, "result {s}");
            assert_eq!(seen, want, "requests {s}");
            assert_eq!(state.to_json(), s["state"], "state {s}");
            if !s["extension"].is_null() {
                assert_eq!(json!(state.extension_keys()), s["extension"], "extension {s}");
            }
            steps_checked += 1;
        }
    }
    assert!(steps_checked > 40);
}
