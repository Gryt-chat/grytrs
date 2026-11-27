//! `discord/voiceParticipants.ts`: someone in a bridged Discord voice channel, shown in the Gryt
//! channel as a voice participant of their own.

use std::sync::Mutex;

use serde_json::{Value, json};

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Participant {
    /// `discord:<id>`, the user id the SFU names their audio by.
    pub(crate) server_user_id: String,
    pub(crate) name: String,
    pub(crate) avatar: String,
    pub(crate) channel_id: String,
}

/// In the order they were first set, as a JS Map keeps them.
static PARTICIPANTS: Mutex<Vec<Participant>> = Mutex::new(Vec::new());

pub(crate) fn set(p: Participant) {
    let mut all = PARTICIPANTS.lock().unwrap();
    match all.iter_mut().find(|x| x.server_user_id == p.server_user_id) {
        Some(x) => *x = p,
        None => all.push(p),
    }
}

pub(crate) fn remove(server_user_id: &str) -> bool {
    let mut all = PARTICIPANTS.lock().unwrap();
    let before = all.len();
    all.retain(|x| x.server_user_id != server_user_id);
    all.len() != before
}

pub(crate) fn all() -> Vec<Participant> {
    PARTICIPANTS.lock().unwrap().clone()
}

/// `discordVoiceRecords`' record, in `publicClientRecord`'s shape with `discord` after it.
pub(crate) fn record(p: &Participant, room: &str) -> Value {
    json!({
        "serverUserId": p.server_user_id, "nickname": p.name, "isMuted": false, "isDeafened": false, "isServerMuted": false,
        "isServerDeafened": false, "isAFK": false, "streamID": "", "hasJoinedChannel": true, "voiceChannelId": room,
        "isConnectedToVoice": true, "cameraEnabled": false, "cameraStreamID": "", "screenShareEnabled": false,
        "screenShareVideoStreamID": "", "screenShareAudioStreamID": "", "screenShares": [],
        "discord": { "name": p.name, "avatar": p.avatar },
    })
}

/// `JSON.stringify(discordVoiceParticipants())`, for the client list's dedupe.
pub(crate) fn hash() -> String {
    Value::Array(all().iter().map(|p| json!({ "serverUserId": p.server_user_id, "name": p.name, "avatar": p.avatar, "channelId": p.channel_id })).collect()).to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    /// `publicClientList` with one participant: last, keyed `discord-voice:`, blanked like any room.
    #[test]
    fn participants_join_the_client_list_as_ts_lists_them() {
        let p = super::Participant { server_user_id: "discord:7".into(), name: "Kari".into(), avatar: "https://a/7.png".into(), channel_id: "voice-1".into() };
        super::set(p.clone());
        super::set(super::Participant { name: "Kari K".into(), ..p.clone() });
        let all = crate::details::public_client_list(&HashMap::new(), None);
        assert_eq!(all.keys().collect::<Vec<_>>(), ["discord-voice:discord:7"]);
        let r = &all["discord-voice:discord:7"];
        assert_eq!(r.as_object().unwrap().keys().last().map(String::as_str), Some("discord"));
        assert_eq!((r["nickname"].as_str(), r["voiceChannelId"].as_str(), r["discord"]["avatar"].as_str()), (Some("Kari K"), Some("voice-1"), Some("https://a/7.png")));
        assert!(crate::details::public_client_list(&HashMap::new(), Some(&HashSet::from(["other"]))).is_empty());
        assert!(super::hash().contains(r#""channelId":"voice-1""#));
        assert!(super::remove("discord:7") && !super::remove("discord:7"));
    }
}
