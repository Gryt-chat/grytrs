//! `discord/voice.ts`: the bot sits in the one bridged voice channel where both sides have
//! people, puts each Discord speaker into the Gryt room, and speaks one Gryt voice into Discord.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::gain::{GRYT_FRAME, Leveller, Reframer};
use super::voice_gateway::{self, Event, Join, Voice};
use super::voice_participants::{self, Participant};
use crate::discord_import::imported_id;
use crate::http::State;

const FRAME: u32 = 960;
/// The bot's own voice member in the Gryt room, which hears it and speaks into Discord.
pub(crate) const BRIDGE_LISTENER: &str = "discord-bridge";
/// How long the current speaker keeps the floor after their last packet.
const FLOOR_MS: i64 = 400;
/// About 200 ms of audio waiting; past that, packets are dropped so Discord doesn't fall behind.
const MAX_QUEUED: usize = 10;
/// `SpeakingMap.DELAY`: a user's "start" comes again after this long without a packet.
const SPEAKING_DELAY: Duration = Duration::from_millis(100);
const MAX_MISSED: u8 = 5;
const SILENCE: [u8; 3] = [0xF8, 0xFF, 0xFE];

/// `voicePacket`: version, flags (speaking), seq, timestamp, then the Opus packet.
pub(crate) fn voice_packet(seq: u16, timestamp: u32, opus: &[u8]) -> Vec<u8> {
    [&[1u8, 1][..], &seq.to_be_bytes(), &timestamp.to_be_bytes(), opus].concat()
}

/// `nextTimestamp`: real time across a pause, so the listener's jitter buffer keeps the gap.
pub(crate) fn next_timestamp(previous: u32, last_at: i64, now: i64) -> u32 {
    let frames = ((now - last_at) as f64 / 20.0 + 0.5).floor().max(1.0) as u32;
    previous.wrapping_add(frames.wrapping_mul(FRAME))
}

/// `Floor`: whoever talks keeps it until they've been quiet for `FLOOR_MS`.
#[derive(Default)]
pub(crate) struct Floor {
    speaker: Option<String>,
    last_at: i64,
}

impl Floor {
    /// Whether this packet plays, and whether it starts a new speaker.
    pub(crate) fn take(&mut self, speaker: &str, now: i64) -> (bool, bool) {
        if self.speaker.as_deref() == Some(speaker) {
            self.last_at = now;
            return (true, false);
        }
        if self.speaker.is_some() && now - self.last_at < FLOOR_MS {
            return (false, false);
        }
        self.speaker = Some(speaker.to_string());
        self.last_at = now;
        (true, true)
    }
}

struct Speaker {
    server_user_id: String,
    stream: bool,
    seq: u16,
    timestamp: u32,
    last_at: i64,
    reframe: Option<Reframer>,
}

/// `AudioPlayer` with `maxMissedFrames: 6`: from the first queued packet, every 20 ms sends the next
/// one, or a silence frame when none is waiting; after five in a row it ends with speaking 0 (GRYT-2428).
struct Outbound {
    queue: VecDeque<Vec<u8>>,
    started: bool,
    missed: u8,
    level: Option<Leveller>,
    floor: Floor,
}

struct Bridged {
    id: u64,
    guild_id: String,
    discord_channel_id: String,
    gryt_channel_id: String,
    self_mute: bool,
    /// Off when the bridge only speaks into Discord: nobody there is listened to.
    listen: bool,
    voice: Option<Voice>,
    session_id: Option<String>,
    people: HashMap<String, Speaker>,
    speaking: HashMap<String, Instant>,
    out: Option<Outbound>,
}

static CURRENT: Mutex<Option<Bridged>> = Mutex::new(None);
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn guild_of(state: &State) -> Option<(super::db::Bridge, super::cache::Guild)> {
    let b = super::db::get(&state.db.as_ref()?.lock().unwrap()).ok().flatten()?;
    let g = super::bridge::cached_guild(b.guild_id.as_deref()?)?;
    Some((b, g))
}

fn excluded(state: &State, kind: &str, id: &str) -> bool {
    state.db.as_ref().is_some_and(|db| super::db::excluded(&db.lock().unwrap(), kind, id))
}

