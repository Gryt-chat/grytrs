use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::null_mut;

use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{Interface, Result, s, w};

use crate::h264::Encoded;

const AMF_OK: i32 = 0;
const AMF_REPEAT: i32 = 24;
const AMF_INPUT_FULL: i32 = 25;
const AMF_NEED_MORE_INPUT: i32 = 44;
const AMF_FULL_VERSION: u64 = 1 << 48 | 5 << 32 | 3 << 16;
const AMF_DX11_0: i32 = 110;
const AMF_SURFACE_NV12: i32 = 1;

const VARIANT_BOOL: i32 = 1;
const VARIANT_INT64: i32 = 2;
const VARIANT_SIZE: i32 = 5;
const VARIANT_RATE: i32 = 7;

const USAGE_ULTRA_LOW_LATENCY: i64 = 1;
const PROFILE_MAIN: i64 = 77;
const QUALITY_SPEED: i64 = 1;
const RC_PEAK_CONSTRAINED_VBR: i64 = 2;
const PICTURE_IDR: i64 = 2;
const OUTPUT_IDR: i64 = 0;
const HEVC_PROFILE_MAIN: i64 = 1;
const HEVC_QUALITY_SPEED: i64 = 10;
const HEVC_HEADERS_AT_IDR: i64 = 2;

const RELEASE: usize = 1;
const QUERY_INTERFACE: usize = 2;
const SET_PROPERTY: usize = 3;
const GET_PROPERTY: usize = 4;
const BUFFER_GET_SIZE: usize = 24;
const BUFFER_GET_NATIVE: usize = 25;
const CONTEXT_TERMINATE: usize = 13;
const CONTEXT_INIT_DX11: usize = 18;
const CONTEXT_SURFACE_FROM_DX11: usize = 49;
const COMPONENT_INIT: usize = 17;
const COMPONENT_TERMINATE: usize = 19;
const COMPONENT_SUBMIT: usize = 22;
const COMPONENT_QUERY: usize = 23;
const FACTORY_CREATE_CONTEXT: usize = 0;
const FACTORY_CREATE_COMPONENT: usize = 1;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const IID_AMF_BUFFER: Guid = Guid(0xb04b7248, 0xb6f0, 0x4321, [0xb6, 0x91, 0xba, 0xa4, 0x74, 0x0f, 0x9f, 0xcb]);

