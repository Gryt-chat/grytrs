//! `gain.ts`'s level and gate, for what Gryt says into Discord: each 20 ms frame brought toward
//! one loudness, and nothing sent during silence. In f64, as JS computes it, so both round alike.

use super::opus::{Decoder, Encoder};

const FRAME: usize = 960;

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

/// `gain.ts`' `GRYT_FRAME`: Gryt's engines decode 2.5 ms frames only (GRYT-2427).
pub(crate) const GRYT_FRAME: usize = 120;
const GRYT_BITRATE: i32 = 192000;

/// `Reframer`: one Discord speaker's packets in, Gryt's 2.5 ms packets out. `None` for a packet that doesn't decode.
pub(crate) struct Reframer {
    decoder: Decoder,
    encoder: Encoder,
}

impl Reframer {
    pub(crate) fn new() -> Option<Self> {
        Some(Reframer { decoder: Decoder::new(FRAME, 1)?, encoder: Encoder::new(GRYT_FRAME, GRYT_BITRATE, 5, 1)? })
    }

    pub(crate) fn push(&mut self, packet: &[u8]) -> Option<Vec<Vec<u8>>> {
        let pcm = self.decoder.decode(Some(packet)).ok()?;
        pcm.chunks_exact(GRYT_FRAME).map(|f| self.encoder.encode(f).ok()).collect()
    }
}

/// `Leveller`: one speaker's packets in, louder 20 ms packets out, nothing during silence.
pub(crate) struct Leveller {
    decoder: Decoder,
    encoder: Encoder,
    buf: [f32; FRAME],
    filled: usize,
    level: Level,
    gate: Gate,
}

impl Leveller {
    pub(crate) fn new() -> Option<Self> {
        Some(Leveller { decoder: Decoder::new(FRAME, 1)?, encoder: Encoder::new(FRAME, 64000, 5, 1)?, buf: [0.0; FRAME], filled: 0, level: Level::default(), gate: Gate::default() })
    }

    /// A packet libopus can't decode gives nothing; in TS the throw takes the server down (GRYT-2422).
    pub(crate) fn push(&mut self, packet: &[u8]) -> Vec<Vec<u8>> {
        let Ok(pcm) = self.decoder.decode(Some(packet)) else { return vec![] };
        let mut out = vec![];
        let mut at = 0;
        while at < pcm.len() {
            let n = (FRAME - self.filled).min(pcm.len() - at);
            self.buf[self.filled..self.filled + n].copy_from_slice(&pcm[at..at + n]);
            self.filled += n;
            at += n;
            if self.filled < FRAME {
                continue;
            }
            self.filled = 0;
            // Encoded even when gated, so the encoder never jumps across a gap.
            let loud = level_frame(&mut self.buf, &mut self.level);
            let Ok(p) = self.encoder.encode(&self.buf) else { return vec![] };
            out.extend(self.gate.push(p, loud));
        }
        out
    }

    /// A new speaker: their decoder state and level start fresh.
    pub(crate) fn reset(&mut self) {
        if let Some(d) = Decoder::new(FRAME, 1) {
            self.decoder = d;
        }
        self.filled = 0;
        self.level = Level::default();
        self.gate = Gate::default();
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
    fn reframes_a_20_ms_packet_into_eight_that_play_at_the_level_sent() {
        let tone: Vec<f32> = (0..960).map(|i| 0.2 * (i as f32 / 8.0).sin()).collect();
        let rms = |p: &[f32]| (p.iter().map(|s| s * s).sum::<f32>() / p.len() as f32).sqrt();
        let mut enc = super::Encoder::new(960, 64000, 5, 1).unwrap();
        let mut reframe = super::Reframer::new().unwrap();
        let mut dec = super::Decoder::new(120, 1).unwrap();
        let mut heard = vec![];
        for _ in 0..10 {
            let out = reframe.push(&enc.encode(&tone).unwrap()).unwrap();
            assert_eq!(out.len(), 8);
            for p in out {
                heard = dec.decode(Some(&p)).unwrap();
            }
        }
        assert_eq!(heard.len(), 120);
        assert!((rms(&heard) - rms(&tone)).abs() < 0.02, "rms {}", rms(&heard));
    }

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

    /// `ts-leveller.ts` in `scripts/bridge-voice-parity/`: the same packets through `Leveller`, an
    /// undecodable one at 50 and a new speaker at 300, hashed with each packet's u16 length in front.
    #[test]
    fn levels_packets_as_the_ts_leveller_does() {
        let n = 144000;
        let mut seed = 11f64;
        let pcm: Vec<f32> = (0..n)
            .map(|i| {
                seed = (seed * 1103515245.0 + 12345.0) % 2f64.powi(31);
                let (t, tau) = (i as f64 / 48000.0, 2.0 * std::f64::consts::PI);
                let amp = [0.0, 0.02, 1.0, 0.3, 0.0][(i / 24000) % 5];
                (amp * (0.3 * (tau * 220.0 * t).sin() + 0.15 * (tau * 1760.0 * t).sin() + 0.02 * (seed / 2f64.powi(31) - 0.5))) as f32
            })
            .collect();
        let mut packets = vec![];
        for (from, to, frame) in [(0, 72000, 480), (72000, n, 120)] {
            let mut enc = super::Encoder::new(frame, 64000, 5, 1).unwrap();
            packets.extend(pcm[from..to].chunks_exact(frame).map(|c| enc.encode(c).unwrap()));
        }
        packets.insert(50, vec![0xff, 0x00]);
        let (mut lev, mut hash, mut sent) = (super::Leveller::new().unwrap(), Sha256::new(), 0);
        for (i, p) in packets.iter().enumerate() {
            if i == 300 {
                lev.reset();
            }
            for o in lev.push(p) {
                hash.update((o.len() as u16).to_be_bytes());
                hash.update(&o);
                sent += 1;
            }
        }
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!((packets.len(), sent, got.as_str()), (751, 85, "aaa2846a002f88e17b6bc711c0ecd31bfebf5719e4f8f46c71413d25638b60e5"));
    }
}
