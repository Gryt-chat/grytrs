use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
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
    pub concealed: HashMap<u32, f32>,
    pub raw_db: Option<f32>,
    pub gate_level: Option<f32>,
    pub spectrum: Vec<u8>,
    pub device_ms: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Report(Report),
    Started(bool),
    Device { capture: bool, name: String },
    DevicesDone,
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
            Some(("b", v)) => {
                r.buffered = pairs(v);
                // A share's sound waits longer on purpose, which says nothing about the call.
                r.buffered.retain(|id, _| id >> 31 == 0);
            }
            Some(("s", v)) => r.speaking = ids(v),
            Some(("t", v)) => r.rtt = pairs(v),
            Some(("c", v)) => r.concealed = pairs(v),
            Some(("w", v)) => r.raw_db = v.parse().ok(),
            Some(("g", v)) => r.gate_level = v.parse().ok(),
            Some(("d", v)) => r.device_ms = v.split_once(':').and_then(|(mic, out)| Some((mic.parse().ok()?, out.parse().ok()?))),
            Some(("f", v)) => r.spectrum = (0..v.len() / 2).filter_map(|i| u8::from_str_radix(v.get(2 * i..2 * i + 2)?, 16).ok()).collect(),
            _ => {}
        }
    }
    Some(Line::Report(r))
}

pub trait VoiceEngine: Send {
    fn command(&self, line: &str);
}

pub struct Helper {
    child: Option<Child>,
    tx: Sender<String>,
}

impl Helper {
    pub fn spawn(exe: &str, on_line: impl FnMut(Option<&str>) + Send + 'static) -> std::io::Result<Self> {
        Self::launch(Command::new(exe), on_line)
    }

    fn launch(mut cmd: Command, mut on_line: impl FnMut(Option<&str>) + Send + 'static) -> std::io::Result<Self> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take().expect("piped");
        let mut stdin = child.stdin.take().expect("piped");
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                on_line(Some(&line));
            }
            on_line(None);
        });
        let (tx, rx) = channel::<String>();
        thread::spawn(move || {
            for line in rx {
                if writeln!(stdin, "{line}").is_err() || stdin.flush().is_err() {
                    return;
                }
            }
        });
        Ok(Self { child: Some(child), tx })
    }

    pub fn commands(&self) -> Sender<String> {
        self.tx.clone()
    }
}

impl VoiceEngine for Helper {
    fn command(&self, line: &str) {
        let _ = self.tx.send(line.to_string());
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.command("quit");
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
                while std::time::Instant::now() < deadline {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Ok(None) => thread::sleep(std::time::Duration::from_millis(20)),
                        Err(_) => break,
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

#[cfg(feature = "linked-voice")]
pub use gryt_voice_engine::Engine as Linked;

#[cfg(feature = "linked-voice")]
impl VoiceEngine for Linked {
    fn command(&self, line: &str) {
        Linked::command(self, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_voice_child() {
        let Ok(mode) = std::env::var("GRYT_TEST_HELPER_MODE") else { return };
        println!("listening");
        if mode == "hung" {
            thread::sleep(std::time::Duration::from_secs(15));
        } else {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "quit");
            println!("graceful");
        }
    }

    #[test]
    fn dropping_the_helper_returns_before_a_hung_child_and_reaps_it() {
        use std::time::{Duration, Instant};
        for mode in ["normal", "hung"] {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["simulated_voice_child", "--nocapture"]).env("GRYT_TEST_HELPER_MODE", mode);
            let (tx, rx) = channel();
            let helper = Helper::launch(cmd, move |line| {
                if line.is_none() || matches!(line, Some("listening" | "graceful")) {
                    let _ = tx.send(line.map(str::to_owned));
                }
            }).unwrap();
            let next = || rx.recv_timeout(Duration::from_secs(6)).unwrap();
            assert_eq!(next().as_deref(), Some("listening"));
            let start = Instant::now();
            drop(helper);
            assert!(start.elapsed() < Duration::from_secs(1));
            if mode == "normal" {
                assert_eq!(next().as_deref(), Some("graceful"));
            }
            assert_eq!(next(), None);
        }
    }

    #[test]
    fn parses_a_full_report() {
        let Some(Line::Report(r)) =
            parse("r 2 -31.5 1 l=7:-20.0,9:-55.5 b=7:22.0,2164260871:180.0 s=7 t=7:18.5,9:41.0 w=-30.0 g=0.5 c=7:12\n")
        else {
            panic!("not a report");
        };
        assert_eq!(r.buffered, [(7, 22.0)].into());
        assert_eq!(r.route, 2);
        assert_eq!(r.mic_db, -31.5);
        assert!(r.mic_speaking);
        assert_eq!(r.levels[&7], -20.0);
        assert_eq!(r.levels[&9], -55.5);
        assert_eq!(r.speaking, vec![7]);
        assert_eq!(r.rtt[&9], 41.0);
        assert_eq!(r.concealed[&7], 12.0);
        assert_eq!(r.device_ms, None);
        let Some(Line::Report(r)) = parse("r 2 -31.5 1 l= b= s= t= w=-30.0 g=0.5 c= d=10.0:5.3") else {
            panic!("not a report");
        };
        assert_eq!(r.device_ms, Some((10.0, 5.3)));
    }

    #[test]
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
    fn parses_the_spectrum() {
        let Some(Line::Report(r)) = parse("r -1 -40.0 0 l= b= s= t= w=-40.0 g=12.0 c= f=00ff7f0a") else {
            panic!("not a report");
        };
        assert_eq!(r.spectrum, vec![0, 255, 127, 10]);
        let Some(Line::Report(r)) = parse("r -1 -40.0 0 l= b= s= t= w=-40.0 g=12.0 c=") else {
            panic!("not a report");
        };
        assert!(r.spectrum.is_empty());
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
