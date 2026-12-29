use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const FLAG: &str = "--decode-picture";
pub const MAX_INPUT: usize = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 1 << 26;
// Drawn larger than this, a photo only costs memory: four bytes a pixel, kept twice.
const SHOWN_PIXELS: f64 = (1 << 24) as f64;
const TIMEOUT: Duration = Duration::from_secs(10);
// A child idle this long exits; the app stops reusing one well before, so none is sent work as it goes.
const CHILD_IDLE: Duration = Duration::from_secs(60);
const REUSE_IDLE: Duration = Duration::from_secs(45);

pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

// The child: length-prefixed files in on stdin, one answer each on stdout, until stdin closes.
pub fn serve() -> ! {
    static WAITING: Mutex<Option<Instant>> = Mutex::new(None);
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        if WAITING.lock().expect("idle").is_some_and(|at| at.elapsed() > CHILD_IDLE) {
            std::process::exit(0);
        }
    });
    let (mut input, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
    loop {
        let mut len = [0u8; 4];
        *WAITING.lock().expect("idle") = Some(Instant::now());
        if input.read_exact(&mut len).is_err() {
            std::process::exit(0);
        }
        *WAITING.lock().expect("idle") = None;
        let len = u32::from_le_bytes(len) as usize;
        let mut bytes = vec![0; len.min(MAX_INPUT)];
        if len > MAX_INPUT || input.read_exact(&mut bytes).is_err() || answer(&mut out, decode_here(&bytes).as_ref()).is_err() {
            std::process::exit(1);
        }
    }
}

fn decode_here(bytes: &[u8]) -> Option<Rgba> {
    if crate::images::too_big("", bytes) {
        return None;
    }
    let mut p = crate::images::upright(bytes)?;
    let k = (SHOWN_PIXELS / (f64::from(p.width()) * f64::from(p.height()))).sqrt();
    if k < 1.0 {
        p = p.thumbnail((f64::from(p.width()) * k) as u32, (f64::from(p.height()) * k) as u32);
    }
    let p = p.into_rgba8();
    Some(Rgba { width: p.width(), height: p.height(), pixels: p.into_raw() })
}

fn answer(out: &mut impl Write, r: Option<&Rgba>) -> std::io::Result<()> {
    match r {
        None => out.write_all(&[0])?,
        Some(r) => {
            out.write_all(&[1])?;
            out.write_all(&r.width.to_le_bytes())?;
            out.write_all(&r.height.to_le_bytes())?;
            out.write_all(&r.pixels)?;
        }
    }
    out.flush()
}

fn read_answer(input: &mut impl Read) -> std::io::Result<Option<Rgba>> {
    let mut head = [0u8; 9];
    input.read_exact(&mut head[..1])?;
    if head[0] == 0 {
        return Ok(None);
    }
    input.read_exact(&mut head[1..])?;
    let (width, height) = (u32::from_le_bytes(head[1..5].try_into().unwrap()), u32::from_le_bytes(head[5..9].try_into().unwrap()));
    if width as u64 * height as u64 > MAX_PIXELS {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut pixels = vec![0; width as usize * height as usize * 4];
    input.read_exact(&mut pixels)?;
    Ok(Some(Rgba { width, height, pixels }))
}

pub(crate) struct Worker<T> {
    pub(crate) child: Child,
    pub(crate) stdin: ChildStdin,
    pub(crate) answers: Receiver<std::io::Result<T>>,
}

impl<T: Send + 'static> Worker<T> {
    // A full channel stops the reader thread, so an unread child blocks on its own stdout.
    pub(crate) fn spawn(mut cmd: Command, read: fn(&mut ChildStdout) -> std::io::Result<T>) -> std::io::Result<Self> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let (stdin, mut stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (tx, answers) = std::sync::mpsc::sync_channel(2);
        std::thread::spawn(move || loop {
            let got = read(&mut stdout);
            let end = got.is_err();
            if tx.send(got).is_err() || end {
                break;
            }
        });
        Ok(Worker { child, stdin, answers })
    }
}

