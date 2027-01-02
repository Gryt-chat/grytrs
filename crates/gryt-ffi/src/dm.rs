use gryt_core::lang::tr;
use gryt_core::contact_prefs::{Prefs, Rule};
use gryt_core::dm::Conversation;
use gryt_core::dm_archive::{self, Content, Read};
use gryt_core::member_keys::MemberKeyState;
use gryt_core::peer_pins::Decision;
use gryt_core::mls_driver::Wire;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{Push, Request};
use gryt_core::protocol::ms_to_iso;
use gryt_core::push_client::PUSH_RELAY;
use gryt_core::push_rules::{tap_target, Tap};
use gryt_session::mls_dm::{self, DmEvent, Input, Page, PushRequest};
use gryt_session::storage::{load_push, Storage};
use base64::Engine as _;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use gryt_session::state::ServerState;
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::{push, Events};

pub type Reactions = Arc<Mutex<HashMap<String, HashMap<String, Vec<dm_archive::Reaction>>>>>;

pub struct Mls {
    pub inputs: UnboundedSender<Input>,
    pub reactions: Reactions,
    pub requests: UnboundedReceiver<Request>,
    pub pushes: UnboundedSender<Push>,
}

pub fn spawn(rt: &tokio::runtime::Runtime, seed: [u8; 32], nickname: String, store: Arc<dyn Storage>, host: String, state: Arc<Mutex<ServerState>>, commands: UnboundedSender<Command>, events: Events, files: crate::sealed::Files, upload: crate::picture::Upload) -> Mls {
    let (requests_tx, requests) = unbounded_channel();
    let (inputs, inputs_rx) = unbounded_channel();
    let (pushes, pushes_rx) = unbounded_channel();
    let prefs = store.clone();
    let bundles = inputs.clone();
    let reactions = Reactions::default();
    let kept = reactions.clone();
    let mut limit = false;
    let mut new_keys = HashSet::new();
    crate::inbox::keep_keys(prefs.as_ref(), &host, &files);
    let uploads: Arc<dyn gryt_core::refile::Uploads> = Arc::new(crate::attach::Refiler { files: files.clone(), upload });
    rt.spawn(mls_dm::run(host.clone(), seed, nickname, Wire::new(requests_tx), store, commands, inputs_rx, pushes_rx, Some(uploads), move |e| {
        match &e {
            DmEvent::Message { conversation_id, content: Content::Message { attachments, .. }, .. } => crate::sealed::keep(&files, conversation_id, crate::sealed::dm_keys(attachments.as_ref())),
            DmEvent::Message { conversation_id, sender, at, content: Content::ImportBundle { id, attachments }, .. } => crate::discord::open_bundle(&files, &bundles, conversation_id, sender, id, attachments, *at),
            DmEvent::History { conversation_id, messages, .. } => {
                for m in messages {
                    crate::sealed::keep(&files, conversation_id, crate::sealed::dm_keys(m.attachments.as_ref()));
                }
            }
            _ => {}
        }
        // The React Native phone keeps an import from its dm_change; the native apps reload on dm_imported.
        let imported = match &e { DmEvent::Message { conversation_id, content: Content::Import { .. }, .. } => Some(conversation_id.clone()), _ => None };
        let mut st = state.lock().expect("state");
        let mut notices = notices(&mut st, &host, &e, &mut limit);
        if let DmEvent::Keys(states) = e {
            notices = key_notices(&mut st, &host, states, &mut new_keys, limit);
            drop(st);
            return notices.into_iter().for_each(|n| push(&events, n));
        }
        if matches!(&e, DmEvent::Requested | DmEvent::Ready { .. } | DmEvent::Message { .. } | DmEvent::Sent { .. } | DmEvent::Imported { .. }) {
            let _ = bundles.send(Input::Latest);
        }
        if e == DmEvent::Requested {
            return;
        }
        if let DmEvent::Latest { messages } = &e {
            for (id, m) in messages {
                gryt_session::dm_feeds::store().set_preview(gryt_core::dm_rows::preview_key(&host, id), last_line(m, &st.me));
                gryt_session::let_in::store().written(&host, id, &ms_to_iso(m.sent_at));
            }
            drop(st);
            let url = |id: &str, thumb: bool| crate::sealed::link(&files, id, thumb).unwrap_or_default();
            return crate::contacts::push_lists(&events, Some(prefs.as_ref()), &host, &url);
        }
        let missed = notice_for(prefs.as_ref(), &st, &host, &e).and_then(|n| crate::inbox::add(Some(prefs.as_ref()), n));
        let mut event = match track(&kept, &st.me, &e) {
            Some((conversation_id, id)) => reactions_json(&st, &kept, &conversation_id, &id),
            None => event_json(e),
        };
        crate::notify::dm_notice(prefs.as_ref(), &host, &mut event);
        with_blocks(&st, &mut event);
        with_reactions(&st, &kept, &mut event);
        own_copies_unmarked(&st.me, &mut event);
        drop(st);
        push(&events, event);
        missed.into_iter().for_each(|n| push(&events, n));
        notices.into_iter().for_each(|n| push(&events, n));
        if let Some(conversation_id) = imported {
            push(&events, json!({ "type": "dm_imported", "conversation_id": conversation_id }));
        }
    }));
    Mls { inputs, reactions, requests, pushes }
}

fn last_line(m: &dm_archive::Archived, me: &str) -> String {
    let files = m.attachments.as_ref().is_some_and(|a| !a.is_empty());
    let voice = m.text.trim().is_empty() && m.attachments.iter().flatten().any(|(_, f)| f["voice"].is_object());
    gryt_core::dm_rows::one_to_one_preview(&m.sender_id, if voice { tr(gryt_core::voice_note::LINE) } else { &m.text }, files, Some(me))
}

fn notice_for(store: &dyn Storage, st: &ServerState, host: &str, e: &DmEvent) -> Option<crate::inbox::Notice> {
    let DmEvent::Message { conversation_id, sender, at, content, .. } = e else { return None };
    if crate::notify::silent(store, host, conversation_id) {
        return None;
    }
    crate::inbox::from_direct(host, st, conversation_id, sender, *at, content, |row| crate::file_json(row, &|_, _| String::new()))
}

