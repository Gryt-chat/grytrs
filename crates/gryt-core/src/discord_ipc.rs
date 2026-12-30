use serde_json::{Map, Value, json};

pub const OP_HANDSHAKE: i32 = 0;
pub const OP_FRAME: i32 = 1;
pub const OP_CLOSE: i32 = 2;
pub const OP_PING: i32 = 3;
pub const OP_PONG: i32 = 4;

pub const MAX_FRAME_BYTES: usize = 64 * 1024;
pub const SLOT_NAME_PREFIX: &str = "discord-ipc-";

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub op: i32,
    pub body: Value,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BadFrame;

pub fn encode_frame(op: i32, body: &Value) -> Vec<u8> {
    let json = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as i32).to_le_bytes());
    out.extend_from_slice(&json);
    out
}

#[derive(Default)]
pub struct FrameReader {
    buffered: Vec<u8>,
}

impl FrameReader {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Frame>, BadFrame> {
        self.buffered.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while self.buffered.len() >= 8 {
            let op = i32::from_le_bytes(self.buffered[0..4].try_into().expect("four bytes"));
            let size = i32::from_le_bytes(self.buffered[4..8].try_into().expect("four bytes"));
            if !(OP_HANDSHAKE..=OP_PONG).contains(&op) || size < 0 || size as usize > MAX_FRAME_BYTES {
                return Err(BadFrame);
            }
            let size = size as usize;
            if self.buffered.len() < 8 + size {
                break;
            }
            let body = serde_json::from_slice(&self.buffered[8..8 + size]).map_err(|_| BadFrame)?;
            self.buffered.drain(..8 + size);
            frames.push(Frame { op, body });
        }
        Ok(frames)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActivityEvent {
    pub connection: u64,
    pub client_id: String,
    pub pid: Option<f64>,
    pub activity: Option<Map<String, Value>>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Step {
    pub writes: Vec<Vec<u8>>,
    pub end: bool,
    pub events: Vec<ActivityEvent>,
}

pub struct Connection {
    id: u64,
    reader: FrameReader,
    client_id: String,
    last_pid: Option<f64>,
    had_activity: bool,
    shut: bool,
    finished: bool,
}

fn ready() -> Value {
    json!({
        "cmd": "DISPATCH",
        "evt": "READY",
        "nonce": null,
        "data": {
            "v": 1,
            "config": { "cdn_host": "cdn.discordapp.com", "api_endpoint": "//discord.com/api", "environment": "production" },
            "user": { "id": "0", "username": "gryt", "discriminator": "0", "global_name": "Gryt", "avatar": null, "bot": false, "flags": 0, "premium_type": 0 },
        },
    })
}

fn is_client_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

impl Connection {
    pub fn new(id: u64) -> Self {
        Self { id, reader: FrameReader::default(), client_id: String::new(), last_pid: None, had_activity: false, shut: false, finished: false }
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Step {
        let mut step = Step::default();
        if self.shut {
            return step;
        }
        match self.reader.push(chunk) {
            Err(BadFrame) => self.close(&mut step, 1003, "Bad frame"),
            Ok(frames) => {
                for frame in frames {
                    if self.shut {
                        break;
                    }
                    self.on_frame(frame, &mut step);
                }
            }
        }
        step
    }

    pub fn finish(&mut self) -> Option<ActivityEvent> {
        if self.finished {
            return None;
        }
        self.finished = true;
        self.shut = true;
        self.report(None, self.last_pid)
    }

    fn close(&mut self, step: &mut Step, code: i32, message: &str) {
        step.writes.push(encode_frame(OP_CLOSE, &json!({ "code": code, "message": message })));
        step.end = true;
        self.shut = true;
    }

    fn report(&mut self, activity: Option<Map<String, Value>>, pid: Option<f64>) -> Option<ActivityEvent> {
        if self.client_id.is_empty() || (activity.is_none() && !self.had_activity) {
            return None;
        }
        self.had_activity = activity.is_some();
        Some(ActivityEvent { connection: self.id, client_id: self.client_id.clone(), pid, activity })
    }

    fn on_frame(&mut self, frame: Frame, step: &mut Step) {
        let body = frame.body.as_object();
        match frame.op {
            OP_HANDSHAKE => {
                if !self.client_id.is_empty() {
                    return self.close(step, 1003, "Already shook hands");
                }
                let id = body.and_then(|b| b.get("client_id")).and_then(Value::as_str).unwrap_or("");
                let version = body.and_then(|b| b.get("v")).filter(|v| !v.is_null()).map_or(1.0, crate::js::number);
                if version != 1.0 {
                    return self.close(step, 4004, "Invalid version");
                }
                if !is_client_id(id) {
                    return self.close(step, 4000, "Invalid client id");
                }
                self.client_id = id.to_string();
                step.writes.push(encode_frame(OP_FRAME, &ready()));
                return;
            }
            OP_PING => return step.writes.push(encode_frame(OP_PONG, &frame.body)),
            OP_CLOSE => {
                step.end = true;
                return;
            }
            _ => {}
        }
        let Some(body) = body.filter(|_| frame.op == OP_FRAME) else { return };
        if self.client_id.is_empty() {
            return self.close(step, 1003, "Handshake first");
        }
        let cmd = body.get("cmd").cloned();
        let nonce = body.get("nonce").filter(|n| !n.is_null()).cloned().unwrap_or(Value::Null);
        let reply = |evt: Value, data: Value| {
            let mut out = Map::new();
            if let Some(cmd) = &cmd {
                out.insert("cmd".into(), cmd.clone());
            }
            out.insert("evt".into(), evt);
            out.insert("nonce".into(), nonce.clone());
            out.insert("data".into(), data);
            encode_frame(OP_FRAME, &Value::Object(out))
        };
        let args = body.get("args").and_then(Value::as_object);
        match cmd.as_ref().and_then(Value::as_str) {
            Some("SET_ACTIVITY") => {
                let pid = args.and_then(|a| a.get("pid")).and_then(Value::as_f64).or(self.last_pid);
                self.last_pid = pid;
                let activity = args.and_then(|a| a.get("activity")).and_then(Value::as_object).cloned();
                step.events.extend(self.report(activity.clone(), pid));
                let data = activity.map_or(Value::Null, |mut a| {
                    a.insert("name".into(), "".into());
                    a.insert("application_id".into(), self.client_id.clone().into());
                    a.insert("type".into(), 0.into());
                    Value::Object(a)
                });
                step.writes.push(reply(Value::Null, data));
            }
            Some("SUBSCRIBE" | "UNSUBSCRIBE") => {
                let evt = body.get("evt").filter(|e| !e.is_null()).cloned().unwrap_or(Value::Null);
                step.writes.push(reply(Value::Null, json!({ "evt": evt })));
            }
            _ => step.writes.push(reply("ERROR".into(), json!({ "code": 4002, "message": "Not supported by Gryt" }))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub pid: Option<u32>,
    pub name: String,
    pub is_discord: bool,
}

const DISCORD_FAMILY: [(&str, &str); 6] = [
    ("discordcanary", "Discord Canary"),
    ("discordptb", "Discord PTB"),
    ("discord", "Discord"),
    ("vesktop", "Vesktop"),
    ("armcord", "ArmCord"),
    ("legcord", "Legcord"),
];

pub fn describe_holder(pid: Option<u32>, raw: &str) -> Holder {
    let trimmed = raw.trim().replace('\\', "/");
    let base = trimmed.rsplit('/').next().unwrap_or("");
    let base = [".exe", ".app"]
        .iter()
        .find_map(|ext| base.len().checked_sub(ext.len()).filter(|at| base.is_char_boundary(*at) && base[*at..].eq_ignore_ascii_case(ext)).map(|at| &base[..at]))
        .unwrap_or(base);
    let stem = base.to_lowercase();
    let squashed = stem.replace(' ', "");
    for (prefix, name) in DISCORD_FAMILY {
        if squashed.starts_with(prefix) {
            return Holder { pid, name: name.into(), is_discord: true };
        }
    }
    Holder { pid, name: if base.is_empty() { crate::lang::tr("another program").into() } else { base.into() }, is_discord: false }
}

fn is_slot_name(name: &str, path: &str) -> bool {
    name == path || name.strip_prefix(path).is_some_and(|rest| rest.starts_with(".gryt-"))
}

pub fn parse_lsof(output: &str, path: &str, own_pid: u32) -> Option<Holder> {
    let mut pid: Option<u32> = None;
    let mut command = "";
    for line in output.split('\n') {
        let (Some(tag), value) = (line.chars().next(), line.get(1..).unwrap_or("")) else { continue };
        match tag {
            'p' => {
                pid = value.parse().ok();
                command = "";
            }
            'c' => command = value,
            'n' if pid.is_some_and(|p| p != own_pid) && is_slot_name(value, path) => return Some(describe_holder(pid, command)),
            _ => {}
        }
    }
    None
}

pub fn unix_table_inodes(table: &str, path: &str) -> Vec<String> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            (cols.len() >= 8 && is_slot_name(&cols[7..].join(" "), path)).then(|| cols[6].to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_bytes(op: i32, body: Value) -> Vec<u8> {
        encode_frame(op, &body)
    }

    fn replies(step: &Step) -> Vec<Value> {
        step.writes.iter().map(|w| serde_json::from_slice(&w[8..]).unwrap()).collect()
    }

    #[test]
    fn frames_arrive_in_pieces_of_any_size() {
        let mut bytes = frame_bytes(OP_HANDSHAKE, json!({ "v": 1, "client_id": "123" }));
        bytes.extend(frame_bytes(OP_PING, json!("x")));
        let mut reader = FrameReader::default();
        let mut got = Vec::new();
        for chunk in bytes.chunks(3) {
            got.extend(reader.push(chunk).unwrap());
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[1], Frame { op: OP_PING, body: json!("x") });
    }

    #[test]
    fn a_bad_header_or_body_is_refused() {
        assert_eq!(FrameReader::default().push(&[9, 0, 0, 0, 0, 0, 0, 0]), Err(BadFrame));
        assert_eq!(FrameReader::default().push(&[1, 0, 0, 0, 1, 0, 1, 0]), Err(BadFrame));
        assert_eq!(FrameReader::default().push(&[1, 0, 0, 0, 1, 0, 0, 0, b'{']), Err(BadFrame));
    }

    #[test]
    fn a_game_shakes_hands_then_sets_and_clears() {
        let mut c = Connection::new(1);
        let step = c.feed(&frame_bytes(OP_HANDSHAKE, json!({ "v": 1, "client_id": "1234" })));
        assert_eq!(replies(&step)[0]["evt"], "READY");
        let set = json!({ "cmd": "SET_ACTIVITY", "nonce": "n", "args": { "pid": 7, "activity": { "state": "x", "name": "y" } } });
        let step = c.feed(&frame_bytes(OP_FRAME, set));
        assert_eq!(step.events.len(), 1);
        assert_eq!(step.events[0].pid, Some(7.0));
        let reply = &replies(&step)[0];
        assert_eq!(reply["data"], json!({ "state": "x", "name": "", "application_id": "1234", "type": 0 }));
        let step = c.feed(&frame_bytes(OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "args": {} })));
        assert_eq!(step.events[0].activity, None);
        assert!(c.finish().is_none());
    }

    #[test]
    fn going_away_clears_what_it_set() {
        let mut c = Connection::new(2);
        c.feed(&frame_bytes(OP_HANDSHAKE, json!({ "client_id": "5" })));
        c.feed(&frame_bytes(OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "args": { "pid": 3, "activity": {} } })));
        let gone = c.finish().unwrap();
        assert_eq!((gone.activity, gone.pid), (None, Some(3.0)));
    }

    #[test]
    fn handshakes_are_checked() {
        let code = |body: Value| {
            let step = Connection::new(1).feed(&frame_bytes(OP_HANDSHAKE, body));
            (replies(&step)[0]["code"].as_i64().unwrap(), step.end)
        };
        assert_eq!(code(json!({ "v": 2, "client_id": "1" })), (4004, true));
        assert_eq!(code(json!({ "v": "1", "client_id": "x" })), (4000, true));
        assert_eq!(code(json!({ "client_id": "1".repeat(33) })), (4000, true));
        let mut c = Connection::new(1);
        c.feed(&frame_bytes(OP_HANDSHAKE, json!({ "client_id": "1" })));
        assert_eq!(replies(&c.feed(&frame_bytes(OP_HANDSHAKE, json!({ "client_id": "1" }))))[0]["message"], "Already shook hands");
        let step = Connection::new(1).feed(&frame_bytes(OP_FRAME, json!({ "cmd": "SET_ACTIVITY" })));
        assert_eq!(replies(&step)[0]["message"], "Handshake first");
    }

    #[test]
    fn other_commands_answer_as_gryt_does() {
        let mut c = Connection::new(1);
        c.feed(&frame_bytes(OP_HANDSHAKE, json!({ "client_id": "1" })));
        let step = c.feed(&frame_bytes(OP_FRAME, json!({ "cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "a" })));
        assert_eq!(replies(&step)[0]["data"], json!({ "evt": "ACTIVITY_JOIN" }));
        let step = c.feed(&frame_bytes(OP_FRAME, json!({ "cmd": "GET_GUILDS", "nonce": 4 })));
        assert_eq!(replies(&step)[0]["data"]["code"], 4002);
        assert_eq!(replies(&c.feed(&frame_bytes(OP_PING, json!({ "n": 1 }))))[0], json!({ "n": 1 }));
    }

    #[test]
    fn holders_are_named_and_found() {
        assert_eq!(describe_holder(Some(1), "/Applications/Discord Canary.app").name, "Discord Canary");
        assert!(describe_holder(None, "C:\\x\\Vesktop.exe").is_discord);
        assert_eq!(describe_holder(None, "").name, "another program");
        let out = "p10\ncDiscord\nn/tmp/discord-ipc-0\np11\ncGryt\nn/tmp/discord-ipc-0.gryt-11\n";
        assert_eq!(parse_lsof(out, "/tmp/discord-ipc-0", 10), Some(describe_holder(Some(11), "Gryt")));
        assert_eq!(parse_lsof(out, "/tmp/discord-ipc-0", 99).unwrap().name, "Discord");
        assert_eq!(parse_lsof(out, "/tmp/other", 99), None);
        let table = "Num RefCount Protocol Flags Type St Inode Path\n0: 2 0 10000 1 1 4242 /tmp/discord-ipc-0\n";
        assert_eq!(unix_table_inodes(table, "/tmp/discord-ipc-0"), vec!["4242"]);
    }
}
