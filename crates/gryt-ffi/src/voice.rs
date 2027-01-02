use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use gryt_core::protocol::VoiceGrant;
use gryt_core::session::Command;
use gryt_core::sfu::PERIOD_FRAMES;
use gryt_core::user_store::{self, UserStore};
use gryt_session::state::ServerState;
use gryt_session::storage::Storage;
use gryt_session::voice::{parse, Line, Report};
use gryt_voice_engine::Engine as Linked;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::{push, Events};

pub(crate) type Senders = Arc<Mutex<HashMap<u64, String>>>;

pub(crate) fn senders(call: &Calls) -> Senders {
    call.lock().expect("call").senders.clone()
}

pub(crate) fn carried(senders: &Senders) -> impl Fn(&str) -> bool {
    let users: std::collections::HashSet<String> = senders.lock().expect("senders").values().cloned().collect();
    move |u| users.contains(u)
}

fn same_users(a: &HashMap<u64, String>, b: &HashMap<u64, String>) -> bool {
    let users = |m: &HashMap<u64, String>| m.values().cloned().collect::<std::collections::BTreeSet<_>>();
    users(a) == users(b)
}

// The phone app's call sounds; the apps play them when Play sounds is on.
pub(crate) fn sound(events: &Events, name: &str) {
    push(events, json!({ "type": "sound", "sound": name }));
}

// Somebody joining or leaving the call you're in, counted only while you're listed in it yourself.
pub(crate) fn peer_sound(st: &ServerState, before: &[(String, Vec<String>)]) -> Option<&'static str> {
    let call = st.in_voice.as_deref()?;
    let others = |list: &[(String, Vec<String>)]| list.iter().find(|(c, ids)| c == call && ids.contains(&st.me)).map(|(_, ids)| ids.len());
    let (was, now) = (others(before)?, others(&st.call_members)?);
    (now != was).then_some(if now > was { "peer-join" } else { "peer-leave" })
}

#[derive(Default)]
pub(crate) struct Call {
    engine: Option<Arc<Linked>>,
    senders: Senders,
    sfu: Option<tokio::task::AbortHandle>,
    volumes: BTreeMap<String, u32>,
    muted: bool,
    deafened: bool,
    quiet: bool,
    wanted: Option<String>,
    retries: u32,
    asking: bool,
    generation: u64,
    online: bool,
    stream: Option<String>,
    video: crate::video::Video,
}

// As @gryt/voice's useSFU: five tries, 1.5 s doubling to at most 10 s, none spent while signalling is down.
const RETRIES: u32 = 5;

fn backoff(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_millis((1500u64 << (attempt.max(1) - 1).min(4)).min(10_000))
}

pub(crate) type Calls = Arc<Mutex<Call>>;

pub(crate) fn with_video(video: crate::video::Video) -> Calls {
    Arc::new(Mutex::new(Call { video, ..Default::default() }))
}

fn error(message: &str) -> Option<Value> {
    Some(json!({ "type": "error", "message": message }))
}

fn report_json(r: &Report, senders: &HashMap<u64, String>) -> Value {
    let user = |id: &u32| senders.get(&u64::from(*id)).cloned();
    let by_user = |m: &HashMap<u32, f32>| m.iter().filter_map(|(id, v)| Some((user(id)?, json!(v)))).collect::<Map<_, _>>();
    let speaking: Vec<String> = r.speaking.iter().filter_map(user).collect();
    json!({ "type": "voice_report", "route": r.route, "mic_db": r.mic_db, "mic_speaking": r.mic_speaking, "levels": by_user(&r.levels), "buffered": by_user(&r.buffered), "rtt": by_user(&r.rtt), "concealed": by_user(&r.concealed), "speaking": speaking })
}

fn engine(events: &Events, senders: &Senders) -> Option<Linked> {
    let (events, senders) = (events.clone(), senders.clone());
    Linked::new(move |line| {
        let event = match parse(line) {
            Some(Line::Started(ok)) => {
                if ok {
                    sound(&events, "connect");
                }
                json!({ "type": "voice_started", "ok": ok })
            }
            Some(Line::Report(r)) => report_json(&r, &senders.lock().expect("senders")),
            _ => return,
        };
        push(&events, event);
    })
}

