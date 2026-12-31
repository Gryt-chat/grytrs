use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::{Condvar, Mutex};

use gryt_core::video_wire::Codec;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

pub type Result<T> = std::result::Result<T, String>;
pub type Picture = CFRetained<CVPixelBuffer>;

type OSStatus = i32;
type CFRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

type OutputCallback = extern "C" fn(*mut c_void, *mut c_void, OSStatus, u32, *mut c_void, CMTime, CMTime);

#[repr(C)]
struct OutputCallbackRecord {
    callback: OutputCallback,
    refcon: *mut c_void,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: CFRef;
    static kCFBooleanFalse: CFRef;
    fn CFDictionaryCreate(alloc: CFRef, keys: *const CFRef, values: *const CFRef, n: isize, kcb: *const c_void, vcb: *const c_void) -> CFRef;
    fn CFNumberCreate(alloc: CFRef, kind: isize, value: *const c_void) -> CFRef;
    fn CFRelease(cf: CFRef);
    fn CFArrayGetCount(array: CFRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFRef, index: isize) -> CFRef;
    fn CFDictionaryGetValue(dict: CFRef, key: CFRef) -> CFRef;
    fn CFBooleanGetValue(b: CFRef) -> u8;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: CFRef;
    static kCVPixelBufferMetalCompatibilityKey: CFRef;
    static kCVPixelBufferIOSurfacePropertiesKey: CFRef;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMVideoFormatDescriptionCreateFromH264ParameterSets(alloc: CFRef, count: usize, sets: *const *const u8, sizes: *const usize, nal_length_size: i32, out: *mut CFRef) -> OSStatus;
    fn CMVideoFormatDescriptionCreateFromHEVCParameterSets(alloc: CFRef, count: usize, sets: *const *const u8, sizes: *const usize, nal_length_size: i32, extensions: CFRef, out: *mut CFRef) -> OSStatus;
    fn CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(format: CFRef, index: usize, set: *mut *const u8, size: *mut usize, count: *mut usize, nal_length: *mut i32) -> OSStatus;
    fn CMFormatDescriptionGetMediaSubType(format: CFRef) -> u32;
    fn CMBlockBufferCreateWithMemoryBlock(alloc: CFRef, block: *mut c_void, len: usize, block_alloc: CFRef, source: *const c_void, offset: usize, data_len: usize, flags: u32, out: *mut CFRef) -> OSStatus;
    fn CMBlockBufferReplaceDataBytes(src: *const c_void, dest: CFRef, offset: usize, len: usize) -> OSStatus;
    fn CMSampleBufferCreateReady(alloc: CFRef, data: CFRef, format: CFRef, samples: isize, timings: isize, timing: *const c_void, sizes: isize, size: *const usize, out: *mut CFRef) -> OSStatus;
    fn CMSampleBufferGetDataBuffer(sample: CFRef) -> CFRef;
    fn CMSampleBufferGetFormatDescription(sample: CFRef) -> CFRef;
    fn CMSampleBufferGetSampleAttachmentsArray(sample: CFRef, create: u8) -> CFRef;
    fn CMBlockBufferGetDataLength(block: CFRef) -> usize;
    fn CMBlockBufferCopyDataBytes(block: CFRef, offset: usize, len: usize, dest: *mut c_void) -> OSStatus;
    fn CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format: CFRef, index: usize, set: *mut *const u8, size: *mut usize, count: *mut usize, nal_length: *mut i32) -> OSStatus;
    static kCMSampleAttachmentKey_NotSync: CFRef;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    fn VTDecompressionSessionCreate(alloc: CFRef, format: CFRef, spec: CFRef, attrs: CFRef, callback: *const OutputCallbackRecord, out: *mut CFRef) -> OSStatus;
    fn VTDecompressionSessionDecodeFrame(session: CFRef, sample: CFRef, flags: u32, frame_refcon: *mut c_void, info_out: *mut u32) -> OSStatus;
    fn VTDecompressionSessionWaitForAsynchronousFrames(session: CFRef) -> OSStatus;
    fn VTDecompressionSessionInvalidate(session: CFRef);
    fn VTCompressionSessionCreate(alloc: CFRef, width: i32, height: i32, codec: u32, spec: CFRef, source_attrs: CFRef, data_alloc: CFRef, callback: EncodedCallback, refcon: *mut c_void, out: *mut CFRef) -> OSStatus;
    fn VTSessionSetProperty(session: CFRef, key: CFRef, value: CFRef) -> OSStatus;
    fn VTCompressionSessionPrepareToEncodeFrames(session: CFRef) -> OSStatus;
    fn VTCompressionSessionEncodeFrame(session: CFRef, image: CFRef, pts: CMTime, duration: CMTime, props: CFRef, frame_refcon: *mut c_void, info_out: *mut u32) -> OSStatus;
    fn VTCompressionSessionCompleteFrames(session: CFRef, until: CMTime) -> OSStatus;
    fn VTCompressionSessionInvalidate(session: CFRef);
    static kVTCompressionPropertyKey_RealTime: CFRef;
    static kVTCompressionPropertyKey_ProfileLevel: CFRef;
    static kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel: CFRef;
    static kVTProfileLevel_HEVC_Main_AutoLevel: CFRef;
    static kVTCompressionPropertyKey_AllowFrameReordering: CFRef;
    static kVTCompressionPropertyKey_AverageBitRate: CFRef;
    static kVTCompressionPropertyKey_ExpectedFrameRate: CFRef;
    static kVTCompressionPropertyKey_MaxKeyFrameInterval: CFRef;
    static kVTEncodeFrameOptionKey_ForceKeyFrame: CFRef;
    static kVTVideoEncoderSpecification_EnableLowLatencyRateControl: CFRef;
}

