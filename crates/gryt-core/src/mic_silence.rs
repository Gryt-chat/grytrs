//! `useSustainedRawSilence` and the toast it raises: the mic giving exactly nothing for eight
//! seconds in a call, before the effects and the mute, so muting isn't a dead device.

pub const SILENCE_MS: i64 = 8000;
/// `useSustainedRawSilence` ticks every 250ms.
pub const TICK_MS: i64 = 250;
pub const TOAST_ID: &str = "mic-silent";
pub const TOAST_MS: i64 = 12_000;
pub const TOAST_TEXT: &str = "Your microphone is not picking up any sound \u{2014} others cannot hear you. Check the selected device, and that it is not muted.";
pub const OPEN_SETTINGS: &str = "Open settings";
pub const DONT_SHOW_AGAIN: &str = "Don\u{2019}t show again";
pub const SETTING_TITLE: &str = "Warn me when my microphone goes silent";
pub const SETTING_TEXT: &str = "Says so if your microphone stops sending anything at all while you are in a voice channel. Some headsets mute their own noise floor between sentences, which looks the same from here, so turn this off if it keeps firing while you are audible.";
/// The engine's floor for a block of exact zeros, which it writes as -120 dBFS.
const DIGITAL_SILENCE_DB: f32 = -119.9;

pub fn has_signal(raw_db: f32) -> bool {
    raw_db > DIGITAL_SILENCE_DB
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SilenceWatch {
    silent_since: Option<i64>,
    reported: bool,
}

impl SilenceWatch {
    /// Some(true) when eight seconds of nothing have passed, Some(false) when sound comes back
    /// after that.
    pub fn tick(&mut self, now: i64, signal: bool) -> Option<bool> {
        if signal {
            self.silent_since = None;
            if self.reported {
                self.reported = false;
                return Some(false);
            }
            return None;
        }
        let since = *self.silent_since.get_or_insert(now);
        if !self.reported && now - since >= SILENCE_MS {
            self.reported = true;
            return Some(true);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_seconds_of_nothing_then_sound_again() {
        let mut w = SilenceWatch::default();
        assert_eq!(w.tick(0, false), None);
        assert_eq!(w.tick(7_999, false), None);
        assert_eq!(w.tick(8_000, false), Some(true));
        assert_eq!(w.tick(9_000, false), None);
        assert_eq!(w.tick(9_250, true), Some(false));
        assert_eq!(w.tick(9_500, false), None);
        assert!(has_signal(-90.0));
        assert!(!has_signal(-120.0));
    }
}