pub fn find(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let _ = inputs.send(Input::Find { query: command["query"].as_str().unwrap_or_default().into() });
    None
}

// The desktop's notice line for each DM a problem touched, as `dm_notice` events.
fn notices(st: &mut ServerState, host: &str, e: &DmEvent, limit: &mut bool) -> Vec<Value> {
    use gryt_core::mls_notice::Lost;
    let touched: Vec<String> = match e {
        DmEvent::Undecryptable { conversation_id, .. } => {
            st.apply_dm_problem(Some(conversation_id), |p| p.undecryptable += 1);
            vec![conversation_id.clone()]
        }
        DmEvent::Lost { conversation_id, reason } => {
            st.apply_dm_problem(Some(conversation_id), |p| p.lost = Some(Lost::from_reason(reason)));
            vec![conversation_id.clone()]
        }
        DmEvent::Joined { conversation_id } => {
            st.apply_dm_problem(Some(conversation_id), |p| p.lost = None);
            vec![conversation_id.clone()]
        }
        DmEvent::Message { conversation_id, content: Content::History { .. }, .. } => {
            st.apply_dm_problem(Some(conversation_id), |p| p.undecryptable = 0);
            vec![conversation_id.clone()]
        }
        DmEvent::Removed => {
            st.dm_device_removed = true;
            every_dm(st, host)
        }
        DmEvent::DeviceLimit(on) if *on != *limit => {
            *limit = *on;
            every_dm(st, host)
        }
        _ => Vec::new(),
    };
    touched.iter().map(|id| notice_json(st, host, id, *limit)).collect()
}

fn key_notices(st: &mut ServerState, host: &str, states: BTreeMap<String, MemberKeyState>, before: &mut HashSet<String>, limit: bool) -> Vec<Value> {
    st.key_states = states;
    let strange = |c: &Conversation| dm_key(st, c).is_some_and(|k| k.key_conflict() || matches!(k.decision, Decision::Changed { .. }));
    let now: HashSet<String> = gryt_session::dm_feeds::store().for_host(host).iter().filter(|c| strange(c)).map(|c| c.conversation_id.clone()).collect();
    let touched: Vec<String> = now.symmetric_difference(before).cloned().collect();
    *before = now;
    touched.iter().map(|id| notice_json(st, host, id, limit)).collect()
}

fn dm_key<'a>(st: &'a ServerState, c: &Conversation) -> Option<&'a MemberKeyState> {
    st.key_states.get(&c.other.as_ref().filter(|_| !c.is_group())?.server_user_id)
}

fn every_dm(st: &ServerState, host: &str) -> Vec<String> {
    let mut ids: Vec<String> = gryt_session::dm_feeds::store().for_host(host).into_iter().map(|c| c.conversation_id).collect();
    ids.extend(st.dm_problems.keys().filter(|k| !ids.contains(k)).cloned().collect::<Vec<_>>());
    ids
}

fn notice_json(st: &ServerState, host: &str, conversation_id: &str, limit: bool) -> Value {
    use gryt_core::mls_notice::{self as mn, Action, Lost};
    let mut problems = st.dm_problems.get(conversation_id).cloned().unwrap_or_default();
    if st.dm_device_removed {
        problems.lost = Some(Lost::DeviceRemoved);
    } else if limit && problems.lost.is_none() {
        problems.lost = Some(Lost::TooManyDevices);
    }
    let feeds = gryt_session::dm_feeds::store().for_host(host);
    let chat = feeds.iter().find(|c| c.conversation_id == conversation_id);
    let peer = chat.map(gryt_core::dm::conversation_title).unwrap_or_else(|| "them".into());
    let (text, actions) = mn::dm_line(chat.and_then(|c| dm_key(st, c)), &problems, &peer).unzip();
    let actions: Vec<Value> = actions
        .unwrap_or_default()
        .into_iter()
        .map(|(label, action)| {
            let action = match action {
                Action::Ask => "ask",
                Action::AskCopy => "ask_copy",
                Action::RemoveDevices => "remove_devices",
                Action::Compare => "compare",
            };
            json!({ "label": label, "action": action })
        })
        .collect();
    json!({ "type": "dm_notice", "conversation_id": conversation_id, "peer": peer, "text": text, "actions": actions })
}

pub fn codes(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let Some(peer) = text("peer") else { return Some(json!({ "type": "error", "message": "dm_codes needs a peer" })) };
    let _ = inputs.send(match text("match") {
        Some(code) => Input::CodesMatch { peer, name: text("name").unwrap_or_default(), code },
        None => Input::Codes { peer },
    });
    None
}

pub fn ask(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let Some(conversation_id) = text("conversation_id") else { return Some(json!({ "type": "error", "message": "dm_ask needs a conversation_id" })) };
    let input = match (text("action").as_deref(), text("peer")) {
        (Some("ask"), _) => Input::RequestAdd { conversation_id },
        (Some("ask_copy"), Some(name)) => Input::AskCopy { conversation_id, name },
        _ => return Some(json!({ "type": "error", "message": "dm_ask needs an action of ask, or ask_copy with a peer" })),
    };
    let _ = inputs.send(input);
    None
}

// A 1:1 reaction goes over MLS, as TS mls.react, and takes yours back when you already have it.
pub fn react(inputs: &UnboundedSender<Input>, reactions: &Reactions, me: &str, conversation_id: &str, id: &str, src: &str) -> bool {
    let all = reactions.lock().expect("reactions");
    let Some(messages) = all.get(conversation_id) else { return false };
    let add = !messages.get(id).is_some_and(|list| list.iter().any(|r| r.src == src && r.users.iter().any(|u| u == me)));
    let _ = inputs.send(Input::Send { conversation_id: conversation_id.into(), content: Content::Reaction { id: id.into(), emoji: src.into(), add }, local: Default::default() });
    true
}

