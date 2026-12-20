use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Media::MMSYSERR_NOERROR;
use windows::core::{HSTRING, PSTR, Result};

type Pcm = (u32, u16, Arc<Vec<i16>>);

static DECODED: Mutex<Option<HashMap<(usize, u64), Pcm>>> = Mutex::new(None);

static PREVIEW: Mutex<Option<Out>> = Mutex::new(None);

pub fn play(bytes: &[u8], gain: f32) {
    // The helper's own report of holding the speaker can come after the join sound, so go by the setting.
    if crate::prefs::EXCLUSIVE_AUDIO.load(std::sync::atomic::Ordering::Relaxed) && crate::voice::last_start().is_some() {
        match chime(bytes, gain) {
            Ok(()) => return,
            Err(e) => eprintln!("sound    {e}"),
        }
    }
    let bytes = bytes.to_vec();
    std::thread::spawn(move || match opened_when_free(&bytes, gain) {
        Ok(out) => {
            std::thread::sleep(out.length + Duration::from_millis(200));
            drop(out);
        }
        Err(e) => eprintln!("sound    {e}"),
    });
}

pub fn play_preview(bytes: &[u8], gain: f32) {
    let mut preview = PREVIEW.lock().unwrap();
    preview.take();
    match open(bytes, gain, false) {
        Ok(out) => *preview = Some(out),
        Err(e) => eprintln!("sound    {e}"),
    }
}

pub struct Loop(#[allow(dead_code)] Out);

pub fn start_loop(bytes: &[u8], gain: f32) -> Option<Loop> {
    open(bytes, gain, true).map_err(|e| eprintln!("sound    {e}")).ok().map(Loop)
}

pub struct Out {
    device: HWAVEOUT,
    header: Box<WAVEHDR>,
    _samples: Vec<i16>,
    length: Duration,
}

unsafe impl Send for Out {}

impl Drop for Out {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.device);
            waveOutUnprepareHeader(self.device, &mut *self.header, std::mem::size_of::<WAVEHDR>() as u32);
            waveOutClose(self.device);
        }
    }
}

fn failed(what: &str, code: u32) -> windows::core::Error {
    windows::core::Error::new(windows::core::HRESULT(-1), format!("{what} failed with MMRESULT {code}"))
}

