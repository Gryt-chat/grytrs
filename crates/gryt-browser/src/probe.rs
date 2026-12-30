use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use gryt_browser::control::Control;
use gryt_browser::{Gpu, Opening, Stats, open};
use serde_json::json;
use tokio_tungstenite::tungstenite::Message;

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Probe</title><style>body{margin:0;overflow:hidden;background:#101018;color:#fff;font:600 28px sans-serif}
#t{columns:4;padding:20px;height:100vh}</style><div id=t></div><script>
let on=true,lit=false,n=0;t.textContent=Array.from({length:900},(_,i)=>'word'+i).join(' ');
function step(){if(!on)return;n+=8;t.style.transform=`translateY(${-(n%400)}px)`;requestAnimationFrame(step)}step();
onmousedown=()=>{lit=!lit;document.body.style.background=lit?'#c04020':'#101018'}</script>"#;

const USAGE: &str = "gryt-browser-probe [--exe chromium] [--size 2560x1440] [--fps 120] [--kbps 40000] [--gpu auto|off|/dev/dri/renderD128] [--uncapped yes] [--seconds 10] [--out picture.h264]";

struct Asked {
    o: Opening,
    kbps: u32,
    seconds: u64,
    file: Option<PathBuf>,
}

fn asked(args: Vec<String>) -> Result<Asked, String> {
    let profile = std::env::temp_dir().join(format!("gryt-probe-{}", std::process::id()));
    let o = Opening { exe: "chromium".into(), url: format!("data:text/html;base64,{}", base64::engine::general_purpose::STANDARD.encode(PAGE)), profile, size: (2560, 1440), fps: 120, gpu: Gpu::Auto, mute: true, extra: vec![], capped: true };
    let mut a = Asked { o, kbps: 40_000, seconds: 10, file: None };
    let mut args = args.into_iter();
    while let Some(k) = args.next() {
        let v = args.next().ok_or(USAGE)?;
        let n = || v.parse::<u32>().map_err(|_| USAGE.to_string());
        match k.as_str() {
            "--exe" => a.o.exe = v,
            "--size" => a.o.size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or(USAGE)?,
            "--fps" => a.o.fps = n()?,
            "--kbps" => a.kbps = n()?,
            "--seconds" => a.seconds = u64::from(n()?),
            "--gpu" => a.o.gpu = match v.as_str() {
                "auto" => Gpu::Auto,
                "off" => Gpu::Off,
                _ => Gpu::Node(v.into()),
            },
            "--uncapped" => a.o.capped = v != "yes",
            "--out" => a.file = Some(v.into()),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(a)
}

async fn clicks(page: &str, sent: Receiver<Instant>) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let (mut ws, _) = tokio_tungstenite::connect_async(page).await?;
    let mut id = 0;
    let mut say = |method: &str, params: serde_json::Value| {
        id += 1;
        Message::text(json!({ "id": id, "method": method, "params": params }).to_string())
    };
    ws.send(say("Runtime.evaluate", json!({ "expression": "on=false" }))).await?;
    let mut took = vec![];
    for i in 0..40 {
        let quiet = tokio::time::sleep(Duration::from_millis(250 + i * 7 % 40));
        tokio::pin!(quiet);
        loop {
            tokio::select! {
                _ = &mut quiet => break,
                got = ws.next() => if got.is_none() { return Err("the page went away".into()) },
            }
        }
        while sent.try_recv().is_ok() {}
        let at = Instant::now();
        ws.send(say("Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": 300, "y": 300, "button": "left", "clickCount": 1 }))).await?;
        if let Ok(t) = sent.recv_timeout(Duration::from_millis(500)) {
            took.push(t.duration_since(at).as_secs_f64() * 1000.0);
        }
        ws.send(say("Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": 300, "y": 300, "button": "left", "clickCount": 1 }))).await?;
    }
    took.sort_by(f64::total_cmp);
    Ok(took)
}

fn cgroup(file: &str) -> Option<String> {
    std::fs::read_to_string(format!("/sys/fs/cgroup/{file}")).ok()
}

// Everything in this container, so Chromium's processes are counted too.
fn cpu_seconds() -> Option<f64> {
    cgroup("cpu.stat")?.lines().find_map(|l| l.strip_prefix("usage_usec "))?.parse::<f64>().ok().map(|us| us / 1e6)
}

fn line(a: Stats, b: Stats, secs: f64) -> String {
    let (sent, each) = (b.sent - a.sent, |x: u64| x as f64 / (b.sent - a.sent).max(1) as f64 / 1000.0);
    format!("drawn {:.1} fps, sent {:.1} fps, skipped {}, {:.0} kbps, encode {:.2} ms, drawn to encoded {:.2} ms", (b.drawn - a.drawn) as f64 / secs, sent as f64 / secs, b.skipped - a.skipped, (b.bytes - a.bytes) as f64 * 8.0 / 1000.0 / secs, each(b.encode_us - a.encode_us), each(b.drawn_to_sent_us - a.drawn_to_sent_us))
}

pub fn run(args: Vec<String>) -> Result<(), String> {
    let a = asked(args)?;
    std::fs::create_dir_all(&a.o.profile).map_err(|e| e.to_string())?;
    let screen = open(&a.o)?;
    println!("asked for {}x{} at {}, got {}x{} at {}, GPU {}", a.o.size.0, a.o.size.1, a.o.fps, screen.size().0, screen.size().1, screen.fps(), screen.gpu().map_or("none".into(), |g| g.display().to_string()));
    let mut file = a.file.as_ref().map(std::fs::File::create).transpose().map_err(|e| e.to_string())?;
    let (tell, sent) = channel();
    let tell = Mutex::new(tell);
    let share = screen.start(1, a.kbps, Arc::new(Control::default()), || 0, move |_, data| {
        let _ = tell.lock().unwrap().send(Instant::now());
        if let Some(f) = &mut file {
            let _ = f.write_all(&data);
        }
    });
    std::thread::sleep(Duration::from_secs(3));
    let (before, at, cpu) = (share.stats(), Instant::now(), cpu_seconds());
    std::thread::sleep(Duration::from_secs(a.seconds));
    let secs = at.elapsed().as_secs_f64();
    println!("moving   {}", line(before, share.stats(), secs));
    if let (Some(a), Some(b)) = (cpu, cpu_seconds()) {
        println!("cost     {:.1} of {} cores, {:.0} MB at most", (b - a) / secs, std::thread::available_parallelism().map_or(0, usize::from), cgroup("memory.peak").and_then(|m| m.trim().parse::<f64>().ok()).unwrap_or_default() / 1048576.0);
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let took = runtime.block_on(clicks(screen.page_socket(), sent)).map_err(|e| e.to_string())?;
    match took.len() {
        0 => println!("clicks   none of 40 changed the picture"),
        n => println!("clicks   {n} of 40, click to encoded picture: median {:.1} ms, 95th {:.1} ms, worst {:.1} ms", took[n / 2], took[n * 95 / 100], took[n - 1]),
    }
    let (before, at) = (share.stats(), Instant::now());
    std::thread::sleep(Duration::from_secs(3));
    println!("still    {}", line(before, share.stats(), at.elapsed().as_secs_f64()));
    let alive = share.running() && !screen.ended();
    drop(share);
    drop(screen);
    let _ = std::fs::remove_dir_all(&a.o.profile);
    if alive { Ok(()) } else { Err("the browser or the share stopped on the way".into()) }
}