// As @gryt/voice's transportBitrate with no choice of the person's own: the most the engine sends, under the channel's cap.
fn seat_bitrate(channel_max: Option<i64>) -> i64 {
    const MAX: i64 = 510_000;
    channel_max.filter(|&m| m > 0).map_or(MAX, |m| m.min(MAX))
}

fn voice_state(call: &Call) -> Command {
    Command::VoiceState { muted: call.muted, deafened: call.deafened, afk: false }
}

fn levels(call: &Call) -> [String; 2] {
    [format!("sending {}", u8::from(!call.muted && !call.deafened && !call.quiet)), format!("output {}", if call.deafened { 0 } else { 1 })]
}

// Monitor mode: the mic's levels with no call and nothing sent. Ignored by an engine that's in a call, so it gets its own.
pub(crate) fn mic_test(slot: &Mutex<Option<Linked>>, events: &Events, command: &Value) -> Option<Value> {
    let mut slot = slot.lock().expect("mic test");
    *slot = None;
    if !command.get("on").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let events = events.clone();
    let Some(engine) = Linked::new(move |line| {
        if let Some(Line::Report(r)) = parse(line) {
            push(&events, json!({ "type": "mic_level", "db": r.mic_db, "speaking": r.mic_speaking }));
        }
    }) else {
        return error("this build has no voice engine");
    };
    if let Some(mic) = command.get("mic").and_then(Value::as_str) {
        engine.command(&format!("mic {mic}"));
    }
    engine.command("monitor 1");
    *slot = Some(engine);
    None
}

