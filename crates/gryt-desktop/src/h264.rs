use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface, PWSTR};

pub type Result<T> = windows::core::Result<T>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nv12 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub struct Texture {
    pub texture: ID3D11Texture2D,
    pub slice: u32,
    pub width: u32,
    pub height: u32,
}

pub enum Picture {
    Cpu(Nv12),
    Gpu(Texture),
}

impl Picture {
    pub fn size(&self) -> (u32, u32) {
        match self {
            Picture::Cpu(p) => (p.width, p.height),
            Picture::Gpu(t) => (t.width, t.height),
        }
    }
}

pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

pub(crate) fn start() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    static MF: OnceLock<std::result::Result<(), windows::core::Error>> = OnceLock::new();
    MF.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }).clone()
}

pub(crate) fn pack(hi: u32, lo: u32) -> u64 {
    (hi as u64) << 32 | lo as u64
}

pub(crate) fn video_type(subtype: &GUID) -> Result<IMFMediaType> {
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
    events: Option<IMFMediaEventGenerator>,
    wants: u32,
    pub name: String,
    frame_time: i64,
    next: i64,
    _manager: Option<IMFDXGIDeviceManager>,
}

impl Encoder {
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Encoder> {
        match Self::hardware(width, height, fps, bitrate) {
            Ok(Some(e)) => Ok(e),
            _ => Self::software(width, height, fps, bitrate),
        }
    }

    pub fn software(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Encoder> {
        start()?;
        let mft = unsafe { CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)? };
        Self::set_up(mft, None, "Microsoft H.264 (software)".into(), width, height, fps, bitrate)
    }

    pub fn hardware(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Option<Encoder>> {
        Self::hardware_with(None, width, height, fps, bitrate)
    }

    pub fn hardware_on(device: &ID3D11Device, width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Option<Encoder>> {
        start()?;
        let (mut token, mut manager) = (0, None);
        unsafe {
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            manager.ResetDevice(device, token)?;
            Self::hardware_with(Some(manager), width, height, fps, bitrate)
        }
    }

    fn hardware_with(manager: Option<IMFDXGIDeviceManager>, width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Option<Encoder>> {
        start()?;
        unsafe {
            let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
            let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
            let (mut list, mut count) = (std::ptr::null_mut(), 0u32);
            let flags = MFT_ENUM_FLAG(MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_SORTANDFILTER.0);
            MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, Some(&input), Some(&output), &mut list, &mut count)?;
            let found: Vec<Option<IMFActivate>> = (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect();
            CoTaskMemFree(Some(list as _));
            let Some(activate) = found.into_iter().flatten().next() else { return Ok(None) };
            let mut name = PWSTR::null();
            let mut len = 0;
            let label = match activate.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut name, &mut len) {
                Ok(()) => {
                    let s = name.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(name.0 as _));
                    s
                }
                Err(_) => "hardware H.264".into(),
            };
            let mft: IMFTransform = activate.ActivateObject()?;
            mft.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            if let Some(m) = &manager {
                mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, m.as_raw() as usize)?;
            }
            let events = mft.cast()?;
            let mut e = Self::set_up(mft, Some(events), label, width, height, fps, bitrate)?;
            e._manager = manager;
            Ok(Some(e))
        }
    }

