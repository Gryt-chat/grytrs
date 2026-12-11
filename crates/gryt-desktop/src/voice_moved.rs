use std::collections::HashMap;

use crate::Shared;

const LEVEL: f32 = 0.01;
const RTT_MS: f32 = 1.0;
const METER: f32 = 0.5;

pub struct Snap {
    levels: Vec<f32>,
    rtt: HashMap<String, f32>,
    meters: [f32; 4],
}

impl Snap {
    pub fn of(st: &Shared) -> Snap {
        Snap {
            levels: st.members.iter().map(|m| m.level).collect(),
            rtt: st.peer_rtt.clone(),
            meters: [st.mic_db, st.mic_raw_db, st.gate_level.unwrap_or(-1.0), st.meter_shown],
        }
    }

    pub fn moved(&self, now: &Snap) -> bool {
        self.levels.len() != now.levels.len()
            || self.levels.iter().zip(&now.levels).any(|(a, b)| (a - b).abs() > LEVEL)
            || self.rtt.len() != now.rtt.len()
            || self.rtt.iter().any(|(k, a)| now.rtt.get(k).map_or(true, |b| (a - b).abs() > RTT_MS))
            || self.meters.iter().zip(&now.meters).any(|(a, b)| (a - b).abs() > METER)
    }
}

#[cfg(test)]
mod tests {
    use super::Snap;
    use std::collections::HashMap;

    fn snap(levels: &[f32], rtt: &[(&str, f32)], meters: [f32; 4]) -> Snap {
        Snap { levels: levels.to_vec(), rtt: rtt.iter().map(|(k, v)| (k.to_string(), *v)).collect::<HashMap<_, _>>(), meters }
    }

    #[test]
    fn a_small_drift_is_not_a_change() {
        let a = snap(&[0.5, 0.0], &[("a", 20.0)], [-40.0, -40.0, 0.2, 0.3]);
        let b = snap(&[0.505, 0.004], &[("a", 20.4)], [-40.2, -40.1, 0.2, 0.3]);
        assert!(!a.moved(&b));
    }

    #[test]
    fn speech_rtt_meter_and_roster_changes_are_changes() {
        let a = snap(&[0.0], &[("a", 20.0)], [-40.0; 4]);
        assert!(a.moved(&snap(&[0.3], &[("a", 20.0)], [-40.0; 4])));
        assert!(a.moved(&snap(&[0.0], &[("a", 25.0)], [-40.0; 4])));
        assert!(a.moved(&snap(&[0.0], &[("a", 20.0), ("b", 30.0)], [-40.0; 4])));
        assert!(a.moved(&snap(&[0.0], &[("a", 20.0)], [-30.0, -40.0, -40.0, -40.0])));
        assert!(a.moved(&snap(&[0.0, 0.0], &[("a", 20.0)], [-40.0; 4])));
    }
}
