use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use windows::core::{Result, GUID, HSTRING, PWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;

use super::Permission;

pub const AVAILABLE: bool = true;

const RATE: u32 = 44_100;
const BYTES_PER_SECOND: u32 = 6_000;
// Windows 10's AAC encoder starts at 96 kbit/s and rejects 48 with MF_E_INVALIDMEDIATYPE.
const RATES: [u32; 2] = [BYTES_PER_SECOND, 12_000];
const STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

static WRITTEN: AtomicBool = AtomicBool::new(true);

pub struct Engine {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    db: Arc<AtomicU64>,
}

// Desktop apps have no prompt to ask with; the Settings switches are all there is.
pub fn permission() -> Permission {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let denied = |key: &str| {
        let (mut buf, mut len) = ([0u16; 16], 32u32);
        let key = HSTRING::from(format!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone{key}"));
        // SAFETY: reads a string value into a buffer whose byte length is passed alongside it.
        let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &HSTRING::from("Value"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
        read.is_ok() && String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]) == "Deny"
    };
    if denied("") || denied("\\NonPackaged") { Permission::Denied } else { Permission::Granted }
}

pub fn ask() {}

pub fn written() -> bool {
    WRITTEN.load(Relaxed)
}

fn media(subtype: &GUID, extra: &[(&GUID, u32)]) -> Result<IMFMediaType> {
    // SAFETY: attribute writes on a media type made here.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        for (key, value) in [(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE), (&MF_MT_AUDIO_NUM_CHANNELS, 1)].into_iter().chain(extra.iter().copied()) {
            t.SetUINT32(key, value)?;
        }
        Ok(t)
    }
}

fn pcm() -> Result<IMFMediaType> {
    media(&MFAudioFormat_PCM, &[(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2), (&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)])
}

fn writer(path: &Path) -> Result<IMFSinkWriter> {
    writer_at(path, &RATES)
}

fn writer_at(path: &Path, rates: &[u32]) -> Result<IMFSinkWriter> {
    let mut last = windows::core::Error::empty();
    for &rate in rates {
        match writer_with(path, rate) {
            Ok(w) => return Ok(w),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn writer_with(path: &Path, bytes_per_second: u32) -> Result<IMFSinkWriter> {
    // SAFETY: Media Foundation sink writer set-up on objects made here.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        let w = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;
        let stream = w.AddStream(&media(&MFAudioFormat_AAC, &[(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)])?)?;
        w.SetInputMediaType(stream, &pcm()?, None)?;
        w.BeginWriting()?;
        Ok(w)
    }
}

fn text(a: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut s, mut len) = (PWSTR::null(), 0u32);
    // SAFETY: the string is allocated by the callee and freed here once copied.
    unsafe {
        a.GetAllocatedString(key, &mut s, &mut len).ok()?;
        let out = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as _));
        out
    }
}

// The one picked in Gryt by its name, or Windows' own default.
fn microphone(name: &str) -> Result<IMFMediaSource> {
    // SAFETY: Media Foundation's device enumeration; the array is read once and freed here.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_GUID)?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0u32);
        MFEnumDeviceSources(&attrs, &mut list, &mut count)?;
        let found: Vec<IMFActivate> = if list.is_null() { Vec::new() } else { (0..count as usize).filter_map(|i| std::ptr::read(list.add(i))).collect() };
        if !list.is_null() {
            CoTaskMemFree(Some(list as _));
        }
        if let Some(a) = found.iter().find(|a| text(a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).as_deref() == Some(name)) {
            return a.ActivateObject();
        }
        attrs.SetUINT32(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_ROLE, 0)?;
        MFCreateDeviceSource(&attrs)
    }
}

fn level(samples: &[u8]) -> f64 {
    let n = samples.len() / 2;
    if n == 0 {
        return f64::NEG_INFINITY;
    }
    let sum: f64 = samples.chunks_exact(2).map(|b| f64::from(i16::from_le_bytes([b[0], b[1]])).powi(2)).sum();
    20.0 * ((sum / n as f64).sqrt() / 32768.0).max(1e-9).log10()
}

// Reads until told to stop or the source ends, then closes the file.
fn pump(reader: &IMFSourceReader, w: &IMFSinkWriter, stop: &AtomicBool, db: &AtomicU64) -> Result<()> {
    let mut first = None;
    // SAFETY: source reader reads and sink writer writes on objects this thread owns.
    unsafe {
        while !stop.load(Relaxed) {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            reader.ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                db.store(level(std::slice::from_raw_parts(data, len as usize)).to_bits(), Relaxed);
                buffer.Unlock()?;
                sample.SetSampleTime(at - *first.get_or_insert(at))?;
                w.WriteSample(0, &sample)?;
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                break;
            }
        }
        w.Finalize()
    }
}