fn stored(store: Option<&dyn Storage>) -> UserStore {
    let volumes = store.and_then(|s| s.get(user_store::USER_VOLUMES).ok().flatten()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    UserStore(Map::from_iter([(user_store::USER_VOLUMES.to_string(), volumes)]))
}

// Everybody the SFU has named, so one set back to 100 is told too.
fn gains(senders: &HashMap<u64, String>, volumes: &BTreeMap<String, u32>) -> String {
    let mut line = String::from("gains");
    for (id, user) in senders {
        line += &format!(" {id}={}", user_store::user_volume_gain(volumes, user));
    }
    line
}

// How loud one person is for you, on this phone. With no percent it only reads them back.
pub(crate) fn volume(call: Option<&Calls>, store: Option<&dyn Storage>, command: &Value) -> Option<Value> {
    let mut kept = stored(store);
    if let Some(user) = command.get("server_user_id").and_then(Value::as_str) {
        let percent = command.get("percent").and_then(Value::as_u64).map(|p| p.min(u64::from(user_store::USER_VOLUME_MAX)) as u32);
        user_store::set_user_volume(&mut kept, user, percent);
        let saved = store.map(|s| s.put(user_store::USER_VOLUMES, kept.get(user_store::USER_VOLUMES, json!({})).to_string().as_bytes()));
        if let Some(Err(why)) = saved {
            return error(&why);
        }
    }
    let volumes = user_store::user_volumes(&kept);
    if let Some(call) = call {
        let (engine, senders) = {
            let mut c = call.lock().expect("call");
            c.volumes = volumes.clone();
            (c.engine.clone(), c.senders.clone())
        };
        let line = gains(&senders.lock().expect("senders"), &volumes);
        engine.iter().for_each(|e| e.command(&line));
    }
    Some(json!({ "type": "user_volumes", "volumes": volumes }))
}

pub(crate) fn join(call: &Calls, store: Option<&dyn Storage>, events: &Events, state: &Mutex<ServerState>, commands: &UnboundedSender<Command>, command: &Value) -> Option<Value> {
    let Some(channel) = command.get("channel_id").and_then(Value::as_str) else { return error("voice_join needs a channel_id") };
    let engine = {
        let mut c = call.lock().expect("call");
        if c.engine.is_none() {
            c.engine = engine(events, &c.senders).map(Arc::new);
        }
        if c.engine.is_some() {
            c.generation = c.generation.wrapping_add(1);
            (c.wanted, c.retries, c.asking) = (Some(channel.to_string()), 0, true);
        }
        c.volumes = user_store::user_volumes(&stored(store));
        c.engine.clone()
    };
    let Some(engine) = engine else { return error("this build has no voice engine") };
    if let Some(mic) = command.get("mic").and_then(Value::as_str) {
        engine.command(&format!("mic {mic}"));
    }
    engine.command(&format!("session {}", command.get("session").and_then(Value::as_str).unwrap_or("own")));
    state.lock().expect("state").in_voice = Some(channel.to_string());
    let _ = commands.send(Command::JoinVoice(channel.to_string()));
    None
}

pub(crate) fn granted(call: &Calls, events: &Events, state: &Mutex<ServerState>, commands: &UnboundedSender<Command>, grant: VoiceGrant, redraw: Arc<dyn Fn() + Send + Sync>) {
    let mut c = call.lock().expect("call");
    let channel_max = c.wanted.as_ref().and_then(|id| state.lock().expect("state").channels.iter().find(|ch| &ch.id == id).and_then(|ch| ch.max_bitrate));
    c.generation = c.generation.wrapping_add(1);
    c.asking = false;
    let Some(engine) = c.engine.clone() else { return };
    if let Some(old) = c.sfu.take() {
        old.abort();
    }
    let (calls, events, commands, video) = (call.clone(), events.clone(), commands.clone(), c.video.clone());
    c.sfu = Some(
        tokio::spawn(async move {
            match gryt_core::sfu::join(&grant).await {
                Ok((udp, link)) => {
                    engine.command(&format!("bitrate {}", seat_bitrate(channel_max)));
                    engine.command(&udp.start_line(PERIOD_FRAMES));
                    let stream = format!("gryt-voice:{}", udp.session);
                    let _ = commands.send(Command::VoiceStream(stream.clone()));
                    let (senders, after) = {
                        let mut c = calls.lock().expect("call");
                        (c.retries, c.stream) = (0, Some(stream));
                        let _ = commands.send(voice_state(&c));
                        (c.senders.clone(), levels(&c))
                    };
                    for line in after {
                        engine.command(&line);
                    }
                    let (offer, seen) = (link.video.clone(), video.clone());
                    let (named, loud) = (engine.clone(), calls.clone());
                    let receive = async move {
                        if let Some(offer) = offer {
                            crate::video::run(offer, video, engine).await;
                        }
                        std::future::pending::<()>().await
                    };
                    let alive = link.keep_alive_with_video(|s| {
                        named.command(&gains(&s, &loud.lock().expect("call").volumes));
                        let moved = !same_users(&senders.lock().expect("senders"), &s);
                        *senders.lock().expect("senders") = s;
                        if moved {
                            redraw();
                        }
                    }, |s| crate::video::set_senders(&seen, s));
                    tokio::select! { _ = alive => {}, _ = receive => {} }
                    calls.lock().expect("call").stream = None;
                    lost(&calls, &events, &commands, "the SFU closed the connection".into()).await;
                }
                Err(e) => lost(&calls, &events, &commands, e.to_string()).await,
            }
        })
        .abort_handle(),
    );
}

enum Next {
    Fail,
    GiveUp,
    Wait,
    Retry(std::time::Duration, u64),
}

async fn lost(call: &Calls, events: &Events, commands: &UnboundedSender<Command>, message: String) {
    let next = {
        let mut c = call.lock().expect("call");
        match () {
            _ if c.wanted.is_none() => Next::Fail,
            _ if !c.online => Next::Wait,
            _ if c.retries >= RETRIES => Next::GiveUp,
            _ => {
                c.retries += 1;
                Next::Retry(backoff(c.retries), c.generation)
            }
        }
    };
    let (wait, generation) = match next {
        Next::Fail => {
            sound(events, "voice-failed");
            return push(events, json!({ "type": "voice_failed", "message": message }));
        }
        Next::GiveUp => {
            // As @gryt/voice's cleanup: the engine stops, and the server drops us from the channel and our stream.
            dropped(call);
            let _ = commands.send(Command::VoiceJoined(false));
            let _ = commands.send(Command::VoiceStream(String::new()));
            sound(events, "voice-failed");
            return push(events, json!({ "type": "voice_failed", "message": message }));
        }
        Next::Wait => return push(events, json!({ "type": "voice_reconnecting", "message": message })),
        Next::Retry(wait, generation) => (wait, generation),
    };
    push(events, json!({ "type": "voice_reconnecting", "message": message }));
    tokio::time::sleep(wait).await;
    let channel = {
        let mut c = call.lock().expect("call");
        let channel = c.wanted.clone().filter(|_| c.online && c.generation == generation);
        c.asking |= channel.is_some();
        channel
    };
    if let Some(channel) = channel {
        let _ = commands.send(Command::JoinVoice(channel));
    }
}

pub(crate) fn offline(call: &Calls) {
    let mut c = call.lock().expect("call");
    c.generation = c.generation.wrapping_add(1);
    c.online = false;
    c.asking = false;
}

// A live SFU link only needs the server told again (the server keys us by socket); otherwise ask for the seat.
pub(crate) fn reconnected(call: &Calls, events: &Events, state: &Mutex<ServerState>, commands: &UnboundedSender<Command>) {
    let (channel, live, said) = {
        let mut c = call.lock().expect("call");
        if c.online && c.asking { return; }
        c.generation = c.generation.wrapping_add(1);
        c.online = true;
        let live = c.stream.clone().filter(|_| c.sfu.as_ref().is_some_and(|s| !s.is_finished()));
        c.asking |= c.wanted.is_some() && live.is_none();
        (c.wanted.clone(), live, voice_state(&c))
    };
    let Some(channel) = channel else { return };
    if let Some(stream) = live {
        let _ = commands.send(Command::VoiceJoined(true));
        let _ = commands.send(Command::VoiceStream(stream));
        let _ = commands.send(said);
        return push(events, json!({ "type": "voice_resumed" }));
    }
    state.lock().expect("state").in_voice = Some(channel.clone());
    push(events, json!({ "type": "voice_reconnecting", "message": null }));
    let _ = commands.send(Command::JoinVoice(channel));
}

// A refusal while asking for the seat ends the call for good, so a reconnect doesn't ask again.
pub(crate) fn refused(call: &Calls) {
    let asked = std::mem::take(&mut call.lock().expect("call").asking);
    if asked {
        dropped(call);
    }
}

pub(crate) fn dropped(call: &Calls) {
    let mut c = call.lock().expect("call");
    (c.wanted, c.asking, c.stream) = (None, false, None);
    drop(c);
    stop(call);
}

pub(crate) fn stop(call: &Calls) {
    let (engine, sfu) = {
        let mut c = call.lock().expect("call");
        c.senders.lock().expect("senders").clear();
        (c.engine.clone(), c.sfu.take())
    };
    if let Some(sfu) = sfu {
        sfu.abort();
    }
    if let Some(engine) = engine {
        engine.command("stop");
    }
}

pub(crate) fn leave(call: &Calls, state: &Mutex<ServerState>, commands: &UnboundedSender<Command>) -> Option<Value> {
    dropped(call);
    let status = state.lock().expect("state").hang_up("left");
    let _ = commands.send(Command::VoiceJoined(false));
    Some(json!({ "type": "voice_left", "status": status }))
}

pub(crate) fn mute(call: &Calls, commands: &UnboundedSender<Command>, command: &Value) -> Option<Value> {
    let flag = |key: &str, or: bool| command.get(key).and_then(Value::as_bool).unwrap_or(or);
    let (muted, deafened, talking) = (flag("muted", false), flag("deafened", false), flag("talking", true));
    let (engine, lines) = {
        let mut c = call.lock().expect("call");
        (c.muted, c.deafened, c.quiet) = (muted, deafened, !talking);
        (c.engine.clone(), levels(&c))
    };
    for line in lines {
        engine.iter().for_each(|e| e.command(&line));
    }
    let _ = commands.send(Command::VoiceState { muted, deafened, afk: false });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peer_sound_only_plays_for_changes_in_your_own_call() {
        let mut st = ServerState { me: "me".into(), in_voice: Some("v".into()), ..Default::default() };
        let list = |ids: &[&str]| vec![("v".to_string(), ids.iter().map(|s| s.to_string()).collect::<Vec<_>>())];
        st.call_members = list(&["me", "kari"]);
        assert_eq!(peer_sound(&st, &list(&["kari"])), None);
        assert_eq!(peer_sound(&st, &list(&["me"])), Some("peer-join"));
        st.call_members = list(&["me"]);
        assert_eq!(peer_sound(&st, &list(&["me", "kari"])), Some("peer-leave"));
        assert_eq!(peer_sound(&st, &list(&["me"])), None);
        st.in_voice = None;
        assert_eq!(peer_sound(&st, &list(&["me", "kari"])), None);
    }

    #[test]
    fn a_volume_is_kept_and_everybody_named_gets_one() {
        let store = crate::test_store::Memory::default();
        let say = |command: Value| volume(None, Some(&store), &command).unwrap()["volumes"].clone();
        assert_eq!(say(json!({})), json!({}));
        assert_eq!(say(json!({ "server_user_id": "kari", "percent": 150 })), json!({ "kari": 150 }));
        assert_eq!(say(json!({ "server_user_id": "per", "percent": 900 })), json!({ "kari": 150, "per": 200 }));
        assert_eq!(say(json!({ "server_user_id": "per", "percent": null })), json!({ "kari": 150 }));
        let volumes = user_store::user_volumes(&stored(Some(&store)));
        assert_eq!(gains(&HashMap::from([(7, "kari".to_string())]), &volumes), "gains 7=1.5");
        assert_eq!(gains(&HashMap::from([(9, "per".to_string())]), &volumes), "gains 9=1");
    }

    #[test]
    fn a_report_names_people_by_user_and_leaves_out_senders_it_cannot_name() {
        let Some(Line::Report(r)) = parse("r 0 -30.0 1 l=7:-20.0,9:-50.0 b=7:22.0 s=7,9 t=7:18.0 c=7:3,9:1") else { panic!("not a report") };
        let senders = HashMap::from([(7, "kari".to_string())]);
        assert_eq!(
            report_json(&r, &senders),
            json!({ "type": "voice_report", "route": 0, "mic_db": -30.0, "mic_speaking": true, "levels": { "kari": -20.0 }, "buffered": { "kari": 22.0 }, "rtt": { "kari": 18.0 }, "concealed": { "kari": 3.0 }, "speaking": ["kari"] })
        );
    }

    fn online(wanted: &str) -> Calls {
        let call = Calls::default();
        let mut c = call.lock().unwrap();
        (c.wanted, c.online) = (Some(wanted.into()), true);
        drop(c);
        call
    }

    fn kinds(events: &Events) -> Vec<String> {
        events.lock().unwrap().queue.drain(..).map(|e| e["type"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn a_lost_call_backs_off_like_use_sfu_then_gives_up() {
        assert_eq!((1..=6).map(|n| backoff(n).as_millis()).collect::<Vec<_>>(), [1500, 3000, 6000, 10_000, 10_000, 10_000]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        let (call, events) = (online("v"), Events::default());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        for _ in 0..RETRIES {
            rt.block_on(lost(&call, &events, &tx, "gone".into()));
            assert_eq!(kinds(&events), ["voice_reconnecting"]);
            assert!(matches!(rx.try_recv(), Ok(Command::JoinVoice(ch)) if ch == "v"));
        }
        rt.block_on(lost(&call, &events, &tx, "gone".into()));
        assert_eq!(kinds(&events), ["sound", "voice_failed"]);
        assert!(matches!(rx.try_recv(), Ok(Command::VoiceJoined(false))));
        assert!(matches!(rx.try_recv(), Ok(Command::VoiceStream(s)) if s.is_empty()));
        assert!(rx.try_recv().is_err() && call.lock().unwrap().wanted.is_none());
    }

    #[test]
    fn signalling_recovery_owns_the_join_while_a_retry_is_asleep() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        let (call, events, state) = (online("v"), Events::default(), Mutex::new(ServerState::default()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        rt.block_on(async {
            let retry = lost(&call, &events, &tx, "lost".into());
            tokio::pin!(retry);
            tokio::select! {
                biased;
                _ = &mut retry => panic!("expected backoff"),
                _ = std::future::ready(()) => {}
            }
            offline(&call);
            reconnected(&call, &events, &state, &tx);
            reconnected(&call, &events, &state, &tx);
            retry.await;
        });
        assert!(matches!(rx.try_recv(), Ok(Command::JoinVoice(ch)) if ch == "v"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn no_try_is_spent_while_signalling_is_down_and_reconnecting_asks_again() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        let (call, events, state) = (online("v"), Events::default(), Mutex::new(ServerState::default()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        offline(&call);
        rt.block_on(lost(&call, &events, &tx, "gone".into()));
        assert_eq!((kinds(&events), call.lock().unwrap().retries), (vec!["voice_reconnecting".to_string()], 0));
        assert!(rx.try_recv().is_err());
        reconnected(&call, &events, &state, &tx);
        assert!(matches!(rx.try_recv(), Ok(Command::JoinVoice(ch)) if ch == "v"));
        assert_eq!(state.lock().unwrap().in_voice.as_deref(), Some("v"));
    }

    #[test]
    fn a_live_sfu_link_is_only_announced_again() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (call, events, state) = (online("v"), Events::default(), Mutex::new(ServerState::default()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _guard = rt.enter();
        let link = tokio::spawn(std::future::pending::<()>());
        (call.lock().unwrap().sfu, call.lock().unwrap().stream) = (Some(link.abort_handle()), Some("gryt-voice:7".into()));
        call.lock().unwrap().muted = true;
        reconnected(&call, &events, &state, &tx);
        assert!(matches!(rx.try_recv(), Ok(Command::VoiceJoined(true))));
        assert!(matches!(rx.try_recv(), Ok(Command::VoiceStream(s)) if s == "gryt-voice:7"));
        assert!(matches!(rx.try_recv(), Ok(Command::VoiceState { muted: true, deafened: false, .. })), "a fresh socket starts the server with no mute state");
        assert!(kinds(&events) == ["voice_resumed"] && state.lock().unwrap().in_voice.is_none());
    }

    #[test]
    fn a_refused_seat_is_not_asked_for_again() {
        let (call, events, state) = (online("v"), Events::default(), Mutex::new(ServerState::default()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        refused(&call);
        assert!(call.lock().unwrap().wanted.is_some(), "a refusal of something else leaves the call");
        call.lock().unwrap().asking = true;
        refused(&call);
        reconnected(&call, &events, &state, &tx);
        assert!(call.lock().unwrap().wanted.is_none() && rx.try_recv().is_err());
    }

    #[test]
    fn the_seat_bitrate_is_the_engine_top_under_the_channel_cap() {
        assert_eq!(seat_bitrate(None), 510_000);
        assert_eq!(seat_bitrate(Some(0)), 510_000);
        assert_eq!(seat_bitrate(Some(64_000)), 64_000);
        assert_eq!(seat_bitrate(Some(8_000_000)), 510_000);
    }

    #[test]
    fn mute_and_deafen_close_the_mic_and_deafen_silences_the_speaker() {
        let mut call = Call::default();
        assert_eq!(levels(&call), ["sending 1", "output 1"]);
        call.muted = true;
        assert_eq!(levels(&call), ["sending 0", "output 1"]);
        (call.muted, call.quiet) = (false, true);
        assert_eq!(levels(&call), ["sending 0", "output 1"]);
        call.quiet = false;
        (call.muted, call.deafened) = (false, true);
        assert_eq!(levels(&call), ["sending 0", "output 0"]);
    }
}
