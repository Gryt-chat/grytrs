//! `@gryt/ui`'s `VideoPlayer` rules and `ChatMediaPlayer`'s labels, without the drawing.

/// `HIDE_AFTER_MS`: the controls go this long after the pointer stops, while it plays.
pub const HIDE_AFTER_MS: i64 = 2500;
/// The arrow keys' jump, in seconds.
pub const SEEK_STEP: f64 = 5.0;
/// Unmuting from 0 turns it up to this, or nothing would be heard.
pub const UNMUTE_TO: u8 = 50;
/// `chatMediaVolume`'s default.
pub const DEFAULT_VOLUME: u8 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Loading,
    Paused,
    Playing,
    Ended,
    Error,
}

/// `playerState`, in its order: a failure wins, then not started, then ended.
pub fn state(failed: bool, loaded: bool, ended: bool, loading: bool, playing: bool) -> State {
    match () {
        _ if failed => State::Error,
        _ if !loaded => State::Idle,
        _ if ended => State::Ended,
        _ if loading => State::Loading,
        _ if playing => State::Playing,
        _ => State::Paused,
    }
}

/// `formatTime`: m:ss, or h:mm:ss past an hour.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".into();
    }
    let whole = seconds.floor() as u64;
    let (h, m, s) = (whole / 3600, whole % 3600 / 60, whole % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub fn clamp_volume(v: f64) -> u8 {
    v.clamp(0.0, 100.0).round() as u8
}

/// `mediaLabel`: the name, and its size when known.
pub fn media_label(name: Option<&str>, size: Option<u64>) -> Option<String> {
    let name = name.filter(|n| !n.is_empty())?;
    Some(match size {
        Some(b) => format!("{name} \u{b7} {}", crate::discord_import::format_file_size(b)),
        None => name.to_string(),
    })
}

/// `videoRatio`: width over height, kept between 1:4 and 4:1, since a sealed file's size is the
/// sender's word for it.
pub fn video_ratio(width: Option<u32>, height: Option<u32>) -> Option<f32> {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32 / h as f32).clamp(0.25, 4.0)),
        _ => None,
    }
}

/// `controlsShown`: started, not failed, and paused, or recently touched, or held.
pub fn controls_shown(state: State, awake: bool, pinned: bool, scrubbing: bool) -> bool {
    !matches!(state, State::Idle | State::Error) && (state != State::Playing || awake || pinned || scrubbing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_the_web_player_says() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3725.0), "1:02:05");
        assert_eq!(format_time(f64::NAN), "0:00");
        assert_eq!(state(true, true, true, true, true), State::Error);
        assert_eq!(state(false, false, false, true, true), State::Idle);
        assert_eq!(state(false, true, true, true, false), State::Ended);
        assert_eq!(state(false, true, false, false, false), State::Paused);
        assert_eq!(clamp_volume(140.0), 100);
        assert_eq!(video_ratio(Some(1000), Some(10)), Some(4.0));
        assert_eq!(video_ratio(Some(0), Some(10)), None);
        assert_eq!(media_label(Some("a.mp4"), Some(2048)).unwrap(), "a.mp4 \u{b7} 2.0 KB");
        assert!(!controls_shown(State::Playing, false, false, false));
        assert!(controls_shown(State::Paused, false, false, false));
        assert!(!controls_shown(State::Idle, true, true, true));
    }
}