    fn set_up(
        mft: IMFTransform,
        events: Option<IMFMediaEventGenerator>,
        name: String,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<Encoder> {
        unsafe {
            // Before the media types: set after them, the software encoder held every frame back.
            let codec: ICodecAPI = mft.cast()?;
            codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))?;
            let _ = codec.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
            let _ = codec.SetValue(&CODECAPI_AVEncCommonQualityVsSpeed, &VARIANT::from(0u32));
            // Not CBR: AMF pads every frame to the bitrate with filler, and the decoder lost the first IDR.
            let _ = codec.SetValue(&CODECAPI_AVEncCommonRateControlMode, &VARIANT::from(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32));
            let _ = codec.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &VARIANT::from(bitrate * 2));
            let _ = codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps * 10));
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
            Ok(Encoder { mft, codec, events, wants: 0, name, frame_time: 10_000_000 / fps.max(1) as i64, next: 0, _manager: None })
        }
    }

    pub fn hardware_backed(&self) -> bool {
        self.events.is_some()
    }

    pub fn encode(&mut self, frame: &Nv12, keyframe: bool) -> Result<Vec<Encoded>> {
        let sample = sample_of(&frame.data, self.next * self.frame_time, self.frame_time)?;
        self.encode_sample(sample, keyframe)
    }

    pub fn encode_texture(&mut self, texture: &ID3D11Texture2D, keyframe: bool) -> Result<Vec<Encoded>> {
        let sample = unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.next * self.frame_time)?;
            sample.SetSampleDuration(self.frame_time)?;
            sample
        };
        self.encode_sample(sample, keyframe)
    }

    pub fn set_bitrate(&self, bitrate: u32) -> Result<()> {
        // Microsoft's software encoder accepts the value and keeps its old rate.
        if !self.hardware_backed() {
            return Err(E_NOTIMPL.into());
        }
        unsafe {
            self.codec.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bitrate))?;
            let _ = self.codec.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &VARIANT::from(bitrate * 2));
        }
        Ok(())
    }

    fn encode_sample(&mut self, sample: IMFSample, keyframe: bool) -> Result<Vec<Encoded>> {
        if keyframe {
            unsafe { self.codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32))? };
        }
        self.next += 1;
        let samples = match self.events.clone() {
            None => {
                unsafe { self.mft.ProcessInput(0, &sample, 0)? };
                drain(&self.mft, || Ok(()))?
            }
            Some(events) => self.encode_async(&events, &sample)?,
        };
        samples
            .iter()
            .map(|s| {
                let keyframe = unsafe { s.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0;
                Ok(Encoded { data: bytes_of(s)?, keyframe })
            })
            .collect()
    }

    fn encode_async(&mut self, events: &IMFMediaEventGenerator, sample: &IMFSample) -> Result<Vec<IMFSample>> {
        let mut fed = false;
        let mut out = Vec::new();
        loop {
            if !fed && self.wants > 0 {
                self.wants -= 1;
                unsafe { self.mft.ProcessInput(0, sample, 0)? };
                fed = true;
            }
            let kind = unsafe { events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?.GetType()? };
            if kind == METransformNeedInput.0 as u32 {
                self.wants += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                let mut buf = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(None),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                let r = unsafe { self.mft.ProcessOutput(0, &mut buf, &mut status) };
                let sample = ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pSample, ManuallyDrop::new(None)));
                drop(ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pEvents, ManuallyDrop::new(None))));
                r?;
                out.extend(sample);
                if fed {
                    return Ok(out);
                }
            }
        }
    }
}

pub struct Decoder {
    mft: IMFTransform,
    #[cfg_attr(not(test), allow(dead_code))] // holds the device and its manager alive
    gpu: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
    activate: Option<IMFActivate>,
    zero_copy: bool,
    at_once: bool,
    stride: u32,
    rows: u32,
    width: u32,
    height: u32,
}

pub fn decodes(codec: u8) -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static HEVC: AtomicU8 = AtomicU8::new(0);
    if codec == gryt_core::video_wire::Codec::H264 as u8 {
        return true;
    }
    if codec != gryt_core::video_wire::Codec::Hevc as u8 {
        return false;
    }
    if HEVC.compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        std::thread::spawn(|| HEVC.store(if Decoder::for_codec(gryt_core::video_wire::Codec::Hevc as u8).is_ok() { 2 } else { 3 }, Ordering::Relaxed));
    }
    HEVC.load(Ordering::Relaxed) == 2
}

