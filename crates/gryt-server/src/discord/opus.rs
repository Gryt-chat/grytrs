//! libopus (built by `build.rs`) as `@gryt/voice/codec` wraps it: float PCM at 48 kHz, CELT-only
//! low delay, the same calls `codec/opus/shim.c` makes.

use std::os::raw::c_int;
use std::ptr::NonNull;

#[repr(C)]
struct RawEncoder([u8; 0]);
#[repr(C)]
struct RawDecoder([u8; 0]);

unsafe extern "C" {
    fn opus_encoder_create(fs: i32, channels: c_int, application: c_int, error: *mut c_int) -> *mut RawEncoder;
    fn opus_encoder_ctl(st: *mut RawEncoder, request: c_int, ...) -> c_int;
    fn opus_encode_float(st: *mut RawEncoder, pcm: *const f32, frame_size: c_int, data: *mut u8, max_data_bytes: i32) -> i32;
    fn opus_encoder_destroy(st: *mut RawEncoder);
    fn opus_decoder_create(fs: i32, channels: c_int, error: *mut c_int) -> *mut RawDecoder;
    fn opus_decode_float(st: *mut RawDecoder, data: *const u8, len: i32, pcm: *mut f32, frame_size: c_int, decode_fec: c_int) -> c_int;
    fn opus_decoder_destroy(st: *mut RawDecoder);
}

const RATE: i32 = 48000;
const RESTRICTED_LOWDELAY: c_int = 2051;
const SET_BITRATE: c_int = 4002;
const SET_COMPLEXITY: c_int = 4010;
pub(crate) const MAX_FRAME: usize = 960;
const MAX_PACKET: usize = 1275;

pub(crate) struct Encoder {
    st: NonNull<RawEncoder>,
    samples: usize,
    frame: c_int,
}

// libopus state is plain memory with no thread affinity.
unsafe impl Send for Encoder {}

impl Encoder {
    /// `opus.encoder({ frame, bitrate, complexity, channels })`; complexity 5 is the TS default.
    pub(crate) fn new(frame: usize, bitrate: i32, complexity: i32, channels: usize) -> Option<Self> {
        if frame > MAX_FRAME || !(1..=2).contains(&channels) {
            return None;
        }
        let mut err = 0;
        let st = NonNull::new(unsafe { opus_encoder_create(RATE, channels as c_int, RESTRICTED_LOWDELAY, &mut err) }).filter(|_| err == 0)?;
        unsafe {
            opus_encoder_ctl(st.as_ptr(), SET_BITRATE, bitrate as c_int);
            opus_encoder_ctl(st.as_ptr(), SET_COMPLEXITY, complexity as c_int);
        }
        Some(Encoder { st, samples: frame * channels, frame: frame as c_int })
    }

    /// One frame of PCM, interleaved when stereo, to one packet; a short frame is an error.
    pub(crate) fn encode(&mut self, pcm: &[f32]) -> Result<Vec<u8>, i32> {
        if pcm.len() < self.samples {
            return Err(-1);
        }
        let mut out = vec![0u8; MAX_PACKET];
        let n = unsafe { opus_encode_float(self.st.as_ptr(), pcm.as_ptr(), self.frame, out.as_mut_ptr(), MAX_PACKET as i32) };
        if n < 0 {
            return Err(n);
        }
        out.truncate(n as usize);
        Ok(out)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.st.as_ptr()) }
    }
}

pub(crate) struct Decoder {
    st: NonNull<RawDecoder>,
    channels: usize,
    frame: c_int,
}

unsafe impl Send for Decoder {}

impl Decoder {
    /// `opus.decoder(frame, channels)`: mono and stereo packets alike, `frame` samples at most.
    pub(crate) fn new(frame: usize, channels: usize) -> Option<Self> {
        if frame > MAX_FRAME || !(1..=2).contains(&channels) {
            return None;
        }
        let mut err = 0;
        let st = NonNull::new(unsafe { opus_decoder_create(RATE, channels as c_int, &mut err) }).filter(|_| err == 0)?;
        Some(Decoder { st, channels, frame: frame as c_int })
    }

    /// A packet to PCM; none, or an empty one, is a packet that never came and Opus fills the gap.
    pub(crate) fn decode(&mut self, packet: Option<&[u8]>) -> Result<Vec<f32>, i32> {
        let data = packet.map_or(&[][..], |p| &p[..p.len().min(MAX_PACKET)]);
        let mut pcm = vec![0f32; MAX_FRAME * self.channels];
        let ptr = if data.is_empty() { std::ptr::null() } else { data.as_ptr() };
        let n = unsafe { opus_decode_float(self.st.as_ptr(), ptr, data.len() as i32, pcm.as_mut_ptr(), self.frame, 0) };
        if n < 0 {
            return Err(n);
        }
        pcm.truncate(n as usize * self.channels);
        Ok(pcm)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { opus_decoder_destroy(self.st.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    /// `scripts/check-native-opus.ts`' two seconds of chords and noise, in f64 as JS computes it.
    fn signal(channels: usize) -> Vec<f32> {
        let mut seed = 11f64;
        let mut out = Vec::with_capacity(96000 * channels);
        for i in 0..96000 {
            for c in 0..channels {
                seed = (seed * 1103515245.0 + 12345.0) % 2f64.powi(31);
                let t = i as f64 / 48000.0;
                let tau = 2.0 * std::f64::consts::PI;
                out.push((0.3 * (tau * (220.0 + 110.0 * c as f64) * t).sin() + 0.15 * (tau * 1760.0 * t).sin() + 0.02 * (seed / 2f64.powi(31) - 0.5)) as f32);
            }
        }
        out
    }

    /// The WASM build's packets for the same signal, hashed with each packet's u16 length in front.
    #[test]
    fn makes_the_same_packets_as_the_wasm_build() {
        for (channels, bitrate, frame, want) in [
            (1, 192000, 120, "a47e0a80a8a2a4c5cb9a3f7291501615e13d7e7782c77f9cec71428bf8c1504b"),
            (2, 256000, 120, "3e75b4b284fc2017120eb48fbbbb546646ed87773c48860128ab5a1619534944"),
            (1, 64000, 960, "2558c92fa45a7adf3eaf900d122302102b46491fa953e0e2d6aaa45be462a1a9"),
        ] {
            let pcm = signal(channels);
            let mut enc = super::Encoder::new(frame, bitrate, 5, channels).unwrap();
            let mut dec = super::Decoder::new(frame, channels).unwrap();
            let (mut hash, mut back) = (Sha256::new(), vec![]);
            for chunk in pcm.chunks_exact(frame * channels) {
                let p = enc.encode(chunk).unwrap();
                hash.update((p.len() as u16).to_be_bytes());
                hash.update(&p);
                back.extend(dec.decode(Some(&p)).unwrap());
            }
            let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(got, want, "{channels} ch at {bitrate}");
            let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            let (a, b) = (rms(&pcm[48000 * channels..]), rms(&back[48000 * channels..]));
            assert!((a - b).abs() / a < 0.05, "level {a} came back as {b}");
        }
        let mut dec = super::Decoder::new(960, 1).unwrap();
        assert_eq!(dec.decode(None).unwrap().len(), 960);
        assert!(super::Encoder::new(961, 64000, 5, 1).is_none());
    }
}