#[repr(C)]
#[derive(Clone, Copy)]
union Value {
    b: u8,
    i: i64,
    pair: [u32; 2],
    wide: [u64; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    ty: i32,
    value: Value,
}
const _: () = assert!(std::mem::size_of::<Variant>() == 24);

fn int(i: i64) -> Variant {
    Variant { ty: VARIANT_INT64, value: Value { wide: [i as u64, 0] } }
}
fn boolean(b: bool) -> Variant {
    let mut v = Variant { ty: VARIANT_BOOL, value: Value { wide: [0, 0] } };
    v.value.b = b as u8;
    v
}
fn pair(ty: i32, a: u32, b: u32) -> Variant {
    let mut v = Variant { ty, value: Value { wide: [0, 0] } };
    v.value.pair = [a, b];
    v
}

unsafe fn slot<F: Copy>(this: *mut c_void, i: usize) -> F {
    unsafe {
        let vtbl = *(this as *const *const *const c_void);
        std::mem::transmute_copy(&*vtbl.add(i))
    }
}

unsafe fn release(this: *mut c_void) {
    if !this.is_null() {
        unsafe { slot::<unsafe extern "system" fn(*mut c_void) -> i32>(this, RELEASE)(this) };
    }
}

unsafe fn set(this: *mut c_void, name: &[u16], v: Variant) -> i32 {
    unsafe { slot::<unsafe extern "system" fn(*mut c_void, *const u16, Variant) -> i32>(this, SET_PROPERTY)(this, name.as_ptr(), v) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fail(what: &str, r: i32) -> windows::core::Error {
    windows::core::Error::new(E_FAIL, format!("AMF {what}: {r}"))
}

pub struct AmfEncoder {
    _lib: HMODULE,
    context: *mut c_void,
    encoder: *mut c_void,
    pending: VecDeque<bool>,
    idr_name: Vec<u16>,
    header_names: Vec<Vec<u16>>,
    out_type_name: Vec<u16>,
    rate_names: [Vec<u16>; 2],
    _device: ID3D11Device,
}

unsafe impl Send for AmfEncoder {}

impl AmfEncoder {
    pub fn new(device: &ID3D11Device, width: u32, height: u32, fps: u32, bitrate: u32, hevc: bool) -> Result<Option<AmfEncoder>> {
        unsafe {
            let Ok(lib) = LoadLibraryW(w!("amfrt64.dll")) else { return Ok(None) };
            let Some(init) = GetProcAddress(lib, s!("AMFInit")) else { return Ok(None) };
            let init: unsafe extern "C" fn(u64, *mut *mut c_void) -> i32 = std::mem::transmute(init);
            let mut factory = null_mut();
            let r = init(AMF_FULL_VERSION, &mut factory);
            if r != AMF_OK {
                return Err(fail("AMFInit", r));
            }
            let mut context = null_mut();
            let r = slot::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(factory, FACTORY_CREATE_CONTEXT)(factory, &mut context);
            if r != AMF_OK {
                return Err(fail("CreateContext", r));
            }
            let mut me = AmfEncoder {
                _lib: lib,
                context,
                encoder: null_mut(),
                pending: VecDeque::new(),
                idr_name: wide(if hevc { "HevcForcePictureType" } else { "ForcePictureType" }),
                header_names: if hevc { vec![wide("HevcInsertHeader")] } else { vec![wide("InsertSPS"), wide("InsertPPS")] },
                out_type_name: wide(if hevc { "HevcOutputDataType" } else { "OutputDataType" }),
                rate_names: if hevc { [wide("HevcTargetBitrate"), wide("HevcPeakBitrate")] } else { [wide("TargetBitrate"), wide("PeakBitrate")] },
                _device: device.clone(),
            };
            let r = slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, i32) -> i32>(context, CONTEXT_INIT_DX11)(context, device.as_raw(), AMF_DX11_0);
            if r != AMF_OK {
                return Err(fail("InitDX11", r));
            }
            let id = wide(if hevc { "AMFVideoEncoderHW_HEVC" } else { "AMFVideoEncoderVCE_AVC" });
            let mut encoder = null_mut();
            let r = slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *const u16, *mut *mut c_void) -> i32>(factory, FACTORY_CREATE_COMPONENT)(
                factory,
                context,
                id.as_ptr(),
                &mut encoder,
            );
            if r != AMF_OK {
                return Err(fail("CreateComponent", r));
            }
            me.encoder = encoder;
            let idr = (fps * 10) as i64;
            let avc = [
                ("Usage", int(USAGE_ULTRA_LOW_LATENCY)),
                ("Profile", int(PROFILE_MAIN)),
                ("FrameSize", pair(VARIANT_SIZE, width, height)),
                ("FrameRate", pair(VARIANT_RATE, fps, 1)),
                ("LowLatencyInternal", boolean(true)),
                ("QualityPreset", int(QUALITY_SPEED)),
                ("RateControlMethod", int(RC_PEAK_CONSTRAINED_VBR)),
                ("TargetBitrate", int(bitrate as i64)),
                ("PeakBitrate", int(bitrate as i64 * 2)),
                ("BPicturesPattern", int(0)),
                ("IDRPeriod", int(idr)),
                ("HeaderInsertionSpacing", int(idr)),
                ("FillerDataEnable", boolean(false)),
                ("QueryTimeout", int(0)),
            ];
            let hevc_settings = [
                ("HevcUsage", int(USAGE_ULTRA_LOW_LATENCY)),
                ("HevcProfile", int(HEVC_PROFILE_MAIN)),
                ("HevcFrameSize", pair(VARIANT_SIZE, width, height)),
                ("HevcFrameRate", pair(VARIANT_RATE, fps, 1)),
                ("LowLatencyInternal", boolean(true)),
                ("HevcQualityPreset", int(HEVC_QUALITY_SPEED)),
                ("HevcRateControlMethod", int(RC_PEAK_CONSTRAINED_VBR)),
                ("HevcTargetBitrate", int(bitrate as i64)),
                ("HevcPeakBitrate", int(bitrate as i64 * 2)),
                ("HevcGOPSize", int(idr)),
                ("HevcGOPSPerIDR", int(1)),
                ("HevcHeaderInsertionMode", int(HEVC_HEADERS_AT_IDR)),
                ("HevcFillerDataEnable", boolean(false)),
                ("HevcQueryTimeout", int(0)),
            ];
            for (name, v) in if hevc { hevc_settings } else { avc } {
                let r = set(encoder, &wide(name), v);
                if r != AMF_OK {
                    eprintln!("amf      {name} refused: {r}");
                }
            }
            let r = slot::<unsafe extern "system" fn(*mut c_void, i32, i32, i32) -> i32>(encoder, COMPONENT_INIT)(encoder, AMF_SURFACE_NV12, width as i32, height as i32);
            if r != AMF_OK {
                return Err(fail("Init", r));
            }
            Ok(Some(me))
        }
    }

    pub fn set_bitrate(&mut self, bitrate: u32) -> Result<()> {
        for (name, v) in self.rate_names.iter().zip([bitrate as i64, bitrate as i64 * 2]) {
            // SAFETY: the encoder is this one's and lives as long as self.
            let r = unsafe { set(self.encoder, name, int(v)) };
            if r != AMF_OK {
                return Err(fail("bitrate", r));
            }
        }
        Ok(())
    }

    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }

