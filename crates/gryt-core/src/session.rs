//! The join handshake as a state machine over frames, with no socket in it.
//!
//! Frames in, actions out. The transport writes what it is told and hands back
//! what it read, which keeps the whole flow testable without a server:
//!
//! ```text
//! open        ->  40
//! 40          ->  42["server:join",{"nickname":..}]
//! challenge   ->  42["server:verify",{certificate,assertion}]
//! joined      ->  tokens kept
//! details     ->  Ready
//! ```

use serde_json::{json, Value};

use crate::identity::Identity;
use crate::protocol::{self, events, Challenge, Channel, Details, Member, Refusal, Tokens};
use crate::socketio::{self, Packet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing sent yet.
    New,
    /// Socket.IO CONNECT sent, waiting for it back.
    Connecting,
    /// `server:join` sent, waiting for the challenge.
    Joining,
    /// `server:verify` sent, waiting for the tokens.
    Verifying,
    /// Tokens held. `server:details` may still be in flight.
    Joined,
    Failed,
}

/// What the transport should do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Send(String),
    Event(Event),
}

/// What the app should know.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Ready,
    Channels(Vec<Channel>),
    Members(Vec<Member>),
    Message(Value),
    /// The server refused something. Fatal only during the handshake.
    Refused(String),
    /// A frame we could not read. Worth surfacing rather than dropping, since it
    /// means the server and this client disagree about the protocol.
    Undecodable(String),
}

pub struct Session {
    identity: Identity,
    nickname: String,
    state: State,
    access_token: Option<String>,
    refresh_token: Option<String>,
    info: Option<protocol::ServerInfo>,
    heartbeat_ms: u64,
}

