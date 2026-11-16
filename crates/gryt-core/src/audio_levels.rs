//! The Audio page's meter: the gate's level, the processed level on the same 0-100 scale, the
//! drawn level's attack and release, and the line under the gate.

pub const LEVELS_TITLE: &str = "Audio Levels";
pub const TEST_MIC: &str = "Test microphone";
pub const TEST_MIC_TEXT: &str = "Hear yourself through your speakers or headphones, to check what the processing is doing.";
/// `LEVEL_ATTACK` and `LEVEL_RELEASE`.
pub const ATTACK: f32 = 0.6;
pub const RELEASE: f32 = 0.1;
/// The gate's meter window, from `METER_MIN_DB` and `METER_MAX_DB` in the engine's effects.
const MIN_DB: f32 = -100.0;
const MAX_DB: f32 = -30.0;

/// dBFS on the gate's 0-100 scale.
pub fn percent(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    (db.clamp(MIN_DB, MAX_DB) - MIN_DB) / (MAX_DB - MIN_DB) * 100.0
}

/// One step of the drawn level: quick up toward a peak, slow away from it.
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

/// `gateState`: under the threshold it's gated, over it open. Gryt calls the gate live when
/// the raw level is over the threshold, so Quiet only shows for a level exactly on it.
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
    format!("Raw Input: {}% | Processed: {}%", raw.round() as i64, processed.round() as i64)
}

pub fn status(playback: bool) -> String {
    format!("Status: Active{}", if playback { " | Playback on" } else { "" })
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
