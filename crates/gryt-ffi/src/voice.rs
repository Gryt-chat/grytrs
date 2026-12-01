use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gryt_core::protocol::VoiceGrant;
use gryt_core::session::Command;
use gryt_core::sfu::PERIOD_FRAMES;
use gryt_session::state::ServerState;
use gryt_session::voice::{parse, Line, Report};
use gryt_voice_engine::Engine as Linked;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::{push, Events};

type Senders = Arc<Mutex<HashMap<u64, String>>>;

#[derive(Default)]
pub(crate) struct Call {
    engine: Option<Arc<Linked>>,
    senders: Senders,
    sfu: Option<tokio::task::AbortHandle>,
    muted: bool,
    deafened: bool,
    quiet: bool,
}

pub(crate) type Calls = Arc<Mutex<Call>>;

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
            Some(Line::Started(ok)) => json!({ "type": "voice_started", "ok": ok }),
            Some(Line::Report(r)) => report_json(&r, &senders.lock().expect("senders")),
            _ => return,
        };
        push(&events, event);
    })
}

fn levels(call: &Call) -> [String; 2] {
    [format!("sending {}", u8::from(!call.muted && !call.deafened && !call.quiet)), format!("output {}", if call.deafened { 0 } else { 1 })]
}

pub(crate) fn join(call: &Calls, events: &Events, state: &Mutex<ServerState>, commands: &UnboundedSender<Command>, command: &Value) -> Option<Value> {
    let Some(channel) = command.get("channel_id").and_then(Value::as_str) else { return error("voice_join needs a channel_id") };
    let engine = {
        let mut c = call.lock().expect("call");
        if c.engine.is_none() {
            c.engine = engine(events, &c.senders).map(Arc::new);
        }
        c.engine.clone()
    };
    let Some(engine) = engine else { return error("this build has no voice engine") };
    if let Some(mic) = command.get("mic").and_then(Value::as_str) {
        engine.command(&format!("mic {mic}"));
    }
    state.lock().expect("state").in_voice = Some(channel.to_string());
    let _ = commands.send(Command::JoinVoice(channel.to_string()));
    None
}

pub(crate) fn granted(call: &Calls, events: &Events, commands: &UnboundedSender<Command>, grant: VoiceGrant) {
    let mut c = call.lock().expect("call");
    let Some(engine) = c.engine.clone() else { return };
    if let Some(old) = c.sfu.take() {
        old.abort();
    }
    let (calls, events, commands) = (call.clone(), events.clone(), commands.clone());
    c.sfu = Some(
        tokio::spawn(async move {
            match gryt_core::sfu::join(&grant).await {
                Ok((udp, link)) => {
                    engine.command(&udp.start_line(PERIOD_FRAMES));
                    let _ = commands.send(Command::VoiceStream(format!("gryt-voice:{}", udp.session)));
                    let (senders, after) = {
                        let c = calls.lock().expect("call");
                        (c.senders.clone(), levels(&c))
                    };
                    for line in after {
                        engine.command(&line);
                    }
                    link.keep_alive_with(|s| *senders.lock().expect("senders") = s).await;
                    push(&events, json!({ "type": "voice_failed", "message": "the SFU closed the connection" }));
                }
                Err(e) => push(&events, json!({ "type": "voice_failed", "message": e.to_string() })),
            }
        })
        .abort_handle(),
    );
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
    stop(call);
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

pub(crate) fn gains(call: &Calls, command: &Value) -> Option<Value> {
    let Some(wanted) = command.get("gains").and_then(Value::as_object) else { return error("voice_gains needs gains") };
    let (engine, senders) = {
        let c = call.lock().expect("call");
        (c.engine.clone(), c.senders.clone())
    };
    let line: String = senders
        .lock()
        .expect("senders")
        .iter()
        .filter_map(|(id, user)| Some(format!(" {id}={}", wanted.get(user)?.as_f64()?)))
        .collect();
    engine.iter().for_each(|e| e.command(&format!("gains{line}")));
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_people_by_user_and_leaves_out_senders_it_cannot_name() {
        let Some(Line::Report(r)) = parse("r 0 -30.0 1 l=7:-20.0,9:-50.0 b=7:22.0 s=7,9 t=7:18.0 c=7:3,9:1") else { panic!("not a report") };
        let senders = HashMap::from([(7, "kari".to_string())]);
        assert_eq!(
            report_json(&r, &senders),
            json!({ "type": "voice_report", "route": 0, "mic_db": -30.0, "mic_speaking": true, "levels": { "kari": -20.0 }, "buffered": { "kari": 22.0 }, "rtt": { "kari": 18.0 }, "concealed": { "kari": 3.0 }, "speaking": ["kari"] })
        );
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
