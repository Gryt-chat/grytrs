use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::face_framing as ff;
use gryt_core::session::Command;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_core_video::CVPixelBuffer;
use tokio::sync::mpsc::UnboundedSender;

use crate::video_presenter::CGRect;

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

static LOCAL: Mutex<(f64, f64)> = Mutex::new(ff::CENTRED);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static DETECTING: AtomicBool = AtomicBool::new(false);

pub fn local() -> (f64, f64) {
    *LOCAL.lock().unwrap()
}

pub fn detecting() -> bool {
    DETECTING.load(Ordering::Relaxed)
}

pub fn enabled() -> bool {
    crate::user_store_file::read().get("faceFramingEnabled", serde_json::json!(true)).as_bool().unwrap_or(true)
}

fn sample(frame: &CVPixelBuffer) -> Option<ff::Sample> {
    // SAFETY: Vision's documented request and handler on a live pixel buffer, results read as VNFaceObservation properties.
    unsafe {
        let request: Retained<AnyObject> = msg_send![AnyClass::get(c"VNDetectFaceRectanglesRequest")?, new];
        let options: Retained<AnyObject> = msg_send![AnyClass::get(c"NSDictionary")?, dictionary];
        let alloc: Allocated<AnyObject> = msg_send![AnyClass::get(c"VNImageRequestHandler")?, alloc];
        let handler: Retained<AnyObject> = msg_send![alloc, initWithCVPixelBuffer: frame, options: &*options];
        let requests: Retained<AnyObject> = msg_send![AnyClass::get(c"NSArray")?, arrayWithObject: &*request];
        let done: Bool = msg_send![&*handler, performRequests: &*requests, error: std::ptr::null_mut::<*mut AnyObject>()];
        if !done.as_bool() {
            return None;
        }
        let results: Option<Retained<AnyObject>> = msg_send![&*request, results];
        let results = results?;
        let count: usize = msg_send![&*results, count];
        let mut best: Option<(f64, ff::Sample)> = None;
        for i in 0..count {
            let face: Retained<AnyObject> = msg_send![&*results, objectAtIndex: i];
            let box_: CGRect = msg_send![&*face, boundingBox];
            let score: f32 = msg_send![&*face, confidence];
            let area = box_.size.width * box_.size.height;
            if best.is_none_or(|(a, _)| area > a) {
                let x = box_.origin.x + box_.size.width / 2.0;
                let y = 1.0 - (box_.origin.y + box_.size.height / 2.0);
                best = Some((area, ff::Sample { x, y, score: f64::from(score) }));
            }
        }
        best.map(|(_, s)| s)
    }
}

fn look() -> Option<(f64, f64)> {
    std::thread::sleep(Duration::from_millis(ff::WARMUP_MS));
    let mut samples = Vec::new();
    for i in 0..ff::SAMPLE_COUNT {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(ff::SAMPLE_INTERVAL_MS));
        }
        let Some(frame) = crate::camera::latest() else { break };
        // SAFETY: a CVImageBuffer from AVCaptureVideoDataOutput is a CVPixelBuffer.
        let picture = unsafe { &*objc2_core_foundation::CFRetained::as_ptr(&frame).as_ptr().cast::<CVPixelBuffer>() };
        samples.extend(sample(picture));
    }
    ff::combine(&samples)
}

fn publish(commands: &UnboundedSender<Command>, framing: (f64, f64)) {
    *LOCAL.lock().unwrap() = framing;
    let _ = commands.send(Command::Framing { x: framing.0, y: framing.1 });
}

fn recentre(commands: &UnboundedSender<Command>) {
    DETECTING.store(true, Ordering::Relaxed);
    if let Some(found) = look() {
        publish(commands, found);
    }
    DETECTING.store(false, Ordering::Relaxed);
}

pub fn recentre_once(commands: UnboundedSender<Command>) {
    if !detecting() {
        std::thread::spawn(move || recentre(&commands));
    }
}

pub fn follow(commands: UnboundedSender<Command>) {
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let current = move || GENERATION.load(Ordering::Relaxed) == generation && crate::camera::running();
    std::thread::spawn(move || {
        let mut was_on = false;
        let (mut looked, mut sent) = (Instant::now(), Instant::now());
        while current() {
            let on = enabled();
            if on && !was_on {
                recentre(&commands);
                (looked, sent) = (Instant::now(), Instant::now());
            }
            was_on = on;
            std::thread::sleep(Duration::from_millis(250));
            if on && looked.elapsed() >= Duration::from_millis(ff::FOLLOW_MS) {
                looked = Instant::now();
                if let Some(found) = look().filter(|f| ff::moved(*f, local())) {
                    publish(&commands, found);
                    sent = Instant::now();
                }
            }
            if sent.elapsed() >= Duration::from_millis(ff::REPUBLISH_MS) {
                sent = Instant::now();
                publish(&commands, local());
            }
        }
    });
}

pub fn stop(commands: &UnboundedSender<Command>) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    publish(commands, ff::CENTRED);
}
