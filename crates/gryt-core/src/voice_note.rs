use crate::lang::{Msg, msg};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_SECONDS: u32 = 600;
pub const BARS: usize = 64;
pub const NAME: &str = "voice-message.m4a";
pub const LINE: Msg = msg("Sent a voice message");
const LOUDEST: u32 = 31;

// What makes a sealed sound file a voice message: its length and its sound wave, one base-32 digit a bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceNote {
    pub seconds: u32,
    pub wave: String,
}

impl VoiceNote {
    // Levels run from 0 to 1 at any rate; each bar keeps the loudest of its share, so a short word still shows.
    pub fn new(seconds: f64, levels: &[f64]) -> Self {
        let bars = levels.len().clamp(1, BARS);
        let bar = |i: usize| {
            let (from, to) = (i * levels.len() / bars, (i + 1) * levels.len() / bars);
            let loud = levels[from..to].iter().copied().fold(0.0, f64::max).clamp(0.0, 1.0);
            char::from_digit((loud * f64::from(LOUDEST)).round() as u32, LOUDEST + 1).unwrap_or('0')
        };
        Self { seconds: (seconds.round() as u32).clamp(1, MAX_SECONDS), wave: (0..bars).map(bar).collect() }
    }

    // From somebody else's app, or None when it can't be shown; the file still plays without it.
    pub fn read(v: &Value) -> Option<Self> {
        let note: Self = serde_json::from_value(v.clone()).ok()?;
        let fits = (1..=MAX_SECONDS).contains(&note.seconds) && (1..=BARS).contains(&note.wave.len()) && note.wave.chars().all(|c| c.is_digit(LOUDEST + 1));
        fits.then_some(note)
    }

    pub fn bars(&self) -> Vec<f64> {
        self.wave.chars().map(|c| f64::from(c.to_digit(LOUDEST + 1).unwrap_or(0)) / f64::from(LOUDEST)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_wave_keeps_its_peaks_and_reads_back() {
        let mut levels = vec![0.0; 640];
        levels[325] = 1.0;
        let note = VoiceNote::new(64.2, &levels);
        assert_eq!((note.seconds, note.wave.len(), note.bars()[32]), (64, BARS, 1.0));
        assert_eq!(VoiceNote::read(&serde_json::to_value(&note).unwrap()), Some(note));
        assert_eq!(VoiceNote::new(0.2, &[]), VoiceNote { seconds: 1, wave: "0".into() });
        assert_eq!(VoiceNote::new(2.0, &[2.0, f64::NAN, 0.5]).wave, "v0g");
    }

    #[test]
    fn a_wave_nobody_can_draw_is_refused() {
        for bad in [json!(null), json!({ "seconds": 0, "wave": "1" }), json!({ "seconds": 601, "wave": "1" }), json!({ "seconds": 3, "wave": "" }), json!({ "seconds": 3, "wave": "xyz" }), json!({ "seconds": 3, "wave": "1".repeat(65) })] {
            assert_eq!(VoiceNote::read(&bad), None, "{bad}");
        }
    }
}
