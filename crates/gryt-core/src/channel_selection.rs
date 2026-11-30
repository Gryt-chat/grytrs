#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selectable<'a> {
    pub id: &'a str,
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

pub fn select_channel(current: &ChannelSelection, host: Option<&str>, channels: Option<&[Selectable]>, saved: Option<&str>) -> ChannelSelection {
    let Some(host) = some(host) else { return ChannelSelection::default() };
    let picked = if current.host.as_deref() == Some(host) { current.channel_id.as_deref() } else { None };
    let next: Option<String> = match channels {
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
