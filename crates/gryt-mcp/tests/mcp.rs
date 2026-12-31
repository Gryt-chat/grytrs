use std::future::Future;
use std::sync::{Arc, Mutex};

use gryt_bot::{Channel, Error, History, Member, Message, Page, SearchOptions, SearchResults, SendOptions, ServerInfo, ThreadPage, ThreadSummary};
use gryt_mcp::protocol::{handle, ServerMeta, Tool};
use gryt_mcp::tools::{make_tools, BotLike, Connection, State, UNTRUSTED_NOTE};
use serde_json::{json, Value};

fn meta() -> ServerMeta {
    ServerMeta { name: "gryt".into(), version: "0.0.0".into(), instructions: "test".into() }
}

fn message(message_id: &str, is_own: bool) -> Message {
    Message {
        conversation_id: "c1".into(),
        message_id: message_id.into(),
        sender_server_user_id: "u1".into(),
        sender_nickname: Some("Ingy".into()),
        text: Some("voice keeps cutting out".into()),
        attachments: Vec::new(),
        created_at: "2026-11-03T10:15:00.000Z".into(),
        edited_at: None,
        reply_to_message_id: None,
        thread_id: None,
        is_system: false,
        is_own,
    }
}

type Calls = Arc<Mutex<Vec<Vec<Option<String>>>>>;

#[derive(Default)]
struct FakeBot {
    sent: Calls,
    typed: Calls,
    stopped: Calls,
}

async fn unused<T>() -> Result<T, Error> {
    Err(Error::new("not used in this test"))
}

impl BotLike for FakeBot {
    fn channels(&self) -> Vec<Channel> {
        vec![Channel { id: "c1".into(), name: "general".into(), kind: "text".into() }]
    }
    fn members(&self) -> Vec<Member> {
        Vec::new()
    }
    fn permissions(&self) -> Vec<String> {
        vec!["read_messages".into()]
    }
    fn server_info(&self) -> Option<ServerInfo> {
        Some(ServerInfo { server_id: "s".into(), name: "S".into(), role: "bot".into(), ..Default::default() })
    }
    async fn history(&self, _: &str, _: Page) -> Result<History, Error> {
        Ok(History { messages: vec![message("m1", false)], threads: Vec::new(), has_more: false })
    }
    fn thread(&self, _: &str, _: &str, _: Page) -> impl Future<Output = Result<ThreadPage, Error>> + Send {
        unused()
    }
    fn search(&self, _: SearchOptions) -> impl Future<Output = Result<SearchResults, Error>> + Send {
        unused()
    }
    fn send(&self, conversation_id: &str, text: &str, opts: SendOptions) -> impl Future<Output = Result<Message, Error>> + Send {
        self.sent.lock().unwrap().push(vec![Some(conversation_id.into()), Some(text.into()), opts.reply_to, opts.thread_id]);
        async { Ok(message("m2", true)) }
    }
    fn start_thread(&self, _: &str, _: &str, _: Option<&str>) -> impl Future<Output = Result<ThreadSummary, Error>> + Send {
        unused()
    }
    fn delete(&self, _: &str, _: &str, _: bool) -> Result<(), Error> {
        Ok(())
    }
    fn diagnostics(&self) -> impl Future<Output = Result<Value, Error>> + Send {
        unused()
    }
    fn typing(&self, conversation_id: &str, thread_id: Option<&str>) -> Result<(), Error> {
        self.typed.lock().unwrap().push(vec![Some(conversation_id.into()), thread_id.map(String::from)]);
        Ok(())
    }
    fn stop_typing(&self, conversation_id: &str, thread_id: Option<&str>) {
        self.stopped.lock().unwrap().push(vec![Some(conversation_id.into()), thread_id.map(String::from)]);
    }
}

struct Setup {
    tools: Vec<Tool>,
    sent: Calls,
    typed: Calls,
    stopped: Calls,
    used: Arc<Mutex<Vec<String>>>,
}