// Only Microsoft's own HEVC decoder (from the Store's HEVC Video Extensions) gets strangers' bitstreams.
fn hevc_decoder() -> Result<IMFActivate> {
    start()?;
    unsafe {
        let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_HEVC };
        let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
        let (mut list, mut count) = (std::ptr::null_mut(), 0u32);
        let flags = MFT_ENUM_FLAG(MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_LOCALMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0);
        MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, flags, Some(&input), Some(&output), &mut list, &mut count)?;
        let found: Vec<Option<IMFActivate>> = (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list as _));
        found
            .into_iter()
            .flatten()
            .find(|a| a.GetGUID(&MFT_TRANSFORM_CLSID_Attribute).is_ok_and(|c| c == CLSID_MSH265DecoderMFT) || from_hevc_extension(a))
            .ok_or_else(|| windows::core::Error::from(E_NOTIMPL))
    }
}

// The Store's HEVC Video Extensions MFT has no CLSID attribute; its package family name (Microsoft's publisher id) says who made it.
const MFT_PACKAGE_FAMILY_NAME: windows::core::GUID = windows::core::GUID::from_u128(0x9d8b61a8_6bc8_4bff_b31f_3a31060afa3d);

fn from_hevc_extension(a: &IMFActivate) -> bool {
    let (mut name, mut len) = (PWSTR::null(), 0);
    unsafe {
        if a.GetAllocatedString(&MFT_PACKAGE_FAMILY_NAME, &mut name, &mut len).is_err() {
            return false;
        }
        let ok = name.to_string().is_ok_and(|s| s == "Microsoft.HEVCVideoExtension_8wekyb3d8bbwe");
        CoTaskMemFree(Some(name.0 as _));
        ok
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn own_device() -> Result<ID3D11Device> {
    unsafe {
        let mut device = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        Ok(device)
    }
}

fn on_device(mft: &IMFTransform, device: &ID3D11Device) -> Result<(ID3D11Device, IMFDXGIDeviceManager)> {
    unsafe {
        if mft.GetAttributes()?.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
            return Err(E_NOTIMPL.into());
        }
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        manager.ResetDevice(device, token)?;
        mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
        Ok((device.clone(), manager))
    }
}

impl Decoder {
    pub fn for_codec(codec: u8) -> Result<Decoder> {
        Self::made(codec, None, true)
    }

    // Films have pictures that need a later one, so they come out in the order they're shown.
    pub fn film(codec: u8) -> Result<Decoder> {
        Self::made(codec, None, false)
    }

    // Decodes into textures on device, which must be multithread protected; pictures() hands them out without a copy.
    pub fn on_gpu(codec: u8, device: &ID3D11Device) -> Result<Decoder> {
        let mut d = Self::made(codec, Some(device), true)?;
        d.zero_copy = true;
        Ok(d)
    }

    fn made(codec: u8, device: Option<&ID3D11Device>, at_once: bool) -> Result<Decoder> {
        start()?;
        if codec != gryt_core::video_wire::Codec::Hevc as u8 {
            let mft: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)? };
            let gpu = device.map(|d| on_device(&mft, d)).transpose()?;
            return Self::set_up(mft, gpu, &MFVideoFormat_H264, at_once);
        }
        let activate = hevc_decoder()?;
        let made = unsafe { activate.ActivateObject::<IMFTransform>() }.and_then(|mft| {
            let gpu = device.map(|d| on_device(&mft, d)).transpose()?;
            Self::set_up(mft, gpu, &MFVideoFormat_HEVC, at_once)
        });
        match made {
            Ok(mut d) => {
                d.activate = Some(activate);
                Ok(d)
            }
            Err(e) => {
                let _ = unsafe { activate.ShutdownObject() };
                Err(e)
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new() -> Result<Decoder> {
        Self::software()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn software() -> Result<Decoder> {
        Self::made(gryt_core::video_wire::Codec::H264 as u8, None, true)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn hardware() -> Result<Decoder> {
        start()?;
        Self::made(gryt_core::video_wire::Codec::H264 as u8, Some(&own_device()?), true)
    }

    fn set_up(mft: IMFTransform, gpu: Option<(ID3D11Device, IMFDXGIDeviceManager)>, subtype: &GUID, at_once: bool) -> Result<Decoder> {
        unsafe {
            mft.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, u32::from(at_once))?;
            let vt = video_type(subtype)?;
            // The Store HEVC decoder offers no output type until the input has a size; a stream change corrects it.
            if *subtype == MFVideoFormat_HEVC {
                vt.SetUINT64(&MF_MT_FRAME_SIZE, (1920u64 << 32) | 1080)?;
            }
            mft.SetInputType(0, &vt, 0)?;
            let mut d = Decoder { mft, gpu, activate: None, zero_copy: false, at_once, stride: 0, rows: 0, width: 0, height: 0 };
            d.pick_output()?;
            begin(&d.mft)?;
            Ok(d)
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn hardware_backed(&self) -> bool {
        self.gpu.is_some()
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

    fn feed(&mut self, data: &[u8]) -> Result<Vec<IMFSample>> {
        // The Store HEVC decoder holds a picture until the next delimiter arrives, so each frame ends with one.
        let sample = if self.activate.is_some() { sample_of(&[data, &[0, 0, 0, 1, 0x46, 0x01, 0x50]].concat(), 0, 0)? } else { sample_of(data, 0, 0)? };
        if let Err(e) = unsafe { self.mft.ProcessInput(0, &sample, 0) } {
            if e.code() != MF_E_NOTACCEPTING {
                return Err(e);
            }
        }
        let mft = self.mft.clone();
        let mut out = drain(&mft, || self.pick_output())?;
        // On a busy computer Microsoft's decoder asks for more input with the picture almost ready.
        for _ in 0..3 {
            if !out.is_empty() || !self.at_once {
                break;
            }
            std::thread::yield_now();
            out = drain(&mft, || self.pick_output())?;
        }
        Ok(out)
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<Nv12>> {
        self.feed(data)?.iter().map(|s| Ok(self.crop(&bytes_of(s)?))).collect()
    }

    // The pictures it still holds. After this it takes no more.
    pub fn finish(&mut self) -> Result<Vec<Nv12>> {
        unsafe { self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)? };
        let mft = self.mft.clone();
        drain(&mft, || self.pick_output())?.iter().map(|s| Ok(self.crop(&bytes_of(s)?))).collect()
    }

    pub fn pictures(&mut self, data: &[u8]) -> Result<Vec<Picture>> {
        if !self.zero_copy {
            return Ok(self.decode(data)?.into_iter().map(Picture::Cpu).collect());
        }
        let samples = self.feed(data)?;
        let (width, height) = (self.width, self.height);
        samples
            .iter()
            .map(|s| unsafe {
                let buffer: IMFDXGIBuffer = s.GetBufferByIndex(0)?.cast()?;
                let mut raw = std::ptr::null_mut();
                buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
                Ok(Picture::Gpu(Texture { texture: ID3D11Texture2D::from_raw(raw), slice: buffer.GetSubresourceIndex()?, width, height }))
            })
            .collect()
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

impl Drop for Decoder {
    fn drop(&mut self) {
        if let Some(a) = &self.activate {
            // SAFETY: the activation object made this decoder's MFT; shutting it down releases what it holds.
            let _ = unsafe { a.ShutdownObject() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::video_pixels::{bgra_to_nv12, nv12_to_bgra};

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

    fn encoders(w: u32, h: u32) -> Vec<Encoder> {
        let mut all = vec![Encoder::software(w, h, 30, 2_000_000).unwrap()];
        all.extend(Encoder::hardware(w, h, 30, 2_000_000).unwrap());
        all
    }

    fn pairs(w: u32, h: u32) -> Vec<(Encoder, Decoder)> {
        let decoders = || [Some(Decoder::software().unwrap()), Decoder::hardware().ok()].into_iter().flatten();
        let mut out = Vec::new();
        for (i, _) in encoders(w, h).iter().enumerate() {
            for dec in decoders() {
                out.push((encoders(w, h).swap_remove(i), dec));
            }
        }
        out
    }

    fn mean_error(a: &[u8], b: &[u8]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn frames_come_back_one_for_one_and_look_the_same() {
        let (w, h) = (640, 360);
        for (mut enc, mut dec) in pairs(w, h) {
            for n in 0..20 {
                let bgra = picture(w as usize, h as usize, n);
                let nv12 = Nv12 { width: w, height: h, data: bgra_to_nv12(w as usize, h as usize, &bgra) };
                let out = enc.encode(&nv12, n == 0).unwrap();
                let name = &format!("{} into {}", enc.name, if dec.hardware_backed() { "GPU decode" } else { "software decode" });
                assert_eq!(out.len(), 1, "{name}: frame {n} came out {} times", out.len());
                assert_eq!(out[0].keyframe, n == 0, "{name}: frame {n}");
                let pictures = dec.decode(&out[0].data).unwrap();
                assert_eq!(pictures.len(), 1, "{name}: frame {n} decoded to {} pictures", pictures.len());
                let got = &pictures[0];
                assert_eq!((got.width, got.height), (w, h));
                let err = mean_error(&nv12_to_bgra(w as usize, h as usize, &got.data), &bgra);
                assert!(err < 6.0, "{name}: frame {n} is off by {err:.1} on average");
            }
        }
    }

    #[test]
    fn a_forced_keyframe_is_marked_and_decodes_on_a_fresh_decoder() {
        let (w, h) = (640, 360);
        for mut enc in encoders(w, h) {
            let mut last = Vec::new();
            for n in 0..6 {
                let nv12 = Nv12 { width: w, height: h, data: bgra_to_nv12(w as usize, h as usize, &picture(w as usize, h as usize, n)) };
                last = enc.encode(&nv12, n == 5).unwrap();
            }
            assert!(last[0].keyframe, "{}", enc.name);
            let pictures = Decoder::new().unwrap().decode(&last[0].data).unwrap();
            assert_eq!(pictures.len(), 1, "{}: a viewer joining at the keyframe saw nothing", enc.name);
        }
    }

    #[test]
    fn a_lower_bitrate_makes_smaller_frames() {
        let (w, h) = (640usize, 360usize);
        let mut seed = 0x9e37_79b9u32;
        let mut frame = 0;
        let mut noise = || {
            frame += 1;
            let mut data = bgra_to_nv12(w, h, &picture(w, h, frame));
            for px in &mut data {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *px = px.saturating_add((seed & 15) as u8);
            }
            data
        };
        for mut enc in encoders(w as u32, h as u32) {
            let mut bytes = |enc: &mut Encoder, n: usize| (0..n).map(|i| enc.encode(&Nv12 { width: w as u32, height: h as u32, data: noise() }, i == 0).unwrap().iter().map(|e| e.data.len()).sum::<usize>()).sum::<usize>();
            if !enc.hardware_backed() {
                assert!(enc.set_bitrate(200_000).is_err(), "{}", enc.name);
                continue;
            }
            bytes(&mut enc, 30);
            let high = bytes(&mut enc, 30);
            enc.set_bitrate(200_000).unwrap();
            bytes(&mut enc, 30);
            let low = bytes(&mut enc, 30);
            assert!(low * 3 < high, "{}: {high} bytes at 2 Mbps, {low} at 200 kbps", enc.name);
        }
    }

    #[test]
    #[ignore]
    fn write_clip() {
        let path = std::env::var("GRYT_CLIP").expect("GRYT_CLIP names the file to write");
        let (w, h) = (1280, 720);
        let mut enc = Encoder::new(w, h, 30, 2_000_000).unwrap();
        let mut out = Vec::new();
        for n in 0..90 {
            let nv12 = Nv12 { width: w, height: h, data: bgra_to_nv12(w as usize, h as usize, &picture(w as usize, h as usize, n)) };
            for e in enc.encode(&nv12, n == 0).unwrap() {
                out.extend_from_slice(&(e.data.len() as u32).to_be_bytes());
                out.push(e.keyframe as u8);
                out.extend_from_slice(&e.data);
            }
        }
        std::fs::write(&path, out).unwrap();
    }

    #[test]
    fn an_hevc_clip_decodes_where_the_hevc_extension_is() {
        let Ok(mut dec) = Decoder::for_codec(gryt_core::video_wire::Codec::Hevc as u8) else {
            eprintln!("no HEVC decoder here; install HEVC Video Extensions to run this");
            return;
        };
        let mut software = Decoder::software().unwrap();
        let h264: Vec<Nv12> = units(include_bytes!("../testdata/moving-160x90.h264"), 0x09).iter().flat_map(|au| software.decode(au).unwrap()).collect();
        for (n, au) in units(include_bytes!("../testdata/moving-160x90.hevc"), 0x46).iter().enumerate() {
            let pictures = dec.decode(au).unwrap();
            assert_eq!(pictures.len(), 1, "frame {n} came out {} times on arrival", pictures.len());
            let p = &pictures[0];
            assert_eq!((p.width, p.height, p.data.len()), (160, 90, gryt_core::video_pixels::nv12_len(160, 90)));
            assert!(mean_error(&p.data, &h264[n].data) < 2.0, "frame {n} isn't the picture it was sent as");
        }
    }

    fn units(clip: &[u8], aud: u8) -> Vec<&[u8]> {
        let starts: Vec<usize> = (0..clip.len() - 4).filter(|&i| clip[i..].starts_with(&[0, 0, 0, 1, aud])).collect();
        starts.iter().enumerate().map(|(n, &s)| &clip[s..*starts.get(n + 1).unwrap_or(&clip.len())]).collect()
    }

    fn real_gpu() -> bool {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return false };
        let real = (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok()).any(|a| {
            unsafe { a.GetDesc1() }.is_ok_and(|d| d.VendorId != 0x1414 && d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
        });
        if !real {
            eprintln!("no GPU here, only the Basic Render Driver; skipping");
        }
        real
    }

    #[test]
    fn the_gpu_decoder_is_there_where_d3d11_is() {
        if !real_gpu() {
            return;
        }
        assert!(Decoder::hardware().is_ok_and(|d| d.hardware_backed()));
    }

    #[test]
    fn on_a_gpu_device_pictures_stay_on_the_gpu_at_their_shown_size() {
        if !real_gpu() {
            return;
        }
        let mut dec = Decoder::on_gpu(gryt_core::video_wire::Codec::H264 as u8, &own_device().unwrap()).unwrap();
        let clip = units(include_bytes!("../testdata/moving-160x90.h264"), 0x09);
        let pictures: Vec<Picture> = clip.iter().flat_map(|au| dec.pictures(au).unwrap()).collect();
        assert_eq!(pictures.len(), clip.len());
        for p in &pictures {
            let Picture::Gpu(t) = p else { panic!("a picture came back through the CPU") };
            assert_eq!((t.width, t.height), (160, 90));
            let mut desc = windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
            unsafe { t.texture.GetDesc(&mut desc) };
            assert!(desc.Width >= 160 && desc.Height >= 90);
        }
    }

    #[test]
    fn new_prefers_the_gpu() {
        let hardware = Encoder::hardware(640, 360, 30, 2_000_000).unwrap().is_some();
        assert_eq!(Encoder::new(640, 360, 30, 2_000_000).unwrap().hardware_backed(), hardware);
    }
}