fn track(reactions: &Reactions, me: &str, e: &DmEvent) -> Option<(String, String)> {
    let mut all = reactions.lock().expect("reactions");
    let (conversation_id, user, id, emoji, add) = match e {
        DmEvent::History { conversation_id, messages, .. } => {
            all.insert(conversation_id.clone(), messages.iter().map(|m| (m.message_id.clone(), m.reactions.clone())).collect());
            return None;
        }
        DmEvent::Message { conversation_id, sender, content: Content::Reaction { id, emoji, add }, .. } => (conversation_id, sender.as_str(), id, emoji, *add),
        DmEvent::Sent { conversation_id, content: Content::Reaction { id, emoji, add }, .. } => (conversation_id, me, id, emoji, *add),
        _ => return None,
    };
    let list = all.entry(conversation_id.clone()).or_default().entry(id.clone()).or_default();
    dm_archive::apply_reaction(list, emoji, user, add);
    Some((conversation_id.clone(), id.clone()))
}

fn reactions_view(st: &ServerState, list: Option<&Vec<dm_archive::Reaction>>) -> Value {
    crate::reactions::view(st, list.into_iter().flatten().map(|r| (r.src.as_str(), r.amount, r.users.as_slice())))
}

fn reactions_json(st: &ServerState, reactions: &Reactions, conversation_id: &str, id: &str) -> Value {
    let all = reactions.lock().expect("reactions");
    let list = all.get(conversation_id).and_then(|m| m.get(id));
    json!({ "type": "dm_reactions", "conversation_id": conversation_id, "id": id, "reactions": reactions_view(st, list) })
}

fn with_reactions(st: &ServerState, reactions: &Reactions, event: &mut Value) {
    if event["type"] != "dm_history" {
        return;
    }
    let all = reactions.lock().expect("reactions");
    let kept = event["conversation_id"].as_str().and_then(|c| all.get(c));
    for m in event["messages"].as_array_mut().into_iter().flatten() {
        m["reactions"] = reactions_view(st, m["id"].as_str().and_then(|id| kept.and_then(|k| k.get(id))));
    }
}

pub fn forward(inputs: &UnboundedSender<Input>, s: &Session, event: &Event) {
    let input = match event {
        Event::Ready => Input::Ready { scope: s.identity_scope(), me: s.server_user_id().unwrap_or_default(), mls: s.mls_capable() },
        Event::Members(_) | Event::DirectMessages { .. } | Event::DirectOpened(_) | Event::MessageRequests(_) => Input::Session(event.clone()),
        _ => return,
    };
    let _ = inputs.send(input);
}

pub fn send(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let refuse = |message: &str| Some(json!({ "type": "error", "message": message }));
    let Some(conversation_id) = text("conversation_id") else { return refuse("dm_send needs a conversation_id") };
    let mut wire = match (command.get("content"), text("text")) {
        (Some(Value::Object(c)), _) => Value::Object(c.clone()),
        (None, Some(body)) => json!({ "type": "message", "text": body, "replyTo": command.get("reply_to") }),
        _ => return refuse("dm_send needs text or a content object"),
    };
    if wire.get("replyTo").is_some_and(Value::is_null) {
        wire.as_object_mut().expect("an object").remove("replyTo");
    }
    if wire.get("id").is_none() {
        let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
        wire["id"] = json!(text("id").unwrap_or_else(|| gryt_core::bug_report::uuid_v4(random)));
    }
    wire["v"] = json!(dm_archive::VERSION);
    match dm_archive::read(wire.to_string().as_bytes()) {
        Read::Content(content) => {
            let local = command.get("local").and_then(Value::as_object).map(|l| l.iter().filter_map(|(id, p)| Some((id.clone(), p.as_str()?.to_string()))).collect()).unwrap_or_default();
            let _ = inputs.send(Input::Send { conversation_id, content, local });
            None
        }
        _ => refuse("dm_send takes content in the DM wire format"),
    }
}

pub fn group_send(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(conversation_id), Some(body)) = (text("conversation_id"), text("text")) else {
        return Some(json!({ "type": "error", "message": "group_send needs a conversation_id and text" }));
    };
    let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
    let id = text("id").unwrap_or_else(|| gryt_core::bug_report::uuid_v4(random));
    let plaintext_ok = command.get("plaintext_ok").and_then(Value::as_bool).unwrap_or(false);
    let _ = inputs.send(Input::GroupSend { conversation_id, id, text: body, reply_to: text("reply_to"), plaintext_ok, files: None });
    None
}

pub fn own(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let input = match (command.get("type").and_then(Value::as_str), text("device_id"), text("conversation_id")) {
        (Some("dm_devices"), _, _) => Input::OwnDevices,
        (Some("dm_device_remove"), Some(device_id), _) => Input::RemoveOwnDevice { device_id },
        (Some("dm_diagnose"), _, Some(conversation_id)) => Input::Diagnose { conversation_id },
        (Some("dm_preview_sign"), _, _) => {
            let key = text("key").and_then(|k| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(k).ok()).and_then(|k| <[u8; 32]>::try_from(k).ok());
            let Some(key) = key else { return Some(json!({ "type": "error", "message": "dm_preview_sign needs a 32-byte base64url key" })) };
            Input::SignDmPreview { key }
        }
        (Some(kind), _, _) => return Some(json!({ "type": "error", "message": format!("{kind} is missing a device_id or conversation_id") })),
        _ => return None,
    };
    let _ = inputs.send(input);
    None
}

pub fn mode(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(conversation_id), Some(peer)) = (text("conversation_id"), text("peer")) else {
        return Some(json!({ "type": "error", "message": "dm_mode needs a conversation_id and peer" }));
    };
    let _ = inputs.send(Input::Mode { conversation_id, peer });
    None
}

pub fn history(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let Some(conversation_id) = command.get("conversation_id").and_then(Value::as_str) else {
        return Some(json!({ "type": "error", "message": "dm_history needs a conversation_id" }));
    };
    let text = |key: &str| command[key].as_str().map(String::from);
    let page = Page { from: text("from"), older: command["older"] == true, through: text("through"), pictures: command["pictures"] == true };
    let _ = inputs.send(Input::History { conversation_id: conversation_id.into(), page });
    None
}