/// `humans`: who's in the channel by the voice states, in their order, without bots or the excluded.
fn humans(state: &State, guild: &super::cache::Guild, channel_id: &str) -> Vec<String> {
    guild
        .voice_states
        .iter()
        .filter(|(_, v)| v["channel_id"].as_str() == Some(channel_id))
        .filter_map(|(id, _)| guild.members.get(id).map(|m| (id, m)))
        .filter(|(id, m)| m["user"]["bot"] != true && !excluded(state, "discord", id))
        .map(|(id, _)| id.clone())
        .collect()
}

fn gryt_voice_count(state: &State, gryt_channel_id: &str) -> usize {
    state.clients.lock().unwrap().values().filter(|c| c.voice.has_joined_channel && c.voice.voice_channel_id == gryt_channel_id).count()
}

/// `pick`: the matched voice channel with people on both sides, the busiest on Gryt first.
fn pick(state: &State, guild: &super::cache::Guild) -> Option<(String, String)> {
    let mut best: Option<(String, String, usize)> = None;
    for (id, ch) in &guild.channels {
        if !matches!(ch["type"].as_i64(), Some(2 | 13)) {
            continue;
        }
        let gryt = state.db.as_ref().and_then(|db| super::db::gryt_channel_for(&db.lock().unwrap(), id, &imported_id("channel", id)).ok().flatten());
        let Some(gryt) = gryt.filter(|_| !humans(state, guild, id).is_empty()) else { continue };
        let count = gryt_voice_count(state, &gryt);
        if count > 0 && best.as_ref().is_none_or(|b| count > b.2) {
            best = Some((id.clone(), gryt, count));
        }
    }
    best.map(|b| (b.0, b.1))
}

fn add_person(state: &State, b: &mut Bridged, guild: &super::cache::Guild, discord_user_id: &str) {
    let Some(sfu) = state.sfu.get() else { return };
    if b.people.contains_key(discord_user_id) {
        return;
    }
    let Some(member) = guild.members.get(discord_user_id) else { return };
    if member["user"]["bot"] == true || excluded(state, "discord", discord_user_id) {
        return;
    }
    let server_user_id = format!("discord:{discord_user_id}");
    sfu.virtual_voice_join(&crate::voice::sfu_room_id(state, &b.gryt_channel_id), &server_user_id, false);
    voice_participants::set(Participant { server_user_id: server_user_id.clone(), name: super::presence::display_name(member), avatar: super::presence::avatar_url(guild.id(), member, 128), channel_id: b.gryt_channel_id.clone() });
    b.people.insert(discord_user_id.to_string(), Speaker { server_user_id, stream: false, seq: 0, timestamp: 0, last_at: 0, reframe: None });
    crate::members::sync_all_clients(state);
}

fn drop_person(state: &State, b: &mut Bridged, discord_user_id: &str) {
    let Some(p) = b.people.remove(discord_user_id) else { return };
    if let Some(sfu) = state.sfu.get() {
        sfu.virtual_voice_leave(&p.server_user_id);
    }
    voice_participants::remove(&p.server_user_id);
    crate::members::sync_all_clients(state);
}

fn leave(state: &State) {
    let Some(mut b) = CURRENT.lock().unwrap().take() else { return };
    for id in b.people.keys().cloned().collect::<Vec<_>>() {
        drop_person(state, &mut b, &id);
    }
    if b.out.is_some() {
        if let Some(sfu) = state.sfu.get() {
            sfu.virtual_voice_leave(BRIDGE_LISTENER);
        }
        // The player stopping: `_signalStopSpeaking`, before the connection goes.
        if let Some(v) = &b.voice {
            v.set_speaking(false);
        }
    }
    super::bridge::send_gateway(json!({ "op": 4, "d": { "guild_id": b.guild_id, "channel_id": null, "self_deaf": false, "self_mute": b.self_mute } }));
}