// Leaving a call in exclusive mode plays its sound while the helper is still letting go of the speaker.
fn opened_when_free(bytes: &[u8], gain: f32) -> Result<Out> {
    let mut tries = 0;
    loop {
        match open(bytes, gain, false) {
            Err(e) if tries < 30 && e.message().contains("waveOutOpen") => tries += 1,
            got => return got,
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn open(bytes: &[u8], gain: f32, looping: bool) -> Result<Out> {
    let (rate, channels, pcm) = decoded(bytes)?;
    let gain = gain.clamp(0.0, 1.0);
    let samples: Vec<i16> = pcm.iter().map(|s| (*s as f32 * gain) as i16).collect();
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * channels as u32 * 2,
        nBlockAlign: channels * 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut device = HWAVEOUT::default();
    let code = unsafe { waveOutOpen(Some(&mut device), output_id(), &format, None, None, CALLBACK_NULL) };
    if code != MMSYSERR_NOERROR {
        return Err(failed("waveOutOpen", code));
    }
    let header = Box::new(WAVEHDR {
        lpData: PSTR(samples.as_ptr() as *mut u8),
        dwBufferLength: (samples.len() * 2) as u32,
        dwFlags: if looping { WHDR_BEGINLOOP | WHDR_ENDLOOP } else { 0 },
        dwLoops: if looping { u32::MAX } else { 0 },
        ..Default::default()
    });
    let size = std::mem::size_of::<WAVEHDR>() as u32;
    let length = Duration::from_secs_f64(samples.len() as f64 / (rate as f64 * channels as f64));
    let mut out = Out { device, header, _samples: samples, length };
    for (what, code) in [
        ("waveOutPrepareHeader", unsafe { waveOutPrepareHeader(out.device, &mut *out.header, size) }),
        ("waveOutWrite", unsafe { waveOutWrite(out.device, &mut *out.header, size) }),
    ] {
        if code != MMSYSERR_NOERROR {
            return Err(failed(what, code));
        }
    }
    Ok(out)
}

// waveOut names stop at 31 characters, so the chosen speaker matches by prefix.
fn output_id() -> u32 {
    let chosen = crate::user_store_file::devices().1;
    if chosen.is_empty() {
        return WAVE_MAPPER;
    }
    (0..unsafe { waveOutGetNumDevs() })
        .find(|i| {
            let mut caps = WAVEOUTCAPSW::default();
            let size = std::mem::size_of::<WAVEOUTCAPSW>() as u32;
            if unsafe { waveOutGetDevCapsW(*i as usize, &mut caps, size) } != MMSYSERR_NOERROR {
                return false;
            }
            let pname = caps.szPname;
            let name = String::from_utf16_lossy(&pname);
            let name = name.trim_end_matches('\0');
            !name.is_empty() && chosen.starts_with(name)
        })
        .unwrap_or(WAVE_MAPPER)
}

fn chime(bytes: &[u8], gain: f32) -> Result<()> {
    let (rate, channels, samples) = decoded(bytes)?;
    let path = std::env::temp_dir().join(format!("gryt-chime-{:016x}-{:08x}.f32", fingerprint(bytes), gain.to_bits()));
    if !path.exists() {
        std::fs::write(&path, stereo_48k(rate, channels, &samples, gain)).map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
    }
    crate::voice::command(format!("chime {}", path.display()));
    Ok(())
}

// What the helper's chime reads: interleaved stereo float at 48 kHz, little-endian.
fn stereo_48k(rate: u32, channels: u16, samples: &[i16], gain: f32) -> Vec<u8> {
    let ch = usize::from(channels.max(1));
    let frames = samples.len() / ch;
    if frames == 0 || rate == 0 {
        return Vec::new();
    }
    let out_frames = (frames as u64 * 48_000 / u64::from(rate)) as usize;
    let at = |f: usize, c: usize| f32::from(samples[f.min(frames - 1) * ch + c.min(ch - 1)]) / 32768.0;
    let mut out = Vec::with_capacity(out_frames * 8);
    for i in 0..out_frames {
        let pos = i as f64 * f64::from(rate) / 48_000.0;
        let (f, t) = (pos as usize, pos.fract() as f32);
        for c in 0..2 {
            out.extend_from_slice(&((at(f, c) * (1.0 - t) + at(f + 1, c) * t) * gain).to_le_bytes());
        }
    }
    out
}

fn decoded(bytes: &[u8]) -> Result<Pcm> {
    let key = (bytes.len(), fingerprint(bytes));
    if let Some(pcm) = DECODED.lock().unwrap().as_ref().and_then(|m| m.get(&key)) {
        return Ok(pcm.clone());
    }
    let pcm = decode(bytes)?;
    DECODED.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, pcm.clone());
    Ok(pcm)
}

fn decode(bytes: &[u8]) -> Result<Pcm> {
    crate::h264::start()?;
    let extension = match bytes {
        [b'R', b'I', b'F', b'F', ..] => "wav",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "m4a",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        _ => "mp3",
    };
    let path = std::env::temp_dir().join(format!("gryt-sound-{:016x}.{extension}", fingerprint(bytes)));
    if !path.exists() {
        std::fs::write(&path, bytes).map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
    }
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
        let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        let pcm = MFCreateMediaType()?;
        pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        reader.SetCurrentMediaType(stream, None, &pcm)?;
        let actual = reader.GetCurrentMediaType(stream)?;
        let rate = actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        let channels = actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as u16;
        let mut samples = Vec::new();
        loop {
            let mut flags = 0u32;
            let mut sample = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let bytes = std::slice::from_raw_parts(data as *const u8, len as usize);
                samples.extend(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
                buffer.Unlock()?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        Ok((rate, channels, Arc::new(samples)))
    }
}

fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_chime_is_stereo_at_48k_with_the_gain_in() {
        let out = super::stereo_48k(24_000, 1, &[16384, 16384, 16384], 0.5);
        let floats: Vec<f32> = out.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        assert_eq!(floats.len(), 6 * 2);
        assert!(floats.iter().all(|v| (*v - 0.25).abs() < 1e-6));
    }

    #[test]
    fn the_bundled_connect_sound_decodes() {
        let bytes: &'static [u8] = include_bytes!("../assets/sounds/connect.wav");
        let (rate, channels, samples) = super::decode(bytes).unwrap();
        assert!(rate >= 22050 && (1..=2).contains(&channels));
        let seconds = samples.len() as f32 / (rate as f32 * channels as f32);
        assert!(seconds > 0.1 && seconds < 5.0, "{seconds} s");
    }
}
