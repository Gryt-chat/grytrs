use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread;

pub trait VoiceEngine: Send {
    fn command(&self, line: &str);
}

pub struct Helper {
    child: Child,
    tx: Sender<String>,
}

impl Helper {
    pub fn spawn(exe: &str, mut on_line: impl FnMut(Option<&str>) + Send + 'static) -> std::io::Result<Self> {
        let mut child = Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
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
        Ok(Self { child, tx })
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
        let _ = self.child.wait();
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
