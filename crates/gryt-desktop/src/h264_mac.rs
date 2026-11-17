//! H.264 decoding on macOS with VideoToolbox, into the biplanar full-range CVPixelBuffers that
//! `gpui::surface` draws. Annex B in, one picture out per access unit, no reordering.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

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
    fn CFDictionaryCreate(alloc: CFRef, keys: *const CFRef, values: *const CFRef, n: isize, kcb: *const c_void, vcb: *const c_void) -> CFRef;
    fn CFNumberCreate(alloc: CFRef, kind: isize, value: *const c_void) -> CFRef;
    fn CFRelease(cf: CFRef);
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
    fn CMBlockBufferCreateWithMemoryBlock(alloc: CFRef, block: *mut c_void, len: usize, block_alloc: CFRef, source: *const c_void, offset: usize, data_len: usize, flags: u32, out: *mut CFRef) -> OSStatus;
    fn CMBlockBufferReplaceDataBytes(src: *const c_void, dest: CFRef, offset: usize, len: usize) -> OSStatus;
    fn CMSampleBufferCreateReady(alloc: CFRef, data: CFRef, format: CFRef, samples: isize, timings: isize, timing: *const c_void, sizes: isize, size: *const usize, out: *mut CFRef) -> OSStatus;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    fn VTDecompressionSessionCreate(alloc: CFRef, format: CFRef, spec: CFRef, attrs: CFRef, callback: *const OutputCallbackRecord, out: *mut CFRef) -> OSStatus;
    fn VTDecompressionSessionDecodeFrame(session: CFRef, sample: CFRef, flags: u32, frame_refcon: *mut c_void, info_out: *mut u32) -> OSStatus;
    fn VTDecompressionSessionWaitForAsynchronousFrames(session: CFRef) -> OSStatus;
    fn VTDecompressionSessionInvalidate(session: CFRef);
}

/// `'420f'`, the only layout GPUI's Metal surface path accepts.
const BIPLANAR_FULL_RANGE: u32 = u32::from_be_bytes(*b"420f");
const CF_NUMBER_SINT32: isize = 3;
const BLOCK_ASSURE_MEMORY_NOW: u32 = 1;

fn check(what: &str, status: OSStatus) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(format!("{what}: OSStatus {status}")) }
}

/// The NAL units of an Annex B stream, start codes stripped.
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

/// What the output callback hands back for one frame.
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

pub struct Decoder {
    sps: Vec<u8>,
    pps: Vec<u8>,
    format: CFRef,
    session: CFRef,
}

impl Decoder {
    pub fn new() -> Result<Decoder> {
        Ok(Decoder { sps: Vec::new(), pps: Vec::new(), format: ptr::null(), session: ptr::null() })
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
        let sets = [self.sps.as_ptr(), self.pps.as_ptr()];
        let sizes = [self.sps.len(), self.pps.len()];
        // SAFETY: plain CoreFoundation/CoreMedia/VideoToolbox calls on pointers that outlive them;
        // every object made here is either released below or owned by self.
        unsafe {
            let mut format = ptr::null();
            check("format", CMVideoFormatDescriptionCreateFromH264ParameterSets(ptr::null(), 2, sets.as_ptr(), sizes.as_ptr(), 4, &mut format))?;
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

    /// One access unit in, its picture out. Nothing comes out until the first SPS and PPS.
    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<Picture>> {
        let mut avcc = Vec::with_capacity(data.len() + 16);
        let mut sets_changed = false;
        for nal in nal_units(data) {
            match nal[0] & 0x1f {
                7 if nal != self.sps.as_slice() => (self.sps, sets_changed) = (nal.to_vec(), true),
                8 if nal != self.pps.as_slice() => (self.pps, sets_changed) = (nal.to_vec(), true),
                7 | 8 | 9 => {}
                _ => {
                    avcc.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    avcc.extend_from_slice(nal);
                }
            }
        }
        if sets_changed && !self.sps.is_empty() && !self.pps.is_empty() {
            self.open()?;
        }
        if avcc.is_empty() {
            return Ok(Vec::new());
        }
        if self.session.is_null() {
            return Err("no SPS and PPS yet".into());
        }
        let mut out = Output { picture: None, status: 0 };
        // SAFETY: the block and sample are released before return; the slot outlives the
        // synchronous decode, and WaitForAsynchronousFrames makes sure the callback has run.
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
}