pub fn push_register(inputs: &UnboundedSender<Input>, host: &str, command: &Value, lists: crate::notify::Push) -> Option<Value> {
    let Some(token) = command.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return Some(json!({ "type": "error", "message": "push_register needs the device's push token" }));
    };
    let flag = |key: &str, default: bool| command.get(key).and_then(Value::as_bool).unwrap_or(default);
    let _ = inputs.send(Input::PushRegister(PushRequest {
        host: host.into(),
        relay_url: command.get("relay").and_then(Value::as_str).unwrap_or(PUSH_RELAY).into(),
        token: token.into(),
        android: flag("android", cfg!(target_os = "android")),
        sandbox: flag("sandbox", false),
        muted: lists.muted,
        loud: lists.loud,
        everyone: flag("everyone", true),
        dm_text: lists.dm_text,
    }));
    None
}

pub fn push_unregister(inputs: &UnboundedSender<Input>, host: &str, command: &Value) -> Option<Value> {
    let relay_url = command.get("relay").and_then(Value::as_str).unwrap_or(PUSH_RELAY).into();
    let _ = inputs.send(Input::PushUnregister { host: host.into(), relay_url });
    None
}

// For an account going out of use, with its servers disconnected: the relay stops delivering for all of them.
pub fn push_leave(storage: Option<Arc<crate::HostStorage>>, events: &crate::Events, command: &Value) -> Option<Value> {
    let done = json!({ "type": "push_left" });
    let Some(store) = storage.filter(|s| !load_push(&**s).caps.is_empty()) else { return Some(done) };
    let (events, relay_url) = (events.clone(), command["relay"].as_str().unwrap_or(PUSH_RELAY).to_string());
    crate::account::run("push-leave", move || async move {
        let mut state = load_push(&*store);
        gryt_core::push_client::leave(&mut state, &relay_url).await;
        let _ = gryt_session::storage::save_push(&*store, &state);
        crate::push(&events, done);
    });
    None
}

pub fn push_open(store: &dyn Storage, command: &Value) -> Value {
    let text = |key: &str| command.get(key).and_then(Value::as_str).unwrap_or_default();
    let state = load_push(store);
    let preview = state.open_push_preview(text("tag"), text("blob"));
    let open = match tap_target(preview.as_ref()) {
        Some(Tap::Friends) => json!({ "to": "friends" }),
        Some(Tap::You) => json!({ "to": "you" }),
        Some(Tap::Conversation { id, at }) => json!({ "to": "conversation", "id": id, "at": at }),
        Some(Tap::Channel { id, at }) => json!({ "to": "channel", "id": id, "at": at }),
        None => Value::Null,
    };
    // A friend request is counted from the friend list itself.
    if let (Some(p), Some(host), false) = (&preview, state.host_for_tag(text("tag")), open["to"] == "friends") {
        let kind = if open["to"] == "you" { "security" } else if p.dm { "dm" } else { "channel" };
        let id = p.m.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| format!("push/{}", crate::now_ms()));
        let conversation_id = open["id"].as_str().map(String::from);
        crate::inbox::add(Some(store), crate::inbox::Notice { id, kind: kind.into(), host: host.to_string(), conversation_id, sender: p.t.clone(), place: p.s.clone(), text: p.b.clone(), at: crate::now_ms(), ..Default::default() });
    }
    let preview = preview.map(|p| json!({ "t": p.t, "s": p.s, "b": p.b, "o": p.o, "m": p.m, "dm": p.dm }));
    json!({ "type": "push_preview", "tag": text("tag"), "host": state.host_for_tag(text("tag")), "preview": preview, "open": open })
}

pub fn contact_prefs(commands: &UnboundedSender<Command>, host: &str, command: &Value) -> Option<Value> {
    let rule = |key: &str| command.get(key).and_then(Value::as_str).and_then(Rule::parse);
    let (Some(messages), Some(calls)) = (rule("messages"), rule("calls")) else {
        return Some(json!({ "type": "error", "message": "contact_prefs needs messages and calls: everyone, friends or nobody" }));
    };
    let prefs = Prefs { messages, calls };
    gryt_session::let_in::store().set_prefs(host, prefs);
    let _ = commands.send(Command::SetContactPrefs(prefs));
    None
}

fn own_copies_unmarked(me: &str, event: &mut Value) {
    for key in ["messages", "parents"] {
        for m in event.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten() {
            if m.get("shared_by").and_then(Value::as_str) == Some(me) {
                m["shared_by"] = Value::Null;
            }
        }
    }
}

fn with_blocks(st: &ServerState, event: &mut Value) {
    let fill = |o: &mut Value, text: Option<String>| {
        let files = o["files"].as_array().map_or(0, Vec::len);
        o["quote"] = json!(crate::markdown::quote(st, text.as_deref().unwrap_or(""), files));
        if let Some(t) = text.as_deref() {
            // Previews come from the server, which must not learn what an encrypted message links to.
            o["links"] = json!(crate::previews::urls(t).into_iter().filter(|u| crate::cards::is_own(u)).collect::<Vec<_>>());
        }
        if let Some(d) = text.as_deref().and_then(|t| crate::markdown::draft(st, t)) {
            o["draft"] = json!(d);
        }
        if let Some(spans) = text.and_then(|t| crate::markdown::blocks(st, &t)) {
            o["blocks"] = spans;
        }
    };
    let text = |v: &Value| v.as_str().map(str::to_string);
    match event["type"].as_str() {
        Some("dm_message" | "dm_sent" | "dm_change") => {
            let t = text(&event["text"]).or_else(|| text(&event["content"]["text"]));
            fill(event, t);
        }
        Some("dm_history") => {
            for key in ["messages", "parents", "pending"] {
                for m in event[key].as_array_mut().into_iter().flatten() {
                    let t = text(&m["text"]);
                    fill(m, t);
                }
            }
        }
        _ => {}
    }
}

fn files(attachments: Option<&serde_json::Map<String, Value>>) -> Value {
    crate::sealed::dm_keys(attachments).iter().map(|(id, k)| crate::file_json(&crate::sealed::row(id, k), &|_, _| String::new())).collect()
}

const PAGE: usize = 60;