/// `hearGryt`: one voice at a time into Discord, since a bot is one speaker there.
pub(crate) fn hear_gryt(state: &State, listener: &str, speaker: &str, datagram: &[u8]) {
    // Flag 2 is the transport's once-a-second round-trip probe, not Opus.
    if listener != BRIDGE_LISTENER || datagram.len() <= 8 || datagram[0] != 1 || datagram[1] & 2 != 0 {
        return;
    }
    if speaker.starts_with("discord:") || excluded(state, "gryt", speaker) {
        return;
    }
    let mut current = CURRENT.lock().unwrap();
    let Some(out) = current.as_mut().and_then(|b| b.out.as_mut()) else { return };
    let (play, changed) = out.floor.take(speaker, crate::time::now_ms());
    let Some(level) = out.level.as_mut().filter(|_| play) else { return };
    if changed {
        level.reset();
    }
    for p in level.push(&datagram[8..]) {
        if out.queue.len() < MAX_QUEUED {
            out.queue.push_back(p);
            out.started = true;
        }
    }
}

/// Discord into the room: the first packet after a pause is `speaking`'s "start", which adds the
/// person and listens to them. Their 20 ms packets go on as 2.5 ms ones, which Gryt's engines play (GRYT-2427).
fn heard(state: &State, id: u64, user: &str, opus: &[u8]) {
    let mut current = CURRENT.lock().unwrap();
    let Some(b) = current.as_mut().filter(|b| b.id == id) else { return };
    let now = Instant::now();
    let started = b.speaking.insert(user.to_string(), now).is_none_or(|last| now - last > SPEAKING_DELAY);
    if started && b.listen {
        if let Some((_, g)) = guild_of(state) {
            add_person(state, b, &g, user);
        }
        if let Some(p) = b.people.get_mut(user).filter(|p| !p.stream) {
            p.stream = true;
            p.reframe = Reframer::new();
        }
    }
    let (Some(p), Some(sfu)) = (b.people.get_mut(user).filter(|p| p.stream), state.sfu.get()) else { return };
    let Some(frames) = p.reframe.as_mut().and_then(|r| r.push(opus)) else { return };
    let now = crate::time::now_ms();
    p.timestamp = if p.last_at != 0 { next_timestamp(p.timestamp, p.last_at, now) } else { 0 };
    p.last_at = now;
    for (k, frame) in frames.iter().enumerate() {
        p.seq = p.seq.wrapping_add(1);
        sfu.send_virtual_audio(&p.server_user_id, &voice_packet(p.seq, p.timestamp.wrapping_add((k * GRYT_FRAME) as u32), frame));
    }
}

