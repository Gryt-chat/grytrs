//! The client's `utils/channelSelection.ts`: which channel is open on the
//! server on screen, worked out from what was picked and what exists.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selectable<'a> {
    pub id: &'a str,
    /// `text` or `voice`.
    pub kind: &'a str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelSelection {
    pub host: Option<String>,
    pub channel_id: Option<String>,
}

fn some(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

/// `selectChannel`. A pick is kept while its channel exists; a pick that's gone
/// falls to the first text channel, or the first of any kind. With no pick on
/// this server, the saved one comes back unless it's voice, then the first
/// text channel. `channels` is `None` until the list has arrived.
pub fn select_channel(current: &ChannelSelection, host: Option<&str>, channels: Option<&[Selectable]>, saved: Option<&str>) -> ChannelSelection {
    let Some(host) = some(host) else { return ChannelSelection::default() };
    let picked = if current.host.as_deref() == Some(host) { current.channel_id.as_deref() } else { None };
    let next: Option<String> = match channels {
        // An empty pick passes through untouched here; only the branches below test it.
        None => picked.map(String::from),
        Some(list) => {
            let first_text = list.iter().find(|c| c.kind == "text");
            match some(picked) {
                Some(p) if list.iter().any(|c| c.id == p) => Some(p.to_string()),
                Some(_) => first_text.or(list.first()).map(|c| c.id.to_string()),
                None => {
                    let restored = some(saved).and_then(|s| list.iter().find(|c| c.id == s && c.kind != "voice"));
                    restored.or(first_text).map(|c| c.id.to_string())
                }
            }
        }
    };
    ChannelSelection { host: Some(host.to_string()), channel_id: next }
}

/// `handleVoiceDisconnect`: after the server ends a call, the first text
/// channel opens, or none when the server has no text channel.
pub fn first_text_channel<'a>(channels: &[Selectable<'a>]) -> Option<&'a str> {
    channels.iter().find(|c| c.kind == "text").map(|c| c.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_text_channel_skips_voice_and_is_none_without_text() {
        let list = [Selectable { id: "v", kind: "voice" }, Selectable { id: "a", kind: "text" }, Selectable { id: "b", kind: "text" }];
        assert_eq!(first_text_channel(&list), Some("a"));
        assert_eq!(first_text_channel(&list[..1]), None);
        assert_eq!(first_text_channel(&[]), None);
    }
}