fn page_start(messages: &[dm_archive::Archived], page: &Page) -> usize {
    let at = |id: &Option<String>| id.as_ref().and_then(|id| messages.iter().position(|m| m.message_id == *id));
    let start = at(&page.from).map_or(messages.len().saturating_sub(PAGE), |i| i.saturating_sub(if page.older { PAGE } else { 0 }));
    at(&page.through).map_or(start, |i| start.min(i.saturating_sub(PAGE / 3)))
}

fn event_json(e: DmEvent) -> Value {
    match e {
        DmEvent::Requested | DmEvent::Latest { .. } | DmEvent::Keys(_) => Value::Null,
        DmEvent::Found { query, messages } => {
            let needle = query.trim().to_lowercase();
            let hit = |(c, m): (String, dm_archive::Archived)| json!({ "conversation_id": c, "message_id": m.message_id, "sender_id": m.sender_id, "text": gryt_core::dm_search::snippet(&m.text, &needle), "created_at": ms_to_iso(m.sent_at) });
            json!({ "type": "dm_found", "query": query, "hits": messages.into_iter().map(hit).collect::<Vec<_>>() })
        }
        DmEvent::Ready { device_id } => json!({ "type": "mls_ready", "device_id": device_id }),
        DmEvent::OtherIdentity { registered } => json!({ "type": "mls_other_identity", "registered": registered }),
        DmEvent::Removed => json!({ "type": "mls_removed" }),
        DmEvent::PushRegistered { dm_preview } => json!({ "type": "push_registered", "dm_preview": dm_preview }),
        DmEvent::History { conversation_id, messages, page, .. } if page.pictures => {
            let messages: Vec<Value> = messages.iter().filter(|m| m.attachments.is_some()).map(|m| json!({ "files": files(m.attachments.as_ref()) })).collect();
            json!({ "type": "dm_pictures", "conversation_id": conversation_id, "messages": messages })
        }
        DmEvent::History { conversation_id, messages, pending, page } => {
            let start = page_start(&messages, &page);
            let importers: BTreeSet<&str> = messages.iter().filter(|m| m.imported_from.is_some()).map(|m| m.sender_id.as_str()).collect();
            let importers = json!(importers);
            let row = |m: &dm_archive::Archived| json!({ "id": m.message_id, "sender_id": m.sender_id, "text": m.text, "sent_at": m.sent_at, "created_at": ms_to_iso(m.sent_at), "files": files(m.attachments.as_ref()), "reply_to": m.reply_to, "edited": m.edited_at.is_some(), "imported_from": m.imported_from, "shared_by": m.shared_by });
            let (before, shown) = messages.split_at(start);
            let answered: BTreeSet<&str> = shown.iter().filter_map(|m| m.reply_to.as_deref()).chain(pending.iter().filter_map(|o| o.reply_to.as_deref())).collect();
            let parents: Vec<Value> = before.iter().filter(|m| answered.contains(m.message_id.as_str())).map(row).collect();
            let messages: Vec<Value> = shown.iter().map(row).collect();
            let pending: Vec<Value> = pending.iter().map(|o| json!({ "id": o.id, "text": o.text, "at": o.at, "created_at": ms_to_iso(o.at), "reply_to": o.reply_to })).collect();
            json!({ "type": "dm_history", "conversation_id": conversation_id, "messages": messages, "parents": parents, "pending": pending, "has_older": start > 0, "importers": importers })
        }
        DmEvent::Imported { conversation_id } => json!({ "type": "dm_imported", "conversation_id": conversation_id }),
        DmEvent::Message { conversation_id, seq, sender, device, at, content, live } => {
            let wire: Value = serde_json::from_slice(&dm_archive::encode(&content)).unwrap_or_default();
            let kind = if matches!(content, Content::Message { .. }) { "dm_message" } else { "dm_change" };
            let mut e = json!({ "type": kind, "conversation_id": conversation_id, "seq": seq, "sender_id": sender, "device_id": device, "at": at, "created_at": ms_to_iso(at), "id": content.id(), "content": wire, "live": live });
            if let Content::Message { text, reply_to, attachments, .. } = &content {
                e["text"] = json!(text);
                e["reply_to"] = json!(reply_to);
                e["files"] = files(attachments.as_ref());
            }
            e
        }
        DmEvent::Mode { conversation_id, peer, mode, reason } => json!({ "type": "dm_mode", "conversation_id": conversation_id, "peer": peer, "mode": mode, "reason": reason }),
        DmEvent::Sent { conversation_id, id, seq, at, content } => {
            let wire: Value = serde_json::from_slice(&dm_archive::encode(&content)).unwrap_or_default();
            json!({ "type": "dm_sent", "conversation_id": conversation_id, "id": id, "seq": seq, "at": at, "created_at": ms_to_iso(at), "content": wire })
        }
        DmEvent::Waiting { conversation_id, id } => json!({ "type": "dm_waiting", "conversation_id": conversation_id, "id": id }),
        DmEvent::Failed { conversation_id, id, error } => json!({ "type": "dm_failed", "conversation_id": conversation_id, "id": id, "error": error }),
        DmEvent::GroupSent { conversation_id, id, sealed } => json!({ "type": "group_sent", "conversation_id": conversation_id, "id": id, "sealed": sealed }),
        DmEvent::GroupPlaintext { conversation_id, id, blocked } => {
            let blocked: Vec<Value> = blocked.iter().map(|(member, reason)| json!({ "member_id": member, "reason": reason })).collect();
            json!({ "type": "group_plaintext", "conversation_id": conversation_id, "id": id, "blocked": blocked })
        }
        DmEvent::Undecryptable { conversation_id, seq, reason } => json!({ "type": "dm_undecryptable", "conversation_id": conversation_id, "seq": seq, "reason": reason }),
        DmEvent::Lost { conversation_id, reason } => json!({ "type": "dm_lost", "conversation_id": conversation_id, "reason": reason }),
        DmEvent::Joined { conversation_id } => json!({ "type": "dm_joined", "conversation_id": conversation_id }),
        DmEvent::OwnDevices(Ok(list)) => {
            let devices: Vec<Value> = list.iter().map(|d| json!({ "device_id": d.device_id, "name": d.name, "added_at": d.added_at, "last_seen_at": d.last_seen_at, "this_device": d.this_device })).collect();
            json!({ "type": "dm_devices", "devices": devices })
        }
        DmEvent::OwnDevices(Err((error, message))) => json!({ "type": "dm_devices", "devices": null, "error": error, "message": message }),
        DmEvent::OwnDeviceRemoved { device_id, error } => {
            let (error, message) = error.map_or((None, None), |(e, m)| (Some(e), Some(m)));
            json!({ "type": "dm_device_removed", "device_id": device_id, "error": error, "message": message })
        }
        DmEvent::OwnDevicesChanged => json!({ "type": "dm_devices_changed" }),
        DmEvent::Diagnosis { conversation_id, details } => json!({ "type": "dm_diagnose", "conversation_id": conversation_id, "details": details }),
        DmEvent::DmPreviewSigned { key, signed } => {
            let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key);
            match signed {
                Ok((device_id, sig)) => json!({ "type": "dm_preview_signed", "key": key, "device_id": device_id, "sig": sig }),
                Err(error) => json!({ "type": "dm_preview_signed", "key": key, "device_id": null, "sig": null, "error": error }),
            }
        }
        DmEvent::Error(message) => json!({ "type": "mls_error", "message": message }),
        DmEvent::Codes { peer, code, compared_at, note } => json!({ "type": "dm_codes", "peer": peer, "code": code, "compared_at": compared_at, "note": note }),
        DmEvent::Told(text) => json!({ "type": "dm_told", "text": text }),
        DmEvent::DeviceLimit(on) => json!({ "type": "dm_device_limit", "on": on }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_opens_at_its_newest_page() {
        let list: Vec<dm_archive::Archived> = (0..200).map(|i| serde_json::from_value(json!({ "messageId": format!("m{i}"), "sentAt": i, "senderId": "a", "text": "hi", "replyTo": (i == 199).then_some("m3") })).unwrap()).collect();
        let id = |i: usize| Some(format!("m{i}"));
        let start = |page: Page| page_start(&list, &page);
        assert_eq!(start(Page::default()), 140);
        assert_eq!(start(Page { from: id(140), ..Default::default() }), 140);
        assert_eq!([start(Page { from: id(140), older: true, ..Default::default() }), start(Page { from: id(30), older: true, ..Default::default() })], [80, 0]);
        assert_eq!([start(Page { from: id(140), through: id(50), ..Default::default() }), start(Page { from: id(20), through: id(50), ..Default::default() })], [30, 20]);
        assert_eq!(start(Page { from: Some("gone".into()), ..Default::default() }), 140);
        let e = event_json(DmEvent::History { conversation_id: "c".into(), messages: list.clone(), pending: vec![], page: Page::default() });
        assert_eq!((e["messages"].as_array().unwrap().len(), &e["has_older"], &e["parents"][0]["id"]), (60, &json!(true), &json!("m3")));
    }

    #[test]
    fn a_new_key_is_told_once_and_goes_when_its_trusted() {
        let (mut st, mut before, host) = (ServerState::default(), HashSet::new(), "new-key.test");
        let chat = serde_json::from_value(json!({ "conversation_id": "c", "kind": "dm", "other": { "server_user_id": "u", "nickname": "Wren" } })).unwrap();
        gryt_session::dm_feeds::store().set_host(host, vec![chat]);
        let v = |k: u8| gryt_core::dm_binding::Verified { dm_public_key: [k; 32], identity_thumbprint: format!("t{k}"), scope: "s".into(), signed_at: 0.0, proven: false, prev: None };
        let pin = gryt_core::peer_pins::pin_peer_key(&mut Default::default(), "s", "u", &v(1), 1);
        let states = |decision| BTreeMap::from([("u".to_string(), MemberKeyState { decision, is_self: false, own_key_rewritten: None, person_key: gryt_core::peer_pins::PersonDecision::None, own_person_key_rewritten: None })]);
        let changed = Decision::Changed { verified: v(2), pin: pin.clone(), changed_identity: true, changed_key: true };
        let n = key_notices(&mut st, host, states(changed.clone()), &mut before, false);
        assert!(n[0]["text"].as_str().unwrap().starts_with("Wren has a new key"));
        assert_eq!(n[0]["actions"], json!([{ "label": "Compare codes", "action": "compare" }]));
        assert!(key_notices(&mut st, host, states(changed), &mut before, false).is_empty());
        let n = key_notices(&mut st, host, states(Decision::Known { verified: v(1), pin }), &mut before, false);
        assert_eq!((n.len(), &n[0]["text"], &n[0]["actions"]), (1, &Value::Null, &json!([])));
    }

    #[test]
    fn a_dm_problem_gives_the_desktops_notice_and_a_history_copy_clears_it() {
        let (mut st, mut limit, host) = (ServerState::default(), false, "notices.test");
        let missing = DmEvent::Undecryptable { conversation_id: "c".into(), seq: 4, reason: "unreadable".into() };
        let n = notices(&mut st, host, &missing, &mut limit);
        assert_eq!(n[0]["text"], "1 message couldn't be opened on this device. them has it and can send you a copy.");
        assert_eq!(n[0]["actions"], json!([{ "label": "Ask them for their copy", "action": "ask_copy" }]));
        let copy = Content::History { id: "h".into(), entries: vec![] };
        let n = notices(&mut st, host, &DmEvent::Message { conversation_id: "c".into(), seq: 5, sender: "u".into(), device: "d".into(), at: 0, content: copy, live: true }, &mut limit);
        assert_eq!((&n[0]["text"], &n[0]["actions"]), (&Value::Null, &json!([])));
        let n = notices(&mut st, host, &DmEvent::DeviceLimit(true), &mut limit);
        assert_eq!(n[0]["actions"][0]["action"], "remove_devices");
        assert!(notices(&mut st, host, &DmEvent::DeviceLimit(true), &mut limit).is_empty());
        let n = notices(&mut st, host, &DmEvent::Lost { conversation_id: "c".into(), reason: "not_added".into() }, &mut limit);
        assert_eq!(n[0]["actions"], json!([{ "label": "Show code", "action": "compare" }, { "label": "Ask again", "action": "ask" }]));
    }

    #[test]
    fn dm_text_gets_the_same_blocks_as_a_channel() {
        let st = ServerState { me: "me".into(), ..Default::default() };
        let mut e = json!({ "type": "dm_history", "messages": [{ "text": "hi [@Me](mention:me)" }, { "text": "plain" }], "pending": [] });
        with_blocks(&st, &mut e);
        assert_eq!(e["messages"][0]["blocks"][0]["runs"], json!([{ "text": "hi " }, { "text": "@Me", "style": "hit" }]));
        assert!(e["messages"][1].get("blocks").is_none());
        assert_eq!((&e["messages"][0]["draft"], e["messages"][1].get("draft")), (&json!("hi @Me"), None));
        let mut sent = json!({ "type": "dm_sent", "content": { "text": "[@Me](mention:me)" } });
        with_blocks(&st, &mut sent);
        assert_eq!(sent["blocks"][0]["runs"][0]["style"], "hit");
    }

    #[test]
    fn only_gryts_own_links_in_a_dm_make_cards() {
        let mut e = json!({ "type": "dm_history", "messages": [{ "text": "look https://gryt.chat/invite?host=a.example&code=x https://github.com/a/b" }], "pending": [{ "text": "plain" }] });
        with_blocks(&ServerState::default(), &mut e);
        assert_eq!(e["messages"][0]["links"], json!(["https://gryt.chat/invite?host=a.example&code=x"]));
        assert_eq!(e["pending"][0]["links"], json!([]));
    }

    #[test]
    fn a_dm_reply_keeps_its_parent_and_every_message_gets_a_quote() {
        let st = ServerState::default();
        let content = Content::Message { id: "m2".into(), text: "yes **please**".into(), reply_to: Some("m1".into()), attachments: None };
        let mut e = event_json(DmEvent::Message { conversation_id: "c".into(), seq: 2, sender: "u".into(), device: "d".into(), at: 0, content, live: true });
        with_blocks(&st, &mut e);
        assert_eq!((&e["reply_to"], &e["quote"]), (&json!("m1"), &json!("yes please")));
        let o = dm_archive::Outboxed { conversation_id: "c".into(), id: "m3".into(), text: String::new(), reply_to: Some("m2".into()), at: 0, ..Default::default() };
        let mut h = event_json(DmEvent::History { conversation_id: "c".into(), messages: vec![], pending: vec![o], page: Page::default() });
        with_blocks(&st, &mut h);
        assert_eq!((&h["pending"][0]["reply_to"], &h["pending"][0]["quote"]), (&json!("m2"), &json!("a message")));
    }

    #[test]
    fn an_edit_carries_its_new_blocks_and_history_says_what_was_edited() {
        let st = ServerState { me: "me".into(), ..Default::default() };
        let content = Content::Edit { id: "m1".into(), text: "now **bold**".into(), attachments: None };
        let mut e = event_json(DmEvent::Message { conversation_id: "c".into(), seq: 3, sender: "u".into(), device: "d".into(), at: 0, content, live: true });
        with_blocks(&st, &mut e);
        assert_eq!((&e["type"], &e["id"], &e["content"]["type"], &e["quote"]), (&json!("dm_change"), &json!("m1"), &json!("edit"), &json!("now bold")));
        assert!(e["blocks"].is_array());
        let mut archive = dm_archive::Archive::default();
        archive.apply("c", "u", None, Content::Message { id: "m1".into(), text: "old".into(), reply_to: None, attachments: None }, 1);
        archive.apply("c", "u", None, Content::Edit { id: "m1".into(), text: "new".into(), attachments: None }, 2);
        let messages = archive.conversations.get("c").cloned().unwrap_or_default();
        let h = event_json(DmEvent::History { conversation_id: "c".into(), messages, pending: vec![], page: Page::default() });
        assert_eq!((&h["messages"][0]["text"], &h["messages"][0]["edited"]), (&json!("new"), &json!(true)));
    }

    #[test]
    fn a_copy_from_my_own_device_is_not_marked_as_shared() {
        let mut e = json!({ "type": "dm_history", "messages": [{ "shared_by": "me" }, { "shared_by": "friend" }, { "shared_by": null }], "parents": [{ "shared_by": "me" }] });
        super::own_copies_unmarked("me", &mut e);
        assert_eq!(e["messages"], json!([{ "shared_by": null }, { "shared_by": "friend" }, { "shared_by": null }]));
        assert_eq!(e["parents"], json!([{ "shared_by": null }]));
        let mut sent = json!({ "type": "dm_sent" });
        super::own_copies_unmarked("me", &mut sent);
        assert_eq!(sent, json!({ "type": "dm_sent" }));
    }

    #[test]
    fn an_import_that_arrives_carries_its_entries() {
        let content = Content::Import { id: "i1".into(), entries: vec![] };
        let e = event_json(DmEvent::Message { conversation_id: "c".into(), seq: 4, sender: "u".into(), device: "d".into(), at: 0, content, live: true });
        assert_eq!((&e["type"], &e["content"]["type"], &e["content"]["id"]), (&json!("dm_change"), &json!("import"), &json!("i1")));
        assert!(e["content"]["entries"].is_array());
    }

    #[test]
    fn own_device_commands_reach_the_driver_and_bad_ones_are_refused() {
        let (tx, mut rx) = unbounded_channel();
        assert_eq!(own(&tx, &json!({ "type": "dm_device_remove", "device_id": "d2" })), None);
        assert!(matches!(rx.try_recv(), Ok(Input::RemoveOwnDevice { device_id }) if device_id == "d2"));
        let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 32]);
        assert_eq!(own(&tx, &json!({ "type": "dm_preview_sign", "key": key })), None);
        assert!(matches!(rx.try_recv(), Ok(Input::SignDmPreview { key }) if key == [7u8; 32]));
        assert_eq!(own(&tx, &json!({ "type": "dm_preview_sign", "key": "short" })).unwrap()["type"], "error");
        assert_eq!(own(&tx, &json!({ "type": "dm_diagnose" })).unwrap()["type"], "error");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_dm_file_comes_out_sealed_with_no_link() {
        let (_, key) = gryt_core::sealed_attachment::seal(b"x", "c", Some("cat.png"), Some("image/png"), Some((4, 3)));
        let attachments = [("f1".to_string(), serde_json::to_value(&key).unwrap())].into_iter().collect();
        let content = Content::Message { id: "m".into(), text: String::new(), reply_to: None, attachments: Some(attachments) };
        let e = event_json(DmEvent::Message { conversation_id: "c".into(), seq: 1, sender: "u".into(), device: "d".into(), at: 0, content, live: true });
        let f = &e["files"][0];
        assert_eq!((&f["id"], &f["state"], &f["sealed"], &f["width"], &f["url"], &f["full"]), (&json!("f1"), &json!("image"), &json!(true), &json!(4), &Value::Null, &Value::Null));
    }

    #[test]
    fn waiting_messages_carry_a_time_the_apps_can_read() {
        let o = dm_archive::Outboxed { conversation_id: "c".into(), id: "m".into(), text: "hi".into(), reply_to: None, at: 1_764_806_400_000, ..Default::default() };
        let e = event_json(DmEvent::History { conversation_id: "c".into(), messages: vec![], pending: vec![o], page: Page::default() });
        assert_eq!(e["pending"][0]["created_at"], ms_to_iso(1_764_806_400_000));
        assert!(e["pending"][0]["created_at"].as_str().unwrap().starts_with("2025-12-04T"));
    }

    #[test]
    fn a_dm_reaction_comes_out_whole_and_react_takes_yours_back() {
        let st = ServerState { me: "me".into(), ..Default::default() };
        let kept = Reactions::default();
        let m: dm_archive::Archived = serde_json::from_value(json!({ "messageId": "m1", "sentAt": 1, "senderId": "them", "text": "hi", "reactions": [{ "src": "🦉", "amount": 1, "users": ["them"] }] })).unwrap();
        assert_eq!(track(&kept, "me", &DmEvent::History { conversation_id: "c".into(), messages: vec![m], pending: vec![], page: Page::default() }), None);
        let mut history = json!({ "type": "dm_history", "conversation_id": "c", "messages": [{ "id": "m1" }] });
        with_reactions(&st, &kept, &mut history);
        assert_eq!(history["messages"][0]["reactions"][0]["label"], "🦉, 1");
        let (tx, mut rx) = unbounded_channel();
        assert!(react(&tx, &kept, "me", "c", "m1", "🦉"));
        assert!(matches!(rx.try_recv(), Ok(Input::Send { content: Content::Reaction { add: true, .. }, .. })));
        let sent = DmEvent::Sent { conversation_id: "c".into(), id: "m1".into(), seq: 2, at: 2, content: Content::Reaction { id: "m1".into(), emoji: "🦉".into(), add: true } };
        assert_eq!(track(&kept, "me", &sent), Some(("c".into(), "m1".into())));
        assert_eq!(reactions_json(&st, &kept, "c", "m1")["reactions"][0]["label"], "🦉, 2, including you");
        assert!(react(&tx, &kept, "me", "c", "m1", "🦉"));
        assert!(matches!(rx.try_recv(), Ok(Input::Send { content: Content::Reaction { add: false, .. }, .. })));
        assert!(!react(&tx, &kept, "me", "grp", "m1", "🦉"));
    }

    #[test]
    fn sending_takes_history_and_imports_too() {
        let (tx, mut rx) = unbounded_channel();
        assert_eq!(send(&tx, &json!({ "conversation_id": "c", "content": { "type": "history", "id": "h1", "entries": [{ "id": "m1", "senderId": "u", "sentAt": 1, "text": "old" }] } })), None);
        assert!(matches!(rx.try_recv(), Ok(Input::Send { content: Content::History { .. }, .. })));
    }

    #[test]
    fn a_preview_key_the_core_cant_sign_yet_still_gets_an_answer() {
        let e = event_json(DmEvent::DmPreviewSigned { key: [0; 32], signed: Err("not_ready".into()) });
        assert_eq!((e["type"].clone(), e["sig"].clone(), e["error"].clone()), (json!("dm_preview_signed"), Value::Null, json!("not_ready")));
    }

    #[test]
    fn a_push_opens_with_its_server_and_where_a_tap_goes() {
        let rows: Vec<Value> = include_str!("../../gryt-core/tests/push_fixtures.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).filter(|r: &Value| r["kind"] == "openPush").collect();
        let opened = |r: &Value| {
            let store = crate::test_store::Memory::default();
            store.put("push", r["state"].to_string().as_bytes()).unwrap();
            push_open(&store, &json!({ "tag": r["tag"], "blob": r["blob"] }))
        };
        let channel = rows.iter().find(|r| r["out"]["o"] == "ch1").unwrap();
        let e = opened(channel);
        assert_eq!((e["host"].clone(), e["preview"]["t"].clone(), e["open"].clone()), (json!("a"), json!("Ann"), json!({ "to": "channel", "id": "ch1", "at": null })));
        let dm = rows.iter().find(|r| r["out"]["d"] == 1).unwrap();
        assert_eq!(opened(dm)["open"], json!({ "to": "conversation", "id": "dm_1", "at": null }));
        let wrong_key = opened(rows.iter().find(|r| r["out"].is_null() && r["tag"] == "03f2962a5a881cf9").unwrap());
        assert_eq!((wrong_key["host"].clone(), wrong_key["preview"].clone(), wrong_key["open"].clone()), (json!("b"), Value::Null, Value::Null));
    }

    #[test]
    fn problems_and_devices_come_out_as_events() {
        assert_eq!(event_json(DmEvent::Lost { conversation_id: "c".into(), reason: "out_of_sync".into() }), json!({ "type": "dm_lost", "conversation_id": "c", "reason": "out_of_sync" }));
        let d = gryt_core::mls_driver::OwnDevice { device_id: "d1".into(), name: Some("Phone".into()), added_at: None, last_seen_at: None, this_device: true };
        assert_eq!(event_json(DmEvent::OwnDevices(Ok(vec![d])))["devices"][0], json!({ "device_id": "d1", "name": "Phone", "added_at": null, "last_seen_at": null, "this_device": true }));
    }
}
