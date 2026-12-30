use gryt_core::lang::tr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{define_class, msg_send, ClassType};
use objc2_foundation::NSString;

use super::Permission;

pub const AVAILABLE: bool = true;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: &'static AnyObject;
    static AVFileTypeAppleM4A: &'static AnyObject;
}

#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {
    static AVFormatIDKey: &'static AnyObject;
    static AVSampleRateKey: &'static AnyObject;
    static AVNumberOfChannelsKey: &'static AnyObject;
    static AVEncoderBitRateKey: &'static AnyObject;
}

// The one that stopped last, kept while it finishes its file.
thread_local!(static LAST: std::cell::RefCell<Option<Engine>> = const { std::cell::RefCell::new(None) });

static WRITTEN: AtomicBool = AtomicBool::new(true);

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "GrytVoiceNoteDelegate"]
    struct Delegate;

    impl Delegate {
        #[unsafe(method(captureOutput:didFinishRecordingToOutputFileAtURL:fromConnections:error:))]
        fn finished(&self, _output: *mut AnyObject, _url: *mut AnyObject, _from: *mut AnyObject, _error: *mut AnyObject) {
            WRITTEN.store(true, Relaxed);
        }
    }
);

pub struct Engine {
    session: Retained<AnyObject>,
    output: Retained<AnyObject>,
    _delegate: Retained<Delegate>,
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
    AnyClass::get(name).ok_or_else(|| format!("no {}", name.to_string_lossy()))
}

pub fn permission() -> Permission {
    let Ok(device) = class(c"AVCaptureDevice") else { return Permission::Denied };
    // SAFETY: a class method taking the media type constant.
    match unsafe { msg_send![device, authorizationStatusForMediaType: AVMediaTypeAudio] } {
        3isize => Permission::Granted,
        0 => Permission::Waiting,
        _ => Permission::Denied,
    }
}

pub fn ask() {
    if let (Permission::Waiting, Ok(device)) = (permission(), class(c"AVCaptureDevice")) {
        let block = RcBlock::new(|_: Bool| {});
        // SAFETY: AVCaptureDevice's documented access request; the block is copied by the callee.
        let _: () = unsafe { msg_send![device, requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*block] };
    }
}

pub fn written() -> bool {
    WRITTEN.load(Relaxed)
}

// The one picked in Gryt by its name, or the system's.
fn microphone(name: &str) -> Result<Retained<AnyObject>, String> {
    let devices = class(c"AVCaptureDevice")?;
    // SAFETY: AVCaptureDevice's documented class methods, and NSArray and AVCaptureDevice getters.
    unsafe {
        let all: Option<Retained<AnyObject>> = msg_send![devices, devicesWithMediaType: AVMediaTypeAudio];
        if let Some(all) = all {
            let count: usize = msg_send![&*all, count];
            for i in 0..count {
                let d: Retained<AnyObject> = msg_send![&*all, objectAtIndex: i];
                let called: Retained<NSString> = msg_send![&*d, localizedName];
                if called.to_string() == name {
                    return Ok(d);
                }
            }
        }
        let system: Option<Retained<AnyObject>> = msg_send![devices, defaultDeviceWithMediaType: AVMediaTypeAudio];
        system.ok_or_else(|| tr("no microphone").into())
    }
}

impl Engine {
    pub fn start(path: &Path, mic: &str) -> Result<Engine, String> {
        let device = microphone(mic)?;
        // SAFETY: each message goes to the class or object AVFoundation documents it on, with its declared types.
        unsafe {
            let input: Option<Retained<AnyObject>> = msg_send![class(c"AVCaptureDeviceInput")?, deviceInputWithDevice: &*device, error: std::ptr::null_mut::<*mut AnyObject>()];
            let input = input.ok_or(tr("the microphone couldn't be opened"))?;
            let session: Retained<AnyObject> = msg_send![class(c"AVCaptureSession")?, new];
            let output: Retained<AnyObject> = msg_send![class(c"AVCaptureAudioFileOutput")?, new];
            let settings: Retained<AnyObject> = msg_send![class(c"NSMutableDictionary")?, new];
            for (key, value) in [(AVFormatIDKey, u32::from_be_bytes(*b"aac ")), (AVSampleRateKey, 44_100), (AVNumberOfChannelsKey, 1), (AVEncoderBitRateKey, 48_000)] {
                let value: Retained<AnyObject> = msg_send![class(c"NSNumber")?, numberWithUnsignedInt: value];
                let _: () = msg_send![&*settings, setObject: &*value, forKey: key];
            }
            for (may, add) in [(msg_send![&*session, canAddInput: &*input], true), (msg_send![&*session, canAddOutput: &*output], false)] {
                let may: bool = may;
                if !may {
                    return Err(tr("the microphone couldn't be used").into());
                }
                let _: () = if add { msg_send![&*session, addInput: &*input] } else { msg_send![&*session, addOutput: &*output] };
            }
            // Joining the session sets the microphone's own format, so ours goes on after.
            let _: () = msg_send![&*output, setAudioSettings: &*settings];
            let _: () = msg_send![&*session, startRunning];
            let running: bool = msg_send![&*session, isRunning];
            if !running {
                return Err(tr("the microphone didn't start").into());
            }
            let url: Retained<AnyObject> = msg_send![class(c"NSURL")?, fileURLWithPath: &*NSString::from_str(&path.to_string_lossy())];
            let delegate: Retained<Delegate> = msg_send![Delegate::class(), new];
            WRITTEN.store(false, Relaxed);
            let _: () = msg_send![&*output, startRecordingToOutputFileURL: &*url, outputFileType: AVFileTypeAppleM4A, recordingDelegate: &*delegate];
            Ok(Engine { session, output, _delegate: delegate })
        }
    }

    pub fn db(&self) -> f64 {
        // SAFETY: AVCaptureOutput and AVCaptureConnection getters; the arrays are counted before they're read.
        unsafe {
            let connections: Retained<AnyObject> = msg_send![&*self.output, connections];
            let some: usize = msg_send![&*connections, count];
            if some == 0 {
                return f64::NEG_INFINITY;
            }
            let connection: Retained<AnyObject> = msg_send![&*connections, objectAtIndex: 0usize];
            let channels: Retained<AnyObject> = msg_send![&*connection, audioChannels];
            let some: usize = msg_send![&*channels, count];
            if some == 0 {
                return f64::NEG_INFINITY;
            }
            let channel: Retained<AnyObject> = msg_send![&*channels, objectAtIndex: 0usize];
            let power: f32 = msg_send![&*channel, averagePowerLevel];
            f64::from(power)
        }
    }

    // It stops by itself when the microphone goes away.
    pub fn recording(&self) -> bool {
        !written()
    }

    pub fn stop(self) {
        // SAFETY: AVCaptureFileOutput's and AVCaptureSession's documented stops.
        unsafe {
            let _: () = msg_send![&*self.output, stopRecording];
            let _: () = msg_send![&*self.session, stopRunning];
        }
        LAST.set(Some(self));
    }
}
