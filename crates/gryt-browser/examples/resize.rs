#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    use gryt_browser::{Gpu, Opening, control::Control, open};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let page = std::env::temp_dir().join("moving.html");
    std::fs::write(&page, "<!doctype html><body style='margin:0;background:#fff'><div id=b style='width:200px;height:200px;background:red'></div><script>let x=0;(function s(){x=(x+7)%900;b.style.transform='translateX('+x+'px)';requestAnimationFrame(s)})()</script>").unwrap();
    let url = format!("file://{}", page.display());
    let profile = std::env::temp_dir().join(format!("resize-{}", std::process::id()));
    let screen = open(&Opening { exe: std::env::args().nth(1).unwrap(), profile, url, size: (1920, 1080), fps: 30, gpu: Gpu::Off, mute: true, extra: vec![], capped: false }).unwrap();
    let last = Arc::new(Mutex::new((Instant::now(), 0u32)));
    let seen = last.clone();
    let share = screen.start(1, 4000, Arc::new(Control::default()), || 0, move |_, _| { let mut l = seen.lock().unwrap(); *l = (Instant::now(), l.1 + 1); });
    std::thread::sleep(Duration::from_secs(2));
    let moving = || { let a = share.stats().drawn; std::thread::sleep(Duration::from_millis(700)); share.stats().drawn - a };
    eprintln!("== at first {} pictures in 0.7 s", moving());
    let _ = &last;
    let mut stuck = 0;
    for round in 0..130u32 {
        let gap = [20, 45, 90, 180, 350][round as usize % 5];
        let sizes: Vec<(u32, u32)> = (0..3).map(|i| (1000 + (round * 74 + i * 38) % 900 & !1, 600 + (round * 46 + i * 22) % 400 & !1)).collect();
        for s in &sizes { eprintln!("ask {s:?}"); screen.resize(*s); std::thread::sleep(Duration::from_millis(gap)); }
        std::thread::sleep(Duration::from_millis(400));
        let n = moving();
        eprintln!("== round {round} gap {gap}: {n} pictures in 0.7 s{}", if n < 5 { "  STUCK" } else { "" });
        if n < 5 { stuck += 1; if stuck > 2 { break; } }
    }
}