fn reader(source: &IMFMediaSource) -> Result<IMFSourceReader> {
    // SAFETY: Media Foundation source reader set-up on a source made here.
    unsafe {
        let reader = MFCreateSourceReaderFromMediaSource(source, None)?;
        reader.SetCurrentMediaType(STREAM, None, &pcm()?)?;
        Ok(reader)
    }
}

impl Engine {
    pub fn start(path: &Path, mic: &str) -> std::result::Result<Engine, String> {
        let (stop, done, db) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(f64::NEG_INFINITY.to_bits())));
        let (tx, rx) = std::sync::mpsc::channel();
        let (path, mic) = (path.to_path_buf(), mic.to_string());
        let (s, d, l) = (stop.clone(), done.clone(), db.clone());
        WRITTEN.store(false, Relaxed);
        std::thread::Builder::new()
            .name("voice-note".into())
            .spawn(move || {
                let opened = crate::h264::start().and_then(|_| {
                    let source = microphone(&mic)?;
                    Ok((reader(&source)?, writer(&path)?, source))
                });
                match opened {
                    Ok((reader, w, source)) => {
                        let _ = tx.send(Ok(()));
                        if let Err(e) = pump(&reader, &w, &s, &l) {
                            eprintln!("voicenote {e}");
                        }
                        // SAFETY: the source is shut down once, after its reader is done with it.
                        let _ = unsafe { source.Shutdown() };
                    }
                    Err(e) => drop(tx.send(Err(e.message()))),
                }
                d.store(true, Relaxed);
                WRITTEN.store(true, Relaxed);
            })
            .map_err(|e| e.to_string())?;
        match rx.recv() {
            Ok(Ok(())) => Ok(Engine { stop, done, db }),
            Ok(Err(why)) => Err(why),
            Err(_) => Err(gryt_core::lang::tr("the recorder stopped").into()),
        }
    }

    pub fn db(&self) -> f64 {
        f64::from_bits(self.db.load(Relaxed))
    }

    // It stops by itself when the microphone goes away.
    pub fn recording(&self) -> bool {
        !self.done.load(Relaxed)
    }

    pub fn stop(self) {}
}

// Dropped any other way, it still lets go of the microphone.
impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path, seconds: u32) {
        let (rate, channels) = (48_000u32, 2u16);
        let frames = rate * seconds;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + frames * 4).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(channels.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 4).to_le_bytes());
        out.extend(4u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((frames * 4).to_le_bytes());
        for i in 0..frames {
            let v = ((i as f64 * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin() * 8192.0) as i16;
            out.extend(v.to_le_bytes());
            out.extend(v.to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    fn encode(rates: &[u32], tag: &str) -> (GUID, u32, u32, u32, u64, Vec<u8>, f64) {
        let dir = std::env::temp_dir().join(format!("gryt-voice-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("in.wav"), dir.join("out.m4a"));
        wav(&src, 3);
        crate::h264::start().unwrap();
        let db = AtomicU64::new(0);
        // SAFETY: a source reader on a file written above.
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(src.as_os_str()), None).unwrap();
            reader.SetCurrentMediaType(STREAM, None, &pcm().unwrap()).unwrap();
            pump(&reader, &writer_at(&dst, rates).unwrap(), &AtomicBool::new(false), &db).unwrap();
        }
        // SAFETY: a source reader on the file the writer just closed.
        let (subtype, rate, channels, bitrate) = unsafe {
            let back = MFCreateSourceReaderFromURL(&HSTRING::from(dst.as_os_str()), None).unwrap();
            let t = back.GetNativeMediaType(STREAM, 0).unwrap();
            (t.GetGUID(&MF_MT_SUBTYPE).unwrap(), t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap(), t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap(), t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap())
        };
        let size = std::fs::metadata(&dst).unwrap().len();
        let head = std::fs::read(&dst).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        (subtype, rate, channels, bitrate, size, head, f64::from_bits(db.load(Relaxed)))
    }

    #[test]
    fn a_stereo_48k_source_becomes_mono_aac_at_44k() {
        let (subtype, rate, channels, bitrate, size, head, loud) = encode(&RATES, "a");
        assert!((-16.0..-14.0).contains(&loud), "{loud}");
        assert_eq!(subtype, MFAudioFormat_AAC);
        assert_eq!((rate, channels), (RATE, 1));
        assert!(RATES.contains(&bitrate), "{bitrate}");
        assert_eq!(&head[4..8], b"ftyp");
        let per_second = u64::from(bitrate);
        assert!((per_second * 2..per_second * 5).contains(&size), "{size} bytes for 3 s at {bitrate} B/s");
    }

    #[test]
    fn a_rate_the_encoder_refuses_falls_back_to_the_next() {
        let (subtype, _, _, bitrate, _, _, _) = encode(&[1, 12_000], "b");
        assert_eq!((subtype, bitrate), (MFAudioFormat_AAC, 12_000));
    }
}
