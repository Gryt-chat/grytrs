use crate::trf;
use crate::lang::{Msg, msg, tr};

pub const LEVELS_TITLE: Msg = msg("Audio Levels");
pub const TEST_MIC: Msg = msg("Test microphone");
pub const TEST_MIC_TEXT: Msg = msg("Hear yourself through your speakers or headphones, to check what the processing is doing.");
pub const ATTACK: f32 = 0.6;
pub const RELEASE: f32 = 0.1;
const MIN_DB: f32 = -100.0;
const MAX_DB: f32 = -30.0;

pub fn percent(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    (db.clamp(MIN_DB, MAX_DB) - MIN_DB) / (MAX_DB - MIN_DB) * 100.0
}

pub fn smooth(previous: f32, level: f32) -> f32 {
    let weight = if level > previous { ATTACK } else { RELEASE };
    previous + (level - previous) * weight
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Gated,
    Open,
    Quiet,
}

pub fn gate(raw: f32, threshold: f32) -> Gate {
    if raw < threshold {
        Gate::Gated
    } else if raw > threshold {
        Gate::Open
    } else {
        Gate::Quiet
    }
}

pub fn gate_label(g: Gate) -> &'static str {
    match g {
        Gate::Gated => "GATED",
        Gate::Open => "OPEN",
        Gate::Quiet => "QUIET",
    }
}

pub fn readout(raw: f32, processed: f32) -> String {
    trf!("Raw Input: {raw}% | Processed: {processed}%", raw = raw.round() as i64, processed = processed.round() as i64)
}

pub fn status(playback: bool) -> String {
    if playback { tr("Status: Active | Playback on") } else { tr("Status: Active") }.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_reads_as_the_gate_does() {
        assert_eq!(percent(-100.0), 0.0);
        assert_eq!(percent(-30.0), 100.0);
        assert_eq!(percent(-65.0), 50.0);
        assert_eq!(percent(f32::NEG_INFINITY), 0.0);
        assert_eq!(percent(0.0), 100.0);
        assert!((smooth(0.0, 100.0) - 60.0).abs() < 1e-4);
        assert!((smooth(60.0, 0.0) - 54.0).abs() < 1e-4);
        assert_eq!(gate(10.0, 20.0), Gate::Gated);
        assert_eq!(gate(30.0, 20.0), Gate::Open);
        assert_eq!(gate(20.0, 20.0), Gate::Quiet);
        assert_eq!(readout(12.4, 7.6), "Raw Input: 12% | Processed: 8%");
        assert_eq!(status(true), "Status: Active | Playback on");
    }
}