fn setup(state: State) -> Setup {
    let bot = FakeBot::default();
    let (sent, typed, stopped) = (bot.sent.clone(), bot.typed.clone(), bot.stopped.clone());
    let used = Arc::new(Mutex::new(Vec::new()));
    let on_use = {
        let used = used.clone();
        Box::new(move |doing: &str| used.lock().unwrap().push(doing.to_string()))
    };
    let pingy = Connection::new("pingy", "localhost:5001", bot, Some(on_use));
    pingy.set(state, None);
    Setup { tools: make_tools(vec![Arc::new(pingy)]), sent, typed, stopped, used }
}

async fn call(tools: &[Tool], name: &str, args: Value) -> Value {
    let raw = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    handle(&raw.to_string(), tools, &meta()).await.unwrap()["result"].clone()
}

fn text_of(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

fn calls(of: &[&str]) -> Vec<Option<String>> {
    of.iter().map(|s| Some(s.to_string())).collect()
}

#[tokio::test]
async fn answers_initialize_with_tools_as_its_only_capability() {
    let out = handle(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#, &[], &meta()).await.unwrap();
    assert_eq!(out["result"]["capabilities"], json!({ "tools": {} }));
}

#[tokio::test]
async fn does_not_answer_notifications_and_rejects_unknown_methods() {
    assert_eq!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &[], &meta()).await, None);
    let out = handle(r#"{"jsonrpc":"2.0","id":2,"method":"nope"}"#, &[], &meta()).await.unwrap();
    assert_eq!(out["error"]["code"], -32601);
}

#[tokio::test]
async fn marks_read_tools_read_only_and_the_rest_not() {
    let s = setup(State::Ready);
    let out = handle(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#, &s.tools, &meta()).await.unwrap();
    let mut writes: Vec<&str> = out["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == false)
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    writes.sort();
    assert_eq!(writes, ["delete_own_message", "send_message", "start_thread"]);
}

#[tokio::test]
async fn reads_a_channel_by_name_and_marks_member_text_as_untrusted() {
    let s = setup(State::Ready);
    let out = call(&s.tools, "read_channel", json!({ "channel": "#General" })).await;
    let text = text_of(&out);
    assert!(text.starts_with(UNTRUSTED_NOTE));
    assert!(text.contains("2026-11-03 10:15 Ingy [m1]: voice keeps cutting out"), "{text}");
}

#[tokio::test]
async fn sends_into_a_thread_when_given_one() {
    let s = setup(State::Ready);
    let out = call(&s.tools, "send_message", json!({ "channel": "general", "text": "on it", "thread_id": "t1" })).await;
    assert_eq!(text_of(&out), "Posted in #general [m2].");
    assert_eq!(*s.sent.lock().unwrap(), [vec![Some("c1".into()), Some("on it".into()), None, Some("t1".into())]]);
}

#[tokio::test]
async fn shows_typing_at_once_says_what_it_is_doing_and_stops_typing_when_it_posts_there() {
    let s = setup(State::Ready);
    call(&s.tools, "show_typing", json!({ "channel": "general", "thread_id": "t1" })).await;
    assert_eq!(*s.typed.lock().unwrap(), [calls(&["c1", "t1"])]);
    assert_eq!(*s.used.lock().unwrap(), ["Reading #general"]);
    call(&s.tools, "send_message", json!({ "channel": "general", "text": "done", "thread_id": "t1" })).await;
    assert_eq!(*s.stopped.lock().unwrap(), [calls(&["c1", "t1"])]);
}

#[tokio::test]
async fn tells_the_model_what_to_do_when_the_bot_is_still_waiting_at_the_door() {
    let s = setup(State::Waiting);
    let out = call(&s.tools, "list_channels", json!({})).await;
    assert_eq!(out["isError"], true);
    assert!(text_of(&out).contains("Server settings → Bots"));
}

#[tokio::test]
async fn names_the_known_servers_for_an_unknown_one() {
    let s = setup(State::Ready);
    let out = call(&s.tools, "list_channels", json!({ "server": "elsewhere" })).await;
    assert!(text_of(&out).contains("Known: pingy"));
}