type EncodedCallback = extern "C" fn(*mut c_void, *mut c_void, OSStatus, u32, CFRef);

const BIPLANAR_FULL_RANGE: u32 = u32::from_be_bytes(*b"420f");
const CF_NUMBER_SINT32: isize = 3;
const BLOCK_ASSURE_MEMORY_NOW: u32 = 1;

fn check(what: &str, status: OSStatus) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(format!("{what}: OSStatus {status}")) }
}

fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut units = Vec::with_capacity(starts.len());
    for (k, &s) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).map_or(data.len(), |&n| n - 3);
        while end > s && data[end - 1] == 0 && k + 1 < starts.len() {
            end -= 1;
        }
        if end > s {
            units.push(&data[s..end]);
        }
    }
    units
}

const BIPLANAR_VIDEO_RANGE: u32 = u32::from_be_bytes(*b"420v");

// A picture made here: `fill` writes the light and then the colours, each given where it starts and how long a row is.
pub fn picture(width: usize, height: usize, full: bool, fill: impl FnOnce([(*mut u8, usize); 2])) -> Result<Picture> {
    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferCreate(alloc: CFRef, width: usize, height: usize, format: u32, attrs: CFRef, out: *mut *mut CVPixelBuffer) -> i32;
        fn CVPixelBufferLockBaseAddress(b: *mut CVPixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(b: *mut CVPixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddressOfPlane(b: *mut CVPixelBuffer, plane: usize) -> *mut c_void;
        fn CVPixelBufferGetBytesPerRowOfPlane(b: *mut CVPixelBuffer, plane: usize) -> usize;
    }
    // SAFETY: every Core Foundation object made here is released here, and the planes are only written while locked.
    unsafe {
        let none = CFDictionaryCreate(ptr::null(), ptr::null(), ptr::null(), 0, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        let keys = [kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey];
        let attrs = CFDictionaryCreate(ptr::null(), keys.as_ptr(), [none, kCFBooleanTrue].as_ptr(), 2, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        let mut made = ptr::null_mut();
        let status = CVPixelBufferCreate(ptr::null(), width, height, if full { BIPLANAR_FULL_RANGE } else { BIPLANAR_VIDEO_RANGE }, attrs, &mut made);
        CFRelease(attrs);
        CFRelease(none);
        check("pixel buffer", status)?;
        let picture = CFRetained::from_raw(NonNull::new(made).ok_or("no pixel buffer")?);
        check("lock", CVPixelBufferLockBaseAddress(made, 0))?;
        fill([0, 1].map(|p| (CVPixelBufferGetBaseAddressOfPlane(made, p).cast(), CVPixelBufferGetBytesPerRowOfPlane(made, p))));
        CVPixelBufferUnlockBaseAddress(made, 0);
        Ok(picture)
    }
}

struct Output {
    picture: Option<Picture>,
    status: OSStatus,
}

extern "C" fn on_output(_: *mut c_void, slot: *mut c_void, status: OSStatus, _: u32, image: *mut c_void, _: CMTime, _: CMTime) {
    if slot.is_null() {
        return;
    }
    // SAFETY: slot is the &mut Output decode passed for this frame, alive until DecodeFrame returns.
    let out = unsafe { &mut *slot.cast::<Output>() };
    out.status = status;
    if status == 0 {
        out.picture = NonNull::new(image.cast::<CVPixelBuffer>()).map(|i| unsafe { CFRetained::retain(i) });
    }
}

pub fn decodes(codec: u8) -> bool {
    codec == Codec::H264 as u8 || codec == Codec::Hevc as u8
}

pub struct Decoder {
    hevc: bool,
    sets: Vec<Vec<u8>>,
    format: CFRef,
    session: CFRef,
}

impl Decoder {

    pub fn for_codec(codec: u8) -> Result<Decoder> {
        let hevc = codec == Codec::Hevc as u8;
        Ok(Decoder { hevc, sets: vec![Vec::new(); if hevc { 3 } else { 2 }], format: ptr::null(), session: ptr::null() })
    }

    // One picture out for each one in, in the order they came.
    pub fn film(codec: u8) -> Result<Decoder> {
        Decoder::for_codec(codec)
    }

    // Nothing is ever held back here.
    pub fn finish(&mut self) -> Result<Vec<Picture>> {
        Ok(Vec::new())
    }

    fn set_index(&self, nal: &[u8]) -> Option<usize> {
        if self.hevc {
            ((nal[0] >> 1) & 0x3f).checked_sub(32).map(usize::from).filter(|i| *i < 3)
        } else {
            (nal[0] & 0x1f).checked_sub(7).map(usize::from).filter(|i| *i < 2)
        }
    }

    fn delimiter(&self, nal: &[u8]) -> bool {
        if self.hevc { (nal[0] >> 1) & 0x3f == 35 } else { nal[0] & 0x1f == 9 }
    }

    fn close(&mut self) {
        // SAFETY: both were created by this decoder and are released once.
        unsafe {
            if !self.session.is_null() {
                VTDecompressionSessionInvalidate(self.session);
                CFRelease(self.session);
            }
            if !self.format.is_null() {
                CFRelease(self.format);
            }
        }
        self.session = ptr::null();
        self.format = ptr::null();
    }

    fn open(&mut self) -> Result<()> {
        self.close();
        let sets: Vec<*const u8> = self.sets.iter().map(|s| s.as_ptr()).collect();
        let sizes: Vec<usize> = self.sets.iter().map(Vec::len).collect();
        // SAFETY: CoreFoundation/CoreMedia/VideoToolbox calls on live pointers; every object made here is released below or owned by self.
        unsafe {
            let mut format = ptr::null();
            let made = if self.hevc {
                CMVideoFormatDescriptionCreateFromHEVCParameterSets(ptr::null(), sets.len(), sets.as_ptr(), sizes.as_ptr(), 4, ptr::null(), &mut format)
            } else {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(ptr::null(), sets.len(), sets.as_ptr(), sizes.as_ptr(), 4, &mut format)
            };
            check("format", made)?;
            self.format = format;
            let pixel_format = BIPLANAR_FULL_RANGE as i32;
            let number = CFNumberCreate(ptr::null(), CF_NUMBER_SINT32, (&raw const pixel_format).cast());
            let empty = CFDictionaryCreate(ptr::null(), ptr::null(), ptr::null(), 0, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
            let keys = [kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferIOSurfacePropertiesKey];
            let values = [number, kCFBooleanTrue, empty];
            let attrs = CFDictionaryCreate(ptr::null(), keys.as_ptr(), values.as_ptr(), 3, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
            CFRelease(number);
            CFRelease(empty);
            let record = OutputCallbackRecord { callback: on_output, refcon: ptr::null_mut() };
            let mut session = ptr::null();
            let status = VTDecompressionSessionCreate(ptr::null(), format, ptr::null(), attrs, &record, &mut session);
            CFRelease(attrs);
            check("session", status)?;
            self.session = session;
        }
        Ok(())
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<Picture>> {
        let mut avcc = Vec::with_capacity(data.len() + 16);
        let mut sets_changed = false;
        for nal in nal_units(data) {
            if let Some(i) = self.set_index(nal) {
                if nal != self.sets[i].as_slice() {
                    (self.sets[i], sets_changed) = (nal.to_vec(), true);
                }
            } else if !self.delimiter(nal) {
                avcc.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                avcc.extend_from_slice(nal);
            }
        }
        if sets_changed && self.sets.iter().all(|s| !s.is_empty()) {
            self.open()?;
        }
        if avcc.is_empty() {
            return Ok(Vec::new());
        }
        if self.session.is_null() {
            return Err("no parameter sets yet".into());
        }
        let mut out = Output { picture: None, status: 0 };
        // SAFETY: the block and sample are released before return, and WaitForAsynchronousFrames ensures the callback ran while the slot lives.
        unsafe {
            let mut block = ptr::null();
            check("block", CMBlockBufferCreateWithMemoryBlock(ptr::null(), ptr::null_mut(), avcc.len(), ptr::null(), ptr::null(), 0, avcc.len(), BLOCK_ASSURE_MEMORY_NOW, &mut block))?;
            let copied = CMBlockBufferReplaceDataBytes(avcc.as_ptr().cast(), block, 0, avcc.len());
            let mut sample = ptr::null();
            let made = if copied == 0 {
                CMSampleBufferCreateReady(ptr::null(), block, self.format, 1, 0, ptr::null(), 1, &avcc.len(), &mut sample)
            } else {
                copied
            };
            CFRelease(block);
            check("sample", made)?;
            let status = VTDecompressionSessionDecodeFrame(self.session, sample, 0, (&raw mut out).cast(), ptr::null_mut());
            VTDecompressionSessionWaitForAsynchronousFrames(self.session);
            CFRelease(sample);
            check("decode", status)?;
        }
        check("frame", out.status)?;
        Ok(out.picture.into_iter().collect())
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

const INVALID_TIME: CMTime = CMTime { value: 0, timescale: 0, flags: 0, epoch: 0 };

pub struct Done {
    pub stamp: u32,
    pub asked_key: bool,
    pub out: Result<Option<Encoded>>,
}

type Slot = (Mutex<VecDeque<Done>>, Condvar);

extern "C" fn on_encoded(slot: *mut c_void, tag: *mut c_void, status: OSStatus, _: u32, sample: CFRef) {
    if slot.is_null() {
        return;
    }
    // SAFETY: slot is the encoder's boxed Slot, which outlives the session; the sample is VideoToolbox's and only read.
    unsafe {
        let (out, ready) = &*slot.cast::<Slot>();
        let got = match (status, sample.is_null()) {
            (0, true) => Ok(None),
            (0, false) => annex_b(sample).map(Some),
            _ => Err(format!("encode: OSStatus {status}")),
        };
        let tag = tag as usize as u64;
        out.lock().unwrap().push_back(Done { stamp: tag as u32, asked_key: tag >> 32 != 0, out: got });
        ready.notify_one();
    }
}

unsafe fn annex_b(sample: CFRef) -> Result<Encoded> {
    // SAFETY: Core Media reads on a live sample buffer; every pointer read is bounded by its length.
    unsafe {
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, 0);
        let keyframe = attachments.is_null() || CFArrayGetCount(attachments) == 0 || {
            let not_sync = CFDictionaryGetValue(CFArrayGetValueAtIndex(attachments, 0), kCMSampleAttachmentKey_NotSync);
            not_sync.is_null() || CFBooleanGetValue(not_sync) == 0
        };
        let mut data = Vec::new();
        if keyframe {
            let format = CMSampleBufferGetFormatDescription(sample);
            let hevc = CMFormatDescriptionGetMediaSubType(format) == u32::from_be_bytes(*b"hvc1");
            let (mut index, mut count) = (0, 1);
            while index < count {
                let (mut set, mut size, mut nal_length) = (ptr::null(), 0, 0);
                let got = if hevc {
                    CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(format, index, &mut set, &mut size, &mut count, &mut nal_length)
                } else {
                    CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, index, &mut set, &mut size, &mut count, &mut nal_length)
                };
                check("parameter set", got)?;
                data.extend_from_slice(&[0, 0, 0, 1]);
                data.extend_from_slice(std::slice::from_raw_parts(set, size));
                index += 1;
            }
        }
        let block = CMSampleBufferGetDataBuffer(sample);
        let mut avcc = vec![0u8; CMBlockBufferGetDataLength(block)];
        check("copy", CMBlockBufferCopyDataBytes(block, 0, avcc.len(), avcc.as_mut_ptr().cast()))?;
        let mut at = 0;
        while at + 4 <= avcc.len() {
            let len = u32::from_be_bytes(avcc[at..at + 4].try_into().unwrap()) as usize;
            let Some(nal) = avcc.get(at + 4..at + 4 + len) else { break };
            data.extend_from_slice(&[0, 0, 0, 1]);
            data.extend_from_slice(nal);
            at += 4 + len;
        }
        Ok(Encoded { data, keyframe })
    }
}

pub struct Encoder {
    session: CFRef,
    frame: i64,
    fps: i32,
    kbps: u32,
    in_flight: usize,
    slot: Box<Slot>,
}

// SAFETY: the session is only used through &mut self, from the one thread that sends.
unsafe impl Send for Encoder {}

impl Encoder {
    pub fn new(width: u32, height: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        Encoder::open(false, width, height, fps, kbps)
    }

    pub fn hevc(width: u32, height: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        Encoder::open(true, width, height, fps, kbps)
    }

    fn open(hevc: bool, width: u32, height: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        let slot: Box<Slot> = Box::new((Mutex::new(VecDeque::new()), Condvar::new()));
        // SAFETY: VideoToolbox and CoreFoundation calls on objects made and released here; the boxed slot outlives the session.
        unsafe {
            let spec_keys = [kVTVideoEncoderSpecification_EnableLowLatencyRateControl];
            let spec_values = [kCFBooleanTrue];
            // Low-latency rate control halves HEVC's frame rate at 4K (62 against 128 fps), so HEVC goes without.
            let spec = CFDictionaryCreate(ptr::null(), spec_keys.as_ptr(), spec_values.as_ptr(), if hevc { 0 } else { 1 }, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
            let mut session = ptr::null();
            let refcon = (&raw const *slot).cast_mut().cast();
            let made = VTCompressionSessionCreate(ptr::null(), width as i32, height as i32, u32::from_be_bytes(if hevc { *b"hvc1" } else { *b"avc1" }), spec, ptr::null(), ptr::null(), on_encoded, refcon, &mut session);
            CFRelease(spec);
            check("encoder", made)?;
            let encoder = Encoder { session, frame: 0, fps: fps.max(1) as i32, kbps, in_flight: 0, slot };
            let number = |v: i32| CFNumberCreate(ptr::null(), CF_NUMBER_SINT32, (&raw const v).cast());
            let set = |key: CFRef, value: CFRef| check("encoder property", VTSessionSetProperty(session, key, value));
            set(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue)?;
            set(kVTCompressionPropertyKey_ProfileLevel, if hevc { kVTProfileLevel_HEVC_Main_AutoLevel } else { kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel })?;
            let no: CFRef = kCFBooleanFalse;
            set(kVTCompressionPropertyKey_AllowFrameReordering, no)?;
            for (key, value) in [
                (kVTCompressionPropertyKey_AverageBitRate, (kbps as i32).saturating_mul(1000)),
                (kVTCompressionPropertyKey_ExpectedFrameRate, fps as i32),
                (kVTCompressionPropertyKey_MaxKeyFrameInterval, i32::MAX),
            ] {
                let n = number(value);
                let done = set(key, n);
                CFRelease(n);
                done?;
            }
            check("prepare", VTCompressionSessionPrepareToEncodeFrames(session))?;
            Ok(encoder)
        }
    }

    pub fn encode(&mut self, image: &CVPixelBuffer, keyframe: bool) -> Result<Option<Encoded>> {
        self.submit(image, keyframe, 0)?;
        let mut got = self.take(Some(std::time::Duration::from_millis(100)));
        if got.is_empty() {
            // SAFETY: the session is this encoder's; CompleteFrames runs the callback before returning.
            check("complete", unsafe { VTCompressionSessionCompleteFrames(self.session, INVALID_TIME) })?;
            got = self.take(None);
        }
        got.pop().map_or_else(|| Err("the encoder gave nothing back".into()), |d| d.out)
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    pub fn submit(&mut self, image: &CVPixelBuffer, keyframe: bool, stamp: u32) -> Result<()> {
        let small = keyframe && self.frame > 0;
        if small {
            self.set_rate((gryt_core::video_rate::keyframe_bitrate(self.kbps as f64 * 1000.0) / 1000.0) as u32)?;
        }
        let out = self.submit_frame(image, keyframe, stamp);
        if small {
            let (done, ready) = &*self.slot;
            drop(ready.wait_timeout_while(done.lock().unwrap(), std::time::Duration::from_millis(100), |d| d.len() < self.in_flight).unwrap());
            self.set_rate(self.kbps)?;
        }
        out
    }

    pub fn take(&mut self, wait: Option<std::time::Duration>) -> Vec<Done> {
        let (out, ready) = &*self.slot;
        let mut done = out.lock().unwrap();
        if let Some(wait) = wait.filter(|_| done.is_empty() && self.in_flight > 0) {
            done = ready.wait_timeout_while(done, wait, |d| d.is_empty()).unwrap().0;
        }
        let got: Vec<Done> = done.drain(..).collect();
        self.in_flight = self.in_flight.saturating_sub(got.len());
        got
    }

    fn submit_frame(&mut self, image: &CVPixelBuffer, keyframe: bool, stamp: u32) -> Result<()> {
        // SAFETY: the frame options live until EncodeFrame returns; the slot lives as long as the session.
        unsafe {
            let props = if keyframe {
                let keys = [kVTEncodeFrameOptionKey_ForceKeyFrame];
                let values = [kCFBooleanTrue];
                CFDictionaryCreate(ptr::null(), keys.as_ptr(), values.as_ptr(), 1, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks)
            } else {
                ptr::null()
            };
            let pts = CMTime { value: self.frame, timescale: self.fps, flags: 1, epoch: 0 };
            self.frame += 1;
            let image = (image as *const CVPixelBuffer).cast::<c_void>();
            let tag = (u64::from(keyframe) << 32 | u64::from(stamp)) as usize as *mut c_void;
            let status = VTCompressionSessionEncodeFrame(self.session, image, pts, INVALID_TIME, props, tag, ptr::null_mut());
            if !props.is_null() {
                CFRelease(props);
            }
            check("encode frame", status)?;
        }
        self.in_flight += 1;
        Ok(())
    }

    pub fn set_kbps(&mut self, kbps: u32) -> Result<()> {
        self.set_rate(kbps)?;
        self.kbps = kbps;
        Ok(())
    }

    fn set_rate(&self, kbps: u32) -> Result<()> {
        let v = (kbps as i32).saturating_mul(1000);
        // SAFETY: the session is this encoder's; the number lives until the call returns.
        unsafe {
            let n = CFNumberCreate(ptr::null(), CF_NUMBER_SINT32, (&raw const v).cast());
            let done = VTSessionSetProperty(self.session, kVTCompressionPropertyKey_AverageBitRate, n);
            CFRelease(n);
            check("bitrate", done)
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: the session was made by this encoder and is released once; frames still in it call back into the slot first.
        unsafe {
            VTCompressionSessionCompleteFrames(self.session, INVALID_TIME);
            VTCompressionSessionInvalidate(self.session);
            CFRelease(self.session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::nal_units;

    #[test]
    fn splits_three_and_four_byte_start_codes() {
        let data = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 4, 5];
        let units = nal_units(&data);
        assert_eq!(units, vec![&[0x67, 1, 2][..], &[0x68, 3][..], &[0x65, 4, 5][..]]);
    }

    #[test]
    fn nothing_without_a_start_code() {
        assert!(nal_units(&[0x65, 1, 2]).is_empty());
    }

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferCreate(alloc: *const std::ffi::c_void, w: usize, h: usize, format: u32, attrs: *const std::ffi::c_void, out: *mut *mut std::ffi::c_void) -> i32;
    }

    #[test]
    fn what_the_encoder_makes_the_decoder_reads() {
        let (w, h) = (320, 180);
        let mut raw = std::ptr::null_mut();
        // SAFETY: a fresh pixel buffer, owned by the CFRetained below.
        let image = unsafe {
            assert_eq!(CVPixelBufferCreate(std::ptr::null(), w, h, u32::from_be_bytes(*b"420f"), std::ptr::null(), &mut raw), 0);
            objc2_core_foundation::CFRetained::from_raw(std::ptr::NonNull::new(raw.cast()).unwrap())
        };
        let mut encoder = super::Encoder::new(w as u32, h as u32, 60, 2000).unwrap();
        let mut decoder = super::Decoder::for_codec(super::Codec::H264 as u8).unwrap();
        let key = encoder.encode(&image, true).unwrap().unwrap();
        assert!(key.keyframe);
        assert_eq!(nal_units(&key.data).iter().map(|n| n[0] & 0x1f).take(2).collect::<Vec<_>>(), vec![7, 8], "SPS and PPS lead a keyframe");
        let pictures = decoder.decode(&key.data).unwrap();
        assert_eq!(pictures.len(), 1);
        let next = encoder.encode(&image, false).unwrap().unwrap();
        assert!(!next.keyframe);
        assert_eq!(decoder.decode(&next.data).unwrap().len(), 1);
    }

    #[test]
    fn a_smaller_session_scales_a_bigger_frame() {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a fresh pixel buffer, owned by the CFRetained below.
        let image = unsafe {
            assert_eq!(CVPixelBufferCreate(std::ptr::null(), 640, 360, u32::from_be_bytes(*b"420v"), std::ptr::null(), &mut raw), 0);
            objc2_core_foundation::CFRetained::from_raw(std::ptr::NonNull::new(raw.cast()).unwrap())
        };
        let mut encoder = super::Encoder::new(320, 180, 60, 2000).unwrap();
        let key = encoder.encode(&image, true).unwrap().unwrap();
        let pictures = super::Decoder::for_codec(super::Codec::H264 as u8).unwrap().decode(&key.data).unwrap();
        assert_eq!((objc2_core_video::CVPixelBufferGetWidth(&pictures[0]), objc2_core_video::CVPixelBufferGetHeight(&pictures[0])), (320, 180));
    }

    #[test]
    fn hevc_round_trips_with_its_three_parameter_sets() {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a fresh pixel buffer, owned by the CFRetained below.
        let image = unsafe {
            assert_eq!(CVPixelBufferCreate(std::ptr::null(), 320, 180, u32::from_be_bytes(*b"420f"), std::ptr::null(), &mut raw), 0);
            objc2_core_foundation::CFRetained::from_raw(std::ptr::NonNull::new(raw.cast()).unwrap())
        };
        let mut encoder = super::Encoder::hevc(320, 180, 60, 2000).unwrap();
        let mut decoder = super::Decoder::for_codec(gryt_core::video_wire::Codec::Hevc as u8).unwrap();
        let key = encoder.encode(&image, true).unwrap().unwrap();
        assert!(key.keyframe);
        assert_eq!(nal_units(&key.data).iter().map(|n| (n[0] >> 1) & 0x3f).take(3).collect::<Vec<_>>(), vec![32, 33, 34], "VPS, SPS and PPS lead a keyframe");
        assert_eq!(decoder.decode(&key.data).unwrap().len(), 1);
        let next = encoder.encode(&image, false).unwrap().unwrap();
        assert!(!next.keyframe);
        assert_eq!(decoder.decode(&next.data).unwrap().len(), 1);
    }

    #[test]
    fn frames_in_flight_come_back_in_order_with_their_stamps() {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a fresh pixel buffer, owned by the CFRetained below.
        let image = unsafe {
            assert_eq!(CVPixelBufferCreate(std::ptr::null(), 320, 180, u32::from_be_bytes(*b"420f"), std::ptr::null(), &mut raw), 0);
            objc2_core_foundation::CFRetained::from_raw(std::ptr::NonNull::new(raw.cast()).unwrap())
        };
        let mut encoder = super::Encoder::new(320, 180, 60, 2000).unwrap();
        for stamp in [7, 8, 9] {
            encoder.submit(&image, stamp == 7, stamp).unwrap();
        }
        let mut done = Vec::new();
        while encoder.in_flight() > 0 {
            done.extend(encoder.take(Some(std::time::Duration::from_secs(1))));
        }
        assert_eq!(done.iter().map(|d| (d.stamp, d.asked_key)).collect::<Vec<_>>(), [(7, true), (8, false), (9, false)]);
        assert!(done[0].out.as_ref().unwrap().as_ref().unwrap().keyframe);
    }
}
