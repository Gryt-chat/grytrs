//! `DeveloperSettings`: what it says. Gryt draws it only in a dev build.

pub const TITLE: &str = "Developer";
pub const CHIP: &str = "Dev build only";
pub const INTRO: &str = "These do not exist in a release build.";

pub const FAKE_GROUP: &str = "Fake participants";
pub const FAKE_TEXT: &str = "Invents people in the voice channel you are in and in the member list around it, so both can be seen at counts a single account cannot reach \u{2014} the server allows one voice connection per user, so a second tab gets kicked. They render through the real voice view and the real member list, so this proves layout and nothing about the socket path.";
pub const IN_VOICE: &str = "In the voice channel with you";
pub const IN_SERVER: &str = "In the server, not in voice";
pub const MUTED: &str = "How many are muted";
pub const MUTED_TEXT: &str = "Of the people in voice. Muted and deafened ones stay silent \u{2014} nothing talks that should not be able to.";
pub const DEAFENED: &str = "One is deafened";
pub const DEAFENED_TEXT: &str = "Deafens the last one, and mutes them with it, since that is what deafening does here. The deafened badge is a different icon from the muted one.";
pub const SPEAK: &str = "They talk";
pub const SPEAK_TEXT: &str = "Everyone not muted takes turns talking, in bursts of a few seconds with longer gaps. Each one gets a real silent audio track, so the halo and the speaking ring are driven by a level the same way a real participant's are.";
pub const SHARE: &str = "Fake screen share";
pub const SHARE_TEXT: &str = "Gives the first fake participant a share, backed by an animated canvas rather than a placeholder, so the tile takes the same path a real share does.";

pub const CHAT_GROUP: &str = "Fake chat";
pub const CHAT_TEXT: &str = "Posts messages from the invented people into the channel you are looking at \u{2014} mentions, custom emoji, links with previews, code blocks, replies and a wall of text, so each one can be seen rendered. Delivered through the same handler a real message arrives on, so unread badges and the message sound behave normally. Nothing is sent to the server: nobody else sees any of it and none of it is saved.";
pub const CHAT_EVERY: &str = "A message every";
pub const RUNNING: &str = "Running. It keeps going until you stop it or quit \u{2014} nothing turns it off on its own.";
pub const STOPPED: &str = "The message sound only plays when the window is not focused, which is what a real message does too. Click away from Gryt to hear it.";
pub const QUERY_LEAD: &str = "The query string still works and overrides these while it is present:";
pub const QUERY_FAKE: &str = "?fake=6&fakemembers=8&fakemuted=2&fakeshare=1&fakedeaf=1&fakespeak=0";
pub const QUERY_DMS_TAIL: &str = " puts the canvas\u{2019}s friends, conversations and voice channels on the first server you\u{2019}re on.";

pub fn in_voice_text(n: usize) -> String {
    if n == 0 { "Off \u{2014} only real people in the channel.".into() } else { format!("{n} invented, on top of anyone actually there.") }
}

pub fn in_server_text(n: usize) -> String {
    if n == 0 {
        "Off \u{2014} the member list shows only the people in the call.".into()
    } else {
        format!("{n} more in the member list, spread across online, AFK and offline.")
    }
}

pub fn every_text(seconds: u32) -> String {
    format!("{seconds} second{}, while it is running.", if seconds == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readouts() {
        assert_eq!(in_voice_text(3), "3 invented, on top of anyone actually there.");
        assert!(in_server_text(0).starts_with("Off"));
        assert_eq!(every_text(1), "1 second, while it is running.");
        assert_eq!(every_text(5), "5 seconds, while it is running.");
    }
}
