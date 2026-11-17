//! H.264 through Windows' own Media Foundation encoder and decoder, both in low-latency mode with no
//! B-frames, so a frame comes out of each as soon as it goes in. Frames are NV12 (`video_pixels.rs`).

use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface};

pub type Result<T> = windows::core::Result<T>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nv12 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub struct Encoded {
    /// Annex B: start codes, as both the decoder here and WebCodecs' "annexb" take it.
    pub data: Vec<u8>,
    pub keyframe: bool,
}

/// COM on this thread, and Media Foundation once for the process. Both are safe to ask for again.
fn start() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    static MF: OnceLock<std::result::Result<(), windows::core::Error>> = OnceLock::new();
    MF.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }).clone()
}

fn pack(hi: u32, lo: u32) -> u64 {
    (hi as u64) << 32 | lo as u64
}

fn video_type(subtype: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        Ok(t)
    }
}

fn sample_of(bytes: &[u8], time: i64, duration: i64) -> Result<IMFSample> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut at = std::ptr::null_mut();
        buffer.Lock(&mut at, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

/// The decoder fails with "CopyDecodedFrame failed" on a buffer that already has a length.
fn empty_sample(size: u32) -> Result<IMFSample> {
    unsafe {
        let sample = MFCreateSample()?;
        sample.AddBuffer(&MFCreateMemoryBuffer(size)?)?;
        Ok(sample)
    }
}

fn bytes_of(sample: &IMFSample) -> Result<Vec<u8>> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut at, None, Some(&mut len))?;
        let out = std::slice::from_raw_parts(at, len as usize).to_vec();
        buffer.Unlock()?;
        Ok(out)
    }
}

/// Everything the transform has ready. A transform that doesn't make its own samples gets one of `size`.
fn drain(mft: &IMFTransform, mut on_change: impl FnMut() -> Result<()>) -> Result<Vec<IMFSample>> {
    let mut out = Vec::new();
    loop {
        let info = unsafe { mft.GetOutputStreamInfo(0)? };
        let provides = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        let given = if provides { None } else { Some(empty_sample(info.cbSize)?) };
        let mut buf = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(given),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0;
        let r = unsafe { mft.ProcessOutput(0, &mut buf, &mut status) };
        let sample = ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pSample, ManuallyDrop::new(None)));
        drop(ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pEvents, ManuallyDrop::new(None))));
        match r {
            Ok(()) => out.extend(sample),
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(out),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => on_change()?,
            Err(e) => return Err(e),
        }
    }
}

fn begin(mft: &IMFTransform) -> Result<()> {
    unsafe {
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
    }
}

pub struct Encoder {
    mft: IMFTransform,
    codec: ICodecAPI,
    frame_time: i64,
    next: i64,
}

impl Encoder {
    /// Width and height even. Constrained baseline, so there are no B-frames to wait for.
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Encoder> {
        start()?;
        unsafe {
            let mft: IMFTransform = CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            // Before the media types: set after them, the encoder held every frame back.
            let codec: ICodecAPI = mft.cast()?;
            codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))?;
            codec.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))?;
            // Keyframes come when a viewer asks; this is only the longest gap between two.
            codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps * 10))?;
            let out = video_type(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            out.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
            mft.SetOutputType(0, &out, 0)?;
            let input = video_type(&MFVideoFormat_NV12)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            input.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
            input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            mft.SetInputType(0, &input, 0)?;
            begin(&mft)?;
            Ok(Encoder { mft, codec, frame_time: 10_000_000 / fps.max(1) as i64, next: 0 })
        }
    }

    pub fn encode(&mut self, frame: &Nv12, keyframe: bool) -> Result<Vec<Encoded>> {
        unsafe {
            if keyframe {
                self.codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32))?;
            }
            let sample = sample_of(&frame.data, self.next * self.frame_time, self.frame_time)?;
            self.next += 1;
            self.mft.ProcessInput(0, &sample, 0)?;
        }
        drain(&self.mft, || Ok(()))?
            .iter()
            .map(|s| {
                let keyframe = unsafe { s.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0;
                Ok(Encoded { data: bytes_of(s)?, keyframe })
            })
            .collect()
    }
}

pub struct Decoder {
    mft: IMFTransform,
    /// Rows and bytes per row of what the decoder hands back, and the part of it that's picture.
    stride: u32,
    rows: u32,
    width: u32,
    height: u32,
}

