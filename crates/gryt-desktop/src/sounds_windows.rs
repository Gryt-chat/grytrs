//! Media Foundation decodes each mp3 once; `waveOut` plays it on the default output, as Gryt's `new Audio()` does.
//! Every sound gets its own output, so the ringtone and a message sound can play at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Media::MMSYSERR_NOERROR;
use windows::core::{HSTRING, PSTR, Result};

/// Rate, channels and 16-bit samples.
type Pcm = (u32, u16, Arc<Vec<i16>>);

/// By length and hash, so a bundled preset and an uploaded sound are each decoded once.
static DECODED: Mutex<Option<HashMap<(usize, u64), Pcm>>> = Mutex::new(None);

/// `playPreviewSound`'s one at a time: a new preview stops the last.
static PREVIEW: Mutex<Option<Out>> = Mutex::new(None);

pub fn play(bytes: &[u8], gain: f32) {
    let bytes = bytes.to_vec();
    std::thread::spawn(move || match open(&bytes, gain, false) {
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

/// One playing sound. The header and samples have to outlive the device's use of them, so they're kept here.
pub struct Out {
    device: HWAVEOUT,
    header: Box<WAVEHDR>,
    _samples: Vec<i16>,
    length: Duration,
}

// The device handle is only touched again by Drop, on whichever thread holds this.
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
    let code = unsafe { waveOutOpen(Some(&mut device), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) };
    if code != MMSYSERR_NOERROR {
        return Err(failed("waveOutOpen", code));
    }
    // The samples' heap buffer stays where it is when the Vec moves into `Out`.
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

fn decoded(bytes: &[u8]) -> Result<Pcm> {
    let key = (bytes.len(), fingerprint(bytes));
    if let Some(pcm) = DECODED.lock().unwrap().as_ref().and_then(|m| m.get(&key)) {
        return Ok(pcm.clone());
    }
    let pcm = decode(bytes)?;
    DECODED.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, pcm.clone());
    Ok(pcm)
}

/// The source reader takes a URL, so the sound goes to a temp file the first time. It picks a decoder by the
/// file's extension, so an uploaded wav or m4a is named for what its header says it is.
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
    fn the_bundled_connect_sound_decodes() {
        let bytes: &'static [u8] = include_bytes!("../assets/sounds/connect.mp3");
        let (rate, channels, samples) = super::decode(bytes).unwrap();
        assert!(rate >= 22050 && (1..=2).contains(&channels));
        let seconds = samples.len() as f32 / (rate as f32 * channels as f32);
        assert!(seconds > 0.1 && seconds < 5.0, "{seconds} s");
    }
}