impl Session {
    pub fn new(identity: Identity, nickname: impl Into<String>) -> Self {
        Self {
            identity,
            nickname: nickname.into(),
            state: State::New,
            access_token: None,
            refresh_token: None,
            info: None,
            heartbeat_ms: 25_000,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn subject(&self) -> &str {
        self.identity.subject()
    }

    pub fn info(&self) -> Option<&protocol::ServerInfo> {
        self.info.as_ref()
    }

    pub fn access_token(&self) -> Option<&str> {
        self.access_token.as_deref()
    }

    /// The interval the server asked for, once it has said.
    pub fn heartbeat_ms(&self) -> u64 {
        self.heartbeat_ms
    }

    pub fn can(&self, permission: &str) -> bool {
        self.info
            .as_ref()
            .is_some_and(|i| i.permissions.iter().any(|p| p == permission))
    }

    /// Called once the WebSocket is open. Everything after this is a reply.
    pub fn start(&mut self) -> Vec<Action> {
        self.state = State::Connecting;
        vec![Action::Send(socketio::encode_connect())]
    }

    /// An authed emit. Every one of these carries the access token, as the
    /// bot SDK does.
    pub fn emit(&self, name: &str, mut payload: Value) -> Option<Action> {
        let token = self.access_token.as_ref()?;
        if let Value::Object(map) = &mut payload {
            map.insert("accessToken".into(), json!(token));
        }
        Some(Action::Send(socketio::encode_event(name, &[payload])))
    }

    pub fn on_frame(&mut self, frame: &str) -> Vec<Action> {
        match socketio::decode(frame) {
            Ok(packet) => self.on_packet(packet),
            Err(e) => vec![Action::Event(Event::Undecodable(e.to_string()))],
        }
    }

    fn on_packet(&mut self, packet: Packet) -> Vec<Action> {
        match packet {
            Packet::Open(h) => {
                if h.ping_interval_ms > 0 {
                    self.heartbeat_ms = h.ping_interval_ms;
                }
                Vec::new()
            }
            // The server pings and we answer, which is the v4 direction.
            Packet::Ping => vec![Action::Send(socketio::encode_pong())],
            Packet::Pong => Vec::new(),
            Packet::Connect(_) => self.send_join(),
            Packet::Disconnect | Packet::Close => {
                self.state = State::Failed;
                Vec::new()
            }
            Packet::ConnectError(v) => {
                self.state = State::Failed;
                let why = v.as_ref().map(Refusal::from_value).unwrap_or_default();
                vec![Action::Event(Event::Refused(why.describe()))]
            }
            Packet::Event { name, data } => self.on_event(&name, data),
        }
    }

    fn send_join(&mut self) -> Vec<Action> {
        self.state = State::Joining;
        vec![Action::Send(socketio::encode_event(
            events::JOIN,
            &[json!({ "nickname": self.nickname })],
        ))]
    }

    fn on_event(&mut self, name: &str, data: Vec<Value>) -> Vec<Action> {
        let first = data.into_iter().next().unwrap_or(Value::Null);
        match name {
            events::CHALLENGE => self.answer_challenge(first),
            events::JOINED => {
                match serde_json::from_value::<Tokens>(first) {
                    Ok(t) => {
                        self.access_token = Some(t.access_token);
                        self.refresh_token = t.refresh_token;
                        self.state = State::Joined;
                        Vec::new()
                    }
                    Err(e) => self.fail(format!("server:joined unreadable: {e}")),
                }
            }
            events::TOKEN_REFRESHED => {
                if let Some(t) = first.get("accessToken").and_then(Value::as_str) {
                    self.access_token = Some(t.to_string());
                }
                Vec::new()
            }
            events::DETAILS => self.absorb_details(first),
            events::MEMBERS_LIST => {
                match serde_json::from_value::<Vec<Member>>(first) {
                    Ok(m) => vec![Action::Event(Event::Members(m))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "members:list unreadable: {e}"
                    )))],
                }
            }
            events::CHAT_NEW => vec![Action::Event(Event::Message(first))],
            events::SERVER_ERROR => {
                let why = Refusal::from_value(&first).describe();
                // Fatal before the tokens arrive, a report afterwards.
                if self.state == State::Joined {
                    vec![Action::Event(Event::Refused(why))]
                } else {
                    self.fail(why)
                }
            }
            events::CHAT_ERROR => {
                vec![Action::Event(Event::Refused(
                    Refusal::from_value(&first).describe(),
                ))]
            }
            _ => Vec::new(),
        }
    }

    fn answer_challenge(&mut self, payload: Value) -> Vec<Action> {
        let challenge: Challenge = match serde_json::from_value(payload) {
            Ok(c) => c,
            Err(e) => return self.fail(format!("server:challenge unreadable: {e}")),
        };
        let certificate = match self.identity.certificate() {
            Ok(c) => c,
            Err(e) => return self.fail(format!("certificate: {e}")),
        };
        let assertion = match self
            .identity
            .assertion(&challenge.server_host, &challenge.nonce)
        {
            Ok(a) => a,
            Err(e) => return self.fail(format!("assertion: {e}")),
        };
        self.state = State::Verifying;
        vec![Action::Send(socketio::encode_event(
            events::VERIFY,
            &[json!({ "certificate": certificate, "assertion": assertion })],
        ))]
    }

    fn absorb_details(&mut self, payload: Value) -> Vec<Action> {
        let details: Details = match serde_json::from_value(payload) {
            Ok(d) => d,
            Err(e) => {
                return vec![Action::Event(Event::Undecodable(format!(
                    "server:details unreadable: {e}"
                )))]
            }
        };
        if let Some(err) = details.error {
            return self.fail(err);
        }
        let first_time = self.info.is_none();
        self.info = Some(details.server_info);

        let mut out = Vec::new();
        if !details.channels.is_empty() {
            out.push(Action::Event(Event::Channels(details.channels)));
        }
        if first_time {
            out.push(Action::Event(Event::Ready));
        }
        out
    }

    fn fail(&mut self, why: String) -> Vec<Action> {
        self.state = State::Failed;
        vec![Action::Event(Event::Refused(why))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::jws_parts;

    fn session() -> Session {
        Session::new(Identity::generate(), "Sivert")
    }

    fn sent(actions: &[Action]) -> Vec<String> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Send(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    fn events(actions: &[Action]) -> Vec<Event> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Event(e) => Some(e.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_whole_handshake_runs_with_no_socket() {
        let mut s = session();
        assert_eq!(sent(&s.start()), vec!["40"]);
        assert_eq!(s.state(), State::Connecting);

        let out = s.on_frame(r#"0{"sid":"a","pingInterval":9000,"pingTimeout":5000}"#);
        assert!(out.is_empty());
        assert_eq!(s.heartbeat_ms(), 9000);

        let out = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        assert_eq!(s.state(), State::Joining);

        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        assert_eq!(s.state(), State::Verifying);
        let frame = &sent(&out)[0];
        assert!(frame.starts_with(r#"42["server:verify","#));

        // The assertion really is bound to this challenge.
        let v: Value = serde_json::from_str(&frame[2..]).unwrap();
        let assertion = v[1]["assertion"].as_str().unwrap();
        let (_, claims, _) = jws_parts(assertion).unwrap();
        assert!(claims.contains(r#""nonce":"n1""#));
        assert!(claims.contains(r#""aud":"chat.example.com""#));
        assert!(v[1]["certificate"].is_string());

        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        assert!(out.is_empty());
        assert_eq!(s.state(), State::Joined);
        assert_eq!(s.access_token(), Some("at"));

        let out = s.on_frame(
            r#"42["server:details",{"server_info":{"server_id":"s","name":"Home","permissions":["send_messages"],"role":"owner"},"channels":[{"id":"c","name":"general","type":"text"}]}]"#,
        );
        let evs = events(&out);
        assert!(matches!(evs[0], Event::Channels(ref c) if c[0].name == "general"));
        assert_eq!(evs[1], Event::Ready);
        assert_eq!(s.info().unwrap().name, "Home");
        assert!(s.can("send_messages"));
        assert!(!s.can("manage_server"));
    }

    #[test]
    fn we_answer_the_servers_ping() {
        let mut s = session();
        assert_eq!(sent(&s.on_frame("2")), vec!["3"]);
    }

    /// Ready fires once. A second details is an update, not a second join.
    #[test]
    fn ready_fires_only_the_first_time() {
        let mut s = session();
        let details = r#"42["server:details",{"server_info":{"server_id":"s","name":"Home"}}]"#;
        assert!(events(&s.on_frame(details)).contains(&Event::Ready));
        assert!(!events(&s.on_frame(details)).contains(&Event::Ready));
    }

    #[test]
    fn an_error_before_the_tokens_is_fatal_and_after_them_is_not() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:error",{"error":"banned","message":"you are not welcome"}]"#);
        assert_eq!(s.state(), State::Failed);
        assert_eq!(
            events(&out),
            vec![Event::Refused("banned: you are not welcome".into())]
        );

        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let out = s.on_frame(r#"42["server:error","something"]"#);
        assert_eq!(s.state(), State::Joined);
        assert_eq!(events(&out), vec![Event::Refused("something".into())]);
    }

    #[test]
    fn an_authed_emit_carries_the_token_and_is_refused_without_one() {
        let mut s = session();
        assert!(s.emit(events::CHAT_FETCH, json!({"conversationId":"c"})).is_none());
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) =
            s.emit(events::CHAT_FETCH, json!({"conversationId":"c"}))
        else {
            panic!("expected a send")
        };
        assert!(frame.contains(r#""accessToken":"at""#));
        assert!(frame.contains(r#""conversationId":"c""#));
    }

    #[test]
    fn a_frame_we_cannot_read_is_reported_rather_than_dropped() {
        let mut s = session();
        let out = s.on_frame("45[\"binary\"]");
        assert!(matches!(events(&out)[0], Event::Undecodable(_)));
        // Unreadable is not fatal: the connection is still good.
        assert_eq!(s.state(), State::New);
    }

    #[test]
    fn a_challenge_we_cannot_read_fails_the_handshake() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n"}]"#);
        assert_eq!(s.state(), State::Failed);
        assert!(matches!(events(&out)[0], Event::Refused(_)));
    }

    #[test]
    fn a_refreshed_token_replaces_the_old_one() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"old","refreshToken":"rt"}]"#);
        s.on_frame(r#"42["token:refreshed",{"accessToken":"new"}]"#);
        assert_eq!(s.access_token(), Some("new"));
    }

    #[test]
    fn members_arrive_as_a_list() {
        let mut s = session();
        let out = s.on_frame(
            r#"42["members:list",[{"serverUserId":"u1","nickname":"A","role":"owner","status":"online"}]]"#,
        );
        let Event::Members(m) = &events(&out)[0] else {
            panic!("expected members")
        };
        assert_eq!(m[0].nickname, "A");
    }

    #[test]
    fn an_unknown_event_is_ignored_rather_than_an_error() {
        let mut s = session();
        assert!(s.on_frame(r#"42["something:new",{}]"#).is_empty());
    }
}