impl Decoder {
    pub fn new() -> Result<Decoder> {
        start()?;
        unsafe {
            let mft: IMFTransform = CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            mft.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)?;
            mft.SetInputType(0, &video_type(&MFVideoFormat_H264)?, 0)?;
            let mut d = Decoder { mft, stride: 0, rows: 0, width: 0, height: 0 };
            d.pick_output()?;
            begin(&d.mft)?;
            Ok(d)
        }
    }

    fn pick_output(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let t = self.mft.GetOutputAvailableType(0, i)?;
                if t.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.mft.SetOutputType(0, &t, 0)?;
                let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
                (self.stride, self.rows) = ((size >> 32) as u32, size as u32);
                if let Ok(s) = t.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
                    self.stride = (s as i32).unsigned_abs();
                }
                (self.width, self.height) = ((size >> 32) as u32, size as u32);
                let mut area = MFVideoArea::default();
                let blob = std::slice::from_raw_parts_mut(&mut area as *mut _ as *mut u8, size_of::<MFVideoArea>());
                if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, blob, None).is_ok() && area.Area.cx > 0 {
                    (self.width, self.height) = (area.Area.cx as u32, area.Area.cy as u32);
                }
                return Ok(());
            }
        }
        unreachable!()
    }

    /// One access unit in, Annex B. Out come the pictures it finished, cropped to what's shown.
    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<Nv12>> {
        let sample = sample_of(data, 0, 0)?;
        if let Err(e) = unsafe { self.mft.ProcessInput(0, &sample, 0) } {
            if e.code() != MF_E_NOTACCEPTING {
                return Err(e);
            }
        }
        let mft = self.mft.clone();
        let samples = drain(&mft, || self.pick_output())?;
        samples.iter().map(|s| Ok(self.crop(&bytes_of(s)?))).collect()
    }

    fn crop(&self, raw: &[u8]) -> Nv12 {
        let (stride, w, h) = (self.stride as usize, self.width as usize, self.height as usize);
        let mut data = Vec::with_capacity(gryt_core::video_pixels::nv12_len(w, h));
        for y in 0..h {
            data.extend_from_slice(&raw[y * stride..y * stride + w]);
        }
        let uv = &raw[stride * self.rows as usize..];
        let cw = w.div_ceil(2) * 2;
        for y in 0..h.div_ceil(2) {
            data.extend_from_slice(&uv[y * stride..y * stride + cw]);
        }
        Nv12 { width: self.width, height: self.height, data }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::video_pixels::{bgra_to_nv12, nv12_to_bgra};

    /// A gradient with a square that moves 4px a frame, so every frame differs from the last.
    fn picture(w: usize, h: usize, n: usize) -> Vec<u8> {
        let mut bgra = vec![255; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let inside = (x + 64 * 4).wrapping_sub(n * 4) % w < 40 && (40..100).contains(&y);
                let p = &mut bgra[(y * w + x) * 4..];
                (p[0], p[1], p[2]) = if inside { (0x2a, 0x1e, 0x1e) } else { ((x * 255 / w) as u8, (y * 255 / h) as u8, 0xf6) };
            }
        }
        bgra
    }

    fn mean_error(a: &[u8], b: &[u8]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn frames_come_back_one_for_one_and_look_the_same() {
        let (w, h) = (320, 180);
        let mut enc = Encoder::new(w, h, 30, 2_000_000).unwrap();
        let mut dec = Decoder::new().unwrap();
        let mut decoded = 0;
        for n in 0..20 {
            let bgra = picture(w as usize, h as usize, n);
            let nv12 = Nv12 { width: w, height: h, data: bgra_to_nv12(w as usize, h as usize, &bgra) };
            let out = enc.encode(&nv12, n == 0).unwrap();
            assert_eq!(out.len(), 1, "frame {n} came out {} times, so the encoder holds frames back", out.len());
            assert_eq!(out[0].keyframe, n == 0, "frame {n}");
            let pictures = dec.decode(&out[0].data).unwrap();
            assert_eq!(pictures.len(), 1, "frame {n} decoded to {} pictures", pictures.len());
            let got = &pictures[0];
            assert_eq!((got.width, got.height), (w, h));
            let err = mean_error(&nv12_to_bgra(w as usize, h as usize, &got.data), &bgra);
            assert!(err < 6.0, "frame {n} is off by {err:.1} on average");
            decoded += 1;
        }
        assert_eq!(decoded, 20);
    }

    #[test]
    fn a_forced_keyframe_is_marked_and_decodes_on_a_fresh_decoder() {
        let (w, h) = (320, 180);
        let mut enc = Encoder::new(w, h, 30, 2_000_000).unwrap();
        let mut last = Vec::new();
        for n in 0..6 {
            let nv12 = Nv12 { width: w, height: h, data: bgra_to_nv12(w as usize, h as usize, &picture(w as usize, h as usize, n)) };
            last = enc.encode(&nv12, n == 5).unwrap();
        }
        assert!(last[0].keyframe);
        let pictures = Decoder::new().unwrap().decode(&last[0].data).unwrap();
        assert_eq!(pictures.len(), 1, "a viewer joining at the keyframe saw nothing");
    }
}
