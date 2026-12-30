#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    use gryt_browser::{Gpu, Opening, control::Control, open};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let page = "data:text/html,<body style='margin:0;background:%23fff'><div id=b style='width:200px;height:200px;background:red'></div><script>let x=0;(function s(){x=(x+7)%900;b.style.transform=`translateX(${x}px)`;requestAnimationFrame(s)})()</script>";
    let quiet = std::env::args().nth(2).is_some();
    let url = if quiet { "about:blank" } else { page };
    let profile = std::env::temp_dir().join(format!("resize-{}", std::process::id()));
    let screen = open(&Opening { exe: std::env::args().nth(1).unwrap(), profile, url: url.into(), size: (1920, 1080), fps: 30, gpu: Gpu::Off, mute: true, extra: vec![], capped: false }).unwrap();
    let last = Arc::new(Mutex::new((Instant::now(), 0u32)));
    let seen = last.clone();
    let share = screen.start(1, 4000, Arc::new(Control::default()), || 0, move |_, _| { let mut l = seen.lock().unwrap(); *l = (Instant::now(), l.1 + 1); });
    std::thread::sleep(Duration::from_secs(2));
    let runs: [(&str, &[(u32, u32)], u64); 4] = [
        ("Sivert's", &[(1184, 486), (2080, 996), (2084, 994)], 350),
        ("slow", &[(1000, 700), (1200, 800), (1400, 900), (1300, 640)], 1500),
        ("quick", &[(900, 600), (910, 610), (920, 620), (930, 630), (940, 640)], 40),
        ("back", &[(1920, 1080)], 500),
    ];
    for (name, sizes, gap) in runs {
        eprintln!("== {name}");
        for s in sizes { eprintln!("ask {s:?}"); screen.resize(*s); std::thread::sleep(Duration::from_millis(gap)); }
        std::thread::sleep(Duration::from_secs(2));
        let l = *last.lock().unwrap();
        eprintln!("== {name}: {} frames so far, the last {} ms ago, stats {:?}", l.1, l.0.elapsed().as_millis(), share.stats());
    }
}
