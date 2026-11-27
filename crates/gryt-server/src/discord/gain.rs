//! `gain.ts`'s level and gate, for what Gryt says into Discord: each 20 ms frame brought toward
//! one loudness, and nothing sent during silence. In f64, as JS computes it, so both round alike.

/// Speech is brought to about -25 dBFS RMS, which measured the same as Discord's own processing (-24 LUFS).
const TARGET_RMS: f64 = 0.055;
/// Under this a frame is quiet. The gate opens after `OPEN_AFTER` loud frames, so a lone key click isn't sent.
const GATE_RMS: f64 = 0.003;
const OPEN_AFTER: usize = 3;
const HANG: usize = 10;

pub(crate) struct Level {
    gain: f64,
    level: Option<f64>,
}

impl Default for Level {
    fn default() -> Self {
        Level { gain: 1.0, level: None }
    }
}

/// `levelFrame`: scales one frame in place, and says whether it's loud enough to count as sound.
pub(crate) fn level_frame(pcm: &mut [f32], st: &mut Level) -> bool {
    let sum: f64 = pcm.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    let rms = (sum / pcm.len() as f64).sqrt();
    let loud = rms >= GATE_RMS;
    if loud {
        // Follows the speaker's average, from 1x, and never cuts; the gate caps the boost at about 18x.
        let level = st.level.unwrap_or(TARGET_RMS);
        let level = level + (rms - level) * 0.1;
        st.level = Some(level);
        st.gain = (TARGET_RMS / level).max(1.0);
    }
    for s in pcm.iter_mut() {
        *s = (f64::from(*s) * st.gain).tanh() as f32;
    }
    loud
}

/// `Gate`: sends while open; when closed, holds the last few packets so a word's first syllable goes out with it.
#[derive(Default)]
pub(crate) struct Gate {
    open: bool,
    run: usize,
    quiet: usize,
    held: Vec<Vec<u8>>,
}

impl Gate {
    pub(crate) fn push(&mut self, packet: Vec<u8>, loud: bool) -> Vec<Vec<u8>> {
        self.run = if loud { self.run + 1 } else { 0 };
        if self.open {
            self.quiet = if loud { 0 } else { self.quiet + 1 };
            if self.quiet <= HANG {
                return vec![packet];
            }
            self.open = false;
        }
        self.held.push(packet);
        if self.held.len() > OPEN_AFTER {
            self.held.remove(0);
        }
        if self.run < OPEN_AFTER {
            return vec![];
        }
        self.open = true;
        self.quiet = 0;
        std::mem::take(&mut self.held)
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    /// Frames of LCG noise at a level that rises, falls and drops into silence, so the gate opens and closes.
    fn frames() -> Vec<Vec<f32>> {
        let mut seed = 7u32;
        (0..120)
            .map(|i| {
                let amp = [0.0, 0.001, 0.02, 0.2, 0.9, 0.05, 0.0][(i / 6) % 7] as f32;
                (0..960)
                    .map(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        amp * ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5)
                    })
                    .collect()
            })
            .collect()
    }

    /// `gain.ts` run over the same frames: the PCM out and which frame numbers the gate let through.
    #[test]
    fn levels_and_gates_as_gain_ts_does() {
        let (mut st, mut gate, mut hash, mut sent) = (super::Level::default(), super::Gate::default(), Sha256::new(), vec![]);
        for (i, mut f) in frames().into_iter().enumerate() {
            let loud = super::level_frame(&mut f, &mut st);
            f.iter().for_each(|s| hash.update(s.to_le_bytes()));
            sent.extend(gate.push(vec![i as u8], loud).into_iter().map(|p| p[0]));
        }
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, "2b12619dc986d99f5e1fb8fa398a81e0a5e8c75a6e553d0687364e9e6e4af719");
        let want: Vec<u8> = (12..=45).chain(54..=87).chain(96..=119).collect();
        assert_eq!(sent, want);
    }
}
