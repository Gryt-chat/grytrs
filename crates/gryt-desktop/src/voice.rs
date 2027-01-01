use gryt_core::lang::tr;
use std::sync::mpsc::{channel, Receiver};
use std::thread;

pub use gryt_session::voice::{parse, Line};

static COMMANDS: std::sync::Mutex<Option<std::sync::mpsc::Sender<String>>> = std::sync::Mutex::new(None);

static EXE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAST_START: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAST_GAINS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static LAST_SPAWN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static WANTED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
pub static DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn down() -> bool {
    DOWN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn bundled() -> Option<String> {
    std::env::current_exe().ok().map(|e| e.with_file_name(format!("gryt-voice{}", std::env::consts::EXE_SUFFIX))).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

pub fn want(exe: Option<String>) {
    *WANTED.lock().unwrap() = exe;
}

pub fn wanted() -> Option<String> {
    WANTED.lock().unwrap().clone().or_else(bundled)
}

pub fn exe() -> Option<String> {
    EXE.lock().unwrap().clone()
}

pub fn started_at() -> Option<std::time::Instant> {
    *LAST_SPAWN.lock().unwrap()
}

pub fn last_start() -> Option<String> {
    LAST_START.lock().unwrap().clone()
}

pub fn last_gains() -> String {
    LAST_GAINS.lock().unwrap().clone()
}

pub fn restart_allowed() -> bool {
    LAST_SPAWN.lock().unwrap().is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(2))
}

fn note(line: &str) {
    if line.starts_with("start ") {
        *LAST_START.lock().unwrap() = Some(line.to_string());
    } else if line == "stop" {
        *LAST_START.lock().unwrap() = None;
    } else if let Some(gains) = line.strip_prefix("gains ") {
        *LAST_GAINS.lock().unwrap() = gains.to_string();
    }
}

pub fn command(line: String) {
    note(&line);
    if let Some(tx) = COMMANDS.lock().unwrap().as_ref() {
        let _ = tx.send(line);
    }
}

pub static SHARE_ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn share_packet(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("sp ") else { return false };
    use base64::Engine as _;
    let mut parts = rest.trim_end().split(' ');
    if let (Some(Ok(seq)), Some(Ok(opus)), Ok(pid)) = (
        parts.next().map(str::parse::<u16>),
        parts.next().map(|b| base64::engine::general_purpose::STANDARD.decode(b)),
        parts.next().map(str::parse::<u32>).transpose(),
    ) {
        #[cfg(any(windows, target_os = "macos"))]
        crate::video_send::share_audio(seq, &opus, pid);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (seq, opus, pid);
    }
    true
}

pub struct Engine {
    _helper: Option<gryt_session::voice::Helper>,
    tx: std::sync::mpsc::Sender<String>,
    pub rx: Receiver<Line>,
}

impl Engine {
    pub fn spawn(exe: &str) -> std::io::Result<Self> {
        let (tx, rx) = channel();
        let helper = gryt_session::voice::Helper::spawn(exe, move |line| {
            let Some(line) = line else {
                let _ = tx.send(Line::Exited);
                crate::wake();
                return;
            };
            if share_packet(line) {
                return;
            }
            if let Some(got) = line.strip_prefix("exclusive ") {
                eprintln!("voice    exclusive mode {}", if got.trim() == "1" { "in use" } else { "not in use" });
                return;
            }
            if let Some(loaded) = line.strip_prefix("denoiser ") {
                if loaded.trim() != "1" {
                    crate::noise_model::broken(tr("the voice helper couldn't load it"));
                }
                return;
            }
            if let Some(on) = line.strip_prefix("share ") {
                let asked = SHARE_ASKED.load(std::sync::atomic::Ordering::Relaxed);
                match on.trim().parse::<usize>() {
                    Ok(got) if got < asked => eprintln!("share    sound from only {got} of {asked} captures"),
                    _ => eprintln!("share    sound from {} captures", on.trim()),
                }
                return;
            }
            if let Some(parsed) = parse(line) {
                crate::wake();
                let _ = tx.send(parsed);
            }
        })?;
        *EXE.lock().unwrap() = Some(exe.to_string());
        *LAST_SPAWN.lock().unwrap() = Some(std::time::Instant::now());
        let cmd_tx = helper.commands();
        *COMMANDS.lock().unwrap() = Some(cmd_tx.clone());
        Ok(Self { _helper: Some(helper), tx: cmd_tx, rx })
    }

    pub fn synthetic(members: u32) -> Self {
        let (cmd_tx, _cmd_rx) = channel::<String>();
        let (tx, rx) = channel();
        thread::spawn(move || {
            let mut t = 0f32;
            loop {
                t += 0.05;
                let levels: Vec<String> = (1..=members)
                    .map(|i| {
                        let phase = t + i as f32 * 0.7;
                        let db = -60.0 + 55.0 * (phase.sin() * 0.5 + 0.5);
                        format!("{i}:{db:.1}")
                    })
                    .collect();
                let talking: Vec<String> = (1..=members)
                    .filter(|i| ((t + *i as f32 * 0.7).sin() * 0.5 + 0.5) > 0.55)
                    .map(|i| i.to_string())
                    .collect();
                let buffered: Vec<String> =
                    (1..=members).map(|i| format!("{i}:{:.1}", 20.0 + (i % 5) as f32 * 3.0)).collect();
                let rtt: Vec<String> =
                    (1..=members).map(|i| format!("{i}:{:.1}", 18.0 + (i % 7) as f32 * 4.0)).collect();
                let line = format!(
                    "r -1 {:.1} {} l={} b={} s={} t={}",
                    -45.0 + 30.0 * (t.sin() * 0.5 + 0.5),
                    u8::from(t.sin() > 0.2),
                    levels.join(","),
                    buffered.join(","),
                    talking.join(","),
                    rtt.join(",")
                );
                let Some(p) = parse(&line) else { return };
                crate::wake();
                if tx.send(p).is_err() {
                    return;
                }
                thread::sleep(std::time::Duration::from_millis(50));
            }
        });
        Self { _helper: None, tx: cmd_tx, rx }
    }

    pub fn send(&self, cmd: &str) {
        note(cmd);
        let _ = self.tx.send(cmd.to_string());
    }

    pub fn sending(&self, on: bool) {
        self.send(&format!("sending {}", u8::from(on)));
    }
}