    pub fn submit(&mut self, texture: &ID3D11Texture2D, keyframe: bool) -> Result<bool> {
        unsafe {
            let mut surface = null_mut();
            let r = slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void, *mut c_void) -> i32>(self.context, CONTEXT_SURFACE_FROM_DX11)(
                self.context,
                texture.as_raw(),
                &mut surface,
                null_mut(),
            );
            if r != AMF_OK {
                return Err(fail("CreateSurfaceFromDX11Native", r));
            }
            if keyframe {
                set(surface, &self.idr_name, int(PICTURE_IDR));
                for name in &self.header_names {
                    set(surface, name, boolean(true));
                }
            }
            let r = slot::<unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32>(self.encoder, COMPONENT_SUBMIT)(self.encoder, surface);
            release(surface);
            match r {
                AMF_OK | AMF_NEED_MORE_INPUT => {
                    self.pending.push_back(keyframe);
                    Ok(true)
                }
                AMF_INPUT_FULL => Ok(false),
                r => Err(fail("SubmitInput", r)),
            }
        }
    }

    pub fn poll(&mut self) -> Result<Vec<Encoded>> {
        let mut out = Vec::new();
        unsafe {
            loop {
                let mut data = null_mut();
                let r = slot::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(self.encoder, COMPONENT_QUERY)(self.encoder, &mut data);
                if data.is_null() {
                    if r == AMF_OK || r == AMF_REPEAT || r == AMF_NEED_MORE_INPUT {
                        break;
                    }
                    return Err(fail("QueryOutput", r));
                }
                let mut buffer = null_mut();
                let q = slot::<unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32>(data, QUERY_INTERFACE)(data, &IID_AMF_BUFFER, &mut buffer);
                if q == AMF_OK && !buffer.is_null() {
                    let size = slot::<unsafe extern "system" fn(*mut c_void) -> usize>(buffer, BUFFER_GET_SIZE)(buffer);
                    let at = slot::<unsafe extern "system" fn(*mut c_void) -> *mut c_void>(buffer, BUFFER_GET_NATIVE)(buffer) as *const u8;
                    let bytes = std::slice::from_raw_parts(at, size).to_vec();
                    let mut kind = Variant { ty: 0, value: Value { wide: [0, 0] } };
                    slot::<unsafe extern "system" fn(*mut c_void, *const u16, *mut Variant) -> i32>(buffer, GET_PROPERTY)(buffer, self.out_type_name.as_ptr(), &mut kind);
                    let keyframe = kind.ty == VARIANT_INT64 && kind.value.i == OUTPUT_IDR;
                    self.pending.pop_front();
                    out.push(Encoded { data: bytes, keyframe });
                    release(buffer);
                }
                release(data);
            }
        }
        Ok(out)
    }
}

impl Drop for AmfEncoder {
    fn drop(&mut self) {
        unsafe {
            if !self.encoder.is_null() {
                slot::<unsafe extern "system" fn(*mut c_void) -> i32>(self.encoder, COMPONENT_TERMINATE)(self.encoder);
                release(self.encoder);
            }
            if !self.context.is_null() {
                slot::<unsafe extern "system" fn(*mut c_void) -> i32>(self.context, CONTEXT_TERMINATE)(self.context);
                release(self.context);
            }
        }
    }
}
