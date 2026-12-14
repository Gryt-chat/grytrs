use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use gryt_core::{face_framing as ff, session::Command};
use tokio::sync::mpsc::UnboundedSender;

use crate::h264::Nv12;

static ACTIVE: AtomicU64 = AtomicU64::new(0);
static REQUEST: AtomicBool = AtomicBool::new(false);
static ONCE: AtomicBool = AtomicBool::new(false);
static FRAME: Mutex<Option<Nv12>> = Mutex::new(None);
static LOCAL: Mutex<(f64, f64)> = Mutex::new(ff::CENTRED);

pub fn enabled() -> bool {
    crate::user_store_file::read()
        .get("faceFramingEnabled", serde_json::json!(false))
        .as_bool()
        .unwrap_or(false)
}

pub fn local() -> (f64, f64) {
    *LOCAL.lock().unwrap()
}

pub fn detecting() -> bool {
    ONCE.load(Ordering::Acquire)
}

pub fn offer(frame: &Nv12) {
    if !REQUEST.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut held) = FRAME.try_lock() {
        if REQUEST.swap(false, Ordering::AcqRel) {
            *held = Some(frame.clone());
        }
    }
}

fn publish(id: u64, commands: &UnboundedSender<Command>, point: (f64, f64)) {
    let mut local = LOCAL.lock().unwrap();
    if ACTIVE.load(Ordering::Acquire) != id {
        return;
    }
    *local = point;
    let _ = commands.send(Command::Framing {
        x: point.0,
        y: point.1,
    });
}

pub fn cancel() {
    reset(None);
}

fn reset(expected: Option<u64>) {
    let mut local = LOCAL.lock().unwrap();
    if expected.is_some_and(|id| ACTIVE.load(Ordering::Acquire) != id) {
        return;
    }
    ACTIVE.fetch_add(1, Ordering::AcqRel);
    *local = ff::CENTRED;
    ONCE.store(false, Ordering::Release);
    REQUEST.store(false, Ordering::Release);
    *FRAME.lock().unwrap() = None;
}

pub fn stop(commands: &UnboundedSender<Command>) {
    cancel();
    let _ = commands.send(Command::Framing { x: 0.5, y: 0.5 });
}

pub fn recentre_once(_: UnboundedSender<Command>) {
    if crate::camera::running() {
        ONCE.store(true, Ordering::Release);
    }
}

pub fn follow(commands: UnboundedSender<Command>) {
    cancel();
    let id = ACTIVE.load(Ordering::Acquire);
    let current = move || ACTIVE.load(Ordering::Acquire) == id && crate::camera::running();
    std::thread::spawn(move || {
        let mut detector = None;
        let mut tracker = ff::Follow::default();
        let mut last_seen = Instant::now();
        let mut sent = Instant::now();
        let mut was_on = false;
        let mut single = None;
        while current() && !commands.is_closed() {
            std::thread::sleep(Duration::from_millis(ff::LIVE_EVERY_MS));
            if !current() {
                break;
            }
            let on = enabled();
            if !on && was_on {
                detector = None;
                tracker = ff::Follow::default();
                publish(id, &commands, ff::CENTRED);
            }
            was_on = on;
            if !on && !detecting() {
                continue;
            }
            if detecting() && single.is_none() {
                single = Some(Instant::now());
                tracker = ff::Follow::default();
            }
            if detector.is_none() {
                let Ok(cpu) = crate::face_gpu::cpu() else {
                    break;
                };
                detector = Some(cpu);
            }
            {
                let mut held = FRAME.lock().unwrap();
                if !current() {
                    break;
                }
                *held = None;
                REQUEST.store(true, Ordering::Release);
            }
            let mut picture = None;
            for _ in 0..12 {
                if !current() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
                let mut slot = FRAME.lock().unwrap();
                if !current() {
                    return;
                }
                picture = slot.take();
                if picture.is_some() {
                    break;
                }
            }
            {
                let mut slot = FRAME.lock().unwrap();
                if !current() {
                    return;
                }
                REQUEST.store(false, Ordering::Release);
                *slot = None;
            }
            let found = picture.as_ref().and_then(detector.as_ref().unwrap());
            if !current() {
                break;
            }
            if !enabled() && !detecting() {
                continue;
            }
            if found.is_some() {
                last_seen = Instant::now();
            }
            let sample = found.map(|(x, y)| ff::Sample { x, y, score: 1.0 });
            let aim = tracker.seen(sample, ff::FOLLOW_DEADZONE);
            if let Some(point) = aim {
                publish(id, &commands, point);
                sent = Instant::now();
            } else if on && last_seen.elapsed() >= Duration::from_millis(ff::FOLLOW_MS) {
                tracker = ff::Follow::default();
                if local() != ff::CENTRED {
                    publish(id, &commands, ff::CENTRED);
                }
                last_seen = Instant::now();
            } else if on && sent.elapsed() >= Duration::from_millis(ff::REPUBLISH_MS) {
                publish(id, &commands, local());
                sent = Instant::now();
            }
            if single.is_some_and(|start| aim.is_some() || start.elapsed() > Duration::from_secs(3))
            {
                single = None;
                let _guard = LOCAL.lock().unwrap();
                if !current() {
                    return;
                }
                ONCE.store(false, Ordering::Release);
                if !on {
                    detector = None;
                }
            }
        }
        reset(Some(id));
    });
}

#[test]
fn cancellation_clears_samples_and_stale_workers_cannot_stop_the_next_call() {
    let id = ACTIVE.load(Ordering::Acquire);
    REQUEST.store(true, Ordering::Release);
    offer(&Nv12 {
        width: 2,
        height: 2,
        data: vec![128; 6],
    });
    assert!(FRAME.lock().unwrap().is_some());
    cancel();
    assert!(FRAME.lock().unwrap().is_none());
    let next = ACTIVE.load(Ordering::Acquire);
    reset(Some(id));
    assert_eq!(ACTIVE.load(Ordering::Acquire), next);
    assert_eq!(local(), ff::CENTRED);
}