async fn run_connection(state: Arc<State>, id: u64, mut events: tokio::sync::mpsc::UnboundedReceiver<Event>) {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    loop {
        tokio::select! {
            e = events.recv() => match e {
                Some(Event::Audio { user_id, opus }) => heard(&state, id, &user_id, &opus),
                Some(Event::Failed(user)) => eprintln!("[DiscordVoice] receive failed {user}"),
                Some(Event::Ready) => {}
                Some(Event::Closed(_)) | None => return,
            },
            _ = tick.tick() => {
                let mut current = CURRENT.lock().unwrap();
                let Some(b) = current.as_mut().filter(|b| b.id == id) else { return };
                if let (Some(out), Some(voice)) = (b.out.as_mut().filter(|o| o.started), b.voice.as_ref()) {
                    match out.queue.pop_front() {
                        Some(p) => {
                            out.missed = 0;
                            voice.play(p);
                        }
                        None => {
                            voice.play(SILENCE.to_vec());
                            out.missed += 1;
                            if out.missed == MAX_MISSED {
                                out.started = false;
                                out.missed = 0;
                                voice.set_speaking(false);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The adapter's half: Discord answers op 4 with the bot's voice state and the voice server;
/// with both, the voice connection opens.
pub(crate) fn voice_update(state: &Arc<State>, t: &str, d: &Value, bot_id: Option<&str>) {
    let mut current = CURRENT.lock().unwrap();
    let Some(b) = current.as_mut().filter(|b| d["guild_id"].as_str() == Some(b.guild_id.as_str())) else { return };
    if t == "VOICE_STATE_UPDATE" {
        if d["user_id"].as_str() == bot_id && bot_id.is_some() {
            b.session_id = d["session_id"].as_str().map(String::from);
        }
        return;
    }
    let (Some(endpoint), Some(token), Some(session_id), Some(user_id)) = (d["endpoint"].as_str(), d["token"].as_str(), b.session_id.clone(), bot_id) else { return };
    let join = Join { endpoint: endpoint.into(), server_id: b.guild_id.clone(), channel_id: b.discord_channel_id.clone(), user_id: user_id.into(), session_id, token: token.into() };
    let (voice, events) = voice_gateway::connect(join);
    b.voice = Some(voice);
    tokio::spawn(run_connection(state.clone(), b.id, events));
}

fn join(state: &Arc<State>, cfg: &super::db::Bridge, guild: &super::cache::Guild, channel_id: &str, gryt_channel_id: &str) {
    let direction = cfg.direction.as_deref();
    let self_mute = direction == Some("to_gryt");
    let mut b = Bridged {
        id: NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        guild_id: guild.id().into(),
        discord_channel_id: channel_id.into(),
        gryt_channel_id: gryt_channel_id.into(),
        self_mute,
        listen: direction != Some("to_discord"),
        voice: None,
        session_id: None,
        people: HashMap::new(),
        speaking: HashMap::new(),
        out: None,
    };
    super::bridge::send_gateway(json!({ "op": 4, "d": { "guild_id": b.guild_id, "channel_id": channel_id, "self_deaf": false, "self_mute": self_mute } }));
    if direction != Some("to_gryt")
        && let Some(sfu) = state.sfu.get()
    {
        b.out = Some(Outbound { queue: VecDeque::new(), started: false, missed: 0, level: Leveller::new(), floor: Floor::default() });
        let s = Arc::downgrade(state);
        sfu.set_virtual_audio_handler(Some(Arc::new(move |l, sp, d| {
            if let Some(s) = s.upgrade() {
                hear_gryt(&s, l, sp, d);
            }
        })));
        sfu.virtual_voice_join(&crate::voice::sfu_room_id(state, gryt_channel_id), BRIDGE_LISTENER, true);
    }
    if b.listen {
        for id in humans(state, guild, channel_id) {
            add_person(state, &mut b, guild, &id);
        }
    }
    *CURRENT.lock().unwrap() = Some(b);
}

/// `reconcileVoice`: joins, moves or leaves so the bot sits where both sides have people.
pub(crate) fn reconcile(state: &Arc<State>) {
    let Some((cfg, guild)) = guild_of(state).filter(|(c, _)| c.status == "linked") else { return leave(state) };
    let Some((channel_id, gryt_channel_id)) = pick(state, &guild) else { return leave(state) };
    let mut current = CURRENT.lock().unwrap();
    if let Some(b) = current.as_mut().filter(|b| b.discord_channel_id == channel_id) {
        if cfg.direction.as_deref() == Some("to_discord") {
            return;
        }
        let here = humans(state, &guild, &channel_id);
        let set: HashSet<&String> = here.iter().collect();
        for id in b.people.keys().cloned().collect::<Vec<_>>() {
            if !set.contains(&id) {
                drop_person(state, b, &id);
            }
        }
        for id in &here {
            add_person(state, b, &guild, id);
        }
        return;
    }
    drop(current);
    leave(state);
    join(state, &cfg, &guild, &channel_id, &gryt_channel_id);
}

pub(crate) fn stop(state: &State) {
    leave(state);
}

#[cfg(test)]
mod tests {
    /// `voice.test.ts`, case for case.
    #[test]
    fn packets_timestamps_and_the_floor_match_voice_ts() {
        assert_eq!(super::voice_packet(0x1_0005u32 as u16, 0x1_0000_0003u64 as u32, &[0xfc, 1, 2]), [1, 1, 0, 5, 0, 0, 0, 3, 0xfc, 1, 2]);
        assert_eq!(super::next_timestamp(960, 1000, 1020), 1920);
        assert_eq!(super::next_timestamp(960, 1000, 1001), 1920);
        assert_eq!(super::next_timestamp(960, 1000, 3000), 960 + 100 * 960);
        assert_eq!(super::next_timestamp(0xffff_ffff, 0, 20), 959);
        let mut f = super::Floor::default();
        assert_eq!(f.take("a", 0), (true, true));
        assert_eq!(f.take("b", 100), (false, false));
        assert_eq!(f.take("a", 200), (true, false));
        assert_eq!(f.take("b", 500), (false, false));
        assert_eq!(f.take("b", 700), (true, true));
    }
}