impl Worker<Option<Rgba>> {
    // Err when the child died, closed its pipe or ran past the timeout; the caller drops it, which kills it.
    fn decode(&mut self, bytes: &[u8], timeout: Duration) -> Result<Option<Rgba>, ()> {
        let sent = self.stdin.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| self.stdin.write_all(bytes)).and_then(|_| self.stdin.flush());
        sent.map_err(|_| ())?;
        self.answers.recv_timeout(timeout).map_err(|_| ())?.map_err(|_| ())
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn own_command(flag: &str) -> Option<Command> {
    let mut cmd = Command::new(std::env::current_exe().ok()?);
    cmd.arg(flag);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    Some(cmd)
}

static IDLE: Mutex<Vec<(Worker<Option<Rgba>>, Instant)>> = Mutex::new(Vec::new());

fn take_idle() -> Option<Worker<Option<Rgba>>> {
    let mut idle = IDLE.lock().expect("picture workers");
    idle.retain(|(_, at)| at.elapsed() < REUSE_IDLE);
    idle.pop().map(|(w, _)| w)
}

// Decodes a picture from outside the app in a child process; None if it doesn't decode, crashes the child or hangs.
pub fn decode(bytes: &[u8]) -> Option<Rgba> {
    if cfg!(test) {
        return decode_here(bytes);
    }
    if bytes.len() > MAX_INPUT {
        return None;
    }
    let idle = take_idle();
    let mut worker = match idle {
        Some(w) => w,
        None => Worker::spawn(own_command(FLAG)?, read_answer).map_err(|e| eprintln!("image    decoder: {e}")).ok()?,
    };
    match worker.decode(bytes, TIMEOUT) {
        Ok(got) => {
            IDLE.lock().expect("picture workers").push((worker, Instant::now()));
            got
        }
        Err(()) => {
            eprintln!("image    decoder crashed or timed out");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::new(w, h).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn a_bad_file_is_refused_and_a_good_one_round_trips() {
        let mut bad = png(4, 4);
        bad.truncate(40);
        bad.extend_from_slice(&[0xff; 64]);
        assert!(decode_here(&bad).is_none());
        assert!(decode_here(b"\x89PNG\r\n\x1a\nnot really").is_none());
        assert!(decode_here(include_bytes!("../../gryt-image-worker/src/testdata/avis.avif")).is_some());

        let mut wire = Vec::new();
        answer(&mut wire, decode_here(&png(3, 2)).as_ref()).unwrap();
        answer(&mut wire, None).unwrap();
        let mut wire = std::io::Cursor::new(wire);
        let got = read_answer(&mut wire).unwrap().unwrap();
        assert_eq!((got.width, got.height, got.pixels.len()), (3, 2, 24));
        assert!(read_answer(&mut wire).unwrap().is_none());
        assert!(read_answer(&mut wire).is_err(), "a closed pipe is an error, not an empty picture");
    }

    #[test]
    fn an_answer_claiming_too_many_pixels_is_not_allocated() {
        let mut wire = vec![1];
        wire.extend_from_slice(&u32::MAX.to_le_bytes());
        wire.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_answer(&mut std::io::Cursor::new(wire)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_crashes_or_hangs_fails_the_picture() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        };
        let mut crashing = Worker::spawn(sh("head -c 1 >/dev/null; kill -9 $$"), read_answer).unwrap();
        assert!(crashing.decode(&png(2, 2), TIMEOUT).is_err());

        let started = std::time::Instant::now();
        let mut hanging = Worker::spawn(sh("exec sleep 30"), read_answer).unwrap();
        assert!(hanging.decode(&png(2, 2), Duration::from_millis(200)).is_err());
        let pid = hanging.child.id();
        drop(hanging);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap().success(), "the hung child was killed");
    }

    #[cfg(unix)]
    #[test]
    fn a_worker_idle_too_long_is_not_reused_and_is_stopped() {
        let spawn = || {
            let mut c = Command::new("sh");
            c.args(["-c", "exec sleep 30"]);
            Worker::spawn(c, read_answer).unwrap()
        };
        let (stale, fresh) = (spawn(), spawn());
        let (stale_pid, fresh_pid) = (stale.child.id(), fresh.child.id());
        IDLE.lock().unwrap().extend([(stale, Instant::now() - REUSE_IDLE), (fresh, Instant::now())]);
        let got = take_idle().expect("the fresh one");
        assert_eq!(got.child.id(), fresh_pid);
        assert!(IDLE.lock().unwrap().is_empty());
        assert!(!Command::new("kill").args(["-0", &stale_pid.to_string()]).status().unwrap().success(), "the stale child was stopped");
    }
}
