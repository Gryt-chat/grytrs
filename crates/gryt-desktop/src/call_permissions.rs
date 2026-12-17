use crate::Shared;

#[derive(Clone, Debug, PartialEq)]
pub struct May {
    channel: String,
    video: bool,
    screen: bool,
    speak: bool,
}

impl May {
    pub fn now(st: &Shared) -> Option<Self> {
        let channel = st.in_voice.clone()?;
        Some(Self { channel, video: st.may_in_call("share_video"), screen: st.may_in_call("share_screen"), speak: st.may_in_call("speak") })
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Lost {
    pub video: bool,
    pub screen: bool,
    pub speak: bool,
}

// Only a change in the same channel counts: joining a channel without a permission is not news.
pub fn lost(before: Option<&May>, now: Option<&May>) -> Lost {
    match (before, now) {
        (Some(b), Some(n)) if b.channel == n.channel => Lost { video: b.video && !n.video, screen: b.screen && !n.screen, speak: b.speak && !n.speak },
        _ => Lost::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn may(channel: &str, video: bool, screen: bool, speak: bool) -> May {
        May { channel: channel.into(), video, screen, speak }
    }

    #[test]
    fn only_a_permission_taken_in_the_same_channel_counts() {
        let all = may("a", true, true, true);
        assert_eq!(lost(Some(&all), Some(&may("a", false, true, false))), Lost { video: true, screen: false, speak: true });
        assert_eq!(lost(Some(&all), Some(&may("b", false, false, false))), Lost::default());
        assert_eq!(lost(None, Some(&may("a", false, false, false))), Lost::default());
        assert_eq!(lost(Some(&may("a", false, false, false)), Some(&all)), Lost::default());
        assert_eq!(lost(Some(&all), None), Lost::default());
    }
}
