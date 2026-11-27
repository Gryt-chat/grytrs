use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub route: i32,
    pub mic_db: f32,
    pub mic_speaking: bool,
    pub levels: HashMap<u32, f32>,
    pub buffered: HashMap<u32, f32>,
    pub speaking: Vec<u32>,
    pub rtt: HashMap<u32, f32>,
    /// `w=`, the mic before the effects and the mute, and `g=`, the gate's 0-100 level.
    pub raw_db: Option<f32>,
    pub gate_level: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Report(Report),
    Started(bool),
    /// `device capture|playback <name>`, one per device, from `devices`.
    Device { capture: bool, name: String },
    /// `devices <count>`, after the last of them.
    DevicesDone,
    /// The helper's output closed: it exited or crashed.
    Exited,
}

fn pairs(section: &str) -> HashMap<u32, f32> {
    section
        .split(',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| {
            let (id, v) = s.split_once(':')?;
            Some((id.parse().ok()?, v.parse().ok()?))
        })
        .collect()
}

fn ids(section: &str) -> Vec<u32> {
    section
        .split(',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

/// Matches `report()` in native/tools/voice_helper.c and voiceHelperLines.ts on the
/// Electron side. A missing section is absent rather than empty, so default and move on.
pub fn parse(line: &str) -> Option<Line> {
    let line = line.trim_end();
    if let Some(rest) = line.strip_prefix("started ") {
        return Some(Line::Started(rest.trim() == "1"));
    }
    if let Some(rest) = line.strip_prefix("device ") {
        let (kind, name) = rest.split_once(' ')?;
        return Some(Line::Device { capture: kind == "capture", name: name.to_string() });
    }
    if line.starts_with("devices ") {
        return Some(Line::DevicesDone);
    }
    let rest = line.strip_prefix("r ")?;
    let mut head = rest.split(' ');
    let route = head.next()?.parse().ok()?;
    let mic_db = head.next()?.parse().ok()?;
    let mic_speaking = head.next()?.trim() == "1";

    let mut r = Report { route, mic_db, mic_speaking, ..Default::default() };
    for tok in head {
        match tok.split_once('=') {
            Some(("l", v)) => r.levels = pairs(v),
            Some(("b", v)) => r.buffered = pairs(v),
            Some(("s", v)) => r.speaking = ids(v),
            Some(("t", v)) => r.rtt = pairs(v),
            Some(("w", v)) => r.raw_db = v.parse().ok(),
            Some(("g", v)) => r.gate_level = v.parse().ok(),
            _ => {}
        }
    }
    Some(Line::Report(r))
}

/// The running helper's command pipe, for the share's sound, which starts and plays outside the UI thread.
static COMMANDS: std::sync::Mutex<Option<std::sync::mpsc::Sender<String>>> = std::sync::Mutex::new(None);

static EXE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAST_START: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAST_SPAWN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The helper path the engine was spawned from, for a restart.
pub fn exe() -> Option<String> {
    EXE.lock().unwrap().clone()
}

/// The call's `start` line while one is up, so a restarted helper can take the call back.
pub fn last_start() -> Option<String> {
    LAST_START.lock().unwrap().clone()
}

/// False when the helper was spawned under two seconds ago, so a crash loop stops.
pub fn restart_allowed() -> bool {
    LAST_SPAWN.lock().unwrap().is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(2))
}

fn note(line: &str) {
    if line.starts_with("start ") {
        *LAST_START.lock().unwrap() = Some(line.to_string());
    } else if line == "stop" {
        *LAST_START.lock().unwrap() = None;
    }
}

/// One line to the helper, if there is one.
pub fn command(line: String) {
    note(&line);
    if let Some(tx) = COMMANDS.lock().unwrap().as_ref() {
        let _ = tx.send(line);
    }
}

/// `sp <seq> <opus>`: a frame of the share's sound, sent straight on rather than through the UI.
fn share_packet(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("sp ") else { return false };
    use base64::Engine as _;
    let mut parts = rest.trim_end().splitn(2, ' ');
    if let (Some(Ok(seq)), Some(Ok(opus))) =
        (parts.next().map(str::parse::<u16>), parts.next().map(|b| base64::engine::general_purpose::STANDARD.decode(b)))
    {
        #[cfg(any(windows, target_os = "macos"))]
        crate::video_send::share_audio(seq, &opus);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (seq, opus);
    }
    true
}

pub struct Engine {
    child: Option<Child>,
    /// Lines to write, so a thread that does not own the engine can still
    /// drive it. The writer thread owns the pipe.
    tx: std::sync::mpsc::Sender<String>,
    pub rx: Receiver<Line>,
}

impl Engine {
    /// Spawns the real `gryt-voice` binary. Build it with
    /// `node native/tools/build-helper.mjs` in packages/voice.
    pub fn spawn(exe: &str) -> std::io::Result<Self> {
        let mut child = Command::new(exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        *EXE.lock().unwrap() = Some(exe.to_string());
        *LAST_SPAWN.lock().unwrap() = Some(std::time::Instant::now());
        let stdout = child.stdout.take().expect("piped");
        let mut stdin = child.stdin.take().expect("piped");
        let (tx, rx) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if share_packet(&line) {
                    continue;
                }
                if let Some(on) = line.strip_prefix("share ") {
                    eprintln!("share    sound {}", if on.trim() == "1" { "on" } else { "off" });
                    continue;
                }
                if let Some(parsed) = parse(&line) {
                    crate::wake();
                    if tx.send(parsed).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(Line::Exited);
            crate::wake();
        });

        let (cmd_tx, cmd_rx) = channel::<String>();
        thread::spawn(move || {
            for line in cmd_rx {
                if writeln!(stdin, "{line}").is_err() || stdin.flush().is_err() {
                    return;
                }
            }
        });
        *COMMANDS.lock().unwrap() = Some(cmd_tx.clone());
        Ok(Self { child: Some(child), tx: cmd_tx, rx })
    }

    /// A handle another thread can write commands through.
    pub fn commands(&self) -> std::sync::mpsc::Sender<String> {
        self.tx.clone()
    }

    /// Emits the helper's own line format at its own 20Hz, so the render path is
    /// measured on real parsing and real state churn without any signalling.
    pub fn synthetic(members: u32) -> Self {
        // A sink, so Engine has one shape whichever half is running. Nothing
        // reads it: the feeder takes no commands.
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
                // Route -1: the feeder has no socket, and claiming route 0
                // would read as audio arriving.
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
        Self { child: None, tx: cmd_tx, rx }
    }

    /// Dropped on the floor for a synthetic engine, which has no pipe.
    pub fn send(&self, cmd: &str) {
        note(cmd);
        let _ = self.tx.send(cmd.to_string());
    }

    pub fn sending(&self, on: bool) {
        self.send(&format!("sending {}", u8::from(on)));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send("quit");
        if let Some(c) = self.child.as_mut() {
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_full_report() {
        let Some(Line::Report(r)) =
            parse("r 2 -31.5 1 l=7:-20.0,9:-55.5 b=7:22.0 s=7 t=7:18.5,9:41.0\n")
        else {
            panic!("not a report");
        };
        assert_eq!(r.route, 2);
        assert_eq!(r.mic_db, -31.5);
        assert!(r.mic_speaking);
        assert_eq!(r.levels[&7], -20.0);
        assert_eq!(r.levels[&9], -55.5);
        assert_eq!(r.speaking, vec![7]);
        assert_eq!(r.rtt[&9], 41.0);
    }

    #[test]
    /// Verbatim from the real `gryt-voice`, built with gcc 12.2 on Debian and
    /// given a start it accepts but no peer to hear:
    ///
    /// ```text
    /// $ printf "start 42 <key> 20 127.0.0.1:5005\nquit\n" | ./gryt-voice
    /// started 1
    /// r -1 -120.0 0 l= b= s= t=
    /// ```
    ///
    /// Route -1 means nothing has answered yet, and -120 is the floor
    /// `finite_db` substitutes for a silent mic. Pinned rather than
    /// paraphrased, because this is the only place the parser meets the real
    /// writer.
    fn parses_what_the_real_binary_emits() {
        assert_eq!(parse("started 1"), Some(Line::Started(true)));

        let Some(Line::Report(r)) = parse("r -1 -120.0 0 l= b= s= t=") else {
            panic!("not a report");
        };
        assert_eq!(r.route, -1);
        assert_eq!(r.mic_db, -120.0);
        assert!(!r.mic_speaking);
        assert!(r.levels.is_empty());
        assert!(r.buffered.is_empty());
        assert!(r.speaking.is_empty());
        assert!(r.rtt.is_empty());
    }

    #[test]
    fn parses_started() {
        assert_eq!(parse("started 1"), Some(Line::Started(true)));
        assert_eq!(parse("started 0"), Some(Line::Started(false)));
        assert_eq!(parse("device capture Mic (USB Audio)"), Some(Line::Device { capture: true, name: "Mic (USB Audio)".into() }));
        assert_eq!(parse("device playback Speakers"), Some(Line::Device { capture: false, name: "Speakers".into() }));
        assert_eq!(parse("devices 2"), Some(Line::DevicesDone));
    }

    #[test]
    fn ignores_anything_else() {
        assert_eq!(parse("hello"), None);
        assert_eq!(parse(""), None);
    }
}
