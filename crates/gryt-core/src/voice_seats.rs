use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    pub client: String,
    pub user: String,
    pub name: String,
    pub muted: bool,
    pub deafened: bool,
    pub afk: bool,
    pub camera: bool,
    pub shares: usize,
    pub connecting: bool,
}

pub fn seats(roster: &crate::held_presence::Roster, channel: &str) -> Vec<Seat> {
    let flag = |c: &Value, k: &str| c.get(k).and_then(Value::as_bool).unwrap_or(false);
    roster
        .iter()
        // A granted seat that never joined keeps its voiceChannelId on a TS server, so the id alone seats a ghost.
        .filter(|(_, c)| flag(c, "hasJoinedChannel") && c.get("voiceChannelId").and_then(Value::as_str) == Some(channel))
        .map(|(client, c)| Seat {
            client: client.clone(),
            user: c.get("serverUserId").and_then(Value::as_str).unwrap_or_default().to_string(),
            name: c.get("nickname").and_then(Value::as_str).unwrap_or_default().to_string(),
            muted: flag(c, "isMuted"),
            deafened: flag(c, "isDeafened"),
            afk: flag(c, "isAFK"),
            camera: flag(c, "cameraEnabled"),
            shares: match c.get("screenShares").and_then(Value::as_array) {
                Some(list) if !list.is_empty() => list.len(),
                _ => usize::from(flag(c, "screenShareEnabled")),
            },
            connecting: c.get("isConnectedToVoice").and_then(Value::as_bool) == Some(false),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_seat_per_client_in_the_channel_with_its_flags() {
        let roster = vec![
            ("c1".to_string(), json!({ "serverUserId": "a", "nickname": "Druid", "voiceChannelId": "voice", "hasJoinedChannel": true, "isMuted": true })),
            ("c2".to_string(), json!({ "serverUserId": "b", "nickname": "Mira", "voiceChannelId": "other", "hasJoinedChannel": true })),
            ("c3".to_string(), json!({ "serverUserId": "c", "nickname": "Echo", "voiceChannelId": "voice", "hasJoinedChannel": true, "isAFK": true, "screenShares": [{}, {}], "isConnectedToVoice": false })),
        ];
        let here = seats(&roster, "voice");
        assert_eq!(here.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Druid", "Echo"]);
        assert!(here[0].muted && !here[0].afk && here[0].shares == 0 && !here[0].connecting);
        assert!(here[1].afk && here[1].shares == 2 && here[1].connecting);
    }

    #[test]
    fn a_seat_granted_but_never_joined_is_not_drawn() {
        let roster = vec![("c1".to_string(), json!({ "serverUserId": "a", "nickname": "Druid", "voiceChannelId": "voice", "hasJoinedChannel": false }))];
        assert!(seats(&roster, "voice").is_empty());
    }
}
