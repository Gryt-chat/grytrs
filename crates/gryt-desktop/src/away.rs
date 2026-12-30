use std::sync::Mutex;

use gryt_core::desktop_away::AwayWatch;

static WATCH: Mutex<Option<AwayWatch>> = Mutex::new(None);
static FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn focused() -> bool {
    FOCUSED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn start(focused: bool) -> bool {
    FOCUSED.store(focused, std::sync::atomic::Ordering::Relaxed);
    let watch = match idle_ms() {
        Some(_) => AwayWatch::with_system_idle(crate::now_ms(), focused),
        None => AwayWatch::new(crate::now_ms(), focused),
    };
    let away = watch.away();
    *WATCH.lock().expect("away") = Some(watch);
    away
}

pub fn current() -> bool {
    WATCH.lock().expect("away").as_ref().is_some_and(AwayWatch::away)
}

fn with(f: impl FnOnce(&mut AwayWatch, i64) -> Option<bool>) -> Option<bool> {
    let idle = idle_ms();
    WATCH.lock().expect("away").as_mut().and_then(|w| {
        if let Some(ms) = idle {
            w.system_idle(ms);
        } else {
            w.idle_unavailable();
        }
        f(w, crate::now_ms())
    })
}

#[cfg(target_os = "macos")]
pub fn idle_ms() -> Option<i64> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    // SAFETY: a plain query; 0 is the combined session state and !0 any input event.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(0, !0) };
    seconds.is_finite().then(|| (seconds * 1000.0) as i64)
}

#[cfg(windows)]
pub fn idle_ms() -> Option<i64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: GetLastInputInfo writes only into the LASTINPUTINFO we sized; GetTickCount takes nothing.
    let read = unsafe { GetLastInputInfo(&mut info) }.as_bool();
    // SAFETY: as above.
    read.then(|| ticks_since(unsafe { GetTickCount() }, info.dwTime).min(pad_idle_ms()))
}

// GetLastInputInfo never sees a controller, so XInput pads are read once a second for a new packet number.
#[cfg(windows)]
fn pad_idle_ms() -> i64 {
    use std::time::{Duration, Instant};
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    static PADS: Mutex<(Option<Instant>, [u32; 4], Option<Instant>)> = Mutex::new((None, [0; 4], None));
    let now = Instant::now();
    let Ok(mut pads) = PADS.lock() else { return i64::MAX };
    if pads.0.is_none_or(|t| now - t >= Duration::from_secs(1)) {
        pads.0 = Some(now);
        for i in 0..4 {
            let mut state = XINPUT_STATE::default();
            // SAFETY: XInputGetState writes only into the XINPUT_STATE we pass; 0 means a pad is there.
            if unsafe { XInputGetState(i as u32, &mut state) } == 0 && state.dwPacketNumber != pads.1[i] {
                pads.1[i] = state.dwPacketNumber;
                pads.2 = Some(now);
            }
        }
    }
    pads.2.map_or(i64::MAX, |t| now.duration_since(t).as_millis() as i64)
}

// Both are 32-bit tick counts that wrap after 49.7 days, so the difference has to wrap too.
#[cfg(any(windows, test))]
fn ticks_since(now: u32, then: u32) -> i64 {
    i64::from(now.wrapping_sub(then))
}

#[cfg(target_os = "linux")]
fn query_idle() -> Option<i64> {
    futures_lite::future::block_on(async {
        let bus = zbus::connection::Builder::session().ok()?.method_timeout(std::time::Duration::from_secs(2)).build().await.ok()?;
        let result = bus.call_method(Some("org.gnome.Mutter.IdleMonitor"), "/org/gnome/Mutter/IdleMonitor/Core",
            Some("org.gnome.Mutter.IdleMonitor"), "GetIdletime", &()).await;
        if let Ok(reply) = result {
            if let Ok(ms) = reply.body().deserialize::<u64>() {
                return i64::try_from(ms).ok();
            }
        }
        let reply = bus.call_method(Some("org.freedesktop.ScreenSaver"), "/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"), "GetSessionIdleTime", &()).await.ok()?;
        reply.body().deserialize::<u32>().ok().map(|seconds| i64::from(seconds) * 1000)
    })
}

#[cfg(target_os = "linux")]
pub fn idle_ms() -> Option<i64> {
    use std::time::{Duration, Instant};
    static SAMPLE: Mutex<Option<(Instant, i64)>> = Mutex::new(None);
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(|| loop {
            let sample = query_idle();
            *SAMPLE.lock().expect("idle sample") = sample.map(|ms| (Instant::now(), ms));
            std::thread::sleep(Duration::from_secs(5));
        });
    });
    SAMPLE.lock().expect("idle sample").filter(|(at, _)| at.elapsed() < Duration::from_secs(10)).map(|(_, ms)| ms)
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn idle_ms() -> Option<i64> {
    None
}

pub fn focus(focused: bool) -> Option<bool> {
    FOCUSED.store(focused, std::sync::atomic::Ordering::Relaxed);
    with(|w, now| w.focus_changed(focused, now))
}

pub fn input() -> Option<bool> {
    with(|w, now| {
        w.system_idle(0);
        w.input(now)
    })
}

pub fn tick() -> Option<bool> {
    with(|w, now| w.tick(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_time_survives_the_tick_count_wrapping() {
        assert_eq!(ticks_since(5_000, 2_000), 3_000);
        assert_eq!(ticks_since(5, u32::MAX - 10), 16);
        assert_eq!(ticks_since(7, 7), 0);
    }
}
